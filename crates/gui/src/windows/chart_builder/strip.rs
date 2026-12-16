//! The 1D chart's view (design § 10.1, "the GUI draws it as a strip, and a line of the chosen field beside it"): the
//! quick render's samples along the swept axis, one simulation per value, drawn as a strip lying along that axis, and
//! beside it a line of the field at each value. A cell the chart forbids is blank in the strip and a gap in the line.

use eframe::egui::{pos2, vec2, Color32, Pos2, Rect, Shape, Stroke, TextureHandle, Ui};
use engine::chart_preview::ChartAxis;
use engine::first_slice::Outcome;

/// The strip's share of the cell across its length.
const STRIP: f32 = 0.2;
/// The gap between the strip and the line, as a share of the cell.
const GAP: f32 = 0.04;

/// The plan is unclear here; chose the march's end step as the line's field, because it is the one number the quick
/// render's march returns per sample beside the outcome class the strip already shows.
pub const FIELD: &str = "end step";

/// The field at each sample, `None` where the chart forbids it.
pub fn field(cells: &[Option<Outcome>]) -> Vec<Option<f64>> {
    cells
        .iter()
        .map(|c| c.map(|o| f64::from(o.t_end_step)))
        .collect()
}

/// The strip's and the line's rects in `cell`: the strip along the swept axis, the line beside it.
pub fn rects(cell: Rect, swept: ChartAxis) -> [Rect; 2] {
    match swept {
        ChartAxis::Horizontal => {
            let h = cell.height() * STRIP;
            let strip = Rect::from_min_size(cell.min, vec2(cell.width(), h));
            let top = cell.min.y + h + cell.height() * GAP;
            [strip, Rect::from_min_max(pos2(cell.min.x, top), cell.max)]
        }
        ChartAxis::Vertical => {
            let w = cell.width() * STRIP;
            let strip = Rect::from_min_size(cell.min, vec2(w, cell.height()));
            let left = cell.min.x + w + cell.width() * GAP;
            [strip, Rect::from_min_max(pos2(left, cell.min.y), cell.max)]
        }
    }
}

/// The line's points in `rect`: sample `i` of `n` at its place along the swept axis, its value across, scaled so the
/// largest value reaches the far side. Runs split where a sample has no value.
pub fn polylines(values: &[Option<f64>], rect: Rect, swept: ChartAxis) -> Vec<Vec<Pos2>> {
    let top = values.iter().flatten().copied().fold(0.0f64, f64::max);
    let n = values.len().max(1) as f32;
    let mut runs: Vec<Vec<Pos2>> = vec![Vec::new()];
    for (i, v) in values.iter().enumerate() {
        let Some(v) = v else {
            runs.push(Vec::new());
            continue;
        };
        let along = (i as f32 + 0.5) / n;
        let across = if top > 0.0 { (v / top) as f32 } else { 0.0 };
        let p = match swept {
            ChartAxis::Horizontal => pos2(
                rect.min.x + along * rect.width(),
                rect.max.y - across * rect.height(),
            ),
            ChartAxis::Vertical => pos2(
                rect.min.x + across * rect.width(),
                rect.max.y - along * rect.height(),
            ),
        };
        runs.last_mut().expect("a run").push(p);
    }
    runs.retain(|r| !r.is_empty());
    runs
}

/// Draws the strip, its `texture` the quick render's along the swept axis, and the line of `cells`' field in `cell`.
pub fn show(
    ui: &Ui,
    cell: Rect,
    swept: ChartAxis,
    texture: Option<&TextureHandle>,
    cells: Option<&[Option<Outcome>]>,
) {
    let [strip, line] = rects(cell, swept);
    let painter = ui.painter();
    let ground = ui.visuals().extreme_bg_color;
    painter.rect_filled(strip, 0.0, ground);
    painter.rect_filled(line, 0.0, ground);
    if let Some(texture) = texture {
        painter.image(
            texture.id(),
            strip,
            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
            Color32::WHITE,
        );
    }
    let stroke = Stroke::new(1.5, ui.visuals().text_color());
    for run in cells
        .map(|c| polylines(&field(c), line, swept))
        .unwrap_or_default()
    {
        if run.len() == 1 {
            painter.circle_filled(run[0], 1.5, stroke.color);
        } else {
            painter.add(Shape::line(run, stroke));
        }
    }
}
