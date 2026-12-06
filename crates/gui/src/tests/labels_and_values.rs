//! The app's text is labels and values: the captions, subtitles, formulas, summary lines and gesture hints cut from the
//! main screens stay cut, and what still helps is a hover tip. Each screen's drawn text, painted and named, is scanned
//! for the cut pieces; the control is a cut caption drawn again, which the scan must catch. Each tip is shown on its
//! control's hover, with the pointer elsewhere as the control.

use eframe::egui::{self, Pos2, Rect, Shape};
use engine::contract::sim_config::Lock;
use engine::contract::view_ui::Window;

use super::support::{
    click_scope, headless, hovered_texts, mock_app, names, painted, rejects, shapes, texts,
};
use crate::app::App;
use crate::capture::{hover_point, PIXELS_PER_POINT};
use crate::explore::compass::{self, HINT_SLICE, HINT_TILT};
use crate::explore::manifold_view::{lock_edit, Touch};
use crate::explore::{COMPASS_JACOBI, COMPASS_PLUCKER, COMPASS_SHAPE};
use crate::headless::Headless;
use crate::layout::Layout;
use crate::side::MockSide;

/// The cut text, each a piece no label or value on these screens contains.
const CUT: &[&str] = &[
    "principia · dev",
    "generated from the stain",
    "re-integrates to that time",
    "refines progressively",
    "chart · navigate · slice",
    "no camera",
    "free · K",
    "affine chart",
    "sliders re-based",
    "moving one is an excursion",
    "locked at z_locked",
    "drag across to tilt",
    "drag along the normal",
    "mode tilt",
    "mode slice",
    "reference range",
    "late fade",
    "colour · outcome class",
    "· full",
    "· darkest",
    "· F3 hide",
    "L listen",
    "still interacting",
    "move the pointer over the figure",
    "θ(t), φ(t) → spectrum",
    "the same stream the profiler",
    "order is fixed",
    "style is optional",
    "the picture carries its own settings",
    "Esc returns",
    "one timeline for all three",
    "the link functions every chart",
    "each is just a saved pair",
    "where this chart decodes",
    "a unit vector in the 8D chart",
    "schema v1 records",
    "IC & trajectory",
    "the last stages",
    "square, as the view",
];

/// No text in `seen` holds a cut piece.
fn check_cut(seen: &[String], screen: &str) {
    for text in seen {
        for cut in CUT {
            assert!(!text.contains(cut), "{screen}: `{cut}` drawn, in {text:?}");
        }
    }
}

/// The text one more frame paints and names.
fn seen(h: &mut Headless, app: &mut App<MockSide>) -> Vec<String> {
    let mut all = painted(h, app);
    all.extend(texts(&names(h, app)));
    all
}

/// A few frames, so a window opened or a view switched has laid out.
fn settle(h: &mut Headless, app: &mut App<MockSide>) {
    for _ in 0..4 {
        let _ = h.frame(app, Vec::new());
    }
}

/// The texts egui paints for `add` on a Ui of its own.
fn painted_by(add: impl FnMut(&mut egui::Ui)) -> Vec<String> {
    let ctx = egui::Context::default();
    let input = egui::RawInput {
        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(400.0, 200.0))),
        ..Default::default()
    };
    let mut out = ctx.run_ui(input, add);
    out.textures_delta.clear();
    let mut found = Vec::new();
    fn walk(shape: &Shape, found: &mut Vec<String>) {
        match shape {
            Shape::Vec(v) => v.iter().for_each(|s| walk(s, found)),
            Shape::Text(t) => found.push(t.galley.text().to_owned()),
            _ => {}
        }
    }
    for clipped in &out.shapes {
        walk(&clipped.shape, &mut found);
    }
    found
}

/// The figure's centre, where no control's tip shows.
fn figure_centre(h: &Headless) -> Pos2 {
    Layout::new(h.screen(), PIXELS_PER_POINT).figure.center()
}

/// The centre of the named node `name`, in points.
fn centre_of(h: &mut Headless, app: &mut App<MockSide>, name: &str) -> Pos2 {
    let all = names(h, app);
    let rect = all
        .iter()
        .find(|n| n.name == name)
        .and_then(|n| n.rect)
        .unwrap_or_else(|| panic!("no `{name}` in {:?}", texts(&all)));
    let scale = f64::from(h.pixels_per_point());
    egui::pos2(
        ((rect[0] + rect[2]) / 2.0 / scale) as f32,
        ((rect[1] + rect[3]) / 2.0 / scale) as f32,
    )
}

/// Explore at rest, hovered, locked, the compass in slice mode and in each grid view, and each window but Run, which
/// its own change trims: no cut piece in any. Control: a cut caption drawn again is caught.
#[test]
fn labels_and_values_the_cut_text_stays_cut() {
    let mut app = mock_app();
    let mut h = headless();
    settle(&mut h, &mut app);
    let rest = seen(&mut h, &mut app);
    for label in ["Principia", "Legend", "Manifold view", "Compass", "Time"] {
        assert!(
            rest.iter().any(|t| t == label),
            "`{label}` not read: {rest:?}"
        );
    }
    check_cut(&rest, "Explore");
    let figure = Layout::new(h.screen(), PIXELS_PER_POINT).figure;
    let hovered = hovered_texts(&mut h, &mut app, hover_point(figure));
    assert!(app.snapshot().sample.is_some(), "the figure hovered");
    check_cut(&hovered, "the figure hovered");
    check_cut(
        &seen(&mut h, &mut app),
        "the Trajectory panel with an orbit",
    );
    app.manifold.compass.mode = Touch::Slice;
    settle(&mut h, &mut app);
    check_cut(&seen(&mut h, &mut app), "the compass in slice mode");
    for view in [COMPASS_PLUCKER, COMPASS_JACOBI, COMPASS_SHAPE] {
        click_scope(&mut h, &mut app, view);
        settle(&mut h, &mut app);
        check_cut(&seen(&mut h, &mut app), view);
    }
    app.set_field(lock_edit(Lock {
        locked: true,
        z_locked: [0.1; 8],
    }));
    settle(&mut h, &mut app);
    let locked = seen(&mut h, &mut app);
    assert!(
        locked.iter().any(|t| t == crate::explore::lock::LOCKED),
        "locked"
    );
    check_cut(&locked, "locked");
    let windows = [
        Window::Profiler,
        Window::Export,
        Window::Display,
        Window::Console,
        Window::ChartBuilder,
        Window::Decoder,
        Window::Inspector,
    ];
    for window in windows {
        let mut app = mock_app();
        let mut h = headless();
        let ctx = h.ctx.clone();
        app.open_window(&ctx, window, None);
        settle(&mut h, &mut app);
        check_cut(&seen(&mut h, &mut app), &format!("{window:?}"));
    }
    // Control: the Legend's old note drawn beside its title again.
    let mut back = rest.clone();
    back.extend(painted_by(|ui| {
        ui.label("Legend");
        ui.label("generated from the stain");
    }));
    rejects("the Legend's note drawn again", || {
        check_cut(&back, "Explore")
    });
}

/// Asserts the tip `tip` shows with the pointer resting at `on`, off the figure, which nothing covers (§G1), and not
/// with the pointer on the figure.
fn check_tip(h: &mut Headless, app: &mut App<MockSide>, on: Pos2, tip: &str) {
    let shown = hovered_texts(h, app, on);
    assert!(
        shown.iter().any(|t| t == tip),
        "`{tip}` not shown at {on:?}: {shown:?}"
    );
    let figure = Layout::with_splits(h.screen(), PIXELS_PER_POINT, &app.splits).figure;
    let laid = shapes(h, app)
        .into_iter()
        .find_map(|s| match &s {
            Shape::Text(t) if t.galley.text() == tip => Some(s.visual_bounding_rect()),
            _ => None,
        })
        .unwrap_or_else(|| panic!("`{tip}` laid"));
    assert!(
        !laid.intersects(figure),
        "`{tip}` at {laid:?} over the figure {figure:?}"
    );
    let away = hovered_texts(h, app, figure_centre(h));
    rejects("the tip with the pointer on the figure", || {
        assert!(away.iter().any(|t| t == tip))
    });
}

/// What helps is a hover tip: the scrubber's, the cube's in each mode, the free lock badge's and listen's.
#[test]
fn labels_and_values_what_helps_is_a_hover_tip() {
    let mut app = mock_app();
    let mut h = headless();
    settle(&mut h, &mut app);
    let scrubber = app
        .keyboard
        .place_of(crate::explore::time::SCRUBBER)
        .expect("placed")
        .rect
        .center();
    check_tip(&mut h, &mut app, scrubber, crate::explore::time::SCRUB_TIP);
    let layout = Layout::new(h.screen(), PIXELS_PER_POINT);
    let cube = compass::square(layout.compass).center();
    check_tip(&mut h, &mut app, cube, HINT_TILT);
    app.manifold.compass.mode = Touch::Slice;
    settle(&mut h, &mut app);
    check_tip(&mut h, &mut app, cube, HINT_SLICE);
    // Control: the slice tip is not the tilt mode's.
    let shown = hovered_texts(&mut h, &mut app, cube);
    rejects("the tilt tip in slice mode", || {
        assert!(shown.iter().any(|t| t == HINT_TILT))
    });
    let badge = centre_of(&mut h, &mut app, crate::explore::lock::UNLOCKED);
    check_tip(&mut h, &mut app, badge, crate::explore::lock::LOCK_TIP);
    let _ = hovered_texts(&mut h, &mut app, hover_point(layout.figure));
    let listen = app
        .keyboard
        .place_of(crate::explore::trajectory::LISTEN)
        .expect("placed")
        .rect
        .center();
    check_tip(
        &mut h,
        &mut app,
        listen,
        crate::explore::trajectory::LISTEN_MAPPING,
    );
}

mod near_corner_angles {
    use crate::explore::compass::{cube_s, frame_basis, P3};
    use crate::explore::manifold_view::{View, PRESETS, SLICE_AXIS};

    const SIGMAS: [f64; 6] = [0.01, 0.1, 0.5, 1.0, 2.0, 4.0];

    /// The view `(τ₁, τ₂)` in radians, `γ = 45°`, at scale `σ`, in the first preset's frame.
    fn view(tau1: f64, tau2: f64, sigma: f64) -> View {
        View {
            preset: Some(0),
            a: PRESETS[0].0,
            b: PRESETS[0].1,
            d: SLICE_AXIS,
            x: SLICE_AXIS,
            y: SLICE_AXIS,
            scale: sigma,
            tau1,
            tau2,
            gamma: 45f64.to_radians(),
            map: engine::contract::sim_config::TiltMap::Lean,
        }
    }

    fn cross(a: P3, b: P3) -> P3 {
        [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ]
    }

    fn norm(a: P3) -> f64 {
        a.iter().map(|x| x * x).sum::<f64>().sqrt()
    }

    /// The sine of the angle between `q₁` and `q₂`, and `s`, of `view`.
    fn sine_and_s(view: &View) -> (f64, f64) {
        let (q1, q2) = frame_basis(view);
        (norm(cross(q1, q2)) / (norm(q1) * norm(q2)), cube_s(q1, q2))
    }

    /// `x` moved by `k` ulps.
    fn ulps(x: f64, k: i64) -> f64 {
        f64::from_bits((x.to_bits() as i64 + k) as u64)
    }

    /// At `τ₁ = τ₂ = tau` (radians), every scale: the sine and `s` move by less than 10⁻⁹ of themselves when `τ₁` and
    /// `τ₂` move by up to four ulps, and `s` is the angles' closed form to 10⁻⁹.
    fn check_set_by_the_angles(tau: f64) {
        for sigma in SIGMAS {
            let (sine, s) = sine_and_s(&view(tau, tau, sigma));
            for k1 in -4..=4 {
                for k2 in -4..=4 {
                    let (nudged_sine, nudged_s) =
                        sine_and_s(&view(ulps(tau, k1), ulps(tau, k2), sigma));
                    assert!(
                        (nudged_sine - sine).abs() <= 1e-9 * sine.abs()
                            && (nudged_s - s).abs() <= 1e-9 * s.abs(),
                        "rounding residue sets the value at τ = {tau}, σ {sigma}: sine {sine} → {nudged_sine}, \
                         s {s} → {nudged_s} for ({k1}, {k2}) ulps"
                    );
                }
            }
            let closed = tau.cos() * (1.0 + tau.sin().powi(2)).sqrt();
            assert!(
                (s - closed).abs() <= 1e-9 * closed,
                "s at τ = {tau}, σ {sigma} reads {s}, the angles give {closed}"
            );
        }
    }

    #[test]
    fn the_near_corner_values_are_set_by_the_angles() {
        let tau = 89.98f64.to_radians();
        check_set_by_the_angles(tau);
        // And they are the values the compass test reads: the sine is 1 and s is under the draw cut (10⁻³).
        for sigma in SIGMAS {
            let (sine, s) = sine_and_s(&view(tau, tau, sigma));
            assert!(
                (sine - 1.0).abs() < 1e-9 && s < 1e-3 && s > 4e-4,
                "σ {sigma}: sine {sine}, s {s}"
            );
        }
        // The control: at the corner itself only residue sets them, and the check says so.
        let corner = std::panic::catch_unwind(|| check_set_by_the_angles(90f64.to_radians()));
        assert!(
            corner.is_err(),
            "the check passed at the corner τ = (90°, 90°), where only rounding residue sets the sine"
        );
    }
}

mod hidden_editor_focus {
    use crate::app::App;
    use crate::capture::{click, FORMAT, PIXELS_PER_POINT, SIZE};
    use crate::explore::footer::FOOTER;
    use crate::explore::manifold_view::{PRESET, Q1_COMPONENTS, Q1_EDIT};
    use crate::headless::Headless;
    use crate::mock::MockEngine;
    use crate::side::MockSide;
    use crate::windows::console::{HEADER, WINDOW};
    use eframe::egui::{pos2, Event, Key, Modifiers, PointerButton, Rect};
    use engine::contract::view_ui::{KeyMode, Window};

    type Rig = (App<MockSide>, Headless);

    fn settle(h: &mut Headless, app: &mut App<MockSide>) {
        for _ in 0..6 {
            let _ = h.frame(app, Vec::new());
        }
    }

    fn press(h: &mut Headless, app: &mut App<MockSide>, key: Key, modifiers: Modifiers) {
        for pressed in [true, false] {
            let _ = h.frame(
                app,
                vec![Event::Key {
                    key,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers,
                }],
            );
        }
    }

    fn path(app: &App<MockSide>, id: &str) -> Vec<String> {
        app.keyboard.tree(app.view.mode).path_to(id)
    }

    /// The focus on `id`, in navigation mode, a frame on.
    fn at(h: &mut Headless, app: &mut App<MockSide>, id: &str) {
        app.view.focus.path = path(app, id);
        app.view.focus.mode = KeyMode::Navigation;
        let _ = h.frame(app, Vec::new());
    }

    fn console(app: &App<MockSide>) -> Rect {
        app.keyboard
            .place_of(WINDOW)
            .expect("the console drawn")
            .rect
    }

    /// The console's top edge dragged to `y`.
    fn top_to(h: &mut Headless, app: &mut App<MockSide>, y: f32) {
        let from = pos2(200.0, console(app).min.y);
        let to = pos2(200.0, y);
        let button = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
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

    /// A GUI on the mock, its console open, `q₁`'s editor asked for by a click, and the console over part of the editor,
    /// which is so no longer drawn.
    fn hidden() -> Rig {
        let mut app = App::new(MockSide::new(MockEngine::new(), None), FORMAT);
        let mut h = Headless::new(SIZE, PIXELS_PER_POINT);
        settle(&mut h, &mut app);
        app.view.focus.path.clear();
        press(&mut h, &mut app, Key::Tab, Modifiers::SHIFT);
        assert_eq!(app.view.focus.path, [FOOTER]);
        press(&mut h, &mut app, Key::Enter, Modifiers::NONE);
        settle(&mut h, &mut app);
        assert!(app.is_open(Window::Console));
        let button = app.keyboard.place_of(Q1_EDIT).expect("drawn").rect;
        for events in click(button.center()) {
            let _ = h.frame(&mut app, events);
        }
        settle(&mut h, &mut app);
        let field = app.keyboard.place_of(Q1_COMPONENTS[0]).expect("drawn").rect;
        top_to(&mut h, &mut app, field.max.y + 2.0);
        assert!(app.keyboard.place_of(Q1_COMPONENTS[0]).is_none(), "hidden");
        assert!(app.manifold.editing[0], "it stays asked for");
        (app, h)
    }

    #[test]
    fn a_focus_on_the_hidden_field_goes_back_to_the_button() {
        let (mut app, mut h) = hidden();
        at(&mut h, &mut app, Q1_COMPONENTS[0]);
        let _ = h.frame(&mut app, Vec::new());
        assert_eq!(app.view.focus.path, path(&app, Q1_EDIT));
    }

    #[test]
    fn a_focus_elsewhere_stays_where_it_is() {
        for id in [HEADER, PRESET, Q1_EDIT] {
            let (mut app, mut h) = hidden();
            at(&mut h, &mut app, id);
            settle(&mut h, &mut app);
            assert_eq!(app.view.focus.path, path(&app, id), "{id}");
        }
    }
}
