//! The isosceles preset (design `principia_chart_composition.md` § 3.2, "isosceles families with matched velocities"):
//! the chart of `kernel::chart::isosceles` over Zare & Chesley 1998's section, the half-disc `Q₁² + P₁² ≤ 1`, `Q₁ > 0` (the paper's open return-map domain and
//! the homothetic boundary circle, which this preset includes as starts),
//! at equal masses.
//!
//! **The window** `Q₁ ∈ [0, 1]`, `P₁ ∈ [−1, 1]` holds the half-disc; a pixel outside it is rejected by the chart, not
//! masked here.
//!
//! **The run** ([`IsoscelesPreset::run`]). Every start's pair meets head-on, again and again, so under any positive
//! `r_coll` the march ends at the first meeting and the picture is one collision colour. At `r_coll = 0` the regularised
//! march passes those meetings at f64, Aarseth–Zare most often; Heggie fails on more of the section, and at f32 both fail
//! on most of it. So the preset is marched on the CPU at f64, under Aarseth–Zare and RK4 at `r_coll = 0`. Starts near the
//! circle and near `(1, 0)` run into the triple collision, which no regularisation passes: they end `sim_failed` or
//! `running`, and that is the physics, not a fault.
//!
//! The plan is unclear here; chose equal masses, because the paper's units fix only `2(m₁ + 4m₃) = 1` and the held
//! notes name no ratio; the chart is defined at any `m₃`.

use kernel::chart::Isosceles;

use crate::contract::sim_config::{Integrator, Regularisation, Stepper};

/// The preset's masses.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct IsoscelesPreset {
    /// The masses, `Σ = 1`, `m₀ = m₁`.
    pub m: [f64; 3],
}

/// How the preset is marched: the occupant, `r_coll` and the precision.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Run {
    /// The occupant.
    pub integrator: Integrator,
    /// The collision radius.
    pub r_coll: f64,
    /// Whether the march must be f64 on the CPU.
    pub f64_only: bool,
}

impl IsoscelesPreset {
    /// Equal masses.
    pub fn equal() -> Self {
        let t = 1.0 / 3.0;
        IsoscelesPreset { m: [t, t, t] }
    }

    /// The chart over the window of the module's note: `Q₁` along the horizontal axis, `P₁` up the vertical.
    pub fn chart(&self) -> Isosceles<f64> {
        Isosceles {
            m: self.m,
            centre: [0.5, 0.0],
            half: [0.5, 1.0],
        }
    }

    /// The run of the module's note.
    pub fn run(&self) -> Run {
        Run {
            integrator: Integrator {
                regularisation: Regularisation::AarsethZare,
                stepper: Stepper::Rk4,
            },
            r_coll: 0.0,
            f64_only: true,
        }
    }

    /// The preset's statement: the paper's conversion and the run.
    pub fn statement(&self) -> String {
        "Zare & Chesley 1998 (Chaos 8, 475), eq. 11: the planar isosceles problem started as the third body crosses the \
         mirrored pair's line, (Q₁, P₁) on their half-disc at the energy their units give; the energy is a unit \
         conversion, each pixel rescaled by C. Marched at f64 under Aarseth–Zare at r_coll = 0, since every start's pair \
         meets head-on."
            .to_owned()
    }
}
