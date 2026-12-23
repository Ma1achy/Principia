//! Measure (render_gui_spec §G10; 10_measure.png): the box-counting dimension of the outcome boundaries in a square
//! dragged on the figure. The window shows the region, the levels the count refines to and the cells across they
//! give, what classifies a sample, the log-log points with their fitted line, and `D` with the fit's standard error;
//! under them the uniform grid, what computes it, and the share of the region each outcome takes.
//! Opening the window arms the tool; closing it leaves the tool, as Esc does. The count itself is
//! [`crate::dimension`]'s.

use eframe::egui::{self, vec2, Align2, Button, Color32, FontId, Pos2, Sense, Stroke, Ui};
use engine::contract::legend::drawn::share;
use engine::measure::{Fit, Point};
use engine::quadtree::device::Device;
use engine::render::colour::outcome;
use engine::statistic::Measure;

use crate::dimension::{Reading, Shares, Tool};
use crate::explore::legend::share as shown;
use crate::keyboard::scopes::{Scope, ScopeId, ScopeTree};
use crate::windows::{form_label, note, section, Keys};

/// The window's scope.
pub const WINDOW: ScopeId = "win_measure";
/// Its title.
pub const TITLE: &str = "Measure";

/// The Count section.
pub const COUNT: ScopeId = "ms_count";
/// Count again.
pub const AGAIN: ScopeId = "ms_again";
/// The levels the count refines to, as the section's selector offers them: scope, levels, label.
pub const LEVELS: [(ScopeId, u32, &str); 3] = [
    ("ms_levels_3", 3, "3"),
    ("ms_levels_4", 4, "4"),
    ("ms_levels_5", 5, "5"),
];

/// What classifies a sample into a side of a boundary.
pub const CLASSIFIER: &str = "outcome class";

/// Joins the window's section and controls to `tree`, in order.
pub fn register(tree: &mut ScopeTree) {
    tree.register(Some(WINDOW), Scope::group(COUNT, "Count"));
    for (id, _, label) in LEVELS {
        tree.register(Some(COUNT), Scope::control(id, label));
    }
    tree.register(Some(COUNT), Scope::control(AGAIN, "Measure again"));
}

/// Enter on control `id`, as its click.
pub fn activate(id: &str, tool: &mut Tool) {
    if let Some((_, levels, _)) = LEVELS.iter().find(|(s, ..)| *s == id) {
        tool.levels = *levels;
        tool.again();
    } else if id == AGAIN {
        tool.again();
    }
}

/// `D = …` and its error as the window writes them: the error `—` where the fit has too few levels for one.
pub fn dimension_text(fit: &Fit) -> String {
    let error = fit
        .error
        .map_or_else(|| "—".to_owned(), |e| format!("{e:.2}"));
    format!("D = {:.2} ± {error}", fit.dimension)
}

/// The region as the window writes it: the plane's two spans.
pub fn region_text(plane: [f64; 4]) -> String {
    format!("{:.3} × {:.3}", plane[2] - plane[0], plane[3] - plane[1])
}

/// A share as the window writes it, by the legend's rule: `—` where no system was counted.
pub fn share_text(count: usize, of: usize) -> String {
    let text = shown(share(count as u64, of as u64));
    if text == "—" {
        text
    } else {
        format!("{text}%")
    }
}

/// The uniform grid's rows: its samples, what computes it, how many of them are systems, what a share is of, and each
/// outcome found with its share of the systems; every outcome, undefined, where there is no system.
pub fn share_rows(s: &Shares<'_>) -> Vec<(&'static str, String)> {
    let device = match &s.device {
        Device::Cpu => "CPU",
        Device::Gpu(_) => "GPU",
    };
    let mut rows = vec![
        ("grid", format!("{0} × {0}", s.side)),
        ("on", device.to_owned()),
    ];
    let Some(counts) = &s.counts else {
        if s.failure.is_none() {
            rows.push(("quads", format!("{} / {}", s.quads.0, s.quads.1)));
        }
        return rows;
    };
    let systems = counts.iter().sum::<usize>();
    rows.push(("counted", format!("{systems} / {}", s.side * s.side)));
    rows.push(("shares", Measure::PerPixel.to_string()));
    let labels = outcome::SWATCHES.iter().map(|w| w.label);
    rows.extend(
        labels
            .zip(counts.iter().copied())
            .filter(|(_, count)| *count > 0 || systems == 0)
            .map(|(label, count)| (label, share_text(count, systems))),
    );
    rows
}

/// The log-log plot: `ln N` on `ln (1/ε)`, the points and the fitted line.
fn plot(ui: &mut Ui, points: &[Point], fit: Option<&Fit>) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 120.0), Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 2.0, ui.visuals().extreme_bg_color);
    let xy: Vec<(f64, f64)> = points
        .iter()
        .filter(|p| p.boxes > 0)
        .map(|p| (libm::log(p.cells as f64), libm::log(p.boxes as f64)))
        .collect();
    if xy.is_empty() {
        return;
    }
    let range = |f: fn(&(f64, f64)) -> f64| {
        let lo = xy.iter().map(f).fold(f64::INFINITY, f64::min);
        let hi = xy.iter().map(f).fold(f64::NEG_INFINITY, f64::max);
        (lo, (hi - lo).max(1e-9))
    };
    let ((x0, xs), (y0, ys)) = (range(|p| p.0), range(|p| p.1));
    let inner = rect.shrink2(vec2(14.0, 12.0));
    let at = |x: f64, y: f64| {
        Pos2::new(
            inner.min.x + ((x - x0) / xs) as f32 * inner.width(),
            inner.max.y - ((y - y0) / ys) as f32 * inner.height(),
        )
    };
    if let Some(fit) = fit {
        let line = |x: f64| fit.intercept + fit.dimension * x;
        painter.line_segment(
            [at(x0, line(x0)), at(x0 + xs, line(x0 + xs))],
            Stroke::new(1.5, Color32::from_rgb(240, 160, 40)),
        );
    }
    for (x, y) in &xy {
        painter.circle_filled(at(*x, *y), 3.0, Color32::from_rgb(90, 170, 240));
    }
    let weak = ui.visuals().weak_text_color();
    let font = FontId::proportional(10.0);
    painter.text(
        rect.left_top() + vec2(3.0, 1.0),
        Align2::LEFT_TOP,
        "ln N",
        font.clone(),
        weak,
    );
    painter.text(
        rect.right_bottom() - vec2(3.0, 1.0),
        Align2::RIGHT_BOTTOM,
        "ln 1/ε",
        font,
        weak,
    );
}

/// Draws the window's content, its clicks acting as Enter does.
pub fn show(ui: &mut Ui, keys: &mut Keys<'_>, tool: &mut Tool) {
    let mut clicked: Vec<ScopeId> = Vec::new();
    let levels = tool.levels;
    let running = tool.running();
    section(ui, keys, COUNT, "Count", |ui, keys| {
        ui.horizontal(|ui| {
            form_label(ui, "levels");
            for (id, n, label) in LEVELS {
                let button = ui.add(Button::selectable(levels == n, label));
                if button.clicked() {
                    clicked.push(id);
                }
                keys.place(id, &button);
            }
        });
        let again = ui.add_enabled(tool.has_region() && !running, Button::new("Measure again"));
        if again.clicked() {
            clicked.push(AGAIN);
        }
        keys.place(AGAIN, &again);
    });
    let reading = tool.reading();
    rows(ui, &reading);
    for id in clicked {
        activate(id, tool);
    }
}

fn rows(ui: &mut Ui, r: &Reading<'_>) {
    egui::Grid::new("measure rows")
        .num_columns(2)
        .show(ui, |ui| {
            let mut row = |label: &str, value: String| {
                form_label(ui, label);
                ui.monospace(value);
                ui.end_row();
            };
            row(
                "region",
                r.plane.map_or_else(|| "—".to_owned(), region_text),
            );
            row("cells", format!("{} → {}", r.cells[0], r.cells[1]));
            row("by", CLASSIFIER.to_owned());
        });
    ui.add_space(6.0);
    plot(ui, r.points, r.fit.as_ref());
    ui.add_space(6.0);
    if let Some(fit) = &r.fit {
        ui.label(
            egui::RichText::new(dimension_text(fit))
                .strong()
                .monospace(),
        );
        ui.monospace(format!("r² = {:.4}", fit.r_squared));
    } else if !r.points.is_empty() && r.running.is_none() && r.failure.is_none() {
        ui.monospace("no boundary");
    }
    if let Some((level, levels)) = r.running {
        ui.monospace(format!("level {level} / {levels}"));
    }
    if r.samples > 0 {
        ui.monospace(format!("samples {}", r.samples));
    }
    if let Some(why) = r.failure {
        note(ui, why);
    }
    if let Some(shares) = &r.shares {
        ui.add_space(6.0);
        egui::Grid::new("measure shares")
            .num_columns(2)
            .show(ui, |ui| {
                for (label, value) in share_rows(shares) {
                    form_label(ui, label);
                    ui.monospace(value);
                    ui.end_row();
                }
            });
        if let Some(why) = shares.failure {
            note(ui, why);
        }
    }
}
