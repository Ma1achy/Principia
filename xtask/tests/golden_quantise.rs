//! Golden output quantised in the shader, and the per-backend fallback (TASK-M0-43; REQ-VAL-176; R-269, R-287, R-296).
//!
//! R-269's half-way fragment, `fixtures/golden/quantise/halfway`, rendered with its output quantised in the runner's
//! shader, matches its own backend's reference: it keeps one per backend, a golden near a tie (R-296). The evidence
//! that the quantisation works: on each backend the stored levels are the fragment's own f32 output rounded half to
//! even, exact ties (R × 255 exactly x + 0.5) included, and lavapipe's quantised bytes equal its automatic ones. Its
//! control, `halfway_automatic`, stored through the backend's automatic float-to-unorm conversion, keeps one reference
//! per backend, and the two differ by one step, in R only. The fallback: a case with Metal and Vulkan references passes
//! a render against the reference of the backend it rendered on and fails it against the other's; a case with no
//! reference for the backend it rendered on fails naming that backend; and a case leaving the rounding to the backend
//! with one reference across backends is refused.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};
use validation::negative_control;
use xtask::golden::{self, Case, Driver, Image, Output, Renderer, BACKENDS};

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn quantise_dir() -> PathBuf {
    repo_root().join("fixtures/golden/quantise")
}

/// A case of the repo's `quantise` suite, loaded.
fn load(case: &str) -> Case {
    Case::load(&quantise_dir().join(case), &format!("quantise/{case}"))
        .unwrap_or_else(|e| panic!("{e}"))
}

/// A scratch directory of this test binary's own, emptied.
fn scratch(name: &str) -> PathBuf {
    let dir = validation::kept_path!(format!("golden_quantise_{name}"));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("scratch directory created");
    dir
}

/// The control case's reference for `backend`, read.
fn automatic_reference(backend: &str) -> Image {
    Image::read_png(&quantise_dir().join(format!("halfway_automatic/{backend}.png")))
        .unwrap_or_else(|e| panic!("{e}"))
}

/// A driver CI renders on, named by its backend: Metal, or lavapipe.
fn driver(backend: &str) -> Driver {
    match backend {
        "metal" => Driver {
            backend: "metal",
            name: "Apple M1".to_owned(),
        },
        _ => Driver {
            backend: "vulkan",
            name: "llvmpipe (LLVM 17.0.6, 256 bits)".to_owned(),
        },
    }
}

// --- The fallback: each backend's render against its own reference, and against the other's ------------------------

/// Judges the control case's `rendered_on` reference, as the render made on `rendered_on`, against the reference for
/// `own` (which must pass) and for `other` (which must fail, one step off).
fn check_own_and_other(rendered_on: &str, own: &str, other: &str) {
    let case = load("halfway_automatic");
    let render = automatic_reference(rendered_on);
    let mine = golden::judge(&case, &driver(own), &render).unwrap_or_else(|e| panic!("{e}"));
    assert!(
        mine.within && mine.ok,
        "a {rendered_on} render failed against the {own} reference (max step {})",
        mine.diff.max_step
    );
    assert_eq!(mine.backend, own, "the outcome names another backend");
    let theirs = golden::judge(&case, &driver(other), &render).unwrap_or_else(|e| panic!("{e}"));
    assert!(
        !theirs.within,
        "a {rendered_on} render passed against the {other} reference"
    );
    assert_eq!(
        theirs.diff.max_step, 1,
        "the {other} reference is not one step off"
    );
}

#[test]
fn golden_per_backend_reference_passes_own_fails_other() {
    check_own_and_other("metal", "metal", "vulkan");
    check_own_and_other("vulkan", "vulkan", "metal");
}

negative_control!(
    golden_per_backend_reference_passes_own_fails_other,
    "the Metal render judged against the Metal reference in the other backend's place",
    expected = "a metal render passed against the metal reference",
    check_own_and_other("metal", "metal", "metal")
);

// --- A missing reference for the running backend fails naming it -------------------------------------------------

/// The control case copied under a scratch root with `reference` set to `references`, loaded, and the Metal reference
/// judged as a render made on `backend`.
fn judge_with_references(name: &str, references: Value, backend: &str) -> Result<(), String> {
    let dir = scratch(name).join("halfway_automatic");
    fs::create_dir_all(&dir).unwrap();
    for file in ["metal.png", "vulkan.png"] {
        fs::copy(
            quantise_dir().join("halfway_automatic").join(file),
            dir.join(file),
        )
        .unwrap();
    }
    let path = dir.join("case.json");
    let mut case: Value = serde_json::from_str(
        &fs::read_to_string(quantise_dir().join("halfway_automatic/case.json")).unwrap(),
    )
    .unwrap();
    case["reference"] = references;
    case["render"]["shader"] = json!("unused.wgsl");
    fs::write(&path, case.to_string()).unwrap();
    let case = Case::load(&dir, "quantise/halfway_automatic")?;
    golden::judge(&case, &driver(backend), &automatic_reference("metal")).map(|_| ())
}

fn check_missing_names_backend(result: Result<(), String>) {
    let message = result.expect_err("a render with no reference for its backend was judged");
    assert!(
        message.contains("no reference for backend vulkan"),
        "refused without naming the backend: {message}"
    );
}

#[test]
fn golden_missing_backend_reference_names_backend() {
    check_missing_names_backend(judge_with_references(
        "missing",
        json!({ "metal": "metal.png" }),
        "vulkan",
    ));
}

negative_control!(
    golden_missing_backend_reference_names_backend,
    "the case given its Vulkan reference",
    expected = "a render with no reference for its backend was judged",
    check_missing_names_backend(judge_with_references(
        "ctl_missing",
        json!({ "metal": "metal.png", "vulkan": "vulkan.png" }),
        "vulkan",
    ))
);

// --- A reference object naming no backend is refused --------------------------------------------------------------

fn check_empty_references_refused(result: Result<(), String>) {
    let message = result.expect_err("a case whose reference object names no backend was loaded");
    assert!(
        message.contains(
            "`reference` is neither a file name nor an object naming one file per backend"
        ),
        "refused for another reason: {message}"
    );
}

#[test]
fn golden_empty_reference_object_refused() {
    check_empty_references_refused(judge_with_references("empty", json!({}), "metal"));
}

negative_control!(
    golden_empty_reference_object_refused,
    "the reference object naming the Metal reference",
    expected = "a case whose reference object names no backend was loaded",
    check_empty_references_refused(judge_with_references(
        "ctl_empty",
        json!({ "metal": "metal.png" }),
        "metal",
    ))
);

// --- Leaving the rounding to the backend needs one reference per backend ------------------------------------------

fn check_automatic_shared_refused(result: Result<(), String>) {
    let message = result.expect_err("an automatic-output case with one reference was loaded");
    assert!(
        message.contains("keeps one reference per backend"),
        "refused for another reason: {message}"
    );
}

#[test]
fn golden_automatic_output_needs_per_backend_references() {
    check_automatic_shared_refused(judge_with_references(
        "automatic_shared",
        json!("metal.png"),
        "metal",
    ));
}

negative_control!(
    golden_automatic_output_needs_per_backend_references,
    "the automatic-output case given one reference per backend",
    expected = "an automatic-output case with one reference was loaded",
    check_automatic_shared_refused(judge_with_references(
        "ctl_automatic_shared",
        json!({ "metal": "metal.png", "vulkan": "vulkan.png" }),
        "metal",
    ))
);

// --- R-269's measurement, as the control's references: one step apart in R -----------------------------------------

/// Checks the control's references for `a` and `b` differ by exactly one step, in R only.
fn check_one_step_in_r(a: &str, b: &str) {
    let diff = golden::diff(&automatic_reference(a), &automatic_reference(b)).unwrap();
    assert_eq!(
        diff.max_step, 1,
        "the {a} and {b} automatic references are not one step apart"
    );
    let off_r = diff
        .image
        .rgb
        .as_chunks::<3>()
        .0
        .iter()
        .any(|p| p[1] != 0 || p[2] != 0);
    assert!(
        !off_r,
        "the {a} and {b} automatic references differ in G or B"
    );
}

#[test]
fn golden_automatic_references_one_step_apart() {
    check_one_step_in_r(BACKENDS[0], BACKENDS[1]);
}

negative_control!(
    golden_automatic_references_one_step_apart,
    "the Metal reference compared with itself",
    expected = "automatic references are not one step apart",
    check_one_step_in_r("metal", "metal")
);

// --- The summary's line comparing a case's per-backend references --------------------------------------------------

/// Checks the line comparing the references of `case` (`<suite>/<case>`) with each other is `expected`.
fn check_cross_backend(case: &str, expected: Option<&str>) {
    let (suite, name) = case.split_once('/').unwrap();
    let dir = repo_root().join("fixtures/golden").join(suite).join(name);
    let case = Case::load(&dir, case).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        golden::cross_backend(&case)
            .unwrap_or_else(|e| panic!("{e}"))
            .as_deref(),
        expected,
        "the cross-backend line of {}",
        case.name
    );
}

#[test]
fn golden_cross_backend_line_compares_references() {
    check_cross_backend(
        "quantise/halfway_automatic",
        Some("references metal and vulkan differ by max step 1 on 32768 of 65536 pixels"),
    );
    check_cross_backend(
        "quantise/halfway",
        Some("references metal and vulkan differ by max step 1 on 24064 of 65536 pixels"),
    );
    check_cross_backend("selftest/gradient", None);
}

negative_control!(
    golden_cross_backend_line_compares_references,
    "the half-way case's line expected to be the control's",
    expected = "the cross-backend line of quantise/halfway",
    check_cross_backend(
        "quantise/halfway",
        Some("references metal and vulkan differ by max step 1 on 32768 of 65536 pixels"),
    )
);

// --- Near-tie cases: compared on CI's drivers, reported elsewhere --------------------------------------------------

/// Another Vulkan driver than lavapipe: a discrete card.
fn other_vulkan() -> Driver {
    Driver {
        backend: "vulkan",
        name: "NVIDIA GeForce RTX 2080 SUPER".to_owned(),
    }
}

/// The case's reference for `driver`'s backend with one byte changed, as a render on `driver`, judged: the outcome.
fn judge_one_byte_off(case: &str, driver: &Driver) -> golden::Outcome {
    let case = load(case);
    let mut render = Image::read_png(case.reference_for(driver.backend).unwrap()).unwrap();
    render.rgb[0] ^= 1;
    golden::judge(&case, driver, &render).unwrap_or_else(|e| panic!("{e}"))
}

/// The held drivers are exactly Metal and lavapipe.
#[test]
fn golden_near_tie_held_drivers_are_metal_and_lavapipe() {
    assert!(driver("metal").held() && driver("vulkan").held());
    assert!(!other_vulkan().held());
    let dx12 = Driver {
        backend: "dx12",
        name: "llvmpipe".to_owned(),
    };
    assert!(!dx12.held(), "a non-Vulkan adapter named llvmpipe is held");
}

/// A per-backend case, one byte off, on `driver`: fails when the driver is held, is reported when it is not. Checks the
/// outcome against `held`.
fn check_near_tie_one_byte(driver: &Driver, held: bool) {
    let o = judge_one_byte_off("halfway", driver);
    assert!(
        o.diff.max_step == 1 && o.diff.differing == 1,
        "one byte off"
    );
    assert_eq!(
        (o.reported, o.ok),
        (!held, !held),
        "on {} a per-backend case one byte off gave the wrong outcome; expected {}",
        driver.name,
        if held { "a failure" } else { "a report" }
    );
    assert_eq!(o.driver, driver.name, "the outcome names another driver");
}

#[test]
fn golden_near_tie_held_driver_fails_one_byte() {
    check_near_tie_one_byte(&driver("metal"), true);
    check_near_tie_one_byte(&driver("vulkan"), true);
}

negative_control!(
    golden_near_tie_held_driver_fails_one_byte,
    "a runner that reports the case on lavapipe too, as it does on another driver",
    expected = "expected a report",
    check_near_tie_one_byte(&driver("vulkan"), false)
);

#[test]
fn golden_near_tie_other_driver_reports_step_and_pixels() {
    check_near_tie_one_byte(&other_vulkan(), false);
}

negative_control!(
    golden_near_tie_other_driver_reports_step_and_pixels,
    "a runner that compares the case on another Vulkan driver to pass or fail",
    expected = "expected a failure",
    check_near_tie_one_byte(&other_vulkan(), true)
);

/// The case under `fixtures/golden/<suite_case>`, one byte far off, on `driver`: it must be failed, not reported.
fn check_fails_not_reported(suite_case: &str, driver: &Driver) {
    let case = Case::load(
        &repo_root().join("fixtures/golden").join(suite_case),
        suite_case,
    )
    .unwrap_or_else(|e| panic!("{e}"));
    let mut render = Image::read_png(case.reference_for("vulkan").unwrap()).unwrap();
    render.rgb[0] ^= 0x40;
    let o = golden::judge(&case, driver, &render).unwrap_or_else(|e| panic!("{e}"));
    assert!(
        !o.reported && !o.ok,
        "{suite_case} one byte off was reported, not failed, on {}",
        driver.name
    );
}

#[test]
fn golden_near_tie_one_reference_still_fails_elsewhere() {
    check_fails_not_reported("selftest/gradient", &other_vulkan());
}

negative_control!(
    golden_near_tie_one_reference_still_fails_elsewhere,
    "the per-backend case in the one-reference case's place",
    expected = "was reported, not failed",
    check_fails_not_reported("quantise/halfway", &other_vulkan())
);

// --- Lavapipe's quantised reference is its automatic one --------------------------------------------------------

/// Checks the half-way case's reference for `backend`, quantised in the shader, is byte for byte the control's, stored
/// through the backend's automatic conversion.
fn check_quantised_equals_automatic(backend: &str) {
    let quantised = Image::read_png(&quantise_dir().join(format!("halfway/{backend}.png")))
        .unwrap_or_else(|e| panic!("{e}"));
    let diff = golden::diff(&quantised, &automatic_reference(backend)).unwrap();
    assert_eq!(
        diff.differing, 0,
        "{backend}'s quantised reference differs from its automatic one on {} pixels (max step {})",
        diff.differing, diff.max_step
    );
}

#[test]
fn golden_halfway_vulkan_quantised_equals_automatic() {
    check_quantised_equals_automatic("vulkan");
}

negative_control!(
    golden_halfway_vulkan_quantised_equals_automatic,
    "Metal's references, whose automatic conversion rounds each exact tie up",
    expected = "metal's quantised reference differs from its automatic one",
    check_quantised_equals_automatic("metal")
);

// --- On this machine's backend -------------------------------------------------------------------------------------

/// The backend that is not `backend`: the controls judge a render against its reference.
#[cfg(feature = "controls")]
fn other(backend: &str) -> &'static str {
    match backend {
        "metal" => "vulkan",
        _ => "metal",
    }
}

/// Renders R-269's fragment with `output` on this machine's backend, and returns its largest step from the reference
/// `reference(backend)` names, `backend` being the one it rendered on.
fn render_step(output: Output, reference: impl Fn(&str) -> PathBuf) -> u8 {
    let case = load("halfway");
    let renderer = Renderer::new().unwrap_or_else(|e| panic!("{e}"));
    let render = renderer
        .render_output(&case.dir, &case.config, output)
        .unwrap_or_else(|e| panic!("{e}"));
    let reference = Image::read_png(&reference(renderer.backend)).unwrap_or_else(|e| panic!("{e}"));
    golden::diff(&render, &reference).unwrap().max_step
}

/// Checks the quantised render matches the half-way case's reference for the backend `pick` names.
fn check_quantised_matches_reference(pick: fn(&str) -> &str) {
    let step = render_step(Output::Quantised, |backend| {
        load("halfway")
            .reference_for(pick(backend))
            .unwrap()
            .to_path_buf()
    });
    assert_eq!(
        step, 0,
        "the quantised half-way render is {step} step(s) from the reference"
    );
}

#[test]
fn golden_halfway_quantised_matches_backend_reference() {
    check_quantised_matches_reference(|backend| backend);
}

negative_control!(
    golden_halfway_quantised_matches_backend_reference,
    "the quantised render judged against the other backend's reference",
    expected = "the quantised half-way render is 1 step(s) from the reference",
    check_quantised_matches_reference(other)
);

/// Checks the automatic render matches the control's reference for the backend `pick` names.
fn check_automatic_matches_reference(pick: fn(&str) -> &str) {
    let step = render_step(Output::Automatic, |backend| {
        quantise_dir().join(format!("halfway_automatic/{}.png", pick(backend)))
    });
    assert_eq!(
        step, 0,
        "the automatic half-way render is {step} step(s) from the reference"
    );
}

#[test]
fn golden_halfway_automatic_matches_backend_reference() {
    check_automatic_matches_reference(|backend| backend);
}

negative_control!(
    golden_halfway_automatic_matches_backend_reference,
    "the automatic render judged against the other backend's reference",
    expected = "the automatic half-way render is 1 step(s) from the reference",
    check_automatic_matches_reference(other)
);

// --- The quantise pass rounds the fragment's own output half to even, exact ties included -------------------------

/// Checks every level the quantise pass stores, in R, G and B, is `round` of the fragment's own f32 output scaled to
/// 0..255, reading those floats back from the device, and that R holds exact f32 ties (R × 255 exactly x + 0.5), so
/// the check covers the tie-break. Prints the evidence.
fn check_quantise_rounding(round: fn(f32) -> f32) {
    let case = load("halfway");
    let renderer = Renderer::new().unwrap_or_else(|e| panic!("{e}"));
    let floats = renderer
        .render_float(&case.dir, &case.config)
        .unwrap_or_else(|e| panic!("{e}"));
    let quantised = renderer
        .render_output(&case.dir, &case.config, Output::Quantised)
        .unwrap_or_else(|e| panic!("{e}"));
    let automatic = renderer
        .render_output(&case.dir, &case.config, Output::Automatic)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        floats.len(),
        quantised.rgb.len() / 3,
        "the float render's size"
    );
    let width = quantised.width as usize;
    let mut tie_columns = std::collections::BTreeSet::new();
    let mut ties = 0;
    for (i, pixel) in floats.iter().enumerate() {
        let (x, y) = (i % width, i / width);
        for (c, channel) in pixel[..3].iter().enumerate() {
            let v = channel.clamp(0.0, 1.0) * 255.0;
            let expected = round(v) as u8;
            let stored = quantised.rgb[3 * i + c];
            assert_eq!(
                stored, expected,
                "the quantised level at ({x}, {y}) channel {c} is {stored}; the rounding gives {expected} (v = {v:?})"
            );
            if c == 0 && v.fract() == 0.5 {
                ties += 1;
                tie_columns.insert(x);
            }
        }
    }
    assert!(ties > 0, "the half-way render holds no exact f32 tie in R");
    let apart = golden::diff(&quantised, &automatic).unwrap();
    println!(
        "golden_quantise: {}: every stored level of quantise/halfway is its f32 value x 255 rounded half to even \
         ({} pixels); {ties} pixels in R, on {} columns, are exact f32 ties (R x 255 = x + 0.5), each stored at the \
         even level; quantised against automatic: {} pixels differ, max step {}",
        renderer.backend,
        floats.len(),
        tie_columns.len(),
        apart.differing,
        apart.max_step
    );
}

#[test]
fn golden_halfway_quantise_rounds_half_to_even() {
    check_quantise_rounding(f32::round_ties_even);
}

negative_control!(
    golden_halfway_quantise_rounds_half_to_even,
    "the stored levels checked against rounding each tie up",
    expected = "the rounding gives",
    check_quantise_rounding(f32::round)
);

mod fragment_quantise {
    //! Tests for quantising fragment output in the shader, written from the requirement, not the runner.
    //!
    //! - Fragment output on the golden path quantises in the shader, rounding half to even: fed a known f32 input, every
    //!   stored level is that input, clamped to 0..1 and scaled by 255, rounded half to even. The inputs are chosen on the
    //!   host, bit for bit, so no fragment arithmetic (fast-math or not) sits before the rounding: at exact f32 ties
    //!   (`v × 255` exactly `k + 0.5`) the level is the even one, one ulp either side it is the nearest one.
    //! - Off a tie, the quantisation changes nothing: its bytes equal the backend's automatic conversion's.
    //! - The fallback, end to end through the runner: a case keeping one reference per backend is judged against the
    //!   reference of the backend it rendered on, fails when that one is wrong, and fails naming the backend when it has
    //!   none; each per-backend reference needs its own BASELINES.md row.
    //! - One reference across backends is the rule and per-backend references the exception: in the repo's fixtures, a
    //!   case with per-backend references is only one the PR names, and its references do differ.
    //!
    //! Each test has its negative control.

    use std::fs;
    use std::path::{Path, PathBuf};

    use sha2::{Digest, Sha256};
    use validation::negative_control;
    use xtask::golden::{self, Case, Image, Output, References, Renderer};

    fn repo_root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
    }

    /// A scratch directory of this test's own, emptied.
    fn scratch(name: &str) -> PathBuf {
        let dir = validation::kept_path!(format!("quantise_{name}"));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("scratch directory created");
        dir
    }

    // --- Inputs chosen on the host --------------------------------------------------------------------------------------

    /// The level the quantisation must give: `v` clamped to 0..1, scaled by 255 in f32, rounded half to even.
    fn level_half_even(v: f32) -> u8 {
        (v.clamp(0.0, 1.0) * 255.0).round_ties_even() as u8
    }

    /// An f32 `v` whose f32 product `v × 255` is exactly `k + 0.5`, searched a few ulps around `(k + 0.5) / 255`.
    fn tie_input(k: u32) -> Option<f32> {
        let target = k as f32 + 0.5;
        let centre = target / 255.0;
        let (mut lo, mut hi) = (centre, centre);
        for _ in 0..64 {
            if lo * 255.0 == target {
                return Some(lo);
            }
            if hi * 255.0 == target {
                return Some(hi);
            }
            lo = lo.next_down();
            hi = hi.next_up();
        }
        None
    }

    /// The pixel grid the qa fragment writes: two rows of 256 columns, three channels each, as f32 inputs.
    ///
    /// Row 0, column k < 255 with a tie input: R the exact tie, G one ulp below it (in `v`, product below `k + 0.5`), B one
    /// ulp above it. Row 1: R `(k + 0.25) / 255`, G `(k + 0.75) / 255`, B `k / 255`, all off a tie. Column 255: out of range
    /// and the ends, -0.5, 1.5, 1.0 in row 0 and 0.0, -0.0, 2.0 in row 1. A column with no tie input holds row 1's values
    /// in row 0 too.
    struct Grid {
        rows: [[[f32; 256]; 3]; 2],
        tie_columns: Vec<u32>,
    }

    fn grid() -> Grid {
        let mut rows = [[[0.0f32; 256]; 3]; 2];
        let mut tie_columns = Vec::new();
        for k in 0..255u32 {
            let kf = k as f32;
            let off = [(kf + 0.25) / 255.0, (kf + 0.75) / 255.0, kf / 255.0];
            for c in 0..3 {
                rows[1][c][k as usize] = off[c];
                rows[0][c][k as usize] = off[c];
            }
            if let Some(t) = tie_input(k) {
                let target = kf + 0.5;
                let mut below = t;
                while below * 255.0 >= target {
                    below = below.next_down();
                }
                let mut above = t;
                while above * 255.0 <= target {
                    above = above.next_up();
                }
                rows[0][0][k as usize] = t;
                rows[0][1][k as usize] = below;
                rows[0][2][k as usize] = above;
                tie_columns.push(k);
            }
        }
        rows[0][0][255] = -0.5;
        rows[0][1][255] = 1.5;
        rows[0][2][255] = 1.0;
        rows[1][0][255] = 0.0;
        rows[1][1][255] = -0.0;
        rows[1][2][255] = 2.0;
        Grid { rows, tie_columns }
    }

    /// The WGSL fragment writing `grid`, each value a `bitcast` of its bits, so the shader does no arithmetic on it.
    fn grid_wgsl(grid: &Grid) -> String {
        let mut src = String::new();
        for (y, row) in grid.rows.iter().enumerate() {
            for (c, values) in row.iter().enumerate() {
                let bits: Vec<String> =
                    values.iter().map(|v| format!("{}u", v.to_bits())).collect();
                src.push_str(&format!(
                    "var<private> QA_{y}_{c}: array<u32, 256> = array<u32, 256>({});\n",
                    bits.join(", ")
                ));
            }
        }
        src.push_str(
        "@fragment\nfn fs_main(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {\n\
         \x20   let x = u32(pos.x);\n\
         \x20   if u32(pos.y) == 0u {\n\
         \x20       return vec4<f32>(bitcast<f32>(QA_0_0[x]), bitcast<f32>(QA_0_1[x]), bitcast<f32>(QA_0_2[x]), 1.0);\n\
         \x20   }\n\
         \x20   return vec4<f32>(bitcast<f32>(QA_1_0[x]), bitcast<f32>(QA_1_1[x]), bitcast<f32>(QA_1_2[x]), 1.0);\n\
         }\n",
    );
        src
    }

    /// Writes the grid's case under `dir` (its references named, not written) and loads it.
    fn grid_case(dir: &Path, grid: &Grid) -> Case {
        fs::write(dir.join("grid.wgsl"), grid_wgsl(grid)).unwrap();
        let case = serde_json::json!({
            "render": { "shader": "grid.wgsl", "fragment": "fs_main", "width": 256, "height": 2 },
            "reference": { "metal": "metal.png", "vulkan": "vulkan.png" },
            "tolerance": "REQ-VAL-138",
            "expect": "pass"
        });
        fs::write(dir.join("case.json"), case.to_string()).unwrap();
        Case::load(dir, "qa/grid").unwrap_or_else(|e| panic!("{e}"))
    }

    // --- Quantised in the shader: half to even, exact ties included -----------------------------------------------------

    /// Renders the grid quantised on this machine's backend and checks every stored level against `round` of its input.
    fn check_grid_levels(name: &str, round: fn(f32) -> u8) {
        let grid = grid();
        assert!(
            !grid.tie_columns.is_empty(),
            "no column holds an exact f32 tie input"
        );
        // The host rounding is the requirement's: an exact tie goes to the even level, whatever its column's parity.
        for &k in &grid.tie_columns {
            assert_eq!(
                u32::from(level_half_even(grid.rows[0][0][k as usize])),
                k + (k % 2),
                "host tie"
            );
        }
        let dir = scratch(name);
        let case = grid_case(&dir, &grid);
        let renderer = Renderer::new().unwrap_or_else(|e| panic!("{e}"));
        let image = renderer
            .render_output(&case.dir, &case.config, Output::Quantised)
            .unwrap_or_else(|e| panic!("{e}"));
        for (y, row) in grid.rows.iter().enumerate() {
            for (c, values) in row.iter().enumerate() {
                for (x, &v) in values.iter().enumerate() {
                    let stored = image.pixel(x as u32, y as u32)[c];
                    let expected = round(v);
                    assert_eq!(
                    stored,
                    expected,
                    "on {}: the level stored at ({x}, {y}) channel {c} is {stored}, not {expected}, for input {v:?} \
                     (bits {:#010x}, v x 255 = {:?})",
                    renderer.backend,
                    v.to_bits(),
                    v * 255.0
                );
                }
            }
        }
        println!(
        "{}: quantised grid matches half-to-even on all {} channel values; {} exact f32 tie columns",
        renderer.backend,
        256 * 2 * 3,
        grid.tie_columns.len()
    );
    }

    #[test]
    fn quantised_levels_round_half_to_even() {
        check_grid_levels("levels", level_half_even);
    }

    negative_control!(
        quantised_levels_round_half_to_even,
        "the stored levels checked against rounding each tie away from zero",
        expected = "channel 0 is",
        check_grid_levels("levels_ctl", |v| (v.clamp(0.0, 1.0) * 255.0).round() as u8)
    );

    // --- Off a tie, quantising changes nothing ----------------------------------------------------------------------

    /// Renders the grid quantised and through the automatic conversion, and checks they agree byte for byte on row 1
    /// (every value off a tie), comparing quantised channel `c` with automatic channel `pair[c]`.
    fn check_off_tie_matches_automatic(name: &str, pair: [usize; 3]) {
        let grid = grid();
        let dir = scratch(name);
        let case = grid_case(&dir, &grid);
        let renderer = Renderer::new().unwrap_or_else(|e| panic!("{e}"));
        let quantised = renderer
            .render_output(&case.dir, &case.config, Output::Quantised)
            .unwrap_or_else(|e| panic!("{e}"));
        let automatic = renderer
            .render_output(&case.dir, &case.config, Output::Automatic)
            .unwrap_or_else(|e| panic!("{e}"));
        for x in 0..256u32 {
            let q = quantised.pixel(x, 1);
            let a = automatic.pixel(x, 1);
            for c in 0..3 {
                assert_eq!(
                    q[c], a[pair[c]],
                    "on {}: off a tie, quantised and automatic differ at ({x}, 1) channel {c}",
                    renderer.backend
                );
            }
        }
    }

    #[test]
    fn off_tie_quantised_equals_automatic() {
        check_off_tie_matches_automatic("off_tie", [0, 1, 2]);
    }

    negative_control!(
        off_tie_quantised_equals_automatic,
        "quantised R, (k + 0.25) / 255, compared with automatic G, (k + 0.75) / 255: a level apart",
        expected = "quantised and automatic differ",
        check_off_tie_matches_automatic("off_tie_ctl", [1, 1, 2])
    );

    // --- The fallback end to end: `run_suite` on a scratch root ---------------------------------------------------------

    /// The other backend than `backend`.
    fn other(backend: &str) -> &'static str {
        if backend == "metal" {
            "vulkan"
        } else {
            "metal"
        }
    }

    fn sha(path: &Path) -> String {
        format!("{:x}", Sha256::digest(fs::read(path).unwrap()))
    }

    /// A scratch root holding suite `qa`, case `grid`, with per-backend references: `own` is written as the running
    /// backend's reference and `theirs` as the other's (either left out when `None`). BASELINES.md holds a row per
    /// reference written, unless `rows` names the rows to write. Returns the root and the running backend.
    fn scratch_root(
        name: &str,
        own: Option<&Image>,
        theirs: Option<&Image>,
        rows: Option<&[&str]>,
    ) -> (PathBuf, &'static str) {
        let root = scratch(name);
        let dir = root.join("fixtures/golden/qa/grid");
        fs::create_dir_all(&dir).unwrap();
        let grid = grid();
        fs::write(dir.join("grid.wgsl"), grid_wgsl(&grid)).unwrap();
        let running = Renderer::new().unwrap_or_else(|e| panic!("{e}")).backend;
        let mut references = serde_json::Map::new();
        let mut hashes = Vec::new();
        for (backend, image) in [(running, own), (other(running), theirs)] {
            if let Some(image) = image {
                let file = format!("{backend}.png");
                image.write_png(&dir.join(&file)).unwrap();
                references.insert(backend.to_owned(), serde_json::Value::String(file.clone()));
                hashes.push((format!("qa/grid@{backend}"), sha(&dir.join(&file))));
            }
        }
        let case = serde_json::json!({
            "render": { "shader": "grid.wgsl", "fragment": "fs_main", "width": 256, "height": 2 },
            "reference": references,
            "tolerance": "REQ-VAL-138",
            "expect": "pass"
        });
        fs::write(dir.join("case.json"), case.to_string()).unwrap();
        let mut table = String::from("| Case | SHA-256 | Decision |\n|---|---|---|\n");
        for (row, hash) in &hashes {
            if rows.is_none_or(|rows| rows.contains(&row.as_str())) {
                table.push_str(&format!("| `{row}` | `{hash}` | #296 (scratch) |\n"));
            }
        }
        fs::write(root.join("fixtures/golden/BASELINES.md"), table).unwrap();
        (root, running)
    }

    /// The grid as the running backend renders it quantised, and a copy one step off in R at one pixel.
    fn grid_images(name: &str) -> (Image, Image) {
        let dir = scratch(&format!("{name}_images"));
        let case = grid_case(&dir, &grid());
        let renderer = Renderer::new().unwrap_or_else(|e| panic!("{e}"));
        let image = renderer
            .render_output(&case.dir, &case.config, Output::Quantised)
            .unwrap_or_else(|e| panic!("{e}"));
        let mut off = image.clone();
        off.rgb[3 * 10] ^= 1;
        (image, off)
    }

    /// Runs the scratch suite with the right image as the running backend's reference or, `swapped`, as the other's.
    fn check_runner_uses_own_reference(name: &str, swapped: bool) {
        let (right, wrong) = grid_images(name);
        let (own, theirs) = if swapped {
            (&wrong, &right)
        } else {
            (&right, &wrong)
        };
        let (root, running) = scratch_root(name, Some(own), Some(theirs), None);
        let out = root.join("out");
        let outcomes = golden::run_suite(&root, "qa", &out).unwrap_or_else(|e| {
            panic!("the runner failed the render against its own backend's reference: {e}")
        });
        assert_eq!(outcomes.len(), 1);
        let outcome = &outcomes[0];
        assert_eq!(
            outcome.backend, running,
            "the outcome names another backend"
        );
        assert_eq!(outcome.diff.max_step, 0);
        let summary = fs::read_to_string(out.join("qa/grid/summary.txt")).unwrap();
        assert!(
            summary.contains(&format!("backend: {running}")),
            "the summary does not name the backend it rendered on: {summary}"
        );
    }

    #[test]
    fn runner_judges_against_running_backend_reference() {
        check_runner_uses_own_reference("own", false);
    }

    negative_control!(
        runner_judges_against_running_backend_reference,
        "the running backend's reference one step off, the other backend's the true render",
        expected = "the runner failed the render against its own backend's reference",
        check_runner_uses_own_reference("own_ctl", true)
    );

    /// Runs the scratch suite with the running backend's reference present (`with_own`) or missing.
    fn check_runner_missing_reference(name: &str, with_own: bool) {
        let (right, _) = grid_images(name);
        let (root, running) = scratch_root(name, with_own.then_some(&right), Some(&right), None);
        let error = golden::run_suite(&root, "qa", &root.join("out"))
            .map(|_| ())
            .expect_err("the runner judged a render with no reference for its backend");
        assert!(
            error.contains(running),
            "the refusal does not name the backend {running}: {error}"
        );
    }

    #[test]
    fn runner_missing_reference_names_backend() {
        check_runner_missing_reference("missing", false);
    }

    negative_control!(
        runner_missing_reference_names_backend,
        "the running backend's reference present",
        expected = "the runner judged a render with no reference for its backend",
        check_runner_missing_reference("missing_ctl", true)
    );

    /// Loads the scratch suite, both references present, with a BASELINES.md row for the running backend's reference, one
    /// under the case's plain name, and one for the other backend's only if `all_rows`.
    fn check_each_reference_needs_row(name: &str, all_rows: bool) {
        let (right, wrong) = grid_images(name);
        let (root, running) = scratch_root(name, Some(&right), Some(&wrong), Some(&[]));
        // Rewrite the rows: the running backend's always, the other's only if `all_rows`.
        let dir = root.join("fixtures/golden/qa/grid");
        let mut table = String::from("| Case | SHA-256 | Decision |\n|---|---|---|\n");
        let mut backends = vec![running];
        if all_rows {
            backends.push(other(running));
        }
        for backend in backends {
            table.push_str(&format!(
                "| `qa/grid@{backend}` | `{}` | #296 (scratch) |\n",
                sha(&dir.join(format!("{backend}.png")))
            ));
        }
        // A row under the case's plain name does not stand in for a per-backend one.
        table.push_str(&format!(
            "| `qa/grid` | `{}` | #296 (scratch) |\n",
            sha(&dir.join(format!("{}.png", other(running))))
        ));
        fs::write(root.join("fixtures/golden/BASELINES.md"), table).unwrap();
        let error = golden::load_suite(&root, "qa")
            .map(|_| ())
            .expect_err("a per-backend reference with no BASELINES.md row of its own was loaded");
        assert!(
            error.contains(&format!("qa/grid@{}", other(running))),
            "the refusal does not name the row: {error}"
        );
    }

    #[test]
    fn each_backend_reference_needs_its_baseline_row() {
        check_each_reference_needs_row("rows", false);
    }

    negative_control!(
        each_backend_reference_needs_its_baseline_row,
        "a row for each backend's reference",
        expected = "a per-backend reference with no BASELINES.md row of its own was loaded",
        check_each_reference_needs_row("rows_ctl", true)
    );

    // --- One reference across backends is the rule --------------------------------------------------------------------

    /// Checks every case in the repo's `fixtures/golden/`: one keeping per-backend references is one of `named` and its
    /// references differ (its bytes still differ between backends); every other keeps one reference.
    fn check_per_backend_only_where_named(named: &[&str]) {
        let root = repo_root();
        let mut seen = Vec::new();
        for suite in golden::suites(&root).unwrap() {
            for case in golden::load_suite(&root, &suite).unwrap_or_else(|e| panic!("{e}")) {
                if let References::PerBackend(map) = &case.references {
                    assert!(
                        named.contains(&case.name.as_str()),
                        "{} keeps one reference per backend, and is not a case the PR names",
                        case.name
                    );
                    let images: Vec<Image> =
                        map.values().map(|p| Image::read_png(p).unwrap()).collect();
                    assert_eq!(images.len(), 2, "{}: a reference per backend", case.name);
                    assert!(
                        golden::diff(&images[0], &images[1]).unwrap().differing > 0,
                        "{}: its per-backend references are identical, so it should keep one",
                        case.name
                    );
                    seen.push(case.name.clone());
                }
            }
        }
        for name in named {
            assert!(
                seen.iter().any(|s| s == name),
                "{name} does not keep one reference per backend"
            );
        }
    }

    #[test]
    fn per_backend_references_only_where_named() {
        check_per_backend_only_where_named(&["quantise/halfway", "quantise/halfway_automatic"]);
    }

    negative_control!(
        per_backend_references_only_where_named,
        "the control case left off the named list",
        expected = "keeps one reference per backend, and is not a case the PR names",
        check_per_backend_only_where_named(&["quantise/halfway"])
    );
}
