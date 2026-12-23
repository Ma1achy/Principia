//! The pieces the graph is made of: a parameter moving to its target, the noise, the wave tables, the filter and the
//! transform. Everything that allocates does it where it is made; nothing here allocates while it plays.

use super::recipes::Wave;

/// The frames computed at a time. Parameters move once a block and are drawn as straight lines across it: 0.33 ms at
/// 48 kHz, a twelfth of the shortest time constant that is heard (a strike's 4 ms).
pub const BLOCK: usize = 16;

/// A stereo or mono block.
pub type Mono = [f32; BLOCK];

/// A parameter going to its target exponentially, as Web Audio's `setTargetAtTime`: now, and once more later.
#[derive(Clone, Copy, Debug, Default)]
pub struct Param {
    /// The value at the end of the last block.
    pub value: f32,
    pub target: f32,
    /// The part of the way gone in a block.
    step: f32,
    next: Option<(u32, f32, f32)>,
}

/// The part of the way to a target gone in a block, at the time constant `tau` seconds, `dt` the block's length.
fn step_of(tau: f32, dt: f32) -> f32 {
    if tau <= 0.0 {
        1.0
    } else {
        1.0 - libm::expf(-dt / tau)
    }
}

impl Param {
    pub fn at(value: f32) -> Self {
        Param {
            value,
            target: value,
            step: 1.0,
            next: None,
        }
    }

    /// To `target` at the time constant `tau`, whatever was to come forgotten.
    pub fn to(&mut self, target: f32, tau: f32, dt: f32) {
        self.target = target;
        self.step = step_of(tau, dt);
        self.next = None;
    }

    /// After [`Param::to`]: `delay` seconds on, to `target` at `tau`.
    pub fn then(&mut self, delay: f32, target: f32, tau: f32, dt: f32) {
        self.next = Some((
            libm::roundf(delay / dt) as u32,
            target,
            step_of(tau, dt),
        ));
    }

    /// One block on: the values at its start and its end.
    #[inline]
    pub fn advance(&mut self) -> (f32, f32) {
        if let Some((left, target, step)) = &mut self.next {
            if *left == 0 {
                (self.target, self.step) = (*target, *step);
                self.next = None;
            } else {
                *left -= 1;
            }
        }
        let from = self.value;
        self.value += (self.target - from) * self.step;
        // An exponential never lands, and its last steps would be subnormal numbers, which are slow.
        if libm::fabsf(self.target - self.value) < 1e-8 {
            self.value = self.target;
        }
        (from, self.value)
    }

    /// Whether it rests at 0.
    #[inline]
    pub fn silent(&self) -> bool {
        self.value == 0.0 && self.target == 0.0 && self.next.is_none()
    }
}

/// Uniform numbers in `[0, 1)`, the same every run, so the graph's samples are too.
#[derive(Clone, Debug)]
pub struct Random(u32);

impl Random {
    pub fn seeded(seed: u32) -> Self {
        Random(seed)
    }

    pub fn draw(&mut self) -> f64 {
        let mut s = self.0;
        s ^= s << 13;
        s ^= s >> 17;
        s ^= s << 5;
        self.0 = s;
        f64::from(s) / 4_294_967_296.0
    }

    /// White noise in `[-1, 1)`.
    pub fn noise(&mut self) -> f64 {
        self.draw() * 2.0 - 1.0
    }
}

/// A second-order filter (the Audio EQ Cookbook's). A low- or high-pass takes its Q in decibels and a band-pass takes
/// it plain, as Web Audio's do: read alike, the resonances come out several decibels wrong.
#[derive(Clone, Copy, Debug, Default)]
pub struct Filter {
    b: [f64; 3],
    a: [f64; 2],
    z: [f64; 2],
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pass {
    Low,
    High,
    Band,
}

impl Filter {
    /// Its coefficients for `hz` at the sample rate `rate`; its state kept.
    pub fn tune(&mut self, pass: Pass, hz: f32, q: f32, rate: f32) {
        let half = f64::from(rate) * 0.5;
        let hz = f64::from(hz).clamp(1.0, half * 0.999);
        let q = f64::from(q);
        let w = core::f64::consts::PI * hz / half;
        let (sin, cos) = (libm::sin(w), libm::cos(w));
        let alpha = match pass {
            Pass::Band => sin / (2.0 * q),
            _ => sin / (2.0 * libm::pow(10.0, q / 20.0)),
        };
        let b = match pass {
            Pass::Low => [(1.0 - cos) / 2.0, 1.0 - cos, (1.0 - cos) / 2.0],
            Pass::High => [(1.0 + cos) / 2.0, -(1.0 + cos), (1.0 + cos) / 2.0],
            Pass::Band => [alpha, 0.0, -alpha],
        };
        let a0 = 1.0 + alpha;
        self.b = b.map(|x| x / a0);
        self.a = [-2.0 * cos / a0, (1.0 - alpha) / a0];
    }

    /// Forgets what went through it.
    pub fn clear(&mut self) {
        self.z = [0.0; 2];
    }

    #[inline]
    pub fn run(&mut self, x: f32) -> f32 {
        let x = f64::from(x);
        let y = self.b[0] * x + self.z[0];
        self.z[0] = self.b[1] * x - self.a[0] * y + self.z[1];
        self.z[1] = self.b[2] * x - self.a[1] * y;
        y as f32
    }
}

/// A complex transform of a fixed power of two.
pub struct Fourier {
    cos: Vec<f32>,
    sin: Vec<f32>,
}

impl Fourier {
    pub fn new(n: usize) -> Self {
        assert!(n.is_power_of_two());
        let turn = |k: usize| 2.0 * core::f64::consts::PI * k as f64 / n as f64;
        Fourier {
            cos: (0..n / 2).map(|k| libm::cos(turn(k)) as f32).collect(),
            sin: (0..n / 2).map(|k| libm::sin(turn(k)) as f32).collect(),
        }
    }

    /// `X[k] = Σ x_n e^{−2πi kn/N}` in place, unscaled. For the inverse, unscaled, swap `re` and `im`.
    pub fn run(&self, re: &mut [f32], im: &mut [f32]) {
        let n = self.cos.len() * 2;
        assert!(re.len() == n && im.len() == n);
        let mut j = 0;
        for i in 1..n {
            let mut bit = n >> 1;
            while j & bit != 0 {
                j ^= bit;
                bit >>= 1;
            }
            j ^= bit;
            if i < j {
                re.swap(i, j);
                im.swap(i, j);
            }
        }
        let mut len = 2;
        while len <= n {
            let (half, stride) = (len / 2, n / len);
            for (re, im) in re.chunks_exact_mut(len).zip(im.chunks_exact_mut(len)) {
                let (re0, re1) = re.split_at_mut(half);
                let (im0, im1) = im.split_at_mut(half);
                for k in 0..half {
                    let (c, s) = (self.cos[k * stride], self.sin[k * stride]);
                    let (r, i) = (re1[k] * c + im1[k] * s, im1[k] * c - re1[k] * s);
                    (re1[k], im1[k]) = (re0[k] - r, im0[k] - i);
                    (re0[k], im0[k]) = (re0[k] + r, im0[k] + i);
                }
            }
            len *= 2;
        }
    }
}

/// The samples of a wave's period.
const PERIOD: usize = 4096;
/// The tables to an octave: each has the harmonics that stay under half the sample rate up to its pitch.
const PER_OCTAVE: f32 = 3.0;
const RANGES: usize = 36;

/// One wave, a table for each third of an octave. Don't play one full table at every pitch: a sawtooth's upper
/// harmonics would fold back below half the sample rate as tones of their own.
pub struct Table {
    /// The tables, each with its first sample again at the end.
    data: Vec<f32>,
    /// Where each range's table starts: ranges with the same harmonics share one.
    starts: [u32; RANGES],
}

impl Table {
    /// The wave, its peak 1 whatever its harmonics add up to.
    fn new(wave: Wave, fourier: &Fourier) -> Self {
        let pi = core::f64::consts::PI;
        let harmonic = |n: usize| -> f64 {
            let (k, odd) = (n as f64, n % 2 == 1);
            match wave {
                Wave::Sine => f64::from(u8::from(n == 1)),
                Wave::Square => f64::from(u8::from(odd)) * 4.0 / (k * pi),
                Wave::Sawtooth => (if odd { 2.0 } else { -2.0 }) / (k * pi),
                Wave::Triangle => 8.0 * libm::sin(k * pi / 2.0) / (pi * pi * k * k),
                Wave::Harmonics(h) => h.get(n - 1).map_or(0.0, |x| f64::from(*x)),
            }
        };
        let last = match wave {
            Wave::Sine => 1,
            Wave::Harmonics(h) => h.len(),
            _ => PERIOD / 2 - 1,
        };
        let mut data = Vec::new();
        let mut starts = [0; RANGES];
        let (mut held, mut scale) = (usize::MAX, 1.0);
        for (r, start) in starts.iter_mut().enumerate() {
            let most = libm::exp2(-(r as f64) / f64::from(PER_OCTAVE)) * (PERIOD / 2) as f64;
            let harmonics = last.min(most as usize);
            if harmonics != held {
                held = harmonics;
                let (mut re, mut im) = (vec![0.0f32; PERIOD], vec![0.0f32; PERIOD]);
                for (n, x) in im.iter_mut().enumerate().take(harmonics + 1).skip(1) {
                    *x = -harmonic(n) as f32;
                }
                // The real part of the inverse transform is `Σ hₙ sin(2πnk/N)`.
                fourier.run(&mut im, &mut re);
                if r == 0 {
                    scale = 1.0 / re.iter().fold(0.0f32, |m, x| m.max(x.abs()));
                }
                *start = data.len() as u32;
                data.extend(re.iter().map(|x| x * scale));
                data.push(re[0] * scale);
            } else {
                *start = (data.len() - PERIOD - 1) as u32;
            }
        }
        Table { data, starts }
    }

    /// The two tables a pitch of `hz` is read from.
    #[inline]
    pub fn at(&self, hz: f32, rate: f32) -> Reading<'_> {
        let lowest = rate / PERIOD as f32;
        let above = libm::log2f(libm::fabsf(hz).max(lowest * 0.5) / lowest) * PER_OCTAVE;
        let place = (1.0 + above).clamp(0.0, (RANGES - 1) as f32);
        let r = place as usize;
        let table = |r: usize| {
            let start = self.starts[r.min(RANGES - 1)] as usize;
            &self.data[start..start + PERIOD + 1]
        };
        Reading {
            low: table(r),
            high: table(r + 1),
            // Tables that are the same need no mixing.
            mix: if self.starts[r] == self.starts[(r + 1).min(RANGES - 1)] {
                0.0
            } else {
                place - r as f32
            },
        }
    }
}

/// A wave at a pitch.
#[derive(Clone, Copy)]
pub struct Reading<'a> {
    low: &'a [f32],
    high: &'a [f32],
    mix: f32,
}

impl Reading<'_> {
    /// Its value at the phase `p` in `[0, 1)`.
    #[inline]
    pub fn sample(&self, p: f32) -> f32 {
        let x = p * PERIOD as f32;
        let i = (x as usize).min(PERIOD - 1);
        let f = x - i as f32;
        let low = self.low[i] + (self.low[i + 1] - self.low[i]) * f;
        if self.mix == 0.0 {
            return low;
        }
        let high = self.high[i] + (self.high[i + 1] - self.high[i]) * f;
        low + (high - low) * self.mix
    }
}

/// The tables of every wave the instruments and the events use.
pub struct Waves(Vec<(Wave, Table)>);

impl Waves {
    pub fn new() -> Self {
        let fourier = Fourier::new(PERIOD);
        let mut waves: Vec<(Wave, Table)> = Vec::new();
        let used = super::recipes::INSTRUMENTS
            .iter()
            .flat_map(|r| [Some(r.a), r.b])
            .flatten();
        for wave in used.chain([Wave::Sine, Wave::Square, Wave::Triangle]) {
            if !waves.iter().any(|w| w.0 == wave) {
                waves.push((wave, Table::new(wave, &fourier)));
            }
        }
        Waves(waves)
    }

    pub fn index(&self, wave: Wave) -> usize {
        self.0
            .iter()
            .position(|w| w.0 == wave)
            .expect("every wave has its table")
    }

    #[inline]
    pub fn table(&self, index: usize) -> &Table {
        &self.0[index].1
    }

    /// A sine at the phase `p`, for a slow oscillator.
    #[inline]
    pub fn sine(&self, p: f32) -> f32 {
        let table = &self.0[0].1;
        Reading {
            low: &table.data[..PERIOD + 1],
            high: &table.data[..PERIOD + 1],
            mix: 0.0,
        }
        .sample(p)
    }
}

impl Default for Waves {
    fn default() -> Self {
        Self::new()
    }
}

/// A phase in `[−1, 2)` brought back to `[0, 1)`. Not `floorf`, which costs more than the rest of a voice's sample.
#[inline]
pub fn wrap(p: f32) -> f32 {
    let p = if p >= 1.0 {
        p - 1.0
    } else if p < 0.0 {
        p + 1.0
    } else {
        p
    };
    // A hair under 0 rounds to 1.
    if p < 1.0 {
        p
    } else {
        0.0
    }
}

/// Where the `i`th frame of a block stands between its ends, 1 at the last.
#[inline]
pub fn along(i: usize) -> f32 {
    (i + 1) as f32 / BLOCK as f32
}

/// The gains of a mono sound at the pan `p` in `[-1, 1]`: equal power.
pub fn panned(p: f32) -> [f32; 2] {
    let x = (p.clamp(-1.0, 1.0) + 1.0) * core::f32::consts::FRAC_PI_4;
    [libm::cosf(x), libm::sinf(x)]
}
