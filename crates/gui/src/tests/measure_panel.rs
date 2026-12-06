//! The measurement panel (TASK-M8-86; R-627, render_gui_spec G1): beside the figure, never over it; opening it sends no
//! `SetField` and adds no undo entry; a run's script; the flags; and the report's fields, each in both builds' one
//! implementation.

use std::sync::Arc;
use std::time::Duration;

use eframe::egui::{self, pos2, Key, Modifiers, Rect, ViewportId};
use eframe::egui_wgpu;
use engine::contract::interface::EngineInterface;

use super::support::{mock_app, rejects};
use crate::app::App;
use crate::cli::mock::{MEASURED_WINDOW_SIZE, WINDOW_SIZE};
use crate::explore::breadcrumb::{self, RING_WIDTH};
use crate::explore::footer::FOOTER;
use crate::explore::top_bar::TOP_BAR;
use crate::headless::Headless;
use crate::measure::stats::{Frame, WARM_UP_MS, WINDOW_MS};
use crate::measure::{
    build_name, frame_delay, pan_edit, pan_offset, split, Environment, Measured, Phase, Run,
    Session, PANEL_SCOPE, PANEL_WIDTH, RUN_IDLE, RUN_PAN,
};
use crate::mock::canvas::MockCanvas;
use crate::mock::MockEngine;
use crate::side::{EngineSide, MockSide};
use engine::contract::view_ui::{KeyMode, Mode};

fn session(run: Option<Run>) -> Session {
    Session::new(Environment {
        layout: "native".to_owned(),
        refresh_hz: Some(60.0),
        run,
        ..Environment::default()
    })
}

/// Runs a frame of `measured` at the window `window`.
fn frame(ctx: &egui::Context, measured: &mut Measured<MockSide>, window: Rect, time: f64) {
    let mut raw = egui::RawInput {
        screen_rect: Some(window),
        time: Some(time),
        ..Default::default()
    };
    raw.viewports
        .entry(ViewportId::ROOT)
        .or_default()
        .native_pixels_per_point = Some(1.0);
    measured.raw_input_hook(ctx, &mut raw);
    ctx.run_ui(raw, |ui| measured.ui(ui)).textures_delta.clear();
}

/// The panel's strip touches the app's part and lies inside the window, and never overlaps it.
fn check_split(split: impl Fn(Rect) -> (Rect, Rect)) {
    let window = Rect::from_min_max(pos2(0.0, 0.0), pos2(1000.0, 500.0));
    let (app, panel) = split(window);
    assert_eq!(panel.width(), PANEL_WIDTH, "the panel's width");
    assert_eq!(app.max.x, panel.min.x, "side by side");
    assert_eq!(app.min, window.min, "the app keeps the window's corner");
    assert_eq!(
        panel.max, window.max,
        "the panel ends at the window's corner"
    );
    assert_eq!(app.height(), window.height(), "the app's full height");
    // A window narrower than the panel leaves the app nothing, and the panel the window.
    let narrow = Rect::from_min_max(pos2(0.0, 0.0), pos2(100.0, 500.0));
    let (app, panel) = split(narrow);
    assert_eq!(app.width(), 0.0, "no room for the app");
    assert_eq!(panel, narrow, "the panel takes the window");
    // A window exactly the panel's width.
    let exact = Rect::from_min_max(pos2(0.0, 0.0), pos2(PANEL_WIDTH, 500.0));
    assert_eq!(split(exact).0.width(), 0.0, "exactly the panel's width");
}

#[test]
fn measure_panel_is_beside_the_figure() {
    check_split(split);
    rejects("a panel over the app's right edge", || {
        check_split(|w| {
            let (_, panel) = split(w);
            (w, panel)
        })
    });
}

/// The figure's rect the app draws lies in the app's part: laid out on a child, the layout reads its rect.
#[test]
fn measure_panel_opens_with_no_edit_and_no_undo_entry() {
    let ctx = egui::Context::default();
    let window = Rect::from_min_max(pos2(0.0, 0.0), pos2(1440.0, 900.0));
    let mut measured = Measured::new(mock_app(), Some(session(None)), Box::new(|_| {}));
    let before = measured.app.side().engine().snapshot();
    for i in 0..3 {
        frame(&ctx, &mut measured, window, f64::from(i));
    }
    let after = measured.app.side().engine().snapshot();
    assert_eq!(
        after.history.undo_depth, before.history.undo_depth,
        "no undo entry"
    );
    assert_eq!(
        after.sim.plane.z0, before.sim.plane.z0,
        "no edit of the view"
    );
    assert!(!after.render.debug_view, "it is not View › Debug view");
}

#[test]
fn measure_session_none_is_the_app_as_it_is() {
    let ctx = egui::Context::default();
    let window = Rect::from_min_max(pos2(0.0, 0.0), pos2(1440.0, 900.0));
    let reports = std::rc::Rc::new(std::cell::Cell::new(0));
    let count = reports.clone();
    let mut measured = Measured::new(
        mock_app(),
        None,
        Box::new(move |_| count.set(count.get() + 1)),
    );
    frame(&ctx, &mut measured, window, 0.0);
    assert_eq!(reports.get(), 0, "no session, no report");
}

#[test]
fn measure_reports_as_it_opens() {
    let ctx = egui::Context::default();
    let window = Rect::from_min_max(pos2(0.0, 0.0), pos2(1440.0, 900.0));
    let reports = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let sink = reports.clone();
    let mut measured = Measured::new(
        mock_app(),
        Some(session(None)),
        Box::new(move |json| sink.borrow_mut().push(json)),
    );
    frame(&ctx, &mut measured, window, 0.0);
    frame(&ctx, &mut measured, window, 0.1);
    assert_eq!(reports.borrow().len(), 1, "once, as the panel opens");
    assert!(reports.borrow()[0].contains("\"status\":\"ready\""));
}

#[test]
fn measure_pan_moves_the_view_with_no_undo_entry() {
    let ctx = egui::Context::default();
    let window = Rect::from_min_max(pos2(0.0, 0.0), pos2(1440.0, 900.0));
    let mut measured = Measured::new(mock_app(), Some(session(Some(Run::Pan))), Box::new(|_| {}));
    let before = measured.app.side().engine().snapshot();
    frame(&ctx, &mut measured, window, 0.0);
    std::thread::sleep(std::time::Duration::from_millis(50));
    frame(&ctx, &mut measured, window, 0.1);
    let after = measured.app.side().engine().snapshot();
    assert_ne!(
        after.sim.plane.z0, before.sim.plane.z0,
        "the pan moved the view"
    );
    assert_eq!(
        after.history.undo_depth, before.history.undo_depth,
        "no undo entry"
    );
    assert!(measured.session.as_ref().unwrap().running());
}

#[test]
fn measure_pan_edit_goes_one_figure_width() {
    let app: App<MockSide> = mock_app();
    let plane = app.snapshot().sim.plane.clone();
    let edit = pan_edit(&plane, 1.0);
    assert!(edit.no_history, "a scripted pan leaves no undo entries");
    let dragged = crate::explore::manifold_view::navigate::pan(
        &plane,
        eframe::egui::vec2(100.0, 0.0),
        eframe::egui::vec2(100.0, 50.0),
    );
    assert_eq!(edit.edit, dragged.edit, "a drag of one figure width");
}

/// The pan's offset: from 0 to 1 in 5 s, back to 0 in 5 s, at a constant rate.
fn check_offset(offset: impl Fn(f64) -> f64) {
    let near = |at: f64, want: f64| {
        assert!(
            (offset(at) - want).abs() < 1e-9,
            "at {at} ms: {}",
            offset(at)
        );
    };
    near(0.0, 0.0);
    near(2_500.0, 0.5);
    near(5_000.0, 1.0);
    near(7_500.0, 0.5);
    near(10_000.0, 0.0);
    near(12_500.0, 0.5);
    near(35_000.0, 1.0);
}

#[test]
fn measure_pan_offset_is_a_constant_rate_back_and_forth() {
    check_offset(pan_offset);
    rejects("a pan one way only", || {
        check_offset(|ms| (ms / 5_000.0).fract())
    });
    rejects("a pan at twice the rate", || {
        check_offset(|ms| pan_offset(ms * 2.0))
    });
}

#[test]
fn measure_run_steps_through_warm_up_and_window() {
    let mut s = session(None);
    assert_eq!(s.step(1.0), Default::default(), "no run asked for");
    s.request(Run::Idle);
    let first = s.step(100.0);
    assert!(first.started && !first.finished && first.pan.is_none());
    assert!(s.running());
    // Asked during a run, nothing changes.
    s.request(Run::Pan);
    let during = s.step(101.0);
    assert!(!during.started, "a run under way is not restarted");
    assert!(s.step(100.0 + WARM_UP_MS + WINDOW_MS - 1.0) == Default::default());
    let end = s.step(100.0 + WARM_UP_MS + WINDOW_MS);
    assert!(end.finished, "at the window's end");
    assert_eq!(
        s.phase,
        Phase::Done {
            run: Run::Idle,
            stats: None
        }
    );
    s.request(Run::Pan);
    let again = s.step(50_000.0);
    assert!(again.started, "another run after the first");
    assert_eq!(again.pan, Some(0.0), "a pan steps its offset");
    assert_eq!(s.step(52_500.0).pan, Some(0.5));
}

#[test]
fn measure_flag_starts_its_run() {
    let mut s = session(Some(Run::Pan));
    assert!(
        s.step(0.0).started,
        "the flag's run starts at the first step"
    );
    assert!(!s.step(1.0).started, "once");
}

/// `begin_frame` on a thread of its own: its delay spins on the session's clock, so a clock that does not reach the
/// delay fails this, in [`SPIN_LIMIT`], and never hangs the test.
fn begin_frame_bounded(session: Session, limit: Duration) -> Session {
    let (done, finished) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut session = session;
        session.begin_frame();
        let _ = done.send(session);
    });
    finished
        .recv_timeout(limit)
        .expect("the frame's delay did not end in time")
}

/// Far past any delay these tests ask for, and three tries of it inside the per-mutant timeout.
const SPIN_LIMIT: Duration = Duration::from_secs(10);

#[test]
fn measure_begin_frame_spends_the_delay() {
    let mut s = Session::new(Environment {
        frame_delay_ms: 20.0,
        ..Environment::default()
    });
    let start = s.now_ms();
    s = begin_frame_bounded(s, SPIN_LIMIT);
    assert!(s.now_ms() - start >= 20.0, "the delay is spent");
    rejects("a delay past the limit, which fails, not hangs", || {
        let slow = Session::new(Environment {
            frame_delay_ms: 2_000.0,
            ..Environment::default()
        });
        begin_frame_bounded(slow, Duration::from_millis(10));
    });
    let mut s = session(None);
    let start = s.now_ms();
    s.begin_frame();
    assert!(s.now_ms() - start < 20.0, "no delay unasked");
}

/// The fields every report and the panel carry, in every phase.
const REPORT_KEYS: [&str; 23] = [
    "status",
    "run",
    "build",
    "cross_origin_isolated",
    "shared_array_buffer",
    "wasm_threads",
    "layout",
    "fallback_reason",
    "refresh_hz",
    "display_changed",
    "not_a_measurement",
    "frame_delay_ms",
    "app_width",
    "app_height",
    "frames",
    "mean_fps",
    "mean_fps_capped",
    "p5_fps",
    "p5_fps_capped",
    "work_mean_ms",
    "work_p95_ms",
    "acquire_mean_ms",
    "work_less_wait_p95_ms",
];
const ROW_LABELS: [&str; 19] = [
    "status",
    "build",
    "crossOriginIsolated",
    "SharedArrayBuffer",
    "wasm threads",
    "layout",
    "fallback reason",
    "refresh rate",
    "display changed",
    "not a measurement",
    "frame delay",
    "app size",
    "frames",
    "mean fps",
    "5th-percentile fps",
    "work mean",
    "work p95",
    "surface wait mean",
    "work less wait p95",
];

fn check_fields(report: &serde_json::Value, rows: &[(&str, String)]) {
    let object = report.as_object().expect("an object");
    for key in REPORT_KEYS {
        assert!(object.contains_key(key), "the report lacks {key}");
    }
    assert_eq!(object.len(), REPORT_KEYS.len(), "the report's fields");
    let labels: Vec<&str> = rows.iter().map(|r| r.0).collect();
    assert_eq!(labels, ROW_LABELS, "the panel's rows");
}

#[test]
fn measure_report_carries_every_field() {
    let mut s = session(None);
    check_fields(&s.report(), &s.rows());
    s.request(Run::Idle);
    s.step(0.0);
    check_fields(&s.report(), &s.rows());
    assert_eq!(s.report()["status"], "running");
    s.step(WARM_UP_MS + WINDOW_MS);
    check_fields(&s.report(), &s.rows());
    assert_eq!(s.report()["status"], "done");
    assert_eq!(s.report()["run"], "idle");
    rejects("a report lacking a field", || {
        let mut report = s.report();
        report.as_object_mut().unwrap().remove("p5_fps_capped");
        check_fields(&report, &s.rows());
    });
}

/// A browser session from the loader's JSON, `run` its `?run=`.
fn browser(run: Option<&str>) -> Session {
    let run = run.map_or(String::new(), |run| format!(r#","run":"{run}""#));
    let text = format!(r#"{{"layout":"worker","idleLoopMs":[0,16,32,48]{run}}}"#);
    Session::new(Environment::browser(&text).expect("the loader's JSON"))
}

/// `s`'s reports and its "not a measurement" row through a run: before it, as it starts, mid-run (the panel's button
/// pressed again, which a run under way ignores) and at its end. The button starts the run when `button`, else the
/// flag did; `rate` reads the monitor as the native frame does ([`Session::watch_display`]), and `None` is the browser,
/// which reads none.
fn mark_through_run(
    mut s: Session,
    button: bool,
    rate: Option<f64>,
) -> Vec<(serde_json::Value, String)> {
    let mut seen = Vec::new();
    let mut look = |s: &Session| {
        let row = s.rows().into_iter().find(|r| r.0 == "not a measurement");
        let row = row.expect("the row").1;
        seen.push((s.report()["not_a_measurement"].clone(), row));
    };
    look(&s);
    if button {
        s.request(Run::Idle);
    }
    for (now, press) in [
        (0.0, false),
        (WARM_UP_MS, true),
        (WARM_UP_MS + WINDOW_MS, false),
    ] {
        if press {
            s.request(Run::Pan);
        }
        let step = s.step(now);
        if let Some(hz) = rate {
            s.watch_display(step, None, &|| Some(hz));
        }
        look(&s);
    }
    assert_eq!(s.report()["status"], "done", "the run ran to its end");
    assert_eq!(s.report()["run"], "idle", "the run asked for first");
    assert!(
        !s.step(WARM_UP_MS + WINDOW_MS + 1.0).started,
        "the press mid-run was ignored"
    );
    seen
}

/// No mark before a run; after, `marked` in the report and the row, as the run starts, during it and at its end.
fn check_mark(seen: &[(serde_json::Value, String)], marked: bool) {
    assert_eq!(seen[0].0, serde_json::Value::Null, "no run yet, no mark");
    assert_eq!(seen[0].1, "n/a", "no run yet, no mark in the row");
    for (report, row) in &seen[1..] {
        assert_eq!(
            *report,
            serde_json::Value::Bool(marked),
            "the report's mark"
        );
        assert_eq!(row, if marked { "yes" } else { "no" }, "the row's mark");
    }
    assert_eq!(seen.len(), 4, "ready, started, mid-run, done");
}

/// REQ-PERF-119 (R-826): a browser run started from the panel's button reads the rate measured at page load, so its
/// report says it is not a measurement. A `?run=` run, in either build, and a native run from the button, whose rate is
/// read as it starts, are unmarked. Controls: the mark dropped from the button's run, or put on a `?run=` run.
#[test]
fn measure_button_run_marked() {
    let button = mark_through_run(browser(None), true, None);
    check_mark(&button, true);
    let flag = mark_through_run(browser(Some("idle")), false, None);
    check_mark(&flag, false);
    let native = mark_through_run(session(None), true, Some(60.0));
    check_mark(&native, false);
    let native_flag = mark_through_run(session(Some(Run::Idle)), false, Some(60.0));
    check_mark(&native_flag, false);
    rejects("the mark dropped from the button's run", || {
        let mut dropped = button.clone();
        dropped[3].0 = serde_json::Value::Bool(false);
        check_mark(&dropped, true);
    });
    rejects("the row's mark dropped", || {
        let mut dropped = button.clone();
        dropped[2].1 = "no".to_owned();
        check_mark(&dropped, true);
    });
    rejects("a ?run= run marked", || check_mark(&button, false));
    rejects("a mark before any run", || {
        let mut early = button.clone();
        early[0].0 = serde_json::Value::Bool(true);
        check_mark(&early, true);
    });
}

/// The report and the panel's row name the build these tests are in, whatever the phase.
fn check_build(report: &serde_json::Value, rows: &[(&str, String)], name: &str) {
    assert_eq!(report["build"], name, "the report's build");
    let row = rows.iter().find(|r| r.0 == "build").expect("the row");
    assert_eq!(row.1, name, "the panel's build");
}

#[test]
fn measure_report_names_the_build() {
    assert_eq!(build_name(true), "debug");
    assert_eq!(build_name(false), "release");
    let here = if cfg!(debug_assertions) {
        "debug"
    } else {
        "release"
    };
    let native = Session::new(
        Environment::native(Some("1"), None, None, None)
            .expect("flags")
            .expect("open"),
    );
    let browser = Session::new(Environment::browser(r#"{"layout":"worker"}"#).expect("the JSON"));
    for s in [&native, &browser] {
        check_build(&s.report(), &s.rows(), here);
    }
    let mut running = session(None);
    running.request(Run::Idle);
    running.step(0.0);
    check_build(&running.report(), &running.rows(), here);
    running.step(WARM_UP_MS + WINDOW_MS);
    check_build(&running.report(), &running.rows(), here);

    let other = build_name(!cfg!(debug_assertions));
    rejects("a report naming the other build", || {
        let mut report = native.report();
        report["build"] = other.into();
        check_build(&report, &native.rows(), here);
    });
    rejects("a row naming the other build", || {
        let rows = vec![("build", other.to_owned())];
        check_build(&native.report(), &rows, here);
    });
    rejects("a report with no build", || {
        let mut report = native.report();
        report.as_object_mut().unwrap().remove("build");
        check_build(&report, &native.rows(), here);
    });
}

#[test]
fn measure_rows_mark_a_capped_figure() {
    let mut s = session(None);
    s.request(Run::Idle);
    s.step(0.0);
    let row = |s: &Session, label: &str| {
        s.rows()
            .iter()
            .find(|r| r.0 == label)
            .expect("a row")
            .1
            .clone()
    };
    assert_eq!(row(&s, "mean fps"), "–", "no figure yet");
    assert_eq!(row(&s, "crossOriginIsolated"), "n/a", "natively");
    assert_eq!(row(&s, "wasm threads"), "n/a", "natively");
    assert_eq!(row(&s, "refresh rate"), "60.0 Hz");
    let mut at = WARM_UP_MS;
    let mut stamps = Vec::new();
    while at < WARM_UP_MS + WINDOW_MS {
        stamps.push(Frame {
            at_ms: at,
            work_ms: 2.0,
            acquire_ms: 0.5,
        });
        at += 1000.0 / 60.0;
    }
    let stats = crate::measure::stats::window_stats(&stamps, Some(60.0));
    s.phase = Phase::Done {
        run: Run::Idle,
        stats,
    };
    assert!(
        row(&s, "mean fps").ends_with(" capped"),
        "{}",
        row(&s, "mean fps")
    );
    assert_eq!(row(&s, "work mean"), "2.00 ms");
    assert_eq!(row(&s, "surface wait mean"), "0.50 ms");
    assert_eq!(row(&s, "work p95"), "2.00 ms");
    assert_eq!(row(&s, "work less wait p95"), "1.50 ms");
    assert_eq!(s.report()["work_p95_ms"], 2.0);
    assert_eq!(s.report()["work_less_wait_p95_ms"], 1.5);
    let mut low = session(None);
    let stats = crate::measure::stats::window_stats(&stamps, Some(120.0));
    low.phase = Phase::Done {
        run: Run::Idle,
        stats,
    };
    assert!(
        !row(&low, "mean fps").contains("capped"),
        "uncapped, below the rate"
    );
}

#[test]
fn measure_native_environment_reads_its_flags() {
    assert_eq!(
        Environment::native(None, None, None, None),
        Ok(None),
        "unset"
    );
    assert_eq!(
        Environment::native(Some("0"), None, None, None),
        Ok(None),
        "0"
    );
    assert_eq!(
        Environment::native(Some("true"), None, None, None),
        Ok(None),
        "only 1 opens it"
    );
    let env = Environment::native(Some("1"), Some("20"), Some("pan"), Some(120.0))
        .unwrap()
        .unwrap();
    assert_eq!(env.layout, "native");
    assert_eq!(env.frame_delay_ms, 20.0);
    assert_eq!(env.run, Some(Run::Pan));
    assert_eq!(env.refresh_hz, Some(120.0));
    assert_eq!(env.cross_origin_isolated, None, "a browser's item");
    assert!(
        Environment::native(Some("1"), Some("x"), None, None).is_err(),
        "a bad delay"
    );
    assert!(
        Environment::native(Some("1"), None, Some("x"), None).is_err(),
        "a bad run"
    );
}

#[test]
fn measure_frame_delay_refuses_what_is_no_delay() {
    assert_eq!(frame_delay(None), Ok(0.0));
    assert_eq!(frame_delay(Some("0")), Ok(0.0), "0 is the boundary");
    assert_eq!(frame_delay(Some(" 16.5 ")), Ok(16.5));
    assert!(frame_delay(Some("-0.5")).is_err(), "below 0");
    assert!(frame_delay(Some("inf")).is_err(), "not finite");
    assert!(frame_delay(Some("NaN")).is_err(), "not a number");
    assert!(frame_delay(Some("soon")).is_err(), "not a number");
}

#[test]
fn measure_browser_environment_reads_the_loader() {
    let env = Environment::browser(
        r#"{"crossOriginIsolated":true,"sharedArrayBuffer":false,"wasmThreads":"ok","layout":"main",
            "fallbackReason":"no adapter","idleLoopMs":[0,10,20],"frameDelayMs":"25","run":"idle"}"#,
    )
    .unwrap();
    assert_eq!(env.cross_origin_isolated, Some(true));
    assert_eq!(env.shared_array_buffer, Some(false));
    assert_eq!(env.wasm_threads.as_deref(), Some("ok"));
    assert_eq!(env.layout, "main");
    assert_eq!(env.fallback_reason.as_deref(), Some("no adapter"));
    assert_eq!(env.refresh_hz, Some(100.0), "the idle loop's median");
    assert_eq!(env.frame_delay_ms, 25.0);
    assert_eq!(env.run, Some(Run::Idle));
    let bare = Environment::browser(r#"{"layout":"worker"}"#).unwrap();
    assert_eq!(
        (bare.refresh_hz, bare.run, bare.frame_delay_ms),
        (None, None, 0.0)
    );
    assert!(Environment::browser("{").is_err(), "not JSON");
    assert!(Environment::browser("{}").is_err(), "no layout");
    assert!(
        Environment::browser(r#"{"layout":"main","run":"x"}"#).is_err(),
        "a bad run"
    );
    assert!(
        Environment::browser(r#"{"layout":"main","frameDelayMs":"x"}"#).is_err(),
        "a bad delay"
    );
}

#[test]
fn measure_run_names_round_trip() {
    for run in [Run::Pan, Run::Idle] {
        assert_eq!(Run::parse(run.name()), Ok(run));
    }
    assert!(Run::parse("").is_err());
}

#[test]
fn measure_record_reads_a_frame_from_its_stamps() {
    let mut s = session(None);
    s.record(1.0, 2.0, 3.0, 4.0);
    assert!(s.frames().is_empty(), "no run, nothing recorded");
    s.request(Run::Idle);
    s.step(100.0);
    s.record(110.0, 113.0, 117.0, 130.0);
    let expected = Frame {
        at_ms: 30.0,
        work_ms: 20.0,
        acquire_ms: 4.0,
    };
    assert_eq!(s.frames(), [expected]);
    rejects("a frame stamped from the run's end, not its start", || {
        let wrong = Frame {
            at_ms: 130.0,
            ..expected
        };
        assert_eq!(s.frames(), [wrong]);
    });
}

#[test]
fn measure_clock_reads_milliseconds() {
    let mut s = Session::new(Environment {
        frame_delay_ms: 25.0,
        ..Environment::default()
    });
    let wall = std::time::Instant::now();
    let start = s.now_ms();
    s = begin_frame_bounded(s, SPIN_LIMIT);
    let spent = wall.elapsed();
    assert!(spent.as_millis() >= 25, "the delay is real time");
    assert!(spent.as_millis() < 5_000, "and not a thousand times it");
    assert!(s.now_ms() - start >= 25.0, "the session's clock agrees");
    rejects(
        "a clock in seconds, whose delay ends a thousand times late",
        || {
            assert!(spent.as_millis() < 1, "no real time at all");
        },
    );
}

/// The panel's rows and its buttons are drawn, and a button starts its run only while none is under way.
#[test]
fn measure_panel_draws_its_rows_and_its_buttons_start_a_run() {
    let ctx = egui::Context::default();
    ctx.enable_accesskit();
    let scale = Headless::new([1440, 900], 1.0);
    let window = Rect::from_min_max(pos2(0.0, 0.0), pos2(1440.0, 900.0));
    let mut measured = Measured::new(mock_app(), Some(session(None)), Box::new(|_| {}));
    let step = |measured: &mut Measured<MockSide>, events: Vec<egui::Event>| {
        let mut raw = egui::RawInput {
            screen_rect: Some(window),
            events,
            ..Default::default()
        };
        measured.raw_input_hook(&ctx, &mut raw);
        let mut out = ctx.run_ui(raw, |ui| measured.ui(ui));
        out.textures_delta.clear();
        scale.names(&out)
    };
    let names = step(&mut measured, Vec::new());
    for label in ["crossOriginIsolated", "work p95", "Run the scripted pan"] {
        assert!(names.iter().any(|n| n.name == label), "no `{label}` drawn");
    }
    let idle = names
        .iter()
        .find(|n| n.name == "Run idle")
        .expect("the button");
    let rect = idle.rect.expect("its rect");
    assert!(
        rect[0] >= 1440.0 - f64::from(PANEL_WIDTH),
        "in the panel's strip"
    );
    let at = pos2(
        ((rect[0] + rect[2]) / 2.0) as f32,
        ((rect[1] + rect[3]) / 2.0) as f32,
    );
    for events in crate::capture::click(at) {
        step(&mut measured, events);
    }
    step(&mut measured, Vec::new());
    let s = measured.session.as_ref().expect("the session");
    assert!(
        matches!(s.phase, Phase::Running { run: Run::Idle, .. }),
        "the click started the run: {:?}",
        s.phase
    );
    rejects("the other button's run", || {
        assert!(matches!(s.phase, Phase::Running { run: Run::Pan, .. }));
    });
}

/// The window's clear colour is the app's, through eframe's trait.
#[test]
fn measure_clear_colour_is_the_apps() {
    let visuals = egui::Visuals::dark();
    let measured = Measured::new(mock_app(), None, Box::new(|_| {}));
    let check = |got: [f32; 4]| {
        assert_eq!(
            got,
            crate::app::clear_colour(&visuals).to_normalized_gamma_f32()
        );
    };
    check(eframe::App::clear_color(&measured, &visuals));
    rejects("another colour", || check([0.0; 4]));
}

/// A real frame through egui-wgpu, as the drivers paint one, through eframe's trait as they call it: the two marks stamp
/// it, and the next frame's start records it. Bounded: three frames.
#[test]
fn measure_marks_stamp_a_painted_frame() {
    let canvas = Arc::new(MockCanvas::new().expect("a GPU adapter for the mock's canvas"));
    let context = engine::contract::canvas::Canvas::context(&*canvas).clone();
    let format = wgpu::TextureFormat::Rgba8Unorm;
    let mut renderer = egui_wgpu::Renderer::new(
        &context.device,
        format,
        egui_wgpu::RendererOptions::default(),
    );
    let target = context.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("measure target"),
        size: wgpu::Extent3d {
            width: 1440,
            height: 900,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let view = target.create_view(&Default::default());
    let ctx = egui::Context::default();
    let window = Rect::from_min_max(pos2(0.0, 0.0), pos2(1440.0, 900.0));
    let app = App::new(MockSide::new(MockEngine::new(), None), format);
    let mut measured = Measured::new(app, Some(session(Some(Run::Idle))), Box::new(|_| {}));
    let mut eframe_frame = eframe::Frame::_new_kittest();
    for _ in 0..3 {
        let mut raw = egui::RawInput {
            screen_rect: Some(window),
            ..Default::default()
        };
        eframe::App::raw_input_hook(&mut measured, &ctx, &mut raw);
        let mut out = ctx.run_ui(raw, |ui| {
            eframe::App::ui(&mut measured, ui, &mut eframe_frame);
        });
        let primitives = ctx.tessellate(std::mem::take(&mut out.shapes), out.pixels_per_point);
        for (id, deltas) in &out.textures_delta.set {
            for delta in deltas {
                renderer.update_texture(&context.device, &context.queue, *id, delta);
            }
        }
        let descriptor = egui_wgpu::ScreenDescriptor {
            size_in_pixels: [1440, 900],
            pixels_per_point: out.pixels_per_point,
        };
        let mut encoder = context.device.create_command_encoder(&Default::default());
        let commands = renderer.update_buffers(
            &context.device,
            &context.queue,
            &mut encoder,
            &primitives,
            &descriptor,
        );
        let pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: None,
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    store: wgpu::StoreOp::Store,
                },
                depth_slice: None,
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        renderer.render(&mut pass.forget_lifetime(), &primitives, &descriptor);
        context
            .queue
            .submit(commands.into_iter().chain([encoder.finish()]));
        out.textures_delta.clear();
    }
    // The run started in the first frame's step, after that frame's start: the first frame's paint is in it; the third
    // is still in flight.
    let s = measured.session.as_ref().expect("the session");
    let frames = s.frames();
    assert_eq!(frames.len(), 2, "two frames finished and recorded");
    assert!(frames[1].at_ms > frames[0].at_ms, "in order: {frames:?}");
    assert!(
        frames[0].work_ms > 0.0,
        "work from the frame's start: {frames:?}"
    );
    assert!(
        frames[0].acquire_ms >= 0.0,
        "the marks in order: {frames:?}"
    );
    rejects("a frame that took no work", || {
        assert!(frames[0].work_ms <= 0.0);
    });
}

/// The measured native window: the panel's strip added to the window's size, so the app keeps it.
fn measured_window() -> Rect {
    Rect::from_min_max(pos2(0.0, 0.0), MEASURED_WINDOW_SIZE.into())
}

/// One frame of `measured` with `events`, its focus rings' rects: the rects `RING_WIDTH` wide.
fn step_rings(
    ctx: &egui::Context,
    measured: &mut Measured<MockSide>,
    events: Vec<egui::Event>,
) -> Vec<Rect> {
    let mut raw = egui::RawInput {
        screen_rect: Some(measured_window()),
        events,
        ..Default::default()
    };
    measured.raw_input_hook(ctx, &mut raw);
    let mut out = ctx.run_ui(raw, |ui| measured.ui(ui));
    out.textures_delta.clear();
    fn collect(shape: &egui::Shape, rings: &mut Vec<Rect>) {
        match shape {
            egui::Shape::Vec(v) => v.iter().for_each(|s| collect(s, rings)),
            egui::Shape::Rect(r) if r.stroke.width == RING_WIDTH => rings.push(r.rect),
            _ => {}
        }
    }
    let mut rings = Vec::new();
    out.shapes
        .iter()
        .for_each(|c| collect(&c.shape, &mut rings));
    rings
}

/// Presses and releases `key`, with `modifiers`.
fn press_on(
    ctx: &egui::Context,
    measured: &mut Measured<MockSide>,
    key: Key,
    modifiers: Modifiers,
) {
    for events in crate::capture::key(key, modifiers) {
        step_rings(ctx, measured, events);
    }
}

fn measured_panel() -> (egui::Context, Measured<MockSide>) {
    let ctx = egui::Context::default();
    let measured = Measured::new(mock_app(), Some(session(None)), Box::new(|_| {}));
    (ctx, measured)
}

fn focus_of(measured: &Measured<MockSide>) -> Vec<&str> {
    let path = &measured.app.view.focus.path;
    path.iter().map(String::as_str).collect()
}

fn phase_of(measured: &Measured<MockSide>) -> Phase {
    measured.session.as_ref().expect("the session").phase
}

/// Tab and Enter reach the panel's buttons in navigation mode, the ring and the breadcrumb following; the arrows move
/// between them and start nothing; Enter on one acts as its click, stays in navigation mode and adds no undo entry.
#[test]
fn measure_panel_keyboard_tab_and_enter_reach_its_buttons() {
    let (ctx, mut measured) = measured_panel();
    step_rings(&ctx, &mut measured, Vec::new());
    let before = measured.app.side().engine().snapshot();
    let none = Modifiers::NONE;
    press_on(&ctx, &mut measured, Key::Tab, Modifiers::SHIFT);
    assert_eq!(focus_of(&measured), [PANEL_SCOPE], "last in the Tab order");
    press_on(&ctx, &mut measured, Key::Tab, Modifiers::SHIFT);
    assert_eq!(focus_of(&measured), [FOOTER], "the footer comes before it");
    press_on(&ctx, &mut measured, Key::Tab, none);
    assert_eq!(focus_of(&measured), [PANEL_SCOPE], "Tab from the footer");
    let tree = measured.app.keyboard.tree(Mode::Explore);
    let first = tree.bigs()[0];
    let label = |id: &str| tree.get(id).expect("the scope").label;
    assert_eq!(label(PANEL_SCOPE), "Measurement");
    let breadcrumb_at = |m: &Measured<MockSide>| {
        let tree = m.app.keyboard.tree(Mode::Explore);
        breadcrumb::text(tree, &m.app.view.focus)
    };
    assert!(breadcrumb_at(&measured).contains("Measurement"));
    let rings = step_rings(&ctx, &mut measured, Vec::new());
    let strip = split(measured_window()).1;
    assert_eq!(rings, [strip], "the ring on the panel");

    press_on(&ctx, &mut measured, Key::Enter, none);
    assert_eq!(focus_of(&measured), [PANEL_SCOPE, RUN_PAN], "Enter goes in");
    assert_eq!(measured.app.view.focus.mode, KeyMode::Navigation);
    assert!(breadcrumb_at(&measured).ends_with("Run the scripted pan"));
    let check_ring_on = |measured: &mut Measured<MockSide>, id: &str| {
        let rings = step_rings(&ctx, measured, Vec::new());
        let place = measured.app.keyboard.place_of(id).expect("its place");
        assert!(place.widget.is_some(), "the button's widget");
        assert!(strip.contains_rect(place.rect), "in the panel's strip");
        assert_eq!(rings, [place.rect], "one ring, on the button");
    };
    check_ring_on(&mut measured, RUN_PAN);

    press_on(&ctx, &mut measured, Key::ArrowDown, none);
    assert_eq!(focus_of(&measured), [PANEL_SCOPE, RUN_IDLE], "↓ moves on");
    assert!(breadcrumb_at(&measured).ends_with("Run idle"));
    check_ring_on(&mut measured, RUN_IDLE);
    assert_eq!(phase_of(&measured), Phase::Ready, "an arrow starts nothing");

    press_on(&ctx, &mut measured, Key::Enter, none);
    step_rings(&ctx, &mut measured, Vec::new());
    assert!(
        matches!(phase_of(&measured), Phase::Running { run: Run::Idle, .. }),
        "Enter on Run idle: {:?}",
        phase_of(&measured)
    );
    assert_eq!(measured.app.view.focus.mode, KeyMode::Navigation);
    assert_eq!(focus_of(&measured), [PANEL_SCOPE, RUN_IDLE], "it stays");
    let after = measured.app.side().engine().snapshot();
    assert_eq!(after.history.undo_depth, before.history.undo_depth);

    press_on(&ctx, &mut measured, Key::Escape, none);
    assert_eq!(focus_of(&measured), [PANEL_SCOPE], "Esc goes up");
    press_on(&ctx, &mut measured, Key::Tab, none);
    assert_eq!(focus_of(&measured), [first], "Tab wraps to the first scope");
    rejects("a focus left on the footer", || {
        assert_eq!(focus_of(&measured), [FOOTER]);
    });
}

/// Enter on a button during a run neither restarts it nor changes it, as a click on the disabled button does not.
#[test]
fn measure_panel_keyboard_enter_during_a_run_starts_nothing() {
    let (ctx, mut measured) = measured_panel();
    for key in [Key::Tab, Key::Enter, Key::Enter] {
        let modifiers = if key == Key::Tab {
            Modifiers::SHIFT
        } else {
            Modifiers::NONE
        };
        press_on(&ctx, &mut measured, key, modifiers);
    }
    step_rings(&ctx, &mut measured, Vec::new());
    let running = phase_of(&measured);
    assert!(
        matches!(running, Phase::Running { run: Run::Pan, .. }),
        "Enter on Run the scripted pan: {running:?}"
    );
    press_on(&ctx, &mut measured, Key::ArrowDown, Modifiers::NONE);
    press_on(&ctx, &mut measured, Key::Enter, Modifiers::NONE);
    step_rings(&ctx, &mut measured, Vec::new());
    assert_eq!(phase_of(&measured), running, "the run goes on, unchanged");
    rejects("a run the other button replaced", || {
        assert!(matches!(
            phase_of(&measured),
            Phase::Running { run: Run::Idle, .. }
        ));
    });
}

/// The panel joins both pages' trees, last in the Tab order, only while it is open.
#[test]
fn measure_panel_keyboard_joins_both_trees_only_while_open() {
    let (_, measured) = measured_panel();
    let check = |measured: &Measured<MockSide>| {
        for mode in [Mode::Explore, Mode::Stain] {
            let tree = measured.app.keyboard.tree(mode);
            assert_eq!(tree.bigs().last(), Some(&PANEL_SCOPE), "{mode:?}");
            assert_eq!(tree.children(Some(PANEL_SCOPE)), [RUN_PAN, RUN_IDLE]);
        }
    };
    check(&measured);
    let plain = Measured::new(mock_app(), None, Box::new(|_| {}));
    for mode in [Mode::Explore, Mode::Stain] {
        let tree = plain.app.keyboard.tree(mode);
        assert_eq!(tree.get(PANEL_SCOPE), None, "no session, no scope");
    }
    rejects("a tree with no panel", || check(&plain));
}

/// The ring is drawn once wherever the focus is, and the panel places no scope and draws no ring while the layer is
/// hidden or presenting: nothing would clear the places.
#[test]
fn measure_panel_keyboard_ring_follows_the_layer() {
    let (ctx, mut measured) = measured_panel();
    step_rings(&ctx, &mut measured, Vec::new());
    press_on(&ctx, &mut measured, Key::Tab, Modifiers::SHIFT);
    press_on(&ctx, &mut measured, Key::Tab, Modifiers::SHIFT);
    assert_eq!(focus_of(&measured), [FOOTER]);
    let rings = step_rings(&ctx, &mut measured, Vec::new());
    assert_eq!(rings.len(), 1, "the app's ring, not drawn twice: {rings:?}");
    press_on(&ctx, &mut measured, Key::Tab, Modifiers::NONE);
    assert_eq!(focus_of(&measured), [PANEL_SCOPE]);
    assert_eq!(step_rings(&ctx, &mut measured, Vec::new()).len(), 1);

    measured.app.shown = false;
    assert_eq!(step_rings(&ctx, &mut measured, Vec::new()), [], "hidden");
    measured.app.shown = true;
    assert_eq!(step_rings(&ctx, &mut measured, Vec::new()).len(), 1);
    measured.app.present = true;
    assert_eq!(
        step_rings(&ctx, &mut measured, Vec::new()),
        [],
        "presenting"
    );
    rejects("a ring drawn while presenting", || {
        assert_eq!(step_rings(&ctx, &mut measured, Vec::new()).len(), 1);
    });
}

/// The console over the whole page leaves the panel beside it, which it does not cover (R-463 K2): a focus on the panel
/// stays there, and Tab reaches it with the bars, and nothing under the console.
#[test]
fn measure_panel_keyboard_stays_reachable_beside_a_covering_console() {
    let (ctx, mut measured) = measured_panel();
    step_rings(&ctx, &mut measured, Vec::new());
    press_on(&ctx, &mut measured, Key::Tab, Modifiers::SHIFT);
    assert_eq!(focus_of(&measured), [PANEL_SCOPE]);
    measured.app.console_open = true;
    measured.app.windows.console.maximised = true;
    step_rings(&ctx, &mut measured, Vec::new());
    assert_eq!(focus_of(&measured), [PANEL_SCOPE], "the focus stays");

    for big in [TOP_BAR, FOOTER, PANEL_SCOPE] {
        press_on(&ctx, &mut measured, Key::Tab, Modifiers::NONE);
        assert_eq!(focus_of(&measured), [big], "Tab, with the console over");
    }
    rejects("a tree that leaves the panel out", || {
        let tree = measured.app.keyboard.tree_mut(Mode::Explore);
        tree.leave_uncovered(Some(&[TOP_BAR, FOOTER]));
        assert!(!tree.is_covered(&measured.app.view.focus.path));
    });
}

/// An Enter pressed and released within one frame still starts the run: nothing but the panel asks for the next frame,
/// the layer having taken the keys out of egui's input.
#[test]
fn measure_panel_keyboard_enter_asks_for_the_frame_that_starts_the_run() {
    let (ctx, mut measured) = measured_panel();
    press_on(&ctx, &mut measured, Key::Tab, Modifiers::SHIFT);
    press_on(&ctx, &mut measured, Key::Enter, Modifiers::NONE);
    let delay_after = |measured: &mut Measured<MockSide>, key: Key| {
        let [down, up] = crate::capture::key(key, Modifiers::NONE);
        let mut raw = egui::RawInput {
            screen_rect: Some(measured_window()),
            events: [down, up].concat(),
            ..Default::default()
        };
        measured.raw_input_hook(&ctx, &mut raw);
        let mut out = ctx.run_ui(raw, |ui| measured.ui(ui));
        out.textures_delta.clear();
        out.viewport_output[&ViewportId::ROOT].repaint_delay
    };
    // Settled, so the frames before these ask for nothing of their own.
    for _ in 0..5 {
        step_rings(&ctx, &mut measured, Vec::new());
    }
    let unrelated = delay_after(&mut measured, Key::ArrowDown);
    assert_eq!(focus_of(&measured), [PANEL_SCOPE, RUN_IDLE]);
    assert_eq!(phase_of(&measured), Phase::Ready);
    assert_ne!(unrelated, Duration::ZERO, "an arrow asks for no frame");
    let enter = delay_after(&mut measured, Key::Enter);
    assert_eq!(
        enter,
        Duration::ZERO,
        "Enter asks for the next frame at once"
    );
    rejects("a frame that is not asked for at once", || {
        assert_eq!(unrelated, Duration::ZERO);
    });
}

/// A frame the layer does not run leaves no activation of an earlier frame behind.
#[test]
fn measure_panel_keyboard_activation_does_not_outlive_its_frame() {
    let (ctx, mut measured) = measured_panel();
    press_on(&ctx, &mut measured, Key::Tab, Modifiers::SHIFT);
    press_on(&ctx, &mut measured, Key::Enter, Modifiers::NONE);
    let [enter, release] = crate::capture::key(Key::Enter, Modifiers::NONE);
    step_rings(&ctx, &mut measured, enter);
    assert_eq!(measured.app.keyboard.activated(), [RUN_PAN], "its frame");
    measured.app.shown = false;
    step_rings(&ctx, &mut measured, release);
    assert_eq!(
        measured.app.keyboard.activated(),
        [] as [&str; 0],
        "stood down"
    );
    rejects("a stale activation", || {
        assert_eq!(measured.app.keyboard.activated(), [RUN_PAN]);
    });
}

/// The measured window leaves the app the plain window's size, the panel's strip added, as the Chrome runner asks.
#[test]
fn measure_window_leaves_the_app_its_size() {
    let check = |window: [f32; 2]| {
        let window = Rect::from_min_max(pos2(0.0, 0.0), window.into());
        let want: egui::Vec2 = WINDOW_SIZE.into();
        assert_eq!(split(window).0.size(), want);
    };
    check(MEASURED_WINDOW_SIZE);
    rejects("the plain window, with the panel inside it", || {
        check(WINDOW_SIZE)
    });
    let chrome = include_str!("../../../../web/skeleton/runner/chrome.mjs");
    let [width, height] = MEASURED_WINDOW_SIZE;
    let asked = format!("--window-size={width},{height}");
    assert!(chrome.contains(&asked), "chrome.mjs asks for {asked}");
    let safari = include_str!("../../../../web/skeleton/runner/safari.mjs");
    let sized_first = |script: &str| {
        let asked = format!("setRect({{ width: {width}, height: {height} }})");
        let sized = script.find(&asked);
        assert!(sized.is_some(), "safari.mjs asks for {asked}");
        assert!(sized < script.find("driver.get("), "before the first load");
    };
    sized_first(safari);
    rejects("a Safari window at its own size", || {
        sized_first(&safari.replace("setRect", "getRect"))
    });
    rejects("a Safari window sized after the first load", || {
        sized_first(
            &safari
                .replace("driver.get(", "driver.getCurrentUrl(); ")
                .replace(
                    "await driver.manage().window()",
                    "await driver.get(url); await driver.manage().window()",
                ),
        )
    });
    rejects("a Safari window at other numbers", || {
        sized_first(&safari.replace(&width.to_string(), "1000"))
    });
}

/// The panel's fields carry the app's size, from the panel's first report on.
#[test]
fn measure_reports_the_apps_size() {
    let ctx = egui::Context::default();
    let reports = Arc::new(std::sync::Mutex::new(Vec::new()));
    let sink = reports.clone();
    let mut measured = Measured::new(
        mock_app(),
        Some(session(None)),
        Box::new(move |r| sink.lock().unwrap().push(r)),
    );
    let s = measured.session.as_ref().expect("the session");
    assert_eq!(
        s.report()["app_width"],
        serde_json::Value::Null,
        "no frame yet"
    );
    assert_eq!(s.report()["app_height"], serde_json::Value::Null);
    let row = |s: &Session| {
        s.rows()
            .into_iter()
            .find(|r| r.0 == "app size")
            .expect("the row")
            .1
    };
    assert_eq!(row(s), "–");
    // Heights apart from the widths, so swapped fields fail.
    let window = Rect::from_min_max(pos2(0.0, 0.0), pos2(1500.0, 700.0));
    frame(&ctx, &mut measured, window, 0.0);
    let first: serde_json::Value =
        serde_json::from_str(&reports.lock().unwrap()[0]).expect("the JSON");
    assert_eq!(
        first["app_width"], 1200.0,
        "the width less the panel's strip"
    );
    assert_eq!(first["app_height"], 700.0);
    let s = measured.session.as_ref().expect("the session");
    assert_eq!(row(s), "1200 × 700 pt");
    rejects("the window's width", || {
        assert_eq!(first["app_width"], 1500.0);
    });
}

mod refresh_report_mark {
    use crate::app::App;
    use crate::capture::FORMAT;
    use crate::measure::stats::{WARM_UP_MS, WINDOW_MS};
    use crate::measure::{Environment, Measured, Run, Session};
    use crate::mock::MockEngine;
    use crate::side::MockSide;
    use eframe::egui::{self, pos2, Rect, ViewportId};
    use serde_json::Value;

    fn rejects(what: &str, check: impl FnOnce()) {
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(check));
        assert!(
            outcome.is_err(),
            "the check passed on {what}, which it must reject"
        );
    }

    /// A browser session, as the loader's JSON gives it: an idle loop at 60 Hz measured at page load, and `?run=` when
    /// `run` is given.
    fn browser(run: Option<&str>) -> Session {
        let run = run.map_or(String::new(), |r| format!(r#","run":"{r}""#));
        let text = format!(
            r#"{{"crossOriginIsolated":true,"sharedArrayBuffer":true,"wasmThreads":"ok","layout":"worker","idleLoopMs":[0,16.667,33.333,50,66.667,83.333]{run}}}"#
        );
        Session::new(Environment::browser(&text).expect("the loader's JSON"))
    }

    /// A native session as `PRIN_MEASURE=1` opens it, `PRIN_MEASURE_RUN` being `run`.
    fn native(run: Option<&str>) -> Session {
        Session::new(
            Environment::native(Some("1"), None, run, Some(60.0))
                .expect("the flags")
                .expect("open"),
        )
    }

    /// Where a session's run is read: as it starts, mid-run, and once it is done.
    const TIMES: [f64; 3] = [0.0, WARM_UP_MS + 1.0, WARM_UP_MS + WINDOW_MS + 1.0];

    /// Steps `s` through one whole run, the native frame reading the monitor (`Some(rate)`) or, the browser, nothing; returns
    /// the report at each of [`TIMES`].
    fn drive(s: &mut Session, monitor: Option<f64>) -> Vec<Value> {
        TIMES
            .iter()
            .map(|&t| {
                let step = s.step(t);
                if let Some(hz) = monitor {
                    s.watch_display(step, None, &|| Some(hz));
                }
                s.report()
            })
            .collect()
    }

    /// The run reported, at every point, its status the one expected there, and the mark `marked` (JSON `true` for a run
    /// that is not a measurement, `false` for one that is); the panel's row says the same at the end.
    fn check_reports(reports: &[Value], s: &Session, run: &str, marked: bool) {
        assert_eq!(reports.len(), TIMES.len());
        for (report, status) in reports.iter().zip(["running", "running", "done"]) {
            assert_eq!(report["status"], status, "the run's phase");
            assert_eq!(report["run"], run, "the run reported");
            assert_eq!(
                report["not_a_measurement"],
                Value::Bool(marked),
                "{status}: the report's not-a-measurement mark"
            );
        }
        let row = s
            .rows()
            .into_iter()
            .find(|(label, _)| *label == "not a measurement")
            .expect("the panel's row for the mark")
            .1;
        assert_eq!(row, if marked { "yes" } else { "no" }, "the panel's row");
    }

    /// The arm: a browser run from the panel's button is marked, from its start to its end, for either run.
    #[test]
    fn browser_button_run_is_marked() {
        for (run, name) in [(Run::Idle, "idle"), (Run::Pan, "pan")] {
            let mut s = browser(None);
            assert_ne!(
                s.report()["not_a_measurement"],
                Value::Bool(true),
                "no run yet, nothing marked"
            );
            s.request(run);
            let reports = drive(&mut s, None);
            check_reports(&reports, &s, name, true);
            rejects("the button's run read as a measurement", || {
                check_reports(&reports, &s, name, false);
            });
            // The report the runner writes is the JSON text; the mark is in it.
            let text = reports[2].to_string();
            assert!(
                text.contains(r#""not_a_measurement":true"#),
                "the written report carries the mark: {text}"
            );
        }
    }

    /// The control: a `?run=` run in the browser is unchanged, unmarked, even when the panel's button is pressed while it
    /// runs (a run under way ignores it).
    #[test]
    fn browser_flag_run_is_unmarked() {
        for name in ["idle", "pan"] {
            let mut s = browser(Some(name));
            let mut reports = Vec::new();
            for (k, &t) in TIMES.iter().enumerate() {
                if k == 1 {
                    s.request(Run::Pan);
                    s.request(Run::Idle);
                }
                s.step(t);
                reports.push(s.report());
            }
            check_reports(&reports, &s, name, false);
            rejects("a ?run= run marked", || {
                check_reports(&reports, &s, name, true)
            });
        }
    }

    /// The control: a native run from the panel's button reads the monitor's rate as it starts, so it is unmarked; so is a
    /// native flag's run.
    #[test]
    fn native_runs_are_unmarked() {
        let mut button = native(None);
        button.request(Run::Idle);
        let reports = drive(&mut button, Some(60.0));
        check_reports(&reports, &button, "idle", false);
        rejects("a native button run marked", || {
            check_reports(&reports, &button, "idle", true)
        });

        let mut flag = native(Some("pan"));
        let reports = drive(&mut flag, Some(144.0));
        check_reports(&reports, &flag, "pan", false);
    }

    /// Each run is marked for how it was started, not for what ran before: in the browser, a `?run=` run, then a button's
    /// run (marked), then another button's run (marked); natively, a button's run after a flag's (unmarked).
    #[test]
    fn mark_follows_each_run() {
        let mut s = browser(Some("idle"));
        let first = drive(&mut s, None);
        check_reports(&first, &s, "idle", false);
        let offset = TIMES[2] + 1.0;
        for run in [Run::Pan, Run::Idle] {
            s.request(run);
            let reports: Vec<Value> = TIMES
                .iter()
                .map(|&t| {
                    s.step(offset + t);
                    s.report()
                })
                .collect();
            check_reports(&reports, &s, run.name(), true);
        }
        // The browser's last run was the button's: its finished report still says so.
        assert_eq!(s.report()["not_a_measurement"], Value::Bool(true));

        let mut n = native(Some("idle"));
        drive(&mut n, Some(60.0));
        n.request(Run::Pan);
        let reports: Vec<Value> = TIMES
            .iter()
            .map(|&t| {
                let step = n.step(offset + t);
                n.watch_display(step, None, &|| Some(60.0));
                n.report()
            })
            .collect();
        check_reports(&reports, &n, "pan", false);
    }

    fn run_frame(ctx: &egui::Context, measured: &mut Measured<MockSide>, time: f64) {
        let mut raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_max(pos2(0.0, 0.0), pos2(1740.0, 900.0))),
            time: Some(time),
            ..Default::default()
        };
        raw.viewports
            .entry(ViewportId::ROOT)
            .or_default()
            .native_pixels_per_point = Some(1.0);
        measured.raw_input_hook(ctx, &mut raw);
        ctx.run_ui(raw, |ui| measured.ui(ui)).textures_delta.clear();
    }

    /// Through the app's frame, as the browser runs it (the panel with no monitor to read): the button's run is marked in
    /// the session's report as it starts, and a `?run=` run, which starts as the panel opens, is not; the first report the
    /// sink is told for the `?run=` run carries the field, unmarked.
    #[test]
    fn browser_frame_path() {
        let app = || App::new(MockSide::new(MockEngine::new(), None), FORMAT);
        let mark = |m: &Measured<MockSide>| {
            m.session.as_ref().expect("open").report()["not_a_measurement"].clone()
        };

        let ctx = egui::Context::default();
        let mut m = Measured::new(app(), Some(browser(None)), Box::new(|_| {}));
        run_frame(&ctx, &mut m, 0.0);
        assert_ne!(mark(&m), Value::Bool(true), "no run yet, nothing marked");
        m.session.as_mut().expect("open").request(Run::Idle);
        run_frame(&ctx, &mut m, 0.1);
        assert!(
            m.session.as_ref().expect("open").running(),
            "the button's run started"
        );
        assert_eq!(
            mark(&m),
            Value::Bool(true),
            "the button's browser run is marked"
        );

        let ctx = egui::Context::default();
        let reports = std::rc::Rc::new(std::cell::RefCell::new(Vec::<String>::new()));
        let sink = reports.clone();
        let mut f = Measured::new(
            app(),
            Some(browser(Some("idle"))),
            Box::new(move |json| sink.borrow_mut().push(json)),
        );
        run_frame(&ctx, &mut f, 0.0);
        assert!(
            f.session.as_ref().expect("open").running(),
            "the ?run= run started"
        );
        assert_eq!(mark(&f), Value::Bool(false), "a ?run= run is unmarked");
        let first: Value = serde_json::from_str(&reports.borrow()[0]).expect("the report's JSON");
        assert_eq!(first["status"], "running");
        assert_eq!(
            first["not_a_measurement"],
            Value::Bool(false),
            "the sink's report"
        );
        rejects("the ?run= run's report read as marked", || {
            assert_eq!(first["not_a_measurement"], Value::Bool(true))
        });
    }
}

mod window_stats {
    use crate::app::App;
    use crate::capture::FORMAT;
    use crate::measure::stats::{
        capped, nearest_rank, refresh_hz, window_stats, Frame, WindowStats,
    };
    use crate::measure::{
        frame_delay, pan_edit, pan_offset, split, Environment, Measured, Phase, Run, Session,
        PANEL_WIDTH,
    };
    use crate::mock::MockEngine;
    use crate::side::{EngineSide, MockSide};
    use eframe::egui::{self, pos2, Rect, ViewportId};
    use engine::contract::interface::EngineInterface;

    fn rejects(what: &str, check: impl FnOnce()) {
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(check));
        assert!(
            outcome.is_err(),
            "the check passed on {what}, which it must reject"
        );
    }

    fn close(got: f64, want: f64, what: &str) {
        assert!((got - want).abs() < 1e-9, "{what}: {got}, not {want}");
    }

    fn frame(at_ms: f64) -> Frame {
        Frame {
            at_ms,
            work_ms: 1.0,
            acquire_ms: 0.0,
        }
    }

    /// `count` frames from `from` ms, `step` ms apart.
    fn frames(from: f64, step: f64, count: u32) -> impl Iterator<Item = Frame> {
        (0..count).map(move |k| frame(from + step * f64::from(k)))
    }

    type Stats = dyn Fn(&[Frame], Option<f64>) -> Option<WindowStats>;

    /// 1500 frames at 10 ms, 500 at 30 ms, and frames past the window: 2000 frames in the 30 s, so 66.67 fps, where the mean
    /// of the per-frame fps is 83.3; rank 100 of 2000 is a 30 ms frame's 33.3. Then a short window after a slow warm-up: 60
    /// frames at 10 ms give rank 3, 100 fps, where the warm-up's five slow frames in it would give rank 4 of 65, 1 fps.
    fn check_window(stats: &Stats) {
        let mut run: Vec<Frame> = [1000.0, 2000.0, 3000.0, 4000.0, 4990.0].map(frame).to_vec();
        run.extend(frames(5000.0, 10.0, 1500));
        run.extend(frames(20000.0, 30.0, 500));
        run.extend([35000.5, 36000.0, 37000.0].map(frame));
        let got = stats(&run, None).expect("frames in the window");
        assert_eq!(got.frames, 2000, "the frames presented in the window");
        close(got.mean_fps.fps, 2000.0 / 30.0, "the mean fps");
        close(got.p5_fps.fps, 1000.0 / 30.0, "the 5th-percentile fps");

        let mut short: Vec<Frame> = [0.0, 1000.0, 2000.0, 3000.0, 4000.0, 4990.0]
            .map(frame)
            .to_vec();
        short.extend(frames(5000.0, 10.0, 60));
        let got = stats(&short, None).expect("frames in the window");
        assert_eq!(got.frames, 60, "the warm-up's frames are not in the window");
        close(got.mean_fps.fps, 2.0, "60 frames in the 30 s");
        close(got.p5_fps.fps, 100.0, "the warm-up is in no figure");
    }

    #[test]
    fn window_mean_and_percentile() {
        check_window(&window_stats);
        rejects("a window with the warm-up in it", || {
            check_window(&|f, r| {
                let mut s = window_stats(f, r)?;
                let every: Vec<f64> = f
                    .windows(2)
                    .map(|w| 1000.0 / (w[1].at_ms - w[0].at_ms))
                    .collect();
                s.p5_fps.fps = nearest_rank(&every, 5.0)?;
                Some(s)
            });
        });
        rejects("a mean taken as the mean of the per-frame fps", || {
            check_window(&|f, r| {
                let mut s = window_stats(f, r)?;
                let fps: Vec<f64> = f
                    .windows(2)
                    .filter(|w| (5000.0..35000.0).contains(&w[1].at_ms))
                    .map(|w| 1000.0 / (w[1].at_ms - w[0].at_ms))
                    .collect();
                s.mean_fps.fps = fps.iter().sum::<f64>() / fps.len() as f64;
                Some(s)
            });
        });
        rejects("a mean over the time the frames span", || {
            check_window(&|f, r| {
                let mut s = window_stats(f, r)?;
                s.mean_fps.fps = f64::from(s.frames as u32) / 29.0;
                Some(s)
            });
        });
    }

    /// The mean is over the window's duration even when the frames stop early: a hung run reads low.
    #[test]
    fn mean_is_over_the_window_not_the_frames_span() {
        let run: Vec<Frame> = frames(5000.0, 10.0, 600).collect();
        close(
            window_stats(&run, None).expect("frames").mean_fps.fps,
            20.0,
            "600 frames in the 30 s",
        );
    }

    /// Every frame in the window counts, its first by the interval from the warm-up's last: a stall across the boundary is a
    /// frame presented in the window.
    #[test]
    fn the_windows_first_frame_has_its_interval() {
        let mut run = vec![frame(3000.0)];
        run.extend(frames(5000.0, 20.0, 19));
        close(
            window_stats(&run, None).expect("frames").p5_fps.fps,
            0.5,
            "rank 1 of 19: the 2000 ms stall",
        );
    }

    /// The nearest rank, where it differs from the interpolated value: of 25 intervals rank 2 of the fps; of 40 work times
    /// rank 38.
    fn check_ranks(stats: &Stats) {
        let mut at = 5000.0;
        let mut run = Vec::new();
        for k in 0..25 {
            at += f64::from(100 - k);
            run.push(frame(at));
        }
        run.insert(0, frame(5000.0 - 1.0));
        close(
            stats(&run, None).expect("frames").p5_fps.fps,
            1000.0 / 99.0,
            "rank 2 of the fps",
        );
        let works: Vec<Frame> = (0..40)
            .map(|k| Frame {
                work_ms: f64::from(k + 1),
                ..frame(5000.0 + 20.0 * f64::from(k))
            })
            .collect();
        let got = stats(&works, None).expect("frames");
        close(got.work_mean_ms, 20.5, "the work time's mean");
        close(got.work_p95_ms, 38.0, "the work time's rank 38 of 40");
    }

    #[test]
    fn percentiles_are_by_the_nearest_rank() {
        check_ranks(&window_stats);
        rejects("an interpolated work percentile", || {
            check_ranks(&|f, r| {
                let mut s = window_stats(f, r)?;
                s.work_p95_ms += 0.05;
                Some(s)
            });
        });
        rejects("an fps percentile read from the work times", || {
            check_ranks(&|f, r| {
                let mut s = window_stats(f, r)?;
                s.p5_fps.fps = 1000.0 / f[0].work_ms;
                Some(s)
            });
        });
        // The rank itself, by hand, at the counts a run gives.
        assert_eq!(nearest_rank(&[3.0, 1.0, 2.0], 5.0), Some(1.0));
        assert_eq!(nearest_rank(&[3.0, 1.0, 2.0], 95.0), Some(3.0));
        assert_eq!(nearest_rank(&[], 5.0), None);
        for n in [20usize, 1800, 3600, 7200, 18000] {
            let sorted: Vec<f64> = (1..=n).map(|v| v as f64).collect();
            assert_eq!(nearest_rank(&sorted, 5.0), Some((n / 20) as f64), "n={n}");
            assert_eq!(
                nearest_rank(&sorted, 95.0),
                Some((n * 19 / 20) as f64),
                "n={n}"
            );
        }
    }

    /// A run whose mean is 48 fps and whose 5th percentile is 40 fps: 1200 frames at 20 ms, then 240 at 25 ms.
    fn two_rates() -> Vec<Frame> {
        let mut run = vec![frame(4980.0)];
        run.extend(frames(5000.0, 20.0, 1200));
        run.extend(frames(29000.0, 25.0, 240));
        run
    }

    /// Each figure is marked on its own, within 2% of the refresh rate, on either side of it.
    fn check_marks(stats: &Stats) {
        let marks = |hz: Option<f64>| {
            let got = stats(&two_rates(), hz).expect("frames");
            close(got.mean_fps.fps, 48.0, "the mean");
            close(got.p5_fps.fps, 40.0, "the percentile");
            (got.mean_fps.capped, got.p5_fps.capped)
        };
        assert_eq!(marks(Some(48.5)), (true, false), "the mean 1% below");
        assert_eq!(marks(Some(47.5)), (true, false), "the mean 1% above");
        assert_eq!(marks(Some(40.5)), (false, true), "the percentile 1% below");
        assert_eq!(marks(Some(50.0)), (false, false), "the mean 4% below");
        assert_eq!(marks(Some(60.0)), (false, false), "both far below");
        assert_eq!(marks(None), (false, false), "no rate caps nothing");
    }

    #[test]
    fn each_figure_is_capped_on_its_own_at_2_percent() {
        check_marks(&window_stats);
        rejects("a capped mark at 10%", || {
            check_marks(&|f, r| {
                let mut s = window_stats(f, r)?;
                let wide = |fps: f64| r.is_some_and(|hz| (fps - hz).abs() <= 0.10 * hz);
                s.mean_fps.capped = wide(s.mean_fps.fps);
                s.p5_fps.capped = wide(s.p5_fps.fps);
                Some(s)
            });
        });
        rejects("one mark for both figures, from the mean", || {
            check_marks(&|f, r| {
                let mut s = window_stats(f, r)?;
                s.p5_fps.capped = s.mean_fps.capped;
                Some(s)
            });
        });
        assert!(capped(59.0, Some(60.0)));
        assert!(!capped(58.0, Some(60.0)));
    }

    /// The median interval of the idle loop, which an outlier does not move; a loop with no interval to read gives none.
    fn check_refresh(refresh: impl Fn(&[f64]) -> Option<f64>) {
        let hz = refresh(&[0.0, 10.0, 20.0, 30.0, 130.0, 140.0]).expect("intervals");
        close(hz, 100.0, "a stalled frame is not the display's rate");
        let hz = refresh(&[0.0, 10.0, 30.0]).expect("intervals");
        close(hz, 1000.0 / 15.0, "the middle two of an even count");
        assert_eq!(refresh(&[]), None, "no stamp");
        assert_eq!(refresh(&[5.0]), None, "one stamp");
        assert_eq!(refresh(&[3.0, 3.0, 3.0]), None, "no positive interval");
    }

    #[test]
    fn refresh_is_the_median_of_the_idle_loop() {
        check_refresh(refresh_hz);
        rejects("the mean interval", || {
            check_refresh(|stamps| {
                let n = stamps.len().checked_sub(1).filter(|n| *n > 0)? as f64;
                let ms = (stamps.last()? - stamps.first()?) / n;
                (ms > 0.0).then(|| 1000.0 / ms)
            });
        });
    }

    /// The browser's refresh rate comes from the idle loop alone, whatever delay the frames carry; natively, from the
    /// monitor's, also whatever the delay.
    #[test]
    fn the_delay_does_not_move_the_refresh_rate() {
        let browser = |delay: &str| {
            Environment::browser(&format!(
                r#"{{"layout":"worker","idleLoopMs":[0,10,20,30],"frameDelayMs":"{delay}"}}"#
            ))
            .expect("the loader's JSON")
        };
        let (none, slow) = (browser("0"), browser("50"));
        assert_eq!(slow.frame_delay_ms, 50.0, "the delay is read");
        assert_eq!(none.refresh_hz, Some(100.0));
        assert_eq!(slow.refresh_hz, none.refresh_hz, "it fell with the delay");
        let native = Environment::native(Some("1"), Some("50"), None, Some(120.0))
            .expect("good flags")
            .expect("open");
        assert_eq!(
            (native.frame_delay_ms, native.refresh_hz),
            (50.0, Some(120.0))
        );
    }

    /// `1` opens the panel; nothing else does, and a value that is no delay or no run is refused.
    #[test]
    fn flags() {
        for off in [None, Some("0"), Some(""), Some("true"), Some("11")] {
            assert_eq!(
                Environment::native(off, None, None, None),
                Ok(None),
                "{off:?}"
            );
        }
        let open = Environment::native(Some("1"), None, None, Some(60.0))
            .expect("good flags")
            .expect("open");
        assert_eq!(open.layout, "native");
        assert_eq!(open.cross_origin_isolated, None, "browser-only");
        assert_eq!(frame_delay(None), Ok(0.0));
        assert_eq!(frame_delay(Some("16.5")), Ok(16.5));
        for bad in ["-1", "NaN", "inf", "-inf", "1e999", "", "abc", "5ms"] {
            assert!(frame_delay(Some(bad)).is_err(), "the delay {bad:?}");
        }
        for bad in ["PAN", "", "both"] {
            assert!(Run::parse(bad).is_err(), "the run {bad:?}");
        }
        assert!(Environment::native(Some("1"), Some("x"), None, None).is_err());
        assert!(Environment::native(Some("1"), None, Some("x"), None).is_err());
        assert!(
            Environment::browser(r#"{"crossOriginIsolated":true}"#).is_err(),
            "no layout"
        );
        assert!(Environment::browser(r#"{"layout":"main","frameDelayMs":"x"}"#).is_err());
        assert!(Environment::browser(r#"{"layout":"main","run":"x"}"#).is_err());
        assert!(Environment::browser("not json").is_err());
        let env = Environment::browser(
            r#"{"crossOriginIsolated":false,"sharedArrayBuffer":true,"wasmThreads":"ok",
                "layout":"main","fallbackReason":"OffscreenCanvas is missing","run":"pan"}"#,
        )
        .expect("the loader's JSON");
        assert_eq!(env.cross_origin_isolated, Some(false));
        assert_eq!(env.shared_array_buffer, Some(true));
        assert_eq!(env.wasm_threads.as_deref(), Some("ok"));
        assert_eq!(env.layout, "main");
        assert_eq!(
            env.fallback_reason.as_deref(),
            Some("OffscreenCanvas is missing"),
            "the worker's reason"
        );
        assert_eq!(env.run, Some(Run::Pan));
    }

    /// One figure width in 5 s, there and back, at a constant rate.
    fn check_pan_rate(offset: impl Fn(f64) -> f64) {
        for (ms, want) in [
            (0.0, 0.0),
            (1250.0, 0.25),
            (2500.0, 0.5),
            (5000.0, 1.0),
            (6250.0, 0.75),
            (7500.0, 0.5),
            (10000.0, 0.0),
            (12500.0, 0.5),
            (35000.0, 1.0),
        ] {
            close(offset(ms), want, &format!("at {ms} ms"));
        }
    }

    #[test]
    fn pan_is_one_width_every_5_s_back_and_forth() {
        check_pan_rate(pan_offset);
        rejects("a pan that does not come back", || {
            check_pan_rate(|ms| ms / 5000.0);
        });
        rejects("a pan at half the rate", || {
            check_pan_rate(|ms| pan_offset(ms / 2.0));
        });
        rejects("a pan eased, not constant", || {
            check_pan_rate(|ms| pan_offset(ms).powi(2));
        });
    }

    fn mock_app() -> App<MockSide> {
        App::new(MockSide::new(MockEngine::new(), None), FORMAT)
    }

    /// `pan_edit` moves the view `offset × 2 q₁`, one figure width at 1, along the view's own axis, from the plane it is
    /// given whatever the view is now, with no undo entry.
    #[test]
    fn pan_edit_goes_its_offset_in_figure_widths() {
        for offset in [0.25, 0.5, 1.0] {
            let mut app = mock_app();
            let from = app.side().engine().snapshot();
            let plane = &from.sim.plane;
            let width: f64 = plane.q1.iter().map(|x| 4.0 * x * x).sum::<f64>().sqrt();
            assert!(width > 0.0, "the mock's view has a width");
            app.set_field(pan_edit(plane, 0.75));
            app.set_field(pan_edit(plane, offset));
            let to = app.side().engine().snapshot();
            let moved: Vec<f64> = (0..8).map(|i| to.sim.plane.z0[i] - plane.z0[i]).collect();
            let length = moved.iter().map(|x| x * x).sum::<f64>().sqrt();
            assert!(
                (length - offset * width).abs() < 1e-5 * width,
                "{offset}: moved {length}, a width is {width}"
            );
            let along: f64 = (0..8).map(|i| moved[i] * plane.q1[i]).sum();
            let q1: f64 = plane.q1.iter().map(|x| x * x).sum::<f64>().sqrt();
            assert!(
                (along.abs() - length * q1).abs() < 1e-5 * width * q1,
                "{offset}: not along q₁"
            );
            assert_eq!(
                to.history.undo_depth, from.history.undo_depth,
                "a scripted pan leaves no undo entry"
            );
            assert_eq!(to.sim.plane.q1, plane.q1, "the scale is the view's");
        }
    }

    /// The run's script on the session's clock: the warm-up and the window, then the figures, once.
    #[test]
    fn a_run_ends_after_the_warm_up_and_the_window() {
        let env = Environment {
            layout: "native".to_owned(),
            run: Some(Run::Pan),
            ..Environment::default()
        };
        let mut session = Session::new(env);
        assert!(!session.running(), "a run starts at the first step");
        let first = session.step(1000.0);
        assert!(first.started && !first.finished);
        close(first.pan.expect("the pan's offset"), 0.0, "from the start");
        assert!(!session.step(1000.0 + 34_999.0).finished, "in the window");
        close(
            session.step(1000.0 + 7500.0).pan.expect("pan"),
            0.5,
            "the clock runs from the run's start",
        );
        let last = session.step(1000.0 + 35_000.0);
        assert!(last.finished && last.pan.is_none(), "35 s in");
        assert!(!session.running());
        assert_eq!(
            session.phase,
            Phase::Done {
                run: Run::Pan,
                stats: None
            },
            "no frame in its window"
        );
        assert!(!session.step(50_000.0).finished, "it ends once");

        session.request(Run::Idle);
        let idle = session.step(60_000.0);
        assert!(idle.started && idle.pan.is_none(), "idle has no pan");
        session.request(Run::Pan);
        let during = session.step(61_000.0);
        assert!(!during.started, "a request during a run starts nothing");
        assert!(during.pan.is_none(), "it stays idle");
    }

    fn report_keys(report: &serde_json::Value) -> Vec<String> {
        let mut keys: Vec<String> = report
            .as_object()
            .expect("the report is an object")
            .keys()
            .cloned()
            .collect();
        keys.sort();
        keys
    }

    /// The panel's items in the rows and the report, in each phase, on one set of keys in both builds; a figure's value and
    /// its mark as computed.
    #[test]
    fn both_builds_report_the_same_fields() {
        let native = Session::new(
            Environment::native(Some("1"), None, None, Some(48.5))
                .expect("flags")
                .expect("open"),
        );
        let mut browser = Session::new(
            Environment::browser(
                r#"{"crossOriginIsolated":true,"sharedArrayBuffer":true,"wasmThreads":"ok","layout":"worker"}"#,
            )
            .expect("the loader's JSON"),
        );
        assert_eq!(
            report_keys(&native.report()),
            report_keys(&browser.report()),
            "the two builds' fields"
        );
        let ready = report_keys(&browser.report());
        for item in [
            "cross_origin_isolated",
            "shared_array_buffer",
            "wasm_threads",
            "layout",
            "fallback_reason",
            "refresh_hz",
            "mean_fps",
            "mean_fps_capped",
            "p5_fps",
            "p5_fps_capped",
            "work_mean_ms",
            "work_p95_ms",
        ] {
            assert!(ready.iter().any(|k| k == item), "the report lacks {item}");
        }
        browser.step(0.0);
        browser.request(Run::Idle);
        browser.step(0.0);
        assert_eq!(report_keys(&browser.report()), ready, "while running");

        let stats = window_stats(&two_rates(), Some(48.5));
        browser.phase = Phase::Done {
            run: Run::Idle,
            stats,
        };
        let report = browser.report();
        assert_eq!(report_keys(&report), ready, "when done");
        assert_eq!(report["status"], "done");
        assert_eq!(report["run"], "idle");
        assert_eq!(report["layout"], "worker");
        assert_eq!(report["mean_fps"], 48.0);
        assert_eq!(report["mean_fps_capped"], true);
        assert_eq!(report["p5_fps"], 40.0);
        assert_eq!(report["p5_fps_capped"], false);

        let rows = browser.rows();
        let row = |label: &str| {
            rows.iter()
                .find(|(l, _)| *l == label)
                .unwrap_or_else(|| panic!("no row {label}: {rows:?}"))
                .1
                .clone()
        };
        assert_eq!(row("crossOriginIsolated"), "yes");
        assert_eq!(row("SharedArrayBuffer"), "yes");
        assert_eq!(row("wasm threads"), "ok");
        assert_eq!(row("layout"), "worker");
        assert!(row("mean fps").contains("capped"), "{}", row("mean fps"));
        assert!(
            !row("5th-percentile fps").contains("capped"),
            "{}",
            row("5th-percentile fps")
        );
        for label in ["refresh rate", "work mean", "work p95"] {
            row(label);
        }
    }

    /// Beside the figure and never over it, in a window of any width.
    fn check_beside(split: impl Fn(Rect) -> (Rect, Rect)) {
        for width in [1.0_f32, 299.0, 300.0, 301.0, 1440.0, 1740.0, 5000.0] {
            let window = Rect::from_min_max(pos2(10.0, 20.0), pos2(10.0 + width, 920.0));
            let (app, panel) = split(window);
            assert!(app.max.x <= panel.min.x, "{width}: they overlap");
            assert_eq!(app.min, window.min, "{width}: the app's corner");
            assert_eq!(panel.max, window.max, "{width}: the panel's corner");
            assert_eq!(app.height(), 900.0, "{width}: the app's height");
            assert_eq!(panel.height(), 900.0, "{width}: the panel's height");
            assert_eq!(
                panel.width(),
                PANEL_WIDTH.min(width),
                "{width}: the panel's width"
            );
        }
    }

    #[test]
    fn panel_is_beside_the_figure() {
        check_beside(split);
        rejects("a panel laid over the app", || {
            check_beside(|w| {
                let (_, panel) = split(w);
                (w, panel)
            });
        });
    }

    fn run_frame(ctx: &egui::Context, measured: &mut Measured<MockSide>, window: Rect, time: f64) {
        let mut raw = egui::RawInput {
            screen_rect: Some(window),
            time: Some(time),
            ..Default::default()
        };
        raw.viewports
            .entry(ViewportId::ROOT)
            .or_default()
            .native_pixels_per_point = Some(1.0);
        measured.raw_input_hook(ctx, &mut raw);
        ctx.run_ui(raw, |ui| measured.ui(ui)).textures_delta.clear();
    }

    /// What opening the panel may not touch: the sim, the render state and the history, compared whole.
    fn state(measured: &mut Measured<MockSide>) -> String {
        let snap = measured.app.side().engine().snapshot();
        format!("{:?} {:?} {:?}", snap.sim, snap.render, snap.history)
    }

    fn window() -> Rect {
        Rect::from_min_max(pos2(0.0, 0.0), pos2(1740.0, 900.0))
    }

    fn open_session() -> Session {
        Session::new(
            Environment::native(Some("1"), None, None, Some(60.0))
                .expect("flags")
                .expect("open"),
        )
    }

    /// Opening the panel leaves the engine's whole state as the app without it has it, and the app its 1440 × 900.
    #[test]
    fn opening_the_panel_edits_nothing() {
        let ctx = egui::Context::default();
        let mut with = Measured::new(mock_app(), Some(open_session()), Box::new(|_| {}));
        let mut without = Measured::new(mock_app(), None, Box::new(|_| {}));
        let plain = egui::Context::default();
        for i in 0..4 {
            run_frame(&ctx, &mut with, window(), f64::from(i) * 0.1);
            run_frame(&plain, &mut without, window(), f64::from(i) * 0.1);
        }
        assert_eq!(state(&mut with), state(&mut without), "the panel edited");
        let snap = with.app.side().engine().snapshot();
        assert!(!snap.render.debug_view, "it is not View › Debug view");
        let size = with.session.as_ref().expect("open").app_size;
        assert_eq!(size, Some(egui::vec2(1440.0, 900.0)), "the app's part");

        // The comparison can fail: a scripted pan does edit the view.
        rejects("a panel that pans the view", || {
            let plane = with.app.side().engine().snapshot().sim.plane.clone();
            with.app.set_field(pan_edit(&plane, 0.5));
            assert_eq!(state(&mut with), state(&mut without), "the panel edited");
        });
    }

    /// A flag's run starts the frame the panel opens; it reports at once, the run named, and a run under way asks for frames.
    #[test]
    fn a_flags_run_starts_as_the_panel_opens() {
        let ctx = egui::Context::default();
        let reports = std::rc::Rc::new(std::cell::RefCell::new(Vec::<String>::new()));
        let sink = reports.clone();
        let env = Environment::native(Some("1"), None, Some("idle"), Some(60.0))
            .expect("flags")
            .expect("open");
        let mut measured = Measured::new(
            mock_app(),
            Some(Session::new(env)),
            Box::new(move |json| sink.borrow_mut().push(json)),
        );
        run_frame(&ctx, &mut measured, window(), 0.0);
        assert!(measured.session.as_ref().expect("open").running());
        assert!(ctx.has_requested_repaint(), "a run repaints every frame");
        let first: serde_json::Value =
            serde_json::from_str(&reports.borrow()[0]).expect("the report's JSON");
        assert_eq!(first["status"], "running");
        assert_eq!(first["run"], "idle");
    }
}
