//! `mock_keyboard` (REQ-GUI-169, REQ-GUI-098, REQ-GUI-146, REQ-GUI-158; render_gui_spec §G3): synthetic key events on
//! the mock move the focus and values as §G3 gives. Tab and Shift+Tab between big scopes, Enter in and Esc out one
//! level, arrows between siblings or adjusting a focused value, Shift ×10 and Alt ×0.1, held keys' delay then repeat,
//! and `?` over everything, closed by Esc. The top bar is scope 1, its controls reached with Enter. A screen joins the
//! tree through its registration. Each later track task extends this file with its own scopes (R-390). Each check
//! also runs on an input it must reject (R-176, through `rejects`).

use std::sync::Arc;

use eframe::egui::{self, Event, Key, Modifiers};
use engine::contract::view_ui::{Focus, KeyMode, Mode};

use super::support::{click, focus, frame_texts, headless, mock_app, press, rejects, UNBOUND};
use crate::capture::{shoot, Shot, Step, PIXELS_PER_POINT, SIZE, STEPS};
use crate::explore::breadcrumb::{GLYPH, RING_WIDTH};
use crate::explore::top_bar::{CONTROLS, KEYS_ENTRY};
use crate::headless::{Headless, Name};
use crate::keyboard::keymap::{self, Command, Direction, SHORTCUTS};
use crate::keyboard::overlay::{CLOSE_HINT, TITLE};
use crate::keyboard::repeat::{self, Repeat, DELAY_MS, INTERVAL_MS};
use crate::keyboard::scopes::{Adjust, Arrows, Base, Outcome, Ring, Scope, ScopeTree, StepKind};
use crate::layout::Layout;
use crate::mock::canvas::MockCanvas;

const NONE: Modifiers = Modifiers::NONE;
const SHIFT: Modifiers = Modifiers::SHIFT;
const ALT: Modifiers = Modifiers::ALT;

/// Presses each key of `keys` in turn.
fn keys<S: crate::side::EngineSide>(
    h: &mut Headless,
    app: &mut crate::app::App<S>,
    keys: &[(Key, Modifiers)],
) {
    for (key, modifiers) in keys {
        press(h, app, *key, *modifiers);
    }
}

// --- Tab, Enter, Esc and the arrows between siblings -----------------------------------------------------------------

/// The focus paths after each step of the walk Tab, Tab, Enter, ↓, ↓, ↓, ↓, ↑, ←, →, Esc, Esc, Esc.
fn sibling_walk() -> (Vec<Vec<String>>, Vec<String>) {
    let mut app = mock_app();
    let mut h = headless();
    let mut paths = Vec::new();
    let mut crumb = Vec::new();
    for (key, modifiers) in [
        (Key::Tab, NONE),
        (Key::Tab, NONE),
        (Key::Enter, NONE),
        (Key::ArrowDown, NONE),
        (Key::ArrowDown, NONE),
        (Key::ArrowDown, NONE),
        (Key::ArrowDown, NONE),
        (Key::ArrowUp, NONE),
        (Key::ArrowLeft, NONE),
        (Key::ArrowRight, NONE),
        (Key::Escape, NONE),
        (Key::Escape, NONE),
        (Key::Escape, NONE),
    ] {
        press(&mut h, &mut app, key, modifiers);
        paths.push(focus(&app).iter().map(|s| (*s).to_owned()).collect());
        // The breadcrumb is the name in the top bar that is not one of its controls or its status line.
        let bar = Layout::new(h.screen(), PIXELS_PER_POINT).top_bar;
        let bottom = f64::from(bar.max.y * PIXELS_PER_POINT);
        let names = super::support::names(&mut h, &mut app);
        crumb.push(
            names
                .iter()
                .filter(|n| n.rect.is_some_and(|r| r[3] <= bottom))
                .map(|n| n.name.clone())
                .find(|t| t.starts_with("Manifold view"))
                .unwrap_or_default(),
        );
    }
    (paths, crumb)
}

fn check_sibling_walk(paths: &[Vec<String>], expected: &[&[&str]]) {
    assert_eq!(paths.len(), expected.len());
    for (i, (path, want)) in paths.iter().zip(expected).enumerate() {
        assert_eq!(path, want, "step {i}");
    }
}

#[test]
fn mock_keyboard_enter_esc_and_arrows_between_siblings() {
    let (paths, crumbs) = sibling_walk();
    let mv = "manifold_view";
    let expected: [&[&str]; 13] = [
        &["top_bar"],
        &[mv],
        &[mv, "chart"],
        &[mv, "navigate"],
        &[mv, "slice_centre"],
        &[mv, "tilt"],
        // The arrows stop at the last sibling.
        &[mv, "tilt"],
        &[mv, "slice_centre"],
        &[mv, "navigate"],
        &[mv, "slice_centre"],
        &[mv],
        &[],
        // Esc with nothing focused does nothing.
        &[],
    ];
    check_sibling_walk(&paths, &expected);
    assert_eq!(crumbs[3], "Manifold view › Navigate");
    assert_eq!(crumbs[5], "Manifold view › Tilt");
    assert_eq!(crumbs[10], "Manifold view");
    assert_eq!(crumbs[11], "", "a breadcrumb with nothing focused");
    let back_to_chart = [mv, "chart"];
    let mut wrapped = expected;
    wrapped[6] = &back_to_chart;
    rejects("arrows wrapping at the end", || {
        check_sibling_walk(&paths, &wrapped)
    });
}

/// From the first sibling, ↑ and ← stay; at the big-scope level the arrows move between the big scopes.
#[test]
fn mock_keyboard_arrows_stop_at_the_first_sibling() {
    let mut app = mock_app();
    let mut h = headless();
    keys(
        &mut h,
        &mut app,
        &[(Key::Tab, NONE), (Key::Tab, NONE), (Key::Enter, NONE)],
    );
    press(&mut h, &mut app, Key::ArrowUp, NONE);
    press(&mut h, &mut app, Key::ArrowLeft, NONE);
    assert_eq!(focus(&app), ["manifold_view", "chart"]);
    press(&mut h, &mut app, Key::Escape, NONE);
    press(&mut h, &mut app, Key::ArrowRight, NONE);
    assert_eq!(focus(&app), ["figure"]);
    press(&mut h, &mut app, Key::ArrowLeft, NONE);
    press(&mut h, &mut app, Key::ArrowLeft, NONE);
    press(&mut h, &mut app, Key::ArrowLeft, NONE);
    assert_eq!(focus(&app), ["top_bar"]);
    rejects("a focus that moved", || assert_eq!(focus(&app), ["legend"]));
}

// --- The top bar, scope 1 --------------------------------------------------------------------------------------------

/// Enter on the top bar reaches its controls in the order they are drawn, each with its breadcrumb.
fn top_bar_walk() -> Vec<(Vec<String>, bool)> {
    let mut app = mock_app();
    let mut h = headless();
    keys(&mut h, &mut app, &[(Key::Tab, NONE), (Key::Enter, NONE)]);
    let mut seen = Vec::new();
    for (i, (_, label)) in CONTROLS.iter().enumerate() {
        if i > 0 {
            press(&mut h, &mut app, Key::ArrowRight, NONE);
        }
        let path: Vec<String> = focus(&app).iter().map(|s| (*s).to_owned()).collect();
        let crumb = format!("Top bar › {label}");
        seen.push((path, frame_texts(&mut h, &mut app).contains(&crumb)));
    }
    seen
}

fn check_top_bar(seen: &[(Vec<String>, bool)], order: &[&str]) {
    assert_eq!(seen.len(), order.len());
    for ((path, crumb), id) in seen.iter().zip(order) {
        assert_eq!(path, &["top_bar".to_owned(), (*id).to_owned()]);
        assert!(crumb, "no breadcrumb for `{id}`");
    }
}

#[test]
fn mock_keyboard_top_bar_controls_in_order() {
    let seen = top_bar_walk();
    let order: Vec<&str> = CONTROLS.iter().map(|(id, _)| *id).collect();
    assert_eq!(
        order,
        [
            "file", "view", "windows", "overlays", "run", "profiler", "export", "help", "explore",
            "stain"
        ]
    );
    check_top_bar(&seen, &order);
    let mut reversed = order.clone();
    reversed.reverse();
    rejects("the controls reversed", || check_top_bar(&seen, &reversed));
}

/// Enter on the mode switch switches the mode, keeping the focus; on the Stain page Tab reaches Stain's big scopes.
#[test]
fn mock_keyboard_enter_switches_mode() {
    let mut app = mock_app();
    let mut h = headless();
    keys(&mut h, &mut app, &[(Key::Tab, NONE), (Key::Enter, NONE)]);
    for _ in 0..9 {
        press(&mut h, &mut app, Key::ArrowRight, NONE);
    }
    assert_eq!(focus(&app), ["top_bar", "stain"]);
    press(&mut h, &mut app, Key::Enter, NONE);
    assert_eq!(app.view.mode, Mode::Stain);
    assert_eq!(focus(&app), ["top_bar", "stain"]);
    // The Stain page's big scopes: the top bar, Stain's four (TASK-M6-29) and the footer (R-405).
    for big in [
        "stain_library",
        "stain_canvas",
        "stain_inspector",
        "stain_status",
        "footer",
        "top_bar",
    ] {
        press(&mut h, &mut app, Key::Tab, NONE);
        assert_eq!(focus(&app), [big]);
    }
    keys(&mut h, &mut app, &[(Key::Enter, NONE)]);
    for _ in 0..8 {
        press(&mut h, &mut app, Key::ArrowRight, NONE);
    }
    assert_eq!(focus(&app), ["top_bar", "explore"]);
    press(&mut h, &mut app, Key::Enter, NONE);
    assert_eq!(app.view.mode, Mode::Explore);
    rejects("a mode that did not switch", || {
        assert_eq!(app.view.mode, Mode::Stain)
    });
}

/// A focus left on an Explore scope when the mode switches is cut back to what the Stain page holds.
#[test]
fn mock_keyboard_mode_switch_drops_explore_focus() {
    let mut app = mock_app();
    let mut h = headless();
    keys(
        &mut h,
        &mut app,
        &[(Key::Tab, NONE), (Key::Tab, NONE), (Key::Enter, NONE)],
    );
    click(&mut h, &mut app, "Stain");
    press(&mut h, &mut app, Key::ArrowDown, NONE);
    assert!(focus(&app).is_empty(), "{:?}", focus(&app));
    let texts = frame_texts(&mut h, &mut app);
    assert!(!texts.iter().any(|t| t.starts_with("Manifold view ›")));
    // Shift+Tab from no focus starts at the last big scope, the footer (R-405).
    press(&mut h, &mut app, Key::Tab, SHIFT);
    assert_eq!(focus(&app), ["footer"]);
    rejects("an Explore scope kept", || {
        assert_eq!(focus(&app), ["manifold_view", "chart"])
    });
}

/// Whether a name reading `name` is drawn in one more frame.
fn drawn<S: crate::side::EngineSide>(
    h: &mut Headless,
    app: &mut crate::app::App<S>,
    name: &str,
) -> bool {
    frame_texts(h, app).iter().any(|t| t == name)
}

/// The state of a menu walk: the focus, the menu the layer holds open, and whether egui shows Windows' "Display".
type MenuState = (Vec<String>, Option<&'static str>, bool);

fn menu_state(h: &mut Headless, app: &mut crate::app::App<crate::side::MockSide>) -> MenuState {
    let path = focus(app).iter().map(|s| (*s).to_owned()).collect();
    let display = drawn(h, app, "Display");
    (path, app.keyboard.open_menu(), display)
}

fn state(path: &[&str], open: Option<&'static str>, display: bool) -> MenuState {
    (
        path.iter().map(|s| (*s).to_owned()).collect(),
        open,
        display,
    )
}

/// Enter on a menu opens it on its first entry, with its breadcrumb and ring; the arrows move between its entries,
/// stopping at either end; Esc closes the menu, back to its control; and the layer keeps the keys after.
#[test]
fn mock_keyboard_menu_entries_are_scopes() {
    let mut app = mock_app();
    let mut h = headless();
    keys(
        &mut h,
        &mut app,
        &[
            (Key::Tab, NONE),
            (Key::Enter, NONE),
            (Key::ArrowRight, NONE),
            (Key::ArrowRight, NONE),
        ],
    );
    let mut seen = vec![menu_state(&mut h, &mut app)];
    press(&mut h, &mut app, Key::Enter, NONE);
    seen.push(menu_state(&mut h, &mut app));
    assert!(frame_texts(&mut h, &mut app).contains(&"Top bar › Windows › Run".to_owned()));
    assert!(
        app.keyboard.place_of("windows_run").is_some(),
        "no ring's place on the entry"
    );
    for (key, n) in [
        (Key::ArrowDown, 1),
        (Key::ArrowDown, 4),
        (Key::ArrowUp, 1),
        (Key::ArrowDown, 3),
    ] {
        for _ in 0..n {
            press(&mut h, &mut app, key, NONE);
        }
        seen.push(menu_state(&mut h, &mut app));
    }
    press(&mut h, &mut app, Key::Escape, NONE);
    seen.push(menu_state(&mut h, &mut app));
    assert!(!egui::Popup::is_any_open(&h.ctx));
    press(&mut h, &mut app, Key::ArrowRight, NONE);
    seen.push(menu_state(&mut h, &mut app));
    let w = Some("windows");
    let want = [
        state(&["top_bar", "windows"], None, false),
        state(&["top_bar", "windows", "windows_run"], w, true),
        state(&["top_bar", "windows", "windows_profiler"], w, true),
        state(&["top_bar", "windows", "windows_chart_builder"], w, true),
        state(&["top_bar", "windows", "windows_console"], w, true),
        // The arrows stop at the last entry, the seventh.
        state(&["top_bar", "windows", "windows_inspector"], w, true),
        state(&["top_bar", "windows"], None, false),
        state(&["top_bar", "overlays"], None, false),
    ];
    assert_eq!(seen, want);
    let mut still_open = want.clone();
    still_open[6].2 = true;
    rejects("a menu Esc left open", || assert_eq!(seen, still_open));
}

/// Enter on an entry acts as its click and closes its menu, the focus back on the menu: Help's "Keys (?)" opens the
/// shortcuts, View's "F3 hide" hides the layer.
#[test]
fn mock_keyboard_menu_entry_acts_and_closes() {
    let mut app = mock_app();
    let mut h = headless();
    keys(&mut h, &mut app, &[(Key::Tab, NONE), (Key::Enter, NONE)]);
    for _ in 0..7 {
        press(&mut h, &mut app, Key::ArrowRight, NONE);
    }
    keys(&mut h, &mut app, &[(Key::Enter, NONE)]);
    assert_eq!(focus(&app), ["top_bar", "help", "help_keys"]);
    press(&mut h, &mut app, Key::Enter, NONE);
    assert!(app.keyboard.shortcuts_open);
    assert_eq!(focus(&app), ["top_bar", "help"]);
    assert_eq!(app.keyboard.open_menu(), None);
    assert!(!drawn(&mut h, &mut app, KEYS_ENTRY), "Help is still open");
    press(&mut h, &mut app, Key::Escape, NONE);
    assert!(!app.keyboard.shortcuts_open);
    for _ in 0..6 {
        press(&mut h, &mut app, Key::ArrowLeft, NONE);
    }
    let hidden = |shown: bool| assert!(!shown, "View › F3 hide did not hide the layer");
    let before = app.shown;
    keys(
        &mut h,
        &mut app,
        &[
            (Key::Enter, NONE),
            (Key::ArrowDown, NONE),
            (Key::Enter, NONE),
        ],
    );
    hidden(app.shown);
    assert_eq!(focus(&app), ["top_bar", "view"]);
    press(&mut h, &mut app, Key::F3, NONE);
    assert!(app.shown);
    assert!(!egui::Popup::is_any_open(&h.ctx));
    // The layer still has the keys: Enter opens View again.
    press(&mut h, &mut app, Key::Enter, NONE);
    assert_eq!(focus(&app), ["top_bar", "view", "view_home"]);
    rejects("the layer shown, before the entry", || hidden(before));
}

/// Tab out of an open menu goes on to the next big scope and closes the menu.
#[test]
fn mock_keyboard_tab_leaves_a_menu() {
    let mut app = mock_app();
    let mut h = headless();
    keys(
        &mut h,
        &mut app,
        &[(Key::Tab, NONE), (Key::Enter, NONE), (Key::Enter, NONE)],
    );
    let closed = |quit_drawn: bool| assert!(!quit_drawn, "File stayed open after Tab");
    let before = drawn(&mut h, &mut app, "Quit");
    assert!(before);
    press(&mut h, &mut app, Key::Tab, NONE);
    assert_eq!(focus(&app), ["manifold_view"]);
    assert_eq!(app.keyboard.open_menu(), None);
    closed(drawn(&mut h, &mut app, "Quit"));
    rejects("File open, before the Tab", || closed(before));
}

/// Clicks the control named `name`, then runs the frame that sees what the click did.
fn mouse(h: &mut Headless, app: &mut crate::app::App<crate::side::MockSide>, name: &str) {
    click(h, app, name);
    let _ = h.frame(app, Vec::new());
}

/// A menu the mouse opens takes the focus, on its first entry, and follows §G3's keys; a click that closes it gives
/// the focus back to its control, and the layer keeps the keys; Esc closes an open menu.
#[test]
fn mock_keyboard_mouse_opened_menu_follows_the_keys() {
    let mut app = mock_app();
    let mut h = headless();
    mouse(&mut h, &mut app, "Windows");
    assert_eq!(focus(&app), ["top_bar", "windows", "windows_run"]);
    press(&mut h, &mut app, Key::ArrowDown, NONE);
    assert_eq!(focus(&app), ["top_bar", "windows", "windows_profiler"]);
    assert!(drawn(&mut h, &mut app, "Display"), "↓ closed the menu");
    press(&mut h, &mut app, Key::Escape, NONE);
    assert_eq!(focus(&app), ["top_bar", "windows"]);
    assert!(!egui::Popup::is_any_open(&h.ctx));
    press(&mut h, &mut app, Key::ArrowRight, NONE);
    assert_eq!(focus(&app), ["top_bar", "overlays"]);
    // A second click on File closes it: the focus goes back to File.
    mouse(&mut h, &mut app, "File");
    assert_eq!(focus(&app), ["top_bar", "file", "file_save_ic"]);
    mouse(&mut h, &mut app, "File");
    assert_eq!(focus(&app), ["top_bar", "file"]);
    assert_eq!(app.keyboard.open_menu(), None);
    press(&mut h, &mut app, Key::ArrowRight, NONE);
    assert_eq!(
        focus(&app),
        ["top_bar", "view"],
        "egui's focus kept the keys"
    );
    // Overlays ▾ (TASK-M6-27): clicked open, the focus is on its first toggle, and Esc closes it, back on Overlays ▾.
    let overlays = format!("Overlays ▾ {}", 1);
    mouse(&mut h, &mut app, &overlays);
    assert_eq!(focus(&app), ["top_bar", "overlays", "ov_quad_lines"]);
    assert_eq!(app.keyboard.open_menu(), Some("overlays"));
    press(&mut h, &mut app, Key::Escape, NONE);
    assert_eq!(focus(&app), ["top_bar", "overlays"]);
    assert_eq!(app.keyboard.open_menu(), None);
    assert!(!egui::Popup::is_any_open(&h.ctx));
    // Enter opens it on its first toggle, as the mouse does.
    press(&mut h, &mut app, Key::Enter, NONE);
    assert_eq!(focus(&app), ["top_bar", "overlays", "ov_quad_lines"]);
    assert!(egui::Popup::is_any_open(&h.ctx));
    press(&mut h, &mut app, Key::Escape, NONE);
    // Closed, → moves on to Run.
    press(&mut h, &mut app, Key::ArrowRight, NONE);
    assert_eq!(focus(&app), ["top_bar", "run"]);
    assert!(!egui::Popup::is_any_open(&h.ctx));
    rejects("a menu left open", || {
        assert!(egui::Popup::is_any_open(&h.ctx))
    });
}

// --- Values: arrows, Shift ×10, Alt ×0.1 -----------------------------------------------------------------------------

/// The app with Navigate's zoom focused, adjusting: Enter into Navigate lands on the centre `u`, in navigation mode;
/// ↓ ↓ reach the zoom; Enter starts interaction mode, in which the arrows adjust it (R-409).
fn zoom_app() -> (crate::app::App<crate::side::MockSide>, Headless) {
    let mut app = mock_app();
    let mut h = headless();
    keys(
        &mut h,
        &mut app,
        &[
            (Key::Tab, NONE),
            (Key::Tab, NONE),
            (Key::Enter, NONE),
            (Key::ArrowDown, NONE),
            (Key::Enter, NONE),
            (Key::ArrowDown, NONE),
            (Key::ArrowDown, NONE),
            (Key::Enter, NONE),
        ],
    );
    assert_eq!(focus(&app), ["manifold_view", "navigate", "zoom"]);
    assert_eq!(app.view.focus.mode, KeyMode::Interaction);
    (app, h)
}

/// The adjustment of one press of `key` with `modifiers`.
fn adjust_of(
    h: &mut Headless,
    app: &mut crate::app::App<crate::side::MockSide>,
    key: Key,
    modifiers: Modifiers,
) -> Vec<Adjust> {
    let [down, up] = crate::capture::key(key, modifiers);
    let _ = h.frame(app, down);
    let adjusted = app.keyboard.adjusted().to_vec();
    let _ = h.frame(app, up);
    adjusted
}

fn check_steps(got: &[Vec<Adjust>], want: &[Base]) {
    assert_eq!(got.len(), want.len());
    for (adjusts, base) in got.iter().zip(want) {
        assert_eq!(adjusts.len(), 1, "one press, one adjustment: {adjusts:?}");
        assert_eq!(adjusts[0].scope, "zoom");
        assert_eq!(adjusts[0].delta(), *base);
    }
}

#[test]
fn mock_keyboard_arrows_adjust_with_shift_and_alt() {
    let (mut app, mut h) = zoom_app();
    assert_eq!(focus(&app), ["manifold_view", "navigate", "zoom"]);
    assert!(frame_texts(&mut h, &mut app).contains(&"Manifold view › Navigate › zoom".to_owned()));
    let got: Vec<Vec<Adjust>> = [
        (Key::ArrowUp, NONE),
        (Key::ArrowRight, NONE),
        (Key::ArrowDown, NONE),
        (Key::ArrowLeft, NONE),
        (Key::ArrowUp, SHIFT),
        (Key::ArrowDown, ALT),
        (Key::ArrowRight, Modifiers::SHIFT | Modifiers::ALT),
    ]
    .into_iter()
    .map(|(k, m)| adjust_of(&mut h, &mut app, k, m))
    .collect();
    let want = [
        Base::Log2(0.25),
        Base::Log2(0.25),
        Base::Log2(-0.25),
        Base::Log2(-0.25),
        Base::Log2(2.5),
        Base::Log2(-0.025),
        Base::Log2(0.25),
    ];
    check_steps(&got, &want);
    // The arrows adjust; they do not move the focus.
    assert_eq!(focus(&app), ["manifold_view", "navigate", "zoom"]);
    let mut unscaled = want;
    unscaled[4] = Base::Log2(0.25);
    rejects("Shift not ×10", || check_steps(&got, &unscaled));
}

/// Each step kind's base step, R-404's confirmed (REQ-GUI-158) and the compass's slice-mode proposal (REQ-GUI-184),
/// and the modifiers' multipliers.
#[test]
fn mock_keyboard_base_steps_and_multipliers() {
    let table = [
        (StepKind::Bounded, Base::OfRange(0.01)),
        (StepKind::Angle, Base::Degrees(1.0)),
        (StepKind::ZoomLog2, Base::Log2(0.25)),
        (StepKind::Pan, Base::OfView(0.05)),
        (StepKind::Tilt, Base::Degrees(1.0)),
        (StepKind::SliceNormal, Base::OfRange(0.01)),
        (StepKind::TimeStep, Base::OfRange(0.01)),
    ];
    for (kind, base) in table {
        assert_eq!(kind.base(), base, "{kind:?}");
        let adjust = Adjust {
            scope: "x",
            kind,
            times: -10.0,
            direction: Direction::Down,
        };
        assert_eq!(adjust.delta(), base.times(-10.0));
    }
    assert_eq!(Base::Degrees(2.0).times(0.5), Base::Degrees(1.0));
    assert_eq!(Base::Log2(2.0).times(0.5), Base::Log2(1.0));
    assert_eq!(Base::OfRange(2.0).times(0.5), Base::OfRange(1.0));
    assert_eq!(Base::OfView(2.0).times(0.5), Base::OfView(1.0));
    assert_eq!(keymap::multiplier(NONE), 1.0);
    assert_eq!(keymap::multiplier(SHIFT), 10.0);
    assert_eq!(keymap::multiplier(ALT), 0.1);
    assert_eq!(keymap::multiplier(SHIFT | ALT), 1.0);
    assert_eq!(keymap::multiplier(Modifiers::CTRL), 1.0);
    rejects("Alt as ×10", || assert_eq!(keymap::multiplier(ALT), 10.0));
}

// --- The key table ---------------------------------------------------------------------------------------------------

#[test]
fn mock_keyboard_key_table() {
    use Command::*;
    let cases = [
        (Key::Tab, NONE, Some(Next)),
        (Key::Tab, SHIFT, Some(Previous)),
        (Key::Tab, ALT, None),
        (Key::Tab, Modifiers::SHIFT | Modifiers::ALT, None),
        (Key::Tab, Modifiers::CTRL, None),
        (Key::Enter, NONE, Some(Enter)),
        (Key::Enter, SHIFT, None),
        (Key::Enter, ALT, None),
        (Key::Escape, NONE, Some(Back)),
        (Key::Escape, SHIFT, None),
        (Key::ArrowUp, NONE, Some(Arrow(Direction::Up))),
        (Key::ArrowDown, SHIFT, Some(Arrow(Direction::Down))),
        (Key::ArrowLeft, ALT, Some(Arrow(Direction::Left))),
        (Key::ArrowRight, NONE, Some(Arrow(Direction::Right))),
        (Key::ArrowRight, Modifiers::COMMAND, None),
        (Key::ArrowRight, Modifiers::MAC_CMD, None),
        (Key::ArrowUp, Modifiers::CTRL, None),
        (Key::Questionmark, SHIFT, Some(Shortcuts)),
        (Key::Questionmark, NONE, Some(Shortcuts)),
        (Key::Questionmark, ALT, None),
        (Key::Z, Modifiers::CTRL, None),
        (Key::A, NONE, None),
    ];
    for (key, modifiers, want) in cases {
        assert_eq!(
            keymap::command(key, modifiers),
            want,
            "{key:?} {modifiers:?}"
        );
    }
    assert_eq!(Direction::Up.sign(), 1.0);
    assert_eq!(Direction::Right.sign(), 1.0);
    assert_eq!(Direction::Down.sign(), -1.0);
    assert_eq!(Direction::Left.sign(), -1.0);
    for (command, repeats) in [
        (Next, true),
        (Previous, true),
        (Arrow(Direction::Up), true),
        (Enter, false),
        (Back, false),
        (Shortcuts, false),
    ] {
        assert_eq!(keymap::repeats(command), repeats, "{command:?}");
    }
    rejects("Alt+Tab as Next", || {
        assert_eq!(keymap::command(Key::Tab, ALT), Some(Next))
    });
}

// --- Ctrl+Z: the contract's undo -------------------------------------------------------------------------------------

/// The mock app with two undoable `SetField`s applied, z₀ moved twice: the app, its headless, and z₀ before each.
fn edited() -> (
    crate::app::App<crate::side::MockSide>,
    Headless,
    [engine::contract::sim_config::Latent; 2],
) {
    let mut app = mock_app();
    let mut h = headless();
    let _ = h.frame(&mut app, Vec::new());
    let first = app.snapshot().sim.plane.z0;
    let mut second = first;
    second[0] += 0.25;
    let mut third = second;
    third[0] += 0.25;
    for z0 in [second, third] {
        app.set_field(crate::explore::manifold_view::z0_edit(z0));
        let _ = h.frame(&mut app, Vec::new());
    }
    assert_eq!(
        app.snapshot().history.undo_depth,
        2,
        "the edits are undoable"
    );
    (app, h, [first, second])
}

/// The undo depth after `events`, one frame each, then a frame to read the snapshot.
fn depth_after(
    h: &mut Headless,
    app: &mut crate::app::App<crate::side::MockSide>,
    events: Vec<Vec<Event>>,
) -> u32 {
    for e in events {
        let _ = h.frame(app, e);
    }
    let _ = h.frame(app, Vec::new());
    app.snapshot().history.undo_depth
}

/// A press (`true`) or release (`false`) of Z with `modifiers`, as one frame's events. egui marks a press of a key
/// already down as the system's repeat.
fn z(modifiers: Modifiers, pressed: bool) -> Vec<Event> {
    vec![Event::Key {
        key: Key::Z,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers,
    }]
}

/// A press and release of Z with `modifiers`, a frame each.
fn z_press(modifiers: Modifiers) -> Vec<Vec<Event>> {
    vec![z(modifiers, true), z(modifiers, false)]
}

/// Ctrl+Z (Cmd+Z on macOS) undoes from the contract's history, one step a press, in either keyboard mode (§G3;
/// R-409 G5; R-52): Ctrl, Command and Cmd each with Z; not Z alone, not with Shift or Alt, not another letter with
/// Ctrl, not the system's repeats of a held press, and not while the `?` overlay, which takes every key, is open.
#[test]
fn mock_keyboard_ctrl_z_undoes_from_the_contract() {
    for (key, modifiers, undoes) in [
        (Key::Z, Modifiers::CTRL, true),
        (Key::Z, Modifiers::COMMAND, true),
        (Key::Z, Modifiers::MAC_CMD, true),
        (Key::Z, NONE, false),
        (Key::Z, SHIFT, false),
        (Key::Z, Modifiers::CTRL | SHIFT, false),
        (Key::Z, Modifiers::CTRL | ALT, false),
        (Key::Y, Modifiers::CTRL, false),
    ] {
        assert_eq!(
            keymap::undoes(key, modifiers),
            undoes,
            "{key:?} {modifiers:?}"
        );
    }
    for modifiers in [Modifiers::CTRL, Modifiers::COMMAND, Modifiers::MAC_CMD] {
        let (mut app, mut h, [first, second]) = edited();
        // Neither a frame without the key, nor Z alone or with Shift or Alt, nor the key under the overlay undoes.
        let idle = depth_after(&mut h, &mut app, Vec::new());
        assert_eq!(idle, 2);
        rejects("a frame without Ctrl+Z that undid", || assert_eq!(idle, 1));
        let others = depth_after(
            &mut h,
            &mut app,
            [
                z_press(NONE),
                z_press(modifiers | SHIFT),
                z_press(modifiers | ALT),
            ]
            .concat(),
        );
        assert_eq!(others, 2, "{modifiers:?}: Z alone, Shift or Alt undid");
        press(&mut h, &mut app, Key::Questionmark, SHIFT);
        assert!(app.keyboard.shortcuts_open);
        let under = depth_after(&mut h, &mut app, z_press(modifiers));
        assert_eq!(under, 2, "{modifiers:?}: Ctrl+Z under the overlay undid");
        press(&mut h, &mut app, Key::Escape, NONE);
        assert!(!app.keyboard.shortcuts_open);
        // Held, with the system's repeats: one undo, the second edit's z₀ undone.
        let held = depth_after(
            &mut h,
            &mut app,
            vec![
                z(modifiers, true),
                z(modifiers, true),
                z(modifiers, true),
                z(modifiers, false),
            ],
        );
        assert_eq!(held, 1, "{modifiers:?}: a held Ctrl+Z, one undo");
        assert_eq!(app.snapshot().sim.plane.z0, second);
        // Pressed again: one undo more, z₀ back where it started, in navigation mode.
        let again = depth_after(&mut h, &mut app, z_press(modifiers));
        assert_eq!(again, 0, "{modifiers:?}: one Ctrl+Z, one undo");
        assert_eq!(app.snapshot().sim.plane.z0, first);
        assert_eq!(app.view.focus.mode, KeyMode::Navigation);
    }
    // In interaction mode on Slice centre's first slider, as in navigation mode.
    let (mut app, mut h, [_, second]) = edited();
    keys(
        &mut h,
        &mut app,
        &[
            (Key::Tab, NONE),
            (Key::Tab, NONE),
            (Key::Enter, NONE),
            (Key::ArrowDown, NONE),
            (Key::ArrowDown, NONE),
            (Key::Enter, NONE),
            (Key::Enter, NONE),
        ],
    );
    assert_eq!(app.view.focus.mode, KeyMode::Interaction);
    let depth = depth_after(&mut h, &mut app, z_press(Modifiers::CTRL));
    assert_eq!(depth, 1, "Ctrl+Z in interaction mode");
    assert_eq!(app.snapshot().sim.plane.z0, second);
    assert_eq!(app.view.focus.mode, KeyMode::Interaction);
}

// --- Held keys: delay, then repeat -----------------------------------------------------------------------------------

/// The repeats `due` gives, polled at each of `times`, after a press at 1000 ms.
fn repeats_at(times: &[u64]) -> Vec<u64> {
    let mut r = Repeat::default();
    r.press(Key::ArrowUp, NONE, 1000);
    times
        .iter()
        .map(|t| r.due(*t).map_or(0, |(_, _, n)| n))
        .collect()
}

#[test]
fn mock_keyboard_repeat_boundaries() {
    let t0 = 1000;
    let d = DELAY_MS;
    let i = INTERVAL_MS;
    let got = repeats_at(&[
        t0,
        t0 + d - 1,
        t0 + d,
        t0 + d + i - 1,
        t0 + d + i,
        t0 + d + 4 * i,
    ]);
    assert_eq!(got, [0, 0, 1, 0, 1, 3]);
    // A clock read before the press gives nothing.
    assert_eq!(repeats_at(&[0]), [0]);
    let mut r = Repeat::default();
    assert_eq!(r.due(5000), None);
    // Nothing new is no repeat at all, not a repeat of none.
    r.press(Key::ArrowUp, NONE, t0);
    assert_eq!(r.due(t0 + d - 1), None);
    assert_eq!(r.due(t0 + d), Some((Key::ArrowUp, NONE, 1)));
    assert_eq!(r.due(t0 + d), None);
    let mut r = Repeat::default();
    assert_eq!(r.next_due_ms(), None);
    r.press(Key::ArrowUp, SHIFT, t0);
    assert!(r.holds(Key::ArrowUp) && !r.holds(Key::ArrowDown));
    assert_eq!(r.next_due_ms(), Some(t0 + d));
    assert_eq!(r.due(t0 + d), Some((Key::ArrowUp, SHIFT, 1)));
    assert_eq!(r.next_due_ms(), Some(t0 + d + i));
    // Releasing another key keeps it; releasing it stops it.
    r.release(Key::ArrowDown);
    assert!(r.holds(Key::ArrowUp));
    r.release(Key::ArrowUp);
    assert_eq!(r.due(t0 + 10 * d), None);
    assert_eq!(repeat::millis(0.125), 125);
    assert_eq!(repeat::millis(0.5004), 500);
    assert_eq!(repeat::millis(0.5006), 501);
    // The proposal (REQ-GUI-146).
    assert_eq!((DELAY_MS, INTERVAL_MS), (500, 40));
    rejects("a repeat before the delay", || {
        assert_eq!(repeats_at(&[t0 + d - 1]), [1])
    });
}

/// A held ↑ on the zoom value: one step at once, the next at the delay, then one each interval; the system's own
/// repeats are ignored, and the release stops it. Held Enter acts once.
fn held_counts(step_ms: u64, frames: usize) -> Vec<usize> {
    let (mut app, mut h) = zoom_app();
    h.set_frame_step(step_ms as f64 / 1000.0);
    let down = |repeat| Event::Key {
        key: Key::ArrowUp,
        physical_key: None,
        pressed: true,
        repeat,
        modifiers: NONE,
    };
    let mut counts = Vec::new();
    let _ = h.frame(&mut app, vec![down(false)]);
    counts.push(app.keyboard.adjusted().len());
    for _ in 0..frames {
        let _ = h.frame(&mut app, vec![down(true)]);
        counts.push(app.keyboard.adjusted().len());
    }
    let _ = h.frame(
        &mut app,
        vec![Event::Key {
            key: Key::ArrowUp,
            physical_key: None,
            pressed: false,
            repeat: false,
            modifiers: NONE,
        }],
    );
    counts.push(app.keyboard.adjusted().len());
    for _ in 0..30 {
        let _ = h.frame(&mut app, Vec::new());
        counts.push(app.keyboard.adjusted().len());
    }
    counts
}

#[test]
fn mock_keyboard_held_key_delays_then_repeats() {
    // Frames 20 ms apart: the press at 0, repeats at 500, 540, 580 … ms.
    let counts = held_counts(20, 30);
    let mut want = vec![0; counts.len()];
    want[0] = 1;
    for (frame, n) in want.iter_mut().enumerate().take(31).skip(1) {
        let t = frame as u64 * 20;
        if t >= DELAY_MS && (t - DELAY_MS).is_multiple_of(INTERVAL_MS) {
            *n = 1;
        }
    }
    assert_eq!(counts, want);
    rejects("the system's repeats counted", || assert_eq!(counts[1], 1));
    // Held Enter acts once: from Manifold view it enters Chart and goes no deeper.
    let mut app = mock_app();
    let mut h = headless();
    keys(&mut h, &mut app, &[(Key::Tab, NONE), (Key::Tab, NONE)]);
    h.set_frame_step(0.1);
    let enter = Event::Key {
        key: Key::Enter,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: NONE,
    };
    let _ = h.frame(&mut app, vec![enter]);
    for _ in 0..20 {
        let _ = h.frame(&mut app, Vec::new());
    }
    assert_eq!(focus(&app), ["manifold_view", "chart"]);
}

/// A held Tab repeats too, moving on through the big scopes.
#[test]
fn mock_keyboard_held_tab_repeats() {
    let mut app = mock_app();
    let mut h = headless();
    h.set_frame_step(DELAY_MS as f64 / 1000.0);
    let tab = Event::Key {
        key: Key::Tab,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: NONE,
    };
    let _ = h.frame(&mut app, vec![tab]);
    assert_eq!(focus(&app), ["top_bar"]);
    let _ = h.frame(&mut app, Vec::new());
    assert_eq!(focus(&app), ["manifold_view"]);
    rejects("a Tab that did not repeat", || {
        assert_eq!(focus(&app), ["top_bar"])
    });
}

// --- `?`: the shortcuts, over everything -----------------------------------------------------------------------------

fn check_overlay(texts: &[String]) {
    for name in [TITLE, CLOSE_HINT] {
        assert!(texts.iter().any(|t| t == name), "no `{name}` in {texts:?}");
    }
    for (key, action) in SHORTCUTS {
        assert!(texts.iter().any(|t| t == key), "no key `{key}`");
        assert!(texts.iter().any(|t| t == action), "no action `{action}`");
    }
}

#[test]
fn mock_keyboard_shortcuts_over_everything_closed_by_esc() {
    let mut app = mock_app();
    let mut h = headless();
    keys(&mut h, &mut app, &[(Key::Tab, NONE), (Key::Tab, NONE)]);
    press(&mut h, &mut app, Key::Questionmark, SHIFT);
    assert!(app.keyboard.shortcuts_open);
    let texts = frame_texts(&mut h, &mut app);
    check_overlay(&texts);
    // Over everything: the topmost layer at the window's centre is the overlay's.
    let centre = h.screen().center();
    let top = h.ctx.layer_id_at(centre).expect("a layer at the centre");
    assert_eq!(top.order, egui::Order::Tooltip);
    // While it is open it takes the keys: Tab moves nothing.
    press(&mut h, &mut app, Key::Tab, NONE);
    assert_eq!(focus(&app), ["manifold_view"]);
    press(&mut h, &mut app, Key::Escape, NONE);
    assert!(!app.keyboard.shortcuts_open);
    // Esc closed the overlay and left the focus where it was.
    assert_eq!(focus(&app), ["manifold_view"]);
    let texts = frame_texts(&mut h, &mut app);
    assert!(!texts.iter().any(|t| t == CLOSE_HINT));
    // `?` closes it as well.
    press(&mut h, &mut app, Key::Questionmark, SHIFT);
    press(&mut h, &mut app, Key::Questionmark, SHIFT);
    assert!(!app.keyboard.shortcuts_open);
    rejects("an overlay without its rows", || check_overlay(&texts));
}

/// A frame of a bare context showing a button and a text field, focusing `focus` (`"button"` or `"text"`) once.
fn bare_frame(ctx: &egui::Context, raw: egui::RawInput, focus: Option<&str>) {
    let mut text = String::new();
    let mut output = ctx.run_ui(raw, |ui| {
        let button = ui.button("button");
        let field = ui.text_edit_singleline(&mut text);
        match focus {
            Some("button") => button.request_focus(),
            Some("text") => field.request_focus(),
            _ => {}
        }
    });
    output.textures_delta.clear();
}

fn key_raw(key: Key, pressed: bool) -> egui::RawInput {
    egui::RawInput {
        events: vec![Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: NONE,
        }],
        ..Default::default()
    }
}

/// The layer stands aside only for a text field: a focused button takes no key from it, and loses egui's focus.
#[test]
fn mock_keyboard_steps_aside_only_for_text() {
    let ctx = egui::Context::default();
    let mut keyboard = crate::keyboard::Keyboard::new();
    bare_frame(&ctx, egui::RawInput::default(), Some("button"));
    bare_frame(&ctx, egui::RawInput::default(), None);
    assert!(ctx.memory(|m| m.focused().is_some()) && !ctx.text_edit_focused());
    let mut raw = key_raw(Key::Tab, true);
    keyboard.take_keys(&ctx, &mut raw);
    let button_kept = raw.events.clone();
    assert!(button_kept.is_empty(), "a focused button had the Tab");
    assert_eq!(ctx.memory(|m| m.focused()), None);
    let mut raw = key_raw(Key::Tab, false);
    keyboard.take_keys(&ctx, &mut raw);
    bare_frame(&ctx, egui::RawInput::default(), Some("text"));
    bare_frame(&ctx, egui::RawInput::default(), None);
    assert!(ctx.text_edit_focused());
    let mut raw = key_raw(Key::Tab, true);
    keyboard.take_keys(&ctx, &mut raw);
    assert_eq!(raw.events.len(), 1, "the Tab was taken from a text field");
    rejects("a Tab left to a focused button", || {
        assert_eq!(button_kept.len(), 1)
    });
}

/// A key's release goes to whoever saw its press: one egui saw (a text field had the keyboard) is egui's, though the
/// field has lost the focus; one the layer took is the layer's, though a field has the focus now.
#[test]
fn mock_keyboard_release_goes_to_the_press_owner() {
    let ctx = egui::Context::default();
    let mut keyboard = crate::keyboard::Keyboard::new();
    bare_frame(&ctx, egui::RawInput::default(), Some("text"));
    bare_frame(&ctx, egui::RawInput::default(), None);
    let mut raw = key_raw(Key::Tab, true);
    keyboard.take_keys(&ctx, &mut raw);
    assert_eq!(raw.events.len(), 1);
    bare_frame(&ctx, raw, None);
    assert!(ctx.input(|i| i.key_down(Key::Tab)));
    // The field loses the focus (egui's Tab may already have moved it on).
    if let Some(id) = ctx.memory(|m| m.focused()) {
        ctx.memory_mut(|m| m.surrender_focus(id));
    }
    assert!(!ctx.text_edit_focused());
    let mut raw = key_raw(Key::Tab, false);
    keyboard.take_keys(&ctx, &mut raw);
    let egui_release = raw.events.clone();
    bare_frame(&ctx, raw, None);
    assert_eq!(egui_release.len(), 1, "the layer took egui's release");
    assert!(
        !ctx.input(|i| i.key_down(Key::Tab)),
        "egui thinks Tab is still down"
    );
    // The layer's press, nothing focused, then a field takes the focus: the release is still the layer's.
    if let Some(id) = ctx.memory(|m| m.focused()) {
        ctx.memory_mut(|m| m.surrender_focus(id));
    }
    let mut raw = key_raw(Key::ArrowDown, true);
    keyboard.take_keys(&ctx, &mut raw);
    assert!(raw.events.is_empty());
    bare_frame(&ctx, egui::RawInput::default(), Some("text"));
    bare_frame(&ctx, egui::RawInput::default(), None);
    let mut raw = key_raw(Key::ArrowDown, false);
    keyboard.take_keys(&ctx, &mut raw);
    let layer_release = raw.events.clone();
    assert!(layer_release.is_empty(), "egui had the layer's release");
    // A system repeat goes with its press: egui's while the field has the keyboard.
    let mut raw = key_raw(Key::Tab, true);
    if let Event::Key { repeat, .. } = &mut raw.events[0] {
        *repeat = true;
    }
    keyboard.take_keys(&ctx, &mut raw);
    assert_eq!(raw.events.len(), 1);
    // Two of the layer's keys down, nothing focused: releasing one leaves the other's release the layer's.
    if let Some(id) = ctx.memory(|m| m.focused()) {
        ctx.memory_mut(|m| m.surrender_focus(id));
    }
    for key in [Key::ArrowUp, Key::Enter] {
        let mut raw = key_raw(key, true);
        keyboard.take_keys(&ctx, &mut raw);
    }
    let mut raw = key_raw(Key::ArrowUp, false);
    raw.events.extend(key_raw(Key::Enter, false).events);
    keyboard.take_keys(&ctx, &mut raw);
    assert!(
        raw.events.is_empty(),
        "a release of the layer's left to egui: {:?}",
        raw.events
    );
    rejects("the layer's release left to egui", || {
        assert_eq!(layer_release.len(), 1)
    });
}

/// The focus after a Tab held for two seconds, frames 0.1 s apart, with `mid` played after the press.
fn tab_held_through(mid: Vec<Vec<Event>>) -> Vec<String> {
    let mut app = mock_app();
    let mut h = headless();
    h.set_frame_step(0.1);
    let key = |key, pressed| Event::Key {
        key,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: NONE,
    };
    let _ = h.frame(&mut app, vec![key(Key::Tab, true)]);
    for events in mid {
        let _ = h.frame(&mut app, events);
    }
    for _ in 0..20 {
        let _ = h.frame(&mut app, Vec::new());
    }
    focus(&app).iter().map(|s| (*s).to_owned()).collect()
}

fn key_event(key: Key, pressed: bool) -> Event {
    Event::Key {
        key,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: NONE,
    }
}

/// A held key stops repeating when the layer is hidden (F3) and when the window loses the focus, whose release
/// never comes.
#[test]
fn mock_keyboard_held_key_dropped_when_hidden_or_unfocused() {
    let only_top_bar = |path: &[String]| assert_eq!(path, ["top_bar"]);
    // Hidden: F3, the release while hidden, F3 again.
    let hidden = tab_held_through(vec![
        vec![key_event(Key::F3, true)],
        vec![key_event(Key::F3, false)],
        vec![key_event(Key::Tab, false)],
        vec![key_event(Key::F3, true)],
        vec![key_event(Key::F3, false)],
    ]);
    only_top_bar(&hidden);
    // Hidden with the key still held, released only after F3 shows the layer again.
    let held = tab_held_through(vec![
        vec![key_event(Key::F3, true)],
        vec![key_event(Key::F3, false)],
        vec![key_event(Key::F3, true)],
        vec![key_event(Key::F3, false)],
    ]);
    only_top_bar(&held);
    // The window loses the focus: no release comes.
    let unfocused = tab_held_through(vec![vec![Event::WindowFocused(false)]]);
    only_top_bar(&unfocused);
    // The press and the loss in one frame.
    let mut app = mock_app();
    let mut h = headless();
    h.set_frame_step(0.1);
    let _ = h.frame(
        &mut app,
        vec![key_event(Key::Tab, true), Event::WindowFocused(false)],
    );
    for _ in 0..20 {
        let _ = h.frame(&mut app, Vec::new());
    }
    assert_eq!(focus(&app), ["top_bar"]);
    // Control: held through nothing, the Tab repeats on.
    let repeating = tab_held_through(Vec::new());
    rejects("a held Tab that repeats", || only_top_bar(&repeating));
}

/// A frame the hidden layer does not run asks for no adjustment: the shown frame's, an arrow held on a value, is not
/// reported again once F3 hides the layer.
#[test]
fn mock_keyboard_hidden_layer_reports_no_adjustment() {
    let (mut app, mut h) = zoom_app();
    let _ = h.frame(&mut app, vec![key_event(Key::ArrowUp, true)]);
    let shown = app.keyboard.adjusted().len();
    assert_eq!(shown, 1);
    let check = |n: usize| assert_eq!(n, 0, "{n} adjustments reported with the layer hidden");
    let _ = h.frame(&mut app, vec![key_event(Key::F3, true)]);
    assert!(!app.shown);
    check(app.keyboard.adjusted().len());
    let _ = h.frame(&mut app, vec![key_event(Key::F3, false)]);
    check(app.keyboard.adjusted().len());
    rejects("the shown frame's adjustment", || check(shown));
}

// --- The `?` overlay takes the pointer --------------------------------------------------------------------------

/// While the overlay is open no click reaches beneath: a click outside its frame, on Stain or on the footer, closes
/// it and does nothing else; a click inside it changes nothing.
#[test]
fn mock_keyboard_overlay_blocks_clicks() {
    let mut app = mock_app();
    let mut h = headless();
    let footer = crate::capture::footer_point(Layout::new(h.screen(), PIXELS_PER_POINT).footer);
    let click_at = |h: &mut Headless, app: &mut crate::app::App<_>, pos| {
        for events in crate::capture::click(pos) {
            let _ = h.frame(app, events);
        }
    };
    press(&mut h, &mut app, Key::Questionmark, SHIFT);
    click(&mut h, &mut app, "Stain");
    let after_stain = (app.view.mode, app.keyboard.shortcuts_open);
    assert_eq!(after_stain, (Mode::Explore, false));
    press(&mut h, &mut app, Key::Questionmark, SHIFT);
    click_at(&mut h, &mut app, footer);
    assert_eq!(
        (app.console_open, app.keyboard.shortcuts_open),
        (false, false)
    );
    press(&mut h, &mut app, Key::Questionmark, SHIFT);
    let centre = h.screen().center();
    click_at(&mut h, &mut app, centre);
    assert!(
        app.keyboard.shortcuts_open,
        "a click on the overlay closed it"
    );
    // Esc still closes it, and then the clicks reach their controls again.
    press(&mut h, &mut app, Key::Escape, NONE);
    assert!(!app.keyboard.shortcuts_open);
    click_at(&mut h, &mut app, footer);
    assert!(
        app.console_open,
        "the footer took no click after the overlay closed"
    );
    click(&mut h, &mut app, "Stain");
    let unblocked = (app.view.mode, app.keyboard.shortcuts_open);
    rejects("a click that reached Stain", || {
        assert_eq!(unblocked, (Mode::Explore, false))
    });
}

/// A pointer press under the open overlay with its frame not yet drawn closes it; a release whose press the overlay
/// did not swallow is egui's.
#[test]
fn mock_keyboard_overlay_pointer_edges() {
    let ctx = egui::Context::default();
    let mut keyboard = crate::keyboard::Keyboard::new();
    let button = |pressed| Event::PointerButton {
        pos: egui::pos2(10.0, 10.0),
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: NONE,
    };
    // Closed: the pointer is egui's.
    let mut raw = egui::RawInput {
        events: vec![button(true), button(false)],
        ..Default::default()
    };
    keyboard.take_keys(&ctx, &mut raw);
    assert_eq!(raw.events.len(), 2);
    keyboard.shortcuts_open = true;
    // A release with no swallowed press is egui's; a press is swallowed, and with no frame drawn it is outside.
    let mut raw = egui::RawInput {
        events: vec![button(false), button(true)],
        ..Default::default()
    };
    keyboard.take_keys(&ctx, &mut raw);
    assert_eq!(raw.events, vec![button(false)]);
    assert!(!keyboard.shortcuts_open);
    // Its release follows it, though the overlay has closed.
    let mut raw = egui::RawInput {
        events: vec![button(false)],
        ..Default::default()
    };
    keyboard.take_keys(&ctx, &mut raw);
    let swallowed = raw.events.clone();
    assert!(swallowed.is_empty());
    // A press inside the drawn frame keeps it open.
    keyboard.shortcuts_open = true;
    keyboard.overlay_drawn(egui::Rect::from_min_max(
        egui::pos2(0.0, 0.0),
        egui::pos2(20.0, 20.0),
    ));
    let mut raw = egui::RawInput {
        events: vec![button(true)],
        ..Default::default()
    };
    keyboard.take_keys(&ctx, &mut raw);
    assert!(keyboard.shortcuts_open && raw.events.is_empty());
    rejects("a swallowed release passed on", || {
        assert_eq!(swallowed.len(), 1)
    });
}

/// A screen adds its own rows to the `?` overlay through its tree's registration; F3 is among the global rows.
#[test]
fn mock_keyboard_screen_adds_shortcut_rows() {
    let shown_rows = |register: bool| {
        let mut app = mock_app();
        if register {
            app.keyboard
                .tree_mut(Mode::Explore)
                .register_shortcut("+ / −", "zoom in / out");
        }
        let mut h = headless();
        press(&mut h, &mut app, Key::Questionmark, SHIFT);
        frame_texts(&mut h, &mut app)
    };
    let check = |texts: &[String]| {
        for name in ["+ / −", "zoom in / out", "F3", "hide / show the egui layer"] {
            assert!(texts.iter().any(|t| t == name), "no `{name}`");
        }
    };
    check(&shown_rows(true));
    let mut tree = ScopeTree::new();
    assert!(tree.shortcuts().is_empty());
    tree.register_shortcut("a", "b");
    assert_eq!(tree.shortcuts(), [("a", "b")]);
    let without = shown_rows(false);
    rejects("a row no screen registered", || check(&without));
}

/// Help's "Keys (?)" is enabled and opens the overlay (RQ-250).
#[test]
fn mock_keyboard_help_keys_opens_shortcuts() {
    let mut app = mock_app();
    let mut h = headless();
    click(&mut h, &mut app, "Help");
    click(&mut h, &mut app, KEYS_ENTRY);
    assert!(app.keyboard.shortcuts_open);
    check_overlay(&frame_texts(&mut h, &mut app));
    press(&mut h, &mut app, Key::Escape, NONE);
    assert!(!app.keyboard.shortcuts_open);
    rejects("a closed overlay", || assert!(app.keyboard.shortcuts_open));
}

/// With the layer hidden (F3), the keyboard takes no key.
#[test]
fn mock_keyboard_hidden_layer_takes_no_key() {
    let mut app = mock_app();
    let mut h = headless();
    press(&mut h, &mut app, Key::F3, NONE);
    assert!(!app.shown);
    press(&mut h, &mut app, Key::Tab, NONE);
    assert!(focus(&app).is_empty());
    press(&mut h, &mut app, Key::F3, NONE);
    press(&mut h, &mut app, Key::Tab, NONE);
    assert_eq!(focus(&app), ["top_bar"]);
    rejects("a key taken while hidden", || {
        assert!(focus(&app).is_empty())
    });
}

// --- The registration each later screen uses -------------------------------------------------------------------------

/// A focus on `path`, in navigation mode.
fn at(path: &[&str]) -> Focus {
    Focus {
        path: path.iter().map(|s| (*s).to_owned()).collect(),
        mode: KeyMode::Navigation,
    }
}

#[test]
fn mock_keyboard_registration() {
    let mut tree = ScopeTree::new();
    let mut path = at(&[]);
    // An empty tree: nothing to move to.
    assert_eq!(tree.navigate(&mut path, Command::Next, 1.0), Outcome::None);
    assert_eq!(
        tree.navigate(&mut path, Command::Previous, 1.0),
        Outcome::None
    );
    assert_eq!(tree.navigate(&mut path, Command::Enter, 1.0), Outcome::None);
    assert_eq!(tree.navigate(&mut path, Command::Back, 1.0), Outcome::None);
    assert_eq!(
        tree.navigate(&mut path, Command::Arrow(Direction::Down), 1.0),
        Outcome::None
    );
    tree.register(None, Scope::group("a", "A"));
    tree.register(Some("a"), Scope::control("a1", "A1"));
    tree.register(None, Scope::group("b", "B").ring_outside());
    // A later screen's big scope joins the Tab order at the end.
    tree.register(None, Scope::group("later", "Later"));
    assert_eq!(tree.children(None), ["a", "b", "later"]);
    assert_eq!(tree.children(Some("a")), ["a1"]);
    assert_eq!(tree.children(Some("nowhere")), Vec::<&str>::new());
    assert_eq!(
        tree.get("b").map(|s| s.ring),
        Some(crate::keyboard::scopes::Ring::Outside)
    );
    let mut path = at(&["a"]);
    assert_eq!(
        tree.navigate(&mut path, Command::Enter, 1.0),
        Outcome::Moved
    );
    assert_eq!(
        tree.navigate(&mut path, Command::Enter, 1.0),
        Outcome::Activate("a1")
    );
    // Enter on a group with nothing under it does nothing.
    let mut path = at(&["b"]);
    assert_eq!(tree.navigate(&mut path, Command::Enter, 1.0), Outcome::None);
    assert_eq!(
        tree.navigate(&mut path, Command::Shortcuts, 1.0),
        Outcome::None
    );
    // A path the tree does not hold is cut back to its valid part.
    assert_eq!(tree.valid_prefix(&["a".into(), "a1".into()]), 2);
    assert_eq!(tree.valid_prefix(&["a".into(), "b".into()]), 1);
    assert_eq!(tree.valid_prefix(&["a1".into()]), 0);
    assert_eq!(tree.valid_prefix(&["x".into()]), 0);
    let mut stale = Focus {
        path: vec!["a".to_owned(), "zz".to_owned()],
        mode: KeyMode::Interaction,
    };
    assert_eq!(
        tree.navigate(&mut stale, Command::Back, 1.0),
        Outcome::Moved
    );
    assert!(stale.path.is_empty());
    assert_eq!(
        stale.mode,
        KeyMode::Navigation,
        "a path cut back is in navigation mode"
    );
    assert_eq!(tree.labels(&["a".into(), "a1".into()]), ["A", "A1"]);
    // Parents and paths; the menus.
    assert_eq!(tree.parent("a1"), Some("a"));
    assert_eq!(tree.parent("a"), None);
    assert_eq!(tree.parent("zz"), None);
    assert_eq!(tree.path_to("a1"), ["a", "a1"]);
    assert_eq!(tree.path_to("b"), ["b"]);
    assert_eq!(tree.path_to("zz"), Vec::<String>::new());
    assert!(tree.menus().is_empty());
    tree.register(Some("a"), Scope::menu("m", "M"));
    tree.register(Some("m"), Scope::disabled("m1", "M1"));
    assert_eq!(tree.menus(), ["m"]);
    let (menu, disabled) = (*tree.get("m").unwrap(), *tree.get("m1").unwrap());
    assert!(menu.menu && !menu.activates && !disabled.activates && !disabled.menu);
    assert!(!tree.get("a1").unwrap().menu);
    assert_eq!(tree.path_to("m1"), ["a", "m", "m1"]);
    // Enter on a big scope that is a control acts, the focus kept on it: no menu is open to close.
    let mut keyboard = crate::keyboard::Keyboard::new();
    keyboard
        .tree_mut(Mode::Explore)
        .register(None, Scope::control("big_control", "Big"));
    let mut big = at(&["big_control"]);
    let ctx = egui::Context::default();
    // A key first turns keyboard navigation on, so the Enter acts rather than only showing the ring (R-464 M2).
    let mut raw = egui::RawInput {
        events: [UNBOUND, Key::Enter]
            .map(|k| crate::capture::key(k, NONE)[0][0].clone())
            .to_vec(),
        ..Default::default()
    };
    keyboard.take_keys(&ctx, &mut raw);
    let activated = keyboard.run(&ctx, Mode::Explore, &mut big, 0.0);
    assert_eq!(activated, ["big_control"]);
    assert_eq!(big.path, ["big_control"]);
    let duplicate = std::panic::catch_unwind(|| {
        let mut t = ScopeTree::new();
        t.register(None, Scope::group("a", "A"));
        t.register(None, Scope::group("a", "A again"));
    });
    assert!(duplicate.is_err(), "a duplicate id was registered");
    let orphan = std::panic::catch_unwind(|| {
        let mut t = ScopeTree::new();
        t.register(Some("none"), Scope::group("a", "A"));
    });
    assert!(orphan.is_err(), "a scope registered under no parent");
    rejects("a later scope ahead of the others", || {
        assert_eq!(tree.children(None), ["later", "a", "b"])
    });
}

/// The focus lives in `ViewUI`: the app starts with none.
#[test]
fn mock_keyboard_focus_in_view_ui() {
    let app = mock_app();
    assert_eq!(app.view.focus, at(&[]));
    assert_eq!(app.view.focus.mode, KeyMode::Navigation);
    assert_eq!(crate::app::initial_view().focus.path.len(), 0);
    rejects("a focus at start", || assert_eq!(focus(&app), ["top_bar"]));
}

// --- Before and after moving focus: only the ring and the breadcrumb change (REQ-GUI-098) ----------------------------

pub(super) fn canvas() -> Arc<MockCanvas> {
    Arc::new(MockCanvas::new().expect("a GPU adapter for the mock's canvas"))
}

pub(super) fn pixel(shot: &Shot, x: usize, y: usize) -> [u8; 4] {
    let i = (y * shot.size[0] as usize + x) * 4;
    shot.rgba[i..i + 4].try_into().unwrap()
}

/// A rect in points as whole pixels, grown by `grow` pixels: `[x0, y0, x1, y1)`.
fn px(r: egui::Rect, grow: f32) -> [f32; 4] {
    let p = PIXELS_PER_POINT;
    [
        r.min.x * p - grow,
        r.min.y * p - grow,
        r.max.x * p + grow,
        r.max.y * p + grow,
    ]
}

fn within(r: [f32; 4], x: usize, y: usize) -> bool {
    let (x, y) = (x as f32 + 0.5, y as f32 + 0.5);
    r[0] <= x && x < r[2] && r[1] <= y && y < r[3]
}

/// The ring's band on `rect`, drawn inside it: within the rect (and its anti-aliasing) and outside its inside less
/// the ring's width.
fn in_ring(rect: egui::Rect, x: usize, y: usize) -> bool {
    let outer = px(rect, 2.0);
    let inner = px(rect, -(RING_WIDTH * PIXELS_PER_POINT + 2.0));
    within(outer, x, y) && !within(inner, x, y)
}

/// The breadcrumb's names' rects, grown for anti-aliasing.
fn crumb_rects(names: &[Name]) -> Vec<[f32; 4]> {
    names
        .iter()
        .filter(|n| n.name == GLYPH || n.name.starts_with("Manifold view"))
        .filter_map(|n| n.rect)
        .map(|r| {
            [
                r[0] as f32 - 2.0,
                r[1] as f32 - 2.0,
                r[2] as f32 + 2.0,
                r[3] as f32 + 2.0,
            ]
        })
        .collect()
}

/// Every pixel that differs between `a` and `b` lies on one of `rings`' bands or on a breadcrumb; returns how many
/// differ on each ring.
pub(super) fn check_only_ring_and_breadcrumb(
    a: &Shot,
    b: &Shot,
    rings: &[egui::Rect],
) -> Vec<usize> {
    let mut crumbs = crumb_rects(&a.names);
    crumbs.extend(crumb_rects(&b.names));
    let mut on_ring = vec![0; rings.len()];
    let [w, h] = SIZE.map(|v| v as usize);
    for y in 0..h {
        for x in 0..w {
            if pixel(a, x, y) == pixel(b, x, y) {
                continue;
            }
            let mut ok = crumbs.iter().any(|r| within(*r, x, y));
            for (i, ring) in rings.iter().enumerate() {
                if in_ring(*ring, x, y) {
                    on_ring[i] += 1;
                    ok = true;
                }
            }
            assert!(ok, "({x}, {y}) differs off the ring and the breadcrumb");
        }
    }
    on_ring
}

#[test]
fn mock_keyboard_focus_moves_only_ring_and_breadcrumb() {
    let canvas = canvas();
    let layout = Layout::new(
        Headless::new(SIZE, PIXELS_PER_POINT).screen(),
        PIXELS_PER_POINT,
    );
    let navigate = crate::explore::manifold_sections(layout.manifold_view)[1];
    let before = shoot(canvas.clone(), &[Step::Tab, Step::Tab]);
    let after = shoot(
        canvas.clone(),
        &[Step::Tab, Step::Tab, Step::Enter, Step::ArrowDown],
    );
    let names = |s: &Shot| s.names.iter().map(|n| n.name.clone()).collect::<Vec<_>>();
    assert!(names(&before).contains(&"Manifold view".to_owned()));
    assert!(names(&after).contains(&"Manifold view › Navigate".to_owned()));
    let on_ring =
        check_only_ring_and_breadcrumb(&before, &after, &[layout.manifold_view, navigate]);
    assert!(
        on_ring.iter().all(|n| *n > 0),
        "a ring did not change: {on_ring:?}"
    );
    // No focus at all, as the shell's captures are, against the figure focused: the figure's pixels never change, its
    // ring drawn outside it.
    let none = shoot(canvas.clone(), &[]);
    let figure = shoot(canvas.clone(), &[Step::Tab, Step::Tab, Step::Tab]);
    let f = px(layout.figure, 0.0);
    for y in f[1] as usize..f[3] as usize {
        for x in f[0] as usize..f[2] as usize {
            assert_eq!(
                pixel(&none, x, y),
                pixel(&figure, x, y),
                "the ring covers the figure at ({x}, {y})"
            );
        }
    }
    let shortcuts = shoot(canvas, &[Step::Tab, Step::Tab, Step::Shortcuts]);
    rejects("the shortcuts overlay, which changes more", || {
        check_only_ring_and_breadcrumb(&before, &shortcuts, &[layout.manifold_view]);
    });
}

/// The capture mode's steps, the keyboard's among them, read from their names; an unknown name is refused, naming
/// the list.
fn check_steps_named(names: &[(&str, Step)]) {
    for (name, step) in names {
        assert_eq!(Step::parse(name), Ok(*step), "the step `{name}`");
    }
}

#[test]
fn mock_keyboard_capture_steps() {
    check_steps_named(&STEPS);
    let names: Vec<&str> = STEPS.iter().map(|(n, _)| *n).collect();
    assert_eq!(
        names,
        [
            "state_map",
            "quad_overlay_off",
            "f3",
            "raise_warning",
            "raise_error",
            "click_footer",
            "tab",
            "shift_tab",
            "enter",
            "escape",
            "arrow_up",
            "arrow_down",
            "arrow_left",
            "arrow_right",
            "shortcuts",
            "shift_arrow_up",
            "shift_arrow_right",
            "lock",
            "hover",
            "alt_1",
            "space",
            "scrub_10",
            "scrub_25",
            "scrubbing_10",
            "click_node",
            "compass_case_slice",
            "compass_case_tilt_0",
            "compass_case_tilt_rect",
            "compass_case_tilt_hex",
            "compass_case_third_axis",
            "compass_case_badge",
            "decoder",
            "pipeline_wgsl",
            "edit_wgsl",
            "remove_brightness",
            "select_wire",
            "open_palette",
            "select_maps",
            "comment",
            "reroute",
            "collapse",
            "copy_paste",
            "node_menu",
            "run_quality_high",
            "run_edit_e",
            "tier_low",
            "tier_high",
            "unresolved",
            "export",
            "present",
            "refine_off",
            "run_on_gpu",
            "run_low_addons",
            "listen",
            "listen_controls",
            "listen_readout",
            "listen_voices",
            "listen_hold",
            "listen_eight",
            "listen_burrau",
            "inspector_pane1",
            "inspector_fit_large",
            "inspector_fit_small",
            "inspector_pane2_bodies",
            "inspector_pane2_sphere",
            "inspector_ghost_stage1",
            "inspector_ghost_stage2",
            "inspector_ghost_stage3",
            "inspector_ghost_stage4",
            "inspector_pane3",
            "inspector_readouts",
            "inspector_measurements",
            "inspector_scalar_readout",
            "inspector_placement",
            "inspector_precision",
            "constructor_upper",
            "constructor_lower",
            "constructor_equator"
        ]
    );
    let err = Step::parse("zoom").expect_err("an unknown step");
    assert!(
        err.contains("no step `zoom`") && err.contains("shift_tab, enter"),
        "{err}"
    );
    assert_eq!(
        Step::parse_list("tab,tab,enter"),
        Ok(vec![Step::Tab, Step::Tab, Step::Enter])
    );
    rejects("a step under another's name", || {
        check_steps_named(&[("tab", Step::ShiftTab)])
    });
}

// --- What the frame loop and the layout rely on ----------------------------------------------------------------------

/// The repaint the app asks for while a key is held: the held key's next repeat, `delay` seconds after the frame.
fn check_repaint(delays: &[f64], want: &[f64]) {
    assert_eq!(delays.len(), want.len());
    for (got, want) in delays.iter().zip(want) {
        assert!(
            (got - want).abs() < 1e-6,
            "repaint after {got} s, not {want} s"
        );
    }
}

#[test]
fn mock_keyboard_held_key_asks_for_its_repeat() {
    let mut app = mock_app();
    let mut h = headless();
    // Ten frames first, so the press falls at 1.25 s of input time.
    for _ in 0..10 {
        let _ = h.frame(&mut app, Vec::new());
    }
    let down = Event::Key {
        key: Key::ArrowDown,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: NONE,
    };
    let delay = |output: &egui::FullOutput| {
        output.viewport_output[&egui::ViewportId::ROOT]
            .repaint_delay
            .as_secs_f64()
    };
    let pressed = h.frame(&mut app, vec![down]);
    let held = h.frame(&mut app, Vec::new());
    let delays = [delay(&pressed), delay(&held)];
    // The repeat falls due at 1.75 s: 0.5 s after the press, 0.375 s after the next frame, less the 1/60 s egui takes
    // off each repaint delay for the frame's own time.
    let frame = 1.0 / 60.0;
    check_repaint(&delays, &[0.5 - frame, 0.375 - frame]);
    assert_eq!(app.keyboard.next_repeat_s(), Some(1.75));
    rejects("a repaint at the press's time", || {
        check_repaint(&delays, &[0.0, 0.0])
    });
}

/// eframe's hook before each pass hands the raw input to the keyboard, which takes its keys out of it.
#[test]
fn mock_keyboard_eframe_hook_takes_the_keys() {
    let mut app = mock_app();
    let h = headless();
    let tab = Event::Key {
        key: Key::Tab,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: NONE,
    };
    let mut raw = egui::RawInput {
        events: vec![tab.clone(), Event::Text("a".into())],
        ..Default::default()
    };
    <crate::app::App<_> as eframe::App>::raw_input_hook(&mut app, &h.ctx, &mut raw);
    assert_eq!(raw.events, vec![Event::Text("a".into())]);
    rejects("the Tab left to egui", || {
        assert_eq!(raw.events, vec![tab.clone(), Event::Text("a".into())])
    });
}

/// The Manifold view's four sections: the panel inside a 12-point margin, below a 28-point title, each section as
/// tall as its rows (5, 7, 9, 7: Tilt's last the tilt map), 6-point gaps between; a row is 22 points where the panel has room, and the panel's
/// share where it has not.
#[test]
fn mock_keyboard_manifold_sections() {
    let panel = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(360.0, 1000.0));
    let got = crate::explore::manifold_sections(panel);
    let want = [
        (40.0, 132.0),
        (178.0, 154.0),
        (338.0, 198.0),
        (542.0, 154.0),
    ]
    .map(|(y, h)| egui::Rect::from_min_size(egui::pos2(12.0, y), egui::vec2(336.0, h)));
    assert_eq!(got, want);
    let moved = panel.translate(egui::vec2(100.0, 50.0));
    assert_eq!(
        crate::explore::manifold_sections(moved),
        want.map(|r| r.translate(egui::vec2(100.0, 50.0)))
    );
    // Short of room, the rows share what is left: 616 points, less the title and the gaps, over 29 rows.
    let short = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(360.0, 640.0));
    let h = crate::explore::manifold_view::row_height(short);
    assert_eq!(h, (616.0 - 28.0 - 18.0) / 29.0);
    let bottom = crate::explore::manifold_sections(short)[3].max.y;
    assert!(
        (bottom - (12.0 + 616.0)).abs() < 1e-3,
        "the last section ends at {bottom}"
    );
    rejects("sections without their gaps", || {
        assert_eq!(got[1].min.y, 172.0)
    });
}

/// Each frame's places are its own: after the switch to the Stain page, Explore's scopes are placed nowhere.
#[test]
fn mock_keyboard_places_are_the_frames() {
    let mut app = mock_app();
    let mut h = headless();
    let _ = h.frame(&mut app, Vec::new());
    assert!(app.keyboard.place_of("figure").is_some());
    click(&mut h, &mut app, "Stain");
    let _ = h.frame(&mut app, Vec::new());
    assert_eq!(app.keyboard.place_of("figure"), None);
    assert!(app.keyboard.place_of("stain").is_some());
    rejects("a stale place", || {
        assert!(app.keyboard.place_of("figure").is_some())
    });
}

/// Enter on a control acts as its click: the mode switch and the menus' entries act; a menu, a window's opener (the
/// app's to act on) or an unknown id does nothing here.
#[test]
fn mock_keyboard_activate_acts_as_the_click() {
    use crate::app::Actions;
    use crate::explore::top_bar::{activate, HIDE, KEYS, QUIT};
    let acts = |id: &str| {
        let mut actions = Actions::default();
        activate(id, &mut actions);
        actions
    };
    let cases = [
        (
            "explore",
            Actions {
                mode: Some(Mode::Explore),
                ..Default::default()
            },
        ),
        (
            "stain",
            Actions {
                mode: Some(Mode::Stain),
                ..Default::default()
            },
        ),
        (
            QUIT.0,
            Actions {
                quit: true,
                ..Default::default()
            },
        ),
        (
            HIDE.0,
            Actions {
                toggle_layer: true,
                ..Default::default()
            },
        ),
        (
            KEYS.0,
            Actions {
                shortcuts: true,
                ..Default::default()
            },
        ),
    ];
    for (id, want) in cases {
        assert_eq!(acts(id), want, "{id}");
    }
    for id in ["file", "help", "run", "windows_run", "nowhere"] {
        assert_eq!(acts(id), Actions::default(), "{id}");
    }
    // The top bar's scopes: the menus; Run…, Profiler…, Export… and the Windows menu's seven entries activate.
    let mut tree = ScopeTree::new();
    crate::explore::top_bar::register(&mut tree);
    assert_eq!(
        tree.menus(),
        ["file", "view", "windows", "overlays", "help"]
    );
    for id in ["run", "profiler", "export"]
        .into_iter()
        .chain(crate::explore::top_bar::WINDOW_ENTRIES)
    {
        assert!(tree.get(id).unwrap().activates, "{id} does not activate");
    }
    for id in ["explore", "stain", QUIT.0, HIDE.0, KEYS.0] {
        assert!(tree.get(id).unwrap().activates, "{id} does not activate");
    }
    let mut entries: Vec<&str> = crate::explore::overlays_menu::TOGGLES
        .iter()
        .map(|(id, _)| *id)
        .collect();
    entries.extend(crate::explore::overlays_menu::line_entries());
    entries.extend(["ov_all_off", "ov_save_default"]);
    assert_eq!(tree.children(Some("overlays")), entries);
    let quit = acts(QUIT.0);
    rejects("Quit that did nothing", || {
        assert_eq!(quit, Actions::default())
    });
}

// --- The Manifold view's scopes, the figure and the compass (TASK-M6-26) ---------------------------------------------

/// Each section's scopes, in the order the panel draws them, under its sub-scope.
#[test]
fn mock_keyboard_manifold_view_scopes() {
    use crate::explore::manifold_view as mv;
    let mut app = mock_app();
    let mut h = headless();
    let _ = h.frame(&mut app, Vec::new());
    let tree = app.keyboard.tree(Mode::Explore);
    let chart = [
        mv::PRESET,
        mv::Q1_EDIT,
        mv::Q2_EDIT,
        mv::BUILDER,
        mv::saved::SAVE,
        mv::DECODER,
    ];
    let navigate = [
        mv::CENTRE_U,
        mv::CENTRE_V,
        mv::ZOOM,
        mv::UNLOCK,
        mv::OPEN_INSPECTOR,
        mv::CENTRE_ON_PIN,
        mv::CENTRE_ON_PIN_SETTING,
        mv::RESET_NAVIGATE,
    ];
    let tilt = [
        mv::TAU1,
        mv::TILT_X,
        mv::TAU2,
        mv::TILT_Y,
        mv::GAMMA,
        mv::TILT_MAP_SHEET,
        mv::TILT_MAP_LEAN,
        mv::RESET_TILT,
    ];
    let slice_centre: Vec<_> = mv::SLIDERS
        .into_iter()
        .chain([mv::RESET_SLICE_CENTRE])
        .collect();
    let check = |tree: &ScopeTree| {
        assert_eq!(tree.children(Some(mv::CHART)), chart);
        assert_eq!(tree.children(Some(mv::NAVIGATE)), navigate);
        assert_eq!(tree.children(Some(mv::SLICE_CENTRE)), slice_centre);
        assert_eq!(tree.children(Some(mv::TILT)), tilt);
        assert_eq!(tree.children(Some(mv::Q1_EDIT)), mv::Q1_COMPONENTS);
        assert_eq!(tree.children(Some(mv::Q2_EDIT)), mv::Q2_COMPONENTS);
    };
    check(tree);
    let kind = |id| tree.get(id).map(|s| s.arrows);
    assert_eq!(kind(mv::ZOOM), Some(Arrows::Adjust(StepKind::ZoomLog2)));
    assert_eq!(kind(mv::CENTRE_U), Some(Arrows::Adjust(StepKind::Pan)));
    assert_eq!(
        kind(mv::SLIDERS[3]),
        Some(Arrows::Adjust(StepKind::Bounded))
    );
    assert_eq!(
        kind(mv::Q2_COMPONENTS[7]),
        Some(Arrows::Adjust(StepKind::Bounded))
    );
    assert_eq!(kind(mv::TAU2), Some(Arrows::Adjust(StepKind::Angle)));
    assert_eq!(
        kind(crate::explore::FIGURE),
        Some(Arrows::Adjust(StepKind::Pan))
    );
    assert_eq!(kind(crate::explore::COMPASS), Some(Arrows::Siblings));
    assert_eq!(
        tree.children(Some(crate::explore::COMPASS)),
        [
            crate::explore::COMPASS_VIEW,
            crate::explore::COMPASS_TILT,
            crate::explore::COMPASS_SLICE,
            crate::explore::COMPASS_CUBE,
            crate::explore::COMPASS_PLUCKER,
            crate::explore::COMPASS_JACOBI,
            crate::explore::COMPASS_SHAPE,
            crate::explore::COMPASS_H,
            crate::explore::COMPASS_V,
            crate::explore::COMPASS_D
        ]
    );
    assert_eq!(
        kind(crate::explore::COMPASS_VIEW),
        Some(Arrows::Adjust(StepKind::Tilt))
    );
    for id in [crate::explore::COMPASS_TILT, crate::explore::COMPASS_SLICE] {
        assert!(tree.get(id).is_some_and(|s| s.activates), "{id} activates");
    }
    assert_eq!(
        tree.get(crate::explore::FIGURE).map(|s| s.ring),
        Some(Ring::Outside)
    );
    for id in [mv::PRESET, mv::Q1_EDIT, mv::UNLOCK, mv::OPEN_INSPECTOR] {
        assert!(tree.get(id).is_some_and(|s| s.activates), "{id} activates");
    }
    assert!(
        tree.get(mv::BUILDER).is_some_and(|s| s.activates),
        "Chart builder… opens its window (TASK-M6-28)"
    );
    // Joining again changes nothing, the shortcut rows included.
    let rows = tree.shortcuts().to_vec();
    mv::join(app.keyboard.tree_mut(Mode::Explore));
    let again = app.keyboard.tree(Mode::Explore);
    check(again);
    assert_eq!(again.shortcuts(), rows);
    for row in mv::SHORTCUTS {
        assert_eq!(
            rows.iter().filter(|r| **r == row).count(),
            1,
            "the row {row:?} once"
        );
    }
    let empty = ScopeTree::new();
    rejects("a tree the panel has not joined", || check(&empty));
}

/// The `?` overlay carries the rows the Manifold view, the figure and the compass add.
#[test]
fn mock_keyboard_manifold_view_shortcut_rows() {
    let mut app = mock_app();
    let mut h = headless();
    let _ = h.frame(&mut app, Vec::new());
    press(&mut h, &mut app, Key::Questionmark, SHIFT);
    let texts = frame_texts(&mut h, &mut app);
    let check = |texts: &[String]| {
        for (key, action) in crate::explore::manifold_view::SHORTCUTS {
            assert!(texts.iter().any(|t| t == key), "no `{key}` in {texts:?}");
            assert!(texts.iter().any(|t| t == action), "no `{action}`");
        }
    };
    check(&texts);
    let closed = frame_texts(&mut h, &mut app);
    press(&mut h, &mut app, Key::Escape, NONE);
    let closed_after = frame_texts(&mut h, &mut app);
    assert_ne!(closed, closed_after);
    rejects("the overlay closed", || check(&closed_after));
}

/// The focus ring and the breadcrumb follow a Manifold view control.
#[test]
fn mock_keyboard_focus_manifold_view_control() {
    let (mut app, mut h) = zoom_app();
    let texts = frame_texts(&mut h, &mut app);
    assert!(
        texts.contains(&"Manifold view › Navigate › zoom".to_owned()),
        "{texts:?}"
    );
    let place = app
        .keyboard
        .place_of(crate::explore::manifold_view::ZOOM)
        .expect("the zoom placed");
    let panel = Layout::new(h.screen(), PIXELS_PER_POINT).manifold_view;
    assert!(
        panel.contains_rect(place.rect),
        "the zoom's ring inside the panel: {:?}",
        place.rect
    );
    assert!(place.widget.is_some(), "placed as its widget");
    // Esc ends the interaction, the breadcrumb kept; a second Esc goes up to Navigate.
    press(&mut h, &mut app, Key::Escape, NONE);
    assert!(frame_texts(&mut h, &mut app).contains(&"Manifold view › Navigate › zoom".to_owned()));
    press(&mut h, &mut app, Key::Escape, NONE);
    let texts = frame_texts(&mut h, &mut app);
    rejects("the breadcrumb after Esc", || {
        assert!(texts.contains(&"Manifold view › Navigate › zoom".to_owned()));
    });
}

// --- Trajectory and Time (TASK-M6-27) --------------------------------------------------------------------------------

/// The focus after Tab `tabs` times, Enter, then ↓ `downs` times: each step's path.
fn walk_into(tabs: usize, downs: usize) -> Vec<Vec<String>> {
    let mut app = mock_app();
    let mut h = headless();
    let _ = h.frame(&mut app, Vec::new());
    let mut steps = vec![(Key::Tab, NONE); tabs];
    steps.push((Key::Enter, NONE));
    keys(&mut h, &mut app, &steps);
    let mut paths = vec![app.view.focus.path.clone()];
    for _ in 0..downs {
        press(&mut h, &mut app, Key::ArrowDown, NONE);
        paths.push(app.view.focus.path.clone());
    }
    paths
}

/// The leaf of each path.
fn leaves(paths: &[Vec<String>]) -> Vec<&str> {
    paths
        .iter()
        .map(|p| p.last().map_or("", String::as_str))
        .collect()
}

/// Trajectory, big scope 4, and Time, big scope 6 (§G3): Enter goes in on the first element, and ↓ walks the elements in
/// the order drawn, stopping at the last.
#[test]
fn mock_keyboard_trajectory_and_time_scopes_in_order() {
    use crate::explore::{time, trajectory};
    let into_trajectory = walk_into(4, 14);
    assert!(into_trajectory
        .iter()
        .all(|p| p[0] == trajectory::TRAJECTORY));
    assert_eq!(
        leaves(&into_trajectory),
        [
            trajectory::UNDER_CURSOR,
            trajectory::KEEP,
            trajectory::REAL_VIEW,
            trajectory::SPHERE_VIEW,
            trajectory::SPHERE,
            trajectory::UNWRAPPED,
            trajectory::TURN,
            trajectory::PLAY,
            trajectory::PLAYHEAD,
            trajectory::LISTEN,
            trajectory::FOLLOW,
            trajectory::VIEWER,
            trajectory::INSPECTOR,
            trajectory::KEPT,
            trajectory::KEPT,
        ]
    );
    let into_time = walk_into(6, 7);
    assert!(into_time.iter().all(|p| p[0] == time::TIME));
    assert_eq!(
        leaves(&into_time),
        [
            time::RESTART,
            time::BACK,
            time::PLAY,
            time::STEP,
            time::LOOP,
            time::SPEED,
            time::SCRUBBER,
            time::SCRUBBER
        ]
    );
    rejects("Time entered on its scrubber", || {
        assert_eq!(leaves(&into_time)[0], time::SCRUBBER)
    });
    // Their rows of the `?` overlay, with the Figure's Space and L and the overlays' Alt+digits.
    let app = mock_app();
    let rows: Vec<&str> = app
        .keyboard
        .tree(Mode::Explore)
        .shortcuts()
        .iter()
        .map(|s| s.0)
        .collect();
    for want in [
        "Time: Space",
        "Time: ← →",
        "Figure: Space",
        "Figure: L",
        "Alt+1 … Alt+0, Alt+Shift+1 … 6",
    ] {
        assert!(rows.contains(&want), "the `?` row {want:?} in {rows:?}");
    }
}

mod scope_tab_order {
    use std::sync::Arc;

    use crate::app::App;
    use crate::capture::{self, Shot, Step, PIXELS_PER_POINT, SIZE};
    use crate::headless::{Headless, Name};
    use crate::keyboard::repeat::{DELAY_MS, INTERVAL_MS};
    use crate::keyboard::scopes::{Base, Scope, StepKind};
    use crate::layout::Layout;
    use crate::mock::canvas::MockCanvas;
    use crate::mock::MockEngine;
    use crate::side::MockSide;
    use eframe::egui::{self, Event, Key, Modifiers};
    use engine::contract::view_ui::{KeyMode, Mode};

    const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
    const NONE: Modifiers = Modifiers::NONE;
    const SHIFT: Modifiers = Modifiers::SHIFT;
    const ALT: Modifiers = Modifiers::ALT;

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
    /// §G3's Manifold view sub-scopes, in order.
    const MANIFOLD: [&str; 4] = ["Chart", "Navigate", "Slice centre", "Tilt"];
    /// §G3's breadcrumb separator, from its example "Manifold view › Navigate › zoom".
    const SEP: &str = " › ";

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

    /// The labels of the focused path, as the tree names them.
    fn focus_labels(app: &App<MockSide>) -> Vec<String> {
        app.keyboard
            .tree(app.view.mode)
            .labels(&app.view.focus.path)
            .into_iter()
            .map(str::to_owned)
            .collect()
    }

    fn same_label(a: &str, b: &str) -> bool {
        a.to_lowercase() == b.to_lowercase()
    }

    fn check_path(got: &[String], want: &[&str], what: &str) {
        assert!(
            got.len() == want.len() && got.iter().zip(want).all(|(g, w)| same_label(g, w)),
            "{what}: the focus is {got:?}, §G3 gives {want:?}"
        );
    }

    fn layout() -> Layout {
        Layout::new(headless().screen(), PIXELS_PER_POINT)
    }

    fn px(r: egui::Rect) -> [f64; 4] {
        let p = f64::from(PIXELS_PER_POINT);
        [
            f64::from(r.min.x) * p,
            f64::from(r.min.y) * p,
            f64::from(r.max.x) * p,
            f64::from(r.max.y) * p,
        ]
    }

    fn names(h: &mut Headless, app: &mut App<MockSide>) -> Vec<Name> {
        let out = h.frame(app, Vec::new());
        h.names(&out)
    }

    /// The breadcrumb drawn in the top bar: a name within the top bar's rect that reads `want`.
    fn check_breadcrumb(names: &[Name], top_bar: [f64; 4], want: &str) {
        let found = names.iter().any(|n| {
            n.name.contains(want)
                && n.rect.is_some_and(|r| {
                    r[1] >= top_bar[1] - 0.5 && r[3] <= top_bar[3] + 0.5 && r[0] >= top_bar[0] - 0.5
                })
        });
        assert!(found, "no breadcrumb `{want}` drawn in the top bar");
    }

    // --- the eight big scopes, in order; Enter on Manifold view enters Chart ---------------------------------

    /// The focus after each of `n` presses of `key` with `modifiers`, from no focus.
    fn cycle(key: Key, modifiers: Modifiers, n: usize) -> Vec<Vec<String>> {
        let mut app = mock_app();
        let mut h = headless();
        let _ = h.frame(&mut app, Vec::new());
        (0..n)
            .map(|_| {
                press(&mut h, &mut app, key, modifiers);
                focus_labels(&app)
            })
            .collect()
    }

    fn check_cycle(seen: &[Vec<String>], order: &[&str], what: &str) {
        for (i, path) in seen.iter().enumerate() {
            check_path(
                path,
                &[order[i % order.len()]],
                &format!("{what}, press {}", i + 1),
            );
        }
    }

    #[test]
    fn scope_tab_order_mock_eight_big_scopes_cycle() {
        // Two full turns: Tab wraps from the footer to the top bar.
        let tabs = cycle(Key::Tab, NONE, 16);
        check_cycle(&tabs, &BIG, "Tab");
        // Shift+Tab: the same eight, backwards, wrapping too. From no focus it starts at the footer, the last.
        let mut back = BIG;
        back.reverse();
        let shift_tabs = cycle(Key::Tab, SHIFT, 16);
        check_cycle(&shift_tabs, &back, "Shift+Tab");
        // Controls: a swapped order, and Shift+Tab read as Tab.
        let mut swapped = BIG;
        swapped.swap(2, 3);
        rejects("Figure and Trajectory swapped", || {
            check_cycle(&tabs, &swapped, "Tab")
        });
        rejects("Shift+Tab against the forward order", || {
            check_cycle(&shift_tabs, &BIG, "Shift+Tab")
        });
    }

    #[test]
    fn scope_tab_order_mock_shift_tab_undoes_tab() {
        let mut app = mock_app();
        let mut h = headless();
        for _ in 0..4 {
            press(&mut h, &mut app, Key::Tab, NONE);
        }
        check_path(&focus_labels(&app), &["Trajectory"], "four Tabs");
        press(&mut h, &mut app, Key::Tab, SHIFT);
        check_path(&focus_labels(&app), &["Figure"], "then Shift+Tab");
        rejects("a focus left on Trajectory", || {
            check_path(&focus_labels(&app), &["Trajectory"], "then Shift+Tab")
        });
    }

    #[test]
    fn scope_tab_order_mock_enter_on_manifold_view_enters_chart() {
        let mut app = mock_app();
        let mut h = headless();
        press(&mut h, &mut app, Key::Tab, NONE);
        press(&mut h, &mut app, Key::Tab, NONE);
        check_path(&focus_labels(&app), &["Manifold view"], "two Tabs");
        press(&mut h, &mut app, Key::Enter, NONE);
        let path = focus_labels(&app);
        check_path(&path, &["Manifold view", "Chart"], "Enter on Manifold view");
        rejects("Enter landing on Navigate", || {
            check_path(&path, &["Manifold view", "Navigate"], "Enter")
        });
        // The four sub-scopes, in §G3's order, are the siblings the arrows walk.
        let mut seen = vec![path];
        for _ in 0..3 {
            press(&mut h, &mut app, Key::ArrowDown, NONE);
            seen.push(focus_labels(&app));
        }
        for (path, sub) in seen.iter().zip(MANIFOLD) {
            check_path(path, &["Manifold view", sub], "↓ through the sub-scopes");
        }
        // The tree holds exactly these four under Manifold view.
        let tree = app.keyboard.tree(Mode::Explore);
        // The big scopes, in Tab order: the top level holds the windows too, outside the Tab order.
        let bigs = tree.bigs();
        let mv = bigs
            .iter()
            .find(|id| {
                tree.get(id)
                    .is_some_and(|s| same_label(s.label, "Manifold view"))
            })
            .expect("a Manifold view scope");
        let subs: Vec<&str> = tree
            .children(Some(mv))
            .iter()
            .map(|id| tree.get(id).unwrap().label)
            .collect();
        assert_eq!(subs, MANIFOLD, "Manifold view's sub-scopes");
        let labels: Vec<&str> = bigs.iter().map(|id| tree.get(id).unwrap().label).collect();
        assert!(
            labels.len() == 8 && labels.iter().zip(BIG).all(|(a, b)| same_label(a, b)),
            "the big scopes are {labels:?}"
        );
    }

    // --- Enter, Esc, arrows between siblings, Tab out of a sub-scope --------------------------------------------

    #[test]
    fn mock_keyboard_esc_backs_out_one_level() {
        let mut app = mock_app();
        let mut h = headless();
        for (k, m) in [
            (Key::Tab, NONE),
            (Key::Tab, NONE),
            (Key::Enter, NONE),
            (Key::ArrowDown, NONE),
        ] {
            press(&mut h, &mut app, k, m);
        }
        check_path(
            &focus_labels(&app),
            &["Manifold view", "Navigate"],
            "Enter, ↓",
        );
        press(&mut h, &mut app, Key::Escape, NONE);
        let one = focus_labels(&app);
        check_path(&one, &["Manifold view"], "Esc: one level out");
        rejects("Esc going all the way out", || {
            check_path(&[], &["Manifold view"], "Esc")
        });
        // ↑ from Navigate goes back to Chart, its previous sibling.
        press(&mut h, &mut app, Key::Enter, NONE);
        press(&mut h, &mut app, Key::ArrowDown, NONE);
        press(&mut h, &mut app, Key::ArrowUp, NONE);
        check_path(&focus_labels(&app), &["Manifold view", "Chart"], "↓ then ↑");
    }

    #[test]
    fn mock_keyboard_tab_from_a_sub_scope_goes_to_the_next_big_scope() {
        let mut app = mock_app();
        let mut h = headless();
        for (k, m) in [
            (Key::Tab, NONE),
            (Key::Tab, NONE),
            (Key::Enter, NONE),
            (Key::ArrowDown, NONE),
            (Key::Tab, NONE),
        ] {
            press(&mut h, &mut app, k, m);
        }
        let path = focus_labels(&app);
        check_path(&path, &["Figure"], "Tab from Manifold view › Navigate");
        rejects("a Tab that stays among the sub-scopes", || {
            check_path(&path, &["Manifold view", "Slice centre"], "Tab")
        });
    }

    #[test]
    fn mock_keyboard_focus_is_view_ui_state() {
        // The scope lives in ViewUI: starting from a focus set there, the keys move on from it.
        let mut app = mock_app();
        let mut h = headless();
        let _ = h.frame(&mut app, Vec::new());
        let tree = app.keyboard.tree(Mode::Explore);
        let bigs: Vec<String> = tree.children(None).iter().map(|s| s.to_string()).collect();
        app.view.focus.path = vec![bigs[4].clone()]; // Compass
        press(&mut h, &mut app, Key::Tab, NONE);
        check_path(
            &focus_labels(&app),
            &["Time"],
            "Tab after Compass set in ViewUI",
        );
    }

    // --- a value joined to the tree; arrows adjust it, Shift ×10, Alt ×0.1 ------------------------

    /// An app whose Explore tree has a value `zoom` joined under Navigate, as a later screen joins (§G3's example
    /// "Manifold view › Navigate › zoom"), focused, in interaction mode: the arrows adjust a value
    /// only after Enter on it (Enter on Navigate lands on `zoom` in navigation mode; Enter again starts interaction).
    fn zoom_app(kind: StepKind) -> (App<MockSide>, Headless) {
        let mut app = mock_app();
        let tree = app.keyboard.tree_mut(Mode::Explore);
        let manifold = tree
            .children(None)
            .into_iter()
            .find(|id| tree.get(id).is_some_and(|s| s.label == "Manifold view"))
            .expect("a Manifold view scope");
        let navigate = tree
            .children(Some(manifold))
            .into_iter()
            .find(|id| tree.get(id).is_some_and(|s| s.label == "Navigate"))
            .expect("Navigate under Manifold view");
        tree.register(Some(navigate), Scope::value("qa_zoom", "zoom", kind));
        let mut h = headless();
        for (k, m) in [
            (Key::Tab, NONE),
            (Key::Tab, NONE),
            (Key::Enter, NONE),
            (Key::ArrowDown, NONE),
            (Key::Enter, NONE),
            (Key::Enter, NONE),
        ] {
            press(&mut h, &mut app, k, m);
        }
        assert_eq!(
            app.view.focus.mode,
            KeyMode::Interaction,
            "Enter on the value `zoom` did not start interaction mode"
        );
        (app, h)
    }

    /// The step one press of `key` with `modifiers` asks of the focused value, read in the press's own frame.
    fn step_of(
        h: &mut Headless,
        app: &mut App<MockSide>,
        key: Key,
        modifiers: Modifiers,
    ) -> Vec<Base> {
        let _ = h.frame(app, vec![key_event(key, true, modifiers)]);
        let got = app.keyboard.adjusted().iter().map(|a| a.delta()).collect();
        let _ = h.frame(app, vec![key_event(key, false, modifiers)]);
        got
    }

    fn value(b: Base) -> (u8, f64) {
        match b {
            Base::Degrees(v) => (0, v),
            Base::Log2(v) => (1, v),
            Base::OfRange(v) => (2, v),
            Base::OfView(v) => (3, v),
        }
    }

    /// `got` is one step, `times` the declared base step of `kind`.
    fn check_step(got: &[Base], kind: StepKind, times: f64, what: &str) {
        assert_eq!(got.len(), 1, "{what}: {got:?} is not one step");
        let (unit, v) = value(got[0]);
        let (want_unit, base) = value(kind.base());
        assert_eq!(unit, want_unit, "{what}: the step's unit");
        assert!(
            (v - base * times).abs() <= 1e-12 * base.abs().max(1.0),
            "{what}: the step is {v}, the base {base} × {times} is {}",
            base * times
        );
    }

    #[test]
    fn mock_keyboard_arrows_adjust_a_focused_value_shift_x10_alt_x0_1() {
        let kinds = [
            StepKind::Bounded,
            StepKind::Angle,
            StepKind::ZoomLog2,
            StepKind::Pan,
            StepKind::Tilt,
            // `Orbit` is retired; F3 adds the compass's slice-mode step, Shift and Alt as everywhere.
            StepKind::SliceNormal,
            StepKind::TimeStep,
        ];
        for kind in kinds {
            let (mut app, mut h) = zoom_app(kind);
            check_path(
                &focus_labels(&app),
                &["Manifold view", "Navigate", "zoom"],
                "Enter on Navigate",
            );
            let what = format!("{kind:?}");
            let up = step_of(&mut h, &mut app, Key::ArrowUp, NONE);
            check_step(&up, kind, 1.0, &format!("{what} ↑"));
            let right = step_of(&mut h, &mut app, Key::ArrowRight, NONE);
            check_step(&right, kind, 1.0, &format!("{what} →"));
            let down = step_of(&mut h, &mut app, Key::ArrowDown, NONE);
            check_step(&down, kind, -1.0, &format!("{what} ↓"));
            let shift = step_of(&mut h, &mut app, Key::ArrowUp, SHIFT);
            check_step(&shift, kind, 10.0, &format!("{what} Shift+↑"));
            let alt = step_of(&mut h, &mut app, Key::ArrowLeft, ALT);
            check_step(&alt, kind, -0.1, &format!("{what} Alt+←"));
            // Adjusting a value does not move the focus.
            check_path(
                &focus_labels(&app),
                &["Manifold view", "Navigate", "zoom"],
                "after the arrows",
            );
            // Controls: Shift read as ×1, Alt as ×10, a sign flipped.
            rejects("Shift's step taken as the base", || {
                check_step(&shift, kind, 1.0, "Shift")
            });
            rejects("Alt's step taken as ×10", || {
                check_step(&alt, kind, -10.0, "Alt")
            });
            rejects("↓ taken as raising", || check_step(&down, kind, 1.0, "↓"));
        }
    }

    #[test]
    fn mock_keyboard_breadcrumb_reads_the_spec_example() {
        let (mut app, mut h) = zoom_app(StepKind::ZoomLog2);
        let n = names(&mut h, &mut app);
        let top = px(layout().top_bar);
        let want = ["Manifold view", "Navigate", "zoom"].join(SEP);
        check_breadcrumb(&n, top, &want);
        rejects("a breadcrumb one level short", || {
            check_breadcrumb(&n, top, &format!("Manifold view{SEP}Chart{SEP}zoom"))
        });
        // Esc in interaction mode returns to navigation mode on the same value: the path is unchanged.
        press(&mut h, &mut app, Key::Escape, NONE);
        let n = names(&mut h, &mut app);
        check_breadcrumb(&n, top, &want);
        assert_eq!(
            app.view.focus.mode,
            KeyMode::Navigation,
            "Esc in interaction mode"
        );
        // Esc twice more in navigation mode: the breadcrumb follows, one level each.
        press(&mut h, &mut app, Key::Escape, NONE);
        let n = names(&mut h, &mut app);
        check_breadcrumb(&n, top, &["Manifold view", "Navigate"].join(SEP));
        assert!(
            !n.iter().any(|x| x.name.contains(&want)),
            "the breadcrumb still reads `{want}` after Esc in navigation mode"
        );
        press(&mut h, &mut app, Key::Escape, NONE);
        let n = names(&mut h, &mut app);
        check_breadcrumb(&n, top, "Manifold view");
        let still_deep = n.iter().any(|x| x.name.contains(&want));
        assert!(
            !still_deep,
            "the breadcrumb still reads `{want}` after three Esc"
        );
        let navigate_deep = n
            .iter()
            .any(|x| x.name.contains(&["Manifold view", "Navigate"].join(SEP)));
        assert!(
            !navigate_deep,
            "the breadcrumb still reads Navigate after three Esc"
        );
    }

    // --- each later screen joins the tree -----------------------------------------------------------------

    #[test]
    fn mock_keyboard_a_later_screen_joins_the_tab_order() {
        let mut app = mock_app();
        app.keyboard
            .tree_mut(Mode::Explore)
            .register(None, Scope::group("qa_later", "Later"));
        let mut h = headless();
        let mut seen = Vec::new();
        // One full turn and a wrap: the joined screen comes after the footer.
        for _ in 0..10 {
            press(&mut h, &mut app, Key::Tab, NONE);
            seen.push(focus_labels(&app));
        }
        let mut order: Vec<&str> = BIG.to_vec();
        order.push("Later");
        check_cycle(&seen, &order, "Tab with a screen joined");
        rejects("the joined screen left out", || {
            check_cycle(&seen, &BIG, "Tab")
        });
    }

    // --- held keys delay, then repeat ---------------------------------------------------------

    /// Holds ↑ on a focused value for `hold_ms`, frames `step_ms` apart; returns the adjustments seen by each frame's time
    /// since the press, cumulative, then the count after the release and a further second.
    fn hold(step_ms: u64, hold_ms: u64) -> (Vec<(u64, usize)>, usize) {
        let (mut app, mut h) = zoom_app(StepKind::Bounded);
        h.set_frame_step(step_ms as f64 / 1000.0);
        let mut total = 0;
        let mut seen = Vec::new();
        let _ = h.frame(&mut app, vec![key_event(Key::ArrowUp, true, NONE)]);
        total += app.keyboard.adjusted().len();
        seen.push((0, total));
        let mut t = 0;
        while t < hold_ms {
            t += step_ms;
            let _ = h.frame(&mut app, Vec::new());
            total += app.keyboard.adjusted().len();
            seen.push((t, total));
        }
        let _ = h.frame(&mut app, vec![key_event(Key::ArrowUp, false, NONE)]);
        total += app.keyboard.adjusted().len();
        let at_release = total;
        for _ in 0..(1000 / step_ms) {
            let _ = h.frame(&mut app, Vec::new());
            total += app.keyboard.adjusted().len();
        }
        assert_eq!(total, at_release, "the key repeats after its release");
        (seen, at_release)
    }

    /// The count by `t` ms after the press, as the DAS / ARR model gives it with the declared delay and interval: the
    /// press, then one at the delay and one every interval after.
    fn das_arr(t: u64) -> usize {
        1 + if t >= DELAY_MS {
            ((t - DELAY_MS) / INTERVAL_MS + 1) as usize
        } else {
            0
        }
    }

    fn check_hold(seen: &[(u64, usize)], what: &str) {
        for &(t, n) in seen {
            assert_eq!(
                n,
                das_arr(t),
                "{what}: {n} adjustments by {t} ms after the press"
            );
        }
    }

    #[test]
    fn mock_keyboard_held_key_delays_then_repeats_at_the_declared_rate() {
        // Frames 5 ms apart, a divisor of the declared delay and interval (checked), so every boundary falls on a frame.
        const {
            assert!(
                DELAY_MS > 0
                    && INTERVAL_MS > 0
                    && DELAY_MS.is_multiple_of(5)
                    && INTERVAL_MS.is_multiple_of(5)
            )
        };
        let step = 5;
        let hold_ms = DELAY_MS + 10 * INTERVAL_MS + 3 * step;
        let (seen, _) = hold(step, hold_ms);
        check_hold(&seen, "held ↑");
        // Before the delay there is only the press.
        assert!(
            seen.iter()
                .filter(|(t, _)| *t < DELAY_MS)
                .all(|(_, n)| *n == 1),
            "a repeat before the delay"
        );
        // Controls: no delay (repeating at the rate from the press), and twice the rate.
        rejects("repeats from the press, with no delay", || {
            let shifted: Vec<(u64, usize)> = seen.iter().map(|&(t, n)| (t + DELAY_MS, n)).collect();
            check_hold(&shifted, "no delay")
        });
        rejects("a repeat at twice the rate", || {
            let doubled: Vec<(u64, usize)> = seen
                .iter()
                .map(|&(t, n)| (t, if t >= DELAY_MS { 2 * n - 1 } else { n }))
                .collect();
            check_hold(&doubled, "twice the rate")
        });
    }

    #[test]
    fn mock_keyboard_held_key_rate_independent_of_the_frame_rate() {
        // Frames slower than the interval: the repeats due catch up, so the count follows time, not frames.
        let step = INTERVAL_MS * 3 + 1;
        let hold_ms = DELAY_MS + 20 * INTERVAL_MS;
        let (seen, _) = hold(step, hold_ms);
        check_hold(&seen, "held ↑, slow frames");
    }

    #[test]
    fn mock_keyboard_held_tab_repeats_too() {
        // Held keys repeat their command: a held Tab walks the big scopes at the declared delay and rate.
        let mut app = mock_app();
        let mut h = headless();
        let step = 5;
        h.set_frame_step(step as f64 / 1000.0);
        let _ = h.frame(&mut app, Vec::new());
        let _ = h.frame(&mut app, vec![key_event(Key::Tab, true, NONE)]);
        let mut t = 0;
        let end = DELAY_MS + 2 * INTERVAL_MS;
        while t < end {
            t += step;
            let _ = h.frame(&mut app, Vec::new());
        }
        let _ = h.frame(&mut app, vec![key_event(Key::Tab, false, NONE)]);
        let presses = das_arr(end);
        check_path(
            &focus_labels(&app),
            &[BIG[(presses - 1) % BIG.len()]],
            "Tab held past the delay and two intervals",
        );
    }

    // --- `?` shows the shortcuts over everything; Esc closes it --------------------------------------------

    /// §G3's key column.
    const G3_KEYS: [&str; 8] = [
        "Tab / Shift+Tab",
        "Enter",
        "Esc",
        "arrows",
        "Shift · Alt",
        "held keys",
        "Ctrl+Z",
        "?",
    ];

    fn check_shortcuts_shown(n: &[Name]) {
        for key in G3_KEYS {
            assert!(
                n.iter().any(|x| x.name == key),
                "the shortcuts do not show §G3's `{key}`"
            );
        }
    }

    #[test]
    fn mock_keyboard_question_mark_opens_shortcuts_esc_closes() {
        let mut app = mock_app();
        let mut h = headless();
        press(&mut h, &mut app, Key::Tab, NONE);
        press(&mut h, &mut app, Key::Tab, NONE);
        let closed = names(&mut h, &mut app);
        rejects("the shortcuts before `?`", || {
            check_shortcuts_shown(&closed)
        });
        press(&mut h, &mut app, Key::Questionmark, SHIFT);
        let open = names(&mut h, &mut app);
        check_shortcuts_shown(&open);
        press(&mut h, &mut app, Key::Escape, NONE);
        let after = names(&mut h, &mut app);
        rejects("the shortcuts after Esc", || check_shortcuts_shown(&after));
    }

    // --- and the `?` overlay on the GPU: what changes on screen ------------------------------------------------

    fn canvas() -> Arc<MockCanvas> {
        Arc::new(MockCanvas::new().expect("a GPU adapter for the mock's canvas"))
    }

    fn pixel(shot: &Shot, x: usize, y: usize) -> [u8; 4] {
        let i = (y * shot.size[0] as usize + x) * 4;
        shot.rgba[i..i + 4].try_into().unwrap()
    }

    /// The pixels where `a` and `b` differ.
    fn diff(a: &Shot, b: &Shot) -> Vec<(usize, usize)> {
        let (w, h) = (SIZE[0] as usize, SIZE[1] as usize);
        (0..h)
            .flat_map(|y| (0..w).map(move |x| (x, y)))
            .filter(|&(x, y)| pixel(a, x, y) != pixel(b, x, y))
            .collect()
    }

    /// Whether pixel `(x, y)` is on the edge band of `r` (points), `band` pixels either side of its border: where a ring
    /// on `r` is drawn, inside or outside.
    fn on_edge(r: egui::Rect, band: f64, x: usize, y: usize) -> bool {
        let [x0, y0, x1, y1] = px(r);
        let (x, y) = (x as f64 + 0.5, y as f64 + 0.5);
        let outer = x >= x0 - band && x <= x1 + band && y >= y0 - band && y <= y1 + band;
        let inner = x > x0 + band && x < x1 - band && y > y0 + band && y < y1 - band;
        outer && !inner
    }

    /// The breadcrumb's area in pixels: the names in the top bar that hold the separator, a scope label or the keyboard
    /// glyph 01_main.png draws beside the breadcrumb, in either shot.
    fn crumb_areas(shots: &[&Shot], top: [f64; 4], labels: &[&str]) -> Vec<[f64; 4]> {
        shots
            .iter()
            .flat_map(|s| s.names.iter())
            .filter(|n| {
                labels.iter().any(|l| n.name.contains(l))
                    || n.name.contains(SEP.trim())
                    || n.name == crate::explore::breadcrumb::GLYPH
            })
            .filter_map(|n| n.rect)
            .filter(|r| r[3] <= top[3] + 0.5)
            .collect()
    }

    /// Every pixel that differs is on a ring band of `rings` or in a breadcrumb area; returns the count of each.
    fn check_only_ring_and_crumb(
        a: &Shot,
        b: &Shot,
        rings: &[egui::Rect],
        crumbs: &[[f64; 4]],
    ) -> (usize, usize) {
        // The ring's band: a few points either side of the rect's border, wide enough for a stroke and its
        // anti-aliasing, at any ring width up to 4 points. Not a tolerance on the content, a region.
        let band = 6.0 * f64::from(PIXELS_PER_POINT);
        let (mut ring, mut crumb) = (0, 0);
        for (x, y) in diff(a, b) {
            if rings.iter().any(|r| on_edge(*r, band, x, y)) {
                ring += 1;
            } else if crumbs.iter().any(|c| {
                let (xf, yf) = (x as f64 + 0.5, y as f64 + 0.5);
                xf >= c[0] - 2.0 && xf <= c[2] + 2.0 && yf >= c[1] - 2.0 && yf <= c[3] + 2.0
            }) {
                crumb += 1;
            } else {
                panic!("the screen changed at ({x}, {y}), on neither a ring nor the breadcrumb");
            }
        }
        (ring, crumb)
    }

    #[test]
    fn capture_focus_moves_only_the_ring_and_the_breadcrumb() {
        let canvas = canvas();
        let l = layout();
        let top = px(l.top_bar);
        let before = capture::shoot(canvas.clone(), &[Step::Tab, Step::Tab]);
        let after = capture::shoot(
            canvas.clone(),
            &[Step::Tab, Step::Tab, Step::Enter, Step::ArrowDown],
        );
        // The rings that may move: on Manifold view, and on its sub-scope Navigate. The sub-scopes' rects are not given by
        // §G3, so every pixel inside Manifold view's rect but off its title is a candidate ring for a sub-scope; the
        // check below confines them to edge bands of the four sections the panel is split into.
        let sections = crate::explore::manifold_sections(l.manifold_view);
        let mut rings = vec![l.manifold_view];
        rings.extend(sections);
        let crumbs = crumb_areas(&[&before, &after], top, &["Manifold view", "Navigate"]);
        assert!(!crumbs.is_empty(), "no breadcrumb drawn in the top bar");
        let (ring, crumb) = check_only_ring_and_crumb(&before, &after, &rings, &crumbs);
        assert!(ring > 0, "the ring did not move");
        assert!(crumb > 0, "the breadcrumb did not change");
        // Nothing changed on the figure, the right panel, the bottom row or the footer.
        for (what, r) in [
            ("the figure", l.figure),
            ("the trajectory", l.trajectory),
            ("the bottom row", l.bottom_row),
            ("the footer", l.footer),
        ] {
            let [x0, y0, x1, y1] = px(r).map(|v| v.round() as usize);
            let changed = diff(&before, &after)
                .into_iter()
                .any(|(x, y)| x >= x0 && x < x1 && y >= y0 && y < y1);
            assert!(!changed, "{what} changed when the focus moved");
        }
        // Controls: the same check rejects a change elsewhere (the shortcuts overlay), and a ring with no breadcrumb.
        let overlay = capture::shoot(canvas.clone(), &[Step::Tab, Step::Tab, Step::Shortcuts]);
        rejects("the shortcuts overlay as a focus move", || {
            check_only_ring_and_crumb(&before, &overlay, &rings, &crumbs);
        });
        rejects("the breadcrumb's change with no breadcrumb area", || {
            check_only_ring_and_crumb(&before, &after, &rings, &[]);
        });
    }

    #[test]
    fn capture_figure_focus_ring_leaves_the_figure_untouched() {
        // Focus on Figure shows a ring; nothing is drawn over the figure itself (§G1, §G3's "nothing else changes").
        let canvas = canvas();
        let l = layout();
        let none = capture::shoot(canvas.clone(), &[]);
        let figure = capture::shoot(canvas.clone(), &[Step::Tab, Step::Tab, Step::Tab]);
        let [x0, y0, x1, y1] = px(l.figure).map(|v| v.round() as usize);
        let changes = diff(&none, &figure);
        let over = changes
            .iter()
            .find(|&&(x, y)| x >= x0 && x < x1 && y >= y0 && y < y1);
        assert!(
            over.is_none(),
            "the figure's pixels changed under its ring at {over:?}"
        );
        let near = changes
            .iter()
            .any(|&(x, y)| on_edge(l.figure, 6.0 * f64::from(PIXELS_PER_POINT), x, y));
        assert!(near, "no ring around the focused figure");
        // Control: the check over the figure fires on a change there (the shortcuts overlay sits over the centre).
        let overlay = capture::shoot(canvas.clone(), &[Step::Shortcuts]);
        let covered = diff(&none, &overlay)
            .into_iter()
            .any(|(x, y)| x >= x0 && x < x1 && y >= y0 && y < y1);
        assert!(
            covered,
            "the shortcuts are not over the figure: not over everything"
        );
    }

    #[test]
    fn capture_shortcuts_over_everything_then_esc_restores() {
        let canvas = canvas();
        let before = capture::shoot(canvas.clone(), &[Step::Tab, Step::Tab]);
        let open = capture::shoot(canvas.clone(), &[Step::Tab, Step::Tab, Step::Shortcuts]);
        let closed = capture::shoot(
            canvas.clone(),
            &[Step::Tab, Step::Tab, Step::Shortcuts, Step::Escape],
        );
        check_shortcuts_shown(&open.names);
        // Over everything: the window's centre, on the figure, shows the overlay.
        let (cx, cy) = (SIZE[0] as usize / 2, SIZE[1] as usize / 2);
        assert_ne!(
            pixel(&before, cx, cy),
            pixel(&open, cx, cy),
            "the window's centre is not covered by the shortcuts"
        );
        // Esc closes it: the screen is as before `?`, focus included (the overlay took the Esc).
        let left = diff(&before, &closed);
        assert!(
            left.is_empty(),
            "{} pixels still differ after Esc closed the shortcuts, first {:?}",
            left.len(),
            left.first()
        );
        rejects("the open overlay as closed", || {
            assert!(diff(&before, &open).is_empty())
        });
    }
}
