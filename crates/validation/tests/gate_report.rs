//! The gate report (REQ-VAL-002, REQ-VAL-168; philosophy §4.6; R-258): a report missing its scatter, region-count or
//! negative-results section is refused; a conclusion from fewer regions than the gate declares is flagged, and so is
//! one from an unrecorded count. And `gate.json`'s threshold is refused unless it names a requirement (R-71).

#[path = "support/scratch.rs"]
mod scratch;

use std::path::PathBuf;

use validation::gate::{
    GateConfig, GateReport, Minimum, RegionCount, Regions, Status, Threshold, Verdict,
};

/// A threshold of 0.1, provisional against REQ-VAL-135 under R-171.
fn threshold() -> Threshold {
    Threshold {
        value: 0.1,
        requirement: "REQ-VAL-135".to_owned(),
        status: Status::Provisional,
        ruling: Some("R-171".to_owned()),
    }
}

/// A complete report: `count` regions seen against a declared minimum of `minimum`.
fn report(count: RegionCount, minimum: Minimum) -> GateReport {
    GateReport {
        gate: "convergence".to_owned(),
        input: "complete.json".to_owned(),
        description: "a complete report".to_owned(),
        verdict: Verdict::Pass,
        threshold: threshold(),
        scatter: vec!["r_k, a: 0.0667, 0.0188, 0.0046".to_owned()],
        regions: Some(Regions { count, minimum }),
        negative_results: vec!["a: largest relative step r = 0.0667".to_owned()],
    }
}

fn declared(value: u32) -> Minimum {
    Minimum::Declared {
        value,
        requirement: "REQ-VAL-168".to_owned(),
    }
}

/// A complete report with `section` emptied or removed.
fn without(section: &str) -> GateReport {
    let mut r = report(RegionCount::Recorded(5), declared(5));
    match section {
        "scatter" => r.scatter.clear(),
        "region count" => r.regions = None,
        "negative results" => r.negative_results = vec!["  ".to_owned()],
        "none" => {}
        other => panic!("no section `{other}`"),
    }
    r
}

/// `report` is refused, by the check and by each writer, naming `section`.
fn check_refused(report: &GateReport, section: &str) {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("gate_report_refused");
    for (what, result) in [
        ("check", report.check().map(|_| ())),
        ("markdown", report.markdown().map(|_| ())),
        ("json", report.json().map(|_| ())),
        ("write", report.write(&dir).map(|_| ())),
    ] {
        let message = result.expect_err(&format!(
            "the report without {section} was not refused by {what}"
        ));
        assert!(
            message.contains(section),
            "{what}'s refusal does not name {section}: {message}"
        );
    }
}

#[test]
fn gate_report_refuses_missing_scatter() {
    check_refused(&without("scatter"), "scatter");
}

validation::negative_control!(
    gate_report_refuses_missing_scatter,
    "a complete report, required to be refused",
    expected = "was not refused",
    check_refused(&without("none"), "scatter")
);

#[test]
fn gate_report_refuses_missing_region_count() {
    check_refused(&without("region count"), "region count");
}

validation::negative_control!(
    gate_report_refuses_missing_region_count,
    "a complete report, required to be refused",
    expected = "was not refused",
    check_refused(&without("none"), "region count")
);

#[test]
fn gate_report_refuses_empty_negative_results() {
    check_refused(&without("negative results"), "negative results");
}

validation::negative_control!(
    gate_report_refuses_empty_negative_results,
    "a complete report, required to be refused",
    expected = "was not refused",
    check_refused(&without("none"), "negative results")
);

/// `report`'s conclusion is flagged with a flag containing `flag`, in its flags, its markdown and its JSON.
fn check_flagged(report: &GateReport, flag: &str) {
    let flags = report.flags().expect("a complete report");
    assert!(
        flags.iter().any(|f| f.contains(flag)),
        "the conclusion was not flagged `{flag}`: {flags:?}"
    );
    assert!(
        report.markdown().unwrap().contains(flag),
        "the markdown omits the flag `{flag}`"
    );
    assert!(
        report.json().unwrap().contains(flag),
        "the JSON omits the flag `{flag}`"
    );
}

#[test]
fn gate_report_flags_fewer_regions_than_declared() {
    check_flagged(
        &report(RegionCount::Recorded(2), declared(5)),
        "conclusion drawn from 2 region(s), fewer than the 5 the gate declares",
    );
}

validation::negative_control!(
    gate_report_flags_fewer_regions_than_declared,
    "exactly the declared number of regions, required to be flagged as too few",
    expected = "the conclusion was not flagged",
    check_flagged(
        &report(RegionCount::Recorded(5), declared(5)),
        "fewer than the"
    )
);

#[test]
fn gate_report_flags_an_unrecorded_count() {
    check_flagged(
        &report(RegionCount::NotRecorded { series: 1 }, declared(1)),
        "conclusion drawn from an unrecorded region count: flagged as one from too few regions",
    );
}

validation::negative_control!(
    gate_report_flags_an_unrecorded_count,
    "a recorded count meeting its minimum, required to be flagged as unrecorded",
    expected = "the conclusion was not flagged",
    check_flagged(
        &report(RegionCount::Recorded(1), declared(1)),
        "unrecorded region count"
    )
);

/// `report` has no flag at all.
fn check_not_flagged(report: &GateReport) {
    let flags = report.flags().expect("a complete report");
    assert!(
        flags.is_empty(),
        "a conclusion meeting its minimum was flagged: {flags:?}"
    );
}

#[test]
fn gate_report_does_not_flag_enough_regions() {
    check_not_flagged(&report(RegionCount::Recorded(6), declared(5)));
}

validation::negative_control!(
    gate_report_does_not_flag_enough_regions,
    "fewer regions than declared, required to pass unflagged",
    expected = "a conclusion meeting its minimum was flagged",
    check_not_flagged(&report(RegionCount::Recorded(4), declared(5)))
);

/// The region section, with a minimum not yet calibrated, prints the count seen and "minimum not yet calibrated".
fn check_uncalibrated(report: &GateReport) {
    let md = report.markdown().expect("a complete report");
    assert!(
        md.contains("region count: 3"),
        "the count seen is not printed:\n{md}"
    );
    assert!(
        md.contains("minimum not yet calibrated (REQ-VAL-168)"),
        "the minimum is not marked not yet calibrated:\n{md}"
    );
}

#[test]
fn gate_report_marks_the_minimum_not_yet_calibrated() {
    check_uncalibrated(&report(
        RegionCount::Recorded(3),
        Minimum::NotCalibrated {
            requirement: "REQ-VAL-168".to_owned(),
        },
    ));
}

validation::negative_control!(
    gate_report_marks_the_minimum_not_yet_calibrated,
    "a declared minimum, required to read as not yet calibrated",
    expected = "the minimum is not marked not yet calibrated",
    check_uncalibrated(&report(RegionCount::Recorded(3), declared(3)))
);

/// A `gate.json` whose threshold names `requirement`, with `status`.
fn gate_json(requirement: &str, status: &str) -> String {
    format!(
        r#"{{"gate": "convergence", "inputs": ["a.json"],
            "threshold": {{"value": 0.1, "requirement": "{requirement}", "status": "{status}", "ruling": "R-171"}},
            "min_regions": {{"value": null, "requirement": "REQ-VAL-168"}}}}"#
    )
}

/// `text` is refused, the refusal containing `why`.
fn check_config_refused(text: &str, why: &str) {
    let message = GateConfig::parse(text)
        .map(|_| ())
        .expect_err("the gate.json was not refused");
    assert!(
        message.contains(why),
        "the refusal does not say `{why}`: {message}"
    );
}

#[test]
fn gate_config_refuses_a_threshold_naming_no_requirement() {
    check_config_refused(&gate_json("", "provisional"), "names no source requirement");
    let bare = r#"{"gate": "convergence", "inputs": ["a.json"], "threshold": {"value": 0.1, "status": "confirmed"},
                   "min_regions": {"value": null, "requirement": "REQ-VAL-168"}}"#;
    check_config_refused(bare, "names no source requirement");
}

validation::negative_control!(
    gate_config_refuses_a_threshold_naming_no_requirement,
    "a threshold naming its calibration requirement, required to be refused",
    expected = "the gate.json was not refused",
    check_config_refused(
        &gate_json("REQ-VAL-135", "provisional"),
        "names no requirement"
    )
);

#[test]
fn gate_config_refuses_a_provisional_threshold_naming_no_ruling() {
    check_config_refused(&without_ruling("provisional"), "names no ruling");
}

validation::negative_control!(
    gate_config_refuses_a_provisional_threshold_naming_no_ruling,
    "a confirmed threshold naming no ruling, required to be refused",
    expected = "the gate.json was not refused",
    check_config_refused(&without_ruling("confirmed"), "names no ruling")
);

/// A `gate.json` whose threshold names its source and `status`, and no ruling.
fn without_ruling(status: &str) -> String {
    format!(
        r#"{{"gate": "convergence", "inputs": ["a.json"],
            "threshold": {{"value": 0.1, "requirement": "REQ-VAL-135", "status": "{status}"}},
            "min_regions": {{"value": null, "requirement": "REQ-VAL-168"}}}}"#
    )
}

/// `text` parses, its threshold reading "0.1, provisional (REQ-VAL-135, R-171)".
fn check_config_accepted(text: &str) {
    let config = GateConfig::parse(text).unwrap_or_else(|e| panic!("gate.json refused: {e}"));
    assert_eq!(
        config.threshold.describe(),
        "0.1, provisional (REQ-VAL-135, R-171)"
    );
}

#[test]
fn gate_config_accepts_a_provisional_threshold_on_its_calibration() {
    check_config_accepted(&gate_json("REQ-VAL-135", "provisional"));
}

validation::negative_control!(
    gate_config_accepts_a_provisional_threshold_on_its_calibration,
    "a threshold naming no requirement, required to be accepted",
    expected = "gate.json refused",
    check_config_accepted(&gate_json("", "provisional"))
);

/// The gate runner's verdicts, thresholds and written reports, through the `gate` binary.
mod gate_verdicts {
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::process::Command;

    use serde_json::{json, Value};
    use validation::convergence::{ConvergenceGate, Input};
    use validation::gate::{GateConfig, GateReport, Minimum, RegionCount, Regions, Verdict};
    use validation::negative_control;

    // ---------------------------------------------------------------------------------------------------------------
    // Shared helpers
    // ---------------------------------------------------------------------------------------------------------------

    /// The workspace root.
    fn ws() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
    }

    /// The checked-in convergence gate's configuration, parsed and checked.
    fn real_config() -> GateConfig {
        let text = fs::read_to_string(ws().join("fixtures/gates/convergence/gate.json")).unwrap();
        let config = GateConfig::parse(&text).expect("the checked-in gate.json is refused");
        // The task and R-171 fix M0's threshold at 0.1, provisional against REQ-VAL-135; the boundary cases below are
        // built on that value.
        assert_eq!(
            config.threshold.value, 0.1,
            "the M0 threshold is not R-171's 0.1"
        );
        assert_eq!(config.threshold.requirement, "REQ-VAL-135");
        config
    }

    /// A single-series input at `strides` with `values`, its region count "not recorded".
    fn input(strides: &[u32], values: &[f64]) -> Input {
        serde_json::from_value(json!({
            "description": "qa",
            "strides": strides,
            "series": [{ "label": "q", "values": values }],
            "region_count": "not recorded"
        }))
        .unwrap()
    }

    /// The gate, at the checked-in threshold, gives `want` on `values` at strides 32, 4, 1, 0.
    fn check_verdict(values: &[f64], want: Verdict) {
        let report =
            ConvergenceGate::judge(&real_config(), "qa.json", &input(&[32, 4, 1, 0], values))
                .unwrap_or_else(|e| panic!("the gate refused {values:?}: {e}"));
        assert_eq!(
            report.verdict, want,
            "the gate gave {:?} on {values:?}, not {want:?}",
            report.verdict
        );
    }

    /// A sandbox copy of the workspace's convergence gate under `CARGO_TARGET_TMPDIR`,
    /// named `case`; `edit` may rewrite each fixture file (by file name) before it is written.
    fn sandbox(case: &str, edit: impl Fn(&str, &mut Value)) -> PathBuf {
        let root = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
            .join("qa_m0_05")
            .join(case);
        let _ = fs::remove_dir_all(&root);
        let to = root.join("fixtures/gates/convergence");
        fs::create_dir_all(&to).unwrap();
        for entry in fs::read_dir(ws().join("fixtures/gates/convergence")).unwrap() {
            let path = entry.unwrap().path();
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            let mut value: Value =
                serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
            edit(&name, &mut value);
            fs::write(
                to.join(&name),
                serde_json::to_string_pretty(&value).unwrap(),
            )
            .unwrap();
        }
        root
    }

    /// Runs the `gate` binary (what `cargo xtask gate` runs) with `--root <root> <what>`, reports going under
    /// `<out>/gates`; returns whether it succeeded, and its stdout and stderr together.
    fn run_gate(root: &Path, what: &str, out: &Path) -> (bool, String) {
        let o = Command::new(env!("CARGO_BIN_EXE_gate"))
            .arg("--root")
            .arg(root)
            .arg(what)
            .env("CARGO_TARGET_DIR", out)
            .output()
            .unwrap();
        let text = format!(
            "{}{}",
            String::from_utf8_lossy(&o.stdout),
            String::from_utf8_lossy(&o.stderr)
        );
        (o.status.success(), text)
    }

    /// A fresh output directory for `case`.
    fn out_dir(case: &str) -> PathBuf {
        let out = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
            .join("qa_m0_05_out")
            .join(case);
        let _ = fs::remove_dir_all(&out);
        out
    }

    /// The JSON report the binary wrote for input `stem`.
    fn json_report(out: &Path, stem: &str) -> Value {
        let path = out.join("gates/convergence").join(format!("{stem}.json"));
        let text = fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("no report {}: {e}", path.display()));
        serde_json::from_str(&text).unwrap()
    }

    /// The markdown report the binary wrote for input `stem`.
    fn md_report(out: &Path, stem: &str) -> String {
        let path = out.join("gates/convergence").join(format!("{stem}.md"));
        fs::read_to_string(&path).unwrap_or_else(|e| panic!("no report {}: {e}", path.display()))
    }

    // ---------------------------------------------------------------------------------------------------------------
    // REQ-VAL-004 — the R-171 pass rule, at its edges
    // ---------------------------------------------------------------------------------------------------------------

    /// r = 1/32, 1/32, 1/64 exactly (binary-exact arithmetic): r does not *strictly* decrease, though the finest r is
    /// far below 0.1. R-171: "pass iff r_k is strictly decreasing".
    const EQUAL_STEPS: [f64; 4] = [64.0, 66.0, 68.0625, 69.1259765625];
    /// r = 1/32, 1/64, 1/128 exactly: strictly decreasing, finest below 0.1.
    const HALVING_STEPS: [f64; 4] = [64.0, 66.0, 67.03125, 67.554931640625];

    #[test]
    fn equal_steps_are_not_strictly_decreasing() {
        check_verdict(&EQUAL_STEPS, Verdict::Fail);
    }

    negative_control!(
        equal_steps_are_not_strictly_decreasing,
        "a strictly halving r (1/32, 1/64, 1/128), required to fail",
        expected = "the gate gave Pass",
        check_verdict(&HALVING_STEPS, Verdict::Fail)
    );

    #[test]
    fn strictly_halving_steps_pass() {
        check_verdict(&HALVING_STEPS, Verdict::Pass);
    }

    negative_control!(
        strictly_halving_steps_pass,
        "equal steps (1/32, 1/32, 1/64), required to pass",
        expected = "the gate gave Fail",
        check_verdict(&EQUAL_STEPS, Verdict::Pass)
    );

    /// r = 1, 0.25, then exactly 1/10 == 0.1 in f64: the finest r equals the threshold. R-171: "the finest r_k below the
    /// threshold" — equal is not below.
    const FINEST_AT_THRESHOLD: [f64; 4] = [4.0, 8.0, 10.0, 11.0];
    /// The same, finest r = 0.099: below.
    const FINEST_UNDER_THRESHOLD: [f64; 4] = [4.0, 8.0, 10.0, 10.99];

    #[test]
    fn finest_step_equal_to_threshold_fails() {
        assert_eq!(
            (11.0f64 - 10.0) / 10.0,
            0.1,
            "the boundary case is not exactly 0.1"
        );
        check_verdict(&FINEST_AT_THRESHOLD, Verdict::Fail);
    }

    negative_control!(
        finest_step_equal_to_threshold_fails,
        "the finest r at 0.099, under the threshold, required to fail",
        expected = "the gate gave Pass",
        check_verdict(&FINEST_UNDER_THRESHOLD, Verdict::Fail)
    );

    #[test]
    fn finest_step_under_threshold_passes() {
        check_verdict(&FINEST_UNDER_THRESHOLD, Verdict::Pass);
    }

    negative_control!(
        finest_step_under_threshold_passes,
        "the finest r at exactly the threshold, required to pass",
        expected = "the gate gave Fail",
        check_verdict(&FINEST_AT_THRESHOLD, Verdict::Pass)
    );

    /// REQ-VAL-004's statement: "a quantity whose largest relative step is at the finest sampling must not be reported as
    /// converged". r = 0.05, 0.02, 0.06: every r is below 0.1, the largest is at the finest step.
    const LARGEST_AT_FINEST: [f64; 4] = [1.0, 1.05, 1.071, 1.13526];
    /// r = 0.05, 0.02, 0.01.
    const SHRINKING_SMALL: [f64; 4] = [1.0, 1.05, 1.071, 1.08171];

    #[test]
    fn largest_step_at_finest_is_not_converged() {
        check_verdict(&LARGEST_AT_FINEST, Verdict::Fail);
        check_verdict(&SHRINKING_SMALL, Verdict::Pass);
    }

    negative_control!(
        largest_step_at_finest_is_not_converged,
        "a sequence whose finest step is its smallest, required to fail",
        expected = "the gate gave Pass",
        check_verdict(&SHRINKING_SMALL, Verdict::Fail)
    );

    /// r_k divides by |x_{k−1}| (R-171): a negative aggregate converging in magnitude has the same r as its mirror and
    /// passes. Without the absolute value every r would be negative, and r would be increasing.
    const NEGATIVE_CONVERGING: [f64; 4] = [-0.3000, -0.3200, -0.3260, -0.3275];
    /// The pitfalls §3 record, negated.
    const NEGATIVE_PITFALL: [f64; 4] = [-0.2153, -0.4423, -0.5494, -0.0947];

    #[test]
    fn negative_values_use_the_magnitude() {
        check_verdict(&NEGATIVE_CONVERGING, Verdict::Pass);
        check_verdict(&NEGATIVE_PITFALL, Verdict::Fail);
    }

    negative_control!(
        negative_values_use_the_magnitude,
        "the negated pitfalls record, required to pass",
        expected = "the gate gave Fail",
        check_verdict(&NEGATIVE_PITFALL, Verdict::Pass)
    );

    /// The rule is on r, not on x: x may overshoot and come back while r strictly shrinks (r = 0.5, 0.2, 0.025).
    const OSCILLATING_CONVERGING: [f64; 4] = [1.0, 1.5, 1.2, 1.23];
    /// x overshooting with r = 0.5, 0.2, 0.25.
    const OSCILLATING_NOT: [f64; 4] = [1.0, 1.5, 1.2, 1.5];

    #[test]
    fn rule_is_on_r_not_on_x() {
        check_verdict(&OSCILLATING_CONVERGING, Verdict::Pass);
        check_verdict(&OSCILLATING_NOT, Verdict::Fail);
    }

    negative_control!(
        rule_is_on_r_not_on_x,
        "an oscillation whose finest r (0.25) exceeds the one before, required to pass",
        expected = "the gate gave Fail",
        check_verdict(&OSCILLATING_NOT, Verdict::Pass)
    );

    /// Each of `cases` (strides) is refused by the gate, not judged.
    fn check_refused_orders(cases: &[&[u32]]) {
        for strides in cases {
            let values: Vec<f64> = (0..strides.len())
                .map(|k| 1.0 + 0.1 / (k as f64 + 1.0))
                .collect();
            let got = ConvergenceGate::judge(&real_config(), "qa.json", &input(strides, &values));
            assert!(got.is_err(), "strides {strides:?} were not refused");
        }
    }

    #[test]
    fn orders_other_than_coarse_to_fine_are_refused() {
        check_refused_orders(&[
            &[0, 1, 4, 32],    // fine → coarse
            &[4, 32, 1, 0],    // one pair swapped
            &[32, 4, 0, 1],    // 0 not last
            &[32, 4, 1],       // no unstrided sample (0 last, deliverables)
            &[32, 4, 4, 0],    // a repeated stride is not strictly decreasing
            &[32, 4, 1, 0, 0], // a repeated 0
        ]);
    }

    negative_control!(
        orders_other_than_coarse_to_fine_are_refused,
        "R-171's own order, strides 32, 4, 1, 0, required to be refused",
        expected = "were not refused",
        check_refused_orders(&[&[32, 4, 1, 0]])
    );

    /// Strides strictly decreasing with 0 last are coarse → fine whatever the strides are (deliverables: "strides
    /// strictly decreasing, 0 last").
    fn check_accepted_order(strides: &[u32]) {
        let values = [0.3000, 0.3200, 0.3260, 0.3275];
        let got = ConvergenceGate::judge(&real_config(), "qa.json", &input(strides, &values));
        assert!(
            got.is_ok(),
            "strides {strides:?} were refused: {:?}",
            got.err()
        );
    }

    #[test]
    fn any_strictly_decreasing_order_ending_at_zero_is_judged() {
        check_accepted_order(&[16, 8, 2, 0]);
        check_accepted_order(&[32, 4, 1, 0]);
    }

    negative_control!(
        any_strictly_decreasing_order_ending_at_zero_is_judged,
        "strides 16, 8, 2, 1 (no 0), required to be judged",
        expected = "were refused",
        check_accepted_order(&[16, 8, 2, 1])
    );

    // ---------------------------------------------------------------------------------------------------------------
    // REQ-VAL-004 / REQ-VAL-168 / PIT-3 — the runner end to end, on the checked-in fixtures
    // ---------------------------------------------------------------------------------------------------------------

    /// The binary on `root`: the pitfalls record fails, the converging fixture passes, the wrong-order fixture is refused
    /// and writes no report; each report names the threshold as "provisional (REQ-VAL-135, R-171)"; the output prints
    /// the region count seen and "minimum not yet calibrated" (REQ-VAL-168).
    fn check_end_to_end(root: &Path, out: &Path) {
        let (ok, text) = run_gate(root, "convergence", out);
        assert!(ok, "the gate run failed:\n{text}");
        assert_eq!(
            json_report(out, "pitfall_escape_fraction")["verdict"],
            "fail",
            "the pitfalls §3 record is not reported as a fail:\n{text}"
        );
        assert_eq!(
            json_report(out, "converging")["verdict"],
            "pass",
            "converging.json did not pass:\n{text}"
        );
        assert!(
            !out.join("gates/convergence/wrong_order.json").exists(),
            "the wrong-order fixture was judged, not refused"
        );
        let refused_line = text
            .lines()
            .find(|l| l.contains("wrong_order.json"))
            .unwrap_or_else(|| panic!("wrong_order.json is not named:\n{text}"));
        assert!(
            refused_line.to_lowercase().contains("refused"),
            "{refused_line}"
        );
        assert!(
            text.contains("provisional (REQ-VAL-135, R-171)"),
            "no provisional threshold:\n{text}"
        );
        assert!(
            text.contains("minimum not yet calibrated"),
            "no uncalibrated minimum:\n{text}"
        );
        for stem in ["pitfall_escape_fraction", "converging"] {
            let md = md_report(out, stem);
            assert!(
                md.contains("provisional (REQ-VAL-135, R-171)"),
                "{stem}.md:\n{md}"
            );
            assert!(
                md.contains("not recorded"),
                "{stem}.md does not show the count as not recorded:\n{md}"
            );
            assert!(
                md.contains("minimum not yet calibrated"),
                "{stem}.md:\n{md}"
            );
        }
    }

    #[test]
    fn binary_on_the_checked_in_fixtures() {
        check_end_to_end(&ws(), &out_dir("checked_in"));
    }

    negative_control!(
        binary_on_the_checked_in_fixtures,
        "the pitfalls fixture's values replaced by a converging sequence (and expected to pass)",
        expected = "the pitfalls §3 record is not reported as a fail",
        check_end_to_end(
            &sandbox("ctl_end_to_end", |name, v| {
                if name == "pitfall_escape_fraction.json" {
                    v["series"][0]["values"] = json!([0.3000, 0.3200, 0.3260, 0.3275]);
                    v["expected"] = json!("pass");
                }
            }),
            &out_dir("ctl_end_to_end")
        )
    );

    /// The checked-in convergence fixtures record their region count as "not recorded" (R-258 (2)), and `gate.json`
    /// declares its region minimum against the calibration requirement REQ-VAL-168 with no value yet (R-258 (1)).
    fn check_fixture_counts(dir: &Path) {
        for name in ["pitfall_escape_fraction.json", "converging.json"] {
            let v: Value =
                serde_json::from_str(&fs::read_to_string(dir.join(name)).unwrap()).unwrap();
            assert_eq!(
                v["region_count"], "not recorded",
                "{name} does not record its count as \"not recorded\""
            );
        }
        let gate: Value =
            serde_json::from_str(&fs::read_to_string(dir.join("gate.json")).unwrap()).unwrap();
        assert_eq!(gate["min_regions"]["requirement"], "REQ-VAL-168");
        assert!(
            gate["min_regions"]["value"].is_null(),
            "a region minimum is declared before calibration"
        );
    }

    #[test]
    fn fixtures_record_their_count_as_not_recorded() {
        check_fixture_counts(&ws().join("fixtures/gates/convergence"));
    }

    negative_control!(
        fixtures_record_their_count_as_not_recorded,
        "a sandbox copy whose converging fixture records a count of 1",
        expected = "does not record its count",
        check_fixture_counts(
            &sandbox("ctl_counts", |name, v| if name == "converging.json" {
                v["region_count"] = json!(1);
            })
            .join("fixtures/gates/convergence")
        )
    );

    /// With a declared minimum of 1 (sandbox): the converging fixture, recorded as 1 region, is not flagged; the pitfalls
    /// fixture, one series but its count "not recorded", is flagged all the same — "a conclusion drawn from an unrecorded
    /// count is flagged like one from too few regions" (R-258 (2)), even when the series seen would meet the minimum.
    fn check_unrecorded_flagged(root: &Path, out: &Path) {
        let (_, text) = run_gate(root, "convergence", out);
        let flags = |stem: &str| {
            json_report(out, stem)["flags"]
                .as_array()
                .cloned()
                .unwrap_or_default()
        };
        assert!(
            flags("converging").is_empty(),
            "1 region against a minimum of 1 is flagged:\n{text}"
        );
        assert!(
            !flags("pitfall_escape_fraction").is_empty(),
            "a conclusion from an unrecorded count is not flagged:\n{text}"
        );
        let md = md_report(out, "pitfall_escape_fraction");
        assert!(md.contains("not recorded"), "{md}");
    }

    /// A sandbox with a declared minimum of 1, the converging fixture recorded as 1 region, and the pitfalls fixture's
    /// count `pitfall_count`.
    fn min_one_sandbox(case: &str, pitfall_count: Value) -> PathBuf {
        sandbox(case, move |name, v| match name {
            "gate.json" => v["min_regions"]["value"] = json!(1),
            "converging.json" => v["region_count"] = json!(1),
            "pitfall_escape_fraction.json" => v["region_count"] = pitfall_count.clone(),
            _ => {}
        })
    }

    #[test]
    fn unrecorded_count_is_flagged_like_too_few() {
        check_unrecorded_flagged(
            &min_one_sandbox("unrecorded", json!("not recorded")),
            &out_dir("unrecorded"),
        );
    }

    negative_control!(
        unrecorded_count_is_flagged_like_too_few,
        "the pitfalls fixture recording a count of 1, required to be flagged",
        expected = "a conclusion from an unrecorded count is not flagged",
        check_unrecorded_flagged(
            &min_one_sandbox("ctl_unrecorded", json!(1)),
            &out_dir("ctl_unrecorded")
        )
    );

    /// Each edit of `gate.json`'s threshold in `edits` is refused by the binary (nonzero exit, no report written):
    /// "the runner refuses a numeric threshold that names no requirement or calibration requirement".
    fn check_threshold_refused(edits: &[(&str, Value)]) {
        for (case, threshold) in edits {
            let t = threshold.clone();
            let root = sandbox(case, move |name, v| {
                if name == "gate.json" {
                    v["threshold"] = t.clone();
                }
            });
            let out = out_dir(case);
            let (ok, text) = run_gate(&root, "convergence", &out);
            assert!(
                !ok,
                "{case}: the threshold {threshold} was not refused:\n{text}"
            );
            assert!(
                !out.join("gates/convergence/converging.json").exists(),
                "{case}: a report was written"
            );
        }
    }

    #[test]
    fn threshold_naming_no_requirement_is_refused() {
        check_threshold_refused(&[
            (
                "t_none",
                json!({ "value": 0.1, "status": "provisional", "ruling": "R-171" }),
            ),
            (
                "t_blank",
                json!({ "value": 0.1, "requirement": "", "status": "provisional", "ruling": "R-171" }),
            ),
        ]);
    }

    negative_control!(
        threshold_naming_no_requirement_is_refused,
        "the checked-in threshold (0.1 against REQ-VAL-135), required to be refused",
        expected = "was not refused",
        check_threshold_refused(&[(
            "ctl_t_ok",
            json!({ "value": 0.1, "requirement": "REQ-VAL-135", "status": "provisional", "ruling": "R-171" })
        )])
    );

    /// An unknown gate name is refused; `--list` names the convergence gate and writes no report.
    fn check_names(name: &str) {
        let out = out_dir(&format!("names_{name}"));
        let (ok, text) = run_gate(&ws(), name, &out);
        assert!(!ok, "the unknown gate `{name}` was not refused:\n{text}");
        let out = out_dir(&format!("names_list_{name}"));
        let (ok, text) = run_gate(&ws(), "--list", &out);
        assert!(ok && text.contains("convergence"), "--list:\n{text}");
        assert!(!out.join("gates").exists(), "--list wrote a report");
    }

    #[test]
    fn unknown_gate_is_refused() {
        check_names("no_such_gate");
    }

    negative_control!(
        unknown_gate_is_refused,
        "the registered gate `convergence`, required to be refused",
        expected = "was not refused",
        check_names("convergence")
    );

    // ---------------------------------------------------------------------------------------------------------------
    // REQ-VAL-002 — the report's sections and the region flag
    // ---------------------------------------------------------------------------------------------------------------

    /// A complete report; `f` may strip it.
    fn report(f: impl FnOnce(&mut GateReport)) -> GateReport {
        let mut r = GateReport {
            gate: "convergence".into(),
            input: "qa.json".into(),
            description: "qa".into(),
            verdict: Verdict::Pass,
            threshold: real_config().threshold,
            scatter: vec!["r_k, q: 0.0667, 0.0188, 0.0046".into()],
            regions: Some(Regions {
                count: RegionCount::Recorded(4),
                minimum: Minimum::Declared {
                    value: 4,
                    requirement: "REQ-VAL-168".into(),
                },
            }),
            negative_results: vec!["q: largest relative step at stride 32 → 4".into()],
        };
        f(&mut r);
        r
    }

    /// `r` is refused by the writer, and nothing is written.
    fn check_writer_refuses(r: &GateReport, case: &str) {
        let dir = out_dir(&format!("writer_{case}"));
        let got = r.write(&dir);
        assert!(got.is_err(), "{case}: the writer accepted the report");
        assert!(
            r.markdown().is_err() && r.json().is_err(),
            "{case}: a rendering accepted the report"
        );
        assert!(
            !dir.join("convergence").exists(),
            "{case}: a refused report left files"
        );
    }

    #[test]
    fn writer_refuses_each_missing_or_blank_section() {
        check_writer_refuses(&report(|r| r.scatter.clear()), "no_scatter");
        check_writer_refuses(&report(|r| r.scatter = vec!["   ".into()]), "blank_scatter");
        check_writer_refuses(&report(|r| r.regions = None), "no_regions");
        check_writer_refuses(&report(|r| r.negative_results.clear()), "no_negative");
        check_writer_refuses(
            &report(|r| r.negative_results = vec!["".into(), "\t".into()]),
            "blank_negative",
        );
    }

    negative_control!(
        writer_refuses_each_missing_or_blank_section,
        "a complete report, required to be refused",
        expected = "the writer accepted the report",
        check_writer_refuses(&report(|_| {}), "ctl_complete")
    );

    /// A complete report writes markdown with a section for each of scatter, region count and negative results, and JSON
    /// carrying them, with the threshold's source id.
    fn check_written_sections(r: &GateReport, case: &str) {
        let dir = out_dir(&format!("sections_{case}"));
        let (md, js) = r
            .write(&dir)
            .unwrap_or_else(|e| panic!("{case}: refused: {e}"));
        let md = fs::read_to_string(md).unwrap();
        let headings: Vec<String> = md
            .lines()
            .filter(|l| l.starts_with('#'))
            .map(str::to_lowercase)
            .collect();
        for want in ["scatter", "region", "negative"] {
            assert!(
                headings.iter().any(|h| h.contains(want)),
                "{case}: no `{want}` section in:\n{md}"
            );
        }
        assert!(
            md.contains(&r.scatter[0]) && md.contains(&r.negative_results[0]),
            "{case}: content missing:\n{md}"
        );
        let v: Value = serde_json::from_str(&fs::read_to_string(js).unwrap()).unwrap();
        assert_eq!(
            v["threshold"]["requirement"], "REQ-VAL-135",
            "{case}: no threshold source id"
        );
    }

    #[test]
    fn written_report_has_the_three_sections() {
        check_written_sections(&report(|_| {}), "complete");
    }

    negative_control!(
        written_report_has_the_three_sections,
        "a report without its region-count section",
        expected = "refused",
        check_written_sections(&report(|r| r.regions = None), "ctl_sections")
    );

    /// The flags on a conclusion from `count` against a declared minimum `min` (REQ-VAL-002: "conclusions from few
    /// regions are flagged"; R-258: an unrecorded count flagged like too few). `flagged` is what is required.
    fn check_flag(count: RegionCount, min: u32, flagged: bool) {
        let regions = Regions {
            count: count.clone(),
            minimum: Minimum::Declared {
                value: min,
                requirement: "REQ-VAL-168".into(),
            },
        };
        let got = !regions.flags().is_empty();
        assert_eq!(
            got, flagged,
            "a conclusion from {count:?} against a minimum of {min}: flagged = {got}"
        );
    }

    #[test]
    fn region_flag_at_its_boundary() {
        check_flag(RegionCount::Recorded(4), 5, true); // fewer than declared
        check_flag(RegionCount::Recorded(0), 1, true);
        check_flag(RegionCount::Recorded(5), 5, false); // exactly the minimum is not "fewer"
        check_flag(RegionCount::Recorded(6), 5, false);
        check_flag(RegionCount::NotRecorded { series: 9 }, 5, true); // unrecorded: like too few, whatever was seen
        check_flag(RegionCount::NotRecorded { series: 1 }, 1, true);
    }

    negative_control!(
        region_flag_at_its_boundary,
        "exactly the declared minimum, required to be flagged",
        expected = "flagged = false",
        check_flag(RegionCount::Recorded(5), 5, true)
    );

    // ---------------------------------------------------------------------------------------------------------------
    // REQ-VAL-169 — scatter on a two-region input computed by hand
    // ---------------------------------------------------------------------------------------------------------------

    /// Two regions, strides 32, 4, 1, 0, the smaller final r in the FIRST region. By hand:
    /// north: 0.8, 0.9, 0.91, 0.9105 → r = 0.1/0.8 = 0.125, 0.01/0.9 = 0.011111, 0.0005/0.91 = 0.000549;
    /// south: 2.0, 2.5, 2.6, `south_last` (2.61) → r = 0.5/2 = 0.25, 0.1/2.5 = 0.04, 0.01/2.6 = 0.003846;
    /// final r across the two: min 0.000549 (north), max 0.003846 (south).
    fn two_regions(south_last: f64) -> Input {
        serde_json::from_value(json!({
            "description": "qa two regions",
            "strides": [32, 4, 1, 0],
            "series": [
                { "label": "north", "values": [0.8, 0.9, 0.91, 0.9105] },
                { "label": "south", "values": [2.0, 2.5, 2.6, south_last] }
            ],
            "region_count": 2
        }))
        .unwrap()
    }

    const NORTH_R: [f64; 3] = [0.125, 0.011_111_111, 0.000_549_450_5];
    const SOUTH_R: [f64; 3] = [0.25, 0.04, 0.003_846_153_8];

    /// Every number in `s` (digits, '.', leading '-').
    fn numbers(s: &str) -> Vec<f64> {
        s.split(|c: char| !(c.is_ascii_digit() || c == '.' || c == '-'))
            .filter_map(|t| {
                t.trim_matches('-')
                    .parse::<f64>()
                    .ok()
                    .filter(|_| t.chars().any(|c| c.is_ascii_digit()))
            })
            .collect()
    }

    /// `got` matches `want` to the report's printing: within 5e-5 (four decimal places) or 1e-3 relative.
    fn close(got: f64, want: f64) -> bool {
        (got - want).abs() <= 5e-5 || (got - want).abs() <= 1e-3 * want.abs()
    }

    /// The first number after `word` in `line`.
    fn after(line: &str, word: &str) -> Option<f64> {
        line.split_once(word)
            .and_then(|(_, rest)| numbers(rest).into_iter().next())
    }

    fn check_scatter_by_hand(input: &Input) {
        let report = ConvergenceGate::judge(&real_config(), "qa_two.json", input).unwrap();
        let s = &report.scatter;
        for (label, want) in [("north", NORTH_R), ("south", SOUTH_R)] {
            let line = s
                .iter()
                .find(|l| l.contains(label))
                .unwrap_or_else(|| panic!("no scatter line for region {label}: {s:?}"));
            let got = numbers(line.split_once(label).unwrap().1);
            assert!(
                got.len() == 3 && got.iter().zip(want).all(|(g, w)| close(*g, w)),
                "region {label}'s r_k are {got:?}, not the hand-computed {want:?}"
            );
        }
        let spread = s
            .iter()
            .find(|l| {
                !l.contains("north")
                    && !l.contains("south")
                    && l.contains("min")
                    && l.contains("max")
            })
            .unwrap_or_else(|| panic!("no min–max line in the scatter: {s:?}"));
        let (min, max) = (after(spread, "min").unwrap(), after(spread, "max").unwrap());
        assert!(
            close(min, NORTH_R[2]) && close(max, SOUTH_R[2]),
            "the final-r min–max is {min}–{max}, not the hand-computed {}–{}",
            NORTH_R[2],
            SOUTH_R[2]
        );
        let md = report.markdown().unwrap();
        let section = md
            .split("\n#")
            .find(|sec| {
                sec.to_lowercase()
                    .trim_start_matches('#')
                    .trim_start()
                    .starts_with("scatter")
            })
            .unwrap_or_else(|| panic!("no scatter section:\n{md}"));
        assert!(
            section.contains("north") && section.contains("south"),
            "the scatter section:\n{section}"
        );
    }

    #[test]
    fn scatter_two_regions_by_hand() {
        check_scatter_by_hand(&two_regions(2.61));
    }

    negative_control!(
        scatter_two_regions_by_hand,
        "south ending at 2.62 (final r 0.0077), in place of 2.61",
        expected = "not the hand-computed",
        check_scatter_by_hand(&two_regions(2.62))
    );
}

/// The benchmark runner and the harness's side of the session header.
mod bench_runner {
    use crate::scratch;

    use std::path::{Path, PathBuf};
    use std::process::Command;

    use engine::contract::profile::{self, Api, Memory, Session, Trace};
    use engine::telemetry::session::{self, Adapter, AdapterMemory};
    use serde_json::Map;
    use validation::gpu::{session_adapter, GpuError, GpuHarness};
    use validation::negative_control;

    use scratch::Scratch;

    fn root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
    }

    /// The adapter mapping under test, or a control's broken one.
    type Mapper = fn(&wgpu::AdapterInfo, wgpu::Features) -> Result<Adapter, GpuError>;

    fn info(
        device_type: wgpu::DeviceType,
        backend: wgpu::Backend,
        driver: &str,
        extra: &str,
    ) -> wgpu::AdapterInfo {
        let mut info = wgpu::AdapterInfo::new(device_type, backend);
        info.name = "QA adapter".to_owned();
        info.driver = driver.to_owned();
        info.driver_info = extra.to_owned();
        info
    }

    // ---- The adapter's report, as the header records it (telemetry §2) --------------------------------------------------

    /// An integrated GPU and a CPU rasteriser share the machine's RAM: unified memory. A discrete adapter is refused rather
    /// than given a VRAM size wgpu does not report (RQ-201).
    fn check_memory(map: Mapper) {
        for t in [wgpu::DeviceType::IntegratedGpu, wgpu::DeviceType::Cpu] {
            let a = map(
                &info(t, wgpu::Backend::Vulkan, "llvmpipe", "Mesa 24.0"),
                wgpu::Features::empty(),
            )
            .unwrap_or_else(|e| panic!("a {t:?} adapter is refused: {e}"));
            assert_eq!(
            a.memory,
            AdapterMemory::Unified,
            "a {t:?} adapter, which shares the machine's RAM, is not recorded as unified memory"
        );
        }
        let discrete = map(
            &info(
                wgpu::DeviceType::DiscreteGpu,
                wgpu::Backend::Vulkan,
                "nvidia",
                "580",
            ),
            wgpu::Features::empty(),
        );
        assert!(
            discrete.is_err(),
            "a discrete adapter is given a VRAM size wgpu does not report: {discrete:?}"
        );
    }

    #[test]
    fn adapter_memory_unified_or_refused() {
        check_memory(session_adapter);
    }

    negative_control!(
        adapter_memory_unified_or_refused,
        "a mapping that invents a VRAM size for a discrete adapter must fail",
        expected = "a discrete adapter is given a VRAM size",
        check_memory(|i, f| match i.device_type {
            wgpu::DeviceType::DiscreteGpu => Ok(Adapter {
                memory: AdapterMemory::Discrete { vram_bytes: 0 },
                ..session_adapter(&wgpu::AdapterInfo::new(wgpu::DeviceType::Cpu, i.backend), f)?
            }),
            _ => session_adapter(i, f),
        })
    );

    /// The name, the API and the driver are the adapter's; f64 support is `SHADER_F64`.
    fn check_report(map: Mapper) {
        let a = map(
            &info(
                wgpu::DeviceType::Cpu,
                wgpu::Backend::Vulkan,
                "llvmpipe",
                "Mesa 24.0.5",
            ),
            wgpu::Features::SHADER_F64,
        )
        .expect("lavapipe's report is refused");
        assert_eq!(
            a.name, "QA adapter",
            "the GPU model is not the adapter's name"
        );
        assert_eq!(a.api, Api::Vulkan, "the API is not the adapter's backend");
        assert!(
            a.driver.contains("llvmpipe") && a.driver.contains("Mesa 24.0.5"),
            "the driver is not the adapter's reported name and version: {:?}",
            a.driver
        );
        assert!(a.f64, "SHADER_F64 is not recorded as f64 support");
        let a = map(
            &info(
                wgpu::DeviceType::IntegratedGpu,
                wgpu::Backend::Metal,
                "",
                "",
            ),
            wgpu::Features::empty(),
        )
        .expect("a Metal report is refused");
        assert_eq!(a.api, Api::Metal, "the API is not the adapter's backend");
        assert!(!a.f64, "f64 is recorded without SHADER_F64");
    }

    #[test]
    fn adapter_report_fills_name_api_driver_and_f64() {
        check_report(session_adapter);
    }

    negative_control!(
        adapter_report_fills_name_api_driver_and_f64,
        "a mapping that drops the driver's version must fail",
        expected = "the driver is not the adapter's reported name and version",
        check_report(|i, f| {
            let mut a = session_adapter(i, f)?;
            a.driver = i.driver.clone();
            Ok(a)
        })
    );

    /// Metal reports no driver, so the header records the system's version, `macOS <version> (<build>)` (telemetry §2).
    #[cfg(target_os = "macos")]
    fn check_metal_driver(map: Mapper) {
        let a = map(
            &info(
                wgpu::DeviceType::IntegratedGpu,
                wgpu::Backend::Metal,
                "",
                "",
            ),
            wgpu::Features::empty(),
        )
        .expect("a Metal report is refused");
        let rest = a.driver.strip_prefix("macOS ").unwrap_or_else(|| {
            panic!("Metal's driver is not the system's version: {:?}", a.driver)
        });
        let (version, build) = rest.split_once(" (").unwrap_or_else(|| {
            panic!("Metal's driver is not the system's version: {:?}", a.driver)
        });
        assert!(
            !version.is_empty()
                && version
                    .split('.')
                    .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
                && build
                    .strip_suffix(')')
                    .is_some_and(|b| !b.is_empty() && b.bytes().all(|c| c.is_ascii_alphanumeric())),
            "Metal's driver is not the system's version: {:?}",
            a.driver
        );
        let out = Command::new("/usr/bin/sw_vers")
            .arg("-productVersion")
            .output()
            .unwrap();
        assert_eq!(
            version,
            String::from_utf8_lossy(&out.stdout).trim(),
            "the macOS version is not this system's"
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn metal_driver_is_the_system_version() {
        check_metal_driver(session_adapter);
    }

    #[cfg(target_os = "macos")]
    negative_control!(
        metal_driver_is_the_system_version,
        "a mapping that leaves Metal's driver empty must fail",
        expected = "Metal's driver is not the system's version",
        check_metal_driver(|i, f| {
            let mut a = session_adapter(i, f)?;
            a.driver = i.driver.clone();
            Ok(a)
        })
    );

    // ---- The live harness fills a complete header from the adapter it opened ---------------------------------------------

    /// The adapter the harness opened gives a header with every GPU field filled (the bench's "session header is
    /// complete"), and the same header with no adapter is R-308's form: the GPU's fields come only from an opened adapter.
    fn check_live(header_of: fn(Option<&Adapter>) -> profile::SessionHeader) {
        let h = GpuHarness::new().unwrap_or_else(|e| panic!("{e}"));
        let adapter = h
            .session_adapter()
            .unwrap_or_else(|e| panic!("the opened adapter gives no header: {e}"));
        let header = header_of(Some(adapter));
        assert_ne!(
            header.backend.api,
            Api::None,
            "the opened adapter's API is not recorded"
        );
        assert!(
            header
                .backend
                .driver
                .as_deref()
                .is_some_and(|d| !d.trim().is_empty()),
            "the opened adapter's driver is not recorded: {header:?}"
        );
        assert!(
            header.device.gpu.is_some(),
            "the opened adapter's model is not recorded"
        );
        assert!(
        matches!(header.device.memory, Some(Memory::Unified { bytes }) if bytes > 0),
        "the opened adapter's memory is not recorded as unified (Apple silicon, lavapipe): {:?}",
        header.device.memory
    );
        assert!(
            header.precision.is_some(),
            "the opened adapter's precision is not recorded"
        );
        validation::bench::check_complete(&header).unwrap_or_else(|e| {
            panic!("the bench's completeness check refuses a live header: {e}")
        });
        let none = header_of(None);
        assert!(
            validation::bench::check_complete(&none).is_err(),
            "a header with no adapter passes as complete"
        );
    }

    fn live_header(adapter: Option<&Adapter>) -> profile::SessionHeader {
        let host = session::host().expect("the host probe failed");
        session::header(adapter, &host, session::build("c", "debug", ""), Map::new())
            .unwrap_or_else(|e| panic!("no header: {e}"))
    }

    #[test]
    fn live_adapter_fills_a_complete_header() {
        check_live(live_header);
    }

    negative_control!(
        live_adapter_fills_a_complete_header,
        "a header that ignores the opened adapter must fail",
        expected = "the opened adapter's API is not recorded",
        check_live(|_| live_header(None))
    );

    // ---- The checked-in baseline: the v1 file `cargo xtask bench trivial-kernel` writes ----------------------------------

    /// The baseline reads as schema v1, its header complete (a GPU opened; the f64 rate and the headless display null,
    /// telemetry §2), its build a full commit hash, its config naming the bench, and one frame per configured frame, each
    /// timing the trivial kernel's scope in its integrate stage, with no present stage (a batch run, telemetry §5.5).
    fn check_baseline(trace: &Trace) {
        assert_eq!(
            trace.session,
            Session::Complete,
            "the baseline is not a complete session"
        );
        let h = &trace.header;
        validation::bench::check_complete(h)
            .unwrap_or_else(|e| panic!("the baseline's header is not complete: {e}"));
        let p = h.precision.as_ref().unwrap();
        assert!(
            p.f32 && p.f64_rate.is_none(),
            "the baseline's precision is not §2's: {p:?}"
        );
        assert!(
            h.display.is_none(),
            "a headless bench records a display: {:?}",
            h.display
        );
        assert!(
            h.build.commit.len() == 40 && h.build.commit.bytes().all(|b| b.is_ascii_hexdigit()),
            "the baseline's commit is not a full hash: {:?}",
            h.build.commit
        );
        assert!(
            !h.build.profile.is_empty(),
            "the baseline's build profile is empty"
        );
        assert_eq!(
            h.config.get("bench").and_then(|v| v.as_str()),
            Some("trivial-kernel"),
            "the config names no bench"
        );
        let frames = h.config.get("frames").and_then(|v| v.as_u64());
        assert_eq!(
            frames,
            Some(trace.frames.len() as u64),
            "the config's frame count is not the file's"
        );
        assert!(!trace.frames.is_empty(), "the baseline holds no frame");
        for (i, f) in trace.frames.iter().enumerate() {
            assert_eq!(f.frame, i as u64, "frame {i} is out of order");
            let scopes = &f.stages.integrate.scopes;
            assert!(
                scopes.len() == 1 && scopes[0].name == "toolchain_pack_unpack" && f.frame_ms > 0.0,
                "frame {i} does not time the trivial kernel: {scopes:?}"
            );
            assert!(
                f.stage_ms.present.is_none(),
                "frame {i} of a batch run has a present stage"
            );
        }
    }

    fn baseline() -> Trace {
        let path = root().join("fixtures/bench/trivial-kernel/baseline.json");
        let file = std::fs::File::open(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        profile::read(file).unwrap_or_else(|e| panic!("{}: not schema v1: {e}", path.display()))
    }

    #[test]
    fn baseline_is_a_complete_v1_bench_file() {
        check_baseline(&baseline());
    }

    negative_control!(
        baseline_is_a_complete_v1_bench_file,
        "a baseline written by a run that opened no GPU must fail",
        expected = "the baseline's header is not complete",
        check_baseline(&{
            let mut t = baseline();
            t.header = session::header(
                None,
                &session::host().unwrap(),
                t.header.build.clone(),
                t.header.config.clone(),
            )
            .unwrap();
            t
        })
    );

    negative_control!(
        baseline_is_a_complete_v1_bench_file_frames,
        "a baseline missing a frame must fail",
        expected = "the config's frame count is not the file's",
        check_baseline(&{
            let mut t = baseline();
            t.frames.pop();
            t
        })
    );

    // ---- The bench binary: registered benches, and refusals ------------------------------------------------------------

    fn bench(args: &[&str]) -> std::process::Output {
        Command::new(env!("CARGO_BIN_EXE_bench"))
            .args(args)
            .output()
            .expect("cannot run the bench binary")
    }

    /// `--list` names `trivial-kernel`; an unknown bench and bad arguments fail, naming what is registered, writing nothing.
    fn check_cli(run: fn(&[&str]) -> std::process::Output) {
        let list = run(&["--list"]);
        assert!(list.status.success(), "bench --list failed");
        let names: Vec<String> = String::from_utf8_lossy(&list.stdout)
            .lines()
            .map(str::to_owned)
            .collect();
        assert!(
            names.iter().any(|n| n == "trivial-kernel"),
            "trivial-kernel is not registered: {names:?}"
        );
        let out = Scratch::new("qa-m019-unknown-bench");
        let unknown = run(&[
            "--root",
            root().to_str().unwrap(),
            "no-such-bench",
            "--out",
            out.to_str().unwrap(),
        ]);
        let err = String::from_utf8_lossy(&unknown.stderr);
        assert!(
            !unknown.status.success()
                && err.contains("no-such-bench")
                && err.contains("trivial-kernel"),
            "an unknown bench is not refused naming the registered ones: {err}"
        );
        assert!(!out.exists(), "an unknown bench wrote a file");
        assert!(
            !run(&["trivial-kernel"]).status.success(),
            "bench with no --root/--out succeeded"
        );
    }

    #[test]
    fn bench_binary_lists_and_refuses() {
        check_cli(bench);
    }

    negative_control!(
        bench_binary_lists_and_refuses,
        "a binary that registers nothing must fail",
        expected = "trivial-kernel is not registered",
        check_cli(|args| {
            let mut o = bench(args);
            if args == ["--list"] {
                o.stdout.clear();
            }
            o
        })
    );

    /// Only Metal, which reports no driver, records the system's version in its place: an adapter on another API that
    /// reports none records what it reported, never macOS's version (telemetry §2: "The driver is the adapter's reported
    /// driver name and version").
    fn check_non_metal_driver(map: Mapper) {
        for backend in [wgpu::Backend::Vulkan, wgpu::Backend::Dx12] {
            let a = map(
                &info(wgpu::DeviceType::IntegratedGpu, backend, "", ""),
                wgpu::Features::empty(),
            )
            .expect("an integrated adapter is refused");
            assert!(
                !a.driver.contains("macOS"),
                "a {backend:?} adapter's driver is recorded as the system's version: {:?}",
                a.driver
            );
        }
    }

    #[test]
    fn only_metal_takes_the_system_version() {
        check_non_metal_driver(session_adapter);
    }

    negative_control!(
        only_metal_takes_the_system_version,
        "a mapping that writes macOS's version for every API must fail",
        expected = "driver is recorded as the system's version",
        check_non_metal_driver(|i, f| {
            let mut a = session_adapter(i, f)?;
            a.driver = "macOS 26.2 (25C56)".to_owned();
            Ok(a)
        })
    );

    // ---- The trivial-kernel bench, run on the GPU over a stand-in kernel -------------------------------------------------

    /// `trivial-kernel` is registered under its name, and an unregistered name finds nothing.
    fn check_find(find: fn(&str) -> Option<&'static validation::bench::Bench>) {
        let b = find("trivial-kernel").expect("trivial-kernel is not found by name");
        assert_eq!(b.name, "trivial-kernel", "the bench found is another");
        assert!(
            find("no-such-bench").is_none(),
            "an unregistered bench is found"
        );
    }

    #[test]
    fn bench_found_by_name() {
        check_find(validation::bench::find);
    }

    negative_control!(
        bench_found_by_name,
        "a lookup that finds nothing must fail",
        expected = "trivial-kernel is not found by name",
        check_find(|_| None)
    );

    /// The trivial kernel's word, per index parity, is its input under a fixed mask on the harness's fixture (checked here
    /// natively, so the stand-in below computes exactly `kernel::toolchain::pack_unpack_word`).
    fn masks() -> [u32; 2] {
        use kernel::toolchain::pack_unpack_word;
        let m = [pack_unpack_word(0, u32::MAX), pack_unpack_word(1, u32::MAX)];
        for (i, &w) in validation::gpu::identity_fixture().iter().enumerate() {
            assert_eq!(
                pack_unpack_word(i as u32, w),
                w & m[i & 1],
                "precondition: the trivial kernel is not a mask of the fixture at word {i}"
            );
        }
        m
    }

    /// A WGSL stand-in for the trivial kernel, under its entry name. With `wrong_first`, word 2 is wrong on the first
    /// dispatch alone (the output buffer starts zeroed and keeps the last frame's words), and right on every later one.
    fn stand_in(wrong_first: bool) -> String {
        let [even, odd] = masks();
        let first = if wrong_first {
            "if (i == 2u && output[i] == 0u) { w = w ^ 0x80000000u; }"
        } else {
            ""
        };
        format!(
            "@group(0) @binding(0) var<storage, read> input: array<u32>;
@group(0) @binding(1) var<storage, read_write> output: array<u32>;
@compute @workgroup_size(64)
fn {entry}(@builtin(global_invocation_id) id: vec3<u32>) {{
    let i = id.x;
    if (i < arrayLength(&input)) {{
        var w = input[i] & select({odd}u, {even}u, (i & 1u) == 0u);
        {first}
        output[i] = w;
    }}
}}
",
            entry = validation::bench::TRIVIAL_KERNEL_ENTRY,
        )
    }

    /// A scratch workspace whose `target/spirv/kernel.wgsl` is the stand-in.
    fn workspace(wrong_first: bool) -> Scratch {
        let dir = Scratch::new("qa_m019_bench_ws");
        std::fs::create_dir_all(dir.join("target/spirv")).unwrap();
        std::fs::write(dir.join("target/spirv/kernel.wgsl"), stand_in(wrong_first)).unwrap();
        dir
    }

    /// The bench over a correct kernel writes a complete trace, one frame per configured frame, each timed in milliseconds
    /// (telemetry §5: `ms` is wall-clock milliseconds): their sum agrees, within a factor of 100 either way, with the same
    /// dispatches timed here, where a seconds-for-milliseconds slip is a factor of 1000.
    fn check_bench_run(run: fn(&Path) -> Result<Trace, String>) {
        let ws = workspace(false);
        let trace = run(&ws).unwrap_or_else(|e| panic!("the bench refused a correct kernel: {e}"));
        validation::bench::check_complete(&trace.header)
            .unwrap_or_else(|e| panic!("the bench's header is incomplete: {e}"));
        assert!(
            trace.header.display.is_none(),
            "a headless bench records a display"
        );
        let n = validation::bench::TRIVIAL_KERNEL_FRAMES as usize;
        assert_eq!(
            trace.frames.len(),
            n,
            "the bench wrote {} frames, not {n}",
            trace.frames.len()
        );
        let bench_ms: f64 = trace.frames.iter().map(|f| f.frame_ms).sum();
        let h = GpuHarness::new().unwrap_or_else(|e| panic!("{e}"));
        let input = validation::gpu::identity_fixture();
        let wgsl = stand_in(false);
        let prepared = h.prepare(&wgsl, validation::bench::TRIVIAL_KERNEL_ENTRY, &[&input]);
        let start = std::time::Instant::now();
        for _ in 0..n {
            prepared.run();
        }
        let ours_ms = start.elapsed().as_secs_f64() * 1000.0;
        assert!(
        bench_ms > ours_ms / 100.0 && bench_ms < ours_ms * 100.0,
        "the bench's frames are not timed in milliseconds: they sum to {bench_ms} against {ours_ms} ms measured here"
    );
    }

    /// The bench refuses a kernel whose first frame's words are wrong: it times only a correct kernel.
    fn check_bench_refuses(run: fn(&Path) -> Result<Trace, String>) {
        let ws = workspace(true);
        let refused = run(&ws)
            .map(|_| ())
            .expect_err("the bench timed a kernel whose first frame is wrong");
        assert!(
            refused.contains("word 2"),
            "the refusal names the wrong word: {refused}"
        );
    }

    fn trivial(root: &Path) -> Result<Trace, String> {
        (validation::bench::find("trivial-kernel")
            .expect("not registered")
            .run)(root)
    }

    #[test]
    fn trivial_kernel_bench_times_in_ms() {
        check_bench_run(trivial);
    }

    negative_control!(
        trivial_kernel_bench_times_in_ms,
        "a bench whose frames are timed in seconds must fail",
        expected = "the bench's frames are not timed in milliseconds",
        check_bench_run(|root| {
            let mut t = trivial(root)?;
            for f in &mut t.frames {
                f.frame_ms /= 1000.0;
            }
            Ok(t)
        })
    );

    #[test]
    fn trivial_kernel_bench_refuses_a_wrong_first_frame() {
        check_bench_refuses(trivial);
    }

    negative_control!(
        trivial_kernel_bench_refuses_a_wrong_first_frame,
        "a bench that checks nothing must fail",
        expected = "the bench timed a kernel whose first frame is wrong",
        check_bench_refuses(|root| trivial(&{
            let _ = root;
            workspace(false)
        }))
    );
}

/// The first slice's bench reading is on the slowest run.
mod bench_first_slice {
    use std::path::Path;

    use engine::contract::profile::{read, Trace};
    use proptest::prelude::*;
    use serde_json::Value;
    use validation::bench::{
        find, first_slice_reading, FIRST_SLICE_RATE, FIRST_SLICE_RUNS, FIRST_SLICE_SIZE,
    };
    use validation::negative_control;

    /// REQ-PERF-120's charts, in the report's names.
    const CHARTS: [&str; 3] = ["latent", "shape-sphere-exponential", "invariant-lz-e"];

    // ── The reading: the slowest run against 8.1·10⁶ ────────────────────────────────────────────────────────────────────

    /// The registered bench's numbers are REQ-PERF-120's.
    #[test]
    fn bench_numbers() {
        assert!(find("first_slice").is_some(), "no first_slice bench");
        assert_eq!(FIRST_SLICE_SIZE, [1920, 1080], "the samples a chart");
        assert_eq!(FIRST_SLICE_RUNS, 5, "the warm runs");
        assert_eq!(FIRST_SLICE_RATE, 8.1e6, "the rate");
    }

    negative_control!(
        bench_numbers,
        "an unregistered bench must fail",
        expected = "no first_slice bench",
        assert!(find("first-slice").is_some(), "no first_slice bench")
    );

    /// `reading` of five runs says "meets" exactly when their least rate reaches 8.1·10⁶, and otherwise names the factor
    /// `8.1·10⁶ / slowest`.
    fn check_reading(reading: fn(&[f64]) -> String) {
        let runs = proptest::collection::vec(
            prop_oneof![1e5f64..1e8, Just(8.1e6), Just(8.1e6f64.next_down())],
            5,
        );
        validation::prop::run(&runs, |rates| {
            let slowest = rates.iter().copied().fold(f64::INFINITY, f64::min);
            let r = reading(&rates);
            let meets = slowest >= 8.1e6;
            prop_assert_eq!(
                r.contains("meets"),
                meets,
                "the reading {} of {:?} is not the slowest run's",
                r,
                rates
            );
            if !meets {
                let factor = format!("{:.3}", 8.1e6 / slowest);
                prop_assert!(
                    r.contains(&factor),
                    "the shortfall's factor {} not in {}",
                    factor,
                    r
                );
            }
            Ok(())
        });
    }

    #[test]
    fn bench_reading_is_the_slowest_runs() {
        check_reading(first_slice_reading);
    }

    negative_control!(
        bench_reading_is_the_slowest_runs,
        "a reading on the mean run must fail",
        expected = "property failed",
        check_reading(|r| first_slice_reading(&[r.iter().sum::<f64>() / r.len() as f64]))
    );

    // ── The baseline: every run's rate reported ─────────────────────────────────────────────────────────────────────────

    fn baseline() -> Trace {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/bench/first_slice/baseline.json");
        read(std::fs::File::open(&path).expect("the first_slice baseline"))
            .expect("a profile trace")
    }

    /// Whether `a` and `b` agree to the JSON round trip of an f64 (serde_json's parse may be one ulp off).
    fn same(a: f64, b: f64) -> bool {
        (a - b).abs() <= 4.0 * f64::EPSILON * a.abs().max(b.abs())
    }

    /// `trace` reports REQ-PERF-120's run: the three charts at 1920 × 1080 samples, one thread, five rates each, each the
    /// samples over a frame of its own, the frames in the charts' order, and each chart's reading the slowest run's.
    fn check_baseline(trace: &Trace) {
        let config = &trace.header.config;
        let samples = 1920.0 * 1080.0;
        assert_eq!(
            config["samples"].as_f64(),
            Some(samples),
            "the samples a chart"
        );
        assert_eq!(config["threads"].as_u64(), Some(1), "one thread");
        assert_eq!(
            config["target_rate"].as_f64(),
            Some(8.1e6),
            "the rate read against"
        );
        assert_eq!(
            trace.frames.len(),
            3 * 5,
            "five runs a chart, every run reported"
        );
        for (c, name) in CHARTS.iter().enumerate() {
            let chart = &config[*name];
            let rates: Vec<f64> = chart["rates"]
                .as_array()
                .unwrap_or_else(|| panic!("{name}: no rates"))
                .iter()
                .map(|v| v.as_f64().expect("a rate"))
                .collect();
            assert_eq!(rates.len(), 5, "{name}: five runs, every run reported");
            for (k, rate) in rates.iter().enumerate() {
                let f = &trace.frames[c * 5 + k];
                let scope = &f.stages.integrate.scopes[0];
                assert_eq!(scope.name, *name, "frame {}: not {name}'s", c * 5 + k);
                assert!(
                    same(*rate, samples / (f.frame_ms / 1000.0)),
                    "{name} run {k}: the rate {rate:e} is not the samples over the frame's {} ms",
                    f.frame_ms
                );
            }
            assert_eq!(
                chart["reading"],
                Value::from(first_slice_reading(&rates)),
                "{name}: the reading is not the slowest run's"
            );
        }
    }

    #[test]
    fn bench_baseline_reports_every_run() {
        check_baseline(&baseline());
    }

    negative_control!(
        bench_baseline_reports_every_run,
        "a baseline missing one chart's last run must fail",
        expected = "five runs a chart",
        {
            let mut t = baseline();
            t.frames.pop();
            check_baseline(&t)
        }
    );
}

/// The forward table's bench reading is on the slowest run.
mod bench_forward_table {
    use std::path::Path;

    use engine::first_slice::SliceChart;
    use kernel::chart::{InvariantLE, Latent, ShapeSphere};
    use serde_json::Value;
    use validation::bench::{
        find, forward_table_reading, FORWARD_TABLE_RATE_ALL, FORWARD_TABLE_RATE_ONE,
        FORWARD_TABLE_RUNS, FORWARD_TABLE_SIZE,
    };
    use validation::negative_control;

    /// REQ-PERF-121's numbers.
    const SIZE: [usize; 2] = [1920, 1080];
    const RUNS: usize = 5;
    const RATE_ONE: f64 = 8.1e6;
    const RATE_ALL: f64 = 4.97e8;

    /// The charts of the first slice, by their report names.
    fn charts() -> [&'static str; 3] {
        [
            Latent::<f32>::NAME,
            ShapeSphere::<f32>::NAME,
            InvariantLE::<f32>::NAME,
        ]
    }

    /// The median, computed here: the middle of the sorted rates, or the mean of the two middle ones.
    fn median_of(rates: &[f64]) -> f64 {
        let mut s = rates.to_vec();
        s.sort_by(f64::total_cmp);
        let n = s.len();
        if n % 2 == 1 {
            s[n / 2]
        } else {
            (s[n / 2 - 1] + s[n / 2]) / 2.0
        }
    }

    fn slowest_of(rates: &[f64]) -> f64 {
        rates.iter().copied().fold(f64::INFINITY, f64::min)
    }

    struct Rng(u64);

    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 >> 12;
            self.0 ^= self.0 << 25;
            self.0 ^= self.0 >> 27;
            self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
        }

        /// A rate between `lo` and `hi` times `target`, log-uniform.
        fn rate(&mut self, target: f64, lo: f64, hi: f64) -> f64 {
            let u = (self.next() >> 11) as f64 / (1u64 << 53) as f64;
            target * lo * (hi / lo).powf(u)
        }
    }

    // ── The reading is on the slowest run ────────────────────────────────────────────────────────────────────────────────

    /// One rate set's reading checked against REQ-PERF-121's rule.
    fn check_one(reading: fn(&[f64], f64) -> String, rates: &[f64], target: f64) {
        let r = reading(rates, target);
        let slowest = slowest_of(rates);
        let median = median_of(rates);
        let pass = slowest >= target;
        assert_eq!(
            r.contains("PASS"),
            pass,
            "rates {rates:?} against {target:e}: the reading {r:?} is not read on the slowest run"
        );
        assert_eq!(
            r.contains("SHORT"),
            !pass,
            "rates {rates:?} against {target:e}: the reading {r:?} is not read on the slowest run"
        );
        assert!(
            r.contains(&format!("slowest {slowest:.4e}"))
                && r.contains(&format!("median {median:.4e}")),
            "rates {rates:?}: the reading {r:?} does not report the median and the slowest"
        );
        if !pass {
            let factor = format!("{:.3}", target / slowest);
            assert!(
                r.contains(&factor),
                "rates {rates:?}: the reading {r:?} does not give the factor short, {factor}"
            );
        }
    }

    fn check_reading(reading: fn(&[f64], f64) -> String) {
        // Four runs well past the target and one just under it: the median meets it, the slowest does not.
        for target in [RATE_ONE, RATE_ALL] {
            check_one(
                reading,
                &[
                    3.0 * target,
                    2.0 * target,
                    target.next_down(),
                    4.0 * target,
                    5.0 * target,
                ],
                target,
            );
            check_one(reading, &[target, target, target, target, target], target);
            check_one(
                reading,
                &[
                    target,
                    2.0 * target,
                    2.0 * target,
                    2.0 * target,
                    2.0 * target,
                ],
                target,
            );
        }
        let mut rng = Rng(0x0123_4567_89ab_cdef);
        for _ in 0..2000 {
            let target = if rng.next().is_multiple_of(2) {
                RATE_ONE
            } else {
                RATE_ALL
            };
            let rates: Vec<f64> = (0..RUNS).map(|_| rng.rate(target, 0.5, 3.0)).collect();
            check_one(reading, &rates, target);
        }
    }

    #[test]
    fn reading_on_the_slowest_run() {
        check_reading(forward_table_reading);
    }

    negative_control!(
        reading_on_the_slowest_run,
        "a reading of the median run in the slowest's place must fail",
        expected = "is not read on the slowest run",
        check_reading(|rates, target| {
            let m = median_of(rates);
            let mut swapped = rates.to_vec();
            for r in &mut swapped {
                *r = r.max(m);
            }
            forward_table_reading(&swapped, target)
        })
    );

    // ── The bench is registered at the requirement's numbers ─────────────────────────────────────────────────────────────

    fn check_registered(name: &str, size: [usize; 2], runs: usize, rates: [f64; 2]) {
        assert!(
            find(name).is_some(),
            "no bench called {name:?} is registered"
        );
        assert_eq!(
            size, SIZE,
            "the bench's samples per chart are not REQ-PERF-121's 1920 × 1080"
        );
        assert_eq!(
            runs, RUNS,
            "the bench's warm runs are not REQ-PERF-121's five"
        );
        assert_eq!(
            rates,
            [RATE_ONE, RATE_ALL],
            "the bench's rates are not REQ-PERF-121's"
        );
    }

    #[test]
    fn bench_registered() {
        check_registered(
            "forward_table",
            FORWARD_TABLE_SIZE,
            FORWARD_TABLE_RUNS,
            [FORWARD_TABLE_RATE_ONE, FORWARD_TABLE_RATE_ALL],
        );
    }

    negative_control!(
        bench_registered,
        "a bench name that is not registered must fail",
        expected = "is registered",
        check_registered(
            "forward-table",
            FORWARD_TABLE_SIZE,
            FORWARD_TABLE_RUNS,
            [FORWARD_TABLE_RATE_ONE, FORWARD_TABLE_RATE_ALL],
        )
    );

    // ── The report checked in ────────────────────────────────────────────────────────────────────────────────────────────

    fn baseline() -> Vec<Value> {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/bench/forward_table/baseline.json");
        let text =
            std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        text.lines()
            .map(|l| {
                serde_json::from_str(l)
                    .unwrap_or_else(|e| panic!("{}: a line is not JSON: {e}", path.display()))
            })
            .collect()
    }

    /// Two rates equal to the JSON's decimal round trip: a relative 1e-12, far inside any difference between runs.
    fn close(a: f64, b: f64) -> bool {
        (a - b).abs() <= 1e-12 * a.abs().max(b.abs())
    }

    fn check_baseline(lines: &[Value]) {
        let header = &lines[0]["header"];
        let cpu = header["device"]["cpu"].as_str().unwrap_or("");
        assert!(
            cpu.starts_with("Apple"),
            "the report was not taken on the Mac (R-186): CPU {cpu:?}"
        );
        assert_eq!(
            header["build"]["profile"], "release",
            "the report is not from a release build"
        );
        let config = &header["config"];
        let samples = (SIZE[0] * SIZE[1]) as f64;
        assert_eq!(
            config["samples"].as_f64(),
            Some(samples),
            "the report's samples per chart"
        );
        let arms = [("one-thread", RATE_ONE), ("all-cores", RATE_ALL)];
        let frames: Vec<&Value> = lines[1..]
            .iter()
            .filter(|l| l.get("frame").is_some())
            .collect();
        assert_eq!(
            frames.len(),
            3 * 2 * RUNS,
            "the report's frames are not one a timed run"
        );
        let mut k = 0;
        for name in charts() {
            for (arm, target) in arms {
                let read = &config[name][arm];
                let rates: Vec<f64> = read["rates"]
                    .as_array()
                    .unwrap_or_else(|| panic!("{name} {arm}: no rates"))
                    .iter()
                    .filter_map(Value::as_f64)
                    .collect();
                assert_eq!(
                    rates.len(),
                    RUNS,
                    "{name} {arm}: not every run's rate reported"
                );
                let threads = read["threads"].as_u64();
                if arm == "one-thread" {
                    assert_eq!(threads, Some(1), "{name} {arm}: not on one thread");
                } else {
                    assert_eq!(
                        threads,
                        header["device"]["cpu_cores_available"].as_u64(),
                        "{name} {arm}: not on every core available"
                    );
                }
                let median = read["median"].as_f64().unwrap_or(f64::NAN);
                let slowest = read["slowest"].as_f64().unwrap_or(f64::NAN);
                assert!(
                    close(median, median_of(&rates)),
                    "{name} {arm}: the median reported is not the runs' median"
                );
                assert!(
                    close(slowest, slowest_of(&rates)),
                    "{name} {arm}: the slowest reported is not the slowest run"
                );
                let reading = read["reading"].as_str().unwrap_or("");
                assert_eq!(
                reading.contains("PASS"),
                slowest_of(&rates) >= target,
                "{name} {arm}: the reading {reading:?} is not the slowest run's against {target:e}"
            );
                for rate in &rates {
                    let f = frames[k];
                    let ms = f["frame_ms"].as_f64().unwrap_or(f64::NAN);
                    let scope = f["stages"]["integrate"]["scopes"][0]["name"]
                        .as_str()
                        .unwrap_or("");
                    assert_eq!(
                        scope,
                        format!("{name}/{arm}"),
                        "frame {k} is not {name}'s {arm} run"
                    );
                    assert!(
                        close(*rate, samples / (ms / 1000.0)),
                        "frame {k}: its rate is not its samples over its time"
                    );
                    k += 1;
                }
            }
        }
    }

    #[test]
    fn baseline_report() {
        check_baseline(&baseline());
    }

    negative_control!(
        baseline_report,
        "a report whose slowest is its median must fail",
        expected = "the slowest reported is not the slowest run",
        {
            let mut lines = baseline();
            let read = &mut lines[0]["header"]["config"][Latent::<f32>::NAME]["one-thread"];
            let median = read["median"].clone();
            read["slowest"] = median;
            check_baseline(&lines);
        }
    );
}
