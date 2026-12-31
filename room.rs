// 48 kHz mono analysis. State is reset for every physical input stream.
use std::sync::atomic::{AtomicI32, Ordering::Relaxed};
static FLOOR: AtomicI32 = AtomicI32::new(-100);
static HUM: AtomicI32 = AtomicI32::new(0);
static TAIL: AtomicI32 = AtomicI32::new(0);
static READY: AtomicI32 = AtomicI32::new(0);
static ENABLE: AtomicI32 = AtomicI32::new(1);
#[no_mangle]
pub extern "C" fn voice_room(i: i32) -> i32 {
    match i {
        0 => FLOOR.load(Relaxed),
        1 => HUM.load(Relaxed),
        2 => TAIL.load(Relaxed),
        _ => READY.load(Relaxed),
    }
}
#[no_mangle]
pub extern "C" fn voice_dry_room(on: i32) {
    ENABLE.store(on, Relaxed)
}
struct Mains {
    cos: f64,
    sin: f64,
    u: f64,
    v: f64,
    re: f64,
    im: f64,
    confidence: i32,
    wet: f32,
    x1: f32,
    x2: f32,
    y1: f32,
    y2: f32,
}
impl Mains {
    fn new(hz: f64) -> Self {
        let (sin, cos) = (hz * std::f64::consts::TAU / 48000.).sin_cos();
        Self {
            cos,
            sin,
            u: 1.,
            v: 0.,
            re: 0.,
            im: 0.,
            confidence: 0,
            wet: 0.,
            x1: 0.,
            x2: 0.,
            y1: 0.,
            y2: 0.,
        }
    }
    fn step(&mut self, x: f32) -> f32 {
        self.re += self.u * x as f64;
        self.im += self.v * x as f64;
        (self.u, self.v) = (
            self.u * self.cos - self.v * self.sin,
            self.u * self.sin + self.v * self.cos,
        );
        let r = 0.99955f32;
        let b = 2. * self.cos as f32;
        let y = x - b * self.x1 + self.x2 + r * b * self.y1 - r * r * self.y2;
        self.x2 = self.x1;
        self.x1 = x;
        self.y2 = self.y1;
        self.y1 = y;
        self.wet += 0.0005 * ((self.confidence >= 2) as u8 as f32 - self.wet);
        x + self.wet * (y - x)
    }
    fn decide(&mut self, energy: f64) {
        let line = 2. * (self.re * self.re + self.im * self.im) / 48000.;
        self.confidence = if line > 0.0005 && line > energy * 0.045 {
            (self.confidence + 1).min(6)
        } else {
            (self.confidence - 1).max(0)
        };
        self.re = 0.;
        self.im = 0.;
        self.u = 1.;
        self.v = 0.;
    }
}
pub struct Room {
    mains: [Mains; 2],
    power: f64,
    frames: usize,
    levels: [f32; 200],
    floor: f32,
    peak: f32,
    age: usize,
    tail: f32,
    atten: f32,
    trim: f32,
}
impl Room {
    pub fn new() -> Self {
        READY.store(0, Relaxed);
        HUM.store(0, Relaxed);
        TAIL.store(0, Relaxed);
        FLOOR.store(-100, Relaxed);
        Self {
            mains: [Mains::new(50.), Mains::new(60.)],
            power: 0.,
            frames: 0,
            levels: [0.; 200],
            floor: 0.0001,
            peak: 0.,
            age: 0,
            tail: 0.,
            atten: 1.,
            trim: 1.,
        }
    }
    pub fn analyze(&mut self, x: &mut [f32; 480]) {
        let mut sum = 0.;
        for v in x {
            let mut y = if v.is_finite() { v.clamp(-1., 1.) } else { 0. };
            self.power += (y * y) as f64;
            for m in &mut self.mains {
                y = m.step(y);
            }
            sum += y * y;
            *v = y * self.trim;
        }
        let rms = (sum / 480.).sqrt();
        self.levels[self.frames % 200] = rms;
        self.frames += 1;
        if self.frames % 100 == 0 {
            for m in &mut self.mains {
                m.decide(self.power);
            }
            HUM.store(
                if self.mains[0].confidence >= 2 {
                    50
                } else if self.mains[1].confidence >= 2 {
                    60
                } else {
                    0
                },
                Relaxed,
            );
            self.power = 0.;
            if self.frames >= 200 {
                let mut levels = self.levels;
                levels.sort_unstable_by(|a, b| a.total_cmp(b));
                let lo = levels[19].max(0.00001);
                let hi = levels[188];
                if lo < self.floor * 2. || hi > lo * 3. || self.frames == 200 {
                    self.floor = lo.min(0.01);
                }
                FLOOR.store((20. * self.floor.log10()).round() as i32, Relaxed);
                if hi > 0.0008 && hi > self.floor * 3. {
                    let target = (0.026 / hi).clamp(0.55, 3.);
                    self.trim += 0.18 * (target - self.trim);
                    READY.store(1, Relaxed);
                }
            }
        }
        // Estimate late energy after speech peaks. Not a measured RT60.
        if rms > self.peak && rms > self.floor * 6. && rms > 0.003 {
            self.peak = rms;
            self.age = 0;
        }
        self.age = self.age.saturating_add(1);
        if self.age == 14 {
            let ratio = (rms - self.floor).max(0.) / self.peak.max(0.001);
            if ratio < 0.45 {
                self.tail += 0.18 * (ratio - self.tail);
                TAIL.store((100. * self.tail) as i32, Relaxed);
            }
        }
        if self.age > 24 {
            self.peak = 0.;
        }
        let decay = self.age > 4 && self.age <= 24 && rms < self.peak * 0.21;
        let target = if decay && ENABLE.load(Relaxed) != 0 {
            1. - (self.tail * 2.4 + 0.12).min(0.55)
        } else {
            1.
        };
        self.atten += if target > self.atten { 0.85 } else { 0.24 } * (target - self.atten);
    }
    pub fn gain(&self) -> f32 {
        self.atten
    }
}
#[test]
fn hum() {
    for hz in [50., 60.] {
        let mut r = Room::new();
        let mut last = 0.;
        for f in 0..350 {
            let mut x = std::array::from_fn(|i| {
                0.1 * ((i + 480 * f) as f64 * hz * std::f64::consts::TAU / 48000.).sin() as f32
            });
            r.analyze(&mut x);
            last = x.iter().map(|s| s * s).sum::<f32>() / 480.;
        }
        assert!(last < 0.0001, "{hz} {last}");
        assert!(r.mains[if hz == 50. { 0 } else { 1 }].confidence >= 2);
    }
}

#[test]
fn calibration_and_reflections() {
    let mut a = Room::new();
    for f in 0..500 {
        let mut x = std::array::from_fn(|i| {
            (((480 * f + i) as f32) * 0.057).sin() * if f % 100 > 30 { 0.011 } else { 0.0002 }
        });
        a.analyze(&mut x);
    }
    assert!(a.floor < 0.0003 && a.trim > 1.);
    a.analyze(&mut [0.25; 480]);
    for _ in 0..14 {
        a.analyze(&mut [0.023; 480]);
    }
    assert!(a.gain() < 0.90);
    a.analyze(&mut [0.55; 480]);
    assert!(a.gain() > 0.92);
}
