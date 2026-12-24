//! The `invariant-gradient` gate's measure and refusals, with no GPU (`validation::invariant_gradient`; TASK-M2-12,
//! REQ-VAL-015); `invariant_gradient_gpu.rs` runs it on the kernel:
//! - `invariant_gradient_measure`: a field equal to its target measures 0 on all three; a row tilted along `L_z`
//!   measures its spread, a row below the one before it its decrease, and a pixel off its target its distance, each in
//!   f32 `eps` scaled by `max(|E|, 1)`.
//! - `invariant_gradient_infeasible_counts`: the report's count of the construction's infeasible pixels is 0 on the
//!   unit square's edges and corners, and counts each point past an edge, at f64 and at f32.
//! - `invariant_gradient_tallies`: the tags differing pixel by pixel, and the tallies summed over configurations.
//! - `invariant_gradient_perturbed`: the perturbed construction (`a = √(2K*)`) fails the gate on its fixture's frozen
//!   configurations, at the gate's threshold, its row spread `L_max²/2` and its top rows' decrease `2K − K` in its
//!   eps, far beyond it.
//! - `invariant_gradient_refusals`: a grid under two points per side, or no frozen configuration, is refused before any
//!   decode, and two points per side are judged; the gate is registered under its name, its `gate.json` reads, and
//!   its warp is the register's `(K_max, γ_K)`; its threshold and region minimum cite REQ-VAL-112, provisional (R-71).

use std::path::{Path, PathBuf};

use kernel::chart::InvariantLE;
use validation::gate::report::Minimum;
use validation::gate::{self, Gate, Status, Verdict};
use validation::invariant_gradient::{
    grid, infeasible_counts, invariant_of, measure, mismatches, totals, warp_defaults, widen,
    Field, Frozen, Input, InvariantGradientGate, Measured, Measurement, Perturb, Which, NAME,
};
use validation::negative_control;
use validation::{GAMMA_K, K_MAX};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

const EPS: f64 = f32::EPSILON as f64;

/// A 3 × 3 field at targets `[−0.5, 0.25, 2.0]`, each pixel its row's target rounded to f32.
fn exact() -> Field {
    let target = vec![-0.5, 0.25, 2.0];
    Field {
        n: 3,
        e0: target.iter().flat_map(|&t| [t as f32; 3]).collect(),
        target,
    }
}

/// `measure` under check.
type Measure = fn(&[Field]) -> Measurement;

fn check_measure(measure: Measure) {
    let m = measure(&[exact()]);
    assert_eq!(
        (m.target, m.spread, m.monotone, m.samples),
        (0.0, 0.0, 0.0, 9),
        "an exact field does not measure 0"
    );
    // Row 2 (target 2.0, scale eps·2): one pixel 8 eps above 2.0, four of its ulps, so spread and target both 4.
    let mut tilted = exact();
    tilted.e0[7] = 2.0 + 4.0 * 2.0 * EPS as f32;
    let m = measure(&[tilted]);
    assert!(
        (m.spread - 4.0).abs() < 1e-9 && (m.target - 4.0).abs() < 1e-9 && m.monotone == 0.0,
        "a tilted row measures {m:?}, not a spread of 4 eps"
    );
    // Row 1 (target 0.25, scale 1) dropped below row 0's top by 6 eps: its decrease from row 0.
    let mut falling = exact();
    falling.e0[0] = 0.25 + 6.0 * EPS as f32;
    let m = measure(&[falling]);
    assert!(
        (m.monotone - 6.0).abs() < 1e-9,
        "a row above the next measures a decrease of {}, not 6 eps",
        m.monotone
    );
    let both = measure(&[exact(), exact()]);
    assert_eq!(both.samples, 18, "two fields' pixels");
    assert_eq!(grid(3).len(), 9, "the grid's points");
    assert_eq!(
        grid(3)[3..6],
        [[0.0, 0.5], [0.5, 0.5], [1.0, 0.5]],
        "the grid's second row"
    );
}

#[test]
fn invariant_gradient_measure() {
    check_measure(measure);
}

/// A measure blind to the rows' spread, reading only each row's first pixel.
#[cfg(feature = "controls")]
fn first_pixel(fields: &[Field]) -> Measurement {
    let flat: Vec<Field> = fields
        .iter()
        .map(|f| Field {
            n: f.n,
            e0: f.e0.chunks(f.n).flat_map(|r| vec![r[0]; f.n]).collect(),
            target: f.target.clone(),
        })
        .collect();
    measure(&flat)
}

negative_control!(
    invariant_gradient_measure,
    "a measure reading only each row's first pixel misses a tilted row",
    expected = "not a spread of 4 eps",
    check_measure(first_pixel)
);

/// `infeasible_counts` under check.
type Counts = fn(&InvariantLE<f32>, &InvariantLE<f64>, &[[f32; 2]]) -> [usize; 2];

/// The gate's count of infeasible pixels: none on the unit square's edges and corners, and each point past an edge
/// `s ∈ {0, 1}`, where `|L_z|` exceeds `L_max`, counted at f64 and at f32.
fn check_counts(counts: Counts) {
    let c = invariant_of(&Frozen {
        z_cfg: [0.3, -0.5],
        z_mass: [0.7, -0.4],
    });
    let (le, wide) = (InvariantLE(c), InvariantLE(widen(&c)));
    let square = [[0.0, 0.0], [1.0, 0.0], [0.0, 1.0], [1.0, 1.0], [0.5, 0.5]];
    assert_eq!(counts(&le, &wide, &square), [0, 0], "the unit square");
    let past = [[1.5, 0.5], [-0.5, 0.75], [0.5, 0.5]];
    assert_eq!(
        counts(&le, &wide, &past),
        [2, 2],
        "the points past an edge are not counted infeasible"
    );
}

#[test]
fn invariant_gradient_infeasible_counts() {
    check_counts(infeasible_counts::<InvariantLE<f32>, InvariantLE<f64>>);
}

/// A count that sees nothing.
#[cfg(feature = "controls")]
fn blind(_: &InvariantLE<f32>, _: &InvariantLE<f64>, _: &[[f32; 2]]) -> [usize; 2] {
    [0; 2]
}

negative_control!(
    invariant_gradient_infeasible_counts,
    "a count that sees nothing misses the points past an edge",
    expected = "not counted infeasible",
    check_counts(blind)
);

/// The tag and pixel tallies under check.
type Tallies = (
    fn(&[Option<u8>], &[Option<u8>]) -> usize,
    fn(&[Measured]) -> (usize, [usize; 2]),
);

/// Two configurations' tallies: tags differing pixel by pixel, and the counts summed over configurations.
fn check_tallies((mismatches, totals): Tallies) {
    let reference = [None, Some(1), Some(2), None, Some(5)];
    let decoded = [None, Some(1), Some(3), Some(4), None];
    assert_eq!(mismatches(&reference, &decoded), 3, "the differing tags");
    assert_eq!(mismatches(&reference, &reference), 0, "identical tags");
    let one = |tags, infeasible| Measured {
        field: exact(),
        tag_mismatches: tags,
        infeasible,
    };
    assert_eq!(
        totals(&[one(2, [3, 5]), one(7, [11, 13])]),
        (9, [14, 18]),
        "the tallies are not summed over configurations"
    );
}

#[test]
fn invariant_gradient_tallies() {
    check_tallies((mismatches::<Option<u8>>, totals));
}

/// Tallies that keep only the last configuration's.
#[cfg(feature = "controls")]
fn last_only(measured: &[Measured]) -> (usize, [usize; 2]) {
    measured
        .last()
        .map_or((0, [0, 0]), |m| (m.tag_mismatches, m.infeasible))
}

negative_control!(
    invariant_gradient_tallies,
    "tallies keeping only the last configuration are not summed",
    expected = "the tallies are not summed over configurations",
    check_tallies((mismatches::<Option<u8>>, last_only))
);

/// The fixture's `perturbed.json`.
fn perturbed_input() -> Input {
    let text =
        std::fs::read_to_string(root().join("fixtures/gates/invariant-gradient/perturbed.json"))
            .expect("perturbed.json");
    let mut v: serde_json::Value = serde_json::from_str(&text).expect("JSON");
    v.as_object_mut().expect("an object").remove("expected");
    serde_json::from_value(v).expect("an invariant-gradient input")
}

/// The gate, at `threshold`, judges `input` (no GPU: the perturbed construction decodes natively) and fails it.
fn check_perturbed(input: &Input, threshold: f64) {
    let mut config = gate::config(&root(), NAME).expect("gate.json");
    config.threshold.value = threshold;
    let report = InvariantGradientGate::judge(&config, "perturbed.json", input, "")
        .expect("the perturbed input is judged");
    assert_eq!(
        report.verdict,
        Verdict::Fail,
        "the perturbed construction passes the gate"
    );
    // E₀ = U + K(t) + L_z²/2: the top row spreads by L_max²/2 = K_max less the inner column's share, (1/(n − 1))², in
    // units of eps·max(|E|, 1), every target's |E| below 1.
    let n = f64::from(input.grid);
    let want = (1.0 - 1.0 / ((n - 1.0) * (n - 1.0))) / f64::from(f32::EPSILON);
    let line = report
        .scatter
        .iter()
        .find(|l| l.starts_with("E₀ against U + K(t)"))
        .expect("the measures' line");
    let spread: f64 = line
        .split("row spread along L_z: worst ")
        .nth(1)
        .and_then(|r| r.split(' ').next())
        .and_then(|x| x.parse().ok())
        .expect("the row spread");
    assert!(
        (spread / want - 1.0).abs() < 1e-3,
        "the perturbed construction's row spread is {spread} eps, not L_max²/2's {want}"
    );
    // Its worst decrease is the top pair's: row n − 2's edges, U + 2K, above row n − 1's inner column, U + K(1 +
    // 1/(n − 1)²), in eps, every target's |E| below 1.
    let (k_max, gamma_k) = warp_defaults();
    let k = |i: f64| f64::from(k_max) * (i / (n - 1.0)).powf(f64::from(gamma_k));
    let want = (2.0 * k(n - 2.0) - k(n - 1.0) * (1.0 + 1.0 / ((n - 1.0) * (n - 1.0))))
        / f64::from(f32::EPSILON);
    let drop: f64 = line
        .split("the next along E: worst ")
        .nth(1)
        .and_then(|r| r.split(' ').next())
        .and_then(|x| x.parse().ok())
        .expect("the decrease");
    assert!(
        (drop / want - 1.0).abs() < 1e-4,
        "the perturbed construction's decrease is {drop} eps, not 2K − K(1 + 1/(n − 1)²)'s {want}"
    );
}

#[test]
fn invariant_gradient_perturbed() {
    let input = perturbed_input();
    assert_eq!(input.perturb, Some(Perturb::KMinNotSubtracted));
    assert_eq!(input.chart, Which::LzE);
    let config = gate::config(&root(), NAME).expect("gate.json");
    check_perturbed(&input, config.threshold.value);
}

negative_control!(
    invariant_gradient_perturbed,
    "at a threshold of 2³⁰ eps the perturbed construction passes, so the check must fail",
    expected = "the perturbed construction passes the gate",
    check_perturbed(&perturbed_input(), f64::from(1u32 << 30))
);

/// Each refused input names why, before any decode.
fn check_refusals(judge: fn(&Input) -> Result<(), String>) {
    let base = perturbed_input();
    for (input, why) in [
        (
            Input {
                grid: 1,
                ..base.clone()
            },
            "a grid of 1 points",
        ),
        (
            Input {
                grid: 0,
                ..base.clone()
            },
            "a grid of 0 points",
        ),
        (
            Input {
                frozen: Vec::new(),
                ..base.clone()
            },
            "over 0 frozen configurations",
        ),
    ] {
        let err = judge(&input).expect_err("the input is not refused");
        assert!(
            err.starts_with("refused:") && err.contains(why),
            "the refusal: {err}"
        );
    }
}

fn real_judge(input: &Input) -> Result<(), String> {
    let config = gate::config(&root(), NAME).expect("gate.json");
    InvariantGradientGate::judge(&config, "x.json", input, "").map(|_| ())
}

#[test]
fn invariant_gradient_refusals() {
    check_refusals(real_judge);
    let two = Input {
        grid: 2,
        ..perturbed_input()
    };
    assert!(
        real_judge(&two).is_ok(),
        "a grid of 2 points per side is refused"
    );
    assert_eq!(InvariantGradientGate.name(), NAME);
    assert_eq!(NAME, "invariant-gradient");
    assert!(gate::gate(NAME).is_ok(), "the gate is not registered");
    assert_eq!(
        warp_defaults(),
        (K_MAX.number() as f32, GAMMA_K.number() as f32),
        "the gate's warp is not the register's (K_max, γ_K)"
    );
    let config = gate::config(&root(), NAME).expect("gate.json");
    assert_eq!(
        config.threshold.value,
        ledger::constants::INVARIANT_GRADIENT_TOL_EPS.number(),
        "the threshold is the cross-check's tolerance, the register's"
    );
    assert_eq!(
        (
            config.threshold.requirement.as_str(),
            config.threshold.status,
            config.threshold.ruling.as_deref(),
            config.min_regions,
        ),
        (
            "REQ-VAL-112",
            Status::Provisional,
            Some("R-71"),
            Minimum::NotCalibrated {
                requirement: "REQ-VAL-112".to_owned()
            },
        ),
        "the threshold and the region minimum cite the view's own calibration, REQ-VAL-112, provisionally"
    );
    assert_eq!(
        config.inputs,
        ["lz_e.json", "lz_k.json", "perturbed.json"],
        "the inputs"
    );
}

/// A judge that measures a one-point grid rather than refusing it.
#[cfg(feature = "controls")]
fn no_grid_check(input: &Input) -> Result<(), String> {
    if input.grid == 1 {
        return Ok(());
    }
    real_judge(input)
}

negative_control!(
    invariant_gradient_refusals,
    "a judge accepting a one-point grid is not refused",
    expected = "the input is not refused",
    check_refusals(no_grid_check)
);

/// The invariant gradient gate.
mod gradient_gate {
    use std::path::{Path, PathBuf};

    use render::colour::space::{self, Coefficients, OKLAB};
    use validation::gate::{self, GateConfig, Verdict};
    use validation::negative_control;
    use validation::oklab::{measure, Input, OklabRoundtripGate};

    fn root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
    }

    /// The lattice of `stride` in the gate's order, red slowest, blue fastest.
    fn lattice(stride: u8) -> Vec<[u8; 3]> {
        let codes: Vec<u8> = (0..=255u8).filter(|c| c % stride == 0).collect();
        let mut out = Vec::new();
        for &r in &codes {
            for &g in &codes {
                for &b in &codes {
                    out.push([r, g, b]);
                }
            }
        }
        out
    }

    /// One point's (linear, encoded) error through `k`, from the gate's statement.
    fn errors(k: &Coefficients, code: [u8; 3]) -> (f64, f64) {
        let c = code.map(|x| f32::from(x) / 255.0);
        let lin = c.map(space::srgb_to_linear::<f32>);
        let back = space::oklab_to_linear_with(k, space::linear_to_oklab_with(k, lin));
        let enc = back.map(space::linear_to_srgb::<f32>);
        let worst = |a: [f32; 3], b: [f32; 3]| {
            (0..3)
                .map(|i| (f64::from(a[i]) - f64::from(b[i])).abs())
                .fold(0.0, f64::max)
        };
        (worst(back, lin), worst(enc, c))
    }

    fn config(value: f64) -> GateConfig {
        let mut config = gate::config(&root(), "oklab-roundtrip").expect("the gate's config");
        config.threshold.value = value;
        config
    }

    const LINEAR: &str = "linear sRGB ↔ OKLab, |lin' − lin|";
    const ENCODED: &str = "the whole chain, encoded, |c' − c|";

    // ── The count of points beyond the threshold ───────────────────────────────────────────────────────────────────

    /// `judge` at a threshold equal to an error some lattice points reach exactly, below the largest: the verdict is a
    /// fail, and each error's line counts exactly the points strictly beyond the threshold.
    fn check_over_count(judge: fn(&GateConfig, &str, &Input) -> Result<Vec<String>, String>) {
        let stride = 15;
        let points = lattice(stride);
        let all: Vec<(f64, f64)> = points.iter().map(|&p| errors(&OKLAB, p)).collect();
        let max_linear = all.iter().map(|e| e.0).fold(0.0, f64::max);
        // The most frequent nonzero linear error below the largest: several points sit exactly at the threshold.
        let mut values: Vec<f64> = all
            .iter()
            .map(|e| e.0)
            .filter(|&e| e > 0.0 && e < max_linear)
            .collect();
        values.sort_by(f64::total_cmp);
        let mut threshold = values[0];
        let mut best = 0;
        let mut i = 0;
        while i < values.len() {
            let j = values[i..].iter().take_while(|&&v| v == values[i]).count();
            if j > best {
                best = j;
                threshold = values[i];
            }
            i += j;
        }
        assert!(
            best >= 2,
            "the lattice should have a linear error several points share"
        );
        let over_linear = all.iter().filter(|e| e.0 > threshold).count();
        let over_encoded = all.iter().filter(|e| e.1 > threshold).count();
        let at_linear = all.iter().filter(|e| e.0 == threshold).count();
        assert!(
            over_linear > 0 && at_linear >= 2,
            "the threshold must lie strictly inside the linear errors"
        );
        let input = Input {
            description: "qa".to_owned(),
            stride,
            perturb: None,
            recorded: None,
        };
        let lines = judge(&config(threshold), "qa.json", &input).expect("the gate judges");
        let n = points.len();
        for (what, over) in [(LINEAR, over_linear), (ENCODED, over_encoded)] {
            let want = format!("{what}: {over} of {n} points beyond the threshold");
            assert!(
            lines.iter().any(|l| l.starts_with(&want)),
            "the gate's count of points beyond {threshold:e} is wrong: want `{want}`, report {lines:#?}"
        );
        }
    }

    fn judge_lines(config: &GateConfig, name: &str, input: &Input) -> Result<Vec<String>, String> {
        let report = OklabRoundtripGate::judge(config, name, input)?;
        assert!(
            report.verdict == Verdict::Fail,
            "a threshold below the largest error must fail"
        );
        Ok(report.negative_results)
    }

    #[test]
    fn gate_counts_points_beyond() {
        check_over_count(judge_lines);
    }

    negative_control!(
        gate_counts_points_beyond,
        "a report counting the points at or beyond the threshold must fail",
        expected = "the gate's count of points beyond",
        check_over_count(|config, _name, input| {
            // The report the `>=` count would give: every line's count raised by the points exactly at the threshold.
            let t = config.threshold.value;
            let all: Vec<(f64, f64)> = lattice(input.stride)
                .iter()
                .map(|&p| errors(&OKLAB, p))
                .collect();
            let n = all.len();
            let at = |f: fn(&(f64, f64)) -> f64| all.iter().filter(|e| f(e) >= t).count();
            Ok(vec![
                format!(
                    "{LINEAR}: {} of {n} points beyond the threshold",
                    at(|e| e.0)
                ),
                format!(
                    "{ENCODED}: {} of {n} points beyond the threshold",
                    at(|e| e.1)
                ),
            ])
        })
    );

    /// The points a measurement reports its largest linear and encoded errors at, for coefficients and a stride.
    type WorstPoints = fn(&Coefficients, u8) -> ([u8; 3], [u8; 3]);

    // ── The first of tied maxima ───────────────────────────────────────────────────────────────────────────────────

    /// With every matrix zero, OKLab is 0 and the colour comes back black, so each point's error is its largest linear
    /// channel: on the lattice of stride 255 the largest error, 1, is tied at seven points. `measure` must report the
    /// first in lattice order, for the linear error and the encoded one, as recomputed here.
    fn check_first_of_ties(at: WorstPoints) {
        let zero = Coefficients {
            m1: [[0.0; 3]; 3],
            m2: [[0.0; 3]; 3],
            m2_inv: [[0.0; 3]; 3],
            m1_inv: [[0.0; 3]; 3],
        };
        let stride = 255;
        let points = lattice(stride);
        let all: Vec<(f64, f64)> = points.iter().map(|&p| errors(&zero, p)).collect();
        let first = |f: fn(&(f64, f64)) -> f64| {
            let max = all.iter().map(f).fold(0.0, f64::max);
            let ties = all.iter().filter(|e| f(e) == max).count();
            assert!(
                ties >= 2,
                "the largest error must be tied for the order to matter"
            );
            points[all.iter().position(|e| f(e) == max).unwrap()]
        };
        let want = (first(|e| e.0), first(|e| e.1));
        let got = at(&zero, stride);
        assert!(
            got == want,
            "the worst point is not the first of the tied maxima: got {got:?}, want {want:?}"
        );
    }

    #[test]
    fn measure_first_of_ties() {
        check_first_of_ties(|k, stride| {
            let m = measure(k, stride).expect("a lattice");
            (m.linear.at, m.srgb.at)
        });
    }

    negative_control!(
        measure_first_of_ties,
        "reporting the last of the tied maxima must fail",
        expected = "not the first of the tied maxima",
        check_first_of_ties(|k, stride| {
            let points = lattice(stride);
            let all: Vec<(f64, f64)> = points.iter().map(|&p| errors(k, p)).collect();
            let last = |f: fn(&(f64, f64)) -> f64| {
                let max = all.iter().map(f).fold(0.0, f64::max);
                points[all.iter().rposition(|e| f(e) == max).unwrap()]
            };
            (last(|e| e.0), last(|e| e.1))
        })
    );
}
