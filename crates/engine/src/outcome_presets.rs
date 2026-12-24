//! The named `L ≠ 0` outcome presets: a chart, a window, a horizon and a held `L_z`, each drawn as the outcome class
//! (which carries the escaper's body), and the time the march ended, per pixel (the production stain
//! [`STAIN`], `Outcome × t_end`).
//!
//! **The presets.**
//! - [`Preset::LzEnergy`], the `(L_z, E)` chart over the equilateral triangle at equal masses: each pixel is an
//!   `(L_z, E)` pair at that one shape, `E` from the triangle's potential `U` up to 0 (`K_max = |U|`, `γ_K = 1`), so every
//!   pixel is a bound-energy start and `L_z = (2s − 1)·√(2K)`: every pixel but the column `s = ½` has `L_z ≠ 0`. The
//!   chart builds the momenta by the invariant construction, so the held `L_z` is the chart's own axis and no hold
//!   is applied ([`Preset::lz_star`] is `None`).
//! - [`Preset::RotatingSimplex`], the mass simplex at the Burrau shape (`ν₀ = ½`, the 3:4:5 triangle) with `L_z` held at
//!   `L* = ¼`: every mass triple of the simplex released from the rigid rotation `v = (L*/I)·J r` of that triangle
//!   (the chart decodes at rest and the hold turns a rest start into the rotation).
//! - [`Preset::FreeFall`], the free-fall plane `(ξ, η)`: body 2's position over the window ±1.5, every start released from
//!   rest at `I = 1`. The masses are the sim key's own (any positive ratio, normalised by [`ChartId::third_body`], so
//!   3:4:5 and 6:8:10 are one key); the preset opens at equal masses and [`masses_edit`] sets others. Nothing is held.
//!
//! - [`Preset::SuvakovPlane`], the Šuvakov plane `(p₁, p₂)`: the outer bodies' velocity over the quadrant `[0, r]²`, `r` the
//!   bound radius at the key's middle mass, every start at the collinear configuration with total momentum zero. The
//!   preset opens at equal masses and [`suvakov_edit`] sets another middle mass and its window together.
//!
//! - [`Preset::SideRatio`], the side ratios `(r₂₃/r₁₃, r₂₃/r₁₂)` over `[0, 2]²`, the equilateral triangle at its
//!   centre, every start released from rest at `I = 1`. The masses are the key's own, as the free-fall plane's; a pair
//!   of ratios that closes no triangle is no system.
//!
//! - [`Preset::BurrauThetaK`], [`Preset::BurrauThetaLz`] and [`Preset::BurrauThetaDeltaM`], the acute-angle Burrau
//!   charts (chart_reference §4.5) over the register's full acute range, `θ` from the thinnest triangle of one leg
//!   ordering to its leg-swapped twin: both labellings of each shape are drawn, `θ` and `π/2 − θ` the same triangle with
//!   bodies 1 and 2 exchanged. The symmetry filter's leg swap ([`crate::chart_authoring::symmetry::view_mask`]) shows
//!   each pair once, on the display only.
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
/// The side ratios at the free-fall plane's point `(ξ, η)`: the side-ratio plane's coordinates of the same triangle.
pub use kernel::chart::side_ratio::ratios_at;
use kernel::chart::suvakov_plane::bound_radius;
use kernel::chart::{
    BurrauThetaDeltaM, BurrauThetaK, BurrauThetaLz, InvariantLE, MassSimplex, ShapeSphere,
    SideRatio, SuvakovPlane, ThirdBody,
};
use kernel::generated::constants::CHAZY_DELTA;
use ledger::constants::{
    BURRAU_THETA_LZ_FRACTION, BURRAU_THETA_LZ_K, BURRAU_THETA_MAX, BURRAU_THETA_MIN, GAMMA_K, K_MAX,
};

use kernel::payload::STATE_RUNNING;

use crate::contract::set_field::SimField;
use crate::contract::sim_config::{Chart, ChartId, Escape, EscapeRule, SimConfig, Window};
use crate::contract::sim_uniforms::SimUniforms;
use crate::field::chart::{shape_sphere, side_ratio, suvakov_plane, third_body};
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
    /// The free-fall plane `(ξ, η)`, released from rest, at the key's masses.
    FreeFall,
    /// The side ratios at rest, the equilateral triangle at the centre, at the key's masses.
    SideRatio,
    /// The Šuvakov plane `(p₁, p₂)`, at the key's middle mass.
    SuvakovPlane,
    /// The acute-angle Burrau chart `θ × K`, both leg orderings.
    BurrauThetaK,
    /// The acute-angle Burrau chart `θ × L_z`, both leg orderings.
    BurrauThetaLz,
    /// The δm strip `θ × δm`, both leg orderings, toward equal masses.
    BurrauThetaDeltaM,
    /// The shape sphere, the slice centre's masses and momenta at their controls' zero.
    ShapeSphere,
}

/// The chart a preset decodes, at f32 as the field and the GPU's uniform hold it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PresetChart {
    /// `(L_z, E)`.
    LzEnergy(InvariantLE<f32>),
    /// The mass simplex.
    MassSimplex(MassSimplex<f32>),
    /// The free-fall plane at the preset's opening (equal) masses; the live masses are the sim key's.
    ThirdBody(ThirdBody<f32>),
    /// The side-ratio plane at the preset's opening (equal) masses; the live masses are the sim key's.
    SideRatio(SideRatio<f32>),
    /// The Šuvakov plane at the preset's opening (equal) middle mass; the live mass is the sim key's.
    SuvakovPlane(SuvakovPlane<f32>),
    /// `Φ_θ,K`.
    BurrauThetaK(BurrauThetaK<f32>),
    /// `Φ_θ,L_z`.
    BurrauThetaLz(BurrauThetaLz<f32>),
    /// The δm strip.
    BurrauThetaDeltaM(BurrauThetaDeltaM<f32>),
    /// The shape sphere.
    ShapeSphere(ShapeSphere<f32>),
}

impl Preset {
    /// Every preset, in the switcher's order.
    pub const ALL: [Preset; 9] = [
        Preset::LzEnergy,
        Preset::RotatingSimplex,
        Preset::FreeFall,
        Preset::SideRatio,
        Preset::SuvakovPlane,
        Preset::BurrauThetaK,
        Preset::BurrauThetaLz,
        Preset::BurrauThetaDeltaM,
        Preset::ShapeSphere,
    ];

    /// The preset's id, as a saved record names it.
    pub fn id(self) -> &'static str {
        match self {
            Preset::LzEnergy => "outcome_lz_energy",
            Preset::RotatingSimplex => "outcome_rotating_simplex",
            Preset::FreeFall => "outcome_free_fall_plane",
            Preset::SideRatio => "outcome_side_ratio",
            Preset::SuvakovPlane => "outcome_suvakov_plane",
            Preset::BurrauThetaK => "outcome_burrau_theta_k",
            Preset::BurrauThetaLz => "outcome_burrau_theta_lz",
            Preset::BurrauThetaDeltaM => "outcome_burrau_theta_delta_m",
            Preset::ShapeSphere => "outcome_shape_sphere",
        }
    }

    /// The name the switcher shows.
    pub fn name(self) -> &'static str {
        match self {
            Preset::LzEnergy => "L_z × E, equilateral",
            Preset::RotatingSimplex => "Masses at L_z = ¼, Burrau shape",
            Preset::FreeFall => "Free-fall plane (third body at rest)",
            Preset::SideRatio => "Side ratios at rest, equilateral centre",
            Preset::SuvakovPlane => "Šuvakov plane (outer-body velocity)",
            Preset::BurrauThetaK => "Burrau θ × K, both leg orderings",
            Preset::BurrauThetaLz => "Burrau θ × L_z, both leg orderings",
            Preset::BurrauThetaDeltaM => "Burrau θ × δm, both leg orderings",
            Preset::ShapeSphere => "Shape sphere",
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
            Preset::FreeFall => PresetChart::ThirdBody(third_body([1.0; 3])),
            Preset::SideRatio => PresetChart::SideRatio(side_ratio([1.0 / 3.0; 3])),
            Preset::SuvakovPlane => PresetChart::SuvakovPlane(suvakov_plane(1.0)),
            Preset::BurrauThetaK => PresetChart::BurrauThetaK(BurrauThetaK {
                theta_range: theta_range(),
                k_max: K_MAX.number() as f32,
                gamma_k: GAMMA_K.number() as f32,
            }),
            Preset::BurrauThetaLz => PresetChart::BurrauThetaLz(BurrauThetaLz {
                theta_range: theta_range(),
                k: BURRAU_THETA_LZ_K.number() as f32,
                lz_fraction: BURRAU_THETA_LZ_FRACTION.number() as f32,
            }),
            Preset::BurrauThetaDeltaM => PresetChart::BurrauThetaDeltaM(BurrauThetaDeltaM {
                theta_range: theta_range(),
                m_target: BurrauThetaDeltaM::<f32>::equal_masses(),
            }),
            Preset::ShapeSphere => {
                PresetChart::ShapeSphere(shape_sphere([0.0; 2], [0.0; 4], 0.0, 1.0))
            }
        }
    }

    /// The window on the chart's coordinates: the chart's whole square, and on the free-fall plane the `(ξ, η)`
    /// rectangle `±1.5` about the origin (the chart's own window is the identity, so this is the one). The other planes
    /// have theirs.
    pub fn window(self) -> Window {
        match self {
            Preset::FreeFall => Window {
                centre: [0.0; 2],
                half: [1.5; 2],
            },
            // The equilateral triangle is the ratios (1, 1); the square's far corner is the collinear start of three equal
            // steps.
            Preset::SideRatio => Window {
                centre: [1.0; 2],
                half: [1.0; 2],
            },
            Preset::SuvakovPlane => suvakov_window(1.0),
            _ => Window::SQUARE,
        }
    }

    /// The `L_z` the decode holds, in the canonical gauge; `None` where the chart's own axis is `L_z`. Exact at f32, so the
    /// CPU's f64 hold and the GPU's f32 uniform name one number.
    pub fn lz_star(self) -> Option<f64> {
        match self {
            Preset::LzEnergy
            | Preset::FreeFall
            | Preset::SideRatio
            | Preset::SuvakovPlane
            | Preset::BurrauThetaK
            | Preset::BurrauThetaLz
            | Preset::BurrauThetaDeltaM
            | Preset::ShapeSphere => None,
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

    /// Whether the symmetry filter opens on with this preset: on a paper-frame preset only, whose paper draws one member
    /// of each symmetry pair (design § 10.4), off on every other chart. Every arm is spelt out, so a new preset states
    /// its own.
    pub fn symmetry_filter(self) -> bool {
        // The plan is unclear here; chose off for every preset here because none is a paper frame: the free-fall
        // plane's ±1.5 box is not region D's lens, and the Burrau presets are named for showing both leg orderings.
        match self {
            Preset::LzEnergy
            | Preset::RotatingSimplex
            | Preset::FreeFall
            | Preset::SideRatio
            | Preset::SuvakovPlane
            | Preset::BurrauThetaK
            | Preset::BurrauThetaLz
            | Preset::BurrauThetaDeltaM
            | Preset::ShapeSphere => false,
        }
    }

    /// The preset whose chart `sim` names, with any `L_z` held: the chart decides, so an edited `L*` still reads as the
    /// preset's chart. The free-fall and side-ratio planes are read by their kind alone, whatever their
    /// masses.
    pub fn of(sim: &SimConfig) -> Option<Preset> {
        Preset::ALL.into_iter().find(|p| {
            let own = p.sim().chart.id;
            match (own, sim.chart.id) {
                (ChartId::ThirdBody { .. }, ChartId::ThirdBody { .. }) => true,
                (ChartId::SideRatio { .. }, ChartId::SideRatio { .. }) => true,
                (ChartId::SuvakovPlane { .. }, ChartId::SuvakovPlane { .. }) => true,
                _ => sim
                    .chart
                    .id
                    .with_tilt(None)
                    .map_or(own == sim.chart.id, |id| own == id),
            }
        })
    }

    /// The edits that make `sim` this preset's: the chart group (its axes' mappings kept), the horizon, and the escape
    /// group with the stop option on, the rule kept. One command, one history entry. Where `sim` is already on the
    /// free-fall or side-ratio plane its masses are kept.
    pub fn edits(self, sim: &SimConfig) -> Vec<SimField> {
        let mut own = self.sim();
        match (own.chart.id, sim.chart.id) {
            (ChartId::ThirdBody { .. }, ChartId::ThirdBody { .. })
            | (ChartId::SideRatio { .. }, ChartId::SideRatio { .. }) => own.chart.id = sim.chart.id,
            (ChartId::SuvakovPlane { .. }, ChartId::SuvakovPlane { m3 }) => {
                own.chart.id = sim.chart.id;
                own.chart.window = suvakov_window(m3);
            }
            _ => {}
        }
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
            PresetChart::SuvakovPlane(chart) => Quad {
                chart,
                window: self.window(),
                size: [1, 1],
            }
            .sim_key(),
            PresetChart::BurrauThetaK(chart) => Quad {
                chart,
                window: self.window(),
                size: [1, 1],
            }
            .sim_key(),
            PresetChart::BurrauThetaLz(chart) => Quad {
                chart,
                window: self.window(),
                size: [1, 1],
            }
            .sim_key(),
            PresetChart::BurrauThetaDeltaM(chart) => Quad {
                chart,
                window: self.window(),
                size: [1, 1],
            }
            .sim_key(),
            // The key's masses are the f64 ratio normalised once; the f32 chart's `id()` would normalise the widened
            // f32 masses again, which is not bit-equal for most ratios.
            PresetChart::ThirdBody(chart) => {
                let mut sim = Quad {
                    chart,
                    window: self.window(),
                    size: [1, 1],
                }
                .sim_key();
                sim.chart.id =
                    ChartId::third_body([1.0; 3]).expect("the equal masses are positive");
                sim
            }
            PresetChart::SideRatio(chart) => {
                let mut sim = Quad {
                    chart,
                    window: self.window(),
                    size: [1, 1],
                }
                .sim_key();
                sim.chart.id =
                    ChartId::side_ratio([1.0; 3]).expect("the equal masses are positive");
                sim
            }
            // The f32 sphere's own `id()` is the latent chart's: it may hold an exponential map the key cannot name.
            PresetChart::ShapeSphere(chart) => {
                let mut sim = Quad {
                    chart,
                    window: self.window(),
                    size: [1, 1],
                }
                .sim_key();
                sim.chart.id = ChartId::ShapeSphere {
                    z_mass: chart.z_mass.map(f64::from),
                    z_mom: chart.z_mom.map(f64::from),
                    tilt: None,
                };
                sim
            }
        };
        sim.chart.lz_star = self.lz_star();
        sim.horizon.t = self.horizon();
        sim.escape.stop_on_escape = self.stop_on_escape();
        sim
    }
}

/// The register's full acute range `[θ_min, θ_max]`, both f32-exact.
fn theta_range() -> [f32; 2] {
    [
        BURRAU_THETA_MIN.number() as f32,
        BURRAU_THETA_MAX.number() as f32,
    ]
}

/// The edit that sets the masses in the ratio `ratio` on the side-ratio plane, where `sim` is on it, or puts `sim` on the
/// free-fall plane at them, its window and every other field kept; `None` for a mass that is not positive and finite,
/// or one that does not survive narrowing to f32 (the field holds the chart at f32). Two spellings of one ratio (3:4:5,
/// 6:8:10) are one key.
pub fn masses_edit(sim: &SimConfig, ratio: [f64; 3]) -> Option<SimField> {
    let id = match sim.chart.id {
        ChartId::SideRatio { .. } => ChartId::side_ratio(ratio)?,
        _ => ChartId::third_body(ratio)?,
    };
    let (ChartId::ThirdBody { masses } | ChartId::SideRatio { masses }) = id else {
        return None;
    };
    masses.iter().all(|m| (*m as f32).is_normal()).then(|| {
        SimField::Chart(Chart {
            id,
            ..sim.chart.clone()
        })
    })
}

/// The window on the Šuvakov plane at middle mass `m3`: the quadrant `(p₁, p₂) ∈ [0, r]²`, `r` the bound radius, the
/// square that holds the bound disc's quarter.
pub fn suvakov_window(m3: f64) -> Window {
    let h = bound_radius(m3) / 2.0;
    Window {
        centre: [h; 2],
        half: [h; 2],
    }
}

/// The edit that puts `sim` on the Šuvakov plane at middle mass `m3`, its window the quadrant that holds the bound
/// disc at that mass and every other field kept; `None` for a mass that is not positive and finite, or one that does not
/// survive narrowing to f32 (the field holds the chart at f32).
pub fn suvakov_edit(sim: &SimConfig, m3: f64) -> Option<SimField> {
    let id = ChartId::suvakov_plane(m3)?;
    (m3 as f32).is_normal().then(|| {
        SimField::Chart(Chart {
            id,
            window: suvakov_window(m3),
            ..sim.chart.clone()
        })
    })
}

/// The middle mass of a Šuvakov-plane key.
pub fn suvakov_m3_of(sim: &SimConfig) -> Option<f64> {
    match sim.chart.id {
        ChartId::SuvakovPlane { m3 } => Some(m3),
        _ => None,
    }
}

/// The masses of a free-fall or side-ratio key as a ratio: the key's own normalised triple.
pub fn masses_of(sim: &SimConfig) -> Option<[f64; 3]> {
    match sim.chart.id {
        ChartId::ThirdBody { masses } | ChartId::SideRatio { masses } => Some(masses),
        _ => None,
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

/// What `sim` changes on its chart that the chart's own line does not say, a line each: a tilt, an axis off its
/// warped mapping, the links off their default. None on a key with none.
fn changes(sim: &SimConfig) -> Vec<String> {
    use crate::contract::links::{choice_text, off_default};
    use crate::contract::sim_config::Mapping;
    let mut lines = Vec::new();
    if let Some(t) = sim.chart.id.tilt().filter(|t| !t.untilted()) {
        let name = |k: u32| match crate::field::chart::physical_name(k) {
            Some(n) => n.to_owned(),
            None => crate::chart_authoring::registry::LATENT_ROWS
                .get(k as usize)
                .map_or(format!("coordinate {k}"), |n| (*n).to_owned()),
        };
        lines.push(format!(
            "tilt: τ₁ = {}° into {}, τ₂ = {}° into {}, {}, pivot at window point ({}, {})",
            t.tau1,
            name(t.x),
            t.tau2,
            name(t.y),
            t.map.name(),
            t.pivot[0],
            t.pivot[1]
        ));
    }
    if sim.chart.mapping != [Mapping::Warped; 2] {
        let word = |m: Mapping| match m {
            Mapping::Warped => "warped",
            Mapping::Linear => "linear",
        };
        lines.push(format!(
            "axes: horizontal {}, vertical {}",
            word(sim.chart.mapping[0]),
            word(sim.chart.mapping[1])
        ));
    }
    let off = off_default(&sim.links);
    if !off.is_empty() {
        let blocks: Vec<String> = off
            .iter()
            .map(|b| format!("{} {}", b.title(), choice_text(b.of(&sim.links))))
            .collect();
        lines.push(format!("links off the default: {}", blocks.join("; ")));
    }
    lines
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
            ..
        } => format!(
            "chart: (L_z, E) at z_α = {}, z_β = {}, masses z_μ = ({}, {}); K_max = {k_max}, γ_K = {gamma_k}; L_z = (2s − 1)·√(2K), E = U + K",
            z_cfg[0], z_cfg[1], z_mass[0], z_mass[1]
        ),
        ChartId::MassSimplex { nu0, eps_m, .. } => {
            format!("chart: mass simplex at ν₀ = {nu0}, buffer ε_m = {eps_m}")
        }
        ChartId::Latent => "chart: latent".to_owned(),
        ChartId::SuvakovPlane { m3 } => format!(
            "chart: Šuvakov plane (p₁, p₂): bodies at (−1, 0), (0, 0) and (1, 0), the outer bodies of mass 1 with velocity (p₁, p₂) and the middle body of mass {m3} with −2(p₁, p₂)/{m3}; the total momentum and L_z are zero, and each start is rescaled to I = 1"
        ),
        ChartId::BurrauThetaK {
            theta_range,
            k_max,
            gamma_k,
            ..
        } => format!(
            "chart: Burrau θ × K: the right triangle of acute angle θ ∈ [{}, {}] rad, both leg orderings, masses the opposite sides, released at L_z = 0 with K = {k_max}·v^{gamma_k}",
            theta_range[0], theta_range[1]
        ),
        ChartId::BurrauThetaLz {
            theta_range,
            k,
            lz_fraction,
            ..
        } => format!(
            "chart: Burrau θ × L_z: the right triangle of acute angle θ ∈ [{}, {}] rad, both leg orderings, masses the opposite sides, at K = {k} with L_z = (2v − 1)·{lz_fraction}·√(2K)",
            theta_range[0], theta_range[1]
        ),
        ChartId::BurrauThetaDeltaM {
            theta_range,
            m_target,
            ..
        } => format!(
            "chart: Burrau θ × δm: the right triangle of acute angle θ ∈ [{}, {}] rad, both leg orderings, at rest, masses (1 − v)·m_Burrau + v·({}, {}, {})",
            theta_range[0], theta_range[1], m_target[0], m_target[1], m_target[2]
        ),
        ChartId::ShapeSphere { z_mass, z_mom, .. } => format!(
            "chart: shape sphere under the spherical map, I = 1, fibre phase 0; masses z_μ = ({}, {}), momenta z_q = ({}, {}, {}, {})",
            z_mass[0], z_mass[1], z_mom[0], z_mom[1], z_mom[2], z_mom[3]
        ),
        ChartId::SideRatio { masses } => format!(
            "chart: side ratios (r₂₃/r₁₃, r₂₃/r₁₂), the bodies counted from 1: the triangle with these sides, body 3 above the line from body 1 to body 2, released from rest and rescaled to I = 1; masses m₁:m₂:m₃ = {}:{}:{} (normalised); a pair that closes no triangle is no system",
            masses[0], masses[1], masses[2]
        ),
        ChartId::ThirdBody { masses } => format!(
            "chart: free-fall plane (ξ, η): body 2 at (ξ, η) with bodies 0 and 1 at (−½, 0) and (+½, 0), released from rest and rescaled to I = 1; masses m₀:m₁:m₂ = {}:{}:{} (normalised); a start with body 2 on body 0 or body 1 is a collision at t = 0",
            masses[0], masses[1], masses[2]
        ),
    });
    lines.extend(changes(sim));
    lines.push(match (sim.chart.id, sim.chart.lz_star) {
        (ChartId::SuvakovPlane { .. }, None) => {
            "held: none; the outer bodies' velocity is the start, the total momentum zero".to_owned()
        }
        (_, Some(l)) => format!(
            "held: L_z = {l} (canonical gauge, Σm = I = G = 1); a rest start becomes the rigid rotation (L*/I)·J r"
        ),
        (ChartId::InvariantLe { .. }, None) => "held: none; L_z is the chart's horizontal axis".to_owned(),
        (ChartId::BurrauThetaK { .. }, None) => {
            "held: none; the momenta are the expansion at L_z = 0 and the row's K".to_owned()
        }
        (ChartId::BurrauThetaLz { .. }, None) => "held: none; L_z is the chart's vertical axis".to_owned(),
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
        sim.collision.r_coll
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

#[cfg(test)]
mod free_fall_energy {
    use super::*;
    use crate::field::{Cpu, FieldBackend};

    // Pass criteria, written before the run. The records of the free-fall plane hold the energy of the start in the
    // canonical gauge: at rest, `E = K₀ + V₀ = −Σ mᵢmⱼ/rᵢⱼ` of the plane's configuration (bodies 0 and 1 at (∓½, 0),
    // body 2 at the sample's (ξ, η)) times `√I`, the rescale to `I = 1`, `I = Σ mᵢmⱼrᵢⱼ²` over the masses summing to 1.
    // Every sample of an 8 × 8 field at the masses 3:4:5, and at 4:3:5, reads it within 2e-6 relative (f32 records), and its kinetic
    // energy is exactly zero. Controls: the formula in the plane's own units (no `√I`), and the same with bodies 0 and
    // 1 exchanged (the plane at 4:3:5), are not the records' energy.
    fn check(ratio: [f64; 3], plane_units: bool, swapped: bool) {
        let mut sim = Preset::FreeFall.sim();
        let edit = masses_edit(&sim, ratio).expect("positive masses");
        let SimField::Chart(chart) = edit else {
            panic!("masses_edit is a chart edit");
        };
        sim.chart = chart;
        let mut m = masses_of(&sim).expect("a free-fall key");
        if swapped {
            m.swap(0, 1);
        }
        let n = 8;
        let stored = Cpu.stored(&sim, [n, n]).expect("the records");
        let w = sim.chart.window;
        for j in 0..n {
            for i in 0..n {
                let [xi, eta] = w.at((i as f64 + 0.5) / n as f64, (j as f64 + 0.5) / n as f64);
                let p = [[-0.5, 0.0], [0.5, 0.0], [xi, eta]];
                let r = |a: usize, b: usize| {
                    libm::sqrt((p[a][0] - p[b][0]).powi(2) + (p[a][1] - p[b][1]).powi(2))
                };
                let pairs = [(0, 1), (0, 2), (1, 2)];
                let u: f64 = pairs.iter().map(|&(a, b)| -m[a] * m[b] / r(a, b)).sum();
                let inertia: f64 = pairs
                    .iter()
                    .map(|&(a, b)| m[a] * m[b] * r(a, b).powi(2))
                    .sum();
                let want = if plane_units {
                    u
                } else {
                    u * libm::sqrt(inertia)
                };
                let ic = &stored.record(i, j).ic;
                assert_eq!(ic.K_0, 0.0, "the start at ({xi}, {eta}) is not at rest");
                let got = f64::from(ic.K_0) + f64::from(ic.V_0);
                assert!(
                    (got - want).abs() <= 2e-6 * want.abs(),
                    "sample ({i}, {j}) at ({xi}, {eta}): record {got}, formula {want}"
                );
            }
        }
    }

    #[test]
    fn the_free_fall_records_hold_the_canonical_energy() {
        check([3.0, 4.0, 5.0], false, false);
    }

    validation::negative_control!(
        the_free_fall_records_hold_the_canonical_energy,
        "the formula in the plane's own units, without the rescale to I = 1",
        expected = "record",
        check([3.0, 4.0, 5.0], true, false)
    );
    #[test]
    fn the_free_fall_records_hold_the_canonical_energy_in_the_masses_order() {
        check([4.0, 3.0, 5.0], false, false);
    }

    validation::negative_control!(
        the_free_fall_records_hold_the_canonical_energy_in_the_masses_order,
        "bodies 0 and 1 exchanged: the plane at 4:3:5",
        expected = "record",
        check([3.0, 4.0, 5.0], false, true)
    );
}

#[cfg(test)]
mod changes {
    use super::*;
    use crate::contract::sim_config::{ChartTilt, Mapping, TiltMap};

    /// Burrau θ × L_z, and, where `changed`, tilted 15° into its held `K`, its horizontal axis linear and its mass link
    /// stick-breaking.
    fn key(changed: bool) -> SimConfig {
        let mut sim = Preset::BurrauThetaLz.sim();
        if changed {
            let tilt = ChartTilt {
                tau1: 15.0,
                tau2: 0.0,
                map: TiltMap::Lean,
                x: kernel::chart::construction::HELD_K,
                y: kernel::chart::construction::HELD_K,
                pivot: [0.5, 0.5],
            };
            sim.chart.id = sim.chart.id.with_tilt(Some(tilt)).expect("a curved chart");
            sim.chart.mapping = [Mapping::Linear, Mapping::Warped];
            sim.links.mass.id = "stick_breaking".into();
            sim.links.mass.params = Default::default();
        }
        sim
    }

    /// The provenance of `sim` names its tilt, its linear axis and its links.
    fn check_named(sim: &SimConfig) {
        let text = provenance(Preset::BurrauThetaLz, sim, None).join("\n");
        for want in [
            "tilt: τ₁ = 15° into K",
            "Lean each axis",
            "axes: horizontal linear, vertical warped",
            "links off the default: ",
            "stick-breaking",
        ] {
            assert!(
                text.contains(want),
                "the provenance does not say `{want}`:\n{text}"
            );
        }
    }

    // Pass criterion, written before the run: the provenance of a θ × L_z key tilted into its held K, with a linear
    // axis and stick-breaking masses, names the tilt (angle, target, map), the axis mapping and the links; the same
    // preset's own key adds none of those lines. Control: the preset's own key checked for them.
    #[test]
    fn provenance_names_the_tilt_mapping_and_links() {
        check_named(&key(true));
        let plain = provenance(Preset::BurrauThetaLz, &key(false), None).join("\n");
        for absent in ["tilt:", "axes:", "links off the default"] {
            assert!(
                !plain.contains(absent),
                "the plain key's provenance says `{absent}`"
            );
        }
    }

    validation::negative_control!(
        provenance_names_the_tilt_mapping_and_links,
        "the preset's own key checked for the changes' lines",
        expected = "the provenance does not say",
        check_named(&key(false))
    );
}
