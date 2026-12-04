//! The occupant the field marches: the sim key's [`Integrator`], a runtime pair, bound to its monomorphised type
//! `kernel::regularisation::Composed<S, G>` by the one match in [`bind`], which hands back the one generic march,
//! [`super::record::sample_under`] at that type. Nothing below the match reads which regularisation or stepper it is:
//! the march sees only the occupant seam (`kernel::driver::advance::Advance`). Every one of the sixteen pairs has an
//! arm.
//!
//! **Every pair runs on the CPU** ([`check_cpu`]; integrator_contract Part 2b: "a pair measured not to work carries a
//! warning, never a block"). A pair the kernel's pair table (`kernel::regularisation::pairs::PairTable::part_2b`)
//! measured not to work carries the cell's warning ([`warning`]): Aarseth–Zare × every stepper, and Heggie × KDK, ×
//! Yoshida-4 and × Yoshida-6.
//!
//! **On the GPU** ([`check_gpu`]): the survey bakes one occupant, Heggie × RK4 (`kernel::stage::survey::
//! SurveyOccupant`); every other pair is refused there.
//!
//! **The regularisations' values** ([`FieldAz`], [`FieldLogH`]): Aarseth–Zare's and logH's step-control values are
//! Heggie's ([`FieldValues`], the CPU field's), field for field, logH in its logH mode. They are calibrations with no
//! register entry, and these are the values the field measures Heggie at.

use std::fmt;

use kernel::detect::collision::CollisionRadius;
use kernel::driver::advance::Advance;
use kernel::occupant::kdk::Kdk;
use kernel::occupant::rk4::Rk4;
use kernel::occupant::yoshida4::Yoshida4;
use kernel::occupant::yoshida6::Yoshida6;
use kernel::regularisation::az::{AarsethZare, AzConfig, AzParams, AzReal};
use kernel::regularisation::heggie::{Heggie, HgConfig};
use kernel::regularisation::logh::{LhConfig, LhParams, LogH};
use kernel::regularisation::pairs::{LogHMode, PairTable};
use kernel::regularisation::{Composed, NoRegularisation};

use super::record::{Grid, Sampled};
use crate::compute::ComputeError;
use crate::contract::sim_config::{EscapeRule, Integrator, Regularisation, Stepper};
use crate::first_slice::HeggieRk4;
pub use kernel::stage::survey::FieldValues;

/// Why a backend does not march a pair: a value a front end can match and show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OccupantRefused {
    /// The GPU survey has no baked variant of the pair.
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

impl From<OccupantRefused> for ComputeError {
    fn from(e: OccupantRefused) -> Self {
        ComputeError(e.to_string())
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

/// Whether the GPU survey marches `integrator`: only the occupant it bakes, Heggie × RK4.
pub fn check_gpu(integrator: Integrator) -> Result<(), OccupantRefused> {
    check_cpu(integrator)?;
    match integrator == Integrator::default() {
        true => Ok(()),
        false => Err(OccupantRefused::NoGpuVariant { integrator }),
    }
}

/// One sample's march under a bound occupant: [`super::record::sample_under`] at its type.
pub type SampleFn = fn(
    EscapeRule,
    &Grid,
    &kernel::decode::Ic<f32>,
    Option<kernel::decode::Degenerate>,
    CollisionRadius,
    bool,
    bool,
) -> Sampled<kernel::driver::carried::Carried<f32>>;

/// An occupant bound to its type: its march, and whether it samples on its own sync grid (`Advance::OWN_SAMPLING`),
/// which decides the grid the march counts on ([`Grid::of`]).
#[derive(Clone, Copy)]
pub struct Bound {
    /// The march.
    pub march: SampleFn,
    /// `Advance::OWN_SAMPLING` of the bound type.
    pub own_sampling: bool,
}

impl fmt::Debug for Bound {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Bound")
            .field("own_sampling", &self.own_sampling)
            .finish_non_exhaustive()
    }
}

/// The occupant `A` bound.
pub fn bound<A: Advance>() -> Bound {
    Bound {
        march: super::record::sample_under::<A>,
        own_sampling: A::OWN_SAMPLING,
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

/// Aarseth–Zare's values for the field: Heggie's ([`FieldValues`]), field for field (the module's note).
#[derive(Clone, Copy, Debug)]
pub struct FieldAz;

impl AzConfig for FieldAz {
    fn params<R: AzReal>() -> AzParams<R> {
        let v = <FieldValues as HgConfig>::params::<R>();
        AzParams {
            eta: v.eta,
            delta_sync: v.delta_sync,
            tiny: v.tiny,
            predictive_f: v.predictive_f,
            step_budget_rate: v.step_budget_rate,
            n_min: v.n_min,
            clamp: v.clamp,
            secant_tries: v.secant_tries,
            bisect_tries: v.bisect_tries,
        }
    }
}

/// logH's values for the field, in its logH mode: Heggie's ([`FieldValues`]), field for field (the module's note).
#[derive(Clone, Copy, Debug)]
pub struct FieldLogH;

impl LhConfig for FieldLogH {
    fn params<R: AzReal>() -> LhParams<R> {
        let v = <FieldValues as HgConfig>::params::<R>();
        LhParams {
            eta: v.eta,
            delta_sync: v.delta_sync,
            tiny: v.tiny,
            predictive_f: v.predictive_f,
            step_budget_rate: v.step_budget_rate,
            n_min: v.n_min,
            clamp: v.clamp,
            secant_tries: v.secant_tries,
            bisect_tries: v.bisect_tries,
            mode: LogHMode::LogH,
        }
    }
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
            assert_eq!(
                gpu(i).is_ok(),
                i == Integrator::default(),
                "{i:?} on the GPU"
            );
        }
    }

    /// Every pair runs on the CPU, a measured-bad one with its cell's warning; the GPU refuses every pair but the
    /// default.
    #[test]
    fn every_pair_runs_on_the_cpu_and_the_default_alone_on_the_gpu() {
        check_policy(check_gpu);
        let az = Integrator {
            regularisation: Regularisation::AarsethZare,
            stepper: Stepper::Rk4,
        };
        assert_eq!(
            warning(az),
            Some(kernel::regularisation::pairs::AARSETH_ZARE_RK4_WARNING)
        );
        assert_eq!(
            check_gpu(az).map_err(|e| e.to_string()),
            Err("Aarseth–Zare × RK4 · no GPU variant".to_owned())
        );
    }

    validation::negative_control!(
        every_pair_runs_on_the_cpu_and_the_default_alone_on_the_gpu,
        "a GPU check that refuses nothing, every pair passed as if baked",
        expected = "on the GPU",
        check_policy(|_| Ok(()))
    );

    /// Every pair bound by `bind` samples as its regularisation does: `none` on the wrapper's grid, every regularisation
    /// on its own.
    fn check_sampling(bind: impl Fn(Integrator) -> Result<Bound, OccupantRefused>) {
        for i in every_pair() {
            let own = i.regularisation != Regularisation::None;
            assert_eq!(
                bind(i).unwrap().own_sampling,
                own,
                "{i:?} does not sample as its regularisation"
            );
        }
    }

    #[test]
    fn a_bound_pair_samples_as_its_regularisation_does() {
        check_sampling(bind);
    }

    validation::negative_control!(
        a_bound_pair_samples_as_its_regularisation_does,
        "a bind that ignores the selection and binds Heggie × RK4 for every pair",
        expected = "does not sample as its regularisation",
        check_sampling(|_| Ok(bound::<HeggieRk4>()))
    );
}
