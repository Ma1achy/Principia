//! The Inspector's routing and its CPU / GPU classification, as two gates.
//!
//! - **`inspector-routing`**: over random ICs and two near-degenerate families, `κ_C` and the Part 4 distance `d` from
//!   `C(x)` to the chart-encode state `D(E(C(x)))`. An input passes where every IC past the routing threshold `1/ε` routes
//!   to direct inject, and every IC below it routes through chart-encode with `d ≤ k·max(κ_C, 1)·ε₆₄`, `k` the gate's
//!   threshold ([`engine::inspector::routing::tolerance`]'s form).
//! - **`inspector-classification-regular`**: over ICs in regular regions (the figure-eight's island, hierarchical
//!   triples and clean escapes), the f32 survey march and `computeIC`'s f64 march must end in the same class: the
//!   `SimState`'s state and detail. The threshold is the count of ICs allowed to disagree. The f32 march runs on the
//!   survey's lanes on the host ([`OnHost`]), the code the GPU kernel is translated from, as gates run with no GPU.
//!
//! Each gate's controls must fail: the chart-encode state decoded at `z` moved in `z₀`, and the routing threshold
//! removed so the clamped `ρ → 0` members go through chart-encode; and each f64 class compared with the next IC's f32
//! class.

use serde::Deserialize;

use engine::contract::sim_config::{Horizon, SimConfig, Window};
use engine::first_slice::Quad;
use engine::inspector::gpu_trace::{run_f32, run_f64, OnHost, Start};
use engine::inspector::ic_edit::{PlainIc, SplitMix};
use engine::inspector::readouts::{as_built, phys_distance};
use engine::inspector::routing::{self, Path};
use engine::precision::built_ic;
use kernel::chart::Latent;

use crate::gate::{Gate, GateConfig, GateReport, RegionCount, Regions, Verdict};
use crate::inspector::{verdict, worst};

const ROUTING: &str = "inspector-routing";
const CLASSIFICATION: &str = "inspector-classification-regular";

/// The region section: the count of ICs judged.
fn regions(config: &GateConfig, n: usize) -> Result<Option<Regions>, String> {
    Ok(Some(Regions {
        count: RegionCount::Recorded(u32::try_from(n).map_err(|e| e.to_string())?),
        minimum: config.min_regions.clone(),
    }))
}

/// A one-pixel key on the zero chart, its horizon `t`.
fn key(t: f64) -> SimConfig {
    let quad = Quad {
        chart: Latent::<f32> {
            z0: [0.0; 8],
            q1: [0.0; 8],
            q2: [0.0; 8],
        },
        window: Window::SQUARE,
        size: [1, 1],
    };
    SimConfig {
        horizon: Horizon::at(t),
        ..quad.sim_key()
    }
}

/// `n` random ICs from `seed`: a latent point in `[−3, 3]⁸`, decoded, then moved by a random gauge element (a translation,
/// a boost, a turn and a scale of `2^[−4, 4)`).
pub fn random(n: usize, seed: u64) -> Vec<PlainIc> {
    let mut rng = SplitMix(seed);
    (0..n)
        .map(|_| {
            let z: [f64; 8] = std::array::from_fn(|_| rng.range(-3.0, 3.0));
            let mut ic = PlainIc::of_latent(&z);
            let c = ic.centre();
            ic.translate([rng.range(-2.0, 2.0), rng.range(-2.0, 2.0)]);
            ic.boost([rng.range(-1.0, 1.0), rng.range(-1.0, 1.0)]);
            ic.rotate(rng.range(-core::f64::consts::PI, core::f64::consts::PI), c);
            ic.scale(libm::exp2(rng.range(-4.0, 4.0)), ic.centre());
            ic
        })
        .collect()
}

/// `ic` with body 1 moved toward body 0 so `|ρ|` is `f` of what it was.
pub fn squeeze(ic: &PlainIc, f: f64) -> PlainIc {
    let mut out = *ic;
    out.r[1] = [0, 1].map(|c| ic.r[0][c] + f * (ic.r[1][c] - ic.r[0][c]));
    out
}

/// `ic` scaled by `f` about its centre.
pub fn shrink(ic: &PlainIc, f: f64) -> PlainIc {
    let mut out = *ic;
    out.scale(f, ic.centre());
    out
}

/// Which ICs an `inspector-routing` input measures.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Family {
    /// [`random`]'s ICs.
    Random,
    /// The first random IC, `|ρ|` shrunk by `10⁻ʲ`, `j = 1 … 12`.
    Squeeze,
    /// The first random IC scaled by `10⁻ʲ`, `j = 1 … 12`.
    Shrink,
}

/// An `inspector-routing` input.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RoutingInput {
    /// What it is.
    pub description: String,
    /// The draws' seed.
    pub seed: u64,
    /// The random ICs drawn (the families start from the first).
    pub ics: usize,
    /// Which ICs.
    pub family: Family,
    /// The shift of `z₀` before the chart-encode state is decoded: 0, or a control's.
    pub shift: f64,
    /// Whether ICs route at the threshold `1/ε`; false, a control's, routes every IC through chart-encode.
    pub routed: bool,
}

impl RoutingInput {
    fn ics(&self) -> Vec<PlainIc> {
        let drawn = random(self.ics, self.seed);
        let base = drawn[0];
        let members = |f: fn(&PlainIc, f64) -> PlainIc| {
            (1..=12)
                .map(|j| f(&base, libm::pow(10.0, -f64::from(j))))
                .collect()
        };
        match self.family {
            Family::Random => drawn,
            Family::Squeeze => members(squeeze),
            Family::Shrink => members(shrink),
        }
    }
}

/// The `inspector-routing` gate.
pub struct InspectorRoutingGate;

impl InspectorRoutingGate {
    /// Measures `input` and judges it against `config`'s `k`, or refuses it.
    pub fn judge(
        config: &GateConfig,
        name: &str,
        input: &RoutingInput,
    ) -> Result<GateReport, String> {
        if input.ics == 0 {
            return Err("refused: no ICs".to_owned());
        }
        let sim = key(1.0);
        let k = config.threshold.value;
        let threshold = if input.routed {
            routing::threshold()
        } else {
            f64::INFINITY
        };
        let (mut kappas, mut ratios, mut distances) = (Vec::new(), Vec::new(), Vec::new());
        let (mut flipped, mut unflipped, mut flagged_wrongly) = (0usize, 0usize, 0usize);
        for ic in input.ics() {
            let route =
                routing::route_at(&ic, threshold).ok_or("refused: an IC with no CoM frame")?;
            kappas.push(route.kappa);
            if route.kappa >= routing::threshold() {
                if route.path == Path::DirectInject {
                    flipped += 1;
                } else {
                    unflipped += 1;
                }
            } else if route.path == Path::DirectInject {
                flagged_wrongly += 1;
            }
            if route.path == Path::DirectInject {
                continue;
            }
            let direct = built_ic(&as_built(&ic).ok_or("refused: an IC with no state")?);
            let mut z = ic.latent().ok_or("refused: an IC with no latent point")?;
            z[0] += input.shift;
            let (decoded, _) = Start::Latent(z).decoded(&sim)?;
            let d = phys_distance(&direct, &decoded);
            distances.push(d);
            ratios.push(d / (k * route.kappa.max(1.0) * f64::EPSILON));
        }
        let (w_ratio, at) = worst(&ratios);
        let agree = if ratios.is_empty() {
            Verdict::Pass
        } else {
            verdict(w_ratio, 1.0)
        };
        let routed = if unflipped == 0 && flagged_wrongly == 0 {
            Verdict::Pass
        } else {
            Verdict::Fail
        };
        let (w_kappa, _) = worst(&kappas);
        let (w_d, _) = worst(&distances);
        let scatter = vec![
            format!("ICs: {}; worst κ_C {w_kappa:.3e}", kappas.len()),
            format!(
                "past the threshold {:.1e}: {flipped} routed to direct inject, {unflipped} not",
                routing::threshold()
            ),
            format!(
                "through chart-encode: {}; worst d {w_d:.3e}; worst d / (k·max(κ_C, 1)·ε₆₄) {w_ratio:.3e} at IC {at}",
                distances.len()
            ),
        ];
        let mut negative = vec![format!(
            "the two paths within k·max(κ_C, 1)·ε₆₄: {}; the routing: {}",
            agree.word(),
            routed.word()
        )];
        if input.shift != 0.0 {
            negative.push(format!(
                "the chart-encode state decoded at z moved by {:e} in z₀ (it must fail)",
                input.shift
            ));
        }
        if !input.routed {
            negative.push(
                "no routing threshold: clamped members go through chart-encode (it must fail)"
                    .to_owned(),
            );
        }
        let pass = agree == Verdict::Pass && routed == Verdict::Pass;
        Ok(GateReport {
            gate: ROUTING.to_owned(),
            input: name.to_owned(),
            description: input.description.clone(),
            verdict: if pass { Verdict::Pass } else { Verdict::Fail },
            threshold: config.threshold.clone(),
            scatter,
            regions: regions(config, kappas.len())?,
            negative_results: negative,
        })
    }
}

impl Gate for InspectorRoutingGate {
    fn name(&self) -> &'static str {
        ROUTING
    }

    fn run(
        &self,
        config: &GateConfig,
        name: &str,
        fixture: &serde_json::Value,
    ) -> Result<GateReport, String> {
        let input = RoutingInput::deserialize(fixture)
            .map_err(|e| format!("refused: {name} is not an {ROUTING} input: {e}"))?;
        Self::judge(config, name, &input)
    }
}

/// One regular-region IC: masses, positions and velocities in units where `G = 1`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RegularIc {
    /// What it is.
    pub name: String,
    /// The masses.
    pub m: [f64; 3],
    /// The positions.
    pub r: [[f64; 2]; 3],
    /// The velocities.
    pub v: [[f64; 2]; 3],
}

/// An `inspector-classification-regular` input.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClassificationInput {
    /// What it is.
    pub description: String,
    /// The horizon.
    pub t: f64,
    /// The ICs.
    pub ics: Vec<RegularIc>,
    /// Each f64 class is compared with the f32 class of the IC this many places on: 0, or a control's.
    pub offset: usize,
}

/// The `inspector-classification-regular` gate.
pub struct InspectorClassificationGate;

impl InspectorClassificationGate {
    /// Marches `input`'s ICs both ways and judges the count that disagree against `config`'s threshold, or refuses it.
    pub fn judge(
        config: &GateConfig,
        name: &str,
        input: &ClassificationInput,
    ) -> Result<GateReport, String> {
        if input.ics.is_empty() {
            return Err("refused: no ICs".to_owned());
        }
        let sim = key(input.t);
        let never = || false;
        let mut classes = Vec::new();
        for ic in &input.ics {
            // Don't hand `v` to `PlainIc` as given: it reads masses as ratios (`Σm = 1`) and keeps `v`, so the velocities
            // are divided by `√(GM)` to keep the orbit.
            let root = libm::sqrt(ic.m.iter().sum::<f64>());
            let plain = PlainIc {
                m: ic.m,
                r: ic.r,
                v: ic.v.map(|v| v.map(|x| x / root)),
            };
            let built =
                as_built(&plain).ok_or_else(|| format!("refused: {} has no state", ic.name))?;
            let start = Start::State(built_ic(&built));
            let f64_run =
                run_f64(&sim, &start, false, &never)?.ok_or("refused: the f64 run stopped")?;
            let f32_run = run_f32(&OnHost, &sim, &start, false, &never)?
                .ok_or("refused: the f32 run stopped")?;
            classes.push((
                (f64_run.state, f64_run.detail, f64_run.t_end),
                (f32_run.state, f32_run.detail, f32_run.t_end),
            ));
        }
        let n = classes.len();
        let mut scatter = Vec::new();
        let mut disagree = 0usize;
        for (i, ic) in input.ics.iter().enumerate() {
            let (a, _) = classes[i];
            let (_, b) = classes[(i + input.offset) % n];
            let same = (a.0, a.1) == (b.0, b.1);
            disagree += usize::from(!same);
            scatter.push(format!(
                "{}: f64 state {} detail {} t_end {:.6}; f32 state {} detail {} t_end {:.6}; {}",
                ic.name,
                a.0,
                a.1,
                a.2,
                b.0,
                b.1,
                b.2,
                if same { "agree" } else { "disagree" }
            ));
        }
        let allowed = config.threshold.value;
        let v = verdict(disagree as f64, allowed);
        let mut negative = vec![format!(
            "{disagree} of {n} ICs disagree; at most {allowed} may"
        )];
        if input.offset != 0 {
            negative.push(format!(
                "each f64 class read against the f32 class {} IC(s) on (it must fail)",
                input.offset
            ));
        }
        Ok(GateReport {
            gate: CLASSIFICATION.to_owned(),
            input: name.to_owned(),
            description: input.description.clone(),
            verdict: v,
            threshold: config.threshold.clone(),
            scatter,
            regions: regions(config, n)?,
            negative_results: negative,
        })
    }
}

impl Gate for InspectorClassificationGate {
    fn name(&self) -> &'static str {
        CLASSIFICATION
    }

    fn run(
        &self,
        config: &GateConfig,
        name: &str,
        fixture: &serde_json::Value,
    ) -> Result<GateReport, String> {
        let input = ClassificationInput::deserialize(fixture)
            .map_err(|e| format!("refused: {name} is not an {CLASSIFICATION} input: {e}"))?;
        Self::judge(config, name, &input)
    }
}
