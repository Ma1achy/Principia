//! REQ-GUI-219 and REQ-GUI-220 (R-466): Home is the three resets in one command, from the house in the canvas's
//! top-right corner, the Home key in both keyboard modes and View › Home, and leaves everything else alone. Each check
//! is shown failing on what a GUI with the fault would leave (R-176, through `rejects`; `support`'s note).

use eframe::egui::{vec2, Event, Key, Modifiers};
use engine::contract::sim_config::{Latent, Lock, Plane};
use engine::contract::view_ui::{KeyMode, Mode, Window};

use super::mock_layout_splitters::drag_splitter;
use super::mock_manifold_resets::{
    at_preset, check_home, move_all, move_navigate, step, Rig, Values, MU1, SCRIPT_PRESETS,
};
use super::mock_windows_move_resize::{drag_title, drawn, open};
use super::support::{click_scope, keys_on, names, press, rejects, texts};
use crate::explore::manifold_view::reset::{self, home_rect, HOME_INSET, HOME_NAME, HOME_SIDE};
use crate::explore::manifold_view::{self as mv, View, PRESET_HOMES};
use crate::explore::top_bar::{self, HOME};
use crate::explore::{time, FIGURE};
use crate::layout::{Layout, Splitter};
use crate::windows::console;

const NONE: Modifiers = Modifiers::NONE;

/// The canvas as the app lays it out.
fn canvas(rig: &Rig) -> eframe::egui::Rect {
    Layout::with_splits(
        rig.1.screen(),
        crate::capture::PIXELS_PER_POINT,
        &rig.0.splits,
    )
    .figure
}

/// A click on the Home button's place.
fn click_button(rig: &mut Rig) {
    let at = home_rect(canvas(rig)).center();
    for events in crate::capture::click(at) {
        let _ = rig.1.frame(&mut rig.0, events);
    }
}

/// The focus at `id`, keyboard navigation on.
fn focus_on(rig: &mut Rig, id: &str) {
    let (app, h) = (&mut rig.0, &mut rig.1);
    app.view.focus.path = app.keyboard.tree(app.view.mode).path_to(id);
    keys_on(h, app);
}

/// The Home key.
fn home_key(rig: &mut Rig, modifiers: Modifiers) {
    press(&mut rig.1, &mut rig.0, Key::Home, modifiers);
    let _ = rig.1.frame(&mut rig.0, Vec::new());
}

/// A way to Home: what it is, and the script.
type Way = (&'static str, fn(&mut Rig));

/// Each way to Home, on the rig it has moved.
fn ways() -> Vec<Way> {
    vec![
        ("the button", click_button),
        ("the key on the Figure", |rig| {
            focus_on(rig, FIGURE);
            home_key(rig, NONE);
        }),
        ("the key on a Chart element", |rig| {
            focus_on(rig, mv::PRESET);
            home_key(rig, NONE);
        }),
        ("the key interacting with a slider", |rig| {
            focus_on(rig, mv::SLIDERS[2]);
            press(&mut rig.1, &mut rig.0, Key::Enter, NONE);
            assert_eq!(rig.0.view.focus.mode, KeyMode::Interaction);
            home_key(rig, NONE);
        }),
        ("the key interacting with the compass", |rig| {
            focus_on(rig, crate::explore::COMPASS_VIEW);
            press(&mut rig.1, &mut rig.0, Key::Enter, NONE);
            assert_eq!(rig.0.view.focus.mode, KeyMode::Interaction);
            home_key(rig, NONE);
        }),
        ("the key with no focus", |rig| {
            rig.0.view.focus.path.clear();
            home_key(rig, NONE);
        }),
        ("Shift+Home", |rig| home_key(rig, Modifiers::SHIFT)),
        ("Alt+Home", |rig| home_key(rig, Modifiers::ALT)),
        ("View › Home, clicked", |rig| {
            click_scope(&mut rig.1, &mut rig.0, "view");
            let _ = rig.1.frame(&mut rig.0, Vec::new());
            click_scope(&mut rig.1, &mut rig.0, HOME.0);
        }),
        ("View › Home, Enter", |rig| {
            focus_on(rig, HOME.0);
            press(&mut rig.1, &mut rig.0, Key::Enter, NONE);
            let _ = rig.1.frame(&mut rig.0, Vec::new());
        }),
    ]
}

#[test]
fn mock_home_every_way_reaches_the_home_view() {
    for p in SCRIPT_PRESETS {
        for (what, way) in ways() {
            let mut rig = at_preset(p);
            move_all(&mut rig);
            let depth = rig.0.snapshot().history.undo_depth;
            way(&mut rig);
            check_home(&Values::read(&rig.0, p), p);
            assert_eq!(
                rig.0.snapshot().sim.plane.z0,
                PRESET_HOMES[p].base,
                "{what}"
            );
            assert_eq!(rig.0.snapshot().history.undo_depth, depth + 1, "{what}");
        }
    }
    // Controls: a Home of one section, or of two, is no home view.
    for section in [reset::Section::Tilt, reset::Section::Navigate] {
        let mut rig = at_preset(0);
        move_all(&mut rig);
        click_scope(&mut rig.1, &mut rig.0, section.scope());
        rejects("a Home of one section", || {
            check_home(&Values::read(&rig.0, 0), 0)
        });
    }
}

fn focus_of(rig: &Rig) -> Vec<String> {
    rig.0.view.focus.path.clone()
}

#[test]
fn mock_home_key_leaves_the_focus_and_the_mode() {
    let mut rig = at_preset(0);
    move_navigate(&mut rig);
    focus_on(&mut rig, mv::SLIDERS[2]);
    press(&mut rig.1, &mut rig.0, Key::Enter, NONE);
    let (path, mode) = (focus_of(&rig), rig.0.view.focus.mode);
    home_key(&mut rig, NONE);
    check_home(&Values::read(&rig.0, 0), 0);
    let same = |rig: &Rig| {
        assert_eq!(focus_of(rig), path);
        assert_eq!(rig.0.view.focus.mode, mode);
    };
    same(&rig);
    // Controls: a Home that moved the focus, or left interaction mode, fails.
    rig.0.view.focus.mode = KeyMode::Navigation;
    rejects("a Home that left interaction mode", || same(&rig));
    focus_on(&mut rig, mv::SLIDERS[3]);
    rig.0.view.focus.mode = mode;
    rejects("a Home that moved the focus", || same(&rig));
}

#[test]
fn mock_home_button_is_in_the_corner() {
    let rig = at_preset(0);
    let shown = canvas(&rig);
    let in_corner = |rect: eframe::egui::Rect| {
        assert_eq!(rect.width(), HOME_SIDE);
        assert_eq!(rect.height(), HOME_SIDE);
        assert!((shown.max.x - rect.max.x - HOME_INSET).abs() < 1e-3);
        assert!((rect.min.y - shown.min.y - HOME_INSET).abs() < 1e-3);
    };
    let rect = home_rect(shown);
    in_corner(rect);
    rejects("a button of another size", || in_corner(rect.expand(1.0)));
    rejects("an inset off to the left", || {
        in_corner(rect.translate(vec2(-1.0, 0.0)))
    });
    rejects("an inset off downward", || {
        in_corner(rect.translate(vec2(0.0, 1.0)))
    });
}

/// A house of strokes, no glyph: each stroke inside its button.
#[test]
fn mock_home_button_is_painted_in_strokes() {
    let mut rig = at_preset(0);
    let rect = home_rect(canvas(&rig));
    let _ = rig.1.frame(&mut rig.0, Vec::new());
    let colour = eframe::egui::Color32::WHITE;
    let inside = |shapes: [eframe::egui::Shape; 2]| {
        for shape in shapes {
            assert!(
                rect.contains_rect(shape.visual_bounding_rect()),
                "{shape:?}"
            );
        }
    };
    inside(reset::house(rect, colour));
    rejects("a house drawn off the button", || {
        inside(reset::house(rect.translate(rect.size() / 2.0), colour))
    });
    // A roof over a square: the roof's peak above the middle, the walls' foot below it.
    let points = |shape: &eframe::egui::Shape| match shape {
        eframe::egui::Shape::Path(path) => path.points.clone(),
        other => panic!("a stroke, not {other:?}"),
    };
    let [roof, walls] = reset::house(rect, colour);
    let peak = |shape: &eframe::egui::Shape| {
        assert!(points(shape)[1].y < rect.center().y - 5.0, "the peak")
    };
    let foot = |shape: &eframe::egui::Shape| {
        assert!(points(shape)[1].y > rect.center().y + 5.0, "the foot")
    };
    peak(&roof);
    foot(&walls);
    rejects("the house upside down", || peak(&walls));
    rejects("the roof at the foot", || foot(&roof));
    rejects("a shape of no stroke", || {
        points(&eframe::egui::Shape::Noop);
    });
    let two_strokes = |shapes: &[eframe::egui::Shape]| {
        let strokes = shapes
            .iter()
            .filter(|s| matches!(s, eframe::egui::Shape::Path(_)))
            .filter(|s| rect.contains_rect(s.visual_bounding_rect()))
            .count();
        assert_eq!(strokes, 2, "the two strokes");
    };
    two_strokes(&super::support::shapes(&mut rig.1, &mut rig.0));
    // Control: the same count on a real frame with the button hidden.
    press(&mut rig.1, &mut rig.0, Key::F3, NONE);
    let hidden = super::support::shapes(&mut rig.1, &mut rig.0);
    rejects("a frame without the house", || two_strokes(&hidden));
}

/// The state a click on the figure would change.
fn figure_state(rig: &Rig) -> (Plane, bool) {
    (
        rig.0.snapshot().sim.plane.clone(),
        rig.0.trajectory.pin.is_some(),
    )
}

#[test]
fn mock_home_button_click_pins_nothing_and_pans_nothing() {
    // Dimmed, at home, and live: neither is a click on the figure.
    for moved in [false, true] {
        let mut rig = at_preset(0);
        if moved {
            move_navigate(&mut rig);
        }
        click_button(&mut rig);
        let (plane, pinned) = figure_state(&rig);
        assert!(!pinned, "moved {moved}: no sample pinned");
        assert_eq!(plane.z0, PRESET_HOMES[0].base, "moved {moved}: no pan");
        // Control: the same click on the figure beside the button does pin.
        let beside = home_rect(canvas(&rig)).center() - eframe::egui::vec2(60.0, 0.0);
        for events in crate::capture::click(beside) {
            let _ = rig.1.frame(&mut rig.0, events);
        }
        rejects("a button click that pins", || {
            assert!(!figure_state(&rig).1)
        });
    }
    // A drag from it is no pan either.
    let mut rig = at_preset(0);
    let from = home_rect(canvas(&rig)).center();
    super::mock_layout_splitters::drag(
        &mut rig.1,
        &mut rig.0,
        from,
        from - eframe::egui::vec2(80.0, -40.0),
    );
    assert_eq!(rig.0.snapshot().sim.plane.z0, PRESET_HOMES[0].base);
}

/// Whether the Home button is in the frame's names.
fn button_drawn(rig: &mut Rig) -> bool {
    let (app, h) = (&mut rig.0, &mut rig.1);
    texts(&names(h, app)).iter().any(|t| t == HOME_NAME)
}

#[test]
fn mock_home_button_hides_with_the_layer() {
    let mut rig = at_preset(0);
    assert!(button_drawn(&mut rig), "shown");
    move_navigate(&mut rig);
    press(&mut rig.1, &mut rig.0, Key::F3, NONE);
    assert!(!rig.0.shown, "F3 hid the layer");
    assert!(!button_drawn(&mut rig), "F3 hides it");
    let before = rig.0.snapshot().sim.plane.clone();
    click_button(&mut rig);
    assert_eq!(
        rig.0.snapshot().sim.plane,
        before,
        "no Home on a hidden button"
    );
    // Control: the check sees it when it is there.
    press(&mut rig.1, &mut rig.0, Key::F3, NONE);
    rejects("a button that stays with the layer hidden", || {
        assert!(!button_drawn(&mut rig))
    });
    rig.0.present = true;
    assert!(!button_drawn(&mut rig), "present mode hides it");
}

#[test]
fn mock_home_button_goes_under_a_console_reaching_it() {
    let mut rig = at_preset(0);
    rig.0.console_open = true;
    assert!(button_drawn(&mut rig), "a docked console leaves the corner");
    rig.0.windows.console.maximised = true;
    let _ = rig.1.frame(&mut rig.0, Vec::new());
    assert!(!button_drawn(&mut rig), "a maximised one covers it");
}

/// Every movable window: on the button's rect it is not drawn and a click there is the window's; a window two points
/// short of it, or gone, leaves it working (R-461).
#[test]
fn mock_home_button_goes_under_a_window_reaching_it() {
    for window in [
        Window::Run,
        Window::ChartBuilder,
        Window::Export,
        Window::Display,
        Window::Profiler,
        Window::Inspector,
    ] {
        let mut rig = at_preset(0);
        move_navigate(&mut rig);
        open(&mut rig.1, &mut rig.0, window);
        assert!(button_drawn(&mut rig), "{window:?} opens beside the figure");
        let button = home_rect(canvas(&rig));
        let r = drawn(&rig.0, window);
        // Its left edge two points right of the button, then two points over it.
        let up = button.min.y - r.min.y;
        drag_title(
            &mut rig.1,
            &mut rig.0,
            window,
            vec2(button.max.x + 2.0 - r.min.x, up),
        );
        let _ = rig.1.frame(&mut rig.0, Vec::new());
        assert!(button_drawn(&mut rig), "{window:?} short of it");
        drag_title(&mut rig.1, &mut rig.0, window, vec2(-4.0, 0.0));
        let _ = rig.1.frame(&mut rig.0, Vec::new());
        assert!(!button_drawn(&mut rig), "{window:?} on it");
        click_button(&mut rig);
        rejects("a click on the window that ran Home", || {
            check_home(&Values::read(&rig.0, 0), 0)
        });
        // Control: the same click, the window gone, is Home.
        rig.0.close_window(&rig.1.ctx, window);
        let _ = rig.1.frame(&mut rig.0, Vec::new());
        assert!(button_drawn(&mut rig), "{window:?} gone");
        click_button(&mut rig);
        check_home(&Values::read(&rig.0, 0), 0);
    }
}

#[test]
fn mock_home_key_on_the_stain_page() {
    let mut rig = at_preset(0);
    move_navigate(&mut rig);
    rig.0.view.mode = Mode::Stain;
    let _ = rig.1.frame(&mut rig.0, Vec::new());
    assert!(!button_drawn(&mut rig), "the button is the canvas's");
    rejects(
        "a view off home, which a Home doing nothing here leaves",
        || check_home(&Values::read(&rig.0, 0), 0),
    );
    home_key(&mut rig, NONE);
    check_home(&Values::read(&rig.0, 0), 0);
}

#[test]
fn mock_home_key_on_the_console_log_goes_to_the_first_entry() {
    let mut rig = at_preset(0);
    move_all(&mut rig);
    open(&mut rig.1, &mut rig.0, Window::Console);
    focus_on(&mut rig, console::LOG);
    press(&mut rig.1, &mut rig.0, Key::Enter, NONE);
    assert_eq!(rig.0.view.focus.mode, KeyMode::Interaction);
    press(&mut rig.1, &mut rig.0, Key::End, NONE);
    let before = Values::read(&rig.0, 0);
    home_key(&mut rig, NONE);
    assert_eq!(Values::read(&rig.0, 0), before, "nothing reset");
    // Control: a GUI where Home there resets the view leaves the home view; navigating on the log, it is Home.
    press(&mut rig.1, &mut rig.0, Key::Escape, NONE);
    assert_eq!(rig.0.view.focus.mode, KeyMode::Navigation);
    home_key(&mut rig, NONE);
    rejects("the log's Home left the view alone", || {
        assert_eq!(Values::read(&rig.0, 0), before)
    });
    check_home(&Values::read(&rig.0, 0), 0);
}

#[test]
fn mock_home_key_in_a_typed_field_moves_the_caret() {
    let mut rig = at_preset(0);
    move_navigate(&mut rig);
    open(&mut rig.1, &mut rig.0, Window::Console);
    focus_on(&mut rig, console::SEARCH);
    press(&mut rig.1, &mut rig.0, Key::Enter, NONE);
    assert_eq!(rig.0.keyboard.typing(), Some(console::SEARCH));
    let before = Values::read(&rig.0, 0);
    let _ = rig.1.frame(&mut rig.0, vec![Event::Text("ab".to_owned())]);
    home_key(&mut rig, NONE);
    let _ = rig.1.frame(&mut rig.0, vec![Event::Text("c".to_owned())]);
    let _ = rig.1.frame(&mut rig.0, Vec::new());
    let typed = |text: &str, values: &Values| {
        assert_eq!(text, "cab", "the caret at the start");
        assert_eq!(*values, before, "nothing reset");
    };
    let after = Values::read(&rig.0, 0);
    typed(&rig.0.windows.console.text, &after);
    // Controls: the key eaten, so the caret stays at the end; and the key taken for Home.
    rejects("a caret left at the end", || typed("abc", &after));
    rejects("a Home run from the field", || {
        typed(&rig.0.windows.console.text, &Values::home(0))
    });
}

#[test]
fn mock_home_ctrl_and_cmd_are_no_home() {
    for modifiers in [Modifiers::CTRL, Modifiers::COMMAND, Modifiers::MAC_CMD] {
        let mut rig = at_preset(0);
        move_navigate(&mut rig);
        let before = Values::read(&rig.0, 0);
        home_key(&mut rig, modifiers);
        assert_eq!(Values::read(&rig.0, 0), before, "{modifiers:?}");
    }
    // Control: unmodified, the same script resets.
    let mut rig = at_preset(0);
    move_navigate(&mut rig);
    let before = Values::read(&rig.0, 0);
    home_key(&mut rig, NONE);
    rejects("a Home that left the view", || {
        assert_eq!(Values::read(&rig.0, 0), before)
    });
}

#[test]
fn mock_home_key_does_not_repeat_and_keeps_the_overlay() {
    let mut rig = at_preset(0);
    move_navigate(&mut rig);
    let held = Event::Key {
        key: Key::Home,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: NONE,
    };
    let repeat = Event::Key {
        key: Key::Home,
        physical_key: None,
        pressed: true,
        repeat: true,
        modifiers: NONE,
    };
    let _ = rig.1.frame(&mut rig.0, vec![held]);
    let _ = rig.1.frame(&mut rig.0, Vec::new());
    move_slice_while_held(&mut rig);
    let moved = Values::read(&rig.0, 0);
    let _ = rig.1.frame(&mut rig.0, vec![repeat]);
    let _ = rig.1.frame(&mut rig.0, Vec::new());
    let once = |values: &Values| assert_eq!(*values, moved, "a held key acts once");
    once(&Values::read(&rig.0, 0));
    rejects("a repeat that ran Home", || once(&Values::home(0)));

    // Over the `?` overlay, which takes every key, it does nothing.
    let mut rig = at_preset(0);
    move_navigate(&mut rig);
    let before = Values::read(&rig.0, 0);
    rig.0.keyboard.shortcuts_open = true;
    let _ = rig.1.frame(&mut rig.0, Vec::new());
    home_key(&mut rig, NONE);
    let taken = |values: &Values| assert_eq!(*values, before, "the overlay takes it");
    taken(&Values::read(&rig.0, 0));
    rejects("a Home under the overlay", || taken(&Values::home(0)));
}

/// Moves `z₀` through the contract, the Home key still down.
fn move_slice_while_held(rig: &mut Rig) {
    let mut z0 = rig.0.snapshot().sim.plane.z0;
    z0[2] = 0.5;
    rig.0.set_field(mv::z0_edit(z0));
    let _ = rig.1.frame(&mut rig.0, Vec::new());
}

/// Home's locked landing: the home view exactly, the lock and its anchor kept (K5).
#[test]
fn mock_home_locked_lands_on_the_home_view() {
    let mut rig = at_preset(0);
    move_all(&mut rig);
    let sim = rig.0.snapshot().sim.clone();
    let lock = Lock {
        locked: true,
        z_locked: mv::point(&sim.plane, 0.75, 0.25),
    };
    rig.0.set_field(mv::lock_edit(lock.clone()));
    let _ = rig.1.frame(&mut rig.0, Vec::new());
    let depth = rig.0.snapshot().history.undo_depth;
    click_button(&mut rig);
    check_home(&Values::read(&rig.0, 0), 0);
    let landed = |z0: Latent, kept: &Lock, now: u32| {
        assert_eq!(z0, PRESET_HOMES[0].base);
        assert_eq!(*kept, lock, "the lock and its anchor stay");
        assert_eq!(now, depth + 1, "one entry");
    };
    let after = rig.0.snapshot();
    let (z0, now, kept) = (
        after.sim.plane.z0,
        after.history.undo_depth,
        after.sim.lock.clone(),
    );
    landed(z0, &kept, now);
    // Controls: a Home that stopped off the home view, dropped the lock, or took two entries.
    rejects("a landing off the home view", || {
        landed(sim.plane.z0, &kept, now)
    });
    rejects("a dropped lock", || {
        let dropped = Lock {
            locked: false,
            ..lock.clone()
        };
        landed(z0, &dropped, now)
    });
    rig.0.set_field(mv::z0_edit(sim.plane.z0));
    let _ = rig.1.frame(&mut rig.0, Vec::new());
    let two = rig.0.snapshot().history.undo_depth;
    rejects("a Home of two entries", || landed(z0, &kept, two));
}

/// What Home must leave alone.
#[derive(Debug, PartialEq)]
struct Left {
    preset: Option<usize>,
    axes: (usize, usize),
    slice: engine::contract::sim_config::Slice,
    playhead: engine::contract::render_state::Playhead,
    stain: engine::contract::render_state::StainGraph,
    overlays: engine::contract::render_state::Overlays,
    lock: engine::contract::sim_config::Lock,
    splits: crate::layout::Splits,
    places: crate::windows::place::Places,
    compass: (mv::Touch, crate::explore::compass::views::CompassView),
    kept: engine::contract::view_ui::KeptOrbits,
    open: Vec<Window>,
}

fn left(rig: &Rig) -> Left {
    let snapshot = rig.0.snapshot();
    let view = View::read(&snapshot.sim);
    Left {
        preset: view.preset,
        axes: (view.a, view.b),
        slice: snapshot.sim.slice.clone(),
        playhead: snapshot.render.playhead.clone(),
        stain: snapshot.render.stain_graph.clone(),
        overlays: snapshot.render.overlays.clone(),
        lock: snapshot.sim.lock.clone(),
        splits: rig.0.splits,
        places: rig.0.places.clone(),
        compass: (rig.0.manifold.compass.mode, rig.0.manifold.compass.view),
        kept: rig.0.view.kept_orbits.clone(),
        open: rig.0.view.windows.open.clone(),
    }
}

#[test]
fn mock_home_leaves_alone_everything_else() {
    let mut rig = at_preset(0);
    move_all(&mut rig);
    // The playhead off 0, the stain edited, the D axis and a target changed, a splitter dragged, a window moved,
    // Alt+1's overlay on, the compass in Slice.
    step(
        &mut rig,
        time::SCRUBBER,
        Key::ArrowRight,
        Modifiers::SHIFT,
        2,
    );
    let edit = crate::stain::edited(&rig.0.snapshot().render.stain_graph, |g| {
        g.set_occupant(
            engine::contract::render_state::NodeId(2),
            engine::contract::render_state::Occupant::Field("diffusion_slope_valid".into()),
        )
    })
    .expect("a source's field");
    rig.0.set_field(edit);
    let normal = mv::normal_edit(&View::read(&rig.0.snapshot().sim), 7).expect("a normal");
    rig.0.set_field(normal);
    drag_splitter(&mut rig.1, &mut rig.0, Splitter::ManifoldFigure, 20.0);
    open(&mut rig.1, &mut rig.0, Window::Run);
    drag_title(
        &mut rig.1,
        &mut rig.0,
        Window::Run,
        eframe::egui::vec2(40.0, 30.0),
    );
    press(&mut rig.1, &mut rig.0, Key::Num1, Modifiers::ALT);
    rig.0.manifold.compass.mode = mv::Touch::Slice;
    let _ = rig.1.frame(&mut rig.0, Vec::new());
    let before = left(&rig);
    let mut kept = left(&rig);
    assert_ne!(before.playhead.t, 0.0, "the playhead moved");
    assert_eq!(before.slice.frame.tilt_y as usize, MU1, "Y moved");
    click_button(&mut rig);
    let after = left(&rig);
    // Home zeroes the tilt, so the stored angles beside the basis go to 0 with it; the rest is as it was.
    (kept.slice.frame.tau1, kept.slice.frame.tau2) = (0.0, 0.0);
    assert_eq!(after, kept);
    check_home(&Values::read(&rig.0, 0), 0);
    // Controls: a Home touching the playhead, a target, D or the layout fails.
    let mut wrong = left(&rig);
    wrong.playhead.t = 0.0;
    rejects("a Home resetting the playhead", || assert_eq!(wrong, kept));
    let mut wrong = left(&rig);
    wrong.slice.frame.tilt_y = wrong.slice.frame.normal;
    rejects("a Home resetting a target", || assert_eq!(wrong, kept));
    let mut wrong = left(&rig);
    wrong.slice.frame.normal = 3;
    rejects("a Home resetting D", || assert_eq!(wrong, kept));
    let mut wrong = left(&rig);
    wrong.splits = Default::default();
    rejects("a Home resetting the layout", || assert_eq!(wrong, kept));
    let mut wrong = left(&rig);
    wrong.slice.frame.tau1 = before.slice.frame.tau1;
    rejects("a Home leaving the stored angles", || {
        assert_eq!(wrong, kept)
    });
}

#[test]
fn mock_home_view_menu_is_first_with_its_shortcut() {
    let rig = at_preset(0);
    let tree = rig.0.keyboard.tree(rig.0.view.mode);
    let children = tree.children(Some("view"));
    let is_home = |i: usize| assert_eq!(children.get(i), Some(&HOME.0));
    is_home(0);
    rejects("Home past the first entry", || is_home(1));
    assert_eq!(top_bar::HOME.1, "Home");
    let row_of = |shortcut: &str| {
        let row = crate::keyboard::keymap::SHORTCUTS
            .iter()
            .find(|(key, _)| *key == shortcut);
        assert!(row.is_some_and(|(_, action)| action.contains("chart preset")));
    };
    row_of("Home");
    rejects("a row of another key", || row_of("F3"));
}

mod figure_clip_with_console {
    use crate::app::App;
    use crate::capture::{FORMAT, PIXELS_PER_POINT, SIZE};
    use crate::cli::mock::canvas_flagging;
    use crate::explore::lock::GOLD;
    use crate::headless::Headless;
    use crate::layout::Layout;
    use crate::mock::MockEngine;
    use crate::side::MockSide;
    use crate::windows::console;
    use eframe::egui::{Event, FullOutput, Key, Modifiers, PointerButton, Pos2, Rect, Shape};
    use engine::contract::view_ui::Window;

    type Rig = (App<MockSide>, Headless);

    fn rejects(what: &str, check: impl FnOnce()) {
        let failed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(check)).is_err();
        assert!(failed, "the control passed: {what}");
    }

    fn rig() -> Rig {
        let canvas = canvas_flagging(None).expect("the mock's device");
        let mut app = App::new(MockSide::new(MockEngine::frozen(), Some(canvas)), FORMAT);
        let mut h = Headless::new(SIZE, PIXELS_PER_POINT);
        settle(&mut h, &mut app);
        (app, h)
    }

    fn settle(h: &mut Headless, app: &mut App<MockSide>) {
        for _ in 0..4 {
            let _ = h.frame(app, Vec::new());
        }
    }

    fn key(key: Key, pressed: bool, modifiers: Modifiers) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers,
        }
    }

    fn press(h: &mut Headless, app: &mut App<MockSide>, k: Key) -> FullOutput {
        let out = h.frame(app, vec![key(k, true, Modifiers::NONE)]);
        let _ = h.frame(app, vec![key(k, false, Modifiers::NONE)]);
        out
    }

    /// A click at `at`, returning the frame of its release: the frame in which it acts.
    fn click(h: &mut Headless, app: &mut App<MockSide>, at: Pos2) -> FullOutput {
        let button = |pressed| Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        let _ = h.frame(app, vec![Event::PointerMoved(at)]);
        let _ = h.frame(app, vec![button(true)]);
        h.frame(app, vec![button(false)])
    }

    fn open(h: &mut Headless, app: &mut App<MockSide>) {
        let _ = h.frame(app, vec![key(Key::Tab, true, Modifiers::SHIFT)]);
        let _ = h.frame(app, vec![key(Key::Tab, false, Modifiers::SHIFT)]);
        let _ = press(h, app, Key::Enter);
        settle(h, app);
        assert!(app.is_open(Window::Console), "opened");
    }

    /// The rect the figure's paint callback is clipped to in `output`.
    fn figure_clip(output: &FullOutput) -> Rect {
        output
            .shapes
            .iter()
            .find(|s| matches!(s.shape, Shape::Callback(_)))
            .expect("the figure painted")
            .clip_rect
    }

    fn covered(clip: Rect) {
        assert!(clip.height() <= 0.0, "the figure shows: {clip:?}");
    }

    fn whole(h: &Headless, app: &App<MockSide>, clip: Rect) {
        let layout = Layout::with_splits(h.screen(), PIXELS_PER_POINT, &app.splits);
        assert_eq!(clip, layout.figure);
    }

    fn place(app: &App<MockSide>, id: &str) -> Rect {
        app.keyboard.place_of(id).expect("placed").rect
    }

    /// Whether `output` draws the lock's reticle ring, its gold circle.
    fn reticle(output: &FullOutput) -> bool {
        fn find(shape: &Shape) -> bool {
            match shape {
                Shape::Vec(v) => v.iter().any(find),
                Shape::Circle(c) => c.stroke.color == GOLD,
                _ => false,
            }
        }
        output.shapes.iter().any(|s| find(&s.shape))
    }

    #[test]
    fn a_click_on_maximise_moves_the_figures_clip_with_the_console_in_its_frame() {
        let (mut app, mut h) = rig();
        open(&mut h, &mut app);
        let at = place(&app, console::MAXIMISE).center();
        let out = click(&mut h, &mut app, at);
        assert!(app.windows.console.maximised, "the click maximised it");
        covered(figure_clip(&out));
        // What the same frame drew of the console agrees with the clip: no strip left uncovered by both.
        let layout = Layout::with_splits(h.screen(), PIXELS_PER_POINT, &app.splits);
        let top = place(&app, console::WINDOW).min.y;
        assert!(
            top <= layout.figure.min.y,
            "the clip gave way, the console at {top} did not reach {}",
            layout.figure.min.y
        );
        settle(&mut h, &mut app);
        let at = place(&app, console::MAXIMISE).center();
        let out = click(&mut h, &mut app, at);
        assert!(!app.windows.console.maximised, "the click restored it");
        whole(&h, &app, figure_clip(&out));
        rejects("a figure drawn whole under a maximised console", || {
            covered(figure_clip(&out))
        });
    }

    #[test]
    fn a_click_on_the_close_gives_the_figure_back_in_its_frame() {
        let (mut app, mut h) = rig();
        open(&mut h, &mut app);
        let _ = press(&mut h, &mut app, Key::M);
        settle(&mut h, &mut app);
        assert!(app.windows.console.maximised, "M maximised it");
        covered(figure_clip(&h.frame(&mut app, Vec::new())));
        let at = place(&app, console::CLOSE).center();
        let out = click(&mut h, &mut app, at);
        assert!(!app.is_open(Window::Console), "the click closed it");
        whole(&h, &app, figure_clip(&out));
        rejects("the clip of the frame before", || {
            covered(figure_clip(&out))
        });
    }

    #[test]
    fn the_reticle_goes_and_returns_in_the_frame_of_m() {
        let (mut app, mut h) = rig();
        let _ = press(&mut h, &mut app, Key::Tab);
        let _ = press(&mut h, &mut app, Key::Tab);
        let _ = press(&mut h, &mut app, Key::Tab);
        let figure = Layout::with_splits(h.screen(), PIXELS_PER_POINT, &app.splits).figure;
        let _ = h.frame(&mut app, vec![Event::PointerMoved(figure.center())]);
        settle(&mut h, &mut app);
        let _ = press(&mut h, &mut app, Key::K);
        settle(&mut h, &mut app);
        assert!(app.snapshot().sim.lock.locked, "K locks");
        let shown = h.frame(&mut app, Vec::new());
        assert!(reticle(&shown), "no reticle to cover");
        app.view.focus.path.clear();
        open(&mut h, &mut app);
        let maximised = press(&mut h, &mut app, Key::M);
        assert!(app.windows.console.maximised);
        assert!(!reticle(&maximised), "the reticle in M's frame");
        settle(&mut h, &mut app);
        let restored = press(&mut h, &mut app, Key::M);
        assert!(!app.windows.console.maximised);
        assert!(reticle(&restored), "no reticle in M's restoring frame");
        rejects("a reticle under the maximised console", || {
            assert!(reticle(&maximised))
        });
    }
}

mod home_resets {
    use std::f64::consts::{FRAC_PI_2, PI};

    use crate::app::App;
    use crate::capture::{self, PIXELS_PER_POINT, SIZE};
    use crate::explore::manifold_view::chart::preset_edit;
    use crate::explore::manifold_view::reset::{
        self, command, enabled, home, home_enabled, home_rect, Section, ALREADY_HOME, HOME_TOOLTIP,
        NO_PRESET, SECTIONS,
    };
    use crate::explore::manifold_view::{
        self as mv, basis_edit, lock_edit, slice_axis, target_choices, z0_edit, View, PRESETS,
        PRESET_HOMES,
    };
    use crate::explore::{top_bar, FIGURE};
    use crate::headless::Headless;
    use crate::layout::Layout;
    use crate::mock::MockEngine;
    use crate::side::MockSide;
    use crate::windows::{console, entry, run};
    use eframe::egui::{accesskit::Role, pos2, vec2, Event, Key, Modifiers, PointerButton, Pos2};
    use eframe::egui::{Rect, Shape};
    use engine::contract::set_field::{Edit, SetField, SimField};
    use engine::contract::sim_config::{
        Latent, Lock, Plane, SimConfig, SliceFrame, TiltMap, LATENT_DIM,
    };
    use engine::contract::view_ui::{KeyMode, Mode, Window};

    const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;
    const NONE: Modifiers = Modifiers::NONE;
    /// The tolerance of "at the preset's values".
    const TOL: f64 = 1e-12;
    /// A key no command has: it turns keyboard navigation on and does nothing else.
    const UNBOUND: Key = Key::F12;

    /// A row of §G7's table: the preset's axes, base point, centre and window.
    type Row = ((usize, usize), Latent, (f64, f64), f64);

    /// §G7's table as it was transcribed, each preset's axes, base point, centre and window, its `z_β` the control of the
    /// sigmoid β link the table was written under, `β = π·σ(z_β)`.
    const G7_SIGMOID: [Row; 6] = {
        let main = [0.180, 0.410, 0.0, -0.227, 0.0, 0.312, 0.333, 0.333];
        [
            ((0, 1), main, (0.180, 0.410), 1.0),
            (
                (2, 3),
                [0.250, 0.500, 0.125, -0.250, 0.0625, 0.375, 0.250, -0.125],
                (0.125, -0.250),
                0.5,
            ),
            ((4, 5), main, (0.0, 0.312), 1.0),
            ((6, 7), main, (0.333, 0.333), 1.0),
            ((0, 6), main, (0.180, 0.333), 1.0),
            ((5, 6), main, (0.312, 0.333), 1.0),
        ]
    };

    /// `z_β` of the main base point and of the second preset's, each the control of the periodic β link, `β = z_β + π/2`,
    /// at the same β the table's value gave: `π·σ(0.410) − π/2` and `π·σ(0.500) − π/2`.
    const Z_BETA: [f64; 2] = [0.31757693755701344, 0.3847173352672657];

    /// §G7's table with each `z_β` converted: the base points', and the first preset's centre, the one preset whose plane
    /// runs along `z_β`; its window is the same number.
    const G7: [Row; 6] = {
        let mut table = G7_SIGMOID;
        let mut p = 0;
        while p < table.len() {
            table[p].1[1] = Z_BETA[if p == 1 { 1 } else { 0 }];
            p += 1;
        }
        table[0].2 .1 = Z_BETA[0];
        table
    };

    /// The periodic link's control at the β the sigmoid link gave its control `z`: `π·σ(z) − π/2`.
    fn converted(z: f64) -> f64 {
        PI / (1.0 + (-z).exp()) - FRAC_PI_2
    }

    /// Asserts that `check` panics: the check can fail.
    fn rejects(what: &str, check: impl FnOnce()) {
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(check));
        assert!(
            outcome.is_err(),
            "the check passed on {what}, which it must reject"
        );
    }

    fn e(i: usize, s: f64) -> Latent {
        let mut v = [0.0; LATENT_DIM];
        v[i] = s;
        v
    }

    /// Basis, written out here: `u₁ = cos τ₁ e_a + sin τ₁ e_X`, `u₂ = cos τ₂ e_b + sin τ₂ e_Y`, `q₁ = σ(cos γ u₁ +
    /// sin γ u₂)`, `q₂ = σ(cos γ u₂ − sin γ u₁)`.
    fn e1_basis(
        (a, b): (usize, usize),
        (x, y): (usize, usize),
        sigma: f64,
        (t1, t2, g): (f64, f64, f64),
    ) -> (Latent, Latent) {
        let (mut u1, mut u2) = ([0.0; LATENT_DIM], [0.0; LATENT_DIM]);
        u1[a] = t1.cos();
        u1[x] += t1.sin();
        u2[b] = t2.cos();
        u2[y] += t2.sin();
        let (mut q1, mut q2) = ([0.0; LATENT_DIM], [0.0; LATENT_DIM]);
        for i in 0..LATENT_DIM {
            q1[i] = sigma * (g.cos() * u1[i] + g.sin() * u2[i]);
            q2[i] = sigma * (g.cos() * u2[i] - g.sin() * u1[i]);
        }
        (q1, q2)
    }

    /// `edits` applied to `sim`: a reset and Home may edit only `z₀` and the basis, so any other field panics here, which
    /// also holds the targets, H, V and D still. The slice frame's angles, stored beside the basis, follow it in the same
    /// edit: an edit of the frame that changes nothing else carries the basis.
    fn apply(sim: &mut SimConfig, edits: &[SetField]) {
        for edit in edits {
            match &edit.edit {
                Edit::Sim(SimField::Z0(z0)) => sim.plane.z0 = *z0,
                Edit::Sim(SimField::Basis { q1, q2 }) => {
                    sim.plane.q1 = *q1;
                    sim.plane.q2 = *q2;
                }
                Edit::Sim(SimField::SliceFrame {
                    frame,
                    basis: Some((q1, q2)),
                }) if SliceFrame {
                    tau1: 0.0,
                    tau2: 0.0,
                    ..*frame
                } == SliceFrame {
                    tau1: 0.0,
                    tau2: 0.0,
                    ..sim.slice.frame
                } =>
                {
                    sim.slice.frame = *frame;
                    sim.plane.q1 = *q1;
                    sim.plane.q2 = *q2;
                }
                other => panic!("a reset edited {other:?}"),
            }
        }
    }

    fn near(a: &Latent, b: &Latent) -> bool {
        a.iter().zip(b).all(|(x, y)| (x - y).abs() <= TOL)
    }

    fn base_sim() -> SimConfig {
        let (mut app, mut h) = rig();
        let _ = h.frame(&mut app, Vec::new());
        app.snapshot().sim.clone()
    }

    /// `base` at preset `p`, the pose given, targets `(x, y)`, `z₀` off the base point in all eight coordinates.
    fn pose(
        base: &SimConfig,
        p: usize,
        (x, y): (usize, usize),
        sigma: f64,
        angles: (f64, f64, f64),
    ) -> SimConfig {
        let mut sim = base.clone();
        let (a, b) = PRESETS[p];
        let (q1, q2) = e1_basis((a, b), (x, y), sigma, angles);
        sim.plane = Plane {
            z0: std::array::from_fn(|i| PRESET_HOMES[p].base[i] + 0.0625 * (i as f64 + 1.0)),
            q1,
            q2,
        };
        // The basis is Lean each axis's, its angles stored as set beside it.
        sim.slice.frame = SliceFrame {
            normal: u32::try_from(slice_axis(a, b)).expect("an index"),
            tilt_x: u32::try_from(x).expect("an index"),
            tilt_y: u32::try_from(y).expect("an index"),
            tilt_map: TiltMap::Lean,
            tau1: angles.0.to_degrees(),
            tau2: angles.1.to_degrees(),
        };
        sim
    }

    /// Whether `after` is what `section`'s reset of `sim` must leave (K2).
    fn section_ok(
        sim: &SimConfig,
        after: &SimConfig,
        p: usize,
        (x, y): (usize, usize),
        sigma: f64,
        angles: (f64, f64, f64),
        section: Section,
    ) -> bool {
        let (a, b) = PRESETS[p];
        let home_at = PRESET_HOMES[p];
        let (z, was) = (&after.plane.z0, &sim.plane.z0);
        match section {
            Section::SliceCentre => {
                (0..LATENT_DIM).all(|i| {
                    let want = if i == a || i == b {
                        was[i]
                    } else {
                        home_at.base[i]
                    };
                    z[i].to_bits() == want.to_bits()
                }) && after.plane.q1 == sim.plane.q1
                    && after.plane.q2 == sim.plane.q2
            }
            Section::Tilt => {
                z == was
                    && near(&after.plane.q1, &e(a, sigma))
                    && near(&after.plane.q2, &e(b, sigma))
            }
            Section::Navigate => {
                let (q1, q2) = e1_basis((a, b), (x, y), home_at.window, angles);
                (0..LATENT_DIM).all(|i| {
                    let want = if i == a || i == b {
                        home_at.base[i]
                    } else {
                        was[i]
                    };
                    (z[i] - want).abs() <= TOL
                }) && near(&after.plane.q1, &q1)
                    && near(&after.plane.q2, &q2)
            }
        }
    }

    /// `section`'s reset is dimmed on `after`.
    fn dimmed_after(after: &SimConfig, section: Section) -> Result<(), String> {
        if enabled(after, section) {
            return Err(format!("{section:?} still live after its reset"));
        }
        Ok(())
    }

    /// `sim` reads as preset `p`.
    fn reads_preset(sim: &SimConfig, p: usize) -> Result<(), String> {
        match View::read(sim).preset {
            Some(read) if read == p => Ok(()),
            read => Err(format!("the preset read {read:?}")),
        }
    }

    /// `s` is preset `p`'s home view, with Home dimmed on it.
    fn home_view(s: &SimConfig, p: usize) -> Result<(), String> {
        let (a, b) = PRESETS[p];
        let w = PRESET_HOMES[p].window;
        if !(near(&s.plane.z0, &PRESET_HOMES[p].base)
            && near(&s.plane.q1, &e(a, w))
            && near(&s.plane.q2, &e(b, w)))
        {
            return Err(format!("left {:?}", s.plane));
        }
        if home_enabled(s) {
            return Err("Home live at home".to_owned());
        }
        Ok(())
    }

    /// One section's reset from `sim`, checked against K2.
    fn check_section(
        sim: &SimConfig,
        p: usize,
        targets: (usize, usize),
        sigma: f64,
        angles: (f64, f64, f64),
        section: Section,
    ) -> Result<(), String> {
        let edits = command(sim, section);
        if section == Section::Tilt && angles == (0.0, 0.0, 0.0) {
            // At home already: dimmed, and it sends nothing (K10).
            return if edits.is_empty() {
                Ok(())
            } else {
                Err("Tilt at home sent edits".to_owned())
            };
        }
        if edits.is_empty() {
            return Err(format!("{section:?}: a reset that does nothing"));
        }
        let mut after = sim.clone();
        apply(&mut after, &edits);
        dimmed_after(&after, section)?;
        if !section_ok(sim, &after, p, targets, sigma, angles, section) {
            return Err(format!(
                "{section:?} moved what it must not: {:?}",
                after.plane
            ));
        }
        Ok(())
    }

    /// The sweep: `Err` names the first pose that fails.
    fn sweep(
        base: &SimConfig,
        run: impl Fn(&SimConfig, usize, (usize, usize), f64, (f64, f64, f64)) -> Result<(), String>,
    ) -> Result<usize, String> {
        let taus = [-FRAC_PI_2, -1.1, -0.2, 0.0, 0.3, 1.3, FRAC_PI_2];
        let gammas = [-PI, -2.0, -0.4, 0.0, 0.7, 2.5, PI];
        let mut n = 0;
        for p in 0..PRESETS.len() {
            let (a, b) = PRESETS[p];
            let choices = target_choices(a, b);
            for &x in &choices {
                for &y in &choices {
                    for &sigma in &[PRESET_HOMES[p].window / 8.0, PRESET_HOMES[p].window * 3.0] {
                        for &t1 in &taus {
                            for &t2 in &taus {
                                // Both tilted fully into one target: the two vectors coincide, no plane.
                                if x == y && t1.abs() == FRAC_PI_2 && t2.abs() == FRAC_PI_2 {
                                    continue;
                                }
                                for &g in &gammas {
                                    let angles = (t1, t2, g);
                                    let sim = pose(base, p, (x, y), sigma, angles);
                                    run(&sim, p, (x, y), sigma, angles).map_err(|why| {
                                        format!(
                                            "preset {p}, X {x}, Y {y}, σ {sigma}, {angles:?}: {why}"
                                        )
                                    })?;
                                    n += 1;
                                }
                            }
                        }
                    }
                }
            }
        }
        Ok(n)
    }

    fn rig() -> (App<MockSide>, Headless) {
        (
            App::new(MockSide::new(MockEngine::frozen(), None), FORMAT),
            Headless::new(SIZE, PIXELS_PER_POINT),
        )
    }

    struct Rig {
        app: App<MockSide>,
        h: Headless,
    }

    impl Rig {
        fn new(p: usize) -> Self {
            let (mut app, mut h) = rig();
            let _ = h.frame(&mut app, Vec::new());
            let (a, b) = PRESETS[p];
            let w = PRESET_HOMES[p].window;
            app.set_field(z0_edit(PRESET_HOMES[p].base));
            app.set_field(basis_edit((e(a, w), e(b, w))));
            let mut rig = Self { app, h };
            rig.idle(3);
            rig
        }

        fn idle(&mut self, n: usize) {
            for _ in 0..n {
                let _ = self.h.frame(&mut self.app, Vec::new());
            }
        }

        fn sim(&self) -> &SimConfig {
            &self.app.snapshot().sim
        }

        fn depth(&self) -> u32 {
            self.app.snapshot().history.undo_depth
        }

        /// All three sections off home: `z₀` in all eight coordinates, the tilts on, the scale doubled. Directly through
        /// the contract, each edit its own entry.
        fn moved(&mut self) {
            let p = View::read(self.sim()).preset.expect("a preset");
            let (a, b) = PRESETS[p];
            let frame = self.sim().slice.frame;
            let (x, y) = (frame.tilt_x as usize, frame.tilt_y as usize);
            let w = PRESET_HOMES[p].window;
            let z0: Latent =
                std::array::from_fn(|i| PRESET_HOMES[p].base[i] + 0.03125 * (i as f64 + 1.0));
            self.app.set_field(z0_edit(z0));
            self.app.set_field(basis_edit(e1_basis(
                (a, b),
                (x, y),
                2.0 * w,
                (0.3, -0.2, 0.4),
            )));
            self.idle(3);
        }

        fn key(&mut self, key: Key, modifiers: Modifiers) {
            for events in capture::key(key, modifiers) {
                let _ = self.h.frame(&mut self.app, events);
            }
            self.idle(1);
        }

        /// The focus at `id`, keyboard navigation on.
        fn focus(&mut self, id: &str) {
            self.app.view.focus.path = self.app.keyboard.tree(self.app.view.mode).path_to(id);
            self.key(UNBOUND, NONE);
        }

        fn click(&mut self, at: Pos2) {
            for events in capture::click(at) {
                let _ = self.h.frame(&mut self.app, events);
            }
            self.idle(1);
        }

        fn click_scope(&mut self, id: &str) {
            let at = self
                .app
                .keyboard
                .place_of(id)
                .unwrap_or_else(|| panic!("{id} placed"))
                .rect
                .center();
            self.click(at);
        }

        fn canvas(&self) -> Rect {
            Layout::with_splits(self.h.screen(), PIXELS_PER_POINT, &self.app.splits).figure
        }

        fn button(&self) -> Rect {
            home_rect(self.canvas())
        }

        fn open(&mut self, window: Window) {
            self.idle(1);
            self.app.open_window(&self.h.ctx, window, None);
            self.idle(4);
        }

        fn drawn(&self, window: Window) -> Rect {
            self.app
                .keyboard
                .place_of(entry(window).scope)
                .unwrap_or_else(|| panic!("{window:?} drawn"))
                .rect
        }

        /// A pointer drag from `from` to `to`, released, then frames to settle.
        fn drag(&mut self, from: Pos2, to: Pos2) {
            let button = |pos, pressed| Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: NONE,
            };
            let mut frames = vec![vec![Event::PointerMoved(from)], vec![button(from, true)]];
            for k in 1..=4 {
                frames.push(vec![Event::PointerMoved(
                    from + (to - from) * (k as f32 / 4.0),
                )]);
            }
            frames.push(vec![button(to, false)]);
            for events in frames {
                let _ = self.h.frame(&mut self.app, events);
            }
            self.idle(4);
        }

        /// Asserts the preset's home view, within tolerance.
        fn at_home(&self, p: usize, what: &str) {
            let (a, b) = PRESETS[p];
            let w = PRESET_HOMES[p].window;
            let plane = &self.sim().plane;
            assert!(
                near(&plane.z0, &PRESET_HOMES[p].base),
                "{what}: z₀ {plane:?}"
            );
            assert!(near(&plane.q1, &e(a, w)), "{what}: q₁ {plane:?}");
            assert!(near(&plane.q2, &e(b, w)), "{what}: q₂ {plane:?}");
        }

        /// The tooltips showing after the pointer rests at `at`.
        fn tooltip(&mut self, at: Pos2) -> String {
            let _ = self.h.frame(&mut self.app, vec![Event::PointerMoved(at)]);
            let mut texts = String::new();
            for _ in 0..80 {
                let out = self.h.frame(&mut self.app, Vec::new());
                for clipped in &out.shapes {
                    flatten(&clipped.shape, &mut texts);
                }
            }
            texts
        }
    }

    fn flatten(shape: &Shape, out: &mut String) {
        match shape {
            Shape::Vec(shapes) => shapes.iter().for_each(|s| flatten(s, out)),
            Shape::Text(text) => {
                out.push_str(text.galley.text());
                out.push('\n');
            }
            _ => {}
        }
    }

    // ---------------------------------------------------------------------------------------------------------------------
    // The table.

    fn check_table(table: &[Row; 6]) {
        for (p, &(axes, base, centre, window)) in table.iter().enumerate() {
            assert_eq!(PRESETS[p], axes, "preset {p}'s axes");
            assert_eq!(PRESET_HOMES[p].base, base, "preset {p}'s base point");
            assert_eq!(
                PRESET_HOMES[p].centre(axes.0, axes.1),
                centre,
                "preset {p}'s centre"
            );
            assert_eq!(PRESET_HOMES[p].window, window, "preset {p}'s window");
        }
    }

    #[test]
    fn presets_carry_g7_table() {
        check_table(&G7);
        // Each converted `z_β` is the table's own through the conversion, to a few ulps of its rounding.
        for (p, (new, old)) in G7.iter().zip(&G7_SIGMOID).enumerate() {
            let (z, want) = (new.1[1], converted(old.1[1]));
            assert!(
                (z - want).abs() <= 4.0 * f64::EPSILON,
                "preset {p}'s z_β {z}, converted {want}"
            );
        }
        rejects("a z_β left as the sigmoid link's", || {
            assert!((G7_SIGMOID[0].1[1] - converted(0.410)).abs() <= 4.0 * f64::EPSILON)
        });
        // Control: the table as transcribed, its `z_β` still the sigmoid link's.
        rejects("the table before the conversion", || {
            check_table(&G7_SIGMOID)
        });
        assert_ne!(PRESET_HOMES[0].base, PRESET_HOMES[1].base, "other values");
        let (mu1, mu2) = (PRESET_HOMES[0].base[6], PRESET_HOMES[0].base[7]);
        assert!(
            mu1 != 0.0 && mu2 != 0.0,
            "non-zero masses in the test preset"
        );
        // Control: a table a digit off.
        let mut wrong = G7;
        wrong[1].3 = 1.0;
        rejects("a window the table does not hold", || check_table(&wrong));
    }

    #[test]
    fn mock_opens_at_home() {
        let (mut app, mut h) = rig();
        let _ = h.frame(&mut app, Vec::new());
        let at_home = |app: &App<MockSide>| {
            assert!(!home_enabled(&app.snapshot().sim), "the mock opens at home");
        };
        at_home(&app);
        // Control: the same check on the app moved.
        let mut z0 = app.snapshot().sim.plane.z0;
        z0[2] += 0.25;
        app.set_field(z0_edit(z0));
        let _ = h.frame(&mut app, Vec::new());
        rejects("an app moved off home", || at_home(&app));
    }

    // ---------------------------------------------------------------------------------------------------------------------
    // At every tilt.

    #[test]
    fn each_reset_alone_over_every_preset_target_and_tilt() {
        let base = base_sim();
        let n = sweep(&base, |sim, p, targets, sigma, angles| {
            reads_preset(sim, p)?;
            for section in SECTIONS {
                check_section(sim, p, targets, sigma, angles, section)?;
            }
            Ok(())
        })
        .unwrap_or_else(|why| panic!("{why}"));
        assert!(n > 100_000, "the sweep ran {n} poses");

        // Controls, each what a GUI with the fault would leave, from one tilted pose with `z_μ1` as Y.
        let (p, targets, sigma, angles) = (0, (5, 6), 2.0, (0.3, 0.4, 0.2));
        let sim = pose(&base, p, targets, sigma, angles);
        let good = |after: &SimConfig, section| {
            section_ok(&sim, after, p, targets, sigma, angles, section)
        };
        // A reset that does nothing, on the check of what it leaves and on the check that it dims.
        for section in SECTIONS {
            rejects("a reset that does nothing", || assert!(good(&sim, section)));
            assert!(dimmed_after(&sim, section).is_err(), "{section:?} is live");
        }
        // Another preset's reading: the pose is not preset 1's.
        assert!(reads_preset(&sim, 1).is_err(), "the pose is preset {p}'s");
        // K2's first reading: `z₀ ← z₀ + P⊥(b − z₀)`, across the tilted plane.
        let mut across = sim.clone();
        let (q1, q2) = (sim.plane.q1, sim.plane.q2);
        let dot = |u: &Latent, v: &Latent| u.iter().zip(v).map(|(a, b)| a * b).sum::<f64>();
        let d: Latent = std::array::from_fn(|i| PRESET_HOMES[p].base[i] - sim.plane.z0[i]);
        let (g11, g12, g22) = (dot(&q1, &q1), dot(&q1, &q2), dot(&q2, &q2));
        let (d1, d2) = (dot(&d, &q1), dot(&d, &q2));
        let det = g11 * g22 - g12 * g12;
        let (s, t) = ((g22 * d1 - g12 * d2) / det, (g11 * d2 - g12 * d1) / det);
        for i in 0..LATENT_DIM {
            across.plane.z0[i] += d[i] - s * q1[i] - t * q2[i];
        }
        rejects("a Slice centre reset across the tilted plane", || {
            assert!(good(&across, Section::SliceCentre))
        });
        // A reset to literal zero.
        let mut zeroed = sim.clone();
        for i in (0..LATENT_DIM).filter(|i| ![0, 1].contains(i)) {
            zeroed.plane.z0[i] = 0.0;
        }
        rejects("a Slice centre reset to literal zero", || {
            assert!(good(&zeroed, Section::SliceCentre))
        });
        // A reset that also resets another section.
        let mut both = sim.clone();
        apply(&mut both, &command(&sim, Section::Tilt));
        apply(&mut both, &command(&sim, Section::SliceCentre));
        rejects("a Tilt reset that also resets Slice centre", || {
            assert!(good(&both, Section::Tilt))
        });
    }

    #[test]
    fn three_resets_in_all_orders_are_home_over_every_preset_target_and_tilt() {
        const ORDERS: [[usize; 3]; 6] = [
            [0, 1, 2],
            [0, 2, 1],
            [1, 0, 2],
            [1, 2, 0],
            [2, 0, 1],
            [2, 1, 0],
        ];
        let base = base_sim();
        let n = sweep(&base, |sim, p, _, _, _| {
            for order in ORDERS {
                let mut s = sim.clone();
                for i in order {
                    let edits = command(&s, SECTIONS[i]);
                    apply(&mut s, &edits);
                }
                home_view(&s, p).map_err(|why| format!("{order:?}: {why}"))?;
            }
            let mut s = sim.clone();
            apply(&mut s, &home(sim));
            home_view(&s, p).map_err(|why| format!("Home: {why}"))
        })
        .unwrap_or_else(|why| panic!("{why}"));
        assert!(n > 100_000, "the sweep ran {n} poses");
        // Controls: the check on a pose off home, and two of the three, neither of which is it.
        let sim = pose(&base, 1, (0, 6), 0.25, (0.3, 0.2, 0.1));
        assert!(home_view(&sim, 1).is_err(), "the pose is off home");
        let mut s = sim.clone();
        for section in [Section::Tilt, Section::Navigate] {
            let edits = command(&s, section);
            apply(&mut s, &edits);
        }
        rejects("two resets taken for Home", || {
            assert!(near(&s.plane.z0, &PRESET_HOMES[1].base))
        });
        assert!(home_view(&s, 1).is_err(), "two resets are no Home");
    }

    // ---------------------------------------------------------------------------------------------------------------------
    // The preset's coordinates, never the row's figures.

    #[test]
    fn dimming_tilted_reads_the_preset_coordinates() {
        let base = base_sim();
        let w = PRESET_HOMES[1].window;
        let mut sim = pose(&base, 1, (0, 6), w, (0.4, -0.3, 0.2));
        sim.plane.z0 = PRESET_HOMES[1].base;
        let slice_dimmed = |s: &SimConfig| {
            assert!(!enabled(s, Section::SliceCentre), "z₀ is at the base point");
        };
        let navigate_dimmed = |s: &SimConfig| {
            assert!(
                !enabled(s, Section::Navigate),
                "z₀ at the centre, σ at the window"
            );
        };
        slice_dimmed(&sim);
        navigate_dimmed(&sim);
        assert!(enabled(&sim, Section::Tilt));
        assert!(home_enabled(&sim));
        // Controls: a coordinate on an axis moved lights Navigate alone, one off them Slice centre alone; untilted and at
        // the window, Tilt and Home are dimmed.
        let mut moved = sim.clone();
        moved.plane.z0[2] += 1e-9;
        rejects("z₀ moved on an axis", || navigate_dimmed(&moved));
        slice_dimmed(&moved);
        let mut moved = sim.clone();
        moved.plane.z0[6] += 1e-9;
        rejects("z₀ moved off the axes", || slice_dimmed(&moved));
        navigate_dimmed(&moved);
        let mut untilted = sim.clone();
        apply(&mut untilted, &command(&sim, Section::Tilt));
        rejects("Tilt at home read as live", || {
            assert!(enabled(&untilted, Section::Tilt))
        });
        rejects("Home at home read as live", || {
            assert!(home_enabled(&untilted))
        });
        // A window of 0.5: the zoom compared as log₂(σ / σ_h), on both sides of K11's tolerance.
        let scaled = |octaves: f64| {
            let mut s = base.clone();
            let (a, b) = PRESETS[1];
            let sigma = w * octaves.exp2();
            s.plane = Plane {
                z0: PRESET_HOMES[1].base,
                q1: e(a, sigma),
                q2: e(b, sigma),
            };
            s
        };
        assert!(!enabled(&scaled(5e-13), Section::Navigate));
        assert!(enabled(&scaled(5e-12), Section::Navigate));
        rejects("σ = 1 taken for the window of a preset of 0.5", || {
            assert!(!enabled(&scaled(1.0), Section::Navigate))
        });
    }

    #[test]
    fn no_preset_every_command_is_empty() {
        // A basis out of every preset's frame: all eight coordinates in both vectors.
        let mut none = Rig::new(0);
        none.app.set_field(basis_edit((
            std::array::from_fn(|i| 0.1 + 0.01 * i as f64),
            std::array::from_fn(|i| 0.3 - 0.02 * i as f64),
        )));
        none.idle(3);
        let sim = none.sim();
        assert_eq!(View::read(sim).preset, None, "no preset holds it");
        let dimmed = |s: &SimConfig| {
            for section in SECTIONS {
                assert!(!enabled(s, section));
            }
            assert!(!home_enabled(s));
        };
        let empty = |s: &SimConfig| {
            for section in SECTIONS {
                assert!(command(s, section).is_empty());
            }
            assert!(home(s).is_empty());
        };
        let no_preset = |s: &SimConfig| assert_eq!(reset::dimmed_because(s), NO_PRESET);
        dimmed(sim);
        empty(sim);
        no_preset(sim);
        // Controls: the same three checks on a moved view with its preset active, read back from the app.
        let mut live = Rig::new(0);
        live.moved();
        assert!(View::read(live.sim()).preset.is_some(), "a preset holds it");
        rejects("a moved view dimmed", || dimmed(live.sim()));
        rejects("a moved view with no command", || empty(live.sim()));
        rejects("a preset read as none", || no_preset(live.sim()));
    }

    // ---------------------------------------------------------------------------------------------------------------------
    // The Home key, wherever the focus is.

    /// The Home key on `rig`, moved, with the focus where it is: the home view of preset `p`, one entry, the focus and the
    /// mode unchanged. The same check is run on the moved view before the key, and on each fault set in the app after it: a
    /// focus moved, a mode left, an entry too many.
    fn check_home_key(rig: &mut Rig, p: usize, what: &str, modifiers: Modifiers) {
        let (path, mode) = (rig.app.view.focus.path.clone(), rig.app.view.focus.mode);
        let depth = rig.depth();
        let landed = |rig: &Rig| {
            rig.at_home(p, what);
            assert_eq!(rig.depth(), depth + 1, "{what}: one entry");
            assert_eq!(rig.app.view.focus.path, path, "{what}: the focus stays");
            assert_eq!(rig.app.view.focus.mode, mode, "{what}: the mode stays");
        };
        rejects(&format!("{what}: a view off home"), || landed(rig));
        rig.key(Key::Home, modifiers);
        landed(rig);
        rig.app.view.focus.mode = match mode {
            KeyMode::Navigation => KeyMode::Interaction,
            KeyMode::Interaction => KeyMode::Navigation,
        };
        rejects(&format!("{what}: a mode left"), || landed(rig));
        rig.app.view.focus.mode = mode;
        rig.app.view.focus.path.pop();
        rejects(&format!("{what}: a focus moved"), || landed(rig));
        rig.app.view.focus.path.clone_from(&path);
        let z0 = rig.sim().plane.z0;
        let mut off = z0;
        off[2] += 0.25;
        rig.app.set_field(z0_edit(off));
        rig.app.set_field(z0_edit(z0));
        rig.idle(1);
        rejects(&format!("{what}: more entries"), || landed(rig));
    }

    /// The Home key from `id`, `enter` going in first, on a moved rig.
    fn home_from(setup: impl Fn(&mut Rig), id: &str, enter: bool, modifiers: Modifiers) {
        let mut rig = Rig::new(0);
        setup(&mut rig);
        rig.moved();
        rig.focus(id);
        if enter {
            rig.key(Key::Enter, NONE);
            assert_eq!(rig.app.view.focus.mode, KeyMode::Interaction, "{id}");
        }
        check_home_key(&mut rig, 0, id, modifiers);
    }

    #[test]
    fn home_key_on_elements_of_every_kind() {
        let plain = |_: &mut Rig| {};
        let run_open = |rig: &mut Rig| rig.open(Window::Run);
        let console_open = |rig: &mut Rig| rig.open(Window::Console);
        home_from(plain, crate::explore::time::SCRUBBER, true, NONE);
        home_from(plain, mv::ZOOM, true, NONE);
        home_from(plain, mv::TILT_X, false, NONE);
        home_from(run_open, run::T_HORIZON, false, NONE);
        home_from(run_open, run::T_HORIZON, true, NONE);
        home_from(console_open, console::HEADER, false, NONE);
        home_from(console_open, console::LOG, false, NONE);
        // Shift and Alt leave it Home.
        home_from(plain, FIGURE, false, Modifiers::SHIFT);
        home_from(plain, mv::SLIDERS[2], true, Modifiers::ALT);
        // Control: End and Page Up are no Home.
        let mut rig = Rig::new(0);
        rig.moved();
        let before = rig.sim().plane.clone();
        rig.focus(FIGURE);
        rig.key(Key::End, NONE);
        rig.key(Key::PageUp, NONE);
        let untouched = |rig: &Rig| assert_eq!(rig.sim().plane, before);
        untouched(&rig);
        rejects("a Home key that did nothing", || {
            rig.key(Key::PageDown, NONE);
            rig.at_home(0, "Page Down")
        });
        // The same check after a real Home.
        rig.key(Key::Home, NONE);
        rejects("the Home key taken for End", || untouched(&rig));
    }

    #[test]
    fn home_key_with_a_menu_open_and_on_the_stain_page() {
        // View's menu open from the keyboard.
        let mut rig = Rig::new(0);
        rig.moved();
        rig.focus("view");
        rig.key(Key::Enter, NONE);
        check_home_key(&mut rig, 0, "View's menu open", NONE);
        // On the Stain page, navigating and interacting.
        for enter in [false, true] {
            let mut rig = Rig::new(1);
            rig.moved();
            rig.app.view.mode = Mode::Stain;
            rig.idle(3);
            rig.focus(crate::stain::CANVAS);
            if enter {
                rig.key(Key::Enter, NONE);
            }
            check_home_key(&mut rig, 1, "the Stain page", NONE);
        }
    }

    #[test]
    fn home_key_after_a_mouse_click_acts_and_shows_the_ring() {
        let mut rig = Rig::new(0);
        rig.moved();
        let hidden = |rig: &Rig| assert!(!rig.app.keyboard.navigating(), "the click hid the ring");
        let shown =
            |rig: &Rig| assert!(rig.app.keyboard.navigating(), "the key shows the ring (K1)");
        rig.key(UNBOUND, NONE);
        rejects("the ring on before the click", || hidden(&rig));
        let beside = rig.button().center() - vec2(90.0, -40.0);
        rig.click(beside);
        hidden(&rig);
        rejects("the ring off after the click", || shown(&rig));
        rejects("a view off home", || rig.at_home(0, "after a click"));
        rig.key(Key::Home, NONE);
        rig.at_home(0, "after a click");
        shown(&rig);
    }

    /// Slider 2's number box on a moved rig: `.25` typed over its text, the Home key if `home_key`, `-`, Enter. Returns the
    /// rig, and `q₁` when the text was typed.
    fn type_in_the_box(home_key: bool) -> (Rig, Latent) {
        let mut rig = Rig::new(0);
        rig.moved();
        let row = rig
            .app
            .keyboard
            .place_of(mv::SLIDERS[2])
            .expect("placed")
            .rect;
        let out = rig.h.frame(&mut rig.app, Vec::new());
        let update = out.platform_output.accesskit_update.expect("a tree");
        let at = update
            .nodes
            .iter()
            .filter(|(_, n)| n.role() == Role::SpinButton)
            .filter_map(|(_, n)| n.bounds())
            .map(|b| pos2(((b.x0 + b.x1) / 2.0) as f32, ((b.y0 + b.y1) / 2.0) as f32))
            .find(|c| (c.y - row.center().y).abs() < row.height() && c.x > row.min.x)
            .expect("slider 2's number box");
        rig.click(at);
        let select_all = Event::Key {
            key: Key::A,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::COMMAND,
        };
        let _ = rig.h.frame(&mut rig.app, vec![select_all]);
        let _ = rig
            .h
            .frame(&mut rig.app, vec![Event::Text(".25".to_owned())]);
        let q1 = rig.sim().plane.q1;
        if home_key {
            rig.key(Key::Home, NONE);
        }
        (rig, q1)
    }

    /// The rest of [`type_in_the_box`]: `-` at the caret, then Enter.
    fn finish_typing(rig: &mut Rig) {
        let _ = rig.h.frame(&mut rig.app, vec![Event::Text("-".to_owned())]);
        rig.key(Key::Enter, NONE);
        rig.idle(2);
    }

    #[test]
    fn home_key_in_a_number_box_moves_the_caret() {
        let nothing_reset =
            |rig: &Rig, q1: &Latent| assert_eq!(rig.sim().plane.q1, *q1, "nothing reset");
        let caret_at_start = |rig: &Rig| {
            assert_eq!(rig.sim().plane.z0[2], -0.25, "the caret went to the start");
            assert_ne!(rig.sim().plane.z0[2], PRESET_HOMES[0].base[2]);
        };
        let (mut rig, q1) = type_in_the_box(true);
        nothing_reset(&rig, &q1);
        finish_typing(&mut rig);
        caret_at_start(&rig);
        // Control: the same script without the key leaves the caret at the end, ".25-", which is no number.
        let (mut plain, _) = type_in_the_box(false);
        finish_typing(&mut plain);
        rejects("a key that left the caret", || caret_at_start(&plain));
        // Control: the key out of the field is Home, which resets `q₁`.
        let mut home_run = Rig::new(0);
        home_run.moved();
        let q1 = home_run.sim().plane.q1;
        home_run.key(Key::Home, NONE);
        home_run.at_home(0, "the key out of the field");
        rejects("a Home run from the field", || {
            nothing_reset(&home_run, &q1)
        });
    }

    // ---------------------------------------------------------------------------------------------------------------------
    // K7: the button.

    #[test]
    fn home_button_tooltips() {
        let mut rig = Rig::new(0);
        let at = rig.button().center();
        let texts = rig.tooltip(at);
        assert!(texts.contains(ALREADY_HOME), "dimmed at home: {texts}");
        rejects("a dimmed button read as live", || {
            assert!(texts.contains(HOME_TOOLTIP))
        });
        // No preset: the tooltip says so.
        let q1: Latent = std::array::from_fn(|i| 0.1 + 0.01 * i as f64);
        let q2: Latent = std::array::from_fn(|i| 0.3 - 0.02 * i as f64);
        let mut rig = Rig::new(0);
        rig.app.set_field(basis_edit((q1, q2)));
        rig.idle(3);
        let texts = rig.tooltip(at);
        assert!(texts.contains(NO_PRESET), "no preset: {texts}");
        rejects("no preset read as at home", || {
            assert!(texts.contains(ALREADY_HOME))
        });
        // Live.
        let mut rig = Rig::new(0);
        rig.moved();
        let texts = rig.tooltip(at);
        assert!(texts.contains(HOME_TOOLTIP), "live: {texts}");
        rejects("a live button read as dimmed", || {
            assert!(texts.contains(ALREADY_HOME))
        });
        rejects("a live button read as no preset", || {
            assert!(texts.contains(NO_PRESET))
        });
    }

    /// A window lying over the button's corner, which is not the figure: the click is the window's.
    #[test]
    fn home_button_does_not_take_a_click_on_a_window_over_it() {
        let mut rig = Rig::new(0);
        rig.moved();
        rig.open(Window::Run);
        let corner = rig.button().center();
        // The window is dragged so that its title, a label that takes no command, lies over the corner: found where it is
        // drawn, so the click tests the window's cover and not one of its controls. The title, not a row below it, as the
        // corner sits near the screen's top, where the window cannot rise further.
        let title = |rig: &mut Rig| {
            let output = rig.h.frame(&mut rig.app, Vec::new());
            let scale = rig.h.pixels_per_point();
            let window = rig.drawn(Window::Run);
            rig.h
                .names(&output)
                .into_iter()
                .filter(|n| n.name == run::TITLE)
                .filter_map(|n| n.rect)
                .map(|r| {
                    Rect::from_min_max(
                        pos2(r[0] as f32 / scale, r[1] as f32 / scale),
                        pos2(r[2] as f32 / scale, r[3] as f32 / scale),
                    )
                })
                .find(|r| window.contains(r.center()))
                .expect("Run's title drawn in its window")
        };
        let at = title(&mut rig).center();
        rig.drag(at, corner);
        let r = rig.drawn(Window::Run);
        assert!(r.expand(-4.0).contains(corner), "{r:?} covers {corner:?}");
        let l = title(&mut rig);
        assert!(
            l.expand(1.0).contains(corner),
            "the title {l:?} over {corner:?}"
        );
        let (plane, depth) = (rig.sim().plane.clone(), rig.depth());
        let unmoved = |rig: &Rig| assert_eq!(rig.sim().plane, plane, "the click was the window's");
        let no_command = |rig: &Rig| assert_eq!(rig.depth(), depth, "no command");
        rig.click(corner);
        unmoved(&rig);
        no_command(&rig);
        // Control: with the window closed, the same click is Home, which the same two checks refuse.
        rig.app.close_window(&rig.h.ctx, Window::Run);
        rig.idle(3);
        rig.click(corner);
        rig.at_home(0, "the button uncovered");
        rejects("a click that moved the view", || unmoved(&rig));
        rejects("a click that ran a command", || no_command(&rig));
    }

    // ---------------------------------------------------------------------------------------------------------------------
    // One entry, every way, locked and free.

    type Way = (&'static str, fn(&mut Rig));

    fn ways() -> Vec<Way> {
        vec![
            ("Slice centre's reset", |rig| {
                rig.click_scope(Section::SliceCentre.scope())
            }),
            ("Tilt's reset", |rig| rig.click_scope(Section::Tilt.scope())),
            ("Navigate's reset", |rig| {
                rig.click_scope(Section::Navigate.scope())
            }),
            ("the Home button", |rig| {
                let at = rig.button().center();
                rig.click(at);
            }),
            ("the Home key", |rig| rig.key(Key::Home, NONE)),
            ("View › Home", |rig| {
                rig.focus(top_bar::HOME.0);
                rig.key(Key::Enter, NONE);
            }),
        ]
    }

    /// A moved rig on the second preset, locked if `locked`, the pin off the centre, so the lock's rule has work to do.
    fn entry_rig(locked: bool) -> Rig {
        let mut rig = Rig::new(1);
        rig.moved();
        if locked {
            let plane = rig.sim().plane.clone();
            let z_locked: Latent =
                std::array::from_fn(|i| plane.z0[i] + 0.25 * plane.q1[i] - 0.5 * plane.q2[i]);
            rig.app.set_field(lock_edit(Lock {
                locked: true,
                z_locked,
            }));
            rig.idle(3);
        }
        rig
    }

    /// Every way to a command is one entry, one undo restoring it bit for bit and one redo setting it again. Each check is
    /// also run on the state that refutes it, read back from the app: before the way, before the undo, before the redo, and
    /// after a further edit and a changed lock; then on a Home really sent as separate entries.
    fn one_entry(locked: bool) {
        for (what, way) in ways() {
            let mut rig = entry_rig(locked);
            let (before, lock, depth) =
                (rig.sim().plane.clone(), rig.sim().lock.clone(), rig.depth());
            let acted = |rig: &Rig| assert_ne!(rig.sim().plane, before, "{what} acted");
            let one = |rig: &Rig| assert_eq!(rig.depth(), depth + 1, "{what}: one entry");
            let lock_kept = |rig: &Rig| assert_eq!(rig.sim().lock, lock, "{what}: the lock stays");
            let undone = |rig: &Rig| assert_eq!(rig.depth(), depth, "{what}: one undo");
            let restored = |rig: &Rig| {
                assert_eq!(rig.sim().plane, before, "{what}: restored bit for bit");
            };
            rejects("a command that did nothing", || acted(&rig));
            rejects("no entry", || one(&rig));
            way(&mut rig);
            let after = rig.sim().plane.clone();
            let redone =
                |rig: &Rig| assert_eq!(rig.sim().plane, after, "{what}: redo sets it again");
            acted(&rig);
            one(&rig);
            lock_kept(&rig);
            rejects("an undo that left the depth", || undone(&rig));
            rejects("an undo that restored nothing", || restored(&rig));
            rig.app.undo();
            rig.idle(3);
            undone(&rig);
            restored(&rig);
            rejects("a redo that set nothing", || redone(&rig));
            rig.app.redo();
            rig.idle(3);
            redone(&rig);
            // A further entry, and a lock changed, read back from the app.
            let mut z0 = after.z0;
            z0[2] += 0.25;
            rig.app.set_field(z0_edit(z0));
            rig.app.set_field(lock_edit(Lock {
                locked: !lock.locked,
                z_locked: lock.z_locked,
            }));
            rig.idle(3);
            rejects("two entries", || one(&rig));
            rejects("a lock changed", || lock_kept(&rig));
        }
        // A Home really sent as separate entries.
        let mut rig = entry_rig(locked);
        let depth = rig.depth();
        let one = |rig: &Rig| assert_eq!(rig.depth(), depth + 1, "one entry");
        let sim = rig.sim().clone();
        for edit in home(&sim) {
            rig.app.set_field(edit);
        }
        rig.idle(3);
        rejects("a command of two entries", || one(&rig));
    }

    #[test]
    fn each_way_is_one_entry_free() {
        one_entry(false);
    }

    #[test]
    fn each_way_is_one_entry_locked() {
        one_entry(true);
    }

    // ---------------------------------------------------------------------------------------------------------------------
    // K6: the keyboard reaches each reset, last.

    /// The arrows from the focus to `id`, ↓ alone.
    fn walk_to(rig: &mut Rig, id: &str) {
        let mut steps = 0;
        while rig.app.view.focus.path.last().map(String::as_str) != Some(id) {
            steps += 1;
            assert!(steps < 20, "the arrows never reach {id}");
            rig.key(Key::ArrowDown, NONE);
        }
    }

    #[test]
    fn each_reset_is_reached_last_and_enter_is_its_click() {
        for section in SECTIONS {
            let id = section.scope();
            let mut rig = Rig::new(0);
            rig.moved();
            let parent = match section {
                Section::SliceCentre => mv::SLICE_CENTRE,
                Section::Tilt => mv::TILT,
                Section::Navigate => mv::NAVIGATE,
            };
            let on_reset = |rig: &Rig| {
                assert_eq!(
                    rig.app.view.focus.path.last().map(String::as_str),
                    Some(id),
                    "{section:?}: on its reset"
                );
            };
            let not_on_reset = |rig: &Rig| {
                assert_ne!(
                    rig.app.view.focus.path.last().map(String::as_str),
                    Some(id),
                    "Enter lands on the section's first element"
                );
            };
            let acted =
                |rig: &Rig| assert!(!enabled(rig.sim(), section), "{section:?}: Enter acted");
            rig.focus(parent);
            rig.key(Key::Enter, NONE);
            not_on_reset(&rig);
            rejects("the first element taken for the reset", || on_reset(&rig));
            walk_to(&mut rig, id);
            rejects("the reset taken for the first element", || {
                not_on_reset(&rig)
            });
            rig.key(Key::ArrowDown, NONE);
            on_reset(&rig);
            // Control: another section's reset is never reached from here.
            let other = SECTIONS.into_iter().find(|s| *s != section).expect("three");
            rejects("a reset out of this section", || {
                walk_to(&mut rig, other.scope())
            });
            on_reset(&rig);
            rejects("an Enter that did nothing", || acted(&rig));
            rig.key(Key::Enter, NONE);
            acted(&rig);
            // Dimmed, it keeps its place, and Enter on it is nothing.
            let (plane, depth) = (rig.sim().plane.clone(), rig.depth());
            let nothing = |rig: &Rig| {
                assert_eq!(rig.sim().plane, plane);
                assert_eq!(rig.depth(), depth);
            };
            on_reset(&rig);
            rig.key(Key::Enter, NONE);
            nothing(&rig);
            // Control: the same check on a real edit.
            let mut z0 = plane.z0;
            z0[2] += 0.25;
            rig.app.set_field(z0_edit(z0));
            rig.idle(1);
            rejects("an Enter that sent an edit", || nothing(&rig));
        }
    }

    // ---------------------------------------------------------------------------------------------------------------------
    // The zoom row against the window, the preset chosen on the Chart.

    #[test]
    fn choosing_a_preset_keeps_sigma_and_home_reads_its_window() {
        let chosen = |view: &View| {
            assert_eq!(view.preset, Some(1));
            assert_eq!(view.scale, 1.0, "§G2: choosing a preset keeps σ");
            assert_eq!(view.zoom_row(), -1.0, "log₂(σ_h / σ) = log₂ 0.5");
            assert_eq!(view.zoom(), 0.0, "the depth stays absolute");
        };
        let homed = |view: &View| {
            assert_eq!(view.zoom_row(), 0.0, "× 1.00 at the window");
            assert_eq!(view.zoom(), 1.0, "the depth reads −log₂ 0.5");
        };
        let mut rig = Rig::new(0);
        let sim = rig.sim().clone();
        let view = View::read(&sim);
        // Controls: before the choice, it is the other preset; after it, not yet home.
        rejects("the first preset taken for the second", || chosen(&view));
        rig.app.set_field(preset_edit(&sim, view, 1));
        rig.idle(3);
        let view = View::read(rig.sim());
        chosen(&view);
        assert!(
            enabled(rig.sim(), Section::Navigate),
            "off this preset's window"
        );
        rejects("a choice taken for home", || homed(&view));
        rejects("a view off home", || rig.at_home(1, "the second preset"));
        rig.key(Key::Home, NONE);
        rig.at_home(1, "the second preset");
        let view = View::read(rig.sim());
        homed(&view);
        // Controls: at home the first preset's window is no home of this one, and Navigate is dimmed.
        rejects("σ = 1 as the second preset's home", || chosen(&view));
        rejects("Navigate live at home", || {
            assert!(enabled(rig.sim(), Section::Navigate))
        });
    }
}
