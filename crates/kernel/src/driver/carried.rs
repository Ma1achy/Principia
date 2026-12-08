//! The carried regularised state: what a regularised occupant keeps of its own from one `ADVANCE` call to the next,
//! beside the Cartesian `(m, r, p)` (integrator_contract Part 2a; dd_simstate_payload §1, "The carried regularised
//! state").
//!
//! **Why it exists.** An occupant that registers once (Heggie, logH) maps the Cartesian state to its own variables at
//! `t = 0` and never again: rebuilding them from `(m, r, p)` at a later call is a re-registration, a pass through the
//! Levi-Civita inverse and a re-frozen energy, and the march after it is no longer the march registered once
//! (pitfalls §4). So the occupant's own state crosses the seam in this buffer, and the wrapper passes it into every
//! call ([`super::advance::Advance::advance_carrying`]).
//!
//! **Where it lives.** The plan is unclear here (the carried state "in `SimState` or a buffer beside it"); chose a
//! buffer beside `SimState`, one element per trajectory at the trajectory's own index, as the word buffer is, because
//! it leaves the GPU payload's layout, its ledger rows and its schema version as they are, and a trajectory under a
//! stepper pays nothing for numbers it would not use, and Aarseth–Zare uses only the step total, the count and one energy. It is
//! part of the one logical payload `f(IC, sim key, t)`: stored, evicted, recomputed and resumed with the `SimState` it
//! sits beside.
//!
//! **Its layout** ([`Carried`]) is occupant-neutral: fourteen floats at the working precision, whose meaning is the
//! occupant's that wrote them, and four `u32`. Heggie's fourteen are `Q₀, Q₁, Q₂`, `P₀, P₁, P₂`, the frozen energy `h`
//! and its interval clock `t` ([`crate::regularisation::heggie::carried_state`]); logH's are `B`, `W` and its interval
//! clock `t`, the first three, the rest 0 ([`crate::regularisation::logh::carried_state`]); Aarseth–Zare's is only
//! `x[12]`, the `E` of its first registration, which its regularised drift reads against. 72 bytes at f32, 128 at f64.
//!
//! **The re-registration count** ([`Carried::re_registrations`]; integrator_contract § "The profile gains a field"):
//! the registrations the trajectory's occupant made at a sync boundary after `t = 0`. It is 0 for an occupant that
//! registers once and whose state is carried, and one per boundary marched on from for Aarseth–Zare. The plan is
//! unclear here (a profile field, a per-trajectory count or both, and whether the registration at `t = 0` counts);
//! chose a per-trajectory count here, because the profile is one static row per pair and cannot hold a number that
//! differs between trajectories, and chose not to count the registration at `t = 0`, because every regularised
//! occupant makes that one, and what sets the methods apart is each later pass of a marched state through the chart.

/// One trajectory's carried regularised state (the module's note). `repr(C)`: its fields in this order with no
/// padding, 72 bytes at f32 and 128 at f64.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Carried<R> {
    /// The occupant's own numbers, in the occupant's order; all zero while unregistered.
    pub x: [R; 14],
    /// The running total of the occupant's steps since `t = 0`, every stepper call and landing retake counted, which
    /// its step budget reads. An occupant that keeps no running total leaves it 0.
    pub steps: u32,
    /// The registrations made at a sync boundary after `t = 0`.
    pub re_registrations: u32,
    /// 1 once an occupant has registered into `x`, 0 before.
    pub registered: u32,
    /// Unused, 0: it keeps the element a multiple of 8 bytes at both widths.
    pub reserved: u32,
}

impl<R: Copy + Default> Carried<R> {
    /// A trajectory's buffer at `t = 0`, before its occupant has registered: every field 0.
    #[inline]
    pub fn unregistered() -> Self {
        Carried {
            x: [R::default(); 14],
            steps: 0,
            re_registrations: 0,
            registered: 0,
            reserved: 0,
        }
    }
}

impl<R: Copy + Default> Default for Carried<R> {
    #[inline]
    fn default() -> Self {
        Self::unregistered()
    }
}

/// A march paused inside one `ADVANCE` call, with what the next call needs to go on from the step it stopped after
/// ([`super::advance::Advance::advance_work`]). It holds an interval's loop locals: for a regularised occupant, the
/// interval's two regularised states (the current and the last kept), its entry size and its flags; for a stepper,
/// the steps taken of the call's span. Idle (`live` 0) the call starts at its beginning.
///
/// A call that does not pause leaves it idle, so a caller that never bounds the work never sees it. Don't rebuild a
/// paused interval from the Cartesian state or the [`Carried`] buffer: both stand on the interval's first boundary,
/// and a march restarted from them retakes steps it already took.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Resume<R> {
    /// The paused interval's current regularised state, in the occupant's order.
    pub cur: [R; 16],
    /// The interval's last kept state, in the same order.
    pub kept: [R; 16],
    /// The interval's entry size.
    pub entry: R,
    /// 1 while a call is paused, 0 idle.
    pub live: u32,
    /// The counted steps the interval has taken (a stepper: the steps of the span taken).
    pub here: u32,
    /// 1 where the interval has taken a step.
    pub stepped: u32,
    /// 1 where the interval's last kept state is on its boundary.
    pub landed: u32,
    /// 1 where the interval has counted its closing.
    pub closed: u32,
    /// 1 where the last step's size was finite.
    pub size_finite: u32,
}

impl<R: Copy + Default> Resume<R> {
    /// A march not paused.
    #[inline]
    pub fn idle() -> Self {
        Resume {
            cur: [R::default(); 16],
            kept: [R::default(); 16],
            entry: R::default(),
            live: 0,
            here: 0,
            stepped: 0,
            landed: 0,
            closed: 0,
            size_finite: 0,
        }
    }
}

impl<R: Copy + Default> Default for Resume<R> {
    #[inline]
    fn default() -> Self {
        Self::idle()
    }
}
