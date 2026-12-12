//! The fixed shared wrapper, `integrate(ic, uniforms) → SimState` (integrator_contract Part 1; systems_architecture §2,
//! the Physics rung, and § "The pixel's life"): it owns the loop, the horizon, the adaptive substepping and the
//! per-substep cadence, and calls the bound occupant through its one seam, `ADVANCE` ([`super::advance`]).
//!
//! **The loop's shape** (Part 1; gpu_determinism_note § "The discipline", rule 5). Two `while` loops, the macro-steps'
//! here and the substeps' in the occupant's `ADVANCE`, each with the `done` flag in its condition, the only exit
//! besides its count; no `break`, no `for`, and both bounded, the outer by `horizon_steps`, the inner by `N_sub`
//! (Part 2c rule 3).
//!
//! **The horizon is an integer counter** (dd_integrator §3.3; Part 5): the loop's macro-step counter, compared
//! with the sim key's `horizon_steps = ⌈T/dt_macro⌉`, which the host computes and dispatch holds to at most 65535
//! (Part 5). No float time is accumulated: `ADVANCE`'s times are the macro-step grid's indices.
//!
//! **Per macro-step** the wrapper chooses `N_sub` from the position-quantised `d²` of the state it starts from
//! ([`SubstepState::macro_step`]; dd_integrator §3.3), which the cadence gives it ([`Cadence::bucket_d2`]): the wrapper's
//! own forms it once per step, for the collision test and `dmin_pair` too (integrator_contract Part 7).
//! It then calls `ADVANCE` from `macro` to `macro + 1` with it and the cadence. The occupant reports the internal steps
//! it took, and `total_substeps` is their sum (Part 2a, Cost 2): the wrapper cannot verify it, so it is asserted by test
//! against the cadence's calls.
//!
//! **One input type, no other** (seam 3; scheduler_contract Part 1): the entry point takes the
//! decoded `(m, r, p)` and the sim key's uniforms, nothing else, so no chart, neighbour or parent state reaches the
//! march, and every sample integrates from its own decoded state. The occupant is a type parameter, a
//! baked variant (Part 3), so the wrapper's code holds no branch on which occupant is bound (seam 4).
//!
//! **What it writes** of the `SimState`: the state `(r, p)` where the march stopped; `total_substeps`; `saturated`
//! (descriptor bit 5); `state`, `bounded` where the loop ran to the horizon (Part 7: reaching `T` without a terminal is
//! `bounded`; there is no timeout state) and `running` where the cadence's `done` ended it, for the terminal's label to
//! replace, every label through one precedence and one write ([`crate::detect::label`]); and `t_end_step`, the completed macro-steps (Part 5, "Exact step-index timing invariant"; payload §2): a
//! macro-step counts once the occupant reports its target reached ([`Advance::advance_reaching`]), a stepper once its
//! `N_sub` substeps were all taken and an occupant that owns its time mapping once its march stopped on the sync grid
//! at or before the target (Part 2a, Cost 2), so one that `done` cut short does not, while the loop's counter
//! `macro`, which still advances past it, bounds the loop only. **A march that ended** ([`Reached::ended`]) is never
//! run on: the loop stops at the macro-step it ended in, which is not completed, its state the one the occupant
//! latched (Part 2a § "The sync grid is a fixed quantum of physical time": "a terminal event … still latches
//! at the step it fires on"). A spent budget leaves `state` `running`, as it stood, and sets the sticky
//! `budget_exhausted` bit of `budget_bits`, which also holds the two counted signals, `saturated` set when either fired
//! (Part 7; `crate::regularisation::budget`). A terminal found on the step the budget ran out is the outcome:
//! the march reads `done` before its budget, so the copy is labelled and the bit is never set beside a terminal.
//!
//! **A march that fails** ([`super::failure`]) ends on its first non-finite step: the cadence's per-step detection, or
//! a regularised march's own step-7 exit, which reports its cause by what failed ([`Cadence::non_finite`]; payload §2,
//! the contract's dated line of 13 Nov 2026). The macro-step it failed in is not completed, whatever the steps it took,
//! so it takes no Welford sample, shape readout or escape sample. The march keeps its record around the caller's cadence
//! ([`super::failure::Recorder`]) and writes `sim_failed` once, through [`super::failure::sim_failed`], the one writer:
//! the cause, the last finite state the cadence left, and every other field's failed-state value (payload §1).
//! [`integrate`] writes the monitored fields from
//! its cadence's monitor ([`monitored`]; Part 1, "COM projection and invariant monitoring"): `E_0` and `Lz_0`, stored
//! before the loop, and `packed_b`'s `dE_max` and `dLz_max`, the maxima latched at `Real` during the march and packed
//! once, here, in the `log16` form (payload §1, the precision rule's option (a)); `ΔE_final` and `ΔL_z` final are not stored, the read
//! side derives them from the final state (payload §5). [`monitored`] also writes the detector's: `dmin_pair`, the
//! latched pair (payload §2), `d_min`, the `√` of its latched least `d²`, a collision's `state` and `detail` over
//! `running`, and `coll_floor`, the collision test's floor over its near-firing states and the `d_min` state (Part 7,
//! [`crate::detect`]). The three latches are packed through [`super::latch::Latches`], which clamps
//! them and writes the failed-state values (payload §1). `integrate_with` writes `dmin_pair`'s sentinel, 3, and
//! `d_min` unset, so a run whose cadence latches nothing keeps them, and carries `t_dmin_step` from where it started;
//! [`monitored`] writes the cadence's `t_dmin_step`, the macro-step index of the latched least `d²`
//! ([`WrapperCadence::dmin_step`]), which the wrapper's clock stamps ([`Cadence::clock`]). [`monitored`] writes the
//! escape rule's too ([`crate::detect::escape_rule`]): where the rule's label is an escape, `state` `escape` and its
//! `detail`, the escaper's body index or 3, over `running` or `bounded` (an escape on the horizon's own boundary is an
//! escape): the live label at the march's end by default, a collision taking the sample over it, or under the stop
//! option the first label, which ended the march, before any collision (`super::cadence`'s note); and the lagged shape register, `_nhat_lag_0`, `_1`, `_2` (payload §1), which a re-boot
//! hands back to its cadence ([`Cadence::resume`]). The escape test runs at the occupant's sampling
//! points ([`Cadence::sample`]): the wrapper reports each completed macro-step under an occupant that marches the
//! macro-step grid, and an occupant that owns its time mapping reports its sync boundaries from inside its march
//! ([`Advance::OWN_SAMPLING`]). The shape readout's fields, `theta`, `_reserved`, `closure_min`, `closure_step` and the departed bit,
//! are written by [`super::shape::Readout::store`] (below).
//!
//! **`r_coll`** (Part 7): [`integrate_detecting`] takes the sim key's collision threshold ([`CollisionRadius`]),
//! carried beside the loop's uniforms, and [`integrate`] is the run at `r_coll = 0`, Part 7's "refuse to regularise",
//! where no collision fires.
//!
//! **The Welford diffusion** (dd_simstate_payload §4; dd_integrator §3.5; [`super::welford`]): after each completed
//! macro-step that completes a landing on the sync grid, on the state the occupant returns (post-projection), the
//! wrapper takes the sample `y` against the IC's shape `n̂(r_0, m)`, which it derives once from `ic` before the loop,
//! and updates `mean_y` and `C_ty` with the landing count `n` and `h = Δ_sync`, the one march's forms
//! ([`super::march`]), so the read side's `n_land` of `t_end_step` is the count its slope divides by.
//!
//! **The shape readout** (dd_integrator §3.7; Part 1's `expose_state_readout`; [`super::shape`]): after each completed
//! macro-step, on the same state, the wrapper derives the shape point from the positions and masses and advances `θ̃`
//! with its pole hold in `_reserved` and the closure registers with the departed bit, and writes them into the
//! `SimState`. As the Welford sample, a macro-step that `done` cut short takes none, so `θ̃` and the closure are those
//! of the last completed macro-step and `closure_step` never exceeds `t_end_step`.
//!
//! **A resumed march** ([`integrate_resumed_with`]): from a stored `SimState` of the same `ic`, at its `t_end_step`, the
//! wrapper reloads the state `(r, p)`, `total_substeps`, the sticky `saturated` bit, the Welford co-moments and the
//! readout ([`super::shape::Readout::load`]), and marches on; a march split into any number of resumed calls writes
//! these fields bit-identically to one call, however the march is split into dispatches. The cadence is the
//! caller's; the wrapper hands it the stored state before the first step ([`Cadence::resume`]), and the wrapper's own
//! reloads everything else it keeps across macro-steps from it: the escape register, the monitor, the collision
//! detector with its exact `d_min` latch and floor codes, the `t_dmin_step` stamp and the regularised drift
//! (`super::cadence`'s note, "A re-boot"). So a cadence built from the IC and the sim key alone, handed a stored state,
//! marches on as the uncut march's own cadence would: the payload is a pure function of `(IC, sim key, t)`, however the
//! march is split (scheduler_contract Part 1; `tests/payload_purity.rs`). A stored sample that is finished is handed back word for word, never marched (`super::terminal`).
//!
//! **The carried regularised state** ([`Carried`]; Part 2a): the wrapper passes the trajectory's buffer into every
//! `ADVANCE` call ([`Advance::advance_carrying`]), so an occupant that registers once, Heggie or logH, registers at `t = 0` and
//! marches on from its own state at every later call. A run from its IC starts the buffer unregistered. Like the
//! cadence, the buffer is the caller's to resume: [`integrate_carrying`] hands it back beside the `SimState`, and
//! [`integrate_resumed_carrying`] takes it up again with the stored `SimState`, bitwise the uncut march. A resume with
//! no buffer ([`integrate_resumed_with`]) starts one unregistered, which under such an occupant is a re-registration
//! from the stored `(r, p)`, not the march registered once: it is for occupants that carry nothing.

use spirv_std::num_traits::Float;

use super::advance::{Advance, AdvanceParams, AdvanceReal, Cadence, Lent, Reached};
use super::cadence::{WordCadence, WrapperCadence};
use super::carried::Carried;
use super::failure::{self, Recorder};
use super::latch::{march_bits, persist_de_reg, Latches};
use super::shape::{Readout, ReadoutReal};
use super::substep::{NsubThresholds, Quantise, SubstepState};
use super::welford::{self, Welford};
use crate::decode::Ic;
use crate::detect::collision::CollisionRadius;
use crate::detect::escape_rule::EscapeRule;
use crate::detect::label::{precedence, Events, Fired};
use crate::generated::links::LinkReal;
use crate::occupant::{Geom, State};
use crate::payload::{
    bb_budget_exhausted, pack_times, sd_detail, sd_is_failed, sd_saturated, sd_state, set_I_max,
    set_coll_floor, set_d_min_unset, set_dmin_pair, set_saturated, set_t_dmin_step, tm_t_dmin_step,
    tm_t_end_step, DminCounters, PayloadReal, SimStateBaseOf, SD_DMIN_PAIR_SENTINEL, STATE_BOUNDED,
};
use crate::payload::{landings, SYNC_QUANTUM};
use crate::real::IeeeBits;
use crate::regularisation::budget::latch_exhausted;
use crate::regularisation::sync::delta_sync;
use crate::shape::shape;
use crate::word::WordBuffer;

/// The float type the wrapper runs at: an occupant's ([`AdvanceReal`]), a payload's ([`PayloadReal`]), quantised for
/// the substep law's `d²` ([`Quantise`]), with the shape map's `Float` functions for the Welford `y`
/// ([`welford::y`]), and the shape readout's ([`ReadoutReal`]): f32 and f64.
pub trait WrapperReal: AdvanceReal + PayloadReal + Quantise + Float + ReadoutReal {}

impl<R: AdvanceReal + PayloadReal + Quantise + Float + ReadoutReal> WrapperReal for R {}

/// The sim-key values the wrapper's loop reads (integrator_contract Part 3, "Wrapper config — the loop"), constant
/// across a dispatch; `SimUniforms` carries them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WrapperUniforms<R> {
    /// The macro-step, `max(1e-3, T/65535)` (Part 3), as the host computed it.
    pub dt_macro: R,
    /// `horizon_steps = ⌈T/dt_macro⌉`, as the host computed it, at most 65535 (Part 5).
    pub horizon_steps: u32,
    /// The substep cap `N_max`, at least 1 and at most the table's maximum length (Part 3).
    pub n_max: u32,
    /// The sim key's `N_sub` thresholds (dd_integrator §3.3).
    pub thresholds: NsubThresholds,
}

/// The integration of `ic` under the sim key's `uniforms` by the occupant `A` at `r_coll = 0`, where no collision
/// fires ([`CollisionRadius::none`]): [`integrate_detecting`].
#[inline]
pub fn integrate<A: Advance, R: WrapperReal>(
    ic: &Ic<R>,
    uniforms: &WrapperUniforms<R>,
) -> SimStateBaseOf<R> {
    integrate_detecting::<A, R>(ic, uniforms, CollisionRadius::none())
}

/// The integration of `ic` under the sim key's `uniforms` and collision threshold `radius` by the occupant `A`, with
/// the wrapper's own cadence ([`WrapperCadence::with_radius`]), built from `ic` before the loop, its detectors run on
/// `ic` there: [`integrate_with`], then the monitored and detected fields ([`monitored`]). An `ic` already inside
/// `r_coll` takes no step and is labelled `collision` at `t_end_step = 0` (integrator_contract Part 5).
#[inline]
pub fn integrate_detecting<A: Advance, R: WrapperReal>(
    ic: &Ic<R>,
    uniforms: &WrapperUniforms<R>,
    radius: CollisionRadius,
) -> SimStateBaseOf<R> {
    integrate_detecting_rule::<A, R, crate::detect::escape_rule::DefaultRule<R>>(
        ic, uniforms, radius, false,
    )
}

/// [`integrate_detecting`] under the escape rule `E` (`crate::detect::escape_rule`), selected as the occupant `A` is,
/// and the stop option `stop_on_escape` (`super::cadence`'s note: off, the default, the escape label is live; on, the
/// first label stops the march and stays): the wrapper's cadence holds `E` in place of the default rule, and nothing
/// else changes.
#[inline]
pub fn integrate_detecting_rule<A: Advance, R: WrapperReal, E: EscapeRule<R>>(
    ic: &Ic<R>,
    uniforms: &WrapperUniforms<R>,
    radius: CollisionRadius,
    stop_on_escape: bool,
) -> SimStateBaseOf<R> {
    let mut cadence = WrapperCadence::<R, E>::with_rule(&ic.m, &ic.r, &ic.p, radius)
        .stopping_on_escape(stop_on_escape);
    let out = integrate_with::<A, R, WrapperCadence<R, E>>(ic, uniforms, &mut cadence);
    monitored(out, &cadence)
}

/// [`integrate_detecting`] stopped at the sample's own stop index `k_stop`, a macro-step index on the same grid as the
/// horizon: the march takes at most `k_stop` macro-steps and never passes the horizon, so `k_stop ≥ horizon_steps` is
/// [`integrate_detecting`] bit for bit. Nothing in the march reads the horizon but its last step, so a sample stopped
/// at `k_stop` below it holds the words of a run whose horizon is `k_stop`, its state label aside: `running` here, as
/// the wrapper labels any march stopped short of the horizon, where that run is `bounded`. The time coordinate's stop
/// (`engine::time_coordinate`) reads that `running` at `t_end_step = k_stop` as "reached its time".
///
/// `stop_on_escape` is the sim key's stop option ([`integrate_detecting_rule`]'s): on, a first escape label before
/// `k_stop` ends the march there and stays, as it ends the run to the horizon.
#[inline]
pub fn integrate_detecting_to<A: Advance, R: WrapperReal>(
    ic: &Ic<R>,
    uniforms: &WrapperUniforms<R>,
    radius: CollisionRadius,
    k_stop: u32,
    stop_on_escape: bool,
) -> SimStateBaseOf<R> {
    let cadence =
        WrapperCadence::with_radius(&ic.m, &ic.r, &ic.p, radius).stopping_on_escape(stop_on_escape);
    let mut carried = Carried::unregistered();
    let (out, cadence) =
        integrate_owned_for::<A, R, WrapperCadence<R>>(ic, uniforms, cadence, &mut carried, k_stop);
    monitored(out, &cadence)
}

/// `out` with the monitored fields of the run `cadence` followed (Part 1, "COM projection and invariant monitoring";
/// payload §1, §2): `E_0` and `Lz_0` as stored before the loop, and `packed_b` holding `dE_max = max|ΔE|` and
/// `dLz_max = max|ΔL_z|`, rounded to f32 and then packed in the `log16` form; `dE_reg`, the regularised drift's
/// final value and maximum as the occupant reported them, or the Cartesian ones where it reported none; and
/// `budget_bits`' two counts, `saturated` set when either fired; and its
/// detector's fields (Part 7; [`crate::detect::collision::Detector::label`]): `dmin_pair` the latched pair, `d_min` the
/// `√` of the latched least `d²`, the IC's included, so a start already collided stores its least separation,
/// and where a collision fired, `state` `collision` and its `detail`; and `coll_floor`, the floor's record
/// ([`crate::detect::collision::Detector::floor_code`]; Part 7). The latches are packed by
/// [`Latches::persist`] (payload §1's semantics (a)). Rounding the `Real` maxima to f32 at write-out gives what an f32
/// latch of the f32-rounded drifts would hold, since rounding is monotone.
///
/// **A failed run** is marked, never stored as measured: where the cadence recorded a failure (its per-step detection,
/// or a regularised march's step-7 exit it was told of; [`super::failure`]), `state` `sim_failed` with that cause, over
/// a collision too (`sim_failed` first); where it recorded none and `out` is already `sim_failed`, `out`'s cause. Either
/// way the one writer, [`super::failure::sim_failed`], writes every field's failed-state value (payload §1): the
/// latches 0.0 in both drift halves and `d_min` unset, `dmin_pair` 3, `coll_floor` 0, `t_dmin_step` 0, and no
/// f32 field holds the non-finite value that failed it, `E_0` and `Lz_0` included. The label is [`precedence`]'s, of
/// the failure, the cadence's terminals with their step ordinals and the horizon.
///
/// **A finished stored sample handed back** by a resumed call (`super::terminal`; [`Cadence::latched`]) is returned as
/// it is: the cadence followed no run, and its write would replace the stored label and latches with a fresh
/// cadence's.
///
/// The `d_min` counters [`Latches::persist`] counts into are a pair of this write's own: the latch admits no NaN `d²`
/// and the detector's quantised `d²` is never negative (`crate::driver::substep::square`), so `√` gives neither a NaN
/// nor a negative value and neither counter can count here.
#[inline]
pub fn monitored<R: WrapperReal, E: EscapeRule<R>>(
    out: SimStateBaseOf<R>,
    cadence: &WrapperCadence<R, E>,
) -> SimStateBaseOf<R> {
    if cadence.handed_back() {
        out
    } else {
        written(out, cadence)
    }
}

/// [`monitored`]'s write of a run the cadence followed.
#[inline]
fn written<R: WrapperReal, E: EscapeRule<R>>(
    out: SimStateBaseOf<R>,
    cadence: &WrapperCadence<R, E>,
) -> SimStateBaseOf<R> {
    let m = cadence.monitor_state();
    let detector = cadence.detector();
    let [lag_0, lag_1, lag_2] = cadence.escape().lagged();
    // The cadence's own record of a failure first; a march's failure it was not told of keeps the march's cause.
    let own = cadence.failure();
    let failure = if own.fired {
        own
    } else if sd_is_failed(out.packed_a) {
        Fired::at(0, sd_detail(out.packed_a))
    } else {
        Fired::none()
    };
    // An exhausted march is undetermined, `running` (`crate::regularisation::budget`): an escape the cadence holds
    // pending is not written over it.
    let pending = cadence.events();
    let events = Events {
        failed: failure,
        horizon: sd_state(out.packed_a) == STATE_BOUNDED,
        escape: if bb_budget_exhausted(out.budget_bits) {
            Fired::none()
        } else {
            pending.escape
        },
        ..pending
    };
    // `saturated` is set when either of the regularised march's counted signals fired.
    let signals = cadence.signal_counts();
    let described = set_saturated(out.packed_a, sd_saturated(out.packed_a) || signals.fired());
    let labelled = precedence(&events).write(set_dmin_pair(described, detector.latch().pair()));
    let mut latches = Latches::unset();
    latches.separation_squared(detector.latch().d2());
    latches.drift(m.de_max().quantise(), m.dlz_max().quantise());
    let (packed_a, packed_b) = latches.persist(labelled, &DminCounters::new());
    // The Chazy latch's stored level (chazy drill-down §6): the greater of a resumed march's stored level and its
    // own maximum's, so a split march stores the uncut one's. A failed run's is replaced below (`failure::sim_failed`).
    let packed_a = set_I_max(packed_a, cadence.i_max().code());
    // The regularised drift, or the Cartesian where no regularised one was reported (regularisation off, the two
    // energies one). A failed run's is replaced by the failed-state value below (`failure::sim_failed`).
    let reg = cadence.regularised();
    let (last, max) = if reg.seen() {
        (reg.last().quantise(), reg.max().quantise())
    } else {
        (m.de_final().quantise(), m.de_max().quantise())
    };
    let measured = SimStateBaseOf {
        E_0: m.e_0(),
        Lz_0: m.lz_0(),
        packed_a,
        packed_b,
        budget_bits: signals.write(out.budget_bits),
        dE_reg: persist_de_reg(false, last, max),
        coll_floor_bits: set_coll_floor(out.coll_floor_bits, detector.floor_code()),
        times: set_t_dmin_step(out.times, cadence.dmin_step()),
        _nhat_lag_0: lag_0,
        _nhat_lag_1: lag_1,
        _nhat_lag_2: lag_2,
        // The exact `d_min` latch and the floor's two codes and the drift's reported flag, which the f16 `d_min`,
        // `coll_floor` and `dE_reg` do not hold exactly, for a re-boot to reload (payload §1, "Payload purity").
        _dmin_d2: detector.latch().d2().to_bits(),
        _march_bits: march_bits(detector.near_code(), detector.latched_code(), reg.seen()),
        ..out
    };
    if failure.fired {
        failure::sim_failed(measured, failure.detail)
    } else {
        measured
    }
}

/// The integration of `ic` under `uniforms` by the occupant `A` with its word: `cadence` the per-substep callback, with
/// crossing detection added at every accepted substep ([`WordCadence`]), the sample's word at `index` in `words`, empty
/// at the start. The returned descriptor's `last_symbol` mirrors the word (payload §3).
#[inline]
pub fn integrate_word<A, R, C, B>(
    ic: &Ic<R>,
    uniforms: &WrapperUniforms<R>,
    cadence: &mut C,
    index: usize,
    words: &mut B,
) -> SimStateBaseOf<R>
where
    A: Advance,
    R: WrapperReal + LinkReal + IeeeBits,
    C: Cadence<R>,
    B: WordBuffer + ?Sized,
{
    let word_cadence = WordCadence::new(Lent(cadence), &ic.r, index, Lent(words));
    let mut carried = Carried::unregistered();
    let steps = uniforms.horizon_steps;
    let (out, word_cadence) =
        integrate_owned_for::<A, R, _>(ic, uniforms, word_cadence, &mut carried, steps);
    let packed_a = word_cadence.mirror_last_symbol(out.packed_a);
    let (Lent(cadence), _) = word_cadence.into_parts();
    cadence.finish(SimStateBaseOf { packed_a, ..out })
}

/// [`integrate_word`] stopped at the sample's stop index `k_stop`, as [`integrate_detecting_to`] stops: at most `k_stop`
/// macro-steps, never past the horizon, so `k_stop ≥ horizon_steps` is [`integrate_word`] bit for bit.
#[inline]
pub fn integrate_word_to<A, R, C, B>(
    ic: &Ic<R>,
    uniforms: &WrapperUniforms<R>,
    cadence: &mut C,
    index: usize,
    words: &mut B,
    k_stop: u32,
) -> SimStateBaseOf<R>
where
    A: Advance,
    R: WrapperReal + LinkReal + IeeeBits,
    C: Cadence<R>,
    B: WordBuffer + ?Sized,
{
    let (out, _, _) = integrate_word_owned_to::<A, R, _, _>(
        ic,
        uniforms,
        Lent(cadence),
        index,
        Lent(words),
        k_stop,
    );
    out
}

/// [`integrate_word_to`] with the cadence and the word buffer owned, both handed back: the GPU march's entry, which
/// builds its cadence by value (no struct on its path may hold a pointer; [`Lent`]).
#[inline]
pub fn integrate_word_owned_to<A, R, C, B>(
    ic: &Ic<R>,
    uniforms: &WrapperUniforms<R>,
    cadence: C,
    index: usize,
    words: B,
    k_stop: u32,
) -> (SimStateBaseOf<R>, C, B)
where
    A: Advance,
    R: WrapperReal + LinkReal + IeeeBits,
    C: Cadence<R>,
    B: WordBuffer,
{
    let word_cadence = WordCadence::new(cadence, &ic.r, index, words);
    let mut carried = Carried::unregistered();
    let (out, word_cadence) =
        integrate_owned_for::<A, R, _>(ic, uniforms, word_cadence, &mut carried, k_stop);
    let packed_a = word_cadence.mirror_last_symbol(out.packed_a);
    let (cadence, words) = word_cadence.into_parts();
    let out = cadence.finish(SimStateBaseOf { packed_a, ..out });
    (out, cadence, words)
}

/// The integration of `ic` under `uniforms` by the occupant `A`, `cadence` the per-substep callback it passes in
/// (integrator_contract Part 1's loop, under `ADVANCE`; the module's note). The run starts from `ic` alone, and no
/// other trajectory marches beside it: [`integrate_with_co`] with none.
#[inline]
pub fn integrate_with<A: Advance, R: WrapperReal, C: Cadence<R>>(
    ic: &Ic<R>,
    uniforms: &WrapperUniforms<R>,
    cadence: &mut C,
) -> SimStateBaseOf<R> {
    integrate_with_co::<A, R, C, ()>(ic, uniforms, cadence, &mut ())
}

/// [`integrate_with`], with the trajectory's carried regularised state handed back in `carried` (the module's note):
/// the buffer is set unregistered, as a run from its IC starts it, and holds what the occupant carried where the
/// march stopped, its re-registration count with it. The `SimState` is [`integrate_with`]'s, bit for bit.
#[inline]
pub fn integrate_carrying<A: Advance, R: WrapperReal, C: Cadence<R>>(
    ic: &Ic<R>,
    uniforms: &WrapperUniforms<R>,
    cadence: &mut C,
    carried: &mut Carried<R>,
) -> SimStateBaseOf<R> {
    integrate_carrying_for::<A, R, C>(ic, uniforms, cadence, carried, uniforms.horizon_steps)
}

/// [`integrate_carrying`] stopped after at most `steps` macro-steps, never past the horizon: a sample's first dispatch
/// from its IC under a frame budget, which a later dispatch takes up ([`integrate_resumed_carrying`]). A march that
/// stops short of the horizon is `running`; `steps = 0` is the sample at `t = 0`, its detectors run on the IC.
#[inline]
pub fn integrate_carrying_for<A: Advance, R: WrapperReal, C: Cadence<R>>(
    ic: &Ic<R>,
    uniforms: &WrapperUniforms<R>,
    cadence: &mut C,
    carried: &mut Carried<R>,
    steps: u32,
) -> SimStateBaseOf<R> {
    integrate_owned_for::<A, R, _>(ic, uniforms, Lent(cadence), carried, steps).0
}

/// [`integrate_carrying_for`] with the cadence owned and handed back: the GPU march's entry, which builds its cadence
/// by value (no struct on its path may hold a pointer; [`Lent`]).
#[inline]
pub fn integrate_owned_for<A: Advance, R: WrapperReal, C: Cadence<R>>(
    ic: &Ic<R>,
    uniforms: &WrapperUniforms<R>,
    cadence: C,
    carried: &mut Carried<R>,
    steps: u32,
) -> (SimStateBaseOf<R>, C) {
    integrate_owned_for_work::<A, R, C>(ic, uniforms, cadence, carried, steps, NO_WORK_LIMIT)
}

/// [`integrate_owned_for`] that also stops at the first macro-step boundary where `work` substeps have been taken
/// ([`integrate_resumed_owned_work`]).
#[inline]
pub fn integrate_owned_for_work<A: Advance, R: WrapperReal, C: Cadence<R>>(
    ic: &Ic<R>,
    uniforms: &WrapperUniforms<R>,
    cadence: C,
    carried: &mut Carried<R>,
    steps: u32,
    work: u32,
) -> (SimStateBaseOf<R>, C) {
    *carried = Carried::unregistered();
    let end = if steps < uniforms.horizon_steps {
        steps
    } else {
        uniforms.horizon_steps
    };
    march::<A, R, C, ()>(
        uniforms,
        cadence,
        &mut (),
        Start::fresh(ic),
        end,
        work,
        carried,
    )
}

/// No bound on the substeps a march takes: the work test never fires.
const NO_WORK_LIMIT: u32 = u32::MAX;

/// [`integrate_with_co`] with the cadence owned and handed back, as [`integrate_owned_for`] hands it: the GPU march's
/// entry for a run with a trajectory beside it, which holds no pointer in a struct.
#[inline]
pub fn integrate_owned_co<A: Advance, R: WrapperReal, C: Cadence<R>, M: CoMarch<R>>(
    ic: &Ic<R>,
    uniforms: &WrapperUniforms<R>,
    cadence: C,
    co: &mut M,
) -> (SimStateBaseOf<R>, C) {
    let mut carried = Carried::unregistered();
    let end = uniforms.horizon_steps;
    march::<A, R, C, M>(
        uniforms,
        cadence,
        co,
        Start::fresh(ic),
        end,
        NO_WORK_LIMIT,
        &mut carried,
    )
}

/// A trajectory the wrapper marches beside the sample's own, macro-step by macro-step (dd_integrator §3.4: the
/// wrapper runs the per-`STEP` sequence on every marching trajectory it owns): the Benettin shadow
/// ([`super::benettin`]). It is never the sample: nothing it does reaches the sample's state or its cadence.
pub trait CoMarch<R: AdvanceReal> {
    /// Runs after the sample's macro-step from the grid's `t_now`: `start` the state it began from, `end` the state it
    /// reached, `params` its `dt_macro` and `N_sub`, and `taken` the substeps it took, `N_sub` unless its `done` cut
    /// the macro-step short. `A` is the bound occupant. For a stepper `taken == N_sub` is exactly the macro-step
    /// completed ([`Reached::by_count`], what the wrapper counts); under an occupant that owns its time mapping the
    /// shadow's joint step is [`crate::regularisation::heggie_joint`]'s (Heggie × RK4), its joint march not yet
    /// built, and no caller marches a shadow beside one.
    fn after_macro<A: Advance>(
        &mut self,
        start: &State<R>,
        end: &State<R>,
        t_now: u32,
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
    fn after_macro<A: Advance>(
        &mut self,
        _start: &State<R>,
        _end: &State<R>,
        _t_now: u32,
        _params: &AdvanceParams<R>,
        _taken: u32,
    ) {
    }
}

/// [`integrate_with`], with `co` marched beside the sample: after each macro-step the sample takes, `co` is handed
/// the macro-step's start and end states, its parameters and the substeps taken ([`CoMarch::after_macro`]).
#[inline]
pub fn integrate_with_co<A: Advance, R: WrapperReal, C: Cadence<R>, M: CoMarch<R>>(
    ic: &Ic<R>,
    uniforms: &WrapperUniforms<R>,
    cadence: &mut C,
    co: &mut M,
) -> SimStateBaseOf<R> {
    let mut carried = Carried::unregistered();
    let end = uniforms.horizon_steps;
    march::<A, R, _, M>(
        uniforms,
        Lent(cadence),
        co,
        Start::fresh(ic),
        end,
        NO_WORK_LIMIT,
        &mut carried,
    )
    .0
}

/// The march resumed from `stored`, a `SimState` this wrapper wrote for the same `ic` under the same `uniforms`, for at
/// most `steps` more macro-steps, never past the horizon (the module's note): from `stored`'s state at its
/// `t_end_step`, with its `total_substeps`, `saturated` bit, Welford co-moments, `θ̃`, `_reserved`, closure registers and
/// departed bit, and `cadence` the caller's, handed `stored` first ([`Cadence::resume`]). A march that stops short of the
/// horizon is `running`. A `stored` that is finished ([`super::terminal::finished`]) is returned as it is, every word,
/// with no step taken and no cadence call.
///
/// No carried state is resumed: the occupant is handed an unregistered buffer (the module's note).
#[inline]
pub fn integrate_resumed_with<A: Advance, R: WrapperReal, C: Cadence<R>>(
    ic: &Ic<R>,
    uniforms: &WrapperUniforms<R>,
    cadence: &mut C,
    stored: &SimStateBaseOf<R>,
    steps: u32,
) -> SimStateBaseOf<R> {
    let mut carried = Carried::unregistered();
    integrate_resumed_carrying::<A, R, C>(ic, uniforms, cadence, stored, &mut carried, steps)
}

/// [`integrate_resumed_with`], with the trajectory's carried regularised state resumed too (the module's note): the
/// occupant marches on from `carried`, the buffer the wrapper handed back with `stored`, both of the same trajectory
/// at the same macro-step, and its state where this march stops is written there. A march split into any number of
/// these calls is the uncut march, bit for bit, in the `SimState` and in the buffer.
#[inline]
pub fn integrate_resumed_carrying<A: Advance, R: WrapperReal, C: Cadence<R>>(
    ic: &Ic<R>,
    uniforms: &WrapperUniforms<R>,
    cadence: &mut C,
    stored: &SimStateBaseOf<R>,
    carried: &mut Carried<R>,
    steps: u32,
) -> SimStateBaseOf<R> {
    integrate_resumed_owned::<A, R, _>(ic, uniforms, Lent(cadence), stored, carried, steps).0
}

/// [`integrate_resumed_carrying`] with the cadence owned and handed back: the GPU march's entry, which builds its
/// cadence by value (no struct on its path may hold a pointer; [`Lent`]).
#[inline]
pub fn integrate_resumed_owned<A: Advance, R: WrapperReal, C: Cadence<R>>(
    ic: &Ic<R>,
    uniforms: &WrapperUniforms<R>,
    cadence: C,
    stored: &SimStateBaseOf<R>,
    carried: &mut Carried<R>,
    steps: u32,
) -> (SimStateBaseOf<R>, C) {
    integrate_resumed_owned_work::<A, R, C>(
        ic,
        uniforms,
        cadence,
        stored,
        carried,
        steps,
        NO_WORK_LIMIT,
    )
}

/// [`integrate_resumed_owned`] that also stops at the first macro-step boundary where `work` substeps have been taken
/// since the call began: a bound on the thread's work in one dispatch, whatever the occupant's steps per macro-step.
/// `work` is at least 1 in practice, so a call takes at least one macro-step. Stopping and resuming at any boundary is
/// the uncut march, bit for bit.
#[inline]
pub fn integrate_resumed_owned_work<A: Advance, R: WrapperReal, C: Cadence<R>>(
    ic: &Ic<R>,
    uniforms: &WrapperUniforms<R>,
    mut cadence: C,
    stored: &SimStateBaseOf<R>,
    carried: &mut Carried<R>,
    steps: u32,
    work: u32,
) -> (SimStateBaseOf<R>, C) {
    if super::terminal::finished(
        stored.packed_a,
        stored.times,
        stored.budget_bits,
        uniforms.horizon_steps,
        cadence.escape_final(),
    ) {
        cadence.latched();
        (*stored, cadence)
    } else {
        resume_march::<A, R, C>(ic, uniforms, cadence, stored, carried, steps, work)
    }
}

/// [`integrate_resumed_carrying`] of a march still running: the cadence handed `stored` ([`Cadence::resume`]), then the
/// march from `stored`'s state.
#[inline]
fn resume_march<A: Advance, R: WrapperReal, C: Cadence<R>>(
    ic: &Ic<R>,
    uniforms: &WrapperUniforms<R>,
    mut cadence: C,
    stored: &SimStateBaseOf<R>,
    carried: &mut Carried<R>,
    steps: u32,
    work: u32,
) -> (SimStateBaseOf<R>, C) {
    cadence.resume(stored);
    let completed = tm_t_end_step(stored.times);
    let start = Start {
        state: State {
            m: ic.m,
            r: stored.r,
            p: stored.p,
        },
        completed,
        t_dmin_step: tm_t_dmin_step(stored.times),
        total_substeps: stored.total_substeps,
        saturated: sd_saturated(stored.packed_a),
        diffusion: Welford {
            mean_y: stored.mean_y,
            c_ty: stored.C_ty,
        },
        readout: Readout::load(stored, shape(ic.r, ic.m), ic.m),
    };
    // The guard is written out, not as `saturating_sub`, for rust-gpu, as `Advance::advance`'s is.
    #[allow(clippy::implicit_saturating_sub)]
    let left = if uniforms.horizon_steps > completed {
        uniforms.horizon_steps - completed
    } else {
        0
    };
    let end = if steps < left {
        completed + steps
    } else {
        uniforms.horizon_steps
    };
    march::<A, R, _, ()>(uniforms, cadence, &mut (), start, end, work, carried)
}

/// Where a march starts: the state, the completed macro-steps, `total_substeps` and `saturated` so far, the Welford
/// co-moments and the shape readout. A fresh run's is the IC's with every count 0; a resumed run's is a stored
/// `SimState`'s.
struct Start<R> {
    state: State<R>,
    completed: u32,
    t_dmin_step: u32,
    total_substeps: u32,
    saturated: bool,
    diffusion: Welford<R>,
    readout: Readout<R>,
}

impl<R: WrapperReal> Start<R> {
    /// A run from its IC: the IC's state with every count 0.
    #[inline]
    fn fresh(ic: &Ic<R>) -> Self {
        Start {
            state: State {
                m: ic.m,
                r: ic.r,
                p: ic.p,
            },
            completed: 0,
            t_dmin_step: 0,
            total_substeps: 0,
            saturated: false,
            diffusion: Welford::default(),
            readout: Readout::fresh(ic.r, ic.m),
        }
    }
}

/// Every register the loop reads between macro-steps, and the one function that advances them by one macro-step. The
/// run's loop, every chunk of a chunked march and any other entry that marches macro-steps call [`MacroLoop::step`], so
/// a split march and a whole one run the same body. A chunk carries these across a dispatch through the stored
/// `SimState` and the [`Carried`] buffer (`resume_march`), which reload every field here.
struct MacroLoop<R: WrapperReal> {
    state: State<R>,
    geom: Geom<R>,
    substep: SubstepState,
    total_substeps: u32,
    /// `total_substeps` where this march began: the work done since is `total_substeps - work_from`.
    work_from: u32,
    macro_step: u32,
    completed: u32,
    readout: Readout<R>,
    diffusion: Welford<R>,
    /// The landings on the sync grid the completed macro-steps hold, `n_land` of `completed`.
    landed: u32,
    last: Reached,
}

impl<R: WrapperReal> MacroLoop<R> {
    #[inline]
    fn new(start: &Start<R>) -> Self {
        MacroLoop {
            state: start.state,
            geom: Geom::new(&start.state.m, &start.state.r),
            substep: SubstepState {
                saturated: start.saturated,
                ..SubstepState::default()
            },
            total_substeps: start.total_substeps,
            work_from: start.total_substeps,
            macro_step: start.completed,
            completed: start.completed,
            readout: start.readout,
            diffusion: start.diffusion,
            landed: 0,
            last: Reached::Target,
        }
    }

    /// The loop's condition: before `end`, the cadence not `done`, the last march not ended, and fewer than `work`
    /// substeps taken since the march began. The only exit. The work test is made between macro-steps, so a macro-step
    /// is the unit a march stops on: one that began under `work` runs to its end.
    #[inline]
    fn running(&self, end: u32, done: bool, work: u32) -> bool {
        self.macro_step < end
            && !done
            && !self.last.ended()
            && self.total_substeps - self.work_from < work
    }

    /// One macro-step: the body of the loop.
    #[inline]
    fn step<A: Advance, C: Cadence<R>, M: CoMarch<R>>(
        &mut self,
        uniforms: &WrapperUniforms<R>,
        cadence: &mut Recorder<R, C>,
        co: &mut M,
        carried: &mut Carried<R>,
    ) {
        cadence.clock(self.completed);
        let n_sub = self.substep.macro_step(
            cadence.bucket_d2(&self.state.r),
            &uniforms.thresholds,
            uniforms.n_max,
        );
        let params = AdvanceParams {
            dt_macro: uniforms.dt_macro,
            n_sub,
        };
        let (out, reached) = A::advance_carrying(
            &self.state,
            &self.geom,
            self.macro_step,
            self.macro_step + 1,
            &params,
            cadence,
            carried,
        );
        co.after_macro::<A>(
            &self.state,
            &out.state,
            self.macro_step,
            &params,
            out.substeps,
        );
        self.state = out.state;
        self.geom = out.geom;
        self.total_substeps += out.substeps;
        // A macro-step the march failed in is not completed, whatever steps it took (the module's note).
        let reached = if cadence.failure().fired {
            Reached::NonFinite
        } else {
            reached
        };
        if reached == Reached::Target {
            self.completed += 1;
            // The read side's forms are the one march's: Welford samples and renormalisations at landings, `h = Δ_sync`
            // (`super::march`). The macro-step that completes a landing takes them here.
            let landed = landings(self.completed, SYNC_QUANTUM, uniforms.dt_macro.quantise());
            if landed > self.landed {
                self.landed = landed;
                self.diffusion = self.diffusion.update(
                    welford::y(self.state.r, self.state.m, self.readout.n_0),
                    landed,
                    delta_sync::<R>(),
                );
                co.on_landing(&self.state);
            }
            self.readout
                .after_macro(self.state.r, self.state.m, self.completed);
            // The escape window's sampling point under an occupant that marches the macro-step grid; one that owns
            // its time mapping has reported its sync boundaries from inside the call (Part 7).
            if !A::OWN_SAMPLING {
                cadence.sample(&self.state, self.completed, uniforms.dt_macro);
            }
        }
        self.last = reached;
        self.macro_step += 1;
    }
}

/// The macro-step loop from `start` to the macro-step `end`, at most the horizon (integrator_contract Part 1's loop,
/// under `ADVANCE`; the module's note): `co` marched beside it, `carried` the trajectory's buffer, passed into every
/// call, and `cadence` with the failure path's record kept around it ([`Recorder`]). The run is `bounded` where it
/// reaches the horizon, `running` where `done`, an ended march or `end` stops it first, and `sim_failed` where its march
/// went non-finite, written by [`failure::sim_failed`] on the last finite state the cadence left. The cadence is owned and
/// handed back with the state ([`Lent`] for a borrowed one).
#[inline]
fn march<A: Advance, R: WrapperReal, C: Cadence<R>, M: CoMarch<R>>(
    uniforms: &WrapperUniforms<R>,
    cadence: C,
    co: &mut M,
    start: Start<R>,
    end: u32,
    work: u32,
    carried: &mut Carried<R>,
) -> (SimStateBaseOf<R>, C) {
    let mut cadence = Recorder::new(cadence, &start.state);
    let mut registers = MacroLoop::new(&start);
    registers.landed = landings(start.completed, SYNC_QUANTUM, uniforms.dt_macro.quantise());
    while registers.running(end, cadence.done(), work) {
        registers.step::<A, C, M>(uniforms, &mut cadence, co, carried);
    }
    let MacroLoop {
        state,
        substep,
        total_substeps,
        macro_step,
        completed,
        readout,
        diffusion,
        last,
        ..
    } = registers;
    cadence.clock(completed);
    // The march's own label, whether it reached the horizon; the cadence's terminals are written over it by its
    // `finish` ([`monitored`]), through the same precedence. A failed march is written once, by the one writer.
    let failure = cadence.failure_at(last, &state);
    // The state a failed march stores: a regularised march's step-7 exit latched its last finite state, which the
    // contract stores (Part 2b, the dated line of 13 Nov 2026); a failure the cadence read stores the last finite state
    // the cadence left. Either is finite; one that is not is the writer's to blank.
    let latched = last == Reached::NonFinite
        && !cadence.read_by_cadence()
        && !failure::state_bits(&state.r, &state.p).0;
    let events = Events {
        horizon: !(cadence.done() || last.ended() || macro_step < uniforms.horizon_steps),
        ..Events::default()
    };
    let described = precedence(&events).write(substep.packed_a(0));
    let packed_a = set_dmin_pair(set_d_min_unset(described), SD_DMIN_PAIR_SENTINEL);
    let stopped = if !failure.fired || latched {
        state
    } else {
        *cadence.last()
    };
    let cadence = cadence.into_inner();
    let out = readout.store(SimStateBaseOf {
        r: stopped.r,
        p: stopped.p,
        mean_y: diffusion.mean_y,
        C_ty: diffusion.c_ty,
        packed_a,
        times: pack_times(completed, start.t_dmin_step),
        total_substeps,
        // A spent budget is the sticky flag, `state` left `running` (`crate::regularisation::budget`).
        budget_bits: latch_exhausted(0, last == Reached::Exhausted),
        ..SimStateBaseOf::default()
    });
    let out = if failure.fired {
        failure::sim_failed(out, failure.detail)
    } else {
        out
    };
    (out, cadence)
}
