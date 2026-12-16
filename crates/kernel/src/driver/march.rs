//! The one loop (docs/design/principia_one_march.md, "The one loop"): every regulariser × stepper pair marched by one
//! loop around the regulariser box's `advance_interval` ([`crate::regularisation::interval`]), which lands on the sync
//! grid `Δ_sync`, and the stepper box's step inside it. The loop counts landings:
//!
//! ```text
//! k = 0; done = false; work = 0
//! while k < end && !done && work < work_bound:
//!     interval = G::advance_interval(carried, state, k)   // per-step watchers and the co-march hook inside
//!     work += interval.steps
//!     if interval.landed: k += 1; the per-landing consumers
//!     done = done || interval.end || cadence.done()
//! ```
//!
//! The regulariser `G` and the stepper `S` are type parameters, never a runtime switch, so a module compiled for one
//! pair holds that pair's code alone. Every march is on it: the GPU survey (`crate::stage::survey`), the CPU field, the
//! FTLE with its shadow as the co-march (`super::benettin`), and the callers that record a path through
//! [`march_watching`]'s per-step hook.
//!
//! **Chunks** ([`march_from`]): the loop starts at a landing from a [`Start`], fresh or resumed from what the last
//! chunk stored, and returns the [`Mark`] the next chunk resumes from. Chunks cut at any landings are the uncut march,
//! bit for bit: the stored `SimState` holds every register the loop carries across landings, but for the carried
//! regularised state (the caller's) and the state the cadence last left, which the mark holds.
//!
//! **Per step** (inside the interval): the cadence (failure, projection, energy and `L_z`, `I_max`, collision and the
//! `d_min` latch, word crossings), each step's tick ([`Cadence::clock`]) and the closure registers ([`Closing`]); per
//! block under `none`. **Per landing**: the escape window ([`Cadence::sample`], at index `k`, quantum `Δ_sync`), the
//! Welford sample (`h = Δ_sync`, count `k`), `θ̃` with its pole hold, and the co-march's renormalisation count
//! ([`CoMarch::on_landing`]). There are no idle passes.
//!
//! **A march that ends mid-interval** stores the state it latched, that interval not completed: Welford and `θ̃` hold
//! the last landing's. Its `t_end_step` is the stop's tick inside the interval (`super::ticks`).
//!
//! **What it writes** ([`finish`]): the label, the state, the readout and the counts, with `t_end_step` in ticks,
//! `saturated` from the substep law under `none` only (the regularised signals add theirs in
//! [`super::cadence::monitored`]), and `budget_bits` bit 31 where an interval hit the step cap.

use spirv_std::num_traits::Float;

use super::advance::{Advance, AdvanceParams, AdvanceReal, Cadence};
use super::cadence::monitored;
use super::carried::Carried;
use super::closure::Closure;
use super::failure::{self, Recorder};
use super::shape::{delta_dep, r_pole, theta_hold, Readout, ReadoutReal, NO_REFERENCE};
use super::substep::{NsubThresholds, Quantise, SubstepState};
use super::ticks::Ticks;
use super::welford::{self, Welford};
use crate::decode::Ic;
use crate::detect::collision::CollisionRadius;
use crate::detect::escape_rule::{DefaultRule, EscapeRule};
use crate::detect::label::{precedence, Events};
use crate::driver::cadence::{WordCadence, WrapperCadence};
use crate::generated::constants::{DISPATCH_CHUNK_SUBSTEPS, DT_STEP};
use crate::generated::links::LinkReal;
use crate::occupant::{State, Stepper};
use crate::payload::{
    bb_interval_capped, pack_times, sd_departed, sd_saturated, set_d_min_unset, set_dmin_pair,
    set_interval_capped, PayloadReal, SimStateBaseOf, SD_DMIN_PAIR_SENTINEL,
};
use crate::real::IeeeBits;
use crate::regularisation::budget::latch_exhausted;
use crate::regularisation::interval::{Regulariser, StepWatch};
use crate::regularisation::sync::{delta_sync, eta};
use crate::regularisation::Composed;
use crate::shape::{config_in_disc, shape};
use crate::word::WordBuffer;

/// The float type a march runs at: an occupant's ([`AdvanceReal`]), a payload's ([`PayloadReal`]), quantised for
/// the substep law's `d²` ([`Quantise`]), with the shape map's `Float` functions for the Welford `y`
/// ([`welford::y`]), and the shape readout's ([`ReadoutReal`]): f32 and f64.
pub trait WrapperReal: AdvanceReal + PayloadReal + Quantise + Float + ReadoutReal {}

impl<R: AdvanceReal + PayloadReal + Quantise + Float + ReadoutReal> WrapperReal for R {}

/// The sim-key values a march is built from (integrator_contract Part 3), constant across a dispatch; `SimUniforms`
/// carries them, and [`LoopUniforms::new`] makes the loop's values of them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WrapperUniforms<R> {
    /// The event times' tick `τ`, `max(1e-3, T/65535)` (Part 3), as the host computed it.
    pub dt_macro: R,
    /// The horizon in ticks, `⌈T/dt_macro⌉`, as the host computed it, at most 65535 (Part 5).
    pub horizon_steps: u32,
    /// The substep cap `N_max`, at least 1 and at most the table's maximum length (Part 3).
    pub n_max: u32,
    /// The sim key's `N_sub` thresholds (dd_integrator §3.3).
    pub thresholds: NsubThresholds,
}

/// A trajectory the loop marches beside the sample's own (dd_integrator §3.4): the Benettin shadow
/// ([`super::benettin`]). It is never the sample: nothing it does reaches the sample's state or its cadence.
///
/// The hook is the regulariser box's ([`Regulariser::CO_MARCH`]): `none` calls [`CoMarch::after_block`] per block. A
/// regulariser without the joint step never calls it, and a shadow beside one is not marched (its joint march is not built).
pub trait CoMarch<R: AdvanceReal> {
    /// Runs after the sample's block `block` under `none`: `start` the state it began from, `end` the state it reached,
    /// `params` the block's `dt_step` and `N_sub`, and `taken` the steps it took, `N_sub` unless its `done` cut the
    /// block short. `A` is the stepper.
    fn after_block<A: Advance>(
        &mut self,
        start: &State<R>,
        end: &State<R>,
        block: u32,
        params: &AdvanceParams<R>,
        taken: u32,
    );

    /// Runs at each landing on the sync grid, on the state `end` the sample landed with: the per-landing consumer of
    /// a trajectory beside the sample (the Benettin shadow's renormalisation count).
    #[inline]
    fn on_landing(&mut self, _end: &State<R>) {}
}

/// No trajectory beside the sample's.
impl<R: AdvanceReal> CoMarch<R> for () {
    #[inline]
    fn after_block<A: Advance>(
        &mut self,
        _start: &State<R>,
        _end: &State<R>,
        _block: u32,
        _params: &AdvanceParams<R>,
        _taken: u32,
    ) {
    }
}

/// The values the loop reads, constant across a dispatch.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LoopUniforms<R> {
    /// `Δ_sync`, the landing grid.
    pub delta_sync: R,
    /// `η`, the regularisers' step factor.
    pub eta: R,
    /// `none`'s step `dt_step`.
    pub dt_step: R,
    /// `none`'s blocks per interval, `M = Δ_sync/dt_step`.
    pub blocks: u32,
    /// The tick `τ` the event times are stored in: `dt_step`, or `T/65535` past `T = 65535·dt_step`.
    pub tick: R,
    /// The landings to the horizon, `⌊T/Δ_sync⌋`.
    pub landings: u32,
    /// `none`'s substep cap `N_max`.
    pub n_max: u32,
    /// `none`'s `N_sub` thresholds.
    pub thresholds: NsubThresholds,
    /// The steps an interval takes before its forced landing, [`DISPATCH_CHUNK_SUBSTEPS`].
    pub interval_cap: u32,
}

impl<R: WrapperReal> LoopUniforms<R> {
    /// The loop's values for the sim key `w` at `Δ_sync` and `η`: `τ` the key's `dt_macro` (the macro-step it
    /// stretches is the tick the event times stretch to), `dt_step` the register's `dt_macro_floor` at `R`, `M` its
    /// whole multiple in `Δ_sync` (the configuration refuses one that is not), and the landings `n_land` of the
    /// key's horizon.
    #[inline]
    pub fn new(w: &WrapperUniforms<R>, delta_sync: R, eta: R) -> Self {
        let dt_step = R::at_width(const { DT_STEP as f32 }, DT_STEP);
        let half = R::count(1) / R::count(2);
        let blocks = spirv_std::num_traits::Float::floor(delta_sync / dt_step + half).whole();
        let ticks = Ticks::new(delta_sync, w.dt_macro);
        LoopUniforms {
            delta_sync,
            eta,
            dt_step,
            blocks,
            tick: w.dt_macro,
            landings: ticks.landings(w.horizon_steps),
            n_max: w.n_max,
            thresholds: w.thresholds,
            interval_cap: DISPATCH_CHUNK_SUBSTEPS,
        }
    }

    /// [`LoopUniforms::new`] at the default `Δ_sync` and `η`.
    #[inline]
    pub fn defaults(w: &WrapperUniforms<R>) -> Self {
        Self::new(w, delta_sync::<R>(), eta::<R>())
    }

    /// The loop on `w`'s macro-step grid: `Δ_sync`, `dt_step` and the tick all `w.dt_macro`, one block an interval, a
    /// landing every macro-step to `w.horizon_steps`. A measurement of a stepper at a step other than the default's
    /// marches here, its `none` steps then the macro-steps `w` names.
    #[inline]
    pub fn macro_steps(w: &WrapperUniforms<R>) -> Self {
        LoopUniforms {
            delta_sync: w.dt_macro,
            eta: eta::<R>(),
            dt_step: w.dt_macro,
            blocks: 1,
            tick: w.dt_macro,
            landings: w.horizon_steps,
            n_max: w.n_max,
            thresholds: w.thresholds,
            interval_cap: DISPATCH_CHUNK_SUBSTEPS,
        }
    }
}

/// A pair's two boxes, named from its composed occupant: [`Composed<S, G>`]'s regulariser and stepper.
pub trait Pair {
    /// The regulariser box.
    type Reg: Regulariser;
    /// The stepper box.
    type Step: Stepper;
}

impl<S: Stepper, G: Regulariser> Pair for Composed<S, G> {
    type Reg = G;
    type Step = S;
}

/// A bare stepper is the `none` pair.
impl<S: Stepper> Pair for S {
    type Reg = crate::regularisation::NoRegularisation;
    type Step = S;
}

/// The closure registers, sampled per step (per block under `none`) at the step's tick.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Closing<R> {
    /// The registers and the departed bit.
    pub closure: Closure<R>,
    /// The previous sample's shape point.
    n_prev: [R; 3],
    /// `n̂(0)`.
    n_0: [R; 3],
}

impl<R: WrapperReal> StepWatch<R> for Closing<R> {
    /// A step's sample. A taken minimum's step is at least tick 1, so `closure_step ≠ 0` still reads "turned"
    /// (`super::closure`).
    #[inline]
    fn step(&mut self, s: &State<R>, tick: u32, _t: R) {
        let n = shape(s.r, s.m);
        let step = if tick > 1 { tick } else { 1 };
        self.closure = self
            .closure
            .sample(n, self.n_prev, self.n_0, step, delta_dep());
        self.n_prev = n;
    }
}

/// The loop's per-step watchers: the closure registers, with or without a caller's.
trait Watches<R>: StepWatch<R> {
    fn closing(&self) -> &Closing<R>;
}

impl<R: WrapperReal> Watches<R> for Closing<R> {
    #[inline]
    fn closing(&self) -> &Closing<R> {
        self
    }
}

/// The closure registers and a caller's watcher, told each step in that order.
struct Beside<'a, R, W> {
    closing: Closing<R>,
    extra: &'a mut W,
}

impl<R: WrapperReal, W: StepWatch<R>> StepWatch<R> for Beside<'_, R, W> {
    #[inline]
    fn step(&mut self, s: &State<R>, tick: u32, t: R) {
        self.closing.step(s, tick, t);
        self.extra.step(s, tick, t);
    }
}

impl<R: WrapperReal, W: StepWatch<R>> Watches<R> for Beside<'_, R, W> {
    #[inline]
    fn closing(&self) -> &Closing<R> {
        &self.closing
    }
}

/// `θ̃` with its pole hold, sampled at landings.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Winding<R> {
    theta: R,
    code: u32,
    n_prev: [R; 3],
    prev_inside: bool,
}

/// Where a march starts: from `t = 0`, or from the landing a chunk stopped on ([`Start::resumed`]). The loop's registers
/// at a landing, each of them either stored in the slot or recomputed bitwise from it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Start<R> {
    state: State<R>,
    seen: State<R>,
    k: u32,
    total: u32,
    capped: bool,
    substep: SubstepState,
    closing: Closing<R>,
    winding: Winding<R>,
    diffusion: Welford<R>,
}

impl<R: WrapperReal> Start<R> {
    /// The march of `ic` from `t = 0`.
    #[inline]
    pub fn fresh(ic: &Ic<R>) -> Self {
        let state = State {
            m: ic.m,
            r: ic.r,
            p: ic.p,
        };
        let n_0 = shape(ic.r, ic.m);
        Start {
            state,
            seen: state,
            k: 0,
            total: 0,
            capped: false,
            substep: SubstepState::default(),
            closing: Closing {
                closure: Closure::fresh(),
                n_prev: n_0,
                n_0,
            },
            winding: Winding {
                theta: R::default(),
                code: NO_REFERENCE,
                n_prev: n_0,
                prev_inside: config_in_disc(ic.r, ic.m, r_pole()),
            },
            diffusion: Welford::default(),
        }
    }

    /// The march of `ic` going on from the landing `mark.k`, which the last chunk stopped on and wrote as `stored`.
    ///
    /// The stored state is the interval's image, which the next interval starts from; the per-step watchers last saw
    /// the cadence's projection of it, `mark.seen`, and only the mark holds that (under a regulariser the two differ in
    /// their last bits). So the closure watcher's previous shape and the failure record's last finite state are
    /// `mark.seen`'s; `θ̃`'s previous shape is the stored state's, as the landing took it. The cadence is the caller's
    /// to hand `stored` ([`Cadence::resume`]), the carried state the caller's to keep.
    #[inline]
    pub fn resumed(ic: &Ic<R>, stored: &SimStateBaseOf<R>, mark: &Mark<R>) -> Self {
        let state = State {
            m: ic.m,
            r: stored.r,
            p: stored.p,
        };
        let seen = State {
            m: ic.m,
            r: mark.r,
            p: mark.p,
        };
        let n_0 = shape(ic.r, ic.m);
        Start {
            state,
            seen,
            k: mark.k,
            total: stored.total_substeps,
            capped: bb_interval_capped(stored.budget_bits),
            substep: SubstepState {
                saturated: sd_saturated(stored.packed_a),
                ..SubstepState::default()
            },
            closing: Closing {
                closure: Closure {
                    min: stored.closure_min,
                    step: u32::from(stored.closure_step),
                    departed: sd_departed(stored.packed_a),
                },
                n_prev: shape(mark.r, ic.m),
                n_0,
            },
            winding: Winding {
                theta: stored.theta,
                code: u32::from(stored._reserved),
                n_prev: shape(stored.r, ic.m),
                prev_inside: config_in_disc(stored.r, ic.m, r_pole()),
            },
            diffusion: Welford {
                mean_y: stored.mean_y,
                c_ty: stored.C_ty,
            },
        }
    }

    /// The landings completed at the start.
    #[inline]
    pub fn landings(&self) -> u32 {
        self.k
    }

    /// The positions the per-step watchers last saw: where a word's crossing detector starts.
    #[inline]
    pub fn seen_r(&self) -> [[R; 2]; 3] {
        self.seen.r
    }
}

/// What a chunk of the loop leaves beside the stored `SimState` and the carried state, for the next chunk to start from
/// ([`Start::resumed`]): the landings completed, and the state the cadence last left.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Mark<R> {
    /// The landings completed.
    pub k: u32,
    /// The positions the cadence last left.
    pub r: [[R; 2]; 3],
    /// The momenta.
    pub p: [[R; 2]; 3],
}

/// The march of `ic` by the pair `G × S` under `u`, from `t = 0` to landing `end` (at most `u.landings`), stopping at
/// the first landing past `work` counted steps (the module's note). `cadence` is owned and handed back, `co` marched
/// beside it, `carried` the trajectory's regularised state, started unregistered.
#[inline]
#[allow(clippy::too_many_arguments)]
pub fn march<G: Regulariser, S: Stepper, R: WrapperReal, C: Cadence<R>, M: CoMarch<R>>(
    ic: &Ic<R>,
    u: &LoopUniforms<R>,
    cadence: C,
    co: &mut M,
    carried: &mut Carried<R>,
    end: u32,
    work_bound: u32,
) -> (SimStateBaseOf<R>, C) {
    *carried = Carried::unregistered();
    let (out, cadence, _) =
        march_from::<G, S, R, C, M>(u, cadence, co, carried, Start::fresh(ic), end, work_bound);
    (out, cadence)
}

/// [`march`] with `watch` told every kept step's state, tick and physical time beside the loop's own watchers (per
/// block under `none`, per accepted step under a regulariser): the dense path an orbit is drawn or played from.
#[inline]
#[allow(clippy::too_many_arguments)]
pub fn march_watching<
    G: Regulariser,
    S: Stepper,
    R: WrapperReal,
    C: Cadence<R>,
    M: CoMarch<R>,
    W: StepWatch<R>,
>(
    ic: &Ic<R>,
    u: &LoopUniforms<R>,
    cadence: C,
    co: &mut M,
    carried: &mut Carried<R>,
    end: u32,
    work_bound: u32,
    watch: &mut W,
) -> (SimStateBaseOf<R>, C) {
    *carried = Carried::unregistered();
    let start = Start::fresh(ic);
    let watching = Beside {
        closing: start.closing,
        extra: watch,
    };
    let (out, cadence, _) =
        run::<G, S, R, C, M, _>(u, cadence, co, carried, start, watching, end, work_bound);
    (out, cadence)
}

/// The loop from `start` to landing `end` (at most `u.landings`), stopping at the first landing past `work_bound`
/// counted steps: [`march`]'s loop, from `t = 0` or from a chunk's landing, with the [`Mark`] the next chunk starts
/// from. A march cut into chunks at any landings is the uncut march, bit for bit, where each chunk after the first
/// starts from [`Start::resumed`] with the cadence handed the stored state and the carried state the last chunk left.
#[inline]
#[allow(clippy::too_many_arguments)]
pub fn march_from<G: Regulariser, S: Stepper, R: WrapperReal, C: Cadence<R>, M: CoMarch<R>>(
    u: &LoopUniforms<R>,
    cadence: C,
    co: &mut M,
    carried: &mut Carried<R>,
    start: Start<R>,
    end: u32,
    work_bound: u32,
) -> (SimStateBaseOf<R>, C, Mark<R>) {
    let closing = start.closing;
    run::<G, S, R, C, M, _>(u, cadence, co, carried, start, closing, end, work_bound)
}

/// [`march_from`]'s loop, `closing` the per-step watchers.
#[inline]
#[allow(clippy::too_many_arguments)]
fn run<G: Regulariser, S: Stepper, R: WrapperReal, C: Cadence<R>, M: CoMarch<R>, W: Watches<R>>(
    u: &LoopUniforms<R>,
    cadence: C,
    co: &mut M,
    carried: &mut Carried<R>,
    start: Start<R>,
    mut closing: W,
    end: u32,
    work_bound: u32,
) -> (SimStateBaseOf<R>, C, Mark<R>) {
    let ticks = Ticks::new(u.delta_sync, u.tick);
    let end = if end < u.landings { end } else { u.landings };
    let mut cadence = Recorder::new(cadence, &start.seen);
    let mut substep = start.substep;
    let n_0 = start.closing.n_0;
    let mut winding = start.winding;
    let mut diffusion = start.diffusion;
    let mut state = start.state;
    let (mut k, mut work, mut total) = (start.k, 0u32, start.total);
    let mut t_end = if start.k == 0 {
        0
    } else {
        ticks.landing(start.k)
    };
    let mut capped = start.capped;
    let (mut done, mut failed, mut exhausted) = (cadence.done(), false, false);
    while k < end && !done && work < work_bound {
        let out = G::advance_interval::<S, R, _, _, M>(
            carried,
            &mut substep,
            &state,
            k,
            u,
            &ticks,
            &mut cadence,
            &mut closing,
            co,
        );
        work += out.steps;
        total += out.accepted;
        capped = capped || out.capped;
        state = out.image;
        // A step the cadence read as non-finite fails the interval, whatever it reached.
        failed = out.failed || cadence.failure().fired;
        exhausted = out.exhausted;
        if out.landed && !failed {
            k += 1;
            t_end = ticks.landing(k);
            cadence.sample(&out.seen, k, u.delta_sync);
            diffusion = diffusion.update(welford::y(state.r, state.m, n_0), k, u.delta_sync);
            let n = shape(state.r, state.m);
            let inside = config_in_disc(state.r, state.m, r_pole());
            let (theta, code) = theta_hold(
                winding.theta,
                winding.code,
                winding.n_prev,
                winding.prev_inside,
                n,
                inside,
            );
            winding = Winding {
                theta,
                code,
                n_prev: n,
                prev_inside: inside,
            };
            co.on_landing(&state);
        } else {
            t_end = out.stop;
        }
        done = out.end || failed || !out.landed || cadence.done();
    }
    let last = *cadence.last();
    let (out, cadence) = finish(
        cadence,
        &state,
        Finish {
            k,
            landings: u.landings,
            t_end,
            total,
            substep,
            failed,
            exhausted,
            capped,
            diffusion,
            closure: closing.closing().closure,
            theta: winding.theta,
            code: winding.code,
            n_0,
        },
    );
    (
        out,
        cadence,
        Mark {
            k,
            r: last.r,
            p: last.p,
        },
    )
}

/// What [`finish`] writes.
struct Finish<R> {
    k: u32,
    landings: u32,
    t_end: u32,
    total: u32,
    substep: SubstepState,
    failed: bool,
    exhausted: bool,
    capped: bool,
    diffusion: Welford<R>,
    closure: Closure<R>,
    theta: R,
    code: u32,
    n_0: [R; 3],
}

/// The march's own write: its label, the state it stored (a failed march's last finite state), the readout and the
/// counts.
#[inline]
fn finish<R: WrapperReal, C: Cadence<R>>(
    cadence: Recorder<R, C>,
    state: &State<R>,
    f: Finish<R>,
) -> (SimStateBaseOf<R>, C) {
    let reached = if f.failed {
        super::advance::Reached::NonFinite
    } else {
        super::advance::Reached::Target
    };
    let failure = cadence.failure_at(reached, state);
    let latched =
        f.failed && !cadence.read_by_cadence() && !failure::state_bits(&state.r, &state.p).0;
    let events = Events {
        horizon: !(cadence.done() || f.failed || f.exhausted || f.k < f.landings),
        ..Events::default()
    };
    let described = precedence(&events).write(f.substep.packed_a(0));
    let packed_a = set_dmin_pair(set_d_min_unset(described), SD_DMIN_PAIR_SENTINEL);
    let stopped = if !failure.fired || latched {
        *state
    } else {
        *cadence.last()
    };
    let cadence = cadence.into_inner();
    let readout = Readout::resume(f.n_0, stopped.r, stopped.m, f.theta, f.code, f.closure);
    let budget_bits = set_interval_capped(latch_exhausted(0, f.exhausted), f.capped);
    let out = readout.store(SimStateBaseOf {
        r: stopped.r,
        p: stopped.p,
        mean_y: f.diffusion.mean_y,
        C_ty: f.diffusion.c_ty,
        packed_a,
        times: pack_times(f.t_end, 0),
        total_substeps: f.total,
        budget_bits,
        ..SimStateBaseOf::default()
    });
    let out = if failure.fired {
        failure::sim_failed(out, failure.detail)
    } else {
        out
    };
    (out, cadence)
}

/// Whether some interval of the stored sample's march hit the step cap: `budget_bits` bit 31.
#[inline]
pub fn interval_capped(budget_bits: u32) -> bool {
    bb_interval_capped(budget_bits)
}

/// The march of `ic` by the pair `P` under `u` to its horizon, `cadence` the caller's, owned and handed back
/// ([`super::advance::Lent`] for a borrowed one): [`march`] from an unregistered carried state, no co-march, no work
/// bound.
#[inline]
pub fn march_with<P: Pair, R: WrapperReal, C: Cadence<R>>(
    ic: &Ic<R>,
    u: &LoopUniforms<R>,
    cadence: C,
) -> (SimStateBaseOf<R>, C) {
    let mut carried = Carried::unregistered();
    march::<P::Reg, P::Step, R, C, ()>(ic, u, cadence, &mut (), &mut carried, u.landings, u32::MAX)
}

/// [`march_with`] with the word: `cadence` with crossing detection added at every step it follows
/// ([`WordCadence`]), the sample's word at `index` in `words`, empty at the start; `last_symbol` mirrored from the
/// word, then `cadence`'s own write ([`Cadence::finish`]).
#[inline]
pub fn march_word<P: Pair, R, C, B>(
    ic: &Ic<R>,
    u: &LoopUniforms<R>,
    cadence: C,
    index: usize,
    words: B,
) -> (SimStateBaseOf<R>, C, B)
where
    R: WrapperReal + LinkReal + IeeeBits,
    C: Cadence<R>,
    B: WordBuffer,
{
    let worded = WordCadence::new(cadence, &ic.r, index, words);
    let (out, worded) = march_with::<P, R, _>(ic, u, worded);
    let packed_a = worded.mirror_last_symbol(out.packed_a);
    let (cadence, words) = worded.into_parts();
    let out = cadence.finish(SimStateBaseOf { packed_a, ..out });
    (out, cadence, words)
}

/// The march of `ic` by the pair `P` under `u` with the wrapper's own cadence at `radius` and the stop option, to
/// landing `end`, with its monitored fields written ([`monitored`]): the survey's march on the one loop.
#[inline]
pub fn march_detecting<P: Pair, R: WrapperReal>(
    ic: &Ic<R>,
    u: &LoopUniforms<R>,
    radius: CollisionRadius,
    stop_on_escape: bool,
    end: u32,
) -> SimStateBaseOf<R> {
    march_rule::<P, R, DefaultRule<R>>(ic, u, radius, stop_on_escape, end)
}

/// [`march_detecting`] under the escape rule `E`.
#[inline]
pub fn march_rule<P: Pair, R: WrapperReal, E: EscapeRule<R>>(
    ic: &Ic<R>,
    u: &LoopUniforms<R>,
    radius: CollisionRadius,
    stop_on_escape: bool,
    end: u32,
) -> SimStateBaseOf<R> {
    let cadence = WrapperCadence::<R, E>::with_rule(&ic.m, &ic.r, &ic.p, radius)
        .stopping_on_escape(stop_on_escape);
    let mut carried = Carried::unregistered();
    let (out, cadence) =
        march::<P::Reg, P::Step, R, _, ()>(ic, u, cadence, &mut (), &mut carried, end, u32::MAX);
    monitored(out, &cadence)
}
