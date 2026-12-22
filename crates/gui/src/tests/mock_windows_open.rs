//! `mock_windows_open` (REQ-GUI-174, REQ-GUI-126; render_gui_spec §G5, §G7, §G8, §G12): on the mock, each window opens
//! from its top-bar or menu entry, takes the focus on its first section's first element in navigation mode, and is
//! drawn inside its rect, never over the figure; the Chart builder's two previews are square; a raised error opens the
//! console without moving the focus; and each window's content is the mock's plausible data under the contract's
//! names. Each check also runs on an input it must reject (R-176, through `rejects`; gui takes no dependency on
//! validation, R-187).

use eframe::egui::{self, Event, Key, Modifiers};
use engine::contract::log::{LogEntry, Severity, Source};
use engine::contract::profile;
use engine::contract::view_ui::{KeyMode, Window};

use super::support::{
    click, click_scope, focus, frame_texts, headless, keys_on, mock_app, names, press, rejects,
    state,
};
use crate::app::App;
use crate::capture::{footer_point, PIXELS_PER_POINT};
use crate::explore::trace_draw::Look;
use crate::headless::Headless;
use crate::keyboard::keymap::Direction;
use crate::keyboard::scopes::{Adjust, StepKind};
use crate::layout::Layout;
use crate::mock::profile as canned;
use crate::side::{EngineSide, MockSide};
use crate::windows::{
    self, chart_builder, console, display, export, inspector, profiler, run, Entry, REGISTRY,
};

/// Eight frames: egui lays a new window out in a sizing pass first, and a window that grows grows over frames.
fn settle(h: &mut Headless, app: &mut App<MockSide>) {
    for _ in 0..8 {
        let _ = h.frame(app, Vec::new());
    }
}

/// The look the app draws the Inspector's paths in.
fn look_of(app: &App<MockSide>) -> Look<'_> {
    Look {
        trace: &app.trace_style.trace,
        library: &app.lines.library,
    }
}

/// A fresh app and its first frame.
fn fresh() -> (App<MockSide>, Headless) {
    let mut app = mock_app();
    let mut h = headless();
    let _ = h.frame(&mut app, Vec::new());
    (app, h)
}

fn layout(h: &Headless) -> Layout {
    Layout::new(h.screen(), PIXELS_PER_POINT)
}

/// A rect in points as pixels `[x0, y0, x1, y1]`.
fn px(r: egui::Rect) -> [f64; 4] {
    let p = f64::from(PIXELS_PER_POINT);
    [r.min.x, r.min.y, r.max.x, r.max.y].map(|v| f64::from(v) * p)
}

/// Asserts that `entry`'s window, and it alone, is open, focused on its landing in navigation mode, its title drawn
/// inside its rect, which is clear of the figure.
fn check_open(app: &mut App<MockSide>, h: &mut Headless, entry: &Entry) {
    for e in REGISTRY {
        assert_eq!(
            app.is_open(e.window),
            e.window == entry.window,
            "{:?} open",
            e.window
        );
    }
    let landing = app.keyboard.tree(app.view.mode).window_landing(entry.scope);
    assert_eq!(
        app.view.focus.path, landing,
        "the focus on {:?}'s landing",
        entry.window
    );
    assert_eq!(app.view.focus.mode, KeyMode::Navigation);
    let l = layout(h);
    let rect = windows::rect(entry.window, &l);
    assert!(
        !rect.intersects(l.figure.shrink(0.5)),
        "{:?}'s rect over the figure",
        entry.window
    );
    let all = names(h, app);
    let f = px(l.figure);
    for n in &all {
        if let Some(r) = n.rect {
            let over = r[0] < f[2] && f[0] < r[2] && r[1] < f[3] && f[1] < r[3];
            assert!(!over, "`{}` at {r:?} over the figure {f:?}", n.name);
        }
    }
    let title = all
        .iter()
        .find(|n| n.name == entry.title)
        .unwrap_or_else(|| panic!("no title `{}` drawn", entry.title));
    let (r, w) = (title.rect.expect("a titled rect"), px(rect));
    assert!(
        r[0] >= w[0] - 1.0 && r[1] >= w[1] - 1.0 && r[2] <= w[2] + 1.0 && r[3] <= w[3] + 1.0,
        "`{}` at {r:?} outside its rect {w:?}",
        entry.title
    );
}

/// The registry's entry after `entry`, wrapping: the control's wrong window.
fn next(entry: &Entry) -> &'static Entry {
    let i = REGISTRY.iter().position(|e| e == entry).unwrap();
    &REGISTRY[(i + 1) % REGISTRY.len()]
}

#[test]
fn mock_windows_open_each_from_its_windows_menu_entry() {
    assert_eq!(REGISTRY.len(), 9, "one registry of nine");
    for entry in &REGISTRY {
        let (mut app, mut h) = fresh();
        click(&mut h, &mut app, "Windows");
        click(&mut h, &mut app, entry.name);
        settle(&mut h, &mut app);
        check_open(&mut app, &mut h, entry);
        rejects("another window's entry", || {
            check_open(&mut app, &mut h, next(entry))
        });
    }
}

#[test]
fn mock_windows_open_from_the_top_bar_the_panels_and_the_footer() {
    let openers = [
        ("Run…", Window::Run),
        ("Profiler…", Window::Profiler),
        ("Export…", Window::Export),
        ("Chart builder…", Window::ChartBuilder),
    ];
    for (name, window) in openers {
        let (mut app, mut h) = fresh();
        click(&mut h, &mut app, name);
        settle(&mut h, &mut app);
        check_open(&mut app, &mut h, windows::entry(window));
    }
    // The footer opens the console (§G12).
    let (mut app, mut h) = fresh();
    let at = footer_point(layout(&h).footer);
    for events in crate::capture::click(at) {
        let _ = h.frame(&mut app, events);
    }
    settle(&mut h, &mut app);
    check_open(&mut app, &mut h, windows::entry(Window::Console));
    // IC Inspector…'s click opens the Inspector; off the figure, no orbit is shown, and it opens on none.
    let (mut app, mut h) = fresh();
    click(&mut h, &mut app, "IC Inspector…");
    settle(&mut h, &mut app);
    check_open(&mut app, &mut h, windows::entry(Window::Inspector));
    assert_eq!(app.windows.inspector.sample, None);
    // Its Enter, the pointer on the figure, opens it on the orbit the Trajectory panel shows.
    let (mut app, mut h) = fresh();
    let centre = layout(&h).figure.center();
    let _ = h.frame(&mut app, vec![Event::PointerMoved(centre)]);
    settle(&mut h, &mut app);
    let shown = app.snapshot().sample.clone().expect("a hovered sample");
    app.view.focus.path = app
        .keyboard
        .tree(app.view.mode)
        .path_to(crate::explore::trajectory::INSPECTOR);
    keys_on(&mut h, &mut app);
    press(&mut h, &mut app, Key::Enter, Modifiers::NONE);
    settle(&mut h, &mut app);
    check_open(&mut app, &mut h, windows::entry(Window::Inspector));
    assert_eq!(
        app.windows.inspector.sample.as_ref(),
        Some(&shown),
        "seeded from the orbit shown"
    );
    rejects("the Run window", || {
        check_open(&mut app, &mut h, windows::entry(Window::Run))
    });
}

#[test]
fn mock_windows_open_the_chart_builders_previews_share_a_row() {
    let (mut app, mut h) = fresh();
    click(&mut h, &mut app, "Chart builder…");
    settle(&mut h, &mut app);
    let previews = app.windows.chart.previews.expect("both previews drawn");
    let square = |r: egui::Rect| {
        assert!(r.width() > 0.0, "a preview of no size");
        assert!((r.width() - r.height()).abs() < 0.01, "{r:?} not square");
    };
    // The domain is the chart's own square; the quick render keeps the figure's aspect, fitted in a square cell
    // (`preview_aspect` measures it in other window shapes).
    square(previews[0]);
    let figure = layout(&h).figure;
    assert!(
        (previews[1].width() - previews[1].height() * figure.width() / figure.height()).abs() < 0.5,
        "{previews:?} against {figure:?}"
    );
    assert!(!previews[0].intersects(previews[1]), "the previews overlap");
    // Side by side, an item's spacing apart at the cell's edge, the render at the cell's top.
    let spacing = egui::Context::default()
        .global_style()
        .spacing
        .item_spacing
        .x;
    assert_eq!(previews[0].min.y, previews[1].min.y);
    // The render is centred in the cell of the domain's size, an item's spacing from the domain.
    let cell_centre = previews[0].max.x + spacing + previews[0].width() / 2.0;
    assert!(
        (previews[1].center().x - cell_centre).abs() < 0.01,
        "{previews:?}"
    );
    let window = windows::rect(Window::ChartBuilder, &layout(&h));
    assert!(
        previews[0].width() > window.width() / 3.0,
        "{previews:?} in {window:?}"
    );
    rejects("a preview wider than tall", || {
        square(egui::Rect::from_min_size(
            egui::pos2(0.0, 0.0),
            egui::vec2(10.0, 9.9),
        ))
    });
}

/// The focus after an error is raised with the focus on the Manifold view, and whether the console opened.
fn error_raised() -> (Vec<String>, KeyMode, bool) {
    let (mut app, mut h) = fresh();
    press(&mut h, &mut app, Key::Tab, Modifiers::NONE);
    press(&mut h, &mut app, Key::Tab, Modifiers::NONE);
    app.side().engine().raise_error();
    settle(&mut h, &mut app);
    let path = focus(&app).iter().map(|s| (*s).to_owned()).collect();
    (path, app.view.focus.mode, app.is_open(Window::Console))
}

fn check_error_raised(got: &(Vec<String>, KeyMode, bool)) {
    assert!(got.2, "a raised error did not open the console");
    assert_eq!(got.0, ["manifold_view"], "the focus moved");
    assert_eq!(got.1, KeyMode::Navigation);
}

#[test]
fn mock_windows_open_a_raised_error_opens_the_console_without_the_focus() {
    let got = error_raised();
    check_error_raised(&got);
    rejects("a console that took the focus", || {
        check_error_raised(&(
            vec!["win_console".into(), "cs_filters".into(), "cs_all".into()],
            KeyMode::Navigation,
            true,
        ))
    });
    rejects("an error that left the console shut", || {
        check_error_raised(&(got.0.clone(), got.1, false))
    });
    // A warning opens nothing.
    let (mut app, mut h) = fresh();
    app.side().engine().raise_warning();
    settle(&mut h, &mut app);
    assert!(
        !app.is_open(Window::Console),
        "a warning opened the console"
    );
}

// --- Each window's content -------------------------------------------------------------------------------------------

/// The names drawn with `window` open.
fn drawn(window: Window, set: impl FnOnce(&mut App<MockSide>)) -> Vec<String> {
    let (mut app, mut h) = fresh();
    let ctx = h.ctx.clone();
    app.open_window(&ctx, window, None);
    set(&mut app);
    settle(&mut h, &mut app);
    frame_texts(&mut h, &mut app)
}

fn has(names: &[String], want: &str) -> bool {
    names.iter().any(|n| n.contains(want))
}

fn check_has(names: &[String], wants: &[&str], what: &str) {
    for want in wants {
        assert!(has(names, want), "{what}: no `{want}` in {names:?}");
    }
}

#[test]
fn mock_windows_open_run_names_the_contracts_fields_and_no_tolerance() {
    let names = drawn(Window::Run, |_| {});
    let wants: Vec<&str> = run::FIELDS
        .iter()
        .map(|f| f.name)
        .chain([
            "T_horizon",
            run::CEILING.name,
            "Closure",
            "Recompute",
            "Cancel",
            "64",
        ])
        .collect();
    check_has(&names, &wants, "Run");
    let tolerance = |names: &[String]| {
        assert!(
            !names.iter().any(|n| n.to_lowercase().contains("tolerance")),
            "a tolerance field"
        )
    };
    tolerance(&names);
    rejects("a window with a tolerance field", || {
        tolerance(&["tolerance".to_owned()])
    });
}

#[test]
fn mock_windows_open_profiler_tabs_read_the_canned_trace() {
    let tabs: [(&str, &str); 6] = [
        ("pf_timeline", "Where the frame goes"),
        ("pf_flame", "Flame · main thread"),
        ("pf_gpu", "readback"),
        ("pf_memory", canned::LEAK),
        ("pf_counters", "quads_computed"),
        ("pf_arbiter", profiler::ARBITER[0]),
    ];
    let mut seen = Vec::new();
    for (i, (id, want)) in tabs.iter().enumerate() {
        assert_eq!(profiler::TAB_IDS[i].0, *id);
        let names = drawn(Window::Profiler, |app| app.windows.profiler.tab = i);
        check_has(&names, &[want, "worst"], id);
        seen.push(names);
    }
    // The histogram under the stacked bars, with its cap and its note (gui review 5529720235, finding 3).
    check_has(
        &seen[0],
        &[
            "▾ Substeps per pixel · cap at N_max 64",
            profiler::HISTOGRAM_NOTE,
        ],
        "Timeline",
    );
    rejects("the Timeline tab read as the Memory tab", || {
        check_has(&seen[0], &[canned::LEAK], "Timeline")
    });
}

#[test]
fn mock_windows_open_the_canned_trace_is_schema_v1_and_round_trips() {
    let trace = canned::trace();
    assert!(trace.session.is_complete());
    assert_eq!(trace.frames.len() as u64, canned::FRAMES);
    let mut bytes = Vec::new();
    profile::write(&trace, &mut bytes).expect("written");
    let back = profile::read(bytes.as_slice()).expect("read back");
    assert_eq!(back, trace);
    // The slow frame is the worst; every frame's stages sum to its time.
    let line = profiler::stats_line(&trace.frames);
    assert!(
        line.contains(&format!("(frame {})", canned::SLOW_FRAME)),
        "{line}"
    );
    for f in &trace.frames {
        let sum: f64 = engine::contract::profile::Stage::ALL
            .iter()
            .map(|s| profiler::stage_ms(f, *s))
            .sum();
        assert!((sum - f.frame_ms).abs() < 1e-9, "frame {}", f.frame);
    }
    // The GPU pool grows by a buffer type: the leak.
    let gpu = |f: &profile::FrameRecord| f.live_memory.gpu.by_kind[0].count;
    assert!(gpu(&trace.frames[trace.frames.len() - 1]) > gpu(&trace.frames[0]));
    rejects("a trace with no frames", || {
        assert!(profiler::stats_line(&[]).contains("(frame"))
    });
}

#[test]
fn mock_windows_open_profiler_stage_ms_and_stats_boundaries() {
    let mut f = canned::frame(1);
    f.stage_ms.present = None;
    assert_eq!(profiler::stage_ms(&f, profile::Stage::Present), 0.0);
    assert_eq!(
        profiler::stage_ms(&f, profile::Stage::Integrate),
        f.stage_ms.integrate
    );
    assert_eq!(
        profiler::stage_ms(&f, profile::Stage::Reduce),
        f.stage_ms.reduce
    );
    assert_eq!(
        profiler::stage_ms(&f, profile::Stage::Colour),
        f.stage_ms.colour
    );
    assert_eq!(
        profiler::stage_ms(&f, profile::Stage::Upload),
        f.stage_ms.upload
    );
    assert_eq!(
        profiler::stats_line(&[]),
        "frame — ms · p50 — · p95 — · p99 — · worst —"
    );
    let line = profiler::stats_line(&[canned::frame(SLOW), canned::frame(2)]);
    assert!(
        line.starts_with(&format!("frame {:.1} ms", canned::frame(2).frame_ms)),
        "{line}"
    );
    assert!(line.ends_with(&format!("(frame {SLOW})")), "{line}");
    rejects("the first frame read as the last", || {
        assert!(line.starts_with(&format!("frame {:.1} ms", canned::frame(SLOW).frame_ms)))
    });
}

const SLOW: u64 = canned::SLOW_FRAME;

#[test]
fn mock_windows_open_profiler_controls() {
    let mut s = profiler::State::default();
    assert_eq!((s.tab, s.live, s.note), (0, true, None));
    for (i, (id, _)) in profiler::TAB_IDS.iter().enumerate() {
        profiler::activate(id, &mut s);
        assert_eq!(s.tab, i);
    }
    profiler::activate(profiler::PAUSE, &mut s);
    assert!(!s.live);
    profiler::activate(profiler::LIVE, &mut s);
    assert!(s.live);
    profiler::activate("elsewhere", &mut s);
    assert_eq!(s.note, None);
    profiler::activate(profiler::CAPTURE, &mut s);
    assert_eq!(s.note, Some(profiler::NO_FILE));
    for (id, _) in profiler::FILE_TOOLS {
        let mut s = profiler::State::default();
        profiler::activate(id, &mut s);
        assert_eq!(s.note, Some(profiler::NO_FILE), "{id}");
    }
    rejects("a tool that says nothing", || {
        let mut s = profiler::State::default();
        profiler::activate(profiler::LOGGING, &mut s);
        assert_eq!(s.note, Some(profiler::NO_FILE));
    });
}

#[test]
fn mock_windows_open_export_display_chart_builder_and_inspector_draw_their_content() {
    let export = drawn(Window::Export, |_| {});
    // The image's size: the figure's, in pixels, twice over by default.
    let figure = layout(&headless()).figure;
    let px = |v: f32| (v * PIXELS_PER_POINT).round() as u32 * 2;
    let size = format!("{} × {} (2×)", px(figure.width()), px(figure.height()));
    check_has(&export, &[&size], "Export's size");
    check_has(
        &export,
        &[
            export::PRESENT_LABEL,
            "pxpack",
            "share link",
            export::LINK_PREFIX,
            "Copy snapshot (JSON)",
        ],
        "Export",
    );
    let display = drawn(Window::Display, |_| {});
    check_has(&display, &display::ORDER, "Display");
    let chart = drawn(Window::ChartBuilder, |_| {});
    check_has(
        &chart,
        &["boundary", "forbidden in view", "Revert", "Apply"],
        "Chart builder",
    );
    let inspector = drawn(Window::Inspector, |_| {});
    check_has(
        &inspector,
        &["Inspect", "Create & locate", inspector::NO_IC],
        "Inspector",
    );
    rejects("Display's stages in Export", || {
        check_has(&export, &display::ORDER, "Export")
    });
}

// --- Run ------------------------------------------------------------------------------------------------------------

fn adjust(scope: &'static str, kind: StepKind, times: f64) -> Adjust {
    Adjust {
        scope,
        kind,
        times,
        direction: if times > 0.0 {
            Direction::Up
        } else {
            Direction::Down
        },
    }
}

#[test]
fn mock_windows_open_run_draft_and_its_controls() {
    let d = run::Draft::default();
    assert_eq!(d.t_horizon, run::T_DEFAULT);
    assert_eq!(d.text.len(), run::FIELDS.len() + 1);
    assert_eq!(d.text[0], "64");
    assert_eq!(d.text[8], "0.4");
    assert!(
        d.text[run::FIELDS.len()].is_empty(),
        "the ceiling has no default: empty, its hint —"
    );
    let mut d = run::Draft::default();
    let horizon = engine::contract::sim_config::Horizon::at(run::T_DEFAULT);
    let mut edits = Vec::new();
    for (id, check) in [
        (run::AARSETH, run::Regularisation::AarsethZare),
        (run::HEGGIE, run::Regularisation::Heggie),
    ] {
        run::activate(id, &mut d, &horizon, &mut edits);
        assert_eq!(d.occupant.regularisation, check);
    }
    for (id, check, _) in run::STEPPERS {
        run::activate(id, &mut d, &horizon, &mut edits);
        assert_eq!(d.occupant.stepper, check);
    }
    for (id, check, _) in run::ESCAPE_RULES {
        run::activate(id, &mut d, &horizon, &mut edits);
        assert_eq!(d.escape.rule, check);
    }
    run::activate(run::STOP_ON_ESCAPE, &mut d, &horizon, &mut edits);
    assert!(d.escape.stop_on_escape);
    run::activate(run::QUALITY_CUSTOM, &mut d, &horizon, &mut edits);
    assert_eq!(d.quality.mode, crate::windows::quality::Mode::Custom);
    run::activate(run::QUALITY_AUTO, &mut d, &horizon, &mut edits);
    assert_eq!(d.quality.mode, crate::windows::quality::Mode::Auto);
    run::activate(run::RECOMPUTE, &mut d, &horizon, &mut edits);
    assert_eq!(d.progress, Some(0.0));
    run::activate(run::CANCEL, &mut d, &horizon, &mut edits);
    assert_eq!(d.progress, None);
    let before = d.clone();
    run::activate("elsewhere", &mut d, &horizon, &mut edits);
    assert_eq!(d, before);
    assert!(
        edits.iter().all(|e| matches!(
            e.edit,
            engine::contract::set_field::Edit::Sim(
                engine::contract::set_field::SimField::Escape(_)
                    | engine::contract::set_field::SimField::Integrator(_)
            )
        )),
        "the draft's T unchanged: only the escape group and the occupant are sent"
    );
    rejects("Cancel that keeps the progress", || {
        let mut d = run::Draft::default();
        run::activate(run::RECOMPUTE, &mut d, &horizon, &mut Vec::new());
        assert_eq!(d.progress, None)
    });
}

#[test]
fn mock_windows_open_run_t_horizon_steps_in_its_range() {
    let mut d = run::Draft::default();
    let (lo, hi) = run::t_range(&d);
    assert_eq!((lo, hi), (0.4, 200.0));
    run::adjust(&adjust(run::T_HORIZON, StepKind::Bounded, 1.0), &mut d);
    assert!(
        (d.t_horizon - (run::T_DEFAULT + 0.01 * (hi - lo))).abs() < 1e-9,
        "{}",
        d.t_horizon
    );
    // At the bottom of the range ↓ stays; at the top ↑ stays.
    let mut d = run::Draft {
        t_horizon: lo,
        ..Default::default()
    };
    run::adjust(&adjust(run::T_HORIZON, StepKind::Bounded, -1.0), &mut d);
    assert_eq!(d.t_horizon, lo);
    for _ in 0..20 {
        run::adjust(&adjust(run::T_HORIZON, StepKind::Bounded, 10.0), &mut d);
    }
    assert_eq!(d.t_horizon, hi);
    // Another scope, or another kind of step, moves nothing.
    let mut d = run::Draft::default();
    run::adjust(&adjust(run::RECOMPUTE, StepKind::Bounded, 1.0), &mut d);
    run::adjust(&adjust(run::T_HORIZON, StepKind::Angle, 1.0), &mut d);
    assert_eq!(d.t_horizon, run::T_DEFAULT);
}

// --- Export & share --------------------------------------------------------------------------------------------------

#[test]
fn mock_windows_open_export_controls() {
    let (sim, render) = state(0.0);
    let sidecar =
        crate::share::Sidecar::of(&sim, &render, engine::contract::view_ui::F3Fill::Extend);
    let mut s = export::State::default();
    assert_eq!(export::MULTIPLES[s.multiple], 2, "2× by default");
    assert!(s.pxpack && !s.wgsl);
    for want in [2, 0, 1] {
        assert_eq!(export::activate(export::SIZE, &mut s, &sidecar), None);
        assert_eq!(s.multiple, want);
    }
    export::activate(export::PXPACK, &mut s, &sidecar);
    export::activate(export::WGSL, &mut s, &sidecar);
    assert!(!s.pxpack && s.wgsl);
    // The file controls ask the app for the file the field names, each with its own extension.
    let mut s = export::State {
        path: "out/view.txt".to_owned(),
        ..Default::default()
    };
    assert_eq!(
        export::activate(export::SAVE_PNG, &mut s, &sidecar),
        Some(export::Act::SavePng {
            path: "out/view.png".into(),
            multiple: 2,
            pxpack: true,
            wgsl: false,
        })
    );
    assert_eq!(
        export::activate(export::SAVE_SNAPSHOT, &mut s, &sidecar),
        Some(export::Act::SaveSnapshot("out/view.json".into()))
    );
    assert_eq!(
        export::activate(export::LOAD, &mut s, &sidecar),
        Some(export::Act::Load("out/view.txt".to_owned()))
    );
    let json = export::snapshot_json(&sidecar).unwrap();
    assert!(
        json.starts_with("{\"build\":{")
            && json.contains(",\"f3_fill\":\"extend\",\"march\":\"")
            && json.contains("\",\"render\":{")
            && json.contains(",\"sim\":{"),
        "{json}"
    );
    let parsed: serde_json::Value = serde_json::from_str(&json).expect("valid JSON");
    assert!(parsed.get("render").is_some() && parsed.get("sim").is_some());
    assert_eq!(
        export::activate(export::COPY_SNAPSHOT, &mut s, &sidecar),
        Some(export::Act::Copy(json.clone()))
    );
    // The share link carries the snapshot JSON, the canonical serialisation, percent-encoded.
    let link = export::share_link(&sidecar).unwrap();
    assert!(link.starts_with(export::LINK_PREFIX), "{link}");
    let query = &link[export::LINK_PREFIX.len()..];
    assert!(
        query
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-._~%".contains(&b)),
        "{query}"
    );
    assert_eq!(export::link_snapshot(&link).as_deref(), Some(json.as_str()));
    assert!(query.starts_with("%7B%22build%22%3A%7B"), "{query}");
    assert_eq!(export::link_snapshot("principia://view?v=1&z0=0.1"), None);
    assert_eq!(
        export::link_snapshot(&format!("{}%ZZ", export::LINK_PREFIX)),
        None
    );
    assert_eq!(
        export::link_snapshot(&format!("{}%E2%82", export::LINK_PREFIX)),
        None
    );
    assert_eq!(
        export::link_snapshot(&format!("{}%4", export::LINK_PREFIX)),
        None
    );
    assert_eq!(
        export::link_snapshot(&format!("{}a%20b~", export::LINK_PREFIX)).as_deref(),
        Some("a b~")
    );
    // The window shows the head and the length; a short link whole.
    let shown = export::link_shown(&link);
    assert_eq!(
        shown,
        format!(
            "{}… ({} characters)",
            &link[..export::LINK_SHOWN],
            link.len()
        )
    );
    let short = "x".repeat(export::LINK_SHOWN);
    assert_eq!(export::link_shown(&short), short);
    let long = "x".repeat(export::LINK_SHOWN + 1);
    assert_eq!(
        export::link_shown(&long),
        format!("{short}… ({} characters)", export::LINK_SHOWN + 1)
    );
    rejects("a z₀-only link", || {
        assert!(export::link_snapshot("principia://view?v=1&z0=0.1,0.2").is_some())
    });
    assert_eq!(
        export::activate(export::COPY_LINK, &mut s, &sidecar),
        Some(export::Act::Copy(link))
    );
    assert_eq!(
        export::activate(export::PRESENT, &mut s, &sidecar),
        Some(export::Act::Present)
    );
    let before = s.clone();
    assert_eq!(export::activate("elsewhere", &mut s, &sidecar), None);
    assert_eq!(s, before);
    assert_eq!(export::image_size([640, 480], 2), [1280, 960]);
    rejects("an image the view's size", || {
        assert_eq!(export::image_size([640, 480], 2), [640, 480])
    });
}

/// Present mode: every chrome hidden; Esc returns, the focus on Present, navigating.
#[test]
fn mock_windows_open_present_mode_hides_the_chrome_and_esc_returns() {
    let (mut app, mut h) = fresh();
    let ctx = h.ctx.clone();
    app.open_window(&ctx, Window::Export, None);
    settle(&mut h, &mut app);
    click(&mut h, &mut app, export::PRESENT_LABEL);
    assert!(app.present, "Present entered present mode");
    let hidden = frame_texts(&mut h, &mut app);
    assert!(
        hidden.is_empty(),
        "chrome drawn in present mode: {hidden:?}"
    );
    press(&mut h, &mut app, Key::Escape, Modifiers::NONE);
    assert!(!app.present);
    assert_eq!(
        focus(&app),
        app.keyboard.tree(app.view.mode).path_to(export::PRESENT)
    );
    assert_eq!(app.view.focus.mode, KeyMode::Navigation);
    let back = frame_texts(&mut h, &mut app);
    assert!(has(&back, export::TITLE), "Export & share back: {back:?}");
    rejects("chrome in present mode", || assert!(back.is_empty()));
}

// --- Display ---------------------------------------------------------------------------------------------------------

#[test]
fn mock_windows_open_display_controls() {
    let mut s = display::State::default();
    assert!(!s.print && s.gamut_clamp && s.scale == 0 && s.simulation == 0 && !s.crosshair);
    for (i, (id, _)) in display::PRINT_MODES.iter().enumerate() {
        display::activate(id, &mut s);
        assert_eq!(s.print, i == 1, "{id}");
    }
    for (i, (id, _)) in display::SCALES.iter().enumerate() {
        display::activate(id, &mut s);
        assert_eq!(s.scale, i, "{id}");
    }
    for (i, (id, _)) in display::SIMULATIONS.iter().enumerate() {
        display::activate(id, &mut s);
        assert_eq!(s.simulation, i, "{id}");
    }
    display::activate(display::CLAMP, &mut s);
    assert!(!s.gamut_clamp);
    display::activate(display::CROSSHAIR, &mut s);
    assert!(s.crosshair);
    let before = s;
    display::activate("elsewhere", &mut s);
    assert_eq!(s, before);
    rejects("a click that changes nothing", || {
        let mut t = display::State::default();
        display::activate(display::CLAMP, &mut t);
        assert_eq!(t, display::State::default());
    });
}

#[test]
fn mock_windows_open_display_draws_the_last_stages_and_only_the_crosshair() {
    let display = drawn(Window::Display, |_| {});
    check_has(
        &display,
        &[
            "Print",
            "Plain",
            "Display scale",
            "Gamut clamp",
            "Colour-vision simulation",
            "cursor crosshair",
        ],
        "Display",
    );
    for gone in [
        "grid",
        "class edges",
        "t_end contours",
        "watercolour & pencil",
    ] {
        assert!(
            !display.iter().any(|t| t == gone),
            "{gone} is not Display's"
        );
    }
    rejects("a grid toggle in Display", || {
        check_has(&display, &["grid"], "Display")
    });
}

const STAGE_WORDS: [&str; 4] = ["Display scale", "Gamut clamp", "Colour-vision", "Print"];

#[test]
fn mock_windows_open_no_display_bar_on_explore_or_stain() {
    use engine::contract::view_ui::Mode;
    for mode in [Mode::Explore, Mode::Stain] {
        let (mut app, mut h) = fresh();
        app.view.mode = mode;
        settle(&mut h, &mut app);
        let names = frame_texts(&mut h, &mut app);
        for word in STAGE_WORDS {
            assert!(!has(&names, word), "{mode:?}: a display bar shows `{word}`");
        }
    }
    rejects("a window that is open showing the stages", || {
        let open = drawn(Window::Display, |_| {});
        for word in STAGE_WORDS {
            assert!(!has(&open, word));
        }
    });
}

// --- Chart builder ---------------------------------------------------------------------------------------------------

/// The chart `(z_μ1, α)` with `α` spanning `[0.25, 3.0]` against its domain `[0, π/2]`: `α(t) = 0.25 + 2.75 t` leaves
/// its domain above `t = 0.4803` and below `t = −0.0909`, so the chart forbids part of the square.
pub(super) fn beyond_domain() -> engine::chart_preview::Draft {
    use engine::chart_preview::{Axis, Draft};
    let mut mu = [0.0; engine::contract::sim_config::LATENT_DIM];
    mu[6] = 1.0;
    Draft {
        axes: [
            Axis::Latent(mu),
            Axis::Physical {
                quantity: "α".into(),
                range: [0.25, 3.0],
            },
        ],
        // Linear: a warped axis keeps to where its quantity exists, and this chart leaves it by design.
        composition: engine::chart_preview::Composition {
            warps: [
                engine::chart_preview::Warp::Feasibility,
                engine::chart_preview::Warp::Linear,
            ],
            ..Default::default()
        },
        z0: crate::defaults::Z0,
    }
}

/// Whether the chart `(z_μ1, α)` of [`beyond_domain`] forbids chart height `t`, from `α`'s domain alone.
pub(super) fn beyond_domain_forbids(t: f64) -> bool {
    let alpha = 0.25 + 2.75 * t;
    !(0.0..=std::f64::consts::FRAC_PI_2).contains(&alpha)
}

#[test]
fn mock_windows_open_chart_builder_domain_and_share() {
    use chart_builder::domain_preview::{Preview, SHARE_GRID};
    // The share is the rows of the view whose α leaves its domain, counted here from the domain alone.
    let preview = Preview::of(&beyond_domain(), false);
    let n = SHARE_GRID;
    let rows = (0..n)
        .filter(|j| beyond_domain_forbids((*j as f64 + 0.5) / n as f64))
        .count();
    assert!(rows > 0 && rows < n, "{rows}");
    assert_eq!(preview.view.forbidden, rows * n);
    assert_eq!(preview.view.total, n * n);
    assert_eq!(
        preview.percent(),
        100.0 * (rows * n) as f64 / (n * n) as f64
    );
    assert_eq!(
        preview.boundary().as_deref(),
        Some("each axis inside its domain")
    );
    // Two latent axes forbid nothing, and name no boundary.
    let latent = Preview::of(&chart_builder::Draft::default().engine(), false);
    assert_eq!(latent.percent(), 0.0);
    assert_eq!(latent.boundary(), None);
    rejects("a share of none", || assert_eq!(preview.percent(), 0.0));
}

/// A physical axis on the registry row `name`.
fn physical_axis(name: &str) -> chart_builder::AxisDraft {
    let mut axis = chart_builder::AxisDraft::along(0);
    axis.kind = chart_builder::Kind::Physical;
    axis.quantity = chart_builder::axes::quantities()
        .iter()
        .position(|(n, _)| *n == name)
        .expect("a registry row");
    axis
}

/// Enter on the control `id`, as the keyboard does it.
fn enter(draft: &mut chart_builder::Draft, id: &str) {
    let plane = crate::mock::MockEngine::new().plane().clone();
    chart_builder::activate(id, draft, &plane, &mut Vec::new());
}

#[test]
fn mock_windows_open_composition_panels_a_refused_pair_shows_its_reason_and_is_not_applied() {
    use chart_builder::{composition, domain_preview::Preview, Draft};
    // The same quantity on both axes.
    let same = Draft {
        axes: [physical_axis("α"), physical_axis("α")],
        ..Draft::default()
    };
    let preview = Preview::of(&same.engine(), false);
    assert_eq!(
        composition::line(&preview.why),
        "refused  SameQuantity: the axes α and α are one quantity"
    );
    assert!(
        preview.built.is_err() && preview.hatch.is_empty(),
        "no domain drawn"
    );
    assert!(same.applied().is_err(), "a refused pair is never sent");
    // An axis reading the quantity the chart holds, read from the hold the panel switched on.
    let mut held = Draft {
        axes: [physical_axis("E"), physical_axis("L_z")],
        ..Draft::default()
    };
    enter(&mut held, composition::HOLDS[1][0]);
    let preview = Preview::of(&held.engine(), false);
    assert_eq!(
        composition::line(&preview.why),
        "refused  AxisAndHold: the axis L_z reads L_z, which the chart holds"
    );
    assert!(held.applied().is_err());
    // The same pair with the hold off is not refused for it.
    enter(&mut held, composition::HOLDS[1][0]);
    assert!(Preview::of(&held.engine(), false).why.is_ok());
    // The control: the refused pair offered as Apply goes through only if the refusal is not read.
    rejects("a refused pair offered as Apply", || {
        assert!(same.applied().is_ok())
    });
    assert!(
        Draft::default().applied().is_ok(),
        "an allowed pair applies"
    );
}

#[test]
fn mock_windows_open_composition_panels_a_composed_pair_is_not_applied_as_its_plain_plane() {
    use chart_builder::{composition, domain_preview::Preview, Draft};
    // Each composition the validator allows on a latent pair, set through the panels' own controls.
    for id in [
        composition::AXIS_IDS[0][1],
        composition::HOLDS[0][0],
        composition::HOLDS[1][0],
    ] {
        let mut d = Draft::default();
        enter(&mut d, id);
        assert!(
            Preview::of(&d.engine(), false).why.is_ok(),
            "{id}: the validator allows it"
        );
        let applied = d.applied();
        assert!(applied.is_err(), "{id}: sent as the plain plane");
        // The control: the plain pair applies, and the composed one would if the composition were not read.
        assert!(Draft::default().applied().is_ok());
        rejects("a composed pair offered as Apply", || {
            assert!(applied.is_ok())
        });
    }
}

#[test]
fn mock_windows_open_composition_panels_a_labelled_pair_shows_its_label_and_is_not_refused() {
    use chart_builder::{composition, domain_preview::Preview, Draft};
    let mut d = Draft::default();
    let live = Preview::of(&d.engine(), false);
    assert_eq!(composition::line(&live.why), "labels  live");
    assert!(live.built.is_ok());
    // A polar pair map closes on no registered chart: labelled, not refused.
    let start = d.composition.clone();
    enter(&mut d, composition::PAIR_MAP);
    let polar = Preview::of(&d.engine(), false);
    assert_eq!(
        composition::line(&polar.why),
        "labels  CPU batch: no registered chart"
    );
    assert!(polar.why.is_ok() && polar.built.is_err());
    // The panels step through every option and come back.
    for id in [
        composition::AXIS_IDS[0][0],
        composition::AXIS_IDS[1][1],
        composition::PAIR_MAP,
    ] {
        let n = if id == composition::PAIR_MAP { 3 } else { 4 };
        for _ in 0..n {
            enter(&mut d, id);
        }
    }
    assert_eq!(d.composition, start);
    rejects("the other pair's label", || {
        assert_eq!(composition::line(&polar.why), composition::line(&live.why))
    });
}

/// `(z_μ1, α)` with `α` typed over `[0.25, 3.0]`, past its domain `[0, π/2]`, the warp of `α` as given.
fn alpha_draft(warp: engine::chart_preview::Warp) -> chart_builder::Draft {
    let mut d = chart_builder::Draft {
        axes: [chart_builder::AxisDraft::along(6), physical_axis("α")],
        ..chart_builder::Draft::default()
    };
    d.axes[1].range = [0.25, 3.0];
    d.composition.warps[1] = warp;
    d
}

#[test]
fn builder_chart_in_square_warns_of_a_forced_failure_only_where_every_physical_axis_is_warped() {
    use chart_builder::domain_preview::Preview;
    use engine::chart_preview::Warp;
    // The failure forced at the bottom six rows of the 64 × 64 grid over `[0,1]²`.
    let forced = |_: f64, v: f64| v < 0.1;
    let warped = alpha_draft(Warp::Feasibility);
    let linear = alpha_draft(Warp::Linear);
    let name = warped.chart_name();
    // Warped: the typed range keeps to where α exists, so the square has no failing pixel and nothing warns.
    let plain = Preview::of(&warped.engine(), false);
    assert_eq!(plain.square.failing, 0);
    assert!(plain.warns && plain.warning(&name).is_none());
    // A failure forced there warns, naming the chart, the first pixel in row order from the bottom-left and the count.
    let mut hooked = Preview::of(&warped.engine(), false);
    hooked.update_forcing(&warped.engine(), false, &forced);
    let text = hooked
        .warning(&name)
        .expect("a warped chart's failure warns");
    assert_eq!(
        text,
        format!(
            "decoder bug: chart {name} fails validity inside [0,1]² at pixel (0, 0), (s, t) = (0.0078, 0.0078); {} \
             pixels in this view",
            6 * 64
        )
    );
    // Linear: α leaves its domain inside the square by design: those pixels fail, and nothing warns.
    let mut free = Preview::of(&linear.engine(), false);
    assert!(
        free.square.failing > 0,
        "the linear chart has infeasible pixels: {:?} {:?}",
        free.built.as_ref().err(),
        free.why
    );
    assert!(!free.warns && free.warning(&name).is_none());
    free.update_forcing(&linear.engine(), false, &forced);
    assert!(
        free.warning(&name).is_none(),
        "a linear chart warns of none"
    );
    // Once per chart: the app logs the text the first frame, and again only when it changes.
    let mut d = alpha_draft(Warp::Feasibility);
    d.domain = hooked;
    d.note_warning();
    assert_eq!(d.warning.take(), Some(text.clone()));
    d.note_warning();
    assert_eq!(d.warning, None, "the same chart warns once");
    // The controls: a linear chart that warns, and a warped chart's forced failure left unwarned, each fail.
    rejects("a linear chart that warns", || {
        assert!(free.warning(&name).is_some())
    });
    rejects("a warped chart's forced failure left unwarned", || {
        let mut unwarned = Preview::of(&warped.engine(), false);
        unwarned.update_forcing(&warped.engine(), false, &forced);
        unwarned.warns = false;
        assert!(unwarned.warning(&name).is_some())
    });
}

#[test]
fn mock_windows_open_chart_builder_draft_seed_and_apply() {
    let plane = &crate::mock::MockEngine::new().plane().clone();
    assert!(
        crate::explore::manifold_view::norm(&plane.q1) > 0.0
            && crate::explore::manifold_view::norm(&plane.q2) > 0.0
    );
    let mut d = chart_builder::Draft::default();
    d.seed(plane);
    assert_eq!(
        d.axes.clone().map(|a| a.q),
        [
            chart_builder::unit(&plane.q1),
            chart_builder::unit(&plane.q2)
        ]
    );
    // Apply sends the directions at the axes' lengths: the zoom kept.
    let mut edits = Vec::new();
    chart_builder::activate(chart_builder::APPLY, &mut d, plane, &mut edits);
    assert_eq!(edits.len(), 1);
    assert_eq!(Some(&edits[0]), d.applied().ok().as_ref());
    // A non-latent axis applies nothing, with a note.
    let mut d2 = chart_builder::Draft::default();
    d2.seed(plane);
    chart_builder::activate(
        chart_builder::AXIS_IDS[0].kinds[1],
        &mut d2,
        plane,
        &mut edits,
    );
    assert_ne!(d2.axes[0].kind, chart_builder::Kind::Latent);
    assert!(d2.applied().is_err());
    chart_builder::activate(chart_builder::APPLY, &mut d2, plane, &mut edits);
    assert_eq!(edits.len(), 1);
    assert!(d2.note.is_some());
    // A zero axis applies nothing; unit leaves it zero.
    let mut d3 = chart_builder::Draft::default();
    d3.seed(plane);
    d3.axes[1].q = [0.0; engine::contract::sim_config::LATENT_DIM];
    assert!(d3.applied().is_err());
    assert_eq!(chart_builder::unit(&d3.axes[1].q), d3.axes[1].q);
    // Revert re-seeds.
    chart_builder::activate(chart_builder::REVERT, &mut d3, plane, &mut edits);
    assert_eq!(d3.axes[1].q, d.axes[1].q);
    rejects("Apply on a non-latent axis", || {
        assert!(d2.applied().is_ok())
    });
}

/// Saving a preset on `plane` as the draft holds it.
fn saved_on(d: &mut chart_builder::Draft, plane: &engine::contract::sim_config::Plane) {
    d.seed(plane);
    d.preset = None;
    let mut edits = Vec::new();
    chart_builder::activate(chart_builder::SAVE, d, plane, &mut edits);
    assert!(edits.is_empty(), "presets send no SetField");
}

#[test]
fn preset_crud() {
    use crate::explore::manifold_view::reset::{self, Charted, Section};
    use crate::explore::manifold_view::{basis_edit, z0_edit, PRESET_HOMES};
    let (sim, _) = state(0.0);
    let mut edits = Vec::new();
    let mut d = chart_builder::Draft::default();
    let n = d.presets.len();
    // The built-in presets carry §G7's home values.
    for (p, home) in d.presets.iter().zip(PRESET_HOMES) {
        assert_eq!((p.home.base, p.home.window), (home.base, home.window));
        assert!(p.home.whole.is_none(), "{}", p.name);
    }
    chart_builder::activate(chart_builder::PRESET_IDS[1], &mut d, &sim.plane, &mut edits);
    assert_eq!(d.preset, Some(1));
    assert_eq!(d.axes, d.presets[1].axes);
    // A preset id past the list does nothing.
    let before = (d.axes.clone(), d.preset, d.presets.len());
    chart_builder::activate(
        chart_builder::PRESET_IDS[chart_builder::MAX_PRESETS - 1],
        &mut d,
        &sim.plane,
        &mut edits,
    );
    assert_eq!(before, (d.axes.clone(), d.preset, d.presets.len()));
    // Save a coordinate pair at one scale: z₀ the base point, the pair's coordinates the centre, the scale the window.
    let mut pair = sim.plane.clone();
    pair.z0 = [0.1, 0.2, 0.3, 0.4, 0.5, 0.6, 0.7, 0.8];
    pair.q1 = [0.0, 0.0, 0.5, 0.0, 0.0, 0.0, 0.0, 0.0];
    pair.q2 = [0.0, 0.0, 0.0, 0.5, 0.0, 0.0, 0.0, 0.0];
    saved_on(&mut d, &pair);
    assert_eq!(d.presets.len(), n + 1);
    assert_eq!(d.preset, Some(n), "the saved preset chosen");
    let coordinate = d.presets[n].clone();
    assert_eq!(coordinate.name, "my chart");
    assert_eq!(
        (
            coordinate.home.base,
            coordinate.home.centre,
            coordinate.home.window
        ),
        (pair.z0, [0.3, 0.4], 0.5)
    );
    assert!(coordinate.home.whole.is_none());
    // Its section resets and Home read the saved values back exactly, on the view the preset's own axes make.
    let moved = |plane: &engine::contract::sim_config::Plane| {
        let mut sim = sim.clone();
        sim.plane = plane.clone();
        sim.plane.z0[2] += 0.3;
        sim.plane.z0[3] -= 0.2;
        sim
    };
    let on_pair = moved(&pair);
    let command = |sim: &engine::contract::sim_config::SimConfig,
                   preset: &chart_builder::Preset| {
        let at = Charted {
            sim,
            saved: None,
            preset: Some(preset.reset_home()),
        };
        reset::command(at, Section::Navigate)
    };
    let navigate = command(&on_pair, &coordinate);
    assert!(
        navigate.contains(&z0_edit(pair.z0)) && navigate.contains(&basis_edit((pair.q1, pair.q2))),
        "the resets read the saved base point and window: {navigate:?}"
    );
    // Home does all three sections' resets in one command, its edit of z₀ last, onto the saved view.
    let at_pair = |preset: &chart_builder::Preset| {
        reset::home(Charted {
            sim: &on_pair,
            saved: None,
            preset: Some(preset.reset_home()),
        })
    };
    let home = at_pair(&coordinate);
    assert_eq!(home.last(), Some(&z0_edit(pair.z0)), "z₀ last, exactly");
    assert!(home.contains(&basis_edit((pair.q1, pair.q2))), "{home:?}");
    assert_eq!(
        coordinate.edits(),
        vec![z0_edit(pair.z0), basis_edit((pair.q1, pair.q2))]
    );
    // A pair at two scales, or with a mixed direction, stores the whole triple.
    let mut unequal = pair.clone();
    unequal.q2 = [0.0, 0.0, 0.0, 0.25, 0.0, 0.0, 0.0, 0.0];
    saved_on(&mut d, &unequal);
    let whole = d.presets[n + 1].clone();
    assert_eq!(whole.home.whole.as_ref(), Some(&unequal));
    assert_eq!(
        whole.edits(),
        vec![z0_edit(unequal.z0), basis_edit((unequal.q1, unequal.q2))]
    );
    assert_eq!(whole.home.window, 1.0, "1× at the saved view");
    let saved = whole.saved().expect("a whole triple is a saved chart");
    assert_eq!(saved.plane, unequal);
    let on_whole = moved(&unequal);
    let at = Charted {
        sim: &on_whole,
        saved: Some(&saved),
        preset: None,
    };
    let reset_edits = reset::command(at, Section::Navigate);
    assert!(
        reset_edits.contains(&z0_edit(unequal.z0))
            && reset_edits.contains(&basis_edit((unequal.q1, unequal.q2))),
        "the resets read the saved triple: {reset_edits:?}"
    );
    let whole_home = reset::home(Charted {
        sim: &on_whole,
        saved: Some(&saved),
        preset: None,
    });
    assert_eq!(
        whole_home.last(),
        Some(&z0_edit(unequal.z0)),
        "z₀ last, exactly"
    );
    assert!(
        whole_home.contains(&basis_edit((unequal.q1, unequal.q2))),
        "{whole_home:?}"
    );
    // Duplicate keeps the home values, the base point, centre and window, exactly.
    d.preset = Some(n);
    chart_builder::activate(chart_builder::DUPLICATE, &mut d, &sim.plane, &mut edits);
    let copy = d.presets[d.preset.expect("the copy chosen")].clone();
    assert!(copy.name.ends_with("(copy)"));
    assert_eq!(copy.home, coordinate.home);
    assert_eq!(copy.edits(), coordinate.edits());
    assert!(!copy.builtin);
    // Edit: a changed axis saved over the chosen user preset replaces it in place; over a built-in it adds one.
    let count = d.presets.len();
    let chosen = d.preset.expect("chosen");
    chart_builder::adjust(
        &adjust(
            chart_builder::AXIS_IDS[0].components[0],
            StepKind::Bounded,
            10.0,
        ),
        &mut d,
    );
    chart_builder::activate(chart_builder::SAVE, &mut d, &sim.plane, &mut edits);
    assert_eq!(d.presets.len(), count, "edited in place");
    assert_ne!(d.presets[chosen].axes, copy.axes);
    // Delete removes the chosen; the last one stays.
    d.preset = Some(chosen);
    chart_builder::activate(chart_builder::DELETE, &mut d, &sim.plane, &mut edits);
    assert_eq!(d.presets.len(), count - 1);
    assert_eq!(d.preset, None);
    while d.presets.len() < chart_builder::MAX_PRESETS {
        chart_builder::activate(chart_builder::SAVE, &mut d, &sim.plane, &mut edits);
    }
    chart_builder::activate(chart_builder::SAVE, &mut d, &sim.plane, &mut edits);
    chart_builder::activate(chart_builder::DUPLICATE, &mut d, &sim.plane, &mut edits);
    assert_eq!(
        d.presets.len(),
        chart_builder::MAX_PRESETS,
        "at most the most"
    );
    while d.presets.len() > 1 {
        d.preset = Some(0);
        chart_builder::activate(chart_builder::DELETE, &mut d, &sim.plane, &mut edits);
    }
    d.preset = Some(0);
    chart_builder::activate(chart_builder::DELETE, &mut d, &sim.plane, &mut edits);
    assert_eq!(d.presets.len(), 1, "the last preset kept");
    d.preset = None;
    chart_builder::activate(chart_builder::DUPLICATE, &mut d, &sim.plane, &mut edits);
    assert_eq!(d.presets.len(), 1);
    chart_builder::activate(chart_builder::SAVE, &mut d, &sim.plane, &mut edits);
    assert_eq!(d.presets[1].name, "my chart");
    assert!(edits.is_empty(), "presets send no SetField");
    // The settings keep a user preset, and read it back whole.
    for p in [&coordinate, &whole] {
        assert_eq!(
            chart_builder::Preset::from_json(&p.to_json()).as_ref(),
            Some(p)
        );
    }
    // The control: a preset whose resets fall back to another preset's values reads the wrong ones.
    let builtin = chart_builder::builtin();
    let other = &builtin[1];
    rejects(
        "a saved preset whose resets read another preset's values",
        || assert_eq!(command(&on_pair, other), command(&on_pair, &coordinate)),
    );
    rejects("a Home that reads another preset's values", || {
        assert_eq!(
            reset::home(Charted {
                sim: &on_pair,
                saved: None,
                preset: Some(other.reset_home())
            }),
            home
        )
    });
    rejects("a duplicate that lost its home", || {
        let mut lost = copy.clone();
        lost.home = other.home.clone();
        assert_eq!(lost.home, coordinate.home)
    });
}

/// 03_chartbuilder.png's defaults, and §G7's table of the built-in presets' home values.
#[test]
fn mock_windows_open_chart_builder_defaults_are_the_artboards() {
    use chart_builder::axes;
    let d = chart_builder::Draft::default();
    let axis = &d.axes[1];
    assert_eq!(axes::quantities()[axis.quantity].0, "L_z");
    assert_eq!(axis.range, [-0.40, 0.40]);
    assert_eq!((axis.m, axis.n), (3, 2));
    assert_eq!(
        engine::chart_preview::euclid_triple(axis.m, axis.n),
        Some([5, 12, 13])
    );
    assert_eq!(
        chart_builder::quick_render::label(),
        "quick render 64 × 64 · t 20"
    );
    assert_eq!(axes::DEFAULT_QUANTITY, "L_z");
    let rows: Vec<(String, f64, [f64; 2])> = d
        .presets
        .iter()
        .map(|p| (p.name.clone(), p.home.window, p.home.centre))
        .collect();
    let z0 = crate::defaults::Z0;
    let want = [
        ("z_α × z_β", 1.0, [0.180, z0[1]]),
        ("z_q0 × z_q1", 0.5, [0.125, -0.250]),
        ("z_q2 × z_q3", 1.0, [0.0, 0.312]),
        ("z_μ1 × z_μ2", 1.0, [0.333, 0.333]),
        ("z_α × z_μ1", 1.0, [0.180, 0.333]),
        ("z_q3 × z_μ1", 1.0, [0.312, 0.333]),
    ];
    assert_eq!(rows.len(), want.len());
    for ((name, window, centre), (w_name, w_window, w_centre)) in rows.iter().zip(want) {
        assert_eq!(name, w_name);
        assert_eq!(*window, w_window, "{name}");
        assert_eq!(*centre, w_centre, "{name}");
    }
    rejects("a default of another quantity", || {
        assert_eq!(axes::quantities()[0].0, "L_z")
    });
}

#[test]
fn mock_windows_open_chart_builder_components_and_checks() {
    let mut d = chart_builder::Draft::default();
    let ids = &chart_builder::AXIS_IDS[0];
    let (lo, hi) = chart_builder::COMPONENT_RANGE;
    d.axes[0].q[1] = 0.0;
    chart_builder::adjust(&adjust(ids.components[1], StepKind::Bounded, 1.0), &mut d);
    assert!((d.axes[0].q[1] - 0.01 * (hi - lo)).abs() < 1e-12);
    assert!(d.edited);
    for _ in 0..30 {
        chart_builder::adjust(&adjust(ids.components[1], StepKind::Bounded, 10.0), &mut d);
    }
    assert_eq!(d.axes[0].q[1], hi);
    for _ in 0..30 {
        chart_builder::adjust(&adjust(ids.components[1], StepKind::Bounded, -10.0), &mut d);
    }
    assert_eq!(d.axes[0].q[1], lo);
    let before = d.axes.clone();
    chart_builder::adjust(&adjust(ids.components[1], StepKind::Angle, 1.0), &mut d);
    chart_builder::adjust(&adjust(run::T_HORIZON, StepKind::Bounded, 1.0), &mut d);
    assert_eq!(d.axes, before);
    // The hidden directions of two latent axes.
    let mut q = [[0.0; engine::contract::sim_config::LATENT_DIM]; 2];
    q[0][0] = 1.0;
    q[1][1] = 2.0;
    assert_eq!(
        chart_builder::footer::hidden_latent(&q).len(),
        engine::contract::sim_config::LATENT_DIM - 2
    );
    q[1][0] = 2.0;
    assert_eq!(
        chart_builder::footer::hidden_latent(&q).len(),
        engine::contract::sim_config::LATENT_DIM - 2
    );
    rejects("an axis it touches called hidden", || {
        assert_eq!(
            chart_builder::footer::hidden_latent(&q).len(),
            engine::contract::sim_config::LATENT_DIM
        )
    });
}

#[test]
fn mock_windows_open_chart_builder_pick_keeps_the_view_and_apply_follows_the_preview() {
    let plane = &crate::mock::MockEngine::new().plane().clone();
    let mut d = chart_builder::Draft::default();
    d.seed(plane);
    let (scales, z0) = (d.scales, d.z0);
    d.pick(1);
    assert_eq!(
        (d.scales, d.z0),
        (scales, z0),
        "a pick keeps the zoom and the centre"
    );
    let mut edits = Vec::new();
    chart_builder::activate(chart_builder::APPLY, &mut d, plane, &mut edits);
    let [a, b] = [0, 1].map(|k| {
        let along = d.presets[1].axes[k]
            .q
            .iter()
            .position(|v| *v != 0.0)
            .expect("a coordinate");
        crate::explore::manifold_view::axis(along, scales[k])
    });
    assert_eq!(edits, [crate::explore::manifold_view::basis_edit((a, b))]);
    assert!(
        d.applied_home.is_some(),
        "the picked preset's home is read by the resets"
    );
    chart_builder::activate(chart_builder::REVERT, &mut d, plane, &mut edits);
    assert_eq!(d.applied_home, None, "Revert drops it");
    // The registered pair (z_μ1, α) builds at the view's scale, not only at the unit one.
    let mut mixed = chart_builder::Draft {
        scales: [0.5, 0.5],
        axes: [
            chart_builder::AxisDraft::along(6),
            chart_builder::AxisDraft::along(0),
        ],
        ..Default::default()
    };
    mixed.axes[1].kind = chart_builder::Kind::Physical;
    mixed.axes[1].quantity = chart_builder::axes::quantities()
        .iter()
        .position(|(name, _)| *name == "α")
        .expect("α is a quantity");
    let preview = chart_builder::domain_preview::Preview::of(&mixed.engine(), false);
    assert!(preview.built.is_ok(), "{:?}", preview.built.as_ref().err());
    rejects("a draft built only at the unit scale", || {
        mixed.axes[1].kind = chart_builder::Kind::Latent;
        let both = chart_builder::domain_preview::Preview::of(&mixed.engine(), false);
        assert!(
            both.built.is_err(),
            "two latent axes at the view's scale refuse nothing"
        );
    });
}

#[test]
fn normalise_unit_q() {
    let (sim, _) = state(0.0);
    let ids = &chart_builder::AXIS_IDS[0];
    let mut d = chart_builder::Draft::default();
    let mut edits = Vec::new();
    d.axes[0].q = [0.0; engine::contract::sim_config::LATENT_DIM];
    d.axes[0].q[0] = 3.0;
    d.axes[0].q[1] = 4.0;
    chart_builder::activate(ids.normalise, &mut d, &sim.plane, &mut edits);
    let q = d.axes[0].q;
    assert!((q[0] - 0.6).abs() < 1e-12 && (q[1] - 0.8).abs() < 1e-12);
    let norm = crate::explore::manifold_view::norm(&q);
    assert!((norm - 1.0).abs() < 1e-12, "|q| = {norm}");
    // A mix of length 3 comes out at length 1, and left alone it is not.
    d.axes[0].q = [0.0; engine::contract::sim_config::LATENT_DIM];
    d.axes[0].q[..3].copy_from_slice(&[1.0, 2.0, 2.0]);
    let before = d.axes[0].q;
    chart_builder::activate(ids.normalise, &mut d, &sim.plane, &mut edits);
    let norm = crate::explore::manifold_view::norm(&d.axes[0].q);
    assert!((norm - 1.0).abs() < 1e-12, "|q| = {norm}");
    rejects("a mix left unnormalised", || {
        assert!((crate::explore::manifold_view::norm(&before) - 1.0).abs() < 1e-12)
    });
    // A zero mix has no direction to normalise: it stays zero, not unit.
    d.axes[0].q = [0.0; engine::contract::sim_config::LATENT_DIM];
    chart_builder::activate(ids.normalise, &mut d, &sim.plane, &mut edits);
    rejects("a zero mix normalised to unit", || {
        assert!((crate::explore::manifold_view::norm(&d.axes[0].q) - 1.0).abs() < 1e-12)
    });
}

/// A draft with a NaN field is the same render on every frame: the job's key compares bits, where `==` would start a
/// thread each frame.
#[test]
fn quick_render_key_ignores_nan() {
    use chart_builder::quick_render::Job;
    let ctx = egui::Context::default();
    let mut draft = chart_builder::Draft::default().engine();
    draft.z0[0] = f64::NAN;
    let mut job = Job::default();
    assert!(job.changed(&draft, false, [4, 4]), "no render yet");
    job.update(&ctx, &draft, false, [4, 4]);
    assert!(!job.changed(&draft, false, [4, 4]), "the same NaN draft");
    assert!(job.changed(&draft, true, [4, 4]), "another neighbourhood");
    assert!(job.changed(&draft, false, [5, 4]), "another size");
    draft.z0[1] = 0.5;
    assert!(job.changed(&draft, false, [4, 4]), "another draft");
    let kept = draft.clone();
    let mut nan = kept.clone();
    nan.z0[0] = f64::NAN;
    rejects("== calls a NaN draft unchanged", || {
        assert!(nan == nan.clone())
    });
}

#[test]
fn footer_orthogonality() {
    use chart_builder::footer;
    let plane = crate::mock::MockEngine::new().plane().clone();
    let mut edits = Vec::new();
    let mut d = chart_builder::Draft::default();
    d.seed(&plane);
    let prior = d.axes.clone();
    let line = |d: &chart_builder::Draft| footer::line(&d.axes, None);
    let d_of = |d: &chart_builder::Draft| footer::cross_dot(&d.axes).expect("two latent axes");
    assert_eq!(d_of(&d), 0.0);
    assert!(line(&d).contains("0.000 ✔"), "{}", line(&d));
    // Non-orthogonal axes: the check fails.
    d.axes[0].q = [1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
    d.axes[1].q = [0.6, 0.8, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
    assert!((d_of(&d) - 0.6).abs() < 1e-12);
    assert!(line(&d).contains("0.600 ✖"), "{}", line(&d));
    // At the tolerance: a dot of 0.9e-6 passes and one of 1.1e-6 fails (ORTHOGONAL is 1e-6).
    d.axes[0].q = [1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
    d.axes[1].q = [0.9e-6, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
    assert!(line(&d).contains('✔'), "{}", line(&d));
    d.axes[1].q[0] = 1.1e-6;
    assert!(line(&d).contains('✖'), "{}", line(&d));
    rejects("a dot past the tolerance marked orthogonal", || {
        assert!(line(&d).contains('✔'))
    });
    d.axes[0].q = [1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
    d.axes[1].q = [0.6, 0.8, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0];
    // Revert restores the prior chart.
    chart_builder::activate(chart_builder::REVERT, &mut d, &plane, &mut edits);
    assert_eq!(d.axes, prior);
    assert!(line(&d).contains("0.000 ✔"));
    // Apply emits the chart's SetField.
    chart_builder::activate(chart_builder::APPLY, &mut d, &plane, &mut edits);
    assert_eq!(edits.len(), 1, "{:?}", d.note);
    assert_eq!(Some(&edits[0]), d.applied().ok().as_ref());
    rejects("a tilted pair marked orthogonal", || {
        d.axes[1].q = d.axes[0].q;
        assert!(line(&d).contains("✔"))
    });
}

// --- Inspector -------------------------------------------------------------------------------------------------------

fn a_sample() -> engine::contract::sample::Sample {
    let (sim, _) = state(0.0);
    crate::mock::sample::sample(&sim.plane, [0.4, 0.6], 0.0, sim.horizon.t)
}

/// The orbit `computeIC` gives `sample`'s IC under the mock's sim key, as the app opens the Inspector on it.
fn orbit_of(sample: &engine::contract::sample::Sample) -> engine::inspector::readouts::Orbit {
    engine::inspector::readouts::compute_ic(&mock_sim(), &sample.ic).expect("an orbit")
}

/// The mock engine's sim key, which the app's snapshot carries.
fn mock_sim() -> engine::contract::sim_config::SimConfig {
    use engine::contract::interface::EngineInterface;
    crate::mock::MockEngine::new().snapshot().sim
}

/// The window seeded with `sample` and opened on its orbit.
fn opened_on(sample: &engine::contract::sample::Sample) -> inspector::State {
    let mut s = inspector::State::default();
    s.seed(Some(sample));
    s.opened(Some(orbit_of(sample)));
    s
}

#[test]
fn mock_windows_open_inspector_controls() {
    let mut s = inspector::State::default();
    let mut kept = engine::contract::view_ui::KeptOrbits::default();
    let mut edits = Vec::new();
    let mut t = 0.0;
    // With no IC, Centre and Keep do nothing.
    for id in ["in_centre", "in_keep"] {
        inspector::activate(id, &mut s, &mut t, &mut kept, &mut edits);
    }
    assert!(edits.is_empty() && kept.orbits.is_empty());
    let sample = a_sample();
    s.seed(Some(&sample));
    for (id, check) in [
        (inspector::CREATE, (true, false, false)),
        (inspector::SPHERE, (true, true, false)),
        (inspector::LISTEN, (true, true, true)),
        (inspector::INSPECT, (false, true, true)),
        (inspector::BODIES, (false, false, true)),
        (inspector::LISTEN, (false, false, false)),
    ] {
        inspector::activate(id, &mut s, &mut t, &mut kept, &mut edits);
        assert_eq!((s.create, s.sphere, s.listen), check, "{id}");
    }
    // The gauge buttons are tested on the IC, in `gauge_buttons`' own test.
    let before = s.ic;
    inspector::activate("in_rotate", &mut s, &mut t, &mut kept, &mut edits);
    assert_ne!(s.ic, before, "Rotate moved nothing");
    inspector::activate("in_reset", &mut s, &mut t, &mut kept, &mut edits);
    assert_eq!(s.ic, before, "Reset did not restore the IC");
    inspector::activate("in_centre", &mut s, &mut t, &mut kept, &mut edits);
    assert_eq!(edits, [crate::explore::manifold_view::z0_edit(sample.ic)]);
    // Keep keeps once, up to the most the panel holds.
    inspector::activate("in_keep", &mut s, &mut t, &mut kept, &mut edits);
    inspector::activate("in_keep", &mut s, &mut t, &mut kept, &mut edits);
    assert_eq!(kept.orbits, std::slice::from_ref(&sample));
    let mut full = engine::contract::view_ui::KeptOrbits::default();
    for i in 0..crate::explore::trajectory::MAX_KEPT {
        let (sim, _) = state(0.0);
        full.orbits.push(crate::mock::sample::sample(
            &sim.plane,
            [0.1 * i as f64, 0.5],
            0.0,
            sim.horizon.t,
        ));
    }
    inspector::activate("in_keep", &mut s, &mut t, &mut full, &mut edits);
    assert_eq!(full.orbits.len(), crate::explore::trajectory::MAX_KEPT);
    // Seeding resets the IC; the timeline is `ViewUI`'s, which opening the window resets.
    inspector::activate("in_rotate", &mut s, &mut t, &mut kept, &mut edits);
    s.seed(Some(&sample));
    assert_eq!(s.ic, before);
    rejects("Keep keeping twice", || assert_eq!(kept.orbits.len(), 2));
}

#[test]
fn mock_windows_open_inspector_one_timeline() {
    let (sim, _) = state(0.0);
    let sample = crate::mock::sample::sample(&sim.plane, [0.4, 0.6], 0.0, 10.0);
    let mut s = inspector::State::default();
    let mut t = 0.0;
    // No orbit: nothing scrubs.
    inspector::adjust(
        &adjust(inspector::TIMELINE, StepKind::TimeStep, 1.0),
        &mut s,
        &mut t,
    );
    assert_eq!(t, 0.0);
    s = opened_on(&sample);
    let span = s.orbit.as_ref().unwrap().span();
    assert!(span > 0.0, "an orbit of some length");
    for (id, _) in inspector::PANE_IDS
        .iter()
        .chain([&(inspector::TIMELINE, "")])
    {
        let mut t = 0.0;
        inspector::adjust(&adjust(id, StepKind::TimeStep, 1.0), &mut s, &mut t);
        assert!(
            (t - 0.01 * span).abs() < 1e-12,
            "{id} scrubs the one timeline"
        );
    }
    inspector::adjust(
        &adjust(inspector::TIMELINE, StepKind::TimeStep, -1.0),
        &mut s,
        &mut t,
    );
    assert_eq!(t, 0.0);
    for _ in 0..20 {
        inspector::adjust(
            &adjust(inspector::TIMELINE, StepKind::TimeStep, 10.0),
            &mut s,
            &mut t,
        );
    }
    assert_eq!(t, span);
    let before = (s.clone(), t);
    inspector::adjust(
        &adjust(inspector::LISTEN, StepKind::TimeStep, -1.0),
        &mut s,
        &mut t,
    );
    inspector::adjust(
        &adjust(inspector::TIMELINE, StepKind::Angle, -1.0),
        &mut s,
        &mut t,
    );
    assert_eq!((s, t), before);
    rejects("a timeline past the orbit's end", || assert!(t > span));
}

/// The one time, `ViewUI.inspector.t_cursor`, read by every pane. Pass criterion, written before the run: at each of two
/// cursors, pane 3's discs and pane 1's ghosts are drawn at the orbit's state at that time (`Orbit::index_at`), the
/// timeline reads the time, the scalar readout's `t` is the state's, and the playhead is the same bit for bit as before
/// the scrub. Control: the discs of the other cursor are not drawn.
#[test]
fn t_cursor_shared() {
    use crate::windows::inspector::{pane_ic, pane_real, readouts};
    let (mut app, mut h) = fresh();
    let ctx = h.ctx.clone();
    app.open_window(&ctx, Window::Inspector, None);
    let sample = a_sample();
    app.windows.inspector.seed(Some(&sample));
    app.windows.inspector.opened(Some(orbit_of(&sample)));
    let orbit = app.windows.inspector.orbit.clone().expect("an orbit");
    let ic = app.windows.inspector.ic.expect("an IC");
    let span = orbit.span();
    settle(&mut h, &mut app);
    let pane = |app: &App<MockSide>, k: usize| {
        app.keyboard
            .place_of(inspector::PANE_IDS[k].0)
            .expect("a pane placed")
            .rect
    };
    let playhead = |h: &mut Headless, app: &mut App<MockSide>| {
        let _ = h.frame(app, Vec::new());
        app.snapshot().render.playhead.t
    };
    // Pane 3's discs and pane 1's ghosts at the state `i`, as their functions draw them.
    let discs = |app: &App<MockSide>, i: usize| -> Vec<String> {
        let rect = pane(app, 2);
        geometry(&super::mock_windows_drawn::painted(|ui| {
            pane_real::draw(ui, rect, &orbit, i, &Default::default(), look_of(app))
        }))
        .into_iter()
        .filter(|g| g.starts_with("circle"))
        .collect()
    };
    let ghosts = |app: &App<MockSide>, i: usize| -> Vec<String> {
        let canvas = pane_ic::canvas_of(pane(app, 0), &ic);
        let bare = geometry(&super::mock_windows_drawn::painted(|ui| {
            pane_ic::draw(ui, &canvas, &ic, &[None; 3])
        }));
        geometry(&super::mock_windows_drawn::painted(|ui| {
            pane_ic::draw(ui, &canvas, &ic, &pane_real::ghosts(&ic, &orbit, i))
        }))
        .into_iter()
        .filter(|g| !bare.contains(g))
        .collect()
    };
    let before = playhead(&mut h, &mut app);
    let cursors = [0.25 * span, 0.75 * span];
    let index = cursors.map(|t| orbit.index_at(t));
    assert_ne!(index[0], index[1], "two cursors on one state");
    let mut drawn_at = Vec::new();
    for t in cursors {
        app.view.inspector.t_cursor = t;
        settle(&mut h, &mut app);
        let drawn = geometry(&super::support::shapes(&mut h, &mut app));
        let texts = super::support::frame_texts(&mut h, &mut app);
        let i = orbit.index_at(t);
        for g in discs(&app, i) {
            assert!(drawn.contains(&g), "pane 3 at t {t}: {g} not drawn");
        }
        let ghost = ghosts(&app, i);
        assert!(!ghost.is_empty(), "no ghosts");
        for g in ghost {
            assert!(drawn.contains(&g), "pane 1 at t {t}: ghost {g} not drawn");
        }
        let time = format!("t {t:.2} / {span:.2}");
        assert!(texts.contains(&time), "the timeline does not read {time}");
        let read = readouts::at_cursor(&orbit, t);
        assert_eq!(read[0].1, format!("{:.3}", orbit.times[i]));
        assert!(texts.contains(&read[0].1), "the readout's t is not shown");
        drawn_at.push(drawn);
    }
    assert_eq!(
        playhead(&mut h, &mut app).to_bits(),
        before.to_bits(),
        "the scrub moved the playhead"
    );
    rejects("the other cursor's discs", || {
        for g in discs(&app, index[0]) {
            assert!(drawn_at[1].contains(&g), "{g} not drawn");
        }
    });
}

/// The plots of the energy error and the pair separations. Pass criterion, written before the run: on an orbit whose
/// times are made non-uniform (the march's own times squared onto the span), every point of each line is at its
/// state's own time across, within 10⁻³ points; the energy line's floor (an exact 0) is the plot's bottom and a NaN
/// is drawn at its top; a pair's separation is `separation / largest` up; the three pairs' colours differ, and the
/// app draws each line in its colour. Control: points placed by their index's share of the span.
#[test]
fn inspector_plots_by_their_time() {
    use crate::windows::inspector::readouts;
    let mut orbit = orbit_of(&a_sample());
    let span = orbit.span();
    let n = orbit.times.len();
    assert!(n > 10, "an orbit of {n} states");
    orbit.times = (0..n)
        .map(|i| span * (i as f64 / (n - 1) as f64).powi(2))
        .collect();
    let rect = egui::Rect::from_min_size(egui::pos2(10.0, 20.0), egui::vec2(300.0, 40.0));
    let at_time = |points: &[egui::Pos2], times: &[f64]| {
        for (i, (p, t)) in points.iter().zip(times).enumerate() {
            let want = rect.min.x + rect.width() * (*t / span) as f32;
            assert!(
                (p.x - want).abs() < 1e-3,
                "point {i} at x {} not its time's {want}",
                p.x
            );
        }
    };
    let energy = readouts::energy_points(rect, &orbit);
    assert_eq!(energy.len(), n);
    at_time(&energy, &orbit.times);
    for k in 0..3 {
        let points = readouts::separation_points(rect, &orbit, k);
        at_time(&points, &orbit.times);
        let top = orbit
            .separations
            .iter()
            .flatten()
            .copied()
            .fold(0.0, f64::max);
        for (p, d) in points.iter().zip(&orbit.separations) {
            let want = rect.bottom() - rect.height() * (d[k] / top) as f32;
            assert!((p.y - want).abs() < 1e-3, "pair {k}: y {} not {want}", p.y);
        }
    }
    let colours: Vec<egui::Color32> = (0..3).map(readouts::pair_colour).collect();
    assert!(
        colours[0] != colours[1] && colours[1] != colours[2] && colours[0] != colours[2],
        "two pairs share a colour: {colours:?}"
    );
    let mut odd = orbit.clone();
    odd.energy_error[0] = 0.0;
    odd.energy_error[1] = f64::NAN;
    let points = readouts::energy_points(rect, &odd);
    assert!(
        (points[0].y - rect.bottom()).abs() < 1e-3,
        "0 not on the floor"
    );
    assert!(
        (points[1].y - rect.top()).abs() < 1e-3,
        "a NaN not at the top"
    );
    let drawn = super::mock_windows_drawn::painted(|ui| {
        let _ = readouts::separation_plot(ui, &orbit, 0.5 * span);
    });
    for (k, colour) in colours.iter().enumerate() {
        assert!(
            drawn.iter().any(|s| matches!(s, egui::Shape::Path(p) if p.stroke.color == egui::epaint::ColorMode::Solid(*colour))),
            "pair {k}'s line is not drawn in its colour"
        );
    }
    rejects("points placed by their index's share of the span", || {
        let by_index: Vec<f64> = (0..n).map(|i| span * i as f64 / (n - 1) as f64).collect();
        at_time(&energy, &by_index)
    });
}

// --- Console ---------------------------------------------------------------------------------------------------------

fn entry(severity: Severity, source: Source, message: &str, at: u64) -> LogEntry {
    LogEntry {
        severity,
        at,
        source,
        message: message.to_owned(),
    }
}

fn entries() -> Vec<LogEntry> {
    vec![
        entry(Severity::Info, Source::Contract, "set playhead", 1),
        entry(Severity::Warn, Source::Stain, "Slow Compile", 2),
        entry(Severity::Error, Source::Integrator, "NaN in substep", 3),
    ]
}

#[test]
fn mock_windows_open_console_filters() {
    use console::Filter;
    let table = [
        (Filter::All, [true, true, true]),
        (Filter::Warnings, [false, true, false]),
        (Filter::Errors, [false, false, true]),
        (Filter::Info, [true, false, false]),
    ];
    for (filter, want) in table {
        let got = [Severity::Info, Severity::Warn, Severity::Error].map(|s| filter.passes(s));
        assert_eq!(got, want, "{filter:?}");
    }
    let e = entries();
    let mut s = console::State::default();
    let shown =
        |s: &console::State| -> Vec<u64> { console::shown(&e, s).iter().map(|e| e.at).collect() };
    assert_eq!(shown(&s), [3, 2, 1], "newest first");
    s.text = "  slow COMPILE ".into();
    assert_eq!(shown(&s), [2], "the message, case ignored, trimmed");
    s.text = "integrator".into();
    assert_eq!(shown(&s), [3], "the source's name");
    s.text = "nothing".into();
    assert!(shown(&s).is_empty());
    s.text.clear();
    console::activate("cs_warnings", &mut s, &e);
    assert_eq!(shown(&s), [2]);
    rejects("the errors filter passing warnings", || {
        assert!(Filter::Errors.passes(Severity::Warn))
    });
}

#[test]
fn mock_windows_open_console_copy_clear_and_time() {
    let e = entries();
    let mut s = console::State {
        top_row: 2,
        ..console::State::default()
    };
    let copied = console::activate(console::COPY, &mut s, &e);
    let want = "error 00:00:00.003 integrator NaN in substep\nwarn 00:00:00.002 stain Slow Compile\ninfo 00:00:00.001 contract set playhead";
    assert_eq!(copied, Some(console::Act::Copy(want.to_owned())));
    assert_eq!(s.copied.as_deref(), Some(want));
    assert_eq!(
        console::activate(console::CLEAR, &mut s, &e),
        Some(console::Act::Clear)
    );
    assert_eq!(s.top_row, 0);
    assert!(s.scroll_pending);
    let mut s = console::State {
        top_row: 2,
        ..console::State::default()
    };
    assert_eq!(console::activate("cs_errors", &mut s, &e), None);
    assert_eq!((s.filter, s.top_row), (console::Filter::Errors, 0));
    let before = s.clone();
    assert_eq!(console::activate("elsewhere", &mut s, &e), None);
    assert_eq!(s, before);
    for (at, want) in [
        (0, "00:00:00.000"),
        (3_723_004, "01:02:03.004"),
        (86_399_999, "23:59:59.999"),
        (86_400_000, "00:00:00.000"),
    ] {
        assert_eq!(console::time_of_day(at), want, "{at}");
    }
    rejects("a day that does not wrap", || {
        assert_eq!(console::time_of_day(86_400_000), "24:00:00.000")
    });
}

#[test]
fn mock_windows_open_console_log_scrolls_clamped() {
    use crate::keyboard::scopes::{Scroll, ScrollBy};
    // Over 10 rows, 4 a page: the top row runs from 0 to 6, the last row then the page's last.
    let top = |from, by| console::scrolled_top(from, by, 10, 4);
    assert_eq!(top(0, ScrollBy::Entries(1)), 1);
    assert_eq!(top(0, ScrollBy::Entries(-1)), 0, "clamped at the first");
    assert_eq!(top(5, ScrollBy::Entries(1)), 6);
    assert_eq!(top(6, ScrollBy::Entries(1)), 6, "clamped at the last");
    assert_eq!(top(0, ScrollBy::Entries(10)), 6);
    assert_eq!(top(1, ScrollBy::Pages(1)), 5);
    assert_eq!(top(5, ScrollBy::Pages(-1)), 1);
    assert_eq!(top(2, ScrollBy::Pages(10)), 6);
    assert_eq!(top(3, ScrollBy::First), 0);
    assert_eq!(top(0, ScrollBy::Last), 6);
    // A page is one row at least; a list no longer than a page, or empty, stays at its top.
    assert_eq!(console::scrolled_top(0, ScrollBy::Pages(1), 10, 0), 1);
    assert_eq!(console::scrolled_top(0, ScrollBy::Last, 4, 4), 0);
    assert_eq!(console::scrolled_top(0, ScrollBy::Last, 3, 4), 0);
    assert_eq!(console::scrolled_top(0, ScrollBy::Entries(1), 0, 4), 0);
    rejects("a scroll clamped to the rows of one page", || {
        assert_eq!(top(0, ScrollBy::Last), 3)
    });
    // The state: the shown rows, the scroll pending; another scope moves nothing.
    let e = entries();
    let mut s = console::State {
        page: 1,
        ..Default::default()
    };
    let by = |scope, by| Scroll { scope, by };
    console::scroll(&by(console::LOG, ScrollBy::Last), &mut s, &e);
    assert_eq!(s.top_row, e.len() - 1);
    assert!(s.scroll_pending);
    console::scroll(&by(console::SEARCH, ScrollBy::First), &mut s, &e);
    assert_eq!(s.top_row, e.len() - 1);
    console::scroll(&by(console::LOG, ScrollBy::Entries(-1)), &mut s, &e);
    assert_eq!(s.top_row, e.len() - 2);
    // A page: the rows a log's height shows whole, at least one.
    assert_eq!(console::page_of(100.0, 20.0, 24.0), 4);
    assert_eq!(console::page_of(92.0, 20.0, 24.0), 4);
    assert_eq!(console::page_of(91.0, 20.0, 24.0), 3);
    assert_eq!(console::page_of(20.0, 20.0, 24.0), 1);
    assert_eq!(console::page_of(19.0, 20.0, 24.0), 1);
    assert_eq!(console::page_of(100.0, 20.0, 0.0), 1);
    // The wheel's offset, as the first row drawn whole.
    assert_eq!(console::top_of(0.0, 24.0), 0);
    assert_eq!(console::top_of(48.0, 24.0), 2);
    assert_eq!(console::top_of(48.01, 24.0), 2);
    assert_eq!(console::top_of(49.0, 24.0), 3);
    assert_eq!(console::top_of(-3.0, 24.0), 0);
    assert_eq!(console::top_of(48.0, 0.0), 0);
    rejects("an offset of a part row read as that row", || {
        assert_eq!(console::top_of(49.0, 24.0), 2)
    });
}

#[test]
fn mock_windows_open_the_registry_and_its_openers() {
    for e in REGISTRY {
        assert_eq!(
            windows::opened_by(e.menu_entry),
            Some(e.window),
            "{}",
            e.menu_entry
        );
        assert_eq!(windows::entry(e.window), &e);
    }
    for (id, window) in [
        ("run", Window::Run),
        ("profiler", Window::Profiler),
        ("export", Window::Export),
        (crate::explore::footer::FOOTER, Window::Console),
    ] {
        assert_eq!(windows::opened_by(id), Some(window), "{id}");
    }
    // The panels' own openers ask through their panels, one path for click and Enter, the lock's guard kept.
    for id in [
        crate::explore::manifold_view::BUILDER,
        crate::explore::manifold_view::OPEN_INSPECTOR,
        crate::explore::trajectory::INSPECTOR,
        crate::explore::trajectory::VIEWER,
    ] {
        assert_eq!(windows::opened_by(id), None, "{id}");
    }
    assert_eq!(windows::opened_by("file"), None);
    assert_eq!(windows::opened_by("windows"), None);
    // The Windows menu lists the registry, in its order.
    assert_eq!(
        crate::explore::top_bar::WINDOWS,
        REGISTRY.map(|e| e.name),
        "the Windows menu"
    );
    rejects("the footer opening the Run window", || {
        assert_eq!(
            windows::opened_by(crate::explore::footer::FOOTER),
            Some(Window::Run)
        )
    });
}

#[test]
fn mock_windows_open_chart_builder_presets_join_the_tree() {
    use crate::keyboard::scopes::ScopeTree;
    let mut tree = ScopeTree::new();
    crate::windows::register(&mut tree);
    let tail = [
        chart_builder::SAVE,
        chart_builder::DUPLICATE,
        chart_builder::DELETE,
    ];
    let most = chart_builder::MAX_PRESETS;
    for (n, shown) in [
        (0, 0),
        (1, 1),
        (most - 1, most - 1),
        (most, most),
        (most + 1, most),
    ] {
        chart_builder::join_presets(&mut tree, n);
        let children = tree.children(Some(chart_builder::PRESETS_SECTION));
        assert_eq!(children.len(), shown + 3, "{n} presets");
        assert_eq!(children[..shown], chart_builder::PRESET_IDS[..shown]);
        assert_eq!(children[shown..], tail);
    }
    chart_builder::join_presets(&mut tree, 2);
    assert_eq!(tree.get("cb_preset_1").unwrap().label, "preset 2");
    rejects("a scope past the most presets", || {
        chart_builder::join_presets(&mut tree, most + 1);
        assert_eq!(
            tree.children(Some(chart_builder::PRESETS_SECTION)).len(),
            most + 4
        )
    });
}

/// A window's × closes it: with the focus in it, the focus goes back to its opener; with the focus elsewhere, it stays.
#[test]
fn mock_windows_open_the_close_button_closes_and_returns_the_focus() {
    let (mut app, mut h) = fresh();
    click(&mut h, &mut app, "Run…");
    settle(&mut h, &mut app);
    assert!(app.is_open(Window::Run));
    click_scope(&mut h, &mut app, "run_close");
    settle(&mut h, &mut app);
    assert!(!app.is_open(Window::Run), "× left the window open");
    let opener = app.keyboard.tree(app.view.mode).path_to("run");
    assert_eq!(app.view.focus.path, opener, "the focus back on Run…");
    // The console opened by an error, the focus elsewhere: its × leaves the focus where it is.
    let (mut app, mut h) = fresh();
    press(&mut h, &mut app, Key::Tab, Modifiers::NONE);
    app.side().engine().raise_error();
    settle(&mut h, &mut app);
    assert!(app.is_open(Window::Console));
    click_scope(&mut h, &mut app, console::CLOSE);
    settle(&mut h, &mut app);
    assert!(!app.is_open(Window::Console));
    assert_eq!(focus(&app), ["top_bar"], "the focus moved");
    let got = focus(&app)
        .iter()
        .map(|s| (*s).to_owned())
        .collect::<Vec<_>>();
    rejects("a focus sent to the console's opener", || {
        assert_eq!(got, ["footer"])
    });
}

/// Seeding reads the chart: its directions, latent, the preset that matches them chosen; Apply keeps each axis's
/// length (the zoom).
#[test]
fn mock_windows_open_chart_builder_seed_reads_the_chart() {
    use engine::contract::sim_config::LATENT_DIM;
    let mut plane = crate::mock::MockEngine::new().plane().clone();
    let presets = chart_builder::builtin();
    let (a2, b2, b3) = (
        presets[2].axes[0].q,
        presets[2].axes[1].q,
        presets[3].axes[1].q,
    );
    // The chart on preset 2's axes, at lengths 2 and 0.5.
    plane.q1 = a2.map(|x| 2.0 * x);
    plane.q2 = b2.map(|x| 0.5 * x);
    let mut d = chart_builder::Draft::default();
    d.axes[1].kind = chart_builder::Kind::Burrau;
    d.note = Some("old".into());
    d.seed(&plane);
    assert_eq!(d.axes.clone().map(|a| a.q), [a2, b2]);
    assert_eq!(
        d.axes.clone().map(|a| a.kind),
        [chart_builder::Kind::Latent; 2]
    );
    assert_eq!(d.preset, Some(2));
    assert_eq!(d.note, None);
    // Only q₁ matching a preset, or only q₂, chooses none.
    for (q1, q2) in [(a2, b3), (presets[3].axes[0].q, b2)] {
        let mut p = plane.clone();
        p.q1 = q1;
        p.q2 = q2;
        d.seed(&p);
        assert_eq!(d.preset, None, "a half match");
    }
    d.seed(&plane);
    let Ok(edit) = d.applied() else {
        panic!("latent axes apply")
    };
    let want = crate::explore::manifold_view::basis_edit((plane.q1, plane.q2));
    assert_eq!(edit, want, "the lengths kept");
    // A tilted pair: q₁ · q₂ of the unit axes.
    let mut tilted = [
        chart_builder::AxisDraft::latent([0.0; LATENT_DIM]),
        chart_builder::AxisDraft::latent([0.0; LATENT_DIM]),
    ];
    tilted[0].q[0] = 3.0;
    tilted[1].q[0] = 3.0;
    tilted[1].q[1] = 4.0;
    let dot = chart_builder::footer::cross_dot(&tilted).expect("latent");
    assert!((dot - 0.6).abs() < 1e-12);
    rejects("a seed that kept the old axes", || {
        let mut d = chart_builder::Draft::default();
        d.seed(&plane);
        assert_eq!(d.axes[0].q, chart_builder::Draft::default().axes[0].q)
    });
}

/// The AccessKit toggled state of each node labelled `label`, top to bottom.
fn toggled_all(output: &egui::FullOutput, label: &str) -> Vec<bool> {
    let update = output
        .platform_output
        .accesskit_update
        .as_ref()
        .expect("AccessKit is on");
    let mut found: Vec<(f64, bool)> = update
        .nodes
        .iter()
        .filter(|(_, n)| n.label() == Some(label))
        .map(|(_, n)| {
            let y = n.bounds().expect("a drawn button").y0;
            (y, n.toggled() == Some(egui::accesskit::Toggled::True))
        })
        .collect();
    found.sort_by(|a, b| a.0.total_cmp(&b.0));
    found.into_iter().map(|(_, t)| t).collect()
}

#[test]
fn mock_windows_open_chart_builder_marks_the_chosen_preset_and_kinds() {
    let (mut app, mut h) = fresh();
    let ctx = h.ctx.clone();
    app.open_window(&ctx, Window::ChartBuilder, None);
    app.windows.chart.preset = Some(1);
    app.windows.chart.axes[0].kind = chart_builder::KINDS[1].0;
    app.windows.chart.axes[1].kind = chart_builder::KINDS[2].0;
    settle(&mut h, &mut app);
    let output = h.frame(&mut app, Vec::new());
    let names: Vec<String> = app
        .windows
        .chart
        .presets
        .iter()
        .map(|p| p.name.clone())
        .collect();
    let marked = |output: &egui::FullOutput, names: &[String]| -> Vec<bool> {
        names
            .iter()
            .map(|n| {
                let t = toggled_all(output, n);
                assert_eq!(t.len(), 1, "{n}: {t:?}");
                t[0]
            })
            .collect()
    };
    let want: Vec<bool> = (0..names.len()).map(|i| i == 1).collect();
    assert_eq!(
        marked(&output, &names),
        want,
        "the chosen preset alone selected"
    );
    // Each kind's button, axis 1 then axis 2: axis 1 Physical, axis 2 Burrau.
    let kinds: Vec<Vec<bool>> = chart_builder::KINDS
        .iter()
        .map(|(_, label)| toggled_all(&output, label))
        .collect();
    assert_eq!(
        kinds,
        vec![vec![false, false], vec![true, false], vec![false, true]],
        "each axis's kind alone selected"
    );
    // A latent axis's eight components are enabled, any other kind's disabled.
    let latent = chart_builder::KINDS[0].0;
    let mut disabled = |kind: [chart_builder::Kind; 2]| -> usize {
        app.windows.chart.axes[0].kind = kind[0];
        app.windows.chart.axes[1].kind = kind[1];
        let output = h.frame(&mut app, Vec::new());
        let update = output
            .platform_output
            .accesskit_update
            .expect("AccessKit is on");
        update
            .nodes
            .iter()
            .filter(|(_, n)| n.role() == egui::accesskit::Role::Slider && n.is_disabled())
            .count()
    };
    let base = disabled([latent, latent]);
    assert_eq!(
        [
            disabled([latent, chart_builder::KINDS[1].0]),
            disabled([chart_builder::KINDS[2].0, latent])
        ],
        [base + chart_builder::AXIS_IDS[0].components.len(); 2],
        "a non-latent axis's components disabled"
    );
    rejects("no preset chosen", || {
        app.windows.chart.preset = None;
        let output = h.frame(&mut app, Vec::new());
        assert_eq!(marked(&output, &names), want);
    });
}

#[test]
fn mock_windows_open_the_chart_builder_is_seeded_when_it_opens() {
    let (mut app, h) = fresh();
    let ctx = h.ctx.clone();
    let plane = app.snapshot().sim.plane.clone();
    let mut want = chart_builder::Draft::default();
    want.seed(&plane);
    app.windows.chart.axes[1].kind = chart_builder::Kind::Burrau;
    app.windows.chart.note = Some("old".into());
    app.windows.chart.axes[0].q = [0.5; engine::contract::sim_config::LATENT_DIM];
    app.windows.chart.axes[1].q = [0.5; engine::contract::sim_config::LATENT_DIM];
    let seeded = |d: &chart_builder::Draft| {
        assert_eq!(
            d.axes.clone().map(|a| a.q),
            want.axes.clone().map(|a| a.q),
            "the chart's unit axes"
        );
        assert_eq!(
            d.axes.clone().map(|a| a.kind),
            [chart_builder::Kind::Latent; 2]
        );
        assert_eq!(d.note, None);
    };
    app.open_window(&ctx, Window::ChartBuilder, None);
    seeded(&app.windows.chart);
    // Opened again while open, the draft is kept.
    app.windows.chart.note = Some("kept".into());
    app.open_window(&ctx, Window::ChartBuilder, None);
    assert_eq!(app.windows.chart.note.as_deref(), Some("kept"));
    rejects("an unseeded draft", || {
        seeded(&chart_builder::Draft {
            note: Some("old".into()),
            ..Default::default()
        })
    });
}

#[test]
fn mock_windows_open_present_mode_paints_the_figure_on_explore_only() {
    use engine::contract::view_ui::Mode;
    let side = MockSide::new(
        crate::mock::MockEngine::new(),
        Some(super::mock_keyboard::canvas()),
    );
    let mut app = App::new(side, super::support::FORMAT);
    let mut h = headless();
    app.present = true;
    let callbacks = |h: &mut Headless, app: &mut App<MockSide>| {
        super::support::shapes(h, app)
            .iter()
            .filter(|s| matches!(s, egui::Shape::Callback(_)))
            .count()
    };
    assert_eq!(callbacks(&mut h, &mut app), 1, "Explore: the figure");
    app.view.mode = Mode::Stain;
    let none = |n: usize| assert_eq!(n, 0, "Stain: no figure");
    none(callbacks(&mut h, &mut app));
    rejects("a figure on Stain", || none(1));
}

/// The Manifold view's Chart builder… opens the window with itself as the opener: × returns the focus to it.
#[test]
fn mock_windows_open_the_manifold_views_builder_is_the_chart_builders_opener() {
    use crate::explore::manifold_view as mv;
    let (mut app, mut h) = fresh();
    click(&mut h, &mut app, "Chart builder…");
    settle(&mut h, &mut app);
    assert!(app.is_open(Window::ChartBuilder));
    click_scope(&mut h, &mut app, "chart_builder_close");
    settle(&mut h, &mut app);
    assert!(!app.is_open(Window::ChartBuilder));
    let tree = app.keyboard.tree(app.view.mode);
    let back = |want: &str| {
        assert_eq!(
            app.view.focus.path,
            tree.path_to(want),
            "the focus back on {want}"
        )
    };
    back(mv::BUILDER);
    rejects("the focus back on Open inspector", || {
        back(mv::OPEN_INSPECTOR)
    });
}

/// Each open window keeps its own opener: a second window opened does not lose the first's.
#[test]
fn mock_windows_open_each_window_keeps_its_opener() {
    let (mut app, h) = fresh();
    let ctx = h.ctx.clone();
    app.open_window(&ctx, Window::Run, Some("run"));
    app.open_window(&ctx, Window::Export, Some("export"));
    let tree = app.keyboard.tree(app.view.mode);
    let run = tree.path_to("run");
    app.view.focus.path = tree.window_landing(windows::entry(Window::Run).scope);
    app.close_window(&ctx, Window::Run);
    let back = |got: &Vec<String>| assert_eq!(*got, run, "the focus back on Run…");
    back(&app.view.focus.path);
    rejects("an opener lost", || back(&Vec::new()));
}

/// q₁ · q₂'s check: ✔ within ORTHOGONAL either side of zero, the bound itself included, ✖ past it; the window draws it.
#[test]
fn mock_windows_open_chart_builder_marks_orthogonal_axes() {
    use chart_builder::footer::{mark, ORTHOGONAL};
    for d in [0.0, ORTHOGONAL, -ORTHOGONAL] {
        assert_eq!(mark(d), "✔", "{d}");
    }
    for d in [ORTHOGONAL.next_up(), -ORTHOGONAL.next_up(), 0.5] {
        assert_eq!(mark(d), "✖", "{d}");
    }
    let mut q = [[0.0; engine::contract::sim_config::LATENT_DIM]; 2];
    q[0][0] = 1.0;
    q[1][0] = 1.0;
    q[1][1] = 1.0;
    let tilted = drawn(Window::ChartBuilder, |app| {
        app.windows.chart.axes[0].q = q[0];
        app.windows.chart.axes[1].q = q[1];
    });
    check_has(&tilted, &["0.707 ✖"], "a tilted pair");
    q[1][0] = 0.0;
    let square = drawn(Window::ChartBuilder, |app| {
        app.windows.chart.axes[0].q = q[0];
        app.windows.chart.axes[1].q = q[1];
    });
    check_has(&square, &["0.000 ✔"], "an orthogonal pair");
    // Both marks have a glyph in the monospace font the line is drawn in, so neither draws as a box.
    let ctx = egui::Context::default();
    crate::theme::install(&ctx);
    let mut out = ctx.run_ui(Default::default(), |_| {});
    out.textures_delta.clear();
    let drawn = |c: char| ctx.fonts_mut(|f| f.has_glyph(&egui::FontId::monospace(12.0), c));
    for c in ['✔', '✖'] {
        assert!(drawn(c), "{c} has no glyph");
    }
    rejects("a light ✓, which the font lacks", || assert!(drawn('✓')));
    rejects("a tilted pair marked orthogonal", || {
        check_has(&tilted, &["✔"], "a tilted pair")
    });
}

/// The Profiler marks its tab and its transport: the chosen tab alone selected; live or pause, never both; Capture never.
#[test]
fn mock_windows_open_profiler_marks_its_tab_and_transport() {
    let (mut app, mut h) = fresh();
    let ctx = h.ctx.clone();
    app.open_window(&ctx, Window::Profiler, None);
    let marked = |output: &egui::FullOutput, label: &str| -> bool {
        let t = toggled_all(output, label);
        assert_eq!(t.len(), 1, "{label}: {t:?}");
        t[0]
    };
    for (tab, live) in [(2, true), (4, false)] {
        app.windows.profiler.tab = tab;
        app.windows.profiler.live = live;
        settle(&mut h, &mut app);
        let output = h.frame(&mut app, Vec::new());
        let tabs: Vec<bool> = profiler::TAB_IDS
            .iter()
            .map(|(_, label)| marked(&output, label))
            .collect();
        let want: Vec<bool> = (0..profiler::TAB_IDS.len()).map(|i| i == tab).collect();
        assert_eq!(tabs, want, "tab {tab}");
        let transport = ["live", "pause", "Capture"].map(|l| marked(&output, l));
        assert_eq!(transport, [live, !live, false], "live {live}");
    }
    rejects("two tabs selected", || {
        let output = h.frame(&mut app, Vec::new());
        assert!(marked(&output, "Timeline"))
    });
}

/// The console's filters: warnings and errors carry their counts, as the footer counts them; all and info do not.
#[test]
fn mock_windows_open_console_filters_carry_their_counts() {
    let names = drawn(Window::Console, |app| {
        let engine = app.side().engine();
        engine.raise_warning();
        engine.raise_warning();
        engine.raise_error();
    });
    check_has(
        &names,
        &["⚠ warnings 2", "× errors 1"],
        "the counted filters",
    );
    let exact = |want: &str| assert!(names.iter().any(|n| n == want), "no `{want}` in {names:?}");
    exact("all");
    exact("info");
    rejects("a warnings filter without its count", || exact("warnings"));
}

/// The Inspector marks its tab and its bodies or sphere view: one of each pair selected.
#[test]
fn mock_windows_open_inspector_marks_its_tab_and_view() {
    let (mut app, mut h) = fresh();
    let ctx = h.ctx.clone();
    app.open_window(&ctx, Window::Inspector, None);
    let marked = |output: &egui::FullOutput, label: &str| -> bool {
        let t = toggled_all(output, label);
        assert_eq!(t.len(), 1, "{label}: {t:?}");
        t[0]
    };
    // The Trajectory panel has its own sphere: the window's is the one at its place.
    let at = |app: &App<MockSide>, output: &egui::FullOutput, id: &str, label: &str| -> bool {
        let c = app.keyboard.place_of(id).expect("placed").rect.center();
        let update = output
            .platform_output
            .accesskit_update
            .as_ref()
            .expect("AccessKit is on");
        let hits: Vec<bool> = update
            .nodes
            .iter()
            .filter(|(_, n)| n.label() == Some(label))
            .filter(|(_, n)| {
                n.bounds().is_some_and(|b| {
                    b.contains(egui::accesskit::Point::new(c.x as f64, c.y as f64))
                })
            })
            .map(|(_, n)| n.toggled() == Some(egui::accesskit::Toggled::True))
            .collect();
        assert_eq!(hits.len(), 1, "{label} at {c:?}: {hits:?}");
        hits[0]
    };
    for (create, sphere) in [(false, true), (true, false)] {
        app.windows.inspector.create = create;
        app.windows.inspector.sphere = sphere;
        settle(&mut h, &mut app);
        let output = h.frame(&mut app, Vec::new());
        let got = [
            marked(&output, "Inspect"),
            marked(&output, "Create & locate"),
            at(&app, &output, inspector::BODIES, "bodies"),
            at(&app, &output, inspector::SPHERE, "sphere"),
        ];
        assert_eq!(got, [!create, create, !sphere, sphere]);
    }
    rejects("both views selected", || {
        let output = h.frame(&mut app, Vec::new());
        assert!(at(&app, &output, inspector::SPHERE, "sphere"))
    });
}

/// Each shape's geometry, colours aside: circles, segments and paths.
fn geometry(shapes: &[egui::Shape]) -> Vec<String> {
    shapes
        .iter()
        .filter_map(|s| match s {
            egui::Shape::Circle(c) => Some(format!("circle {:?} {}", c.center, c.radius)),
            egui::Shape::LineSegment { points, .. } => Some(format!("segment {points:?}")),
            egui::Shape::Path(p) => Some(format!("path {:?}", p.points)),
            _ => None,
        })
        .collect()
}

/// A hover over pane 2's sphere under a panned and zoomed constructor view. Pass criterion, written before the run: a
/// hover at the drawn place of one of the orbit's shape points puts the cursor on a state at that point, and the ring
/// is drawn at the drawn place of the state at the cursor, within 0.01 points. Control: placing both through the
/// default map fails.
#[test]
fn sphere_hover_follows_the_constructor_view() {
    use crate::explore::trajectory::PanZoom;
    use crate::windows::inspector::pane_canonical::SphereMap;
    let view = PanZoom {
        centre: [0.35, -0.2],
        zoom: 0.6,
    };
    let check = |placed: &dyn Fn(egui::Rect) -> SphereMap| {
        let (mut app, mut h) = fresh();
        let ctx = h.ctx.clone();
        app.open_window(&ctx, Window::Inspector, None);
        let sample = a_sample();
        app.windows.inspector.seed(Some(&sample));
        // The picked orbit keeps one shape (a collapse from rest): spread its path over the sphere, one turn across
        // and a swing about the equator, so each state has a point of its own.
        let mut orbit = orbit_of(&sample);
        let n = orbit.shape.len() as f64;
        for (k, p) in orbit.shape.iter_mut().enumerate() {
            let u = k as f64 / n;
            *p = [
                std::f64::consts::TAU * u,
                std::f64::consts::FRAC_PI_2 + 0.8 * (3.0 * std::f64::consts::TAU * u).sin(),
            ];
        }
        app.windows.inspector.opened(Some(orbit.clone()));
        app.windows.inspector.sphere = true;
        app.windows.inspector.constructor.view = view;
        settle(&mut h, &mut app);
        let rect = app
            .keyboard
            .place_of(inspector::PANE_IDS[1].0)
            .expect("pane 2 placed")
            .rect;
        let (drawn, map) = (SphereMap::viewed(rect, view), placed(rect));
        // A state well inside the drawn area, off the first, whose own point is its nearest.
        let i = (1..orbit.shape.len())
            .rev()
            .find(|&i| {
                let p = orbit.shape[i];
                drawn
                    .area
                    .shrink(10.0)
                    .contains(drawn.at_angles(p[0], p[1]))
                    && inspector::timeline::jump_to(&orbit, p) == Some(orbit.times[i])
            })
            .expect("a state on the drawn map");
        let p = orbit.shape[i];
        let _ = h.frame(
            &mut app,
            vec![Event::PointerMoved(map.at_angles(p[0], p[1]))],
        );
        let shapes = super::support::shapes(&mut h, &mut app);
        let t = app.view.inspector.t_cursor;
        let at = orbit.shape[orbit.index_at(t)];
        assert!(
            (at[0] - p[0]).abs() < 1e-9 && (at[1] - p[1]).abs() < 1e-9,
            "the hover put the cursor at {at:?}, not the hovered state's {p:?}"
        );
        let ring = map.at_angles(at[0], at[1]);
        assert!(
            shapes.iter().any(|s| matches!(s, egui::Shape::Circle(c)
                if c.radius == 4.0 && c.center.distance(ring) < 0.01)),
            "no ring at {ring:?}"
        );
    };
    check(&|rect| SphereMap::viewed(rect, view));
    rejects("the default map", || check(&SphereMap::new));
}

/// The Inspector's three panes: square, side by side a spacing apart, a third of the window each; pane 1 the IC, pane
/// 2 the canonical representative as bodies or the sphere, pane 3 real space, each drawn by its function on its rect.
#[test]
fn mock_windows_open_inspector_panes_drawn_by_their_functions() {
    let (mut app, mut h) = fresh();
    let ctx = h.ctx.clone();
    app.open_window(&ctx, Window::Inspector, None);
    let (sim, _) = state(0.0);
    let sample = crate::mock::sample::sample(&sim.plane, [0.4, 0.6], 0.0, 10.0);
    app.windows.inspector.seed(Some(&sample));
    app.windows.inspector.opened(Some(orbit_of(&sample)));
    let orbit = app.windows.inspector.orbit.clone().expect("an orbit");
    app.view.inspector.t_cursor = 0.3 * orbit.span();
    let window = windows::rect(Window::Inspector, &layout(&h));
    let spacing = egui::Context::default()
        .global_style()
        .spacing
        .item_spacing
        .x;
    for sphere in [false, true] {
        app.windows.inspector.sphere = sphere;
        settle(&mut h, &mut app);
        let drawn = geometry(&super::support::shapes(&mut h, &mut app));
        let pane = |k: usize| {
            app.keyboard
                .place_of(inspector::PANE_IDS[k].0)
                .expect("a pane placed")
                .rect
        };
        let panes = [pane(0), pane(1), pane(2)];
        for (k, r) in panes.iter().enumerate() {
            assert!((r.width() - r.height()).abs() < 0.01, "pane {k}: {r:?}");
            assert!(
                r.width() > window.width() / 4.0,
                "pane {k}: {r:?} in {window:?}"
            );
            if k > 0 {
                assert_eq!(r.min.y, panes[0].min.y);
                assert!(
                    (r.min.x - panes[k - 1].max.x - spacing).abs() < 0.01,
                    "{panes:?}"
                );
            }
        }
        let st = &app.windows.inspector;
        let i = orbit.index_at(app.view.inspector.t_cursor);
        let want = [
            geometry(&super::mock_windows_drawn::painted(|ui| {
                use crate::windows::inspector::{pane_ic, pane_real};
                let ic = st.ic.expect("pane 1 holds an IC");
                let canvas = pane_ic::canvas_of(panes[0], &ic);
                pane_ic::draw(ui, &canvas, &ic, &pane_real::ghosts(&ic, &orbit, i))
            })),
            geometry(&super::mock_windows_drawn::painted(|ui| {
                let ic = st.ic.expect("pane 1 holds an IC");
                inspector::draw_pane_2(ui, panes[1], &ic, (sphere, &Default::default()), None)
            })),
            geometry(&super::mock_windows_drawn::painted(|ui| {
                crate::windows::inspector::pane_real::draw(
                    ui,
                    panes[2],
                    &orbit,
                    i,
                    &Default::default(),
                    look_of(&app),
                )
            })),
        ];
        let check = |k: usize, want: &[String]| {
            assert!(!want.is_empty(), "pane {k} draws nothing");
            for g in want {
                assert!(
                    drawn.contains(g),
                    "pane {k} (sphere {sphere}): {g} not drawn"
                );
            }
        };
        for (k, w) in want.iter().enumerate() {
            check(k, w);
        }
        rejects("pane 1 drawn as real space", || {
            let other = geometry(&super::mock_windows_drawn::painted(|ui| {
                crate::windows::inspector::pane_real::draw(
                    ui,
                    panes[0],
                    &orbit,
                    i,
                    &Default::default(),
                    look_of(&app),
                )
            }));
            check(0, &other)
        });
    }
}

/// The Inspector's Locate row: each that acts is enabled with an IC, and none without one.
#[test]
fn mock_windows_open_inspector_locate_enabled_with_an_ic() {
    let (mut app, mut h) = fresh();
    let ctx = h.ctx.clone();
    app.open_window(&ctx, Window::Inspector, None);
    let enabled = |app: &App<MockSide>, output: &egui::FullOutput, id: &str, label: &str| -> bool {
        let c = app.keyboard.place_of(id).expect("placed").rect.center();
        let update = output
            .platform_output
            .accesskit_update
            .as_ref()
            .expect("AccessKit is on");
        let hits: Vec<bool> = update
            .nodes
            .iter()
            .filter(|(_, n)| n.label() == Some(label))
            .filter(|(_, n)| {
                n.bounds().is_some_and(|b| {
                    b.contains(egui::accesskit::Point::new(c.x as f64, c.y as f64))
                })
            })
            .map(|(_, n)| !n.is_disabled())
            .collect();
        assert_eq!(hits.len(), 1, "{label} at {c:?}: {hits:?}");
        hits[0]
    };
    let mut rows = Vec::new();
    for ic in [None, Some(a_sample())] {
        app.windows.inspector.seed(ic.as_ref());
        settle(&mut h, &mut app);
        let output = h.frame(&mut app, Vec::new());
        let row: Vec<bool> = inspector::LOCATE_IDS
            .iter()
            .map(|(id, label, _)| enabled(&app, &output, id, label))
            .collect();
        rows.push(row);
    }
    let acts: Vec<bool> = inspector::LOCATE_IDS.iter().map(|l| l.2).collect();
    assert_eq!(rows, [vec![false; acts.len()], acts.clone()]);
    rejects("Locate enabled with no IC", || assert_eq!(rows[0], acts));
}

/// The AccessKit nodes named `name` (a label or a value), top to bottom: each node's bounds (in points) and whether it
/// is selected.
fn nodes(output: &egui::FullOutput, name: &str) -> Vec<(egui::Rect, bool)> {
    let update = output
        .platform_output
        .accesskit_update
        .as_ref()
        .expect("AccessKit is on");
    let mut found: Vec<(egui::Rect, bool)> = update
        .nodes
        .iter()
        .filter(|(_, n)| n.label() == Some(name) || n.value() == Some(name))
        .filter_map(|(_, n)| {
            let b = n.bounds()?;
            let rect = egui::Rect::from_min_max(
                egui::pos2(b.x0 as f32, b.y0 as f32),
                egui::pos2(b.x1 as f32, b.y1 as f32),
            );
            Some((rect, n.toggled() == Some(egui::accesskit::Toggled::True)))
        })
        .collect();
    found.sort_by(|a, b| a.0.min.y.total_cmp(&b.0.min.y));
    found
}

/// The console: its chosen filter alone selected; its rows a row's height apart, so the list scrolls to a row by its
/// index; and its list down to the window's foot, no line under it.
#[test]
fn mock_windows_open_console_marks_its_filter_and_lays_out_its_rows() {
    let (mut app, mut h) = fresh();
    let ctx = h.ctx.clone();
    for _ in 0..40 {
        app.side().engine().raise_warning();
    }
    app.open_window(&ctx, Window::Console, None);
    settle(&mut h, &mut app);
    // The filters, by their places.
    for (k, (_, filter, _, _)) in console::FILTER_IDS.iter().enumerate() {
        app.windows.console.filter = *filter;
        settle(&mut h, &mut app);
        let output = h.frame(&mut app, Vec::new());
        let marks: Vec<bool> = console::FILTER_IDS
            .iter()
            .map(|(id, _, _, _)| {
                let c = app.keyboard.place_of(id).expect("placed").rect.center();
                let update = output.platform_output.accesskit_update.as_ref().unwrap();
                let hits: Vec<bool> = update
                    .nodes
                    .iter()
                    .filter(|(_, n)| {
                        n.bounds().is_some_and(|b| {
                            b.contains(egui::accesskit::Point::new(c.x as f64, c.y as f64))
                        }) && n.role() == egui::accesskit::Role::Button
                    })
                    .map(|(_, n)| n.toggled() == Some(egui::accesskit::Toggled::True))
                    .collect();
                assert_eq!(hits.len(), 1, "{id}: {hits:?}");
                hits[0]
            })
            .collect();
        let want: Vec<bool> = (0..console::FILTER_IDS.len()).map(|i| i == k).collect();
        assert_eq!(marks, want, "{filter:?}");
    }
    app.windows.console.filter = console::Filter::All;
    // Scrolled to row k, row k's message tops the list, as row 0 does unscrolled, and the row after it does not. Only
    // the rows shown are laid out (R-463), so each row is told by its own line, newest first.
    const LINES: usize = 40;
    for i in 0..LINES {
        app.log_warning(format!("line {i}"));
    }
    let line = |k: usize| format!("line {}", LINES - 1 - k);
    let mut tops = Vec::new();
    let mut nexts = Vec::new();
    for k in [0, 3, 7] {
        app.windows.console.top_row = k;
        app.windows.console.scroll_pending = true;
        settle(&mut h, &mut app);
        let output = h.frame(&mut app, Vec::new());
        let list = app.keyboard.place_of(console::LOG).expect("placed").rect;
        // In the list: the footer shows the latest line as well.
        let in_list = |name: &str| -> Vec<_> {
            let found = nodes(&output, name);
            found
                .into_iter()
                .filter(|r| list.contains(r.0.center()))
                .collect()
        };
        let rows = in_list(&line(k));
        assert_eq!(rows.len(), 1, "row {k} drawn: {rows:?}");
        tops.push(rows[0].0.min.y - list.min.y);
        let next = in_list(&line(k + 1));
        assert_eq!(next.len(), 1, "row {k}'s next drawn: {next:?}");
        nexts.push(next[0].0.min.y - list.min.y);
    }
    let check = |tops: &[f32]| {
        for top in tops {
            assert!(
                (top - tops[0]).abs() < 0.5,
                "row k's top below the list's: {tops:?}"
            );
        }
    };
    check(&tops);
    // The control: a list one row off at row 3 and 7.
    let off = [tops[0], nexts[1], nexts[2]];
    rejects("a list scrolled to another row", || check(&off));
    // No foot line: the list takes the window down to its foot, the window's margin and stroke below it.
    let _ = h.frame(&mut app, Vec::new());
    let window = windows::rect(Window::Console, &layout(&h));
    let list = app.keyboard.place_of(console::LOG).expect("placed").rect;
    let style = h.ctx.global_style();
    let reserve = style.spacing.window_margin.bottom as f32 + style.visuals.window_stroke.width;
    let check = |list: egui::Rect| {
        assert!(
            (window.max.y - list.max.y - reserve).abs() < 0.5,
            "the list {list:?} in {window:?}, a reserve of {reserve}"
        )
    };
    check(list);
    // Control: the list one foot-line height short.
    let body = h
        .ctx
        .fonts_mut(|f| f.row_height(&egui::TextStyle::Body.resolve(&style)));
    let short = egui::Rect::from_min_max(list.min, list.max - egui::vec2(0.0, body));
    rejects("a list that leaves a foot line's room", || check(short));
}

/// The smallest AccessKit node of `role` under the centre of scope `id`'s place.
fn node_at(
    app: &App<MockSide>,
    output: &egui::FullOutput,
    id: &str,
    role: egui::accesskit::Role,
) -> egui::accesskit::Node {
    let c = app.keyboard.place_of(id).expect("placed").rect.center();
    let p = egui::accesskit::Point::new(c.x as f64, c.y as f64);
    let update = output
        .platform_output
        .accesskit_update
        .as_ref()
        .expect("AccessKit is on");
    update
        .nodes
        .iter()
        .filter(|(_, n)| n.role() == role && n.bounds().is_some_and(|b| b.contains(p)))
        .min_by(|a, b| {
            let area = |n: &egui::accesskit::Node| n.bounds().map_or(f64::MAX, |b| b.area());
            area(&a.1).total_cmp(&area(&b.1))
        })
        .map(|(_, n)| n.clone())
        .unwrap_or_else(|| panic!("no {role:?} at {id}"))
}

/// The Run window: each text field shows its own draft text; the occupant and the quality chosen are marked.
#[test]
fn mock_windows_open_run_fields_show_their_own_text_and_marks() {
    use egui::accesskit::Role;
    let (mut app, mut h) = fresh();
    let ctx = h.ctx.clone();
    app.open_window(&ctx, Window::Run, None);
    let fields: Vec<&run::Field> = run::FIELDS.iter().chain([&run::CEILING]).collect();
    for (k, t) in app.windows.run.text.iter_mut().enumerate() {
        *t = format!("v{k}");
    }
    let selected = |n: &egui::accesskit::Node| n.toggled() == Some(egui::accesskit::Toggled::True);
    let want: Vec<Option<String>> = (0..fields.len()).map(|k| Some(format!("v{k}"))).collect();
    let own = |shown: &[Option<String>]| assert_eq!(shown, want, "each field its own text");
    let mut last = Vec::new();
    use crate::windows::quality::Mode;
    for (regularisation, quality) in [
        (run::Regularisation::AarsethZare, Mode::Auto),
        (run::Regularisation::Heggie, Mode::Custom),
    ] {
        app.set_field(engine::contract::set_field::SetField {
            edit: engine::contract::set_field::Edit::Sim(
                engine::contract::set_field::SimField::Integrator(run::Integrator {
                    regularisation,
                    ..run::Integrator::default()
                }),
            ),
            no_history: false,
        });
        app.windows.run.quality.mode = quality;
        let mut shown = Vec::new();
        for f in &fields {
            // Each field scrolled into view in turn, its text read where it is drawn.
            app.view.focus.path = vec![
                windows::entry(Window::Run).scope.to_owned(),
                f.section.to_owned(),
                f.id.to_owned(),
            ];
            settle(&mut h, &mut app);
            let output = h.frame(&mut app, Vec::new());
            shown.push(
                node_at(&app, &output, f.id, Role::TextInput)
                    .value()
                    .map(str::to_owned),
            );
        }
        own(&shown);
        last = shown;
        app.view.focus.path = vec![
            windows::entry(Window::Run).scope.to_owned(),
            run::INTEGRATION.to_owned(),
            run::HEGGIE.to_owned(),
        ];
        settle(&mut h, &mut app);
        let output = h.frame(&mut app, Vec::new());
        let heggie = [run::HEGGIE, run::AARSETH]
            .map(|id| selected(&node_at(&app, &output, id, Role::Button)));
        app.view.focus.path = vec![
            windows::entry(Window::Run).scope.to_owned(),
            run::REFINEMENT.to_owned(),
            run::QUALITY_AUTO.to_owned(),
        ];
        settle(&mut h, &mut app);
        let output = h.frame(&mut app, Vec::new());
        let auto = [run::QUALITY_AUTO, run::QUALITY_CUSTOM]
            .map(|id| selected(&node_at(&app, &output, id, Role::Button)));
        let is_heggie = regularisation == run::Regularisation::Heggie;
        let is_auto = quality == Mode::Auto;
        assert_eq!(heggie, [is_heggie, !is_heggie], "{regularisation:?}");
        assert_eq!(auto, [is_auto, !is_auto], "{quality:?}");
    }
    rejects("a field showing another's text", || {
        last.swap(0, 1);
        own(&last)
    });
}

/// Display: the stages in order, an arrow between each two; the chosen style and simulation alone marked; each check
/// box showing its own setting.
#[test]
fn mock_windows_open_display_draws_its_order_and_marks() {
    use egui::accesskit::{Role, Toggled};
    let (mut app, mut h) = fresh();
    let ctx = h.ctx.clone();
    app.open_window(&ctx, Window::Display, None);
    settle(&mut h, &mut app);
    let output = h.frame(&mut app, Vec::new());
    // The order line: each stage, then an arrow, in reading order (it wraps), the stages alone at the ends.
    let mut line: Vec<(egui::Pos2, String)> = display::ORDER
        .iter()
        .chain(["→"].iter())
        .flat_map(|s| {
            nodes(&output, s)
                .into_iter()
                .map(|n| (n.0.left_center(), s.to_string()))
        })
        .collect();
    let row = |p: egui::Pos2| (p.y / 4.0).round();
    line.sort_by(|a, b| row(a.0).total_cmp(&row(b.0)).then(a.0.x.total_cmp(&b.0.x)));
    let got: Vec<&str> = line.iter().map(|(_, s)| s.as_str()).collect();
    let mut want = Vec::new();
    for (i, s) in display::ORDER.iter().enumerate() {
        if i > 0 {
            want.push("→");
        }
        want.push(*s);
    }
    assert_eq!(got, want, "the order line");
    let ticked = |n: &egui::accesskit::Node| n.toggled() == Some(Toggled::True);
    let focus_on = |app: &mut App<MockSide>, section: &str, id: &str| {
        app.view.focus.path = vec![
            windows::entry(Window::Display).scope.to_owned(),
            section.to_owned(),
            id.to_owned(),
        ];
    };
    for (print, scale, simulation, clamp, cross) in
        [(true, 2, 2, false, true), (false, 0, 4, true, false)]
    {
        let s = &mut app.windows.display;
        (s.print, s.scale, s.simulation) = (print, scale, simulation);
        (s.gamut_clamp, s.crosshair) = (clamp, cross);
        focus_on(&mut app, display::OVERLAYS, display::CROSSHAIR);
        settle(&mut h, &mut app);
        for _ in 0..4 {
            let _ = h.frame(&mut app, Vec::new());
            settle(&mut h, &mut app);
        }
        let output = h.frame(&mut app, Vec::new());
        // By label, not place: the page under the window has buttons where a wrapped row lands.
        let update = output.platform_output.accesskit_update.as_ref().unwrap();
        let buttons = |items: &[(&str, &str)]| -> Vec<bool> {
            items
                .iter()
                .map(|(id, label)| {
                    let c = app.keyboard.place_of(id).expect("placed").rect.center();
                    let p = egui::accesskit::Point::new(c.x as f64, c.y as f64);
                    let (_, n) = update
                        .nodes
                        .iter()
                        .find(|(_, n)| {
                            n.role() == Role::Button
                                && n.label() == Some(label)
                                && n.bounds().is_some_and(|b| b.contains(p))
                        })
                        .unwrap_or_else(|| panic!("no button {label}"));
                    ticked(n)
                })
                .collect()
        };
        assert_eq!(buttons(&display::PRINT_MODES), [!print, print], "print");
        let want: Vec<bool> = (0..display::SCALES.len()).map(|i| i == scale).collect();
        assert_eq!(buttons(&display::SCALES), want, "scale {scale}");
        let want: Vec<bool> = (0..display::SIMULATIONS.len())
            .map(|i| i == simulation)
            .collect();
        assert_eq!(buttons(&display::SIMULATIONS), want, "simulation");
        let boxes = ["clamp", "cursor crosshair"].map(|label| {
            let (_, n) = update
                .nodes
                .iter()
                .find(|(_, n)| n.role() == Role::CheckBox && n.label() == Some(label))
                .unwrap_or_else(|| panic!("no box {label}"));
            ticked(n)
        });
        assert_eq!(boxes, [clamp, cross]);
    }
    rejects("an arrow before the first stage", || {
        let mut w = want.clone();
        w.insert(0, "→");
        assert_eq!(got, w)
    });
}

/// The Trajectory panel's Open full viewer… and IC Inspector… open the Inspector, by click or Enter, each its opener
/// (render_gui_spec §G2: "both open §G8"; code review 5529823383, finding 3).
#[test]
fn mock_windows_open_the_trajectory_panels_two_openers() {
    use crate::explore::trajectory;
    for (id, label) in [
        (trajectory::VIEWER, "Open full viewer…"),
        (trajectory::INSPECTOR, "IC Inspector…"),
    ] {
        // A click.
        let (mut app, mut h) = fresh();
        click(&mut h, &mut app, label);
        settle(&mut h, &mut app);
        assert!(app.is_open(Window::Inspector), "{label} clicked");
        click_scope(&mut h, &mut app, "inspector_close");
        settle(&mut h, &mut app);
        let tree = app.keyboard.tree(app.view.mode);
        assert_eq!(
            app.view.focus.path,
            tree.path_to(id),
            "{label}: × back on it"
        );
        // Enter.
        let (mut app, mut h) = fresh();
        let other = if id == trajectory::VIEWER {
            trajectory::INSPECTOR
        } else {
            trajectory::VIEWER
        };
        let (want, wrong) = {
            let tree = app.keyboard.tree(app.view.mode);
            (tree.path_to(id), tree.path_to(other))
        };
        app.view.focus.path = want.clone();
        keys_on(&mut h, &mut app);
        press(&mut h, &mut app, Key::Enter, Modifiers::NONE);
        settle(&mut h, &mut app);
        assert!(app.is_open(Window::Inspector), "Enter on {label}");
        // Esc goes up from the landing to its section, then closes the window.
        for _ in 0..2 {
            press(&mut h, &mut app, Key::Escape, Modifiers::NONE);
        }
        settle(&mut h, &mut app);
        assert!(!app.is_open(Window::Inspector));
        let back = |path: &[String]| assert_eq!(path, want.as_slice(), "{label}: Esc back on it");
        back(&app.view.focus.path);
        rejects("the focus back on the other opener", || back(&wrong));
    }
}

/// The Profiler's fast-math line names the setting and the compute stage's compiled mode as the trace records them
/// (serde's snake_case; code review 5529823383, finding 7).
#[test]
fn mock_windows_open_profiler_fast_math_line_uses_the_wire_names() {
    use engine::contract::profile::{CompiledModes, FastMath, FastMathRecord, StageMode};
    let record = |setting, compute: Option<StageMode>| FastMathRecord {
        setting,
        compiled: compute.map(|c| CompiledModes {
            compute: c,
            vertex: StageMode::Off,
            fragment: StageMode::Off,
        }),
        driver_unverified: false,
    };
    let line = profiler::fast_math_line;
    assert_eq!(
        line(&record(FastMath::On, Some(StageMode::Unknown))),
        "compute fast-math: on · compiled unknown"
    );
    assert_eq!(
        line(&record(FastMath::Off, None)),
        "compute fast-math: off · compiled —"
    );
    for mode in [StageMode::Off, StageMode::On, StageMode::Unknown] {
        let wire = serde_json::to_value(mode).unwrap();
        let got = line(&record(FastMath::Off, Some(mode)));
        assert!(got.ends_with(wire.as_str().unwrap()), "{got}");
    }
    let got = line(&record(FastMath::On, Some(StageMode::On)));
    rejects("a Debug name on the line", || assert!(got.contains("On")));
}

/// Run's Refinement: frame budget, max depth, E and the ceiling first, then the Custom fields N and FTLE.
#[test]
fn mock_windows_open_run_refinement_items_come_before_the_custom_frame() {
    let (mut app, mut h) = fresh();
    let ctx = h.ctx.clone();
    app.open_window(&ctx, Window::Run, None);
    // Focused on the last field, the Refinement section is in view.
    app.view.focus.path = vec![
        windows::entry(Window::Run).scope.to_owned(),
        run::REFINEMENT.to_owned(),
        run::CEILING.id.to_owned(),
    ];
    settle(&mut h, &mut app);
    let output = h.frame(&mut app, Vec::new());
    let top = |name: &str| {
        let found = nodes(&output, name);
        assert_eq!(found.len(), 1, "{name}: {found:?}");
        found[0].0.min.y
    };
    let custom = top(run::QUALITY_FIELDS[3].1);
    let fields: Vec<&str> = run::QUALITY_FIELDS[..3]
        .iter()
        .map(|f| f.1)
        .chain([run::CEILING.name])
        .collect();
    assert_eq!(fields.len(), 4);
    let above = |field: f32, custom: f32| assert!(field < custom, "{field} not above {custom}");
    for f in &fields {
        above(top(f), custom);
    }
    assert!(top("FTLE") > custom);
    rejects("a field below the Custom fields", || {
        above(custom + 1.0, custom)
    });
}

/// Run's T_horizon is SimConfig's horizon: seeded from the snapshot when the window opens, sent on Recompute as one
/// undoable SimField::Horizon (gui review 5529720235, finding 5).
#[test]
fn mock_windows_open_run_t_horizon_is_the_contracts_horizon() {
    use engine::contract::set_field::{Edit, SimField};
    use engine::contract::sim_config::Horizon;
    // The edit: none while the draft is the horizon, one undoable Horizon edit once it differs.
    let mut d = run::Draft::default();
    d.seed(&Horizon::at(80.0));
    assert_eq!(d.t_horizon, 80.0);
    assert_eq!(run::horizon_edit(&d, &Horizon::at(80.0)), None);
    let edit = run::horizon_edit(&d, &Horizon::at(50.0)).expect("an edit");
    assert_eq!(edit.edit, Edit::Sim(SimField::Horizon(Horizon::at(80.0))));
    assert!(!edit.no_history, "undoable (R-69)");
    // On the mock: the window opens on the snapshot's T; the arrows move the draft; Recompute sends it.
    let (mut app, mut h) = fresh();
    let t0 = app.snapshot().sim.horizon.t;
    app.windows.run.t_horizon = 123.0;
    let ctx = h.ctx.clone();
    app.open_window(&ctx, Window::Run, None);
    assert_eq!(app.windows.run.t_horizon, t0, "seeded from the snapshot");
    settle(&mut h, &mut app);
    let depth = app.snapshot().history.undo_depth;
    app.windows.run.t_horizon = 100.0;
    // Recompute, scrolled into view by the focus, then clicked.
    app.view.focus.path = vec![
        windows::entry(Window::Run).scope.to_owned(),
        run::ACTIONS.to_owned(),
        run::RECOMPUTE.to_owned(),
    ];
    settle(&mut h, &mut app);
    click(&mut h, &mut app, "Recompute");
    settle(&mut h, &mut app);
    let snap = app.snapshot().clone();
    let sent = |t: f64| assert_eq!(t, 100.0, "the horizon after Recompute");
    sent(snap.sim.horizon.t);
    assert_eq!(snap.history.undo_depth, depth + 1, "one undoable edit");
    rejects("a Recompute that sends nothing", || sent(t0));
}

/// The Inspector's own ghost, play and step (§G8): the gauge ghost runs on the frames'
/// seconds, a step a second and a second held, wrapping, and a held stage keeps still; play runs the timeline at one `t` a
/// second to the orbit's end and stops, play at the end starting over; step moves a point of the path, kept on it, and
/// pauses; with no IC none acts.
#[test]
fn mock_windows_open_inspector_ghost_play_and_step() {
    use crate::windows::inspector::pane_canonical::{stage_at, HOLD_END};
    let (sim, _) = state(0.0);
    let sample = crate::mock::sample::sample(&sim.plane, [0.4, 0.6], 0.0, 10.0);
    let mut s = opened_on(&sample);
    let orbit = s.orbit.clone().expect("an orbit");
    let (span, times) = (orbit.span(), orbit.times.clone());
    let (mut kept, mut edits) = (Default::default(), Vec::new());
    let mut t = 0.0;
    // The ghost: off, nothing moves; on, it runs with the seconds.
    assert!(!s.moving());
    inspector::activate(inspector::GHOST, &mut s, &mut t, &mut kept, &mut edits);
    assert!(s.ghost && s.moving());
    s.advance(10.0, &mut t);
    s.advance(11.5, &mut t);
    assert!((s.ghost_clock - 1.5).abs() < 1e-9, "{}", s.ghost_clock);
    assert_eq!(s.ghost_at(), (1, 0.5));
    assert_eq!(
        stage_at(4.5),
        (4, 0.0),
        "the last second holds the representative"
    );
    assert_eq!(stage_at(HOLD_END + 0.25), (0, 0.25), "it wraps");
    // A held stage keeps still, and the window asks for no frames for it.
    s.ghost_stage = Some(2);
    assert!(!s.moving());
    let held = s.ghost_clock;
    s.advance(13.0, &mut t);
    assert_eq!((s.ghost_clock, s.ghost_at()), (held, (2, 0.0)));
    s.ghost_stage = None;
    s.advance(13.0 + HOLD_END, &mut t);
    assert!(
        (s.ghost_clock - held).abs() < 1e-9,
        "a full run returns to the start"
    );
    inspector::activate(inspector::GHOST, &mut s, &mut t, &mut kept, &mut edits);
    assert!(!s.ghost && !s.moving());
    // Play to the end, then stop; play at the end starts over.
    inspector::activate(inspector::PLAY, &mut s, &mut t, &mut kept, &mut edits);
    assert!(s.playing && s.moving());
    let base = 13.0 + HOLD_END;
    s.advance(base + 0.5, &mut t);
    assert!((t - 0.5).abs() < 1e-12, "{t}");
    s.advance(base + 0.5 + span, &mut t);
    assert_eq!((t, s.playing), (span, false));
    inspector::activate(inspector::PLAY, &mut s, &mut t, &mut kept, &mut edits);
    assert_eq!((t, s.playing), (0.0, true));
    inspector::activate(inspector::PLAY, &mut s, &mut t, &mut kept, &mut edits);
    assert!(!s.playing, "play again pauses");
    // Pausing short of the end keeps the time; play resumes from it.
    t = span / 2.0;
    inspector::activate(inspector::PLAY, &mut s, &mut t, &mut kept, &mut edits);
    assert_eq!((t, s.playing), (span / 2.0, true));
    // Step: a state of the path on and back, pausing, at the path's own times; kept on the path at its ends.
    t = times[3];
    inspector::activate(inspector::STEP, &mut s, &mut t, &mut kept, &mut edits);
    assert!(t == times[4] && !s.playing, "{t}");
    inspector::activate(inspector::STEP_BACK, &mut s, &mut t, &mut kept, &mut edits);
    inspector::activate(inspector::STEP_BACK, &mut s, &mut t, &mut kept, &mut edits);
    assert_eq!(t, times[2]);
    // Between two states, a step goes to the next one's time.
    t = 0.5 * (times[5] + times[6]);
    inspector::activate(inspector::STEP, &mut s, &mut t, &mut kept, &mut edits);
    assert_eq!(t, times[6]);
    t = 0.0;
    inspector::activate(inspector::STEP_BACK, &mut s, &mut t, &mut kept, &mut edits);
    assert_eq!(t, 0.0);
    t = *times.last().unwrap();
    inspector::activate(inspector::STEP, &mut s, &mut t, &mut kept, &mut edits);
    assert_eq!(t, *times.last().unwrap());
    // A path of one state: step holds.
    let mut one = opened_on(&sample);
    let mut short = orbit.clone();
    short.times.truncate(1);
    one.orbit = Some(short.clone());
    let mut t1 = 0.25;
    one.step(1, &mut t1);
    assert_eq!(t1, 0.25);
    // A path of two states: step goes from one to the other.
    short.times = times[..2].to_vec();
    one.orbit = Some(short);
    let mut t1 = 0.0;
    one.step(1, &mut t1);
    assert_eq!(t1, times[1]);
    // No IC: play and step do nothing, and nothing moves.
    let mut none = inspector::State::default();
    let mut t0 = 0.0;
    for id in [inspector::PLAY, inspector::STEP, inspector::STEP_BACK] {
        inspector::activate(id, &mut none, &mut t0, &mut kept, &mut edits);
    }
    assert_eq!(none, inspector::State::default());
    assert!(!none.moving());
    none.advance(1.0, &mut t0);
    none.advance(2.0, &mut t0);
    assert_eq!(t0, 0.0);
    rejects("a step of two states", || {
        let mut s = opened_on(&sample);
        let mut t = 0.0;
        s.step(1, &mut t);
        assert_eq!(t, times[2])
    });
}

/// In the app, the open Inspector plays by the frames' seconds, and asks for frames while it moves; closed,
/// it asks for none.
#[test]
fn mock_windows_open_inspector_plays_in_the_app() {
    use std::time::Duration;
    let delay = |out: &egui::FullOutput| out.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
    let (mut app, mut h) = fresh();
    let ctx = h.ctx.clone();
    let (sim, _) = state(0.0);
    let sample = crate::mock::sample::sample(&sim.plane, [0.4, 0.6], 0.0, 10.0);
    app.open_window(&ctx, Window::Inspector, None);
    app.windows.inspector.seed(Some(&sample));
    app.windows.inspector.opened(Some(orbit_of(&sample)));
    app.windows.inspector.playing = true;
    // The Trajectory panel shows no orbit (the pointer is off the figure), so only the Inspector moves.
    app.trajectory.turn = false;
    let mut last = h.frame(&mut app, Vec::new());
    for _ in 0..4 {
        last = h.frame(&mut app, Vec::new());
    }
    let t = app.view.inspector.t_cursor;
    assert!((t - 4.0 * crate::headless::FRAME_S).abs() < 1e-9, "{t}");
    let fast = Duration::from_secs_f64(1.0 / crate::mock::clock::MOCK_TICK_HZ);
    assert!(delay(&last) <= fast, "{:?}", delay(&last));
    app.windows.inspector.playing = false;
    let still = h.frame(&mut app, Vec::new());
    let check_idle = |out: &egui::FullOutput| assert!(delay(out) > fast, "{:?}", delay(out));
    check_idle(&still);
    app.windows.inspector.playing = true;
    let playing = h.frame(&mut app, Vec::new());
    rejects("the playing Inspector asking for no frames", || {
        check_idle(&playing)
    });
}

/// Ghost the gauge transform (§G8 pane 2): on, pane 2 carries the IC stepped through the gauge, drawn by
/// `draw_pane_2` at the ghost's stage on its rect, in place of the bodies; off, none of it. The held stage is moved
/// off the canonical gauge by the IC's own offset, so the ghost's geometry differs from the bodies'.
#[test]
fn mock_windows_open_inspector_ghosts_the_gauge_on_pane_2() {
    let (mut app, mut h) = fresh();
    let ctx = h.ctx.clone();
    app.open_window(&ctx, Window::Inspector, None);
    let (sim, _) = state(0.0);
    let sample = crate::mock::sample::sample(&sim.plane, [0.4, 0.6], 0.0, 10.0);
    app.windows.inspector.seed(Some(&sample));
    let mut ic = app.windows.inspector.ic.expect("an IC");
    ic.translate([0.7, -0.3]);
    ic.rotate(0.6, [0.0, 0.0]);
    ic.scale(3.0, [0.0, 0.0]);
    app.windows.inspector.ic = Some(ic);
    app.windows.inspector.ghost_stage = Some(2);
    let mut ghost_of = |on: bool| {
        app.windows.inspector.ghost = on;
        settle(&mut h, &mut app);
        let drawn = geometry(&super::support::shapes(&mut h, &mut app));
        let pane = app
            .keyboard
            .place_of(inspector::PANE_IDS[1].0)
            .expect("pane 2 placed")
            .rect;
        let bodies = geometry(&super::mock_windows_drawn::painted(|ui| {
            inspector::draw_pane_2(ui, pane, &ic, (false, &Default::default()), None)
        }));
        let want: Vec<String> = geometry(&super::mock_windows_drawn::painted(|ui| {
            inspector::draw_pane_2(ui, pane, &ic, (false, &Default::default()), Some((2, 0.0)))
        }))
        .into_iter()
        .filter(|g| !bodies.contains(g))
        .collect();
        assert!(
            want.len() > 6,
            "the ghost draws its own figure: {}",
            want.len()
        );
        (
            want.iter().filter(|g| drawn.contains(g)).count(),
            want.len(),
        )
    };
    let (on, total) = ghost_of(true);
    assert_eq!(on, total, "the ghost on pane 2");
    assert_eq!(ghost_of(false).0, 0, "no ghost while off");
    rejects("a ghost drawn while off", || {
        let (n, total) = ghost_of(false);
        assert_eq!(n, total)
    });
}

/// The Inspector with an IC draws §G8's controls and readouts: the ghost toggle by the panes, play and step on
/// the timeline, every readout of `readouts`, and the energy error and pair separation plots' headings; the transport's
/// glyphs are in the font its buttons use.
#[test]
fn mock_windows_open_inspector_draws_its_controls_and_readouts() {
    let (sim, _) = state(0.0);
    let sample = crate::mock::sample::sample(&sim.plane, [0.4, 0.6], 0.0, 10.0);
    let names = drawn(Window::Inspector, |app| {
        app.windows.inspector.seed(Some(&sample));
        let orbit = engine::inspector::readouts::compute_ic(&app.snapshot().sim, &sample.ic).ok();
        app.windows.inspector.opened(orbit);
    });
    let mut wants = vec![
        "ghost the gauge transform",
        "⏵",
        "⏴ step",
        "step ⏵",
        "listen",
        "Readouts",
        "At the cursor",
        "Energy error |ΔE/E| · pair separations",
        "Measurements",
    ];
    let ic = engine::inspector::ic_edit::PlainIc::of_latent(&sample.ic);
    let readouts = inspector::readouts::row(&ic, None, None);
    wants.extend(readouts.iter().map(|(n, _)| *n));
    check_has(&names, &wants, "the Inspector with an IC");
    let ctx = egui::Context::default();
    crate::theme::install(&ctx);
    let mut out = ctx.run_ui(Default::default(), |_| {});
    out.textures_delta.clear();
    let glyph = |c: char| ctx.fonts_mut(|f| f.has_glyph(&egui::FontId::proportional(14.0), c));
    for c in ['⏵', '⏴', '⏸'] {
        assert!(glyph(c), "{c} has no glyph");
    }
    rejects("a light ✓, which the font lacks", || assert!(glyph('✓')));
    rejects("an Inspector with no energy plot", || {
        check_has(&names, &["Energy error, drawn elsewhere"], "")
    });
}

#[test]
fn mock_windows_open_crosshair_spans_the_figure_through_the_cursor() {
    use crate::explore::hover_label::crosshair_lines;
    use eframe::egui::{pos2, Rect};
    let figure = Rect::from_min_max(pos2(10.0, 20.0), pos2(210.0, 120.0));
    let cursor = pos2(70.0, 90.0);
    let [h, v] = crosshair_lines(figure, cursor);
    assert_eq!(h, [pos2(10.0, 90.0), pos2(210.0, 90.0)]);
    assert_eq!(v, [pos2(70.0, 20.0), pos2(70.0, 120.0)]);
    rejects("a crosshair that misses the cursor", || {
        let [h, _] = crosshair_lines(figure, pos2(70.0, 91.0));
        assert_eq!(h[0].y, 90.0);
    });
}

mod footer_and_windows {
    use crate::app::App;
    use crate::capture::{PIXELS_PER_POINT, SIZE};
    use crate::headless::{Headless, Name};
    use crate::layout::Layout;
    use crate::mock::{MockEngine, MOCK_ERROR, MOCK_WARNING};
    use crate::side::{EngineSide, MockSide};
    use eframe::egui::{self, Event, Key, Modifiers, OutputCommand, PointerButton, Pos2};
    use engine::contract::profile;
    use engine::contract::render_state::Playhead;
    use engine::contract::set_field::{Edit, RenderField, SetField};
    use engine::contract::view_ui::{KeyMode, Window};

    const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
    const NONE: Modifiers = Modifiers::NONE;
    const SHIFT: Modifiers = Modifiers::SHIFT;
    const NAV: KeyMode = KeyMode::Navigation;
    const INTERACT: KeyMode = KeyMode::Interaction;
    /// §G3's breadcrumb separator, from its example "Manifold view › Navigate › zoom".
    const SEP: &str = " › ";

    /// §G3's big scopes, in Tab order, the footer last.
    const BIG: [&str; 8] = [
        "top bar",
        "Manifold view",
        "Figure",
        "Trajectory",
        "Compass",
        "Time",
        "Legend",
        "Footer",
    ];

    /// The seven windows the task builds, by their §G5, §G7, §G8 and §G12 names, as the Windows menu lists them.
    const WINDOWS: [(Window, &str); 7] = [
        (Window::Run, "Run"),
        (Window::Profiler, "Profiler"),
        (Window::Export, "Export & share"),
        (Window::Display, "Display"),
        (Window::Console, "Console"),
        (Window::ChartBuilder, "Chart builder"),
        (Window::Inspector, "Inspector"),
    ];

    /// Asserts that `check` panics: the check can fail.
    fn rejects(what: &str, check: impl FnOnce()) {
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(check));
        assert!(
            outcome.is_err(),
            "the check passed on {what}, which it must reject"
        );
    }

    fn mock_app() -> App<MockSide> {
        App::new(MockSide::new(MockEngine::frozen(), None), FORMAT)
    }

    fn headless() -> Headless {
        Headless::new(SIZE, PIXELS_PER_POINT)
    }

    fn layout() -> Layout {
        Layout::new(headless().screen(), PIXELS_PER_POINT)
    }

    /// An app and its headless context, one frame run.
    fn fresh() -> (App<MockSide>, Headless) {
        let mut app = mock_app();
        let mut h = headless();
        let _ = h.frame(&mut app, Vec::new());
        (app, h)
    }

    fn key_event(key: Key, pressed: bool, modifiers: Modifiers) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers,
        }
    }

    /// Presses and releases `key`, each its own frame, then one idle frame.
    fn press(h: &mut Headless, app: &mut App<MockSide>, key: Key, modifiers: Modifiers) {
        let _ = h.frame(app, vec![key_event(key, true, modifiers)]);
        let _ = h.frame(app, vec![key_event(key, false, modifiers)]);
        let _ = h.frame(app, Vec::new());
    }

    fn presses(
        h: &mut Headless,
        app: &mut App<MockSide>,
        key: Key,
        modifiers: Modifiers,
        n: usize,
    ) {
        for _ in 0..n {
            press(h, app, key, modifiers);
        }
    }

    /// A few idle frames: egui lays a new window out in an invisible sizing pass first.
    fn settle(h: &mut Headless, app: &mut App<MockSide>) {
        for _ in 0..4 {
            let _ = h.frame(app, Vec::new());
        }
    }

    /// Types `text` as a keyboard does: each character's key press with its text, then the release.
    fn type_text(h: &mut Headless, app: &mut App<MockSide>, text: &str) {
        for c in text.chars() {
            let (key, modifiers) = match c {
                '?' => (Key::Questionmark, SHIFT),
                ' ' => (Key::Space, NONE),
                c => (
                    Key::from_name(&c.to_uppercase().to_string()).expect("a letter key"),
                    NONE,
                ),
            };
            let _ = h.frame(
                app,
                vec![key_event(key, true, modifiers), Event::Text(c.to_string())],
            );
            let _ = h.frame(app, vec![key_event(key, false, modifiers)]);
        }
        let _ = h.frame(app, Vec::new());
    }

    /// The labels of the focused path, as the tree names them.
    fn labels(app: &App<MockSide>) -> Vec<String> {
        app.keyboard
            .tree(app.view.mode)
            .labels(&app.view.focus.path)
            .into_iter()
            .map(str::to_owned)
            .collect()
    }

    fn lower(s: &str) -> String {
        s.to_lowercase()
    }

    fn same(a: &str, b: &str) -> bool {
        lower(a) == lower(b)
    }

    fn check_path(got: &[String], want: &[&str], what: &str) {
        assert!(
            got.len() == want.len() && got.iter().zip(want).all(|(g, w)| same(g, w)),
            "{what}: the focus is {got:?}, the spec gives {want:?}"
        );
    }

    /// The window the focus is in, by its first label, or none.
    fn in_console(path: &[String]) -> bool {
        path.first().is_some_and(|w| same(w, "Console"))
    }

    /// The console scope a focus path is in, as the header orders them (A6's names): 0 the header bar, 1 the log. Read from
    /// the scope's label.
    fn section_of(path: &[String]) -> Option<usize> {
        if !in_console(path) {
            return None;
        }
        let s = lower(path.get(1)?);
        if s == "header" {
            Some(0)
        } else if s == "log" {
            Some(1)
        } else {
            None
        }
    }

    fn check_console_at(
        app: &App<MockSide>,
        section: usize,
        last: Option<&str>,
        mode: KeyMode,
        what: &str,
    ) {
        let path = labels(app);
        assert_eq!(
            section_of(&path),
            Some(section),
            "{what}: the focus is {path:?}"
        );
        if let Some(last) = last {
            assert!(
                path.last().is_some_and(|l| same(l, last)),
                "{what}: the focus is {path:?}, not on `{last}`"
            );
        }
        assert_eq!(app.view.focus.mode, mode, "{what}: the mode");
    }

    fn names(h: &mut Headless, app: &mut App<MockSide>) -> Vec<Name> {
        let out = h.frame(app, Vec::new());
        h.names(&out)
    }

    /// The names drawn inside `rect` (points).
    fn names_in(names: &[Name], rect: egui::Rect) -> Vec<Name> {
        let p = f64::from(PIXELS_PER_POINT);
        let [x0, y0, x1, y1] = [
            f64::from(rect.min.x) * p,
            f64::from(rect.min.y) * p,
            f64::from(rect.max.x) * p,
            f64::from(rect.max.y) * p,
        ];
        names
            .iter()
            .filter(|n| {
                n.rect.is_some_and(|r| {
                    r[0] >= x0 - 0.5 && r[1] >= y0 - 0.5 && r[2] <= x1 + 0.5 && r[3] <= y1 + 0.5
                })
            })
            .cloned()
            .collect()
    }

    fn texts(names: &[Name]) -> Vec<String> {
        names.iter().map(|n| n.name.clone()).collect()
    }

    /// The centre of the first name that reads exactly `text`, in points.
    fn centre_of(names: &[Name], text: &str) -> Option<Pos2> {
        let p = PIXELS_PER_POINT;
        names
            .iter()
            .filter(|n| n.name == text)
            .find_map(|n| n.rect)
            .map(|r| {
                egui::pos2(
                    ((r[0] + r[2]) / 2.0) as f32 / p,
                    ((r[1] + r[3]) / 2.0) as f32 / p,
                )
            })
    }

    fn click(h: &mut Headless, app: &mut App<MockSide>, pos: Pos2) {
        let button = |pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: NONE,
        };
        let _ = h.frame(app, vec![Event::PointerMoved(pos)]);
        let _ = h.frame(app, vec![button(true)]);
        let _ = h.frame(app, vec![button(false)]);
        let _ = h.frame(app, Vec::new());
    }

    /// The rect window `window` was drawn in, in points.
    fn window_rect(app: &App<MockSide>, window: Window) -> egui::Rect {
        app.keyboard
            .place_of(crate::windows::entry(window).scope)
            .expect("the window placed")
            .rect
    }

    /// A contract edit with history, which the contract logs as one `info` entry from `contract`.
    fn playhead_edit(t: f64) -> SetField {
        SetField {
            edit: Edit::Render(RenderField::Playhead(Playhead { t })),
            no_history: false,
        }
    }

    /// The focus after Shift+Tab from no focus (the footer), then Enter: the console opened by the footer.
    fn console_by_footer(h: &mut Headless, app: &mut App<MockSide>) {
        app.view.focus.path.clear();
        press(h, app, Key::Tab, SHIFT);
        check_path(&labels(app), &["Footer"], "Shift+Tab from no focus");
        press(h, app, Key::Enter, NONE);
        settle(h, app);
    }

    /// Walks to the top bar's `control` by the keys from no focus: Tab, Enter into the top bar, → along it.
    fn to_top_bar_control(h: &mut Headless, app: &mut App<MockSide>, control: &str) {
        app.view.focus.path.clear();
        press(h, app, Key::Tab, NONE);
        press(h, app, Key::Enter, NONE);
        for _ in 0..20 {
            if labels(app).last().is_some_and(|l| same(l, control)) {
                return;
            }
            press(h, app, Key::ArrowRight, NONE);
        }
        panic!(
            "no `{control}` in the top bar: the focus is {:?}",
            labels(app)
        );
    }

    /// Opens Windows › `entry` by the keys: Enter on Windows, ↓ to the entry, Enter.
    fn open_from_windows_menu(h: &mut Headless, app: &mut App<MockSide>, entry: &str) {
        to_top_bar_control(h, app, "Windows");
        press(h, app, Key::Enter, NONE);
        for _ in 0..10 {
            if labels(app).last().is_some_and(|l| same(l, entry)) {
                break;
            }
            press(h, app, Key::ArrowDown, NONE);
        }
        check_path(
            &labels(app),
            &["top bar", "Windows", entry],
            "Windows › entry",
        );
        press(h, app, Key::Enter, NONE);
        settle(h, app);
    }

    // --- the footer is big scope 8 ------------------------------------------------------------

    #[test]
    fn scope_tab_order_mock_footer_after_legend_then_the_top_bar() {
        let (mut app, mut h) = fresh();
        let mut seen = Vec::new();
        for _ in 0..9 {
            press(&mut h, &mut app, Key::Tab, NONE);
            seen.push(labels(&app));
        }
        for (i, path) in seen.iter().enumerate() {
            check_path(path, &[BIG[i % 8]], &format!("Tab {}", i + 1));
        }
        // Control: a tree without the footer scope, Tab from Legend wrapping to the top bar.
        rejects("Tab from Legend wrapping to the top bar", || {
            check_path(&seen[7], &["top bar"], "Tab from Legend")
        });
        // The first Shift+Tab from no focus goes to the footer; the next to Legend.
        let (mut app, mut h) = fresh();
        press(&mut h, &mut app, Key::Tab, SHIFT);
        let first = labels(&app);
        check_path(&first, &["Footer"], "Shift+Tab from no focus");
        rejects("Shift+Tab from no focus starting at Legend", || {
            check_path(&first, &["Legend"], "Shift+Tab")
        });
        press(&mut h, &mut app, Key::Tab, SHIFT);
        check_path(&labels(&app), &["Legend"], "Shift+Tab from the footer");
        // The footer's ring has the footer's rect to be drawn on: inside the bar at the bottom.
        press(&mut h, &mut app, Key::Tab, NONE);
        let _ = h.frame(&mut app, Vec::new());
        let place = app
            .keyboard
            .place_of(app.view.focus.path.last().unwrap())
            .expect("the footer placed");
        let footer = layout().footer;
        assert!(
            footer.expand(0.5).contains_rect(place.rect),
            "the footer scope's rect {:?} is not the footer's {footer:?}",
            place.rect
        );
    }

    // --- Enter on the footer opens the console, the focus on its header bar --------------------------

    #[test]
    fn mock_keyboard_enter_on_the_footer_opens_the_console_on_its_header_bar() {
        let (mut app, mut h) = fresh();
        assert!(!app.is_open(Window::Console), "the console opens closed");
        console_by_footer(&mut h, &mut app);
        assert!(app.is_open(Window::Console), "Enter on the footer");
        let path = labels(&app);
        check_path(&path, &["Console", "Header"], "Enter on the footer");
        check_console_at(&app, 0, Some("Header"), NAV, "Enter on the footer");
        rejects("a console that does not take the focus on Enter", || {
            check_path(&path, &["Footer"], "Enter on the footer")
        });
        rejects("a console landing on its first filter", || {
            check_path(&path, &["Console", "Header", "All"], "Enter on the footer")
        });
        // The breadcrumb names the console, drawn in the top bar.
        let n = names(&mut h, &mut app);
        let crumb = path.join(SEP);
        let top = names_in(&n, layout().top_bar);
        assert!(
            texts(&top).iter().any(|t| t.contains(&crumb)),
            "no breadcrumb `{crumb}` in the top bar"
        );
        // The ring has the header bar's rect to be drawn on, inside the console.
        let place = app
            .keyboard
            .place_of(app.view.focus.path.last().unwrap())
            .expect("the header bar placed");
        assert!(window_rect(&app, Window::Console).contains_rect(place.rect));
    }

    #[test]
    fn mock_keyboard_a_footer_click_opens_the_console_with_the_focus_and_esc_returns_it() {
        let (mut app, mut h) = fresh();
        click(
            &mut h,
            &mut app,
            crate::capture::footer_point(layout().footer),
        );
        settle(&mut h, &mut app);
        assert!(app.is_open(Window::Console), "a footer click");
        check_console_at(&app, 0, Some("Header"), NAV, "a footer click");
        // Esc in navigation mode, up to the console's top level and out: the console closes, the focus on the footer.
        let mut closed_after = None;
        for i in 1..=3 {
            press(&mut h, &mut app, Key::Escape, NONE);
            if !app.is_open(Window::Console) {
                closed_after = Some(i);
                break;
            }
            assert!(
                in_console(&labels(&app)),
                "Esc {i} left the console open without its focus"
            );
        }
        // The landing is the console's top level: the first Esc closes it.
        assert_eq!(closed_after, Some(1), "Esc on the header bar scope");
        let path = labels(&app);
        check_path(
            &path,
            &["Footer"],
            "Esc out of the console opened by a click",
        );
        assert_eq!(app.view.focus.mode, NAV);
    }

    #[test]
    fn mock_keyboard_enter_on_the_footer_takes_the_focus_into_a_console_an_error_opened() {
        let (mut app, mut h) = fresh();
        app.side().engine().raise_error();
        settle(&mut h, &mut app);
        assert!(app.is_open(Window::Console), "an error opens the console");
        console_by_footer(&mut h, &mut app);
        assert!(app.is_open(Window::Console), "Enter left the console open");
        check_console_at(
            &app,
            0,
            Some("Header"),
            NAV,
            "Enter on the footer, the console open",
        );
    }

    // --- Tab and Shift+Tab between the console's scopes, inside it ------------------------------------

    #[test]
    fn mock_keyboard_console_sections_in_tab_order_stay_inside() {
        let (mut app, mut h) = fresh();
        console_by_footer(&mut h, &mut app);
        // Tab: the log, then back to the header bar, each landing on the scope itself in navigation mode.
        let mut forward = Vec::new();
        for _ in 0..5 {
            press(&mut h, &mut app, Key::Tab, NONE);
            assert!(app.is_open(Window::Console));
            assert_eq!(app.view.focus.mode, NAV, "a Tab lands in navigation mode");
            assert_eq!(labels(&app).len(), 2, "a Tab lands on the scope itself");
            forward.push(section_of(&labels(&app)));
        }
        let want: Vec<Option<usize>> = [1, 0, 1, 0, 1].into_iter().map(Some).collect();
        assert_eq!(forward, want, "Tab through the console's scopes");
        rejects("a Tab that leaves the console after the log", || {
            assert_eq!(forward[..1].to_vec(), want[..1].to_vec());
            assert_eq!(forward[1], None);
        });
        // Shift+Tab: back the other way, wrapping from the header bar to the log.
        let mut back = Vec::new();
        for _ in 0..5 {
            press(&mut h, &mut app, Key::Tab, SHIFT);
            assert_eq!(
                labels(&app).len(),
                2,
                "a Shift+Tab lands on the scope itself"
            );
            back.push(section_of(&labels(&app)));
        }
        let want_back: Vec<Option<usize>> = [0, 1, 0, 1, 0].into_iter().map(Some).collect();
        assert_eq!(back, want_back, "Shift+Tab through the console's scopes");
        rejects("a Shift+Tab that stays on the log", || {
            assert_eq!(back, vec![Some(1); 5])
        });
    }

    // --- the arrows within a section; Enter on a filter, copy and clear as their clicks ---------

    #[test]
    fn mock_keyboard_console_filters_copy_and_clear_by_the_keys() {
        let (mut app, mut h) = fresh();
        app.side().engine().raise_warning();
        let _ = h.frame(&mut app, Vec::new());
        app.side().engine().raise_error();
        settle(&mut h, &mut app);
        console_by_footer(&mut h, &mut app);
        // Enter on the header bar goes in, onto All.
        press(&mut h, &mut app, Key::Enter, NONE);
        check_console_at(&app, 0, Some("all"), NAV, "Enter on the header bar");
        // The arrows walk the filters in §G12's order: all, warnings, errors, info.
        let mut walked = vec![labels(&app).last().cloned().unwrap()];
        for _ in 0..3 {
            press(&mut h, &mut app, Key::ArrowRight, NONE);
            walked.push(labels(&app).last().cloned().unwrap());
        }
        check_path(
            &walked,
            &["all", "warnings", "errors", "info"],
            "→ through the filters",
        );
        check_console_at(&app, 0, None, NAV, "the arrows stay in navigation mode");
        // Enter on errors: only the error rows are drawn.
        press(&mut h, &mut app, Key::ArrowLeft, NONE);
        check_console_at(&app, 0, Some("errors"), NAV, "← to errors");
        let before = texts(&names_in(
            &names(&mut h, &mut app),
            window_rect(&app, Window::Console),
        ));
        assert!(before.iter().any(|t| t == MOCK_WARNING) && before.iter().any(|t| t == MOCK_ERROR));
        press(&mut h, &mut app, Key::Enter, NONE);
        check_console_at(
            &app,
            0,
            Some("errors"),
            NAV,
            "Enter on a filter is its click",
        );
        let shown = texts(&names_in(
            &names(&mut h, &mut app),
            window_rect(&app, Window::Console),
        ));
        assert!(
            shown.iter().any(|t| t == MOCK_ERROR),
            "the error row hidden by `errors`"
        );
        assert!(
            !shown.iter().any(|t| t == MOCK_WARNING),
            "a warning row shown under `errors`"
        );
        rejects("the rows before the filter", || {
            assert!(!before.iter().any(|t| t == MOCK_WARNING))
        });
        // Enter on all brings them back.
        presses(&mut h, &mut app, Key::ArrowLeft, NONE, 2);
        press(&mut h, &mut app, Key::Enter, NONE);
        let shown = texts(&names_in(
            &names(&mut h, &mut app),
            window_rect(&app, Window::Console),
        ));
        assert!(
            shown.iter().any(|t| t == MOCK_WARNING),
            "`all` hides the warning"
        );
        // Copy: the rows, to the clipboard, the error's message among them. → from all, past the search field.
        presses(&mut h, &mut app, Key::ArrowRight, NONE, 5);
        check_console_at(&app, 0, Some("copy"), NAV, "→ to copy");
        let mut copied = Vec::new();
        for events in [
            vec![key_event(Key::Enter, true, NONE)],
            vec![key_event(Key::Enter, false, NONE)],
            Vec::new(),
        ] {
            let out = h.frame(&mut app, events);
            for c in out.platform_output.commands {
                if let OutputCommand::CopyText(t) = c {
                    copied.push(t);
                }
            }
        }
        assert!(
            copied
                .iter()
                .any(|t| t.contains(MOCK_ERROR) && t.contains(MOCK_WARNING)),
            "copy put {copied:?} on the clipboard"
        );
        // Clear: the console empties, the footer's counts reset, the console stays open with the focus on clear.
        press(&mut h, &mut app, Key::ArrowRight, NONE);
        check_console_at(&app, 0, Some("clear"), NAV, "→ to clear");
        let counts = app.counts();
        assert!(counts.warnings > 0 && counts.errors > 0 && !app.console().is_empty());
        press(&mut h, &mut app, Key::Enter, NONE);
        assert!(
            app.console().is_empty(),
            "clear left {} rows",
            app.console().len()
        );
        let counts = app.counts();
        assert_eq!(
            (counts.warnings, counts.errors),
            (0, 0),
            "clear resets the footer's counts"
        );
        assert!(app.is_open(Window::Console));
        check_console_at(&app, 0, Some("clear"), NAV, "the focus kept on clear");
        let shown = texts(&names_in(
            &names(&mut h, &mut app),
            window_rect(&app, Window::Console),
        ));
        assert!(
            !shown.iter().any(|t| t == MOCK_ERROR || t == MOCK_WARNING),
            "rows drawn after clear"
        );
    }

    // --- the text filter -------------------------------------------------------------------

    /// The console opened by the footer, the focus on its search field: Enter into the header bar, → past the four
    /// filters.
    fn on_text_filter() -> (App<MockSide>, Headless) {
        let (mut app, mut h) = fresh();
        console_by_footer(&mut h, &mut app);
        press(&mut h, &mut app, Key::Enter, NONE);
        presses(&mut h, &mut app, Key::ArrowRight, NONE, 4);
        check_console_at(&app, 0, Some("search"), NAV, "→ to the search field");
        (app, h)
    }

    #[test]
    fn mock_keyboard_console_text_filter_types_only_after_enter() {
        let (mut app, mut h) = on_text_filter();
        let field = app.view.focus.path.clone();
        // Navigating, a letter types nothing.
        type_text(&mut h, &mut app, "z");
        assert_eq!(app.windows.console.text, "", "a letter typed on landing");
        // Enter: typing, in interaction mode; letters, Space and the arrows go to the field.
        press(&mut h, &mut app, Key::Enter, NONE);
        check_console_at(
            &app,
            0,
            Some("search"),
            INTERACT,
            "Enter on the text filter",
        );
        type_text(&mut h, &mut app, "ab");
        press(&mut h, &mut app, Key::ArrowLeft, NONE);
        type_text(&mut h, &mut app, "x ");
        // ← moved the field's cursor, not the focus: x and Space land between a and b.
        assert_eq!(
            app.windows.console.text, "ax b",
            "the keys typed into the field"
        );
        assert_eq!(
            app.view.focus.path, field,
            "the arrows moved the focus while typing"
        );
        press(&mut h, &mut app, Key::ArrowDown, NONE);
        assert_eq!(app.view.focus.path, field, "↓ moved the focus while typing");
        check_console_at(&app, 0, Some("search"), INTERACT, "still typing");
        // Esc: back to navigation mode on the field, the text kept, the console open.
        press(&mut h, &mut app, Key::Escape, NONE);
        assert!(
            app.is_open(Window::Console),
            "Esc while typing closed the console"
        );
        assert_eq!(app.view.focus.path, field);
        check_console_at(&app, 0, Some("search"), NAV, "Esc while typing");
        assert_eq!(
            app.windows.console.text, "ax b",
            "Esc while typing changed the text"
        );
        // Navigating again, a letter types nothing.
        type_text(&mut h, &mut app, "q");
        assert_eq!(app.windows.console.text, "ax b", "a letter typed after Esc");
        // Enter, then Enter: back to navigation mode, the text kept.
        press(&mut h, &mut app, Key::Enter, NONE);
        check_console_at(&app, 0, Some("search"), INTERACT, "Enter again");
        press(&mut h, &mut app, Key::Enter, NONE);
        check_console_at(&app, 0, Some("search"), NAV, "Enter while typing");
        assert_eq!(
            app.windows.console.text, "ax b",
            "Enter while typing changed the text"
        );
        // Tab while typing: the next scope, the log, navigating, in the console; Shift+Tab likewise backwards, wrapping
        // from the header bar to the log.
        press(&mut h, &mut app, Key::Enter, NONE);
        press(&mut h, &mut app, Key::Tab, NONE);
        check_console_at(&app, 1, Some("log"), NAV, "Tab while typing");
        press(&mut h, &mut app, Key::Tab, SHIFT);
        check_console_at(&app, 0, Some("header"), NAV, "Shift+Tab to the header bar");
        press(&mut h, &mut app, Key::Enter, NONE);
        presses(&mut h, &mut app, Key::ArrowRight, NONE, 4);
        press(&mut h, &mut app, Key::Enter, NONE);
        check_console_at(&app, 0, Some("search"), INTERACT, "typing again");
        press(&mut h, &mut app, Key::Tab, SHIFT);
        check_console_at(&app, 1, Some("log"), NAV, "Shift+Tab while typing");
        assert_eq!(app.windows.console.text, "ax b");
        // The typed filter filters: a text no row holds hides every row.
        let rows = texts(&names_in(
            &names(&mut h, &mut app),
            window_rect(&app, Window::Console),
        ));
        assert!(
            !rows.iter().any(|t| t.contains("SetField")),
            "a row matched `ax b`"
        );
    }

    #[test]
    fn mock_keyboard_console_question_mark_and_ctrl_z_while_typing_are_the_fields() {
        let (mut app, mut h) = on_text_filter();
        // A contract edit, so the contract's undo has something to undo.
        let t0 = app.snapshot().render.playhead.t;
        app.set_field(playhead_edit(t0 + 1.0));
        settle(&mut h, &mut app);
        let depth = app.snapshot().history.undo_depth;
        let t1 = app.snapshot().render.playhead.t;
        assert!(depth > 0 && t1 != t0);
        press(&mut h, &mut app, Key::Enter, NONE);
        type_text(&mut h, &mut app, "k?");
        assert_eq!(
            app.windows.console.text, "k?",
            "? while typing types a character"
        );
        assert!(
            !app.keyboard.shortcuts_open,
            "? while typing opened the overlay"
        );
        // Ctrl+Z while typing undoes the text edit, not the contract's history.
        let ctrl_z = Modifiers {
            ctrl: true,
            command: true,
            ..NONE
        };
        press(&mut h, &mut app, Key::Z, ctrl_z);
        settle(&mut h, &mut app);
        let text = app.windows.console.text.clone();
        assert!(
            text.len() < 2 && "k?".starts_with(&text),
            "Ctrl+Z while typing left `{text}`, not an earlier state of the edit"
        );
        assert_eq!(
            app.snapshot().history.undo_depth,
            depth,
            "Ctrl+Z reached the contract's undo"
        );
        assert_eq!(
            app.snapshot().render.playhead.t,
            t1,
            "Ctrl+Z undid the playhead edit"
        );
        check_console_at(
            &app,
            0,
            Some("search"),
            INTERACT,
            "still typing after Ctrl+Z",
        );
        // Control: the same `?` in navigation mode opens the overlay. (Ctrl+Z to the contract's undo is not on the mock
        // yet, so the depth check above is shown able to move by the contract's own undo.)
        press(&mut h, &mut app, Key::Escape, NONE);
        check_console_at(&app, 0, Some("search"), NAV, "Esc");
        press(&mut h, &mut app, Key::Questionmark, SHIFT);
        assert!(
            app.keyboard.shortcuts_open,
            "? navigating opened no overlay"
        );
        press(&mut h, &mut app, Key::Escape, NONE);
        assert!(!app.keyboard.shortcuts_open);
        assert!(
            app.is_open(Window::Console),
            "Esc on the overlay closed the console"
        );
        let kept = app.windows.console.text.clone();
        press(&mut h, &mut app, Key::Z, ctrl_z);
        settle(&mut h, &mut app);
        assert_eq!(
            app.windows.console.text, kept,
            "Ctrl+Z navigating edited the text"
        );
        app.undo();
        settle(&mut h, &mut app);
        let undone = app.snapshot().history.undo_depth;
        rejects("a Ctrl+Z that reached the contract's undo", || {
            assert_eq!(undone, depth, "the depth after the contract's undo")
        });
    }

    // --- the entry list scrolls only in interaction mode -------------------------------------------

    /// The y, in pixels, of the console's row that reads `message`, if drawn inside the console (the footer's latest
    /// message reads the same, outside it).
    fn row_y(h: &mut Headless, app: &mut App<MockSide>, message: &str) -> Option<f64> {
        let console = window_rect(app, Window::Console);
        names_in(&names(h, app), console)
            .iter()
            .filter(|n| n.name == message)
            .find_map(|n| n.rect)
            .map(|r| r[1])
    }

    #[test]
    fn mock_keyboard_console_entry_list_scrolls_only_after_enter() {
        let (mut app, mut h) = fresh();
        // Forty contract edits: forty info rows, more than the console shows at once.
        let t0 = app.snapshot().render.playhead.t;
        for i in 0..40 {
            app.set_field(playhead_edit(t0 + 0.25 * f64::from(i + 1)));
            let _ = h.frame(&mut app, Vec::new());
        }
        settle(&mut h, &mut app);
        let newest = app.console().last().expect("rows logged").message.clone();
        console_by_footer(&mut h, &mut app);
        // Shift+Tab from the header bar: the log, the last scope, navigating.
        press(&mut h, &mut app, Key::Tab, SHIFT);
        check_console_at(&app, 1, Some("log"), NAV, "Shift+Tab to the log");
        let list = app.view.focus.path.clone();
        let y0 = row_y(&mut h, &mut app, &newest).expect("the newest row drawn");
        presses(&mut h, &mut app, Key::ArrowDown, NONE, 3);
        let y_nav = row_y(&mut h, &mut app, &newest);
        assert_eq!(y_nav, Some(y0), "↓ scrolled the list in navigation mode");
        check_console_at(&app, 1, Some("log"), NAV, "↓ navigating");
        // Enter: interaction; ↓ scrolls towards the older rows, the newest moving up or out.
        press(&mut h, &mut app, Key::Enter, NONE);
        check_console_at(&app, 1, Some("log"), INTERACT, "Enter on the list");
        presses(&mut h, &mut app, Key::ArrowDown, NONE, 3);
        settle(&mut h, &mut app);
        let y_int = row_y(&mut h, &mut app, &newest);
        assert!(
            y_int.is_none_or(|y| y < y0 - 1.0),
            "↓ in interaction mode did not scroll the list: {y0} → {y_int:?}"
        );
        rejects("an entry list that scrolls in navigation mode", || {
            assert_eq!(y_int, Some(y0))
        });
        // ↑ scrolls back.
        presses(&mut h, &mut app, Key::ArrowUp, NONE, 3);
        settle(&mut h, &mut app);
        let y_back = row_y(&mut h, &mut app, &newest).expect("the newest row drawn again");
        assert!(
            (y_back - y0).abs() < 1.0,
            "↑ did not scroll back: {y0} → {y_back}"
        );
        // Esc: navigation mode on the list.
        press(&mut h, &mut app, Key::Escape, NONE);
        assert_eq!(app.view.focus.path, list);
        check_console_at(&app, 1, Some("log"), NAV, "Esc on the list");
        assert!(app.is_open(Window::Console));
        // Tab from interaction mode on the log: the console's next scope, the header bar, navigating, inside.
        press(&mut h, &mut app, Key::Enter, NONE);
        press(&mut h, &mut app, Key::Tab, NONE);
        assert!(app.is_open(Window::Console));
        let path = labels(&app);
        check_console_at(
            &app,
            0,
            Some("header"),
            NAV,
            "Tab from the list in interaction mode",
        );
        rejects("a Tab from the list that leaves the console", || {
            check_path(&path, &["top bar"], "Tab")
        });
    }

    // --- Esc returns the focus to whatever opened the console ------------------------------------------------

    /// Esc, navigating, until the console closes (at most three); checks the focus stays in it until then.
    fn esc_out(h: &mut Headless, app: &mut App<MockSide>) {
        for i in 1..=3 {
            assert_eq!(app.view.focus.mode, NAV);
            press(h, app, Key::Escape, NONE);
            if !app.is_open(Window::Console) {
                return;
            }
            assert!(
                in_console(&labels(app)),
                "Esc {i}: the focus left the open console"
            );
        }
        panic!("Esc did not close the console");
    }

    #[test]
    fn mock_keyboard_console_esc_returns_to_the_footer_or_windows_console() {
        // Opened by the footer: back on the footer.
        let (mut app, mut h) = fresh();
        console_by_footer(&mut h, &mut app);
        esc_out(&mut h, &mut app);
        let by_footer = labels(&app);
        check_path(
            &by_footer,
            &["Footer"],
            "Esc, the console opened by the footer",
        );
        // Opened from Windows › Console: the focus on its header bar, Tab between its scopes, then back on the entry.
        let (mut app, mut h) = fresh();
        open_from_windows_menu(&mut h, &mut app, "Console");
        assert!(app.is_open(Window::Console), "Windows › Console");
        check_console_at(&app, 0, Some("header"), NAV, "Windows › Console");
        press(&mut h, &mut app, Key::Tab, NONE);
        check_console_at(&app, 1, Some("log"), NAV, "Tab in the menu-opened console");
        press(&mut h, &mut app, Key::Tab, SHIFT);
        esc_out(&mut h, &mut app);
        let by_menu = labels(&app);
        check_path(
            &by_menu,
            &["top bar", "Windows", "Console"],
            "Esc, the console opened from the menu",
        );
        rejects(
            "an Esc that returns the menu-opened console's focus to the footer",
            || check_path(&by_menu, &["Footer"], "Esc"),
        );
        rejects("the footer-opened console's focus sent to the menu", || {
            check_path(&by_footer, &["top bar", "Windows", "Console"], "Esc")
        });
    }

    // --- an error opens the console, taking no focus -----------------------------------------

    #[test]
    fn mock_keyboard_a_raised_error_opens_the_console_without_moving_the_focus() {
        // The focus on the Figure.
        let (mut app, mut h) = fresh();
        presses(&mut h, &mut app, Key::Tab, NONE, 3);
        check_path(&labels(&app), &["Figure"], "three Tabs");
        let before = app.view.focus.clone();
        assert!(!app.is_open(Window::Console));
        app.side().engine().raise_error();
        settle(&mut h, &mut app);
        assert!(
            app.is_open(Window::Console),
            "a raised error did not open the console"
        );
        assert_eq!(app.view.focus, before, "the error moved the focus");
        // A key pressed next acts where the focus was: Tab goes on to Trajectory, not into the console.
        press(&mut h, &mut app, Key::Tab, NONE);
        check_path(&labels(&app), &["Trajectory"], "Tab after the error");
        // The focus inside another window: it stays there.
        let (mut app, mut h) = fresh();
        open_from_windows_menu(&mut h, &mut app, "Run");
        assert!(app.is_open(Window::Run));
        let in_run = app.view.focus.clone();
        assert!(labels(&app)
            .first()
            .is_some_and(|w| lower(w).starts_with("run")));
        app.side().engine().raise_error();
        settle(&mut h, &mut app);
        assert!(app.is_open(Window::Console));
        assert_eq!(
            app.view.focus, in_run,
            "the error took the focus from the Run window"
        );
        let got = labels(&app);
        rejects("a console that takes the focus on an error", || {
            assert!(in_console(&got) || got.is_empty())
        });
        assert!(!in_console(&got));
    }

    // --- the console's columns, filters, copy and clear --------------------------------------------------------

    /// Whether `s` reads as a time of day, `hh:mm:ss` with or without a fraction (12_console.png's "12:04:11.251").
    fn is_time(s: &str) -> bool {
        let b = s.as_bytes();
        b.len() >= 8
            && [0, 1, 3, 4, 6, 7].iter().all(|&i| b[i].is_ascii_digit())
            && b[2] == b':'
            && b[5] == b':'
    }

    #[test]
    fn console_is_the_footer_opened_with_its_columns_filters_copy_and_clear() {
        let (mut app, mut h) = fresh();
        app.side().engine().raise_warning();
        let _ = h.frame(&mut app, Vec::new());
        assert!(!app.is_open(Window::Console), "a warning is not an error");
        let t0 = app.snapshot().render.playhead.t;
        app.set_field(playhead_edit(t0 + 1.0));
        let _ = h.frame(&mut app, Vec::new());
        assert!(!app.is_open(Window::Console));
        app.side().engine().raise_error();
        settle(&mut h, &mut app);
        // Errors open it automatically.
        assert!(
            app.is_open(Window::Console),
            "a raised error did not open the console"
        );
        let n = names(&mut h, &mut app);
        let console = window_rect(&app, Window::Console);
        // §G12: the footer, opened; the console sits over the bottom row, never over the figure.
        assert!(
            !console.intersects(layout().figure.shrink(1.0)),
            "the console covers the figure"
        );
        let drawn = texts(&names_in(&n, console));
        let has = |want: &str| drawn.iter().any(|t| same(t, want));
        let has_part = |want: &str| drawn.iter().any(|t| lower(t).contains(&lower(want)));
        // Severity, time, source and message, for each row.
        for sev in ["warn", "error", "info"] {
            assert!(has(sev), "no severity `{sev}` in {drawn:?}");
        }
        assert!(
            drawn.iter().any(|t| is_time(t)),
            "no time column in {drawn:?}"
        );
        for source in ["stain", "integrator", "contract"] {
            assert!(has(source), "no source `{source}` in {drawn:?}");
        }
        assert!(
            has(MOCK_WARNING) && has(MOCK_ERROR),
            "the messages in {drawn:?}"
        );
        assert!(
            has_part("SetField"),
            "the contract's SetField row in {drawn:?}"
        );
        // The filters, copy and clear.
        for control in ["all", "warnings", "errors", "info", "copy", "clear"] {
            assert!(has_part(control), "no `{control}` control in {drawn:?}");
        }
        // Controls: the time check rejects a message; the scan finds nothing outside the console's rect.
        assert!(!is_time(MOCK_ERROR) && is_time("12:04:11.251"));
        let figure = texts(&names_in(&n, layout().figure));
        rejects("the console's rows read inside the figure", || {
            assert!(figure.iter().any(|t| t == MOCK_ERROR))
        });
    }

    #[test]
    fn console_filters_and_clear_by_click() {
        let (mut app, mut h) = fresh();
        app.side().engine().raise_warning();
        let _ = h.frame(&mut app, Vec::new());
        app.side().engine().raise_error();
        settle(&mut h, &mut app);
        let console = window_rect(&app, Window::Console);
        let n = names_in(&names(&mut h, &mut app), console);
        // The warnings filter: its button reads "warnings" with the count.
        let warnings = n
            .iter()
            .find(|x| lower(&x.name).contains("warnings"))
            .map(|x| x.name.clone())
            .expect("a warnings filter");
        click(&mut h, &mut app, centre_of(&n, &warnings).unwrap());
        let shown = texts(&names_in(&names(&mut h, &mut app), console));
        assert!(
            shown.iter().any(|t| t == MOCK_WARNING),
            "`warnings` hid the warning"
        );
        assert!(
            !shown.iter().any(|t| t == MOCK_ERROR),
            "`warnings` showed the error"
        );
        // Clear by click: empties it and resets the footer's counts.
        let n = names_in(&names(&mut h, &mut app), console);
        click(
            &mut h,
            &mut app,
            centre_of(&n, "clear").expect("a clear button"),
        );
        assert!(app.console().is_empty());
        assert_eq!((app.counts().warnings, app.counts().errors), (0, 0));
    }

    // --- each window opens from its top-bar or menu entry ---------------------------------------------------

    /// Opens Windows › `name` by the mouse: a click on Windows, then on the entry.
    fn click_windows_entry(h: &mut Headless, app: &mut App<MockSide>, name: &str) {
        let top = Layout::new(h.screen(), PIXELS_PER_POINT).top_bar;
        let n = names_in(&names(h, app), top);
        click(h, app, centre_of(&n, "Windows").expect("a Windows menu"));
        let n = names(h, app);
        let at = centre_of(&n, name).unwrap_or_else(|| panic!("no `{name}` in the Windows menu"));
        click(h, app, at);
        settle(h, app);
    }

    #[test]
    fn mock_windows_open_each_window_from_the_windows_menu() {
        // The menu lists the seven by their spec names.
        let (mut app, mut h) = fresh();
        let top = layout().top_bar;
        let n = names_in(&names(&mut h, &mut app), top);
        click(
            &mut h,
            &mut app,
            centre_of(&n, "Windows").expect("a Windows menu"),
        );
        let listed = texts(&names(&mut h, &mut app));
        for (_, name) in WINDOWS {
            assert!(
                listed.iter().any(|t| t == name),
                "Windows lists no `{name}`: {listed:?}"
            );
        }
        let figure = layout().figure;
        for (window, name) in WINDOWS {
            let (mut app, mut h) = fresh();
            assert!(!app.is_open(window), "{name} opens closed");
            click_windows_entry(&mut h, &mut app, name);
            assert!(app.is_open(window), "Windows › {name} did not open it");
            // Open, it takes the focus (the window rule), and it never covers the figure (§G1).
            let path = labels(&app);
            assert_eq!(
                app.view.focus.path.first().map(String::as_str),
                Some(crate::windows::entry(window).scope),
                "Windows › {name}: the focus is {path:?}"
            );
            assert_eq!(app.view.focus.mode, NAV);
            let rect = window_rect(&app, window);
            assert!(
                !rect.intersects(figure.shrink(1.0)),
                "{name} at {rect:?} covers the figure {figure:?}"
            );
            // Every other window stays closed.
            for (other, other_name) in WINDOWS {
                if other != window {
                    assert!(!app.is_open(other), "Windows › {name} opened {other_name}");
                }
            }
        }
    }

    #[test]
    fn mock_windows_open_from_the_top_bar_the_manifold_view_and_the_trajectory_panel() {
        // Run…, Profiler… and Export… in the top bar.
        for (button, window) in [
            ("Run…", Window::Run),
            ("Profiler…", Window::Profiler),
            ("Export…", Window::Export),
        ] {
            let (mut app, mut h) = fresh();
            let n = names_in(&names(&mut h, &mut app), layout().top_bar);
            click(
                &mut h,
                &mut app,
                centre_of(&n, button).unwrap_or_else(|| panic!("no `{button}`")),
            );
            settle(&mut h, &mut app);
            assert!(app.is_open(window), "{button} did not open {window:?}");
            // Esc out of it returns the focus to its opener.
            for _ in 0..4 {
                if !app.is_open(window) {
                    break;
                }
                press(&mut h, &mut app, Key::Escape, NONE);
            }
            assert!(!app.is_open(window), "Esc did not close {window:?}");
            check_path(
                &labels(&app),
                &["top bar", button],
                "Esc back to the opener",
            );
        }
        // Chart builder… in the Manifold view's Chart.
        let (mut app, mut h) = fresh();
        let n = names_in(&names(&mut h, &mut app), layout().manifold_view);
        click(
            &mut h,
            &mut app,
            centre_of(&n, "Chart builder…").expect("a Chart builder…"),
        );
        settle(&mut h, &mut app);
        assert!(
            app.is_open(Window::ChartBuilder),
            "Chart builder… did not open it"
        );
        // IC Inspector… in the Trajectory panel.
        let (mut app, mut h) = fresh();
        let n = names_in(&names(&mut h, &mut app), layout().trajectory);
        click(
            &mut h,
            &mut app,
            centre_of(&n, "IC Inspector…").expect("an IC Inspector…"),
        );
        settle(&mut h, &mut app);
        assert!(
            app.is_open(Window::Inspector),
            "IC Inspector… did not open it"
        );
        // Control: a click on nothing opens nothing.
        let (mut app, mut h) = fresh();
        click(&mut h, &mut app, layout().legend.center());
        settle(&mut h, &mut app);
        for (window, name) in WINDOWS {
            assert!(!app.is_open(window), "a click on the Legend opened {name}");
        }
    }

    // --- the Chart builder's two previews are square for a square viewport ----------------------------------

    #[test]
    fn mock_windows_chart_builder_previews_are_square() {
        // A square viewport: the capture's width, at the height that makes the figure square.
        let ppp = PIXELS_PER_POINT;
        let figure_of = |height: u32| {
            let screen = egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(SIZE[0] as f32 / ppp, height as f32 / ppp),
            );
            Layout::new(screen, ppp).figure
        };
        let height = (600..3000)
            .min_by(|a, b| {
                let d = |h: &u32| (figure_of(*h).width() - figure_of(*h).height()).abs();
                d(a).total_cmp(&d(b))
            })
            .unwrap();
        let mut h = Headless::new([SIZE[0], height], ppp);
        let figure = Layout::new(h.screen(), ppp).figure;
        assert!(
            (figure.width() - figure.height()).abs() < 1.0,
            "no square viewport found: {figure:?}"
        );
        let mut app = mock_app();
        let _ = h.frame(&mut app, Vec::new());
        click_windows_entry(&mut h, &mut app, "Chart builder");
        let _ = h.frame(&mut app, Vec::new());
        let previews = app.windows.chart.previews.expect("the previews drawn");
        let square = |r: egui::Rect| r.width() > 16.0 && (r.width() - r.height()).abs() <= 1.0;
        for (i, r) in previews.iter().enumerate() {
            assert!(square(*r), "preview {i} is {}×{}", r.width(), r.height());
        }
        // The two are side by side, distinct.
        assert!(
            !previews[0].intersects(previews[1].shrink(1.0)),
            "the previews overlap"
        );
        // Control: a 4:3 preview fails the check.
        let wide = egui::Rect::from_min_size(
            previews[0].min,
            egui::vec2(previews[0].width(), previews[0].width() * 0.75),
        );
        assert!(!square(wide));
    }

    // --- the windows' content, as §G5, §G8 and §G13 give it ------------------------------------------------

    /// The texts drawn in `window`, opened from the Windows menu by its `name`.
    /// The texts drawn once `window` is open that were not drawn before it opened: its own, wherever it scrolls them.
    fn window_texts(window: Window, name: &str) -> Vec<String> {
        let (mut app, mut h) = fresh();
        let before = texts(&names(&mut h, &mut app));
        click_windows_entry(&mut h, &mut app, name);
        assert!(app.is_open(window));
        texts(&names(&mut h, &mut app))
            .into_iter()
            .filter(|t| !t.is_empty() && !before.contains(t))
            .collect()
    }

    fn check_has(drawn: &[String], want: &str, what: &str) {
        assert!(
            drawn.iter().any(|t| t.contains(want)),
            "{what}: no `{want}` drawn in {drawn:?}"
        );
    }

    fn check_lacks(drawn: &[String], word: &str, what: &str) {
        assert!(
            !drawn.iter().any(|t| lower(t).contains(word)),
            "{what}: `{word}` drawn: {drawn:?}"
        );
    }

    #[test]
    fn mock_windows_run_window_under_the_contract_names() {
        let drawn = window_texts(Window::Run, "Run");
        // §G5 Run: integrator_contract Part 3's parameters under their contract names, the escape criterion, the
        // quality selector, budget, Recompute and Cancel.
        for name in [
            "T_horizon",
            "Δ_sync",
            "N_max",
            "r_sub",
            "gamma_sub",
            "r_coll",
            "r_close",
            "eps_E",
            "eps_L",
            "tau",
            "Recompute",
            "Cancel",
        ] {
            check_has(&drawn, name, "Run");
        }
        // The escape rules under the kernel's names.
        for rule in [
            "Fewbody",
            "Closure",
            "Energy floor",
            "Distance floor",
            "Chazy",
        ] {
            check_has(&drawn, rule, "Run's escape rules");
        }
        // Labels and values only: no standing captions.
        for caption in [
            "rarely changed",
            "closure window",
            "provisional",
            "shape closure",
        ] {
            check_lacks(&drawn, caption, "Run's captions");
        }
        // §G13: no "tolerance" field, no persistence count.
        check_lacks(&drawn, "tolerance", "Run");
        check_lacks(&drawn, "persistence", "Run");
        // Control: the scan reads the window, and would find a word that is there.
        rejects("a Run window scanned for a word it draws", || {
            check_lacks(&drawn, "t_horizon", "Run")
        });
    }

    #[test]
    fn mock_windows_display_window_fixed_order_and_legend_never_fate() {
        let drawn = window_texts(Window::Display, "Display");
        // §G5 Display: the colour-vision simulations and the overlays.
        for name in [
            "deuteranopia",
            "protanopia",
            "tritanopia",
            "achromatopsia",
            "Plain",
        ] {
            check_has(&drawn, name, "Display");
        }
        // §G13: "Legend", never "Fate".
        check_lacks(&drawn, "fate", "Display");
        // The fixed order of the last stages, drawn in the window along one row, left to right.
        let order = [
            "SimState",
            "stain",
            "Print graph",
            "display scale",
            "gamut clamp",
            "colour-vision simulation",
            "screen",
        ];
        let (mut app, mut h) = fresh();
        click_windows_entry(&mut h, &mut app, "Display");
        let inside = names_in(&names(&mut h, &mut app), window_rect(&app, Window::Display));
        let at: Vec<[f64; 4]> = order
            .iter()
            .map(|stage| {
                inside
                    .iter()
                    .filter(|n| same(&n.name, stage))
                    .find_map(|n| n.rect)
                    .unwrap_or_else(|| panic!("Display: no `{stage}` stage drawn"))
            })
            .collect();
        // Reading order, the row wrapping: B follows A when B starts on a later row, or on A's top row to its right; a
        // label wrapped over two rows starts at the end of its top row, so it is to the right of A when it ends there.
        let in_order = |at: &[[f64; 4]]| {
            at.windows(2).all(|w| {
                let (a, b) = (w[0], w[1]);
                let same_top = (a[1] - b[1]).abs() < 2.0;
                b[1] > a[1] + 2.0 || (same_top && (a[2] <= b[0] + 0.5 || a[2] <= b[2] - 0.5))
            })
        };
        assert!(in_order(&at), "Display: the stages out of order: {at:?}");
        let mut swapped = at.clone();
        swapped.swap(2, 3);
        rejects("the Print graph and the display scale swapped", || {
            assert!(in_order(&swapped))
        });
    }

    #[test]
    fn mock_windows_profiler_tabs_and_trace_in_schema_v1() {
        let drawn = window_texts(Window::Profiler, "Profiler");
        // §G5 Profiler: the six tabs, the Arbiter among them; live / pause / Capture; passive logging.
        for tab in ["Timeline", "Flame", "GPU", "Memory", "Counters", "Arbiter"] {
            check_has(&drawn, tab, "Profiler's tabs");
        }
        for control in ["live", "pause", "Capture"] {
            assert!(
                drawn.iter().any(|t| lower(t).contains(&lower(control))),
                "Profiler: no `{control}` in {drawn:?}"
            );
        }
        // §G13: the top level is telemetry §2's five stages; the artboard's donut categories are not.
        for stage in ["integrate", "reduce", "colour", "upload", "present"] {
            assert!(
                drawn.iter().any(|t| lower(t).contains(stage)),
                "Profiler: stage `{stage}` not drawn: {drawn:?}"
            );
        }
        // The mock's trace is in profiler schema v1's shape: it writes and reads back as itself.
        let side = MockSide::new(MockEngine::frozen(), None);
        let trace = side.trace().expect("the mock has a trace");
        assert!(!trace.frames.is_empty(), "the mock's trace has no frames");
        let mut json = Vec::new();
        profile::write(trace, &mut json).expect("the trace writes as schema v1");
        let back =
            profile::read(json.as_slice()).expect("the written trace reads back as schema v1");
        assert_eq!(back.frames, trace.frames, "the trace's frames round trip");
        for f in &trace.frames {
            assert!(
                f.frame_ms.is_finite() && f.frame_ms > 0.0,
                "frame {} ms {}",
                f.frame,
                f.frame_ms
            );
        }
        // Control: a frame record with a sixth stage beside the five does not read as schema v1.
        let text = String::from_utf8(json).unwrap();
        assert!(text.contains("\"integrate\""));
        let sixth = text.replacen("\"integrate\"", "\"quadtree\"", 1);
        assert!(
            profile::read(sixth.as_bytes()).is_err(),
            "a stage renamed out of the five read as schema v1"
        );
    }

    #[test]
    fn mock_windows_export_and_share_image_state_and_present() {
        let drawn = window_texts(Window::Export, "Export & share");
        // §G5 Export & share: the image with pxpack and the stain's WGSL; copy, save and load the snapshot; the share
        // link; present.
        for want in ["pxpack", "WGSL", "PNG", "principia://view?"] {
            check_has(&drawn, want, "Export & share");
        }
        for want in ["copy snapshot", "save snapshot", "load", "present"] {
            assert!(
                drawn.iter().any(|t| lower(t).contains(want)),
                "Export & share: no `{want}` in {drawn:?}"
            );
        }
    }

    #[test]
    fn mock_windows_present_mode_hides_the_chrome_until_esc() {
        let (mut app, mut h) = fresh();
        click_windows_entry(&mut h, &mut app, "Export & share");
        let rect = window_rect(&app, Window::Export);
        let n = names_in(&names(&mut h, &mut app), rect);
        let present = n
            .iter()
            .find(|x| lower(&x.name).starts_with("present"))
            .map(|x| x.name.clone())
            .expect("a Present button");
        let chrome = texts(&names_in(&names(&mut h, &mut app), layout().top_bar));
        assert!(!chrome.is_empty(), "the top bar draws nothing");
        click(&mut h, &mut app, centre_of(&n, &present).unwrap());
        settle(&mut h, &mut app);
        // Present: all chrome hidden, the top bar, the footer and the window among it.
        let all = names(&mut h, &mut app);
        let shown = texts(&all);
        for gone in ["Windows", "Footer", "Export & share"] {
            assert!(
                !shown.iter().any(|t| t == gone),
                "`{gone}` drawn in present mode"
            );
        }
        assert!(
            names_in(&all, layout().top_bar).is_empty(),
            "the top bar drawn in present mode: {:?}",
            texts(&names_in(&all, layout().top_bar))
        );
        // Esc returns.
        press(&mut h, &mut app, Key::Escape, NONE);
        settle(&mut h, &mut app);
        let back = texts(&names_in(&names(&mut h, &mut app), layout().top_bar));
        assert!(
            back.iter().any(|t| t == "Windows"),
            "Esc did not return the chrome: {back:?}"
        );
    }

    #[test]
    fn mock_windows_inspector_frame_tabs_panes_and_one_timeline() {
        let drawn = window_texts(Window::Inspector, "Inspector");
        // §G8: Inspect and Create & locate; the gauge buttons; listen.
        for want in [
            "Inspect",
            "Create & locate",
            "Reset",
            "Randomise",
            "Burrau",
            "Rotate 15°",
            "Scale × 1.25",
            "Boost",
        ] {
            check_has(&drawn, want, "Inspector");
        }
        // Opened from the Trajectory panel with an orbit shown: its IC, the one timeline and listen.
        let (mut app, mut h) = fresh();
        let figure = layout().figure;
        let at = crate::capture::hover_point(figure);
        for _ in 0..4 {
            let _ = h.frame(&mut app, vec![Event::PointerMoved(at)]);
        }
        // The pointer stays on the figure, so the Trajectory panel shows the orbit under it; the keys reach IC Inspector….
        let shown = texts(&names_in(&names(&mut h, &mut app), layout().trajectory));
        assert!(
            !shown
                .iter()
                .any(|t| t.contains("move the pointer over the figure")),
            "no orbit under the pointer: {shown:?}"
        );
        presses(&mut h, &mut app, Key::Tab, NONE, 4);
        check_path(&labels(&app), &["Trajectory"], "four Tabs");
        press(&mut h, &mut app, Key::Enter, NONE);
        for _ in 0..20 {
            if labels(&app)
                .last()
                .is_some_and(|l| same(l, "IC Inspector…"))
            {
                break;
            }
            press(&mut h, &mut app, Key::ArrowDown, NONE);
        }
        check_path(
            &labels(&app),
            &["Trajectory", "IC Inspector…"],
            "↓ to IC Inspector…",
        );
        press(&mut h, &mut app, Key::Enter, NONE);
        settle(&mut h, &mut app);
        assert!(
            app.is_open(Window::Inspector),
            "IC Inspector… with an orbit shown"
        );
        let inside = texts(&names_in(
            &names(&mut h, &mut app),
            window_rect(&app, Window::Inspector),
        ));
        let lowered: Vec<String> = inside.iter().map(|t| lower(t)).collect();
        // (The panes' captions are painted, not named: their look is the screenshot's, 05_inspectors/mock_inspector.)
        for want in ["listen", "t 0.00 /", "latent z"] {
            assert!(
                lowered.iter().any(|t| t.contains(want)),
                "Inspector with an orbit: no `{want}` in {inside:?}"
            );
        }
        assert!(
            !inside.iter().any(|t| t.starts_with("no IC")),
            "the Inspector opened on an orbit shows no IC: {inside:?}"
        );
    }
}

// --- Inspector pane 1: the editable IC ------------------------------------------------------------------
//
// Pass criteria, written before the runs:
// - `disc_radius`: masses 1 and 8 draw discs whose radii are in ratio 1 : 2 (the cube root of 8), within 1e-3 of a
//   point; and the drawn pane reads the same. Control: radii linear in the mass, a ratio of 8.
// - `body_popover_sync`: editing body 1's mass to 4 through the popover's edit makes the popover's field read 4 and the
//   pane's disc radius that of 4 against the heaviest, within 1e-3; a real drag of body 1's disc from its centre to
//   a point `b` makes the IC's position the world point drawn at `b` (within 1e-6) and the popover's position field
//   the same. Control: the popover read before the drag.
// - `pane_1_arrow_drag`: a real drag of body 2's velocity handle to a point `b` sets its velocity to the world offset
//   of `b` from the body over the arrow scale (within 1e-6), net momentum appears as a `v_com` equal to `Σmv/Σm`, and
//   once the pointer is up the sample the panes show is the engine's for the edited IC: its `ic` is the IC's latent
//   point. Control: the velocity before the drag.
// - `pixel_loads_ic`: pinning the pixel at `at` and opening the Inspector gives a pane 1 IC whose latent point is the
//   pixel's `z` within 1e-9. Control: the latent point of another pixel's IC.
// - `pane_1_fit`: the same shape at a scale of 10⁴ and 10⁻⁴ is drawn with the same disc centres in the pane, within
//   0.01 points, each inside the pane. Control: a fixed unit scale puts the large one outside it.

use engine::inspector::ic_edit::PlainIc;
use inspector::pane_ic::{self, Change, Fields};

fn pane_1(app: &App<MockSide>) -> egui::Rect {
    app.keyboard
        .place_of(inspector::PANE_IDS[0].0)
        .expect("pane 1 placed")
        .rect
}

fn open_with_sample() -> (App<MockSide>, Headless, engine::contract::sample::Sample) {
    let (mut app, mut h) = fresh();
    let ctx = h.ctx.clone();
    app.open_window(&ctx, Window::Inspector, None);
    let sample = a_sample();
    app.windows.inspector.seed(Some(&sample));
    settle(&mut h, &mut app);
    (app, h, sample)
}

/// A primary drag from `a` to `b`: move, press, two moves, release; then the frames settle.
fn drag(h: &mut Headless, app: &mut App<MockSide>, a: egui::Pos2, b: egui::Pos2) {
    let button = |pos, pressed| Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    let mid = a + (b - a) * 0.5;
    for events in [
        vec![Event::PointerMoved(a)],
        vec![button(a, true)],
        vec![Event::PointerMoved(mid)],
        vec![Event::PointerMoved(b)],
        vec![button(b, false)],
    ] {
        let _ = h.frame(app, events);
    }
    settle(h, app);
}

fn radius_of(shapes: &[egui::Shape], colour: egui::Color32) -> f32 {
    shapes
        .iter()
        .find_map(|s| match s {
            egui::Shape::Circle(c) if c.fill == colour => Some(c.radius),
            _ => None,
        })
        .expect("a disc in the colour")
}

#[test]
fn disc_radius() {
    let ic = PlainIc {
        m: [1.0, 8.0, 1.0],
        r: [[-1.0, 0.0], [1.0, 0.0], [0.0, 1.0]],
        v: [[0.0; 2]; 3],
    };
    let rect = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(200.0, 200.0));
    let shapes = super::mock_windows_drawn::painted(|ui| {
        pane_ic::draw(ui, &pane_ic::canvas_of(rect, &ic), &ic, &[None; 3])
    });
    let colours = crate::explore::trajectory::BODY_COLOURS;
    let (small, big) = (
        radius_of(&shapes, colours[0]),
        radius_of(&shapes, colours[1]),
    );
    let check = |small: f32, big: f32| {
        assert!(
            (big / small - 2.0).abs() < 1e-3,
            "radii {small} and {big} are not in the ratio 1 : 2"
        )
    };
    check(small, big);
    let radii = pane_ic::disc_radii(ic.m);
    check(radii[0], radii[1]);
    rejects("radius linear in the mass", || {
        let linear = ic.m.map(|m| 11.0 * (m / 8.0) as f32);
        check(linear[0], linear[1])
    });
}

#[test]
fn body_popover_sync() {
    let (mut app, mut h, _) = open_with_sample();
    let rect = pane_1(&app);
    let mut ic = app.windows.inspector.ic.expect("an IC");
    // The mass, edited as the popover edits it.
    assert!(pane_ic::apply(&mut ic, Change::Mass(0, 4.0)));
    assert_eq!(Fields::of(&ic, 0).mass, 4.0);
    let top = ic.m.iter().copied().fold(0.0, f64::max);
    let radii = pane_ic::disc_radii(ic.m);
    let want = 11.0 * (4.0 / top).cbrt() as f32;
    assert!(
        (radii[0] - want).abs() < 1e-3,
        "the disc of mass 4: {} not {want}",
        radii[0]
    );
    app.windows.inspector.ic = Some(ic);
    // The drag of body 1's disc: from where it is drawn to a point beside it.
    let before = Fields::of(&ic, 0).position;
    let canvas = pane_ic::canvas_of(rect, &ic);
    let (a, b) = (
        canvas.to(ic.r[0]),
        canvas.to(ic.r[0]) + egui::vec2(18.0, -12.0),
    );
    settle(&mut h, &mut app);
    drag(&mut h, &mut app, a, b);
    let after = app.windows.inspector.ic.expect("an IC");
    let held = pane_ic::canvas_of(rect, &ic);
    let dropped = held.from(b);
    let popover = Fields::of(&after, 0).position;
    let check = |read: [f64; 2]| {
        assert!(
            (read[0] - dropped[0]).abs() < 1e-6 && (read[1] - dropped[1]).abs() < 1e-6,
            "the popover reads {read:?}, the drop was at {dropped:?}"
        )
    };
    check(popover);
    check(after.r[0]);
    rejects("the popover read before the drag", || check(before));
}

#[test]
fn pane_1_arrow_drag() {
    let (mut app, mut h, sample) = open_with_sample();
    let rect = pane_1(&app);
    // The mock's IC is at rest; give the bodies velocities, with a net momentum.
    let mut ic = app.windows.inspector.ic.expect("an IC");
    ic.v = [[0.9, 0.2], [-0.5, 0.7], [0.1, -0.8]];
    app.windows.inspector.ic = Some(ic);
    settle(&mut h, &mut app);
    let canvas = pane_ic::canvas_of(rect, &ic);
    // The fastest body's handle is the one furthest out of its disc; no disc is under it.
    let k = (0..3)
        .max_by(|&p, &q| {
            ic.v[p][0]
                .hypot(ic.v[p][1])
                .total_cmp(&ic.v[q][0].hypot(ic.v[q][1]))
        })
        .unwrap();
    let (a, b) = (
        pane_ic::tip(&canvas, &ic, k),
        pane_ic::tip(&canvas, &ic, k) + egui::vec2(-20.0, 25.0),
    );
    assert!(
        (0..3).all(|j| (canvas.to(ic.r[j]) - a).length() > 11.0 + 5.0),
        "a disc is under body {k}'s handle"
    );
    drag(&mut h, &mut app, a, b);
    let after = app.windows.inspector.ic.expect("an IC");
    let at_b = canvas.from(b);
    let expect: [f64; 2] = std::array::from_fn(|c| (at_b[c] - ic.r[k][c]) / canvas.frame.arrow);
    let check = |v: [f64; 2]| {
        assert!(
            (v[0] - expect[0]).abs() < 1e-6 && (v[1] - expect[1]).abs() < 1e-6,
            "the velocity {v:?} is not the handle's {expect:?}"
        )
    };
    check(after.v[k]);
    assert_eq!(after.r, ic.r, "the positions moved with the arrow");
    let big: f64 = after.m.iter().sum();
    let sum: [f64; 2] =
        std::array::from_fn(|c| (0..3).map(|k| after.m[k] * after.v[k][c]).sum::<f64>() / big);
    let v_com = after.v_com();
    assert!((v_com[0] - sum[0]).abs() < 1e-12 && (v_com[1] - sum[1]).abs() < 1e-12);
    assert!(
        v_com[0].hypot(v_com[1]) > 1e-3,
        "the drag left no net momentum"
    );
    // The pointer is up: the panes show the engine's orbit of the edited IC, as `computeICState` routes it.
    let want = engine::inspector::routing::inspect(&mock_sim(), &after)
        .map(|r| r.orbit)
        .expect("an orbit of the edited IC");
    let shown = app.windows.inspector.orbit.as_ref().expect("an orbit");
    assert_eq!(
        shown.bodies, want.bodies,
        "the panes do not show the edited IC's orbit"
    );
    assert_ne!(shown.bodies, orbit_of(&sample).bodies);
    rejects("the velocity before the drag", || check(ic.v[k]));
}

#[test]
fn centre_after_an_edit() {
    let (mut app, mut h, sample) = open_with_sample();
    let rect = pane_1(&app);
    let mut ic = app.windows.inspector.ic.expect("an IC");
    ic.v = [[0.9, 0.2], [-0.5, 0.7], [0.1, -0.8]];
    app.windows.inspector.ic = Some(ic);
    settle(&mut h, &mut app);
    let canvas = pane_ic::canvas_of(rect, &ic);
    let a = pane_ic::tip(&canvas, &ic, 0);
    drag(&mut h, &mut app, a, a + egui::vec2(-20.0, 25.0));
    let after = app.windows.inspector.ic.expect("an IC");
    assert_ne!(after, ic, "the drag edited nothing");
    let want = after.latent().expect("the edit's z");
    let (mut kept, mut edits, mut t) = (
        engine::contract::view_ui::KeptOrbits::default(),
        Vec::new(),
        0.0,
    );
    let s = &mut app.windows.inspector;
    inspector::activate("in_centre", s, &mut t, &mut kept, &mut edits);
    inspector::activate("in_keep", s, &mut t, &mut kept, &mut edits);
    let centred = |z: engine::contract::sim_config::Latent| {
        assert_eq!(
            edits,
            [crate::explore::manifold_view::z0_edit(z)],
            "Centre does not move the slice to the edited IC"
        )
    };
    centred(want);
    assert!(
        kept.orbits.is_empty(),
        "Keep kept the picked sample after an edit"
    );
    rejects("the picked sample's z", || centred(sample.ic));
}

#[test]
fn pixel_loads_ic() {
    let (mut app, mut h) = fresh();
    let ctx = h.ctx.clone();
    let z_at = |app: &App<MockSide>, at: [f64; 2]| {
        crate::explore::manifold_view::point(&app.snapshot().sim.plane, at[0], at[1])
    };
    let (at, other) = ([0.4, 0.6], [0.7, 0.2]);
    app.pin_at(at);
    app.open_window(&ctx, Window::Inspector, None);
    settle(&mut h, &mut app);
    let latent = app
        .windows
        .inspector
        .ic
        .expect("pane 1 holds an IC")
        .latent()
        .expect("a latent point");
    let check = |want: [f64; 8]| {
        let worst = latent
            .iter()
            .zip(&want)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0, f64::max);
        assert!(
            worst < 1e-9,
            "pane 1's IC decodes to a z {worst:e} from the pixel's"
        )
    };
    check(z_at(&app, at));
    rejects("another pixel's z", || check(z_at(&app, other)));
}

#[test]
fn pane_1_fit() {
    let rect = egui::Rect::from_min_size(egui::pos2(10.0, 20.0), egui::vec2(160.0, 160.0));
    let shape = |scale: f64| PlainIc {
        m: [3.0, 4.0, 5.0],
        r: [[-1.0, 0.0], [2.0, 0.5], [0.0, 1.5]].map(|r: [f64; 2]| r.map(|x| x * scale)),
        v: [[0.2, 0.1], [-0.1, 0.3], [0.0, -0.2]],
    };
    let centres = |canvas: &dyn Fn(&PlainIc) -> Vec<egui::Pos2>, scale: f64| canvas(&shape(scale));
    let fitted = |ic: &PlainIc| -> Vec<egui::Pos2> {
        let c = pane_ic::canvas_of(rect, ic);
        ic.r.iter().map(|r| c.to(*r)).collect()
    };
    let (large, small) = (centres(&fitted, 1e4), centres(&fitted, 1e-4));
    for (l, s) in large.iter().zip(&small) {
        assert!(
            rect.contains(*l) && rect.contains(*s),
            "a body left the pane: {l:?} {s:?}"
        );
        assert!(
            (*l - *s).length() < 0.01,
            "the fit moved with the scale: {l:?} {s:?}"
        );
    }
    rejects("a fixed unit scale", || {
        let unit = |ic: &PlainIc| -> Vec<egui::Pos2> {
            ic.r.iter()
                .map(|r| crate::explore::trajectory::on_square(rect, [r[0], r[1]]))
                .collect()
        };
        assert!(
            centres(&unit, 1e4).iter().all(|p| rect.contains(*p)),
            "outside the pane"
        )
    });
}

/// Pane 1's defaults, as the proof-of-concept (`docs/gui/reference/ic_inspector.html`) and the spec set them, pinned.
/// Pass criterion, written before the run: every value below equals the code's. Control: the proof-of-concept's own disc
/// radius, `5 + 20·∛m`, whose masses 1 and 8 are not in the ratio 1 : 2 the task asks.
#[test]
fn pane_1_defaults() {
    let table: [(&str, f64, f64); 8] = [
        (
            "largest disc radius, points",
            f64::from(pane_ic::DISC_MAX),
            11.0,
        ),
        (
            "smallest disc radius, points",
            f64::from(pane_ic::DISC_MIN),
            3.0,
        ),
        (
            "velocity handle radius, points",
            f64::from(pane_ic::HANDLE),
            5.0,
        ),
        (
            "positions' share of the pane's half-width",
            crate::widgets::body_canvas::FILL,
            0.5,
        ),
        (
            "longest arrow, share of the fitted half-extent",
            crate::widgets::body_canvas::ARROW_REACH,
            0.7,
        ),
        ("Rotate step, degrees", inspector::ROTATE_DEG, 15.0),
        ("Scale step", inspector::SCALE, 1.25),
        (
            "Boost step, share of the system's own speed",
            inspector::BOOST,
            0.25,
        ),
    ];
    for (name, got, want) in table {
        assert_eq!(got, want, "{name}");
    }
    let radii = pane_ic::disc_radii([1.0, 8.0, 1.0]);
    assert!((f64::from(radii[1] / radii[0]) - 2.0).abs() < 1e-3);
    rejects("the proof-of-concept's 5 + 20·∛m", || {
        let poc = |m: f64| 5.0 + 20.0 * m.cbrt();
        assert!((poc(8.0) / poc(1.0) - 2.0).abs() < 1e-3)
    });
}

/// An edit with no latent point (a mass of 0) is not silently dropped. Pass criterion, written before the
/// run: after the edit ends the window asks for no integration and flags the edit as unintegrated, with the panes'
/// note; a valid edit asks for one and leaves the flag off. Control: the flag after the valid edit is not set.
#[test]
fn a_refused_ic_is_not_a_dropped_edit() {
    // Opening on an IC the engine side refused, then `flag_open` the old way: as a dropped edit.
    let check = |flag_open: bool| {
        let (mut app, mut h, _) = open_with_sample();
        app.windows.inspector.opened(None);
        app.windows.inspector.unintegrated |= flag_open;
        settle(&mut h, &mut app);
        let texts = super::support::frame_texts(&mut h, &mut app);
        let shows = |line: &str| texts.iter().any(|t| t == line);
        assert!(!shows(inspector::EDIT_DROPPED), "an edit was said dropped");
        assert!(shows(inspector::NO_ORBIT), "no note: {texts:?}");
    };
    check(false);
    rejects("the open flagged as a dropped edit", || check(true));
}

#[test]
fn an_edit_with_no_orbit_is_flagged() {
    let (mut app, mut h, _) = open_with_sample();
    let mut ic = app.windows.inspector.ic.expect("an IC");
    ic.m[0] = 0.0;
    app.windows.inspector.ic = Some(ic);
    app.windows.inspector.edit.stale = true;
    assert_eq!(app.windows.inspector.take_request(), None);
    assert!(
        app.windows.inspector.unintegrated,
        "the dropped edit was not flagged"
    );
    settle(&mut h, &mut app);
    let texts = super::support::frame_texts(&mut h, &mut app);
    assert!(
        texts.iter().any(|t| t == inspector::EDIT_DROPPED),
        "no note: {texts:?}"
    );
    let mut fine = app.windows.inspector.ic.expect("an IC");
    fine.m[0] = 1.0;
    app.windows.inspector.ic = Some(fine);
    app.windows.inspector.edit.stale = true;
    assert!(app.windows.inspector.take_request().is_some());
    rejects("a valid edit flagged", || {
        assert!(app.windows.inspector.unintegrated)
    });
}

// ── Inspector pane 2: the unwrapped shape sphere, the gauge buttons, the shared body canvas ──────────────────────────
//
// Pass criteria, written before the runs:
// - `unwrap_landmarks`: for the masses (1, 1, 1) and (1, 2, 3), each binary-collision landmark is drawn within 0.01
//   points of `θ` across and the equator down, `θ` the PoC's mass-weighted `atan2(2ρ̃λ̃, ρ̃² − λ̃²)` of the collinear
//   configuration with that pair coincident, written out here, not the engine's; `L⁺` of equal masses is on the top
//   edge and `L⁻` on the bottom; a collinear IC is on the equator; a clockwise IC is below the equator at the `φ` its
//   `n₃ = 2ρ̃×λ̃/I` gives, written out here; the drawing of the lower IC has no filled rectangle and no text naming a
//   fold, and is the drawing of its mirror twin but for the marker and its guides. Controls: a mapping that folds `n₃`
//   to `|n₃|` puts the clockwise IC above the equator; a shaded lower half; a "mirror-folded" label.
// - `gauge_buttons`: Rotate, Scale and Boost each move the IC (positions or velocities by over 1e-3 of their size),
//   leave the canonical representative and `z` within 1e-9 and the edit un-stale, and pane 2 as it was drawn (every circle
//   within 0.01 points); Reset, Randomise and Burrau-ish change `z` and mark the edit stale; Burrau-ish is the 3-4-5
//   system at rest with masses in the ratio 5 : 4 : 3; a seed replays Randomise. Controls: a shear of the IC moves the
//   representative; Reset that does nothing leaves the rotated IC.
// - `pane_2_bodies`: pane 2 is the representative of the IC pane 1 holds, not of the sample: after an edit of the
//   IC alone it draws differently; its momentum arrows are labelled p1, p2 and p3, the stamp reads `√I = 1.000`, and
//   the shared figure's ρ, λ, CoM and angle labels are on both panes; a shape at 10⁴ and at 10⁻⁴ of the size draws pane 2
//   alike, each body within the pane. Controls: a fixed unit scale draws the large one off the pane; angles read off
//   the wrong vertex are not the triangle's.

mod pane_2 {
    use super::*;
    use crate::windows::inspector::pane_canonical::{draw_sphere, SphereMap};
    use engine::inspector::canonical::{canonical, hopf, landmarks};

    const TAU: f64 = std::f64::consts::TAU;

    fn rect() -> egui::Rect {
        egui::Rect::from_min_size(egui::pos2(20.0, 30.0), egui::vec2(300.0, 300.0))
    }

    /// The PoC's `collisionPhi`: `θ` of the binary collision of `pair` under masses `m`, from the collinear
    /// configuration with that pair at one point and the third at 1.
    fn collision_theta(pair: [usize; 2], m: [f64; 3]) -> f64 {
        let c = (0..3).find(|k| !pair.contains(k)).unwrap();
        let mut x = [0.0; 3];
        x[pair[0]] = -m[c] / (m[pair[0]] + m[pair[1]]);
        x[pair[1]] = x[pair[0]];
        x[c] = 1.0;
        let m01 = m[0] + m[1];
        let rho = x[1] - x[0];
        let lambda = x[2] - (m[0] * x[0] + m[1] * x[1]) / m01;
        let rt = (m[0] * m[1] / m01).sqrt() * rho;
        let lt = (m[2] * m01).sqrt() * lambda;
        (2.0 * rt * lt).atan2(rt * rt - lt * lt).rem_euclid(TAU)
    }

    /// `n₃ = 2ρ̃×λ̃ / I` of the bodies, from the definitions.
    fn n3(ic: &PlainIc) -> f64 {
        let big: f64 = ic.m.iter().sum();
        let m = ic.m.map(|m| m / big);
        let m01 = m[0] + m[1];
        let rho = [ic.r[1][0] - ic.r[0][0], ic.r[1][1] - ic.r[0][1]];
        let lambda = [0, 1].map(|c| ic.r[2][c] - (m[0] * ic.r[0][c] + m[1] * ic.r[1][c]) / m01);
        let (a, b) = ((m[0] * m[1] / m01).sqrt(), (m[2] * m01).sqrt());
        let (rt, lt) = (rho.map(|x| a * x), lambda.map(|x| b * x));
        let i = rt[0] * rt[0] + rt[1] * rt[1] + lt[0] * lt[0] + lt[1] * lt[1];
        2.0 * (rt[0] * lt[1] - rt[1] * lt[0]) / i
    }

    fn triangle(m: [f64; 3], r: [[f64; 2]; 3]) -> PlainIc {
        PlainIc {
            m,
            r,
            v: [[0.0; 2]; 3],
        }
    }

    fn filled_rects(shapes: &[egui::Shape]) -> usize {
        shapes
            .iter()
            .filter(|s| matches!(s, egui::Shape::Rect(r) if r.fill != egui::Color32::TRANSPARENT))
            .count()
    }

    fn texts_of(shapes: &[egui::Shape]) -> Vec<String> {
        shapes
            .iter()
            .filter_map(|s| match s {
                egui::Shape::Text(t) => Some(t.galley.text().to_owned()),
                _ => None,
            })
            .collect()
    }

    /// The drawing carries no shading and no word of a fold.
    fn check_no_fold(shapes: &[egui::Shape]) {
        assert_eq!(filled_rects(shapes), 0, "the map is shaded");
        let words = texts_of(shapes);
        assert!(
            !words
                .iter()
                .any(|t| t.contains("fold") || t.contains("unreachable")),
            "a label names a fold: {words:?}"
        );
    }

    /// Where the landmarks and the ICs fall on the map, against the formulas.
    fn check_landmarks(place: &dyn Fn(&PlainIc) -> egui::Pos2) {
        let area = SphereMap::new(rect()).area;
        let (x_of, y_of) = (
            |theta: f64| area.left() + area.width() * (theta / TAU) as f32,
            |phi: f64| area.top() + area.height() * (phi / std::f64::consts::PI) as f32,
        );
        let near = |a: f32, b: f32, what: &str| {
            assert!((a - b).abs() < 0.01, "{what}: {a} is not {b}");
        };
        for m in [[1.0, 1.0, 1.0], [1.0, 2.0, 3.0]] {
            // The formulas take `Σm = 1`: `μ_λ = m₂M₀₁` is not scale-free.
            let m = m.map(|x| x / m.iter().sum::<f64>());
            let map = SphereMap::new(rect());
            let l = landmarks(m).expect("landmarks");
            for (k, h) in l.bc.iter().enumerate() {
                let pair = [(k + 1) % 3, (k + 2) % 3];
                let at = map.landmark(h);
                near(
                    at.x,
                    x_of(collision_theta(pair, m)),
                    &format!("BC {pair:?} at {m:?}: θ"),
                );
                near(
                    at.y,
                    area.center().y,
                    &format!("BC {pair:?} at {m:?}: on the equator"),
                );
            }
        }
        // The equilateral triangle at equal masses is the pole: the top edge; its mirror the bottom.
        let up = [[0.0, 0.0], [1.0, 0.0], [0.5, 0.75f64.sqrt()]];
        let eq = triangle([1.0; 3], up);
        near(
            place(&eq).y,
            area.top(),
            "L⁺ at equal masses is on the top edge",
        );
        let down = triangle([1.0; 3], up.map(|p| [p[0], -p[1]]));
        near(
            place(&down).y,
            area.bottom(),
            "L⁻ at equal masses is on the bottom edge",
        );
        // Collinear: the equator, at any masses.
        for m in [[1.0; 3], [1.0, 2.0, 3.0]] {
            let line = triangle(m, [[0.0, 0.0], [1.0, 0.0], [2.7, 0.0]]);
            near(
                place(&line).y,
                area.center().y,
                &format!("collinear at {m:?}"),
            );
        }
        // A clockwise IC, below the equator at the φ its n₃ gives.
        let cw = triangle([1.0, 2.0, 3.0], [[0.0, 0.0], [1.0, 0.3], [0.2, -0.9]]);
        let phi = n3(&cw).clamp(-1.0, 1.0).acos();
        assert!(
            n3(&cw) < 0.0 && phi > std::f64::consts::FRAC_PI_2,
            "the IC is not clockwise"
        );
        near(place(&cw).y, y_of(phi), "a clockwise IC at its signed n̂: φ");
        let ccw = triangle([1.0, 2.0, 3.0], cw.r.map(|p| [p[0], -p[1]]));
        near(
            place(&ccw).y,
            y_of(std::f64::consts::PI - phi),
            "its mirror twin: φ",
        );
        near(place(&cw).x, place(&ccw).x, "the twin shares θ");
    }

    fn engine_place(ic: &PlainIc) -> egui::Pos2 {
        SphereMap::new(rect()).at(&hopf(ic.m, ic.r).expect("a point"))
    }

    #[test]
    fn unwrap_landmarks() {
        check_landmarks(&engine_place);
        let cw = triangle([1.0, 2.0, 3.0], [[0.0, 0.0], [1.0, 0.3], [0.2, -0.9]]);
        let ccw = triangle([1.0, 2.0, 3.0], cw.r.map(|p| [p[0], -p[1]]));
        let draw = |ic: &PlainIc| {
            super::super::mock_windows_drawn::painted(|ui| draw_sphere(ui, rect(), ic))
        };
        let (lower, upper) = (draw(&cw), draw(&ccw));
        check_no_fold(&lower);
        check_no_fold(&upper);
        // Both halves alike: the drawings differ by the marker, its guides and the readout of its angles only.
        let guide = egui::Context::default()
            .global_style()
            .visuals
            .hyperlink_color
            .gamma_multiply(0.6);
        let static_part = |shapes: &[egui::Shape]| -> Vec<String> {
            shapes
                .iter()
                .filter_map(|s| match s {
                    egui::Shape::Circle(c) if c.radius != 5.0 => {
                        Some(format!("circle {:?} {}", c.center, c.radius))
                    }
                    egui::Shape::Text(t) if !t.galley.text().starts_with("IC ") => {
                        Some(format!("text {} {:?}", t.galley.text(), t.pos))
                    }
                    egui::Shape::LineSegment { points, stroke } if stroke.color != guide => {
                        Some(format!("segment {points:?}"))
                    }
                    egui::Shape::Rect(r) => Some(format!("rect {:?}", r.rect)),
                    _ => None,
                })
                .collect()
        };
        assert_eq!(
            static_part(&lower),
            static_part(&upper),
            "the halves are drawn unlike"
        );
        let marker = |shapes: &[egui::Shape]| {
            shapes.iter().find_map(|s| match s {
                egui::Shape::Circle(c)
                    if c.radius == 5.0 && c.fill != egui::Color32::TRANSPARENT =>
                {
                    Some(c.center)
                }
                _ => None,
            })
        };
        let equator = SphereMap::new(rect()).area.center().y;
        assert!(
            marker(&lower).expect("a marker").y > equator,
            "the clockwise IC is not below the equator"
        );
        assert!(marker(&upper).expect("a marker").y < equator);
        // Controls.
        rejects("a mapping that folds n₃ to |n₃|", || {
            let folded = |ic: &PlainIc| {
                let mut h = hopf(ic.m, ic.r).unwrap();
                h = engine::inspector::canonical::Hopf::of_n([h.n[0], h.n[1], h.n[2].abs()]);
                SphereMap::new(rect()).at(&h)
            };
            check_landmarks(&folded)
        });
        rejects("a shaded lower half", || {
            let mut shaded = lower.clone();
            let area = SphereMap::new(rect()).area;
            shaded.push(egui::Shape::rect_filled(
                egui::Rect::from_min_max(egui::pos2(area.left(), equator), area.max),
                0.0,
                egui::Color32::from_black_alpha(20),
            ));
            check_no_fold(&shaded)
        });
        rejects("a label of a mirror-folded half", || {
            let mut labelled = lower.clone();
            labelled.extend(super::super::mock_windows_drawn::painted(|ui| {
                ui.painter().text(
                    egui::pos2(60.0, 300.0),
                    egui::Align2::LEFT_BOTTOM,
                    "mirror-folded (unreachable)",
                    egui::FontId::monospace(9.0),
                    egui::Color32::GRAY,
                );
            }));
            check_no_fold(&labelled)
        });
    }

    fn the_ic() -> PlainIc {
        PlainIc {
            m: [1.0, 2.0, 1.5],
            r: [[0.1, 0.2], [1.3, 0.4], [0.5, 1.6]],
            v: [[0.3, -0.2], [-0.1, 0.4], [0.2, 0.1]],
        }
    }

    fn pane_2_circles(ic: &PlainIc) -> Vec<(egui::Pos2, f32)> {
        let shapes = super::super::mock_windows_drawn::painted(|ui| {
            inspector::draw_pane_2(ui, rect(), ic, (false, &Default::default()), None)
        });
        shapes
            .iter()
            .filter_map(|s| match s {
                egui::Shape::Circle(c) => Some((c.center, c.radius)),
                _ => None,
            })
            .collect()
    }

    fn state_with(ic: PlainIc) -> inspector::State {
        let mut s = inspector::State::default();
        let (sim, _) = state(0.0);
        s.seed(Some(&crate::mock::sample::sample(
            &sim.plane,
            [0.4, 0.6],
            0.0,
            10.0,
        )));
        s.ic = Some(ic);
        s.home = Some(ic);
        s.edit.stale = false;
        s
    }

    /// The representative and `z` of the IC pane 1 holds, and what pane 2 draws of it.
    fn check_gauge_leaves(before: &inspector::State, after: &inspector::State) {
        let (a, b) = (before.ic.unwrap(), after.ic.unwrap());
        let (ra, rb) = (canonical(&a).unwrap(), canonical(&b).unwrap());
        for k in 0..3 {
            for c in 0..2 {
                assert!(
                    (ra.ic.r[k][c] - rb.ic.r[k][c]).abs() < 1e-9
                        && (ra.ic.v[k][c] - rb.ic.v[k][c]).abs() < 1e-9,
                    "the representative moved"
                );
            }
        }
        let gap = validation_gap(ra.z.unwrap(), rb.z.unwrap());
        assert!(gap < 1e-9, "z moved by {gap}");
        assert!(!after.edit.stale, "a gauge move marked the edit stale");
        let (ca, cb) = (pane_2_circles(&a), pane_2_circles(&b));
        assert_eq!(ca.len(), cb.len());
        for (p, q) in ca.iter().zip(&cb) {
            assert!(
                (p.0 - q.0).length() < 0.01 && (p.1 - q.1).abs() < 0.01,
                "pane 2 moved: {p:?} to {q:?}"
            );
        }
    }

    /// `‖a − b‖` on `z`, `z_β` on its circle.
    fn validation_gap(a: [f64; 8], b: [f64; 8]) -> f64 {
        (0..8)
            .map(|k| {
                let d = a[k] - b[k];
                let d = if k == 1 {
                    d - TAU * (d / TAU).round()
                } else {
                    d
                };
                d * d
            })
            .sum::<f64>()
            .sqrt()
    }

    #[test]
    fn gauge_buttons() {
        let start = state_with(the_ic());
        for id in ["in_rotate", "in_scale", "in_boost"] {
            let mut s = start.clone();
            let (mut kept, mut edits) = (Default::default(), Vec::new());
            let mut t = 0.0;
            inspector::activate(id, &mut s, &mut t, &mut kept, &mut edits);
            let (a, b) = (start.ic.unwrap(), s.ic.unwrap());
            let moved = (0..3)
                .flat_map(|k| (0..2).map(move |c| (k, c)))
                .map(|(k, c)| (a.r[k][c] - b.r[k][c]).abs() + (a.v[k][c] - b.v[k][c]).abs())
                .fold(0.0, f64::max);
            assert!(moved > 1e-3, "{id} moved nothing: {moved}");
            check_gauge_leaves(&start, &s);
        }
        rejects("a shear of the IC", || {
            let mut s = start.clone();
            let mut ic = s.ic.unwrap();
            for r in &mut ic.r {
                r[0] += 0.3 * r[1];
            }
            s.ic = Some(ic);
            check_gauge_leaves(&start, &s)
        });
        // The presets replace the IC: z changes and the engine is asked to integrate.
        let mut rotated = start.clone();
        let (mut kept, mut edits) = (Default::default(), Vec::new());
        let mut t = 0.0;
        inspector::activate("in_rotate", &mut rotated, &mut t, &mut kept, &mut edits);
        inspector::activate("in_reset", &mut rotated, &mut t, &mut kept, &mut edits);
        assert_eq!(
            rotated.ic, start.home,
            "Reset restores the IC the window opened on"
        );
        assert!(rotated.edit.stale, "Reset is an edit");
        for id in ["in_randomise", "in_burrau"] {
            let mut s = start.clone();
            inspector::activate(id, &mut s, &mut t, &mut kept, &mut edits);
            assert!(s.edit.stale, "{id} is an edit");
            assert_ne!(s.ic, start.ic, "{id} left the IC");
            let z =
                s.ic.unwrap()
                    .latent()
                    .expect("a valid IC has a latent point");
            assert_ne!(Some(z), start.ic.unwrap().latent(), "{id} left z");
        }
        let mut s = start.clone();
        inspector::activate("in_burrau", &mut s, &mut t, &mut kept, &mut edits);
        let ic = s.ic.unwrap();
        let ratio = [ic.m[0] / ic.m[2], ic.m[1] / ic.m[2]];
        assert!(
            (ratio[0] - 5.0 / 3.0).abs() < 1e-12 && (ratio[1] - 4.0 / 3.0).abs() < 1e-12,
            "the masses are not 5 : 4 : 3: {ratio:?}"
        );
        assert!(
            ic.v.iter().flatten().all(|v| *v == 0.0),
            "Burrau-ish is at rest"
        );
        let sides = [ic.distance(1, 2), ic.distance(0, 2), ic.distance(0, 1)];
        let mut sorted = sides;
        sorted.sort_by(f64::total_cmp);
        assert!(
            (sorted[0] / sorted[2] - 0.6).abs() < 1e-12
                && (sorted[1] / sorted[2] - 0.8).abs() < 1e-12,
            "the sides are not 3 : 4 : 5: {sides:?}"
        );
        // A seed replays Randomise; the next press is another IC.
        let (mut a, mut b) = (start.clone(), start.clone());
        inspector::activate("in_randomise", &mut a, &mut t, &mut kept, &mut edits);
        inspector::activate("in_randomise", &mut b, &mut t, &mut kept, &mut edits);
        assert_eq!(a.ic, b.ic, "one seed, two draws");
        let first = a.ic;
        inspector::activate("in_randomise", &mut a, &mut t, &mut kept, &mut edits);
        assert_ne!(a.ic, first, "the second press repeats the first");
        rejects("a Reset that does nothing", || {
            let mut s = start.clone();
            inspector::activate("in_rotate", &mut s, &mut t, &mut kept, &mut edits);
            assert_eq!(s.ic, start.home)
        });
    }

    #[test]
    fn pane_2_bodies() {
        let ic = the_ic();
        let draw = |ic: &PlainIc, sphere: bool| {
            super::super::mock_windows_drawn::painted(|ui| {
                inspector::draw_pane_2(ui, rect(), ic, (sphere, &Default::default()), None)
            })
        };
        let words = texts_of(&draw(&ic, false));
        for want in [
            "p1",
            "p2",
            "p3",
            "√I = 1.000  (I = |ρ̃|²+|λ̃|²)",
            "CoM",
            "ρ",
            "λ",
        ] {
            assert!(
                words.iter().any(|t| t == want),
                "no `{want}` on pane 2: {words:?}"
            );
        }
        let pane_1 = texts_of(&super::super::mock_windows_drawn::painted(|ui| {
            let canvas = inspector::pane_ic::canvas_of(rect(), &ic);
            inspector::pane_ic::draw(ui, &canvas, &ic, &[None; 3]);
        }));
        for want in ["CoM", "ρ", "λ"] {
            assert!(
                pane_1.iter().any(|t| t == want),
                "no `{want}` on pane 1: {pane_1:?}"
            );
        }
        // Angles: the labels are the triangle's interior angles, which sum to 180°.
        let angles = crate::widgets::body_canvas::vertex_angles(&ic.r);
        assert!((angles.iter().sum::<f64>() - 180.0).abs() < 1e-9);
        for pane in [&words, &pane_1] {
            for a in angles {
                let label = format!("{a:.0}°");
                assert!(pane.contains(&label), "no angle `{label}` in {pane:?}");
            }
        }
        rejects("angles read off the wrong vertex", || {
            let r = ic.r;
            let wrong = crate::widgets::body_canvas::vertex_angles(&[r[0], r[0], r[2]]);
            assert!((wrong.iter().sum::<f64>() - 180.0).abs() < 1e-9)
        });
        // Recomputed from the IC pane 1 holds: an edit of it alone redraws pane 2.
        let mut edited = ic;
        edited.v[1] = [-0.9, 0.0];
        assert_ne!(
            geometry(&draw(&ic, false)),
            geometry(&draw(&edited, false)),
            "an edit of the IC did not redraw pane 2"
        );
        // Large and small configurations draw alike, inside the pane.
        let sized = |k: f64| {
            let mut s = ic;
            s.scale(k, [0.0, 0.0]);
            s
        };
        let discs = |ic: &PlainIc| -> Vec<egui::Pos2> {
            let canvas = crate::windows::inspector::pane_canonical::canvas_of(
                crate::windows::inspector::pane_canonical::under_caption(rect()),
                &canonical(ic).unwrap().ic,
            );
            canonical(ic)
                .unwrap()
                .ic
                .r
                .iter()
                .map(|r| canvas.to(*r))
                .collect()
        };
        let (large, small) = (discs(&sized(1e4)), discs(&sized(1e-4)));
        for (l, s) in large.iter().zip(&small) {
            assert!(
                rect().contains(*l) && rect().contains(*s),
                "a body left the pane: {l:?} {s:?}"
            );
            assert!(
                (*l - *s).length() < 0.01,
                "the fit moved with the scale: {l:?} {s:?}"
            );
        }
        let stamped = texts_of(&draw(&sized(1e4), false));
        assert!(
            stamped.iter().any(|t| t.starts_with("√I = 1.000")),
            "the large one has no stamp"
        );
        rejects("a fixed unit scale", || {
            let unit = |ic: &PlainIc| -> Vec<egui::Pos2> {
                ic.r.iter()
                    .map(|r| crate::explore::trajectory::on_square(rect(), [r[0], r[1]]))
                    .collect()
            };
            assert!(
                unit(&sized(1e4)).iter().all(|p| rect().contains(*p)),
                "outside the pane"
            )
        });
    }
}
