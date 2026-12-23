//! The reverb: the sound convolved with 3.6 s of dying noise, one stream an ear.
//!
//! The impulse's first samples are summed directly and the rest in the frequency domain, in short parts and then in long
//! ones (a partitioned overlap-save), so the reverb has no delay of its own: a part of the impulse is heard no sooner
//! than its own length. Don't sum it all directly, 173 000 products a sample and ear, nor in short parts alone, which
//! cost ten times these.

use super::dsp::{Fourier, Mono, Random, BLOCK};

/// The impulse's length, in seconds.
pub const SECONDS: f64 = 3.6;
/// The samples of a short part and of a long one, multiples of [`BLOCK`]: the direct sum is as long as a short part, and
/// the short parts fill a long one.
const SHORT: usize = 512;
const LONG: usize = 4096;

/// The impulse: noise dying as `(1 − t/T)^2.6`, an ear each, at the level Web Audio's convolver normalises one to.
fn impulse(rate: f32, random: &mut Random) -> [Vec<f32>; 2] {
    let len = (f64::from(rate) * SECONDS) as usize;
    let mut ears = [(); 2].map(|()| {
        (0..len)
            .map(|i| (random.noise() * libm::pow(1.0 - i as f64 / len as f64, 2.6)) as f32)
            .collect::<Vec<f32>>()
    });
    let power: f64 = ears
        .iter()
        .flatten()
        .map(|x| f64::from(*x) * f64::from(*x))
        .sum();
    // The convolver's own calibration: 0.00125 at 44.1 kHz over the impulse's root mean square.
    let rms = libm::sqrt(power / (2 * len) as f64);
    let scale = (0.00125 * 44_100.0 / f64::from(rate) / rms) as f32;
    ears.iter_mut().flatten().for_each(|x| *x *= scale);
    ears
}

/// Spectra, their real and imaginary parts apart so the sums vectorise.
#[derive(Default)]
struct Bins {
    re: Vec<f32>,
    im: Vec<f32>,
}

impl Bins {
    fn zeros(n: usize) -> Self {
        Bins {
            re: vec![0.0; n],
            im: vec![0.0; n],
        }
    }
}

/// A stretch of the impulse in equal parts, that begins no sooner than a part's length in.
struct Stretch {
    fourier: Fourier,
    /// A part's samples, and how many there are.
    part: usize,
    parts: usize,
    /// The impulse's spectra, a part after the other, and the input's, a ring with its newest: an ear each.
    impulse: [Bins; 2],
    input: [Bins; 2],
    newest: usize,
    /// What it sounds over the part being filled.
    sound: [Vec<f32>; 2],
    sum: [Bins; 2],
    work: Bins,
}

impl Stretch {
    fn new(part: usize, impulse: [&[f32]; 2]) -> Self {
        let (size, bins) = (2 * part, part + 1);
        let fourier = Fourier::new(size);
        let parts = impulse[0].len().div_ceil(part);
        let spectra = impulse.map(|ear| {
            let mut out = Bins::default();
            for samples in ear.chunks(part) {
                let mut work = Bins::zeros(size);
                work.re[..samples.len()].copy_from_slice(samples);
                fourier.run(&mut work.re, &mut work.im);
                out.re.extend_from_slice(&work.re[..bins]);
                out.im.extend_from_slice(&work.im[..bins]);
            }
            out
        });
        Stretch {
            fourier,
            part,
            parts,
            impulse: spectra,
            input: [(); 2].map(|()| Bins::zeros(parts * bins)),
            newest: 0,
            sound: [(); 2].map(|()| vec![0.0; part]),
            sum: [(); 2].map(|()| Bins::zeros(bins)),
            work: Bins::zeros(size),
        }
    }

    /// A part is full, `past` the input's last two parts: takes it in and, where it is `heard`, sums what it sounds over
    /// the next one.
    fn turn(&mut self, past: [&[f32]; 2], heard: bool) {
        let (size, bins) = (2 * self.part, self.part + 1);
        self.newest = (self.newest + self.parts - 1) % self.parts;
        // Both ears in one transform: the left real, the right imaginary, parted by symmetry.
        let Bins { re, im } = &mut self.work;
        re.copy_from_slice(past[0]);
        im.copy_from_slice(past[1]);
        self.fourier.run(re, im);
        let place = self.newest * bins;
        let [l, r] = &mut self.input;
        for k in 0..bins {
            let m = (size - k) % size;
            let (zr, zi, cr, ci) = (re[k], im[k], re[m], -im[m]);
            (l.re[place + k], l.im[place + k]) = (0.5 * (zr + cr), 0.5 * (zi + ci));
            (r.re[place + k], r.im[place + k]) = (0.5 * (zi - ci), -0.5 * (zr - cr));
        }
        if !heard {
            self.sound.iter_mut().for_each(|s| s.fill(0.0));
            return;
        }
        for ((sum, input), impulse) in self.sum.iter_mut().zip(&self.input).zip(&self.impulse) {
            sum.re.fill(0.0);
            sum.im.fill(0.0);
            for part in 0..self.parts {
                let x = (self.newest + part) % self.parts * bins;
                let h = part * bins;
                accumulate(
                    sum,
                    (&input.re[x..x + bins], &input.im[x..x + bins]),
                    (&impulse.re[h..h + bins], &impulse.im[h..h + bins]),
                );
            }
        }
        let [l, r] = &self.sum;
        for k in 0..size {
            let (b, sign) = if k < bins { (k, 1.0) } else { (size - k, -1.0) };
            re[k] = l.re[b] - sign * r.im[b];
            im[k] = sign * l.im[b] + r.re[b];
        }
        self.fourier.run(im, re);
        for (sound, work) in self.sound.iter_mut().zip([&*re, &*im]) {
            for (s, w) in sound.iter_mut().zip(&work[self.part..]) {
                *s = w / size as f32;
            }
        }
    }
}

pub struct Room {
    /// The impulse's first samples, backwards, an ear each.
    head: [Vec<f32>; 2],
    /// Its short parts and its long ones.
    stretches: [Stretch; 2],
    /// The input's last two long parts, the second being filled, and how far.
    input: [Vec<f32>; 2],
    filled: usize,
    /// The samples since something was heard, and how many until the room is still.
    quiet: usize,
    rings: usize,
}

impl Room {
    pub fn new(rate: f32, random: &mut Random) -> Self {
        let impulse = impulse(rate, random);
        let ears = |from: usize, to: usize| [&impulse[0][from..to], &impulse[1][from..to]];
        let len = impulse[0].len();
        let rings = len + 2 * LONG;
        Room {
            head: ears(0, SHORT).map(|ear| ear.iter().rev().copied().collect()),
            stretches: [
                Stretch::new(SHORT, ears(SHORT, LONG)),
                Stretch::new(LONG, ears(LONG, len)),
            ],
            input: [(); 2].map(|()| vec![0.0; 2 * LONG]),
            filled: 0,
            quiet: rings,
            rings,
        }
    }

    /// Takes `x` in, and gives what the room sounds of it and of what came before. `heard`: whether anyone hears it; a
    /// room nobody hears keeps what it was told and sums nothing.
    pub fn run(&mut self, x: &[Mono; 2], heard: bool) -> [Mono; 2] {
        let mut out = [[0.0; BLOCK]; 2];
        self.quiet += BLOCK;
        if x.iter().flatten().any(|v| v.abs() > 1e-9) {
            self.quiet = 0;
        }
        if self.quiet > self.rings {
            self.quiet = self.rings;
            return out;
        }
        let at = self.filled;
        for (ear, x) in x.iter().enumerate() {
            let input = &mut self.input[ear];
            input[LONG + at..][..BLOCK].copy_from_slice(x);
            if !heard {
                continue;
            }
            let [short, long] = &self.stretches;
            for (i, y) in out[ear].iter_mut().enumerate() {
                let past = &input[LONG + at + i + 1 - SHORT..][..SHORT];
                *y = dot(past, &self.head[ear])
                    + short.sound[ear][(at + i) % SHORT]
                    + long.sound[ear][at + i];
            }
        }
        self.filled += BLOCK;
        let [short, long] = &mut self.stretches;
        let [l, r] = &mut self.input;
        if self.filled % SHORT == 0 {
            let last = LONG + self.filled - 2 * SHORT..LONG + self.filled;
            short.turn([&l[last.clone()], &r[last]], heard);
        }
        if self.filled == LONG {
            long.turn([l, r], heard);
            l.copy_within(LONG.., 0);
            r.copy_within(LONG.., 0);
            self.filled = 0;
        }
        out
    }
}

/// `Σ a·b`, in lanes: a plain sum of floats is not reordered, so it would not vectorise.
#[inline]
fn dot(a: &[f32], b: &[f32]) -> f32 {
    let mut lanes = [0.0f32; 8];
    for (a, b) in a.chunks_exact(8).zip(b.chunks_exact(8)) {
        for i in 0..8 {
            lanes[i] += a[i] * b[i];
        }
    }
    lanes.iter().sum()
}

/// `sum += x · h`, complex.
#[inline]
fn accumulate(sum: &mut Bins, x: (&[f32], &[f32]), h: (&[f32], &[f32])) {
    let n = sum.re.len();
    let (sr, si) = (&mut sum.re[..n], &mut sum.im[..n]);
    let (xr, xi, hr, hi) = (&x.0[..n], &x.1[..n], &h.0[..n], &h.1[..n]);
    for k in 0..n {
        sr[k] += xr[k] * hr[k] - xi[k] * hi[k];
        si[k] += xr[k] * hi[k] + xi[k] * hr[k];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The parts sum to the direct convolution, to 10⁻⁵ of its largest value: noise of a second and a silence through the
    /// whole impulse at 4 kHz. The control's room is a sample late.
    #[test]
    fn listen_room_is_the_convolution() {
        let rate = 4000.0;
        let impulse = impulse(rate, &mut Random::seeded(3));
        let mut random = Random::seeded(7);
        let n = 20_000;
        let input: Vec<f32> = (0..n)
            .map(|i| if i < 4000 { random.noise() as f32 } else { 0.0 })
            .collect();
        let mut room = Room::new(rate, &mut Random::seeded(3));
        let mut out = Vec::new();
        for x in input.chunks(BLOCK) {
            let mut b = [0.0; BLOCK];
            b[..x.len()].copy_from_slice(x);
            out.extend(room.run(&[b, b], true)[1]);
        }
        let direct = |i: usize| -> f64 {
            (0..=i.min(impulse[1].len() - 1))
                .map(|k| f64::from(impulse[1][k]) * f64::from(input[i - k]))
                .sum()
        };
        let places: Vec<usize> = (0..n).step_by(97).collect();
        let want: Vec<f64> = places.iter().map(|i| direct(*i)).collect();
        let most = want.iter().fold(0.0f64, |m, x| m.max(x.abs()));
        let off = |late: usize| {
            let far = places.iter().zip(&want);
            far.map(|(i, w)| (f64::from(out[i.saturating_sub(late)]) - w).abs())
                .fold(0.0, f64::max)
                / most
        };
        println!("off by {:.1e} of the largest value", off(0));
        assert!(off(0) < 1e-5, "{}", off(0));
        assert!(off(1) > 1e-2, "a room a sample late passes: {}", off(1));
    }
}
