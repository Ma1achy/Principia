//! `mock_keyboard_nav_state` (REQ-GUI-210; render_gui_spec §G3; R-460, R-464): the focus and keyboard navigation are
//! apart. Keyboard navigation (the ring, and the breadcrumb's focus path) starts only on a key press; any click or drag
//! turns it off, the focus moving only as R-450 A3 and R-456 say; a scroll or a hover leaves it. Pointer and keyboard
//! scripts on the mock: one per entry point, opened by a click with no key pressed (the focus on the window's landing,
//! no ring) and, its control arm, by keys (the ring on the landing); Tab, Enter and Esc after a mouse open; a menu
//! opened by a click; R-464's click then key, drag, text-field and click-off-a-menu scripts. Each check also runs on an
//! input it must reject (R-176, through `rejects`).

use eframe::egui::{self, Color32, Event, Key, Modifiers, PointerButton, Pos2, Rect};
use engine::contract::set_field::{Edit, SetField, SimField};
use engine::contract::sim_config::Lock;
use engine::contract::view_ui::{KeyMode, Window};

use super::support::{click_scope, headless, mock_app, press, rejects, UNBOUND};
use crate::app::App;
use crate::capture::{footer_point, PIXELS_PER_POINT};
use crate::explore::breadcrumb::{self, NAVIGATION, RING_WIDTH};
use crate::explore::manifold_view as mv;
use crate::explore::{footer, legend, trajectory, COMPASS, COMPASS_VIEW, FIGURE, MANIFOLD_VIEW};
use crate::headless::Headless;
use crate::keyboard::scopes::{Ring, ScopeId};
use crate::layout::Layout;
use crate::side::MockSide;
use crate::windows::{self, console, REGISTRY};

const NONE: Modifiers = Modifiers::NONE;

/// Eight frames: egui lays a new window out in a sizing pass first.
fn settle(h: &mut Headless, app: &mut App<MockSide>) {
    for _ in 0..8 {
        let _ = h.frame(app, Vec::new());
    }
}

/// A fresh app, two frames drawn.
fn fresh() -> (App<MockSide>, Headless) {
    let mut app = mock_app();
    let mut h = headless();
    let _ = h.frame(&mut app, Vec::new());
    let _ = h.frame(&mut app, Vec::new());
    (app, h)
}

fn layout(h: &Headless) -> Layout {
    Layout::new(h.screen(), PIXELS_PER_POINT)
}

fn owned(path: &[&str]) -> Vec<String> {
    path.iter().map(|s| (*s).to_owned()).collect()
}

fn path_to(app: &App<MockSide>, id: &str) -> Vec<String> {
    app.keyboard.tree(app.view.mode).path_to(id)
}

/// What one frame shows of the keyboard.
#[derive(Clone, Debug)]
struct Seen {
    focus: Vec<String>,
    mode: KeyMode,
    navigating: bool,
    /// The rings drawn: their rects and colours.
    rings: Vec<(Rect, Color32)>,
    /// The breadcrumb of the focus, if drawn in the top bar.
    breadcrumb: Option<String>,
    /// Where the ring goes on the focused scope, as it was placed this frame.
    ring_at: Option<Rect>,
}

/// Where the ring goes on scope `id`: its place, grown by a point for a ring outside it.
fn ring_rect(app: &App<MockSide>, id: &str) -> Option<Rect> {
    let place = app.keyboard.place_of(id)?;
    let scope = app.keyboard.tree(app.view.mode).get(id)?;
    Some(match scope.ring {
        Ring::Inside => place.rect,
        Ring::Outside => place.rect.expand(1.0),
    })
}

/// One more frame, and what it shows.
fn seen(h: &mut Headless, app: &mut App<MockSide>) -> Seen {
    let output = h.frame(app, Vec::new());
    let blue = h.ctx.global_style().visuals.hyperlink_color;
    let mut flat = Vec::new();
    fn flatten(shape: &egui::Shape, out: &mut Vec<egui::Shape>) {
        match shape {
            egui::Shape::Vec(v) => v.iter().for_each(|s| flatten(s, out)),
            other => out.push(other.clone()),
        }
    }
    for clipped in &output.shapes {
        flatten(&clipped.shape, &mut flat);
    }
    let rings = flat
        .into_iter()
        .filter_map(|s| match s {
            egui::Shape::Rect(r)
                if r.stroke.width == RING_WIDTH
                    && (r.stroke.color == NAVIGATION || r.stroke.color == blue) =>
            {
                Some((r.rect, r.stroke.color))
            }
            _ => None,
        })
        .collect();
    let crumb = breadcrumb::text(app.keyboard.tree(app.view.mode), &app.view.focus);
    let names = h.names(&output);
    // The breadcrumb is its text after the keyboard glyph, which nothing else draws.
    let drawn = |t: &str| names.iter().any(|n| n.name == t);
    let breadcrumb = (drawn(breadcrumb::GLYPH) && drawn(&crumb)).then_some(crumb);
    let ring_at = app.view.focus.path.last().and_then(|id| ring_rect(app, id));
    Seen {
        focus: app.view.focus.path.clone(),
        mode: app.view.focus.mode,
        navigating: app.keyboard.navigating(),
        rings,
        breadcrumb,
        ring_at,
    }
}

/// Asserts the focus is on `want`, keyboard navigation off: no ring drawn and no breadcrumb.
fn check_hidden(s: &Seen, want: &[String], what: &str) {
    assert_eq!(s.focus, want, "{what}: the focus");
    assert!(!s.navigating, "{what}: keyboard navigation on");
    assert!(s.rings.is_empty(), "{what}: a ring drawn, {:?}", s.rings);
    assert_eq!(s.breadcrumb, None, "{what}: the breadcrumb drawn");
}

/// Asserts the focus is on `want`, keyboard navigation on: one ring, in `colour`, on the focused scope, and the
/// breadcrumb naming its path.
fn check_shown(s: &Seen, want: &[String], colour: Color32, what: &str) {
    assert_eq!(s.focus, want, "{what}: the focus");
    assert!(s.navigating, "{what}: keyboard navigation off");
    let at = s
        .ring_at
        .unwrap_or_else(|| panic!("{what}: the focus not placed"));
    assert_eq!(s.rings, [(at, colour)], "{what}: one ring, on the focus");
    assert!(s.breadcrumb.is_some(), "{what}: no breadcrumb");
}

/// Presses `key` with `modifiers`, returning whether any of its frames asked for a copy to the clipboard.
fn press_copies(h: &mut Headless, app: &mut App<MockSide>, key: Key) -> bool {
    crate::capture::key(key, NONE)
        .into_iter()
        .chain([Vec::new(), Vec::new()])
        .map(|events| h.frame(app, events))
        .any(|o| {
            o.platform_output
                .commands
                .iter()
                .any(|c| matches!(c, egui::OutputCommand::CopyText(_)))
        })
}

/// Clicks at `at`: three frames.
fn click_at(h: &mut Headless, app: &mut App<MockSide>, at: Pos2) {
    for events in crate::capture::click(at) {
        let _ = h.frame(app, events);
    }
}

fn button(pos: Pos2, pressed: bool) -> Event {
    Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: NONE,
    }
}

/// A primary drag from `from` by `delta`, one frame a step.
fn drag(h: &mut Headless, app: &mut App<MockSide>, from: Pos2, delta: egui::Vec2) {
    for events in [
        vec![Event::PointerMoved(from)],
        vec![button(from, true)],
        vec![Event::PointerMoved(from + delta / 2.0)],
        vec![Event::PointerMoved(from + delta)],
        vec![button(from + delta, false)],
        Vec::new(),
    ] {
        let _ = h.frame(app, events);
    }
}

/// Reaches scope `id` by the keys alone: Tab to its big scope, then at each level Enter into it and the arrows across.
fn reach(h: &mut Headless, app: &mut App<MockSide>, id: &str) {
    let target = path_to(app, id);
    assert!(!target.is_empty(), "no scope {id}");
    for _ in 0..16 {
        if app.view.focus.path == target[..1] {
            break;
        }
        press(h, app, Key::Tab, NONE);
    }
    assert_eq!(app.view.focus.path, target[..1], "Tab to {}", target[0]);
    for depth in 1..target.len() {
        press(h, app, Key::Enter, NONE);
        for _ in 0..40 {
            if app.view.focus.path.get(depth) == Some(&target[depth]) {
                break;
            }
            let before = app.view.focus.path.clone();
            press(h, app, Key::ArrowRight, NONE);
            if app.view.focus.path == before {
                press(h, app, Key::ArrowDown, NONE);
            }
        }
        assert_eq!(
            app.view.focus.path[..=depth],
            target[..=depth],
            "the keys to {id}"
        );
    }
}

/// Locks the plane, as K over the figure does, by its `SetField`: open in Inspector is enabled only while locked.
fn lock(h: &mut Headless, app: &mut App<MockSide>) {
    app.set_field(SetField {
        edit: Edit::Sim(SimField::Lock(Lock {
            locked: true,
            z_locked: [0.0; 8],
        })),
        no_history: false,
    });
    settle(h, app);
}

/// An entry point: what it is called, the control that opens the window, and the window.
struct EntryPoint {
    name: String,
    opener: ScopeId,
    window: Window,
}

/// Every entry point (R-460 H5): the footer, Windows › each of the seven, the top bar's Run…, Profiler… and Export…,
/// the Manifold view's Chart builder… and open in Inspector, and the Trajectory panel's IC Inspector… and Open full
/// viewer….
fn entry_points() -> Vec<EntryPoint> {
    let mut all = vec![EntryPoint {
        name: "the footer".to_owned(),
        opener: footer::FOOTER,
        window: Window::Console,
    }];
    all.extend(REGISTRY.iter().map(|e| EntryPoint {
        name: format!("Windows › {}", e.name),
        opener: e.menu_entry,
        window: e.window,
    }));
    for (name, opener, window) in [
        ("Run…", "run", Window::Run),
        ("Profiler…", "profiler", Window::Profiler),
        ("Export…", "export", Window::Export),
        ("Chart builder…", mv::BUILDER, Window::ChartBuilder),
        ("Decoder…", mv::DECODER, Window::Decoder),
        ("open in Inspector", mv::OPEN_INSPECTOR, Window::Inspector),
        ("IC Inspector…", trajectory::INSPECTOR, Window::Inspector),
        ("Open full viewer…", trajectory::VIEWER, Window::Inspector),
    ] {
        all.push(EntryPoint {
            name: name.to_owned(),
            opener,
            window,
        });
    }
    all
}

/// A fresh app with `entry`'s opener enabled.
fn fresh_for(entry: &EntryPoint) -> (App<MockSide>, Headless) {
    let (mut app, mut h) = fresh();
    if entry.opener == mv::OPEN_INSPECTOR {
        lock(&mut h, &mut app);
    }
    (app, h)
}

/// Opens `entry`'s window with the mouse alone: a click on the footer, on the menu then its entry, or on the button.
fn open_by_mouse(h: &mut Headless, app: &mut App<MockSide>, entry: &EntryPoint) {
    if entry.opener == footer::FOOTER {
        let at = footer_point(layout(h).footer);
        click_at(h, app, at);
    } else {
        let tree = app.keyboard.tree(app.view.mode);
        if let Some(menu) = tree
            .parent(entry.opener)
            .filter(|m| tree.get(m).is_some_and(|s| s.menu))
        {
            click_scope(h, app, menu);
            settle(h, app);
        }
        click_scope(h, app, entry.opener);
    }
    settle(h, app);
}

/// Opens `entry`'s window from the keyboard: its opener reached by the keys, then Enter.
fn open_by_keys(h: &mut Headless, app: &mut App<MockSide>, entry: &EntryPoint) {
    reach(h, app, entry.opener);
    press(h, app, Key::Enter, NONE);
    settle(h, app);
}

fn landing(app: &App<MockSide>, window: Window) -> Vec<String> {
    app.keyboard
        .tree(app.view.mode)
        .window_landing(windows::entry(window).scope)
}

#[test]
fn mock_keyboard_nav_state_the_gui_starts_with_it_off() {
    let (mut app, mut h) = fresh();
    let s = seen(&mut h, &mut app);
    check_hidden(&s, &[], "at start");
    // Control: a Tab turns it on, the ring on the top bar.
    press(&mut h, &mut app, Key::Tab, NONE);
    let tabbed = seen(&mut h, &mut app);
    check_shown(&tabbed, &owned(&["top_bar"]), NAVIGATION, "Tab");
    rejects("a GUI that starts with it on", || {
        check_hidden(&tabbed, &[], "at start")
    });
}

#[test]
fn mock_keyboard_nav_state_each_entry_point_opened_by_a_click_shows_no_ring() {
    let all = entry_points();
    assert_eq!(all.len(), 17, "seventeen entry points");
    for entry in &all {
        // Opened by a click with no key pressed: the focus on the landing, keyboard navigation off.
        let (mut app, mut h) = fresh_for(entry);
        open_by_mouse(&mut h, &mut app, entry);
        assert!(app.is_open(entry.window), "{}: not opened", entry.name);
        let want = landing(&app, entry.window);
        let by_mouse = seen(&mut h, &mut app);
        check_hidden(&by_mouse, &want, &entry.name);
        // Its control arm: opened by keys, keyboard navigation on and the ring on the landing.
        let (mut app, mut h) = fresh_for(entry);
        open_by_keys(&mut h, &mut app, entry);
        assert!(
            app.is_open(entry.window),
            "{}: not opened by keys",
            entry.name
        );
        let by_keys = seen(&mut h, &mut app);
        let what = format!("{} by keys", entry.name);
        check_shown(&by_keys, &want, NAVIGATION, &what);
        // A GUI that never turns it on fails the keys' check; one that turns it on at a mouse open (today's) fails
        // the mouse's.
        rejects(&format!("{}: never on", entry.name), || {
            check_shown(&by_mouse, &want, NAVIGATION, &what)
        });
        rejects(&format!("{}: on at a mouse open", entry.name), || {
            check_hidden(&by_keys, &want, &entry.name)
        });
    }
}

/// The console opened by a click on the footer.
fn console_by_mouse() -> (App<MockSide>, Headless) {
    let (mut app, mut h) = fresh();
    let at = footer_point(layout(&h).footer);
    click_at(&mut h, &mut app, at);
    settle(&mut h, &mut app);
    assert!(app.console_open);
    (app, h)
}

#[test]
fn mock_keyboard_nav_state_after_a_mouse_open_tab_turns_it_on_and_moves_on() {
    let (mut app, mut h) = console_by_mouse();
    let want = landing(&app, Window::Console);
    let before = seen(&mut h, &mut app);
    check_hidden(&before, &want, "opened by the mouse");
    press(&mut h, &mut app, Key::Tab, NONE);
    let log = owned(&[console::WINDOW, console::LOG]);
    let tabbed = seen(&mut h, &mut app);
    check_shown(&tabbed, &log, NAVIGATION, "Tab from the landing");
    rejects("no ring after Tab", || {
        check_shown(&before, &log, NAVIGATION, "Tab")
    });
}

#[test]
fn mock_keyboard_nav_state_after_a_mouse_open_enter_turns_it_on_without_acting() {
    let (mut app, mut h) = console_by_mouse();
    let want = landing(&app, Window::Console);
    press(&mut h, &mut app, Key::Enter, NONE);
    let revealed = seen(&mut h, &mut app);
    check_shown(&revealed, &want, NAVIGATION, "Enter after a mouse open");
    // The next Enter acts: into the header bar, onto its first control.
    press(&mut h, &mut app, Key::Enter, NONE);
    let entered = seen(&mut h, &mut app);
    assert_eq!(
        entered.focus.len(),
        want.len() + 1,
        "the second Enter went in"
    );
    check_shown(&entered, &entered.focus, NAVIGATION, "the second Enter");
    rejects("an Enter that acts at once", || {
        check_shown(&entered, &want, NAVIGATION, "Enter")
    });
}

#[test]
fn mock_keyboard_nav_state_a_menu_opened_by_a_click_shows_no_ring() {
    let (mut app, mut h) = fresh();
    click_scope(&mut h, &mut app, "windows");
    settle(&mut h, &mut app);
    assert_eq!(app.keyboard.open_menu(), Some("windows"));
    let first = owned(&["top_bar", "windows", REGISTRY[0].menu_entry]);
    let clicked = seen(&mut h, &mut app);
    check_hidden(&clicked, &first, "the Windows menu clicked");
    // Control: opened by keys, the ring on its first entry.
    let (mut app, mut h) = fresh();
    reach(&mut h, &mut app, "windows");
    press(&mut h, &mut app, Key::Enter, NONE);
    settle(&mut h, &mut app);
    assert_eq!(app.keyboard.open_menu(), Some("windows"));
    let keyed = seen(&mut h, &mut app);
    check_shown(&keyed, &first, NAVIGATION, "the Windows menu by keys");
    rejects("a ring on a menu the mouse opened", || {
        check_hidden(&keyed, &first, "the Windows menu")
    });
}

#[test]
fn mock_keyboard_nav_state_a_click_off_an_open_menu_hides_the_ring() {
    let (mut app, mut h) = fresh();
    reach(&mut h, &mut app, "windows");
    press(&mut h, &mut app, Key::Enter, NONE);
    settle(&mut h, &mut app);
    let open = seen(&mut h, &mut app);
    let first = owned(&["top_bar", "windows", REGISTRY[0].menu_entry]);
    check_shown(&open, &first, NAVIGATION, "the menu open by keys");
    let off = app
        .keyboard
        .place_of(legend::LEGEND)
        .expect("the legend placed")
        .rect
        .center();
    click_at(&mut h, &mut app, off);
    settle(&mut h, &mut app);
    assert_eq!(app.keyboard.open_menu(), None, "the click off closed it");
    let menu = owned(&["top_bar", "windows"]);
    let closed = seen(&mut h, &mut app);
    check_hidden(&closed, &menu, "a click off the menu");
    rejects("a ring kept through the click", || {
        check_hidden(&open, &menu, "a click off the menu")
    });
    // The next key shows it on the menu's control.
    press(&mut h, &mut app, UNBOUND, NONE);
    check_shown(&seen(&mut h, &mut app), &menu, NAVIGATION, "the next key");
}

/// The console opened from the keyboard, the ring on its landing.
fn console_by_keys() -> (App<MockSide>, Headless) {
    let (mut app, mut h) = fresh();
    reach(&mut h, &mut app, footer::FOOTER);
    press(&mut h, &mut app, Key::Enter, NONE);
    settle(&mut h, &mut app);
    let want = landing(&app, Window::Console);
    check_shown(
        &seen(&mut h, &mut app),
        &want,
        NAVIGATION,
        "the console by keys",
    );
    (app, h)
}

#[test]
fn mock_keyboard_nav_state_a_click_on_copy_hides_the_ring_and_enter_shows_it_there() {
    let (mut app, mut h) = console_by_keys();
    let before = seen(&mut h, &mut app);
    click_scope(&mut h, &mut app, console::COPY);
    let copy = owned(&[console::WINDOW, console::HEADER, console::COPY]);
    let clicked = seen(&mut h, &mut app);
    check_hidden(&clicked, &copy, "a click on Copy");
    assert_eq!(
        clicked.mode,
        KeyMode::Navigation,
        "R-450 A3's navigation mode"
    );
    // Enter shows it on Copy, orange, without acting: nothing is copied.
    let copied = press_copies(&mut h, &mut app, Key::Enter);
    assert!(!copied, "the first Enter copied");
    let shown = seen(&mut h, &mut app);
    check_shown(&shown, &copy, NAVIGATION, "Enter after the click");
    // The next Enter acts, as Copy's click.
    assert!(
        press_copies(&mut h, &mut app, Key::Enter),
        "the second Enter did not copy"
    );
    // Controls: a ring still drawn after the click, none after the key, and one off the focus the click left.
    rejects("a ring kept through the click", || {
        check_hidden(&before, &copy, "a click on Copy")
    });
    rejects("no ring after the key", || {
        check_shown(&clicked, &copy, NAVIGATION, "Enter")
    });
    let mut elsewhere = shown.clone();
    elsewhere.rings[0].0 = before.ring_at.expect("the landing placed");
    rejects("a ring off the focus", || {
        check_shown(&elsewhere, &copy, NAVIGATION, "Enter")
    });
}

#[test]
fn mock_keyboard_nav_state_a_click_on_the_figure_hides_the_ring_and_enter_shows_it_there() {
    let (mut app, mut h) = console_by_keys();
    let want = landing(&app, Window::Console);
    let before = seen(&mut h, &mut app);
    let centre = layout(&h).figure.center();
    click_at(&mut h, &mut app, centre);
    // The click pins a sample and leaves the focus where it was (R-456 B6).
    let clicked = seen(&mut h, &mut app);
    check_hidden(&clicked, &want, "a click on the Figure");
    press(&mut h, &mut app, Key::Enter, NONE);
    let shown = seen(&mut h, &mut app);
    check_shown(&shown, &want, NAVIGATION, "Enter after the click");
    rejects("a ring kept through the click", || {
        check_hidden(&before, &want, "a click on the Figure")
    });
    rejects("no ring after the key", || {
        check_shown(&clicked, &want, NAVIGATION, "Enter")
    });
    let mut elsewhere = shown.clone();
    elsewhere.rings[0].0 = elsewhere.rings[0].0.translate(egui::vec2(40.0, 0.0));
    rejects("a ring off the focus", || {
        check_shown(&elsewhere, &want, NAVIGATION, "Enter")
    });
}

#[test]
fn mock_keyboard_nav_state_a_letter_shortcut_after_a_click_shows_the_ring_and_acts() {
    let (mut app, mut h) = fresh();
    reach(&mut h, &mut app, FIGURE);
    let figure = owned(&[FIGURE]);
    let before = seen(&mut h, &mut app);
    check_shown(&before, &figure, NAVIGATION, "Tab to the Figure");
    let centre = layout(&h).figure.center();
    click_at(&mut h, &mut app, centre);
    let clicked = seen(&mut h, &mut app);
    check_hidden(&clicked, &figure, "a click on the Figure");
    assert!(!app.trajectory.listen);
    press(&mut h, &mut app, Key::L, NONE);
    assert!(app.trajectory.listen, "L acted");
    let shown = seen(&mut h, &mut app);
    check_shown(&shown, &figure, NAVIGATION, "L after the click");
    rejects("no ring after the letter", || {
        check_shown(&clicked, &figure, NAVIGATION, "L")
    });
    rejects("a ring kept through the click", || {
        check_hidden(&before, &figure, "the click")
    });
}

/// A drag on scope `id`'s place, the ring on first on `on`: hidden through the drag, the focus unmoved, and shown
/// there by the next Enter, which does not act.
fn drag_script(on: &str, id: &str) {
    let (mut app, mut h) = fresh();
    reach(&mut h, &mut app, on);
    let at = path_to(&app, on);
    let before = seen(&mut h, &mut app);
    check_shown(&before, &at, NAVIGATION, "the keys");
    let from = app
        .keyboard
        .place_of(id)
        .unwrap_or_else(|| panic!("{id} placed"))
        .rect
        .center();
    drag(&mut h, &mut app, from, egui::vec2(24.0, -12.0));
    let dragged = seen(&mut h, &mut app);
    check_hidden(&dragged, &at, &format!("a drag on {id}"));
    press(&mut h, &mut app, Key::Enter, NONE);
    check_shown(
        &seen(&mut h, &mut app),
        &at,
        NAVIGATION,
        "Enter after the drag",
    );
    rejects("a ring kept through the drag", || {
        check_hidden(&before, &at, "the drag")
    });
}

#[test]
fn mock_keyboard_nav_state_a_drag_on_a_slice_centre_slider_hides_the_ring() {
    drag_script(MANIFOLD_VIEW, mv::SLIDERS[0]);
}

#[test]
fn mock_keyboard_nav_state_a_drag_on_the_compass_hides_the_ring() {
    drag_script(COMPASS, COMPASS_VIEW);
}

/// Types `c` as a keyboard does: its key's press with its text, then the release.
fn type_char(h: &mut Headless, app: &mut App<MockSide>, c: char) {
    let key = Key::from_name(&c.to_uppercase().to_string()).expect("a letter key");
    let event = |pressed| Event::Key {
        key,
        physical_key: None,
        pressed,
        repeat: false,
        modifiers: NONE,
    };
    let _ = h.frame(app, vec![event(true), Event::Text(c.to_string())]);
    let _ = h.frame(app, vec![event(false)]);
}

#[test]
fn mock_keyboard_nav_state_a_click_on_the_search_field_types_with_no_ring_until_a_letter() {
    let (mut app, mut h) = console_by_keys();
    click_scope(&mut h, &mut app, console::SEARCH);
    let search = owned(&[console::WINDOW, console::HEADER, console::SEARCH]);
    let clicked = seen(&mut h, &mut app);
    check_hidden(&clicked, &search, "a click on the search field");
    assert_eq!(
        clicked.mode,
        KeyMode::Interaction,
        "the click starts typing"
    );
    assert_eq!(app.keyboard.typing(), Some(console::SEARCH));
    type_char(&mut h, &mut app, 'q');
    assert_eq!(app.windows.console.text, "q", "the letter typed");
    let blue = h.ctx.global_style().visuals.hyperlink_color;
    let typed = seen(&mut h, &mut app);
    check_shown(&typed, &search, blue, "a letter after the click");
    rejects("no ring after the letter", || {
        check_shown(&clicked, &search, blue, "the letter")
    });
    rejects("a ring drawn at the click", || {
        check_hidden(&typed, &search, "the click")
    });
}

#[test]
fn mock_keyboard_nav_state_enter_after_a_click_on_the_search_field_stops_typing() {
    // Enter while typing acts as typing does: it stops typing, the ring orange on the field (R-464).
    let (mut app, mut h) = console_by_keys();
    click_scope(&mut h, &mut app, console::SEARCH);
    let search = owned(&[console::WINDOW, console::HEADER, console::SEARCH]);
    let clicked = seen(&mut h, &mut app);
    check_hidden(&clicked, &search, "a click on the search field");
    press(&mut h, &mut app, Key::Enter, NONE);
    let stopped = seen(&mut h, &mut app);
    assert_eq!(stopped.mode, KeyMode::Navigation, "Enter stopped typing");
    assert_eq!(app.keyboard.typing(), None);
    check_shown(&stopped, &search, NAVIGATION, "Enter after the click");
    rejects("an Enter that only shows the ring while typing", || {
        assert_eq!(clicked.mode, KeyMode::Navigation)
    });
}

#[test]
fn mock_keyboard_nav_state_a_scroll_or_a_hover_leaves_the_ring() {
    let (mut app, mut h) = fresh();
    reach(&mut h, &mut app, FIGURE);
    let figure = owned(&[FIGURE]);
    let centre = layout(&h).figure.center();
    for events in [
        vec![Event::PointerMoved(centre)],
        vec![Event::PointerMoved(centre + egui::vec2(30.0, 10.0))],
        vec![Event::MouseWheel {
            unit: egui::MouseWheelUnit::Line,
            delta: egui::vec2(0.0, 1.0),
            modifiers: NONE,
            phase: egui::TouchPhase::Move,
        }],
    ] {
        let _ = h.frame(&mut app, events);
    }
    let kept = seen(&mut h, &mut app);
    check_shown(&kept, &figure, NAVIGATION, "a hover and a scroll");
    // Control: a click hides it.
    click_at(&mut h, &mut app, centre);
    let clicked = seen(&mut h, &mut app);
    rejects("a click that leaves the ring", || {
        check_shown(&clicked, &figure, NAVIGATION, "the click")
    });
}

#[test]
fn mock_keyboard_nav_state_only_presses_turn_it_on_and_off() {
    let (mut app, mut h) = fresh();
    reach(&mut h, &mut app, FIGURE);
    let centre = layout(&h).figure.center();
    // A pointer press turns it off; a key's release then leaves it off.
    let _ = h.frame(
        &mut app,
        vec![Event::PointerMoved(centre), button(centre, true)],
    );
    assert!(!app.keyboard.navigating(), "the press turned it off");
    let release = |key| Event::Key {
        key,
        physical_key: None,
        pressed: false,
        repeat: false,
        modifiers: NONE,
    };
    let _ = h.frame(&mut app, vec![release(Key::Tab)]);
    assert!(!app.keyboard.navigating(), "a key's release turned it on");
    // A key's press turns it on; the pointer's release then leaves it on.
    let _ = h.frame(&mut app, crate::capture::key(UNBOUND, NONE)[0].clone());
    assert!(app.keyboard.navigating(), "the key turned it on");
    let _ = h.frame(&mut app, vec![button(centre, false)]);
    assert!(
        app.keyboard.navigating(),
        "the pointer's release turned it off"
    );
    // A key egui gives as its own event (Cmd+C, X, V) or as text alone turns it on too.
    for event in [
        Event::Text("é".to_owned()),
        Event::Copy,
        Event::Cut,
        Event::Paste("p".to_owned()),
    ] {
        click_at(&mut h, &mut app, centre);
        assert!(!app.keyboard.navigating(), "the click turned it off");
        let what = format!("{event:?}");
        let _ = h.frame(&mut app, vec![event]);
        assert!(app.keyboard.navigating(), "{what} left it off");
    }
    let on = app.keyboard.navigating();
    rejects("a flag that never turns on", || assert!(!on));
}

#[test]
fn mock_keyboard_nav_state_the_hidden_layer_and_present_mode_follow_it() {
    // The egui layer hidden (F3): a click turns it off and a key on, though the layer takes no keys.
    let (mut app, mut h) = fresh();
    press(&mut h, &mut app, Key::Tab, NONE);
    press(&mut h, &mut app, Key::F3, NONE);
    assert!(!app.shown, "F3 hid the layer");
    assert!(app.keyboard.navigating());
    let centre = layout(&h).figure.center();
    click_at(&mut h, &mut app, centre);
    let off = app.keyboard.navigating();
    assert!(!off, "a click with the layer hidden left it on");
    press(&mut h, &mut app, UNBOUND, NONE);
    assert!(
        app.keyboard.navigating(),
        "a key with the layer hidden left it off"
    );
    rejects("a hidden layer that keeps the ring through a click", || {
        assert!(off)
    });
    // Present mode: Esc returns, the ring shown on Present, as any key press shows it.
    let (mut app, mut h) = fresh();
    app.present = true;
    click_at(&mut h, &mut app, centre);
    assert!(!app.keyboard.navigating());
    press(&mut h, &mut app, Key::Escape, NONE);
    assert!(!app.present, "Esc left present mode");
    let back = seen(&mut h, &mut app);
    assert_eq!(back.focus, path_to(&app, windows::export::PRESENT));
    assert!(back.navigating, "Esc left keyboard navigation off");
}

mod nav_state_ring {
    use crate::app::App;
    use crate::capture::{FORMAT, PIXELS_PER_POINT, SIZE};
    use crate::explore::breadcrumb::{self, NAVIGATION, RING_WIDTH};
    use crate::explore::{footer, trajectory, FIGURE};
    use crate::headless::Headless;
    use crate::layout::Layout;
    use crate::mock::MockEngine;
    use crate::side::{EngineSide, MockSide};
    use crate::windows::{self, console, REGISTRY};
    use eframe::egui::{self, Color32, Event, Key, Modifiers, PointerButton, Pos2, Rect, Vec2};
    use engine::contract::view_ui::{KeyMode, Window};

    const NONE: Modifiers = Modifiers::NONE;
    const SHIFT: Modifiers = Modifiers::SHIFT;
    const NAV: KeyMode = KeyMode::Navigation;
    const INTERACT: KeyMode = KeyMode::Interaction;
    /// A key no command binds and no widget reads.
    const UNBOUND: Key = Key::F12;

    /// Asserts that `check` panics: the check can fail.
    fn rejects(what: &str, check: impl FnOnce()) {
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(check));
        assert!(
            outcome.is_err(),
            "the check passed on {what}, which it must reject"
        );
    }

    type Rig = (App<MockSide>, Headless);

    fn fresh() -> Rig {
        let mut app = App::new(MockSide::new(MockEngine::frozen(), None), FORMAT);
        let mut h = Headless::new(SIZE, PIXELS_PER_POINT);
        for _ in 0..2 {
            let _ = h.frame(&mut app, Vec::new());
        }
        (app, h)
    }

    fn layout(h: &Headless) -> Layout {
        Layout::new(h.screen(), PIXELS_PER_POINT)
    }

    fn settle(h: &mut Headless, app: &mut App<MockSide>) {
        for _ in 0..8 {
            let _ = h.frame(app, Vec::new());
        }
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

    /// Presses and releases `key`, returning whether any frame asked for a copy to the clipboard.
    fn press(h: &mut Headless, app: &mut App<MockSide>, key: Key, modifiers: Modifiers) -> bool {
        let mut copied = false;
        for events in [
            vec![key_event(key, true, modifiers)],
            vec![key_event(key, false, modifiers)],
            Vec::new(),
        ] {
            let out = h.frame(app, events);
            copied |= out
                .platform_output
                .commands
                .iter()
                .any(|c| matches!(c, egui::OutputCommand::CopyText(_)));
        }
        copied
    }

    /// Types one letter as a keyboard does: its press with its text, then its release.
    fn type_letter(h: &mut Headless, app: &mut App<MockSide>, c: char) {
        let key = Key::from_name(&c.to_uppercase().to_string()).expect("a letter key");
        let _ = h.frame(
            app,
            vec![key_event(key, true, NONE), Event::Text(c.to_string())],
        );
        let _ = h.frame(app, vec![key_event(key, false, NONE)]);
        let _ = h.frame(app, Vec::new());
    }

    fn button(pos: Pos2, which: PointerButton, pressed: bool) -> Event {
        Event::PointerButton {
            pos,
            button: which,
            pressed,
            modifiers: NONE,
        }
    }

    /// A click of `which` at `pos`: move, press, release, then the pointer gone.
    fn click_with(h: &mut Headless, app: &mut App<MockSide>, pos: Pos2, which: PointerButton) {
        for events in [
            vec![Event::PointerMoved(pos)],
            vec![button(pos, which, true)],
            vec![button(pos, which, false)],
            vec![Event::PointerGone],
        ] {
            let _ = h.frame(app, events);
        }
        settle(h, app);
    }

    fn click(h: &mut Headless, app: &mut App<MockSide>, pos: Pos2) {
        click_with(h, app, pos, PointerButton::Primary);
    }

    /// Where scope `id` was placed last frame.
    fn place(app: &App<MockSide>, id: &str) -> Rect {
        app.keyboard
            .place_of(id)
            .unwrap_or_else(|| panic!("`{id}` not placed"))
            .rect
    }

    fn click_on(h: &mut Headless, app: &mut App<MockSide>, id: &str) {
        let at = place(app, id).center();
        click(h, app, at);
    }

    fn path_to(app: &App<MockSide>, id: &str) -> Vec<String> {
        app.keyboard.tree(app.view.mode).path_to(id)
    }

    fn owned(path: &[&str]) -> Vec<String> {
        path.iter().map(|s| (*s).to_owned()).collect()
    }

    /// What a frame shows of the keyboard layer.
    #[derive(Clone, Debug)]
    struct Seen {
        focus: Vec<String>,
        mode: KeyMode,
        /// The rings drawn, with their colours.
        rings: Vec<(Rect, Color32)>,
        /// Where the focused scope was placed, if it was.
        focus_rect: Option<Rect>,
        /// Whether the breadcrumb of the focus's path is drawn in the top bar.
        breadcrumb: bool,
    }

    fn flatten(shape: &egui::Shape, out: &mut Vec<egui::Shape>) {
        match shape {
            egui::Shape::Vec(v) => v.iter().for_each(|s| flatten(s, out)),
            other => out.push(other.clone()),
        }
    }

    fn blue(h: &Headless) -> Color32 {
        h.ctx.global_style().visuals.hyperlink_color
    }

    /// One more frame, and what it shows.
    fn seen(h: &mut Headless, app: &mut App<MockSide>) -> Seen {
        let out = h.frame(app, Vec::new());
        let blue = blue(h);
        let mut flat = Vec::new();
        for c in &out.shapes {
            flatten(&c.shape, &mut flat);
        }
        let rings = flat
            .into_iter()
            .filter_map(|s| match s {
                egui::Shape::Rect(r)
                    if r.stroke.width == RING_WIDTH
                        && (r.stroke.color == NAVIGATION || r.stroke.color == blue) =>
                {
                    Some((r.rect, r.stroke.color))
                }
                _ => None,
            })
            .collect();
        let crumb = breadcrumb::text(app.keyboard.tree(app.view.mode), &app.view.focus);
        let top = layout(h).top_bar;
        let ppp = f64::from(PIXELS_PER_POINT);
        let breadcrumb = !crumb.is_empty()
            && h.names(&out).iter().any(|n| {
                n.name.contains(&crumb)
                    && n.rect.is_some_and(|r| {
                        // Its bounds, x0 y0 x1 y1 in pixels: the centre in the top bar.
                        let c = Pos2::new(
                            ((r[0] + r[2]) / 2.0 / ppp) as f32,
                            ((r[1] + r[3]) / 2.0 / ppp) as f32,
                        );
                        top.contains(c)
                    })
            });
        let focus_rect = app
            .view
            .focus
            .path
            .last()
            .and_then(|id| app.keyboard.place_of(id))
            .map(|p| p.rect);
        Seen {
            focus: app.view.focus.path.clone(),
            mode: app.view.focus.mode,
            rings,
            focus_rect,
            breadcrumb,
        }
    }

    /// No ring and no breadcrumb path, the focus on `want`.
    fn check_hidden(s: &Seen, want: &[String], what: &str) {
        assert_eq!(s.focus, want, "{what}: the focus");
        assert!(s.rings.is_empty(), "{what}: a ring drawn: {:?}", s.rings);
        assert!(!s.breadcrumb, "{what}: the breadcrumb's path drawn");
    }

    /// One ring, in `colour`, on the focused scope `want`, and the breadcrumb drawn.
    fn check_shown(s: &Seen, want: &[String], colour: Color32, what: &str) {
        assert_eq!(s.focus, want, "{what}: the focus");
        let at = s
            .focus_rect
            .unwrap_or_else(|| panic!("{what}: the focus not placed"));
        assert_eq!(s.rings.len(), 1, "{what}: rings {:?}", s.rings);
        let (ring, c) = s.rings[0];
        assert_eq!(c, colour, "{what}: the ring's colour");
        assert!(
            at.expand(2.0).contains_rect(ring) && ring.expand(2.0).contains_rect(at),
            "{what}: the ring {ring:?} is not on the focus {at:?}"
        );
        assert!(s.breadcrumb, "{what}: no breadcrumb path drawn");
    }

    /// Tabs until the focus is the big scope `big`.
    fn tab_to(h: &mut Headless, app: &mut App<MockSide>, big: &str) {
        for _ in 0..16 {
            if app.view.focus.path == [big] {
                return;
            }
            press(h, app, Key::Tab, NONE);
        }
        panic!("Tab never reached {big}");
    }

    /// Reaches scope `id` by keys: Tab to its big scope, then at each level Enter and the arrows.
    fn reach(h: &mut Headless, app: &mut App<MockSide>, id: &str) {
        let target = path_to(app, id);
        assert!(!target.is_empty(), "no scope {id}");
        tab_to(h, app, &target[0]);
        for depth in 1..target.len() {
            press(h, app, Key::Enter, NONE);
            settle(h, app);
            for _ in 0..40 {
                if app.view.focus.path.get(depth) == Some(&target[depth]) {
                    break;
                }
                let before = app.view.focus.path.clone();
                press(h, app, Key::ArrowRight, NONE);
                if app.view.focus.path == before {
                    press(h, app, Key::ArrowDown, NONE);
                }
            }
            assert_eq!(
                app.view.focus.path[..=depth],
                target[..=depth],
                "the keys to {id}"
            );
        }
    }

    fn landing(app: &App<MockSide>, window: Window) -> Vec<String> {
        app.keyboard
            .tree(app.view.mode)
            .window_landing(windows::entry(window).scope)
    }

    #[test]
    fn it_starts_off_and_a_key_turns_it_on_outside_the_contract() {
        let (mut app, mut h) = fresh();
        assert!(!app.keyboard.navigating(), "the GUI starts with it on");
        let start = seen(&mut h, &mut app);
        check_hidden(&start, &[], "at start");
        // Enter at start, no focus set: it turns keyboard navigation on and acts on nothing, so draws nothing.
        // ViewUI is the contract's UI state; its keyboard part is the focus, and its mode (gui_state_contract §2).
        let view0 = (app.view.focus.clone(), app.view.mode);
        let snap0 = app.snapshot().clone();
        let log0 = app.console().len();
        press(&mut h, &mut app, Key::Enter, NONE);
        settle(&mut h, &mut app);
        assert!(app.keyboard.navigating(), "Enter left it off");
        assert_eq!(
            (app.view.focus.clone(), app.view.mode),
            view0,
            "Enter at start changed ViewUI"
        );
        check_hidden(&seen(&mut h, &mut app), &[], "Enter at start");
        // The flag is the GUI's own: it changed, and ViewUI, the snapshot and the log did not (gui_state_contract §2).
        assert_eq!(app.snapshot(), &snap0, "turning it on changed the snapshot");
        assert_eq!(app.console().len(), log0, "turning it on logged");
        // Control: the next Tab lands on the top bar with the ring.
        press(&mut h, &mut app, Key::Tab, NONE);
        let tabbed = seen(&mut h, &mut app);
        check_shown(&tabbed, &owned(&["top_bar"]), NAVIGATION, "Tab");
        rejects("a GUI that starts with the ring", || {
            check_hidden(&tabbed, &owned(&["top_bar"]), "Tab")
        });
        // Control of the ViewUI check: the Tab, which moves the focus, is seen there.
        rejects("a key that changed ViewUI", || {
            assert_eq!(
                (app.view.focus.clone(), app.view.mode),
                view0,
                "the Tab changed ViewUI"
            )
        });
    }

    #[test]
    fn any_key_turns_it_on_where_the_focus_is() {
        // With the focus on the Figure and the ring hidden by a click, an unbound key shows it there, orange.
        let (mut app, mut h) = fresh();
        tab_to(&mut h, &mut app, FIGURE);
        let figure = layout(&h).figure;
        click(&mut h, &mut app, figure.center());
        let clicked = seen(&mut h, &mut app);
        check_hidden(&clicked, &owned(&[FIGURE]), "a click on the Figure");
        press(&mut h, &mut app, UNBOUND, NONE);
        let keyed = seen(&mut h, &mut app);
        check_shown(&keyed, &owned(&[FIGURE]), NAVIGATION, "an unbound key");
        rejects("no ring after the key", || {
            check_shown(&clicked, &owned(&[FIGURE]), NAVIGATION, "the key")
        });
        rejects("the ring kept through the click", || {
            check_hidden(&keyed, &owned(&[FIGURE]), "the click")
        });
    }

    /// The four kinds of entry point, each opened with keyboard navigation already on, then by the mouse.
    fn mouse_open(h: &mut Headless, app: &mut App<MockSide>, opener: &str) {
        if opener == footer::FOOTER {
            let f = layout(h).footer;
            click(h, app, Pos2::new(f.min.x + 40.0, f.center().y));
            settle(h, app);
            return;
        }
        let tree = app.keyboard.tree(app.view.mode);
        if let Some(menu) = tree
            .parent(opener)
            .filter(|m| tree.get(m).is_some_and(|s| s.menu))
        {
            click_on(h, app, menu);
            settle(h, app);
        }
        click_on(h, app, opener);
        settle(h, app);
    }

    #[test]
    fn a_mouse_open_leaves_it_off_whatever_it_was() {
        let chart_builder = REGISTRY
            .iter()
            .find(|e| e.window == Window::ChartBuilder)
            .unwrap();
        for (name, opener, window) in [
            ("the footer", footer::FOOTER, Window::Console),
            ("the top bar's Profiler…", "profiler", Window::Profiler),
            (
                "Windows › Chart builder",
                chart_builder.menu_entry,
                Window::ChartBuilder,
            ),
            ("IC Inspector…", trajectory::INSPECTOR, Window::Inspector),
        ] {
            // Keyboard navigation on first, the ring on the top bar; then the mouse opens the window.
            let (mut app, mut h) = fresh();
            press(&mut h, &mut app, Key::Tab, NONE);
            check_shown(
                &seen(&mut h, &mut app),
                &owned(&["top_bar"]),
                NAVIGATION,
                "Tab",
            );
            mouse_open(&mut h, &mut app, opener);
            assert!(app.is_open(window), "{name}: not opened by the mouse");
            let want = landing(&app, window);
            let by_mouse = seen(&mut h, &mut app);
            check_hidden(&by_mouse, &want, name);
            // Control: opened from the keyboard, the ring on the landing.
            let (mut app, mut h) = fresh();
            if opener == footer::FOOTER {
                press(&mut h, &mut app, Key::Tab, SHIFT);
                assert_eq!(app.view.focus.path, [footer::FOOTER], "Shift+Tab");
            } else {
                reach(&mut h, &mut app, opener);
            }
            press(&mut h, &mut app, Key::Enter, NONE);
            settle(&mut h, &mut app);
            assert!(app.is_open(window), "{name}: not opened by keys");
            let by_keys = seen(&mut h, &mut app);
            check_shown(&by_keys, &want, NAVIGATION, &format!("{name} by keys"));
            rejects(&format!("{name}: the ring at a mouse open"), || {
                check_hidden(&by_keys, &want, name)
            });
            rejects(&format!("{name}: no ring at a keyboard open"), || {
                check_shown(&by_mouse, &want, NAVIGATION, name)
            });
        }
    }

    /// Presses Esc until `window` closes, at most four times: how many it took, and what the frame then shows.
    fn escs_to_close(h: &mut Headless, app: &mut App<MockSide>, window: Window) -> (usize, Seen) {
        for n in 1..=4 {
            let _ = press(h, app, Key::Escape, NONE);
            settle(h, app);
            if !app.is_open(window) {
                return (n, seen(h, app));
            }
        }
        panic!("four Escs did not close {window:?}");
    }

    #[test]
    fn esc_closes_a_mouse_opened_window_as_from_the_keyboard_and_shows_the_ring_on_its_opener() {
        for (opener, window) in [
            (footer::FOOTER, Window::Console),
            ("profiler", Window::Profiler),
        ] {
            // Opened by keys: the Escs that close it from its landing.
            let (mut app, mut h) = fresh();
            if opener == footer::FOOTER {
                let _ = press(&mut h, &mut app, Key::Tab, SHIFT);
            } else {
                reach(&mut h, &mut app, opener);
            }
            let _ = press(&mut h, &mut app, Key::Enter, NONE);
            settle(&mut h, &mut app);
            assert!(app.is_open(window), "{opener}: not opened by keys");
            let (by_keys, _) = escs_to_close(&mut h, &mut app, window);
            // Opened by the mouse: Esc acts with keyboard navigation off, no press first needed to show the ring, so the
            // same Escs close it.
            let (mut app, mut h) = fresh();
            mouse_open(&mut h, &mut app, opener);
            assert!(app.is_open(window), "{opener}: not opened");
            assert!(
                !app.keyboard.navigating(),
                "{opener}: a mouse open left it on"
            );
            let opened = seen(&mut h, &mut app);
            let (by_mouse, closed) = escs_to_close(&mut h, &mut app, window);
            assert_eq!(
                by_mouse, by_keys,
                "{opener}: Escs to close it opened by the mouse, and by keys"
            );
            if window == Window::Console {
                assert_eq!(by_mouse, 1, "the console's landing: one Esc closes it");
            }
            // Esc is a key press: the ring shows where the focus now is, the opener.
            let back = path_to(&app, opener);
            check_shown(&closed, &back, NAVIGATION, "after Esc");
            rejects("the window still open", || {
                check_shown(&opened, &back, NAVIGATION, "after Esc")
            });
        }
    }

    /// The console opened from the keyboard (Shift+Tab to the footer, Enter), a warning logged so the log has an entry.
    fn console_by_keys() -> Rig {
        let (mut app, mut h) = fresh();
        app.side().engine().raise_warning();
        settle(&mut h, &mut app);
        press(&mut h, &mut app, Key::Tab, SHIFT);
        press(&mut h, &mut app, Key::Enter, NONE);
        settle(&mut h, &mut app);
        assert!(app.console_open, "the console opened");
        let want = landing(&app, Window::Console);
        check_shown(&seen(&mut h, &mut app), &want, NAVIGATION, "the console");
        (app, h)
    }

    #[test]
    fn enter_after_a_click_on_copy_shows_the_ring_and_copies_nothing() {
        let (mut app, mut h) = console_by_keys();
        click_on(&mut h, &mut app, console::COPY);
        let copy = path_to(&app, console::COPY);
        let clicked = seen(&mut h, &mut app);
        assert_eq!(clicked.mode, NAV, "the click on Copy");
        check_hidden(&clicked, &copy, "a click on Copy");
        let copied = press(&mut h, &mut app, Key::Enter, NONE);
        assert!(!copied, "the first Enter after the click copied");
        let shown = seen(&mut h, &mut app);
        check_shown(&shown, &copy, NAVIGATION, "Enter after the click");
        // Control: the next Enter acts, as Enter on Copy does.
        assert!(
            press(&mut h, &mut app, Key::Enter, NONE),
            "the second Enter did not copy"
        );
        rejects("a ring drawn at the click", || {
            check_hidden(&shown, &copy, "a click")
        });
    }

    /// After a click that leaves the focus where it was, `key` acts exactly as from that focus with the ring on, and shows
    /// the ring where the focus lands.
    fn after_a_click(
        key: Key,
        modifiers: Modifiers,
        setup: impl Fn(&mut Headless, &mut App<MockSide>),
    ) -> (Seen, Seen) {
        // The control: the same key with the ring on, no click.
        let (mut app, mut h) = fresh();
        setup(&mut h, &mut app);
        press(&mut h, &mut app, key, modifiers);
        settle(&mut h, &mut app);
        let keyed = seen(&mut h, &mut app);
        // The script: a click on the figure first, which moves no focus.
        let (mut app, mut h) = fresh();
        setup(&mut h, &mut app);
        let before = app.view.focus.path.clone();
        let figure = layout(&h).figure;
        click(&mut h, &mut app, figure.center());
        let clicked = seen(&mut h, &mut app);
        check_hidden(&clicked, &before, "the click on the figure");
        press(&mut h, &mut app, key, modifiers);
        settle(&mut h, &mut app);
        (keyed, seen(&mut h, &mut app))
    }

    #[test]
    fn after_a_click_each_key_acts_as_always_and_shows_the_ring() {
        let on_top_bar = |h: &mut Headless, app: &mut App<MockSide>| tab_to(h, app, "top_bar");
        let in_top_bar = |h: &mut Headless, app: &mut App<MockSide>| {
            tab_to(h, app, "top_bar");
            press(h, app, Key::Enter, NONE);
        };
        for (what, key, modifiers, in_scope) in [
            ("Tab", Key::Tab, NONE, false),
            ("Shift+Tab", Key::Tab, SHIFT, false),
            ("→", Key::ArrowRight, NONE, true),
            ("↓", Key::ArrowDown, NONE, false),
        ] {
            let (keyed, after) = if in_scope {
                after_a_click(key, modifiers, in_top_bar)
            } else {
                after_a_click(key, modifiers, on_top_bar)
            };
            // The key moved on from the focus the click left, as it does with the ring on.
            check_shown(&keyed, &keyed.focus, NAVIGATION, what);
            check_shown(&after, &keyed.focus, NAVIGATION, what);
            rejects(&format!("{what}: a GUI with no ring after it"), || {
                check_hidden(&after, &keyed.focus, what)
            });
        }
        // `?` opens the shortcuts and turns it on.
        let (mut app, mut h) = fresh();
        tab_to(&mut h, &mut app, "top_bar");
        let figure = layout(&h).figure;
        click(&mut h, &mut app, figure.center());
        assert!(!app.keyboard.navigating(), "the click left it on");
        press(&mut h, &mut app, Key::Questionmark, SHIFT);
        assert!(app.keyboard.shortcuts_open, "? did not open the shortcuts");
        assert!(app.keyboard.navigating(), "? left it off");
        press(&mut h, &mut app, Key::Escape, NONE);
        assert!(!app.keyboard.shortcuts_open, "Esc did not close them");
    }

    #[test]
    fn a_letter_after_a_click_on_the_figure_acts_and_shows_the_ring() {
        // L on the Figure scope toggles listening (§G3's letter shortcuts act in either mode).
        let (mut app, mut h) = fresh();
        tab_to(&mut h, &mut app, FIGURE);
        let figure = layout(&h).figure;
        click(&mut h, &mut app, figure.center());
        let clicked = seen(&mut h, &mut app);
        check_hidden(&clicked, &owned(&[FIGURE]), "a click on the Figure");
        let listen = app.trajectory.listen;
        press(&mut h, &mut app, Key::L, NONE);
        assert_ne!(app.trajectory.listen, listen, "L did not act");
        let shown = seen(&mut h, &mut app);
        check_shown(&shown, &owned(&[FIGURE]), NAVIGATION, "L after the click");
        rejects("no ring after the letter", || {
            check_shown(&clicked, &owned(&[FIGURE]), NAVIGATION, "L")
        });
    }

    #[test]
    fn a_secondary_click_and_a_title_bar_drag_hide_it_a_scroll_and_a_hover_do_not() {
        // A secondary click on the legend.
        let (mut app, mut h) = fresh();
        tab_to(&mut h, &mut app, "top_bar");
        let legend = layout(&h).legend;
        click_with(&mut h, &mut app, legend.center(), PointerButton::Secondary);
        assert!(
            !app.keyboard.navigating(),
            "a secondary click left keyboard navigation on"
        );
        let right = seen(&mut h, &mut app);
        check_hidden(&right, &owned(&["top_bar"]), "a secondary click");
        // A drag on the Profiler's title bar, the window opened by keys.
        let (mut app, mut h) = fresh();
        reach(&mut h, &mut app, "profiler");
        press(&mut h, &mut app, Key::Enter, NONE);
        settle(&mut h, &mut app);
        let scope = windows::entry(Window::Profiler).scope;
        let want = landing(&app, Window::Profiler);
        let before = seen(&mut h, &mut app);
        check_shown(&before, &want, NAVIGATION, "the Profiler by keys");
        let win = place(&app, scope);
        let from = Pos2::new(win.center().x, win.min.y + 8.0);
        for events in [
            vec![Event::PointerMoved(from)],
            vec![button(from, PointerButton::Primary, true)],
            vec![Event::PointerMoved(from + Vec2::new(-20.0, 10.0))],
            vec![Event::PointerMoved(from + Vec2::new(-40.0, 20.0))],
            vec![button(
                from + Vec2::new(-40.0, 20.0),
                PointerButton::Primary,
                false,
            )],
            vec![Event::PointerGone],
        ] {
            let _ = h.frame(&mut app, events);
        }
        settle(&mut h, &mut app);
        let dragged = seen(&mut h, &mut app);
        assert!(
            app.is_open(Window::Profiler),
            "the drag closed the Profiler"
        );
        check_hidden(&dragged, &want, "a drag on the title bar");
        rejects("the ring kept through the drag", || {
            check_hidden(&before, &want, "a drag")
        });
        // A hover and a scroll over the figure leave the ring on.
        let (mut app, mut h) = fresh();
        tab_to(&mut h, &mut app, "top_bar");
        let figure = layout(&h).figure;
        for events in [
            vec![Event::PointerMoved(figure.center())],
            vec![Event::PointerMoved(figure.center() + Vec2::new(30.0, 10.0))],
            vec![Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: Vec2::new(0.0, 40.0),
                phase: egui::TouchPhase::Move,
                modifiers: NONE,
            }],
            vec![Event::PointerGone],
        ] {
            let _ = h.frame(&mut app, events);
        }
        settle(&mut h, &mut app);
        let scrolled = seen(&mut h, &mut app);
        check_shown(
            &scrolled,
            &owned(&["top_bar"]),
            NAVIGATION,
            "a hover and a scroll",
        );
        // Control: a click there hides it.
        click(&mut h, &mut app, figure.center());
        let clicked = seen(&mut h, &mut app);
        rejects("a click that keeps the ring", || {
            check_shown(&clicked, &owned(&["top_bar"]), NAVIGATION, "a click")
        });
    }

    #[test]
    fn a_clicked_search_field_shows_its_ring_on_the_first_key() {
        let search = |app: &App<MockSide>| path_to(app, console::SEARCH);
        // A letter: it goes in and shows the ring blue on the field.
        let (mut app, mut h) = console_by_keys();
        click_on(&mut h, &mut app, console::SEARCH);
        let clicked = seen(&mut h, &mut app);
        assert_eq!(clicked.mode, INTERACT, "a click on the field does not type");
        check_hidden(&clicked, &search(&app), "a click on the search field");
        type_letter(&mut h, &mut app, 'q');
        assert_eq!(app.windows.console.text, "q", "the letter not in the field");
        let typed = seen(&mut h, &mut app);
        let b = blue(&h);
        check_shown(&typed, &search(&app), b, "a letter");
        rejects("a ring drawn at the click", || {
            check_shown(&clicked, &search(&app), b, "the click")
        });
        rejects("an orange ring while typing", || {
            check_shown(&typed, &search(&app), NAVIGATION, "typing")
        });
        // Esc or Enter first: typing stops, the text kept, the ring orange on the field.
        for k in [Key::Escape, Key::Enter] {
            let (mut app, mut h) = console_by_keys();
            click_on(&mut h, &mut app, console::SEARCH);
            type_letter(&mut h, &mut app, 'q');
            // A second click on the field hides the ring again, still typing.
            click_on(&mut h, &mut app, console::SEARCH);
            check_hidden(&seen(&mut h, &mut app), &search(&app), "the second click");
            let _ = press(&mut h, &mut app, k, NONE);
            let after = seen(&mut h, &mut app);
            assert_eq!(after.mode, NAV, "{k:?} did not stop typing");
            assert_eq!(app.windows.console.text, "q", "{k:?} lost the text");
            check_shown(&after, &search(&app), NAVIGATION, &format!("{k:?}"));
        }
        // Tab first: it leaves the field, the ring orange where the focus lands.
        let (mut app, mut h) = console_by_keys();
        click_on(&mut h, &mut app, console::SEARCH);
        let _ = press(&mut h, &mut app, Key::Tab, NONE);
        let after = seen(&mut h, &mut app);
        assert_ne!(after.focus, search(&app), "Tab stayed on the field");
        check_shown(
            &after,
            &after.focus,
            NAVIGATION,
            "Tab from the clicked field",
        );
    }

    #[test]
    fn the_console_opening_on_an_error_leaves_it_as_it_was() {
        // Off: the console opens by itself, no ring.
        let (mut app, mut h) = fresh();
        app.side().engine().raise_error();
        settle(&mut h, &mut app);
        assert!(app.console_open, "an error did not open the console");
        assert!(!app.keyboard.navigating(), "an error turned it on");
        check_hidden(&seen(&mut h, &mut app), &[], "the console on an error");
        // On: the ring stays where it was.
        let (mut app, mut h) = fresh();
        tab_to(&mut h, &mut app, FIGURE);
        app.side().engine().raise_error();
        settle(&mut h, &mut app);
        assert!(app.console_open, "an error did not open the console");
        let on = seen(&mut h, &mut app);
        check_shown(
            &on,
            &owned(&[FIGURE]),
            NAVIGATION,
            "the console on an error",
        );
        rejects("a GUI that hides it on an error", || {
            check_hidden(&on, &owned(&[FIGURE]), "an error")
        });
    }
}
