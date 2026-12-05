//! `cargo xtask golden` (TASK-M0-06; R-110, R-186): the self-test's analytic gradient matches its analytically computed
//! reference and its one-step-shifted twin fails, so the runner can fire (pitfalls §3); the tolerance REQ-VAL-138
//! proposes passes a same-backend re-render and fails a one-variable change; a bare-number tolerance, a reference
//! changed without a BASELINES.md entry, an entry naming no decision, and an entry naming a route that is
//! neither closed form nor table are refused, and every preset golden's row names closed form; `golden --list` lists
//! and checks every case without opening a device (R-235), and `golden repro` with no case gives its usage.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{json, Value};
use validation::negative_control;
use validation::spawn::Spawn;
use xtask::golden::{self, Case, Image, Outcome, Renderer};

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

/// A scratch directory of this test binary's own, emptied.
fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("golden_{name}"));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("scratch directory created");
    dir
}

fn copy_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).expect("directory created");
    for entry in fs::read_dir(from).expect("directory read") {
        let entry = entry.expect("entry read");
        let target = to.join(entry.file_name());
        if entry.path().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), &target).expect("file copied");
        }
    }
}

/// A copy of the repo's self-test suite, and BASELINES.md under a scratch root.
fn selftest_copy(name: &str) -> PathBuf {
    let root = scratch(name);
    copy_dir(
        &repo_root().join("fixtures/golden/selftest"),
        &root.join("fixtures/golden/selftest"),
    );
    fs::copy(
        repo_root().join("fixtures/golden/BASELINES.md"),
        root.join("fixtures/golden/BASELINES.md"),
    )
    .expect("BASELINES.md copied");
    root
}

/// The analytic gradient of `selftest/gradient/gradient.wgsl` at `step = 0`: R = x, G = y, B = floor((x + y) / 2), in
/// 8-bit steps; `shift` adds one step to every channel, 255 going to 254 instead.
fn analytic(shift: bool) -> Image {
    let mut rgb = Vec::new();
    for y in 0..256u32 {
        for x in 0..256u32 {
            for k in [x, y, (x + y) / 2] {
                let k = k as u8;
                rgb.push(match (shift, k) {
                    (false, _) => k,
                    (true, 255) => 254,
                    (true, _) => k + 1,
                });
            }
        }
    }
    Image {
        width: 256,
        height: 256,
        rgb,
    }
}

// --- The self-test passes, and fires ------------------------------------------------------------------------------

/// `result` is a passing run of the self-test: the gradient within tolerance, the shifted twin outside it.
fn check_selftest(result: Result<Vec<Outcome>, String>) {
    let outcomes = result.unwrap_or_else(|e| panic!("golden selftest did not pass: {e}"));
    let within: Vec<(&str, bool)> = outcomes
        .iter()
        .map(|o| (o.case.as_str(), o.within))
        .collect();
    assert_eq!(
        within,
        [
            ("selftest/gradient", true),
            ("selftest/gradient_shifted", false)
        ],
        "golden selftest did not pass the gradient and fail its shifted twin"
    );
    assert_eq!(
        outcomes[1].diff.max_step, 1,
        "the shifted twin is not one step off"
    );
}

#[test]
fn golden_selftest_passes_and_fires() {
    let out = scratch("selftest_out");
    check_selftest(golden::run_suite(&repo_root(), "selftest", &out));
    for file in ["render.png", "diff.png", "summary.txt"] {
        assert!(
            out.join("selftest/gradient").join(file).is_file(),
            "no {file} written"
        );
    }
}

negative_control!(
    golden_selftest_passes_and_fires,
    "the gradient's reference replaced by the shifted one (its BASELINES.md row updated): the gradient must fail",
    expected = "golden selftest did not pass",
    {
        let root = selftest_copy("ctl_selftest");
        let dir = root.join("fixtures/golden/selftest");
        fs::copy(
            dir.join("gradient_shifted/reference.png"),
            dir.join("gradient/reference.png"),
        )
        .unwrap();
        let baselines = root.join("fixtures/golden/BASELINES.md");
        let text = fs::read_to_string(&baselines).unwrap().replace(
            "2338cb3d4aa95ce96ee34a3c7c857aa3bb1fa70998becb67749588b9b2570887",
            "4cdef4300cd3863d6e8ed83036841798fc372aa95531549bec9bc3f072344ecc",
        );
        fs::write(&baselines, text).unwrap();
        check_selftest(golden::run_suite(&root, "selftest", &root.join("out")));
    }
);

// --- The references are the analytic gradient --------------------------------------------------------------------

fn check_analytic(reference: &Path, shift: bool) {
    let image = Image::read_png(reference).expect("reference read");
    assert!(
        image == analytic(shift),
        "{} is not the analytic gradient (shift {shift})",
        reference.display()
    );
}

#[test]
fn golden_selftest_reference_is_analytic() {
    let dir = repo_root().join("fixtures/golden/selftest");
    check_analytic(&dir.join("gradient/reference.png"), false);
    check_analytic(&dir.join("gradient_shifted/reference.png"), true);
}

negative_control!(
    golden_selftest_reference_is_analytic,
    "the gradient's reference checked against the shifted formula",
    expected = "is not the analytic gradient",
    check_analytic(
        &repo_root().join("fixtures/golden/selftest/gradient/reference.png"),
        true
    )
);

// --- REQ-VAL-138's evidence: a same-backend re-render passes, a one-variable change fails --------------------------

/// Renders the self-test gradient with `constants.step` at `step`, twice, and checks the two renders agree bit for bit
/// and that, against the reference, the render is outside REQ-VAL-138's tolerance.
fn check_change_fails(step: f64) {
    let case = Case::load(
        &repo_root().join("fixtures/golden/selftest/gradient"),
        "selftest/gradient",
    )
    .expect("case loaded");
    let renderer = Renderer::new().unwrap_or_else(|e| panic!("{e}"));
    let mut config = case.config.clone();
    config.set("constants.step", json!(step)).unwrap();
    let first = renderer.render(&case.dir, &config).expect("rendered");
    let again = renderer.render(&case.dir, &config).expect("re-rendered");
    assert_eq!(
        golden::diff(&first, &again).unwrap().max_step,
        0,
        "a same-backend re-render differs"
    );
    let reference = Image::read_png(case.reference_for(renderer.backend).unwrap()).unwrap();
    let diff = golden::diff(&first, &reference).unwrap();
    assert!(
        diff.max_step > case.tolerance.max_step,
        "the one-variable change passed REQ-VAL-138 (max step {})",
        diff.max_step
    );
}

#[test]
fn golden_one_variable_change_fails() {
    check_change_fails(1.0);
}

negative_control!(
    golden_one_variable_change_fails,
    "no change (step 0) given as the one-variable change",
    expected = "the one-variable change passed REQ-VAL-138",
    check_change_fails(0.0)
);

// --- Refusals ------------------------------------------------------------------------------------------------------

fn check_refused(result: Result<(), String>, reason: &str) {
    let message = result.expect_err("the case was not refused");
    assert!(
        message.contains(reason),
        "refused for another reason: {message}"
    );
}

/// The self-test copy `root` with the gradient case's `tolerance` set to `tolerance`, loaded.
fn load_with_tolerance(name: &str, tolerance: Value) -> Result<(), String> {
    let root = selftest_copy(name);
    let path = root.join("fixtures/golden/selftest/gradient/case.json");
    let mut case: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    case["tolerance"] = tolerance;
    fs::write(&path, case.to_string()).unwrap();
    golden::load_suite(&root, "selftest").map(|_| ())
}

#[test]
fn golden_refuses_bare_number_tolerance() {
    check_refused(load_with_tolerance("bare_0", json!(0)), "bare number");
    check_refused(load_with_tolerance("bare_half", json!(0.5)), "bare number");
    check_refused(load_with_tolerance("bare_text", json!("1")), "bare number");
    check_refused(
        load_with_tolerance("unknown_id", json!("REQ-VAL-999")),
        "no requirement id",
    );
}

negative_control!(
    golden_refuses_bare_number_tolerance,
    "a tolerance given as its requirement id",
    expected = "the case was not refused",
    check_refused(
        load_with_tolerance("ctl_bare", json!("REQ-VAL-138")),
        "bare number"
    )
);

/// The self-test copy with one pixel of the gradient's reference changed by `delta` steps, loaded. At `delta` 0 the
/// file's own bytes are written back: re-encoding would change them (another png version compresses differently), and
/// BASELINES.md records the file's hash, not its pixels'.
fn load_with_changed_reference(name: &str, delta: u8) -> Result<(), String> {
    let root = selftest_copy(name);
    let path = root.join("fixtures/golden/selftest/gradient/reference.png");
    if delta == 0 {
        fs::write(&path, fs::read(&path).unwrap()).unwrap();
    } else {
        let mut image = Image::read_png(&path).unwrap();
        image.rgb[0] = image.rgb[0].wrapping_add(delta);
        image.write_png(&path).unwrap();
    }
    golden::load_suite(&root, "selftest").map(|_| ())
}

#[test]
fn golden_refuses_changed_reference() {
    check_refused(
        load_with_changed_reference("changed", 1),
        "changed without a BASELINES.md entry",
    );
}

negative_control!(
    golden_refuses_changed_reference,
    "the reference rewritten unchanged",
    expected = "the case was not refused",
    check_refused(
        load_with_changed_reference("ctl_changed", 0),
        "changed without a BASELINES.md entry"
    )
);

/// The self-test copy with the gradient's BASELINES.md decision `R-186` replaced by `decision`, loaded.
fn load_with_decision(name: &str, decision: &str) -> Result<(), String> {
    let root = selftest_copy(name);
    let path = root.join("fixtures/golden/BASELINES.md");
    let text = fs::read_to_string(&path).unwrap().replacen(
        "| R-186 (created by TASK-M0-06: the analytic gradient) |",
        &format!("| {decision} |"),
        1,
    );
    fs::write(&path, text).unwrap();
    golden::load_suite(&root, "selftest").map(|_| ())
}

#[test]
fn golden_refuses_an_entry_naming_no_decision() {
    check_refused(
        load_with_decision("unnamed", "re-made"),
        "names no decision",
    );
    // `R-` with no number, or with letters after it, names no decision either.
    check_refused(
        load_with_decision("bare_prefix", "R- re-made"),
        "names no decision",
    );
    check_refused(
        load_with_decision("lettered", "R-1a re-made"),
        "names no decision",
    );
}

negative_control!(
    golden_refuses_an_entry_naming_no_decision,
    "an entry naming a ruling",
    expected = "the case was not refused",
    check_refused(
        load_with_decision("ctl_unrecorded", "R-110"),
        "names no decision"
    )
);

/// A baseline made after the fresh start names the PR that made it.
fn check_pr_decision(name: &str, decision: &str) {
    if let Err(e) = load_with_decision(name, decision) {
        panic!("a baseline naming {decision:?} was refused: {e}");
    }
}

#[test]
fn golden_accepts_a_pr_as_the_decision() {
    check_pr_decision("pr_decision", "#12 (the first real frame)");
    check_refused(
        load_with_decision("pr_bare", "# re-made"),
        "names no decision",
    );
}

negative_control!(
    golden_accepts_a_pr_as_the_decision,
    "an entry naming neither a ruling nor a PR",
    expected = "was refused",
    check_pr_decision("ctl_pr_decision", "re-made by hand")
);

// --- A row may name its route, closed form or table, and no other (R-925, R-931) ----------------------------------

/// The self-test copy with the gradient's row given the route cell `route` before its decision, loaded.
fn load_with_route(name: &str, route: &str) -> Result<(), String> {
    load_with_decision(
        name,
        &format!("{route} | R-186 (created by TASK-M0-06: the analytic gradient)"),
    )
}

/// Each of `routes` loads, each in its own scratch copy named after `name`.
fn check_routes_load(name: &str, routes: &[&str]) {
    for (k, route) in routes.iter().enumerate() {
        load_with_route(&format!("{name}_{k}"), route)
            .unwrap_or_else(|e| panic!("a row naming route `{route}` was refused: {e}"));
    }
}

#[test]
fn golden_reads_route_column() {
    check_routes_load("route", &golden::ROUTES);
}

negative_control!(
    golden_reads_route_column,
    "a route that is none of the two",
    expected = "a row naming route `tables` was refused",
    check_routes_load("ctl_route_read", &["closed form", "tables"])
);

#[test]
fn golden_refuses_unknown_route() {
    for (k, route) in ["tables", "closed-form", "Closed form", ""]
        .iter()
        .enumerate()
    {
        check_refused(
            load_with_route(&format!("unknown_route_{k}"), route),
            &format!("names route `{route}`"),
        );
    }
    // A fifth cell is no row the runner reads: the reference has no entry.
    check_refused(
        load_with_route("five_cells", "closed form | table"),
        "has no entry for its reference",
    );
}

negative_control!(
    golden_refuses_unknown_route,
    "a row naming the table route",
    expected = "the case was not refused",
    check_refused(load_with_route("ctl_route", "table"), "names route")
);

/// Each `decode-preset/*` and `roundtrip-preset/*` row of `baselines` names route `closed form`, every current one
/// being computed by the charts' closed-form code (R-925); a change of route is a recorded conversion (R-931), which
/// changes this test with the row. Returns how many rows were read.
fn check_preset_routes(baselines: &str) -> usize {
    let mut read = 0;
    for line in baselines.lines() {
        let cells: Vec<&str> = line
            .trim()
            .trim_matches('|')
            .split('|')
            .map(str::trim)
            .collect();
        let name = cells[0].trim_matches('`');
        if name.starts_with("decode-preset/") || name.starts_with("roundtrip-preset/") {
            assert!(
                cells.len() == 4 && cells[2] == "closed form",
                "{name}'s row names no route `closed form`: {cells:?}"
            );
            read += 1;
        }
    }
    read
}

#[test]
fn golden_preset_rows_name_closed_form() {
    let baselines = fs::read_to_string(repo_root().join("fixtures/golden/BASELINES.md")).unwrap();
    // The seven DECODE-preset and two ROUNDTRIP-preset goldens (TASK-M2-25, TASK-M2-26), so the check is not vacuous.
    assert!(
        check_preset_routes(&baselines) >= 9,
        "BASELINES.md holds fewer than the nine preset rows"
    );
}

negative_control!(
    golden_preset_rows_name_closed_form,
    "a preset row naming the table route",
    expected = "decode-preset/latent's row names no route `closed form`",
    {
        check_preset_routes(
            &fs::read_to_string(repo_root().join("fixtures/golden/BASELINES.md"))
                .unwrap()
                .replacen("| closed form |", "| table |", 1),
        );
    }
);

/// `golden <arg>` on the self-test copy: an argument starting with `-` that is no flag is refused as unrecognised,
/// not taken for a suite name.
fn golden_with_arg(arg: &str) -> Result<(), String> {
    golden::cli(&selftest_copy("cli_arg"), &[arg])
}

#[test]
fn golden_refuses_unknown_flag() {
    check_refused(golden_with_arg("--x"), "unrecognised arguments");
}

negative_control!(
    golden_refuses_unknown_flag,
    "a suite name that does not exist",
    expected = "refused for another reason",
    check_refused(golden_with_arg("nosuch"), "unrecognised arguments")
);

/// `golden repro` with no case is refused with its usage, not taken for a suite named `repro`.
#[test]
fn golden_repro_without_case_gives_usage() {
    check_refused(
        golden_with_arg("repro"),
        "usage: golden repro <suite>/<case>",
    );
}

negative_control!(
    golden_repro_without_case_gives_usage,
    "a suite name that does not exist",
    expected = "refused for another reason",
    check_refused(
        golden_with_arg("nosuch"),
        "usage: golden repro <suite>/<case>"
    )
);

// --- The listing-only form opens no device (R-235) -----------------------------------------------------------------

/// The `xtask` binary run as `xtask golden <mode>` on this repo, with `PRIN_GPU_BACKEND` set to a value that is no
/// backend, so that opening a device fails, and `CARGO_TARGET_DIR` a scratch directory: whether it passed, its
/// stdout, and whether it wrote anything under `target/golden/`.
fn golden_mode_without_device(name: &str, mode: &str) -> (bool, String, bool) {
    let target = scratch(name);
    let output = Command::new(env!("CARGO_BIN_EXE_xtask"))
        .args(["golden", mode])
        .env(golden::BACKEND_VAR, "none")
        .env("CARGO_TARGET_DIR", &target)
        .timed_output()
        .expect("run xtask");
    (
        output.status.success(),
        String::from_utf8_lossy(&output.stdout).into_owned(),
        target.join("golden").exists(),
    )
}

fn check_listed_without_device((passed, stdout, wrote): (bool, String, bool)) {
    assert!(passed, "golden --list failed without a device: {stdout}");
    for case in ["selftest/gradient:", "selftest/gradient_shifted:"] {
        assert!(stdout.contains(case), "{case} not listed: {stdout}");
    }
    assert!(!wrote, "golden --list wrote under target/golden/");
}

#[test]
fn golden_list_opens_no_device() {
    check_listed_without_device(golden_mode_without_device("list", "--list"));
}

negative_control!(
    golden_list_opens_no_device,
    "the rendering form, --all, in place of --list",
    expected = "golden --list failed without a device",
    check_listed_without_device(golden_mode_without_device("ctl_list", "--all"))
);

/// The self-test copy with the gradient case's `tolerance` set to `tolerance`, listed.
fn list_with_tolerance(name: &str, tolerance: Value) -> Result<(), String> {
    let root = selftest_copy(name);
    let path = root.join("fixtures/golden/selftest/gradient/case.json");
    let mut case: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    case["tolerance"] = tolerance;
    fs::write(&path, case.to_string()).unwrap();
    golden::cli(&root, &["--list"])
}

/// The listing still loads and checks each case: a refused case fails it.
#[test]
fn golden_list_refuses_a_refused_case() {
    check_refused(
        list_with_tolerance("list_bare", json!(0)),
        "golden suite(s) refused: selftest",
    );
}

negative_control!(
    golden_list_refuses_a_refused_case,
    "a tolerance given as its requirement id",
    expected = "the case was not refused",
    check_refused(
        list_with_tolerance("ctl_list_bare", json!("REQ-VAL-138")),
        "golden suite(s) refused: selftest"
    )
);

mod runner {
    //! Tests for the golden-image runner: a controlled reproduction changes exactly one variable and reports the RGB
    //! values across a line; every co-located symptom is measured separately, each in its own column per arm, so an
    //! unchanged column is evidence of a second defect; a baseline never changes without a recorded gate decision;
    //! a measurement that cannot fire is not a measurement (pitfalls §3); and the runner's `--all`, diff output and
    //! BASELINES.md behave as documented. Known answers come from the self-test shader's own formulas
    //! (`fixtures/golden/selftest/gradient/gradient.wgsl`: R = min(x + step, 255), G = y, B = floor((x + y) / 2), in 8-bit
    //! steps), not from the runner. Each test has a registered negative control.

    use std::fs;
    use std::path::{Path, PathBuf};

    use serde_json::json;
    use sha2::{Digest, Sha256};
    use validation::negative_control;
    use xtask::golden::{self, Case, Config, Image, Line, Renderer, Repro};

    fn repo_root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("golden_runner_{name}"));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("scratch created");
        dir
    }

    fn copy_tree(from: &Path, to: &Path) {
        fs::create_dir_all(to).expect("dir created");
        for entry in fs::read_dir(from).expect("dir read") {
            let entry = entry.expect("entry");
            let target = to.join(entry.file_name());
            if entry.path().is_dir() {
                copy_tree(&entry.path(), &target);
            } else {
                fs::copy(entry.path(), &target).expect("copied");
            }
        }
    }

    fn sha(path: &Path) -> String {
        format!("{:x}", Sha256::digest(fs::read(path).expect("read")))
    }

    /// A scratch root holding the repo's self-test suite under each name in `suites`, and a BASELINES.md
    /// with one row per case of each copy, naming a decision and the hash of the file then on disk.
    fn root_with(name: &str, suites: &[&str], edit: impl Fn(&Path)) -> PathBuf {
        let root = scratch(name);
        for suite in suites {
            copy_tree(
                &repo_root().join("fixtures/golden/selftest"),
                &root.join("fixtures/golden").join(suite),
            );
        }
        edit(&root);
        let mut table = String::from("| case | sha256 | decision |\n|---|---|---|\n");
        for suite in suites {
            for case in ["gradient", "gradient_shifted"] {
                let reference = root.join(format!("fixtures/golden/{suite}/{case}/reference.png"));
                table.push_str(&format!(
                    "| `{suite}/{case}` | `{}` | #186 (scratch) |\n",
                    sha(&reference)
                ));
            }
        }
        fs::write(root.join("fixtures/golden/BASELINES.md"), table).expect("baselines");
        root
    }

    /// Replaces `suite/<to>/reference.png` with `suite/<from>/reference.png` under `root`.
    fn swap_reference(root: &Path, suite: &str, from: &str, to: &str) {
        let dir = root.join("fixtures/golden").join(suite);
        fs::copy(
            dir.join(from).join("reference.png"),
            dir.join(to).join("reference.png"),
        )
        .expect("reference swapped");
    }

    fn selftest_case() -> Case {
        Case::load(
            &repo_root().join("fixtures/golden/selftest/gradient"),
            "selftest/gradient",
        )
        .expect("selftest/gradient loads")
    }

    fn with(case: &Case, field: &str, value: serde_json::Value) -> Config {
        let mut c = case.config.clone();
        c.set(field, value).expect("field set");
        c
    }

    fn run_repro(case: &Case, a: Config, b: Config) -> Result<Repro, String> {
        let renderer = Renderer::new().unwrap_or_else(|e| panic!("{e}"));
        golden::repro(case, [a, b], &renderer)
    }

    // --- the CLI refuses a pair that is not a one-variable change ------------------------------------------------------

    /// `cargo xtask golden repro` with two `--vary` flags changes two fields: it must be refused, naming both.
    fn check_cli_refuses(args: &[&str]) {
        let err = golden::cli(&repo_root(), args)
            .expect_err("the CLI ran a repro that is not a one-variable change");
        assert!(
            err.contains("refused"),
            "the CLI failed, but not by refusing the pair: {err}"
        );
    }

    #[test]
    fn cli_repro_two_fields_refused() {
        check_cli_refuses(&[
            "repro",
            "selftest/gradient",
            "--vary",
            "constants.step=0,1",
            "--vary",
            "height=256,128",
        ]);
    }

    negative_control!(
        cli_repro_two_fields_refused,
        "a one-variable CLI repro given to the refusal check",
        expected = "the CLI ran a repro that is not a one-variable change",
        check_cli_refuses(&["repro", "selftest/gradient", "--vary", "constants.step=0,1"])
    );

    /// A `--vary` whose two values are the same number, written two ways (`1` and `1.0`), changes no variable: the
    /// reproduction has zero variables changed, and must be refused like any identical pair.
    #[test]
    fn cli_repro_same_number_two_spellings_refused() {
        check_cli_refuses(&[
            "repro",
            "selftest/gradient",
            "--vary",
            "constants.step=1,1.0",
        ]);
    }

    negative_control!(
        cli_repro_same_number_two_spellings_refused,
        "two different numbers given as the same number",
        expected = "the CLI ran a repro that is not a one-variable change",
        check_cli_refuses(&[
            "repro",
            "selftest/gradient",
            "--vary",
            "constants.step=1,2.0"
        ])
    );

    // --- the RGB values along a line, per arm, against the shader's formulas -------------------------------------------

    /// The analytic pixel of the self-test at `(x, y)` with `constants.step = step`.
    fn analytic(x: u32, y: u32, step: u32) -> [u8; 3] {
        [(x + step).min(255) as u8, y as u8, ((x + y) / 2) as u8]
    }

    /// The repro of `selftest/gradient`, `constants.step` 0 against 1, with three extra lines: the diagonal, and row 0
    /// walked right to left. Each arm's profile must be the analytic pixels of that arm's own step.
    fn check_profiles(steps: [u32; 2]) {
        let mut case = selftest_case();
        case.lines.push(Line {
            name: "diag".into(),
            from: [0, 0],
            to: [255, 255],
        });
        case.lines.push(Line {
            name: "row0_reversed".into(),
            from: [255, 0],
            to: [0, 0],
        });
        let repro = run_repro(
            &case,
            with(&case, "constants.step", json!(0)),
            with(&case, "constants.step", json!(1)),
        )
        .expect("repro ran");
        assert_eq!(repro.field, "constants.step");
        let names: Vec<&str> = repro.lines.iter().map(|l| l.name.as_str()).collect();
        assert_eq!(names, ["row_128", "diag", "row0_reversed"]);
        for (arm, step) in repro.arms.iter().zip(steps) {
            let row_128: Vec<[u8; 3]> = (0..256).map(|x| analytic(x, 128, step)).collect();
            let diag: Vec<[u8; 3]> = (0..256).map(|k| analytic(k, k, step)).collect();
            let reversed: Vec<[u8; 3]> = (0..256).rev().map(|x| analytic(x, 0, step)).collect();
            assert!(
                arm.profiles == [row_128, diag, reversed],
                "a profile is not the analytic gradient at step {step}"
            );
        }
        let report = repro.report();
        // Row 128 at step 0: R rises one step per pixel, B one every other pixel, so the largest R+G+B step is 2: the 8-bit
        // staircase, which is what the profile must let a reader tell apart from a structure (pitfalls §1.2 (b)).
        assert!(
        report.contains("arm a line row_128 (largest R+G+B step between neighbours: 2): (0,128,64) (1,128,64) (2,128,65)"),
        "arm a's row_128 profile is not in the report: {report}"
    );
        assert!(
        report.contains(
            "arm b line row_128 (largest R+G+B step between neighbours: 2): (1,128,64) (2,128,64)"
        ),
        "arm b's row_128 profile is not in the report: {report}"
    );
    }

    #[test]
    fn repro_profiles_are_analytic() {
        check_profiles([0, 1]);
    }

    negative_control!(
        repro_profiles_are_analytic,
        "the arms' steps given the wrong way round",
        expected = "is not the analytic gradient",
        check_profiles([1, 0])
    );

    // --- each symptom in its own column; the column the change left alone is reported unchanged -----------------------

    /// On the checked-in `selftest/gradient`, whose symptoms are `red_mean` and `green_mean`: `constants.step` 0 -> 1
    /// moves R only, so red_mean goes 127.5 -> (sum_{x<255}(x + 1) + 255) / 256 = 128.49609375 and green_mean stays 127.5,
    /// reported unchanged in its own column.
    fn check_step_columns(field: &str, a: serde_json::Value, b: serde_json::Value) {
        let case = selftest_case();
        let repro =
            run_repro(&case, with(&case, field, a), with(&case, field, b)).expect("repro ran");
        let columns = repro.columns();
        let got: Vec<(&str, [f64; 2], bool)> = columns
            .iter()
            .map(|c| (c.name.as_str(), c.values, c.moved))
            .collect();
        assert_eq!(
            got,
            [
                ("red_mean", [127.5, 128.49609375], true),
                ("green_mean", [127.5, 127.5], false)
            ],
            "the columns are not red moved and green unchanged"
        );
        let report = repro.report();
        let change = report
            .lines()
            .find(|l| l.split_whitespace().next() == Some("change"))
            .unwrap_or_else(|| panic!("no change row: {report}"));
        assert_eq!(
            change.split_whitespace().collect::<Vec<_>>(),
            ["change", "moved", "unchanged"],
            "{report}"
        );
    }

    #[test]
    fn repro_columns_selftest_step() {
        check_step_columns("constants.step", json!(0), json!(1));
    }

    negative_control!(
        repro_columns_selftest_step,
        "step 1 -> 2 given as step 0 -> 1: the red column holds other values",
        expected = "the columns are not red moved and green unchanged",
        check_step_columns("constants.step", json!(1), json!(2))
    );

    // --- a one-field change of the target's size still reports, and never panics ---------------------------------------

    /// Runs `f`, and fails if it panics: a repro must refuse or report, never crash.
    fn check_no_panic(what: &str, f: impl FnOnce() -> Result<(), String> + std::panic::UnwindSafe) {
        let outcome = std::panic::catch_unwind(f);
        assert!(
            outcome.is_ok(),
            "{what} panicked instead of refusing or reporting"
        );
    }

    /// `height` is a render field the CLI accepts in `--vary`; halving it moves `row_128` outside arm b's target. The
    /// one-field repro must either report or refuse with a message, not index out of bounds.
    #[test]
    fn repro_size_change_does_not_panic() {
        check_no_panic("repro --vary height=256,128", || {
            golden::cli(
                &repo_root(),
                &["repro", "selftest/gradient", "--vary", "height=256,128"],
            )
        });
    }

    negative_control!(
        repro_size_change_does_not_panic,
        "a body that panics",
        expected = "panicked instead of refusing or reporting",
        check_no_panic("a panicking body", || panic!("deliberate"))
    );

    // --- Pitfalls §3: a can-fire case that passes fails the suite ------------------------------------------------------

    fn check_suite_fails(root: &Path, suite: &str, case: &str) {
        let err = golden::run_suite(root, suite, &root.join("out"))
            .expect_err("the suite passed with a case that did not do what it expects");
        assert!(
            err.contains(case),
            "the failure does not name {case}: {err}"
        );
    }

    #[test]
    fn can_fire_case_that_passes_fails_suite() {
        // The shifted twin's reference replaced by the true gradient: the `expect: fail` case now passes its comparison,
        // so the runner could not fire, and the suite must fail naming it.
        let root = root_with("canfire", &["selftest"], |root| {
            swap_reference(root, "selftest", "gradient", "gradient_shifted")
        });
        check_suite_fails(&root, "selftest", "selftest/gradient_shifted");
    }

    negative_control!(
        can_fire_case_that_passes_fails_suite,
        "the self-test left as checked in",
        expected = "the suite passed with a case that did not do what it expects",
        {
            let root = root_with("canfire_ctl", &["selftest"], |_| {});
            check_suite_fails(&root, "selftest", "selftest/gradient_shifted");
        }
    );

    // --- `--all` fails when any suite fails ----------------------------------------------------------------------------

    fn check_all_fails(root: &Path, suite: &str) {
        let err =
            golden::cli(root, &["--all"]).expect_err("`golden --all` passed with a failing suite");
        assert!(
            err.contains(suite),
            "the failure does not name {suite}: {err}"
        );
    }

    #[test]
    fn all_fails_on_one_failing_suite() {
        // Two suites; in `zz`, the gradient's reference is the shifted one, so its `expect: pass` case fails.
        let root = root_with("all", &["aa", "zz"], |root| {
            swap_reference(root, "zz", "gradient_shifted", "gradient")
        });
        check_all_fails(&root, "zz");
    }

    negative_control!(
        all_fails_on_one_failing_suite,
        "both suites left as the self-test",
        expected = "`golden --all` passed with a failing suite",
        {
            let root = root_with("all_ctl", &["aa", "zz"], |_| {});
            check_all_fails(&root, "zz");
        }
    );

    // --- The diff output: a per-pixel difference image ------------------------------------------------------------------

    /// The shifted twin differs from the gradient's render by exactly one 8-bit step in every channel of every pixel
    /// (255 -> 254 is also one step), and the gradient by none: the written `diff.png`s must be those images.
    fn check_diff_image(case: &str, value: u8) {
        let out = scratch(&format!("diff_out_{}_{value}", case.replace('/', "_")));
        golden::run_suite(&repo_root(), "selftest", &out).expect("self-test passes");
        let dir = out.join(case);
        let diff = Image::read_png(&dir.join("diff.png")).expect("diff.png read");
        assert_eq!((diff.width, diff.height), (256, 256));
        assert!(
            diff.rgb.iter().all(|&d| d == value),
            "{case}'s diff.png is not {value} in every channel"
        );
        let summary = fs::read_to_string(dir.join("summary.txt")).expect("summary.txt read");
        assert!(summary.contains(&format!("max step: {value}")), "{summary}");
    }

    #[test]
    fn diff_image_is_the_difference() {
        check_diff_image("selftest/gradient_shifted", 1);
        check_diff_image("selftest/gradient", 0);
    }

    negative_control!(
        diff_image_is_the_difference,
        "the gradient's diff checked for one step",
        expected = "diff.png is not 1 in every channel",
        check_diff_image("selftest/gradient", 1)
    );

    // --- a reference with no BASELINES.md row is refused, before anything renders ---------------------------------------

    fn check_no_row_refused(root: &Path) {
        let err = golden::load_suite(root, "selftest")
            .expect_err("a case with no BASELINES.md row was loaded");
        assert!(
            err.contains("selftest/extra"),
            "refused for another case: {err}"
        );
    }

    #[test]
    fn case_without_baseline_row_refused() {
        let root = root_with("norow", &["selftest"], |_| {});
        copy_tree(
            &root.join("fixtures/golden/selftest/gradient"),
            &root.join("fixtures/golden/selftest/extra"),
        );
        check_no_row_refused(&root);
    }

    negative_control!(
        case_without_baseline_row_refused,
        "the new case given its row",
        expected = "a case with no BASELINES.md row was loaded",
        {
            let root = root_with("norow_ctl", &["selftest"], |_| {});
            let extra = root.join("fixtures/golden/selftest/extra");
            copy_tree(&root.join("fixtures/golden/selftest/gradient"), &extra);
            let path = root.join("fixtures/golden/BASELINES.md");
            let mut text = fs::read_to_string(&path).unwrap();
            text.push_str(&format!(
                "| `selftest/extra` | `{}` | #186 (scratch) |\n",
                sha(&extra.join("reference.png"))
            ));
            fs::write(&path, text).unwrap();
            check_no_row_refused(&root);
        }
    );

    // --- The tolerance is an id, never a number, and never absent -------------------------------------------------------

    fn check_tolerance_refused(value: serde_json::Value) {
        let err = golden::tolerance(&value)
            .expect_err("a tolerance that is not a requirement id was accepted");
        assert!(!err.is_empty());
    }

    #[test]
    fn tolerance_must_be_an_id() {
        for value in [
            json!(null),
            json!(1e0),
            json!("1e0"),
            json!(" 0 "),
            json!(["a tolerance id in a list"]),
            json!("req-val-138"),
        ] {
            check_tolerance_refused(value);
        }
    }

    negative_control!(
        tolerance_must_be_an_id,
        "a registered tolerance id given as the refused tolerance",
        expected = "a tolerance that is not a requirement id was accepted",
        check_tolerance_refused(json!("REQ-VAL-138"))
    );
}

mod list {
    //! Tests for `golden --list` (the golden runner's listing form in `cargo xtask ci --list`): it renders nothing, but
    //! it still loads every case of every suite with the run's refusals. The runner refuses a case whose reference
    //! changed without a BASELINES.md entry naming the decision, and a listing that passed such a case would let
    //! `cargo xtask ci --list` report a refused baseline as fine. Each test has a registered negative control.

    use std::fs;
    use std::path::{Path, PathBuf};
    use std::process::Command;

    use sha2::{Digest, Sha256};
    use validation::negative_control;
    use validation::spawn::Spawn;
    use xtask::golden;

    fn repo_root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("golden_list_{name}"));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("scratch created");
        dir
    }

    fn copy_tree(from: &Path, to: &Path) {
        fs::create_dir_all(to).expect("dir created");
        for entry in fs::read_dir(from).expect("dir read") {
            let entry = entry.expect("entry");
            let target = to.join(entry.file_name());
            if entry.path().is_dir() {
                copy_tree(&entry.path(), &target);
            } else {
                fs::copy(entry.path(), &target).expect("copied");
            }
        }
    }

    fn sha(path: &Path) -> String {
        format!("{:x}", Sha256::digest(fs::read(path).expect("read")))
    }

    /// A scratch root holding the repo's self-test suite under each name in `suites`, and a BASELINES.md
    /// with one row per case naming a decision and the hash of the reference then on disk.
    fn root_with(name: &str, suites: &[&str]) -> PathBuf {
        let root = scratch(name);
        for suite in suites {
            copy_tree(
                &repo_root().join("fixtures/golden/selftest"),
                &root.join("fixtures/golden").join(suite),
            );
        }
        let mut table = String::from("| case | sha256 | decision |\n|---|---|---|\n");
        for suite in suites {
            for case in ["gradient", "gradient_shifted"] {
                let reference = root.join(format!("fixtures/golden/{suite}/{case}/reference.png"));
                table.push_str(&format!(
                    "| `{suite}/{case}` | `{}` | #186 (scratch) |\n",
                    sha(&reference)
                ));
            }
        }
        fs::write(root.join("fixtures/golden/BASELINES.md"), table).expect("baselines");
        root
    }

    /// Replaces `<suite>/gradient`'s reference with `<suite>/gradient_shifted`'s, after BASELINES.md was written: a
    /// baseline changed with no row naming a decision for the new image.
    fn rebaseline_without_row(root: &Path, suite: &str) {
        let dir = root.join("fixtures/golden").join(suite);
        fs::copy(
            dir.join("gradient_shifted/reference.png"),
            dir.join("gradient/reference.png"),
        )
        .expect("reference replaced");
    }

    /// `golden --list` on `root` is refused, naming `suite`.
    fn check_list_refused(root: &Path, suite: &str) {
        let err = golden::cli(root, &["--list"])
            .expect_err("golden --list passed a baseline changed without its BASELINES.md row");
        assert!(
            err.contains(suite),
            "refused, but not naming {suite}: {err}"
        );
    }

    // --- A reference changed without its BASELINES.md row fails the listing, as it fails the run -----------------------

    #[test]
    fn list_refuses_a_rebaseline_without_row() {
        let root = root_with("rebaseline", &["selftest"]);
        rebaseline_without_row(&root, "selftest");
        check_list_refused(&root, "selftest");
    }

    negative_control!(
        list_refuses_a_rebaseline_without_row,
        "the reference left as its row records it",
        expected = "golden --list passed a baseline changed without its BASELINES.md row",
        check_list_refused(&root_with("rebaseline_ctl", &["selftest"]), "selftest")
    );

    // --- The listing covers every suite, not only the first ------------------------------------------------------------

    #[test]
    fn list_refuses_a_rebaseline_in_a_later_suite() {
        let root = root_with("later", &["aaa", "zzz"]);
        rebaseline_without_row(&root, "zzz");
        check_list_refused(&root, "zzz");
    }

    negative_control!(
        list_refuses_a_rebaseline_in_a_later_suite,
        "both suites left as their rows record them",
        expected = "golden --list passed a baseline changed without its BASELINES.md row",
        check_list_refused(&root_with("later_ctl", &["aaa", "zzz"]), "zzz")
    );

    // --- The run and the listing agree on a refused baseline ------------------------------------------------------------

    /// The full run on `root` is refused too: the listing refuses what the run refuses, no more.
    fn check_run_refused(root: &Path, suite: &str) {
        let err = golden::load_suite(root, suite)
            .expect_err("the run loaded a baseline changed without its BASELINES.md row");
        assert!(err.contains("gradient"), "refused for another case: {err}");
    }

    #[test]
    fn list_and_run_agree_on_a_refused_baseline() {
        let root = root_with("agree", &["selftest"]);
        rebaseline_without_row(&root, "selftest");
        check_run_refused(&root, "selftest");
        check_list_refused(&root, "selftest");
    }

    negative_control!(
        list_and_run_agree_on_a_refused_baseline,
        "the reference left as its row records it",
        expected = "the run loaded a baseline changed without its BASELINES.md row",
        {
            let root = root_with("agree_ctl", &["selftest"]);
            check_run_refused(&root, "selftest");
        }
    );

    // --- `cargo xtask ci --list` runs golden's listing form, which lists the cases without a device -------------------

    /// The `xtask` binary run with `args` on this repo, with `PRIN_GPU_BACKEND` set to a value that is no backend, so that
    /// opening a device fails: whether it passed, and its stdout.
    fn xtask_without_device(args: &[&str]) -> (bool, String) {
        let output = Command::new(env!("CARGO_BIN_EXE_xtask"))
            .args(args)
            .env(golden::BACKEND_VAR, "none")
            .timed_output()
            .expect("run xtask");
        (
            output.status.success(),
            String::from_utf8_lossy(&output.stdout).into_owned(),
        )
    }

    /// The run passed and listed each self-test case: the ci listing form reached the golden cases, rather than passing
    /// without loading them.
    fn check_lists_golden_cases((passed, stdout): (bool, String)) {
        assert!(passed, "the listing failed without a device: {stdout}");
        for case in ["selftest/gradient:", "selftest/gradient_shifted:"] {
            assert!(
                stdout.contains(case),
                "the listing did not list the golden case {case}: {stdout}"
            );
        }
    }

    #[test]
    fn ci_list_lists_golden_cases_without_a_device() {
        check_lists_golden_cases(xtask_without_device(&["ci", "--list"]));
    }

    negative_control!(
        ci_list_lists_golden_cases_without_a_device,
        "a listing that passes without reaching the golden cases (`gate --list`)",
        expected = "the listing did not list the golden case",
        check_lists_golden_cases(xtask_without_device(&["gate", "--list"]))
    );
}

mod reference_png {
    //! Reading a reference image. The case format holds a reference image, compared with the render to the
    //! tolerance in 8-bit steps; the runner's reader
    //! states its domain as "an 8-bit RGB or RGBA PNG; alpha is dropped". The merge moved the reader from png 0.17 to
    //! 0.18, so these pin the reader's contract from outside: an RGBA reference reads as its RGB with alpha dropped (not
    //! premultiplied), a reference in any other colour type or depth is refused naming the file rather than misread as
    //! 8-bit RGB, a damaged file is refused rather than panicking, and an image written by the runner reads back as
    //! itself at sizes whose rows are not a multiple of four bytes. Known values are hand-filled. Each test has a
    //! registered negative control.

    use std::fs;
    use std::io::BufWriter;
    use std::path::{Path, PathBuf};

    use validation::negative_control;
    use xtask::golden::Image;

    fn scratch(name: &str) -> PathBuf {
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("golden_png_{name}"));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// Writes `data` as a PNG of the given colour type and depth, with png itself (not the runner's writer).
    fn write_raw(
        path: &Path,
        w: u32,
        h: u32,
        colour: png::ColorType,
        depth: png::BitDepth,
        data: &[u8],
    ) {
        let file = fs::File::create(path).unwrap();
        let mut encoder = png::Encoder::new(BufWriter::new(file), w, h);
        encoder.set_color(colour);
        encoder.set_depth(depth);
        encoder
            .write_header()
            .unwrap()
            .write_image_data(data)
            .unwrap();
    }

    // --- An RGBA reference reads as its RGB, alpha dropped ------------------------------------------------------------

    /// A 3x2 RGBA image whose pixels carry alphas 0, 1, 128, 254, 255 and 7.
    const RGBA: [u8; 24] = [
        10, 20, 30, 0, //
        40, 50, 60, 1, //
        70, 80, 90, 128, //
        100, 110, 120, 254, //
        130, 140, 150, 255, //
        255, 0, 200, 7, //
    ];

    /// The RGB the reader must give for `RGBA`: each pixel's first three bytes.
    fn rgb_dropping_alpha() -> Vec<u8> {
        RGBA.chunks(4).flat_map(|p| [p[0], p[1], p[2]]).collect()
    }

    /// The RGB a reader that premultiplied by alpha would give: a wrong reading.
    #[cfg(feature = "controls")]
    fn rgb_premultiplied() -> Vec<u8> {
        RGBA.chunks(4)
            .flat_map(|p| {
                let m = |c: u8| ((u32::from(c) * u32::from(p[3]) + 127) / 255) as u8;
                [m(p[0]), m(p[1]), m(p[2])]
            })
            .collect()
    }

    fn check_rgba_reads_as(name: &str, expected: Vec<u8>) {
        let path = scratch(name).join("rgba.png");
        write_raw(
            &path,
            3,
            2,
            png::ColorType::Rgba,
            png::BitDepth::Eight,
            &RGBA,
        );
        let image = Image::read_png(&path)
            .unwrap_or_else(|e| panic!("an 8-bit RGBA reference was refused: {e}"));
        assert!(
            (image.width, image.height) == (3, 2) && image.rgb == expected,
            "the RGBA reference did not read as its RGB with alpha dropped: {image:?}"
        );
    }

    #[test]
    fn png_rgba_reference_drops_alpha() {
        check_rgba_reads_as("rgba", rgb_dropping_alpha());
    }

    negative_control!(
        png_rgba_reference_drops_alpha,
        "the RGB a premultiplying reader would give, taken as the expected reading",
        expected = "did not read as its RGB with alpha dropped",
        check_rgba_reads_as("ctl_rgba", rgb_premultiplied())
    );

    // --- A reference that is not 8-bit RGB or RGBA is refused, naming the file -----------------------------------------

    /// Each (colour type, depth, bytes for a 2x1 image) given is written and must be refused, naming the file and the
    /// 8-bit RGB/RGBA domain; none may be read as some other image.
    fn check_formats_refused(name: &str, formats: &[(png::ColorType, png::BitDepth, Vec<u8>)]) {
        let dir = scratch(name);
        for (i, (colour, depth, data)) in formats.iter().enumerate() {
            let path = dir.join(format!("f{i}.png"));
            write_raw(&path, 2, 1, *colour, *depth, data);
            match Image::read_png(&path) {
            Ok(image) => panic!("a {colour:?} {depth:?} reference was read as an image: {image:?}"),
            Err(e) => assert!(
                e.contains(&path.display().to_string()) && e.contains("8-bit RGB or RGBA"),
                "a {colour:?} {depth:?} reference was refused without naming the file and the domain: {e}"
            ),
        }
        }
    }

    #[test]
    fn png_other_formats_refused() {
        use png::{BitDepth::*, ColorType::*};
        check_formats_refused(
            "formats",
            &[
                (Rgb, Sixteen, vec![1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12]),
                (Rgba, Sixteen, vec![9; 16]),
                (Grayscale, Eight, vec![17, 200]),
                (Grayscale, Sixteen, vec![1, 2, 3, 4]),
                (GrayscaleAlpha, Eight, vec![17, 255, 200, 255]),
            ],
        );
    }

    negative_control!(
        png_other_formats_refused,
        "an 8-bit RGB reference given to the refusal check",
        expected = "reference was read as an image",
        check_formats_refused(
            "ctl_formats",
            &[(
                png::ColorType::Rgb,
                png::BitDepth::Eight,
                vec![1, 2, 3, 4, 5, 6]
            )]
        )
    );

    // --- A damaged reference is refused, not a panic ------------------------------------------------------------------

    /// A valid 7x5 RGB reference, cut to `keep` of its bytes (all of them when `keep` is `None`), must be refused naming
    /// the file.
    fn check_damaged_refused(name: &str, keep: Option<usize>) {
        let path = scratch(name).join("damaged.png");
        let data: Vec<u8> = (0..7 * 5 * 3).map(|i| (i * 37 % 256) as u8).collect();
        write_raw(
            &path,
            7,
            5,
            png::ColorType::Rgb,
            png::BitDepth::Eight,
            &data,
        );
        if let Some(keep) = keep {
            let bytes = fs::read(&path).unwrap();
            fs::write(&path, &bytes[..keep.min(bytes.len())]).unwrap();
        }
        match Image::read_png(&path) {
            Ok(_) => panic!("a damaged reference was read as an image"),
            Err(e) => assert!(
                e.contains(&path.display().to_string()),
                "a damaged reference was refused without naming the file: {e}"
            ),
        }
    }

    #[test]
    fn png_damaged_reference_refused() {
        // Empty; the signature only; the header but no image data; the image data cut short.
        for (i, keep) in [0, 8, 33, 50].into_iter().enumerate() {
            check_damaged_refused(&format!("damaged_{i}"), Some(keep));
        }
        // Not a PNG at all.
        let path = scratch("not_png").join("reference.png");
        fs::write(&path, b"P6\n2 1\n255\n\x01\x02\x03\x04\x05\x06").unwrap();
        assert!(
            Image::read_png(&path).is_err_and(|e| e.contains(&path.display().to_string())),
            "a file that is not a PNG was not refused naming the file"
        );
    }

    negative_control!(
        png_damaged_reference_refused,
        "the undamaged file given to the refusal check",
        expected = "a damaged reference was read as an image",
        check_damaged_refused("ctl_damaged", None)
    );

    // --- The runner's writer and reader round-trip ---------------------------------------------------------------------

    /// A w x h image whose every byte differs from its neighbours'.
    fn pattern(w: u32, h: u32) -> Image {
        Image {
            width: w,
            height: h,
            rgb: (0..w * h * 3).map(|i| (i * 53 % 256) as u8).collect(),
        }
    }

    /// Writes each image with the runner's writer and reads it back with its reader; the read must be `expected(image)`.
    fn check_round_trip(name: &str, expected: impl Fn(&Image) -> Image) {
        let dir = scratch(name);
        for (w, h) in [(1, 1), (3, 2), (7, 5), (1, 9), (257, 1)] {
            let image = pattern(w, h);
            let path = dir.join(format!("{w}x{h}.png"));
            image.write_png(&path).unwrap();
            let read = Image::read_png(&path).unwrap();
            assert!(
                read == expected(&image),
                "{w}x{h}: the image did not read back as written"
            );
        }
    }

    #[test]
    fn png_round_trip() {
        check_round_trip("round_trip", Image::clone);
    }

    negative_control!(
        png_round_trip,
        "the expected reading with its first byte changed by one step",
        expected = "the image did not read back as written",
        check_round_trip("ctl_round_trip", |i| {
            let mut j = i.clone();
            j.rgb[0] = j.rgb[0].wrapping_add(1);
            j
        })
    );
}

mod route_column {
    //! The DECODE-preset and ROUNDTRIP-preset goldens' `fixtures/golden/BASELINES.md` rows carry a route column, closed
    //! form or table, the two ways a shader feature reaches a chart; every current row is closed form; a change of route
    //! is a recorded conversion, so the runner reads the column and refuses any other value. Each preset case is
    //! found on disk, not from a list, and every check has a registered negative control.
    //!
    //! What a route row must still be: its hash checked against the reference and its decision a recorded `R-n` or PR
    //! number, the same refusals a row without a route has, so the new column opens no way around them.

    use std::fs;
    use std::path::{Path, PathBuf};

    use sha2::{Digest, Sha256};
    use validation::negative_control;
    use xtask::golden;

    /// The golden suites whose reference is the CPU decode at each pixel's chart point (audit F18).
    const PRESET_SUITES: [&str; 2] = ["decode-preset", "roundtrip-preset"];

    fn repo_root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("qa_audit20_{name}"));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("scratch created");
        dir
    }

    fn copy_tree(from: &Path, to: &Path) {
        fs::create_dir_all(to).expect("dir created");
        for entry in fs::read_dir(from).expect("dir read") {
            let entry = entry.expect("entry");
            let target = to.join(entry.file_name());
            if entry.path().is_dir() {
                copy_tree(&entry.path(), &target);
            } else {
                fs::copy(entry.path(), &target).expect("copied");
            }
        }
    }

    fn sha(path: &Path) -> String {
        format!("{:x}", Sha256::digest(fs::read(path).expect("read")))
    }

    /// A markdown table line's cells, trimmed, with the outer pipes dropped.
    fn cells(line: &str) -> Vec<String> {
        line.trim()
            .trim_matches('|')
            .split('|')
            .map(|c| c.trim().to_owned())
            .collect()
    }

    /// Every preset case under `root`, as `<suite>/<case>`, from the case directories on disk.
    fn preset_cases(root: &Path) -> Vec<String> {
        let mut cases = Vec::new();
        for suite in PRESET_SUITES {
            for entry in fs::read_dir(root.join("fixtures/golden").join(suite)).expect("suite read")
            {
                let entry = entry.expect("entry");
                if entry.path().is_dir() {
                    cases.push(format!("{suite}/{}", entry.file_name().to_string_lossy()));
                }
            }
        }
        cases.sort();
        cases
    }

    /// Each preset case under `root` has exactly one row in `baselines`, of four cells, case, hash, route and decision, its
    /// route `closed form` and its hash the case's reference's. Returns how many cases were checked.
    fn check_preset_rows(root: &Path, baselines: &str) -> usize {
        let cases = preset_cases(root);
        for case in &cases {
            let rows: Vec<Vec<String>> = baselines
                .lines()
                .map(cells)
                .filter(|c| c[0].trim_matches('`') == case)
                .collect();
            assert_eq!(
                rows.len(),
                1,
                "{case}: {} BASELINES.md rows, not one",
                rows.len()
            );
            let row = &rows[0];
            assert_eq!(row.len(), 4, "{case}: its row has no route cell: {row:?}");
            assert_eq!(
                row[2], "closed form",
                "{case}: its route is not closed form: {row:?}"
            );
            let reference = root
                .join("fixtures/golden")
                .join(case)
                .join("reference.png");
            assert_eq!(
                row[1].trim_matches('`'),
                sha(&reference),
                "{case}: its row's hash is not its reference's"
            );
        }
        cases.len()
    }

    // --- Every current preset row names closed form (edit 20: "every current row is closed form") ---------------------

    /// The repo's BASELINES.md against the repo's preset cases; nine cases on disk today (seven DECODE-preset, two
    /// ROUNDTRIP-preset), so the check reads at least one row of each suite.
    fn check_repo_preset_rows(baselines: &str) {
        let n = check_preset_rows(&repo_root(), baselines);
        assert!(n >= 9, "only {n} preset cases found on disk");
    }

    #[test]
    fn every_preset_row_is_closed_form() {
        check_repo_preset_rows(
            &fs::read_to_string(repo_root().join("fixtures/golden/BASELINES.md"))
                .expect("baselines"),
        );
    }

    negative_control!(
        every_preset_row_is_closed_form,
        "the last preset row's route set to table",
        expected = "its route is not closed form",
        {
            let text =
                fs::read_to_string(repo_root().join("fixtures/golden/BASELINES.md")).unwrap();
            let at = text.rfind("| closed form |").expect("a route cell");
            let mut edited = text.clone();
            edited.replace_range(at..at + "| closed form |".len(), "| table |");
            check_repo_preset_rows(&edited);
        }
    );

    /// The same check, as its own test so the dropped-cell control has a name of its own (one control per test).
    #[test]
    fn every_preset_row_has_a_route_cell() {
        check_repo_preset_rows(
            &fs::read_to_string(repo_root().join("fixtures/golden/BASELINES.md"))
                .expect("baselines"),
        );
    }

    negative_control!(
        every_preset_row_has_a_route_cell,
        "a preset row with its route cell dropped",
        expected = "its row has no route cell",
        check_repo_preset_rows(
            &fs::read_to_string(repo_root().join("fixtures/golden/BASELINES.md"))
                .unwrap()
                .replacen(" | closed form |", " |", 1),
        )
    );

    // --- The runner loads the repo's preset suites with their route rows ---------------------------------------------

    /// Both preset suites under `root` load, each with at least one case.
    fn check_suites_load(root: &Path) {
        for suite in PRESET_SUITES {
            let cases = golden::load_suite(root, suite)
                .unwrap_or_else(|e| panic!("suite {suite} refused: {e}"));
            assert!(!cases.is_empty(), "suite {suite} loaded no case");
        }
    }

    #[test]
    fn runner_loads_preset_suites_with_routes() {
        check_suites_load(&repo_root());
    }

    negative_control!(
        runner_loads_preset_suites_with_routes,
        "the repo's preset suites with one route misspelt",
        expected = "suite decode-preset refused",
        check_suites_load(&preset_root("ctl_load", |t| with_latent_route(
            t,
            "closed  form"
        )))
    );

    /// A scratch root holding the repo's preset suites, and the repo's BASELINES.md passed through `edit`.
    fn preset_root(name: &str, edit: impl Fn(&str) -> String) -> PathBuf {
        let root = scratch(name);
        for suite in PRESET_SUITES {
            copy_tree(
                &repo_root().join("fixtures/golden").join(suite),
                &root.join("fixtures/golden").join(suite),
            );
        }
        let text = fs::read_to_string(repo_root().join("fixtures/golden/BASELINES.md"))
            .expect("baselines");
        fs::write(root.join("fixtures/golden/BASELINES.md"), edit(&text))
            .expect("baselines written");
        root
    }

    /// `decode-preset/latent`'s row, with its route cell replaced by `route`.
    fn with_latent_route(text: &str, route: &str) -> String {
        text.lines()
            .map(|line| {
                let c = cells(line);
                if c[0] == "`decode-preset/latent`" && c.len() == 4 {
                    format!("| {} | {} | {route} | {} |", c[0], c[1], c[3])
                } else {
                    line.to_owned()
                }
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Loads both preset suites of a scratch root whose `decode-preset/latent` row names `route`.
    fn load_latent_route(name: &str, route: &str) -> Result<(), String> {
        let root = preset_root(name, |t| with_latent_route(t, route));
        for suite in PRESET_SUITES {
            golden::load_suite(&root, suite)?;
        }
        Ok(())
    }

    // --- Both routes, closed form and table, load; nothing else does ------------------------------------------------

    /// A row naming `closed form` and a row naming `table` both load: a recorded conversion to the table route is a row
    /// the runner accepts.
    fn check_both_routes_load(name: &str, routes: [&str; 2]) {
        for route in routes {
            load_latent_route(&format!("{name}_{}", route.replace(' ', "_")), route)
                .unwrap_or_else(|e| panic!("route `{route}` was refused: {e}"));
        }
    }

    #[test]
    fn closed_form_and_table_routes_load() {
        check_both_routes_load("ok", ["closed form", "table"]);
    }

    negative_control!(
        closed_form_and_table_routes_load,
        "a route spelled as a lookup texture",
        expected = "route `lookup texture` was refused",
        check_both_routes_load("ctl_ok", ["closed form", "lookup texture"])
    );

    /// Each of `routes` in `decode-preset/latent`'s row is refused, the message naming the route.
    fn check_routes_refused(name: &str, routes: &[&str]) {
        for (k, route) in routes.iter().enumerate() {
            match load_latent_route(&format!("{name}_{k}"), route) {
                Ok(()) => panic!("route `{route}` was not refused"),
                Err(e) => assert!(
                    e.contains(&format!("`{route}`")) && e.contains("decode-preset/latent"),
                    "route `{route}` refused for another reason: {e}"
                ),
            }
        }
    }

    #[test]
    fn other_routes_are_refused() {
        check_routes_refused(
            "bad",
            &[
                "lookup texture",
                "closed-form",
                "CLOSED FORM",
                "tables",
                "closed form or table",
                "route-925",
                "",
            ],
        );
    }

    negative_control!(
        other_routes_are_refused,
        "the table route, which is one of the two",
        expected = "route `table` was not refused",
        check_routes_refused("ctl_bad", &["table"])
    );

    // --- A route row keeps the refusals: its hash and its decision are still checked --------------------------------

    /// A route row for `decode-preset/latent` whose hash is `roundtrip-preset/latent`'s is refused as a changed reference.
    fn check_route_row_hash_checked(name: &str, wrong: bool) {
        let other = sha(&repo_root().join("fixtures/golden/roundtrip-preset/latent/reference.png"));
        let mine = sha(&repo_root().join("fixtures/golden/decode-preset/latent/reference.png"));
        assert_ne!(other, mine, "the two references differ");
        let root = preset_root(name, |t| {
            if wrong {
                t.replacen(
                    &format!("`{mine}` | closed form"),
                    &format!("`{other}` | closed form"),
                    1,
                )
            } else {
                t.to_owned()
            }
        });
        match golden::load_suite(&root, "decode-preset") {
            Ok(_) => panic!("a route row with another reference's hash loaded"),
            Err(e) => assert!(
                e.contains("changed without"),
                "refused for another reason: {e}"
            ),
        }
    }

    #[test]
    fn route_row_hash_is_checked() {
        check_route_row_hash_checked("hash", true);
    }

    negative_control!(
        route_row_hash_is_checked,
        "the row's hash left right",
        expected = "a route row with another reference's hash loaded",
        check_route_row_hash_checked("ctl_hash", false)
    );

    /// A route row for `decode-preset/latent` whose decision is `decision` is refused with `refusal`.
    fn check_route_row_decision(name: &str, decision: &str, refusal: &str) {
        let root = preset_root(name, |t| {
            t.lines()
                .map(|line| {
                    let c = cells(line);
                    if c[0] == "`decode-preset/latent`" && c.len() == 4 {
                        format!("| {} | {} | {} | {decision} |", c[0], c[1], c[2])
                    } else {
                        line.to_owned()
                    }
                })
                .collect::<Vec<_>>()
                .join("\n")
        });
        match golden::load_suite(&root, "decode-preset") {
            Ok(_) => panic!("a route row with decision `{decision}` loaded"),
            Err(e) => assert!(e.contains(refusal), "refused for another reason: {e}"),
        }
    }

    #[test]
    fn route_row_decision_is_checked() {
        check_route_row_decision("unnamed", "re-made by hand", "names no decision");
    }

    negative_control!(
        route_row_decision_is_checked,
        "a named ruling in the route row",
        expected = "a route row with decision `PR #931` loaded",
        check_route_row_decision("ctl_decision", "PR #931", "names no decision")
    );
}

// --- Gates, the golden check and the ledger read nothing under the frozen history folder -------------------------

/// Every `.rs` file under `dir` (repo-relative), with its text.
fn rust_files(dir: &str, out: &mut Vec<(String, String)>) {
    let Ok(entries) = fs::read_dir(repo_root().join(dir)) else {
        return;
    };
    for entry in entries {
        let entry = entry.expect("entry read");
        let rel = format!("{dir}/{}", entry.file_name().to_string_lossy());
        if entry.path().is_dir() {
            rust_files(&rel, out);
        } else if rel.ends_with(".rs") {
            let text = fs::read_to_string(entry.path()).expect("source read");
            out.push((rel, text));
        }
    }
}

/// Panics naming each non-comment line of `files` that names a path under the history folder or one of the two files
/// it holds. The needles are built from pieces so this file does not name them itself; the vocabulary lint's
/// exclusion list names the folder to skip it, which opens nothing.
fn check_reads_no_history(files: &[(String, String)]) {
    let needles = [
        concat!("docs/", "history"),
        concat!("decisions", ".md"),
        concat!("requirements", ".yaml"),
    ];
    let mut found = Vec::new();
    for (path, text) in files {
        for (n, line) in text.lines().enumerate() {
            let code = !line.trim_start().starts_with("//");
            let exclusion = line.contains("DOCS_EXCLUDED");
            if code && !exclusion && needles.iter().any(|needle| line.contains(needle)) {
                found.push(format!("{path}:{}", n + 1));
            }
        }
    }
    assert!(
        found.is_empty(),
        "code reads a path under the history folder: {found:?}"
    );
}

#[test]
fn gates_golden_and_ledger_read_nothing_under_history() {
    let mut files = Vec::new();
    for dir in [
        "crates/validation/src",
        "crates/validation/tests",
        "crates/ledger/src",
        "crates/ledger/tests",
        "xtask/src",
        "xtask/tests",
    ] {
        rust_files(dir, &mut files);
    }
    assert!(
        files.len() > 100,
        "the scan found only {} files",
        files.len()
    );
    check_reads_no_history(&files);
}

negative_control!(
    gates_golden_and_ledger_read_nothing_under_history,
    "a gate that reads the requirements file from the history folder",
    expected = "code reads a path under the history folder",
    check_reads_no_history(&[(
        "crates/validation/src/gate/mod.rs".to_owned(),
        format!(
            "let p = root.join(\"{}/{}\");",
            concat!("docs/", "history"),
            concat!("requirements", ".yaml")
        ),
    )])
);
