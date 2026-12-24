//! The `linear-decode` gate: a quad's linearised decode against the full decode, on an affine chart and on curved ones.
//!
//! - **The centre.** The patch at offset 0 equals the full decode in every component.
//! - **The slope.** The error at the quad's edge, `E(h) = max |x₀ + J_D·δ − D(c + δ)|` over the 15 components and the
//!   footprint's four corners and four edge midpoints, falls as `h²`: the least-squares slope of `log₂ E` against
//!   `log₂ h` over [`LEVELS`] levels is within the threshold of 2. A wrong `J_D` leaves an error in `h` and a slope of 1.
//! - **Distinct records.** At `N = 16`, wherever neighbouring samples are an f32 ulp or more apart in some component,
//!   their narrowed records differ. That is the depth the f32 integrator can tell samples apart to, at this `|x₀|`.
//!
//! **The levels fitted** come from the chart before any error is taken ([`window`]). The deepest is the last at which
//! `½·F·h²`, `F` the largest second derivative there, stays [`ROOM`] times above f64's rounding of the decode. Don't fit
//! at the depths a patch is used at: past level 21 the error is under f64's rounding and the slope reads 0.
//!
//! **Domain.** The decode alone, the chart and its parameters held; it says nothing of where a trajectory ends.

pub mod morphs;
pub mod seams;

use std::num::NonZeroUsize;
use std::path::Path;

use serde::Deserialize;

use engine::deep::linearise::{assemble, chart_slopes, components};
use engine::deep::{table, Linearised};
use engine::quadtree::resolve::nan_max;
use kernel::chart::{Chart, ChartDecode, InvariantLE, Latent, ShapeSphere};
use kernel::dual::Dual;
use kernel::generated::links::Defaults;
use kernel::slope::{exact, Components};
use kernel::stage::decode::{ic_words, sample_with};

use crate::first_slice::Preset;
use crate::gate::report::{GateReport, RegionCount, Regions, Verdict};
use crate::gate::{Gate, GateConfig};

/// The gate's name, its directory under `fixtures/gates/`.
pub const NAME: &str = "linear-decode";

/// The levels fitted: seven octaves of `h`, fourteen of the error.
pub const LEVELS: i32 = 8;

/// How far the smallest fitted error stands above f64's rounding.
pub const ROOM: f64 = 1e4;

/// The samples across a quad where records are told apart.
const SIDE: usize = 16;

/// A chart of the gate, at the parameters the first slice holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GateChart {
    /// The latent plane, affine in the controls.
    Latent,
    /// The shape sphere under its exponential map.
    ShapeSphereExponential,
    /// The `(L_z, E)` chart.
    LzEnergy,
}

/// What stands in for `J_D`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Slopes {
    /// The exact slopes.
    Exact,
    /// The exact slopes a thousandth too long, which must fail.
    Stretched,
}

/// A `linear-decode` input, `fixtures/gates/linear-decode/<input>.json`.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Input {
    /// What the input is.
    pub description: String,
    /// The charts, each judged on its own.
    pub charts: Vec<GateChart>,
    /// The quads' centre, a multiple of 2⁻¹⁰ in each coordinate so that a corner `c ± h` is exact.
    pub centre: [f64; 2],
    /// The slopes the patch takes.
    pub slopes: Slopes,
}

/// One chart's fit.
#[derive(Clone, Debug, PartialEq)]
pub struct Fit {
    /// `(level, E)`, `h = 2^-(level + 1)`.
    pub errors: Vec<(i32, f64)>,
    /// The slope of `log₂ E` against `log₂ h`.
    pub slope: f64,
    /// `F`, the largest second derivative at the centre.
    pub curvature: f64,
    /// `max |x₀|`.
    pub size: f64,
    /// Whether the patch at offset 0 is the full decode.
    pub centred: bool,
    /// The deepest level at which every two neighbouring records differ, and the deepest at which the step says they
    /// must.
    pub distinct: [i32; 2],
    /// Whether some level has two equal neighbours that the step says must differ.
    pub collapsed: bool,
}

/// The half-width of a quad at `level`.
fn half(level: i32) -> f64 {
    engine::quadtree::pow2(-(level + 1))
}

/// The full decode at `uv`, the CPU's f64 evaluation.
fn full<C: ChartDecode<Param = f32>>(chart: &C, uv: [f64; 2]) -> Components {
    components(&sample_with::<C, Defaults, f64>(chart, uv[0], uv[1], None).ic)
}

/// The patch of the quad of half-width `h` about `at`.
fn patch<C: ChartDecode<Param = f32>>(
    chart: &C,
    at: [f64; 2],
    h: f64,
    slopes: Slopes,
) -> Result<Linearised, String> {
    let stretch = match slopes {
        Slopes::Exact => 1.0,
        Slopes::Stretched => 1.001,
    };
    let columns = chart_slopes(chart, at, [h; 2], None)
        .map_err(|r| format!("refused: no patch at half-width {h:e}: {r:?}"))?
        .map(|c| c.map(|x| x * stretch));
    let centre = sample_with::<C, Defaults, f64>(chart, at[0], at[1], None);
    assemble(centre, columns, [h; 2]).map_err(|r| format!("refused: {r:?}"))
}

/// Whether `x` is at most `most`. A NaN is not: don't write the failure as `x > most`, which a NaN passes.
fn within(x: f64, most: f64) -> bool {
    x <= most
}

/// The smaller of `a` and `b`, NaN where either is.
fn nan_min(a: f64, b: f64) -> f64 {
    -nan_max(-a, -b)
}

/// The largest component of `a − b`, NaN where one is.
pub fn gap(a: &Components, b: &Components) -> f64 {
    a.iter()
        .zip(b)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0, nan_max)
}

/// The largest second derivative of `chart` at `at`, from the exact slopes `2⁻¹⁰` either side.
pub fn curvature<C>(chart: &C, at: [f64; 2]) -> f64
where
    C: Chart<Param = f32>,
    Dual: From<C::Param>,
{
    let g = engine::quadtree::pow2(-10);
    [[g, 0.0], [0.0, g]]
        .iter()
        .flat_map(|d| {
            let s = |k: f64| exact::<Defaults, C>(chart, at[0] + k * d[0], at[1] + k * d[1]);
            let ((_, au, av), (_, bu, bv)) = (s(1.0), s(-1.0));
            [gap(&au, &bu), gap(&av, &bv)]
        })
        .fold(0.0, nan_max)
        / (2.0 * g)
}

/// The levels fitted for a chart of second derivative `f` at `|x₀| ≤ size` (the module's note).
pub fn window(f: f64, size: f64) -> std::ops::RangeInclusive<i32> {
    let room = |level: i32| 0.5 * f * half(level) * half(level) >= ROOM * f64::EPSILON * size;
    let deepest = (0..60).take_while(|l| room(*l)).last().unwrap_or(0);
    deepest - LEVELS + 1..=deepest
}

/// The least-squares slope of `log₂ E` against `log₂ h`.
pub fn fitted(errors: &[(i32, f64)]) -> f64 {
    let points: Vec<(f64, f64)> = errors
        .iter()
        .map(|&(level, e)| (-f64::from(level + 1), e.log2()))
        .collect();
    let n = points.len() as f64;
    let mean = |f: fn(&(f64, f64)) -> f64| points.iter().map(f).sum::<f64>() / n;
    let (x, y) = (mean(|p| p.0), mean(|p| p.1));
    let cross: f64 = points.iter().map(|p| (p.0 - x) * (p.1 - y)).sum();
    let square: f64 = points.iter().map(|p| (p.0 - x) * (p.0 - x)).sum();
    cross / square
}

/// An f32 ulp at `x`.
fn ulp(x: f64) -> f64 {
    let x = (x as f32).abs();
    f64::from(x.next_up()) - f64::from(x)
}

/// Whether every two neighbouring records of `records` differ, and whether the patch's step says they must: a step of
/// at least an f32 ulp in one component, along each axis.
fn told_apart(p: &Linearised, records: &[u32]) -> [bool; 2] {
    let record = |i: usize| &records[i * ic_words()..(i + 1) * ic_words()];
    let mut differ = true;
    for y in 0..SIDE {
        for x in 0..SIDE {
            let i = y * SIDE + x;
            differ &= x + 1 == SIDE || record(i) != record(i + 1);
            differ &= y + 1 == SIDE || record(i) != record(i + SIDE);
        }
    }
    // The ulp of the quad's largest value of the component: its samples can cross into the next binade.
    let x0 = components(&p.centre.ic);
    let must = [0, 1].iter().all(|&axis| {
        (0..15).any(|k| {
            let reach = p.slopes[0][k].abs() * p.half[0] + p.slopes[1][k].abs() * p.half[1];
            p.slopes[axis][k].abs() * 2.0 * p.half[axis] / SIDE as f64 >= ulp(x0[k].abs() + reach)
        })
    });
    [differ, must]
}

/// The fit of `chart` about `at`, its patch taking `slopes`; `Err` where a level has no patch.
pub fn fit<C: ChartDecode<Param = f32>>(
    chart: &C,
    at: [f64; 2],
    slopes: Slopes,
) -> Result<Fit, String> {
    let x0 = full(chart, at);
    let size = x0.iter().fold(0.0f64, |m, x| nan_max(m, x.abs()));
    let f = curvature(chart, at);
    let mut errors = Vec::new();
    let mut centred = true;
    for level in window(f, size) {
        let h = half(level);
        let p = patch(chart, at, h, slopes)?;
        centred &= components(&p.at([0.0, 0.0]).ic) == x0;
        let mut worst = 0.0f64;
        for (s, t) in (0..9).map(|k| (f64::from(k % 3 - 1), f64::from(k / 3 - 1))) {
            let d = [s * h, t * h];
            let e = full(chart, [at[0] + d[0], at[1] + d[1]]);
            worst = nan_max(worst, gap(&components(&p.at(d).ic), &e));
        }
        errors.push((level, worst));
    }
    let mut distinct = [0; 2];
    let mut collapsed = false;
    for level in 8..40 {
        let p = patch(chart, at, half(level), slopes)?;
        let [differ, must] = told_apart(&p, &table(&p, [SIDE; 2], NonZeroUsize::MIN).ic);
        collapsed |= must && !differ;
        for (deepest, holds) in distinct.iter_mut().zip([differ, must]) {
            if holds {
                *deepest = level;
            }
        }
    }
    Ok(Fit {
        slope: fitted(&errors),
        errors,
        curvature: f,
        size,
        centred,
        distinct,
        collapsed,
    })
}

/// [`fit`] of the named chart.
pub fn fit_chart(chart: GateChart, at: [f64; 2], slopes: Slopes) -> Result<Fit, String> {
    match chart {
        GateChart::Latent => fit(&Latent::<f32>::preset(), at, slopes),
        GateChart::ShapeSphereExponential => fit(&ShapeSphere::<f32>::preset(), at, slopes),
        GateChart::LzEnergy => fit(&InvariantLE::<f32>::preset(), at, slopes),
    }
}

/// The verdict on a fit under the slope tolerance `tolerance`: what is wrong with it, nothing for a pass.
pub fn faults(f: &Fit, tolerance: f64) -> Vec<String> {
    let mut out = Vec::new();
    let off = (f.slope - 2.0).abs();
    if off.is_nan() || off > tolerance {
        out.push(format!("slope {:.4} is not 2 ± {tolerance}", f.slope));
    }
    if !f.centred {
        out.push("the patch at the centre is not the full decode".to_owned());
    }
    if f.collapsed {
        out.push("neighbours an f32 ulp apart have one record".to_owned());
    }
    out
}

/// A fit as lines of the report.
fn lines(chart: GateChart, f: &Fit) -> Vec<String> {
    let errors: Vec<String> = f
        .errors
        .iter()
        .map(|(l, e)| format!("{l}: {e:.3e}"))
        .collect();
    vec![
        format!(
            "{chart:?}: slope {:.5}; largest second derivative {:.3e}, |x₀| ≤ {:.3}; error by level {}",
            f.slope,
            f.curvature,
            f.size,
            errors.join(", ")
        ),
        format!(
            "{chart:?}: at 16 × 16 every two neighbouring records differ to level {}; the step is an f32 ulp to level {}",
            f.distinct[0], f.distinct[1]
        ),
    ]
}

/// The bytes a patched quad of `n × n` samples uploads: its records, tags and descriptors as the table writes them.
pub fn uploaded(n: usize) -> Result<usize, String> {
    let p = patch(&Latent::<f32>::preset(), [0.5; 2], half(22), Slopes::Exact)?;
    let w = table(&p, [n, n], NonZeroUsize::MIN);
    Ok(4 * (w.ic.len() + w.tags.len() + w.descriptors.len()))
}

/// The upload measurement. Criterion, written before the run: the records are 15 floats of state, a tag and the 64-byte
/// descriptor a sample, 128 bytes, against 45 floats (180 bytes) for one `x₀` and `J_D`, so `N²·128/180`, 182 at
/// `N = 16`. EXPLAINED DIVERGENCE if the layout's own padding accounts for a difference.
fn upload() -> Result<String, String> {
    // The quads' share of the memory taken for a device that reports none.
    let cap =
        engine::memory::budget::cap(ledger::constants::MEMORY_ASSUMED_BYTES.number() as u64) as f64;
    let mut out = String::from("| N | bytes a patched quad | over one x₀ and J_D (180 B) | of the quad cache's bytes |\n|---|---|---|---|\n");
    for n in [8, 16, 32, 64] {
        let bytes = uploaded(n)? as f64;
        out.push_str(&format!(
            "| {n} | {bytes} | {:.1} | {:.2e} |\n",
            bytes / 180.0,
            bytes / cap
        ));
    }
    Ok(out)
}

/// The `linear-decode` gate.
pub struct LinearDecodeGate;

impl LinearDecodeGate {
    /// Judges `input` against `config`'s slope tolerance, or refuses it.
    pub fn judge(config: &GateConfig, name: &str, input: &Input) -> Result<GateReport, String> {
        if input.charts.is_empty() {
            return Err("refused: no charts".to_owned());
        }
        if input.centre.iter().any(|c| (c * 1024.0).fract() != 0.0) {
            return Err("refused: the centre is not a multiple of 2⁻¹⁰".to_owned());
        }
        let (mut scatter, mut negative) = (Vec::new(), Vec::new());
        let mut pass = true;
        for &chart in &input.charts {
            let f = fit_chart(chart, input.centre, input.slopes)?;
            scatter.extend(lines(chart, &f));
            let wrong = faults(&f, config.threshold.value);
            pass &= wrong.is_empty();
            negative.push(if wrong.is_empty() {
                format!("{chart:?}: nothing out of bounds")
            } else {
                format!("{chart:?}: {}", wrong.join("; "))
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
                count: RegionCount::Recorded(input.charts.len() as u32),
                minimum: config.min_regions.clone(),
            }),
            negative_results: negative,
        })
    }
}

impl Gate for LinearDecodeGate {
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

    /// `--fit-slope` fits every chart at a few centres; `--upload` counts a patched quad's bytes; `--seams` measures
    /// patched quads' shared edges; `--morphs` times and checks the routes for a morph. Each reports and asserts nothing.
    fn flags(&self, _root: &Path, args: &[&str]) -> Result<(), String> {
        match args {
            ["--fit-slope"] => {
                let mut worst = 0.0f64;
                for c in [[379, 625], [307, 410], [123, 788], [700, 300]] {
                    let at = c.map(|k| f64::from(k) / 1024.0);
                    for chart in [
                        GateChart::Latent,
                        GateChart::ShapeSphereExponential,
                        GateChart::LzEnergy,
                    ] {
                        match fit_chart(chart, at, Slopes::Exact) {
                            Ok(f) => {
                                worst = nan_max(worst, (f.slope - 2.0).abs());
                                println!("{at:?}");
                                for line in lines(chart, &f) {
                                    println!("  {line}");
                                }
                            }
                            Err(e) => println!("{at:?} {chart:?}: {e}"),
                        }
                    }
                }
                println!("the furthest slope from 2: {worst:.5}");
                Ok(())
            }
            ["--upload"] => {
                println!("{}", upload()?);
                Ok(())
            }
            ["--seams"] => {
                println!("{}", seams::measure(seams::EDGES)?);
                Ok(())
            }
            ["--morphs"] => {
                println!("{}", morphs::measure(200)?);
                Ok(())
            }
            other => Err(format!(
                "{NAME} takes --fit-slope, --upload, --seams or --morphs, not `{}`",
                other.join(" ")
            )),
        }
    }
}
