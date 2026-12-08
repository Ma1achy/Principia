//! `mock_console_height` (REQ-GUI-215; R-463 K1 to K3; render_gui_spec §G12, §G5, §G3): on the mock, pointer and keyboard
//! scripts on the console's height. A drag on its top edge sets the height, held at both ends, and the height survives
//! a restart; a double-click, and View › reset layout, return it to its default; a click on maximise, and M with the
//! focus in the console, toggle the full height below the top bar and back to the dragged height; M while the search
//! field is typed in types 'm'; → from Clear reaches maximise, then ×; maximised, the console covers the panels and the
//! figure; the hover label stays on the strip of figure a dragged console leaves; a basis editor it covers is hidden and takes
//! no input, and a panel's popup it reaches closes; over the whole page, it leaves only the top bar and the footer to the
//! keys, and opening by itself it does not go over the page, as it takes no focus. Each check also runs on an outcome it must reject (R-176, through `rejects`; gui takes no dependency on
//! validation, R-187): a console of fixed height, an M that types nothing outside the field, and the others named.

use std::path::{Path, PathBuf};

use eframe::egui::{self, pos2, vec2, CursorIcon, Event, Key, Modifiers, Rect, Shape};
use engine::contract::view_ui::{KeyMode, Window};

use super::mock_layout_splitters::{current, drag};
use super::support::{
    click, click_scope, focus, headless, mock_app, press, rejects, shapes, FORMAT,
};
use crate::app::App;
use crate::explore::breadcrumb;
use crate::explore::footer::FOOTER;
use crate::explore::hover_label::BACKING;
use crate::explore::manifold_view::chart::editor_ends_above;
use crate::explore::manifold_view::lock::LOCK_HERE;
use crate::explore::manifold_view::navigate::figure_coords;
use crate::explore::manifold_view::{
    control_reached, point, AXES, PRESET, Q1_COMPONENTS, Q1_EDIT, TILT_X,
};
use crate::explore::top_bar::TOP_BAR;
use crate::explore::{COMPASS, COMPASS_H, FIGURE};
use crate::headless::{Headless, FRAME_S};
use crate::layout::{console_handle, Layout, Splits, HANDLE, MIN_CONSOLE_H};
use crate::mock::MockEngine;
use crate::settings::{Settings, Store, CONSOLE_TOP, FILE};
use crate::side::{EngineSide, MockSide};
use crate::windows::console::{
    CLEAR, CLOSE, COPY, HEADER, LOG, MAXIMISE, MAXIMISE_TEXT, SEARCH, WINDOW,
};

const NONE: Modifiers = Modifiers::NONE;
const NAV: KeyMode = KeyMode::Navigation;
const INTERACT: KeyMode = KeyMode::Interaction;

/// A directory of its own for test `name`, empty.
fn scratch(name: &str) -> PathBuf {
    let dir = crate::tests::scratch_path::unique(
        None,
        format!("principia-gui-console-{}-{name}", std::process::id()),
    );
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("a scratch directory");
    dir
}

fn settle(h: &mut Headless, app: &mut App<MockSide>) {
    for _ in 0..3 {
        let _ = h.frame(app, Vec::new());
    }
}

/// `app` with its console opened by Enter on the footer, the focus on its header bar scope.
fn open_console(h: &mut Headless, app: &mut App<MockSide>) {
    settle(h, app);
    app.view.focus.path.clear();
    press(h, app, Key::Tab, Modifiers::SHIFT);
    assert_eq!(focus(app), [FOOTER]);
    press(h, app, Key::Enter, NONE);
    settle(h, app);
    assert!(app.is_open(Window::Console));
    assert_eq!(focus(app), [WINDOW, HEADER]);
}

/// A GUI on the mock with its console open.
fn opened() -> (App<MockSide>, Headless) {
    let mut app = mock_app();
    let mut h = headless();
    open_console(&mut h, &mut app);
    (app, h)
}

/// A GUI on the mock, its settings at `path`, with its console open.
fn opened_at(path: &Path) -> (App<MockSide>, Headless) {
    let mut app = App::with_settings(
        MockSide::new(MockEngine::new(), None),
        FORMAT,
        Store::at(path),
    );
    let mut h = headless();
    open_console(&mut h, &mut app);
    (app, h)
}

/// Where the console was drawn last frame.
fn drawn(app: &App<MockSide>) -> Rect {
    app.keyboard
        .place_of(WINDOW)
        .expect("the console drawn")
        .rect
}

/// A drag on the console's top edge by `by` points, down positive.
fn drag_edge(h: &mut Headless, app: &mut App<MockSide>, by: f32) {
    let from = pos2(200.0, drawn(app).min.y);
    drag(h, app, from, from + vec2(0.0, by));
}

/// The height below the top bar on `h`.
fn full(h: &Headless, app: &App<MockSide>) -> Rect {
    current(h, app).page
}

/// `a` and `b` the same rect, but for egui's rounding of a window's place.
fn same(a: Rect, b: Rect) {
    for (x, y) in [
        (a.min.x, b.min.x),
        (a.min.y, b.min.y),
        (a.max.x, b.max.x),
        (a.max.y, b.max.y),
    ] {
        assert!((x - y).abs() < 0.1, "{a:?}, want {b:?}");
    }
}

fn near(a: f32, b: f32, what: &str) {
    assert!((a - b).abs() <= 1.0, "{what}: {a}, want {b}");
}

/// Presses M with `modifiers`.
fn m(h: &mut Headless, app: &mut App<MockSide>, modifiers: Modifiers) {
    press(h, app, Key::M, modifiers);
    let _ = h.frame(app, Vec::new());
}

#[test]
fn mock_console_height_a_drag_on_the_top_edge_sets_it() {
    let (mut app, mut h) = opened();
    let before = drawn(&app);
    let default = current(&h, &app).bottom_row;
    same(before, default);
    assert_eq!(app.splits.console_top(), None);
    drag_edge(&mut h, &mut app, -100.0);
    let after = drawn(&app);
    near(after.min.y, before.min.y - 100.0, "the top edge");
    near(after.max.y, before.max.y, "docked above the footer");
    near(after.min.x, before.min.x, "its left");
    near(after.max.x, before.max.x, "its right");
    assert!(app.splits.console_top().is_some());
    // No panel moved: the console is over them, no splitter of theirs is its.
    assert_eq!(current(&h, &app).bottom_row, default);
    // Down too, and followed in the frame the pointer moves.
    let from = pos2(200.0, after.min.y);
    let button = |pressed| Event::PointerButton {
        pos: from,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: NONE,
    };
    let _ = h.frame(&mut app, vec![Event::PointerMoved(from)]);
    let _ = h.frame(&mut app, vec![button(true)]);
    let _ = h.frame(&mut app, vec![Event::PointerMoved(from + vec2(0.0, 40.0))]);
    near(drawn(&app).min.y, after.min.y + 40.0, "during the drag");
    // Back where it began: as it was, exactly.
    let top = app.splits.console_top();
    let _ = h.frame(&mut app, vec![Event::PointerMoved(from)]);
    let _ = h.frame(&mut app, vec![button(false)]);
    near(drawn(&app).min.y, after.min.y, "back");
    assert_ne!(app.splits.console_top(), top);
    // The control: a console of fixed height, which the drag leaves where it was.
    let check = |top: f32| near(top, before.min.y - 100.0, "the top edge");
    check(after.min.y);
    rejects("a console of fixed height", || check(before.min.y));
}

#[test]
fn mock_console_height_is_held_at_both_ends() {
    let (mut app, mut h) = opened();
    let page = full(&h, &app);
    // Up past the top bar: the full height below it, never over it.
    drag_edge(&mut h, &mut app, -2000.0);
    same(drawn(&app), page);
    // Down past the footer: the header bar and four log rows.
    drag_edge(&mut h, &mut app, 2000.0);
    let least = drawn(&app);
    near(least.height(), MIN_CONSOLE_H, "the least height");
    near(least.max.y, page.max.y, "docked");
    let _ = h.frame(&mut app, Vec::new());
    assert_eq!(app.windows.console.page, 4, "four log rows show");
    let log = app.keyboard.place_of(LOG).expect("the log").rect;
    assert!(least.contains_rect(log), "{log:?} in {least:?}");
    let foot = app.keyboard.place_of(HEADER).expect("the header").rect;
    assert!(least.contains_rect(foot), "{foot:?} in {least:?}");
    // No larger than it takes: a row less and a page of two.
    let row = app.windows.console.page as f32;
    let spare = log.height() - (row * 18.0 + (row - 1.0) * 3.0);
    assert!(spare < 21.0, "{spare} spare");
    // The controls: a GUI whose drags took no hold of the edge, starting off its handle, reached neither end.
    let (mut slack, mut h2) = opened();
    let off = pos2(200.0, drawn(&slack).min.y + HANDLE * 4.0);
    drag(&mut h2, &mut slack, off, off + vec2(0.0, -2000.0));
    let top = drawn(&slack);
    rejects("a drag that stopped short of the top bar", || {
        same(top, page)
    });
    drag(&mut h2, &mut slack, off, off + vec2(0.0, 2000.0));
    let height = drawn(&slack).height();
    rejects("a drag that stopped short of the least height", || {
        near(height, MIN_CONSOLE_H, "the least height")
    });
}

#[test]
fn mock_console_height_keeps_its_share_held_as_the_window_shrinks() {
    let (mut app, mut h) = opened();
    drag_edge(&mut h, &mut app, 2000.0);
    let fraction = app.splits.console_top().expect("dragged");
    h.set_size([2160, 900]);
    settle(&mut h, &mut app);
    let layout = current(&h, &app);
    assert_eq!(app.splits.console_top(), Some(fraction));
    near(drawn(&app).height(), MIN_CONSOLE_H, "held at its least");
    assert!(layout.console.min.y >= layout.page.min.y);
    // A window too short for the minimum: the top bar wins, the console never over it.
    let tiny = Layout::with_splits(
        Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 100.0)),
        1.0,
        &app.splits,
    );
    assert_eq!(tiny.console.min.y, tiny.footer.min.y - MIN_CONSOLE_H);
    // The control: a console that kept the height below the top bar, not its least.
    let whole = layout.page.height();
    rejects("a console not held as the window shrank", || {
        near(whole, MIN_CONSOLE_H, "held at its least")
    });
}

#[test]
fn mock_console_height_survives_a_restart() {
    let dir = scratch("restart");
    let path = dir.join(FILE);
    let (top, rect) = {
        let (mut app, mut h) = opened_at(&path);
        drag_edge(&mut h, &mut app, -120.0);
        (app.splits.console_top(), drawn(&app))
    };
    assert!(top.is_some());
    let text = std::fs::read_to_string(&path).expect("saved as the drag ended");
    assert!(text.contains(&format!("\"{CONSOLE_TOP}\"")), "{text}");
    let (app, h) = opened_at(&path);
    assert_eq!(app.splits.console_top(), top);
    same(drawn(&app), rect);
    same(current(&h, &app).console, rect);
    // The GUI that forgets: the same drag, no store.
    let (forgot, _) = opened();
    let got = drawn(&forgot);
    rejects("a GUI that forgets the height", || assert_eq!(got, rect));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn mock_console_height_the_file_reads_back() {
    let default = Settings::default();
    assert!(
        !default.to_json().contains(CONSOLE_TOP),
        "undragged, unnamed"
    );
    let mut layout = Splits::default();
    layout.set_console_top(Some(0.25));
    let settings = Settings {
        layout,
        ..Settings::default()
    };
    assert_eq!(Settings::from_json(&settings.to_json()), Ok(settings));
    for edge in ["0", "1"] {
        let text = format!(r#"{{"layout": {{"{CONSOLE_TOP}": {edge}}}}}"#);
        assert!(Settings::from_json(&text).is_ok(), "{text}");
    }
    for bad in ["-0.01", "1.01", "\"0.5\""] {
        let text = format!(r#"{{"layout": {{"{CONSOLE_TOP}": {bad}}}}}"#);
        assert!(Settings::from_json(&text).is_err(), "{text}");
    }
    rejects("an unreadable height read", || {
        Settings::from_json(&format!(r#"{{"layout": {{"{CONSOLE_TOP}": 2}}}}"#)).unwrap();
    });
}

#[test]
fn mock_console_height_a_double_click_resets_it() {
    let dir = scratch("double");
    let path = dir.join(FILE);
    let (mut app, mut h) = opened_at(&path);
    drag_edge(&mut h, &mut app, -100.0);
    let moved = drawn(&app);
    let default = current(&h, &app).bottom_row;
    assert_ne!(moved, default);
    let at = pos2(200.0, moved.min.y);
    h.set_frame_step(0.05);
    for _ in 0..2 {
        for events in crate::capture::click(at) {
            let _ = h.frame(&mut app, events);
        }
    }
    h.set_frame_step(FRAME_S);
    settle(&mut h, &mut app);
    same(drawn(&app), default);
    assert_eq!(app.splits.console_top(), None);
    assert_eq!(Store::at(&path).load().settings.layout.console_top(), None);
    rejects("a double-click that leaves it", || {
        assert_eq!(moved, default)
    });
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn mock_console_height_view_reset_layout_restores_it() {
    let dir = scratch("reset");
    let path = dir.join(FILE);
    let (mut app, mut h) = opened_at(&path);
    drag_edge(&mut h, &mut app, -100.0);
    let dragged = drawn(&app);
    click_scope(&mut h, &mut app, MAXIMISE);
    assert!(app.windows.console.maximised);
    click(&mut h, &mut app, "View");
    click(&mut h, &mut app, "reset layout");
    settle(&mut h, &mut app);
    assert_eq!(app.splits, Splits::default());
    assert!(!app.windows.console.maximised, "reset takes it back");
    same(drawn(&app), current(&h, &app).bottom_row);
    assert_eq!(Store::at(&path).load().settings.layout, Splits::default());
    let default = current(&h, &app).bottom_row;
    rejects("a reset that left the dragged height", || {
        same(dragged, default)
    });
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn mock_console_height_the_edge_shows_a_resize_cursor_and_is_no_keyboard_element() {
    let (mut app, mut h) = opened();
    let rect = drawn(&app);
    assert_eq!(console_handle(rect).height(), HANDLE);
    assert_eq!(console_handle(rect).center().y, rect.min.y);
    let cursor = |h: &mut Headless, app: &mut App<MockSide>, at| {
        let _ = h.frame(app, vec![Event::PointerMoved(at)]);
        h.frame(app, Vec::new()).platform_output.cursor_icon
    };
    // Each end of the strip is on the handle, and a point past it off, inside and above the console.
    let half = HANDLE / 2.0 - 0.5;
    for y in [rect.min.y - half, rect.min.y, rect.min.y + half] {
        let got = cursor(&mut h, &mut app, pos2(200.0, y));
        assert_eq!(got, CursorIcon::ResizeVertical, "at {y}");
    }
    let inside = cursor(&mut h, &mut app, pos2(rect.center().x, rect.center().y));
    assert_eq!(inside, CursorIcon::Default);
    rejects("an edge with no cursor", || {
        assert_eq!(inside, CursorIcon::ResizeVertical)
    });
    let tree = app.keyboard.tree(app.view.mode);
    assert_eq!(tree.children(Some(WINDOW)), [HEADER, LOG]);
}

#[test]
fn mock_console_height_on_the_stain_page_too() {
    let (mut app, mut h) = opened();
    app.view.mode = engine::contract::view_ui::Mode::Stain;
    settle(&mut h, &mut app);
    let before = drawn(&app);
    drag_edge(&mut h, &mut app, -60.0);
    near(drawn(&app).min.y, before.min.y - 60.0, "the top edge");
    m(&mut h, &mut app, NONE);
    assert!(app.windows.console.maximised, "M on the Stain page");
    let page = full(&h, &app);
    same(drawn(&app), page);
    rejects("a console that M left docked on the Stain page", || {
        same(before, page)
    });
}

#[test]
fn mock_console_height_a_click_on_maximise_toggles_it() {
    let (mut app, mut h) = opened();
    drag_edge(&mut h, &mut app, -50.0);
    let dragged = drawn(&app);
    click_scope(&mut h, &mut app, MAXIMISE);
    let _ = h.frame(&mut app, Vec::new());
    assert!(app.windows.console.maximised);
    same(drawn(&app), full(&h, &app));
    assert_eq!(
        focus(&app),
        [WINDOW, HEADER, MAXIMISE],
        "the click moved the focus onto it (R-450 A3)"
    );
    click_scope(&mut h, &mut app, MAXIMISE);
    let _ = h.frame(&mut app, Vec::new());
    assert!(!app.windows.console.maximised);
    same(drawn(&app), dragged);
    let got = drawn(&app);
    let page = full(&h, &app);
    rejects("a toggle that stays maximised", || assert_eq!(got, page));
}

#[test]
fn mock_console_height_m_toggles_it_with_the_focus_in_the_console() {
    let (mut app, mut h) = opened();
    let docked = drawn(&app);
    let page = full(&h, &app);
    // On the header bar scope, navigating.
    m(&mut h, &mut app, NONE);
    same(drawn(&app), page);
    m(&mut h, &mut app, NONE);
    same(drawn(&app), docked);
    // On a control of it.
    press(&mut h, &mut app, Key::Enter, NONE);
    m(&mut h, &mut app, NONE);
    same(drawn(&app), page);
    press(&mut h, &mut app, Key::Escape, NONE);
    // On the log, navigating and interacting: either mode.
    press(&mut h, &mut app, Key::ArrowDown, NONE);
    assert_eq!(focus(&app), [WINDOW, LOG]);
    m(&mut h, &mut app, NONE);
    same(drawn(&app), docked);
    press(&mut h, &mut app, Key::Enter, NONE);
    assert_eq!(app.view.focus.mode, INTERACT);
    m(&mut h, &mut app, NONE);
    same(drawn(&app), page);
    assert_eq!(app.view.focus.mode, INTERACT, "M moved no focus");
    // With a modifier it is another key: the system's Cmd+M among them.
    for modifiers in [Modifiers::COMMAND, Modifiers::SHIFT, Modifiers::ALT] {
        m(&mut h, &mut app, modifiers);
        same(drawn(&app), page);
    }
    // One toggle a press: the system's repeats are not presses.
    let held = |repeat| Event::Key {
        key: Key::M,
        physical_key: None,
        pressed: true,
        repeat,
        modifiers: NONE,
    };
    let _ = h.frame(&mut app, vec![held(false)]);
    same(drawn(&app), docked);
    let _ = h.frame(&mut app, vec![held(true)]);
    let _ = h.frame(&mut app, Vec::new());
    same(drawn(&app), docked);
    let released = Event::Key {
        key: Key::M,
        physical_key: None,
        pressed: false,
        repeat: false,
        modifiers: NONE,
    };
    let _ = h.frame(&mut app, vec![released]);
    m(&mut h, &mut app, NONE);
    same(drawn(&app), page);
    // The `?` overlay takes every key.
    press(&mut h, &mut app, Key::Questionmark, Modifiers::SHIFT);
    m(&mut h, &mut app, NONE);
    same(drawn(&app), page);
    press(&mut h, &mut app, Key::Escape, NONE);
    let rows = app.keyboard.tree(app.view.mode).shortcuts();
    assert!(rows.iter().any(|(key, _)| *key == "M"), "on the overlay");
    let got = drawn(&app);
    rejects("an M that did nothing", || same(got, docked));
}

#[test]
fn mock_console_height_m_with_the_focus_elsewhere_does_nothing() {
    // The console open by itself, on an error, the focus in the top bar.
    let mut app = mock_app();
    let mut h = headless();
    settle(&mut h, &mut app);
    press(&mut h, &mut app, Key::Tab, NONE);
    app.side().engine().raise_error();
    settle(&mut h, &mut app);
    assert!(app.is_open(Window::Console));
    assert_eq!(focus(&app), ["top_bar"]);
    let docked = drawn(&app);
    m(&mut h, &mut app, NONE);
    same(drawn(&app), docked);
    assert!(!app.windows.console.maximised);
    let page = full(&h, &app);
    rejects("M from outside it", || assert_eq!(docked, page));
}

/// M and its text, as a window sends them.
fn typed_m() -> Vec<Event> {
    vec![
        Event::Key {
            key: Key::M,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: NONE,
        },
        Event::Text("m".to_owned()),
    ]
}

/// M pressed, as a window sends it with its text, and released.
fn type_m(h: &mut Headless, app: &mut App<MockSide>) {
    let _ = h.frame(app, typed_m());
    let release = Event::Key {
        key: Key::M,
        physical_key: None,
        pressed: false,
        repeat: false,
        modifiers: NONE,
    };
    let _ = h.frame(app, vec![release]);
    let _ = h.frame(app, Vec::new());
}

#[test]
fn mock_console_height_m_while_typing_types_m() {
    let (mut app, mut h) = opened();
    press(&mut h, &mut app, Key::Enter, NONE);
    while focus(&app).last() != Some(&SEARCH) {
        press(&mut h, &mut app, Key::ArrowRight, NONE);
    }
    let check = |app: &App<MockSide>| {
        assert_eq!(app.windows.console.text, "m", "M typed");
        assert!(!app.windows.console.maximised, "M toggled nothing");
    };
    // Outside the field, on it but not typing: M toggles and types nothing.
    type_m(&mut h, &mut app);
    assert_eq!(app.windows.console.text, "", "typed with no field held");
    assert!(app.windows.console.maximised);
    rejects("an M that types nothing outside the field", || check(&app));
    m(&mut h, &mut app, NONE);
    // In it: Enter starts typing.
    press(&mut h, &mut app, Key::Enter, NONE);
    assert_eq!(app.view.focus.mode, INTERACT);
    type_m(&mut h, &mut app);
    check(&app);
    // A click on it types at once (R-456).
    press(&mut h, &mut app, Key::Escape, NONE);
    assert_eq!(app.view.focus.mode, NAV);
    click_scope(&mut h, &mut app, SEARCH);
    assert_eq!(app.view.focus.mode, INTERACT);
    type_m(&mut h, &mut app);
    assert_eq!(app.windows.console.text, "mm");
    assert!(!app.windows.console.maximised);
}

#[test]
fn mock_console_height_the_arrow_reaches_maximise_then_close() {
    let (mut app, mut h) = opened();
    press(&mut h, &mut app, Key::Enter, NONE);
    let crumb =
        |app: &App<MockSide>| breadcrumb::text(app.keyboard.tree(app.view.mode), &app.view.focus);
    while focus(&app).last() != Some(&CLEAR) {
        press(&mut h, &mut app, Key::ArrowRight, NONE);
    }
    press(&mut h, &mut app, Key::ArrowRight, NONE);
    assert_eq!(focus(&app), [WINDOW, HEADER, MAXIMISE], "→ from Clear");
    assert!(
        crumb(&app).ends_with("Console › Header › Maximise"),
        "{}",
        crumb(&app)
    );
    let got = focus(&app).last().map(|s| (*s).to_owned());
    rejects("× right after Clear", || {
        assert_eq!(got.as_deref(), Some(CLOSE))
    });
    press(&mut h, &mut app, Key::Enter, NONE);
    let _ = h.frame(&mut app, Vec::new());
    assert!(app.windows.console.maximised, "Enter acts as its click");
    same(drawn(&app), full(&h, &app));
    press(&mut h, &mut app, Key::ArrowRight, NONE);
    assert_eq!(focus(&app), [WINDOW, HEADER, CLOSE], "→ from maximise");
    press(&mut h, &mut app, Key::ArrowLeft, NONE);
    press(&mut h, &mut app, Key::ArrowLeft, NONE);
    assert_eq!(focus(&app), [WINDOW, HEADER, CLEAR]);
    // Drawn in that order, left to right.
    let x = |id| app.keyboard.place_of(id).expect("drawn").rect.center().x;
    assert!(x(COPY) < x(CLEAR));
    assert!(x(CLEAR) < x(MAXIMISE));
    assert!(x(MAXIMISE) < x(CLOSE));
}

#[test]
fn mock_console_height_maximised_it_covers_the_panels_and_the_figure() {
    let (mut app, mut h) = opened();
    m(&mut h, &mut app, NONE);
    let layout = current(&h, &app);
    let rect = drawn(&app);
    for (what, panel) in [
        ("the Manifold view", layout.manifold_view),
        ("the figure", layout.figure),
        ("the Trajectory panel", layout.trajectory),
        ("the bottom row", layout.bottom_row),
    ] {
        assert!(rect.expand(0.1).contains_rect(panel), "{what}");
    }
    assert!(
        !rect.intersects(layout.top_bar.shrink(1.0)),
        "not the top bar"
    );
    near(rect.max.y, layout.footer.min.y, "the footer stays");
    // On the figure the console takes the pointer: no hover goes to the engine.
    let over = layout.figure.center();
    let _ = h.frame(&mut app, vec![Event::PointerMoved(over)]);
    let _ = h.frame(&mut app, Vec::new());
    assert_eq!(
        app.snapshot().render.hover,
        Default::default(),
        "no hover under it"
    );
    // Restored, the same point hovers.
    m(&mut h, &mut app, NONE);
    let _ = h.frame(&mut app, vec![Event::PointerMoved(over)]);
    let _ = h.frame(&mut app, Vec::new());
    let _ = h.frame(&mut app, Vec::new());
    let hover = app.snapshot().render.hover.clone();
    assert_ne!(hover, Default::default(), "restored, it hovers");
    rejects("a hover under the console", || {
        assert_eq!(hover, Default::default())
    });
}

#[test]
fn mock_console_height_the_hover_label_stays_on_the_strip_it_leaves() {
    // A strip of figure shorter than the label, one row 20 points tall, whose top `placed` holds at the figure's top, so
    // its height overruns.
    const STRIP: f32 = 14.0;
    let (mut app, mut h) = opened();
    let figure = current(&h, &app).figure;
    let by = figure.min.y + STRIP - drawn(&app).min.y;
    drag_edge(&mut h, &mut app, by);
    let top = current(&h, &app).console.min.y;
    near(top, figure.min.y + STRIP, "the strip");
    // In the strip, clear of the handle on the console's edge.
    let cursor = pos2(figure.center().x, figure.min.y + 5.0);
    let _ = h.frame(&mut app, vec![Event::PointerMoved(cursor)]);
    let _ = h.frame(&mut app, Vec::new());
    let output = h.frame(&mut app, Vec::new());
    let s = app.snapshot();
    let sample = s.sample.as_ref().expect("a sample under the cursor");
    let text = crate::explore::hover_label::text(sample, s.render.playhead.t, s.sim.horizon.t);
    let label: Vec<(Rect, Rect)> = output
        .shapes
        .iter()
        .filter_map(|clipped| match &clipped.shape {
            Shape::Rect(r) if r.fill == BACKING => Some((r.rect, clipped.clip_rect)),
            Shape::Text(t) if t.galley.text() == text => {
                Some((t.galley.rect.translate(t.pos.to_vec2()), clipped.clip_rect))
            }
            _ => None,
        })
        .collect();
    assert_eq!(label.len(), 2, "the backing and the text: {label:?}");
    let on_strip = |rect: Rect, clip: Rect| {
        let shows = rect.intersect(clip);
        assert!(
            shows.max.y <= top,
            "{rect:?} clipped to {clip:?} is past {top}"
        );
    };
    for (rect, clip) in label {
        assert!(rect.max.y > top, "{rect:?} is shorter than the strip");
        on_strip(rect, clip);
        rejects("the label clipped to the whole canvas", || {
            on_strip(rect, figure)
        });
    }
}

/// A GUI with its console open and `q₁`'s basis editor open, and where its first field is.
fn editing() -> (App<MockSide>, Headless, Rect) {
    let (mut app, mut h) = opened();
    click_scope(&mut h, &mut app, Q1_EDIT);
    settle(&mut h, &mut app);
    let field = app.keyboard.place_of(Q1_COMPONENTS[0]).expect("drawn").rect;
    (app, h, field)
}

/// That the basis editor is neither drawn nor over the console at `at`, a point the console covers: no field placed, no
/// field's label painted after the console's, and the pointer on the console's layer.
fn editor_gone(h: &mut Headless, app: &mut App<MockSide>, at: egui::Pos2) {
    let drawn = shapes(h, app);
    let text = |s: &Shape| match s {
        Shape::Text(t) => Some(t.galley.text().to_owned()),
        _ => None,
    };
    let console = drawn
        .iter()
        .position(|s| text(s).as_deref() == Some(MAXIMISE_TEXT))
        .expect("the console drawn");
    let after = drawn[console..].iter().filter_map(text);
    assert!(!after.into_iter().any(|t| AXES.contains(&t.as_str())));
    assert!(app.keyboard.place_of(Q1_COMPONENTS[0]).is_none());
    let layer = h.ctx.layer_id_at(at).expect("a layer");
    assert_eq!(layer.order, egui::Order::Middle, "{layer:?}");
}

/// The pointer's drag on `at` moved the basis.
fn dragging_edits(h: &mut Headless, app: &mut App<MockSide>, at: egui::Pos2) -> bool {
    let before = app.snapshot().sim.plane.q1;
    drag(h, app, at, at + vec2(40.0, 0.0));
    app.snapshot().sim.plane.q1 != before
}

#[test]
fn mock_console_height_maximised_it_hides_the_basis_editor() {
    let (mut app, mut h, field) = editing();
    let at = field.center();
    rejects("the editor at the default height", || {
        editor_gone(&mut h, &mut app, at)
    });
    click_scope(&mut h, &mut app, MAXIMISE);
    settle(&mut h, &mut app);
    editor_gone(&mut h, &mut app, at);
    assert!(app.manifold.editing[0], "it stays asked for");
    assert!(!dragging_edits(&mut h, &mut app, at), "no input through it");
    click_scope(&mut h, &mut app, MAXIMISE);
    settle(&mut h, &mut app);
    assert!(
        app.keyboard.place_of(Q1_COMPONENTS[0]).is_some(),
        "it comes back"
    );
    assert!(dragging_edits(&mut h, &mut app, at), "and takes the drag");
}

#[test]
fn mock_console_height_dragged_over_it_hides_the_basis_editor() {
    let (mut app, mut h, field) = editing();
    // The editor's bottom edge: its field's, with the frame's margin; a little under, the whole editor shows.
    let edge = drawn(&app).min.y;
    drag_edge(&mut h, &mut app, field.max.y + 30.0 - edge);
    settle(&mut h, &mut app);
    let clear = app.keyboard.place_of(Q1_COMPONENTS[0]);
    assert!(clear.is_some(), "the console under the editor keeps it");
    rejects("the editor clear of the console", || {
        editor_gone(&mut h, &mut app, field.center())
    });
    // Over the editor's lower part only: a part over the console is as bad as the whole.
    let edge = drawn(&app).min.y;
    drag_edge(&mut h, &mut app, field.max.y + 2.0 - edge);
    settle(&mut h, &mut app);
    let top = drawn(&app).min.y;
    let at = pos2(field.center().x, top + 20.0);
    editor_gone(&mut h, &mut app, at);
    assert!(app.manifold.editing[0], "it stays asked for");
    // Up past it.
    drag_edge(&mut h, &mut app, field.min.y - 30.0 - top);
    settle(&mut h, &mut app);
    editor_gone(&mut h, &mut app, field.center());
    assert!(!dragging_edits(&mut h, &mut app, field.center()));
}

#[test]
fn mock_console_height_the_focus_leaves_an_editor_it_hides() {
    let path = |app: &App<MockSide>, id| app.keyboard.tree(app.view.mode).path_to(id);
    let (mut app, mut h, field) = editing();
    let on_field = |h: &mut Headless, app: &mut App<MockSide>| {
        app.view.focus.path = path(app, Q1_COMPONENTS[0]);
        app.view.focus.mode = INTERACT;
        let _ = h.frame(app, Vec::new());
    };
    on_field(&mut h, &mut app);
    let kept = app.view.focus.clone();
    assert_eq!(kept.path, path(&app, Q1_COMPONENTS[0]), "the editor shows");
    let edge = drawn(&app).min.y;
    drag_edge(&mut h, &mut app, field.min.y - 30.0 - edge);
    settle(&mut h, &mut app);
    on_field(&mut h, &mut app);
    assert_eq!(app.view.focus.path, path(&app, Q1_EDIT));
    assert_eq!(app.view.focus.mode, NAV);
    let moved = app.view.focus.clone();
    rejects("a focus left on a hidden field", || {
        assert_eq!(moved.path, kept.path)
    });
}

/// `app` at `path`, one frame on, the keyboard on.
fn at_scope(h: &mut Headless, app: &mut App<MockSide>, id: &str) {
    app.view.focus.path = app.keyboard.tree(app.view.mode).path_to(id);
    app.view.focus.mode = NAV;
    let _ = h.frame(app, Vec::new());
}

/// That Tab, Shift+Tab and the arrows go only between the top bar and the footer.
fn keys_left_to_the_bars(h: &mut Headless, app: &mut App<MockSide>) {
    at_scope(h, app, TOP_BAR);
    press(h, app, Key::Tab, NONE);
    assert_eq!(focus(app), [FOOTER]);
    press(h, app, Key::Tab, NONE);
    assert_eq!(focus(app), [TOP_BAR]);
    press(h, app, Key::Tab, Modifiers::SHIFT);
    assert_eq!(focus(app), [FOOTER]);
    press(h, app, Key::ArrowLeft, NONE);
    assert_eq!(focus(app), [TOP_BAR]);
    press(h, app, Key::ArrowRight, NONE);
    assert_eq!(focus(app), [FOOTER]);
}

#[test]
fn mock_console_height_maximised_the_keys_reach_only_what_it_leaves() {
    let (mut app, mut h) = opened();
    rejects("the panels reached at the default height", || {
        keys_left_to_the_bars(&mut h, &mut app)
    });
    open_console_again(&mut h, &mut app);
    m(&mut h, &mut app, NONE);
    keys_left_to_the_bars(&mut h, &mut app);
    // Its own Tab stays inside it (R-450 A1).
    at_scope(&mut h, &mut app, HEADER);
    press(&mut h, &mut app, Key::Tab, NONE);
    assert_eq!(focus(&app), [WINDOW, LOG]);
}

/// The focus back in the console's header bar, after a check moved it out.
fn open_console_again(h: &mut Headless, app: &mut App<MockSide>) {
    at_scope(h, app, HEADER);
    assert_eq!(focus(app), [WINDOW, HEADER]);
}

#[test]
fn mock_console_height_maximised_on_the_stain_page_too() {
    let (mut app, mut h) = opened();
    app.view.mode = engine::contract::view_ui::Mode::Stain;
    settle(&mut h, &mut app);
    rejects("the panels reached at the default height", || {
        keys_left_to_the_bars(&mut h, &mut app)
    });
    open_console_again(&mut h, &mut app);
    m(&mut h, &mut app, NONE);
    keys_left_to_the_bars(&mut h, &mut app);
}

#[test]
fn mock_console_height_dragged_to_the_top_the_keys_reach_only_what_it_leaves() {
    let (mut app, mut h) = opened();
    let edge = drawn(&app).min.y;
    let top = full(&h, &app).min.y;
    drag_edge(&mut h, &mut app, top + 40.0 - edge);
    near(
        drawn(&app).min.y,
        full(&h, &app).min.y + 40.0,
        "short of it",
    );
    rejects("the panels reached short of the top", || {
        keys_left_to_the_bars(&mut h, &mut app)
    });
    drag_edge(&mut h, &mut app, -80.0);
    settle(&mut h, &mut app);
    same(drawn(&app), full(&h, &app));
    assert!(!app.windows.console.maximised);
    keys_left_to_the_bars(&mut h, &mut app);
}

#[test]
fn mock_console_height_a_focus_it_covers_moves_to_it() {
    let (mut app, mut h) = opened();
    at_scope(&mut h, &mut app, FIGURE);
    assert_eq!(focus(&app), [FIGURE], "under a docked console it stays");
    open_console_again(&mut h, &mut app);
    m(&mut h, &mut app, NONE);
    app.view.focus.mode = INTERACT;
    at_scope(&mut h, &mut app, FIGURE);
    assert_eq!(focus(&app), [WINDOW, HEADER]);
    assert_eq!(app.view.focus.mode, NAV);
    // Restored, it stays in the console, as on main; a figure under the console is then reached again.
    m(&mut h, &mut app, NONE);
    assert_eq!(focus(&app), [WINDOW, HEADER]);
    at_scope(&mut h, &mut app, FIGURE);
    assert_eq!(focus(&app), [FIGURE]);
    let restored = focus(&app);
    rejects("a focus moved at the restored height", || {
        assert_eq!(restored, [WINDOW, HEADER])
    });
}

#[test]
fn mock_console_height_closed_the_panels_are_reached_again() {
    let (mut app, mut h) = opened();
    m(&mut h, &mut app, NONE);
    press(&mut h, &mut app, Key::Escape, NONE);
    let _ = h.frame(&mut app, Vec::new());
    assert!(!app.is_open(Window::Console));
    assert_eq!(focus(&app), [FOOTER], "back on its opener");
    press(&mut h, &mut app, Key::Tab, Modifiers::SHIFT);
    let last = focus(&app);
    assert_ne!(last, [TOP_BAR], "the panels are in the order again");
    rejects("the order left at the bars", || assert_eq!(last, [TOP_BAR]));
}

#[test]
fn mock_console_height_an_editor_ends_above_it_by_its_last_height() {
    assert!(
        editor_ends_above(100.0, None, 136.0),
        "two rows, to the point"
    );
    assert!(editor_ends_above(100.0, Some(60.0), 160.0));
    rejects("a never-drawn editor a point past it", || {
        assert!(editor_ends_above(100.0, None, 135.9))
    });
    rejects("a drawn editor a point past it", || {
        assert!(editor_ends_above(100.0, Some(60.0), 159.9))
    });
}

#[test]
fn mock_console_height_a_never_drawn_editor_is_held_by_its_two_rows() {
    let (mut app, mut h) = opened();
    let button = app.keyboard.place_of(Q1_EDIT).expect("drawn").rect;
    // Its top is 20 points under the button, inside the two rows a never-drawn editor is taken to have.
    let edge = drawn(&app).min.y;
    drag_edge(&mut h, &mut app, button.max.y + 20.0 - edge);
    settle(&mut h, &mut app);
    // The frames after the click too: the editor's first would be the one after it.
    let after = [Vec::new(), Vec::new(), Vec::new()];
    let mut placed = Vec::new();
    for events in crate::capture::click(button.center())
        .into_iter()
        .chain(after)
    {
        let _ = h.frame(&mut app, events);
        placed.push(app.keyboard.place_of(Q1_COMPONENTS[0]).is_some());
    }
    assert!(app.manifold.editing[0], "the click asked for it");
    assert!(!placed.contains(&true), "never drawn: {placed:?}");
    // The control: the console lowered, the same editor is drawn.
    drag_edge(&mut h, &mut app, 300.0);
    settle(&mut h, &mut app);
    let back = app.keyboard.place_of(Q1_COMPONENTS[0]).is_some();
    rejects("an editor drawn clear of the console", || assert!(!back));
}

/// Whether a popup is open, and which layer has `at`.
fn popup_at(h: &Headless, at: egui::Pos2) -> (bool, Option<egui::Order>) {
    let order = h.ctx.layer_id_at(at).map(|l| l.order);
    (egui::Popup::is_any_open(&h.ctx), order)
}

/// That no popup is open, and `at` is the console's.
fn popup_gone(h: &Headless, at: egui::Pos2) {
    assert_eq!(popup_at(h, at), (false, Some(egui::Order::Middle)));
}

/// The console dragged so its top edge stands at `y`, a few frames on.
fn top_at(h: &mut Headless, app: &mut App<MockSide>, y: f32) {
    let edge = drawn(app).min.y;
    drag_edge(h, app, y - edge);
    settle(h, app);
}

/// A point on the first rows of the popup open under control `id`.
fn under(app: &App<MockSide>, id: &str) -> egui::Pos2 {
    app.keyboard
        .place_of(id)
        .expect("drawn")
        .rect
        .center_bottom()
        + vec2(0.0, 14.0)
}

#[test]
fn mock_console_height_it_reaches_a_control_past_its_bottom() {
    let control = Rect::from_min_max(pos2(0.0, 80.0), pos2(10.0, 100.0));
    assert!(!control_reached(control, 100.0), "to the point");
    assert!(control_reached(control, 99.9));
    rejects("a console a point under it", || {
        assert!(control_reached(control, 100.1))
    });
}

#[test]
fn mock_console_height_dragged_past_it_a_panels_combo_closes() {
    for id in [PRESET, TILT_X] {
        let (mut app, mut h) = opened();
        click_scope(&mut h, &mut app, id);
        settle(&mut h, &mut app);
        let control = app.keyboard.place_of(id).expect("drawn").rect;
        let at = under(&app, id);
        assert_eq!(popup_at(&h, at), (true, Some(egui::Order::Foreground)));
        // Under the control, the popup hanging over the console, it stays.
        top_at(&mut h, &mut app, control.max.y + 4.0);
        assert_eq!(popup_at(&h, at), (true, Some(egui::Order::Foreground)));
        let kept = popup_at(&h, at);
        rejects("a popup the console has not reached", || {
            assert_eq!(kept, (false, Some(egui::Order::Middle)))
        });
        top_at(&mut h, &mut app, control.min.y - 4.0);
        popup_gone(&h, at);
    }
}

#[test]
fn mock_console_height_maximised_a_panels_combo_closes() {
    for id in [PRESET, TILT_X] {
        let (mut app, mut h) = opened();
        click_scope(&mut h, &mut app, id);
        settle(&mut h, &mut app);
        let at = under(&app, id);
        assert!(egui::Popup::is_any_open(&h.ctx));
        rejects("a popup still open", || popup_gone(&h, at));
        app.windows.console.maximised = true;
        settle(&mut h, &mut app);
        popup_gone(&h, at);
    }
}

/// A right-click at `at`, and the frames that settle it.
fn right_click(h: &mut Headless, app: &mut App<MockSide>, at: egui::Pos2) {
    let button = |pressed| Event::PointerButton {
        pos: at,
        button: egui::PointerButton::Secondary,
        pressed,
        modifiers: NONE,
    };
    for events in [
        vec![Event::PointerMoved(at)],
        vec![button(true)],
        vec![button(false)],
    ] {
        let _ = h.frame(app, events);
    }
    settle(h, app);
}

#[test]
fn mock_console_height_it_closes_the_figures_right_click_menu() {
    let (mut app, mut h) = opened();
    let figure = current(&h, &app).figure;
    let at = figure.center_top() + vec2(0.0, 60.0);
    right_click(&mut h, &mut app, at);
    let inside = at + vec2(10.0, 8.0);
    let kept = popup_at(&h, inside);
    let open = (true, Some(egui::Order::Foreground));
    assert_eq!(kept, open, "over the docked one");
    rejects("a menu the docked console has not reached", || {
        popup_gone(&h, inside)
    });
    // Under the point, the menu hanging over the console, it stays.
    top_at(&mut h, &mut app, at.y + 4.0);
    assert_eq!(popup_at(&h, inside), open, "the point still shows");
    top_at(&mut h, &mut app, at.y - 20.0);
    popup_gone(&h, inside);
}

#[test]
fn mock_console_height_a_right_click_on_what_shows_locks_that_point() {
    let (mut app, mut h) = opened();
    let (figure, field) = (current(&h, &app).figure, current(&h, &app).field);
    let at = figure.center_top() + vec2(0.0, 60.0);
    // Past the figure's bottom edge, and short of the point.
    top_at(&mut h, &mut app, at.y + 120.0);
    assert!(drawn(&app).min.y < figure.max.y, "past the figure's bottom");
    right_click(&mut h, &mut app, at);
    assert_eq!(
        popup_at(&h, at + vec2(10.0, 8.0)),
        (true, Some(egui::Order::Foreground)),
        "the menu opens"
    );
    let plane = app.snapshot().sim.plane.clone();
    let (s, t) = figure_coords(field, at);
    assert!(!app.snapshot().sim.lock.locked);
    click(&mut h, &mut app, LOCK_HERE);
    settle(&mut h, &mut app);
    let lock = app.snapshot().sim.lock.clone();
    assert!(lock.locked, "lock here locked");
    assert_eq!(lock.z_locked, point(&plane, s, t), "that point");
    let elsewhere = point(&plane, s, t + 0.1);
    rejects("a lock on another point", || {
        assert_eq!(lock.z_locked, elsewhere)
    });
}

#[test]
fn mock_console_height_the_compass_menu_it_reaches_closes() {
    let mut app = mock_app();
    let mut h = headless();
    settle(&mut h, &mut app);
    click_scope(&mut h, &mut app, COMPASS_H);
    settle(&mut h, &mut app);
    let open = egui::Popup::is_any_open(&h.ctx);
    assert!(open, "open, the console closed");
    rejects("a menu no console reaches", || assert!(!open));
    app.side().engine().raise_error();
    settle(&mut h, &mut app);
    assert!(app.is_open(Window::Console));
    assert!(!egui::Popup::is_any_open(&h.ctx));
    assert_eq!(focus(&app), [COMPASS, COMPASS_H], "back on its control");
}

#[test]
fn mock_console_height_the_focus_leaves_a_menu_it_closes() {
    let (mut app, mut h) = opened();
    click_scope(&mut h, &mut app, TILT_X);
    settle(&mut h, &mut app);
    let path = app.keyboard.tree(app.view.mode).path_to(TILT_X);
    assert_eq!(focus(&app)[..path.len()], path[..], "in the menu");
    assert!(focus(&app).len() > path.len(), "on an entry");
    let entry = app.view.focus.path.clone();
    let top = app.keyboard.place_of(TILT_X).expect("drawn").rect.min.y - 4.0;
    top_at(&mut h, &mut app, top);
    assert_eq!(focus(&app), path);
    rejects("a focus left on the entry", || assert_eq!(entry, path));
}

/// A GUI with its console closed from over the page: maximised, or dragged to the top.
fn closed_from(maximised: bool) -> (App<MockSide>, Headless) {
    let (mut app, mut h) = opened();
    if maximised {
        m(&mut h, &mut app, NONE);
    } else {
        drag_edge(&mut h, &mut app, -5000.0);
        settle(&mut h, &mut app);
        at_scope(&mut h, &mut app, HEADER);
    }
    same(drawn(&app), full(&h, &app));
    press(&mut h, &mut app, Key::Escape, NONE);
    let _ = h.frame(&mut app, Vec::new());
    assert!(!app.is_open(Window::Console));
    (app, h)
}

#[test]
fn mock_console_height_opening_by_itself_it_takes_no_focus_at_any_height() {
    for maximised in [true, false] {
        let (mut app, mut h) = closed_from(maximised);
        at_scope(&mut h, &mut app, FIGURE);
        app.side().engine().raise_error();
        settle(&mut h, &mut app);
        assert!(app.is_open(Window::Console));
        assert_eq!(focus(&app), [FIGURE], "the focus not taken");
        let page = full(&h, &app);
        let got = drawn(&app);
        assert!(got.min.y > page.min.y, "not over the page: {got:?}");
        assert!(!app.windows.console.maximised);
        rejects("a console over the page", || same(got, page));
    }
    // The control: at the default height, the same.
    let mut app = mock_app();
    let mut h = headless();
    settle(&mut h, &mut app);
    at_scope(&mut h, &mut app, FIGURE);
    app.side().engine().raise_error();
    settle(&mut h, &mut app);
    assert_eq!(focus(&app), [FIGURE]);
}

#[test]
fn mock_console_height_the_cleared_top_survives_a_restart() {
    let dir = scratch("auto-open");
    let path = dir.join(FILE);
    {
        let (mut app, mut h) = opened_at(&path);
        drag_edge(&mut h, &mut app, -5000.0);
        settle(&mut h, &mut app);
        at_scope(&mut h, &mut app, HEADER);
        press(&mut h, &mut app, Key::Escape, NONE);
        let _ = h.frame(&mut app, Vec::new());
        assert!(!app.is_open(Window::Console));
        let (kept, _) = opened_at(&path);
        let top = kept.splits.console_top();
        assert!(top.is_some(), "saved as the drag ended");
        rejects("a top the file still has", || assert_eq!(top, None));
        app.side().engine().raise_error();
        settle(&mut h, &mut app);
        assert_eq!(app.splits.console_top(), None, "cleared");
    }
    let (app, _h) = opened_at(&path);
    assert_eq!(app.splits.console_top(), None, "the file agrees");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn mock_console_height_only_an_auto_open_lowers_it() {
    // Opened by the keys, a console closed maximised opens maximised, and takes the focus.
    let (mut app, mut h) = closed_from(true);
    at_scope(&mut h, &mut app, FOOTER);
    press(&mut h, &mut app, Key::Enter, NONE);
    settle(&mut h, &mut app);
    assert!(app.is_open(Window::Console));
    assert!(app.windows.console.maximised, "still maximised");
    same(drawn(&app), full(&h, &app));
    assert_eq!(focus(&app), [WINDOW, HEADER]);
    // Already open, an error changes nothing.
    app.side().engine().raise_error();
    settle(&mut h, &mut app);
    assert!(app.windows.console.maximised, "an error while it is open");
    let (got, page) = (drawn(&app), full(&h, &app));
    same(got, page);
    rejects("a console lowered by an error", || {
        assert!(got.min.y > page.min.y)
    });
}

#[test]
fn mock_console_height_reopened_no_frame_paints_the_editor_over_it() {
    let (mut app, mut h, _) = editing();
    click_scope(&mut h, &mut app, MAXIMISE);
    settle(&mut h, &mut app);
    at_scope(&mut h, &mut app, HEADER);
    press(&mut h, &mut app, Key::Escape, NONE);
    settle(&mut h, &mut app);
    assert!(!app.is_open(Window::Console));
    assert!(app.keyboard.place_of(Q1_COMPONENTS[0]).is_some(), "shown");
    let footer = app.keyboard.place_of(FOOTER).expect("drawn").rect;
    let mut painted = Vec::new();
    for events in crate::capture::click(footer.center()) {
        let output = h.frame(&mut app, events);
        let text = |s: &Shape| match s {
            Shape::Text(t) => Some(t.galley.text().to_owned()),
            _ => None,
        };
        let drawn: Vec<_> = output.shapes.iter().map(|c| text(&c.shape)).collect();
        let console = drawn
            .iter()
            .position(|t| t.as_deref() == Some(MAXIMISE_TEXT));
        if let Some(console) = console {
            painted.push(
                drawn[console..]
                    .iter()
                    .flatten()
                    .any(|t| AXES.contains(&t.as_str())),
            );
        }
    }
    assert!(app.is_open(Window::Console), "the click opened it");
    assert!(!painted.is_empty(), "the console painted");
    assert!(!painted.contains(&true), "the frames: {painted:?}");
    rejects("a frame with the editor over it", || {
        assert!(!painted.contains(&false))
    });
}

#[test]
fn mock_console_height_the_drag_is_held_in_any_window() {
    // A window off the screen's origin, so each edge's offset counts.
    let screen = Rect::from_min_size(pos2(0.0, 100.0), vec2(1000.0, 1000.0));
    let layout = Layout::new(screen, 1.0);
    let (top, footer) = (layout.page.min.y, layout.page.max.y);
    let edge = |fraction: f32| screen.min.y + fraction * screen.height();
    near(
        edge(layout.console_dragged(500.0, 5000.0)),
        footer - MIN_CONSOLE_H,
        "its least",
    );
    near(
        edge(layout.console_dragged(500.0, -5000.0)),
        top,
        "its most",
    );
    near(edge(layout.console_dragged(500.0, 10.0)), 510.0, "between");
    // The control: the fraction a drag held nowhere gives.
    let unheld = (500.0 + 5000.0 - screen.min.y) / screen.height();
    rejects("a drag held nowhere", || {
        near(edge(unheld), footer - MIN_CONSOLE_H, "its least")
    });
}

mod console_height {
    use std::path::PathBuf;

    use crate::app::{App, CONSOLE_ROWS};
    use crate::bench::{self, FrameTime, Row, Table};
    use crate::capture::{footer_point, FORMAT, PIXELS_PER_POINT, SIZE};
    use crate::explore::{FIGURE, MANIFOLD_VIEW};
    use crate::headless::Headless;
    use crate::layout::{Layout, Splitter};
    use crate::mock::MockEngine;
    use crate::settings::Store;
    use crate::side::{EngineSide, MockSide};
    use crate::windows::console;
    use eframe::egui::{
        self, pos2, Event, FullOutput, Key, Modifiers, PointerButton, Pos2, Rect, Shape,
    };
    use engine::contract::interface::EngineInterface;
    use engine::contract::render_state::Playhead;
    use engine::contract::set_field::{Edit, RenderField, SetField};
    use engine::contract::sim_config::{KernelVariant, SimConfig};
    use engine::contract::view_ui::{Focus, KeyMode, Mode, Window};

    const NONE: Modifiers = Modifiers::NONE;
    const NAV: KeyMode = KeyMode::Navigation;
    const INTERACT: KeyMode = KeyMode::Interaction;
    /// Edges sit on whole physical pixels, 1/1.5 point at the capture's scale: half of that each way, and a little more.
    const TOL: f32 = 0.7;
    /// Three log sizes.
    const SIZES: [usize; 3] = [0, 1_000, 10_000];

    type Rig = (App<MockSide>, Headless);

    /// Asserts that `check` panics: the check can fail.
    fn rejects(what: &str, check: impl FnOnce()) {
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(check));
        assert!(
            outcome.is_err(),
            "the check passed on {what}, which it must reject"
        );
    }

    fn side() -> MockSide {
        MockSide::new(MockEngine::frozen(), None)
    }

    fn settle<S: EngineSide>(h: &mut Headless, app: &mut App<S>) {
        for _ in 0..4 {
            let _ = h.frame(app, Vec::new());
        }
    }

    fn fresh() -> Rig {
        rig(App::new(side(), FORMAT))
    }

    fn stored(path: &PathBuf) -> Rig {
        rig(App::with_settings(side(), FORMAT, Store::at(path)))
    }

    fn rig(mut app: App<MockSide>) -> Rig {
        let mut h = Headless::new(SIZE, PIXELS_PER_POINT);
        settle(&mut h, &mut app);
        (app, h)
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = crate::tests::scratch_path::unique(
            None,
            format!("qa-m6-44-{}-{name}", std::process::id()),
        );
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("a scratch directory");
        dir.join("gui_settings.json")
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

    fn press(h: &mut Headless, app: &mut App<MockSide>, key: Key) {
        let _ = h.frame(app, vec![key_event(key, true, NONE)]);
        let _ = h.frame(app, vec![key_event(key, false, NONE)]);
        let _ = h.frame(app, Vec::new());
    }

    fn presses(h: &mut Headless, app: &mut App<MockSide>, key: Key, n: usize) {
        for _ in 0..n {
            press(h, app, key);
        }
    }

    /// M as a keyboard sends it: the key's press with its text, then the release.
    fn m(h: &mut Headless, app: &mut App<MockSide>) {
        let events = vec![key_event(Key::M, true, NONE), Event::Text("m".to_owned())];
        let _ = h.frame(app, events);
        let _ = h.frame(app, vec![key_event(Key::M, false, NONE)]);
        settle(h, app);
    }

    fn button(pos: Pos2, pressed: bool) -> Event {
        Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: NONE,
        }
    }

    /// A click at `pos`, returning the frame of its release: the frame in which a click acts.
    fn click(h: &mut Headless, app: &mut App<MockSide>, pos: Pos2) -> FullOutput {
        let _ = h.frame(app, vec![Event::PointerMoved(pos)]);
        let _ = h.frame(app, vec![button(pos, true)]);
        h.frame(app, vec![button(pos, false)])
    }

    fn clicked(h: &mut Headless, app: &mut App<MockSide>, pos: Pos2) {
        let _ = click(h, app, pos);
        let _ = h.frame(app, vec![Event::PointerGone]);
        settle(h, app);
    }

    fn drag(h: &mut Headless, app: &mut App<MockSide>, from: Pos2, to: Pos2) {
        let mut frames = vec![vec![Event::PointerMoved(from)], vec![button(from, true)]];
        for k in 1..=4 {
            frames.push(vec![Event::PointerMoved(
                from + (to - from) * (k as f32 / 4.0),
            )]);
        }
        frames.push(vec![button(to, false)]);
        frames.push(vec![Event::PointerGone]);
        for events in frames {
            let _ = h.frame(app, events);
        }
        settle(h, app);
    }

    fn layout(h: &Headless, app: &App<MockSide>) -> Layout {
        Layout::with_splits(h.screen(), PIXELS_PER_POINT, &app.splits)
    }

    /// The rect scope `id` was placed on this frame.
    fn place(app: &App<MockSide>, id: &str) -> Rect {
        app.keyboard
            .place_of(id)
            .unwrap_or_else(|| panic!("`{id}` not placed"))
            .rect
    }

    fn console_rect(app: &App<MockSide>) -> Rect {
        place(app, console::WINDOW)
    }

    /// A drag on the console's top edge, at the window's middle, by `by` points.
    fn drag_edge(h: &mut Headless, app: &mut App<MockSide>, by: f32) {
        let top = console_rect(app).min.y;
        let x = h.screen().center().x;
        drag(h, app, pos2(x, top), pos2(x, top + by));
    }

    fn near(a: f32, b: f32, what: &str) {
        assert!((a - b).abs() <= TOL, "{what}: {a} against {b}");
    }

    /// The console docked with its top at `top`: the window's width, down to the footer.
    fn check_docked(h: &Headless, app: &App<MockSide>, top: f32, what: &str) {
        let rect = console_rect(app);
        let l = layout(h, app);
        near(rect.min.y, top, what);
        near(rect.max.y, l.footer.min.y, what);
        near(rect.min.x, h.screen().min.x, what);
        near(rect.max.x, h.screen().max.x, what);
    }

    /// The console at the full height below the top bar.
    fn check_full(h: &Headless, app: &App<MockSide>, what: &str) {
        check_docked(h, app, layout(h, app).top_bar.max.y, what);
    }

    /// The figure took no hover.
    fn check_unhovered(at: Option<[f64; 2]>, what: &str) {
        assert_eq!(at, None, "{what}");
    }

    fn labels(app: &App<MockSide>) -> Vec<String> {
        app.keyboard
            .tree(app.view.mode)
            .labels(&app.view.focus.path)
            .into_iter()
            .map(str::to_owned)
            .collect()
    }

    fn check_at(app: &App<MockSide>, path: &[&str], mode: KeyMode, what: &str) {
        assert_eq!(labels(app), path, "{what}");
        assert_eq!(app.view.focus.mode, mode, "{what}");
    }

    /// Shift+Tab from no focus, then Enter: the console opened from the footer.
    fn open(h: &mut Headless, app: &mut App<MockSide>) {
        app.view.focus.path.clear();
        let _ = h.frame(app, vec![key_event(Key::Tab, true, Modifiers::SHIFT)]);
        let _ = h.frame(app, vec![key_event(Key::Tab, false, Modifiers::SHIFT)]);
        press(h, app, Key::Enter);
        settle(h, app);
        check_at(app, &["Console", "Header"], NAV, "the landing");
    }

    fn opened() -> Rig {
        let (mut app, mut h) = fresh();
        open(&mut h, &mut app);
        (app, h)
    }

    /// A log of `lines` entries with distinct messages, the mock's line for each `SetField`, read into the console.
    fn logged(lines: usize) -> Rig {
        let (mut app, mut h) = fresh();
        let t0 = app.snapshot().render.playhead.t;
        for i in 0..lines {
            app.side().engine().set_field(SetField {
                edit: Edit::Render(RenderField::Playhead(Playhead {
                    t: t0 + 1e-3 * (i + 1) as f64,
                })),
                no_history: false,
            });
        }
        // Past the snapshot's interval, so the frame reads them; and back to 60 fps.
        h.set_frame_step(1.0);
        settle(&mut h, &mut app);
        h.set_frame_step(1.0 / 60.0);
        settle(&mut h, &mut app);
        assert!(
            app.console().len() >= lines.min(CONSOLE_ROWS),
            "{} entries in the log for {lines}",
            app.console().len()
        );
        (app, h)
    }

    /// One AccessKit node with text: its text and its rect in points.
    fn named(h: &Headless, output: &FullOutput) -> Vec<(String, Rect)> {
        let ppp = f64::from(PIXELS_PER_POINT);
        h.names(output)
            .into_iter()
            .filter_map(|n| {
                let r = n.rect?;
                Some((
                    n.name,
                    Rect::from_min_max(
                        pos2((r[0] / ppp) as f32, (r[1] / ppp) as f32),
                        pos2((r[2] / ppp) as f32, (r[3] / ppp) as f32),
                    ),
                ))
            })
            .collect()
    }

    /// The messages drawn in the log, top to bottom, whole inside its rect.
    fn whole_rows(h: &mut Headless, app: &mut App<MockSide>) -> Vec<String> {
        let out = h.frame(app, Vec::new());
        let log = place(app, console::LOG);
        let messages: std::collections::HashSet<&str> =
            app.console().iter().map(|e| e.message.as_str()).collect();
        let mut rows: Vec<(String, Rect)> = named(h, &out)
            .into_iter()
            .filter(|(n, r)| messages.contains(n.as_str()) && log.expand(0.5).contains_rect(*r))
            .collect();
        rows.sort_by(|a, b| a.1.min.y.total_cmp(&b.1.min.y));
        rows.into_iter().map(|(n, _)| n).collect()
    }

    /// Clicks the control named `name` in the frame's AccessKit tree.
    fn click_named(h: &mut Headless, app: &mut App<MockSide>, name: &str) {
        let out = h.frame(app, Vec::new());
        let at = named(h, &out)
            .into_iter()
            .find(|(n, _)| n == name)
            .unwrap_or_else(|| panic!("`{name}` not drawn"))
            .1
            .center();
        clicked(h, app, at);
    }

    /// Every text painted in `output`, with the point it is painted at.
    fn painted(output: &FullOutput) -> Vec<(String, Pos2)> {
        fn walk(shape: &Shape, out: &mut Vec<(String, Pos2)>) {
            match shape {
                Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
                Shape::Text(t) => out.push((t.galley.text().to_owned(), t.pos)),
                _ => {}
            }
        }
        let mut out = Vec::new();
        output.shapes.iter().for_each(|s| walk(&s.shape, &mut out));
        out
    }

    // --- the height dragged ----------------------------------------------------------------------------------

    #[test]
    fn a_drag_on_the_top_edge_sets_the_height_and_moves_no_panel() {
        let (mut app, mut h) = opened();
        let before = console_rect(&app);
        // Its first place is the bottom row's (§G12, K1).
        near(
            before.min.y,
            layout(&h, &app).bottom_row.min.y,
            "the default",
        );
        let (figure, manifold) = (place(&app, FIGURE), place(&app, MANIFOLD_VIEW));
        drag_edge(&mut h, &mut app, -150.0);
        check_docked(&h, &app, before.min.y - 150.0, "dragged up");
        assert_eq!(place(&app, FIGURE), figure, "the figure moved");
        assert_eq!(place(&app, MANIFOLD_VIEW), manifold, "a panel moved");
        drag_edge(&mut h, &mut app, 60.0);
        check_docked(&h, &app, before.min.y - 90.0, "dragged down");
        // Control: a drag that starts off the edge is a console of fixed height to this check, and fails it.
        let inside = console_rect(&app).center();
        let held = console_rect(&app).min.y;
        drag(&mut h, &mut app, inside, inside - egui::vec2(0.0, 40.0));
        near(
            console_rect(&app).min.y,
            held,
            "a drag off the edge moved it",
        );
        rejects("a console of fixed height", || {
            check_docked(&h, &app, held - 40.0, "control")
        });
    }

    #[test]
    fn the_drag_is_clamped_at_the_header_and_four_rows_and_at_the_top_bar() {
        let (mut app, mut h) = logged(40);
        open(&mut h, &mut app);
        drag_edge(&mut h, &mut app, 5000.0);
        let l = layout(&h, &app);
        let least = console_rect(&app);
        near(least.max.y, l.footer.min.y, "docked at its least");
        // Its least is its header bar and four log rows, whole: four, not three, and no slack for a fifth.
        let rows = whole_rows(&mut h, &mut app);
        assert_eq!(rows.len(), 4, "the log's whole rows at the least: {rows:?}");
        let header = place(&app, console::HEADER);
        assert!(
            least.contains_rect(header),
            "the header bar is cut: {header:?}"
        );
        let log = place(&app, console::LOG);
        assert!(
            least.contains_rect(log),
            "the log is cut: {log:?} in {least:?}"
        );
        rejects("a log of three rows", || assert_eq!(rows.len(), 3));
        // A further drag down stays there.
        drag_edge(&mut h, &mut app, 300.0);
        near(console_rect(&app).min.y, least.min.y, "past the least");
        drag_edge(&mut h, &mut app, -5000.0);
        check_full(&h, &app, "dragged past the top bar");
        let top = console_rect(&app);
        assert!(top.min.y >= l.top_bar.max.y - TOL, "over the top bar");
        rejects("a console that climbs over the top bar", || {
            check_docked(&h, &app, l.top_bar.min.y, "control")
        });
        // The log takes the height: dragged tall, more rows show.
        let tall = whole_rows(&mut h, &mut app);
        assert!(
            tall.len() > 3 * 3,
            "only {} rows at the full height",
            tall.len()
        );
    }

    #[test]
    fn the_height_is_its_own_not_the_top_and_bottom_rows_splitter() {
        // The console's default top edge is the rows' boundary: with it open, a drag there moves the console, not the rows.
        let (mut app, mut h) = opened();
        let rows = app.splits.get(Splitter::TopBottom);
        drag_edge(&mut h, &mut app, -100.0);
        assert_eq!(app.splits.get(Splitter::TopBottom), rows, "the rows moved");
        let dragged = console_rect(&app);
        // Closed, that boundary is the rows' again; the console, reopened, is at the height it was dragged to.
        press(&mut h, &mut app, Key::Escape);
        assert!(!app.is_open(Window::Console), "Esc closes it");
        let bottom = layout(&h, &app).bottom_row.min.y;
        let x = h.screen().center().x;
        drag(&mut h, &mut app, pos2(x, bottom), pos2(x, bottom - 50.0));
        let split = app.splits.get(Splitter::TopBottom);
        assert_ne!(split, rows, "the splitter");
        rejects("a drag on the edge that moves the rows", || {
            assert_eq!(split, rows, "the rows moved")
        });
        open(&mut h, &mut app);
        near(
            console_rect(&app).min.y,
            dragged.min.y,
            "the rows' splitter moved it",
        );
        // Control: a console that followed the rows, or a double-click not yet made, fails the check of the reset below.
        rejects("a console at the rows' boundary before the reset", || {
            near(
                console_rect(&app).min.y,
                layout(&h, &app).bottom_row.min.y,
                "control",
            )
        });
        // A double-click on its edge resets it, and only it.
        let moved = app.splits.get(Splitter::TopBottom);
        let at = pos2(x, console_rect(&app).min.y);
        let _ = h.frame(&mut app, vec![Event::PointerMoved(at)]);
        for _ in 0..2 {
            let _ = h.frame(&mut app, vec![button(at, true)]);
            let _ = h.frame(&mut app, vec![button(at, false)]);
        }
        let _ = h.frame(&mut app, vec![Event::PointerGone]);
        settle(&mut h, &mut app);
        near(
            console_rect(&app).min.y,
            layout(&h, &app).bottom_row.min.y,
            "reset to the bottom row",
        );
        assert_eq!(
            app.splits.get(Splitter::TopBottom),
            moved,
            "another splitter reset"
        );
        rejects("a reset that resets the rows too", || {
            assert_eq!(rows, moved, "another splitter reset")
        });
    }

    #[test]
    fn the_height_survives_a_restart_the_maximised_state_leaving_it() {
        let path = scratch("restart");
        let top = {
            let (mut app, mut h) = stored(&path);
            open(&mut h, &mut app);
            drag_edge(&mut h, &mut app, -120.0);
            let top = console_rect(&app).min.y;
            // Toggled to the full height and left there: what is remembered is still the dragged height (K2).
            m(&mut h, &mut app);
            check_full(&h, &app, "M");
            top
        };
        let (mut app, mut h) = stored(&path);
        open(&mut h, &mut app);
        if (console_rect(&app).min.y - layout(&h, &app).top_bar.max.y).abs() <= TOL {
            m(&mut h, &mut app);
        }
        check_docked(&h, &app, top, "a new GUI");
        // Control: a GUI that forgets it, the same script with no file, is at the default.
        let (mut other, mut oh) = fresh();
        open(&mut oh, &mut other);
        rejects("a GUI that forgets the height", || {
            check_docked(&oh, &other, top, "control")
        });
    }

    #[test]
    fn a_remembered_height_out_of_its_range_is_held_or_refused() {
        // A window smaller since, or a hand-edited file: the file's edge is still held to the console's range.
        for (fraction, full) in [(0.0, true), (1.0, false)] {
            let path = scratch(&format!("range{fraction}"));
            std::fs::write(
                &path,
                format!("{{\"layout\":{{\"console_top\":{fraction}}}}}"),
            )
            .unwrap();
            let (mut app, mut h) = stored(&path);
            open(&mut h, &mut app);
            // Control: a height the file set, the check on 1.5 below fails it, so that check tells ignored from held.
            rejects("a console the file moved", || {
                near(
                    console_rect(&app).min.y,
                    layout(&h, &app).bottom_row.min.y,
                    "control",
                )
            });
            if full {
                check_full(&h, &app, "console_top 0");
            } else {
                let rect = console_rect(&app);
                let open_at =
                    |r: Rect| assert!(r.height() > 60.0, "console_top 1 closes it: {r:?}");
                open_at(rect);
                rejects("a file that closes it", || {
                    open_at(Rect::from_min_size(rect.max, egui::Vec2::ZERO))
                });
                check_docked(&h, &app, rect.min.y, "console_top 1");
                rejects("a low edge taken for the full height", || {
                    check_full(&h, &app, "control")
                });
            }
        }
        // Out of [0, 1]: not a height; the file is ignored, the console at its default.
        let path = scratch("range-bad");
        std::fs::write(&path, "{\"layout\":{\"console_top\":1.5}}").unwrap();
        let (mut app, mut h) = stored(&path);
        open(&mut h, &mut app);
        near(
            console_rect(&app).min.y,
            layout(&h, &app).bottom_row.min.y,
            "console_top 1.5",
        );
    }

    #[test]
    fn view_reset_layout_restores_the_height_from_under_a_maximised_console() {
        let path = scratch("reset");
        {
            let (mut app, mut h) = stored(&path);
            open(&mut h, &mut app);
            let first = layout(&h, &app).bottom_row.min.y;
            drag_edge(&mut h, &mut app, -100.0);
            // Controls: a reset that leaves the drag, or leaves it maximised, fails the check of the reset below.
            rejects("a reset that keeps the drag", || {
                check_docked(&h, &app, first, "control")
            });
            m(&mut h, &mut app);
            check_full(&h, &app, "maximised");
            rejects("a reset that keeps it maximised", || {
                check_docked(&h, &app, first, "control")
            });
            // The top bar stays usable above it: K1's full height is below the top bar.
            click_named(&mut h, &mut app, "View");
            click_named(&mut h, &mut app, "reset layout");
            let default = layout(&h, &app).bottom_row.min.y;
            check_docked(&h, &app, default, "reset layout");
            // No drag is left to restore: M, the focus back in the console, goes to the full height and back to the default.
            let copy = place(&app, console::COPY).center();
            clicked(&mut h, &mut app, copy);
            rejects("an M that has not acted", || {
                check_full(&h, &app, "control")
            });
            m(&mut h, &mut app);
            check_full(&h, &app, "M after the reset");
            rejects("a console left at the full height", || {
                check_docked(&h, &app, default, "control")
            });
            m(&mut h, &mut app);
            check_docked(&h, &app, default, "back after the reset");
        }
        let (mut app, mut h) = stored(&path);
        open(&mut h, &mut app);
        let default = layout(&h, &app).bottom_row.min.y;
        check_docked(&h, &app, default, "a new GUI after reset layout");
        // Control: a file that kept the drag, the same script with no reset, is not at the default.
        let kept = scratch("reset-control");
        {
            let (mut other, mut oh) = stored(&kept);
            open(&mut oh, &mut other);
            drag_edge(&mut oh, &mut other, -100.0);
        }
        let (mut other, mut oh) = stored(&kept);
        open(&mut oh, &mut other);
        rejects("a file that keeps the drag", || {
            check_docked(&oh, &other, default, "control")
        });
    }

    // --- the toggle -------------------------------------------------------------------------------------------

    #[test]
    fn a_click_on_maximise_and_enter_on_it_toggle_the_full_height_and_back_to_the_dragged_one() {
        let (mut app, mut h) = opened();
        drag_edge(&mut h, &mut app, -70.0);
        let dragged = console_rect(&app).min.y;
        let at = place(&app, console::MAXIMISE).center();
        clicked(&mut h, &mut app, at);
        check_full(&h, &app, "a click on maximise");
        // Its place follows the header bar's move: it is clicked again where it now is.
        let at = place(&app, console::MAXIMISE).center();
        assert!(console_rect(&app).contains(at), "maximise off the console");
        clicked(&mut h, &mut app, at);
        check_docked(&h, &app, dragged, "a second click");
        rejects("a toggle that returns to the default height", || {
            check_docked(&h, &app, layout(&h, &app).bottom_row.min.y, "control")
        });
        // Enter on it, by the keys, in the same way; the focus stays on it.
        press(&mut h, &mut app, Key::Escape);
        press(&mut h, &mut app, Key::Enter);
        for _ in 0..12 {
            if labels(&app).last().is_some_and(|l| l == "Maximise") {
                break;
            }
            press(&mut h, &mut app, Key::ArrowRight);
        }
        check_at(
            &app,
            &["Console", "Header", "Maximise"],
            NAV,
            "→ to maximise",
        );
        press(&mut h, &mut app, Key::Enter);
        settle(&mut h, &mut app);
        check_full(&h, &app, "Enter on maximise");
        check_at(
            &app,
            &["Console", "Header", "Maximise"],
            NAV,
            "the focus kept",
        );
        press(&mut h, &mut app, Key::Enter);
        settle(&mut h, &mut app);
        check_docked(&h, &app, dragged, "Enter again");
    }

    #[test]
    fn m_toggles_wherever_the_focus_is_in_the_console_in_either_mode_typing_nothing() {
        // Each place in the console's two scopes, by the keys, from the landing.
        type Go = fn(&mut Headless, &mut App<MockSide>);
        let places: [(&str, Go, &[&str], KeyMode); 7] = [
            ("the header scope", |_, _| {}, &["Console", "Header"], NAV),
            (
                "All",
                |h, a| press(h, a, Key::Enter),
                &["Console", "Header", "All"],
                NAV,
            ),
            (
                "the search field, not typing",
                |h, a| {
                    press(h, a, Key::Enter);
                    presses(h, a, Key::ArrowRight, 4);
                },
                &["Console", "Header", "Search"],
                NAV,
            ),
            (
                "Clear",
                |h, a| {
                    press(h, a, Key::Enter);
                    presses(h, a, Key::ArrowRight, 6);
                },
                &["Console", "Header", "Clear"],
                NAV,
            ),
            (
                "×",
                |h, a| {
                    press(h, a, Key::Enter);
                    presses(h, a, Key::ArrowRight, 8);
                },
                &["Console", "Header", "Close"],
                NAV,
            ),
            (
                "the log, navigating",
                |h, a| press(h, a, Key::ArrowDown),
                &["Console", "Log"],
                NAV,
            ),
            (
                "the log, interacting",
                |h, a| {
                    press(h, a, Key::ArrowDown);
                    press(h, a, Key::Enter);
                },
                &["Console", "Log"],
                INTERACT,
            ),
        ];
        for (what, go, path, mode) in places {
            let (mut app, mut h) = opened();
            let docked = console_rect(&app).min.y;
            go(&mut h, &mut app);
            check_at(&app, path, mode, what);
            // Controls: the docked console fails the first check, the full one the second, another mode the third, an 'm'
            // the fourth.
            rejects("an M that does nothing", || check_full(&h, &app, what));
            m(&mut h, &mut app);
            check_full(&h, &app, what);
            rejects("an M that does not come back", || {
                check_docked(&h, &app, docked, what)
            });
            check_at(&app, path, mode, what);
            let other = if mode == NAV { INTERACT } else { NAV };
            rejects("an M that changes the mode", || {
                check_at(&app, path, other, what)
            });
            m(&mut h, &mut app);
            check_docked(&h, &app, docked, what);
            check_at(&app, path, mode, what);
            let typed = format!("{what}: M typed");
            check_typed(&app.windows.console.text, "", &typed);
            rejects("an M that types", || check_typed("m", "", &typed));
        }
    }

    /// Whether the search field took the `m`s.
    fn check_typed(text: &str, want: &str, what: &str) {
        assert_eq!(text, want, "{what}");
    }

    #[test]
    fn m_while_typing_in_the_search_field_types_m_and_leaves_the_height() {
        let (mut app, mut h) = opened();
        let docked = console_rect(&app).min.y;
        press(&mut h, &mut app, Key::Enter);
        presses(&mut h, &mut app, Key::ArrowRight, 4);
        // On the field, not typing: M is the shortcut, and the field takes no 'm'.
        m(&mut h, &mut app);
        check_full(&h, &app, "M on the field, not typing");
        let untyped = app.windows.console.text.clone();
        check_typed(&untyped, "", "M on the field, not typing");
        rejects("an M that types outside the field's typing", || {
            check_typed("m", &untyped, "control")
        });
        m(&mut h, &mut app);
        check_docked(&h, &app, docked, "back");
        // Typing, by Enter: every M is a letter.
        press(&mut h, &mut app, Key::Enter);
        check_at(&app, &["Console", "Header", "Search"], INTERACT, "typing");
        m(&mut h, &mut app);
        m(&mut h, &mut app);
        check_typed(&app.windows.console.text, "mm", "typed by Enter");
        check_docked(&h, &app, docked, "M while typing moved it");
        rejects("a console that toggled on the letter", || {
            check_full(&h, &app, "control")
        });
        // Esc keeps the text and stops the typing: M is the shortcut again.
        press(&mut h, &mut app, Key::Escape);
        m(&mut h, &mut app);
        check_full(&h, &app, "M after Esc");
        check_typed(&app.windows.console.text, "mm", "M after Esc");
        m(&mut h, &mut app);
        // Typing, by a click on the field, at the full height as well: maximised, the letter is still a letter.
        m(&mut h, &mut app);
        check_full(&h, &app, "maximised");
        let at = place(&app, console::SEARCH).center();
        clicked(&mut h, &mut app, at);
        m(&mut h, &mut app);
        check_typed(&app.windows.console.text, "mmm", "typed by a click");
        check_full(&h, &app, "M typed at the full height");
    }

    #[test]
    fn m_outside_the_console_neither_toggles_nor_types() {
        let (mut app, mut h) = fresh();
        presses(&mut h, &mut app, Key::Tab, 3);
        assert_eq!(labels(&app), ["Figure"], "three Tabs");
        // An error opens the console, taking no focus.
        app.side().engine().raise_error();
        settle(&mut h, &mut app);
        assert!(app.is_open(Window::Console));
        let docked = console_rect(&app).min.y;
        m(&mut h, &mut app);
        check_docked(&h, &app, docked, "M on the Figure");
        assert_eq!(app.windows.console.text, "", "M on the Figure typed");
        assert_eq!(labels(&app), ["Figure"]);
        // Control: the same M with the focus in the console does toggle.
        let copy = place(&app, console::COPY).center();
        clicked(&mut h, &mut app, copy);
        assert_eq!(labels(&app).first().map(String::as_str), Some("Console"));
        m(&mut h, &mut app);
        check_full(&h, &app, "M with the focus moved in");
        rejects("an M outside the console that toggles", || {
            check_docked(&h, &app, docked, "control")
        });
    }

    #[test]
    fn m_is_on_the_shortcuts_sheet() {
        // §G3: a scope's letters are its shortcuts, on the `?` sheet.
        let check = |rows: &[(&str, &str)]| {
            assert!(
                rows.iter().any(|(key, _)| *key == "M"),
                "M not on the sheet: {rows:?}"
            );
        };
        let (app, _h) = opened();
        let rows = app.keyboard.tree(app.view.mode).shortcuts();
        check(rows);
        // The control: the same sheet with M's row taken out.
        let without: Vec<(&str, &str)> = rows
            .iter()
            .copied()
            .filter(|(key, _)| *key != "M")
            .collect();
        assert!(!without.is_empty(), "the sheet has other rows");
        rejects("a sheet without M", || check(&without));
    }

    // --- the header bar ---------------------------------------------------------------------------------------

    #[test]
    fn the_arrows_cross_the_header_bar_in_k3s_order_with_the_breadcrumb() {
        const ROW: [&str; 9] = [
            "All", "Warnings", "Errors", "Info", "Search", "Copy", "Clear", "Maximise", "Close",
        ];
        let check_row = |seen: &[String], what: &str| assert_eq!(seen, ROW, "{what}");
        let (mut app, mut h) = opened();
        press(&mut h, &mut app, Key::Enter);
        let mut seen = vec![labels(&app).last().cloned().unwrap_or_default()];
        for _ in 1..ROW.len() {
            press(&mut h, &mut app, Key::ArrowRight);
            seen.push(labels(&app).last().cloned().unwrap_or_default());
        }
        check_row(&seen, "→ across the header bar");
        // Old order, × right after Clear, is what this rejects.
        let mut old = seen.clone();
        old.retain(|s| s != "Maximise");
        rejects("header bar", || check_row(&old, "control"));
        // × is its end; ← from it is maximise, then Clear.
        press(&mut h, &mut app, Key::ArrowRight);
        check_at(&app, &["Console", "Header", "Close"], NAV, "past the end");
        press(&mut h, &mut app, Key::ArrowLeft);
        check_at(&app, &["Console", "Header", "Maximise"], NAV, "← from ×");
        // The breadcrumb, as the top bar paints it.
        let out = h.frame(&mut app, Vec::new());
        let top = layout(&h, &app).top_bar;
        let crumb = "Console › Header › Maximise";
        assert!(
            painted(&out)
                .iter()
                .any(|(t, p)| t == crumb && top.contains(*p)),
            "no breadcrumb `{crumb}` in the top bar"
        );
        press(&mut h, &mut app, Key::ArrowLeft);
        check_at(
            &app,
            &["Console", "Header", "Clear"],
            NAV,
            "← from maximise",
        );
    }

    #[test]
    fn the_controls_are_drawn_in_that_order_at_each_height() {
        let check_order = |app: &App<MockSide>, ids: &[&str], what: &str| {
            let xs: Vec<f32> = ids.iter().map(|id| place(app, id).center().x).collect();
            assert!(
                xs.windows(2).all(|w| w[0] < w[1]),
                "{what}: {ids:?} at {xs:?}"
            );
        };
        let ids = [
            console::SEARCH,
            console::COPY,
            console::CLEAR,
            console::MAXIMISE,
            console::CLOSE,
        ];
        let (mut app, mut h) = opened();
        check_order(&app, &ids, "docked");
        m(&mut h, &mut app);
        check_order(&app, &ids, "maximised");
        let header = place(&app, console::HEADER);
        for id in ids {
            assert!(
                header.contains_rect(place(&app, id)),
                "{id} out of the header"
            );
        }
        rejects("× before maximise", || {
            check_order(&app, &[console::CLOSE, console::MAXIMISE], "control")
        });
    }

    // --- maximised, it covers what is under it ----------------------------------------------------------------

    #[test]
    fn maximised_nothing_under_the_console_takes_the_pointer() {
        // A log long enough to scroll, so that the last check below can fail.
        let (mut app, mut h) = logged(200);
        let figure = place(&app, FIGURE).center();
        let boundary = {
            let l = layout(&h, &app);
            pos2(l.figure.max.x + 1.0, l.figure.center().y)
        };
        let hover = |h: &mut Headless, app: &mut App<MockSide>| {
            let _ = h.frame(app, vec![Event::PointerMoved(figure)]);
            settle(h, app);
            app.snapshot().render.hover.at
        };
        // Control: with the console closed, the pointer hovers the figure and the boundary drags.
        let hovered = hover(&mut h, &mut app);
        assert!(hovered.is_some(), "the figure takes no hover");
        let before = app.splits;
        drag(
            &mut h,
            &mut app,
            boundary,
            boundary + egui::vec2(-30.0, 0.0),
        );
        let dragged = app.splits;
        assert_ne!(dragged, before, "the boundary is not a splitter");
        app.splits = before;
        settle(&mut h, &mut app);
        open(&mut h, &mut app);
        m(&mut h, &mut app);
        check_full(&h, &app, "M");
        let _ = h.frame(&mut app, vec![Event::PointerGone]);
        settle(&mut h, &mut app);
        check_unhovered(hover(&mut h, &mut app), "the figure hovered through it");
        rejects("the closed console's hover", || {
            check_unhovered(hovered, "control")
        });
        let held = |splits: crate::layout::Splits| {
            assert_eq!(splits, before, "a splitter dragged through it");
        };
        drag(
            &mut h,
            &mut app,
            boundary,
            boundary + egui::vec2(-30.0, 0.0),
        );
        held(app.splits);
        rejects("the closed console's drag", || held(dragged));
        let unscrolled = |top_row: usize| assert_eq!(top_row, 0, "the drag scrolled nothing");
        unscrolled(app.windows.console.top_row);
        // Control: the log scrolled, by the keys, fails that check.
        press(&mut h, &mut app, Key::ArrowDown);
        press(&mut h, &mut app, Key::Enter);
        press(&mut h, &mut app, Key::PageDown);
        settle(&mut h, &mut app);
        rejects("a log the drag scrolled", || {
            unscrolled(app.windows.console.top_row)
        });
    }

    #[test]
    fn dragged_tall_the_part_of_the_figure_it_covers_takes_no_pointer_and_the_rest_does() {
        let (mut app, mut h) = opened();
        drag_edge(&mut h, &mut app, -300.0);
        let rect = console_rect(&app);
        let figure = place(&app, FIGURE);
        assert!(
            rect.min.y > figure.min.y && rect.min.y < figure.max.y,
            "over part of it"
        );
        let mut hover = |p: Pos2| {
            let _ = h.frame(&mut app, vec![Event::PointerMoved(p)]);
            settle(&mut h, &mut app);
            app.snapshot().render.hover.at
        };
        let x = figure.center().x;
        let covered = hover(pos2(x, rect.min.y + 20.0));
        check_unhovered(covered, "hovered through it");
        let above = hover(pos2(x, rect.min.y - 20.0));
        let live = |at: Option<[f64; 2]>| assert!(at.is_some(), "the figure above it");
        live(above);
        // Controls: each side's reading fails the other side's check.
        rejects("a hover through the console", || {
            check_unhovered(above, "control")
        });
        rejects("a figure dead above the console", || live(covered));
    }

    /// Whether `output` paints the lock's gold reticle over `figure`: its ring, the gold circle of its radius.
    fn paints_reticle(output: &FullOutput, figure: Rect) -> bool {
        fn find(shape: &Shape, figure: Rect) -> bool {
            match shape {
                Shape::Vec(v) => v.iter().any(|s| find(s, figure)),
                Shape::Circle(c) => {
                    c.stroke.color == crate::explore::lock::GOLD && figure.contains(c.center)
                }
                _ => false,
            }
        }
        output.shapes.iter().any(|s| find(&s.shape, figure))
    }

    #[test]
    fn maximised_the_figures_own_marks_do_not_show_through_and_a_resting_pointer_loses_its_hover() {
        // §G1's figure marks, the reticle and the hover label, are drawn on a layer above the windows': K2's "covers" holds
        // for them too.
        let (mut app, mut h) = fresh();
        presses(&mut h, &mut app, Key::Tab, 3);
        assert_eq!(labels(&app), ["Figure"], "three Tabs");
        let figure = place(&app, FIGURE);
        let _ = h.frame(&mut app, vec![Event::PointerMoved(figure.center())]);
        settle(&mut h, &mut app);
        press(&mut h, &mut app, Key::K);
        settle(&mut h, &mut app);
        assert!(app.snapshot().sim.lock.locked, "K locks");
        // Control: unmaximised and closed, the marks show and the pointer hovers.
        let shown = h.frame(&mut app, Vec::new());
        assert!(paints_reticle(&shown, figure), "no reticle to cover");
        let hovered = app.snapshot().render.hover.at;
        assert!(hovered.is_some(), "no hover to lose");
        // The console opened and maximised, by the keys, the pointer resting where it was.
        open(&mut h, &mut app);
        m(&mut h, &mut app);
        check_full(&h, &app, "M");
        let covered = h.frame(&mut app, Vec::new());
        let hidden =
            |out: &FullOutput| assert!(!paints_reticle(out, figure), "the reticle shows through");
        hidden(&covered);
        check_unhovered(app.snapshot().render.hover.at, "the hover stays through it");
        m(&mut h, &mut app);
        settle(&mut h, &mut app);
        let out = h.frame(&mut app, Vec::new());
        assert!(
            console_rect(&app).min.y > figure.center().y,
            "docked below the mark"
        );
        let back = |out: &FullOutput| {
            assert!(paints_reticle(out, figure), "the reticle did not come back")
        };
        back(&out);
        // Controls: the uncovered frame fails the first two checks, the covered frame the last.
        rejects("a reticle that shows through", || hidden(&shown));
        rejects("a hover that stays", || check_unhovered(hovered, "control"));
        rejects("a reticle that stays hidden", || back(&covered));
    }

    #[test]
    fn maximised_the_keys_page_by_the_taller_log() {
        let (mut app, mut h) = logged(200);
        open(&mut h, &mut app);
        press(&mut h, &mut app, Key::ArrowDown);
        press(&mut h, &mut app, Key::Enter);
        let page_step = |h: &mut Headless, app: &mut App<MockSide>| {
            press(h, app, Key::Home);
            settle(h, app);
            let at = app.windows.console.top_row;
            press(h, app, Key::PageDown);
            settle(h, app);
            app.windows.console.top_row - at
        };
        let docked = page_step(&mut h, &mut app);
        let docked_rows = whole_rows(&mut h, &mut app).len();
        m(&mut h, &mut app);
        let maximised = page_step(&mut h, &mut app);
        check_at(
            &app,
            &["Console", "Log"],
            INTERACT,
            "M kept the interaction",
        );
        rejects("an M that leaves the interaction", || {
            check_at(&app, &["Console", "Log"], NAV, "control")
        });
        let taller = |page: usize, docked: usize| {
            assert!(docked >= 1, "a page moved {docked}");
            assert!(page > 2 * docked, "a page moved {page}, docked {docked}");
        };
        taller(maximised, docked);
        // Controls: a page still the docked log's, and a page that moves nothing.
        rejects("a page unchanged by the taller log", || {
            taller(docked, docked)
        });
        rejects("a page that moves nothing", || taller(maximised, 0));
        // What was the top is on screen after the toggle: the top row is what is drawn first.
        let drawn =
            |rows: usize| assert!(rows >= maximised, "{rows} rows for a page of {maximised}");
        drawn(whole_rows(&mut h, &mut app).len());
        // Control: the docked log's rows do not hold that page.
        rejects("a page longer than the rows drawn", || drawn(docked_rows));
    }

    // --- within one frame, at every log size -------------------------------------------------------------------

    /// The console whole in `output`: its button painted, at full strength; with a log, a row of it above the footer.
    fn check_drawn(
        h: &Headless,
        app: &App<MockSide>,
        output: &FullOutput,
        settled: u8,
        what: &str,
    ) {
        assert!(app.is_open(Window::Console), "{what}: not open");
        let text = painted(output);
        let rect = console_rect(app);
        assert!(
            text.iter()
                .any(|(t, p)| t == console::MAXIMISE_TEXT && rect.contains(*p)),
            "{what}: no header bar painted in the frame of its input"
        );
        let footer = layout(h, app).footer;
        if let Some(last) = app.console().last() {
            assert!(
                text.iter()
                    .any(|(t, p)| t.contains(&last.message) && p.y < footer.min.y),
                "{what}: no row painted in the frame of its input"
            );
        }
        assert_eq!(fill_alpha(output, rect), Some(settled), "{what}: faded");
    }

    /// The console gone from `output`.
    fn check_gone(app: &App<MockSide>, output: &FullOutput, what: &str) {
        assert!(!app.is_open(Window::Console), "{what}: still open");
        assert!(
            !painted(output)
                .iter()
                .any(|(t, _)| t == console::MAXIMISE_TEXT),
            "{what}: painted in the frame that closes it"
        );
    }

    /// The alpha of the console's frame: the wide rect painted with its top on the console's.
    fn fill_alpha(output: &FullOutput, at: Rect) -> Option<u8> {
        fn find(shape: &Shape, at: Rect) -> Option<u8> {
            match shape {
                Shape::Vec(v) => v.iter().find_map(|s| find(s, at)),
                Shape::Rect(r)
                    if (r.rect.min.y - at.min.y).abs() < 2.0
                        && r.rect.width() > at.width() * 0.9 =>
                {
                    Some(r.fill.a())
                }
                _ => None,
            }
        }
        output.shapes.iter().find_map(|s| find(&s.shape, at))
    }

    /// The console's frame's alpha, settled, for a rig of the same shape.
    fn settled_alpha() -> u8 {
        let (mut app, mut h) = opened();
        for _ in 0..40 {
            let _ = h.frame(&mut app, Vec::new());
        }
        let out = h.frame(&mut app, Vec::new());
        fill_alpha(&out, console_rect(&app)).expect("its frame is painted")
    }

    /// The frame of a press of `key`.
    fn press_frame(h: &mut Headless, app: &mut App<MockSide>, key: Key) -> FullOutput {
        let out = h.frame(app, vec![key_event(key, true, NONE)]);
        let _ = h.frame(app, vec![key_event(key, false, NONE)]);
        out
    }

    #[test]
    fn every_opening_and_closing_completes_in_the_frame_of_its_input_at_every_log_size() {
        let settled = settled_alpha();
        assert!(settled > 200, "the console's frame is {settled}");
        for size in SIZES {
            let (mut app, mut h) = logged(size);
            let what = |how: &str| format!("{how}, {size} entries");
            // A first opening, in a new GUI, by a click on the footer.
            let at = footer_point(layout(&h, &app).footer);
            let out = click(&mut h, &mut app, at);
            check_drawn(
                &h,
                &app,
                &out,
                settled,
                &what("a first click on the footer"),
            );
            let _ = h.frame(&mut app, vec![Event::PointerGone]);
            settle(&mut h, &mut app);
            // Closed by a click on ×.
            let at = place(&app, console::CLOSE).center();
            let out = click(&mut h, &mut app, at);
            check_gone(&app, &out, &what("a click on ×"));
            let _ = h.frame(&mut app, vec![Event::PointerGone]);
            settle(&mut h, &mut app);
            // Opened by Enter on the footer; closed by Esc.
            app.view.focus.path.clear();
            let _ = h.frame(&mut app, vec![key_event(Key::Tab, true, Modifiers::SHIFT)]);
            let _ = h.frame(&mut app, vec![key_event(Key::Tab, false, Modifiers::SHIFT)]);
            let out = press_frame(&mut h, &mut app, Key::Enter);
            check_drawn(&h, &app, &out, settled, &what("Enter on the footer"));
            settle(&mut h, &mut app);
            let out = press_frame(&mut h, &mut app, Key::Escape);
            check_gone(&app, &out, &what("Esc"));
            settle(&mut h, &mut app);
            // Opened again by a click; closed by Enter on ×.
            let at = footer_point(layout(&h, &app).footer);
            let out = click(&mut h, &mut app, at);
            check_drawn(
                &h,
                &app,
                &out,
                settled,
                &what("a later click on the footer"),
            );
            let _ = h.frame(&mut app, vec![Event::PointerGone]);
            settle(&mut h, &mut app);
            let at = place(&app, console::COPY).center();
            clicked(&mut h, &mut app, at);
            presses(&mut h, &mut app, Key::ArrowRight, 3);
            check_at(&app, &["Console", "Header", "Close"], NAV, "→ from Copy");
            let out = press_frame(&mut h, &mut app, Key::Enter);
            check_gone(&app, &out, &what("Enter on ×"));
        }
        // Controls: a frame with no console fails the first check, one with it the second.
        let (mut app, mut h) = fresh();
        let closed = h.frame(&mut app, Vec::new());
        open(&mut h, &mut app);
        let shown = h.frame(&mut app, Vec::new());
        rejects("a frame that has not drawn it", || {
            check_drawn(&h, &app, &closed, settled, "control")
        });
        rejects("a frame at half strength", || {
            check_drawn(&h, &app, &shown, settled / 2, "control")
        });
        press(&mut h, &mut app, Key::Escape);
        rejects("a frame that still paints it", || {
            check_gone(&app, &shown, "control")
        });
    }

    #[test]
    fn a_first_opening_by_the_windows_menu_completes_in_its_frame() {
        let settled = settled_alpha();
        let (mut app, mut h) = fresh();
        click_named(&mut h, &mut app, "Windows");
        let menu = h.frame(&mut app, Vec::new());
        let top = layout(&h, &app).top_bar;
        let entry = named(&h, &menu)
            .into_iter()
            .find(|(n, r)| n == "Console" && r.min.y >= top.max.y - 1.0)
            .expect("Windows › Console drawn")
            .1
            .center();
        let out = click(&mut h, &mut app, entry);
        check_drawn(&h, &app, &out, settled, "Windows › Console");
        // Controls: the frame before its input, and that frame's console at half strength.
        rejects("a frame that has not drawn it", || {
            check_drawn(&h, &app, &menu, settled, "control")
        });
        rejects("a frame at half strength", || {
            check_drawn(&h, &app, &out, settled / 2, "control")
        });
    }

    // --- what the fix must hold ------------------------------------------------------------------------------

    #[test]
    fn the_rows_laid_out_do_not_grow_with_the_log() {
        // At each height, the rows drawn are what the log's rect shows, whatever the log's length. An AccessKit node per row
        // laid out: the whole grid of pointer would show here as thousands.
        let mut counts = Vec::new();
        for lines in [3, 100, CONSOLE_ROWS] {
            let (mut app, mut h) = logged(lines);
            open(&mut h, &mut app);
            for maximised in [false, true] {
                if maximised {
                    m(&mut h, &mut app);
                }
                let out = h.frame(&mut app, Vec::new());
                let messages: std::collections::HashSet<&str> =
                    app.console().iter().map(|e| e.message.as_str()).collect();
                let footer = layout(&h, &app).footer.min.y;
                let laid = named(&h, &out)
                    .iter()
                    .filter(|(n, r)| messages.contains(n.as_str()) && r.min.y < footer)
                    .count();
                counts.push((lines, maximised, laid));
            }
        }
        let at = |lines, maximised| {
            counts
                .iter()
                .find(|c| c.0 == lines && c.1 == maximised)
                .expect("measured")
                .2
        };
        let bounded = |few: usize, many: usize, maximised: bool| {
            assert!(few > 0, "no row drawn");
            assert_eq!(
                few, many,
                "rows laid out, maximised {maximised}: {counts:?}"
            );
            assert!(many < 200, "{counts:?}");
        };
        for maximised in [false, true] {
            bounded(at(100, maximised), at(CONSOLE_ROWS, maximised), maximised);
            // Control: below a page, the measured count does follow the log, and that fails the check, so it can see a grid
            // that grows.
            rejects("a count that follows the log", || {
                bounded(at(3, maximised), at(100, maximised), maximised)
            });
        }
        // Controls: the whole log laid out, a row per entry; nothing laid out; a constant count over the bound.
        rejects("a grid of the whole log", || {
            bounded(100, CONSOLE_ROWS, false)
        });
        rejects("a log with no rows", || bounded(0, 0, false));
        rejects("a bound exceeded alike at both sizes", || {
            bounded(200, 200, true)
        });
    }

    #[test]
    fn the_whole_log_stays_reachable_at_console_rows_docked_and_maximised() {
        let (mut app, mut h) = logged(CONSOLE_ROWS);
        assert_eq!(app.console().len(), CONSOLE_ROWS, "the log's length");
        open(&mut h, &mut app);
        press(&mut h, &mut app, Key::ArrowDown);
        press(&mut h, &mut app, Key::Enter);
        let shown: Vec<String> = {
            let rows: Vec<String> = app.console().iter().map(|e| e.message.clone()).collect();
            // The list's ends are the log's, whichever way it runs.
            vec![rows[0].clone(), rows[rows.len() - 1].clone()]
        };
        assert_ne!(shown[0], shown[1], "the log's ends differ");
        let at_end = |row: &String, what: &str| assert!(shown.contains(row), "{what} shows {row}");
        for maximised in [false, true] {
            if maximised {
                m(&mut h, &mut app);
            }
            press(&mut h, &mut app, Key::Home);
            settle(&mut h, &mut app);
            let first = whole_rows(&mut h, &mut app);
            let top = first.first().cloned().expect("a row at Home");
            at_end(&top, &format!("maximised {maximised}: Home"));
            // Control: the last row of the page at Home is no end of the log.
            rejects("a Home short of the log's end", || {
                at_end(first.last().expect("a row at Home"), "control")
            });
            press(&mut h, &mut app, Key::End);
            settle(&mut h, &mut app);
            let last = whole_rows(&mut h, &mut app);
            let bottom = last.last().cloned().expect("a row at End");
            at_end(&bottom, &format!("maximised {maximised}: End"));
            rejects("an End short of the log's end", || {
                at_end(last.first().expect("a row at End"), "control")
            });
            let moved = |a: &String, b: &String| {
                assert_ne!(a, b, "maximised {maximised}: End did not move")
            };
            moved(&top, &bottom);
            rejects("an End that stays", || moved(&top, &top));
            // A row in the middle: an entry's step lands on a row drawn at the log's top.
            presses(&mut h, &mut app, Key::ArrowUp, 3);
            settle(&mut h, &mut app);
            let up = whole_rows(&mut h, &mut app);
            let scrolled = |rows: &[String]| {
                assert_ne!(
                    rows.last(),
                    last.last(),
                    "maximised {maximised}: ↑ did not scroll"
                )
            };
            scrolled(&up);
            rejects("an ↑ that stays", || scrolled(&last));
        }
    }

    // --- the harness ---------------------------------------------------------------------------------------

    fn row_of(frame: &'static str, layout_ms: f64) -> Row {
        Row {
            frame,
            times: vec![FrameTime {
                layout_ms,
                ..FrameTime::default()
            }],
        }
    }

    #[test]
    fn the_harness_measures_the_three_sizes_and_judges_against_one_frame() {
        assert_eq!(bench::LOG_SIZES, SIZES, "sizes");
        assert_eq!(CONSOLE_ROWS, SIZES[2], "CONSOLE_ROWS");
        assert!(
            (bench::TARGET_MS - 1000.0 / 60.0).abs() < 1e-9,
            "one frame at 60 fps"
        );
        // Its verdict can fail, at any frame; and the text says so.
        for (ms, met) in [(16.0, true), (16.7, false), (20.0, false)] {
            let table = Table {
                log: 0,
                rows: vec![row_of("open: click", 1.0), row_of("close: click", ms)],
            };
            assert_eq!(table.meets_target(), met, "{ms} ms");
            assert_eq!(
                bench::render_table(&table).contains("MISSED"),
                !met,
                "{ms} ms"
            );
        }
        // Run off the GPU, a cycle at each size: every frame of the open and the close, its time broken down, and the
        // console's filter and rows timed only while it is drawn.
        let tables = bench::measure(&SIZES, 1, None);
        assert_eq!(tables.iter().map(|t| t.log).collect::<Vec<_>>(), SIZES);
        for table in &tables {
            let frames: Vec<&str> = table.rows.iter().map(|r| r.frame).collect();
            for needed in ["open: click", "close: click"] {
                assert!(frames.contains(&needed), "{needed} in {frames:?}");
            }
            let time = |frame: &str| {
                table
                    .rows
                    .iter()
                    .find(|r| r.frame == frame)
                    .expect("measured")
                    .slowest()
            };
            let (open, closed) = (time("open: click"), time("closed, before"));
            assert!(open.total_ms() > 0.0, "log {}: nothing timed", table.log);
            assert!(
                open.filter_ms > 0.0,
                "log {}: the open frame's filter",
                table.log
            );
            assert!(
                open.rows_ms > 0.0,
                "log {}: the open frame's rows",
                table.log
            );
            assert_eq!(
                closed.filter_ms, 0.0,
                "log {}: filtered while closed",
                table.log
            );
            assert_eq!(closed.rows_ms, 0.0, "log {}: rows while closed", table.log);
            assert!(
                closed.layout_ms > 0.0,
                "log {}: the rest of egui",
                table.log
            );
            assert_eq!(
                time("close: +1").rows_ms,
                0.0,
                "log {}: rows after the close",
                table.log
            );
            rejects("a console drawn while closed", || {
                assert_eq!(open.rows_ms, 0.0)
            });
        }
    }

    // --- The contract ----------------------------------------------------------------------------------------------------

    #[test]
    fn the_height_is_never_the_contracts() {
        // gui_state_contract §2: the GUI's own settings. Dragging and maximising leave the contract's `ViewUI`
        // focus and mode, its page and its open windows as they were.
        let (mut app, mut h) = opened();
        let keep = |app: &App<MockSide>| -> (Focus, Mode, Vec<Window>) {
            (
                app.view.focus.clone(),
                app.view.mode,
                app.view.windows.open.clone(),
            )
        };
        let check = |now: &(Focus, Mode, Vec<Window>),
                     before: &(Focus, Mode, Vec<Window>),
                     sim: &SimConfig,
                     sim_before: &SimConfig| {
            assert_eq!(now, before, "the height reached ViewUI");
            assert_eq!(sim, sim_before, "the height reached the snapshot");
        };
        let before = keep(&app);
        let snapshot = app.snapshot().clone();
        drag_edge(&mut h, &mut app, -100.0);
        m(&mut h, &mut app);
        let now = keep(&app);
        check(&now, &before, &app.snapshot().sim, &snapshot.sim);
        // The controls: the same checks on a contract state changed on purpose, each part on its own.
        let mut focus = before.clone();
        focus.0.path.pop();
        rejects("a focus moved", || {
            check(&focus, &before, &snapshot.sim, &snapshot.sim)
        });
        let mut keys = before.clone();
        keys.0.mode = match keys.0.mode {
            KeyMode::Navigation => KeyMode::Interaction,
            KeyMode::Interaction => KeyMode::Navigation,
        };
        rejects("a key mode changed", || {
            check(&keys, &before, &snapshot.sim, &snapshot.sim)
        });
        let mut mode = before.clone();
        mode.1 = match mode.1 {
            Mode::Explore => Mode::Stain,
            Mode::Stain => Mode::Explore,
        };
        rejects("a page changed", || {
            check(&mode, &before, &snapshot.sim, &snapshot.sim)
        });
        let mut windows = before.clone();
        windows.2.push(Window::Profiler);
        rejects("a window opened", || {
            check(&windows, &before, &snapshot.sim, &snapshot.sim)
        });
        let mut sim = snapshot.sim.clone();
        sim.kernel_variant = match sim.kernel_variant {
            KernelVariant::Physics => KernelVariant::BringUp,
            KernelVariant::BringUp => KernelVariant::Physics,
        };
        rejects("a sim changed", || {
            check(&before, &before, &sim, &snapshot.sim)
        });
    }
}

mod console_label_strip {
    use crate::app::App;
    use crate::capture::{CompassCase, FORMAT, PIXELS_PER_POINT, SIZE};
    use crate::explore::hover_label::{self, BACKING};
    use crate::explore::{
        COMPASS_BADGE, COMPASS_D, COMPASS_D_ENTRIES, COMPASS_H, COMPASS_H_ENTRIES, COMPASS_TILT,
        COMPASS_V, COMPASS_V_ENTRIES,
    };
    use crate::headless::Headless;
    use crate::layout::{Layout, HANDLE};
    use crate::mock::MockEngine;
    use crate::side::MockSide;
    use crate::windows::console;
    use eframe::egui::{pos2, Event, FullOutput, Key, Modifiers, PointerButton, Pos2, Rect, Shape};
    use engine::contract::view_ui::Window;

    const NONE: Modifiers = Modifiers::NONE;
    /// Edges sit on whole physical pixels, 1/1.5 point at the capture's scale: half of that each way, and a little more.
    const TOL: f32 = 0.7;

    type Rig = (App<MockSide>, Headless);

    fn rejects(what: &str, check: impl FnOnce()) {
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(check));
        assert!(outcome.is_err(), "the control passed: {what}");
    }

    fn settle(h: &mut Headless, app: &mut App<MockSide>) {
        for _ in 0..4 {
            let _ = h.frame(app, Vec::new());
        }
    }

    fn rig() -> Rig {
        let mut app = App::new(MockSide::new(MockEngine::new(), None), FORMAT);
        let mut h = Headless::new(SIZE, PIXELS_PER_POINT);
        settle(&mut h, &mut app);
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

    /// The frame of `key`'s press, the frame in which a key acts, then its release.
    fn press(h: &mut Headless, app: &mut App<MockSide>, key: Key) -> FullOutput {
        let out = h.frame(app, vec![key_event(key, true, NONE)]);
        let _ = h.frame(app, vec![key_event(key, false, NONE)]);
        out
    }

    fn to_footer(h: &mut Headless, app: &mut App<MockSide>) {
        app.view.focus.path.clear();
        let _ = h.frame(app, vec![key_event(Key::Tab, true, Modifiers::SHIFT)]);
        let _ = h.frame(app, vec![key_event(Key::Tab, false, Modifiers::SHIFT)]);
    }

    fn open(h: &mut Headless, app: &mut App<MockSide>) {
        to_footer(h, app);
        let _ = press(h, app, Key::Enter);
        settle(h, app);
        assert!(app.is_open(Window::Console), "opened");
    }

    fn button(pos: Pos2, pressed: bool) -> Event {
        Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: NONE,
        }
    }

    fn click(h: &mut Headless, app: &mut App<MockSide>, pos: Pos2) {
        let _ = h.frame(app, vec![Event::PointerMoved(pos)]);
        let _ = h.frame(app, vec![button(pos, true)]);
        let _ = h.frame(app, vec![button(pos, false)]);
        settle(h, app);
    }

    fn drag(h: &mut Headless, app: &mut App<MockSide>, from: Pos2, to: Pos2) {
        let _ = h.frame(app, vec![Event::PointerMoved(from)]);
        let _ = h.frame(app, vec![button(from, true)]);
        for k in 1..=4 {
            let at = from + (to - from) * (k as f32 / 4.0);
            let _ = h.frame(app, vec![Event::PointerMoved(at)]);
        }
        let _ = h.frame(app, vec![button(to, false)]);
        let _ = h.frame(app, vec![Event::PointerGone]);
        settle(h, app);
    }

    fn place(app: &App<MockSide>, id: &str) -> Option<Rect> {
        app.keyboard.place_of(id).map(|p| p.rect)
    }

    fn console_top(app: &App<MockSide>) -> f32 {
        place(app, console::WINDOW).expect("the console").min.y
    }

    fn figure(h: &Headless, app: &App<MockSide>) -> Rect {
        Layout::with_splits(h.screen(), PIXELS_PER_POINT, &app.splits).figure
    }

    /// The console dragged so its top is at `top`.
    fn drag_top_to(h: &mut Headless, app: &mut App<MockSide>, top: f32) {
        let from = console_top(app);
        let x = h.screen().center().x;
        drag(h, app, pos2(x, from), pos2(x, top));
    }

    /// The hover label's text for `app`'s sample, if it has one.
    fn label_text(app: &App<MockSide>) -> Option<String> {
        let s = app.snapshot();
        s.sample
            .as_ref()
            .map(|sample| hover_label::text(sample, s.render.playhead.t, s.sim.horizon.t))
    }

    /// What `output` paints of the hover label, its text `text`: its backing and its text, each its rect and its clip.
    fn label(output: &FullOutput, text: Option<String>) -> Vec<(Rect, Rect)> {
        output
            .shapes
            .iter()
            .filter_map(|clipped| match &clipped.shape {
                Shape::Rect(r) if r.fill == BACKING => Some((r.rect, clipped.clip_rect)),
                Shape::Text(t) if Some(t.galley.text()) == text.as_deref() => {
                    Some((t.galley.rect.translate(t.pos.to_vec2()), clipped.clip_rect))
                }
                _ => None,
            })
            .collect()
    }

    /// Every part of the label that shows on the screen is on `shows`.
    fn check_on(parts: &[(Rect, Rect)], shows: Rect) {
        for (rect, clip) in parts {
            let seen = rect.intersect(*clip);
            if seen.width() <= 0.0 || seen.height() <= 0.0 {
                continue;
            }
            assert!(
                seen.min.y >= shows.min.y - TOL && seen.max.y <= shows.max.y + TOL,
                "{rect:?} clipped to {clip:?} shows outside {shows:?}"
            );
        }
    }

    /// `parts` with what shows of them taken as whole, a label no clip holds.
    fn unclipped(parts: &[(Rect, Rect)]) -> Vec<(Rect, Rect)> {
        parts.iter().map(|(rect, _)| (*rect, *rect)).collect()
    }

    fn check_shows(parts: &[(Rect, Rect)], what: &str) {
        assert_eq!(parts.len(), 2, "{what}: the backing and the text");
        for (rect, clip) in parts {
            let seen = rect.intersect(*clip);
            assert!(
                seen.width() > 0.0 && seen.height() > 0.0,
                "{what}: {rect:?} does not show through {clip:?}"
            );
        }
    }

    #[test]
    fn on_a_strip_of_any_height_the_hover_label_shows_and_only_on_the_strip() {
        // Some strips shorter than the label, whose height is the mock's; the taller ones it fits in.
        for strip in [14.0, 20.0, 40.0, 120.0] {
            let (mut app, mut h) = rig();
            open(&mut h, &mut app);
            let fig = figure(&h, &app);
            drag_top_to(&mut h, &mut app, fig.min.y + strip);
            let top = console_top(&app);
            assert!(
                (top - fig.min.y - strip).abs() < 1.0,
                "the strip of {strip}"
            );
            let shows = Rect::from_min_max(fig.min, pos2(fig.max.x, top));
            // The cursor at the strip's top and just clear of the console's handle, at the figure's left, middle and right, clear
            // of the panels' splitters.
            let ys = [fig.min.y + 2.0, top - HANDLE / 2.0 - 2.0];
            let field = Layout::with_splits(h.screen(), PIXELS_PER_POINT, &app.splits).field;
            let xs = [field.min.x + 2.0, field.center().x, field.max.x - 2.0];
            for (x, y) in xs.iter().flat_map(|x| ys.iter().map(move |y| (*x, *y))) {
                let _ = h.frame(&mut app, vec![Event::PointerMoved(pos2(x, y))]);
                settle(&mut h, &mut app);
                let out = h.frame(&mut app, Vec::new());
                let parts = label(&out, label_text(&app));
                check_shows(&parts, "a label on the strip");
                check_on(&parts, shows);
                // Control: for a strip shorter than the label, a label no clip holds is past the strip.
                let (rect, _) = parts[0];
                if rect.height() > strip {
                    rejects("a label past the strip", || {
                        check_on(&unclipped(&parts), shows)
                    });
                }
            }
        }
    }

    #[test]
    fn the_keys_that_open_and_maximise_the_console_leave_no_label_on_it_in_their_frame() {
        let (mut app, mut h) = rig();
        let fig = figure(&h, &app);
        // A console dragged tall enough to cover part of the figure, closed by its ×: the resting pointer goes under it.
        open(&mut h, &mut app);
        drag_top_to(&mut h, &mut app, fig.center().y);
        let top = console_top(&app);
        let close = place(&app, console::CLOSE).expect("×").center();
        click(&mut h, &mut app, close);
        assert!(!app.is_open(Window::Console), "closed");
        let under = pos2(fig.center().x, (top + fig.max.y) / 2.0);
        assert!(under.y > top && fig.contains(under), "under the console");
        let _ = h.frame(&mut app, vec![Event::PointerMoved(under)]);
        settle(&mut h, &mut app);
        let out = h.frame(&mut app, Vec::new());
        let before = label(&out, label_text(&app));
        check_shows(&before, "the label before the console opens");

        // Enter on the footer: in its own frame the label is off the console.
        to_footer(&mut h, &mut app);
        let opening = press(&mut h, &mut app, Key::Enter);
        assert!(app.is_open(Window::Console), "opened");
        let top = console_top(&app);
        let shows = Rect::from_min_max(fig.min, pos2(fig.max.x, top));
        check_on(&label(&opening, label_text(&app)), shows);
        rejects("the label on the console", || check_on(&before, shows));

        // A pointer on the figure above the console: M covers it in M's own frame.
        settle(&mut h, &mut app);
        let above = pos2(fig.center().x, (fig.min.y + top) / 2.0);
        let _ = h.frame(&mut app, vec![Event::PointerMoved(above)]);
        settle(&mut h, &mut app);
        let out = h.frame(&mut app, Vec::new());
        let docked = label(&out, label_text(&app));
        check_shows(&docked, "the label above the docked console");
        let events = vec![key_event(Key::M, true, NONE), Event::Text("m".to_owned())];
        let maximised = h.frame(&mut app, events);
        assert!(app.windows.console.maximised, "M maximised it");
        let none = |parts: &[(Rect, Rect)]| {
            let seen = parts
                .iter()
                .map(|(rect, clip)| rect.intersect(*clip))
                .any(|r| r.width() > 0.0 && r.height() > 0.0);
            assert!(!seen, "the label shows on the maximised console: {parts:?}");
        };
        none(&label(&maximised, label_text(&app)));
        rejects("the label of the frame before", || none(&docked));
    }

    /// A rig with the console over the compass, `maximised` or dragged tall, or closed.
    fn covered(cover: Option<bool>) -> Rig {
        let (mut app, mut h) = rig();
        let edits = CompassCase::Badge.edits(&app.snapshot().sim);
        for edit in edits {
            app.set_field(edit);
        }
        settle(&mut h, &mut app);
        let tilt = place(&app, COMPASS_TILT).expect("Tilt").center();
        click(&mut h, &mut app, tilt);
        let _ = h.frame(&mut app, vec![Event::PointerGone]);
        settle(&mut h, &mut app);
        if let Some(maximised) = cover {
            open(&mut h, &mut app);
            let page = Layout::with_splits(h.screen(), PIXELS_PER_POINT, &app.splits).page;
            if maximised {
                let at = place(&app, console::MAXIMISE).expect("maximise").center();
                click(&mut h, &mut app, at);
                let _ = h.frame(&mut app, vec![Event::PointerGone]);
                settle(&mut h, &mut app);
                assert!(app.windows.console.maximised, "maximised");
            } else {
                drag_top_to(&mut h, &mut app, page.min.y + 90.0);
            }
        }
        (app, h)
    }

    fn axis_click_opens_its_menu(cover: Option<bool>, id: &str, entries: &[&str; 8]) -> bool {
        let (mut app, mut h) = covered(cover);
        let at = place(&app, id).expect("the axis button").center();
        if cover.is_some() {
            let console = place(&app, console::WINDOW).expect("the console");
            assert!(console.contains(at), "{id} at {at:?} not under {console:?}");
        }
        click(&mut h, &mut app, at);
        let open = entries.iter().any(|e| place(&app, e).is_some());
        let _ = h.frame(&mut app, vec![Event::PointerGone]);
        open
    }

    #[test]
    fn the_cubes_axis_buttons_take_no_click_through_the_console() {
        for (id, entries) in [
            (COMPASS_H, &COMPASS_H_ENTRIES),
            (COMPASS_V, &COMPASS_V_ENTRIES),
            (COMPASS_D, &COMPASS_D_ENTRIES),
        ] {
            assert!(
                axis_click_opens_its_menu(None, id, entries),
                "control: with the console closed {id} opens its menu"
            );
            assert!(
                !axis_click_opens_its_menu(Some(false), id, entries),
                "{id} opened through the docked console"
            );
            assert!(
                !axis_click_opens_its_menu(Some(true), id, entries),
                "{id} opened through the maximised console"
            );
        }
    }

    fn badge_click_leaves_the_cube(cover: Option<bool>) -> bool {
        let (mut app, mut h) = covered(cover);
        let at = place(&app, COMPASS_BADGE).expect("the badge").center();
        if cover.is_some() {
            let console = place(&app, console::WINDOW).expect("the console");
            assert!(console.contains(at), "the badge at {at:?} is not under it");
        }
        click(&mut h, &mut app, at);
        // Off the Cube view its buttons are not drawn.
        place(&app, COMPASS_H).is_none()
    }

    #[test]
    fn the_badge_takes_no_click_through_the_console() {
        assert!(
            badge_click_leaves_the_cube(None),
            "control: with the console closed the badge leaves the cube"
        );
        assert!(
            !badge_click_leaves_the_cube(Some(false)),
            "the badge clicked through the docked console"
        );
        assert!(
            !badge_click_leaves_the_cube(Some(true)),
            "the badge clicked through the maximised console"
        );
    }

    #[test]
    fn maximised_a_panels_open_menu_does_not_show_over_the_console() {
        // H's menu opened by the pointer, the console then opened and maximised by the keys, no click closing the menu.
        let (mut app, mut h) = covered(None);
        let at = place(&app, COMPASS_H).expect("H").center();
        click(&mut h, &mut app, at);
        let menu = |app: &App<MockSide>| COMPASS_H_ENTRIES.iter().any(|e| place(app, e).is_some());
        assert!(menu(&app), "control: the menu is open before the console");
        open(&mut h, &mut app);
        let _ = press(&mut h, &mut app, Key::M);
        settle(&mut h, &mut app);
        assert!(app.windows.console.maximised, "M maximised it");
        assert!(!menu(&app), "H's menu shows over the maximised console");
    }
}

mod console_reached_by_keys {
    use crate::app::App;
    use crate::capture::{click, FORMAT, PIXELS_PER_POINT, SIZE};
    use crate::explore::footer::FOOTER;
    use crate::explore::manifold_view::{AXES, Q1_COMPONENTS, Q1_EDIT, TILT_X, TILT_Y};
    use crate::headless::Headless;
    use crate::mock::MockEngine;
    use crate::side::{EngineSide, MockSide};
    use crate::windows::console::{HEADER, MAXIMISE_TEXT, WINDOW};
    use eframe::egui::{self, pos2, Event, FullOutput, Key, Modifiers, PointerButton, Rect, Shape};
    use engine::contract::view_ui::{KeyMode, Mode, Window};

    const NONE: Modifiers = Modifiers::NONE;

    type Rig = (App<MockSide>, Headless);

    fn settle(h: &mut Headless, app: &mut App<MockSide>) {
        for _ in 0..6 {
            let _ = h.frame(app, Vec::new());
        }
    }

    /// The two frames of a press and release of `key`.
    fn press(
        h: &mut Headless,
        app: &mut App<MockSide>,
        key: Key,
        modifiers: Modifiers,
    ) -> Vec<FullOutput> {
        [true, false]
            .map(|pressed| {
                h.frame(
                    app,
                    vec![Event::Key {
                        key,
                        physical_key: None,
                        pressed,
                        repeat: false,
                        modifiers,
                    }],
                )
            })
            .into()
    }

    /// The focus on `id`, in navigation mode, a frame on.
    fn at(h: &mut Headless, app: &mut App<MockSide>, id: &str) {
        app.view.focus.path = app.keyboard.tree(app.view.mode).path_to(id);
        app.view.focus.mode = KeyMode::Navigation;
        let _ = h.frame(app, Vec::new());
    }

    /// The Enter that, after the pointer's drag turned keyboard navigation off, only turns it on.
    fn reveal(h: &mut Headless, app: &mut App<MockSide>) {
        assert!(!app.keyboard.navigating(), "the drag turned it off");
        let _ = press(h, app, Key::Enter, NONE);
        assert!(app.keyboard.navigating());
    }

    fn console(app: &App<MockSide>) -> Rect {
        app.keyboard
            .place_of(WINDOW)
            .expect("the console drawn")
            .rect
    }

    /// A GUI on the mock, its console opened by Enter on the footer.
    fn opened() -> Rig {
        let mut app = App::new(MockSide::new(MockEngine::new(), None), FORMAT);
        let mut h = Headless::new(SIZE, PIXELS_PER_POINT);
        settle(&mut h, &mut app);
        app.view.focus.path.clear();
        let _ = press(&mut h, &mut app, Key::Tab, Modifiers::SHIFT);
        assert_eq!(app.view.focus.path, [FOOTER]);
        let _ = press(&mut h, &mut app, Key::Enter, NONE);
        settle(&mut h, &mut app);
        assert!(app.is_open(Window::Console));
        (app, h)
    }

    /// The console's top edge dragged to `y`.
    fn top_to(h: &mut Headless, app: &mut App<MockSide>, y: f32) {
        let from = pos2(200.0, console(app).min.y);
        let to = pos2(200.0, y);
        let button = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: NONE,
        };
        for events in [
            vec![Event::PointerMoved(from)],
            vec![button(from, true)],
            vec![Event::PointerMoved(pos2(200.0, (from.y + y) / 2.0))],
            vec![Event::PointerMoved(to)],
            vec![button(to, false)],
        ] {
            let _ = h.frame(app, events);
        }
        settle(h, app);
    }

    fn close(h: &mut Headless, app: &mut App<MockSide>) {
        at(h, app, HEADER);
        let _ = press(h, app, Key::Escape, NONE);
        settle(h, app);
        assert!(!app.is_open(Window::Console));
    }

    fn near(a: f32, b: f32, what: &str) {
        assert!((a - b).abs() < 1.0, "{what}: {a} against {b}");
    }

    /// Whether a field's label is painted after the console's maximise button, if the console painted.
    fn editor_over_it(output: &FullOutput) -> Option<bool> {
        fn flatten(shape: &Shape, out: &mut Vec<String>) {
            match shape {
                Shape::Vec(v) => v.iter().for_each(|s| flatten(s, out)),
                Shape::Text(t) => out.push(t.galley.text().to_owned()),
                _ => {}
            }
        }
        let mut text = Vec::new();
        output
            .shapes
            .iter()
            .for_each(|c| flatten(&c.shape, &mut text));
        let console = text.iter().position(|t| t == MAXIMISE_TEXT)?;
        Some(text[console..].iter().any(|t| AXES.contains(&t.as_str())))
    }

    #[test]
    fn enter_on_a_menu_the_console_reached_leaves_it_shut_and_the_focus_on_it() {
        for id in [TILT_X, TILT_Y] {
            let (mut app, mut h) = opened();
            let control = app.keyboard.place_of(id).expect("drawn").rect;
            // The control: short of the combo, Enter opens it and Esc shuts it.
            top_to(&mut h, &mut app, control.max.y + 4.0);
            at(&mut h, &mut app, id);
            reveal(&mut h, &mut app);
            let _ = press(&mut h, &mut app, Key::Enter, NONE);
            settle(&mut h, &mut app);
            assert!(egui::Popup::is_any_open(&h.ctx), "{id}: Enter opens it");
            let _ = press(&mut h, &mut app, Key::Escape, NONE);
            settle(&mut h, &mut app);
            assert!(!egui::Popup::is_any_open(&h.ctx), "{id}: Esc shuts it");

            // Reached, and not over the whole page, so the keys still reach the combo.
            top_to(&mut h, &mut app, control.min.y - 4.0);
            at(&mut h, &mut app, id);
            let path = app.keyboard.tree(app.view.mode).path_to(id);
            assert_eq!(app.view.focus.path, path, "{id}: the keys reach it");
            reveal(&mut h, &mut app);
            let _ = press(&mut h, &mut app, Key::Enter, NONE);
            let _ = h.frame(&mut app, Vec::new());
            assert!(!egui::Popup::is_any_open(&h.ctx), "{id}: shut");
            assert_eq!(app.view.focus.path, path, "{id}: the focus on the menu");
            assert_eq!(app.view.focus.mode, KeyMode::Navigation);
            for _ in 0..4 {
                let last = h.frame(&mut app, Vec::new());
                assert_eq!(
                    last.platform_output.num_completed_passes, 1,
                    "{id}: opened and shut again, frame after frame"
                );
            }
        }
    }

    #[test]
    fn opening_by_itself_it_keeps_a_dragged_height() {
        let (mut app, mut h) = opened();
        let docked = console(&app);
        top_to(&mut h, &mut app, docked.min.y - 80.0);
        let dragged = console(&app);
        near(dragged.min.y, docked.min.y - 80.0, "the control: dragged");
        let remembered = app.splits.console_top();
        assert!(remembered.is_some(), "the control: remembered");
        close(&mut h, &mut app);
        app.side().engine().raise_error();
        settle(&mut h, &mut app);
        assert!(app.is_open(Window::Console), "the error opened it");
        near(console(&app).min.y, dragged.min.y, "its dragged height");
        assert_eq!(app.splits.console_top(), remembered);
    }

    #[test]
    fn opening_by_itself_closed_maximised_the_toggle_is_kept_on_either_page() {
        for mode in [Mode::Explore, Mode::Stain] {
            let (mut app, mut h) = opened();
            let docked = console(&app);
            top_to(&mut h, &mut app, docked.min.y - 80.0);
            let dragged = console(&app);
            at(&mut h, &mut app, HEADER);
            let _ = press(&mut h, &mut app, Key::M, NONE);
            settle(&mut h, &mut app);
            assert!(app.windows.console.maximised, "the control: M maximises");
            let whole = console(&app);
            assert!(whole.min.y + 40.0 < dragged.min.y, "the control: taller");
            close(&mut h, &mut app);
            app.view.mode = mode;
            settle(&mut h, &mut app);
            app.side().engine().raise_error();
            settle(&mut h, &mut app);
            assert!(
                app.is_open(Window::Console),
                "{mode:?}: the error opened it"
            );
            assert!(!app.windows.console.maximised, "{mode:?}: lowered");
            near(console(&app).min.y, dragged.min.y, "the height under it");
            // The toggle is as it was, between that height and the full one.
            at(&mut h, &mut app, HEADER);
            let _ = press(&mut h, &mut app, Key::M, NONE);
            settle(&mut h, &mut app);
            near(console(&app).min.y, whole.min.y, "M to the full height");
            let _ = press(&mut h, &mut app, Key::M, NONE);
            settle(&mut h, &mut app);
            near(console(&app).min.y, dragged.min.y, "M back");
        }
    }

    #[test]
    fn enter_on_the_footer_never_paints_the_editor_over_a_maximised_console() {
        let (mut app, mut h) = opened();
        let button = app.keyboard.place_of(Q1_EDIT).expect("drawn").rect;
        for events in click(button.center()) {
            let _ = h.frame(&mut app, events);
        }
        settle(&mut h, &mut app);
        // The control: the docked console leaves the editor, whose layer is above its own.
        assert!(app.keyboard.place_of(Q1_COMPONENTS[0]).is_some(), "drawn");
        let docked = h.frame(&mut app, Vec::new());
        assert_eq!(editor_over_it(&docked), Some(true), "the check can fire");

        at(&mut h, &mut app, HEADER);
        let _ = press(&mut h, &mut app, Key::M, NONE);
        settle(&mut h, &mut app);
        close(&mut h, &mut app);
        assert!(app.keyboard.place_of(Q1_COMPONENTS[0]).is_some(), "back");

        at(&mut h, &mut app, FOOTER);
        let mut frames = press(&mut h, &mut app, Key::Enter, NONE);
        frames.extend((0..3).map(|_| h.frame(&mut app, Vec::new())));
        assert!(app.is_open(Window::Console), "Enter opened it");
        assert!(app.windows.console.maximised, "as it closed");
        let painted: Vec<_> = frames.iter().filter_map(editor_over_it).collect();
        assert!(!painted.is_empty(), "the console painted");
        assert!(!painted.contains(&true), "the frames: {painted:?}");
    }
}
