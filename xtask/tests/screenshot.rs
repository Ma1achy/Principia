//! `cargo xtask screenshot selftest` (REQ-TOOL-134): the layout case writes its capture beside its reference; the
//! presence-only case passes, and fails naming the control when one control is removed (R-68, R-129). Each test runs
//! on a copy of `fixtures/screenshot/selftest/` under its own root, so the captures land in that root's `target/`.
//! A control laid out below a 120×20 surface fails presence, named as clipped; inside it, it passes (REQ-TOOL-136,
//! R-275).

#[path = "../../crates/validation/tests/support/scratch.rs"]
mod scratch;

use std::fs;
use std::path::{Path, PathBuf};

use validation::negative_control;
use xtask::screenshot::{self, CaseResult, Outcome};

const SUITE: &str = "selftest";

/// The repo's selftest suite directory.
fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join(screenshot::SUITES)
        .join(SUITE)
}

/// A root holding a copy of the selftest suite, its surface's controls filtered by `keep` (by label).
fn root(name: &str, keep: impl Fn(&str) -> bool) -> PathBuf {
    let root = validation::kept_path!(name);
    let _ = fs::remove_dir_all(&root);
    let dir = root.join(screenshot::SUITES).join(SUITE);
    fs::create_dir_all(&dir).expect("suite dir created");
    for file in ["cases.json", "reference.png"] {
        fs::copy(fixture().join(file), dir.join(file)).expect("fixture copied");
    }
    let text = fs::read_to_string(fixture().join("surface.json")).expect("surface read");
    let mut surface: serde_json::Value = serde_json::from_str(&text).expect("surface parsed");
    surface["controls"]
        .as_array_mut()
        .expect("controls")
        .retain(|c| keep(c["label"].as_str().expect("label")));
    fs::write(dir.join("surface.json"), surface.to_string()).expect("surface written");
    root
}

/// The result of the case `case` of the selftest suite under `root`.
fn case(root: &Path, case: &str) -> CaseResult {
    screenshot::run_suite(root, SUITE)
        .expect("suite read")
        .into_iter()
        .find(|r| r.case == case)
        .unwrap_or_else(|| panic!("no case `{case}`"))
}

/// The layout case's capture under `root`, after checking it is of the surface's size and sits beside a
/// byte-for-byte copy of the reference it names.
fn capture(root: &Path) -> Vec<u8> {
    let result = case(root, "layout");
    let Ok(Outcome::Captured { capture, artboard }) = &result.result else {
        panic!("layout case did not capture: {result}");
    };
    assert_eq!(
        capture.parent(),
        artboard.parent(),
        "capture not beside its reference"
    );
    assert!(capture.starts_with(root.join(screenshot::OUT)));
    assert_eq!(
        fs::read(artboard).expect("artboard copy"),
        fs::read(fixture().join("reference.png")).expect("reference"),
        "the copy beside the capture is not the reference"
    );
    let (size, rgba) = screenshot::read_png(capture).expect("capture decoded");
    assert_eq!(size, [240, 80], "capture not the surface's size");
    rgba
}

/// The layout case under `root` wrote its capture beside its reference, and the capture shows the surface's controls:
/// it differs from the capture under `other`, whose surface lacks one of them. Two captures on one backend are
/// compared, so the check holds on every backend (an empty panel need not render uniform, as on llvmpipe).
fn check_capture(root: &Path, other: &Path) {
    assert!(
        capture(root) != capture(other),
        "capture is identical to a surface lacking a control: the surface's controls were not drawn"
    );
}

#[test]
fn screenshot_selftest_layout_writes_capture_beside_reference() {
    check_capture(
        &root("shot_layout", |_| true),
        &root("shot_layout_other", |l| l != "Selftest checkbox"),
    );
}

negative_control!(
    screenshot_selftest_layout_writes_capture_beside_reference,
    "two captures of the same surface are identical, which the capture check must reject",
    expected = "capture is identical",
    check_capture(
        &root("shot_layout_control", |_| true),
        &root("shot_layout_control_other", |_| true),
    )
);

/// The presence-only case under `root` passes, finding both controls.
fn check_presence_passes(root: &Path) {
    let result = case(root, "presence");
    assert_eq!(
        result.result,
        Ok(Outcome::Present {
            controls: vec!["Selftest button".into(), "Selftest checkbox".into()]
        }),
        "presence case failed: {result}"
    );
}

#[test]
fn screenshot_selftest_presence_passes() {
    check_presence_passes(&root("shot_presence", |_| true));
}

negative_control!(
    screenshot_selftest_presence_passes,
    "a surface lacking a listed control must fail the presence case",
    expected = "presence case failed",
    check_presence_passes(&root("shot_presence_control", |l| l != "Selftest button"))
);

/// The presence-only case under `root` fails, naming `Selftest checkbox` and no other control.
fn check_presence_names_removed(root: &Path) {
    let result = case(root, "presence");
    let Err(message) = &result.result else {
        panic!("presence case did not fail: {result}");
    };
    assert!(
        message.contains("`Selftest checkbox`") && !message.contains("`Selftest button`"),
        "failure does not name exactly the removed control: {message}"
    );
}

#[test]
fn screenshot_presence_fails_naming_removed_control() {
    check_presence_names_removed(&root("shot_removed", |l| l != "Selftest checkbox"));
}

negative_control!(
    screenshot_presence_fails_naming_removed_control,
    "with both controls present, the presence case passes, so the removal check must fail",
    expected = "presence case did not fail",
    check_presence_names_removed(&root("shot_removed_control", |_| true))
);

/// `screenshot::run` over `root` fails, and so the CLI exits non-zero, when a case fails.
fn check_run_fails(root: &Path) {
    let outcome = screenshot::run(root, screenshot::Which::One(SUITE));
    assert!(
        outcome.is_err(),
        "run passed with a failing case: {outcome:?}"
    );
}

#[test]
fn screenshot_run_fails_on_a_failing_case() {
    check_run_fails(&root("shot_run", |l| l != "Selftest button"));
}

negative_control!(
    screenshot_run_fails_on_a_failing_case,
    "with every case passing, run must pass, so the failure check must fail",
    expected = "run passed with a failing case",
    check_run_fails(&root("shot_run_control", |_| true))
);

/// `--all` finds the selftest suite in the repo.
fn check_listed(root: &Path) {
    let suites = screenshot::list_suites(root).expect("suites listed");
    assert!(
        suites.iter().any(|s| s == SUITE),
        "selftest not among the suites: {suites:?}"
    );
}

#[test]
fn screenshot_all_lists_selftest() {
    check_listed(&Path::new(env!("CARGO_MANIFEST_DIR")).join(".."));
}

negative_control!(
    screenshot_all_lists_selftest,
    "a root whose suite has no cases.json lists no selftest",
    expected = "selftest not among the suites",
    {
        let root = root("shot_list_control", |_| true);
        fs::remove_file(root.join(screenshot::SUITES).join(SUITE).join("cases.json"))
            .expect("cases.json removed");
        check_listed(&root);
    }
);

/// `screenshot --all` over `root` fails, naming the missing suites, when it finds no suite: a run of nothing must not
/// pass (PIT-3).
fn check_all_with_no_suite_fails(root: &Path) {
    let outcome = screenshot::run(root, screenshot::Which::All);
    assert!(
        outcome.as_ref().is_err_and(|e| e.contains("no suite")),
        "--all found no suite to run and did not fail: {outcome:?}"
    );
}

#[test]
fn screenshot_all_with_no_suite_fails() {
    let root = validation::kept_path!("shot_all_empty");
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(root.join(screenshot::SUITES)).expect("empty suites dir created");
    check_all_with_no_suite_fails(&root);
}

negative_control!(
    screenshot_all_with_no_suite_fails,
    "with a passing suite present, --all passes, so the no-suite check must fail",
    expected = "did not fail",
    check_all_with_no_suite_fails(&root("shot_all_empty_control", |_| true))
);

/// `cargo xtask screenshot <arg>` exits 2, the usage error, so a flag is never taken for a suite name.
fn check_flag_is_usage_error(arg: &str) {
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_xtask"))
        .args(["screenshot", arg])
        .output()
        .expect("xtask ran");
    assert_eq!(
        out.status.code(),
        Some(2),
        "`screenshot {arg}` is not a usage error: {}",
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn screenshot_flag_is_not_a_suite() {
    check_flag_is_usage_error("--bogus");
}

negative_control!(
    screenshot_flag_is_not_a_suite,
    "a suite name that is not a flag runs as a suite, and an unknown one exits 1, not 2",
    expected = "is not a usage error",
    check_flag_is_usage_error("no_such_suite")
);

/// The capture of the selftest surface resized to `size`, under a root of its own named `name`.
fn capture_at(name: &str, size: [u32; 2]) -> Vec<u8> {
    let root = root(name, |_| true);
    let path = root
        .join(screenshot::SUITES)
        .join(SUITE)
        .join("surface.json");
    let mut surface: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&path).expect("surface read"))
            .expect("surface parsed");
    surface["size"] = serde_json::json!(size);
    fs::write(&path, surface.to_string()).expect("surface written");
    let result = case(&root, "layout");
    let Ok(Outcome::Captured { capture, .. }) = &result.result else {
        panic!("layout case did not capture: {result}");
    };
    let (got, rgba) = screenshot::read_png(capture).expect("capture decoded");
    assert_eq!(got, size, "capture not the surface's size");
    rgba
}

/// The surface's declared size bounds its layout: the capture at `[narrow, 80]` is not the left `narrow` columns of
/// the capture at `[240, 80]`, since a panel too narrow for its controls lays them out (clips, wraps) within it.
fn check_size_bounds_layout(narrow: u32) {
    let wide = capture_at(&format!("shot_size_wide_{narrow}"), [240, 80]);
    let cut = capture_at(&format!("shot_size_narrow_{narrow}"), [narrow, 80]);
    let left: Vec<u8> = wide
        .chunks(240 * 4)
        .flat_map(|row| &row[..(narrow * 4) as usize])
        .copied()
        .collect();
    assert!(
        cut != left,
        "the capture at width {narrow} is the wide one cut down: the surface's size does not bound its layout"
    );
}

#[test]
fn screenshot_surface_size_bounds_layout() {
    check_size_bounds_layout(60);
}

negative_control!(
    screenshot_surface_size_bounds_layout,
    "at the full width, the capture is the wide one, so the size check must fail",
    expected = "is the wide one cut down",
    check_size_bounds_layout(240)
);

/// A root holding a one-case presence suite over a 120×20 surface of the buttons `labels`, in order, whose case lists
/// `Clip target` (R-275). The panel lays its controls out top-down, so a control after the first sits below the
/// surface.
fn clip_root(name: &str, labels: &[&str]) -> PathBuf {
    let root = validation::kept_path!(name);
    let _ = fs::remove_dir_all(&root);
    let dir = root.join(screenshot::SUITES).join(SUITE);
    fs::create_dir_all(&dir).expect("suite dir created");
    let controls: Vec<_> = labels
        .iter()
        .map(|l| serde_json::json!({ "kind": "button", "label": l }))
        .collect();
    let surface = serde_json::json!({ "size": [120, 20], "controls": controls });
    fs::write(dir.join("surface.json"), surface.to_string()).expect("surface written");
    let cases = serde_json::json!({ "cases": [
        { "name": "presence", "surface": "surface.json", "controls": ["Clip target"] }
    ] });
    fs::write(dir.join("cases.json"), cases.to_string()).expect("cases written");
    root
}

/// The presence case under `root` fails, naming `Clip target` as clipped, not as absent.
fn check_clipped_fails(root: &Path) {
    let result = case(root, "presence");
    let Err(message) = &result.result else {
        panic!("presence case with the control below the surface did not fail: {result}");
    };
    assert!(
        message.contains("clipped out of surface")
            && message.contains("`Clip target`")
            && !message.contains("absent"),
        "failure does not name `Clip target` as clipped: {message}"
    );
}

#[test]
fn screenshot_presence_fails_naming_clipped_control() {
    check_clipped_fails(&clip_root("shot_clipped", &["Clip filler", "Clip target"]));
}

negative_control!(
    screenshot_presence_fails_naming_clipped_control,
    "the same control laid out first, inside the surface, is present, so the clipped check must fail",
    expected = "did not fail",
    check_clipped_fails(&clip_root("shot_clipped_control", &["Clip target", "Clip filler"]))
);

/// The presence case under `root` passes, finding `Clip target`.
fn check_inside_passes(root: &Path) {
    let result = case(root, "presence");
    assert_eq!(
        result.result,
        Ok(Outcome::Present {
            controls: vec!["Clip target".into()]
        }),
        "presence case with the control inside the surface failed: {result}"
    );
}

#[test]
fn screenshot_presence_passes_control_inside_surface() {
    check_inside_passes(&clip_root("shot_inside", &["Clip target", "Clip filler"]));
}

negative_control!(
    screenshot_presence_passes_control_inside_surface,
    "the same control laid out below the surface is clipped, so the inside check must fail",
    expected = "inside the surface failed",
    check_inside_passes(&clip_root(
        "shot_inside_control",
        &["Clip filler", "Clip target"]
    ))
);

/// A root holding the suite `gui` of `cases`, with 01_main.png at its artboard path, for `gui` surfaces (R-274;
/// RQ-253). Its captures land in that root's `target/`.
fn gui_root(name: &str, cases: serde_json::Value) -> PathBuf {
    let root = validation::kept_path!(name);
    let _ = fs::remove_dir_all(&root);
    let dir = root.join(screenshot::SUITES).join("gui");
    fs::create_dir_all(&dir).expect("suite dir created");
    fs::write(dir.join("cases.json"), cases.to_string()).expect("cases written");
    let artboard = root.join("docs/gui/design");
    fs::create_dir_all(&artboard).expect("artboard dir created");
    fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../docs/gui/design/01_main.png"),
        artboard.join("01_main.png"),
    )
    .expect("artboard copied");
    root
}

/// A `gui` case on 01_main with `steps`: a layout case beside the artboard, and a presence case listing `controls`.
fn gui_cases(steps: &[&str], controls: &[&str]) -> serde_json::Value {
    let surface = serde_json::json!({ "kind": "gui", "screen": "01_main", "steps": steps });
    serde_json::json!({ "cases": [
        { "name": "layout", "surface": surface, "artboard": "docs/gui/design/01_main.png" },
        { "name": "presence", "surface": surface, "controls": controls },
    ] })
}

/// Under `root`, the layout case wrote gui's capture, at the artboard's size, beside a copy of the artboard, with the
/// names file beside it; and the presence case found every control it lists in the capture's names.
fn check_gui_surface(root: &Path) {
    let results = screenshot::run_suite(root, "gui").expect("suite read");
    let layout = &results[0];
    let Ok(Outcome::Captured { capture, artboard }) = &layout.result else {
        panic!("gui layout case did not capture: {layout}");
    };
    assert_eq!(
        capture.parent(),
        artboard.parent(),
        "capture not beside its artboard"
    );
    let (size, _) = screenshot::read_png(capture).expect("capture decoded");
    assert_eq!(size, [2160, 1350], "the capture is not the artboard's size");
    let names = capture.with_file_name(screenshot::NAMES);
    assert!(names.is_file(), "no names file beside the capture");
    let presence = &results[1];
    assert!(
        matches!(presence.result, Ok(Outcome::Present { .. })),
        "gui presence case failed: {presence}"
    );
}

#[test]
fn screenshot_gui_surface_spawns_capture_mode_with_its_steps() {
    check_gui_surface(&gui_root(
        "shot_gui",
        gui_cases(
            &["raise_warning", "click_footer"],
            &["mock engine", "⚠ 1 · × 0 · console ▾", "Console"],
        ),
    ));
}

negative_control!(
    screenshot_gui_surface_spawns_capture_mode_with_its_steps,
    "without the steps there is no warning and no console, so the presence case must fail",
    expected = "gui presence case failed",
    check_gui_surface(&gui_root(
        "shot_gui_control",
        gui_cases(&[], &["mock engine", "⚠ 1 · × 0 · console ▾", "Console"]),
    ))
);

/// A `surface` reads as `data` when it is a path, as `gui` when it is the object; an unknown kind or step is refused.
fn check_surface_forms(cases: &str) {
    let parse = |surface: &str| {
        serde_json::from_str::<screenshot::SurfaceRef>(surface).map_err(|e| e.to_string())
    };
    assert_eq!(
        parse(r#""surface.json""#),
        Ok(screenshot::SurfaceRef::Data("surface.json".into()))
    );
    assert_eq!(
        parse(
            r#"{"kind":"gui","screen":"01_main","steps":["f3","raise_warning","raise_error","click_footer"]}"#
        ),
        Ok(screenshot::SurfaceRef::Gui(screenshot::GuiSurface {
            kind: screenshot::GuiKind::Gui,
            screen: "01_main".into(),
            engine: Default::default(),
            quad: None,
            steps: vec![
                screenshot::GuiStep::F3,
                screenshot::GuiStep::RaiseWarning,
                screenshot::GuiStep::RaiseError,
                screenshot::GuiStep::ClickFooter,
            ],
        }))
    );
    for refused in [
        r#"{"kind":"data","screen":"01_main"}"#,
        r#"{"kind":"gui","screen":"01_main","steps":["zoom"]}"#,
        r#"{"kind":"gui","screen":"01_main","extra":1}"#,
    ] {
        assert!(parse(refused).is_err(), "{refused} was accepted");
    }
    // The selftest suite's cases, unchanged, still read as `data` cases.
    let value: serde_json::Value = serde_json::from_str(cases).expect("cases parsed");
    for case in value["cases"].as_array().expect("cases") {
        let surface = parse(&case["surface"].to_string()).expect("surface read");
        assert!(
            matches!(surface, screenshot::SurfaceRef::Data(_)),
            "a selftest case's surface is not a data surface: {surface:?}"
        );
    }
}

#[test]
fn screenshot_gui_surface_data_case_unchanged() {
    check_surface_forms(&fs::read_to_string(fixture().join("cases.json")).expect("cases read"));
}

negative_control!(
    screenshot_gui_surface_data_case_unchanged,
    "a suite whose case names a gui object is not all data cases",
    expected = "is not a data surface",
    check_surface_forms(&gui_cases(&[], &["x"]).to_string())
);

/// A failing case names its surface: a `data` surface by its path, a `gui` one by its screen.
fn check_surface_shown(gui_shown: &str) {
    assert_eq!(
        screenshot::SurfaceRef::Data("surface.json".into()).to_string(),
        "surface.json"
    );
    let gui = screenshot::SurfaceRef::Gui(screenshot::GuiSurface {
        kind: screenshot::GuiKind::Gui,
        screen: "01_main".into(),
        engine: Default::default(),
        quad: None,
        steps: Vec::new(),
    });
    assert_eq!(gui.to_string(), gui_shown, "the gui surface's name");
}

#[test]
fn screenshot_surface_ref_names_the_surface() {
    check_surface_shown("gui screen 01_main");
}

negative_control!(
    screenshot_surface_ref_names_the_surface,
    "a gui surface named without its screen must be rejected",
    expected = "the gui surface's name",
    check_surface_shown("gui screen")
);

/// The capture command runs gui's capture mode through cargo, on xtask's own workspace and the mock, with the steps
/// by name.
fn check_command(steps: Vec<screenshot::GuiStep>, want_steps: &str) {
    let gui = screenshot::GuiSurface {
        kind: screenshot::GuiKind::Gui,
        screen: "01_main".into(),
        engine: Default::default(),
        quad: None,
        steps,
    };
    let command = screenshot::capture_command(&gui, Path::new("/out"));
    let args: Vec<String> = command
        .get_args()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    let want = [
        "-p",
        "gui",
        "--features",
        "mock",
        "--",
        "capture",
        "--screen",
        "01_main",
        "--steps",
        want_steps,
        "--out",
        "/out",
    ];
    assert_eq!(&args[..3], ["run", "--quiet", "--manifest-path"]);
    assert!(
        args[3].ends_with("Cargo.toml"),
        "not a manifest: {}",
        args[3]
    );
    assert_eq!(&args[4..], want, "the capture command's arguments");
}

#[test]
fn screenshot_gui_surface_command() {
    check_command(
        vec![screenshot::GuiStep::F3, screenshot::GuiStep::ClickFooter],
        "f3,click_footer",
    );
    check_command(Vec::new(), "");
}

negative_control!(
    screenshot_gui_surface_command,
    "steps in another order are another command",
    expected = "the capture command's arguments",
    check_command(
        vec![screenshot::GuiStep::ClickFooter, screenshot::GuiStep::F3],
        "f3,click_footer"
    )
);

/// The names file's names split by whether their rect meets the capture (R-275); a file for another size is refused.
fn check_read_names(size: [u32; 2]) {
    let text = r#"{"size":[100,50],"names":[
        {"name":"in","rect":[10,10,20,20]},
        {"name":"edge","rect":[100,0,120,10]},
        {"name":"out","rect":[0,60,10,70]},
        {"name":"none","rect":null}
    ]}"#;
    let capture = screenshot::read_names(text, size).expect("names read");
    assert_eq!(capture.names, ["in"]);
    assert_eq!(capture.clipped, ["edge", "out", "none"]);
}

#[test]
fn screenshot_gui_surface_names_split_by_visibility() {
    check_read_names([100, 50]);
    assert!(screenshot::read_names(r#"{"size":[1,1],"names":[]}"#, [2, 2]).is_err());
}

negative_control!(
    screenshot_gui_surface_names_split_by_visibility,
    "names for another capture size are refused",
    expected = "names read",
    check_read_names([200, 50])
);

/// The keyboard's steps (TASK-M6-25), the Manifold view's (TASK-M6-26), TASK-M6-27's and TASK-M6-29's read from their names, and each step's name reads back as itself, as gui's
/// capture mode takes it.
fn check_keyboard_steps(names: &[(&str, screenshot::GuiStep)]) {
    for (name, step) in names {
        let read: screenshot::GuiStep =
            serde_json::from_str(&format!("\"{name}\"")).expect("a step");
        assert_eq!(read, *step, "the step `{name}`");
        assert_eq!(step.name(), *name, "the step's name");
    }
}

const KEYBOARD_STEPS: [(&str, screenshot::GuiStep); 27] = [
    ("f3", screenshot::GuiStep::F3),
    ("raise_warning", screenshot::GuiStep::RaiseWarning),
    ("raise_error", screenshot::GuiStep::RaiseError),
    ("click_footer", screenshot::GuiStep::ClickFooter),
    ("tab", screenshot::GuiStep::Tab),
    ("shift_tab", screenshot::GuiStep::ShiftTab),
    ("enter", screenshot::GuiStep::Enter),
    ("escape", screenshot::GuiStep::Escape),
    ("arrow_up", screenshot::GuiStep::ArrowUp),
    ("arrow_down", screenshot::GuiStep::ArrowDown),
    ("arrow_left", screenshot::GuiStep::ArrowLeft),
    ("arrow_right", screenshot::GuiStep::ArrowRight),
    ("shortcuts", screenshot::GuiStep::Shortcuts),
    ("shift_arrow_up", screenshot::GuiStep::ShiftArrowUp),
    ("shift_arrow_right", screenshot::GuiStep::ShiftArrowRight),
    ("lock", screenshot::GuiStep::Lock),
    ("hover", screenshot::GuiStep::Hover),
    ("alt_1", screenshot::GuiStep::Alt1),
    ("space", screenshot::GuiStep::Space),
    ("scrub_10", screenshot::GuiStep::Scrub10),
    ("scrub_25", screenshot::GuiStep::Scrub25),
    ("scrubbing_10", screenshot::GuiStep::Scrubbing10),
    ("click_node", screenshot::GuiStep::ClickNode),
    ("compass_case_slice", screenshot::GuiStep::CompassCaseSlice),
    ("compass_case_tilt_0", screenshot::GuiStep::CompassCaseTilt0),
    (
        "compass_case_tilt_rect",
        screenshot::GuiStep::CompassCaseTiltRect,
    ),
    (
        "compass_case_tilt_hex",
        screenshot::GuiStep::CompassCaseTiltHex,
    ),
];

#[test]
fn screenshot_gui_keyboard_steps_named() {
    check_keyboard_steps(&KEYBOARD_STEPS);
}

negative_control!(
    screenshot_gui_keyboard_steps_named,
    "a step under another step's name must be rejected",
    expected = "the step `tab`",
    check_keyboard_steps(&[("tab", screenshot::GuiStep::ShiftTab)])
);

/// The value of `name` the command sets: `Some(Some(v))` set to `v`, `Some(None)` removed, `None` left as inherited.
fn env_of(command: &std::process::Command, name: &str) -> Option<Option<String>> {
    command
        .get_envs()
        .find(|(k, _)| *k == name)
        .map(|(_, v)| v.map(|v| v.to_string_lossy().into_owned()))
}

/// A `gui` case naming `mock_invalid` hands the capture mode its region as `PRIN_MOCK_INVALID` (R-467 D8); one naming
/// none removes the variable, so the runner's own environment never flags a case.
fn check_flagging(flagged: Option<&str>, want: Option<Option<String>>) {
    let gui = screenshot::GuiSurface {
        kind: screenshot::GuiKind::Gui,
        screen: "01_main".into(),
        engine: Default::default(),
        quad: None,
        steps: Vec::new(),
    };
    let command = screenshot::capture_command_flagging(&gui, flagged, Path::new("/out"));
    assert_eq!(
        env_of(&command, screenshot::MOCK_INVALID_VAR),
        want,
        "the hook's variable"
    );
    let plain = screenshot::capture_command(&gui, Path::new("/out"));
    let args = |c: &std::process::Command| c.get_args().map(|a| a.to_owned()).collect::<Vec<_>>();
    assert_eq!(args(&command), args(&plain), "the arguments changed");
}

#[test]
fn screenshot_gui_case_flags_the_mock() {
    assert_eq!(screenshot::MOCK_INVALID_VAR, "PRIN_MOCK_INVALID");
    check_flagging(
        Some("-0.5,-0.5,0,1.5"),
        Some(Some("-0.5,-0.5,0,1.5".into())),
    );
    check_flagging(None, Some(None));
}

negative_control!(
    screenshot_gui_case_flags_the_mock,
    "a case naming no region that leaves the runner's variable inherited must be rejected",
    expected = "the hook's variable",
    check_flagging(None, None)
);

/// A `data` case naming `mock_invalid` is refused: the region belongs to a `gui` case, run on the mock.
fn check_data_case_refuses_a_region(region: Option<&str>) {
    let root = root(&format!("shot_mock_invalid_{}", region.is_some()), |_| true);
    let path = root.join(screenshot::SUITES).join(SUITE).join("cases.json");
    let mut cases: serde_json::Value =
        serde_json::from_str(&fs::read_to_string(&path).expect("cases read"))
            .expect("cases parsed");
    for c in cases["cases"].as_array_mut().expect("cases") {
        if c["name"] == "layout" {
            if let Some(region) = region {
                c["mock_invalid"] = region.into();
            }
        }
    }
    fs::write(&path, cases.to_string()).expect("cases written");
    let result = case(&root, "layout");
    let err = result.result.expect_err("a data case with a region ran");
    assert!(err.contains("`mock_invalid`"), "{err}");
}

#[test]
fn screenshot_data_case_refuses_a_region() {
    check_data_case_refuses_a_region(Some("0,0,1,1"));
}

negative_control!(
    screenshot_data_case_refuses_a_region,
    "a data case naming no region runs, which the refusal check must reject",
    expected = "a data case with a region ran",
    check_data_case_refuses_a_region(None)
);

mod presence {
    //! Tests for the screenshot runner's presence check, written from the requirement, not from the implementation: it
    //! counts a control only if it is in egui's tree and its rect intersects the visible surface; a control clipped out of
    //! the visible surface isn't present. A control laid out below a 120×20 surface fails presence naming it; the same
    //! control inside the surface passes.
    //!
    //! Surfaces are hand-built suites under `CARGO_TARGET_TMPDIR`, run through `screenshot::run_suite` and
    //! `screenshot::run` (the entry `cargo xtask screenshot <suite>` calls). The 120×20 size is the requirement's; the
    //! other sizes only place a control wholly inside, wholly outside, or touching an edge of the surface, on either
    //! axis ("intersects" is a two-axis relation). PIT-3: a clipped control must still be reported (the check can fire),
    //! and a control clipped out of view must not be confused with one missing from the tree.
    //!
    //! Each test's control feeds the same assertion an input differing in the one respect the requirement turns
    //! on (where the control sits relative to the surface), and trips the assertion by its message.
    use std::fs;
    use std::path::Path;

    use serde_json::json;
    use validation::negative_control;
    use xtask::screenshot::{self, Outcome, Which};

    use super::scratch::Scratch;

    const SUITE: &str = "qa40";

    /// A root holding suite `qa40`: one surface of `size` holding the buttons `labels` in order (plus one checkbox
    /// `checkbox`, if given, last), and one presence case `presence` listing `listed`. Deleted when the test passes, kept
    /// with its path printed when it fails.
    fn root(
        name: &str,
        size: [u32; 2],
        labels: &[&str],
        checkbox: Option<&str>,
        listed: &[&str],
    ) -> Scratch {
        // Unique per call: a test and its control run in parallel with the same `name`.
        let root = Scratch::new(&format!("visible_names_{name}"));
        let dir = root.join(screenshot::SUITES).join(SUITE);
        fs::create_dir_all(&dir).expect("suite dir created");
        let mut controls: Vec<_> = labels
            .iter()
            .map(|l| json!({ "kind": "button", "label": l }))
            .collect();
        if let Some(c) = checkbox {
            controls.push(json!({ "kind": "checkbox", "label": c }));
        }
        fs::write(
            dir.join("surface.json"),
            json!({ "size": size, "controls": controls }).to_string(),
        )
        .expect("surface written");
        fs::write(
        dir.join("cases.json"),
        json!({ "cases": [{ "name": "presence", "surface": "surface.json", "controls": listed }] })
            .to_string(),
    )
    .expect("cases written");
        root
    }

    /// The presence case's result under `root`.
    fn presence(root: &Path) -> Result<Outcome, String> {
        let results = screenshot::run_suite(root, SUITE).expect("suite read");
        assert_eq!(results.len(), 1, "one case expected");
        results.into_iter().next().expect("one case").result
    }

    /// Twelve fillers: at any font size egui uses, twelve buttons stacked top-down pass the bottom of a 20-high surface.
    const FILLERS: [&str; 12] = [
        "QA fill 01",
        "QA fill 02",
        "QA fill 03",
        "QA fill 04",
        "QA fill 05",
        "QA fill 06",
        "QA fill 07",
        "QA fill 08",
        "QA fill 09",
        "QA fill 10",
        "QA fill 11",
        "QA fill 12",
    ];

    fn with_target_last(target: &str) -> Vec<&str> {
        let mut v = FILLERS.to_vec();
        v.push(target);
        v
    }

    fn with_target_first(target: &str) -> Vec<&str> {
        let mut v = vec![target];
        v.extend(FILLERS);
        v
    }

    /// The presence case fails, and its message names `control` (in backticks, as the runner names controls).
    fn check_fails_naming(root: &Path, control: &str) -> String {
        let message = match presence(root) {
            Ok(o) => {
                panic!("presence passed though `{control}` lies outside the visible surface: {o:?}")
            }
            Err(m) => m,
        };
        assert!(
            message.contains(&format!("`{control}`")),
            "failure does not name `{control}`: {message}"
        );
        message
    }

    // --- below a 120×20 surface fails naming it; inside passes. ---

    /// A button far below a 120×20 surface fails presence, named, and named as clipped rather than absent: it is in the
    /// tree (the check tells the two apart).
    fn check_below_120x20_fails(labels: &[&str]) {
        let r = root("below_120x20", [120, 20], labels, None, &["QA target"]);
        let message = check_fails_naming(&r, "QA target");
        assert!(
            message.contains("clipped"),
            "failure does not say the control is clipped: {message}"
        );
    }

    #[test]
    fn screenshot_qa_control_below_120x20_surface_fails_named() {
        check_below_120x20_fails(&with_target_last("QA target"));
    }

    negative_control!(
    screenshot_qa_control_below_120x20_surface_fails_named,
    "the same control laid out first, at the top of the surface, is present, so the clipped check must fail",
    expected = "presence passed though",
    check_below_120x20_fails(&with_target_first("QA target"))
);

    /// The same control, laid out first, is inside the 120×20 surface and passes.
    fn check_inside_120x20_passes(labels: &[&str]) {
        let r = root("inside_120x20", [120, 20], labels, None, &["QA target"]);
        assert_eq!(
            presence(&r),
            Ok(Outcome::Present {
                controls: vec!["QA target".into()]
            }),
            "the control inside the surface is not present"
        );
    }

    #[test]
    fn screenshot_qa_control_inside_120x20_surface_passes() {
        check_inside_120x20_passes(&with_target_first("QA target"));
    }

    negative_control!(
    screenshot_qa_control_inside_120x20_surface_passes,
    "the same control laid out last, below the surface, is clipped, so the inside check must fail",
    expected = "the control inside the surface is not present",
    check_inside_120x20_passes(&with_target_last("QA target"))
);

    // --- The same control passes when the surface grows to show it: "visible" follows the surface, not the tree. ---

    /// On a surface of `size`, the last of the fillers-plus-target stack is present.
    fn check_last_present_at(size: [u32; 2]) {
        let r = root(
            "tall",
            size,
            &with_target_last("QA target"),
            None,
            &["QA target"],
        );
        assert!(
            presence(&r).is_ok(),
            "the last control on a {size:?} surface is not present: {:?}",
            presence(&r)
        );
    }

    #[test]
    fn screenshot_qa_same_stack_passes_on_a_tall_surface() {
        // 13 buttons stacked top-down fit inside 120×2000 at any default egui font size.
        check_last_present_at([120, 2000]);
    }

    negative_control!(
    screenshot_qa_same_stack_passes_on_a_tall_surface,
    "the same stack on the 120×20 surface clips its last control, so the tall-surface check must fail",
    expected = "is not present",
    check_last_present_at([120, 20])
);

    // --- Intersection is two-axis: a control right of a narrow surface is clipped too. ---

    /// A 1-point-wide surface shows nothing of a button laid out after the panel's left margin; the button is clipped.
    fn check_right_of_narrow_fails(size: [u32; 2]) {
        let r = root("narrow", size, &["QA target"], None, &["QA target"]);
        let message = check_fails_naming(&r, "QA target");
        assert!(
            message.contains("clipped"),
            "failure does not say the control is clipped: {message}"
        );
    }

    #[test]
    fn screenshot_qa_control_right_of_narrow_surface_fails_named() {
        check_right_of_narrow_fails([1, 200]);
    }

    negative_control!(
        screenshot_qa_control_right_of_narrow_surface_fails_named,
        "the same button on a 120-wide surface is visible, so the narrow check must fail",
        expected = "presence passed though",
        check_right_of_narrow_fails([120, 200])
    );

    // --- A checkbox follows the same rule as a button. ---

    fn check_checkbox_below_fails(labels: &[&str], checkbox: &str) {
        let r = root("checkbox", [120, 20], labels, Some(checkbox), &["QA box"]);
        check_fails_naming(&r, "QA box");
    }

    #[test]
    fn screenshot_qa_checkbox_below_surface_fails_named() {
        check_checkbox_below_fails(&FILLERS, "QA box");
    }

    negative_control!(
        screenshot_qa_checkbox_below_surface_fails_named,
        "the checkbox alone on the surface is visible, so the clipped check must fail",
        expected = "presence passed though",
        check_checkbox_below_fails(&[], "QA box")
    );

    // --- Clipped and absent are reported apart; the visible controls are not named. ---

    /// A case listing a visible control, a clipped one and one not on the surface fails naming the clipped one and the
    /// absent one, each in its own part of the message, and not the visible one.
    fn check_mixed(absent: &str) {
        let r = root(
            "mixed",
            [120, 20],
            &with_target_last("QA target"),
            None,
            &["QA fill 01", "QA target", absent],
        );
        let message = check_fails_naming(&r, "QA target");
        assert!(
            !message.contains("`QA fill 01`"),
            "the visible control is named as failing: {message}"
        );
        let clipped_at = message.find("clipped").expect("a clipped part");
        let absent_at = message
            .find("absent")
            .unwrap_or_else(|| panic!("no absent part: {message}"));
        let target_at = message.find("`QA target`").expect("target named");
        let ghost_at = message
            .find(&format!("`{absent}`"))
            .unwrap_or_else(|| panic!("the control not on the surface is not named: {message}"));
        // Each name sits after its own part's heading and not after the other's, whichever part comes first.
        let in_part = |at: usize, own: usize, other: usize| at > own && (other < own || at < other);
        assert!(
            in_part(target_at, clipped_at, absent_at),
            "`QA target` is not in the clipped part: {message}"
        );
        assert!(
            in_part(ghost_at, absent_at, clipped_at),
            "`{absent}` is not in the absent part: {message}"
        );
    }

    #[test]
    fn screenshot_qa_clipped_and_absent_reported_apart() {
        check_mixed("QA ghost");
    }

    negative_control!(
    screenshot_qa_clipped_and_absent_reported_apart,
    "listing a filler that is on the surface but clipped, as the 'absent' one, puts it in the clipped part",
    expected = "no absent part",
    check_mixed("QA fill 12")
);

    // --- Through `screenshot::run` (the command's entry): a clipped control fails the command. ---

    fn check_run_fails_naming(labels: &[&str]) {
        let r = root("run", [120, 20], labels, None, &["QA target"]);
        let err = match screenshot::run(&r, Which::One(SUITE)) {
            Ok(()) => panic!("screenshot run passed with the control clipped"),
            Err(e) => e,
        };
        assert!(
            err.contains("1 of 1"),
            "run's error does not count the failed case: {err}"
        );
    }

    #[test]
    fn screenshot_qa_run_fails_on_clipped_control() {
        check_run_fails_naming(&with_target_last("QA target"));
    }

    negative_control!(
        screenshot_qa_run_fails_on_clipped_control,
        "with the control visible the run passes, so the run check must fail",
        expected = "screenshot run passed",
        check_run_fails_naming(&with_target_first("QA target"))
    );

    // --- A rect that only touches the surface's edge shows no pixel of it: not present. ---
    //
    // The surface renders at one pixel per point (`screenshot::Surface`), so a control whose rect meets the surface only
    // along an edge puts no pixel on it: it is clipped out of the visible surface. The control's rect is measured
    // by laying the surface out directly in egui, as the surface description defines it (a central panel of the given
    // size holding the controls top-down), not read from the runner.

    /// The rect of `target` in a surface of `size` holding the buttons `labels`.
    fn rect_of(size: [u32; 2], labels: &[&str], target: &str) -> egui::Rect {
        let ctx = egui::Context::default();
        let screen =
            egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(size[0] as f32, size[1] as f32));
        let mut found = None;
        for _ in 0..2 {
            let input = egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            };
            let mut output = ctx.run_ui(input, |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    for label in labels {
                        let response = ui.button(*label);
                        if *label == target {
                            found = Some(response.rect);
                        }
                    }
                });
            });
            // Textures are not drawn here; egui asserts an unapplied delta is cleared, not dropped.
            output.textures_delta.clear();
        }
        found.expect("target laid out")
    }

    /// A whole number of points, as an edge must be to coincide with an integer surface size.
    fn whole(v: f32, what: &str) -> u32 {
        assert!(
        v.fract() == 0.0 && v > 0.0,
        "{what} is {v}, not a whole positive number of points: the touching-edge surface cannot be built"
    );
        v as u32
    }

    /// On a 120-wide surface whose height is `top + extra`, where `top` is the second button's top edge, the second
    /// button is present exactly when `extra` > 0 (at `extra` = 0 it only touches the bottom edge).
    fn check_bottom_edge(extra: u32) {
        let labels = ["QA edge fill", "QA edge target"];
        let top = whole(
            rect_of([120, 400], &labels, "QA edge target").min.y,
            "the target's top",
        );
        let size = [120, top + extra];
        assert_eq!(
            rect_of(size, &labels, "QA edge target").min.y,
            top as f32,
            "the target moved with the surface's height"
        );
        let r = root("bottom_edge", size, &labels, None, &["QA edge target"]);
        let present = presence(&r).is_ok();
        assert_eq!(
            present,
            extra > 0,
            "touching-edge rule broken on {size:?} (target top {top}): present = {present}: {:?}",
            presence(&r)
        );
    }

    #[test]
    fn screenshot_qa_control_touching_bottom_edge_is_clipped() {
        check_bottom_edge(0);
    }

    #[test]
    fn screenshot_qa_control_one_point_over_bottom_edge_is_present() {
        check_bottom_edge(1);
    }

    negative_control!(
        screenshot_qa_control_touching_bottom_edge_is_clipped,
        "asserting the touching control present must fail, as it is clipped",
        expected = "touching control not present",
        {
            let labels = ["QA edge fill", "QA edge target"];
            let top = whole(
                rect_of([120, 400], &labels, "QA edge target").min.y,
                "the target's top",
            );
            let r = root(
                "bottom_edge_inv",
                [120, top],
                &labels,
                None,
                &["QA edge target"],
            );
            assert!(presence(&r).is_ok(), "touching control not present");
        }
    );

    negative_control!(
    screenshot_qa_control_one_point_over_bottom_edge_is_present,
    "a surface one point shorter leaves the target touching the edge, so the present check must fail",
    expected = "touching-edge rule broken",
    {
        let labels = ["QA edge fill", "QA edge target"];
        let top = whole(rect_of([120, 400], &labels, "QA edge target").min.y, "the target's top");
        let r = root("bottom_edge_short", [120, top], &labels, None, &["QA edge target"]);
        let present = presence(&r).is_ok();
        assert!(present, "touching-edge rule broken: a touching control is absent from the present check");
    }
);

    /// On a surface of height 200 whose width is the button's left edge plus `extra`, the button is present exactly when
    /// `extra` > 0 (at 0 it only touches the right edge).
    fn check_right_edge(extra: u32) {
        let labels = ["QA edge target"];
        let left = whole(
            rect_of([400, 200], &labels, "QA edge target").min.x,
            "the target's left",
        );
        let size = [left + extra, 200];
        assert_eq!(
            rect_of(size, &labels, "QA edge target").min.x,
            left as f32,
            "the target moved with the surface's width"
        );
        let r = root("right_edge", size, &labels, None, &["QA edge target"]);
        let present = presence(&r).is_ok();
        assert_eq!(
            present,
            extra > 0,
            "touching-edge rule broken on {size:?} (target left {left}): present = {present}: {:?}",
            presence(&r)
        );
    }

    #[test]
    fn screenshot_qa_control_touching_right_edge_is_clipped() {
        check_right_edge(0);
    }

    #[test]
    fn screenshot_qa_control_one_point_over_right_edge_is_present() {
        check_right_edge(1);
    }

    negative_control!(
        screenshot_qa_control_touching_right_edge_is_clipped,
        "asserting the touching control present must fail, as it is clipped",
        expected = "touching control not present",
        {
            let labels = ["QA edge target"];
            let left = whole(
                rect_of([400, 200], &labels, "QA edge target").min.x,
                "the target's left",
            );
            let r = root(
                "right_edge_inv",
                [left, 200],
                &labels,
                None,
                &["QA edge target"],
            );
            assert!(presence(&r).is_ok(), "touching control not present");
        }
    );

    negative_control!(
    screenshot_qa_control_one_point_over_right_edge_is_present,
    "a surface one point narrower leaves the target touching the edge, so the present check must fail",
    expected = "touching-edge rule broken",
    {
        let labels = ["QA edge target"];
        let left = whole(rect_of([400, 200], &labels, "QA edge target").min.x, "the target's left");
        let r = root("right_edge_short", [left, 200], &labels, None, &["QA edge target"]);
        assert!(
            presence(&r).is_ok(),
            "touching-edge rule broken: a touching control is absent from the present check"
        );
    }
);
}

mod surface_forms {
    //! Tests for the screenshot runner's side of the `gui` surface, written from the requirements, not from the
    //! implementation:
    //!
    //! - `gui` ships a headless capture mode that `cargo xtask screenshot` spawns as a separate process: it renders a
    //!   named window offscreen and writes the PNG and the AccessKit names, with no crate depending on `gui`; a
    //!   screenshot case with surface kind `gui` spawns the capture mode for a named window and gets its PNG and names
    //!   back, and `cargo xtask deps` shows no edge into gui.
    //! - A case's `surface` stays a path for a `data` case, and may instead be an object
    //!   `{ "kind": "gui", "screen": "01_main", "steps": [...] }`, whose steps are a closed list (`f3`, `raise_warning`,
    //!   `raise_error`, `click_footer`); the runner spawns `cargo run --quiet -p gui --features mock -- capture --screen …
    //!   --steps … --out <case dir>`.
    //! - A name counts as present only when its rect intersects the visible surface.
    //! - The task's screenshot cases `01_main/mock_shell`, `mock_f3_off`, `mock_footer`, `mock_warning`, against
    //!   01_main.png: F3 on and off, a raised warning and error, a footer click opening the console.
    //!
    //! The runs that spawn cargo stay the implementer's `screenshot_gui_surface` tests, in the `ci-workspace` profile;
    //! these read the runner's parts without spawning a build. Each test's control feeds the same check an input
    //! differing in the one respect the requirement turns on.
    use std::path::{Path, PathBuf};

    use serde_json::{json, Value};
    use validation::negative_control;
    use xtask::deps::{self, Edge, Metadata};
    use xtask::screenshot::{self, Case, GuiKind, GuiStep, GuiSurface, SurfaceRef};

    fn repo() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
    }

    fn case(surface: Value) -> Result<Case, String> {
        serde_json::from_value(json!({ "name": "c", "surface": surface, "artboard": "a.png" }))
            .map_err(|e| e.to_string())
    }

    // --- the two surface forms ------------------------------------------------------------------------------------------

    /// A path reads as a `data` surface; the object as a `gui` surface with its steps in order; anything outside the
    /// closed forms is refused.
    fn check_forms(accepted_step: &str) {
        let data = case(json!("surface.json")).expect("a path surface");
        assert_eq!(
            data.surface,
            SurfaceRef::Data("surface.json".into()),
            "a path is not a data surface"
        );
        let gui = case(json!({ "kind": "gui", "screen": "01_main", "steps": ["click_footer", "f3", "raise_error", "raise_warning"] }))
        .expect("a gui surface");
        assert_eq!(
            gui.surface,
            SurfaceRef::Gui(GuiSurface {
                kind: GuiKind::Gui,
                screen: "01_main".into(),
                engine: Default::default(),
                quad: None,
                steps: vec![
                    GuiStep::ClickFooter,
                    GuiStep::F3,
                    GuiStep::RaiseError,
                    GuiStep::RaiseWarning
                ],
            }),
            "the gui surface's steps"
        );
        let refused = [
            json!({ "kind": "gui", "screen": "01_main", "steps": [accepted_step] }),
            json!({ "kind": "web", "screen": "01_main", "steps": [] }),
            json!({ "kind": "gui", "steps": [] }),
            json!({ "kind": "gui", "screen": "01_main", "steps": [], "extra": 1 }),
            json!(7),
        ];
        for surface in refused {
            assert!(
                case(surface.clone()).is_err(),
                "the surface {surface} is outside the closed forms but was accepted"
            );
        }
    }

    #[test]
    fn screenshot_surface_forms() {
        check_forms("scroll");
    }

    negative_control!(
        screenshot_surface_forms,
        "a step of the closed list must be accepted, so the check must fail on it",
        expected = "outside the closed forms but was accepted",
        check_forms("f3")
    );

    // --- The task's 01_main cases ----------------------------------------------------------------------------------------

    fn cases_at(path: &Path) -> Vec<Case> {
        let text =
            std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let file: Value = serde_json::from_str(&text).expect("cases.json is JSON");
        file["cases"]
            .as_array()
            .expect("a cases list")
            .iter()
            .map(|c| {
                serde_json::from_value(c.clone())
                    .unwrap_or_else(|e| panic!("a case of {}: {e}", path.display()))
            })
            .collect()
    }

    fn steps(c: &Case) -> Vec<GuiStep> {
        match &c.surface {
            SurfaceRef::Gui(g) => {
                assert_eq!(g.screen, "01_main", "case {} is not on 01_main", c.name);
                g.steps.clone()
            }
            SurfaceRef::Data(p) => panic!("case {} is a data surface {p}, not the dev GUI", c.name),
        }
    }

    /// The suite holds exactly these cases, each a gui surface on 01_main beside 01_main.png: `mock_shell` with no step,
    /// `mock_f3_off` pressing F3, and among them a raised warning and error and a footer click; `mock_manifold_view`,
    /// `mock_compass_slice`, `mock_compass_tilt` and `mock_axis_labels`; `mock_time`, `mock_trajectory_sphere`,
    /// `mock_trajectory_unwrapped`, `mock_overlays_menu`, `mock_quad_lines` and `mock_hover`; `mock_present`; the cube
    /// cases `mock_compass_cube_slice`, `mock_compass_cube_tilt_0`, `mock_compass_cube_tilt_rect` and
    /// `mock_compass_cube_tilt_hex`; `mock_trajectory_views`; `mock_compass_views` and `mock_compass_plucker`;
    /// `mock_debug_view`; `mock_f3_fit`; `mock_compass_jacobi` and `mock_compass_shape`, the compass's physical views;
    /// with the Decoder window, `mock_decoder`; and `no_run_fields`, the page with none of the Run window's fields;
    /// `no_display_bar`, the page with none of the Display window's stages; on the real engine, `real_manifold_view`,
    /// `real_axis_labels`, `real_compass_slice` and `real_compass_tilt`; and the scrub on it, `real_scrub_10`,
    /// `real_scrub_25` and, shot mid-scrub, `real_scrubbing_10`.
    fn check_01_main(cases: &[Case]) {
        let mut names: Vec<&str> = cases.iter().map(|c| c.name.as_str()).collect();
        names.sort_unstable();
        assert_eq!(
            names,
            [
                "mock_axis_labels",
                "mock_compass_cube_slice",
                "mock_compass_cube_tilt_0",
                "mock_compass_cube_tilt_hex",
                "mock_compass_cube_tilt_rect",
                "mock_compass_jacobi",
                "mock_compass_plucker",
                "mock_compass_shape",
                "mock_compass_slice",
                "mock_compass_tilt",
                "mock_compass_views",
                "mock_debug_view",
                "mock_decoder",
                "mock_f3_fit",
                "mock_f3_off",
                "mock_footer",
                "mock_hover",
                "mock_manifold_view",
                "mock_overlays_menu",
                "mock_present",
                "mock_quad_lines",
                "mock_saved_chart",
                "mock_shell",
                "mock_time",
                "mock_trajectory_sphere",
                "mock_trajectory_unwrapped",
                "mock_trajectory_views",
                "mock_warning",
                "no_display_bar",
                "no_run_fields",
                "real_axis_labels",
                "real_compass_slice",
                "real_compass_tilt",
                "real_manifold_view",
                "real_scrub_10",
                "real_scrub_25",
                "real_scrubbing_10"
            ],
            "the 01_main cases"
        );
        for c in cases {
            let art = c
                .artboard
                .as_deref()
                .unwrap_or_else(|| panic!("case {} has no artboard", c.name));
            assert_eq!(
                art, "docs/gui/design/01_main.png",
                "case {}'s artboard",
                c.name
            );
            assert!(
                repo().join(art).is_file(),
                "the artboard {art} is not checked in"
            );
        }
        let by = |n: &str| steps(cases.iter().find(|c| c.name == n).expect("named above"));
        assert_eq!(by("mock_shell"), [], "mock_shell plays a step");
        assert!(
            by("mock_f3_off").contains(&GuiStep::F3),
            "mock_f3_off does not press F3"
        );
        let all: Vec<GuiStep> = cases.iter().flat_map(steps).collect();
        for want in [
            GuiStep::RaiseWarning,
            GuiStep::RaiseError,
            GuiStep::ClickFooter,
        ] {
            assert!(all.contains(&want), "no 01_main case plays {want:?}");
        }
        let warned = by("mock_warning");
        assert!(
            warned.contains(&GuiStep::RaiseWarning) && warned.contains(&GuiStep::RaiseError),
            "mock_warning does not raise a warning and an error: {warned:?}"
        );
    }

    #[test]
    fn screenshot_01_main_cases() {
        check_01_main(&cases_at(
            &repo().join("fixtures/screenshot/01_main/cases.json"),
        ));
        // A data case is unchanged: the selftest suite still reads, its surfaces paths.
        for c in cases_at(&repo().join("fixtures/screenshot/selftest/cases.json")) {
            assert!(
                matches!(c.surface, SurfaceRef::Data(_)),
                "selftest's case {} is no longer a data case",
                c.name
            );
        }
    }

    negative_control!(
        screenshot_01_main_cases,
        "the suite with mock_f3_off's F3 removed must fail",
        expected = "mock_f3_off does not press F3",
        {
            let mut cases = cases_at(&repo().join("fixtures/screenshot/01_main/cases.json"));
            for c in &mut cases {
                if let SurfaceRef::Gui(g) = &mut c.surface {
                    if c.name == "mock_f3_off" {
                        g.steps.retain(|s| *s != GuiStep::F3);
                    }
                }
            }
            check_01_main(&cases)
        }
    );

    // --- the spawned command --------------------------------------------------------------------------------------------

    /// The runner spawns cargo running gui's capture mode on the mock: `run --quiet -p gui --features mock -- capture
    /// --screen <screen> --steps <comma-separated> --out <dir>`.
    fn check_command(steps: Vec<GuiStep>, want_steps: &str) {
        let out = Path::new("/tmp/qa-case-dir");
        let gui = GuiSurface {
            kind: GuiKind::Gui,
            screen: "01_main".into(),
            engine: Default::default(),
            quad: None,
            steps,
        };
        let command = screenshot::capture_command(&gui, out);
        let program = PathBuf::from(command.get_program());
        assert!(
            program.file_stem().is_some_and(|s| s == "cargo"),
            "the runner does not spawn cargo: {}",
            program.display()
        );
        let args: Vec<String> = command
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            args.first().map(String::as_str),
            Some("run"),
            "not `cargo run`: {args:?}"
        );
        assert!(args.iter().any(|a| a == "--quiet"), "not quiet: {args:?}");
        let tail = [
            "-p",
            "gui",
            "--features",
            "mock",
            "--",
            "capture",
            "--screen",
            "01_main",
            "--steps",
            want_steps,
            "--out",
            "/tmp/qa-case-dir",
        ];
        assert!(
            args.windows(tail.len()).any(|w| w == tail),
            "the command's arguments {args:?} lack `{}`",
            tail.join(" ")
        );
    }

    #[test]
    fn screenshot_capture_command() {
        check_command(
            vec![
                GuiStep::RaiseWarning,
                GuiStep::RaiseError,
                GuiStep::ClickFooter,
            ],
            "raise_warning,raise_error,click_footer",
        );
        check_command(vec![], "");
    }

    #[test]
    fn screenshot_capture_command_real() {
        check_real_command(
            Some(16),
            &["--screen", "01_main", "--quad", "16", "--steps", "tab"],
        );
        check_real_command(None, &["--screen", "01_main", "--steps", "tab"]);
    }

    /// A real case runs the app as it starts, with no `mock` feature, and hands the capture its quad resolution.
    fn check_real_command(quad: Option<u32>, tail: &[&str]) {
        let gui = GuiSurface {
            kind: GuiKind::Gui,
            screen: "01_main".into(),
            steps: vec![GuiStep::Tab],
            engine: screenshot::GuiEngine::Real,
            quad,
        };
        let command = screenshot::capture_command(&gui, Path::new("/out"));
        let args: Vec<String> = command
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert!(!args.iter().any(|a| a == "mock"), "the mock in {args:?}");
        assert!(
            args.windows(tail.len()).any(|w| w == tail),
            "the command's arguments {args:?} lack `{}`",
            tail.join(" ")
        );
    }

    negative_control!(
        screenshot_capture_command_real,
        "a real case's quad left off the command must not match",
        expected = "the command's arguments",
        check_real_command(None, &["--quad", "16"])
    );

    negative_control!(
        screenshot_capture_command,
        "the steps in another order must not match",
        expected = "the command's arguments",
        check_command(
            vec![GuiStep::RaiseError, GuiStep::RaiseWarning],
            "raise_warning,raise_error"
        )
    );

    // --- the names file's rects -----------------------------------------------------------------------------------------

    /// A name whose rect meets the capture, even in part, counts; one wholly outside, or with no rect, is clipped.
    fn check_names(size: [u32; 2]) {
        let text = r#"{"size":[200,100],"names":[
        {"name":"whole","rect":[10,10,50,30]},
        {"name":"straddles","rect":[190,90,230,130]},
        {"name":"beyond","rect":[201,0,260,20]},
        {"name":"below","rect":[0,101,10,120]},
        {"name":"unplaced","rect":null}
    ]}"#;
        let got = screenshot::read_names(text, size)
            .unwrap_or_else(|e| panic!("the names file was refused: {e}"));
        assert_eq!(got.names, ["whole", "straddles"], "the visible names");
        assert_eq!(
            got.clipped,
            ["beyond", "below", "unplaced"],
            "the clipped names"
        );
    }

    #[test]
    fn screenshot_names_by_visibility() {
        check_names([200, 100]);
    }

    negative_control!(
        screenshot_names_by_visibility,
        "names written for another capture size must be refused",
        expected = "the names file was refused",
        check_names([2160, 1350])
    );

    // --- no crate depends on gui ----------------------------------------------------------------------------------------

    fn check_no_edge_into_gui(edges: &[Edge]) {
        let into: Vec<&Edge> = edges.iter().filter(|e| e.to == "gui").collect();
        assert!(into.is_empty(), "edges into gui: {into:?}");
        assert!(
            deps::check(edges).is_empty(),
            "the workspace's edges break the crate map: {:?}",
            deps::check(edges)
        );
    }

    #[test]
    fn no_crate_depends_on_gui() {
        let edges = Metadata::from_cargo()
            .expect("cargo metadata")
            .edges()
            .expect("the edges");
        assert!(
            edges.iter().any(|e| e.from == "gui" && e.to == "engine"),
            "gui does not depend on engine: {edges:?}"
        );
        check_no_edge_into_gui(&edges);
    }

    negative_control!(
        no_crate_depends_on_gui,
        "xtask depending on gui, as a runner linking the app would, must fail",
        expected = "edges into gui",
        check_no_edge_into_gui(&[Edge {
            from: "xtask".into(),
            to: "gui".into(),
            kind: xtask::deps::DepKind::Normal
        }])
    );
}
