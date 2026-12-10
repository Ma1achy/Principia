//! `extension_outline`: Overlays › Chart "outline the chart's primary square" is one toggle, on at launch, undoable,
//! kept by "save as default", and drawn as a line of the line engine at the edge of the chart's `[0,1]²` wherever that
//! edge is in view, the view panned or zoomed past the square included, and nowhere else. A debug view as the figure
//! draws it whatever the toggle says, and the toggle itself is never written for it.
//!
//! Pass criteria, written before the run: the outline's corners are the screen points of the square handed in, to
//! `1e-9` of a point; none where the square is off the figure or holds the whole figure; a toggle off draws nothing
//! outside a debug view and a debug view draws it. Each check has a control arm run on the input it must reject.

use eframe::egui::{self, Key, Modifiers, Rect};
use engine::contract::render_state::Overlays;
use engine::render::lines::draw::Request;

use super::support::{headless, mock_app, press, rejects};
use crate::explore::chart_outline::{on, requests};
use crate::explore::lines::LinesState;
use crate::explore::overlays_menu::{GROUPS, SAVE_DEFAULT, SHORTCUT_KEYS, TOGGLES};
use crate::layout::Placement;

const WINDOW: Rect = Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1000.0, 500.0));
/// The figure fills the window: its shown rect spans the viewport.
const FIGURE: Placement = Placement {
    centre: [0.0, 0.0],
    half: [1.0, 1.0],
};

fn draw(square: Option<[f64; 4]>, on: bool) -> Vec<Request> {
    requests(
        on,
        &LinesState::default().library,
        square,
        WINDOW,
        FIGURE,
        WINDOW,
    )
}

/// The outline's bounding box in screen points, `[x0, y0, x1, y1]`.
fn bounds(request: &Request) -> [f64; 4] {
    let xs = request.line.points.iter().map(|p| p[0]);
    let ys = request.line.points.iter().map(|p| p[1]);
    [
        xs.clone().fold(f64::INFINITY, f64::min),
        ys.clone().fold(f64::INFINITY, f64::min),
        xs.fold(f64::NEG_INFINITY, f64::max),
        ys.fold(f64::NEG_INFINITY, f64::max),
    ]
}

fn near(a: [f64; 4], b: [f64; 4]) -> bool {
    a.iter()
        .zip(&b)
        .all(|(x, y)| (x - y).abs() <= 1e-9 * y.abs().max(1.0))
}

#[test]
fn extension_outline_is_one_toggle_on_at_launch_in_the_chart_group() {
    assert!(Overlays::default().chart_outline, "on at launch");
    rejects("a default of off", || {
        assert!(Overlays::off().chart_outline)
    });
    let at = TOGGLES
        .iter()
        .position(|(_, label)| label.contains("primary square"))
        .expect("the toggle");
    assert_eq!(
        TOGGLES
            .iter()
            .filter(|(_, label)| label.contains("primary square"))
            .count(),
        1,
        "one toggle"
    );
    let chart_from: usize = GROUPS[..1].iter().map(|(_, n)| n).sum();
    assert!(
        (chart_from..chart_from + GROUPS[1].1).contains(&at),
        "in Chart"
    );
    assert!(at < SHORTCUT_KEYS.len());
    // Only the outline is on in the default set.
    let mut only = Overlays::off();
    only.chart_outline = true;
    assert_eq!(Overlays::default(), only);
}

#[test]
fn extension_outline_is_undoable_and_saved_by_save_as_default() {
    let mut app = mock_app();
    let mut h = headless();
    let _ = h.frame(&mut app, Vec::new());
    assert!(app.snapshot().render.overlays.chart_outline);
    // Alt+Shift+4: the toggle's own shortcut.
    let at = TOGGLES
        .iter()
        .position(|(_, label)| label.contains("primary square"))
        .expect("the toggle");
    assert_eq!(SHORTCUT_KEYS[at], Some((Key::Num4, true)));
    press(
        &mut h,
        &mut app,
        Key::Num4,
        Modifiers::ALT | Modifiers::SHIFT,
    );
    let _ = h.frame(&mut app, Vec::new());
    assert!(!app.snapshot().render.overlays.chart_outline, "toggled off");
    assert_eq!(app.snapshot().history.undo_depth, 1, "one undo entry");
    // Saved by "save as default": the menu's own button.
    super::support::click(&mut h, &mut app, "Overlays ▾ 0");
    super::support::click(&mut h, &mut app, SAVE_DEFAULT.1);
    let _ = h.frame(&mut app, Vec::new());
    assert!(!app.overlay_default.chart_outline, "saved off");
    app.undo();
    let _ = h.frame(&mut app, Vec::new());
    assert!(
        app.snapshot().render.overlays.chart_outline,
        "undo turns it on"
    );
    rejects("a toggle that is not undone", || {
        assert!(!app.snapshot().render.overlays.chart_outline)
    });
}

#[test]
fn extension_outline_follows_the_charts_square_in_view_and_only_there() {
    // The view's own square: the chart's, no pan or zoom. The outline is the figure's edge.
    let at_home = draw(Some([0.0, 0.0, 1.0, 1.0]), true);
    assert_eq!(at_home.len(), 1);
    assert!(near(bounds(&at_home[0]), [0.0, 0.0, 1000.0, 500.0]));
    // Panned half a square right and up: the square's lower left is mid-figure.
    let panned = draw(Some([0.5, 0.5, 1.5, 1.5]), true);
    assert_eq!(panned.len(), 1);
    assert!(near(bounds(&panned[0]), [500.0, -250.0, 1500.0, 250.0]));
    // Zoomed out past the square: the whole square is inside the figure.
    let small = draw(Some([0.25, 0.25, 0.75, 0.75]), true);
    assert!(near(bounds(&small[0]), [250.0, 125.0, 750.0, 375.0]));
    // Zoomed in until the square holds the whole figure, or panned off it: its edge is not in view.
    assert!(
        draw(Some([-1.0, -1.0, 2.0, 2.0]), true).is_empty(),
        "inside it"
    );
    assert!(
        draw(Some([3.0, 3.0, 4.0, 4.0]), true).is_empty(),
        "off the figure"
    );
    // Far in: an edge 10⁹ points from the corners still lands where it is.
    let deep = draw(Some([-1e6, -1e6, 0.5, 1e6]), true);
    assert_eq!(deep.len(), 1);
    assert!(
        (bounds(&deep[0])[2] - 500.0).abs() < 1e-6,
        "{:?}",
        bounds(&deep[0])
    );
    // Controls: the view's own square drawn instead of the chart's fails each case that moved it.
    for square in [[0.5, 0.5, 1.5, 1.5], [0.25, 0.25, 0.75, 0.75]] {
        let drawn = draw(Some(square), true);
        let own = draw(Some([0.0, 0.0, 1.0, 1.0]), true);
        rejects("an outline on the view's own square", || {
            assert!(near(bounds(&own[0]), bounds(&drawn[0])))
        });
    }
    // Nothing where the side has no chart square.
    assert!(draw(None, true).is_empty());
}

#[test]
fn extension_outline_drops_a_square_the_view_maps_to_infinity() {
    // A square whose corners leave f64's pixel range is no polyline: nothing is sent to the line engine.
    for square in [
        [f64::NEG_INFINITY, 0.0, 1.0, 1.0],
        [0.0, 0.0, f64::INFINITY, 1.0],
    ] {
        assert!(draw(Some(square), true).is_empty(), "{square:?}");
    }
    // Control: a finite square far off in the same direction is still drawn, so the guard is not a blanket drop.
    let far = draw(Some([-1e6, -1e6, 0.5, 1e6]), true);
    rejects("a finite far square dropped", || assert!(far.is_empty()));
}

#[test]
fn extension_outline_is_drawn_for_a_debug_view_whatever_its_toggle_says() {
    let (off, dflt) = (Overlays::off(), Overlays::default());
    assert!(on(&dflt, false) && on(&dflt, true));
    assert!(!on(&off, false), "off draws nothing");
    assert!(
        on(&off, true),
        "a debug view draws it whatever the toggle says"
    );
    // The toggle is untouched by the debug view: leaving it restores what the toggle says.
    assert!(!off.chart_outline);
    let square = Some([0.0, 0.0, 1.0, 1.0]);
    assert!(draw(square, on(&off, false)).is_empty());
    assert_eq!(draw(square, on(&off, true)).len(), 1);
    rejects("a debug view that does not draw it", || {
        assert!(!draw(square, on(&off, true)).is_empty() && !draw(square, false).is_empty())
    });
}
