// C1 Studio. Single producer, one Voice per input, 48 kHz.
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
pub mod room;
static MODE: AtomicI32 = AtomicI32::new(0);
#[no_mangle]
pub extern "C" fn voice_profile(id: i32) {
    MODE.store(id.clamp(0, 3), Ordering::Relaxed);
}
static AUTO: AtomicBool = AtomicBool::new(true);
#[no_mangle]
pub extern "C" fn voice_model(id: i32) {
    AUTO.store(id == 0, Ordering::Relaxed);
    voice_deep(if id == 2 { 0 } else { 1 });
}
#[no_mangle]
pub extern "C" fn voice_radio(on: i32) {
    voice_profile(if on != 0 { 1 } else { 0 });
}
struct Bell {
    b0: f32,
    b1: f32,
    b2: f32,
    a2: f32,
    z1: f32,
    z2: f32,
}
impl Bell {
    fn new(freq: f32, q: f32, db: f32) -> Self {
        let w = std::f32::consts::TAU * freq / 48000.;
        let a = 10f32.powf(db / 40.);
        let alpha = w.sin() / (2. * q);
        let den = 1. + alpha / a;
        Self {
            b0: (1. + alpha * a) / den,
            b1: -2. * w.cos() / den,
            b2: (1. - alpha * a) / den,
            a2: (1. - alpha / a) / den,
            z1: 0.,
            z2: 0.,
        }
    }
    fn filter(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * (x - y) + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        y
    }
}
mod announcer;
mod hr;
use std::sync::atomic::AtomicI32;
static DEEP: AtomicBool = AtomicBool::new(true);
static STATUS: AtomicI32 = AtomicI32::new(0);
#[no_mangle]
pub extern "C" fn voice_deep(on: i32) {
    DEEP.store(on != 0, Ordering::Relaxed);
}
#[no_mangle]
pub extern "C" fn voice_deep_status() -> i32 {
    STATUS.load(Ordering::Relaxed)
}
struct Voice {
    room: room::Room,
    slow: u32,
    auto: bool,
    podcast: Bell,
    air: Bell,
    focus: Bell,
    weights: [f32; 4],
    df: Option<Box<hr::Hr>>,
    failed: bool,
    announcer: announcer::Announcer,
    // Preserve 50 ms timing on failover. Manual RNNoise uses 10 ms.
    history: [[f32; 480]; 5],
    cursor: usize,
    rn: Box<nnnoiseless::DenoiseState<'static>>,
    previous: [f32; 480],
    last: f32,
    hp: f32,
    level: f32,
    gain: f32,
    top: f32,
    envelope: f32,
    compression: f32,
    noise: f32,
    mix: f32,
}
#[no_mangle]
pub extern "C" fn voice_new() -> *mut c_void {
    let rn = nnnoiseless::DenoiseState::new();
    let enabled = DEEP.load(Ordering::Relaxed);
    let df = if enabled {
        std::panic::catch_unwind(hr::Hr::new)
            .ok()
            .and_then(Result::ok)
    } else {
        None
    };
    STATUS.store(
        if !enabled {
            0
        } else if df.is_some() {
            1
        } else {
            -1
        },
        Ordering::Relaxed,
    );
    let mut v = Box::new(Voice {
        df,
        room: room::Room::new(),
        slow: 0,
        auto: AUTO.load(Ordering::Relaxed),
        podcast: Bell::new(190., 0.8, 1.6),
        air: Bell::new(3900., 1.1, 1.3),
        focus: Bell::new(2500., 0.9, 2.2),
        weights: [1., 0., 0., 0.],
        failed: false,
        rn,
        announcer: announcer::Announcer::new(),
        history: [[0.; 480]; 5],
        cursor: 0,
        previous: [0.; 480],
        last: 0.,
        hp: 0.,
        level: 0.06,
        gain: 1.,
        top: 0.,
        envelope: 0.,
        compression: 1.,
        noise: 0.002,
        mix: 0.65,
    });
    let mut zero = [0.; 480];
    v.run(&mut zero);
    Box::into_raw(v).cast()
}
#[no_mangle]
pub unsafe extern "C" fn voice_free(v: *mut c_void) {
    if !v.is_null() {
        drop(Box::from_raw(v.cast::<Voice>()));
    }
}
#[no_mangle]
pub unsafe extern "C" fn voice_frame(v: *mut c_void, data: *mut [f32; 480]) {
    (*v.cast::<Voice>()).run(&mut *data);
    #[cfg(windows)]
    publisher::publish(&*data);
}
impl Voice {
    // At 100 frames/s, leave 4 ms headroom for the OS, mixer and recorder.
    // Seven consecutive expensive frames trip the switch. Ignore isolated spikes.
    fn over_budget(&mut self, micros: u128) -> bool {
        self.slow = if micros > 6000 {
            self.slow.saturating_add(6)
        } else {
            self.slow.saturating_sub(1)
        };
        self.slow >= 42
    }
    fn run(&mut self, data: &mut [f32; 480]) {
        self.room.analyze(data);
        let mut clean = [0.; 480];
        let mut energy = 0.;
        for x in data.iter_mut() {
            let s = if x.is_finite() { x.clamp(-1., 1.) } else { 0. };
            self.hp = 0.9906 * (self.hp + s - self.last);
            self.last = s;
            energy += self.hp * self.hp;
            *x = self.hp * 32768.;
        }
        let mut enhanced = false;
        if !self.failed {
            if let Some(m) = &mut self.df {
                let input = data.map(|v| v / 32768.);
                let clock = std::time::Instant::now();
                enhanced = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    m.process(&input, &mut clean).is_ok() && clean.iter().all(|x| x.is_finite())
                }))
                .unwrap_or(false);
                if self.auto && self.over_budget(clock.elapsed().as_micros()) {
                    self.failed = true;
                    STATUS.store(2, Ordering::Relaxed);
                }
                if !enhanced {
                    self.failed = true;
                    STATUS.store(-1, Ordering::Relaxed);
                }
            }
        }
        if self.df.is_some() {
            if !enhanced {
                // RNNoise contributes one block of delay. Supply input from four blocks ago.
                let delayed = self.history[(self.cursor + 1) % 5];
                self.previous = self.history[self.cursor];
                self.history[self.cursor] = *data;
                *data = delayed;
                energy = data.iter().map(|x| (x / 32768.).powi(2)).sum();
            } else {
                self.history[self.cursor] = *data;
            }
            self.cursor = (self.cursor + 1) % 5;
        }
        let (prob, rms) = if enhanced {
            let rms = (clean.iter().map(|v| v * v).sum::<f32>() / 480.).sqrt();
            (((rms - 0.001) / 0.004).clamp(0., 1.), rms)
        } else {
            (
                self.rn.process_frame(&mut clean, data),
                (energy / 480.).sqrt(),
            )
        };
        if prob < 0.25 {
            self.noise += (rms.min(0.04) - self.noise) * 0.025;
        }
        if prob > 0.55 && rms > 0.003 {
            self.level += (rms - self.level) * if rms > self.level { 0.10 } else { 0.012 };
        }
        // Limit gain in quiet rooms. Blend only time-aligned signals.
        let desired = (0.095 / self.level.max(0.01)).clamp(0.65, 4.);
        let mode = MODE.load(Ordering::Relaxed) as usize;
        let room_gain = self.room.gain();
        let wet = (0.32 + 30. * self.noise + 0.42 * (1. - prob)).clamp(0.32, 0.96);
        self.mix += 0.12 * (wet - self.mix);
        for i in 0..480 {
            let x = if enhanced {
                clean[i]
            } else {
                (self.mix * clean[i] + (1. - self.mix) * self.previous[i]) / 32768.
            };
            self.previous[i] = data[i];
            self.top += 0.53 * (x - self.top);
            let hi = x - self.top;
            self.gain += (desired - self.gain)
                * if desired < self.gain {
                    0.0003
                } else {
                    0.000015
                };
            let z = (x - hi * 0.48 * (hi.abs() * 14.).min(1.)) * self.gain;
            for j in 0..4 {
                self.weights[j] += 0.001 * ((j == mode) as u8 as f32 - self.weights[j]);
            }
            let rich = self.announcer.sample(z);
            let podcast = self.air.filter(self.podcast.filter(z));
            let stream = self.focus.filter(z);
            let z = room_gain
                * (self.weights[0] * z
                    + self.weights[1] * rich
                    + self.weights[2] * (podcast * 1.30).tanh() / 1.17
                    + self.weights[3] * (stream * 1.65).tanh() / 1.35);
            self.envelope = z.abs().max(self.envelope * 0.99984);
            let c = if self.envelope > 0.24 {
                (0.24 / self.envelope).sqrt()
            } else {
                1.
            };
            self.compression +=
                (c - self.compression) * if c < self.compression { 0.008 } else { 0.00023 };
            let y = z * self.compression;
            data[i] = if y.abs() > 0.72 {
                y.signum() * (0.72 + 0.16 * ((y.abs() - 0.72) / 0.16).tanh())
            } else {
                y
            };
        }
    }
}
#[test]
fn signal() {
    let _guard = TEST_LOCK.lock().unwrap();
    unsafe {
        voice_model(2);
        let v = voice_new();
        let mut max = 0f32;
        for f in 0..700 {
            let mut data = [0.; 480];
            for i in 0..480 {
                data[i] = match f {
                    0..=50 => 0.,
                    51 => f32::NAN,
                    52..=300 => ((i as f32) * 0.04).sin() * 0.25,
                    _ => {
                        if i % 3 == 0 {
                            1.
                        } else {
                            -1.
                        }
                    }
                };
            }
            voice_frame(v, &mut data);
            for x in data {
                assert!(x.is_finite() && x.abs() <= 0.881);
                if f < 50 {
                    assert_eq!(x, 0.);
                }
                max = max.max(x.abs());
            }
        }
        assert!(max > 0.02);
        voice_free(v);
    }
}

#[test]
fn radio_switch() {
    let _guard = TEST_LOCK.lock().unwrap();
    unsafe {
        voice_model(2);
        let p = voice_new();
        let mut peak = 0f32;
        for f in 0..350 {
            voice_radio(if f % 100 < 50 { 1 } else { 0 });
            let mut x = [0.; 480];
            for i in 0..480 {
                x[i] = ((f * 480 + i) as f32 * 0.02).sin() * 0.86;
            }
            voice_frame(p, &mut x);
            for v in x {
                assert!(v.is_finite() && v.abs() <= 0.881);
                peak = peak.max(v.abs());
            }
        }
        assert!(peak > 0.02);
        voice_free(p);
        voice_radio(0);
    }
}

#[cfg(windows)]
#[path = "windows/bus.rs"]
mod bus;
#[cfg(windows)]
#[path = "windows/endpoint.rs"]
pub mod endpoint;
#[cfg(windows)]
#[path = "windows/publisher.rs"]
mod publisher;
#[cfg(all(windows, feature = "usb"))]
#[path = "windows/usb/mod.rs"]
pub mod usb;

#[doc(hidden)]
pub fn test_vowel(i: usize) -> f32 {
    // A moving three-formant vowel with syllabic pauses. Stationary sinusoids
    // and fixed formants are correctly rejected by HR as background tones.
    let t = i as f32 / 48000.;
    let u = (t * 4.2).fract();
    let cycle = std::f32::consts::TAU;
    let f0 = 133. + 26. * (t * 11.).sin() + 10. * (t * 27.).sin();
    let phase = cycle * (133. * t - 26. / 11. * (t * 11.).cos() - 10. / 27. * (t * 27.).cos());
    let f1 = 525. + 210. * (t * 16.).cos();
    let f2 = 1430. + 570. * (t * 14.).sin();
    let mut v = 0.;
    for h in 1..=34 {
        let f = f0 * h as f32;
        let resonance = |hz: f32, bw: f32| 1. / (1. + ((f - hz) / bw).powi(2));
        v += (phase * h as f32).sin()
            * (0.6 / h as f32
                + resonance(f1, 88.)
                + 0.52 * resonance(f2, 116.)
                + 0.18 * resonance(2600. + 220. * (t * 6.).sin(), 155.));
    }
    0.075 * v * (u * 9.).min(1.) * ((0.92 - u) * 3.).clamp(0., 1.)
}

#[cfg(test)]
static TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
#[test]
fn hr8_and_recovery() {
    let _guard = TEST_LOCK.lock().unwrap();
    unsafe {
        voice_model(1);
        let p = voice_new();
        let v = &mut *p.cast::<Voice>();
        assert_eq!(voice_deep_status(), 1);
        let mut peak = 0f32;
        let start = std::time::Instant::now();
        for t in 0..80 {
            let mut x = std::array::from_fn(|i| test_vowel(t * 480 + i));
            v.run(&mut x);
            assert!(x.iter().all(|s| s.is_finite() && s.abs() <= 0.881));
            peak = peak.max(x.iter().fold(0f32, |a, b| a.max(b.abs())));
        }
        println!(
            "DPDFNet8 HR peak={peak:.5}, {:.3} ms/frame",
            start.elapsed().as_secs_f64() * 1000. / 80.
        );
        assert!(peak > 0.01 && !v.failed);
        assert!(!v.over_budget(9000));
        for _ in 0..6 {
            assert!(!v.over_budget(1000));
        }
        assert_eq!(v.slow, 0);
        for _ in 0..6 {
            assert!(!v.over_budget(9000));
        }
        assert!(v.over_budget(9000));
        v.auto = true;
        v.slow = 49;
        v.run(&mut [0.; 480]);
        assert_eq!(voice_deep_status(), 2);
        assert!(v.failed);
        let mut power = 0.;
        for t in 0..40 {
            let mut x = std::array::from_fn(|i| test_vowel(t * 480 + i));
            v.run(&mut x);
            if t > 10 {
                power += x.iter().map(|x| x * x).sum::<f32>();
            }
        }
        assert!(power > 0.1);
        voice_free(p);
        voice_model(0);
    }
}
