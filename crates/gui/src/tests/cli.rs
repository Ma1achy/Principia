//! The binary's commands on the mock (REQ-GUI-165; R-274): with no argument the window opens through eframe, titled
//! for the mock, egui-wgpu built from the mock's device and queue (RQ-247, RQ-248); `capture` writes the capture and
//! its names; anything else is refused, named. The window itself is opened by a test runner in place of eframe's.

use std::cell::RefCell;

use eframe::egui_wgpu::WgpuSetup;

use super::support::rejects;
use crate::cli::mock::{dispatch, WINDOW_SIZE};
use crate::cli::run;

/// What a runner was given: the app name, the window's title and size, and whether its wgpu setup is the engine
/// side's existing device.
type Seen = (String, Option<String>, Option<eframe::egui::Vec2>, bool);

/// Dispatches `args`, recording what the window's runner is given; the runner returns `result`.
fn dispatch_seen(args: &[&str], result: eframe::Result) -> (Result<(), String>, Option<Seen>) {
    let seen = RefCell::new(None);
    let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
    let outcome = dispatch(&args, |name, options, _creator| {
        let existing = matches!(options.wgpu_options.wgpu_setup, WgpuSetup::Existing(_));
        assert_eq!(options.renderer, eframe::Renderer::Wgpu);
        *seen.borrow_mut() = Some((
            name.to_owned(),
            options.viewport.title.clone(),
            options.viewport.inner_size,
            existing,
        ));
        result
    });
    (outcome, seen.into_inner())
}

/// No argument opens the window, titled for the mock, at its size, on the mock's device.
fn check_window(args: &[&str]) {
    let (outcome, seen) = dispatch_seen(args, Ok(()));
    assert_eq!(outcome, Ok(()));
    let title = "Principia — mock engine";
    assert_eq!(
        seen,
        Some((
            title.to_owned(),
            Some(title.to_owned()),
            Some(WINDOW_SIZE.into()),
            true
        )),
        "the window was not opened as the mock's"
    );
}

#[test]
fn cli_opens_the_window_on_the_mock() {
    check_window(&[]);
    rejects("a command that opens no window", || {
        check_window(&["bogus"])
    });
    let (outcome, _) = dispatch_seen(&[], Err(eframe::Error::AppCreation("no display".into())));
    let err = outcome.expect_err("the runner's error was lost");
    assert!(
        err.starts_with("gui: ") && err.contains("no display"),
        "{err}"
    );
}

#[test]
fn cli_refuses_an_unknown_command() {
    let (outcome, seen) = dispatch_seen(&["bogus"], Ok(()));
    let err = outcome.expect_err("an unknown command ran");
    assert!(err.contains("unknown command `bogus`"), "{err}");
    assert!(seen.is_none(), "an unknown command opened the window");
    let (outcome, _) = dispatch_seen(&["capture", "--screen", "09_nope", "--out", "x"], Ok(()));
    assert!(outcome
        .expect_err("an unknown screen")
        .contains("no screen `09_nope`"));
}

#[test]
fn cli_capture_writes_the_capture_and_names() {
    let out =
        crate::tests::scratch_path::kept(None, format!("gui-cli-capture-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&out);
    let out_arg = out.to_string_lossy().into_owned();
    let (outcome, seen) = dispatch_seen(
        &[
            "capture",
            "--screen",
            "01_main",
            "--steps",
            "raise_warning",
            "--out",
            &out_arg,
        ],
        Ok(()),
    );
    assert_eq!(outcome, Ok(()));
    assert!(seen.is_none(), "capture opened a window");
    let names = std::fs::read_to_string(out.join("names.json")).expect("names written");
    assert!(
        names.contains("⚠ 1 · × 0 · console ▴"),
        "the step was not played: {names}"
    );
    assert!(out.join("capture.png").is_file());
    let compass: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(out.join("compass.json")).expect("the compass written"),
    )
    .expect("the compass's record");
    assert_eq!(
        compass["square"],
        serde_json::json!([172.0, 172.0]),
        "{compass}"
    );
    std::fs::remove_dir_all(&out).expect("scratch removed");
    // The Stain page has no compass: no record.
    let (outcome, _) = dispatch_seen(
        &["capture", "--screen", "02_stain", "--out", &out_arg],
        Ok(()),
    );
    assert_eq!(outcome, Ok(()));
    assert!(out.join("capture.png").is_file());
    assert!(
        !out.join("compass.json").exists(),
        "a compass record on 02_stain"
    );
    std::fs::remove_dir_all(&out).expect("scratch removed");
}

/// `run` dispatches on the mock with the `mock` feature and on the real engine without it, each refusing a command it
/// does not run, the real engine before computing any field.
#[test]
fn cli_run_refuses_an_unknown_command() {
    let outcome = run(&["bogus".to_owned()]);
    if cfg!(feature = "mock") {
        assert!(outcome.expect_err("bogus ran").contains("unknown command"));
    } else {
        assert_eq!(outcome, Err(crate::cli::real::unknown("bogus")));
    }
}

/// One pass of `ctx` running `pass`: the number of shapes it painted.
fn shapes_painted(pass: impl FnMut(&mut eframe::egui::Ui)) -> usize {
    let ctx = eframe::egui::Context::default();
    let mut output = ctx.run_ui(Default::default(), pass);
    output.textures_delta.clear();
    output.shapes.len()
}

#[test]
fn cli_eframe_draws_the_app_through_its_ui() {
    let mut app = super::support::mock_app();
    let mut frame = eframe::Frame::_new_kittest();
    let painted = shapes_painted(|ui| eframe::App::ui(&mut app, ui, &mut frame));
    assert!(painted > 0, "eframe's call drew nothing");
    rejects("a pass that draws nothing", || {
        assert!(shapes_painted(|_| {}) > 0, "drew nothing")
    });
}

/// The capture's `--tile` takes one of the resolutions the Tile control offers, and the real engine's tile is what
/// the flag names. Pass criteria, written before the run: `--tile 32` parses to 32, `--tile 128` to 128; a resolution
/// the control does not offer (48) and a word are refused. Control: 48 parsed in the offered ones' place.
#[test]
fn cli_capture_tile_is_one_of_the_offered_resolutions() {
    use crate::capture::Args;
    let parse = |n: &str| {
        Args::parse(&["--screen", "01_main", "--out", "x", "--tile", n].map(str::to_owned))
            .map(|a| a.tile)
    };
    assert_eq!(parse("32"), Ok(Some(32)));
    assert_eq!(parse("128"), Ok(Some(128)));
    assert!(parse("48").is_err(), "48 is not an offered resolution");
    assert!(parse("wide").is_err(), "a word is not a resolution");
    rejects("48 taken as offered", || {
        assert_eq!(parse("48"), Ok(Some(48)))
    });
}

/// A real capture follows the sim key only when a step can edit it: the hover and Listen leave the field it was opened
/// on, every other step may ask for another.
#[test]
fn cli_real_capture_follows_the_key_for_a_step_that_edits() {
    use crate::capture::Step;
    for name in ["hover", "listen", "listen_controls"] {
        assert!(!Step::parse(name).expect("a step").edits(), "{name}");
    }
    for name in ["tab", "enter", "shift_arrow_right", "lock", "space"] {
        assert!(Step::parse(name).expect("a step").edits(), "{name}");
    }
    let steps = |names: &[&str]| -> Vec<Step> {
        names
            .iter()
            .map(|n| Step::parse(n).expect("a step"))
            .collect()
    };
    assert!(crate::cli::real::follows(&steps(&[
        "hover",
        "shift_arrow_right"
    ])));
    assert!(!crate::cli::real::follows(&steps(&["hover", "listen"])));
    assert!(!crate::cli::real::follows(&[]));
    rejects("a capture of a pan that does not follow the key", || {
        assert!(!crate::cli::real::follows(&steps(&["shift_arrow_right"])));
    });
    rejects("a capture of a hover that follows the key", || {
        assert!(crate::cli::real::follows(&steps(&["hover"])));
    });
}
