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
