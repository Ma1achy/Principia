//! The `cross-check-tolerances` gate: the two tolerances the cross-check views are read at, the invariant charts'
//! gradient's and the diffusion slope's, each measured on a healthy field, which it must pass, and on a deliberately
//! broken one, which it must flag.
//!
//! Each tolerance is the constants register's, in f32 `ε` of its view's own scale, so an input is judged on its worst
//! measure over its view's tolerance, against a threshold of 1. The runs take no device: the gradient's decode is the
//! kernel's natively at f32 (`crate::invariant_gradient::measure_native`), the march the survey's lanes on the CPU.
//! `invariant-gradient` and the cross-checks on a device hold the GPU's to the same tolerances.

use engine::quadtree::gpu::{OnCpu, SurveyField};
use ledger::constants::{INVARIANT_GRADIENT_TOL_EPS, WELFORD_SLOPE_TOL_EPS};
use serde::Deserialize;

use crate::cross_checks::{series, welford, Broken};
use crate::gate::report::{GateReport, RegionCount, Regions, Verdict};
use crate::gate::{Gate, GateConfig};
use crate::invariant_gradient::{self, measure_native};
use crate::three_arm::zero_view;

/// The gate's name, its directory under `fixtures/gates/`.
pub const NAME: &str = "cross-check-tolerances";

/// An input: a view and the field it is measured on.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "view", rename_all = "snake_case", deny_unknown_fields)]
pub enum Input {
    /// The invariant charts' gradient over `field`.
    InvariantGradient {
        /// `invariant-gradient`'s input.
        field: invariant_gradient::Input,
    },
    /// The diffusion slope over the capture's view.
    WelfordSlope {
        /// What the input is.
        description: String,
        /// The samples per side.
        grid: usize,
        /// The march's horizon.
        horizon: f64,
        /// The accumulator broken, if any.
        #[serde(default)]
        broken: Option<Broken>,
    },
}

/// An input's worst measure and its view's tolerance, both in f32 `ε` of the view's scale, and the values measured.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Measured {
    pub worst: f64,
    pub tolerance: f64,
    pub values: usize,
}

/// Measures `input`.
pub fn measure(input: &Input) -> Result<Measured, String> {
    match input {
        Input::InvariantGradient { field } => {
            if field.grid < 2 || field.frozen.is_empty() {
                return Err("refused: the grid measures no gradient".to_owned());
            }
            let m = measure_native(field)?;
            Ok(Measured {
                worst: m.max(),
                tolerance: INVARIANT_GRADIENT_TOL_EPS.number(),
                values: m.samples,
            })
        }
        Input::WelfordSlope {
            grid,
            horizon,
            broken,
            ..
        } => {
            let mut landings = series(&SurveyField::new(OnCpu), &zero_view(*horizon), *grid)
                .map_err(|e| format!("refused: {e}"))?;
            if let Some(b) = broken {
                b.apply(&mut landings);
            }
            let went = welford(&landings)?;
            if went.records == 0 {
                return Err("refused: no landing has a slope".to_owned());
            }
            Ok(Measured {
                worst: went.worst,
                tolerance: WELFORD_SLOPE_TOL_EPS.number(),
                values: went.records,
            })
        }
    }
}

/// The gate.
pub struct CrossCheckTolerancesGate;

impl Gate for CrossCheckTolerancesGate {
    fn name(&self) -> &'static str {
        NAME
    }

    fn run(
        &self,
        config: &GateConfig,
        name: &str,
        fixture: &serde_json::Value,
    ) -> Result<GateReport, String> {
        let input = Input::deserialize(fixture)
            .map_err(|e| format!("refused: {name} is not a cross-check-tolerances input: {e}"))?;
        let m = measure(&input)?;
        let share = m.worst / m.tolerance;
        let pass = share <= config.threshold.value;
        let (view, description) = match &input {
            Input::InvariantGradient { field } => ("invariant-chart gradient", &field.description),
            Input::WelfordSlope { description, .. } => ("diffusion slope", description),
        };
        Ok(GateReport {
            gate: NAME.to_owned(),
            input: name.to_owned(),
            description: description.clone(),
            verdict: if pass { Verdict::Pass } else { Verdict::Fail },
            threshold: config.threshold.clone(),
            scatter: vec![format!(
                "{view}: worst {:.2} eps against its tolerance of {} eps, a share of {share:.4}, over {} values",
                m.worst, m.tolerance, m.values
            )],
            regions: Some(Regions {
                count: RegionCount::Recorded(u32::try_from(m.values).unwrap_or(u32::MAX)),
                minimum: config.min_regions.clone(),
            }),
            negative_results: vec![if pass {
                "nothing measured is past its view's tolerance".to_owned()
            } else {
                "the worst measure is past its view's tolerance".to_owned()
            }],
        })
    }
}
