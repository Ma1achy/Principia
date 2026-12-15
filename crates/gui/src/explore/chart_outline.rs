//! The outline of the chart's primary square, Overlays › Chart "outline the chart's primary square": the edge of
//! `[0,1]²` of the chart's own parameters, a line of the line engine like the quad overlay's, drawn wherever that edge
//! is in view. The square is the chart's, not the view's: panned or zoomed past it the view's own `[0,1]²` still fills
//! the figure, and the outline moves off it ([`crate::side::EngineSide::chart_square`]).

use engine::contract::render_state::Overlays;
use engine::render::lines::draw::Request;
use engine::render::lines::model::{Ink, Library, LineRef, SCREEN_CONTOUR};
use engine::render::lines::polyline::Polyline;

use eframe::egui::Rect;

use crate::layout::Placement;
use crate::real::quadtree::view_to_pixel;

/// The outline's colour, 8-bit sRGB, and its width in base px.
const INK: [u8; 3] = [255, 255, 255];
const WIDTH: f64 = 1.5;

/// Whether the outline is drawn: its toggle, or a debug view as the figure, whatever the toggle says. The toggle is
/// never written for the debug view, so leaving it restores what the toggle says.
pub fn on(overlays: &Overlays, debug_view: bool) -> bool {
    overlays.chart_outline || debug_view
}

/// The outline of `square`, `[s₀, t₀, s₁, t₁]` of the figure, as a request for the line engine over the figure `clip`:
/// the square's four edges in screen points, none where `on` is off, the side has no square, or no edge of it is in
/// view (the square off the figure, or the figure wholly inside it).
pub fn requests(
    on: bool,
    library: &Library,
    square: Option<[f64; 4]>,
    window: Rect,
    placement: Placement,
    clip: Rect,
) -> Vec<Request> {
    let Some(square) = square.filter(|_| on) else {
        return Vec::new();
    };
    let Some(mut style) = library.resolve(&LineRef::named(SCREEN_CONTOUR)) else {
        return Vec::new();
    };
    let viewport = [f64::from(window.width()), f64::from(window.height())];
    let at = |s: f64, t: f64| {
        let [x, y] = view_to_pixel([s, t], viewport, placement);
        [f64::from(window.min.x) + x, f64::from(window.min.y) + y]
    };
    let [s0, t0, s1, t1] = square;
    let (a, b) = (at(s0, t0), at(s1, t1));
    let (x0, x1) = (a[0].min(b[0]), a[0].max(b[0]));
    let (y0, y1) = (a[1].min(b[1]), a[1].max(b[1]));
    let clip = [clip.min.x, clip.min.y, clip.max.x, clip.max.y].map(f64::from);
    // A zoom far enough out sends the pixel map to ±inf, which would pass `meets` and reach the line engine.
    if ![x0, x1, y0, y1].iter().all(|v| v.is_finite()) {
        return Vec::new();
    }
    // An edge is in view where the square meets the clip but does not hold all of it.
    let meets = x0 <= clip[2] && x1 >= clip[0] && y0 <= clip[3] && y1 >= clip[1];
    let holds = x0 < clip[0] && x1 > clip[2] && y0 < clip[1] && y1 > clip[3];
    if !meets || holds {
        return Vec::new();
    }
    style.ink = Ink::Fixed;
    style.stroke.colour = INK;
    style.stroke.width = WIDTH;
    style.label.show = false;
    vec![Request {
        line: Polyline {
            points: vec![[x0, y1], [x1, y1], [x1, y0], [x0, y0]],
            closed: true,
        },
        style,
        label: None,
        text: None,
    }]
}
