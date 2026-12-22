//! The `det-jd-links` gate: the area factor `|det J_D| = √det(JᵀJ)` of a quad's exact slopes against the link registry's
//! log-det Jacobians, for every link a block can select.
//!
//! `J_D` maps two directions of the chart to 15 components, and what lies past the links (the masses' unweighting, the
//! Jacobi frames) has an area factor of its own. Each arm takes two controls whose geometry past the links is known in
//! closed form:
//!
//! - **mass**: the two mass controls, the mass rows alone. The links' `log √det(JᵀJ)` is the whole factor.
//! - **shape**: `α` and `β` at fixed masses, the positions weighted by `√mᵢ`. In that metric the canonical
//!   configuration `(cos α, 0, sin α cos β, sin α sin β)` has `dα² + sin²α dβ²`, so the factor is `sin α·e^(α + β)`, the
//!   sum of the two log-dets in the exponent.
//! - **momenta**: a control of each Jacobi momentum, the momenta weighted by `1/√mᵢ`. `Σ|pᵢ|²/mᵢ = |p_ρ|²/μ_ρ +
//!   |p_λ|²/μ_λ`, so the factor is `e^(sum)/√(μ_ρ·μ_λ)`.
//! - **across**: `α` with a control of `p_ρ`: orthogonal blocks, `e^(sum)/√μ_ρ`.
//!
//! The slopes are the decoder's own (`engine::deep::linearise` on a sim key whose plane crosses the two controls), so a
//! dropped chart step or a wrong link shows here as it would in a patch.

use serde::Deserialize;

use engine::contract::links::{entries, switched, Block};
use engine::contract::sim_config::{ChartId, Links, SimConfig};
use engine::deep::linearise::area;
use engine::deep::{linearise, Linearised};
use engine::field::links::{select, WithLinks};
use engine::outcome_presets::Preset;
use kernel::generated::links::{Link, LinkParams, Selection};
use kernel::slope::Components;

use crate::decode_f32_eps::SplitMix;
use crate::gate::report::{GateReport, RegionCount, Regions, Verdict};
use crate::gate::{Gate, GateConfig};

/// The gate's name, its directory under `fixtures/gates/`.
pub const NAME: &str = "det-jd-links";

/// Which log-dets the sum takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Sum {
    /// Every link's.
    Registry,
    /// Every link's, read at the default parameters whatever the key's, which must fail.
    DefaultParameters,
}

/// A `det-jd-links` input, `fixtures/gates/det-jd-links/<input>.json`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Input {
    /// What the input is.
    pub description: String,
    /// The seed of the points.
    pub seed: u64,
    /// The points a selection of links is checked at.
    pub points: u32,
    /// Each control is drawn on `[−reach, reach]`.
    pub reach: f32,
    /// What multiplies the tunable parameters' defaults.
    pub parameters: f64,
    /// The sum the area is held to.
    pub sum: Sum,
}

/// Two controls, and what is known of them past the links.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arm {
    /// `z[6], z[7]`.
    Mass,
    /// `z[0], z[1]`.
    Shape,
    /// `z[2], z[4]`.
    Momenta,
    /// `z[0], z[2]`.
    Across,
}

/// Every arm.
pub const ARMS: [Arm; 4] = [Arm::Mass, Arm::Shape, Arm::Momenta, Arm::Across];

impl Arm {
    fn controls(self) -> [usize; 2] {
        match self {
            Arm::Mass => [6, 7],
            Arm::Shape => [0, 1],
            Arm::Momenta => [2, 4],
            Arm::Across => [0, 2],
        }
    }
}

/// The log-dets of a selection's links at a latent point.
struct LogDets {
    z: [f64; 8],
    params: LinkParams<f64>,
}

/// `[mass, α, β, q₀, q₁, q₂, q₃]` and the angle `α`.
type Read = ([f64; 7], f64);

impl WithLinks for LogDets {
    type Out = Read;

    fn with<S: Selection>(self) -> Read {
        fn one<L: Link<1, 1>>(z: f64, p: &LinkParams<f64>) -> f64 {
            L::log_det_at([z], p)
        }
        let (z, p) = (self.z, &self.params);
        (
            [
                <S::MassLink as Link<2, 3>>::log_det_at([z[6], z[7]], p),
                one::<S::AlphaLink>(z[0], p),
                one::<S::BetaLink>(z[1], p),
                one::<S::Q0Link>(z[2], p),
                one::<S::Q1Link>(z[3], p),
                one::<S::Q2Link>(z[4], p),
                one::<S::Q3Link>(z[5], p),
            ],
            <S::AlphaLink as Link<1, 1>>::forward_at([z[0]], p)[0],
        )
    }
}

/// Every selection of the blocks' links, its tunable parameters `scale` times their defaults.
pub fn selections(scale: f64) -> Vec<Links> {
    let mut out = vec![Links::defaults()];
    for block in Block::ALL {
        out = out
            .iter()
            .flat_map(|l| {
                entries(block).into_iter().map(|e| {
                    let mut l = l.clone();
                    let mut choice = switched(block.of(&l), e.id);
                    for v in choice.params.values_mut() {
                        *v *= scale;
                    }
                    *block.of_mut(&mut l) = choice;
                    l
                })
            })
            .collect();
    }
    out
}

/// The key of a small quad of the latent plane through `z` along the arm's two controls. Half a control a direction:
/// the plane is `z₀ + (2u − 1)·q₁ + (2v − 1)·q₂`, so each chart coordinate then moves its control one for one.
fn key(arm: Arm, z: [f32; 8], links: &Links) -> SimConfig {
    let mut sim = Preset::LzEnergy.sim();
    sim.chart.id = ChartId::Latent;
    sim.links = links.clone();
    let [a, b] = arm.controls();
    let along = |k: usize| core::array::from_fn(|i| if i == k { 0.5 } else { 0.0 });
    sim.plane.z0 = z.map(f64::from);
    sim.plane.q1 = along(a);
    sim.plane.q2 = along(b);
    sim.chart.window.centre = [0.5; 2];
    sim.chart.window.half = [engine::quadtree::pow2(-22); 2];
    sim
}

/// The arm's rows of `J_D`, weighted by the masses at the point.
fn weighted(arm: Arm, p: &Linearised) -> [Components; 2] {
    let m = p.centre.ic.m;
    p.slopes.map(|c| {
        core::array::from_fn(|k| match (arm, k) {
            (Arm::Mass, 0..3) => c[k],
            (Arm::Mass, _) | (_, 0..3) => 0.0,
            (_, 3..9) => c[k] * m[(k - 3) / 2].sqrt(),
            _ => c[k] / m[(k - 9) / 2].sqrt(),
        })
    })
}

/// The arm's area factor from the decoder's slopes and from the registry's log-dets, at `z` under `links`.
pub fn areas(arm: Arm, z: [f32; 8], links: &Links, sum: Sum) -> Result<[f64; 2], String> {
    let p = linearise(&key(arm, z, links)).map_err(|r| format!("{arm:?} at {z:?}: {r:?}"))?;
    let params = match sum {
        Sum::Registry => links.link_params(),
        Sum::DefaultParameters => LinkParams::DEFAULT,
    };
    let z = z.map(f64::from);
    let ([mass, alpha, beta, q0, _, q2, _], angle) = select(links, LogDets { z, params })?;
    let [m0, m1, m2] = p.centre.ic.m;
    let (rho, lambda) = (m0 * m1 / (m0 + m1), m2 * (m0 + m1));
    let want = match arm {
        Arm::Mass => mass.exp(),
        Arm::Shape => angle.sin() * (alpha + beta).exp(),
        Arm::Momenta => (q0 + q2).exp() / (rho * lambda).sqrt(),
        Arm::Across => (alpha + q0).exp() / rho.sqrt(),
    };
    Ok([area(&weighted(arm, &p)), want])
}

/// The worst relative gap of each arm over `input`'s points, with the links it was at.
pub fn worst(input: &Input) -> Result<Vec<(Arm, f64, String)>, String> {
    let mut rng = SplitMix::new(input.seed);
    let points: Vec<[f32; 8]> = (0..input.points)
        .map(|_| core::array::from_fn(|_| rng.uniform(-input.reach, input.reach)))
        .collect();
    let mut out: Vec<(Arm, f64, String)> = ARMS.iter().map(|a| (*a, 0.0, String::new())).collect();
    for links in selections(input.parameters) {
        for z in &points {
            for (arm, most, at) in &mut out {
                let [got, want] = areas(*arm, *z, &links, input.sum)?;
                let miss = (got - want).abs() / want;
                if miss.is_nan() || miss > *most {
                    *most = miss;
                    *at = format!(
                        "{}, {}, {}, {} at {z:?}",
                        links.mass.id, links.alpha.id, links.beta.id, links.momenta.id
                    );
                }
            }
        }
    }
    Ok(out)
}

/// The `det-jd-links` gate.
pub struct DetJdLinksGate;

impl DetJdLinksGate {
    /// Judges `input` against `config`'s relative tolerance, or refuses it.
    pub fn judge(config: &GateConfig, name: &str, input: &Input) -> Result<GateReport, String> {
        if input.points == 0 {
            return Err("refused: no points".to_owned());
        }
        let arms = worst(input)?;
        let bound = config.threshold.value;
        let fails = |x: f64| x.is_nan() || x > bound;
        let over = arms.iter().filter(|a| fails(a.1)).count();
        Ok(GateReport {
            gate: NAME.to_owned(),
            input: name.to_owned(),
            description: input.description.clone(),
            verdict: if over == 0 {
                Verdict::Pass
            } else {
                Verdict::Fail
            },
            threshold: config.threshold.clone(),
            scatter: arms
                .iter()
                .map(|(arm, x, at)| format!("{arm:?}: worst relative gap {x:.3e}, {at}"))
                .collect(),
            regions: Some(Regions {
                count: RegionCount::Recorded(
                    input.points * selections(input.parameters).len() as u32,
                ),
                minimum: config.min_regions.clone(),
            }),
            negative_results: vec![format!("{over} of {} arms beyond {bound:e}", arms.len())],
        })
    }
}

impl Gate for DetJdLinksGate {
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
            .map_err(|e| format!("refused: {name} is not a {NAME} input: {e}"))?;
        Self::judge(config, name, &input)
    }
}
