//! The `patch-admission` gate: the starts a deep quad's patch places against the exact decode's, on quads beside the
//! places a patch is wrong.
//!
//! - **The edge.** The `(L_z, E)` chart has no system below its least energy: quads the edge crosses, and quads 1.4 to
//!   a million half-widths from it, where the decode's square root bends fastest.
//! - **The kink.** The shape sphere's exponential map has no slope at its centre: quads as near to that.
//! - **The far centre.** `z_α` by `z_β` and generic planes about it, sliced 30 to 150,000 out along `z_β`, which is periodic,
//!   so the state still moves there: the decode rounds at the size of the centre.
//! - **Burrau.** The three acute-angle charts, whose angle is rounded at its offset however near the edge the quad is: half the quads spread,
//!   half beside an edge.
//! - **Away.** Quads spread over each chart, which must be mostly patched, or a check that refuses everything passes.
//!
//! A sample a patch places must be its decode's start bit for bit, its descriptor and its tag with it: then no seam lies
//! between a patched sample and a decoded one, whichever quads they are in. The rest are decoded, and counted. Nor may a
//! number it places be further from the decode's, in f64, than its bound: a bound too small places a wrong start only where
//! a sample lies by an f32 rounding edge, so wrong starts alone show it late.
//!
//! **Domain.** The starts alone, at levels 21 to 30; it says nothing of where a trajectory ends.

use serde::Deserialize;

use engine::contract::sim_config::SimConfig;
use engine::deep::{delta_at, linearise, Patched, Refusal, Start};
use engine::field::{ensemble, Marcher};
use engine::outcome_presets::Preset;
use engine::quadtree::{pow2, Quad, QuadAddress};
use engine::synthetic::ic_words;

use crate::gate::report::{GateReport, RegionCount, Regions, Verdict};
use crate::gate::{Gate, GateConfig};

/// The gate's name, its directory under `fixtures/gates/`.
pub const NAME: &str = "patch-admission";

/// The samples across a quad.
const SIDE: usize = 16;

/// The levels judged, a quad at each in turn.
const DEPTHS: [i32; 10] = [21, 22, 23, 24, 25, 26, 27, 28, 29, 30];

/// Where a set's quads are.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Set {
    /// `(L_z, E)`, the edge of its systems through the quad.
    EdgeInside,
    /// `(L_z, E)`, the edge 1.4 to a million half-widths off.
    EdgeNear,
    /// `(L_z, E)`, spread over the systems.
    LzEnergyAway,
    /// The shape sphere, its centre 1.4 to a million half-widths off.
    KinkNear,
    /// The shape sphere, spread over the chart.
    ShapeSphereAway,
    /// Latent planes whose centre is far out along `z_β`.
    FarCentre,
    /// The acute-angle Burrau charts, spread over each and beside its edges in the angle.
    Burrau,
}

impl Set {
    /// Whether the set is far from every place a patch is wrong.
    fn away(self) -> bool {
        matches!(self, Self::LzEnergyAway | Self::ShapeSphereAway)
    }

    /// The plane of the set's `k`-th quad.
    fn anchor(self, k: usize) -> SimConfig {
        match self {
            Self::FarCentre => {
                let mut sim = crate::three_arm::zero_view(1.0);
                let far = 30.0 * libm::pow(5000.0, spread(k, SILVER));
                sim.plane.z0[1] = if k.is_multiple_of(2) { far } else { -far };
                if !k.is_multiple_of(3) {
                    for i in 0..8 {
                        let s = 2.0 * spread(8 * k + i, GOLDEN) - 1.0;
                        let t = 2.0 * spread(8 * k + i, SILVER) - 1.0;
                        if i != 1 {
                            sim.plane.z0[i] = s;
                        }
                        sim.plane.q1[i] = t;
                        sim.plane.q2[i] = s * t;
                    }
                }
                sim
            }
            Self::Burrau => [
                Preset::BurrauThetaK,
                Preset::BurrauThetaLz,
                Preset::BurrauThetaDeltaM,
            ][k % 3]
                .sim(),
            Self::EdgeInside | Self::EdgeNear | Self::LzEnergyAway => Preset::LzEnergy.sim(),
            Self::KinkNear | Self::ShapeSphereAway => Preset::ShapeSphere.sim(),
        }
    }
}

/// How the patch is made.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Route {
    /// As the march makes it.
    Shipped,
    /// The shipped slopes with no bound on what they miss, which must fail.
    Unbounded,
    /// The shipped bound over the size of the slice centre, as if the decode did not round at it, which must fail.
    CentreLeftOut,
    /// A check that lets nothing through, which must fail.
    RefusesAll,
}

/// A `patch-admission` input, `fixtures/gates/patch-admission/<input>.json`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Input {
    /// What the input is.
    pub description: String,
    /// The sets, each judged on its own.
    pub sets: Vec<Set>,
    /// The quads of each.
    pub quads: usize,
    /// How the patch is made.
    pub route: Route,
}

/// What a set's quads came to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tally {
    /// The quads, and those with a patch.
    pub quads: usize,
    pub with_patch: usize,
    /// The samples of the quads with a patch, those it placed, and those of them that are not their decode's start.
    pub samples: usize,
    pub placed: usize,
    pub wrong: usize,
    /// The samples it placed with a number further from the decode's than its bound.
    pub past: usize,
}

impl Tally {
    /// The share of the set's samples that were decoded.
    pub fn decoded(&self) -> f64 {
        1.0 - self.placed as f64 / (self.quads * SIDE * SIDE) as f64
    }
}

/// The `k`-th of an even spread over `[0, 1)`, `step` irrational.
fn spread(k: usize, step: f64) -> f64 {
    ((k as f64 + 0.5) * step).fract()
}

const GOLDEN: f64 = 0.618_033_988_749_894_9;
const SILVER: f64 = 0.414_213_562_373_095_1;

/// The quad of `level`'s size centred at `at`, in the root's units.
fn quad(anchor: &SimConfig, level: i32, at: [f64; 2]) -> SimConfig {
    let [i, j] = at.map(|x| (x * pow2(level)).floor() as i32);
    let address = QuadAddress { level, i, j };
    let mut sim = Quad { address, n: SIDE }.sim(anchor);
    let w = &anchor.chart.window;
    sim.chart.window.centre =
        core::array::from_fn(|k| w.centre[k] + (2.0 * at[k] - 1.0) * w.half[k]);
    sim
}

/// Whether the chart has a system at `at`: the one sample of a quad centred there, a root's size so that no patch is made.
fn has_system(anchor: &SimConfig, at: [f64; 2]) -> Result<bool, String> {
    let marcher = Marcher::new(&quad(anchor, 0, at), [1; 2], false).map_err(|e| e.to_string())?;
    let (_, degenerate, _) = marcher.unpatched().start(0, 0).map_err(|e| e.to_string())?;
    Ok(degenerate.is_none())
}

/// The set's `k`-th quad; none where there is no system there.
pub fn placed(set: Set, anchor: &SimConfig, k: usize) -> Result<Option<SimConfig>, String> {
    let level = DEPTHS[k % DEPTHS.len()];
    let half = pow2(-(level + 1));
    let off = 1.4 * libm::pow(1e6 / 1.4, spread(k, SILVER));
    Ok(match set {
        Set::EdgeInside | Set::EdgeNear => {
            // The warp takes the unit square onto the systems: `L_z` ends at `u = 0` and `u = 1`, the energy at `v = 0`.
            let (axis, edge, side) = [(0, 0.0, 1.0), (0, 1.0, -1.0), (1, 0.0, 1.0)][k % 3];
            let from = if set == Set::EdgeInside {
                2.0 * spread(k, SILVER) - 1.0
            } else {
                side * off
            };
            let mut at = [spread(k, GOLDEN); 2];
            at[axis] = edge + from * half;
            Some(quad(anchor, level, at))
        }
        Set::KinkNear => {
            let (sin, cos) = libm::sincos(core::f64::consts::TAU * spread(k, GOLDEN));
            Some(quad(
                anchor,
                level,
                [0.5 + off * half * cos, 0.5 + off * half * sin],
            ))
        }
        Set::LzEnergyAway | Set::ShapeSphereAway | Set::FarCentre | Set::Burrau => {
            let mut at = [spread(k, GOLDEN), spread(k, SILVER)];
            if set == Set::Burrau {
                match k / 3 % 4 {
                    0 => at[0] = off * half,
                    1 => at[0] = 1.0 - off * half,
                    _ => {}
                }
            }
            has_system(anchor, at)?.then(|| quad(anchor, level, at))
        }
    })
}

/// The patch of `sim` by `route`.
fn patched(sim: &SimConfig, route: Route) -> Result<Patched, Refusal> {
    match route {
        Route::Shipped => Patched::of(sim),
        Route::CentreLeftOut => {
            let mut p = Patched::of(sim)?;
            let far = sim.plane.z0.iter().fold(1.0, |m: f64, z| m.max(z.abs()));
            p.off = p.off.map(|e| e / far);
            Ok(p)
        }
        Route::RefusesAll => Err(Refusal::NotFinite),
        Route::Unbounded => {
            let mut p = Patched::about(sim, &linearise(sim)?)?;
            p.off.fill(0.0);
            Ok(p)
        }
    }
}

/// Whether `a` and `b` are one start, bit for bit.
pub fn same((a, s, d): &Start, (b, t, e): &Start) -> bool {
    let bits = |ic: &kernel::decode::Ic<f32>| {
        let [r0, r1, r2] = ic.r;
        let [p0, p1, p2] = ic.p;
        (
            ic.m.map(f32::to_bits),
            [r0, r1, r2, p0, p1, p2].map(|v| v.map(f32::to_bits)),
        )
    };
    bits(a) == bits(b) && s == t && ic_words(d) == ic_words(e)
}

/// `set`'s `quads` quads, patched by `route`.
pub fn judged(set: Set, quads: usize, route: Route) -> Result<Tally, String> {
    let mut out = Tally::default();
    for k in 0.. {
        if out.quads == quads {
            break;
        }
        if k > 100 * quads.max(10) {
            return Err(format!("refused: {set:?} has only {} quads", out.quads));
        }
        let anchor = set.anchor(k);
        let Some(sim) = placed(set, &anchor, k)? else {
            continue;
        };
        out.quads += 1;
        let Ok(p) = patched(&sim, route) else {
            continue;
        };
        out.with_patch += 1;
        let copy = (k % 4) as u32;
        let exact = Marcher::new(&sim, [SIDE; 2], true)
            .map_err(|e| e.to_string())?
            .unpatched()
            .at_copy(copy);
        for i in 0..SIDE * SIDE {
            out.samples += 1;
            let d = delta_at(p.half, [SIDE; 2], i, ensemble::offset(copy));
            if let Some(start) = p.at(d) {
                out.placed += 1;
                let want = exact.start(i, 0).map_err(|e| e.to_string())?;
                out.wrong += usize::from(!same(&start, &want));
                let decoded = exact.decoded(i).map_err(|e| e.to_string())?;
                out.past += usize::from(p.past(d, &decoded));
            }
        }
    }
    Ok(out)
}

/// What is wrong with `set`'s tally, `most` being the largest share of a set away from every edge that may be decoded.
pub fn faults(set: Set, t: &Tally, most: f64) -> Vec<String> {
    let mut out = Vec::new();
    if t.wrong > 0 {
        out.push(format!("{} starts are not their decode's", t.wrong));
    }
    if t.past > 0 {
        out.push(format!("{} are past their bound", t.past));
    }
    if set.away() && !matches!(t.decoded().partial_cmp(&most), Some(o) if o.is_le()) {
        out.push(format!("{:.2} % decoded", 100.0 * t.decoded()));
    }
    out
}

/// The gate.
pub struct PatchAdmissionGate;

impl Gate for PatchAdmissionGate {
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
        if input.sets.is_empty() || input.quads == 0 {
            return Err("refused: no quads".to_owned());
        }
        let (mut scatter, mut negative) = (Vec::new(), Vec::new());
        let mut pass = true;
        for &set in &input.sets {
            let t = judged(set, input.quads, input.route)?;
            scatter.push(format!(
                "{set:?}: {} of {} quads have a patch, {:.2} % of samples decoded, {} of {} placed are not the decode's, {} past their bound",
                t.with_patch,
                t.quads,
                100.0 * t.decoded(),
                t.wrong,
                t.placed,
                t.past
            ));
            let wrong = faults(set, &t, config.threshold.value);
            pass &= wrong.is_empty();
            negative.push(if wrong.is_empty() {
                format!("{set:?}: nothing out of bounds")
            } else {
                format!("{set:?}: {}", wrong.join("; "))
            });
        }
        Ok(GateReport {
            gate: NAME.to_owned(),
            input: name.to_owned(),
            description: input.description.clone(),
            verdict: if pass { Verdict::Pass } else { Verdict::Fail },
            threshold: config.threshold.clone(),
            scatter,
            regions: Some(Regions {
                count: RegionCount::Recorded(input.sets.len() as u32),
                minimum: config.min_regions.clone(),
            }),
            negative_results: negative,
        })
    }
}
