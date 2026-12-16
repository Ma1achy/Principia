//! `time_mode` (chart_composition §19; render_gui_spec §G2 to §G8): a chart whose one screen axis is time. Each row of
//! the GUI table has its test, and each test its control, the check run again on an input it must reject.
//!
//! Pass criteria, written before the first run:
//! - controls: every playhead control reports disabled with the reason, and in the app a click on play does not play,
//!   Space posts the reason once per press (a held key's repeats add none) and plays nothing; out of the mode both act;
//! - range: the strip reads `t 0.5–13`; a window outside `[0, T]`, or a log window before one boundary, is refused;
//!   zooming in repeatedly stops with a row's step at one boundary (`Δ_sync`), reading "one boundary: Δ_sync", and an
//!   unfloored zoom (the control) goes below it;
//! - keeping the playhead: after entering, panning, zooming and leaving, `RenderState`'s playhead is bit-identical, no
//!   playhead edit is sent, and the transport is stopped; out of the mode the same frames move it;
//! - hover: the first line's `t` is a multiple of the sync quantum and not above the row's own time, which is off a
//!   boundary at the point tested;
//! - builder: Time is offered on the time axis only; a second time axis is refused;
//! - ticks: the engine's round values, in canonical units, at their own positions; a log warp's ticks sit where the
//!   warp puts them (linear placement would not);
//! - lock: the badge's `t` is the record's `t`, bit for bit, and differs between two pixels of different time;
//! - export: the block is exactly `range_policy: frozen, time_axis: { … }`, and a per-frame range is refused;
//! - keyboard: Ctrl+`+` zooms time and leaves the IC plane; `+` alone leaves time; an arrow along time pans it, along
//!   the IC axis it passes; the compass's tilt for the time axis does nothing and says why.

use eframe::egui::{self, Event, Key, Modifiers};
use engine::computed_axes::round_values;
use engine::time_coordinate::{sync_quantum, Axis, RangePolicy, TimedPlane};
use engine::time_path::TimeLock;

use super::support::{headless, mock_app, press, rejects};
use crate::app::App;
use crate::explore::time::{PLAY, TIME};
use crate::explore::time_mode::{
    builder_offer, playhead_standing, Range, Refused, Taken, TimeAxis, Warp, NOT_TILTABLE,
    ONE_TIME_AXIS, REASON_HORIZONTAL, REASON_VERTICAL,
};
use crate::headless::Headless;
use crate::keyboard::keymap::Direction;
use crate::keyboard::scopes::{Adjust, StepKind};
use crate::side::MockSide;

const NONE: Modifiers = Modifiers::NONE;
const HORIZON: f64 = 13.0;
const RANGE: Range = Range {
    t_lo: 0.5,
    t_hi: 13.0,
    warp: Warp::Linear,
    rows: 1080,
};

/// A chart over the mock's plane with time on the vertical axis, `t 0.5–13`.
fn chart() -> TimeAxis {
    chart_on(Axis::Vertical, RANGE)
}

fn chart_on(time_on: Axis, range: Range) -> TimeAxis {
    let app = mock_app();
    TimeAxis::new(
        app.snapshot().sim.plane.clone(),
        "ξ",
        HORIZON,
        time_on,
        range,
    )
    .expect("a chart")
}

fn fresh() -> (App<MockSide>, Headless) {
    let mut app = mock_app();
    let mut h = headless();
    let _ = h.frame(&mut app, Vec::new());
    (app, h)
}

fn frames(h: &mut Headless, app: &mut App<MockSide>, n: usize) {
    for _ in 0..n {
        let _ = h.frame(app, Vec::new());
    }
}

/// The playhead the snapshot holds after one more frame.
fn playhead(h: &mut Headless, app: &mut App<MockSide>) -> f64 {
    let _ = h.frame(app, Vec::new());
    app.snapshot().render.playhead.t
}

/// The console lines that are exactly the time-axis reason.
fn reasons(app: &App<MockSide>) -> usize {
    app.console()
        .iter()
        .filter(|e| e.message == REASON_VERTICAL)
        .count()
}

#[test]
fn time_mode_playhead_controls_are_dimmed_with_the_reason() {
    let held = chart();
    let standing = playhead_standing(Some(&held));
    assert!(!standing.enabled);
    assert_eq!(standing.reason, Some(REASON_VERTICAL));
    assert_eq!(
        playhead_standing(Some(&chart_on(Axis::Horizontal, RANGE))).reason,
        Some(REASON_HORIZONTAL)
    );
    // The Sequence's Playhead lane and a keyframe's playhead policy read the same standing.
    assert!(playhead_standing(None).enabled, "out of the mode they act");
    // Control: a check that every standing carries its reason fails on the one that does not.
    rejects("an enabled control read as dimmed", || {
        let standing = playhead_standing(None);
        assert!(!standing.enabled && standing.reason.is_some());
    });

    // In the app: the controls stay drawn, the reason is beside them, and a click on play plays nothing.
    let (mut app, mut h) = fresh();
    app.enter_time_axis(chart());
    frames(&mut h, &mut app, 2);
    let names = super::support::frame_texts(&mut h, &mut app);
    assert!(
        names.iter().any(|n| n == REASON_VERTICAL),
        "the reason is drawn beside Time's controls: {names:?}"
    );
    let rect = app.keyboard.place_of(PLAY).expect("play still drawn").rect;
    for events in crate::capture::click(rect.center()) {
        let _ = h.frame(&mut app, events);
    }
    assert!(!app.view.transport.playing, "a dimmed play does not play");
    // Control: out of the mode the same click plays.
    let (mut free, mut h) = app_free();
    let rect = free.keyboard.place_of(PLAY).expect("play").rect;
    for events in crate::capture::click(rect.center()) {
        let _ = h.frame(&mut free, events);
    }
    assert!(free.view.transport.playing, "the control: play plays");
}

fn app_free() -> (App<MockSide>, Headless) {
    fresh()
}

/// Puts the keyboard's focus on Time, where Space plays.
fn focus_on_time(app: &mut App<MockSide>) {
    app.view.focus.path = vec![TIME.to_owned()];
}

#[test]
fn time_mode_space_posts_the_reason_once_per_press() {
    let (mut app, mut h) = fresh();
    app.enter_time_axis(chart());
    focus_on_time(&mut app);
    let space = |pressed, repeat| Event::Key {
        key: Key::Space,
        physical_key: None,
        pressed,
        repeat,
        modifiers: NONE,
    };
    let _ = h.frame(&mut app, vec![space(true, false)]);
    assert!(!app.view.transport.playing, "Space does nothing");
    assert_eq!(reasons(&app), 1, "one press, one line");
    // The key held down repeats, with no release between: the repeats add none.
    for _ in 0..5 {
        let repeat = Event::Key {
            key: Key::Space,
            physical_key: None,
            pressed: true,
            repeat: true,
            modifiers: NONE,
        };
        let _ = h.frame(&mut app, vec![repeat]);
    }
    let _ = h.frame(&mut app, vec![space(false, false)]);
    assert_eq!(reasons(&app), 1, "a held key's repeats post nothing");
    press(&mut h, &mut app, Key::Space, NONE);
    assert_eq!(reasons(&app), 2, "the next press posts again");
    // Control: out of the mode Space plays and posts nothing.
    let (mut free, mut h) = fresh();
    focus_on_time(&mut free);
    press(&mut h, &mut free, Key::Space, NONE);
    assert!(free.view.transport.playing, "the control: Space plays");
    assert_eq!(reasons(&free), 0);
}

#[test]
fn time_mode_range_strip_and_zoom_floor() {
    let mut c = chart();
    assert_eq!(c.strip(), "t 0.5–13");
    assert!(c.horizon_row().contains("window t_lo [0.5] t_hi [13]"));
    assert!(c.horizon_row().contains("integration starts at t = 0"));
    // Refused windows; the control accepts one.
    let bad = |range| {
        TimeAxis::new(
            mock_app().snapshot().sim.plane.clone(),
            "ξ",
            HORIZON,
            Axis::Vertical,
            range,
        )
    };
    assert_eq!(
        bad(Range {
            t_hi: 14.0,
            ..RANGE
        })
        .unwrap_err(),
        Refused::Window
    );
    assert_eq!(
        bad(Range {
            t_lo: 0.001,
            warp: Warp::Log,
            ..RANGE
        })
        .unwrap_err(),
        Refused::Window,
        "a log window starts at one boundary or later"
    );
    assert!(
        bad(Range {
            t_lo: 0.001,
            ..RANGE
        })
        .is_ok(),
        "linear may start earlier"
    );
    rejects("a window past T", || {
        bad(Range {
            t_hi: 14.0,
            ..RANGE
        })
        .expect("accepted");
    });

    // Zoom in until it stops: the reason is read, and a row's step is one boundary.
    let ic_before = (c.view().plane.q1, c.view().plane.q2, c.view().plane.z0);
    // 50 rows over 12.5 of time is 0.25 a row, twice the boundary; at the default 1080 rows a row is finer already.
    c.set_range(Range { rows: 50, ..RANGE }).expect("range");
    let mut floor = None;
    for _ in 0..200 {
        floor = c.zoom_time(1.0).expect("zoom").floor.or(floor);
    }
    assert_eq!(floor.as_deref(), Some("one boundary: Δ_sync"));
    let span = c.range.t_hi - c.range.t_lo;
    let step = span / f64::from(c.range.rows);
    assert!(
        step >= sync_quantum() * (1.0 - 1e-9),
        "a row's step {step} is not below one boundary {}",
        sync_quantum()
    );
    assert!(
        step < sync_quantum() * 1.5,
        "and the zoom stopped there, not far above"
    );
    assert_eq!(
        (c.view().plane.q1, c.view().plane.q2, c.view().plane.z0),
        ic_before,
        "a time zoom leaves the IC axis alone"
    );
    // Control: the same zoom with the floor removed (a quantum of 1e-9) goes below one boundary.
    let mut open = c.view().clone();
    for _ in 0..200 {
        open = open
            .zoom(1.0 / crate::explore::time_mode::ZOOM_FACTOR, 1e-9, [50, 50])
            .expect("zoom")
            .view;
    }
    let open_step = open.time.pixel_step(Axis::Vertical, 50);
    assert!(
        open_step < sync_quantum(),
        "the control passes the floor: {open_step}"
    );
}

#[test]
fn time_mode_entering_and_leaving_keep_the_playhead() {
    let (mut app, mut h) = fresh();
    app.set_field(super::support::playhead(7.2, true));
    let held = playhead(&mut h, &mut app);
    assert_eq!(held, 7.2);
    app.view.transport.playing = true;
    app.enter_time_axis(chart());
    assert!(!app.view.transport.playing, "transport stops on entry");
    let from = app.console().len();
    let mut ctrl = NONE;
    ctrl.ctrl = true;
    ctrl.command = true;
    app.view.focus.path = vec![crate::explore::FIGURE.to_owned()];
    app.view.focus.mode = engine::contract::view_ui::KeyMode::Interaction;
    for _ in 0..3 {
        press(&mut h, &mut app, Key::Plus, ctrl);
    }
    frames(&mut h, &mut app, 40);
    assert_eq!(
        app.snapshot().render.playhead.t.to_bits(),
        7.2f64.to_bits(),
        "the playhead is not written in the mode"
    );
    assert!(
        app.console()[from..]
            .iter()
            .all(|e| !e.message.starts_with("SetField Playhead")),
        "no playhead edit was sent"
    );
    app.leave_time_axis();
    assert!(!app.view.transport.playing, "paused on leaving");
    assert_eq!(playhead(&mut h, &mut app).to_bits(), 7.2f64.to_bits());
    // Control: out of the mode, playing for the same frames moves the playhead, so the check can fail.
    app.view.transport.playing = true;
    frames(&mut h, &mut app, 40);
    assert_ne!(playhead(&mut h, &mut app).to_bits(), 7.2f64.to_bits());
}

#[test]
fn time_mode_hover_reads_the_real_boundary_time() {
    let c = chart();
    // The boundaries are `Δ_sync` apart, 0.125 here; the row at this pixel falls between two of them.
    let (s, u) = (0.214, 0.6173);
    let row = c.time_at(s, u);
    let (k, boundary) = c.boundary_at(s, u).expect("a boundary");
    assert_eq!(boundary, k as f64 * sync_quantum());
    assert!(boundary <= row && row - boundary < sync_quantum());
    let line = c.hover_line(s, u).expect("a line");
    assert!(
        line.starts_with("ξ ") && line.contains(&format!("t = {boundary:.2}")),
        "{line}"
    );
    assert_eq!(
        c.open_at(s, u),
        Some(boundary),
        "Open full viewer… opens at that t"
    );
    // Control: the row's own time is not on a boundary here, so a readout of it would not be a time the chart holds.
    assert_ne!(row, boundary, "the control: the row time is off the grid");
    rejects("a hover outside [0, T]", || {
        c.boundary_at(s, 1.5).expect("a boundary");
    });
}

/// Pass criterion, written before the run: on a key at `Δ_sync = 0.25` the hover's boundary is a multiple of 0.25, the
/// latest at or before the row's time, and a log window starts no earlier than 0.25. Control: a chart left on the
/// default grid gives the boundary 0.125 past it, which the check refuses.
fn check_quantum_followed(follow: bool) {
    let mut c = chart_on(
        Axis::Vertical,
        Range {
            warp: Warp::Log,
            t_lo: 0.125,
            ..RANGE
        },
    );
    if follow {
        c.set_quantum(0.25).expect("Δ_sync = 0.25");
    }
    let (s, u) = (0.214, 0.6173);
    let row = c.time_at(s, u);
    let (k, boundary) = c.boundary_at(s, u).expect("a boundary");
    assert_eq!(
        boundary,
        k as f64 * 0.25,
        "the boundary is off the key's grid"
    );
    assert!(boundary <= row && row - boundary < 0.25);
    assert!(
        c.range.t_lo >= 0.25,
        "the log window starts before the first boundary"
    );
}

#[test]
fn time_mode_follows_the_keys_delta_sync() {
    check_quantum_followed(true);
    rejects("a chart left on the default grid", || {
        check_quantum_followed(false)
    });
}

#[test]
fn time_mode_builder_offers_time_once() {
    let held = chart();
    let on_time = builder_offer(Some(&held), Axis::Vertical);
    let other = builder_offer(Some(&held), Axis::Horizontal);
    assert!(on_time.enabled);
    assert!(!other.enabled);
    assert_eq!(other.reason, Some(ONE_TIME_AXIS));
    assert_eq!(
        held.builder_row(),
        "range 0.5 – 13    warp linear    rows 1080"
    );
    assert!(held.store_text(1920, 1).starts_with("stored rows 1× ≈ "));
    // Control: with no time axis it is offered on both.
    assert!(builder_offer(None, Axis::Horizontal).enabled);
    // A second time axis is refused by the maths, from the home axis.
    let view = TimedPlane::untilted(mock_app().snapshot().sim.plane.clone(), HORIZON, 0.0)
        .and_then(|v| v.home_time_axis(Axis::Vertical))
        .expect("one time axis");
    assert!(view.home_time_axis(Axis::Horizontal).is_err());
    rejects("a second time axis", || {
        assert!(view.home_time_axis(Axis::Horizontal).is_ok());
    });
}

#[test]
fn time_mode_ticks_and_badge() {
    let c = chart();
    assert_eq!(c.badge(7.2), "Time axis · t 0.5–13 · playhead held at 7.20");
    // The ticks are the computed axes' round values, each at its own position along the window.
    let (values, _) = round_values(0.5, 13.0, 8);
    let ticks = c.ticks(8);
    assert_eq!(ticks.iter().map(|t| t.0).collect::<Vec<_>>(), values);
    for (v, x) in &ticks {
        assert!((0.5 + x * 12.5 - v).abs() < 1e-12);
    }
    assert_eq!(c.tick_unit(), "t (canonical)");
    // A log warp's ticks sit where the warp puts them.
    let log = chart_on(
        Axis::Vertical,
        Range {
            t_lo: 0.5,
            warp: Warp::Log,
            ..RANGE
        },
    );
    let ticks = log.ticks(6);
    assert!(!ticks.is_empty());
    for (v, x) in &ticks {
        assert!((0.5 * (13.0f64 / 0.5).powf(*x) - v).abs() < 1e-6 * v.abs().max(1.0));
    }
    // Control: the same values placed linearly are not at those positions.
    let linear_x = (ticks[1].0 - 0.5) / 12.5;
    assert!(
        (linear_x - ticks[1].1).abs() > 1e-3,
        "the control: linear placement is off"
    );
}

#[test]
fn time_mode_header_badge_is_drawn() {
    let (mut app, mut h) = fresh();
    app.enter_time_axis(chart());
    let names = super::support::frame_texts(&mut h, &mut app);
    let held = app.snapshot().render.playhead.t;
    let badge = format!("Time axis · t 0.5–13 · playhead held at {held:.2}");
    assert!(
        names.iter().any(|n| n.contains(&badge)),
        "badge in the header strip: {names:?}"
    );
    app.leave_time_axis();
    let names = super::support::frame_texts(&mut h, &mut app);
    assert!(
        !names.iter().any(|n| n.contains("Time axis ·")),
        "the control: gone on leaving"
    );
}

#[test]
fn time_mode_lock_holds_ic_and_time() {
    // The anchor is recorded at K and held: a pan or zoom of the time window moves neither its `t` nor its badge.
    let mut c = chart_on(
        Axis::Vertical,
        Range {
            t_lo: 2.0,
            t_hi: 8.0,
            rows: 50,
            ..RANGE
        },
    );
    c.lock_at([0.4, 0.5]).expect("lock");
    let text = c.lock_badge_held().expect("badge");
    let recorded = TimeLock::record(c.view(), [0.4, 0.5]).expect("record");
    assert_eq!(c.lock.expect("held").t.to_bits(), recorded.t.to_bits());
    assert!(
        text.starts_with("locked · IC ξ ") && text.ends_with(&format!(" · t {:.2}", recorded.t)),
        "{text}"
    );
    c.pan_time(1.0).expect("pan");
    c.zoom_time(1.0).expect("zoom");
    assert_eq!(c.lock_badge_held().as_deref(), Some(text.as_str()));
    // Control: recording again at the same pixel after the pan reads another time, so the held `t` is what keeps it.
    let again = TimeLock::record(c.view(), [0.4, 0.5]).expect("record");
    assert_ne!(again.t.to_bits(), recorded.t.to_bits());
    // On a log warp the anchor's `t` is the log row's, as the hover reads it, not the linear view's.
    let mut log = chart_on(
        Axis::Vertical,
        Range {
            warp: Warp::Log,
            ..RANGE
        },
    );
    log.lock_at([0.4, 0.5]).expect("lock");
    assert_eq!(
        log.lock.expect("held").t.to_bits(),
        log.time_at(0.4, 0.5).to_bits()
    );
    assert_ne!(
        log.lock.expect("held").t.to_bits(),
        log.view().time_at(0.4, 0.5).to_bits(),
        "the control: the linear view reads another time"
    );
    assert_eq!(
        TimeAxis::lock_badge_left("ξ 0.214", 7.2),
        "locked · IC ξ 0.214 · t dropped, playhead restored at 7.20"
    );

    // In the app: a lock at a pixel shows `(IC, t)` in the panel's anchor line, and leaving says `t` is dropped.
    let (mut app, mut h) = fresh();
    app.enter_time_axis(chart());
    let mut sim = app.snapshot().sim.clone();
    sim.lock.locked = true;
    app.set_field(engine::contract::set_field::SetField {
        edit: engine::contract::set_field::Edit::Sim(engine::contract::set_field::SimField::Lock(
            sim.lock.clone(),
        )),
        no_history: false,
    });
    app.manifold.lock_at = Some([0.4, 0.5]);
    frames(&mut h, &mut app, 4);
    let shown = app
        .manifold
        .time_lock_text
        .clone()
        .expect("a time lock text");
    assert!(
        shown.starts_with("locked · IC ξ ") && shown.contains(" · t "),
        "{shown}"
    );
    app.leave_time_axis();
    assert!(
        app.console()
            .iter()
            .any(|e| e.message.contains("t dropped, playhead restored at")),
        "leaving says the lock dropped its t"
    );
}

#[test]
fn time_mode_the_ic_readouts_follow_the_figure() {
    // A plain + zooms the IC plane; the held view follows it, so the hover's IC value changes with the zoom.
    let (mut app, mut h) = fresh();
    app.enter_time_axis(chart_on(Axis::Vertical, Range { rows: 50, ..RANGE }));
    app.view.focus.path = vec![crate::explore::FIGURE.to_owned()];
    app.view.focus.mode = engine::contract::view_ui::KeyMode::Interaction;
    frames(&mut h, &mut app, 2);
    let at = |app: &App<MockSide>| app.time_axis.as_ref().expect("held").ic_value(0.9, 0.5);
    let before = at(&app);
    press(&mut h, &mut app, Key::Plus, NONE);
    frames(&mut h, &mut app, 3);
    assert_ne!(at(&app), before, "the IC value follows the zoom");
    // Control: a held view that was not followed keeps its value.
    let stale = chart_on(Axis::Vertical, Range { rows: 50, ..RANGE });
    assert_eq!(stale.ic_value(0.9, 0.5), before);
}

#[test]
fn time_mode_the_builders_time_button_enters_and_leaves() {
    let (mut app, mut h) = fresh();
    app.open_window(
        &egui::Context::default(),
        engine::contract::view_ui::Window::ChartBuilder,
        None,
    );
    frames(&mut h, &mut app, 3);
    app.view.transport.playing = true;
    // The V axis's Time button: the time axis is entered there.
    app.windows.chart.time_click = Some(Axis::Vertical);
    frames(&mut h, &mut app, 2);
    let held = app.time_axis.as_ref().expect("entered");
    assert_eq!(held.time_on, Axis::Vertical);
    assert!(!app.view.transport.playing, "the transport stops on entry");
    let names = super::support::frame_texts(&mut h, &mut app);
    assert!(
        names.iter().any(|n| n == ONE_TIME_AXIS),
        "the other axis's Time is dimmed with its reason: {names:?}"
    );
    // On the other axis the click does nothing (it is dimmed).
    app.windows.chart.time_click = Some(Axis::Horizontal);
    frames(&mut h, &mut app, 2);
    assert_eq!(
        app.time_axis.as_ref().expect("held").time_on,
        Axis::Vertical
    );
    // Clicking the time axis's own button leaves.
    app.windows.chart.time_click = Some(Axis::Vertical);
    frames(&mut h, &mut app, 2);
    assert!(app.time_axis.is_none());
    // Control: with no click nothing enters.
    frames(&mut h, &mut app, 2);
    assert!(app.time_axis.is_none());
}

#[test]
fn time_mode_export_block_and_range_policy() {
    let log = chart_on(
        Axis::Vertical,
        Range {
            warp: Warp::Log,
            ..RANGE
        },
    );
    assert_eq!(
        log.export_block(),
        "range_policy: frozen, time_axis: { ic_axis: \"ξ\", t_lo: 0.5, t_hi: 13.0, warp: \"log\", rows: 1080 }"
    );
    assert_eq!(
        log.view().range_policy(RangePolicy::Frozen),
        Ok(RangePolicy::Frozen)
    );
    assert!(log.view().range_policy(RangePolicy::PerFrame).is_err());
    // Control: an IC-only view takes per-frame.
    let plain =
        TimedPlane::untilted(mock_app().snapshot().sim.plane.clone(), HORIZON, 0.0).expect("view");
    assert!(plain.range_policy(RangePolicy::PerFrame).is_ok());
}

#[test]
fn time_mode_keys_route_to_time_or_the_ic_axis() {
    let mut c = chart_on(
        Axis::Vertical,
        Range {
            t_lo: 2.0,
            t_hi: 8.0,
            ..RANGE
        },
    );
    assert_eq!(
        TimeAxis::zoom_route(NONE),
        crate::explore::time_mode::Route::Ic
    );
    let mut ctrl = NONE;
    ctrl.ctrl = true;
    assert_eq!(
        TimeAxis::zoom_route(ctrl),
        crate::explore::time_mode::Route::Time
    );
    let arrow = |direction| Adjust {
        scope: crate::explore::FIGURE,
        kind: StepKind::Pan,
        times: 1.0,
        direction,
    };
    let was = c.range;
    assert_eq!(
        c.take(&arrow(Direction::Left), false),
        Taken::Pass,
        "along the IC axis: the plane's"
    );
    assert_eq!(c.range, was);
    assert_eq!(c.take(&arrow(Direction::Up), false), Taken::Panned);
    assert!(
        c.range.t_lo > was.t_lo && c.range.t_hi > was.t_hi,
        "Up pans later"
    );
    assert!(
        (c.range.t_hi - c.range.t_lo - 6.0).abs() < 1e-12,
        "the span is kept"
    );
    // Down pans the other way.
    let down = Adjust {
        times: -1.0,
        ..arrow(Direction::Down)
    };
    assert_eq!(c.take(&down, false), Taken::Panned);
    assert!((c.range.t_lo - was.t_lo).abs() < 1e-12);
    // The compass's τ₂ is the time axis's: nothing, with the reason; τ₁ passes.
    let tilt = |direction| Adjust {
        scope: crate::explore::COMPASS_VIEW,
        kind: StepKind::Tilt,
        times: 1.0,
        direction,
    };
    assert_eq!(
        c.take(&tilt(Direction::Up), true),
        Taken::Refused(NOT_TILTABLE)
    );
    assert_eq!(c.take(&tilt(Direction::Right), true), Taken::Pass);
    assert_eq!(
        c.take(&tilt(Direction::Up), false),
        Taken::Pass,
        "the control: not in tilt mode"
    );
    assert_eq!(c.tilt(1), Ok(()));
}

#[test]
fn time_mode_ctrl_plus_zooms_time_not_the_plane() {
    let (mut app, mut h) = fresh();
    // Fewer rows than boundaries, so there is room to zoom in before the floor.
    app.enter_time_axis(chart_on(Axis::Vertical, Range { rows: 50, ..RANGE }));
    app.view.focus.path = vec![crate::explore::FIGURE.to_owned()];
    app.view.focus.mode = engine::contract::view_ui::KeyMode::Interaction;
    let plane0 = app.snapshot().sim.plane.clone();
    let span = |app: &App<MockSide>| {
        let r = app.time_axis.as_ref().expect("held").range;
        r.t_hi - r.t_lo
    };
    let before = span(&app);
    press(&mut h, &mut app, Key::Plus, NONE);
    frames(&mut h, &mut app, 3);
    assert_eq!(span(&app), before, "a plain + is the IC axis's, not time's");
    let plane = app.snapshot().sim.plane.clone();
    assert_ne!(plane, plane0, "and it zoomed the IC plane");
    let mut ctrl = NONE;
    ctrl.ctrl = true;
    ctrl.command = true;
    press(&mut h, &mut app, Key::Plus, ctrl);
    frames(&mut h, &mut app, 3);
    assert!(span(&app) < before, "Ctrl + zooms time in");
    assert_eq!(
        app.snapshot().sim.plane,
        plane,
        "and the plane did not move: Ctrl + is time's alone"
    );
    // A real ArrowUp along time pans it later (the keyboard's own sign), the plane still.
    let lo = app.time_axis.as_ref().expect("held").range.t_lo;
    press(&mut h, &mut app, Key::ArrowUp, NONE);
    frames(&mut h, &mut app, 3);
    assert!(
        app.time_axis.as_ref().expect("held").range.t_lo > lo,
        "ArrowUp pans time later"
    );
    assert_eq!(app.snapshot().sim.plane, plane, "and not the plane");
    // ArrowLeft is the IC axis's: the window stays.
    let lo = app.time_axis.as_ref().expect("held").range.t_lo;
    press(&mut h, &mut app, Key::ArrowLeft, NONE);
    frames(&mut h, &mut app, 3);
    assert_eq!(app.time_axis.as_ref().expect("held").range.t_lo, lo);
}

/// The undo depth the snapshot holds after one more frame.
fn depth(h: &mut Headless, app: &mut App<MockSide>) -> u32 {
    let _ = h.frame(app, Vec::new());
    app.snapshot().history.undo_depth
}

fn set_sim(app: &mut App<MockSide>, field: engine::contract::set_field::SimField) {
    app.set_field(engine::contract::set_field::SetField {
        edit: engine::contract::set_field::Edit::Sim(field),
        no_history: false,
    });
}

#[test]
fn time_mode_entering_is_one_undo_entry() {
    let (mut app, mut h) = fresh();
    let base = depth(&mut h, &mut app);
    app.enter_time_axis(chart_on(Axis::Vertical, Range { rows: 50, ..RANGE }));
    frames(&mut h, &mut app, 2);
    assert_eq!(depth(&mut h, &mut app), base + 1, "entry is one entry");
    assert!(
        app.snapshot().render.time_axis.is_some(),
        "held in the state"
    );
    // A zoom of the window is navigation: no entry, but the state follows it.
    app.view.focus.path = vec![crate::explore::FIGURE.to_owned()];
    app.view.focus.mode = engine::contract::view_ui::KeyMode::Interaction;
    let mut ctrl = NONE;
    ctrl.ctrl = true;
    ctrl.command = true;
    press(&mut h, &mut app, Key::Plus, ctrl);
    frames(&mut h, &mut app, 3);
    assert_eq!(depth(&mut h, &mut app), base + 1, "a window zoom adds none");
    let held = app.time_axis.as_ref().expect("held").spec();
    assert_eq!(app.snapshot().render.time_axis.as_ref(), Some(&held));
    // One undo leaves; one redo enters again.
    app.undo();
    frames(&mut h, &mut app, 3);
    assert!(app.time_axis.is_none(), "undo leaves the time axis");
    assert!(app.snapshot().render.time_axis.is_none());
    app.redo();
    frames(&mut h, &mut app, 3);
    assert!(app.time_axis.is_some(), "redo enters it again");
    assert!(!app.view.transport.playing);
    // Leaving is one entry too.
    app.leave_time_axis();
    frames(&mut h, &mut app, 2);
    assert_eq!(depth(&mut h, &mut app), base + 2);
    assert!(
        app.snapshot().render.time_axis.is_none(),
        "the control: a chart that left holds none"
    );
}

#[test]
fn time_mode_the_sequence_playhead_lane_is_dimmed() {
    let held = chart();
    let (name, standing) = crate::explore::time_mode::sequence_lane(Some(&held));
    assert_eq!(name, "Playhead");
    assert!(!standing.enabled);
    assert_eq!(standing.reason, Some(REASON_VERTICAL));
    // A keyframe's playhead policy is disabled and its stored value kept as it came.
    let (policy, stored) = crate::explore::time_mode::keyframe_playhead_policy(Some(&held), 7u8);
    assert!(!policy.enabled);
    assert_eq!(stored, 7);
    // Control: with no time axis the lane acts.
    assert!(crate::explore::time_mode::sequence_lane(None).1.enabled);
}

#[test]
fn time_mode_builders_time_buttons_are_scopes() {
    let (mut app, mut h) = fresh();
    app.open_window(
        &egui::Context::default(),
        engine::contract::view_ui::Window::ChartBuilder,
        None,
    );
    frames(&mut h, &mut app, 3);
    for id in ["cb_h_time", "cb_v_time"] {
        assert!(app.keyboard.place_of(id).is_some(), "{id} is placed");
    }
    // Enter on the V axis's Time acts as its click.
    let mut draft = crate::windows::chart_builder::Draft::default();
    let plane = app.snapshot().sim.plane.clone();
    crate::windows::chart_builder::activate("cb_v_time", &mut draft, &plane, &mut Vec::new());
    assert_eq!(draft.time_click, Some(Axis::Vertical));
    let mut other = crate::windows::chart_builder::Draft::default();
    crate::windows::chart_builder::activate("cb_v_normalise", &mut other, &plane, &mut Vec::new());
    assert_eq!(
        other.time_click, None,
        "the control: another id enters nothing"
    );
    // Enter on the dimmed one does nothing and says why.
    app.windows.chart.time_click = Some(Axis::Vertical);
    frames(&mut h, &mut app, 2);
    assert!(app.time_axis.is_some());
    app.windows.chart.time_click = Some(Axis::Horizontal);
    frames(&mut h, &mut app, 2);
    assert!(
        app.console().iter().any(|e| e.message == ONE_TIME_AXIS),
        "the dimmed one posts its reason"
    );
    assert_eq!(
        app.time_axis.as_ref().expect("held").time_on,
        Axis::Vertical
    );
}

#[test]
fn time_mode_arrows_on_the_scrubber_post_the_reason() {
    let drive = |held: bool| {
        let (mut app, mut h) = fresh();
        if held {
            app.enter_time_axis(chart());
        }
        app.view.focus.path = vec![TIME.to_owned(), crate::explore::time::SCRUBBER.to_owned()];
        app.view.focus.mode = engine::contract::view_ui::KeyMode::Interaction;
        frames(&mut h, &mut app, 2);
        let before = app.snapshot().render.playhead.t;
        press(&mut h, &mut app, Key::ArrowRight, NONE);
        press(&mut h, &mut app, Key::ArrowRight, NONE);
        frames(&mut h, &mut app, 3);
        (before, playhead(&mut h, &mut app), reasons(&app))
    };
    let (before, after, posted) = drive(true);
    assert_eq!(before, after, "← → step nothing");
    assert_eq!(
        posted, 1,
        "the reason is posted, once while it is the latest"
    );
    let (before, after, posted) = drive(false);
    assert!(after > before, "the control: out of the mode they step");
    assert_eq!(posted, 0);
}

#[test]
fn time_mode_header_strip_reads_the_range() {
    let (mut app, mut h) = fresh();
    app.enter_time_axis(chart());
    let names = super::support::frame_texts(&mut h, &mut app);
    assert!(
        names.iter().any(|n| n == "t 0.5–13 ▾"),
        "the strip's horizon item: {names:?}"
    );
    app.leave_time_axis();
    let names = super::support::frame_texts(&mut h, &mut app);
    assert!(
        !names.iter().any(|n| n == "t 0.5–13 ▾"),
        "the control: gone"
    );
}

#[test]
fn time_mode_the_lock_badge_after_leaving_says_t_is_dropped() {
    let (mut app, mut h) = fresh();
    app.enter_time_axis(chart());
    let mut lock = app.snapshot().sim.lock.clone();
    lock.locked = true;
    set_sim(&mut app, engine::contract::set_field::SimField::Lock(lock));
    app.manifold.lock_at = Some([0.4, 0.5]);
    frames(&mut h, &mut app, 4);
    app.leave_time_axis();
    frames(&mut h, &mut app, 3);
    let text = app.manifold.time_lock_text.clone().expect("a badge");
    assert!(text.contains("t dropped, playhead restored at"), "{text}");
    // Unlocking clears it.
    let mut lock = app.snapshot().sim.lock.clone();
    lock.locked = false;
    set_sim(&mut app, engine::contract::set_field::SimField::Lock(lock));
    frames(&mut h, &mut app, 4);
    assert_eq!(
        app.manifold.time_lock_text, None,
        "the control: gone unlocked"
    );
}

#[test]
fn time_mode_the_inspector_opens_at_the_pinned_row_time() {
    let open = |held: bool| {
        let (mut app, mut h) = fresh();
        if held {
            app.enter_time_axis(chart());
        }
        frames(&mut h, &mut app, 2);
        app.pin_at([0.2, 0.6]);
        app.open_window(
            &egui::Context::default(),
            engine::contract::view_ui::Window::Inspector,
            None,
        );
        let expect = app.time_axis.as_ref().and_then(|c| c.open_at(0.2, 0.6));
        (app.view.inspector.t_cursor, expect)
    };
    let (t, expect) = open(true);
    assert_eq!(Some(t), expect, "opens at the hovered row's boundary");
    assert!(t > 0.0);
    assert_eq!(open(false).0, 0.0, "the control: no time axis, the start");
}

#[test]
fn time_mode_follows_the_horizon() {
    let (mut app, mut h) = fresh();
    app.enter_time_axis(chart());
    frames(&mut h, &mut app, 2);
    let mut horizon = app.snapshot().sim.horizon.clone();
    horizon.t = 6.0;
    set_sim(
        &mut app,
        engine::contract::set_field::SimField::Horizon(horizon),
    );
    frames(&mut h, &mut app, 4);
    let held = app.time_axis.as_ref().expect("held");
    assert_eq!(held.horizon, 6.0);
    assert!(held.range.t_hi <= 6.0 && held.range.t_lo < held.range.t_hi);
    // Control: a chart that was not told keeps its range past the new top.
    assert_eq!(chart().range.t_hi, 13.0);
}

/// Whether `reason` sits beside `control` in `panel`: inside Time's panel, at or below the control's top, within six
/// control heights of its bottom (the scrubber row sits between), and nowhere on the `figure`.
fn beside(reason: egui::Rect, control: egui::Rect, panel: egui::Rect, figure: egui::Rect) -> bool {
    panel.contains_rect(reason)
        && !reason.intersects(figure)
        && reason.min.y >= control.min.y
        && reason.min.y - control.max.y < 6.0 * control.height()
}

#[test]
fn time_mode_the_reason_is_beside_the_control_and_never_over_the_figure() {
    let (mut app, mut h) = fresh();
    app.enter_time_axis(chart());
    frames(&mut h, &mut app, 2);
    let layout = crate::layout::Layout::new(h.screen(), crate::capture::PIXELS_PER_POINT);
    let names = super::support::names(&mut h, &mut app);
    let scale = h.pixels_per_point();
    let reason = names
        .iter()
        .find(|n| n.name == REASON_VERTICAL)
        .and_then(|n| n.rect)
        .map(|[x0, y0, x1, y1]| {
            egui::Rect::from_min_max(
                egui::pos2(x0 as f32 / scale, y0 as f32 / scale),
                egui::pos2(x1 as f32 / scale, y1 as f32 / scale),
            )
        })
        .expect("the reason is drawn");
    let control = app.keyboard.place_of(PLAY).expect("play drawn").rect;
    let panel = app.keyboard.place_of(TIME).expect("Time placed").rect;
    assert!(
        beside(reason, control, panel, layout.figure),
        "{reason:?} is not beside {control:?} in {panel:?}, clear of {:?}",
        layout.figure
    );
    // Controls: the reason drawn over the figure, or off in another panel, fails the same check.
    let over = egui::Rect::from_center_size(layout.figure.center(), reason.size());
    rejects("a reason over the figure", || {
        assert!(beside(over, control, panel, layout.figure));
    });
    let away = reason.translate(egui::vec2(0.0, 400.0));
    rejects("a reason far from its control", || {
        assert!(beside(away, control, panel, layout.figure));
    });
}

#[test]
fn time_mode_the_hover_line_is_drawn_over_the_label() {
    // The hover readout's first line is the time axis's, then the usual label.
    let (mut app, mut h) = fresh();
    app.enter_time_axis(chart());
    frames(&mut h, &mut app, 2);
    let layout = crate::layout::Layout::new(h.screen(), crate::capture::PIXELS_PER_POINT);
    let at = layout.field.center();
    let held = super::support::hovered_texts(&mut h, &mut app, at);
    assert!(
        held.iter().any(|t| t.contains("t = ")),
        "the hover line reads t: {held:?}"
    );
    // Control: out of the mode the label has no such line.
    let (mut free, mut h) = fresh();
    let at = crate::layout::Layout::new(h.screen(), crate::capture::PIXELS_PER_POINT)
        .field
        .center();
    let plain = super::support::hovered_texts(&mut h, &mut free, at);
    assert!(!plain.iter().any(|t| t.contains("t = ")), "{plain:?}");
}
