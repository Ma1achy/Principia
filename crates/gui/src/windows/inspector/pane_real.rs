//! Pane 3 (render_gui_spec §G8; trajectory_viewing §4): the orbit in real space, in the centre-of-mass frame the march
//! runs in, as the CPU-f64 march gives it ([`Orbit`]): visualisation, no comparison claimed. Each body's path in its
//! colour, its disc at the cursor, and the path so far drawn over the whole of it, so the scrub reads as motion. The pane
//! is the Trajectory panel's view widget: a drag pans, the wheel zooms about the pointer, a double-click restores it.

use eframe::egui::{Pos2, Rect, Ui};
use engine::inspector::readouts::Orbit;
use engine::render::lines::model::Dash;

use crate::explore::trace_draw::{Look, Projected};
use crate::explore::trajectory::{fit, on_square, PanZoom, BODY_COLOURS};

/// Draws pane 3 in `rect`: `orbit`'s three paths through `view`, each faint, bright up to the path's state `i`, with
/// the bodies' discs there.
pub fn draw(ui: &Ui, rect: Rect, orbit: &Orbit, i: usize, view: &PanZoom, look: Look<'_>) {
    let painter = ui.painter_at(rect);
    let [x0, y0, x1, y1] = fit(&orbit.bodies);
    let to = |p: &[f64; 2]| {
        let x = 2.0 * (p[0] - x0) / (x1 - x0) - 1.0;
        let y = 2.0 * (p[1] - y0) / (y1 - y0) - 1.0;
        // The view's `y` is down; real space's up.
        let [vx, vy] = view.apply([x, -y]);
        on_square(rect, [vx, -vy])
    };
    let marks: Vec<(f64, usize)> = orbit.times.iter().copied().zip(0..).collect();
    for (path, colour) in orbit.bodies.iter().zip(BODY_COLOURS) {
        let points: Vec<Option<Pos2>> = path.iter().map(|p| Some(to(p))).collect();
        let now = (i + 1).min(points.len());
        for (points, opacity, width) in [(&points[..], 0.35, 1.0), (&points[..now], 0.9, 1.3)] {
            look.body(
                &painter,
                &Projected {
                    points,
                    shade: &[],
                    marks: &marks[..points.len().min(marks.len())],
                },
                (colour, opacity, width),
                Dash::Solid,
            );
        }
        if let Some(p) = path.get(i) {
            painter.circle_filled(to(p), 3.5, colour);
        }
    }
}

/// Where the orbit's bodies are at its state `i`, in `ic`'s frame: the orbit's paths carried by the similarity taking
/// their first positions onto `ic`'s, as pane 1 draws its ghosts.
pub fn ghosts(
    ic: &engine::inspector::ic_edit::PlainIc,
    orbit: &Orbit,
    i: usize,
) -> [Option<[f64; 2]>; 3] {
    super::pane_ic::ghosts_of(ic, &orbit.bodies, i)
}
