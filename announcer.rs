// Voice-only insert for the announcer profile. 48 kHz mono.
// Envelope times are per sample. No processing state is shared between mics.
use super::Bell;
pub struct Announcer {
    body: Bell,
    boxy: Bell,
    presence: Bell,
    sibilant: Bell,
    level: f32,
    bass: f32,
    sib: f32,
    gain: f32,
    reduction: f32,
}
fn follow(env: &mut f32, x: f32, attack: f32, release: f32) {
    *env += (x - *env) * if x > *env { attack } else { release };
}
impl Announcer {
    pub fn new() -> Self {
        Self {
            body: Bell::new(158., 0.82, 3.2),
            boxy: Bell::new(390., 1.05, -2.1),
            presence: Bell::new(2450., 0.86, 1.35),
            sibilant: Bell::new(6550., 1.25, 6.),
            level: 0.,
            bass: 0.,
            sib: 0.,
            gain: 1.,
            reduction: 0.,
        }
    }
    pub fn sample(&mut self, x: f32) -> f32 {
        // Use the difference signal of each peaking filter as a band detector.
        let low = self.body.filter(x) - x;
        follow(&mut self.bass, low.abs(), 0.003, 0.00016);
        follow(&mut self.level, x.abs(), 0.0035, 0.00018);
        // Back off the boost on plosives and already bass-heavy close speech.
        let warm = 1. - 0.88 * ((self.bass - 0.18 * self.level - 0.003) * 37.).clamp(0., 1.);
        let voiced = self.presence.filter(self.boxy.filter(x + low * warm));
        let hiss = self.sibilant.filter(voiced) - voiced;
        follow(&mut self.sib, hiss.abs(), 0.025, 0.00058);
        let excess = ((self.sib - 0.34 * self.level - 0.003) * 32.).clamp(0., 1.);
        follow(&mut self.reduction, excess, 0.016, 0.00045);
        let smooth = voiced - 0.54 * self.reduction * hiss;
        // Gentle levelling, ~12 ms attack, ~160 ms recovery. No makeup on silence.
        let target = 1. / (1. + 2.7 * (self.level - 0.07).max(0.));
        self.gain += (target - self.gain) * if target < self.gain { 0.0017 } else { 0.00013 };
        let driven = smooth * self.gain * 1.12;
        // Parallel soft saturation keeps consonant transients intact.
        driven * 0.68 + 0.32 * (driven * 2.35).tanh() / 2.35
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn gain(f: f32, a: f32) -> f32 {
        let mut m = Announcer::new();
        let mut power = 0.;
        for i in 0..48000 {
            let y = m.sample(a * (std::f32::consts::TAU * f * i as f32 / 48000.).sin());
            if i >= 24000 {
                power += y * y;
            }
        }
        10. * (power / 12000. / (a * a)).log10()
    }
    #[test]
    fn tone_balance() {
        let body = gain(158., 0.04);
        let mud = gain(390., 0.04);
        let speech = gain(2450., 0.04);
        let hiss = gain(6550., 0.15);
        let hot = gain(158., 0.35);
        println!("Announcer (dB): body {body:.2}, mud {mud:.2}, clarity {speech:.2}, hiss {hiss:.2}, loud bass {hot:.2}");
        assert!(body > mud + 2. && speech > mud && hiss < 0. && hot < body - 2.);
    }
}
