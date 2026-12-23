//! The compressor the sound leaves by: Web Audio's at its defaults, −24 dB, a 30 dB knee, 12 to 1, 3 ms and 250 ms.
//!
//! The plan is unclear here: the specification leaves the knee's curve and the gain's motion to each browser; chose an
//! exponential knee and a release that is faster the more it holds down, because the demo is heard in a browser that
//! does so.

use super::dsp::Mono;

const THRESHOLD: f64 = -24.0;
const KNEE: f64 = 30.0;
const RATIO: f64 = 12.0;
const ATTACK: f32 = 0.003;
const RELEASE: f32 = 0.250;
/// How far the sound lags the gain made from it, so a sudden one is met.
const AHEAD: f32 = 0.006;
/// How fast the detector lets go, in seconds.
const LET_GO: f32 = 0.0025;

fn amplitude(db: f64) -> f64 {
    libm::pow(10.0, db / 20.0)
}

fn decibels(x: f32) -> f32 {
    20.0 * libm::log10f(x)
}

pub struct Press {
    /// The threshold, the knee's end, the level there and the knee's bend.
    threshold: f32,
    end: f32,
    level: f32,
    bend: f32,
    makeup: f32,
    rate: f32,
    detected: f32,
    gain: f32,
    /// The greatest difference of the attack under way, in decibels.
    attack: f32,
    delay: Vec<[f32; 2]>,
    at: usize,
}

impl Press {
    pub fn new(rate: f32) -> Self {
        let threshold = amplitude(THRESHOLD);
        let end = amplitude(THRESHOLD + KNEE);
        // The bend that gives the knee the ratio's slope, in decibels a decibel, where it ends.
        let knee = |x: f64, k: f64| threshold + (1.0 - libm::exp(-k * (x - threshold))) / k;
        let slope = |k: f64| {
            let x = end * 1.001;
            libm::log(knee(x, k) / knee(end, k)) / libm::log(x / end)
        };
        let (mut lo, mut hi) = (0.1, 10_000.0);
        for _ in 0..60 {
            let k = libm::sqrt(lo * hi);
            if slope(k) < 1.0 / RATIO {
                hi = k;
            } else {
                lo = k;
            }
        }
        let bend = libm::sqrt(lo * hi);
        let mut press = Press {
            threshold: threshold as f32,
            end: end as f32,
            level: knee(end, bend) as f32,
            bend: bend as f32,
            makeup: 1.0,
            rate,
            detected: 1.0,
            gain: 1.0,
            attack: 0.0,
            delay: vec![[0.0; 2]; (rate * AHEAD) as usize],
            at: 0,
        };
        press.makeup = libm::powf(1.0 / press.curve(1.0), 0.6);
        press
    }

    /// The level a sample at `x` is brought to.
    fn curve(&self, x: f32) -> f32 {
        if x < self.threshold {
            x
        } else if x < self.end {
            self.threshold + (1.0 - libm::expf(-self.bend * (x - self.threshold))) / self.bend
        } else {
            self.level * libm::powf(x / self.end, 1.0 / RATIO as f32)
        }
    }

    /// What the gain does each sample of a block: a part of the way down to the detector, or a factor up.
    fn motion(&mut self) -> (bool, f32) {
        let aim = libm::asinf(self.detected.min(1.0)) * core::f32::consts::FRAC_2_PI;
        let apart = decibels(self.gain.max(1e-6) / aim.max(1e-6));
        if aim > self.gain {
            self.attack = 0.0;
            // From a full release at no reduction to a tenth of it at 12 dB, 5 dB each.
            let held = (-apart / 12.0).clamp(0.0, 1.0);
            let seconds = RELEASE * 0.98 * libm::powf(0.092, held);
            (
                true,
                amplitude(f64::from(5.0 / (seconds * self.rate))) as f32,
            )
        } else {
            self.attack = self.attack.max(apart).max(0.5);
            // To within a quarter of a decibel in the attack.
            let left = libm::powf(0.25 / self.attack, 1.0 / (ATTACK * self.rate));
            (false, 1.0 - left)
        }
    }

    pub fn run(&mut self, x: &mut [Mono; 2]) {
        let (up, step) = self.motion();
        let aim = libm::asinf(self.detected.min(1.0)) * core::f32::consts::FRAC_2_PI;
        let [left, right] = x;
        for (l, r) in left.iter_mut().zip(right) {
            let level = l.abs().max(r.abs());
            let wanted = if level <= 1e-4 {
                1.0
            } else {
                self.curve(level) / level
            };
            let rate = if wanted > self.detected {
                let db = (-decibels(wanted)).max(2.0);
                libm::powf(10.0, db / (20.0 * LET_GO * self.rate)) - 1.0
            } else {
                1.0
            };
            self.detected = (self.detected + (wanted - self.detected) * rate).min(1.0);
            self.gain = if up {
                (self.gain * step).min(1.0)
            } else {
                self.gain + (aim - self.gain) * step
            };
            // The gain is moved as an angle, whose sine it is: it eases in to no reduction.
            let gain = libm::sinf(self.gain * core::f32::consts::FRAC_PI_2) * self.makeup;
            let late = core::mem::replace(&mut self.delay[self.at], [*l, *r]);
            self.at = (self.at + 1) % self.delay.len();
            (*l, *r) = (late[0] * gain, late[1] * gain);
        }
    }
}
