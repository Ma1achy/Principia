//! The Benettin FTLE shadow (dd_integrator §2, §3.4, §3.8; integrator_contract Part 3, Part 5; payload §5): the FTLE
//! tier's co-computation, riding the forward pass beside the sample's own march.
//!
//! **One shadow per sample** (§3.8, verbatim from stability-metrics.md):
//!
//! ```text
//! init: x' = x₀ + δ₀ ;  S = 0
//! every n_renorm steps:  δ⃗ = x' − x ;  δ = ‖δ⃗‖ ;  S += log(δ/δ₀) ;  x' ← x + δ₀·(δ⃗/δ)
//! λ (read at any playhead / termination) = S_final / (step_count · dt_macro),  S_final = S + log(δ_current/δ₀)
//! ```
//!
//! `x` is the sample's phase-space state, the twelve components `(r, p)`, and `δ` the Euclidean norm over them, the
//! read side's `benettin_delta` ([`delta`]). The offset `δ₀` is `‖δ₀‖` times §3.8's fixed direction
//! ([`offset`]): in the positions alone, its components `±½` and 0, so it is exact at either
//! precision and the same on every backend. `‖δ₀‖` and `n_renorm` are the calibration ([`BenettinParams`]);
//! the sim key carries them.
//!
//! **Its own trajectory, its own projection** (§3.4). The shadow is marched by the stepper through
//! its own [`WrapperCadence`]: its own COM projection, its `M` cached from its own masses, its own monitor and its own
//! detector, every `STEP`, so its CoM drift under its own roundoff is removed by its own `R_com`, never by the
//! sample's. It is the one loop's co-march ([`super::march::CoMarch`]; [`march_ftle_with`]): under `none` it is
//! marched after each of the sample's blocks, from the same time to the same time, with the sample's `N_sub`, and it
//! takes no more substeps than the sample took: a block the sample's `done` cut short stops the shadow at the same
//! substep, so `δ` is always read between two
//! states at one time. Taking the sample's `N_sub` makes the two the same discrete map, whose separation the exponent
//! is of. The shadow's detectors only watch: what would be the shadow's
//! terminal neither stops the shadow nor touches the sample, whose own detectors and outcome are its own. A shadow that
//! marches through a close approach can blow up; that is the next note's.
//!
//! **A non-finite sum.** Once the shadow's finalised
//! sum `S + ln(δ/δ₀)` is non-finite, the FTLE is invalid from then on: a non-finite value stays non-finite under the
//! sums and the march, so the mark is derived at write, with no latch. Storage never holds NaN, so the sample's
//! `S` then stores [`s_failed`], `R`'s largest finite value (`f32::MAX`, the generated read side's `S_FAILED_BITS`; at
//! f64, `f64::MAX`), and `r_sh`, `p_sh` the sample's own `r`, `p`: failed-state values, every other field the
//! sample's. A real `S` never reaches it: each renormalisation adds `ln(δ/δ₀)`, and for a finite, nonzero f32 `δ`
//! (from the smallest subnormal, `1.4e-45`, to `f32::MAX`) and `‖δ₀‖` in the calibration's range `[1e-6, 1e-2]`
//! that lies in `[ln(1.4e-45/1e-2), ln(f32::MAX/1e-6)] ≈ [−98.7, 102.5]`; there is at most one per landing and fewer
//! landings than ticks, at most 65535 (`t_end_step` is a u16, payload §2), so `|S| ≤ 65535 · 103 ≈ 6.8e6`, 31 orders below
//! `f32::MAX`. At f64 the same count gives `|S| ≤ 65535 · 760 ≈ 5.0e7` (`ln(f64::MAX) ≈ 709.8`, the smallest
//! subnormal's log `≈ −744.4`), far below `f64::MAX`. Payload §6's `ftle_valid` gains the
//! clause `S ≠ S_FAILED` (compared by its bits), so `ftle` reads NaN and every aggregate drops the sample;
//! payload §5's `S` is the stored sum or the mark. The mark is the smallest that changes no other field: no new field
//! and no new bit, the descriptor's 16 bits being assigned.
//!
//! **Renormalisation** at every `n_renorm`-th landing on the sync grid ([`CoMarch::on_landing`]), counted by an integer
//! counter, so the decision is a comparison of integers (integrator_contract Part 4): `completed_renorms = n_land /
//! n_renorm`, `n_land` the landings `t_end_step` holds, as the read side derives it. `n_renorm = 0` never renormalises, and the read side reads no completed renorm.
//!
//! **Two forms of the held shadow** (payload §8). [`Absolute`] holds `x'` and marches it by the
//! occupant's own `ADVANCE`: the payload's form, `r_sh`, `p_sh`. [`Displacement`] holds `δ⃗ = x' − x` and marches it
//! with the sample by the occupant's joint step ([`Advance::advance_joint`]; dd_integrator §3.8): the sample's
//! macro-step is replayed from its start with `δ⃗` beside it, its `x` bit-identical to the sample's, and `δ⃗` advanced
//! through the same stages, each force difference formed from the stage's pair separations by `D`, (a1)
//! [`Plain`] or (a2) [`CancellationFree`] ([`crate::physics::difference`]); `Displacement` alone, which defaults to `Plain`, is the
//! form outside the measurement. Where the shadow needs absolute positions it reads `x + δ⃗` (§3.8): its projection is its own,
//! the sample's replayed on `x` and the same linear map on `δ⃗` (so `x + δ⃗` is projected by its own `R_com` and
//! `P_com`), and its monitor and detector watch `x + δ⃗`, formed at the working precision after the projections. The
//! payload stores the absolute form, and a displacement shadow written to the payload stores `x + δ⃗`.
//!
//! **Finalised at read** ([`ftle`], [`ftle_read`]): the partial interval since the last renormalisation is folded in
//! before dividing by the full elapsed `step_count · dt_macro`, never plain `S / t` (payload §5); the read is NaN
//! whenever `ftle_valid` is false.
//!
//! **Never a sample** (§2): the shadow is held here, apart from the sample's `SimState`, and written only
//! into `r_sh`, `p_sh` and `S`; the state a sample gives the colour/spread pool is its own `(r, p)` ([`pool_member`]).

use core::marker::PhantomData;

use spirv_std::num_traits::Float;

use super::advance::{Advance, AdvanceParams, AdvanceReal, Cadence, JointCadence};
use super::cadence::{monitored, WrapperCadence};
use super::carried::Carried;
use super::failure::failed_shadow;
use super::march::{march, CoMarch, LoopUniforms, Pair, WrapperReal};
use crate::decode::Ic;
use crate::detect::collision::CollisionRadius;
use crate::occupant::{Geom, State};
use crate::payload::{sd_is_failed, tm_t_end_step, PayloadReal, SimStateBaseOf, SimStateFTLEOf};
pub use crate::physics::difference::{CancellationFree, ForceDifference, Plain};
use crate::real::Real;
use crate::regularisation::interval::Regulariser;

/// The sim key's Benettin values (integrator_contract Part 3): `‖δ₀‖` and the renormalisation interval in macro-steps,
/// the calibration.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BenettinParams<R> {
    /// `‖δ₀‖`, the separation the shadow starts at and is reset to.
    pub delta_0: R,
    /// `n_renorm`, the landings between renormalisations.
    pub n_renorm: u32,
}

/// What the shadow holds between macro-steps, `x'` itself or `δ⃗ = x' − x`, and how it marches (the module's note).
pub trait ShadowForm: Sized {
    /// What a [`Benettin`] holds in place of the form: one word, never a zero-sized marker, which the SPIR-V build
    /// turns into an empty struct that naga rejects.
    type Tag: Copy + Default + core::fmt::Debug + PartialEq;

    /// Whether the held state is the displacement `δ⃗`.
    const DISPLACEMENT: bool;

    /// The shadow `b`'s march beside the sample's block `block` from `start`, the sample's `params` and its `taken`
    /// substeps, by the stepper `A`; the renormalisation is the caller's.
    fn march<A: Advance, R: WrapperReal>(
        b: &mut Benettin<R, Self>,
        start: &State<R>,
        block: u32,
        params: &AdvanceParams<R>,
        taken: u32,
    );
}

/// The absolute form: the shadow's state `x'`, the payload's, marched by the occupant's own `ADVANCE`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Absolute;

impl ShadowForm for Absolute {
    type Tag = u32;

    const DISPLACEMENT: bool = false;

    /// `x'` through its own cadence, `N_sub` as the sample's and at most `taken` substeps.
    #[inline]
    fn march<A: Advance, R: WrapperReal>(
        b: &mut Benettin<R, Self>,
        _start: &State<R>,
        t_now: u32,
        params: &AdvanceParams<R>,
        taken: u32,
    ) {
        let mut limited = Limited {
            inner: b.cadence,
            left: taken,
        };
        let out = A::advance(&b.held, &b.geom, t_now, t_now + 1, params, &mut limited);
        b.cadence = limited.inner;
        b.held = out.state;
        b.geom = out.geom;
    }
}

/// The displacement form: `δ⃗ = x' − x`, marched with the sample by the occupant's joint step, its force
/// difference formed by `D`, (a1) [`Plain`] or (a2) [`CancellationFree`]. `Displacement` alone, which defaults to `Plain`, is the
/// form outside the measurement.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Displacement<D = Plain>(PhantomData<D>);

impl<D: ForceDifference> ShadowForm for Displacement<D> {
    type Tag = u32;

    const DISPLACEMENT: bool = true;

    /// The sample's macro-step replayed from `start` with `δ⃗` beside it ([`Advance::advance_joint`]), `taken` joint
    /// steps, each followed by the shadow's projection and watch (`JointLimited`).
    #[inline]
    fn march<A: Advance, R: WrapperReal>(
        b: &mut Benettin<R, Self>,
        start: &State<R>,
        t_now: u32,
        params: &AdvanceParams<R>,
        taken: u32,
    ) {
        let geom = Geom::new(&start.m, &start.r);
        let mut joint = JointLimited {
            cadence: &mut b.cadence,
            left: taken,
        };
        let (_, delta) = A::advance_joint::<R, D, _>(
            start,
            &geom,
            &b.held,
            t_now,
            t_now + 1,
            params,
            &mut joint,
        );
        b.held = delta;
    }
}

/// `f` applied to each of the six components of `a` and `b`, written out: no loop (gpu_determinism_note § "The
/// discipline", rule 5) and no runtime index.
#[inline]
fn each<R: Copy>(a: &[[R; 2]; 3], b: &[[R; 2]; 3], f: impl Fn(R, R) -> R) -> [[R; 2]; 3] {
    [
        [f(a[0][0], b[0][0]), f(a[0][1], b[0][1])],
        [f(a[1][0], b[1][0]), f(a[1][1], b[1][1])],
        [f(a[2][0], b[2][0]), f(a[2][1], b[2][1])],
    ]
}

/// `a + b` per component of the positions and momenta; `a`'s masses.
#[inline]
fn plus<R: AdvanceReal>(a: &State<R>, b: &State<R>) -> State<R> {
    State {
        m: a.m,
        r: each(&a.r, &b.r, |x, y| x + y),
        p: each(&a.p, &b.p, |x, y| x + y),
    }
}

/// `a − b` per component of the positions and momenta; `a`'s masses.
#[inline]
fn minus<R: AdvanceReal>(a: &State<R>, b: &State<R>) -> State<R> {
    State {
        m: a.m,
        r: each(&a.r, &b.r, |x, y| x - y),
        p: each(&a.p, &b.p, |x, y| x - y),
    }
}

/// The zero displacement, with the masses `m`.
#[inline]
fn zero_state<R: AdvanceReal>(m: &[R; 3]) -> State<R> {
    State {
        m: *m,
        r: [[R::default(); 2]; 3],
        p: [[R::default(); 2]; 3],
    }
}

/// `k·d + x` per component, each one rounded multiply-add (gpu_determinism_note § "The discipline", rule 2); `x`'s
/// masses.
#[inline]
fn scaled_plus<R: AdvanceReal>(k: R, d: &State<R>, x: &State<R>) -> State<R> {
    State {
        m: x.m,
        r: each(&d.r, &x.r, |dk, xk| k.fma(dk, xk)),
        p: each(&d.p, &x.p, |dk, xk| k.fma(dk, xk)),
    }
}

/// The shadow's initial state `x₀ + ‖δ₀‖·u` (dd_integrator §3.8): `u`, the direction of `δ₀`, is
/// `δr₀ = (+½, 0)`, `δr₁ = (−½, +½)`, `δr₂ = (0, −½)` and no momentum, a unit vector over the twelve components; the
/// momenta are `x₀`'s and each position component `r + ‖δ₀‖·uₖ`, one rounded multiply-add each.
#[inline]
pub fn offset<R: AdvanceReal>(x: &State<R>, delta_0: R) -> State<R> {
    scaled_plus(delta_0, &direction(&x.m), x)
}

/// `u`, the direction of `δ₀` ([`offset`]), with the masses `m`.
#[inline]
fn direction<R: AdvanceReal>(m: &[R; 3]) -> State<R> {
    let one = R::one();
    let half = one / (one + one);
    let mut u = State {
        m: *m,
        r: [[R::default(); 2]; 3],
        p: [[R::default(); 2]; 3],
    };
    u.r[0][0] = half;
    u.r[1][0] = -half;
    u.r[1][1] = half;
    u.r[2][1] = -half;
    u
}

/// `δ = ‖x' − x‖`, the Euclidean norm of the offset over the twelve components, in the read side's order (each body's
/// `dx² + dy²`, the positions' sum, the momenta's, then the root of their sum; payload §5's `benettin_delta`).
#[inline]
pub fn delta<R: WrapperReal>(
    r: &[[R; 2]; 3],
    p: &[[R; 2]; 3],
    r_sh: &[[R; 2]; 3],
    p_sh: &[[R; 2]; 3],
) -> R {
    let d = |a: [R; 2], b: [R; 2]| {
        let (x, y) = (b[0] - a[0], b[1] - a[1]);
        x * x + y * y
    };
    let r2 = d(r[0], r_sh[0]) + d(r[1], r_sh[1]) + d(r[2], r_sh[2]);
    let p2 = d(p[0], p_sh[0]) + d(p[1], p_sh[1]) + d(p[2], p_sh[2]);
    Float::sqrt(r2 + p2)
}

/// `λ = (S + ln(δ/δ₀)) / (n·dt_macro)`: the FTLE with the partial interval since the last renormalisation finalised,
/// divided by the full elapsed time (payload §5; integrator_contract Part 5), never plain `S / t`.
#[inline]
pub fn ftle<R: WrapperReal>(s_sum: R, delta: R, delta_0: R, n: u32, dt_macro: R) -> R {
    (s_sum + Real::logarithm(delta / delta_0)) / (R::count(n) * dt_macro)
}

/// The renormalisations completed by landing `n` (payload §5): the generated read side's, one source for the kernel's
/// count and the read's.
pub use crate::payload::completed_renorms;

/// `S`'s failed-state value, the mark of a shadow whose finalised sum went non-finite (the module's note):
/// `R`'s largest finite value, `f32::MAX` (the generated read side's `S_FAILED_BITS`) or `f64::MAX`. Never NaN,
/// and never a real `S`, whose magnitude is bounded far below it.
#[inline]
pub fn s_failed<R: WrapperReal>() -> R {
    R::max_value()
}

/// Whether a stored `S` is the mark [`s_failed`]: the shadow's sum went non-finite, so the FTLE is invalid
/// (payload §6's `ftle_valid`, its clause `S ≠ S_FAILED`).
#[inline]
pub fn sum_failed<R: WrapperReal>(s_sum: R) -> bool {
    s_sum == s_failed::<R>()
}

/// The FTLE read from a stored sample `s` (payload §5): [`ftle`] from `S` and the stored shadow's `δ`, at `step_count
/// = t_end_step`; NaN whenever `ftle_valid` is false: a failed sample, `step_count = 0`, no completed
/// renormalisation, or a shadow whose sum went non-finite, `S` the mark [`s_failed`].
#[inline]
pub fn ftle_read<R: WrapperReal>(
    s: &SimStateFTLEOf<R>,
    params: &BenettinParams<R>,
    dt_macro: R,
) -> R {
    let n = tm_t_end_step(s.times);
    let n_land = crate::payload::landings(
        n,
        crate::regularisation::sync::delta_sync::<f32>(),
        dt_macro.quantise(),
    );
    // `step_count ≥ 1` is implied: a completed renormalisation needs a landing.
    let valid = !sd_is_failed(s.packed_a)
        && completed_renorms(n_land, params.n_renorm) > 0
        && !sum_failed(s.S);
    if valid {
        let d = delta(&s.r, &s.p, &s.r_sh, &s.p_sh);
        ftle(s.S, d, params.delta_0, n, dt_macro)
    } else {
        R::nan()
    }
}

/// The state a sample gives the colour/spread pool (dd_integrator §2, §3.8): its own `(r, p)`. The
/// shadow's `r_sh`, `p_sh` are never read: a renormalised endpoint is an algorithmic artefact, not a trajectory.
#[inline]
pub fn pool_member<R: PayloadReal>(s: &SimStateFTLEOf<R>) -> ([[R; 2]; 3], [[R; 2]; 3]) {
    (s.r, s.p)
}

/// The shadow's cadence for one macro-step: its own [`WrapperCadence`], done once it has taken `left` more substeps,
/// the sample's count. Its detectors only watch: what would be the shadow's terminal never ends its march. The
/// shadow's `N_sub` is the sample's, so no bucket is read from it.
///
/// It owns the cadence and hands it back: a struct holding a pointer is no SPIR-V naga takes.
struct Limited<C> {
    inner: C,
    left: u32,
}

impl<R: WrapperReal, C: Cadence<R>> Cadence<R> for Limited<C> {
    #[inline]
    fn after_step(&mut self, state: &mut State<R>, geom: &mut Geom<R>) {
        self.inner.after_step(state, geom);
        self.left -= 1;
    }

    #[inline]
    fn done(&self) -> bool {
        self.left == 0
    }

    #[inline]
    fn signals(&mut self, floored: bool, cap_hit: bool) {
        self.inner.signals(floored, cap_hit);
    }

    #[inline]
    fn regularised_drift(&mut self, drift: R) {
        self.inner.regularised_drift(drift);
    }
}

/// The displacement form's joint cadence for one macro-step (the module's note): after each joint step, the
/// sample's projection replayed on `x` (the shadow's projection's `M` and weights are the sample's, the masses being
/// one), the same linear projection on `δ⃗`, so that `x + δ⃗` is projected by its own `R_com` and `P_com`; then the
/// shadow's monitor and detector watch `x + δ⃗` ([`WrapperCadence::watch`]), which only watch. Done once it has
/// taken `left` more steps, the sample's count.
struct JointLimited<'a, R> {
    cadence: &'a mut WrapperCadence<R>,
    left: u32,
}

impl<R: WrapperReal> JointCadence<R> for JointLimited<'_, R> {
    #[inline]
    fn after_step(&mut self, x: &mut State<R>, geom: &mut Geom<R>, delta: &mut State<R>) {
        self.cadence.project(x, geom);
        let (r, p) = self.cadence.projection().project(&delta.r, &delta.p);
        delta.r = r;
        delta.p = p;
        let shadow = plus(x, delta);
        self.cadence
            .watch(&shadow, &Geom::new(&shadow.m, &shadow.r));
        self.left -= 1;
    }

    #[inline]
    fn done(&self) -> bool {
        self.left == 0
    }
}

/// One sample's Benettin shadow in the form `F` (the module's note): what it holds, its own cadence, `S` and the
/// macro-steps since its last renormalisation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Benettin<R, F: ShadowForm> {
    /// `x'` ([`Absolute`]) or `δ⃗` ([`Displacement`]); the masses are the sample's.
    held: State<R>,
    /// The force evaluation at `x'`'s positions ([`Absolute`]; unused by [`Displacement`], whose joint step reads the
    /// sample's).
    geom: Geom<R>,
    /// The shadow's own projection, monitor and detector.
    cadence: WrapperCadence<R>,
    /// `‖δ₀‖` and `n_renorm`.
    params: BenettinParams<R>,
    /// `S`, the sum of `ln(δ/δ₀)` over the renormalisations so far.
    s_sum: R,
    /// The landings since the last renormalisation.
    since: u32,
    form: F::Tag,
}

impl<R: WrapperReal, F: ShadowForm> Benettin<R, F> {
    /// The shadow of a sample starting from `ic`, before its first step: `x'₀ = x₀ + δ₀` ([`offset`]), its cadence
    /// built from `x'₀` under the sample's collision threshold `radius`, `S = 0`.
    #[inline]
    pub fn new(ic: &Ic<R>, radius: CollisionRadius, params: BenettinParams<R>) -> Self {
        let x = State {
            m: ic.m,
            r: ic.r,
            p: ic.p,
        };
        let shadow = offset(&x, params.delta_0);
        // The displacement form holds `‖δ₀‖·u` itself, each component exact (§3.8), not `x'₀ − x₀`.
        let held = if F::DISPLACEMENT {
            scaled_plus(params.delta_0, &direction(&x.m), &zero_state(&x.m))
        } else {
            shadow
        };
        Benettin {
            held,
            geom: Geom::new(&shadow.m, &shadow.r),
            cadence: WrapperCadence::with_radius(&shadow.m, &shadow.r, &shadow.p, radius),
            params,
            s_sum: R::default(),
            since: 0,
            form: Default::default(),
        }
    }

    /// The shadow's state `x'` beside the sample's `x`.
    #[inline]
    pub fn shadow(&self, x: &State<R>) -> State<R> {
        if F::DISPLACEMENT {
            plus(x, &self.held)
        } else {
            self.held
        }
    }

    /// `δ⃗ = x' − x` beside the sample's `x`.
    #[inline]
    pub fn offset_from(&self, x: &State<R>) -> State<R> {
        if F::DISPLACEMENT {
            self.held
        } else {
            minus(&self.held, x)
        }
    }

    /// `S`, the renormalisations' sum so far.
    #[inline]
    pub fn s_sum(&self) -> R {
        self.s_sum
    }

    /// The landings since the last renormalisation.
    #[inline]
    pub fn since(&self) -> u32 {
        self.since
    }

    /// The shadow's own cadence: its projection, monitor, detector and the calls made.
    #[inline]
    pub fn cadence(&self) -> &WrapperCadence<R> {
        &self.cadence
    }

    /// `δ` beside the sample's `x`.
    #[inline]
    pub fn separation(&self, x: &State<R>) -> R {
        let d = self.offset_from(x);
        let zero = [[R::default(); 2]; 3];
        delta(&zero, &zero, &d.r, &d.p)
    }

    /// The renormalisation at the sample's `x` (§3.8): `δ⃗ = x' − x`, `S += ln(δ/δ₀)`, `x' ← x + (δ₀/δ)·δ⃗`.
    #[inline]
    pub fn renormalise(&mut self, x: &State<R>) {
        let d = self.offset_from(x);
        let zero = [[R::default(); 2]; 3];
        let dist = delta(&zero, &zero, &d.r, &d.p);
        self.s_sum = self.s_sum + Real::logarithm(dist / self.params.delta_0);
        let k = self.params.delta_0 / dist;
        if F::DISPLACEMENT {
            self.held = scaled_plus(k, &d, &zero_state(&x.m));
        } else {
            self.held = scaled_plus(k, &d, x);
            self.geom = Geom::new(&self.held.m, &self.held.r);
        }
    }

    /// The FTLE finalised beside the sample's `x` after `n` completed macro-steps ([`ftle`]), whatever the validity.
    #[inline]
    pub fn ftle(&self, x: &State<R>, n: u32, dt_macro: R) -> R {
        ftle(
            self.s_sum,
            self.separation(x),
            self.params.delta_0,
            n,
            dt_macro,
        )
    }

    /// Whether the sum finalised beside the sample's `x`, `S + ln(δ/δ₀)`, is finite: false once the shadow's sum has
    /// gone non-finite, and from then on (the module's note). Tested term by term: the sum of two finite terms
    /// is finite, `|S|` being bounded far below overflow (the module's note), and a non-finite term makes it
    /// non-finite. Each term is tested on its bits ([`crate::real::IeeeBits::non_finite_bits`]), never by `is_finite`, which lowers
    /// to a comparison with an infinite literal (gpu_determinism_note § "The discipline", rule 4).
    #[inline]
    pub fn sum_finite(&self, x: &State<R>) -> bool {
        let partial = Real::logarithm(self.separation(x) / self.params.delta_0);
        !(self.s_sum.non_finite_bits() || partial.non_finite_bits())
    }

    /// The FTLE tier's `SimState`: the sample's `out`, every field kept, with the shadow's absolute state in `r_sh`,
    /// `p_sh` and `S`; or, once the shadow's finalised sum is non-finite, the failed-state values: `S` the mark
    /// [`s_failed`] and `r_sh`, `p_sh` the sample's own `r`, `p`, never NaN. A failed sample
    /// (`sim_failed`) stores the failed shadow whatever the shadow's sum ([`super::failure::failed_shadow`]; payload §1).
    #[inline]
    pub fn write(&self, out: SimStateBaseOf<R>) -> SimStateFTLEOf<R> {
        if sd_is_failed(out.packed_a) {
            return super::failure::failed_shadow(out);
        }
        let x = State {
            m: self.held.m,
            r: out.r,
            p: out.p,
        };
        let (sh, s_sum) = if self.sum_finite(&x) {
            (self.shadow(&x), self.s_sum)
        } else {
            (x, s_failed())
        };
        ftle_of(out, sh.r, sh.p, s_sum)
    }
}

/// The FTLE tier's `SimState` of the base tier's `out` with the shadow `r_sh`, `p_sh` and its sum `s`: every base
/// member copied, each named, with no `..default()`, so a member the schema adds is a compile error here rather
/// than a word stored as 0 on every FTLE-on sample.
#[inline]
pub fn ftle_of<R: WrapperReal>(
    out: SimStateBaseOf<R>,
    r_sh: [[R; 2]; 3],
    p_sh: [[R; 2]; 3],
    s: R,
) -> SimStateFTLEOf<R> {
    let SimStateBaseOf {
        r,
        p,
        S: _,
        theta,
        mean_y,
        C_ty,
        E_0,
        Lz_0,
        packed_a,
        packed_b,
        times,
        total_substeps,
        budget_bits,
        dE_reg,
        closure_min,
        closure_step,
        _reserved,
        coll_floor_bits,
        _nhat_lag_0,
        _nhat_lag_1,
        _nhat_lag_2,
        _dmin_d2,
        _march_bits,
        _tail: _,
    } = out;
    SimStateFTLEOf {
        r,
        p,
        r_sh,
        p_sh,
        S: s,
        theta,
        mean_y,
        C_ty,
        E_0,
        Lz_0,
        packed_a,
        packed_b,
        times,
        total_substeps,
        budget_bits,
        dE_reg,
        closure_min,
        closure_step,
        _reserved,
        coll_floor_bits,
        _nhat_lag_0,
        _nhat_lag_1,
        _nhat_lag_2,
        _dmin_d2,
        _march_bits,
        _tail: Default::default(),
    }
}

impl<R: WrapperReal, F: ShadowForm> CoMarch<R> for Benettin<R, F> {
    /// The shadow's block beside the sample's, in its form ([`ShadowForm::march`]): `N_sub` as the sample's and at most
    /// `taken` substeps.
    #[inline]
    fn after_block<A: Advance>(
        &mut self,
        start: &State<R>,
        _end: &State<R>,
        block: u32,
        params: &AdvanceParams<R>,
        taken: u32,
    ) {
        F::march::<A, R>(self, start, block, params, taken);
    }

    /// At every `n_renorm`-th landing, the renormalisation at the landing's state `end`.
    #[inline]
    fn on_landing(&mut self, end: &State<R>) {
        self.since += 1;
        if self.since == self.params.n_renorm {
            self.renormalise(end);
            self.since = 0;
        }
    }
}

/// The FTLE tier's march of `ic` by the pair `P` on the one loop (`super::march`) under `u` to landing `end` (at most
/// `u.landings`), with the collision threshold `radius`, the Benettin values `params` and the stop option
/// `stop_on_escape`: the sample's march as [`super::march::march_detecting`] runs it, bit for bit, with its shadow in the form `F` as
/// the loop's co-march, per block under `none` with the sample's `N_sub` and renormalised at every `n_renorm`-th
/// landing, written into `r_sh`, `p_sh` and `S` ([`Benettin::write`]). Also returns the shadow.
///
/// A regulariser that does not march the co-march ([`Regulariser::CO_MARCH`]; its joint step is not built) marches
/// no shadow: the sample is the same march, and the shadow is the failed one ([`failed_shadow`]), so `ftle` reads
/// invalid. Don't hand it the shadow anyway: the loop would renormalise, at its landings, a shadow it never stepped, and
/// the read would be valid and wrong.
#[inline]
pub fn march_ftle_with<P: Pair, R: WrapperReal, F: ShadowForm>(
    ic: &Ic<R>,
    u: &LoopUniforms<R>,
    radius: CollisionRadius,
    params: BenettinParams<R>,
    stop_on_escape: bool,
    end: u32,
) -> (SimStateFTLEOf<R>, Benettin<R, F>) {
    let cadence =
        WrapperCadence::with_radius(&ic.m, &ic.r, &ic.p, radius).stopping_on_escape(stop_on_escape);
    let mut shadow = Benettin::<R, F>::new(ic, radius, params);
    let mut carried = Carried::unregistered();
    if <P::Reg as Regulariser>::CO_MARCH {
        let (out, cadence) = march::<P::Reg, P::Step, R, _, _>(
            ic,
            u,
            cadence,
            &mut shadow,
            &mut carried,
            end,
            u32::MAX,
        );
        let out = monitored(out, &cadence);
        (shadow.write(out), shadow)
    } else {
        let (out, cadence) = march::<P::Reg, P::Step, R, _, ()>(
            ic,
            u,
            cadence,
            &mut (),
            &mut carried,
            end,
            u32::MAX,
        );
        (failed_shadow(monitored(out, &cadence)), shadow)
    }
}

/// [`march_ftle_with`] in the payload's form, [`Absolute`], to the horizon: the FTLE tier's `SimState`.
#[inline]
pub fn march_ftle<P: Pair, R: WrapperReal>(
    ic: &Ic<R>,
    u: &LoopUniforms<R>,
    radius: CollisionRadius,
    params: BenettinParams<R>,
    stop_on_escape: bool,
) -> SimStateFTLEOf<R> {
    march_ftle_with::<P, R, Absolute>(ic, u, radius, params, stop_on_escape, u.landings).0
}
