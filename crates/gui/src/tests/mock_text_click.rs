//! The text-click audit (render_gui_spec §G3): a click on a text input starts typing in it, on every page and in every
//! window, and a click anywhere else lands in navigation mode. Every text field in each mode's scope tree is found from
//! the tree itself (the console's search field, the Stain library's filter, the Run window's fields and the Export
//! window's path), drawn, and clicked: the keyboard's focus is on it in interaction mode, egui's text focus on its
//! widget, and a letter types; Tab then leaves it for the next scope in navigation mode, the text kept, and Esc stops
//! typing on the field. Each check also runs on an input it must reject, through `rejects`. The tests' names carry
//! `mock_reachability`, the audit's acceptance filter.

use eframe::egui::{vec2, Event, Key, Modifiers, PointerButton, Pos2};
use engine::contract::view_ui::{KeyMode, Mode, Window};

use super::support::{click_scope, headless, mock_app, press, rejects};
use crate::app::App;
use crate::capture::{PIXELS_PER_POINT, SIZE};
use crate::explore::manifold_view;
use crate::headless::Headless;
use crate::keyboard::scopes::{ScopeId, ScopeTree};
use crate::side::MockSide;
use crate::windows::{self, console, inspector, run};

const NONE: Modifiers = Modifiers::NONE;

/// Every text field in `tree`, depth first in registration order.
fn text_fields(tree: &ScopeTree) -> Vec<ScopeId> {
    let mut found = Vec::new();
    let mut stack: Vec<ScopeId> = tree.children(None).into_iter().rev().collect();
    while let Some(id) = stack.pop() {
        if tree.get(id).is_some_and(|s| s.text) {
            found.push(id);
        }
        stack.extend(tree.children(Some(id)).into_iter().rev());
    }
    found
}

/// The text of field `id`, from the state that owns it.
fn text_of(app: &App<MockSide>, id: &str) -> String {
    if id == console::SEARCH {
        return app.windows.console.text.clone();
    }
    if id == crate::stain::FILTER {
        return app.stain.library.filter.clone();
    }
    if id == windows::export::PATH {
        return app.windows.export.path.clone();
    }
    if id == run::T_TEXT {
        return app.windows.run.t_text.clone();
    }
    if id == run::SPLIT_TAU.id {
        return app.windows.run.tau_text.clone();
    }
    if id == crate::windows::console::COMMAND {
        return app.windows.console.command.clone();
    }
    if id == run::DELTA_SYNC {
        return app.windows.run.delta_text.clone();
    }
    if id == inspector::ic_file::PATH.0 {
        return app.windows.inspector.ic_path.clone();
    }
    if let Some((_, _, knob)) = run::QUALITY_FIELDS.iter().find(|(k, _, _)| *k == id) {
        let i = crate::windows::quality::Knob::ALL
            .iter()
            .position(|k| k == knob)
            .expect("a knob");
        return app.windows.run.quality.text[i].clone();
    }
    let i = run::FIELDS
        .iter()
        .chain([&run::CEILING])
        .position(|f| f.id == id)
        .unwrap_or_else(|| panic!("no state for the text field `{id}`"));
    app.windows.run.text[i].clone()
}

fn settle(h: &mut Headless, app: &mut App<MockSide>) {
    for _ in 0..4 {
        let _ = h.frame(app, Vec::new());
    }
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

/// The app in `mode` with field `id` drawn on screen: its window opened, and the window scrolled to it (the focus on
/// it, in navigation mode, then off it again, so the click is what moves it).
fn with_field_drawn(mode: Mode, id: ScopeId) -> (App<MockSide>, Headless) {
    let mut app = mock_app();
    let mut h = headless();
    app.view.mode = mode;
    settle(&mut h, &mut app);
    let tree = app.keyboard.tree(mode);
    let path = tree.path_to(id);
    if let Some(window) = tree.window_of(&path) {
        let e = windows::REGISTRY
            .iter()
            .find(|e| e.scope == window)
            .expect("a registered window");
        let ctx = h.ctx.clone();
        app.open_window(&ctx, e.window, None);
        // The IC file field is drawn in Create & locate alone.
        app.windows.inspector.create |= id == inspector::ic_file::PATH.0;
        settle(&mut h, &mut app);
    }
    app.view.focus.path = path;
    settle(&mut h, &mut app);
    app.view.focus.path.clear();
    settle(&mut h, &mut app);
    (app, h)
}

/// Whether egui's text focus is on field `id`'s widget.
fn egui_holds(h: &Headless, app: &App<MockSide>, id: &str) -> bool {
    let widget = app.keyboard.place_of(id).and_then(|p| p.widget);
    widget.is_some() && h.ctx.memory(|m| m.focused()) == widget
}

/// Asserts that Tab left the field at `path`: the focus elsewhere, in navigation mode (§G3, R-409 G5).
fn check_left(left: &(Vec<String>, KeyMode), path: &[String], what: &str) {
    assert_ne!(left.0, path, "{what}: Tab left the field");
    assert_eq!(left.1, KeyMode::Navigation, "{what}: Tab's landing");
}

/// The text fields of `mode`'s tree once a frame of it is drawn (the Stain library's filter joins it on its page).
fn fields_of(mode: Mode) -> Vec<ScopeId> {
    let mut app = mock_app();
    let mut h = headless();
    app.view.mode = mode;
    settle(&mut h, &mut app);
    text_fields(app.keyboard.tree(mode))
}

/// Asserts that `found`, `mode`'s text fields, holds every text input drawn on that page and in its windows.
fn check_found(found: &[ScopeId], mode: Mode) {
    assert!(found.contains(&console::SEARCH), "{found:?}");
    assert!(found.contains(&windows::export::PATH), "{found:?}");
    for f in run::FIELDS.iter().chain([&run::CEILING, &run::SPLIT_TAU]) {
        assert!(found.contains(&f.id), "{} missing from {found:?}", f.id);
    }
    let filter = found.contains(&crate::stain::FILTER);
    assert_eq!(filter, mode == Mode::Stain, "the filter on {mode:?}");
}

#[test]
fn mock_reachability_text_click_finds_every_text_field() {
    for mode in [Mode::Explore, Mode::Stain] {
        check_found(&fields_of(mode), mode);
    }
    rejects("a walk of the top level alone", || {
        let tree = mock_app();
        let tree = tree.keyboard.tree(Mode::Stain);
        let top: Vec<ScopeId> = tree
            .children(None)
            .into_iter()
            .filter(|id| tree.get(id).is_some_and(|s| s.text))
            .collect();
        check_found(&top, Mode::Stain)
    });
    rejects("the Explore page's fields read as the Stain page's", || {
        check_found(&fields_of(Mode::Explore), Mode::Stain)
    });
}

#[test]
fn mock_reachability_text_click_every_field_types_on_a_click_and_tab_leaves_it() {
    for mode in [Mode::Explore, Mode::Stain] {
        for id in fields_of(mode) {
            let what = format!("{id} on {mode:?}");
            let (mut app, mut h) = with_field_drawn(mode, id);
            let before = text_of(&app, id);
            click_scope(&mut h, &mut app, id);
            let path = app.keyboard.tree(mode).path_to(id);
            let got = (app.view.focus.path.clone(), app.view.focus.mode);
            assert_eq!(got, (path.clone(), KeyMode::Interaction), "{what}: a click");
            rejects("a click landing in navigation mode on a text field", || {
                assert_eq!(got, (path.clone(), KeyMode::Navigation))
            });
            assert!(egui_holds(&h, &app, id), "{what}: egui's focus");
            type_char(&mut h, &mut app, 'q');
            let typed = text_of(&app, id);
            assert_eq!(typed, format!("{before}q"), "{what}: typed at once");
            rejects("a field that types nothing", || assert_eq!(typed, before));
            // Tab leaves it, in navigation mode, the text kept; the next letter is not the field's.
            press(&mut h, &mut app, Key::Tab, NONE);
            let left = (app.view.focus.path.clone(), app.view.focus.mode);
            check_left(&left, &path, &what);
            assert!(!egui_holds(&h, &app, id), "{what}: egui kept the focus");
            type_char(&mut h, &mut app, 'r');
            assert_eq!(text_of(&app, id), typed, "{what}: typed after Tab");
            rejects("a Tab the field took", || {
                check_left(&(path.clone(), KeyMode::Interaction), &path, "control")
            });
        }
    }
}

#[test]
fn mock_reachability_text_click_esc_stops_typing_on_the_field() {
    let (mut app, mut h) = with_field_drawn(Mode::Stain, crate::stain::FILTER);
    click_scope(&mut h, &mut app, crate::stain::FILTER);
    type_char(&mut h, &mut app, 'a');
    press(&mut h, &mut app, Key::Escape, NONE);
    let path = app.keyboard.tree(Mode::Stain).path_to(crate::stain::FILTER);
    let got = (app.view.focus.path.clone(), app.view.focus.mode);
    assert_eq!(got, (path.clone(), KeyMode::Navigation), "Esc while typing");
    rejects("an Esc that went up a scope", || {
        assert_eq!(got.0, path[..1].to_vec())
    });
    assert_eq!(app.stain.library.filter, "a", "Esc kept the text");
    assert!(app.keyboard.typing().is_none(), "still typing after Esc");
}

/// Drags from `from` to `to`, a frame for each step, as a mouse does.
fn drag(h: &mut Headless, app: &mut App<MockSide>, from: Pos2, to: Pos2) {
    let button = |pos, pressed| Event::PointerButton {
        pos,
        button: PointerButton::Primary,
        pressed,
        modifiers: NONE,
    };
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

/// The Explore page with the focus on value `id`, in interaction mode, as Enter on it leaves it.
fn interacting_on(id: ScopeId) -> (App<MockSide>, Headless, Vec<String>) {
    let mut app = mock_app();
    let mut h = headless();
    settle(&mut h, &mut app);
    let path = app.keyboard.tree(Mode::Explore).path_to(id);
    app.view.focus.path = path.clone();
    app.view.focus.mode = KeyMode::Interaction;
    settle(&mut h, &mut app);
    (app, h, path)
}

/// Asserts that `got`, a focus path and mode, is on `path` in navigation mode.
fn check_navigating(got: &(Vec<String>, KeyMode), path: &[String], what: &str) {
    assert_eq!(got, &(path.to_vec(), KeyMode::Navigation), "{what}");
}

fn at_focus(app: &App<MockSide>) -> (Vec<String>, KeyMode) {
    (app.view.focus.path.clone(), app.view.focus.mode)
}

/// Interaction mode on a z₀ value, then a click on the Figure: navigation mode, the focus still on the value (R-456;
/// B6).
#[test]
fn mock_reachability_text_click_a_click_off_a_text_input_ends_interaction_on_a_value() {
    let id = manifold_view::SLIDERS[0];
    let (mut app, mut h, path) = interacting_on(id);
    let figure = app
        .keyboard
        .place_of(crate::explore::FIGURE)
        .expect("the figure")
        .rect;
    for events in crate::capture::click(figure.left_top() + vec2(8.0, 8.0)) {
        let _ = h.frame(&mut app, events);
    }
    settle(&mut h, &mut app);
    check_navigating(&at_focus(&app), &path, "a click on the Figure");
    rejects("interaction mode surviving the click", || {
        check_navigating(&(path.clone(), KeyMode::Interaction), &path, "control")
    });
}

/// A drag on a Slice centre slider while another scope (τ₁) is in interaction mode: navigation mode, the focus still on
/// τ₁ (R-456; B6).
#[test]
fn mock_reachability_text_click_a_drag_on_a_slider_ends_interaction_elsewhere() {
    let (mut app, mut h, path) = interacting_on(manifold_view::TAU1);
    let slider = app
        .keyboard
        .place_of(manifold_view::SLIDERS[0])
        .expect("the slider placed")
        .rect;
    assert!(slider.width() > 20.0, "the slider drawn: {slider:?}");
    let from = slider.left_center() + vec2(slider.width() * 0.3, 0.0);
    drag(
        &mut h,
        &mut app,
        from,
        from + vec2(slider.width() * 0.2, 0.0),
    );
    check_navigating(&at_focus(&app), &path, "a drag on the slider");
    rejects("interaction mode surviving the drag", || {
        check_navigating(&(path.clone(), KeyMode::Interaction), &path, "control")
    });
}

/// Presses and releases the primary button at `at`, then settles.
fn click_at(h: &mut Headless, app: &mut App<MockSide>, at: Pos2) {
    for events in crate::capture::click(at) {
        let _ = h.frame(app, events);
    }
    settle(h, app);
}

/// Run's text fields, in its tree's order.
fn run_fields() -> Vec<ScopeId> {
    run::FIELDS
        .iter()
        .chain([&run::CEILING])
        .map(|f| f.id)
        .collect()
}

/// Run and the Inspector both open, the Inspector over Run on the same rect (windows::REGISTRY's shared region): a
/// press on the Inspector where one of Run's fields lies hidden below it is no press on a text field, so it lands in
/// navigation mode, the focus where it was (R-456 B6), as egui hits the Inspector's layer, not Run's.
#[test]
fn mock_reachability_text_click_a_press_on_a_window_over_a_field_lands_in_navigation() {
    let (mut app, mut h, path) = interacting_on(manifold_view::TAU1);
    let ctx = h.ctx.clone();
    app.open_window(&ctx, Window::Run, None);
    settle(&mut h, &mut app);
    app.open_window(&ctx, Window::Inspector, None);
    settle(&mut h, &mut app);
    app.view.focus.path = path.clone();
    app.view.focus.mode = KeyMode::Interaction;
    settle(&mut h, &mut app);
    let (field, at) = run_fields()
        .into_iter()
        .filter_map(|id| app.keyboard.place_of(id).map(|p| (p, p.hit.center())))
        .find(|(p, at)| p.hit.contains(*at) && h.ctx.layer_id_at(*at) != p.layer)
        .expect("a Run field hidden under the Inspector");
    assert!(field.rect.contains(at), "the press on the field's own rect");
    click_at(&mut h, &mut app, at);
    check_navigating(
        &at_focus(&app),
        &path,
        "a press on the Inspector over Run's field",
    );
    rejects("interaction mode surviving the press", || {
        check_navigating(&(path.clone(), KeyMode::Interaction), &path, "control")
    });
    assert!(app.keyboard.typing().is_none(), "Run's hidden field typed");
}

/// A Run field scrolled out of view, under the clip of its window's scroll area: a press where its unclipped rect
/// lies is no press on a text field, so it lands in navigation mode (R-456 B6).
#[test]
fn mock_reachability_text_click_a_press_where_a_scrolled_out_field_lies_lands_in_navigation() {
    // A short screen, so Run's window scrolls.
    let mut app = mock_app();
    let mut h = Headless::new([SIZE[0], SIZE[1] / 2], PIXELS_PER_POINT);
    settle(&mut h, &mut app);
    let path = app
        .keyboard
        .tree(Mode::Explore)
        .path_to(manifold_view::TAU1);
    let ctx = h.ctx.clone();
    app.open_window(&ctx, Window::Run, None);
    settle(&mut h, &mut app);
    // Run scrolled down to one of its later fields, so its first ones lie above its window: the first scroll, from the
    // last field up, that leaves one of them clipped with its centre still on screen.
    let screen = h.screen();
    let mut found = None;
    for target in run_fields().into_iter().rev() {
        app.view.focus.path = app.keyboard.tree(Mode::Explore).path_to(target);
        app.view.focus.mode = KeyMode::Navigation;
        settle(&mut h, &mut app);
        app.view.focus.path = path.clone();
        app.view.focus.mode = KeyMode::Interaction;
        settle(&mut h, &mut app);
        found = run_fields()
            .into_iter()
            .filter_map(|id| app.keyboard.place_of(id))
            .map(|p| (p, p.rect.center()))
            .find(|(p, at)| screen.contains(*at) && !p.hit.contains(*at));
        if found.is_some() {
            break;
        }
    }
    let (field, at) = found.expect("a Run field scrolled out of view, its rect on screen");
    assert!(
        field.rect.contains(at),
        "the press on the field's unclipped rect"
    );
    click_at(&mut h, &mut app, at);
    check_navigating(
        &at_focus(&app),
        &path,
        "a press where the scrolled-out field lies",
    );
    rejects("interaction mode surviving the press", || {
        check_navigating(&(path.clone(), KeyMode::Interaction), &path, "control")
    });
}

mod click_then_type {
    use crate::app::App;
    use crate::capture::{PIXELS_PER_POINT, SIZE};
    use crate::headless::Headless;
    use crate::layout::Layout;
    use crate::mock::MockEngine;
    use crate::side::{EngineSide, MockSide};
    use crate::windows::run;
    use eframe::egui::{Event, Key, Modifiers, PointerButton, Pos2, Rect};
    use engine::contract::view_ui::{KeyMode, Mode, Window};

    const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
    const NONE: Modifiers = Modifiers::NONE;
    const SHIFT: Modifiers = Modifiers::SHIFT;
    const NAV: KeyMode = KeyMode::Navigation;
    const INTERACT: KeyMode = KeyMode::Interaction;

    /// Asserts that `check` panics: the check can fail.
    fn rejects(what: &str, check: impl FnOnce()) {
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(check));
        assert!(
            outcome.is_err(),
            "the check passed on {what}, which it must reject"
        );
    }

    fn fresh() -> (App<MockSide>, Headless) {
        let mut app = App::new(MockSide::new(MockEngine::frozen(), None), FORMAT);
        let mut h = Headless::new(SIZE, PIXELS_PER_POINT);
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

    fn press(h: &mut Headless, app: &mut App<MockSide>, key: Key, modifiers: Modifiers) {
        let _ = h.frame(app, vec![key_event(key, true, modifiers)]);
        let _ = h.frame(app, vec![key_event(key, false, modifiers)]);
        let _ = h.frame(app, Vec::new());
    }

    fn settle(h: &mut Headless, app: &mut App<MockSide>) {
        for _ in 0..4 {
            let _ = h.frame(app, Vec::new());
        }
    }

    /// Types `text` as a keyboard does: each letter's press with its text, then the release. No `l` (the Figure's lock).
    fn type_text(h: &mut Headless, app: &mut App<MockSide>, text: &str) {
        for c in text.chars() {
            let key = Key::from_name(&c.to_uppercase().to_string()).expect("a letter key");
            let _ = h.frame(
                app,
                vec![key_event(key, true, NONE), Event::Text(c.to_string())],
            );
            let _ = h.frame(app, vec![key_event(key, false, NONE)]);
        }
        let _ = h.frame(app, Vec::new());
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
        let _ = h.frame(app, vec![Event::PointerGone]);
        settle(h, app);
    }

    /// The focused path's labels and the mode.
    type At = (Vec<String>, KeyMode);

    fn labels_of(app: &App<MockSide>, path: &[String]) -> Vec<String> {
        app.keyboard
            .tree(app.view.mode)
            .labels(path)
            .into_iter()
            .map(str::to_owned)
            .collect()
    }

    fn at(app: &App<MockSide>) -> At {
        (labels_of(app, &app.view.focus.path), app.view.focus.mode)
    }

    fn want(path: &[&str], mode: KeyMode) -> At {
        (path.iter().map(|s| (*s).to_owned()).collect(), mode)
    }

    /// The labels of scope `id`'s path.
    fn labels_to(app: &App<MockSide>, id: &str) -> Vec<String> {
        let path = app.keyboard.tree(app.view.mode).path_to(id);
        labels_of(app, &path)
    }

    /// The rect scope `id` was placed on this frame.
    fn place(app: &App<MockSide>, id: &str) -> Rect {
        app.keyboard
            .place_of(id)
            .unwrap_or_else(|| panic!("`{id}` not placed"))
            .rect
    }

    /// Whether egui's text focus is on scope `id`'s widget.
    fn egui_holds(h: &Headless, app: &App<MockSide>, id: &str) -> bool {
        let widget = app.keyboard.place_of(id).and_then(|p| p.widget);
        widget.is_some() && h.ctx.memory(|m| m.focused()) == widget
    }

    /// The console opened from the footer, a warning logged first so the log
    /// has an entry.
    fn console() -> (App<MockSide>, Headless) {
        let (mut app, mut h) = fresh();
        app.side().engine().raise_warning();
        settle(&mut h, &mut app);
        app.view.focus.path.clear();
        press(&mut h, &mut app, Key::Tab, SHIFT);
        press(&mut h, &mut app, Key::Enter, NONE);
        settle(&mut h, &mut app);
        assert!(app.is_open(Window::Console), "the console opened");
        assert_eq!(at(&app), want(&["Console", "Header"], NAV), "the landing");
        (app, h)
    }

    const SEARCH: &str = crate::windows::console::SEARCH;

    fn search_text(app: &App<MockSide>) -> String {
        app.windows.console.text.clone()
    }

    /// Clicks the console's control `id`.
    fn click_on(h: &mut Headless, app: &mut App<MockSide>, id: &str) {
        let c = place(app, id).center();
        click(h, app, c);
    }

    /// What follows reaching a text field: where the focus is, then whether a letter typed next lands in the field.
    #[derive(Clone, Debug)]
    struct Typed {
        at: At,
        before: String,
        after: String,
    }

    /// Types one letter and records what the field holds before and after it.
    fn observe_letter(
        h: &mut Headless,
        app: &mut App<MockSide>,
        text: impl Fn(&App<MockSide>) -> String,
    ) -> Typed {
        let at = at(app);
        let before = text(app);
        type_text(h, app, "q");
        Typed {
            at,
            before,
            after: text(app),
        }
    }

    /// The field `field` (its path's labels) types at once: the focus on it in interaction mode (the ring blue), and
    /// the next letter in its text.
    fn check_types_at_once(seen: &Typed, field: &[String], what: &str) {
        assert_eq!(seen.at, (field.to_vec(), INTERACT), "{what}: the landing");
        assert_eq!(
            seen.after,
            format!("{}q", seen.before),
            "{what}: the next letter"
        );
    }

    /// B6/B7: the focus on `path` in navigation mode (the ring orange), and the next letter typed into nothing: the field's
    /// text unchanged.
    fn check_navigates(seen: &Typed, path: &[String], what: &str) {
        assert_eq!(seen.at, (path.to_vec(), NAV), "{what}: the landing");
        assert_eq!(seen.after, seen.before, "{what}: a letter typed something");
    }

    // --- a click on the search field types at once ----------------------------------------------------

    #[test]
    fn a_click_on_the_search_field_types_at_once_then_g3s_rules_hold() {
        let (mut app, mut h) = console();
        let field = labels_to(&app, SEARCH);
        click_on(&mut h, &mut app, SEARCH);
        assert!(egui_holds(&h, &app, SEARCH), "egui's focus on the field");
        let seen = observe_letter(&mut h, &mut app, search_text);
        check_types_at_once(&seen, &field, "a click on the field");
        // Esc stops typing, keeps the text, navigation mode on the field (§G3, B1).
        press(&mut h, &mut app, Key::Escape, NONE);
        assert_eq!(at(&app), (field.clone(), NAV), "Esc while typing");
        assert_eq!(search_text(&app), "q", "Esc kept the text");
        let after_esc = observe_letter(&mut h, &mut app, search_text);
        check_navigates(&after_esc, &field, "after Esc");

        // Control: the field reached by the keys (Enter on the header, → to the field), a landing, which needs Enter
        // before it types: the check rejects it.
        let (mut app, mut h) = console();
        press(&mut h, &mut app, Key::Enter, NONE);
        for _ in 0..8 {
            if app.view.focus.path.last().is_some_and(|l| l == SEARCH) {
                break;
            }
            press(&mut h, &mut app, Key::ArrowRight, NONE);
        }
        let landed = observe_letter(&mut h, &mut app, search_text);
        rejects("a search field that needs Enter before it types", || {
            check_types_at_once(&landed, &field, "control")
        });
        // ... and Enter is what that world needs.
        press(&mut h, &mut app, Key::Enter, NONE);
        let entered = observe_letter(&mut h, &mut app, search_text);
        check_types_at_once(&entered, &field, "the control's field after Enter");
    }

    #[test]
    fn tab_while_typing_after_a_click_lands_on_the_log() {
        let (mut app, mut h) = console();
        click_on(&mut h, &mut app, SEARCH);
        type_text(&mut h, &mut app, "ab");
        assert_eq!(search_text(&app), "ab", "typed after the click");
        press(&mut h, &mut app, Key::Tab, NONE);
        assert_eq!(at(&app), want(&["Console", "Log"], NAV), "Tab while typing");
        assert_eq!(search_text(&app), "ab", "Tab kept the text");
        assert!(!egui_holds(&h, &app, SEARCH), "egui kept the field");
    }

    #[test]
    fn a_click_on_any_other_console_control_lands_in_navigation_mode() {
        let (mut app, mut h) = console();
        for label in ["Copy", "Warnings", "Log"] {
            let id = console_id(&app, label);
            click_on(&mut h, &mut app, id);
            let path = labels_to(&app, id);
            let seen = observe_letter(&mut h, &mut app, search_text);
            check_navigates(&seen, &path, &format!("a click on {label}"));
        }
    }

    /// The id of the console's scope labelled `label`.
    fn console_id(app: &App<MockSide>, label: &str) -> &'static str {
        let tree = app.keyboard.tree(app.view.mode);
        let window = crate::windows::entry(Window::Console).scope;
        let mut stack = vec![window];
        while let Some(id) = stack.pop() {
            let path = tree.path_to(id);
            if tree.labels(&path).last() == Some(&label) {
                return id;
            }
            stack.extend(tree.children(Some(id)));
        }
        panic!("no console scope labelled `{label}`");
    }

    // --- typing, then a click elsewhere --------------------------------------------------------

    /// The console with the search field clicked and "ab" typed in it.
    fn typing_ab() -> (App<MockSide>, Headless) {
        let (mut app, mut h) = console();
        click_on(&mut h, &mut app, SEARCH);
        type_text(&mut h, &mut app, "ab");
        assert_eq!(search_text(&app), "ab", "typed after the click");
        assert_eq!(app.view.focus.mode, INTERACT, "typing is interaction mode");
        (app, h)
    }

    #[test]
    fn typing_then_a_click_on_copy_or_the_log_lands_in_navigation_there() {
        for label in ["Copy", "Log"] {
            let (mut app, mut h) = typing_ab();
            let id = console_id(&app, label);
            let path = labels_to(&app, id);
            click_on(&mut h, &mut app, id);
            let seen = observe_letter(&mut h, &mut app, search_text);
            check_navigates(&seen, &path, &format!("typing, then a click on {label}"));
            assert!(
                !egui_holds(&h, &app, SEARCH),
                "{label}: egui kept the field"
            );
            assert_eq!(search_text(&app), "ab", "{label}: the text kept");
        }
        // Control: typing that survives (no click): the letter lands in the field, and the check rejects it, both on the
        // typing and on the focus.
        let (mut app, mut h) = typing_ab();
        let copy = labels_to(&app, console_id(&app, "Copy"));
        let survived = observe_letter(&mut h, &mut app, search_text);
        rejects("typing that survives the click", || {
            check_navigates(
                &Typed {
                    at: (copy.clone(), NAV),
                    ..survived.clone()
                },
                &copy,
                "control",
            )
        });
        rejects("a focus left on the field", || {
            check_navigates(&survived, &copy, "control")
        });
    }

    /// A point of the Figure that no open window covers.
    fn figure_point(app: &App<MockSide>, h: &Headless) -> Pos2 {
        let figure = Layout::new(h.screen(), PIXELS_PER_POINT).figure;
        let console = place(app, crate::windows::entry(Window::Console).scope);
        let candidates = [
            figure.center(),
            Pos2::new(figure.center().x, figure.top() + 0.2 * figure.height()),
            Pos2::new(
                figure.left() + 0.2 * figure.width(),
                figure.top() + 0.2 * figure.height(),
            ),
        ];
        *candidates
            .iter()
            .find(|p| figure.contains(**p) && !console.expand(4.0).contains(**p))
            .expect("a Figure point outside the console")
    }

    #[test]
    fn typing_then_a_figure_click_ends_typing_and_keeps_the_focus_on_the_field() {
        let (mut app, mut h) = typing_ab();
        let field = labels_to(&app, SEARCH);
        let p = figure_point(&app, &h);
        click(&mut h, &mut app, p);
        let seen = observe_letter(&mut h, &mut app, search_text);
        check_navigates(&seen, &field, "typing, then a Figure click");
        assert!(!egui_holds(&h, &app, SEARCH), "egui kept the field");
        assert!(app.keyboard.typing().is_none(), "still typing");
        assert!(
            app.is_open(Window::Console),
            "the Figure click closed the console"
        );

        // Control 1: a Figure click that moved the focus to the Figure scope.
        let figure = labels_to(&app, crate::explore::FIGURE);
        assert_eq!(figure, ["Figure"], "the Figure's path");
        rejects("a Figure click that moves the focus to the Figure", || {
            check_navigates(
                &Typed {
                    at: (figure.clone(), NAV),
                    ..seen.clone()
                },
                &field,
                "control",
            )
        });
        // The same control as a world: the focus moved onto the Figure; the check on the field rejects it.
        let (mut app, mut h) = typing_ab();
        let p = figure_point(&app, &h);
        click(&mut h, &mut app, p);
        app.view.focus.path = app
            .keyboard
            .tree(app.view.mode)
            .path_to(crate::explore::FIGURE);
        settle(&mut h, &mut app);
        let moved = observe_letter(&mut h, &mut app, search_text);
        rejects("the focus on the Figure after the click", || {
            check_navigates(&moved, &field, "control")
        });

        // Control 2: a Figure click that left the field typing (no click): the letter lands in the field.
        let (mut app, mut h) = typing_ab();
        let survived = observe_letter(&mut h, &mut app, search_text);
        rejects("a Figure click that leaves the field typing", || {
            check_navigates(&survived, &field, "control")
        });
    }

    // --- a click on a text field outside the console ----------------------------------------------

    /// The Run window open, each of its text fields that is drawn inside the window, with its text's index.
    fn run_open() -> (App<MockSide>, Headless) {
        let (mut app, mut h) = fresh();
        let ctx = h.ctx.clone();
        app.open_window(&ctx, Window::Run, None);
        settle(&mut h, &mut app);
        assert!(app.is_open(Window::Run));
        (app, h)
    }

    fn run_drawn(app: &App<MockSide>) -> Vec<(usize, &'static str)> {
        let window = place(app, crate::windows::entry(Window::Run).scope);
        run::FIELDS
            .iter()
            .enumerate()
            .filter(|(_, f)| {
                app.keyboard
                    .place_of(f.id)
                    .is_some_and(|p| window.contains_rect(p.rect) && p.rect.height() > 4.0)
            })
            .map(|(i, f)| (i, f.id))
            .collect()
    }

    #[test]
    fn a_click_on_a_run_window_text_field_types_at_once() {
        let (app, _) = run_open();
        let drawn = run_drawn(&app);
        assert!(!drawn.is_empty(), "no Run text field drawn in the window");
        for (i, id) in drawn {
            let (mut app, mut h) = run_open();
            let field = labels_to(&app, id);
            let text = move |a: &App<MockSide>| a.windows.run.text[i].clone();
            click_on(&mut h, &mut app, id);
            let seen = observe_letter(&mut h, &mut app, text);
            check_types_at_once(&seen, &field, &format!("a click on {id}"));

            // Control: the field reached by a landing (the keys' focus on it, navigation mode): it needs Enter.
            let (mut app, mut h) = run_open();
            app.view.focus.path = app.keyboard.tree(app.view.mode).path_to(id);
            settle(&mut h, &mut app);
            let landed = observe_letter(&mut h, &mut app, text);
            rejects(&format!("{id} needing Enter before it types"), || {
                check_types_at_once(&landed, &field, "control")
            });
            press(&mut h, &mut app, Key::Enter, NONE);
            let entered = observe_letter(&mut h, &mut app, text);
            check_types_at_once(&entered, &field, &format!("{id} after Enter"));
        }
    }

    fn stain_page() -> (App<MockSide>, Headless) {
        let (mut app, mut h) = fresh();
        app.view.mode = Mode::Stain;
        settle(&mut h, &mut app);
        (app, h)
    }

    #[test]
    fn a_click_on_the_stain_librarys_filter_types_at_once() {
        const FILTER: &str = crate::stain::FILTER;
        let filter_text = |a: &App<MockSide>| a.stain.library.filter.clone();
        let (mut app, mut h) = stain_page();
        let field = labels_to(&app, FILTER);
        click_on(&mut h, &mut app, FILTER);
        let seen = observe_letter(&mut h, &mut app, filter_text);
        check_types_at_once(&seen, &field, "a click on the filter");
        // §G3 holds after the click: Esc keeps the text, navigation mode on the field.
        press(&mut h, &mut app, Key::Escape, NONE);
        assert_eq!(at(&app), (field.clone(), NAV), "Esc while typing");
        assert_eq!(filter_text(&app), "q");

        // Control: the filter reached by a landing needs Enter.
        let (mut app, mut h) = stain_page();
        app.view.focus.path = app.keyboard.tree(Mode::Stain).path_to(FILTER);
        settle(&mut h, &mut app);
        let landed = observe_letter(&mut h, &mut app, filter_text);
        rejects("a filter needing Enter before it types", || {
            check_types_at_once(&landed, &field, "control")
        });
        press(&mut h, &mut app, Key::Enter, NONE);
        let entered = observe_letter(&mut h, &mut app, filter_text);
        check_types_at_once(&entered, &field, "the filter after Enter");
    }

    #[test]
    fn typing_in_the_filter_then_a_click_off_it_ends_typing() {
        // B6 on a page with no console: a click that is not on a text input (a point of the library drawer just above the
        // filter) ends typing and leaves the keyboard in navigation mode.
        const FILTER: &str = crate::stain::FILTER;
        let filter_text = |a: &App<MockSide>| a.stain.library.filter.clone();
        let (mut app, mut h) = stain_page();
        click_on(&mut h, &mut app, FILTER);
        type_text(&mut h, &mut app, "ab");
        assert_eq!(filter_text(&app), "ab");
        let r = place(&app, FILTER);
        // Just above the filter: the library drawer, no text input.
        let p = Pos2::new(r.center().x, r.top() - 12.0);
        click(&mut h, &mut app, p);
        let seen = observe_letter(&mut h, &mut app, filter_text);
        check_ended(&seen, "a click off the filter");
        assert!(app.keyboard.typing().is_none(), "still typing");
        assert!(!egui_holds(&h, &app, FILTER), "egui kept the filter");
        // Control: no click, the filter still typing: the check rejects it.
        let (mut app, mut h) = stain_page();
        click_on(&mut h, &mut app, FILTER);
        type_text(&mut h, &mut app, "ab");
        let survived = observe_letter(&mut h, &mut app, filter_text);
        rejects("typing that survives", || check_ended(&survived, "control"));
    }

    /// B6: typing ended, navigation mode, the next letter typed into nothing.
    fn check_ended(seen: &Typed, what: &str) {
        assert_eq!(seen.at.1, NAV, "{what}: the mode");
        assert_eq!(seen.after, seen.before, "{what}: a letter typed something");
    }

    // --- a drag on the search field types at once, as a click does --------------------------------

    /// A press at `from`, the pointer moved to `to` with the button held, then the release: a drag.
    fn drag(h: &mut Headless, app: &mut App<MockSide>, from: Pos2, to: Pos2) {
        let button = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: NONE,
        };
        let _ = h.frame(app, vec![Event::PointerMoved(from)]);
        let _ = h.frame(app, vec![button(from, true)]);
        let mid = from + (to - from) * 0.5;
        let _ = h.frame(app, vec![Event::PointerMoved(mid)]);
        let _ = h.frame(app, vec![Event::PointerMoved(to)]);
        let _ = h.frame(app, vec![button(to, false)]);
        let _ = h.frame(app, vec![Event::PointerGone]);
        settle(h, app);
    }

    #[test]
    fn a_drag_across_the_search_field_types_at_once() {
        // A press on the field and a drag along it (a selection, B3's caret) is a press on a text input: it starts typing,
        // as a click does.
        let (mut app, mut h) = console();
        let field = labels_to(&app, SEARCH);
        let rect = place(&app, SEARCH);
        let (from, to) = (
            Pos2::new(rect.left() + 0.25 * rect.width(), rect.center().y),
            Pos2::new(rect.left() + 0.75 * rect.width(), rect.center().y),
        );
        drag(&mut h, &mut app, from, to);
        assert!(egui_holds(&h, &app, SEARCH), "egui's focus on the field");
        let seen = observe_letter(&mut h, &mut app, search_text);
        check_types_at_once(&seen, &field, "a drag on the field");

        // Control: a drag that starts on Copy and ends on the field presses no text input; it lands on Copy or
        // nowhere new, in navigation mode, and the check rejects it.
        let (mut app, mut h) = console();
        let (copy, onto) = (
            place(&app, console_id(&app, "Copy")).center(),
            place(&app, SEARCH).center(),
        );
        drag(&mut h, &mut app, copy, onto);
        let off = observe_letter(&mut h, &mut app, search_text);
        rejects("a drag that never pressed the field", || {
            check_types_at_once(&off, &field, "control")
        });
    }
}

mod panel_beside_console {
    use crate::app::App;
    use crate::capture::{self, FORMAT};
    use crate::explore::breadcrumb::RING_WIDTH;
    use crate::explore::footer::FOOTER;
    use crate::explore::top_bar::TOP_BAR;
    use crate::layout::Layout;
    use crate::measure::{
        split, Environment, Measured, Phase, Run, Session, PANEL_SCOPE, RUN_IDLE, RUN_PAN,
    };
    use crate::mock::MockEngine;
    use crate::side::MockSide;
    use crate::windows::console::WINDOW;
    use eframe::egui::{self, pos2, vec2, Event, Key, Modifiers, PointerButton, Pos2, Rect};
    use engine::contract::view_ui::Mode;

    fn rejects(what: &str, check: impl FnOnce()) {
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(check));
        assert!(
            outcome.is_err(),
            "the check passed on {what}, which it must reject"
        );
    }

    /// The window: the app's 1440 × 900 and the strip.
    fn window() -> Rect {
        Rect::from_min_max(pos2(0.0, 0.0), pos2(1740.0, 900.0))
    }

    fn app_part() -> Rect {
        split(window()).0
    }

    fn strip() -> Rect {
        split(window()).1
    }

    /// How the console comes to cover the page.
    #[derive(Clone, Copy, Debug)]
    enum Cover {
        Maximised,
        Dragged,
    }

    const COVERS: [Cover; 2] = [Cover::Maximised, Cover::Dragged];

    struct Rig {
        ctx: egui::Context,
        measured: Measured<MockSide>,
    }

    impl Rig {
        fn new(mode: Mode) -> Self {
            let session = Session::new(
                Environment::native(Some("1"), None, None, Some(60.0))
                    .expect("flags")
                    .expect("open"),
            );
            Self::with(mode, Some(session))
        }

        fn with(mode: Mode, session: Option<Session>) -> Self {
            let app = App::new(MockSide::new(MockEngine::new(), None), FORMAT);
            let mut rig = Self {
                ctx: egui::Context::default(),
                measured: Measured::new(app, session, Box::new(|_| {})),
            };
            rig.measured.app.view.mode = mode;
            rig.settle();
            rig
        }

        /// One frame with `events`; the focus rings drawn.
        fn step(&mut self, events: Vec<Event>) -> Vec<Rect> {
            let mut raw = egui::RawInput {
                screen_rect: Some(window()),
                events,
                ..Default::default()
            };
            self.measured.raw_input_hook(&self.ctx, &mut raw);
            let mut out = self.ctx.run_ui(raw, |ui| self.measured.ui(ui));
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

        fn settle(&mut self) {
            for _ in 0..3 {
                self.step(Vec::new());
            }
        }

        fn press(&mut self, key: Key, modifiers: Modifiers) {
            for events in capture::key(key, modifiers) {
                self.step(events);
            }
        }

        fn click(&mut self, at: Pos2) {
            for events in capture::click(at) {
                self.step(events);
            }
            self.settle();
        }

        /// A primary drag from `from` by `by`.
        fn drag(&mut self, from: Pos2, by: f32) {
            let button = |pos, pressed| Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            let to = from + vec2(0.0, by);
            self.step(vec![Event::PointerMoved(from)]);
            self.step(vec![button(from, true)]);
            for k in 1..=4 {
                self.step(vec![Event::PointerMoved(
                    from + vec2(0.0, by * k as f32 / 4.0),
                )]);
            }
            self.step(vec![button(to, false)]);
            self.step(vec![Event::PointerGone]);
            self.settle();
        }

        /// The console's rect as drawn this frame.
        fn console(&self) -> Rect {
            let place = self.measured.app.keyboard.place_of(WINDOW);
            place.expect("the console is drawn").rect
        }

        fn open_console(&mut self) {
            self.measured.app.console_open = true;
            self.settle();
        }

        /// The console opened and brought over the page.
        fn cover(&mut self, cover: Cover) {
            self.open_console();
            match cover {
                Cover::Maximised => self.measured.app.windows.console.maximised = true,
                Cover::Dragged => {
                    let from = pos2(200.0, self.console().min.y);
                    self.drag(from, -window().height());
                    assert!(!self.measured.app.windows.console.maximised);
                }
            }
            self.settle();
        }

        fn focus(&self) -> Vec<&str> {
            let path = &self.measured.app.view.focus.path;
            path.iter().map(String::as_str).collect()
        }

        fn focus_on(&mut self, id: &str) {
            self.measured.app.view.focus.path = vec![id.to_owned()];
        }

        fn phase(&self) -> &Phase {
            &self.measured.session.as_ref().expect("the session").phase
        }

        /// The big scopes Tab walks through from where the focus is, the walk's end included, for `count` presses.
        fn walk(&mut self, count: usize) -> Vec<String> {
            let mut seen = Vec::new();
            for _ in 0..count {
                self.press(Key::Tab, Modifiers::NONE);
                seen.push(self.focus().first().expect("a focus").to_string());
            }
            seen
        }

        fn bigs(&self) -> Vec<&'static str> {
            let mode = self.measured.app.view.mode;
            self.measured.app.keyboard.tree(mode).bigs()
        }
    }

    /// `console` covers the page of the app's part and none of the strip.
    fn check_beside(console: Rect) {
        let page = Layout::new(app_part(), 1.0).page;
        assert!(
            console.min.y <= page.min.y + 0.5,
            "not over the page: {console:?}, the page {page:?}"
        );
        assert!(
            console.max.x <= strip().min.x + 0.5,
            "on the strip: {console:?}, the strip {:?}",
            strip()
        );
    }

    #[test]
    fn console_over_the_page_ends_at_the_panels_strip() {
        for mode in [Mode::Explore, Mode::Stain] {
            for cover in COVERS {
                let mut rig = Rig::new(mode);
                rig.cover(cover);
                let console = rig.console();
                check_beside(console);
                let mut wide = console;
                wide.max.x = window().max.x;
                rejects("a console over the strip", || check_beside(wide));
                let mut short = console;
                short.min.y += 100.0;
                rejects("a console short of the top", || check_beside(short));
            }
        }
    }

    /// The panel's buttons take a click with the console over the page: it does not cover them, and a click on the console
    /// beside them starts nothing.
    #[test]
    fn panel_buttons_click_beside_a_covering_console() {
        for cover in COVERS {
            let mut rig = Rig::new(Mode::Explore);
            rig.cover(cover);
            let console = rig.console().center();
            rig.click(console);
            assert!(
                matches!(rig.phase(), Phase::Ready),
                "a click on the console"
            );

            let place = rig.measured.app.keyboard.place_of(RUN_IDLE);
            rig.click(place.expect("the panel's button").rect.center());
            assert!(
                matches!(rig.phase(), Phase::Running { run: Run::Idle, .. }),
                "{cover:?}: {:?}",
                rig.phase()
            );
        }
    }

    /// The console's handle is on its top edge, so it stops at the strip: a press on the strip at that height leaves the
    /// height as it is, where the same drag on the app's part moves it.
    #[test]
    fn console_edge_stops_at_the_strip() {
        let mut rig = Rig::new(Mode::Explore);
        rig.open_console();
        let top = rig.console().min.y;
        rig.drag(pos2(strip().center().x, top), -100.0);
        assert_eq!(rig.console().min.y, top, "a drag on the strip");
        assert_eq!(rig.measured.app.splits.console_top(), None);

        rig.drag(pos2(200.0, top), -100.0);
        assert!(
            (rig.console().min.y - (top - 100.0)).abs() <= 1.0,
            "the same drag on the app's part: {} from {top}",
            rig.console().min.y
        );
    }

    /// The keys inside the panel on `rig`, its console over the page: from the footer to the panel, the ring on the strip,
    /// the arrows, M inert, and Enter on the second button runs it.
    fn check_panel_keys(rig: &mut Rig) {
        rig.focus_on(FOOTER);
        rig.press(Key::Tab, Modifiers::NONE);
        assert_eq!(rig.focus(), [PANEL_SCOPE], "Tab from the footer");
        let rings = rig.step(Vec::new());
        assert_eq!(rings.len(), 1, "one ring: {rings:?}");
        assert!(strip().contains(rings[0].center()), "{rings:?}");

        rig.press(Key::ArrowLeft, Modifiers::NONE);
        assert_eq!(rig.focus(), [FOOTER], "the arrow out of the panel");
        rig.press(Key::ArrowRight, Modifiers::NONE);
        assert_eq!(rig.focus(), [PANEL_SCOPE], "the arrow into the panel");

        let maximised = rig.measured.app.windows.console.maximised;
        rig.press(Key::M, Modifiers::NONE);
        assert_eq!(rig.measured.app.windows.console.maximised, maximised);
        assert_eq!(rig.focus(), [PANEL_SCOPE], "M");

        rig.press(Key::Enter, Modifiers::NONE);
        assert_eq!(rig.focus(), [PANEL_SCOPE, RUN_PAN], "Enter goes in");
        rig.press(Key::ArrowDown, Modifiers::NONE);
        assert_eq!(rig.focus(), [PANEL_SCOPE, RUN_IDLE], "↓ moves on");
        rig.settle();
        assert_eq!(
            rig.focus(),
            [PANEL_SCOPE, RUN_IDLE],
            "a button's focus stays"
        );
        rig.press(Key::Enter, Modifiers::NONE);
        rig.settle();
        assert!(
            matches!(rig.phase(), Phase::Running { run: Run::Idle, .. }),
            "the idle run: {:?}",
            rig.phase()
        );
    }

    /// With the console over the page the keys go on working inside the panel, on both pages: the ring is on the strip, the
    /// arrows move among its buttons and from the footer to it, Enter runs, and M, the console's own key, is not the
    /// panel's. The same check refuses an app with no panel, where the keys have nowhere to go, and a panel whose scripted
    /// pan is already running, where Enter on the idle button starts nothing.
    #[test]
    fn panel_keys_work_inside_it_beside_a_covering_console() {
        for mode in [Mode::Explore, Mode::Stain] {
            for cover in COVERS {
                let mut rig = Rig::new(mode);
                rig.cover(cover);
                check_panel_keys(&mut rig);

                let mut bare = Rig::with(mode, None);
                bare.cover(cover);
                rejects("an app with no panel", || check_panel_keys(&mut bare));

                let mut busy = Rig::new(mode);
                busy.cover(cover);
                let pan = busy.measured.app.keyboard.place_of(RUN_PAN);
                busy.click(pan.expect("the panel's button").rect.center());
                rejects("a run already under way", || check_panel_keys(&mut busy));
                assert!(
                    matches!(busy.phase(), Phase::Running { run: Run::Pan, .. }),
                    "the pan runs on: {:?}",
                    busy.phase()
                );
            }
        }
    }

    /// `walk`, over the cycle's length, reads `want` from the panel.
    fn check_walk(rig: &mut Rig, want: &[&str]) {
        rig.focus_on(PANEL_SCOPE);
        assert_eq!(rig.walk(want.len()), want);
    }

    /// The session changes nothing of what the console leaves: a focus on a panel it covers moves to it, Tab reaches the
    /// bars and the measurement panel alone, on either page; and when it closes every big scope is reached again, the
    /// measurement panel last.
    #[test]
    fn a_covering_console_leaves_the_bars_and_the_panel_and_gives_the_rest_back() {
        const LEFT: [&str; 3] = [TOP_BAR, FOOTER, PANEL_SCOPE];
        for mode in [Mode::Explore, Mode::Stain] {
            for cover in COVERS {
                let mut rig = Rig::new(mode);
                let every = rig.bigs();
                assert!(every.len() > LEFT.len(), "{mode:?}: {every:?}");
                assert_eq!(every.last(), Some(&PANEL_SCOPE));
                let covered = *every
                    .iter()
                    .find(|big| !LEFT.contains(big))
                    .expect("a panel under the console");

                rig.focus_on(covered);
                rig.cover(cover);
                assert_eq!(rig.focus().first(), Some(&WINDOW), "{covered} {cover:?}");

                check_walk(&mut rig, &LEFT);
                rejects("a walk over the panels it covers", || {
                    check_walk(&mut rig, &every);
                });

                rig.measured.app.console_open = false;
                rig.settle();
                check_walk(&mut rig, &every);
                rejects("a walk still left to the bars", || {
                    check_walk(&mut rig, &LEFT);
                });
            }
        }
    }
}
