//! The occupant seam, `ADVANCE(state, t_now, t_target, params) → state'` (integrator_contract Part 1, Part 2a;
//! systems_architecture §5, seam 4).
//!
//! **The wrapper owns the target; the occupant owns how it gets there** (Part 2a). The wrapper calls [`Advance::advance`]
//! once per macro-step, from `t_now` to `t_target`, with the `N_sub` its substep law chose ([`AdvanceParams::n_sub`])
//! and its per-substep cadence ([`Cadence`]), and the occupant returns the state at `t_target` with the number of
//! internal steps it took ([`Advanced::substeps`]).
//!
//! **Times are the macro-step grid's** (Part 5; dd_integrator §3.3): `t_now` and `t_target` are integer indices on it,
//! physical time `index · dt_macro`, so no float time is formed, accumulated or compared on the path.
//!
//! **The cadence is passed in, not run after** (Part 2a, Cost 1). Projection, invariant accumulation and terminal
//! detection run inside the occupant's march, after every internal step, through [`Cadence::after_step`]; an occupant
//! that skips the call skips them, which the callback's count against the steps taken catches. The march
//! ends early only on the cadence's `done` flag ([`Cadence::done`]), read in the loop condition: no `break` (Part 1;
//! gpu_determinism_note § "The discipline", rule 5).
//!
//! **The steppers' `ADVANCE`** (Part 1, Part 2a: "a rename, no behaviour change"). Every [`Stepper`] implements it by the
//! blanket impl: `N_sub` `STEP` calls per macro-step of the span at the fixed `dt_macro / N_sub`, the callback after
//! each, a `while` loop bounded by the count (Part 2c rule 3). The occupant reads only the state `(m, r, p)`, the step
//! `dt`, and `G`, which is 1 in the force (Part 3, Part 5); no chart reaches it (seam 3). The regularised occupants,
//! which own their time mapping, implement `ADVANCE` themselves, as [`crate::regularisation::Composed`].
//!
//! **The joint march** ([`Advance::advance_joint`]): the FTLE shadow's displacement form marches `(x, δ⃗)`
//! together through the occupant's joint step ([`Stepper::joint_step`]), `x` bit-identical to the occupant's own
//! `ADVANCE` and `δ⃗` through the same stages, with a [`JointCadence`] after each internal step. A stepper's is the
//! blanket impl's; an occupant that owns its time mapping has none until its own is built: marching a
//! displacement-form shadow beside it fails to build. Heggie × RK4's joint step is
//! [`crate::regularisation::heggie_joint`]; its joint march, which rides Heggie's seam `ADVANCE`
//! ([`crate::regularisation::heggie::Heggie`]), is not yet built.
//!
//! **The carried state** ([`Advance::advance_carrying`]; Part 2a): the wrapper's call passes the trajectory's carried
//! buffer ([`Carried`]) in and out beside `(m, r, p)`, so an occupant that registers once marches on from its own
//! state at every call. A stepper carries nothing.
//!
//! **Determinism**: the number and size of the steps are a function of the integer span, the
//! wrapper's `N_sub` and the sim key's `dt_macro` only; nothing reads a clock.

use super::carried::{Carried, Resume};
use super::substep::{d2_quantised, Quantise};
use crate::detect::label::Fired;
use crate::generated::constants::{U32_RANGE_END_F32, U32_TOP_F32, U32_TOP_F64};
use crate::occupant::{Geom, State, StepReal, Stepper};
use crate::payload::{PayloadReal, SimStateBaseOf};
use crate::physics::difference::ForceDifference;
use crate::real::IeeeBits;
use crate::word::WordBuffer;

/// A step count as the float type it divides: `n` converted, exact for `n ≤ 2²⁴` at f32, and `N_sub ≤ L_max` is far
/// below it. And back: a float truncated to a count, as a regularised occupant finds its sync boundary.
pub trait Count: Sized {
    /// `n` as `Self`.
    fn count(n: u32) -> Self;

    /// `self` truncated toward zero to a `u32`, clamped into range in the float type before the cast
    /// (gpu_determinism_note § "The discipline", rule 3: an out-of-range float-to-unsigned conversion is undefined on
    /// the GPU, so the cast never sees one): a NaN, tested on its bits, is sent to `0` first; a value below `0` gives
    /// `0`; one at or above `2³²` gives `u32::MAX`; and one in between its truncation, which the cast then forms. The
    /// result is these selects', the same on every backend, not the CPU cast's saturation. The bounds are the register's
    /// `u32_range_end` at each width (`U32_RANGE_END_F32`, `U32_TOP_F32`, `U32_TOP_F64`).
    fn whole(self) -> u32;
}

impl Count for f32 {
    #[inline]
    fn count(n: u32) -> Self {
        n as f32
    }

    #[inline]
    fn whole(self) -> u32 {
        let bits = self.to_bits();
        let x = f32::from_bits(if bits & 0x7FFF_FFFF > 0x7F80_0000 {
            0
        } else {
            bits
        });
        let above = x >= U32_RANGE_END_F32;
        let x = if x > 0.0 { x } else { 0.0 };
        let x = if x < U32_TOP_F32 { x } else { U32_TOP_F32 };
        if above {
            u32::MAX
        } else {
            x as u32
        }
    }
}

impl Count for f64 {
    #[inline]
    fn count(n: u32) -> Self {
        n as f64
    }

    #[inline]
    fn whole(self) -> u32 {
        let bits = self.to_bits();
        let x = f64::from_bits(if bits & 0x7FFF_FFFF_FFFF_FFFF > 0x7FF0_0000_0000_0000 {
            0
        } else {
            bits
        });
        let x = if x > 0.0 { x } else { 0.0 };
        let x = if x < U32_TOP_F64 { x } else { U32_TOP_F64 };
        x as u32
    }
}

/// A configuration value given at each width, read at this one: a regularised occupant's configuration states each of
/// its values at f32 and at f64, and the occupant reads its own width's, never one converted from the other.
pub trait Width: Sized {
    /// `single` at f32, `double` at f64.
    fn at_width(single: f32, double: f64) -> Self;
}

impl Width for f32 {
    #[inline]
    fn at_width(single: f32, _double: f64) -> Self {
        single
    }
}

impl Width for f64 {
    #[inline]
    fn at_width(_single: f32, double: f64) -> Self {
        double
    }
}

/// The float type an occupant advances at: a stepper's ([`StepReal`]), with step counts converted ([`Count`]), its
/// values' bits read ([`IeeeBits`]), so that a regularised occupant tests its state's finiteness on its bits
/// (integrator_contract Part 2b, the Aarseth–Zare step control's step 7; Part 2c's `dt_max`), and its configuration read
/// at its width ([`Width`]). f32 and f64 are both.
pub trait AdvanceReal: StepReal + Count + IeeeBits + Width {}

impl<R: StepReal + Count + IeeeBits + Width> AdvanceReal for R {}

/// The per-substep cadence the wrapper passes into the occupant (integrator_contract Part 2a, Cost 1): the work
/// that runs after every internal step, and the `done` flag that ends the march.
pub trait Cadence<R> {
    /// Runs after each internal step, on the state the step left and the force evaluation at its positions, either of
    /// which it may replace (the projection does).
    fn after_step(&mut self, state: &mut State<R>, geom: &mut Geom<R>);

    /// Whether the run is done: a terminal has fired, so no further step is taken (Part 1).
    fn done(&self) -> bool;

    /// A sampling point of the occupant's grid, `index` on a grid of `quantum`, physical time `index · quantum`, at the
    /// state the last [`Cadence::after_step`] left: a completed macro-step under an occupant that marches the
    /// macro-step grid, which the wrapper reports, and a sync boundary landed on under one that owns its time
    /// mapping, which its march reports ([`Advance::OWN_SAMPLING`]; integrator_contract Part 7: the escape window's
    /// sampling). The escape detector reads it; a cadence with none ignores it. A cadence that wraps another passes
    /// it on.
    #[inline]
    fn sample(&mut self, _state: &State<R>, _index: u32, _quantum: R) {}

    /// A regularised step's two counted, non-terminal signals (integrator_contract Part 6), reported
    /// by the march once per step it sizes, before the step: `floored`, the separation floor (`TINY`) bound one of
    /// its separations, and `cap_hit`, its per-step size asked for more than the interval's entry size. A stepper
    /// reports none. The wrapper's cadence counts them into `budget_bits` (payload §2; [`crate::regularisation::budget`]);
    /// a cadence with no counts ignores them; one that wraps another passes them on.
    #[inline]
    fn signals(&mut self, _floored: bool, _cap_hit: bool) {}

    /// The regularised energy's drift after a kept step of a regularised march (integrator_contract Part 1, "The
    /// regularised energies, defined"): the occupant's regularised energy of its own state against its
    /// own reference (Heggie's `h`, Aarseth–Zare's first registration's `E`, logH's `E₀ = −B`), at the working
    /// precision, reported before the step's [`Cadence::after_step`]. A stepper reports none: with regularisation off
    /// the two energies are one. The wrapper's cadence latches it into `dE_reg` (payload §1); a cadence that keeps
    /// nothing ignores it; one that wraps another passes it on.
    #[inline]
    fn regularised_drift(&mut self, _drift: R) {}

    /// The position-quantised `d²` of the closest pair at the positions `r`, the state the cadence last saw (its run's
    /// IC, or the state its last [`Cadence::after_step`] left), which the wrapper's `N_sub` bucket reads
    /// (dd_integrator §3.3). A cadence that formed it there returns its own, so the step's one computation serves the
    /// bucket too (integrator_contract Part 7); one that did not forms it from `r`
    /// ([`d2_quantised`]).
    #[inline]
    fn bucket_d2(&self, r: &[[R; 2]; 3]) -> f32
    where
        R: Quantise,
    {
        d2_quantised(r)
    }

    /// The completed macro-steps, `completed`, which the wrapper reports before each macro-step and once after the
    /// last: the macro-step grid's clock, for a cadence that stamps what it latches with a step index
    /// (`t_dmin_step`). A cadence with none ignores it; one that wraps another passes it on.
    #[inline]
    fn clock(&mut self, _completed: u32) {}

    /// A march re-booted from the stored state `stored` (the wrapper's resumed entry points), before its first step:
    /// what this cadence keeps across macro-steps and can read back from `stored` is reloaded. A cadence that keeps
    /// nothing ignores it; one that wraps another passes it on.
    #[inline]
    fn resume(&mut self, _stored: &SimStateBaseOf<R>)
    where
        R: PayloadReal,
    {
    }

    /// Whether an escape label is final under this cadence: the stop option (`super::cadence::WrapperCadence`'s
    /// `stop_on_escape`), so a stored escape short of the horizon is finished (`super::terminal::finished`). A cadence
    /// that holds no escape rule keeps escape final, as every label but `running` and a short `bounded` is; one that wraps
    /// another passes it on.
    #[inline]
    fn escape_final(&self) -> bool {
        true
    }

    /// The stored state the wrapper was asked to march on is finished, and was handed back as it is
    /// (`super::terminal`): a cadence that writes into the `SimState` ([`Cadence::finish`]) must leave it so. One that
    /// writes nothing ignores it; one that wraps another passes it on.
    #[inline]
    fn latched(&mut self) {}

    /// The occupant's own march went non-finite and ended (integrator_contract Part 2b, step 7: a state the cadence was
    /// never handed), with `sim_failed`'s `detail` by cause (`super::failure::regularised`). A cadence that records
    /// failures takes it as its first if it has none ([`Cadence::failure`]); one that records none ignores it; one that
    /// wraps another passes it on.
    #[inline]
    fn non_finite(&mut self, _detail: u32) {}

    /// The first failure this cadence recorded, its own per-step detection's or one [`Cadence::non_finite`] reported
    /// (`super::failure`); [`Fired::none`] for a cadence that records none. One that wraps another passes it on.
    #[inline]
    fn failure(&self) -> Fired {
        Fired::none()
    }

    /// The stored state `out` of the finished run, with what this cadence kept written into it. A cadence that keeps
    /// nothing leaves it; the wrapper's writes its monitored fields ([`super::wrapper::monitored`]).
    #[inline]
    fn finish(&self, out: SimStateBaseOf<R>) -> SimStateBaseOf<R>
    where
        R: PayloadReal,
    {
        out
    }
}

/// A caller's `&mut` borrowed where a march wants its cadence or word buffer by value: every call forwarded to the
/// borrowed one, so a march over `Lent(&mut c)` is the march over `c`. The wrappers own what they wrap so that the GPU
/// march, which builds its stack by value, holds no pointer in a struct (naga refuses one); host entry points that only
/// have a borrow wrap it in this. Host only in effect: an entry that reaches this on the GPU fails naga the same way.
///
/// Every trait method is forwarded, the defaulted ones too: one left out would compile and silently run the default
/// instead of the borrowed cadence's own. Don't replace this with a blanket `impl Cadence for &mut C`: it changes which
/// impl a `&self` call on a `&mut C` binding resolves to everywhere, GPU-reached code included.
pub struct Lent<'a, T: ?Sized>(pub &'a mut T);

impl<R, C: Cadence<R> + ?Sized> Cadence<R> for Lent<'_, C> {
    #[inline]
    fn after_step(&mut self, state: &mut State<R>, geom: &mut Geom<R>) {
        self.0.after_step(state, geom);
    }

    #[inline]
    fn done(&self) -> bool {
        self.0.done()
    }

    #[inline]
    fn sample(&mut self, state: &State<R>, index: u32, quantum: R) {
        self.0.sample(state, index, quantum);
    }

    #[inline]
    fn signals(&mut self, floored: bool, cap_hit: bool) {
        self.0.signals(floored, cap_hit);
    }

    #[inline]
    fn regularised_drift(&mut self, drift: R) {
        self.0.regularised_drift(drift);
    }

    #[inline]
    fn bucket_d2(&self, r: &[[R; 2]; 3]) -> f32
    where
        R: Quantise,
    {
        self.0.bucket_d2(r)
    }

    #[inline]
    fn clock(&mut self, completed: u32) {
        self.0.clock(completed);
    }

    #[inline]
    fn resume(&mut self, stored: &SimStateBaseOf<R>)
    where
        R: PayloadReal,
    {
        self.0.resume(stored);
    }

    #[inline]
    fn escape_final(&self) -> bool {
        self.0.escape_final()
    }

    #[inline]
    fn latched(&mut self) {
        self.0.latched();
    }

    #[inline]
    fn non_finite(&mut self, detail: u32) {
        self.0.non_finite(detail);
    }

    #[inline]
    fn failure(&self) -> Fired {
        self.0.failure()
    }

    #[inline]
    fn finish(&self, out: SimStateBaseOf<R>) -> SimStateBaseOf<R>
    where
        R: PayloadReal,
    {
        self.0.finish(out)
    }
}

impl<B: WordBuffer + ?Sized> WordBuffer for Lent<'_, B> {
    #[inline]
    fn load(&self, i: usize) -> [u32; 4] {
        self.0.load(i)
    }

    #[inline]
    fn store(&mut self, i: usize, w: [u32; 4]) {
        self.0.store(i, w);
    }
}

/// The per-substep cadence of a joint march ([`Advance::advance_joint`]): the work that runs after every internal
/// joint step on the sample's state `x`, its force evaluation and the displacement, and the `done` flag that ends the
/// march.
pub trait JointCadence<R> {
    /// Runs after each internal joint step, on the sample's state `x` the step left, the force evaluation at its
    /// positions, and the displacement `delta`, any of which it may replace (the projections do).
    fn after_step(&mut self, x: &mut State<R>, geom: &mut Geom<R>, delta: &mut State<R>);

    /// Whether the march is done: no further joint step is taken.
    fn done(&self) -> bool;
}

/// What the wrapper hands the occupant beside the state and the times (integrator_contract Part 3): the sim key's
/// macro-step and the substep count the wrapper's law chose for this macro-step.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AdvanceParams<R> {
    /// The macro-step `dt_macro`, fixed for the sim key's horizon (Part 3, Part 5).
    pub dt_macro: R,
    /// `N_sub`, the internal steps per macro-step (dd_integrator §3.3).
    pub n_sub: u32,
}

/// The occupant's answer: the state it reached, the force evaluation at its positions, and the internal steps it took,
/// which the wrapper cannot verify and so takes as reported (Part 2a, Cost 2).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Advanced<R> {
    /// The state at `t_target`, or where the cadence's `done` stopped the march.
    pub state: State<R>,
    /// The force evaluation at `state`'s positions.
    pub geom: Geom<R>,
    /// The internal steps taken, each followed by one call of the cadence.
    pub substeps: u32,
}

/// The occupant seam (integrator_contract Part 2a).
pub trait Advance {
    /// Advances `state`, whose force evaluation is `geom`, from the macro-step grid's `t_now` to its `t_target`, calling
    /// `cadence` after every internal step and stopping early once it is done.
    fn advance<R: AdvanceReal, C: Cadence<R>>(
        state: &State<R>,
        geom: &Geom<R>,
        t_now: u32,
        t_target: u32,
        params: &AdvanceParams<R>,
        cadence: &mut C,
    ) -> Advanced<R>;

    /// [`Advance::advance`], with how the call ended ([`Reached`]), which the wrapper reads to count the macro-step
    /// completed or to end the run. This default is the stepper's rule: the call reached `t_target` when it took the
    /// `N_sub` steps it was asked for ([`Reached::by_count`]). An occupant whose march can end on a failure, or whose
    /// steps are not `N_sub`'s, reports its own ([`crate::regularisation::Composed`]).
    #[inline]
    fn advance_reaching<R: AdvanceReal, C: Cadence<R>>(
        state: &State<R>,
        geom: &Geom<R>,
        t_now: u32,
        t_target: u32,
        params: &AdvanceParams<R>,
        cadence: &mut C,
    ) -> (Advanced<R>, Reached) {
        let out = Self::advance(state, geom, t_now, t_target, params, cadence);
        let reached = Reached::by_count(out.substeps, params.n_sub);
        (out, reached)
    }

    /// [`Advance::advance_reaching`], with the trajectory's carried regularised state ([`Carried`]) passed in and out
    /// beside `(m, r, p)` (integrator_contract Part 2a): the wrapper's call. An occupant that registers once reads its
    /// own state from `carried` and writes it back, so it never rebuilds it from `(m, r, p)`
    /// ([`crate::regularisation::Composed`]). This default is for an occupant that carries nothing, a stepper: the
    /// buffer is left as it was.
    #[inline]
    fn advance_carrying<R: AdvanceReal, C: Cadence<R>>(
        state: &State<R>,
        geom: &Geom<R>,
        t_now: u32,
        t_target: u32,
        params: &AdvanceParams<R>,
        cadence: &mut C,
        _carried: &mut Carried<R>,
    ) -> (Advanced<R>, Reached) {
        Self::advance_reaching(state, geom, t_now, t_target, params, cadence)
    }

    /// [`Advance::advance_carrying`] bounded to `work` counted steps: the lane's uniform unit of work. A call that
    /// has taken `work` steps with its target not reached returns paused (the third value), its numbers in `resume`,
    /// and the next call, handed the same `resume`, goes on from the step after; the calls concatenated are the one
    /// unbounded call, bit for bit. A call that reaches its target or ends returns not paused, `resume` idle. The
    /// state and geometry a paused call returns are the stepper's where it stopped, and a regularised occupant's
    /// as the call began (its own state is in `resume`); a caller never reads either as a recorded boundary. The
    /// `substeps` of a call are the steps it took, not the span's total. This default is for an occupant that cannot
    /// pause: it runs the whole call, which makes its lane's work not uniform; each occupant of the field overrides it.
    ///
    /// **The span is at most one sync boundary** (`t_target - t_now ≤ 1` for a regularised occupant): a paused interval
    /// is resumed at the call's first boundary `k`, so a call that crossed two and paused in the second would resume
    /// with the wrong boundary index and clock. The field's march asks for one grid step at a time, which is one
    /// boundary.
    #[inline]
    #[allow(clippy::too_many_arguments)]
    fn advance_work<R: AdvanceReal, C: Cadence<R>>(
        state: &State<R>,
        geom: &Geom<R>,
        t_now: u32,
        t_target: u32,
        params: &AdvanceParams<R>,
        cadence: &mut C,
        carried: &mut Carried<R>,
        work: u32,
        resume: &mut Resume<R>,
    ) -> (Advanced<R>, Reached, bool) {
        let _ = (work, resume);
        let (out, reached) =
            Self::advance_carrying(state, geom, t_now, t_target, params, cadence, carried);
        (out, reached, false)
    }

    /// The joint march of the FTLE shadow's displacement form (the module's note): `state`, whose force
    /// evaluation is `geom`, and the displacement `delta` advanced together from `t_now` to `t_target` with the
    /// force difference `D`, `cadence` after every internal joint step, stopping early once it is done; the sample's
    /// part is [`Advance::advance`]'s, bit for bit, under the same per-step work. Returns the sample's answer and the
    /// displacement. This default is for an occupant with no joint step: it fails to build where it is reached
    /// ([`Advance::NO_JOINT_STEP`]).
    #[inline]
    fn advance_joint<R: AdvanceReal, D: ForceDifference, C: JointCadence<R>>(
        state: &State<R>,
        geom: &Geom<R>,
        delta: &State<R>,
        _t_now: u32,
        _t_target: u32,
        _params: &AdvanceParams<R>,
        _cadence: &mut C,
    ) -> (Advanced<R>, State<R>) {
        (
            Advanced {
                state: *state,
                geom: *geom,
                substeps: Self::NO_JOINT_STEP,
            },
            *delta,
        )
    }

    /// Whether the occupant's march reports its own sampling points to the cadence ([`Cadence::sample`]), the sync
    /// boundaries it lands on: true of an occupant that owns its time mapping
    /// ([`crate::regularisation::Composed`] over a regularisation). False, this default, of a stepper, whose sampling
    /// points are the macro-step boundaries, which the wrapper reports.
    const OWN_SAMPLING: bool = false;

    /// The build failure of [`Advance::advance_joint`]'s default, read as its step count: evaluated only where an
    /// occupant with no joint step is asked for one, and it fails there (as [`Stepper::FORM`]'s default does).
    const NO_JOINT_STEP: u32 =
        panic!("this occupant has no joint march (Advance::advance_joint; R-974): Heggie × RK4's rides its seam ADVANCE");
}

/// How an `ADVANCE` call ended (integrator_contract Part 2a, Part 7): at its target; short of it, the run able to go
/// on; or with the copy's march ended, which latches at the step it fired on and is never run on (Part 2a § "The sync
/// grid is a fixed quantum of physical time": "a terminal event (a collision, a non-finite state, the step
/// budget run out, Part 6 and Part 7) still latches at the step it fires on").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Reached {
    /// The call reached `t_target`: the macro-step is completed (payload §2, `t_end_step`) and takes its Welford sample
    /// (payload §4).
    Target,
    /// The call stopped short of `t_target`, on the cadence's `done` (a terminal fired, Part 7) or with fewer steps than
    /// asked: the macro-step is not completed.
    Short,
    /// The occupant's state was not finite: the run is `sim_failed` (payload §2), its state the last finite one.
    NonFinite,
    /// The step budget ran out: the copy stops, undetermined, its `state` as it stood (Part 7), and the wrapper
    /// sets the sticky `budget_exhausted` flag.
    Exhausted,
}

impl Reached {
    /// The stepper's rule: `Target` where the `substeps` taken are the `n_sub` asked for, else `Short`.
    #[inline]
    pub fn by_count(substeps: u32, n_sub: u32) -> Reached {
        if substeps == n_sub {
            Reached::Target
        } else {
            Reached::Short
        }
    }

    /// Whether the copy's march has ended, never to be run on: [`Reached::NonFinite`] or [`Reached::Exhausted`].
    #[inline]
    pub fn ended(self) -> bool {
        matches!(self, Reached::NonFinite | Reached::Exhausted)
    }
}

/// A stepper's `ADVANCE`: the fixed `N_sub` `STEP` loop (integrator_contract Part 1, Part 2a). Over a span of
/// `t_target − t_now` macro-steps (one, as the wrapper calls it; none where `t_target` is not after `t_now`), it takes
/// `span · N_sub` steps of `dt_macro / N_sub`, the cadence after each, while the cadence is not done.
impl<S: Stepper> Advance for S {
    #[inline]
    fn advance<R: AdvanceReal, C: Cadence<R>>(
        state: &State<R>,
        geom: &Geom<R>,
        t_now: u32,
        t_target: u32,
        params: &AdvanceParams<R>,
        cadence: &mut C,
    ) -> Advanced<R> {
        // The guard is written out, not as `t_target.saturating_sub(t_now)` as the lint suggests: rust-gpu
        // 0.10.0-alpha.1, the backend the kernel builds with, leaves the `saturating_sub` intrinsic
        // unimplemented, a zombie that fails the SPIR-V build where it is reached (its `builder/intrinsics.rs`).
        #[allow(clippy::implicit_saturating_sub)]
        let span = if t_target > t_now {
            t_target - t_now
        } else {
            0
        };
        let steps = span * params.n_sub;
        let dt = params.dt_macro / R::count(params.n_sub);
        let mut s = *state;
        let mut g = *geom;
        let mut taken = 0;
        while taken < steps && !cadence.done() {
            let (next, next_geom) = S::step(&s, dt, &g);
            s = next;
            g = next_geom;
            cadence.after_step(&mut s, &mut g);
            taken += 1;
        }
        Advanced {
            state: s,
            geom: g,
            substeps: taken,
        }
    }

    /// [`Advance::advance`] cut after `work` steps: the loop's whole state is the steps taken of the span, kept in
    /// `resume.here`, so a pause between two steps is no change to a step.
    #[inline]
    fn advance_work<R: AdvanceReal, C: Cadence<R>>(
        state: &State<R>,
        geom: &Geom<R>,
        t_now: u32,
        t_target: u32,
        params: &AdvanceParams<R>,
        cadence: &mut C,
        _carried: &mut Carried<R>,
        work: u32,
        resume: &mut Resume<R>,
    ) -> (Advanced<R>, Reached, bool) {
        // Written out, as in `advance`, for rust-gpu.
        #[allow(clippy::implicit_saturating_sub)]
        let span = if t_target > t_now {
            t_target - t_now
        } else {
            0
        };
        let steps = span * params.n_sub;
        let dt = params.dt_macro / R::count(params.n_sub);
        let mut s = *state;
        let mut g = *geom;
        let mut taken = resume.here;
        let mut used = 0;
        while taken < steps && !cadence.done() && used < work {
            let (next, next_geom) = S::step(&s, dt, &g);
            s = next;
            g = next_geom;
            cadence.after_step(&mut s, &mut g);
            taken += 1;
            used += 1;
        }
        // The count ran out with the span not taken: paused between two steps, `taken` kept for the call after.
        let paused = taken < steps && !cadence.done();
        resume.live = u32::from(paused);
        resume.here = if paused { taken } else { 0 };
        let out = Advanced {
            state: s,
            geom: g,
            substeps: used,
        };
        let reached = if paused {
            Reached::Short
        } else {
            Reached::by_count(taken, params.n_sub)
        };
        (out, reached, paused)
    }

    /// The stepper's joint march: [`Advance::advance`]'s loop with [`Stepper::joint_step`] in place of the `STEP`, the
    /// same count and step size, so the sample's part is [`Advance::advance`]'s, bit for bit, under the same per-step
    /// work on `x`.
    #[inline]
    fn advance_joint<R: AdvanceReal, D: ForceDifference, C: JointCadence<R>>(
        state: &State<R>,
        geom: &Geom<R>,
        delta: &State<R>,
        t_now: u32,
        t_target: u32,
        params: &AdvanceParams<R>,
        cadence: &mut C,
    ) -> (Advanced<R>, State<R>) {
        // Written out, as in `advance`, for rust-gpu.
        #[allow(clippy::implicit_saturating_sub)]
        let span = if t_target > t_now {
            t_target - t_now
        } else {
            0
        };
        let steps = span * params.n_sub;
        let dt = params.dt_macro / R::count(params.n_sub);
        let mut s = *state;
        let mut g = *geom;
        let mut d = *delta;
        let mut taken = 0;
        while taken < steps && !cadence.done() {
            let (next, next_geom, next_delta) = S::joint_step::<R, D>(&s, &d, dt, &g);
            s = next;
            g = next_geom;
            d = next_delta;
            cadence.after_step(&mut s, &mut g, &mut d);
            taken += 1;
        }
        (
            Advanced {
                state: s,
                geom: g,
                substeps: taken,
            },
            d,
        )
    }
}
