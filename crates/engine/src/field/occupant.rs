//! The occupant the field marches: the sim key's [`Integrator`], a runtime pair, bound to its monomorphised type
//! `kernel::regularisation::Composed<S, G>` by the one match in [`bind`], which hands back the one generic march,
//! [`super::record::start`] at that type: the one loop (`kernel::driver::march`) with the pair's regulariser and
//! stepper boxes. Every one of the sixteen pairs has an arm.
//!
//! **Every pair runs on the CPU** ([`check_cpu`]; integrator_contract Part 2b: "a pair measured not to work carries a
//! warning, never a block"). A pair the kernel's pair table (`kernel::regularisation::pairs::PairTable::part_2b`)
//! measured not to work carries the cell's warning ([`warning`]): Aarseth–Zare × every stepper, and Heggie × KDK, ×
//! Yoshida-4 and × Yoshida-6.
//!
//! **On the GPU** ([`check_gpu`]): every pair has a baked entry (`kernel::stage::survey_variants`,
//! `crate::variants::plain_entry`), the same `Composed<S, G>` as the CPU's march at the same values, each in a module of
//! its own that is compiled when the pair is first marched. A measured-bad pair runs there with the same warning as on the
//! CPU, never a block.
//!
//! **The regularisations' values** ([`FieldAz`], [`FieldLogH`]): Aarseth–Zare's and logH's step-control values are
//! Heggie's ([`FieldValues`], the CPU field's), field for field, logH in its logH mode. They are calibrations with no
//! register entry, and these are the values the field measures Heggie at.

use std::fmt;

use kernel::detect::collision::CollisionRadius;
use kernel::driver::march::Pair;
use kernel::occupant::kdk::Kdk;
use kernel::occupant::rk4::Rk4;
use kernel::occupant::yoshida4::Yoshida4;
use kernel::occupant::yoshida6::Yoshida6;
use kernel::regularisation::az::AarsethZare;
use kernel::regularisation::heggie::Heggie;
use kernel::regularisation::logh::LogH;
use kernel::regularisation::pairs::PairTable;
use kernel::regularisation::{Composed, NoRegularisation};

use super::record::Grid;
use super::FieldError;
use crate::contract::sim_config::{EscapeRule, Integrator, Regularisation, Stepper};
use crate::first_slice::HeggieRk4;
pub use kernel::stage::survey::{FieldAz, FieldLogH, FieldValues};

/// Why a backend does not march a pair: a value a front end can match and show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OccupantRefused {
    /// The GPU survey has no baked variant of the pair: none today, a pair added to the selectors without its module.
    NoGpuVariant {
        /// The pair.
        integrator: Integrator,
    },
}

impl OccupantRefused {
    /// The pair refused.
    pub fn integrator(&self) -> Integrator {
        match *self {
            Self::NoGpuVariant { integrator } => integrator,
        }
    }
}

impl fmt::Display for OccupantRefused {
    /// Labels and values only: the pair and why, short enough to sit beside the selectors.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let i = self.integrator();
        match self {
            Self::NoGpuVariant { .. } => write!(
                f,
                "{} × {} · no GPU variant",
                i.regularisation.label(),
                i.stepper.label()
            ),
        }
    }
}

impl std::error::Error for OccupantRefused {}

impl From<OccupantRefused> for FieldError {
    fn from(e: OccupantRefused) -> Self {
        Self::Occupant(e)
    }
}

/// Whether the CPU field marches `integrator`: every pair, a measured-bad one with its [`warning`] (the module's note).
/// The one place the CPU's policy is decided: [`bind`] and the Run window read it.
pub fn check_cpu(integrator: Integrator) -> Result<(), OccupantRefused> {
    let _ = integrator;
    Ok(())
}

/// The warning `integrator` carries: its pair table cell's where the pair was measured not to work, else none.
pub fn warning(integrator: Integrator) -> Option<&'static str> {
    integrator.pair().warning(&PairTable::part_2b())
}

/// Whether the GPU survey marches `integrator`: where the survey bakes an entry of it ([`crate::variants::plain_entry`]),
/// which is every pair.
pub fn check_gpu(integrator: Integrator) -> Result<(), OccupantRefused> {
    check_cpu(integrator)?;
    match crate::variants::plain_entry(integrator) {
        Some(_) => Ok(()),
        None => Err(OccupantRefused::NoGpuVariant { integrator }),
    }
}

/// One sample begun, not marched: a [`super::record::Slot`], the unit every dispatch advances.
pub type StartFn = fn(
    EscapeRule,
    &Grid,
    &kernel::decode::Ic<f32>,
    Option<kernel::decode::Degenerate>,
    CollisionRadius,
    bool,
    bool,
) -> super::record::Slot;

/// An occupant bound to its type: its marches.
#[derive(Clone, Copy)]
pub struct Bound {
    /// The sample begun as a resumable slot ([`super::record::start`]): the march every dispatch advances.
    pub start: StartFn,
    /// The f64 march of the bound type, `computeIC`'s, watched: the hover line's.
    pub march64: fn(
        &kernel::decode::Ic<f64>,
        &crate::precision::MarchKey64,
        &mut dyn crate::hover::path::Walk,
    ),
    /// The same f64 march, a few landings at a time: Listen's.
    pub advance64: crate::hover::stepped::Advance64,
    /// The f64 march of the bound type with its path, `computeIC`'s and `computeICState`'s: the Inspector window's.
    pub marched: MarchedFn,
}

/// The f64 march with its path ([`Bound::marched`]).
pub type MarchedFn = fn(
    &kernel::decode::Ic<f64>,
    Option<kernel::decode::Degenerate>,
    &crate::contract::sim_config::SimConfig,
) -> Result<crate::inspector::Marched, crate::compute::ComputeError>;

impl fmt::Debug for Bound {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Bound").finish_non_exhaustive()
    }
}

/// The pair `P` bound.
pub fn bound<P: Pair + 'static>() -> Bound {
    Bound {
        start: super::record::start::<P>,
        march64: crate::hover::path::march64::<P>,
        advance64: crate::hover::stepped::advance64::<P>,
        marched: crate::inspector::marched::<P>,
    }
}

/// The force evaluations one stepper call of `integrator` makes: its composed occupant's profile's, the pair's own
/// (a stepper under a regularisation evaluates the coupled flow, Yoshida-4 nine times where it alone is three).
pub fn call_evals(integrator: Integrator) -> u32 {
    use Regularisation as G;
    use Stepper as S;
    fn evals<St: kernel::occupant::Stepper, Gr: kernel::regularisation::Regularisation>() -> u32 {
        Composed::<St, Gr>::profile().force_evals
    }
    match (integrator.regularisation, integrator.stepper) {
        (G::None, S::Kdk) => evals::<Kdk, NoRegularisation>(),
        (G::None, S::Yoshida4) => evals::<Yoshida4, NoRegularisation>(),
        (G::None, S::Yoshida6) => evals::<Yoshida6, NoRegularisation>(),
        (G::None, S::Rk4) => evals::<Rk4, NoRegularisation>(),
        (G::AarsethZare, S::Kdk) => evals::<Kdk, AarsethZare<FieldAz>>(),
        (G::AarsethZare, S::Yoshida4) => evals::<Yoshida4, AarsethZare<FieldAz>>(),
        (G::AarsethZare, S::Yoshida6) => evals::<Yoshida6, AarsethZare<FieldAz>>(),
        (G::AarsethZare, S::Rk4) => evals::<Rk4, AarsethZare<FieldAz>>(),
        (G::Heggie, S::Kdk) => evals::<Kdk, Heggie<FieldValues>>(),
        (G::Heggie, S::Yoshida4) => evals::<Yoshida4, Heggie<FieldValues>>(),
        (G::Heggie, S::Yoshida6) => evals::<Yoshida6, Heggie<FieldValues>>(),
        (G::Heggie, S::Rk4) => evals::<Rk4, Heggie<FieldValues>>(),
        (G::LogH, S::Kdk) => evals::<Kdk, LogH<FieldLogH>>(),
        (G::LogH, S::Yoshida4) => evals::<Yoshida4, LogH<FieldLogH>>(),
        (G::LogH, S::Yoshida6) => evals::<Yoshida6, LogH<FieldLogH>>(),
        (G::LogH, S::Rk4) => evals::<Rk4, LogH<FieldLogH>>(),
    }
}

/// The one match from the runtime pair to its type (the module's note); refused as [`check_cpu`] refuses.
pub fn bind(integrator: Integrator) -> Result<Bound, OccupantRefused> {
    use Regularisation as G;
    use Stepper as S;
    check_cpu(integrator)?;
    Ok(match (integrator.regularisation, integrator.stepper) {
        (G::None, S::Kdk) => bound::<Composed<Kdk, NoRegularisation>>(),
        (G::None, S::Yoshida4) => bound::<Composed<Yoshida4, NoRegularisation>>(),
        (G::None, S::Yoshida6) => bound::<Composed<Yoshida6, NoRegularisation>>(),
        (G::None, S::Rk4) => bound::<Composed<Rk4, NoRegularisation>>(),
        (G::AarsethZare, S::Kdk) => bound::<Composed<Kdk, AarsethZare<FieldAz>>>(),
        (G::AarsethZare, S::Yoshida4) => bound::<Composed<Yoshida4, AarsethZare<FieldAz>>>(),
        (G::AarsethZare, S::Yoshida6) => bound::<Composed<Yoshida6, AarsethZare<FieldAz>>>(),
        (G::AarsethZare, S::Rk4) => bound::<Composed<Rk4, AarsethZare<FieldAz>>>(),
        (G::Heggie, S::Kdk) => bound::<Composed<Kdk, Heggie<FieldValues>>>(),
        (G::Heggie, S::Yoshida4) => bound::<Composed<Yoshida4, Heggie<FieldValues>>>(),
        (G::Heggie, S::Yoshida6) => bound::<Composed<Yoshida6, Heggie<FieldValues>>>(),
        (G::Heggie, S::Rk4) => bound::<HeggieRk4>(),
        (G::LogH, S::Kdk) => bound::<Composed<Kdk, LogH<FieldLogH>>>(),
        (G::LogH, S::Yoshida4) => bound::<Composed<Yoshida4, LogH<FieldLogH>>>(),
        (G::LogH, S::Yoshida6) => bound::<Composed<Yoshida6, LogH<FieldLogH>>>(),
        (G::LogH, S::Rk4) => bound::<Composed<Rk4, LogH<FieldLogH>>>(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every pair of the Run window's selectors.
    fn every_pair() -> impl Iterator<Item = Integrator> {
        Regularisation::ALL.into_iter().flat_map(|regularisation| {
            Stepper::ALL.into_iter().map(move |stepper| Integrator {
                regularisation,
                stepper,
            })
        })
    }

    /// The pairs the pair table measured bad, as the module's note lists them.
    fn measured_bad(i: Integrator) -> bool {
        match i.regularisation {
            Regularisation::None | Regularisation::LogH => false,
            Regularisation::Heggie => i.stepper != Stepper::Rk4,
            Regularisation::AarsethZare => true,
        }
    }

    fn check_policy(gpu: impl Fn(Integrator) -> Result<(), OccupantRefused>) {
        for i in every_pair() {
            assert!(
                check_cpu(i).is_ok() && bind(i).is_ok(),
                "{i:?}: the CPU refuses it"
            );
            assert_eq!(warning(i).is_some(), measured_bad(i), "{i:?}: its warning");
            assert!(gpu(i).is_ok(), "{i:?} on the GPU");
        }
    }

    /// Every pair runs on the CPU and on the GPU, a measured-bad one with its cell's warning on both.
    #[test]
    fn every_pair_runs_on_the_cpu_and_on_the_gpu() {
        check_policy(check_gpu);
        let az = Integrator {
            regularisation: Regularisation::AarsethZare,
            stepper: Stepper::Rk4,
        };
        assert_eq!(
            warning(az),
            Some(kernel::regularisation::pairs::AARSETH_ZARE_RK4_WARNING)
        );
    }

    validation::negative_control!(
        every_pair_runs_on_the_cpu_and_on_the_gpu,
        "a GPU check that refuses the measured-bad pairs, as a module without them would",
        expected = "on the GPU",
        check_policy(|i| if measured_bad(i) {
            Err(OccupantRefused::NoGpuVariant { integrator: i })
        } else {
            Ok(())
        })
    );

    /// Every pair bound by `bind` marches its own regularisation: after a short march from the figure-eight, the carried
    /// buffer is registered under every regularisation and untouched under `none`, and only Aarseth–Zare has
    /// re-registered.
    fn check_marches(bind: impl Fn(Integrator) -> Result<Bound, OccupantRefused>) {
        let ic = crate::first_slice::narrow(&validation_free_figure_eight());
        let key = crate::first_slice::uniforms(0.5).expect("the key");
        let grid = super::super::record::Grid::of(&key);
        for i in every_pair() {
            let mut slot = (bind(i).unwrap().start)(
                EscapeRule::default(),
                &grid,
                &ic,
                None,
                key.radius,
                key.stop_on_escape,
                false,
            );
            slot.go(u32::MAX, &mut super::super::record::NoTap);
            let carried = slot.finish().end.expect("a march").carried;
            let regularised = i.regularisation != Regularisation::None;
            let az = i.regularisation == Regularisation::AarsethZare;
            assert_eq!(
                (carried.registered == 1, carried.re_registrations > 0),
                (regularised, az),
                "{i:?} does not march its own regularisation"
            );
        }
    }

    /// The figure-eight start (Chenciner–Montgomery), at f64.
    fn validation_free_figure_eight() -> kernel::decode::Ic<f64> {
        let (x, y) = (0.970_004_36, -0.243_087_53);
        let (vx, vy) = (0.466_203_685, 0.432_365_73);
        kernel::decode::Ic {
            m: [1.0; 3],
            r: [[x, y], [-x, -y], [0.0, 0.0]],
            p: [[vx, vy], [vx, vy], [-2.0 * vx, -2.0 * vy]],
        }
    }

    #[test]
    fn a_bound_pair_marches_its_own_regularisation() {
        check_marches(bind);
    }

    validation::negative_control!(
        a_bound_pair_marches_its_own_regularisation,
        "a bind that ignores the selection and binds Heggie × RK4 for every pair",
        expected = "does not march its own regularisation",
        check_marches(|_| Ok(bound::<HeggieRk4>()))
    );
}
