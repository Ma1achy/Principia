//! The regularisation axis: the second occupant slot, independent of the stepper (integrator_contract Part 2b, Part
//! 2a).
//!
//! **Two slots.** The stepper ([`crate::occupant`]) and the regularisation are chosen separately, and the bound
//! occupant is their composition, [`Composed<S, G>`], which implements the occupant seam [`Advance`]. The slot has Part
//! 2b's four kinds ([`Kind`]): `none`, Aarseth–Zare, Heggie and logH. Like the steppers, a regularisation is a Rust type
//! implementing [`Regularisation`], bound at build time.
//!
//! **`owns_time_mapping` is the composed occupant's** (Part 2a): [`Composed::profile`] reports it as
//! [`Kind::owns_time_mapping`], true whenever the regularisation is not `none`, whatever the regularisation's own
//! profile says.
//!
//! **`none`** ([`NoRegularisation`]) is built here: Cartesian, the independent control, always available. Its pairs are
//! separable, so each is the stepper's own form: the stepper's profile and the stepper's `ADVANCE`. **Aarseth–Zare**
//! ([`az::AarsethZare`]) is built in [`az`]; Heggie's regularised system, its march, registered once at `t = 0`, and
//! its seam `ADVANCE` in [`heggie`]. Under Aarseth–Zare and Heggie the stepper is applied to the regularised
//! equations of motion in its form on a non-separable system ([`form`]).
//!
//! **logH** ([`logh`]) has its two time modes, its own state, its steps, its direct march, registered once at
//! `t = 0`, and its seam `ADVANCE` ([`logh::LogH`]), which carries `B`, `W` and its clock as Heggie's carries `(Q, P, h)`.
//!
//! [`heggie_joint`] is the FTLE shadow's joint step on Heggie × RK4, the default occupant.
//!
//! [`budget`] is the regularised integration floor: the step budget as a rate, the sticky exhaustion flag and the
//! two counted signals in `budget_bits`.
//!
//! [`sync`] is the regularised occupants' sync grid, the fixed quantum `Δ_sync` every march lands on (Part 2a).
//!
//! [`pairs`] is Part 2b's pair table and the selection of a pair; [`dt_max`] is the per-trajectory largest-step
//! diagnostic with its "no usable step" sentinel (Part 2c).

pub mod az;
pub mod budget;
pub mod dt_max;
pub mod form;
pub mod heggie;
pub mod heggie_joint;
pub mod interval;
pub mod logh;
pub mod pairs;
pub mod sync;

use core::marker::PhantomData;

use crate::driver::advance::{Advance, AdvanceParams, AdvanceReal, Advanced, Cadence, Reached};
use crate::occupant::{CapabilityProfile, Geom, State, Stepper};

/// The regularisation slot's four kinds (Part 2b).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// `none`: Cartesian, the independent control.
    None,
    /// Aarseth–Zare: two pairs, re-registered at every sync boundary.
    AarsethZare,
    /// Heggie 1974 (global): three relative vectors, no reference body.
    Heggie,
    /// logH (algorithmic): a time transformation only.
    LogH,
}

impl Kind {
    /// Every kind.
    pub const ALL: [Kind; 4] = [Kind::None, Kind::AarsethZare, Kind::Heggie, Kind::LogH];

    /// Whether an occupant composed with this regularisation owns its time mapping: whenever it is not `none` (Part
    /// 2a).
    #[inline]
    pub const fn owns_time_mapping(self) -> bool {
        !matches!(self, Kind::None)
    }
}

/// A regularisation occupant: its kind, and the pair it forms with a stepper `S`.
pub trait Regularisation {
    /// Which of the slot's kinds this is.
    const KIND: Kind;

    /// [`Kind::owns_time_mapping`] of [`Self::KIND`], evaluated at compile time. Don't call that on `KIND` inside a
    /// march: the enum compare is a `u8` at run time, which SPIR-V does not take without the Int8 capability.
    const OWNS_TIME_MAPPING: bool = Self::KIND.owns_time_mapping();

    /// The profile of the pair with the stepper `S` (Part 2b: "the composed occupant's profile is the pair's, not the
    /// stepper's row"). Its `owns_time_mapping` is not read: [`Composed::profile`] sets that from [`Self::KIND`].
    fn profile<S: Stepper>() -> CapabilityProfile;

    /// The pair's `ADVANCE` ([`Advance::advance`]).
    fn advance<S: Stepper, R: AdvanceReal, C: Cadence<R>>(
        state: &State<R>,
        geom: &Geom<R>,
        t_now: u32,
        t_target: u32,
        params: &AdvanceParams<R>,
        cadence: &mut C,
    ) -> Advanced<R>;

    /// The pair's `ADVANCE` with how the call ended ([`Advance::advance_reaching`]). This default is the kind's rule. An
    /// occupant that owns its time mapping reached its target unless the cadence's `done` stopped it: its march stops
    /// only on the sync grid, at the latest boundary at or before `t_target` (Part 2a § "The sync grid is a fixed
    /// quantum of physical time"), and the steps it took there are its own, not the wrapper's `N_sub` (Part 2a,
    /// Cost 2). `none` keeps the stepper's rule ([`Reached::by_count`]). **This default suits only a march that cannot
    /// fail**: it never reports [`Reached::NonFinite`] or [`Reached::Exhausted`], so a regularisation whose march can
    /// end non-finite or on its step budget reports it in its own, as [`az::AarsethZare`], [`heggie::Heggie`] and
    /// [`logh::LogH`] do.
    #[inline]
    fn advance_reaching<S: Stepper, R: AdvanceReal, C: Cadence<R>>(
        state: &State<R>,
        geom: &Geom<R>,
        t_now: u32,
        t_target: u32,
        params: &AdvanceParams<R>,
        cadence: &mut C,
    ) -> (Advanced<R>, Reached) {
        let out = Self::advance::<S, R, C>(state, geom, t_now, t_target, params, cadence);
        let reached = if !Self::OWNS_TIME_MAPPING {
            Reached::by_count(out.substeps, params.n_sub)
        } else if cadence.done() {
            Reached::Short
        } else {
            Reached::Target
        };
        (out, reached)
    }

    /// The pair's `ADVANCE` with the trajectory's carried regularised state passed in and out beside `(m, r, p)`
    /// ([`Advance::advance_carrying`]; Part 2a). This default is for a regularisation that carries nothing: the buffer
    /// is left as it was. One that registers once keeps its own state there ([`heggie::Heggie`], [`logh::LogH`]); one that
    /// re-registers counts its registrations there, and carries its running step total ([`az::AarsethZare`]).
    #[inline]
    fn advance_carrying<S: Stepper, R: AdvanceReal, C: Cadence<R>>(
        state: &State<R>,
        geom: &Geom<R>,
        t_now: u32,
        t_target: u32,
        params: &AdvanceParams<R>,
        cadence: &mut C,
        _carried: &mut crate::driver::carried::Carried<R>,
    ) -> (Advanced<R>, Reached) {
        Self::advance_reaching::<S, R, C>(state, geom, t_now, t_target, params, cadence)
    }

    /// The pair's bounded `ADVANCE` ([`Advance::advance_work`]). This default runs the whole call: a regularisation
    /// whose interval can be paused overrides it.
    #[inline]
    #[allow(clippy::too_many_arguments)]
    fn advance_work<S: Stepper, R: AdvanceReal, C: Cadence<R>>(
        state: &State<R>,
        geom: &Geom<R>,
        t_now: u32,
        t_target: u32,
        params: &AdvanceParams<R>,
        cadence: &mut C,
        carried: &mut crate::driver::carried::Carried<R>,
        work: u32,
        resume: &mut crate::driver::carried::Resume<R>,
    ) -> (Advanced<R>, Reached, bool) {
        let _ = (work, resume);
        let (out, reached) = Self::advance_carrying::<S, R, C>(
            state, geom, t_now, t_target, params, cadence, carried,
        );
        (out, reached, false)
    }
}

/// `none`: no regularisation. The pair with a stepper is the stepper itself (Part 2b: "The `none` pairs are separable,
/// so each stepper's own form applies").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NoRegularisation;

impl Regularisation for NoRegularisation {
    const KIND: Kind = Kind::None;

    #[inline]
    fn profile<S: Stepper>() -> CapabilityProfile {
        S::profile()
    }

    #[inline]
    fn advance<S: Stepper, R: AdvanceReal, C: Cadence<R>>(
        state: &State<R>,
        geom: &Geom<R>,
        t_now: u32,
        t_target: u32,
        params: &AdvanceParams<R>,
        cadence: &mut C,
    ) -> Advanced<R> {
        <S as Advance>::advance(state, geom, t_now, t_target, params, cadence)
    }

    #[inline]
    fn advance_work<S: Stepper, R: AdvanceReal, C: Cadence<R>>(
        state: &State<R>,
        geom: &Geom<R>,
        t_now: u32,
        t_target: u32,
        params: &AdvanceParams<R>,
        cadence: &mut C,
        carried: &mut crate::driver::carried::Carried<R>,
        work: u32,
        resume: &mut crate::driver::carried::Resume<R>,
    ) -> (Advanced<R>, Reached, bool) {
        <S as Advance>::advance_work(
            state, geom, t_now, t_target, params, cadence, carried, work, resume,
        )
    }
}

/// The composed occupant: the stepper `S` under the regularisation `G`. A type, never a value.
#[derive(Clone, Copy, Debug)]
pub struct Composed<S, G>(PhantomData<(S, G)>);

impl<S: Stepper, G: Regularisation> Composed<S, G> {
    /// The composed occupant's profile: the pair's ([`Regularisation::profile`]), with `owns_time_mapping` true
    /// whenever the regularisation is not `none` (Part 2a).
    #[inline]
    pub fn profile() -> CapabilityProfile {
        CapabilityProfile {
            owns_time_mapping: G::KIND.owns_time_mapping(),
            ..G::profile::<S>()
        }
    }
}

impl<S: Stepper, G: Regularisation> Advance for Composed<S, G> {
    /// An occupant that owns its time mapping samples on its sync grid, from inside its march.
    const OWN_SAMPLING: bool = G::KIND.owns_time_mapping();

    #[inline]
    fn advance<R: AdvanceReal, C: Cadence<R>>(
        state: &State<R>,
        geom: &Geom<R>,
        t_now: u32,
        t_target: u32,
        params: &AdvanceParams<R>,
        cadence: &mut C,
    ) -> Advanced<R> {
        G::advance::<S, R, C>(state, geom, t_now, t_target, params, cadence)
    }

    #[inline]
    fn advance_reaching<R: AdvanceReal, C: Cadence<R>>(
        state: &State<R>,
        geom: &Geom<R>,
        t_now: u32,
        t_target: u32,
        params: &AdvanceParams<R>,
        cadence: &mut C,
    ) -> (Advanced<R>, Reached) {
        G::advance_reaching::<S, R, C>(state, geom, t_now, t_target, params, cadence)
    }

    #[inline]
    fn advance_carrying<R: AdvanceReal, C: Cadence<R>>(
        state: &State<R>,
        geom: &Geom<R>,
        t_now: u32,
        t_target: u32,
        params: &AdvanceParams<R>,
        cadence: &mut C,
        carried: &mut crate::driver::carried::Carried<R>,
    ) -> (Advanced<R>, Reached) {
        G::advance_carrying::<S, R, C>(state, geom, t_now, t_target, params, cadence, carried)
    }

    #[inline]
    fn advance_work<R: AdvanceReal, C: Cadence<R>>(
        state: &State<R>,
        geom: &Geom<R>,
        t_now: u32,
        t_target: u32,
        params: &AdvanceParams<R>,
        cadence: &mut C,
        carried: &mut crate::driver::carried::Carried<R>,
        work: u32,
        resume: &mut crate::driver::carried::Resume<R>,
    ) -> (Advanced<R>, Reached, bool) {
        G::advance_work::<S, R, C>(
            state, geom, t_now, t_target, params, cadence, carried, work, resume,
        )
    }
}
