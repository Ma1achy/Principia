//! The strip of tools left of the canvas.

use eframe::egui::{
    pos2, vec2, Color32, Painter, Pos2, Rect, Sense, Shape, Stroke, Ui, WidgetInfo, WidgetType,
};

use super::canvas::{Canvas, Look, Tool};
use crate::keyboard::scopes::ScopeId;
use crate::windows::Keys;

/// The strip's width, in points.
pub const WIDTH: f32 = 34.0;
/// A tool's side, in points.
const SIDE: f32 = 26.0;

pub const SELECT: ScopeId = "stain_tool_select";
pub const PAN: ScopeId = "stain_tool_pan";
pub const ADD: ScopeId = "stain_tool_add";
pub const COMMENT: ScopeId = "stain_tool_comment";
pub const FRAME: ScopeId = "stain_tool_frame";
pub const CONSOLE: ScopeId = "stain_tool_console";

/// The tools, top to bottom, each with its name and its key; the last is at the strip's foot.
pub const TOOLS: [(ScopeId, &str, &str); 6] = [
    (SELECT, "Select", "V"),
    (PAN, "Pan", "H"),
    (ADD, "Add node", "A"),
    (COMMENT, "Comment around selection", "C"),
    (FRAME, "Frame all", "F"),
    (CONSOLE, "Console", "`"),
];

/// The shortcut of `key` with the platform's command key, as a label.
pub fn command(key: &str) -> String {
    let held = if cfg!(target_os = "macos") {
        "Cmd"
    } else {
        "Ctrl"
    };
    format!("{held}+{key}")
}

/// Tool `id`, clicked, Enter on it or its key; whether it is one the canvas takes.
pub fn activate(id: &str, canvas: &mut Canvas) -> bool {
    match id {
        SELECT => canvas.tool = Tool::Select,
        PAN => canvas.tool = Tool::Pan,
        ADD => canvas.look = Some(Look::Add),
        COMMENT => canvas.look = Some(Look::Comment),
        FRAME => canvas.look = Some(Look::All),
        _ => return false,
    }
    true
}

/// Draws the strip in `rect`, `tool` lit.
pub fn show(ui: &mut Ui, rect: Rect, tool: Tool, keys: &mut Keys<'_>, clicked: &mut Vec<ScopeId>) {
    let visuals = ui.visuals().clone();
    ui.painter().rect_filled(rect, 0.0, visuals.panel_fill);
    ui.painter().line_segment(
        [rect.right_top(), rect.right_bottom()],
        visuals.widgets.noninteractive.bg_stroke,
    );
    let mut y = rect.min.y + 8.0;
    for (id, name, key) in TOOLS {
        if id == CONSOLE {
            y = y.max(rect.max.y - SIDE - 6.0);
        }
        let side = Rect::from_min_size(pos2(rect.center().x - SIDE / 2.0, y), vec2(SIDE, SIDE));
        y = side.max.y + 2.0;
        let on = matches!((id, tool), (SELECT, Tool::Select) | (PAN, Tool::Pan));
        let button = ui
            .interact(side, ui.id().with(id), Sense::click())
            .on_hover_text(format!("{name} ({key})"));
        button.widget_info(|| WidgetInfo::selected(WidgetType::Button, true, on, name));
        if button.clicked() {
            clicked.push(id);
        }
        keys.place(id, &button);
        let (fill, ink) = match on {
            true => (visuals.selection.bg_fill, visuals.selection.stroke.color),
            false if button.hovered() => {
                let w = visuals.widgets.hovered;
                (w.weak_bg_fill, w.fg_stroke.color)
            }
            false => (Color32::TRANSPARENT, visuals.text_color()),
        };
        ui.painter().rect_filled(side, 3.0, fill);
        icon(ui.painter(), id, side.center(), ink);
    }
}

/// Paints tool `id`'s icon, 18 points across, about `c`.
fn icon(painter: &Painter, id: &str, c: Pos2, ink: Color32) {
    let stroke = Stroke::new(1.5, ink);
    let line = |points: &[(f32, f32)]| {
        let points = points.iter().map(|&(x, y)| c + vec2(x, y)).collect();
        painter.add(Shape::line(points, stroke));
    };
    match id {
        SELECT => line(&[
            (-5.0, -7.0),
            (6.0, 0.5),
            (1.0, 2.0),
            (-1.5, 7.0),
            (-5.0, -7.0),
        ]),
        PAN => {
            line(&[(-7.0, 0.0), (7.0, 0.0)]);
            line(&[(0.0, -7.0), (0.0, 7.0)]);
            line(&[(-4.5, -2.5), (-7.0, 0.0), (-4.5, 2.5)]);
            line(&[(4.5, -2.5), (7.0, 0.0), (4.5, 2.5)]);
            line(&[(-2.5, -4.5), (0.0, -7.0), (2.5, -4.5)]);
            line(&[(-2.5, 4.5), (0.0, 7.0), (2.5, 4.5)]);
        }
        ADD => {
            line(&[(-6.0, 0.0), (6.0, 0.0)]);
            line(&[(0.0, -6.0), (0.0, 6.0)]);
        }
        COMMENT => line(&[
            (-7.0, -6.0),
            (7.0, -6.0),
            (7.0, 3.5),
            (0.0, 3.5),
            (-3.5, 7.0),
            (-3.5, 3.5),
            (-7.0, 3.5),
            (-7.0, -6.0),
        ]),
        FRAME => {
            for (x, y) in [(1.0, 1.0), (-1.0, 1.0), (1.0, -1.0), (-1.0, -1.0)] {
                line(&[(x * 7.0, y * 2.5), (x * 7.0, y * 6.0), (x * 3.0, y * 6.0)]);
            }
        }
        _ => {
            line(&[(-6.0, -4.0), (-2.0, 0.0), (-6.0, 4.0)]);
            line(&[(0.0, 5.0), (6.0, 5.0)]);
        }
    }
}
