//! The regulariser box (docs/design/principia_one_march.md, "The design"): `advance_interval`, which takes a trajectory
//! from sync boundary `k` toward `k + 1` and reports how it went ([`Interval`]), for every regularisation. The one loop
//! around it is [`crate::driver::march`].
//!
//! **The skeleton is written once** ([`skeleton`]): step until the interval lands, count the steps, check the budget
//! and the interval cap, call the per-step watchers, land. Each regularisation adds only its maths ([`Chart`]): its
//! registration, its time transformation and step size, its step through the stepper box, and the map back. Heggie
//! and logH register once and carry their state in [`Carried`]; Aarseth–Zare registers at every boundary.
//!
//! **One step call site.** The landing's secant retakes and bisection halvings are phases of the same loop as the
//! ordinary steps, so the stepper is called in one place. The sizes are the ones the regularisations' own `land`
//! functions take, in the same order, so the states are theirs bit for bit. The watchers (finiteness, the cadence,
//! the budget) run only between whole steps, never between a step and its retakes.
//!
//! **The interval cap** ([`LoopUniforms::interval_cap`]): an interval that has taken
//! that many counted steps takes one more, sized to the boundary alone, `(Δ_sync − t)/d` with `d` the step rule's own
//! rate, keeps it with no retake, and lands there whatever its clock reads, reporting [`Interval::capped`]. Don't run
//! the forced step through the secant and bisection: a clock just short of the boundary that every step overshoots is
//! exactly where they never land. The forced step is taken only where the rule's own step reaches the boundary;
//! where it doesn't, the interval ends at the cap with its budget exhausted. Don't take the step to the boundary
//! anyway: across a close pair it is thousands of the rule's steps in one, and the state it lands is off the
//! trajectory (a pair's orbits skipped, a collision stepped over).
//!
//! **A stalled landing** ([`az::stalled`]): a kept step sized to reach the boundary that leaves the clock where it was
//! lands there, as the forced step does, without the cap's wait. The regularisations' own interval loops do the same.
//!
//! **`none`** is [`NoRegularisation`]'s: `M` blocks of `dt_step`, `N_sub` steps each from the substep law, the co-march
//! hook per block and the closure watcher per block. Its configuration refuses an `M × N_max` above the cap, so it
//! never reaches it.
//!
//! **Ticks** (`crate::driver::ticks`): each kept step tells the cadence its tick ([`Cadence::clock`]), so a latch stamps
//! the step it was taken on: the landing's tick for the step that lands, else `⌈kΔ_sync/τ⌉ + ⌊t_local/τ⌋`, clamped
//! into the interval.

use super::az::{
    self, entry_size, finite, reaches, stalled, two, AarsethZare, AzConfig, AzP, AzParams, AzQ,
    AzReal, AzStepper, AzSystem, ExplicitTest,
};
use super::budget::over_allowance;
use super::heggie::{self, Heggie, HgConfig, HgP, HgParams, HgQ, HgStepper, HgSystem, HgWatch};
use super::logh::{self, LhConfig, LhP, LhParams, LhQ, LhStepper, LhSystem, LhWatch, LogH, Slot};
use super::NoRegularisation;
use crate::driver::advance::{AdvanceParams, Cadence};
use crate::driver::carried::Carried;
use crate::driver::failure;
use crate::driver::march::{CoMarch, LoopUniforms, WrapperReal};
use crate::driver::substep::SubstepState;
use crate::driver::ticks::Ticks;
use crate::occupant::{Geom, State, Stepper};

/// What one interval left (the design's `Landing`): the state, how the interval ended, and its counts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Interval<R> {
    /// The Cartesian state the interval stopped on: the boundary's on a landing, else the last kept step's.
    pub image: State<R>,
    /// The state as the cadence last left it (projected), the state the escape window samples.
    pub seen: State<R>,
    /// The interval reached boundary `k + 1`.
    pub landed: bool,
    /// The march ended in this interval: a terminal, a failure or the budget. Can be set with `landed`.
    pub end: bool,
    /// The march went non-finite (the regularisation's own test; the cadence's per-step failure is the loop's to read).
    pub failed: bool,
    /// The step budget ran out.
    pub exhausted: bool,
    /// The interval reached the step cap: it landed with one step to the boundary, or ended exhausted.
    pub capped: bool,
    /// The counted steps taken, every stepper call.
    pub steps: u32,
    /// The steps the cadence followed.
    pub accepted: u32,
    /// The tick of where an unlanded interval stopped.
    pub stop: u32,
}

/// The per-step watchers the loop keeps beside the cadence: told each kept step's state, tick and physical time (per
/// block under `none`). The closure registers, and a caller's own (`crate::driver::march::march_watching`).
pub trait StepWatch<R> {
    /// After a kept step (a block under `none`) left `s` at tick `tick`, physical time `t`: `k·Δ_sync` at a landing,
    /// `k·Δ_sync` plus the interval's clock between landings, and the blocks so far times `dt_step` under `none`.
    fn step(&mut self, s: &State<R>, tick: u32, t: R);
}

/// No watcher.
impl<R> StepWatch<R> for () {
    #[inline]
    fn step(&mut self, _s: &State<R>, _tick: u32, _t: R) {}
}

/// The outer box: one sync interval of a regularisation, around the stepper box `S`.
pub trait Regulariser {
    /// Whether [`Regulariser::advance_interval`] marches the co-march beside the sample (the hook per block under
    /// `none`). A regulariser without the joint step leaves it unmarched, so a shadow handed to it must not be read: its
    /// renormalisations would still run at the landings on a state it never stepped.
    const CO_MARCH: bool = false;

    /// From `state` on boundary `k` toward `k + 1` (the module's note). `carried` is the trajectory's regularised state,
    /// `substep` the substep law's record under `none`, `co` the trajectory marched beside it.
    #[allow(clippy::too_many_arguments)]
    fn advance_interval<S: Stepper, R: WrapperReal, C: Cadence<R>, W: StepWatch<R>, M: CoMarch<R>>(
        carried: &mut Carried<R>,
        substep: &mut SubstepState,
        state: &State<R>,
        k: u32,
        u: &LoopUniforms<R>,
        ticks: &Ticks<R>,
        cadence: &mut C,
        watch: &mut W,
        co: &mut M,
    ) -> Interval<R>;
}

/// What the skeleton reads of a regularisation's step control.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rule<R> {
    /// `Δ_sync`, the interval.
    pub delta_sync: R,
    /// The landing secant's most retakes.
    pub secant_tries: u32,
    /// The landing bisection's most halvings.
    pub bisect_tries: u32,
    /// The step budget's rate.
    pub rate: R,
    /// The step budget's floor.
    pub n_min: u32,
}

/// A regularisation's maths, all the skeleton needs of it.
pub trait Chart<R: AzReal> {
    /// The registered system.
    type System: Copy;
    /// The regularised positions with the interval clock.
    type Q: Copy;
    /// The regularised momenta.
    type P: Copy;
    /// The step control's values.
    type Params: Copy;
    /// Whether the interval cap also cuts a landing's secant retakes and bisection halvings short. Every chart keeps
    /// the default; a test's chart turns it off to show the cap's bound fails without it.
    const CAP_STOPS_RETAKES: bool = true;
    /// Whether a kept step that stalled at the landing lands ([`az::stalled`]). Every chart keeps the default; a test's
    /// chart turns it off to show a stalled interval then spins to the cap.
    const LANDS_STALLED: bool = true;

    /// The values at `Δ_sync` and `η`.
    fn params(delta_sync: R, eta: R) -> Self::Params;
    /// What the skeleton reads of them.
    fn rule(p: &Self::Params) -> Rule<R>;
    /// The system and the state on boundary `k`, the clock at 0: from `carried` where registered, else registered
    /// from `state` into it.
    fn enter(
        carried: &mut Carried<R>,
        state: &State<R>,
        k: u32,
        p: &Self::Params,
    ) -> (Self::System, Self::Q, Self::P);
    /// The interval's entry size, and whether the interval can start at all.
    fn entry(sys: &Self::System, q: &Self::Q, p: &Self::P, params: &Self::Params) -> (R, bool);
    /// A step's size with its floor and entry-cap signals, and whether the rule's own step reaches the boundary;
    /// `forced`, sized to the boundary alone.
    fn size(
        sys: &Self::System,
        q: &Self::Q,
        p: &Self::P,
        entry: R,
        params: &Self::Params,
        forced: bool,
    ) -> (R, bool, bool, bool);
    /// One step `h` through the stepper box `S`.
    fn step<S: Stepper>(sys: &Self::System, q: &Self::Q, p: &Self::P, h: R) -> (Self::Q, Self::P);
    /// The interval clock.
    fn clock(q: &Self::Q) -> R;
    /// Whether every component is finite (the occupant's explicit test).
    fn finite(q: &Self::Q, p: &Self::P) -> bool;
    /// Whether any component is NaN, on the bits.
    fn has_nan(q: &Self::Q, p: &Self::P) -> bool;
    /// The regularised energy's drift against its reference.
    fn drift(sys: &Self::System, q: &Self::Q, p: &Self::P, carried: &Carried<R>) -> R;
    /// The Cartesian image.
    fn image(sys: &Self::System, q: &Self::Q, p: &Self::P) -> State<R>;
    /// Writes the state the interval stopped on and the running step total back to `carried`.
    fn leave(carried: &mut Carried<R>, sys: &Self::System, q: &Self::Q, p: &Self::P, steps: u32);
}

/// The landing's phases. Compared by `matches!`, a plain `match` on the GPU: no derived equality. Don't drop the
/// `repr(u32)`: the default discriminant is a `u8`, which the SPIR-V module has no capability for.
#[derive(Clone, Copy)]
#[repr(u32)]
enum Phase {
    /// An ordinary step.
    Top,
    /// A secant retake.
    Secant,
    /// A bisection halving.
    Bisect,
    /// The bisection done.
    Bisected,
    /// The step kept.
    Keep,
}

/// The skeleton (the module's note): one interval of the regularisation `K` from `state` on boundary `k`.
#[inline]
#[allow(clippy::too_many_arguments)]
pub fn skeleton<K: Chart<R>, S: Stepper, R: WrapperReal, C: Cadence<R>, W: StepWatch<R>>(
    carried: &mut Carried<R>,
    state: &State<R>,
    k: u32,
    u: &LoopUniforms<R>,
    ticks: &Ticks<R>,
    cadence: &mut C,
    watch: &mut W,
) -> Interval<R> {
    let params = K::params(u.delta_sync, u.eta);
    let rule = K::rule(&params);
    let dt_left = rule.delta_sync;
    let zero = R::default();
    let t0 = R::count(k) * dt_left;
    let span = ticks.span(k);
    let (system, q0, p0) = K::enter(carried, state, k, &params);
    let (entry, ok) = K::entry(&system, &q0, &p0, &params);
    let mut steps = carried.steps;
    let (mut q, mut p) = (q0, p0);
    let (mut kept_q, mut kept_p) = (q0, p0);
    let (mut q1, mut p1) = (q0, p0);
    let (mut lo_q, mut lo_p) = (q0, p0);
    let mut seen = *state;
    let (mut stepped, mut landed, mut size_finite, mut forcing) = (false, false, true, false);
    // Whether the step at the top was sized to reach the boundary, unforced: a kept step of it that left the clock where
    // it was has stalled at the landing, and lands ([`az::stalled`]).
    let mut aimed = false;
    let (mut failed, mut exhausted, mut done, mut capped) = (!ok, false, false, false);
    let (mut here, mut accepted, mut retakes, mut halvings) = (0u32, 0u32, 0u32, 0u32);
    let (mut h, mut before, mut want, mut cur) = (zero, zero, zero, zero);
    let (mut lo, mut hi, mut mid) = (zero, zero, zero);
    let mut phase = Phase::Top;
    // Back at the top from a retake the cap cut short: the saved state was accounted when it was kept.
    let mut resumed = false;
    if !ok {
        // A non-finite entry size is a non-finite step size: 2, whatever the registered state.
        cadence.non_finite(failure::DETAIL_DERIVED);
    }
    let mut go = ok;
    while go {
        let mut take = false;
        let mut h_take = zero;
        if matches!(phase, Phase::Top) {
            if K::finite(&q, &p) {
                let stall =
                    K::LANDS_STALLED && stepped && !resumed && stalled(aimed, before, K::clock(&q));
                if stepped && !resumed {
                    cadence.regularised_drift(K::drift(&system, &q, &p, carried));
                    let mut s = K::image(&system, &q, &p);
                    let mut g = Geom::new(&s.m, &s.r);
                    cadence.after_step(&mut s, &mut g);
                    accepted += 1;
                    let at_boundary = forcing || stall || K::clock(&q) >= dt_left;
                    let tick = if at_boundary {
                        span.hi
                    } else {
                        span.inside(ticks.offset(K::clock(&q)))
                    };
                    cadence.clock(tick);
                    let t = if at_boundary {
                        R::count(k + 1) * dt_left
                    } else {
                        t0 + K::clock(&q)
                    };
                    watch.step(&s, tick, t);
                    seen = s;
                }
                kept_q = q;
                kept_p = p;
                landed = forcing || stall || K::clock(&q) >= dt_left;
                // `done` before the budget, the budget before the landing: a terminal on the landing step ends the
                // march with the landing counted, and a terminal is never stored beside `budget_exhausted`.
                if cadence.done() {
                    done = true;
                    go = false;
                } else if over_allowance(steps, t0 + K::clock(&q), rule.rate, rule.n_min) {
                    exhausted = true;
                    go = false;
                } else if landed {
                    go = false;
                }
            } else {
                failed = true;
                go = false;
                cadence.non_finite(failure::regularised(size_finite, K::has_nan(&q, &p)));
            }
            resumed = false;
            if go {
                forcing = here >= u.interval_cap;
                capped = capped || forcing;
                let (sized, floored_signal, cap_hit, reaches) =
                    K::size(&system, &q, &p, entry, &params, forcing);
                if forcing && !reaches {
                    // The boundary is further than the rule's own step: one step to it would leap across whatever
                    // the rule's steps resolve (a close pair's orbits, a collision), and land a state off the
                    // trajectory. The interval ends here instead, its budget spent.
                    exhausted = true;
                    go = false;
                } else {
                    cadence.signals(floored_signal, cap_hit);
                    aimed = reaches && !forcing;
                    h = sized;
                    size_finite = finite(h);
                    before = K::clock(&q);
                    h_take = h;
                    take = true;
                }
            }
        } else if matches!(phase, Phase::Secant) {
            let got = K::clock(&q1) - before;
            if K::CAP_STOPS_RETAKES && here >= u.interval_cap && K::clock(&q1) != dt_left {
                // The cap is reached mid-landing: the retakes stop, and the forced step is decided from the saved
                // state at the top, so no interval takes more than the cap and the one forced step.
                phase = Phase::Top;
                resumed = true;
            } else if retakes < rule.secant_tries
                && finite(got)
                && got > zero
                && K::clock(&q1) != dt_left
            {
                cur = cur * want / got;
                h_take = cur;
                take = true;
            } else if finite(K::clock(&q1)) && K::clock(&q1) > dt_left {
                // The bracket: `lo` the largest step known to end the clock at or short of the boundary (`0`, the
                // saved state, to begin with); `hi` the least known to end it past (the secant's last step).
                lo = zero;
                lo_q = q;
                lo_p = p;
                hi = cur;
                phase = Phase::Bisect;
            } else {
                phase = Phase::Keep;
            }
        }
        if matches!(phase, Phase::Bisect) && !take {
            if K::CAP_STOPS_RETAKES && here >= u.interval_cap {
                phase = Phase::Top;
                resumed = true;
            } else if halvings < rule.bisect_tries {
                mid = lo + (hi - lo) / two::<R>();
                if mid <= lo || mid >= hi {
                    phase = Phase::Bisected;
                } else {
                    h_take = mid;
                    take = true;
                }
            } else {
                phase = Phase::Bisected;
            }
        }
        if take {
            // The one step call site.
            let (qa, pa) = K::step::<S>(&system, &q, &p, h_take);
            steps += 1;
            here += 1;
            if matches!(phase, Phase::Top) {
                q1 = qa;
                p1 = pa;
                retakes = 0;
                halvings = 0;
                cur = h;
                want = dt_left - before;
                phase = if !forcing && K::clock(&q1) > dt_left {
                    Phase::Secant
                } else {
                    Phase::Keep
                };
                // A step the landing retakes never stalls ([`az::stalled`]).
                aimed = aimed && matches!(phase, Phase::Keep);
            } else if matches!(phase, Phase::Secant) {
                q1 = qa;
                p1 = pa;
                retakes += 1;
            } else {
                halvings += 1;
                if finite(K::clock(&qa)) && K::clock(&qa) <= dt_left {
                    lo = mid;
                    lo_q = qa;
                    lo_p = pa;
                    if K::clock(&qa) >= dt_left {
                        phase = Phase::Bisected;
                    }
                } else {
                    // Past, or a clock that is not finite: never kept.
                    hi = mid;
                }
            }
        }
        if matches!(phase, Phase::Bisected) {
            if rule.bisect_tries > 0 {
                q1 = lo_q;
                p1 = lo_p;
            }
            phase = Phase::Keep;
        }
        if matches!(phase, Phase::Keep) {
            q = q1;
            p = p1;
            stepped = true;
            phase = Phase::Top;
        }
    }
    let image = K::image(&system, &kept_q, &kept_p);
    K::leave(carried, &system, &kept_q, &kept_p, steps);
    let landed = landed && !failed && !exhausted;
    Interval {
        image,
        seen,
        landed,
        end: done || failed || exhausted,
        failed,
        exhausted,
        capped,
        steps: here,
        accepted,
        stop: span.inside(ticks.offset(K::clock(&kept_q))),
    }
}

/// Whether any of the components is NaN, on the bits: written out, no array and no runtime index.
macro_rules! any_nan {
    ($($x:expr),* $(,)?) => { false $(|| $x.nan_bits())* };
}

impl<C: HgConfig, R: AzReal> Chart<R> for Heggie<C> {
    type System = HgSystem<R>;
    type Q = HgQ<R>;
    type P = HgP<R>;
    type Params = HgParams<R>;

    #[inline]
    fn params(delta_sync: R, eta: R) -> HgParams<R> {
        C::params(delta_sync, eta)
    }

    #[inline]
    fn rule(p: &HgParams<R>) -> Rule<R> {
        Rule {
            delta_sync: p.delta_sync,
            secant_tries: p.secant_tries,
            bisect_tries: p.bisect_tries,
            rate: p.step_budget_rate,
            n_min: p.n_min,
        }
    }

    #[inline]
    fn enter(
        carried: &mut Carried<R>,
        state: &State<R>,
        k: u32,
        p: &HgParams<R>,
    ) -> (HgSystem<R>, HgQ<R>, HgP<R>) {
        if carried.registered == 0 {
            let fresh = heggie::register(state, p.tiny, p.time);
            heggie::carry(carried, &fresh.q, &fresh.p, fresh.system.h, carried.steps);
            if k > 0 {
                carried.re_registrations += 1;
            }
        }
        let (mut q, hp, h) = heggie::carried_state(carried);
        q.t = R::default();
        (HgSystem::new(state.m, h, p.tiny, p.time), q, hp)
    }

    #[inline]
    fn entry(sys: &HgSystem<R>, q: &HgQ<R>, _p: &HgP<R>, params: &HgParams<R>) -> (R, bool) {
        let rate = sys.dt_dtau(q);
        (
            params.eta * params.delta_ref / rate,
            finite(rate) && rate > R::default(),
        )
    }

    #[inline]
    fn size(
        sys: &HgSystem<R>,
        q: &HgQ<R>,
        p: &HgP<R>,
        entry: R,
        params: &HgParams<R>,
        forced: bool,
    ) -> (R, bool, bool, bool) {
        let s = heggie::step_size_in(sys, q, p, entry, params, true);
        let to_boundary = heggie::to_boundary(sys, q, params);
        (
            if forced { to_boundary } else { s.h },
            s.floored,
            s.cap_hit,
            reaches(s.h, to_boundary),
        )
    }

    #[inline]
    fn step<S: Stepper>(sys: &HgSystem<R>, q: &HgQ<R>, p: &HgP<R>, h: R) -> (HgQ<R>, HgP<R>) {
        <S as HgStepper>::regularised_step(sys, q, p, h)
    }

    #[inline]
    fn clock(q: &HgQ<R>) -> R {
        q.t
    }

    #[inline]
    fn finite(q: &HgQ<R>, p: &HgP<R>) -> bool {
        <ExplicitTest as HgWatch<R>>::finite(&mut ExplicitTest, q, p)
    }

    #[inline]
    fn has_nan(q: &HgQ<R>, p: &HgP<R>) -> bool {
        any_nan!(
            q.q[0][0], q.q[0][1], q.q[1][0], q.q[1][1], q.q[2][0], q.q[2][1], q.t, p.p[0][0],
            p.p[0][1], p.p[1][0], p.p[1][1], p.p[2][0], p.p[2][1],
        )
    }

    #[inline]
    fn drift(sys: &HgSystem<R>, q: &HgQ<R>, p: &HgP<R>, _carried: &Carried<R>) -> R {
        sys.energy(q, p) - sys.h
    }

    #[inline]
    fn image(sys: &HgSystem<R>, q: &HgQ<R>, p: &HgP<R>) -> State<R> {
        sys.image(q, p)
    }

    #[inline]
    fn leave(carried: &mut Carried<R>, sys: &HgSystem<R>, q: &HgQ<R>, p: &HgP<R>, steps: u32) {
        heggie::carry(carried, q, p, sys.h, steps);
    }
}

impl<C: LhConfig, R: AzReal> Chart<R> for LogH<C> {
    type System = LhSystem<R>;
    type Q = LhQ<R>;
    type P = LhP<R>;
    type Params = LhParams<R>;

    #[inline]
    fn params(delta_sync: R, eta: R) -> LhParams<R> {
        C::params(delta_sync, eta)
    }

    #[inline]
    fn rule(p: &LhParams<R>) -> Rule<R> {
        Rule {
            delta_sync: p.delta_sync,
            secant_tries: p.secant_tries,
            bisect_tries: p.bisect_tries,
            rate: p.step_budget_rate,
            n_min: p.n_min,
        }
    }

    /// logH has no chart: its positions and momenta are the Cartesian state, read from `state`; `B` and `W` are
    /// carried.
    #[inline]
    fn enter(
        carried: &mut Carried<R>,
        state: &State<R>,
        k: u32,
        p: &LhParams<R>,
    ) -> (LhSystem<R>, LhQ<R>, LhP<R>) {
        if carried.registered == 0 {
            let fresh = logh::register(state, p.tiny, p.mode);
            logh::carry(carried, fresh.system.b, fresh.p.w, fresh.q.t, carried.steps);
            if k > 0 {
                carried.re_registrations += 1;
            }
        }
        let (b, w, _) = logh::carried_state(carried);
        (
            LhSystem::new(state.m, b, p.tiny, p.mode),
            LhQ {
                r: state.r,
                t: R::default(),
            },
            LhP { p: state.p, w },
        )
    }

    #[inline]
    fn entry(sys: &LhSystem<R>, _q: &LhQ<R>, p: &LhP<R>, params: &LhParams<R>) -> (R, bool) {
        let rate = sys.dt_ds(p);
        (
            params.eta * params.delta_ref / rate,
            finite(rate) && rate > R::default(),
        )
    }

    #[inline]
    fn size(
        sys: &LhSystem<R>,
        q: &LhQ<R>,
        p: &LhP<R>,
        entry: R,
        params: &LhParams<R>,
        forced: bool,
    ) -> (R, bool, bool, bool) {
        let s = logh::step_size(sys, q, p, entry, params);
        let to_boundary = logh::to_boundary(sys, q, p, params);
        (
            if forced { to_boundary } else { s.h },
            s.floored,
            s.cap_hit,
            reaches(s.h, to_boundary),
        )
    }

    #[inline]
    fn step<S: Stepper>(sys: &LhSystem<R>, q: &LhQ<R>, p: &LhP<R>, h: R) -> (LhQ<R>, LhP<R>) {
        <Slot<S> as LhStepper>::regularised_step(sys, q, p, h)
    }

    #[inline]
    fn clock(q: &LhQ<R>) -> R {
        q.t
    }

    #[inline]
    fn finite(q: &LhQ<R>, p: &LhP<R>) -> bool {
        <ExplicitTest as LhWatch<R>>::finite(&mut ExplicitTest, q, p)
    }

    #[inline]
    fn has_nan(q: &LhQ<R>, p: &LhP<R>) -> bool {
        any_nan!(
            q.r[0][0], q.r[0][1], q.r[1][0], q.r[1][1], q.r[2][0], q.r[2][1], q.t, p.p[0][0],
            p.p[0][1], p.p[1][0], p.p[1][1], p.p[2][0], p.p[2][1], p.w,
        )
    }

    #[inline]
    fn drift(sys: &LhSystem<R>, q: &LhQ<R>, p: &LhP<R>, _carried: &Carried<R>) -> R {
        sys.energy(q, p) + sys.b
    }

    #[inline]
    fn image(sys: &LhSystem<R>, q: &LhQ<R>, p: &LhP<R>) -> State<R> {
        sys.image(q, p)
    }

    #[inline]
    fn leave(carried: &mut Carried<R>, sys: &LhSystem<R>, q: &LhQ<R>, p: &LhP<R>, steps: u32) {
        logh::carry(carried, sys.b, p.w, q.t, steps);
    }
}

impl<C: AzConfig, R: AzReal> Chart<R> for AarsethZare<C> {
    type System = AzSystem<R>;
    type Q = AzQ<R>;
    type P = AzP<R>;
    type Params = AzParams<R>;

    #[inline]
    fn params(delta_sync: R, eta: R) -> AzParams<R> {
        C::params(delta_sync, eta)
    }

    #[inline]
    fn rule(p: &AzParams<R>) -> Rule<R> {
        Rule {
            delta_sync: p.delta_sync,
            secant_tries: p.secant_tries,
            bisect_tries: p.bisect_tries,
            rate: p.step_budget_rate,
            n_min: p.n_min,
        }
    }

    /// A registration at every boundary, counted after `t = 0`; the first's `E` is the drift's reference, kept in
    /// `x[12]`.
    #[inline]
    fn enter(
        carried: &mut Carried<R>,
        state: &State<R>,
        k: u32,
        p: &AzParams<R>,
    ) -> (AzSystem<R>, AzQ<R>, AzP<R>) {
        let (system, q, ap) = az::register(state, p.tiny);
        if carried.registered == 0 {
            carried.x[12] = system.e;
            carried.registered = 1;
        }
        if k > 0 {
            carried.re_registrations += 1;
        }
        (system, q, ap)
    }

    /// Aarseth–Zare's entry size never ends the march: a non-finite one reaches the stepper and the explicit test.
    #[inline]
    fn entry(_sys: &AzSystem<R>, q: &AzQ<R>, _p: &AzP<R>, params: &AzParams<R>) -> (R, bool) {
        (entry_size(q, params), true)
    }

    #[inline]
    fn size(
        sys: &AzSystem<R>,
        q: &AzQ<R>,
        p: &AzP<R>,
        entry: R,
        params: &AzParams<R>,
        forced: bool,
    ) -> (R, bool, bool, bool) {
        let s = az::step_size_in(sys, q, p, entry, params, true);
        let to_boundary = az::to_boundary(q, params);
        (
            if forced { to_boundary } else { s.h },
            s.floored,
            s.cap_hit,
            reaches(s.h, to_boundary),
        )
    }

    #[inline]
    fn step<S: Stepper>(sys: &AzSystem<R>, q: &AzQ<R>, p: &AzP<R>, h: R) -> (AzQ<R>, AzP<R>) {
        <S as AzStepper>::regularised_step(sys, q, p, h)
    }

    #[inline]
    fn clock(q: &AzQ<R>) -> R {
        q.t
    }

    #[inline]
    fn finite(q: &AzQ<R>, p: &AzP<R>) -> bool {
        <ExplicitTest as az::Watch<R>>::finite(&mut ExplicitTest, q, p)
    }

    #[inline]
    fn has_nan(q: &AzQ<R>, p: &AzP<R>) -> bool {
        any_nan!(q.u1[0], q.u1[1], q.u2[0], q.u2[1], q.t, p.p1[0], p.p1[1], p.p2[0], p.p2[1],)
    }

    #[inline]
    fn drift(sys: &AzSystem<R>, q: &AzQ<R>, p: &AzP<R>, carried: &Carried<R>) -> R {
        sys.energy(q, p) - carried.x[12]
    }

    #[inline]
    fn image(sys: &AzSystem<R>, q: &AzQ<R>, p: &AzP<R>) -> State<R> {
        sys.image(q, p)
    }

    #[inline]
    fn leave(carried: &mut Carried<R>, _sys: &AzSystem<R>, _q: &AzQ<R>, _p: &AzP<R>, steps: u32) {
        carried.steps = steps;
    }
}

macro_rules! regularised {
    ($ty:ident, $config:ident) => {
        impl<C: $config> Regulariser for $ty<C> {
            #[inline]
            fn advance_interval<
                S: Stepper,
                R: WrapperReal,
                Cd: Cadence<R>,
                W: StepWatch<R>,
                M: CoMarch<R>,
            >(
                carried: &mut Carried<R>,
                _substep: &mut SubstepState,
                state: &State<R>,
                k: u32,
                u: &LoopUniforms<R>,
                ticks: &Ticks<R>,
                cadence: &mut Cd,
                watch: &mut W,
                _co: &mut M,
            ) -> Interval<R> {
                skeleton::<Self, S, R, Cd, W>(carried, state, k, u, ticks, cadence, watch)
            }
        }
    };
}

regularised!(Heggie, HgConfig);
regularised!(LogH, LhConfig);
regularised!(AarsethZare, AzConfig);

impl Regulariser for NoRegularisation {
    const CO_MARCH: bool = true;

    /// `M` blocks of `dt_step` (the module's note): per block `N_sub` from the substep law on the cadence's `d²`, then
    /// `N_sub` steps of `dt_step/N_sub`, the cadence after each; the co-march hook per block, replaying it with the
    /// sample's `N_sub`; and the closure watcher at each block's end. A block a terminal or a failure cut short is not
    /// completed, and ends the interval.
    #[inline]
    fn advance_interval<
        S: Stepper,
        R: WrapperReal,
        C: Cadence<R>,
        W: StepWatch<R>,
        M: CoMarch<R>,
    >(
        _carried: &mut Carried<R>,
        substep: &mut SubstepState,
        state: &State<R>,
        k: u32,
        u: &LoopUniforms<R>,
        ticks: &Ticks<R>,
        cadence: &mut C,
        watch: &mut W,
        co: &mut M,
    ) -> Interval<R> {
        let span = ticks.span(k);
        let per_block = ticks.per_block(u.dt_step);
        // Block `j`'s end, `j` blocks into the interval: the landing at `M`, else its tick inside the interval.
        let at = |j: u32| -> u32 {
            if j >= u.blocks {
                span.hi
            } else if per_block {
                span.inside(j)
            } else {
                span.inside(ticks.offset(R::count(j) * u.dt_step))
            }
        };
        let mut s = *state;
        let mut g = Geom::new(&s.m, &s.r);
        let (mut j, mut accepted) = (0u32, 0u32);
        let mut go = true;
        while go && j < u.blocks && !cadence.done() {
            let n_sub = substep.macro_step(cadence.bucket_d2(&s.r), &u.thresholds, u.n_max);
            let dt = u.dt_step / R::count(n_sub);
            let start = s;
            let (inside, end) = (at(j), at(j + 1));
            let mut taken = 0;
            while taken < n_sub && !cadence.done() {
                let (next, next_geom) = S::step(&s, dt, &g);
                s = next;
                g = next_geom;
                cadence.after_step(&mut s, &mut g);
                taken += 1;
                cadence.clock(if taken == n_sub { end } else { inside });
            }
            co.after_block::<S>(
                &start,
                &s,
                k * u.blocks + j,
                &AdvanceParams {
                    dt_macro: u.dt_step,
                    n_sub,
                },
                taken,
            );
            accepted += taken;
            if taken == n_sub && !cadence.failure().fired {
                j += 1;
                watch.step(&s, end, R::count(k * u.blocks + j) * u.dt_step);
            } else {
                go = false;
            }
        }
        Interval {
            image: s,
            seen: s,
            landed: j == u.blocks,
            end: cadence.done(),
            failed: false,
            exhausted: false,
            capped: false,
            steps: accepted,
            accepted,
            stop: at(j),
        }
    }
}
