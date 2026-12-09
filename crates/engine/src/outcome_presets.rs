//! The named `L ≠ 0` outcome presets: a chart, a window, a horizon and a held `L_z`, each drawn as the outcome class
//! (which carries the escaper's body), and the time the march ended, per pixel (the production stain
//! [`STAIN`], `Outcome × t_end`).
//!
//! **The two presets.**
//! - [`Preset::LzEnergy`], the `(L_z, E)` chart over the equilateral triangle at equal masses: each pixel is an
//!   `(L_z, E)` pair at that one shape, `E` from the triangle's potential `U` up to 0 (`K_max = |U|`, `γ_K = 1`), so every
//!   pixel is a bound-energy start and `L_z = (2s − 1)·√(2K)`: every pixel but the column `s = ½` has `L_z ≠ 0`. The
//!   chart builds the momenta by the invariant construction, so the held `L_z` is the chart's own axis and no hold
//!   is applied ([`Preset::lz_star`] is `None`).
//! - [`Preset::RotatingSimplex`], the mass simplex at the Burrau shape (`ν₀ = ½`, the 3:4:5 triangle) with `L_z` held at
//!   `L* = ¼`: every mass triple of the simplex released from the rigid rotation `v = (L*/I)·J r` of that triangle
//!   (the chart decodes at rest and the hold turns a rest start into the rotation).
//!
//! **Units.** Every decode is in the canonical gauge, `Σm = 1`, `I = 1`, `G = 1`, so `L*` and `K_max` are in those units.
//!
//! **The escape criterion** ([`provenance`]) is printed from the live sim key, never from the preset's own text: the
//! rule, its tolerance, the window, the grid, the horizon, the integrator and the stop option, because those decide the
//! picture. `t_end` is the time of the first escape label only where the stop option is on, which both presets set: with
//! it off the march runs on after a label and an escaper's `t_end` is the horizon, a flat layer.
//!
//! **What a class means.** `bounded` is the absence of an escape or a collision label by the horizon, not a proof the
//! system is bound; `running` is a march whose step budget ran out, undecided.

use kernel::chart::invariant::Invariant;
use kernel::chart::{InvariantLE, MassSimplex};
use kernel::generated::constants::CHAZY_DELTA;

use kernel::payload::STATE_RUNNING;

use crate::contract::set_field::SimField;
use crate::contract::sim_config::{Chart, ChartId, Escape, EscapeRule, SimConfig, Window};
use crate::contract::sim_uniforms::SimUniforms;
use crate::field::Field;
use crate::first_slice::Quad;

/// The production stain the presets open with: the outcome class (the escaper's body included) over `t_end`.
pub const STAIN: &str = "outcome_t_end";

/// A named outcome preset.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Preset {
    /// The `(L_z, E)` chart at the equilateral triangle, equal masses.
    LzEnergy,
    /// The mass simplex at the Burrau shape, `L_z` held.
    RotatingSimplex,
}

/// The chart a preset decodes, at f32 as the field and the GPU's uniform hold it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PresetChart {
    /// `(L_z, E)`.
    LzEnergy(InvariantLE<f32>),
    /// The mass simplex.
    MassSimplex(MassSimplex<f32>),
}

impl Preset {
    /// Every preset, in the switcher's order.
    pub const ALL: [Preset; 2] = [Preset::LzEnergy, Preset::RotatingSimplex];

    /// The preset's id, as a saved record names it.
    pub fn id(self) -> &'static str {
        match self {
            Preset::LzEnergy => "outcome_lz_energy",
            Preset::RotatingSimplex => "outcome_rotating_simplex",
        }
    }

    /// The name the switcher shows.
    pub fn name(self) -> &'static str {
        match self {
            Preset::LzEnergy => "L_z × E, equilateral",
            Preset::RotatingSimplex => "Masses at L_z = ¼, Burrau shape",
        }
    }

    /// The chart, its frozen parameters and warp.
    pub fn chart(self) -> PresetChart {
        match self {
            // `K_max = |U|` of the equilateral triangle at equal masses in the canonical gauge: `U = −1/(3√3)`, which the
            // test `lz_energy_potential` decodes and compares, so a chart or gauge change fires there.
            Preset::LzEnergy => PresetChart::LzEnergy(InvariantLE(Invariant {
                z_cfg: [0.0, 0.0],
                z_mass: [0.0, 0.0],
                k_max: 0.192_450_09,
                gamma_k: 1.0,
            })),
            Preset::RotatingSimplex => PresetChart::MassSimplex(MassSimplex {
                nu0: 0.5,
                eps_m: 1e-4,
            }),
        }
    }

    /// The window on the chart's coordinates: the chart's whole square.
    pub fn window(self) -> Window {
        Window::SQUARE
    }

    /// The `L_z` the decode holds, in the canonical gauge; `None` where the chart's own axis is `L_z`. Exact at f32, so the
    /// CPU's f64 hold and the GPU's f32 uniform name one number.
    pub fn lz_star(self) -> Option<f64> {
        match self {
            Preset::LzEnergy => None,
            Preset::RotatingSimplex => Some(0.25),
        }
    }

    /// The horizon, in time units of the canonical gauge.
    pub fn horizon(self) -> f64 {
        50.0
    }

    /// Whether the first escape label stops the march: on, so that `t_end` is the escape's time.
    pub fn stop_on_escape(self) -> bool {
        true
    }

    /// The preset whose chart `sim` names, with any `L_z` held: the chart decides, so an edited `L*` still reads as the
    /// preset's chart.
    pub fn of(sim: &SimConfig) -> Option<Preset> {
        Preset::ALL
            .into_iter()
            .find(|p| p.sim().chart.id == sim.chart.id)
    }

    /// The edits that make `sim` this preset's: the chart group (its axes' mappings kept), the horizon, and the escape
    /// group with the stop option on, the rule kept. One command, one history entry.
    pub fn edits(self, sim: &SimConfig) -> Vec<SimField> {
        let own = self.sim();
        vec![
            SimField::Chart(Chart {
                mapping: sim.chart.mapping,
                ..own.chart
            }),
            SimField::Horizon(own.horizon),
            SimField::Escape(Escape {
                stop_on_escape: own.escape.stop_on_escape,
                ..sim.escape.clone()
            }),
        ]
    }

    /// The sim key the preset draws: its chart, window, held `L_z`, horizon and stop option, every other group as the
    /// first slice's default key has it (Heggie × RK4, Fewbody's rule).
    pub fn sim(self) -> SimConfig {
        let mut sim = match self.chart() {
            PresetChart::LzEnergy(chart) => Quad {
                chart,
                window: self.window(),
                size: [1, 1],
            }
            .sim_key(),
            PresetChart::MassSimplex(chart) => Quad {
                chart,
                window: self.window(),
                size: [1, 1],
            }
            .sim_key(),
        };
        sim.chart.lz_star = self.lz_star();
        sim.horizon.t = self.horizon();
        sim.escape.stop_on_escape = self.stop_on_escape();
        sim
    }
}

/// How a field of a preset ends, for the legend: the count of samples and how many are still `running` at the horizon.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tally {
    /// The samples.
    pub samples: usize,
    /// The samples whose step budget ran out before the horizon.
    pub running: usize,
}

impl Tally {
    /// The tally of `field`.
    pub fn of(field: &Field) -> Tally {
        Tally {
            samples: field.outcomes.len(),
            running: field
                .outcomes
                .iter()
                .filter(|o| o.state == STATE_RUNNING)
                .count(),
        }
    }
}

/// The provenance of the field `sim` draws, a line each: the chart and what it holds, the horizon, the integrator and
/// its occupant, and the escape criterion with its tolerances, all read from `sim` and the registers, so a change of the
/// rule, the horizon or the stop option changes the text. `tally`, where the field is known, adds the share still
/// running at the horizon.
pub fn provenance(preset: Preset, sim: &SimConfig, tally: Option<Tally>) -> Vec<String> {
    let uniforms = SimUniforms::default();
    let mut lines = vec![format!("{} ({})", preset.name(), preset.id())];
    lines.push(match sim.chart.id {
        ChartId::InvariantLe {
            z_cfg,
            z_mass,
            k_max,
            gamma_k,
        } => format!(
            "chart: (L_z, E) at z_α = {}, z_β = {}, masses z_μ = ({}, {}); K_max = {k_max}, γ_K = {gamma_k}; L_z = (2s − 1)·√(2K), E = U + K",
            z_cfg[0], z_cfg[1], z_mass[0], z_mass[1]
        ),
        ChartId::MassSimplex { nu0, eps_m } => {
            format!("chart: mass simplex at ν₀ = {nu0}, buffer ε_m = {eps_m}")
        }
        ChartId::Latent => "chart: latent".to_owned(),
        ChartId::ThirdBody { masses } => format!("chart: third-body plane (ξ, η) at masses {masses:?}"),
    });
    lines.push(match (sim.chart.id, sim.chart.lz_star) {
        (_, Some(l)) => format!(
            "held: L_z = {l} (canonical gauge, Σm = I = G = 1); a rest start becomes the rigid rotation (L*/I)·J r"
        ),
        (ChartId::InvariantLe { .. }, None) => "held: none; L_z is the chart's horizontal axis".to_owned(),
        (_, None) => "held: none; released from rest".to_owned(),
    });
    lines.push(format!(
        "window: centre ({}, {}), half-widths ({}, {})",
        sim.chart.window.centre[0],
        sim.chart.window.centre[1],
        sim.chart.window.half[0],
        sim.chart.window.half[1]
    ));
    lines.push(format!(
        "integrator: {} × {} at f32, horizon T = {}, collision at r < {}",
        sim.integrator.regularisation.label(),
        sim.integrator.stepper.label(),
        sim.horizon.t,
        uniforms.r_coll
    ));
    lines.push(escape_line(sim, &uniforms));
    lines.push(
        "classes: bounded = no escape and no collision label by T, not a proof of binding; running = the step budget \
         ran out before T"
            .to_owned(),
    );
    if let Some(t) = tally {
        lines.push(format!(
            "running at T: {} of {} samples ({:.2} %)",
            t.running,
            t.samples,
            100.0 * t.running as f64 / t.samples.max(1) as f64
        ));
    }
    lines
}

/// The escape criterion in one short line, read from the live key: the rule, its tolerance where it has one, the horizon
/// and what the stop option does to `t_end`.
pub fn escape_summary(sim: &SimConfig) -> String {
    let rule = match sim.escape.rule {
        EscapeRule::Fewbody => format!("Fewbody, δ = {CHAZY_DELTA}"),
        other => other.kernel_name().to_owned(),
    };
    let stop = if sim.escape.stop_on_escape {
        "t_end = first label"
    } else {
        "t_end = T for an escaper"
    };
    format!("{rule} · T = {} · {stop}", sim.horizon.t)
}

/// The escape criterion line: the rule by name, what it tests, its tolerance, the window it is read at and whether the
/// first label stops the march.
fn escape_line(sim: &SimConfig, uniforms: &SimUniforms) -> String {
    let rule = sim.escape.rule;
    let test = match rule {
        EscapeRule::Fewbody => format!(
            "Fewbody (Fregeau et al. 2004 §3.3.5): the bound pair of least Kepler a; its third body escapes when unbound from the pair, receding, and the pair's tidal ratio is below δ = {CHAZY_DELTA}; with no bound pair, a triple ejection where every pair recedes and E₀ > 0"
        ),
        _ => format!("{} ({})", rule.kernel_name(), rule.id()),
    };
    let stop = if sim.escape.stop_on_escape {
        "the first label stops the march and stays, so t_end is its time"
    } else {
        "the label is re-read at every mark and the march runs to T, so an escaper's t_end is T"
    };
    format!(
        "escape: {test}; read at the window marks every {} (grid Δ_sync = {}); {stop}",
        uniforms.escape_window, uniforms.delta_sync
    )
}
