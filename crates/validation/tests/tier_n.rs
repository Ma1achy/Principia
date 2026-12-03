//! Tier N's measured-tolerance machinery (`validation::harness::tier_n`), on the CPU: no adapter, no kernel build. The
//! GPU's measurements of it are `tier_n_gpu`'s, the tolerance file's rows are `tier-n-tolerances`'s; here the rules the
//! rows are written and judged by.
//!
//! **Criteria.**
//! - `tier_n_tolerance_rule`: for spreads over eleven decades the tolerance is at least the spread, at least
//!   `MIN_TOLERANCE`, and within a factor of 10 of `MARGIN` times the spread; a file whose tolerance is below its spread
//!   does not parse.
//! - `tier_n_file_round_trip`: the committed file parses, keeps a row for every backend, arm and class, and renders back
//!   to the table it parsed.
//! - `tier_n_unmeasured_is_not_passed`: a backend with no row, or a row not measured, is `NotMeasured`; a value beyond a
//!   measured row is `Fail`; one inside is `Pass`.
//! - `tier_n_error_reads_the_difference`: an arm perturbed by a known relative amount measures as that amount to 1%,
//!   and an energy's error is scaled by its terms, not by the cancelled sum.
//! - `tier_n_empty_class_fails`: a class with no sample compared, or with more than `EXCLUDED_MAX` of its samples left out,
//!   is `Fail` against a measured row whatever its (zero) error; a dropped or renamed group is a sample left out.
//! - `tier_n_trajectory_growth`: a GPU error that grows as `n³` measures a larger coefficient than one that stays at its
//!   first step's size.
//! - `tier_n_onset_rule`: a trajectory error that appears only after a pixel's onset is not in the spread; one before it is.

use kernel::occupant::State;
use validation::harness::report::Sample;
use validation::harness::tier_n::{
    decode_measures, energy64, judge, relative, tolerance_for, trajectory_measures, Chains,
    Measured, Row, Table, Verdict, ARMS, BACKENDS, CLASSES, MARGIN, MIN_TOLERANCE, ONSET, STEPS,
};
use validation::negative_control;

fn root() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn row(spread: f64, tolerance: f64, measured: bool) -> Row {
    let mut r = Row::unmeasured("vulkan-lavapipe", "f32", "decode_ic");
    r.measured = measured;
    r.spread = spread;
    r.tolerance = tolerance;
    r
}

fn rule(factor: f64) {
    for k in -12..=-1 {
        for lead in [1.0, 1.1, 2.7, 3.3, 9.9] {
            let spread = lead * 10f64.powi(k);
            let tol = tolerance_for(spread) * factor;
            let text = Table {
                rows: vec![row(spread, tol, true)],
            }
            .render();
            Table::parse(&text).unwrap_or_else(|e| panic!("{e}"));
            assert!(
                tolerance_for(spread) >= MARGIN * spread * (1.0 - 1e-9)
                    && tolerance_for(spread) <= 10.0 * MARGIN * spread.max(MIN_TOLERANCE),
                "the tolerance for {spread:e} is {:e}",
                tolerance_for(spread)
            );
        }
    }
    assert!(tolerance_for(0.0) >= MIN_TOLERANCE);
}

#[test]
fn tier_n_tolerance_rule() {
    rule(1.0);
}

negative_control!(
    tier_n_tolerance_rule,
    "a tolerance tightened to a tenth of its margin is below some spread and is refused",
    expected = "never set below the spread",
    rule(0.1)
);

fn committed() -> Table {
    let text = std::fs::read_to_string(root().join("fixtures/gates/tier_n_tolerances.toml"))
        .expect("the tolerance file");
    Table::parse(&text).unwrap_or_else(|e| panic!("{e}"))
}

fn file_round_trip(drop: bool) {
    let mut table = committed();
    if drop {
        table.rows.pop();
    }
    assert_eq!(
        table.rows.len(),
        BACKENDS.len() * ARMS.len() * CLASSES.len(),
        "the file keeps a row for every backend, arm and class"
    );
    assert_eq!(Table::parse(&table.render()), Ok(table.clone()));
    for b in BACKENDS {
        for a in ARMS {
            for c in CLASSES {
                assert!(table.row(b, a, c).is_some(), "no row for {b} {a} {c}");
            }
        }
    }
}

#[test]
fn tier_n_file_round_trip() {
    file_round_trip(false);
}

negative_control!(
    tier_n_file_round_trip,
    "a file with a row missing does not keep a row for every backend, arm and class",
    expected = "the file keeps a row for every backend, arm and class",
    file_round_trip(true)
);

fn measured(max: f64) -> Measured {
    Measured {
        arm: "f32",
        class: "decode_ic",
        samples: 1,
        excluded: 0,
        median: max,
        p99: max,
        max,
    }
}

fn verdicts(unmeasured_is_pass: bool) {
    let table = Table {
        rows: vec![row(1e-8, 1e-7, true)],
    };
    let at =
        |t: &Table, backend: &str, v: f64| judge(t, backend, "an adapter", &measured(v)).verdict;
    assert_eq!(at(&table, "vulkan-lavapipe", 5e-8), Verdict::Pass);
    assert_eq!(at(&table, "vulkan-lavapipe", 5e-7), Verdict::Fail);
    let metal = at(&table, "metal", 5e-8);
    let not_measured = Table {
        rows: vec![row(0.0, 0.0, false)],
    };
    let unmeasured_row = at(&not_measured, "vulkan-lavapipe", 0.0);
    for v in [metal, unmeasured_row] {
        assert_eq!(v, Verdict::NotMeasured);
        assert!(
            !(unmeasured_is_pass && v != Verdict::Pass),
            "a backend with no measured row was passed"
        );
    }
}

#[test]
fn tier_n_unmeasured_is_not_passed() {
    verdicts(false);
}

negative_control!(
    tier_n_unmeasured_is_not_passed,
    "a reading that takes NotMeasured for a pass is refused",
    expected = "a backend with no measured row was passed",
    verdicts(true)
);

fn sample(m: [f64; 3], r: [f64; 6], p: [f64; 6]) -> Sample {
    Sample {
        reals: vec![("m", m.to_vec()), ("r", r.to_vec()), ("p", p.to_vec())],
        words: vec![("degenerate tag", 0)],
    }
}

fn perturbed(by: f64) -> (Vec<Sample>, Vec<Sample>) {
    let want = sample(
        [0.2, 0.3, 0.5],
        [1.0, 2.0, -1.0, 0.5, 0.25, -0.75],
        [0.5, -0.5, 0.25, 0.25, -0.75, 0.25],
    );
    let mut got = want.clone();
    got.reals[1].1[1] *= 1.0 + by;
    (vec![got], vec![want])
}

fn error_reads_the_difference(by: f64, claimed: f64) {
    let (got, want) = perturbed(by);
    let m = decode_measures("f32", &got, &want);
    let ic = m.iter().find(|m| m.class == "decode_ic").expect("a class");
    // The perturbed component is 2.0 of the group's largest, 2.0: the error is `by`.
    assert!(
        (ic.max / claimed - 1.0).abs() < 0.01,
        "the measured error {:e} is not the perturbation {claimed:e}",
        ic.max
    );
    assert_eq!(ic.samples + ic.excluded, 1);
}

#[test]
fn tier_n_error_reads_the_difference() {
    error_reads_the_difference(1e-4, 1e-4);
    // A cancelled energy is scaled by its terms.
    let m = [1.0; 3];
    let r = [[1.0, 0.0], [-1.0, 0.0], [0.0, 1.0]];
    let p = [[0.0, 0.5], [0.0, -0.5], [0.0, 0.0]];
    let (h, scale) = energy64(&m, &r, &p);
    assert!(
        scale > h.abs(),
        "the terms' sum {scale} is the scale, not |H| = {}",
        h.abs()
    );
    assert!((relative(&[1.0 + 1e-6], &[1.0]) / 1e-6 - 1.0).abs() < 1e-6);
}

negative_control!(
    tier_n_error_reads_the_difference,
    "a perturbation of 1e-4 claimed to be 1e-3 is not the measured error",
    expected = "is not the perturbation",
    error_reads_the_difference(1e-4, 1e-3)
);

/// Chains of `pixels` states over `STEPS` steps: the f64 chain stays at the start, the f32 chain parts from it by
/// `ONSET`·2 from step `onset`, and the GPU chain by `gpu_error` (relative) from step `gpu_at`.
fn chains(onset: usize, gpu_at: usize, gpu_error: f64) -> Chains {
    let start = State::<f32> {
        m: [0.2, 0.3, 0.5],
        r: [[1.0, 0.0], [-1.0, 0.5], [0.0, 1.0]],
        p: [[0.5, 0.5], [0.25, -0.5], [-0.75, 0.0]],
    };
    let wide = |s: &State<f32>| State::<f64> {
        m: s.m.map(f64::from),
        r: s.r.map(|v| v.map(f64::from)),
        p: s.p.map(|v| v.map(f64::from)),
    };
    let moved = |s: &State<f32>, by: f64| {
        let mut t = *s;
        t.r[0][0] = (f64::from(t.r[0][0]) * (1.0 + by)) as f32;
        t
    };
    let (mut gpu, mut f32s, mut f64s) = (vec![], vec![], vec![]);
    for n in 0..=STEPS {
        f64s.push(vec![wide(&start)]);
        f32s.push(vec![moved(
            &start,
            if n >= onset { 2.0 * ONSET } else { 0.0 },
        )]);
        gpu.push(vec![moved(
            &start,
            if n >= gpu_at { gpu_error } else { 0.0 },
        )]);
    }
    Chains { gpu, f32s, f64s }
}

fn onset_rule(gpu_at: usize) -> f64 {
    // The CPU's chains part at step 6: the window is steps 1 to 5. A GPU error of 1e-4 from `gpu_at` counts if it is
    // inside the window, at 1e-4 over that step squared.
    let [f32m, f64m] = trajectory_measures(&chains(6, gpu_at, 1e-4));
    assert_eq!(
        f32m.max, f64m.max,
        "the GPU is read against both arms alike here"
    );
    f32m.max
}

#[test]
fn tier_n_onset_rule() {
    let after = onset_rule(9);
    assert_eq!(
        after, 0.0,
        "an error after the onset entered the spread: {after:e}"
    );
    let inside = onset_rule(3);
    // The first step of the error is step 3: 1e-4 over 3² (to the group's scale, which the error is a fraction of).
    assert!(inside > 0.0, "an error inside the window was not measured");
}

negative_control!(
    tier_n_onset_rule,
    "an error inside the window is in the spread: the same error read after the onset is not",
    expected = "an error after the onset entered the spread",
    {
        let inside = onset_rule(3);
        assert_eq!(
            inside, 0.0,
            "an error after the onset entered the spread: {inside:e}"
        );
    }
);

/// `judge` on a class of `samples` compared and `excluded` left out, read as a pass or a failure; `expect_pass` is what
/// the caller says it should be.
fn empty_class(samples: usize, excluded: usize, expect_pass: bool) {
    let table = Table {
        rows: vec![row(1e-8, 1e-7, true)],
    };
    let m = Measured {
        samples,
        excluded,
        ..measured(0.0)
    };
    let v = judge(&table, "vulkan-lavapipe", "an adapter", &m).verdict;
    assert_eq!(
        v == Verdict::Pass,
        expect_pass,
        "{samples} compared, {excluded} left out: the judge gave {v:?}"
    );
}

#[test]
fn tier_n_empty_class_fails() {
    empty_class(0, 512, false);
    empty_class(100, 2, false);
    empty_class(100, 0, true);
    // A group the GPU's sample lacks is left out, not read as a match.
    let (mut got, want) = perturbed(0.0);
    got[0].reals.retain(|g| g.0 != "r");
    let m = decode_measures("f32", &got, &want);
    let ic = m.iter().find(|m| m.class == "decode_ic").expect("a class");
    assert_eq!((ic.samples, ic.excluded), (0, 1));
}

negative_control!(
    tier_n_empty_class_fails,
    "a class with nothing compared, expected to pass, is not passed by the judge",
    expected = "the judge gave Fail",
    empty_class(0, 512, true)
);

fn trajectory_coefficient(cubic: bool) -> f64 {
    let [m, _] = trajectory_measures(&grown(cubic));
    m.max
}

/// Chains whose f32 and f64 CPU arms never part, and whose GPU error after `n` steps is `1e-6 · n³` (`cubic`) or
/// `1e-6` throughout.
fn grown(cubic: bool) -> Chains {
    let mut c = chains(STEPS + 1, STEPS + 1, 0.0);
    for n in 1..=STEPS {
        let by = if cubic {
            1e-6 * (n * n * n) as f64
        } else {
            1e-6
        };
        let mut s = c.f64s[n][0];
        s.r[0][0] *= 1.0 + by;
        c.gpu[n][0] = State::<f32> {
            m: s.m.map(|v| v as f32),
            r: s.r.map(|v| v.map(|w| w as f32)),
            p: s.p.map(|v| v.map(|w| w as f32)),
        };
    }
    c
}

#[test]
fn tier_n_trajectory_growth() {
    let (grows, flat) = (trajectory_coefficient(true), trajectory_coefficient(false));
    assert!(
        grows > 5.0 * flat,
        "growth {grows:e} is not seen against {flat:e}"
    );
}

negative_control!(
    tier_n_trajectory_growth,
    "an error that stays at its first step's size is not growth",
    expected = "is not seen against",
    {
        let flat = trajectory_coefficient(false);
        assert!(
            flat > 5.0 * flat,
            "growth {flat:e} is not seen against {flat:e}"
        );
    }
);
