//! Listen's analysis (`docs/design/principia_listen.md` §1 to §4, §6, §7 and §9's effect inputs): the hovered IC's
//! `computeIC` run read as a signal, its spectrum, its pitch and its loudness. Everything here is a pure function of the
//! run and the settings, on the CPU, so a worker runs it and the frame loop pays nothing.
//!
//! **Don't use `θ` where `e^{iθ}` goes**: `θ + 2π` is the same point, so the angle drifts and a sawtooth's harmonics
//! land in the spectrum. **Don't take a real FFT of the complex channel**: the sign of its frequency is the stereo
//! side (clockwise against anticlockwise winding), and a real transform folds it away. **Don't set the pitch from
//! the energy alone**: `t_c` has two branches, `E < 0` and `E ≥ 0`, and the fit shifts by any whole number of octaves,
//! so a bound run with small `|E|` still sounds.

// `!(x > 0.0)` is meant: a NaN is not positive, so it reads as no window, no power and no movement.
#![allow(clippy::neg_cmp_op_on_partial_ord)]

use kernel::decode::Ic;
use kernel::occupant::rk4::Rk4;
use kernel::payload::{
    sd_detail, sd_state, DETAIL_COLLISION_ALL_THREE_TRIPLE_COLLISION, DETAIL_COLLISION_PAIR_0,
    DETAIL_COLLISION_PAIR_1, DETAIL_COLLISION_PAIR_2, DETAIL_ESCAPE_ALL_THREE_TRIPLE_EJECTION,
    DETAIL_ESCAPE_BODY_0, DETAIL_ESCAPE_BODY_1, DETAIL_ESCAPE_BODY_2, STATE_COLLISION,
    STATE_ESCAPE,
};

use crate::compute::ComputeError;
use crate::contract::sample::Start;
use crate::contract::sim_config::SimConfig;
use crate::field::chart::{Decode, Held};
use crate::hover::stepped::SteppedRun;
use crate::precision::{march_key, MarchKey64};
use crate::quadtree::repeat::Repeats;

/// How a run ended: the payload's `state` and `detail`, and when.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ending {
    pub state: u32,
    pub detail: u32,
    pub t: f64,
}

/// What ended a run before its horizon: bodies are 0 to 2.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ended {
    /// Two bodies met, the lesser first; none where all three did.
    Collision(Option<[u8; 2]>),
    /// The body that left; none where all three parted.
    Escape(Option<u8>),
}

impl Ending {
    /// What it was, if not the horizon or a failure. Don't read a collision's `detail` as the pair's place in
    /// `(1–2, 1–3, 2–3)`: it is the body that is not in the pair.
    pub fn what(&self) -> Option<Ended> {
        match (self.state, self.detail) {
            (STATE_COLLISION, DETAIL_COLLISION_PAIR_0) => Some(Ended::Collision(Some([1, 2]))),
            (STATE_COLLISION, DETAIL_COLLISION_PAIR_1) => Some(Ended::Collision(Some([0, 2]))),
            (STATE_COLLISION, DETAIL_COLLISION_PAIR_2) => Some(Ended::Collision(Some([0, 1]))),
            (STATE_COLLISION, DETAIL_COLLISION_ALL_THREE_TRIPLE_COLLISION) => {
                Some(Ended::Collision(None))
            }
            (STATE_ESCAPE, DETAIL_ESCAPE_BODY_0) => Some(Ended::Escape(Some(0))),
            (STATE_ESCAPE, DETAIL_ESCAPE_BODY_1) => Some(Ended::Escape(Some(1))),
            (STATE_ESCAPE, DETAIL_ESCAPE_BODY_2) => Some(Ended::Escape(Some(2))),
            (STATE_ESCAPE, DETAIL_ESCAPE_ALL_THREE_TRIPLE_EJECTION) => Some(Ended::Escape(None)),
            _ => None,
        }
    }
}

/// One `computeIC` run as Listen reads it: the masses (total 1, `G = 1`) and, per sample, the time, the positions and
/// the velocities of the three bodies.
#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    /// The masses, summing to 1.
    pub m: [f64; 3],
    /// The sample times, increasing from 0.
    pub t: Vec<f64>,
    /// The positions at each sample.
    pub r: Vec<[[f64; 2]; 3]>,
    /// The velocities at each sample.
    pub v: Vec<[[f64; 2]; 3]>,
}

impl Run {
    /// The run ending at its last sample's time, 0 for none.
    pub fn t_end(&self) -> f64 {
        self.t.last().copied().unwrap_or(0.0)
    }

    /// The run of a march: the state at each time.
    pub fn of_states(times: &[f64], states: &[kernel::occupant::State<f64>]) -> Self {
        let total: f64 = states.first().map_or(1.0, |s| s.m.iter().sum());
        let m = states
            .first()
            .map_or([1.0 / 3.0; 3], |s| s.m.map(|x| x / total));
        Run {
            m,
            t: times.to_vec(),
            r: states.iter().map(|s| s.r).collect(),
            v: states
                .iter()
                .map(|s| core::array::from_fn(|i| [s.p[i][0] / s.m[i], s.p[i][1] / s.m[i]]))
                .collect(),
        }
    }

    /// Makes room for `samples` more.
    pub(crate) fn reserve(&mut self, samples: usize) {
        self.t.reserve(samples);
        self.r.reserve(samples);
        self.v.reserve(samples);
    }

    /// Adds the state at `t`, after every sample there is.
    pub fn push(&mut self, t: f64, state: &kernel::occupant::State<f64>) {
        self.t.push(t);
        self.r.push(state.r);
        self.v
            .push(core::array::from_fn(|i| state.p[i].map(|p| p / state.m[i])));
    }

    /// The run of the IC `ic` marched at f64 under the sim key `sim`: the march the trace is drawn from
    /// ([`SteppedRun`]), every step sampled.
    pub fn of_ic(ic: &Ic<f64>, sim: &SimConfig) -> Result<Self, ComputeError> {
        let mut march = SteppedRun::new(&Start::new(ic, None), sim, None, 0.0)
            .map_err(|e| ComputeError(e.to_string()))?;
        while !march.advance(u32::MAX) {}
        Ok(march.finish().run)
    }

    /// The run of the IC under the figure point `at`, `(s, t)` in the sim key's window, and how and when it ended.
    pub fn ended_at(sim: &SimConfig, at: [f64; 2]) -> Result<(Self, Ending), ComputeError> {
        // The third-body plane's and the Šuvakov plane's run is not checked against its chart: refuse it rather than march an unverified start.
        if matches!(
            sim.chart.id,
            crate::contract::sim_config::ChartId::ThirdBody { .. }
                | crate::contract::sim_config::ChartId::SuvakovPlane { .. }
        ) {
            return Err(ComputeError(
                "the run is decoded from the latent chart only".into(),
            ));
        }
        let uv = sim.chart.window.at(at[0], at[1]);
        let to_err = |e: crate::field::FieldError| ComputeError(e.to_string());
        let out = Held::of(sim)
            .and_then(|chart| chart.decode(uv, sim))
            .map_err(to_err)?;
        let key = march_key(sim)?;
        let (state, times, path) = super::march::<Rk4>(&out.ic, out.degenerate, &key);
        // With the stop option off a march goes on past an escape, and its last time says only where it was cut off:
        // the escape itself is where a march that stops on one stops.
        let left = sd_state(state.packed_a) == STATE_ESCAPE && !key.stop_on_escape;
        let stopped = left.then(|| {
            let stopping = MarchKey64 {
                stop_on_escape: true,
                ..key
            };
            super::march::<Rk4>(&out.ic, out.degenerate, &stopping).1
        });
        let ending = Ending {
            state: sd_state(state.packed_a),
            detail: sd_detail(state.packed_a),
            t: *stopped.as_ref().unwrap_or(&times).last().unwrap_or(&0.0),
        };
        Ok((Self::of_states(&times, &path), ending))
    }

    /// The centre of mass position and velocity at sample `i`.
    fn centre(&self, i: usize) -> ([f64; 2], [f64; 2]) {
        let mut c = [0.0; 2];
        let mut u = [0.0; 2];
        for b in 0..3 {
            for k in 0..2 {
                c[k] += self.m[b] * self.r[i][b][k];
                u[k] += self.m[b] * self.v[i][b][k];
            }
        }
        (c, u)
    }

    /// `E` and `I = Σ m|r|²` at sample 0, about the centre of mass, `G = 1`.
    pub fn energy_and_inertia(&self) -> (f64, f64) {
        let (c, u) = self.centre(0);
        let rel = |b: usize| {
            let r = [self.r[0][b][0] - c[0], self.r[0][b][1] - c[1]];
            let v = [self.v[0][b][0] - u[0], self.v[0][b][1] - u[1]];
            (r, v)
        };
        let mut kinetic = 0.0;
        let mut inertia = 0.0;
        for b in 0..3 {
            let (r, v) = rel(b);
            kinetic += 0.5 * self.m[b] * (v[0] * v[0] + v[1] * v[1]);
            inertia += self.m[b] * (r[0] * r[0] + r[1] * r[1]);
        }
        let mut potential = 0.0;
        for (i, j) in [(0, 1), (0, 2), (1, 2)] {
            let d = libm::hypot(
                self.r[0][i][0] - self.r[0][j][0],
                self.r[0][i][1] - self.r[0][j][1],
            );
            potential -= self.m[i] * self.m[j] / d;
        }
        (kinetic + potential, inertia)
    }

    /// The state at time `t`, linearly interpolated between the two samples around it.
    fn state_at(&self, t: f64, hint: &mut usize) -> ([[f64; 2]; 3], [[f64; 2]; 3]) {
        let n = self.t.len();
        if n == 1 || t <= self.t[0] {
            return (self.r[0], self.v[0]);
        }
        if t >= self.t[n - 1] {
            return (self.r[n - 1], self.v[n - 1]);
        }
        while *hint + 2 < n && self.t[*hint + 1] < t {
            *hint += 1;
        }
        while *hint > 0 && self.t[*hint] > t {
            *hint -= 1;
        }
        let i = *hint;
        let span = self.t[i + 1] - self.t[i];
        let u = if span > 0.0 {
            (t - self.t[i]) / span
        } else {
            0.0
        };
        let lerp = |a: &[[f64; 2]; 3], b: &[[f64; 2]; 3]| {
            core::array::from_fn(|k| {
                [
                    a[k][0] + u * (b[k][0] - a[k][0]),
                    a[k][1] + u * (b[k][1] - a[k][1]),
                ]
            })
        };
        (
            lerp(&self.r[i], &self.r[i + 1]),
            lerp(&self.v[i], &self.v[i + 1]),
        )
    }
}

/// The start under the figure point `at`, `(s, t)` in the sim key's window: the field's decode there, at f64.
pub fn start_at(sim: &SimConfig, at: [f64; 2]) -> Result<Start, ComputeError> {
    let refused = |e: crate::field::FieldError| ComputeError(e.to_string());
    let chart = Held::of(sim).map_err(refused)?;
    chart.check_hold(sim.chart.lz_star).map_err(refused)?;
    // Past a repeating axis's first period the field decodes the point it repeats, as here.
    let uv = Repeats::of_sim(sim).reduce(sim.chart.window.at(at[0], at[1]));
    let out = chart.decode(uv, sim).map_err(refused)?;
    Ok(Start::new(&out.ic, out.degenerate))
}

// ---------------------------------------------------------------------------------------------------------------
// Settings
// ---------------------------------------------------------------------------------------------------------------

/// What is heard (§1).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Signal {
    /// `w·e^{iθ}`, `φ` and the rotation `e^{iψ}`: the default, which hears a rotating triangle that holds its shape.
    AnglesRotation,
    /// `w·e^{iθ}` and `φ`.
    AnglesOnly,
    /// `n₁ + i n₂` and `n₃`.
    ShapeVector,
}

/// Left and right (§6).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Channels {
    /// Anticlockwise winding left, clockwise right: the sign of the complex spectrum's frequency.
    Winding,
    /// `θ` (and the rotation) folded left, `φ` right.
    Stereo,
    /// Everything summed in power.
    Mono,
}

/// How the head reads the run (§4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Listen {
    /// The frame at the head while it moves, the whole run as one chord otherwise.
    Follow,
    /// The whole run as one chord.
    WholeRun,
}

/// The window in follow mode (§4).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowKind {
    /// `Fixed` crossing times, centred on the head, shifted inside the run near its ends.
    FixedCentred,
    /// From the start to the head.
    Grows,
    /// The last half of the grown span, never shorter than half a crossing time.
    GrowsLastHalf,
}

/// How loud (§7).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Loudness {
    /// `√min(1, rms/0.1)`, clamped.
    Follows,
    /// 1, clamped.
    Normalised,
}

/// Listen's settings, defaults per §1 to §7. A `Default` and no `const`s: these are user choices, not physics.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    pub signal: Signal,
    pub channels: Channels,
    pub listen: Listen,
    pub window: WindowKind,
    pub loudness: Loudness,
    /// `Voices`, 1 to 32.
    pub voices: usize,
    /// `Fixed`, in crossing times, 1 to 30 in steps of 0.5.
    pub fixed: f64,
    /// The reference pitch for `1/t_c`: 110, 220 or 440 Hz.
    pub f_ref: f64,
    /// Fit to hearing: shift by whole octaves into 110–880 Hz.
    pub fit: bool,
    /// The level's floor and ceiling, 0 to 1.
    pub min_level: f64,
    pub max_level: f64,
    /// The spectrum sizes: `n` samples, zero-padded to `nf`, for the analysis shown and for each follow frame.
    pub n: usize,
    pub nf: usize,
    pub n_frame: usize,
    pub nf_frame: usize,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            signal: Signal::AnglesRotation,
            channels: Channels::Winding,
            listen: Listen::Follow,
            window: WindowKind::FixedCentred,
            loudness: Loudness::Follows,
            voices: 16,
            fixed: 6.0,
            f_ref: 220.0,
            fit: true,
            min_level: 0.15,
            max_level: 1.0,
            n: 4096,
            nf: 8192,
            n_frame: 1024,
            nf_frame: 2048,
        }
    }
}

/// The shape rms below which a system does not move: `10 × max(4.9e-8, L₆₀)`, `L₆₀` the largest shape rms of Lagrange
/// rotating under *Angles only* over `t ≤ 60` (§7).
pub fn rms_floor() -> f64 {
    10.0 * f64::max(4.9e-8, 5.89e-7)
}

/// Lines are voiced strictly between these, in Hz.
pub fn audible() -> (f64, f64) {
    (30.0, 6000.0)
}

// ---------------------------------------------------------------------------------------------------------------
// The signal (§1)
// ---------------------------------------------------------------------------------------------------------------

/// One sample's signal: the complex channel A, the real channel B, the rotation R, and the angles.
#[derive(Clone, Copy, Debug, Default)]
pub struct Sig {
    pub a: [f64; 2],
    pub b: f64,
    pub rot: [f64; 2],
    pub theta: f64,
    pub phi: f64,
    pub psi: f64,
    /// The pole weight, 1 where `θ` is defined.
    pub w: f64,
}

/// The shape vector and the rotation of a state, with no canonical frame (§1).
pub fn signal_of(m: &[f64; 3], r: &[[f64; 2]; 3], signal: Signal) -> Sig {
    let m01 = m[0] + m[1];
    let mu_rho = m[0] * m[1] / m01;
    let mu_lambda = m[2] * m01;
    let rho = [r[1][0] - r[0][0], r[1][1] - r[0][1]];
    let lam = [
        r[2][0] - (m[0] * r[0][0] + m[1] * r[1][0]) / m01,
        r[2][1] - (m[0] * r[0][1] + m[1] * r[1][1]) / m01,
    ];
    let (sr, sl) = (libm::sqrt(mu_rho), libm::sqrt(mu_lambda));
    let rt = [sr * rho[0], sr * rho[1]];
    let lt = [sl * lam[0], sl * lam[1]];
    let a2 = rt[0] * rt[0] + rt[1] * rt[1];
    let b2 = lt[0] * lt[0] + lt[1] * lt[1];
    let i = a2 + b2;
    if i <= 0.0 {
        return Sig::default();
    }
    let n1 = (a2 - b2) / i;
    let n2 = 2.0 * (rt[0] * lt[0] + rt[1] * lt[1]) / i;
    let n3 = 2.0 * (rt[0] * lt[1] - rt[1] * lt[0]) / i;
    let theta = libm::atan2(n2, n1);
    let phi = libm::acos(n3.clamp(-1.0, 1.0));
    let rn = libm::hypot(rho[0], rho[1]);
    let rot = if rn > 0.0 {
        [rho[0] / rn, rho[1] / rn]
    } else {
        rho
    };
    let psi = libm::atan2(rot[1], rot[0]);
    let sin_phi = libm::sin(phi);
    match signal {
        Signal::ShapeVector => Sig {
            a: [n1, n2],
            b: n3,
            rot,
            theta,
            phi,
            psi,
            w: sin_phi,
        },
        Signal::AnglesRotation | Signal::AnglesOnly => {
            let w = (sin_phi / 0.1).min(1.0);
            Sig {
                a: [w * libm::cos(theta), w * libm::sin(theta)],
                b: phi,
                rot,
                theta,
                phi,
                psi,
                w,
            }
        }
    }
}

/// The signal at `n` uniform times over `[t0, t1]`, each from the state linearly interpolated at its time (§2).
pub fn series(run: &Run, t0: f64, t1: f64, n: usize, signal: Signal) -> Vec<Sig> {
    let mut hint = 0;
    (0..n)
        .map(|k| {
            let t = t0 + (t1 - t0) * k as f64 / (n - 1) as f64;
            let (r, _) = run.state_at(t, &mut hint);
            signal_of(&run.m, &r, signal)
        })
        .collect()
}

// ---------------------------------------------------------------------------------------------------------------
// The spectrum (§2)
// ---------------------------------------------------------------------------------------------------------------

/// The radix-2 FFT of one size, `X[k] = Σ x_n e^{−2πi kn/N}`, its twiddles worked out once: a run is hundreds of
/// frames of the same size.
pub struct Fft {
    n: usize,
    /// Each pass's `(sin, cos)`, the passes of 2, 4, …, `n` points one after the other.
    twiddles: Vec<(f64, f64)>,
}

impl Fft {
    /// The transform of `n` points, a power of two.
    pub fn new(n: usize) -> Self {
        assert!(n.is_power_of_two());
        let mut twiddles = Vec::with_capacity(n);
        let mut len = 2;
        while len <= n {
            let ang = -2.0 * core::f64::consts::PI / len as f64;
            twiddles.extend(
                (0..len / 2).map(|k| (libm::sin(ang * k as f64), libm::cos(ang * k as f64))),
            );
            len <<= 1;
        }
        Self { n, twiddles }
    }

    /// Transforms `re + i im` in place.
    pub fn run(&self, re: &mut [f64], im: &mut [f64]) {
        let n = self.n;
        assert!(re.len() == n && im.len() == n);
        let mut j = 0;
        for i in 1..n {
            let mut bit = n >> 1;
            while j & bit != 0 {
                j ^= bit;
                bit >>= 1;
            }
            j |= bit;
            if i < j {
                re.swap(i, j);
                im.swap(i, j);
            }
        }
        let mut half = 1;
        while half < n {
            // The passes before this one have 1 + 2 + … + half/2 = half − 1 twiddles.
            let pass = &self.twiddles[half - 1..2 * half - 1];
            for start in (0..n).step_by(2 * half) {
                for (k, &(s, c)) in pass.iter().enumerate() {
                    let (a, b) = (start + k, start + k + half);
                    let tr = re[b] * c - im[b] * s;
                    let ti = re[b] * s + im[b] * c;
                    re[b] = re[a] - tr;
                    im[b] = im[a] - ti;
                    re[a] += tr;
                    im[a] += ti;
                }
            }
            half *= 2;
        }
    }
}

/// [`Fft`] of the length of `re`, once.
pub fn fft(re: &mut [f64], im: &mut [f64]) {
    Fft::new(re.len()).run(re, im);
}

/// The complex series `x` less its mean, Hann-windowed, zero-padded to the size of `fft` and transformed.
fn transform(x: &[[f64; 2]], fft: &Fft) -> (Vec<f64>, Vec<f64>) {
    let n = x.len();
    let mean = x.iter().fold([0.0; 2], |a, v| [a[0] + v[0], a[1] + v[1]]);
    let mean = [mean[0] / n as f64, mean[1] / n as f64];
    let mut re = vec![0.0; fft.n];
    let mut im = vec![0.0; fft.n];
    for (i, v) in x.iter().enumerate() {
        let hann = 0.5 - 0.5 * libm::cos(2.0 * core::f64::consts::PI * i as f64 / (n - 1) as f64);
        re[i] = (v[0] - mean[0]) * hann;
        im[i] = (v[1] - mean[1]) * hann;
    }
    fft.run(&mut re, &mut im);
    (re, im)
}

/// A window's spectrum: the channel magnitudes over bins `0 … nf/2 − 1`, each bin `df` cycles per unit time.
#[derive(Clone, Debug, PartialEq)]
pub struct Spectrum {
    /// The window's length `D`.
    pub d: f64,
    /// The bin spacing, `(N − 1)/(D·NF)`.
    pub df: f64,
    /// Anticlockwise (positive frequency) magnitude, the rotation summed in power under the default signal.
    pub pos: Vec<f64>,
    /// Clockwise (negative frequency) magnitude.
    pub neg: Vec<f64>,
    /// `hypot(pos, neg)`.
    pub fold: Vec<f64>,
    /// `φ`'s real magnitude.
    pub b: Vec<f64>,
    /// `hypot(fold, b)`.
    pub mono: Vec<f64>,
}

impl Spectrum {
    /// The spectrum of `[t0, t1]` at `n` samples zero-padded to `nf`; `None` where the window has no length.
    pub fn of(
        run: &Run,
        t0: f64,
        t1: f64,
        n: usize,
        nf: usize,
        signal: Signal,
    ) -> Option<(Self, Rms)> {
        Self::with(run, t0, t1, n, &Fft::new(nf), signal)
    }

    /// [`Spectrum::of`] by a transform the caller keeps.
    fn with(
        run: &Run,
        t0: f64,
        t1: f64,
        n: usize,
        fft: &Fft,
        signal: Signal,
    ) -> Option<(Self, Rms)> {
        let nf = fft.n;
        let d = t1 - t0;
        if !(d > 0.0) {
            return None;
        }
        let s = series(run, t0, t1, n, signal);
        let rms = Rms::of(&s, signal);
        let len = nf / 2;
        let a: Vec<[f64; 2]> = s.iter().map(|v| v.a).collect();
        let (re, im) = transform(&a, fft);
        let mut pos: Vec<f64> = (0..len).map(|k| libm::hypot(re[k], im[k])).collect();
        let mut neg: Vec<f64> = (0..len)
            .map(|k| {
                let j = (nf - k) % nf;
                libm::hypot(re[j], im[j])
            })
            .collect();
        neg[0] = pos[0];
        if signal == Signal::AnglesRotation {
            let rot: Vec<[f64; 2]> = s.iter().map(|v| v.rot).collect();
            let (rr, ri) = transform(&rot, fft);
            for k in 0..len {
                let j = (nf - k) % nf;
                pos[k] = libm::hypot(pos[k], libm::hypot(rr[k], ri[k]));
                neg[k] = libm::hypot(neg[k], libm::hypot(rr[j], ri[j]));
            }
            neg[0] = pos[0];
        }
        let bs: Vec<[f64; 2]> = s.iter().map(|v| [v.b, 0.0]).collect();
        let (br, bi) = transform(&bs, fft);
        let b: Vec<f64> = (0..len).map(|k| libm::hypot(br[k], bi[k])).collect();
        let fold: Vec<f64> = (0..len).map(|k| libm::hypot(pos[k], neg[k])).collect();
        let mono: Vec<f64> = (0..len).map(|k| libm::hypot(fold[k], b[k])).collect();
        Some((
            Spectrum {
                d,
                df: (n - 1) as f64 / (d * nf as f64),
                pos,
                neg,
                fold,
                b,
                mono,
            },
            rms,
        ))
    }

    /// The first bin peaks are taken from: below 1.5 periods per window the line is not a line.
    pub fn k0(&self) -> usize {
        usize::max(2, libm::ceil(1.5 / (self.d * self.df)) as usize)
    }

    /// The largest magnitude of `m` from bin `k0`.
    pub fn max_above(&self, m: &[f64]) -> f64 {
        m.iter().skip(self.k0()).copied().fold(0.0, f64::max)
    }

    /// The peaks of `m`, refined, the top `k` by weight; `reference` raises the scale they share.
    pub fn peaks(&self, m: &[f64], k: usize, reference: Option<f64>) -> Vec<Peak> {
        let k0 = self.k0();
        let mx = f64::max(self.max_above(m), reference.unwrap_or(0.0));
        let mut out = Vec::new();
        if !(mx > 0.0) {
            return out;
        }
        for i in k0..m.len().saturating_sub(1) {
            if m[i] > m[i - 1] && m[i] >= m[i + 1] && m[i] > 0.01 * mx {
                let (a, b, c) = (m[i - 1], m[i], m[i + 1]);
                let den = a - 2.0 * b + c;
                let d = 0.5 * (a - c) / if den == 0.0 { 1.0 } else { den };
                out.push(Peak {
                    f: (i as f64 + d) * self.df,
                    weight: b / mx,
                    bin: i,
                });
            }
        }
        out.sort_by(|p, q| q.weight.total_cmp(&p.weight));
        out.truncate(k);
        out
    }

    /// The entropy of the mono magnitude: 0 for a pure line, 1 for white noise.
    pub fn entropy(&self) -> f64 {
        let power: f64 = self.mono.iter().skip(1).map(|x| x * x).sum();
        if !(power > 0.0) {
            return 0.0;
        }
        let h: f64 = self
            .mono
            .iter()
            .skip(1)
            .map(|x| {
                let p = x * x / power;
                if p > 0.0 {
                    -p * libm::log(p)
                } else {
                    0.0
                }
            })
            .sum();
        h / libm::log((self.mono.len() - 1) as f64)
    }
}

/// A spectral peak: its frequency in cycles per unit time, its weight against the scale, and its bin.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Peak {
    pub f: f64,
    pub weight: f64,
    pub bin: usize,
}

/// The population deviations of a window's signals (§7).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rms {
    /// The shape's rms: the movement.
    pub shape: f64,
}

fn deviation(x: impl Iterator<Item = f64> + Clone) -> f64 {
    let n = x.clone().count() as f64;
    let mean = x.clone().sum::<f64>() / n;
    libm::sqrt(x.map(|v| (v - mean) * (v - mean)).sum::<f64>() / n)
}

impl Rms {
    fn of(s: &[Sig], signal: Signal) -> Self {
        let re = deviation(s.iter().map(|v| v.a[0]));
        let im = deviation(s.iter().map(|v| v.a[1]));
        let b = deviation(s.iter().map(|v| v.b));
        let b = if signal == Signal::ShapeVector {
            b
        } else {
            b / core::f64::consts::PI
        };
        let mut shape = libm::hypot(libm::hypot(re, im), b);
        if signal == Signal::AnglesRotation {
            let rot = libm::hypot(
                deviation(s.iter().map(|v| v.rot[0])),
                deviation(s.iter().map(|v| v.rot[1])),
            );
            shape = libm::hypot(shape, rot);
        }
        Rms { shape }
    }

    /// The level: 0 below the floor, then the loudness mode's, clamped.
    pub fn level(&self, s: &Settings) -> f64 {
        self.level_with(rms_floor(), s)
    }

    /// [`Rms::level`] against the floor `floor`.
    pub fn level_with(&self, floor: f64, s: &Settings) -> f64 {
        if !(self.shape > floor) {
            return 0.0;
        }
        let raw = match s.loudness {
            Loudness::Follows => libm::sqrt((self.shape / 0.1).min(1.0)),
            Loudness::Normalised => 1.0,
        };
        raw.clamp(s.min_level, s.max_level)
    }
}

/// The nearest just interval of the ratio of two lines, halved below 4, named within ±25 cents (§2).
pub fn interval(f_a: f64, f_b: f64) -> Option<&'static str> {
    let (lo, hi) = (f_a.min(f_b), f_a.max(f_b));
    if !(lo > 0.0) {
        return None;
    }
    let mut r = hi / lo;
    while r >= 4.0 {
        r /= 2.0;
    }
    let named: [(f64, f64, &'static str); 13] = [
        (1.0, 1.0, "unison"),
        (2.0, 1.0, "octave"),
        (3.0, 2.0, "fifth"),
        (4.0, 3.0, "fourth"),
        (5.0, 4.0, "major third"),
        (6.0, 5.0, "minor third"),
        (5.0, 3.0, "major sixth"),
        (8.0, 5.0, "minor sixth"),
        (9.0, 8.0, "whole tone"),
        (7.0, 4.0, "harmonic seventh"),
        (3.0, 1.0, "twelfth"),
        (5.0, 2.0, "major tenth"),
        (7.0, 5.0, "tritone"),
    ];
    named
        .iter()
        .map(|&(p, q, name)| (cents(r / (p / q)).abs(), name))
        .filter(|&(c, _)| c <= 25.0)
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, name)| name)
}

/// `1200 log₂ x`.
pub fn cents(x: f64) -> f64 {
    1200.0 * libm::log2(x)
}

// ---------------------------------------------------------------------------------------------------------------
// Mean rates: no run is too short to hear (§2)
// ---------------------------------------------------------------------------------------------------------------

/// A mean rate: cycles per unit time, its weight and its pan.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rate {
    pub f: f64,
    pub weight: f64,
    pub pan: f64,
}

fn wrap(x: f64) -> f64 {
    let tau = 2.0 * core::f64::consts::PI;
    let y = x - tau * libm::round(x / tau);
    if y <= -core::f64::consts::PI {
        y + tau
    } else {
        y
    }
}

/// The mean rates of the signal samples `s` over a window of length `d`: `θ`'s winding, `ψ`'s, both signed, and `φ`'s,
/// unsigned. A rate with `|f|·d ≤ drop` is dropped; played at `max(0.3, |f|/f_max)`, `θ`, `ψ` panned `−0.8·sign(f)`.
fn mean_rates(s: &[Sig], d: f64, signal: Signal, drop: f64) -> Vec<Rate> {
    let tau = 2.0 * core::f64::consts::PI;
    let (mut th, mut ps, mut ph) = (0.0, 0.0, 0.0);
    for w in s.windows(2) {
        th += wrap(w[1].theta - w[0].theta) * 0.5 * (w[0].w + w[1].w);
        ps += wrap(w[1].psi - w[0].psi);
        ph += (w[1].phi - w[0].phi).abs();
    }
    let mut rates = vec![(th / (tau * d), true), (ph / (tau * d), false)];
    if signal == Signal::AnglesRotation {
        rates.push((ps / (tau * d), true));
    }
    rates.retain(|&(f, _)| f.abs() * d > drop && f != 0.0);
    let f_max = rates.iter().map(|&(f, _)| f.abs()).fold(0.0, f64::max);
    rates
        .into_iter()
        .map(|(f, signed)| Rate {
            f,
            weight: f64::max(0.3, f.abs() / f_max),
            pan: if signed { -0.8 * f.signum() } else { 0.0 },
        })
        .collect()
}

// ---------------------------------------------------------------------------------------------------------------
// Pitch (§3)
// ---------------------------------------------------------------------------------------------------------------

/// Which energy branch `t_c` came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Branch {
    /// `E < 0`: `(2|E|)^{−3/2}`.
    Bound,
    /// `E ≥ 0`: `I^{3/4}`.
    Unbound,
}

/// The crossing time, `G = 1`, total mass 1.
pub fn crossing_time(run: &Run) -> (f64, Branch) {
    let (e, i) = run.energy_and_inertia();
    if e < 0.0 {
        (libm::pow(2.0 * -e, -1.5), Branch::Bound)
    } else {
        (libm::pow(i, 0.75), Branch::Unbound)
    }
}

/// Hz of a line `f`: `f · t_c · f_ref · 2^shift`.
pub fn hz(f: f64, t_c: f64, f_ref: f64, shift: i32) -> f64 {
    f * t_c * f_ref * libm::exp2(f64::from(shift))
}

/// The whole number of octaves putting `hz0` (the line at shift 0) into 110–880 Hz: down while above 880, up while
/// below 110. No cap: a bound run with small `|E|` is still brought into hearing.
pub fn fit_shift(hz0: f64) -> i32 {
    if !(hz0 > 0.0 && hz0.is_finite()) {
        return 0;
    }
    let mut shift = 0;
    let mut h = hz0;
    while h > 880.0 {
        h *= 0.5;
        shift -= 1;
    }
    while h < 110.0 {
        h *= 2.0;
        shift += 1;
    }
    shift
}

// ---------------------------------------------------------------------------------------------------------------
// The analysis of one window, and what is voiced
// ---------------------------------------------------------------------------------------------------------------

/// A voiced line: its pitch in Hz, its weight against its set, its pan in `[−1, 1]`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Line {
    pub hz: f64,
    pub weight: f64,
    pub pan: f64,
}

/// A spectrum's magnitudes, for drawing: bin `k` is the frequency `k·df`, cycles per unit time.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Magnitudes {
    pub df: f64,
    pub left: Vec<f32>,
    pub right: Vec<f32>,
    pub mono: Vec<f32>,
}

impl Magnitudes {
    fn of(spec: &Spectrum, left: &[f64], right: &[f64]) -> Self {
        let narrow = |v: &[f64]| v.iter().map(|x| *x as f32).collect();
        Magnitudes {
            df: spec.df,
            left: narrow(left),
            right: narrow(right),
            mono: narrow(&spec.mono),
        }
    }

    /// Drops the bins past the frequency `top`, one bin past it kept: a run's frames hold hundreds of spectra, most of
    /// each above hearing.
    fn cut(&mut self, top: f64) {
        let keep = libm::ceil(top / self.df).clamp(0.0, self.mono.len() as f64) as usize + 2;
        for v in [&mut self.left, &mut self.right, &mut self.mono] {
            v.truncate(keep);
            v.shrink_to_fit();
        }
    }
}

/// One window analysed: what was measured, in cycles per unit time, before the pitch is applied.
#[derive(Clone, Debug, PartialEq)]
pub struct Analysis {
    /// The window `[t0, t1]`.
    pub span: [f64; 2],
    /// The mono entropy, 0 where there is no spectrum.
    pub entropy: f64,
    /// The shape's rms.
    pub rms: f64,
    /// The strongest mono line's periods per window, `f·D`.
    pub periods: f64,
    /// The mono peaks, each with its pan `(R − L)/(R + L)` from the bin's `pos` and `neg`.
    pub mono: Vec<(Peak, f64)>,
    /// The left and right channels' peaks per `channels`, on one shared scale; empty in mono.
    pub left: Vec<Peak>,
    pub right: Vec<Peak>,
    /// The mean rates, when no mono peak cleared the cut.
    pub rates: Vec<Rate>,
    /// The spectrum, for drawing, up to the top of hearing; empty where there is none.
    pub magnitudes: Magnitudes,
}

impl Analysis {
    /// `[t0, t1]` analysed at `n` samples zero-padded to the size of `fft`; a window with no length is a rate-only analysis.
    fn of(run: &Run, [t0, t1]: [f64; 2], n: usize, fft: &Fft, s: &Settings) -> Self {
        let span = [t0, t1];
        let end = run.t_end();
        let short = end <= 1e-6 || run.t.len() < 3;
        if short || !(t1 - t0 > 0.0) {
            // No spectrum: the rates of the samples there are, dropped only when exactly 0.
            let idx: Vec<usize> = (0..run.t.len()).collect();
            let sig: Vec<Sig> = idx
                .iter()
                .map(|&i| signal_of(&run.m, &run.r[i], s.signal))
                .collect();
            let d = if short { end } else { t1 - t0 };
            let rates = if d > 0.0 && sig.len() >= 2 {
                mean_rates(&sig, d, s.signal, 0.0)
            } else {
                Vec::new()
            };
            let rms = if sig.len() > 1 {
                Rms::of(&sig, s.signal).shape
            } else {
                0.0
            };
            return Analysis {
                span,
                entropy: 0.0,
                rms,
                periods: 0.0,
                mono: Vec::new(),
                left: Vec::new(),
                right: Vec::new(),
                rates,
                magnitudes: Magnitudes::default(),
            };
        }
        let (spec, rms) =
            Spectrum::with(run, t0, t1, n, fft, s.signal).expect("a window with length");
        let mono_peaks = spec.peaks(&spec.mono, s.voices, None);
        let pan_at = |bin: usize| {
            let (l, r) = (spec.pos[bin], spec.neg[bin]);
            let sum = r + l;
            (r - l) / if sum > 0.0 { sum } else { 1.0 }
        };
        let mono: Vec<(Peak, f64)> = mono_peaks.iter().map(|&p| (p, pan_at(p.bin))).collect();
        let (lm, rm) = match s.channels {
            Channels::Winding => (&spec.pos, &spec.neg),
            Channels::Stereo => (&spec.fold, &spec.b),
            Channels::Mono => (&spec.mono, &spec.mono),
        };
        let shared = f64::max(spec.max_above(lm), spec.max_above(rm));
        let (left, right) = if s.channels == Channels::Mono {
            (Vec::new(), Vec::new())
        } else {
            (
                spec.peaks(lm, s.voices, Some(shared)),
                spec.peaks(rm, s.voices, Some(shared)),
            )
        };
        let magnitudes = Magnitudes::of(&spec, lm, rm);
        let periods = mono.first().map_or(0.0, |(p, _)| p.f * spec.d);
        let rates = if mono.is_empty() {
            let sig = series(run, t0, t1, n, s.signal);
            mean_rates(&sig, t1 - t0, s.signal, 1e-6)
        } else {
            Vec::new()
        };
        Analysis {
            span,
            entropy: spec.entropy(),
            rms: rms.shape,
            periods,
            mono,
            left,
            right,
            rates,
            magnitudes,
        }
    }

    /// The strongest line's frequency, cycles per unit time: the mono peak, else the strongest rate.
    pub fn strongest(&self) -> Option<f64> {
        match self.mono.first() {
            Some((p, _)) => Some(p.f),
            None => self
                .rates
                .iter()
                .max_by(|a, b| a.weight.total_cmp(&b.weight))
                .map(|r| r.f.abs()),
        }
    }

    /// The two strongest mono peaks' named interval.
    pub fn named_interval(&self) -> Option<&'static str> {
        match (self.mono.first(), self.mono.get(1)) {
            (Some((a, _)), Some((b, _))) => interval(a.f, b.f),
            _ => None,
        }
    }
}

/// The pitch mapping of a run (§3): the crossing time, its branch, and the octave shift, chosen once from the whole run.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pitch {
    pub t_c: f64,
    pub branch: Branch,
    pub shift: i32,
    pub f_ref: f64,
}

impl Pitch {
    /// Hz of a line in cycles per unit time.
    pub fn hz(&self, f: f64) -> f64 {
        hz(f, self.t_c, self.f_ref, self.shift)
    }

    /// The frequency heard at `hz`, cycles per unit time: [`Pitch::hz`] undone.
    pub fn frequency(&self, hz: f64) -> f64 {
        hz / self.hz(1.0)
    }
}

/// Everything Listen derives from one run at its settings: the whole-run analysis, the pitch, the frames.
#[derive(Clone, Debug, PartialEq)]
pub struct Listening {
    pub settings: Settings,
    pub pitch: Pitch,
    /// The whole run at `n`, `nf`.
    pub whole: Analysis,
    /// The follow track's frames: their head times and analyses.
    pub frames: Vec<(f64, Analysis)>,
    /// The run's end.
    pub t_end: f64,
    /// The largest shape rms over every frame and the whole run.
    pub max_rms: f64,
}

/// What sounds: the voiced lines and the level they play at.
#[derive(Clone, Debug, PartialEq)]
pub struct Sound {
    pub lines: Vec<Line>,
    pub level: f64,
    pub entropy: f64,
}

impl Sound {
    fn silent() -> Self {
        Sound {
            lines: Vec::new(),
            level: 0.0,
            entropy: 0.0,
        }
    }
}

/// [`Listening::of`] a frame at a time, for a caller that has only part of a frame of its own to give it.
pub struct Analyser {
    listening: Listening,
    hop: f64,
    fft: Fft,
}

impl Analyser {
    /// The whole run analysed and the pitch chosen, no follow frame yet.
    pub fn new(run: &Run, s: &Settings) -> Self {
        let t_end = run.t_end();
        let (t_c, branch) = crossing_time(run);
        let mut whole = Analysis::of(run, [0.0, t_end], s.n, &Fft::new(s.nf), s);
        let shift = if s.fit {
            whole
                .strongest()
                .map_or(0, |f| fit_shift(hz(f, t_c, s.f_ref, 0)))
        } else {
            0
        };
        let pitch = Pitch {
            t_c,
            branch,
            shift,
            f_ref: s.f_ref,
        };
        whole.magnitudes.cut(pitch.frequency(audible().1));
        let w = f64::min(s.fixed * t_c, t_end);
        Self {
            hop: f64::min(t_end / 8.0, f64::max(w / 16.0, t_end / 900.0)),
            fft: Fft::new(s.nf_frame),
            listening: Listening {
                settings: *s,
                pitch,
                max_rms: whole.rms,
                whole,
                frames: Vec::new(),
                t_end,
            },
        }
    }

    /// Analyses the next follow frame of `run`, the run it was begun on; whether there was one.
    pub fn frame(&mut self, run: &Run) -> bool {
        let l = &mut self.listening;
        let t = l.frames.len() as f64 * self.hop;
        if !(self.hop > 0.0 && t <= l.t_end) {
            return false;
        }
        let s = &l.settings;
        let window = Listening::window(l.t_end, l.pitch.t_c, t, s);
        let mut a = Analysis::of(run, window, s.n_frame, &self.fft, s);
        a.magnitudes.cut(l.pitch.frequency(audible().1));
        l.max_rms = l.max_rms.max(a.rms);
        l.frames.push((t, a));
        true
    }

    /// The analysis, with the frames there are.
    pub fn finish(self) -> Listening {
        self.listening
    }
}

impl Listening {
    /// The window of the head at `t` (§4).
    pub fn window(run_end: f64, t_c: f64, t: f64, s: &Settings) -> [f64; 2] {
        let w = f64::min(s.fixed * t_c, run_end);
        let t1 = run_end.min(t.max(run_end.min(0.5 * t_c)));
        match s.window {
            WindowKind::FixedCentred => {
                let t0 = f64::max(0.0, f64::min(run_end - w, t - 0.5 * w));
                [t0, t0 + w]
            }
            WindowKind::Grows => [0.0, t1],
            WindowKind::GrowsLastHalf => {
                let wp = f64::max(t1.min(0.5 * t_c), 0.5 * t1);
                [t1 - wp, t1]
            }
        }
    }

    /// Reads `run` under `s`: the whole-run analysis, the pitch and every follow frame.
    pub fn of(run: &Run, s: &Settings) -> Self {
        let mut analyser = Analyser::new(run, s);
        while analyser.frame(run) {}
        analyser.finish()
    }

    fn audible(&self, hz: f64) -> bool {
        let (lo, hi) = audible();
        hz > lo && hz < hi
    }

    /// The whole run as one chord (§5): one voice per peak between 30 Hz and 6 kHz, the left's at pan −0.9, the right's
    /// at +0.9, in mono at 0; each at `0.22·a/Σa` of its ear's, ×1.3 in stereo.
    pub fn chord(&self) -> Sound {
        let s = &self.settings;
        let a = &self.whole;
        let stereo = s.channels != Channels::Mono;
        let peaks =
            |of: &[Peak]| -> Vec<(f64, f64)> { of.iter().map(|p| (p.f, p.weight)).collect() };
        let rates = |of: &dyn Fn(&Rate) -> bool| -> Vec<(f64, f64)> {
            let of = a.rates.iter().filter(|r| of(r));
            of.map(|r| (r.f.abs(), r.weight)).collect()
        };
        // Each ear is a set of its own, weighed by itself.
        let sets: Vec<(f64, Vec<(f64, f64)>)> = match (stereo, a.rates.is_empty()) {
            (true, true) => vec![(-0.9, peaks(&a.left)), (0.9, peaks(&a.right))],
            (true, false) => {
                let mut left = rates(&|r| r.pan <= 0.01);
                if left.is_empty() {
                    left = rates(&|_| true);
                }
                vec![(-0.9, left), (0.9, rates(&|r| r.pan > 0.01))]
            }
            (false, true) => {
                let mono = a.mono.iter().map(|(p, _)| (p.f, p.weight));
                vec![(0.0, mono.collect())]
            }
            (false, false) => vec![(0.0, rates(&|_| true))],
        };
        let gain = if stereo { 1.3 } else { 1.0 };
        let mut lines: Vec<Line> = Vec::new();
        for (pan, set) in sets {
            let heard: Vec<(f64, f64)> = set
                .into_iter()
                .map(|(f, weight)| (self.pitch.hz(f), weight))
                .filter(|(hz, _)| self.audible(*hz))
                .collect();
            let sum: f64 = heard.iter().map(|l| l.1).sum();
            lines.extend(heard.into_iter().map(|(hz, weight)| Line {
                hz,
                weight: 0.22 * weight / sum * gain,
                pan,
            }));
        }
        let rms = Rms { shape: a.rms };
        Sound {
            lines,
            level: rms.level(s),
            entropy: a.entropy,
        }
    }

    /// The sound at the head's time `t` in follow mode: the last frame at or before it, the first before the first;
    /// silence past the run's end (§4).
    pub fn head(&self, t: f64) -> Sound {
        if !(t <= self.t_end) || self.frames.is_empty() {
            return Sound::silent();
        }
        let i = self
            .frames
            .partition_point(|(ft, _)| *ft <= t)
            .saturating_sub(1);
        let (_, a) = &self.frames[i];
        let stereo = self.settings.channels != Channels::Mono;
        let mut lines: Vec<Line> = Vec::new();
        if a.mono.is_empty() {
            for r in &a.rates {
                lines.push(Line {
                    hz: self.pitch.hz(r.f.abs()),
                    weight: r.weight,
                    pan: if stereo { 0.9 * r.pan } else { 0.0 },
                });
            }
        } else {
            for (p, pan) in &a.mono {
                lines.push(Line {
                    hz: self.pitch.hz(p.f),
                    weight: p.weight,
                    pan: if stereo { 0.9 * pan } else { 0.0 },
                });
            }
        }
        lines.retain(|l| self.audible(l.hz));
        let sum: f64 = lines.iter().map(|l| l.weight).sum();
        for l in &mut lines {
            l.weight = 0.22 * l.weight / sum;
        }
        let rms = Rms { shape: a.rms };
        Sound {
            lines,
            level: rms.level(&self.settings),
            entropy: a.entropy,
        }
    }

    /// What the head hears: the frame at `t` while following and the head moves, the whole run otherwise.
    pub fn sound(&self, t: Option<f64>) -> Sound {
        match (self.settings.listen, t) {
            (Listen::Follow, Some(t)) => self.head(t),
            _ => self.chord(),
        }
    }
}

// ---------------------------------------------------------------------------------------------------------------
// §9's effect inputs
// ---------------------------------------------------------------------------------------------------------------

/// The four scale-free inputs of the effects (§9).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EffectInputs {
    /// The spread `R/R₀`.
    pub spread: f64,
    /// The expansion rate `Ṙ·t_c/R`.
    pub doppler: f64,
    /// The spectral entropy.
    pub entropy: f64,
    /// The angular momentum `√(L_z²·|E|)`.
    pub width: f64,
}

impl Run {
    /// `R = √I` and `L_z`, both about the centre of mass, at sample `i`.
    fn radius_and_lz(&self, i: usize) -> (f64, f64) {
        let (c, u) = self.centre(i);
        let (mut inertia, mut lz) = (0.0, 0.0);
        for b in 0..3 {
            let r = [self.r[i][b][0] - c[0], self.r[i][b][1] - c[1]];
            let v = [self.v[i][b][0] - u[0], self.v[i][b][1] - u[1]];
            inertia += self.m[b] * (r[0] * r[0] + r[1] * r[1]);
            lz += self.m[b] * (r[0] * v[1] - r[1] * v[0]);
        }
        (libm::sqrt(inertia), lz)
    }
}

/// What the effects read, along a run.
#[derive(Clone, Debug, PartialEq)]
pub struct EffectTrack {
    t_c: f64,
    energy: f64,
    /// The sample times, and `R` and `L_z` at each.
    t: Vec<f64>,
    at: Vec<(f64, f64)>,
    /// Their means.
    mean: (f64, f64),
}

impl EffectTrack {
    pub fn of(run: &Run, t_c: f64) -> Self {
        let n = run.t.len();
        let at: Vec<(f64, f64)> = (0..n).map(|i| run.radius_and_lz(i)).collect();
        let sum = |of: fn(&(f64, f64)) -> f64| at.iter().map(of).sum::<f64>() / n as f64;
        EffectTrack {
            mean: (sum(|x| x.0), sum(|x| x.1)),
            t_c,
            energy: run.energy_and_inertia().0,
            t: run.t.clone(),
            at,
        }
    }

    /// The effect inputs at the head `t` (the sample at or before it), or, for a chord, `None` for the mean over the
    /// samples with `Ṙ` taken as 0.
    pub fn inputs(&self, entropy: f64, t: Option<f64>) -> EffectInputs {
        let (rl, n) = (&self.at, self.t.len());
        let r0 = if rl[0].0 > 0.0 { rl[0].0 } else { 1.0 };
        let (spread, doppler, lz) = match t {
            Some(t) => {
                let i = self.t.partition_point(|x| *x <= t).saturating_sub(1);
                let (lo, hi) = (i.saturating_sub(1), (i + 1).min(n - 1));
                let rdot = if hi > lo && self.t[hi] > self.t[lo] {
                    (rl[hi].0 - rl[lo].0) / (self.t[hi] - self.t[lo])
                } else {
                    0.0
                };
                (rl[i].0 / r0, rdot * self.t_c / rl[i].0, rl[i].1)
            }
            None => (self.mean.0 / r0, 0.0, self.mean.1),
        };
        EffectInputs {
            spread,
            doppler,
            entropy,
            width: libm::sqrt(lz * lz * self.energy.abs()),
        }
    }
}

/// [`EffectTrack::inputs`] of one moment of `run`.
pub fn effect_inputs(run: &Run, t_c: f64, entropy: f64, t: Option<f64>) -> EffectInputs {
    EffectTrack::of(run, t_c).inputs(entropy, t)
}

// ---------------------------------------------------------------------------------------------------------------
// §9's events, on §11's lane
// ---------------------------------------------------------------------------------------------------------------

/// What happens along a run.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Happening {
    /// The bodies in line, the one between the others (0 to 2).
    Syzygy(u8),
    /// A pair at its closest, nearer than a fifth of the system's spread: 0 for 1–2, 1 for 1–3, 2 for 2–3, and its
    /// depth in `[0, 1]`.
    Close(u8, f64),
}

/// A happening and its time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Event {
    pub t: f64,
    pub what: Happening,
}

/// The syzygies and close approaches of `run`, in time order (§9's table).
pub fn events(run: &Run) -> Vec<Event> {
    events_among(run, 1..run.t.len())
}

/// Those of [`events`] found at the samples `at`, from 1 on, for a caller that has only part of a frame to give it.
pub fn events_among(run: &Run, at: core::ops::Range<usize>) -> Vec<Event> {
    let pairs = [(0, 1), (0, 2), (1, 2)];
    let n = run.t.len();
    let apart = |i: usize, (a, b): (usize, usize)| {
        let r = &run.r[i];
        libm::hypot(r[b][0] - r[a][0], r[b][1] - r[a][1])
    };
    // Twice the triangle's signed area: 0 where the bodies are in line.
    let area = |i: usize| {
        let [a, b, c] = run.r[i];
        (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
    };
    let mut out = Vec::new();
    for i in at {
        let (before, now) = (area(i - 1), area(i));
        // A run that starts in line has not crossed anything yet.
        if (before < 0.0 && now >= 0.0) || (before > 0.0 && now <= 0.0) {
            let u = before / (before - now);
            // In line, the body between the others is the one off the longest side.
            let side = |k: usize| {
                let (a, b) = (apart(i - 1, pairs[k]), apart(i, pairs[k]));
                a + u * (b - a)
            };
            let longest = (0..3)
                .max_by(|&a, &b| side(a).total_cmp(&side(b)))
                .unwrap_or(0);
            out.push(Event {
                t: run.t[i - 1] + u * (run.t[i] - run.t[i - 1]),
                what: Happening::Syzygy(2 - longest as u8),
            });
        }
        if i + 1 < n && run.t[i] < run.t_end() - 1e-6 {
            for (k, pair) in pairs.into_iter().enumerate() {
                let d = apart(i, pair);
                if d < apart(i - 1, pair) && d <= apart(i + 1, pair) {
                    let near = 0.2 * run.radius_and_lz(i).0;
                    if d < near {
                        out.push(Event {
                            t: run.t[i],
                            what: Happening::Close(k as u8, (libm::log10(near / d) / 2.0).min(1.0)),
                        });
                    }
                }
            }
        }
    }
    out
}
