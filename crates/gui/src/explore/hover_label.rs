//! The hover label (render_gui_spec §G1, §G2; GUI_DESIGN_NOTES § "01 Explore"; 01_main.png): the figure's own mark,
//! not a notification, drawn by the GUI beside the cursor from the snapshot's sample under it. It names a fate only
//! once the fate is decided; before that it reads "undecided · still interacting at t … of …", the playhead's `t` of
//! the horizon `T`. It is the only mark the GUI draws over the figure for the hover: the hover path is the engine's,
//! drawn into the figure (the mock's stand-in here; the compositor's trace layer on the real engine, TASK-M8-10). The
//! GUI writes the cursor's figure point to `RenderState`'s hover through a no-history `SetField` as the pointer moves,
//! and none when it leaves the figure, which clears the label and the path.

use eframe::egui::{self, pos2, vec2, Color32, Id, LayerId, Order, Pos2, Rect};
use engine::contract::render_state::Hover;
use engine::contract::sample::Sample;
use engine::contract::set_field::{Edit, RenderField, SetField};

use crate::explore::time::number;

/// The label's offset from the cursor, in points (a look choice, R-390).
pub const OFFSET: egui::Vec2 = vec2(14.0, -10.0);
/// The widest the label grows before it wraps, in points (a look choice, R-390).
pub const MAX_WIDTH: f32 = 260.0;
/// The label's padding, in points (a look choice, R-390).
pub const PADDING: f32 = 4.0;
/// The label's backing, so it reads over any stand-in colour: near-black at most of full opacity (a look choice,
/// R-390; 01_main.png's label sits on a dark backing).
pub const BACKING: Color32 = Color32::from_rgba_premultiplied(0, 0, 0, 200);
/// The label of `sample` with the playhead at `t` and the horizon `t_max`: undecided, "undecided · t 12.4 of 50";
/// decided, its fate, the one conversion function's name of its `state` and `detail` (R-449;
/// `engine::contract::display::name`), and `t_end`, "escape body 1 · t_end 31.2". Values only: L's listen is in the
/// `?` keys.
pub fn text(sample: &Sample, t: f64, t_max: f64) -> String {
    match (&sample.fate, sample.t_end) {
        (Some(fate), Some(t_end)) => format!("{fate} · t_end {t_end:.1}"),
        (Some(fate), None) => fate.clone(),
        (None, _) => format!("undecided · t {t:.1} of {}", number(t_max)),
    }
}

/// The hover edit for the cursor at `at`, or none: always marked "no history" (R-101).
pub fn hover_edit(at: Option<[f64; 2]>) -> SetField {
    SetField {
        edit: Edit::Render(RenderField::Hover(Hover { at })),
        no_history: true,
    }
}

/// The field point `(s, t)` of the pointer at `pointer`, if it is over the `canvas` and no layer above the figure's
/// takes it: `over_figure` says whether the layer under the pointer is the figure's. The canvas can be larger than the
/// square `field` that holds `[0, 1]²`, and the plane it shows past that square hovers like the rest: `(s, t)` is read
/// in `field` and may lie outside `[0, 1]`. Don't test `field.contains`: that kills the hover on every drawn pixel
/// beside the square.
pub fn figure_point(
    canvas: Rect,
    field: Rect,
    pointer: Option<Pos2>,
    over_figure: bool,
) -> Option<[f64; 2]> {
    let pos = pointer.filter(|p| over_figure && canvas.contains(*p))?;
    let (s, t) = crate::explore::manifold_view::navigate::figure_coords(field, pos);
    Some([s, t])
}

/// Where the label of `size` goes for the cursor at `cursor`: [`OFFSET`] from it, kept inside `figure`.
pub fn placed(figure: Rect, cursor: Pos2, size: egui::Vec2) -> Rect {
    let min = cursor + OFFSET - vec2(0.0, size.y);
    let max_x = (figure.max.x - size.x).max(figure.min.x);
    let max_y = (figure.max.y - size.y).max(figure.min.y);
    Rect::from_min_size(
        pos2(
            min.x.clamp(figure.min.x, max_x),
            min.y.clamp(figure.min.y, max_y),
        ),
        size,
    )
}

/// Draws the label `text` beside `cursor`, above the figure's layer, inside `figure`, what shows of the figure, and
/// clipped to it: a strip shorter than the label cuts it, as the layer is above the console that covers the rest.
pub fn show(ctx: &egui::Context, figure: Rect, cursor: Pos2, text: String) {
    let painter = ctx
        .layer_painter(LayerId::new(Order::Foreground, Id::new("hover label")))
        .with_clip_rect(figure);
    let font = egui::FontId::monospace(12.0);
    let galley = painter.layout(text, font, Color32::WHITE, MAX_WIDTH);
    let rect = placed(
        figure,
        cursor,
        galley.size() + vec2(2.0 * PADDING, 2.0 * PADDING),
    );
    painter.rect_filled(rect, 2.0, BACKING);
    painter.galley(rect.min + vec2(PADDING, PADDING), galley, Color32::WHITE);
}

/// The crosshair's two lines through `cursor`, the figure's full width and height: horizontal, then vertical.
pub fn crosshair_lines(figure: Rect, cursor: Pos2) -> [[Pos2; 2]; 2] {
    [
        [pos2(figure.min.x, cursor.y), pos2(figure.max.x, cursor.y)],
        [pos2(cursor.x, figure.min.y), pos2(cursor.x, figure.max.y)],
    ]
}

/// Draws the cursor crosshair over the figure, under the hover label, clipped to `figure`.
pub fn crosshair(ctx: &egui::Context, figure: Rect, cursor: Pos2) {
    let painter = ctx
        .layer_painter(LayerId::new(Order::Foreground, Id::new("cursor crosshair")))
        .with_clip_rect(figure);
    let stroke = egui::Stroke::new(1.0, Color32::from_white_alpha(110));
    for line in crosshair_lines(figure, cursor) {
        painter.line_segment(line, stroke);
    }
}

/// The screen position of the figure point `(s, t)` in `field`, where the field's `[0, 1]²` is: the inverse of
/// [`crate::explore::manifold_view::navigate::figure_coords`], `t` Y-up.
pub fn figure_pos(field: Rect, s: f64, t: f64) -> Pos2 {
    pos2(
        field.min.x + (s as f32) * field.width(),
        field.max.y - (t as f32) * field.height(),
    )
}
