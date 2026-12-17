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

/// The capture's `--quad` takes one of the resolutions the Quad control offers, and the real engine's quad is what
/// the flag names. Pass criteria, written before the run: `--quad 32` parses to 32, `--quad 128` to 128; a resolution
/// the control does not offer (48) and a word are refused. Control: 48 parsed in the offered ones' place.
#[test]
fn cli_capture_quad_is_one_of_the_offered_resolutions() {
    use crate::capture::Args;
    let parse = |n: &str| {
        Args::parse(&["--screen", "01_main", "--out", "x", "--quad", n].map(str::to_owned))
            .map(|a| a.quad)
    };
    assert_eq!(parse("32"), Ok(Some(32)));
    assert_eq!(parse("128"), Ok(Some(128)));
    assert!(parse("48").is_err(), "48 is not an offered resolution");
    assert!(parse("wide").is_err(), "a word is not a resolution");
    rejects("48 taken as offered", || {
        assert_eq!(parse("48"), Ok(Some(48)))
    });
}

/// The capture's `--plane` names a chart preset and `--masses` three positive whole numbers. Pass criteria, written
/// before the run: `config_stability` parses to its preset and `3:4:5` to `[3, 4, 5]`; an unknown preset, a zero mass,
/// two masses and a stray word among four parts are refused. Control: `3:x:4:5` read as `3:4:5`.
#[test]
fn cli_capture_plane_and_masses_parse() {
    use crate::capture::Args;
    use engine::chart_presets::ChartPreset;
    let parse = |flag: &str, value: &str| {
        Args::parse(&["--screen", "01_main", "--out", "x", flag, value].map(str::to_owned))
    };
    assert_eq!(
        parse("--plane", "config_stability").map(|a| a.plane),
        Ok(Some(ChartPreset::ConfigStability))
    );
    assert!(parse("--plane", "sea").is_err(), "no preset is called sea");
    let masses = |m: &str| parse("--masses", m).map(|a| a.masses);
    assert_eq!(masses("3:4:5"), Ok(Some([3, 4, 5])));
    for bad in ["0:4:5", "3:4", "3:x:4:5"] {
        assert!(masses(bad).is_err(), "`{bad}` is not three masses");
    }
    rejects("3:x:4:5 read as 3:4:5", || {
        assert_eq!(masses("3:x:4:5"), Ok(Some([3, 4, 5])))
    });
}

/// The tier steps are on the capture's closed list. Pass criteria, written before the run: `tier_low` and `tier_high`
/// parse to their tiers. Control: `tier_low` read as High.
#[test]
fn cli_capture_tier_steps_parse() {
    use crate::capture::Step;
    use engine::field::ensemble::Tier;
    assert_eq!(
        Step::parse_list("tier_low,tier_high"),
        Ok(vec![Step::Tier(Tier::Low), Step::Tier(Tier::High)])
    );
    rejects("tier_low read as High", || {
        assert_eq!(Step::parse("tier_low"), Ok(Step::Tier(Tier::High)))
    });
}

/// The capture's `--chart` and `--links` become the key's edits, in order. Pass criteria, written before the run: a
/// chart with a tilt and stick-breaking links parse to `SimField::Chart` then `SimField::Links` carrying them; text that
/// is not a chart is refused. Control: the links' block read as the default's.
#[test]
fn cli_capture_chart_and_links_are_key_edits() {
    use crate::capture::Args;
    use engine::contract::set_field::SimField;
    let chart = r#"{"id":{"shape_sphere":{"z_mass":[0.0,0.0],"z_mom":[0.0,0.0,0.0,0.0],"tilt":{"tau1":20.0,"tau2":0.0,"map":"sheet","x":6,"y":7,"pivot":[0.5,0.5]}}},"window":{"centre":[0.5,0.5],"half":[0.5,0.5]},"mapping":["warped","warped"],"lz_star":null}"#;
    let links = r#"{"mass":{"id":"stick_breaking","params":{}},"alpha":{"id":"sigmoid_alpha","params":{}},"beta":{"id":"periodic_beta","params":{}},"momenta":{"id":"sigmoid_q","params":{"q_max":2.0}}}"#;
    let parse = |chart: &str, links: &str| {
        Args::parse(
            &[
                "--screen", "01_main", "--out", "x", "--chart", chart, "--links", links,
            ]
            .map(str::to_owned),
        )
        .map(|a| a.edits)
    };
    let edits = parse(chart, links).expect("both parse");
    let [SimField::Chart(c), SimField::Links(l)] = edits.as_slice() else {
        panic!("not a chart then links: {edits:?}")
    };
    assert_eq!(c.id.tilt().map(|t| (t.tau1, t.x, t.y)), Some((20.0, 6, 7)));
    assert_eq!(l.mass.id, "stick_breaking");
    assert!(
        parse("{}", links).is_err(),
        "an empty object is not a chart"
    );
    rejects("the links read as the default's", || {
        assert_eq!(
            l.mass.id,
            engine::contract::sim_config::Links::defaults().mass.id
        )
    });
}
