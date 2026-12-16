//! The loop's per-substep cadence (integrator_contract Part 1, "Cadence (pinned)"; Part 2a, Cost 1): what runs
//! after every internal step, inside the occupant's march, as the callback [`WrapperCadence`] the loop passes in.
//!
//! **In order, after each `STEP`** (Part 1's loop): the failure path's read of the state the step left
//! ([`super::failure::Detector`]), the COM projection ([`WrapperCadence::project`], with the force evaluation re-formed
//! at the projected positions), the failure path's read of the projected state, the invariant accumulation on it
//! ([`WrapperCadence::monitor`]) and the failure path's read of its energy and `L_z`, and terminal
//! detection, which sets the `done` flag on collision ([`Detector`]) and never breaks. A failure sets `done` too: the
//! march ends on its first non-finite step (`super::failure`). **At each sampling point** of the occupant's grid ([`Cadence::sample`]: a completed
//! macro-step, or a sync boundary under an occupant that owns its time mapping) the escape rule runs
//! ([`crate::detect::escape_rule`]; Part 7), on the state the step's cadence left. A run on which a collision has fired
//! takes no escape test: the collision's is the earlier step.
//!
//! **The escape label is live by default** ([`WrapperCadence::stop_on_escape`] off): the rule re-reads its label at
//! every window mark, it ends nothing, and the label the loop writes is the last mark's. A collision stays terminal,
//! and one that follows a live escape label takes the sample. The plan is unclear here (it makes collision terminal and
//! the escape label live, and says nothing of a collision after an escape label); chose the collision because the
//! escape label was the rule's reading of a motion still going on, and the collision is what that motion did. With
//! the option on, the first label sets `done` and stays: no later sample reads the rule, and a collision on that
//! point's own step ties to the collision, as before.
//!
//! **Built from the run's IC** ([`WrapperCadence::with_radius`]): the projection's `M` and weights are formed once,
//! there ([`ComProjection`]; Part 1, "with `M` constant (computed once and cached)"), `E₀`, `L_{z,0}` are evaluated
//! and stored, before the loop ([`Monitor`]), and the detectors run on the IC, before the first step, so a run that
//! begins inside `r_coll` is done at step 0, a collision (integrator_contract Part 5, "t=0 terminals are real
//! outcomes"); the escape detector's lagged shape register is set to the IC's shape and its `E_0` is the monitor's,
//! and there is no escape at `t = 0`. The loop writes the monitor's references and maxima, and the detector's label and `dmin_pair`, into
//! the run's `SimState` when the loop ends (`super::march`).
//!
//! **The terminals' times** ([`WrapperCadence::events`]): each detector's firing is recorded with the cadence's call
//! count at that moment, the ordinal of the internal step whose state it read (0 for the IC), so the label writer
//! orders them by time and settles a same-state tie ([`crate::detect::label`]). The escape test runs at a sampling
//! point whose own step fired a collision, the one state the two can share; on any later point the collision is earlier
//! and ended the run.
//!
//! **`t_dmin_step`** ([`WrapperCadence::dmin_step`]; payload §2, "absolute macro-step index of closest approach"): the
//! loop reports its completed macro-steps before each macro-step and after the last ([`Cadence::clock`]). A `d_min`
//! latched mid-macro-step takes the completed count then, the macro-step it lies in; one latched on the step that
//! completes a macro-step takes the count that step completes, the grid point it reached, which is `closure_step`'s
//! convention (`super::closure`), so `t_dmin_step` never exceeds `t_end_step`. The plan is unclear here (payload §2
//! gives "the macro-step index" without a rule for a minimum between two grid points); chose the grid point at or before
//! the minimum because a collision, whose own step holds the least `d²`, then has `t_dmin_step = t_end_step`, as the
//! engine's fixtures state it (`engine::fixtures::Known::t_dmin_step`), and the IC's latch is step 0.
//!
//! **A re-boot** ([`Cadence::resume`]): the loop hands a resumed march's stored `SimState` to its cadence before the
//! first step, and this cadence reloads from it everything it keeps across macro-steps ([`WrapperCadence::reload`]), so a
//! cadence built from the IC alone and re-booted marches on as the uncut march's own did, and stores the same words
//! (scheduler_contract Part 1, the payload a pure function of `(IC, sim key, t)`; `tests/payload_purity.rs`): the
//! escape detector's lagged register and `E_0`; the monitor's `E_0`, `L_{z,0}`, the drift maxima from `packed_b` and the
//! last `ΔE` from `dE_reg`; the collision detector at the stored positions, so the first macro-step's `N_sub` bucket reads
//! the stored state's `d²` and not the IC's, its `d_min` latch from the exact `_dmin_d2` (the f16 `d_min` rounds it, and
//! a later `d²` between the two would be latched by one route and not the other) with `dmin_pair`, and the floor's two
//! codes from `_march_bits`; `t_dmin_step`; the regularised drift's latches and whether one was reported
//! (`_march_bits`); and the budget word's counts. A stored state the loop's write never wrote (its lagged register
//! zero) reloads nothing but the counts.
//!
//! **One `d²` per step** (Part 7): the detector forms the projected state's pair separations once, and
//! the collision test, the `dmin_pair` latch and the next macro-step's bucket ([`Cadence::bucket_d2`]) all read them.
//!
//! **Instrumented**: the cadence counts its own invocations
//! ([`WrapperCadence::invocations`]), so a test compares them with the internal steps an occupant took and with the
//! `total_substeps` it reported.
//!
//! **The word** (integrator_contract Part 5, branch-cut crossing detection; payload §3): [`WordCadence`] adds crossing
//! detection to any cadence, after that cadence's own work on the same accepted substep, for a run with a word buffer
//! bound ([`super::march::march_word`]). The word buffer stays out of a run without one (the symbolic
//! features off), which is why it is a wrapper around the cadence and not a hook in it.

use super::advance::Cadence;
use super::failure;
use super::latch::{
    march_bits, march_latched, march_near, march_reported, persist_de_reg, Latches,
    RegularisedDrift,
};
use super::march::WrapperReal;
use super::monitor::Monitor;
use super::project::ComProjection;
use super::substep::Quantise;
use crate::chazy::{inertia, ImaxLatch};
use crate::detect::collision::{CollisionRadius, Detector};
use crate::detect::escape_rule::EscapeRule;
use crate::detect::label::{precedence, Events, Fired};
use crate::generated::links::LinkReal;
use crate::occupant::{Geom, State};
use crate::payload::{
    bb_budget_exhausted, dr_dE_reg_final, dr_dE_reg_max, pb_dE_max, pb_dLz_max, sd_I_max,
    sd_detail, sd_dmin_pair, sd_is_failed, sd_last_symbol, sd_saturated, sd_state, set_I_max,
    set_coll_floor, set_dmin_pair, set_last_symbol, set_saturated, set_t_dmin_step, tm_t_dmin_step,
    tm_t_end_step, DminCounters, PayloadReal, SimStateBaseOf, STATE_BOUNDED, STATE_ESCAPE,
};
use crate::real::IeeeBits;
use crate::regularisation::budget::Signals;
use crate::word::{state_cuts, CrossingDetector, CrossingHook, WordBuffer};
use spirv_std::num_traits::NumCast;

/// The loop's per-substep callback: the projection, the monitor and the detector, the hooks in Part 1's order, the
/// run's `done` flag and the count of its calls. A run starts from [`WrapperCadence::with_radius`]: no call made, done
/// only if its IC is inside `r_coll`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WrapperCadence<R, E = crate::detect::escape_rule::DefaultRule<R>> {
    /// The COM projection, its `M` cached.
    projection: ComProjection<R>,
    /// The invariant monitor, its `E₀` and `L_{z,0}` stored.
    monitor: Monitor<R>,
    /// The collision detector and the `dmin_pair` latch.
    detector: Detector,
    /// The escape rule (`crate::detect::escape_rule`): the closure detector by default, its lagged shape register, the
    /// stored `E₀` and its verdict.
    escape: E,
    /// The failure path's per-step detection: the first non-finite state or monitored quantity (`super::failure`).
    failure: failure::Detector,
    /// The calls so far.
    invocations: u32,
    /// Whether a terminal has fired.
    done: bool,
    /// The collision's step ordinal, the calls made when it fired (0 at the IC); 0 where none has.
    collision_at: u32,
    /// The escape's step ordinal; 0 where it has not fired.
    escape_at: u32,
    /// The completed macro-steps as the loop last reported them ([`Cadence::clock`]).
    clock: u32,
    /// `t_dmin_step`: the completed macro-steps when the `d_min` latch was last replaced (the module's note).
    dmin_step: u32,
    /// The step ordinal of that replacement, 0 for the IC.
    dmin_at: u32,
    /// Whether that replacement has not yet met a [`Cadence::clock`] report.
    dmin_pending: bool,
    /// Whether the loop handed a finished stored sample back ([`Cadence::latched`]): the write leaves it.
    handed_back: bool,
    /// The regularised march's two counted signals, reloaded from a re-booted march's `budget_bits`.
    signals: Signals,
    /// The regularised energy's drift latches.
    regularised: RegularisedDrift<R>,
    /// The Chazy latch `I_max`, the greatest moment of inertia met, `I_0` at the IC (chazy drill-down §6).
    i_max: ImaxLatch<R>,
    /// Whether the first escape label stops the march and stays (the option, off by default: the module's note).
    stop_on_escape: bool,
}

impl<R: WrapperReal> WrapperCadence<R> {
    /// The cadence of a run from masses `m`, positions `r` and momenta `p` at `r_coll = 0`
    /// ([`CollisionRadius::none`], Part 7's "refuse to regularise"), so no collision fires:
    /// [`WrapperCadence::with_radius`].
    #[inline]
    pub fn new(m: &[R; 3], r: &[[R; 2]; 3], p: &[[R; 2]; 3]) -> Self {
        Self::with_radius(m, r, p, CollisionRadius::none())
    }

    /// The cadence of a run from masses `m`, positions `r` and momenta `p` under the sim key's collision threshold
    /// `radius`, before its first step: the projection's `M` formed from `m` and cached, `E₀` and `L_{z,0}` evaluated
    /// on the state and stored, and the detector run on the IC, which makes the cadence done where a pair is already
    /// inside `r_coll`.
    #[inline]
    pub fn with_radius(
        m: &[R; 3],
        r: &[[R; 2]; 3],
        p: &[[R; 2]; 3],
        radius: CollisionRadius,
    ) -> Self {
        Self::with_rule(m, r, p, radius)
    }
}

impl<R: WrapperReal, E: EscapeRule<R>> WrapperCadence<R, E> {
    /// [`WrapperCadence::with_radius`] under the escape rule `E` (`crate::detect::escape_rule`), started on the IC.
    #[inline]
    pub fn with_rule(
        m: &[R; 3],
        r: &[[R; 2]; 3],
        p: &[[R; 2]; 3],
        radius: CollisionRadius,
    ) -> Self {
        let detector = Detector::new(radius, r);
        let monitor = Monitor::new(m, r, p, &Geom::new(m, r));
        // An IC whose `E₀` or `L_{z,0}` is not finite fails before its first step, at ordinal 0: every drift of its run
        // would be measured against a non-finite reference (`super::failure`). An IC already inside `r_coll` is a
        // collision at t = 0, a real outcome (integrator_contract Part 5), and no failure is read on it.
        let mut failed = failure::Detector::new();
        failed.derived(
            0,
            !detector.fired()
                && (monitor.e_0().non_finite_bits() || monitor.lz_0().non_finite_bits()),
        );
        WrapperCadence {
            projection: ComProjection::new(m),
            monitor,
            detector,
            escape: E::start(m, r, p, monitor.e_0()),
            failure: failed,
            invocations: 0,
            done: detector.fired() || failed.fired(),
            collision_at: 0,
            escape_at: 0,
            clock: 0,
            dmin_step: 0,
            dmin_at: 0,
            dmin_pending: false,
            handed_back: false,
            signals: Signals::none(),
            regularised: RegularisedDrift::none(),
            i_max: ImaxLatch::new(inertia(m, r)),
            stop_on_escape: false,
        }
    }

    /// This cadence with the stop option `stop` (the module's note): on, the first escape label stops the march and
    /// stays; off, the default, the label is live. Set before the first step.
    #[inline]
    pub fn stopping_on_escape(mut self, stop: bool) -> Self {
        self.stop_on_escape = stop;
        self.done = self.terminal();
        self
    }

    /// Whether the first escape label stops the march (the module's note).
    #[inline]
    pub fn stop_on_escape(&self) -> bool {
        self.stop_on_escape
    }

    /// Whether a terminal has fired: a collision, a failure, or an escape label under the stop option.
    #[inline]
    fn terminal(&self) -> bool {
        self.detector.fired()
            || self.failure.fired()
            || (self.stop_on_escape && self.escape.fired())
    }

    /// Whether the run was a finished stored sample handed back ([`Cadence::latched`]), which [`monitored`] leaves as
    /// it is.
    #[inline]
    pub fn handed_back(&self) -> bool {
        self.handed_back
    }

    /// The run's terminal events for its label ([`crate::detect::label::precedence`]): the failure, the collision and the
    /// escape, each with the step ordinal it fired on and its `detail`. The horizon is the loop's to add. A live
    /// escape label (the stop option off) is the last mark's, its ordinal that of the mark it took this label on, and
    /// a collision takes the sample over it (the module's note).
    #[inline]
    pub fn events(&self) -> Events {
        let collision = if self.detector.fired() {
            Fired::at(self.collision_at, self.detector.collision().detail)
        } else {
            Fired::none()
        };
        let escape = if self.escape.fired() && (self.stop_on_escape || !self.detector.fired()) {
            Fired::at(self.escape_at, self.escape.verdict().detail)
        } else {
            Fired::none()
        };
        Events {
            failed: self.failure.failure(),
            collision,
            escape,
            horizon: false,
        }
    }

    /// `t_dmin_step`: the macro-step index of the closest approach the `d_min` latch holds (the module's note).
    #[inline]
    pub fn dmin_step(&self) -> u32 {
        self.dmin_step
    }

    /// The regularised march's two counted signals so far.
    #[inline]
    pub fn signal_counts(&self) -> Signals {
        self.signals
    }

    /// The regularised energy's drift latches so far.
    #[inline]
    pub fn regularised(&self) -> &RegularisedDrift<R> {
        &self.regularised
    }

    /// The Chazy latch `I_max` so far (chazy drill-down §6): raised at every internal step, never by a
    /// shadow's, which has its own cadence (`super::benettin`).
    #[inline]
    pub fn i_max(&self) -> &ImaxLatch<R> {
        &self.i_max
    }

    /// `I_max` as the escape rule reads it: the greater of the live maximum and the stored level's lower edge, so a
    /// re-booted march reads at least what it stored (`crate::chazy::i_max_decode`).
    #[inline]
    pub fn i_max_now(&self) -> R {
        let stored = crate::chazy::i_max_decode(self.i_max.code(), self.i_max.i_0());
        let live = self.i_max.live();
        if stored > live {
            stored
        } else {
            live
        }
    }

    /// The calls made so far, one per internal step taken.
    #[inline]
    pub fn invocations(&self) -> u32 {
        self.invocations
    }

    /// The COM projection, its `M` the one [`WrapperCadence::new`] formed.
    #[inline]
    pub fn projection(&self) -> &ComProjection<R> {
        &self.projection
    }

    /// The invariant monitor: `E₀`, `L_{z,0}` and the drifts accumulated so far.
    #[inline]
    pub fn monitor_state(&self) -> &Monitor<R> {
        &self.monitor
    }

    /// The detector: the collision verdict, the `dmin_pair` latch and the last state's separations.
    #[inline]
    pub fn detector(&self) -> &Detector {
        &self.detector
    }

    /// The escape detector: its verdict and the lagged shape register.
    #[inline]
    pub fn escape(&self) -> &E {
        &self.escape
    }

    /// Takes up the escape detector of a march still running from what its `SimState` `stored` holds: the lagged
    /// shape register and `E_0`. With it a march re-booted from `stored` tests escape as the uncut march does, since
    /// which sampling points are window marks follows from their indices alone ([`escape::is_mark`]).
    #[inline]
    pub fn resume_escape(&mut self, stored: &SimStateBaseOf<R>) {
        self.escape.resume(
            [stored._nhat_lag_0, stored._nhat_lag_1, stored._nhat_lag_2],
            stored.E_0,
        );
        // A live label the stored sample carries, until the next mark re-reads it (`crate::detect::escape_rule`'s
        // note): a stored escape reaches a re-boot only with the stop option off (`super::terminal::finished`).
        if sd_state(stored.packed_a) == STATE_ESCAPE {
            self.escape.hold(sd_detail(stored.packed_a));
        }
    }

    /// The ticks this cadence holds, the last clock and the `t_dmin_step` stamp, moved by `to`: a march going on under
    /// a stretched tick ([`super::ticks::Ticks::rescale`]).
    #[inline]
    pub fn retick(&mut self, to: impl Fn(u32) -> u32) {
        self.clock = to(self.clock);
        self.dmin_step = to(self.dmin_step);
    }

    /// Takes up the monitor, the collision detector, the `t_dmin_step` stamp and the regularised drift of a march still
    /// running from what its `SimState` `stored` holds (the module's note, "A re-boot").
    #[inline]
    pub fn reload(&mut self, stored: &SimStateBaseOf<R>) {
        let wide = |x: f32| <R as NumCast>::from(x).unwrap_or_else(R::nan);
        self.monitor = Monitor::resumed(
            stored.E_0,
            stored.Lz_0,
            wide(dr_dE_reg_final(stored.dE_reg)),
            wide(pb_dE_max(stored.packed_b)),
            wide(pb_dLz_max(stored.packed_b)),
        );
        self.detector = Detector::resumed(
            self.detector.radius(),
            &stored.r,
            f32::from_bits(stored._dmin_d2),
            sd_dmin_pair(stored.packed_a),
            march_near(stored._march_bits),
            march_latched(stored._march_bits),
        );
        self.clock = tm_t_end_step(stored.times);
        self.dmin_step = tm_t_dmin_step(stored.times);
        self.dmin_pending = false;
        // `dE_reg` holds the regularised drift only once one was reported; before that it holds the Cartesian drift,
        // which the regularised latch must not start from.
        self.regularised = if march_reported(stored._march_bits) {
            RegularisedDrift::reloaded(
                wide(dr_dE_reg_final(stored.dE_reg)),
                wide(dr_dE_reg_max(stored.dE_reg)),
                true,
            )
        } else {
            RegularisedDrift::none()
        };
    }

    /// The COM projection after a `STEP` (integrator_contract Part 1, "COM projection and invariant monitoring"):
    /// `state`'s positions and momenta projected with the cached `M`, never its energy or `L_z`, and
    /// `geom` re-formed at the projected positions, the force evaluation the next step reads and the monitor's
    /// energy reuses.
    #[inline]
    pub fn project(&self, state: &mut State<R>, geom: &mut Geom<R>) {
        let (r, p) = self.projection.project(&state.r, &state.p);
        state.r = r;
        state.p = p;
        *geom = Geom::new(&state.m, &state.r);
    }

    /// The invariant accumulation on the projected state (Part 1): `E(t)` from `geom`'s pairwise distances and
    /// `L_z(t)`, against the stored references.
    #[inline]
    pub fn monitor(&mut self, state: &State<R>, geom: &Geom<R>) {
        self.monitor.update(&state.m, &state.r, &state.p, geom);
    }
}

impl<R: WrapperReal, E: EscapeRule<R>> WrapperCadence<R, E> {
    /// The cadence's work after a `STEP` past the projection, on a state already projected: the call counted, the
    /// invariant accumulation ([`WrapperCadence::monitor`]) and terminal detection, which sets `done` on a collision.
    /// [`Cadence::after_step`] is the projection then this; the FTLE shadow's displacement form projects its own
    /// state and calls this on it (`super::benettin`).
    #[inline]
    pub fn watch(&mut self, state: &State<R>, geom: &Geom<R>) {
        self.invocations += 1;
        self.failure.state(self.invocations, &state.r, &state.p);
        self.monitor(state, geom);
        self.failure
            .derived(self.invocations, self.monitor.non_finite());
        // The Chazy latch, at every step, not every snapshot (chazy drill-down §6); a NaN `I` is never latched.
        self.i_max.observe(inertia(&state.m, &state.r));
        let before = self.detector.latch();
        let fired = self.detector.fired();
        self.detector.observe(&state.r);
        let after = self.detector.latch();
        if after.d2().to_bits() != before.d2().to_bits() || after.pair() != before.pair() {
            self.dmin_at = self.invocations;
            self.dmin_step = self.clock;
            self.dmin_pending = true;
        }
        if self.detector.fired() && !fired {
            self.collision_at = self.invocations;
        }
        self.done = self.terminal();
    }
}

impl<R: WrapperReal, E: EscapeRule<R>> Cadence<R> for WrapperCadence<R, E> {
    /// The state the step left read for a failure before the projection, so a `±∞` is read as itself
    /// (`super::failure`), then the projection and [`WrapperCadence::watch`].
    #[inline]
    fn after_step(&mut self, state: &mut State<R>, geom: &mut Geom<R>) {
        self.failure.state(self.invocations + 1, &state.r, &state.p);
        self.project(state, geom);
        self.watch(state, geom);
    }

    #[inline]
    fn done(&self) -> bool {
        self.done
    }

    /// The escape test at a sampling point, on a run nothing ended before this point's state; under the stop option, on
    /// a run whose label has not yet fired, and `done` where it fires. A collision that fired on this point's own step is
    /// a tie, not an earlier event: the test runs on that state as well, and the label settles the tie
    /// ([`crate::detect::label::precedence`]). Where that point is a window mark the lagged register takes its shape, so
    /// a collision on a mark stores the mark's register, which a run that ended on a collision never reads again. The
    /// escape's ordinal is the mark's on which the label became the one it is.
    #[inline]
    fn sample(&mut self, state: &State<R>, index: u32, quantum: R) {
        let tie = self.detector.fired() && self.collision_at == self.invocations;
        let open = !self.stop_on_escape || !self.escape.fired();
        if open && !self.failure.fired() && (!self.detector.fired() || tie) {
            let i_max = self.i_max_now();
            let before = self.escape.verdict();
            self.escape
                .sample(&state.m, &state.r, &state.p, index, quantum, i_max);
            let after = self.escape.verdict();
            if after.fired && (!before.fired || after.detail != before.detail) {
                self.escape_at = self.invocations;
            }
        }
        self.done = self.terminal();
    }

    #[inline]
    fn escape_final(&self) -> bool {
        self.stop_on_escape
    }

    #[inline]
    fn signals(&mut self, floored: bool, cap_hit: bool) {
        self.signals.observe(floored, cap_hit);
    }

    #[inline]
    fn regularised_drift(&mut self, drift: R) {
        self.regularised.report(drift);
    }

    /// The completed macro-steps, `completed`, before each macro-step and after the last (the module's note): a `d_min`
    /// latched on the step that completed the macro-step just ended takes that macro-step's end, `completed`.
    #[inline]
    fn clock(&mut self, completed: u32) {
        if self.dmin_pending && self.dmin_at == self.invocations {
            self.dmin_step = completed;
        }
        self.dmin_pending = false;
        self.clock = completed;
    }

    #[inline]
    fn latched(&mut self) {
        self.handed_back = true;
    }

    /// The occupant's step-7 failure, which this cadence was never handed: recorded as its first if it has none, and
    /// the run done.
    #[inline]
    fn non_finite(&mut self, detail: u32) {
        self.failure.fire(self.invocations, detail);
        self.done = true;
    }

    #[inline]
    fn failure(&self) -> Fired {
        self.failure.failure()
    }

    /// The escape register of a re-booted march reloaded from `stored` ([`WrapperCadence::resume_escape`]), where
    /// `stored` holds one: a shape point is a unit vector, so a register of three zeros is a `SimState` the loop's
    /// [`monitored`] never wrote, and the cadence keeps its own, the shape at the re-boot.
    #[inline]
    fn resume(&mut self, stored: &SimStateBaseOf<R>)
    where
        R: PayloadReal,
    {
        let zero = R::default();
        let held =
            stored._nhat_lag_0 != zero || stored._nhat_lag_1 != zero || stored._nhat_lag_2 != zero;
        if held {
            self.resume_escape(stored);
            self.reload(stored);
        }
        // The budget word's counts go on from the stored ones, so a march split at any persist boundary stores the
        // uncut march's word (`crate::regularisation::budget`).
        self.signals = Signals::reload(stored.budget_bits);
        // The Chazy latch goes on from the stored level, its floor (chazy drill-down §6).
        self.i_max.reload(sd_I_max(stored.packed_a));
    }

    #[inline]
    fn bucket_d2(&self, _r: &[[R; 2]; 3]) -> f32 {
        self.detector.last_d2()
    }

    #[inline]
    fn finish(&self, out: SimStateBaseOf<R>) -> SimStateBaseOf<R>
    where
        R: PayloadReal,
    {
        monitored(out, self)
    }
}

/// A cadence with crossing detection added: after `inner`'s work on each accepted substep, the substep's crossings are
/// appended to the word of the sample at the hook's index ([`CrossingDetector::accept_into`]). The cuts are read from
/// the state `inner` leaves; `d` and the classifier read differences of positions, so the COM projection cannot change
/// them beyond its rounding.
///
/// It owns `inner` and `words` (a caller's `&mut` ones come wrapped in [`Lent`]): don't make either field a reference,
/// naga refuses a struct with a pointer member, and this one is on the GPU march's path.
#[derive(Clone)]
pub struct WordCadence<R, C, B> {
    inner: C,
    detector: CrossingDetector<R>,
    hook: CrossingHook,
    words: B,
    /// The last crossing's `packed_a`: only `last_symbol` is read from it ([`Self::mirror_last_symbol`]).
    packed_a: u32,
    /// Whether crossings are detected at all: off, the word and the mirror are left as they are.
    live: bool,
}

impl<R: LinkReal + IeeeBits, C, B: WordBuffer> WordCadence<R, C, B> {
    /// The cadence of a march that starts at positions `start`, whose word is at `index` in `words` and empty.
    #[inline]
    pub fn new(inner: C, start: &[[R; 2]; 3], index: usize, words: B) -> Self {
        Self {
            inner,
            detector: CrossingDetector::new(state_cuts(start)),
            hook: CrossingHook::new(index),
            words,
            packed_a: 0,
            live: true,
        }
    }

    /// The cadence of a march going on from positions `start`, the word at `index` in `words` as far as the march
    /// took it, and `packed_a` the descriptor it stored: the mirror goes on from its `last_symbol`, and so does the
    /// hook's last symbol, which the append reads only while the word is neither empty nor truncated, and then the
    /// mirror holds it. `packed_a` 0 is a march from its start, its word empty.
    #[inline]
    pub fn resumed(inner: C, start: &[[R; 2]; 3], index: usize, words: B, packed_a: u32) -> Self {
        Self {
            inner,
            detector: CrossingDetector::new(state_cuts(start)),
            hook: CrossingHook {
                index,
                prev: sd_last_symbol(packed_a),
            },
            words,
            packed_a,
            live: true,
        }
    }

    /// With crossing detection on or off (the symbolic features).
    #[inline]
    pub fn live(self, live: bool) -> Self {
        Self { live, ..self }
    }

    /// `packed_a` with `last_symbol` as this march's crossings left it, every other bit kept: the loop writes the
    /// descriptor at the end of the march, so the mirror reaches it here (payload §3).
    #[inline]
    pub fn mirror_last_symbol(&self, packed_a: u32) -> u32 {
        set_last_symbol(packed_a, sd_last_symbol(self.packed_a))
    }

    /// The cadence the crossings are detected around.
    #[inline]
    pub fn inner_mut(&mut self) -> &mut C {
        &mut self.inner
    }

    /// The cadence and the word buffer it was built around, handed back at the end of the march.
    #[inline]
    pub fn into_parts(self) -> (C, B) {
        (self.inner, self.words)
    }
}

impl<R: LinkReal + IeeeBits, C: Cadence<R>, B: WordBuffer> Cadence<R> for WordCadence<R, C, B> {
    #[inline]
    /// `inner`'s work, then the substep's crossings, unless `inner` has recorded a failure: a state that failed is
    /// no crossing (`super::failure`).
    fn after_step(&mut self, state: &mut State<R>, geom: &mut Geom<R>) {
        self.inner.after_step(state, geom);
        if self.live && !self.inner.failure().fired {
            self.packed_a = self.detector.accept_into(
                state_cuts(&state.r),
                &mut self.hook,
                &mut self.words,
                self.packed_a,
            );
        }
    }

    #[inline]
    fn done(&self) -> bool {
        self.inner.done()
    }

    #[inline]
    fn sample(&mut self, state: &State<R>, index: u32, quantum: R) {
        self.inner.sample(state, index, quantum);
    }

    #[inline]
    fn signals(&mut self, floored: bool, cap_hit: bool) {
        self.inner.signals(floored, cap_hit);
    }

    #[inline]
    fn regularised_drift(&mut self, drift: R) {
        self.inner.regularised_drift(drift);
    }

    #[inline]
    fn clock(&mut self, completed: u32) {
        self.inner.clock(completed);
    }

    #[inline]
    fn latched(&mut self) {
        self.inner.latched();
    }

    #[inline]
    fn non_finite(&mut self, detail: u32) {
        self.inner.non_finite(detail);
    }

    #[inline]
    fn failure(&self) -> Fired {
        self.inner.failure()
    }

    #[inline]
    fn resume(&mut self, stored: &SimStateBaseOf<R>)
    where
        R: PayloadReal,
    {
        self.inner.resume(stored);
    }

    #[inline]
    fn bucket_d2(&self, r: &[[R; 2]; 3]) -> f32
    where
        R: Quantise,
    {
        self.inner.bucket_d2(r)
    }

    #[inline]
    fn escape_final(&self) -> bool {
        self.inner.escape_final()
    }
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
/// **A finished stored sample handed back** (`super::terminal`; [`Cadence::latched`]) is returned as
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
