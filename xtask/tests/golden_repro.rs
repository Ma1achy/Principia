//! `cargo xtask golden repro` (REQ-VAL-003, REQ-VAL-009; philosophy §4.3a, pitfalls §1.3 and §8): a pair of arms
//! differing in two fields is refused; a one-field pair reports, per arm, the RGB values along the case's line, and
//! each symptom in its own column, the one the change left alone reported unchanged rather than merged.
//!
//! The fixture `tests/fixtures/golden_repro/two_symptoms` draws two co-located symptoms with separate causes: a
//! magenta disc of radius `disc` at (32, 32) and a white column at x = `stripe`.

#[path = "../../crates/validation/tests/support/scratch.rs"]
mod scratch;

use std::path::Path;

use serde_json::json;
use validation::negative_control;
use xtask::golden::{self, Case, Config, Renderer, Repro};

fn case() -> Case {
    let dir =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/golden_repro/two_symptoms");
    Case::load(&dir, "golden_repro/two_symptoms").expect("fixture case loaded")
}

/// The case's configuration with each `(field, value)` set.
fn config(case: &Case, fields: &[(&str, f64)]) -> Config {
    let mut config = case.config.clone();
    for (field, value) in fields {
        config.set(field, json!(value)).unwrap();
    }
    config
}

/// A repro of `case` whose arm a sets `a` and arm b sets `b`.
fn repro(case: &Case, a: &[(&str, f64)], b: &[(&str, f64)]) -> Result<Repro, String> {
    let renderer = Renderer::new().unwrap_or_else(|e| panic!("{e}"));
    golden::repro(case, [config(case, a), config(case, b)], &renderer)
}

// --- A pair differing in two fields is refused ---------------------------------------------------------------------

fn check_two_field_refusal(result: Result<Repro, String>) {
    let message = result.expect_err("a pair differing in two fields was not refused");
    assert!(
        message.contains("differ in 2 field(s) (constants.disc, constants.stripe)"),
        "refused for another reason: {message}"
    );
}

#[test]
fn golden_repro_refuses_two_fields() {
    let case = case();
    check_two_field_refusal(repro(
        &case,
        &[],
        &[("constants.disc", 8.0), ("constants.stripe", 20.0)],
    ));
}

negative_control!(
    golden_repro_refuses_two_fields,
    "a pair differing in one field given to the refusal check",
    expected = "a pair differing in two fields was not refused",
    {
        let case = case();
        check_two_field_refusal(repro(&case, &[], &[("constants.disc", 8.0)]));
    }
);

#[test]
fn golden_repro_refuses_no_field() {
    let case = case();
    let message = repro(&case, &[], &[]).expect_err("an identical pair was not refused");
    assert!(message.contains("differ in 0 field(s)"), "{message}");
}

negative_control!(
    golden_repro_refuses_no_field,
    "a pair differing in one field given as the identical pair",
    expected = "an identical pair was not refused",
    {
        let case = case();
        let _ = repro(&case, &[], &[("constants.disc", 8.0)])
            .expect_err("an identical pair was not refused");
    }
);

// --- A one-field pair reports the RGB profile along the line, per arm ----------------------------------------------

/// `repro` names its one field, and holds per arm the RGB values of that arm's own image along `row_32`, which the
/// disc crosses in arm b only; the report prints each arm's profile.
fn check_profiles(repro: &Repro) {
    assert_eq!(repro.field, "constants.disc");
    let points = repro.lines[0].points();
    assert_eq!(points.len(), 64, "row_32 is not 64 pixels");
    for (tag, arm) in ["a", "b"].iter().zip(&repro.arms) {
        let from_image: Vec<[u8; 3]> = points.iter().map(|&(x, y)| arm.image.pixel(x, y)).collect();
        assert_eq!(
            arm.profiles[0], from_image,
            "the profile of arm {tag} is not its own image along the line"
        );
    }
    // Arm a's ramp at x = 32: R = 32 / 63, stored as round(32 * 255 / 63) = round(129.52) = 130.
    assert_eq!(
        repro.arms[0].profiles[0][32],
        [130, 0, 0],
        "arm a at (32, 32)"
    );
    assert_eq!(
        repro.arms[1].profiles[0][32],
        [255, 0, 255],
        "arm b at (32, 32)"
    );
    let report = repro.report();
    assert!(
        report.contains("differing field: constants.disc (a: 0, b: 8"),
        "{report}"
    );
    for tag in ["a", "b"] {
        assert!(
            report.contains(&format!("arm {tag} line row_32")),
            "no arm {tag} profile: {report}"
        );
    }
}

#[test]
fn golden_repro_reports_line_profile_per_arm() {
    let case = case();
    check_profiles(&repro(&case, &[], &[("constants.disc", 8.0)]).expect("repro ran"));
}

negative_control!(
    golden_repro_reports_line_profile_per_arm,
    "a report whose arms' profiles are swapped",
    expected = "is not its own image along the line",
    {
        let case = case();
        let mut repro = repro(&case, &[], &[("constants.disc", 8.0)]).expect("repro ran");
        let [a, b] = &mut repro.arms;
        std::mem::swap(&mut a.profiles, &mut b.profiles);
        check_profiles(&repro);
    }
);

// --- Each symptom in its own column; the unchanged column is reported unchanged ------------------------------------

/// The disc's change moves the magenta column and leaves the white one numerically identical, and the report shows
/// them as two columns, `moved` and `unchanged` (pitfalls §8).
fn check_columns(repro: &Repro) {
    let columns = repro.columns();
    let names: Vec<&str> = columns.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["magenta", "white"], "not one column per symptom");
    assert!(columns[0].moved, "the magenta column did not move");
    assert_eq!(
        (columns[1].moved, columns[1].values),
        (false, [64.0 / 4096.0; 2]),
        "the white column was not reported unchanged"
    );
    let report = repro.report();
    let row = |label: &str| {
        report
            .lines()
            .find(|l| !l.contains(':') && l.split_whitespace().next() == Some(label))
            .unwrap_or_else(|| panic!("no {label} row: {report}"))
            .split_whitespace()
            .collect::<Vec<_>>()
    };
    assert_eq!(row("arm"), ["arm", "magenta", "white"], "{report}");
    assert_eq!(row("change"), ["change", "moved", "unchanged"], "{report}");
    assert_eq!(row("a")[2], row("b")[2], "{report}");
}

#[test]
fn golden_repro_columns_unchanged_column_reported() {
    let case = case();
    check_columns(&repro(&case, &[], &[("constants.disc", 8.0)]).expect("repro ran"));
}

negative_control!(
    golden_repro_columns_unchanged_column_reported,
    "the white column moved through the disc (stripe = 32), so the change moves both symptoms",
    expected = "the white column was not reported unchanged",
    {
        let case = case();
        let through = [("constants.stripe", 32.0)];
        check_columns(
            &repro(
                &case,
                &through,
                &[("constants.stripe", 32.0), ("constants.disc", 8.0)],
            )
            .expect("repro ran"),
        );
    }
);

// --- A number spelled two ways is one value: the pair differs in no field ------------------------------------------

/// Arm a keeps the fixture's integer `disc: 0`; arm b sets `disc` to `b`, a float. `0.0` is the same number, so the
/// pair differs in no field and is refused.
fn check_same_number_refused(b: f64) {
    let case = case();
    let message =
        golden::single_differing_field(&case.config, &config(&case, &[("constants.disc", b)]))
            .expect_err("a pair differing only in a number's spelling was not refused");
    assert!(message.contains("differ in 0 field(s)"), "{message}");
}

#[test]
fn golden_repro_refuses_same_number_two_spellings() {
    check_same_number_refused(0.0);
}

negative_control!(
    golden_repro_refuses_same_number_two_spellings,
    "arm b given a different number (1.0) instead of 0 spelled 0.0",
    expected = "a pair differing only in a number's spelling was not refused",
    check_same_number_refused(1.0)
);

// --- A size arm that leaves a line outside its image is refused, naming the line and the arm ------------------------

/// Arm b sets `height` to `height`; the fixture's `row_32` lies inside a 64-pixel-high image and outside a 16-pixel
/// one. The pair is refused before rendering, naming the line and the arm, rather than read out of bounds.
fn check_line_outside_arm_refused(height: u32) {
    let case = case();
    let mut b = case.config.clone();
    b.set("height", json!(height)).unwrap();
    let message = golden::check_arms(&case, &[case.config.clone(), b])
        .expect_err("a line outside an arm's image was not refused");
    assert!(
        message.contains("line \"row_32\"") && message.contains("arm b"),
        "refused without naming the line and the arm: {message}"
    );
}

#[test]
fn golden_repro_refuses_line_outside_arm() {
    check_line_outside_arm_refused(16);
}

negative_control!(
    golden_repro_refuses_line_outside_arm,
    "arm b's height set to 48, which still holds row_32",
    expected = "a line outside an arm's image was not refused",
    check_line_outside_arm_refused(48)
);

mod repro_edges {
    //! QA tests for TASK-M0-06, re-check round: the edges of a one-field repro that changes the target's size. REQ-VAL-003
    //! asks that "a one-field pair reports the RGB profile along the line for each arm" (the task's acceptance line); a
    //! `width` or `height` arm is a one-field pair, so a line lying exactly on an arm's last row or column is inside that
    //! arm's image and must be reported, and a line one pixel past it is outside and must be refused, naming the line and
    //! the arm, not read out of bounds. Known answers come from the self-test shader's formulas
    //! (`fixtures/golden/selftest/gradient/gradient.wgsl`: R = min(x + step, 255), G = y, B = floor((x + y) / 2), in 8-bit
    //! steps). The case's `row_128` runs from (0, 128) to (255, 128). Each test has a registered negative control (R-176).

    use std::path::{Path, PathBuf};

    use serde_json::json;
    use validation::negative_control;
    use xtask::golden::{self, Case, Config, Renderer};

    use super::scratch::Scratch;

    fn repo_root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
    }

    fn selftest_case() -> Case {
        Case::load(
            &repo_root().join("fixtures/golden/selftest/gradient"),
            "selftest/gradient",
        )
        .expect("selftest/gradient loads")
    }

    fn with(case: &Case, field: &str, value: u32) -> Config {
        let mut c = case.config.clone();
        c.set(field, json!(value)).expect("field set");
        c
    }

    // --- A line on an arm's last row is inside it: the pair is reported, with the analytic profile ---------------------

    /// Arm b sets `height` to `height`. For 129, row 128 is the image's last row, so the repro runs and each arm's
    /// `row_128` profile is the analytic row y = 128 at step 0.
    fn check_last_row_reported(height: u32) {
        let case = selftest_case();
        let arms = [case.config.clone(), with(&case, "height", height)];
        let renderer = Renderer::new().unwrap_or_else(|e| panic!("{e}"));
        let repro = golden::repro(&case, arms, &renderer)
            .unwrap_or_else(|e| panic!("a line on the arm's last row was refused: {e}"));
        assert_eq!(repro.field, "height");
        let row: Vec<[u8; 3]> = (0..256u32)
            .map(|x| [x as u8, 128, ((x + 128) / 2) as u8])
            .collect();
        for arm in &repro.arms {
            assert!(
                arm.profiles[0] == row,
                "row_128 is not the analytic row y = 128"
            );
        }
    }

    #[test]
    fn qa_m006_repro_line_on_last_row_reported() {
        check_last_row_reported(129);
    }

    negative_control!(
        qa_m006_repro_line_on_last_row_reported,
        "arm b's height set to 128, one row short of row_128",
        expected = "a line on the arm's last row was refused",
        check_last_row_reported(128)
    );

    // --- A line one pixel past an arm's edge is refused, naming the line and the arm -----------------------------------

    /// Arm b sets `field` to `value`: height 128 leaves row 128 one row past the image, width 255 leaves the line's end
    /// (x = 255) one column past it. Refused before rendering, naming `row_128` and arm b.
    fn check_one_past_refused(field: &str, value: u32) {
        let case = selftest_case();
        let arms = [case.config.clone(), with(&case, field, value)];
        let message = golden::check_arms(&case, &arms)
            .expect_err("a line one pixel past the arm's image was not refused");
        assert!(
            message.contains("row_128") && message.contains("arm b"),
            "refused without naming the line and the arm: {message}"
        );
    }

    #[test]
    fn qa_m006_repro_line_one_past_edge_refused() {
        check_one_past_refused("height", 128);
        check_one_past_refused("width", 255);
    }

    negative_control!(
        qa_m006_repro_line_one_past_edge_refused,
        "arm b's height set to 129, which holds row_128",
        expected = "a line one pixel past the arm's image was not refused",
        check_one_past_refused("height", 129)
    );

    // --- Numbers are compared by value, exactly: two different integers are two values --------------------------------

    /// Arm a sets `constants.step` to `a`, arm b to `b`. Numbers are compared by value (REQ-VAL-003's "exactly one
    /// variable changed": `1` against `1.0` is no change), so two different integers are one changed field, including
    /// integers past f64's exact range (above i64::MAX, below -2^53), where a comparison through f64 would merge them.
    fn check_integers_differ(a: serde_json::Value, b: serde_json::Value) {
        let case = selftest_case();
        let mut arm_a = case.config.clone();
        arm_a.set("constants.step", a.clone()).expect("field set");
        let mut arm_b = case.config.clone();
        arm_b.set("constants.step", b.clone()).expect("field set");
        let field = golden::single_differing_field(&arm_a, &arm_b).unwrap_or_else(|e| {
            panic!("two different integers were taken as one value ({a} and {b}): {e}")
        });
        assert_eq!(field, "constants.step");
    }

    #[test]
    fn qa_m006_repro_distinct_large_integers_differ() {
        check_integers_differ(
            json!(9_223_372_036_854_775_808u64),
            json!(9_223_372_036_854_775_809u64),
        );
        check_integers_differ(
            json!(-9_007_199_254_740_993i64),
            json!(-9_007_199_254_740_992i64),
        );
    }

    negative_control!(
        qa_m006_repro_distinct_large_integers_differ,
        "the same integer in both arms",
        expected = "two different integers were taken as one value",
        check_integers_differ(
            json!(9_223_372_036_854_775_808u64),
            json!(9_223_372_036_854_775_808u64)
        )
    );

    // --- REQ-VAL-003: the profile along a line away from the image's edges ---------------------------------------------

    /// The analytic pixel of the self-test at `(x, y)` with `constants.step = step`.
    fn analytic(x: u32, y: u32, step: u32) -> [u8; 3] {
        [(x + step).min(255) as u8, y as u8, ((x + y) / 2) as u8]
    }

    /// Lines that touch neither x = 0 nor y = 0: a row, a column, a 45-degree diagonal and a row walked right to left. At
    /// one pixel per step of the longer axis each is exactly the pixels between its ends, so each arm's profile is the
    /// analytic gradient there at that arm's own step.
    fn check_interior_profiles(steps: [u32; 2]) {
        let mut case = selftest_case();
        let interior = [
            ("row_mid", [100, 40], [140, 40]),
            ("col_mid", [30, 50], [30, 90]),
            ("diag_mid", [20, 10], [60, 50]),
            ("row_mid_reversed", [140, 40], [100, 40]),
        ];
        case.lines = interior
            .iter()
            .map(|&(name, from, to)| golden::Line {
                name: name.into(),
                from,
                to,
            })
            .collect();
        let arms = [
            with(&case, "constants.step", 0),
            with(&case, "constants.step", 1),
        ];
        let renderer = Renderer::new().unwrap_or_else(|e| panic!("{e}"));
        let repro = golden::repro(&case, arms, &renderer).expect("repro ran");
        for (arm, step) in repro.arms.iter().zip(steps) {
            let expected: Vec<Vec<[u8; 3]>> = vec![
                (100..=140).map(|x| analytic(x, 40, step)).collect(),
                (50..=90).map(|y| analytic(30, y, step)).collect(),
                (0..=40).map(|k| analytic(20 + k, 10 + k, step)).collect(),
                (100..=140).rev().map(|x| analytic(x, 40, step)).collect(),
            ];
            assert!(
                arm.profiles == expected,
                "an interior line's profile is not the analytic gradient at step {step}"
            );
        }
    }

    #[test]
    fn qa_m006_repro_interior_line_profiles() {
        check_interior_profiles([0, 1]);
    }

    negative_control!(
        qa_m006_repro_interior_line_profiles,
        "the arms' steps swapped in the expectation",
        expected = "an interior line's profile is not the analytic gradient",
        check_interior_profiles([1, 0])
    );

    // --- The repro report gives each arm's configuration ---------------------------------------------------------------

    /// The Deliverables' repro report gives "the arms' configurations with the single differing field": a line per arm
    /// naming it and its render input (the shader, the fragment entry point, the size and the constant).
    fn check_report_configurations(report: &str) {
        for arm in ["arm a", "arm b"] {
            assert!(
                report.lines().any(|l| l.starts_with(arm)
                    && l.contains("gradient.wgsl")
                    && l.contains("fs_main")
                    && l.contains("256")
                    && l.contains("constants.step")),
                "the report does not give {arm}'s configuration: {report}"
            );
        }
    }

    fn selftest_report() -> String {
        let case = selftest_case();
        let arms = [
            with(&case, "constants.step", 0),
            with(&case, "constants.step", 1),
        ];
        let renderer = Renderer::new().unwrap_or_else(|e| panic!("{e}"));
        golden::repro(&case, arms, &renderer)
            .expect("repro ran")
            .report()
    }

    #[test]
    fn qa_m006_repro_report_gives_each_arm_configuration() {
        check_report_configurations(&selftest_report());
    }

    negative_control!(
        qa_m006_repro_report_gives_each_arm_configuration,
        "the report with arm b's configuration line removed",
        expected = "the report does not give arm b's configuration",
        check_report_configurations(
            &selftest_report()
                .lines()
                .filter(|l| !(l.starts_with("arm b") && l.contains("gradient.wgsl")))
                .collect::<Vec<_>>()
                .join("\n")
        )
    );

    // --- REQ-VAL-009: each symptom metric on a hand-filled image with known values -------------------------------------

    /// A 2x2 image, white, white, magenta, black: magenta counts 1, white is a fraction 0.5 and magenta 0.25 of it, and
    /// the red channel's mean is (255 + 255 + 255 + 0) / 4 = 191.25.
    fn check_symptoms_known(rgb: Vec<u8>) {
        let image = golden::Image {
            width: 2,
            height: 2,
            rgb,
        };
        let measure = |kind| {
            golden::Symptom {
                name: "s".into(),
                kind,
            }
            .measure(&image)
        };
        let got = [
            measure(golden::SymptomKind::Count([255, 0, 255])),
            measure(golden::SymptomKind::Fraction([255, 255, 255])),
            measure(golden::SymptomKind::Fraction([255, 0, 255])),
            measure(golden::SymptomKind::Mean(0)),
        ];
        assert_eq!(
            got,
            [1.0, 0.5, 0.25, 191.25],
            "a symptom metric is not its known value"
        );
    }

    #[test]
    fn qa_m006_symptom_metrics_known_values() {
        check_symptoms_known(vec![255, 255, 255, 255, 255, 255, 255, 0, 255, 0, 0, 0]);
    }

    negative_control!(
        qa_m006_symptom_metrics_known_values,
        "an all-white image in place of the known one",
        expected = "a symptom metric is not its known value",
        check_symptoms_known(vec![255; 12])
    );

    // --- Scratch folders ----------------------------------------------------------------------------------------------

    /// A fresh, empty scratch folder of this call's own: the process id and a per-process counter make it unique, so a
    /// test and its negative control (or any two calls) running in parallel never share, remove or overwrite one
    /// another's files (R-333). Deleted when the test passes, kept with its path printed when it fails (R-342).
    fn scratch_dir(name: &str) -> Scratch {
        let dir = Scratch::new(&format!("qa_m006_{name}"));
        std::fs::create_dir_all(&dir).expect("scratch created");
        dir
    }

    // --- The case format: a line is two pixels [x, y] inside the image, or the case is refused -------------------------

    /// A copy of `selftest/gradient` (256x256) whose one line runs from `from` to `to`, loaded; with its scratch folder,
    /// held until the caller's test ends.
    fn load_with_line(
        name: &str,
        from: serde_json::Value,
        to: serde_json::Value,
    ) -> (Result<Case, String>, Scratch) {
        let dir = scratch_dir(&format!("line_{name}"));
        let source = repo_root().join("fixtures/golden/selftest/gradient");
        for file in ["gradient.wgsl", "reference.png"] {
            std::fs::copy(source.join(file), dir.join(file)).expect("copied");
        }
        let mut json: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(source.join("case.json")).expect("read"))
                .expect("case.json parses");
        json["lines"] = json!({ "probe": { "from": from, "to": to } });
        std::fs::write(dir.join("case.json"), json.to_string()).expect("written");
        (Case::load(&dir, "selftest/probe"), dir)
    }

    /// Each (from, to) is refused at load: an end on x = 256 or y = 256 (one past a 256-pixel image), or a point that is
    /// not exactly two coordinates, which would otherwise be read as some other pixel.
    fn check_bad_lines_refused(lines: &[(serde_json::Value, serde_json::Value)]) {
        for (i, (from, to)) in lines.iter().enumerate() {
            if let (Ok(case), _dir) = load_with_line(&format!("bad{i}"), from.clone(), to.clone()) {
                panic!(
                "a line that is not two pixels inside the image was loaded: {from} to {to} as {:?} to {:?}",
                case.lines[0].from, case.lines[0].to
            );
            }
        }
    }

    #[test]
    fn qa_m006_case_line_outside_or_malformed_refused() {
        let (edge, _dir) = load_with_line("edge", json!([255, 255]), json!([0, 255]));
        let edge = edge.expect("a line on the last row loads");
        assert_eq!(
            (edge.lines[0].from, edge.lines[0].to),
            ([255, 255], [0, 255])
        );
        check_bad_lines_refused(&[
            (json!([0, 256]), json!([255, 256])),
            (json!([256, 0]), json!([256, 10])),
            (json!([0, 128, 5]), json!([255, 128])),
            (json!([-1, 128, 7]), json!([255, 128])),
            (json!([0.5, 128, 7]), json!([255, 128])),
        ]);
    }

    negative_control!(
        qa_m006_case_line_outside_or_malformed_refused,
        "a line on the image's last row given to the refusal check",
        expected = "a line that is not two pixels inside the image was loaded",
        check_bad_lines_refused(&[(json!([255, 255]), json!([0, 255]))])
    );

    // --- The diff output on hand-filled images with known values -------------------------------------------------------

    /// A 3x2 render against a 3x2 reference: pixel (0, 1) differs by 1 in red and pixel (2, 1) by 5 in green. The diff
    /// image is those per-channel differences; 2 of 6 pixels differ; the largest step is 5; the mean per-channel step is
    /// 6 / 18; the first differing pixel, in row order, is (0, 1).
    fn check_diff_known(render_rgb: Vec<u8>) {
        let reference = golden::Image {
            width: 3,
            height: 2,
            rgb: vec![10; 18],
        };
        let render = golden::Image {
            width: 3,
            height: 2,
            rgb: render_rgb,
        };
        let d = golden::diff(&render, &reference).expect("same size");
        let mut expected_image = vec![0u8; 18];
        expected_image[9] = 1;
        expected_image[16] = 5;
        assert!(
            d.image.rgb == expected_image
                && (d.image.width, d.image.height) == (3, 2)
                && d.max_step == 5
                && d.differing == 2
                && d.pixels == 6
                && d.mean_step == 6.0 / 18.0
                && d.first == Some((0, 1)),
            "the diff is not its known value: {d:?}"
        );
    }

    #[test]
    fn qa_m006_diff_known_values() {
        let mut render = vec![10u8; 18];
        render[9] = 11; // (0, 1) red, +1
        render[16] = 5; // (2, 1) green, -5
        check_diff_known(render);
    }

    negative_control!(
        qa_m006_diff_known_values,
        "a render identical to its reference",
        expected = "the diff is not its known value",
        check_diff_known(vec![10; 18])
    );

    // --- The case format: symptoms -------------------------------------------------------------------------------------

    /// A copy of `selftest/gradient` with `symptoms` replaced, loaded; with its scratch folder, held until the caller's
    /// test ends.
    fn load_with_symptoms(
        name: &str,
        symptoms: serde_json::Value,
    ) -> (Result<Case, String>, Scratch) {
        let dir = scratch_dir(&format!("symptoms_{name}"));
        let source = repo_root().join("fixtures/golden/selftest/gradient");
        for file in ["gradient.wgsl", "reference.png"] {
            std::fs::copy(source.join(file), dir.join(file)).expect("copied");
        }
        let mut json: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(source.join("case.json")).expect("read"))
                .expect("case.json parses");
        json["symptoms"] = symptoms;
        std::fs::write(dir.join("case.json"), json.to_string()).expect("written");
        (Case::load(&dir, "selftest/symptoms"), dir)
    }

    /// A mean over each of the three channels, r, g and b, loads, and on a 1x1 image (10, 20, 30) measures 10, 20, 30.
    fn check_channel_means(pixel: [u8; 3]) {
        let (case, _dir) = load_with_symptoms(
            "means",
            json!([
                { "name": "r", "kind": "mean", "channel": "r" },
                { "name": "g", "kind": "mean", "channel": "g" },
                { "name": "b", "kind": "mean", "channel": "b" }
            ]),
        );
        let case = case.unwrap_or_else(|e| panic!("a mean over r, g or b was refused: {e}"));
        let image = golden::Image {
            width: 1,
            height: 1,
            rgb: pixel.to_vec(),
        };
        let got: Vec<f64> = case.symptoms.iter().map(|s| s.measure(&image)).collect();
        assert_eq!(
            got,
            [10.0, 20.0, 30.0],
            "a channel mean is not that channel's value"
        );
    }

    #[test]
    fn qa_m006_symptom_each_channel_mean() {
        check_channel_means([10, 20, 30]);
    }

    negative_control!(
        qa_m006_symptom_each_channel_mean,
        "the pixel's channels reversed",
        expected = "a channel mean is not that channel's value",
        check_channel_means([30, 20, 10])
    );

    /// Each `rgb` is refused at load: a colour is exactly three channels in 0..=255, and one that is not would otherwise
    /// be counted as some other colour.
    fn check_bad_rgb_refused(colours: &[serde_json::Value]) {
        for (i, rgb) in colours.iter().enumerate() {
            let symptoms = json!([{ "name": "c", "kind": "count", "rgb": rgb }]);
            if let (Ok(case), _dir) = load_with_symptoms(&format!("bad{i}"), symptoms) {
                panic!(
                    "a colour that is not three channels in 0..=255 was loaded: {rgb} as {:?}",
                    case.symptoms[0].kind
                );
            }
        }
    }

    #[test]
    fn qa_m006_case_symptom_colour_malformed_refused() {
        let (case, _dir) = load_with_symptoms(
            "ok",
            json!([{ "name": "c", "kind": "count", "rgb": [255, 0, 255] }]),
        );
        case.expect("a three-channel colour loads");
        check_bad_rgb_refused(&[
            json!([255, 0]),
            json!([300, 255, 0, 255]),
            json!([-1, 255, 0, 255]),
            json!([0.5, 255, 0, 255]),
        ]);
    }

    negative_control!(
        qa_m006_case_symptom_colour_malformed_refused,
        "a three-channel colour given to the refusal check",
        expected = "a colour that is not three channels in 0..=255 was loaded",
        check_bad_rgb_refused(&[json!([255, 0, 255])])
    );
}
