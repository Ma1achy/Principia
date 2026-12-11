//! The figure's axis labels (render_gui_spec §G2, "Axis labels carry the short axis name and the range at each end";
//! GUI_DESIGN_NOTES § "01 Explore"): each axis's short name and its value at each end of the figure, in the strips
//! beside the figure, never over it (§G1). They are the computed axis's (`engine::computed_axes`): its name, and its
//! value at `s = 0` and `s = 1` (`t = 0` and `t = 1`) through the figure's centre, so a pan updates them. The ends are
//! the chart's own on the mock; the real chart's ranges are wired where the real engine is.

use std::f32::consts::FRAC_PI_2;

use eframe::egui::{self, Align, Align2, Layout as EguiLayout, Rect, RichText, Ui, UiBuilder};
use engine::computed_axes::{
    computed_axes, edge_axis, marks as marks_of, round_values, Chart, LinearWindow, Mark, Ruler,
    Side,
};
use engine::contract::sim_config::{ChartId, Plane, SimConfig};
use engine::edge::saturate::Squash;
use engine::edge::Kind;
use engine::render::lines::axes::{EdgeMark, MarkKind, Scale};

use crate::explore::manifold_view::{dominant, AXES};

/// One axis's label: its short name and its value at each end.
#[derive(Clone, Debug, PartialEq)]
pub struct Axis {
    /// The axis's name, from its terms: "z_α" for a pure coordinate, the mixed name for a tilted one.
    pub name: String,
    /// The value at the low end: the left, or the bottom.
    pub low: f64,
    /// The value at the high end: the right, or the top.
    pub high: f64,
}

/// The horizontal and the vertical axis of `plane` over `span`, `[s₀, t₀, s₁, t₁]` of the field: each axis's value
/// at the figure's ends as it stands, past `[0, 1]²` where the canvas is larger than the default layout's figure, short
/// of it where smaller. The name and the values are the computed axis's ([`computed_axes::edge_axis`]), so a tilted
/// basis reads as the mixture it is, never as the one coordinate it leans on most.
pub fn axes_over(plane: &Plane, span: [f64; 4]) -> [Axis; 2] {
    let [s0, t0, s1, t1] = span;
    let window = LinearWindow::latent(plane);
    [(Side::Bottom, 0, s0, s1), (Side::Left, 1, t0, t1)].map(|(side, column, low, high)| {
        match edge_axis(&window, side, 1).ok().and_then(|e| {
            let [a, b] = e.linear?;
            Some((e.name, a, b))
        }) {
            Some((name, a, b)) => Axis {
                name,
                low: a + b * low,
                high: a + b * high,
            },
            // The plane has no extent along this edge (a zero basis vector): the coordinate it leans on, at its centre.
            None => {
                let q = if column == 0 { &plane.q1 } else { &plane.q2 };
                let i = dominant(q);
                Axis {
                    name: AXES[i].to_owned(),
                    low: plane.z0[i],
                    high: plane.z0[i],
                }
            }
        }
    })
}

/// The free-fall plane's window over `(ξ, η)`, body 2's position (bodies 0 and 1 sit at `(∓½, 0)`): the key's own
/// window, which is what the tiles are cells of. `None` on every other chart.
pub fn third_body_window(sim: &SimConfig) -> Option<LinearWindow> {
    plane_axes(sim).map(|(_, names)| {
        LinearWindow::chart(names, sim.chart.window.centre, sim.chart.window.half)
    })
}

/// The registry name and the axis names of the plane `sim`'s chart shows through its own window: the free-fall plane's
/// `(ξ, η)` and the Šuvakov plane's `(p₁, p₂)`; `None` on every other chart.
fn plane_axes(sim: &SimConfig) -> Option<(&'static str, [&'static str; 2])> {
    match sim.chart.id {
        ChartId::ThirdBody { .. } => Some(("ThirdBody", ["ξ", "η"])),
        ChartId::SuvakovPlane { .. } => Some(("SuvakovPlane", ["p₁", "p₂"])),
        _ => None,
    }
}

/// The chart's name by its axes, as the badge over the figure reads it: "ξ × η" on the free-fall plane, else the
/// latent plane's dominant axes.
pub fn chart_name(sim: &SimConfig) -> String {
    match third_body_window(sim) {
        Some(w) => format!("{} × {}", w.names[0], w.names[1]),
        None => crate::explore::manifold_view::View::read(sim).name(),
    }
}

/// The horizontal and the vertical axis of `sim`'s chart over `span`: the free-fall plane's `ξ` and `η` over its own
/// window, else the latent plane's ([`axes_over`]).
pub fn axes_of(sim: &SimConfig, span: [f64; 4]) -> [Axis; 2] {
    let Some(window) = third_body_window(sim) else {
        return axes_over(&sim.plane, span);
    };
    let shown = shown(&window, span);
    [Side::Bottom, Side::Left].map(|side| {
        match edge_axis(&shown, side, 1)
            .ok()
            .and_then(|e| Some((e.name, e.linear?)))
        {
            Some((name, [a, b])) => Axis {
                name,
                low: a,
                high: a + b,
            },
            None => Axis {
                name: String::new(),
                low: 0.0,
                high: 0.0,
            },
        }
    })
}

/// One chart's part of the figure's axes: its window over the unit square `(s, t) ∈ [0, 1]²`, the kind in force on each
/// of its edges (`[axis][side]`, side 0 past `0`, side 1 past `1`) with the squash of a saturating edge, and the factor
/// to the paper's units where it is a `gauge` axis.
#[derive(Clone, Debug, PartialEq)]
pub struct ChartLeaf {
    pub window: LinearWindow,
    pub kinds: [[Kind; 2]; 2],
    pub squash: [[Option<Squash>; 2]; 2],
    /// A `gauge` axis's factor from canonical to paper units: its ruler reads the paper's round values.
    pub paper: Option<f64>,
}

/// The chart the figure's axes are computed for: one chart, or a blend of two at a share.
#[derive(Clone, Debug, PartialEq)]
pub enum FigureChart {
    Window(Box<ChartLeaf>),
    /// The blend of `a` and `b` at the share `s` of `b`.
    Blend {
        a: Box<FigureChart>,
        b: Box<FigureChart>,
        s: f64,
    },
}

impl FigureChart {
    /// The latent chart of `plane`: every edge continues the formula, so no mark.
    pub fn latent(plane: &Plane) -> Self {
        FigureChart::Window(Box::new(ChartLeaf {
            window: LinearWindow::latent(plane),
            kinds: [[Kind::Affine; 2]; 2],
            squash: [[None; 2]; 2],
            paper: None,
        }))
    }

    /// The chart of `sim` as the figure shows it: the free-fall plane's `(ξ, η)` window, whose edges all continue the
    /// formula (the declared kinds of `ThirdBody`), else the latent plane's.
    pub fn of(sim: &SimConfig) -> Self {
        let Some(window) = third_body_window(sim) else {
            return Self::latent(&sim.plane);
        };
        let (registered, _) = plane_axes(sim).expect("a window names a plane");
        let kinds = engine::edge::table::declared(registered)
            .expect("the registry declares the chart")
            .map(|axis| axis.map(|edge| edge.default));
        FigureChart::Window(Box::new(ChartLeaf {
            window,
            kinds,
            squash: [[None; 2]; 2],
            paper: None,
        }))
    }

    /// The leaves the computed axis draws a ruler for, in its order: a blend at an end share is that end alone.
    fn leaves(&self) -> Vec<&ChartLeaf> {
        match self {
            FigureChart::Window(leaf) => vec![leaf.as_ref()],
            FigureChart::Blend { a, b, s } => {
                if *s == 0.0 {
                    return a.leaves();
                }
                if *s == 1.0 {
                    return b.leaves();
                }
                let mut out = a.leaves();
                out.extend(b.leaves());
                out
            }
        }
    }

    /// The engine's chart, each window cut to the part the figure shows.
    fn engine(&self, span: [f64; 4]) -> Chart {
        match self {
            FigureChart::Window(leaf) => Chart::Window(shown(&leaf.window, span)),
            FigureChart::Blend { a, b, s } => Chart::Blend {
                a: Box::new(a.engine(span)),
                b: Box::new(b.engine(span)),
                s: *s,
            },
        }
    }
}

/// `window` over the unit square, cut to the figure showing `span = [s₀, t₀, s₁, t₁]` of it: the window whose own
/// `(2u − 1, 2v − 1)` is the figure's, so its edges' ticks cover what is drawn, past `[0, 1]²` or inside it.
pub fn shown(window: &LinearWindow, span: [f64; 4]) -> LinearWindow {
    let [s0, t0, s1, t1] = span;
    let (ds, dt) = (s1 - s0, t1 - t0);
    LinearWindow {
        names: window.names.clone(),
        c: (0..window.c.len())
            .map(|k| {
                window.c[k] + (s0 + s1 - 1.0) * window.q[0][k] + (t0 + t1 - 1.0) * window.q[1][k]
            })
            .collect(),
        q: [
            window.q[0].iter().map(|q| ds * q).collect(),
            window.q[1].iter().map(|q| dt * q).collect(),
        ],
    }
}

/// The sides in the line system's order: bottom, left, top, right.
pub const SIDES: [Side; 4] = [Side::Bottom, Side::Left, Side::Top, Side::Right];

/// The figure's computed axes: for each side the rulers (one for a chart, two or more in a blend), with the drawing's
/// scales beside them.
#[derive(Clone, Debug, Default)]
pub struct FigureAxes {
    pub rulers: [Vec<Ruler>; 4],
    pub scales: [Vec<Scale>; 4],
}

impl FigureAxes {
    /// The axes of `chart` for the figure showing `span` of the unit square, `px` points across: about one major tick
    /// per `min_px` points, and a saturated stretch starting where the squash departs from the affine value by half a
    /// point.
    pub fn compute(chart: &FigureChart, span: [f64; 4], px: [f64; 2], min_px: f64) -> Self {
        let engine = chart.engine(span);
        let leaves = chart.leaves();
        let mut out = FigureAxes::default();
        for (k, side) in SIDES.into_iter().enumerate() {
            let along = px[k % 2].max(1.0);
            let want = ((along / min_px.max(1.0)).round() as usize).clamp(2, 40);
            let Ok(rulers) = computed_axes(&engine, side, want) else {
                continue;
            };
            if rulers.len() != leaves.len() {
                continue;
            }
            let tolerance = 0.5 / along * (span[2 + k % 2] - span[k % 2]).abs();
            out.scales[k] = rulers
                .iter()
                .zip(&leaves)
                .map(|(ruler, leaf)| scale_of(ruler, leaf, side, span, tolerance, want))
                .collect();
            out.rulers[k] = rulers;
        }
        out
    }

    /// The labels' axes: the horizontal one from the bottom side, the vertical one from the left. A dual ruler's name
    /// is both names; its ends are the first ruler's.
    pub fn labels(&self) -> Option<[Axis; 2]> {
        let axis = |k: usize| {
            let first = self.scales[k].first()?;
            Some(Axis {
                name: self.rulers[k]
                    .iter()
                    .map(|r| r.axis.name.as_str())
                    .collect::<Vec<_>>()
                    .join(" | "),
                low: first.low,
                high: first.high,
            })
        };
        Some([axis(0)?, axis(1)?])
    }
}

/// One ruler as the line system draws it: its ends, its round values, its share and its marks.
fn scale_of(
    ruler: &Ruler,
    leaf: &ChartLeaf,
    side: Side,
    span: [f64; 4],
    tolerance: f64,
    want: usize,
) -> Scale {
    let [a, b] = ruler.axis.linear.unwrap_or([0.0, 0.0]);
    let (mut low, mut high) = (a, a + b);
    let mut majors: Vec<f64> = ruler.axis.ticks.iter().map(|t| t.value).collect();
    let factor = leaf.paper.filter(|f| f.is_finite() && *f != 0.0);
    if let Some(f) = factor {
        // The paper's own round values, at the positions they fall.
        low *= f;
        high *= f;
        majors = round_values(low.min(high), low.max(high), want).0;
    }
    let (p0, p1) = chart_line(leaf, side, span);
    let mut marks = Vec::new();
    for axis in 0..2 {
        let mut end = p0;
        end[axis] = p1[axis];
        let strength = if leaf.window.names.len() == 2 {
            ruler
                .axis
                .terms
                .iter()
                .find(|t| t.index == axis)
                .map_or(0.0, |t| t.coefficient)
        } else {
            1.0
        };
        for mark in marks_of(p0, end, leaf.kinds, leaf.squash, tolerance) {
            marks.push(edge_mark(mark, strength, low, high));
        }
    }
    Scale {
        low,
        high,
        majors: Some(majors),
        fade: ruler.fade,
        marks,
    }
}

/// The edge's line in the chart's own `(s, t)`: the window's own coordinates where the chart is a two-coordinate map,
/// else the figure's span.
fn chart_line(leaf: &ChartLeaf, side: Side, span: [f64; 4]) -> ([f64; 2], [f64; 2]) {
    let [s0, t0, s1, t1] = span;
    if leaf.window.names.len() == 2 {
        let w = shown(&leaf.window, span);
        let (along, y) = match side {
            Side::Bottom => (0, 0.0),
            Side::Top => (0, 1.0),
            Side::Left => (1, 0.0),
            Side::Right => (1, 1.0),
        };
        let z = |x: f64| -> [f64; 2] {
            std::array::from_fn(|k| {
                w.c[k] + (2.0 * y - 1.0) * w.q[1 - along][k] + (2.0 * x - 1.0) * w.q[along][k]
            })
        };
        return (z(0.0), z(1.0));
    }
    match side {
        Side::Bottom => ([s0, t0], [s1, t0]),
        Side::Top => ([s0, t1], [s1, t1]),
        Side::Left => ([s0, t0], [s0, t1]),
        Side::Right => ([s1, t0], [s1, t1]),
    }
}

fn edge_mark(mark: Mark, strength: f64, low: f64, high: f64) -> EdgeMark {
    let at = |x: f64| low + (high - low) * x;
    match mark {
        Mark::Seam { x } | Mark::Fold { x } => EdgeMark {
            kind: MarkKind::Landmark,
            from: x,
            to: x,
            strength,
            value: at(x),
        },
        Mark::ClampRun { from, to } => {
            // The run holds the number at the square's edge, the end of it that is not the figure's own.
            let held = if to >= 1.0 { from } else { to };
            EdgeMark {
                kind: MarkKind::Constant,
                from,
                to,
                strength,
                value: at(held),
            }
        }
        Mark::Saturated { from, to } => EdgeMark {
            kind: MarkKind::Saturated,
            from,
            to,
            strength,
            value: 0.0,
        },
    }
}

/// Every true value under the pointer at the fraction `x` of `side`'s edge, for the hover: one per term of each ruler.
pub fn true_values(axes: &FigureAxes, side: usize, x: f64) -> Vec<(&'static str, f64)> {
    axes.rulers[side]
        .iter()
        .flat_map(|r| r.axis.true_values(x))
        .collect()
}

/// `text` cut to fit `max` wide, an ellipsis ending a cut one: the longest prefix that fits with it. `width` measures
/// a string. Don't draw a mixed name whole: eight terms run past the strip and over the controls beside it.
pub fn fit(text: &str, max: f32, width: &dyn Fn(&str) -> f32) -> String {
    if width(text) <= max {
        return text.to_owned();
    }
    let chars: Vec<char> = text.chars().collect();
    (0..chars.len())
        .rev()
        .map(|n| format!("{}…", chars[..n].iter().collect::<String>().trim_end()))
        .find(|candidate| width(candidate) <= max)
        .unwrap_or_default()
}

/// The horizontal and the vertical axis of `plane`, at `s = 0` and `s = 1` (`t = 0` and `t = 1`).
pub fn axes(plane: &Plane) -> [Axis; 2] {
    axes_over(plane, [0.0, 0.0, 1.0, 1.0])
}

/// An end's value with its sign, a true minus, and enough decimals to tell the two ends apart: two at least, more as
/// the span narrows, at most twelve.
pub fn end_text(value: f64, span: f64) -> String {
    let decimals = (2.0 - span.abs().max(1e-300).log10())
        .ceil()
        .clamp(2.0, 12.0) as usize;
    let sign = if value < 0.0 { "−" } else { "+" };
    format!("{sign}{:.*}", decimals, value.abs())
}

/// The three texts of an axis: low end, name with its arrow, high end.
pub fn texts(axis: &Axis, arrow: &str) -> [String; 3] {
    let span = axis.high - axis.low;
    [
        end_text(axis.low, span),
        format!("{} {arrow}", axis.name),
        end_text(axis.high, span),
    ]
}

/// The lines of a hover over the axis at the fraction `x` of its edge: each term's coordinate with its true value there,
/// for every ruler, a dual ruler's two charts' terms together.
pub fn hover_lines(axes: &FigureAxes, side: usize, x: f64) -> Vec<String> {
    let span = axes.scales[side]
        .first()
        .map_or(1.0, |s| (s.high - s.low).abs());
    true_values(axes, side, x)
        .into_iter()
        .map(|(coordinate, value)| format!("{coordinate} {}", end_text(value, span)))
        .collect()
}

/// The hover over the strips: the pointer's every true value ([`hover_lines`]), under the horizontal strip for the
/// bottom axis and the vertical strip for the left.
pub fn hover(ui: &mut Ui, strip_x: Rect, strip_y: Rect, figure: Rect, axes: &FigureAxes) {
    let Some(pointer) = ui.ctx().pointer_hover_pos() else {
        return;
    };
    let (side, strip, x) = if strip_x.contains(pointer) && figure.x_range().contains(pointer.x) {
        (
            0,
            strip_x,
            f64::from((pointer.x - figure.min.x) / figure.width()),
        )
    } else if strip_y.contains(pointer) && figure.y_range().contains(pointer.y) {
        (
            1,
            strip_y,
            f64::from((figure.max.y - pointer.y) / figure.height()),
        )
    } else {
        return;
    };
    let lines = hover_lines(axes, side, x);
    if lines.is_empty() {
        return;
    }
    ui.interact(
        strip,
        egui::Id::new(("axis_hover", side)),
        egui::Sense::hover(),
    )
    .on_hover_ui_at_pointer(|ui| {
        for line in lines {
            ui.label(RichText::new(line).monospace().small());
        }
    });
}

/// The width of `text` in the strips' face, points.
fn text_width(ui: &Ui, text: &str) -> f32 {
    let font = egui::TextStyle::Small.resolve(ui.style());
    ui.painter()
        .layout_no_wrap(
            text.to_owned(),
            egui::FontId::monospace(font.size),
            egui::Color32::WHITE,
        )
        .size()
        .x
}

/// Draws the labels of `axes` ([`FigureAxes::labels`]): the horizontal axis in `strip_x`, under the figure, the low end
/// at its left, the name centred, the high end at its right; the vertical axis in `strip_y`, left of the figure, turned
/// to read upwards. A name that does not fit between the ends is cut ([`fit`]); the whole of it is the hover's.
pub fn show(ui: &mut Ui, strip_x: Rect, strip_y: Rect, figure: Rect, axes: &[Axis; 2]) {
    let [horizontal, vertical] = axes;
    let [low, name, high] = texts(horizontal, "→");
    let strip = Rect::from_min_max(egui::pos2(figure.min.x, strip_x.min.y), strip_x.max)
        .shrink2(egui::vec2(4.0, 0.0));
    let room = strip.width() - text_width(ui, &low) - text_width(ui, &high) - NAME_MARGIN;
    let name = fit(&name, room, &|t| text_width(ui, t));
    for (text, layout) in [
        (low, EguiLayout::left_to_right(Align::Center)),
        (
            name,
            EguiLayout::centered_and_justified(egui::Direction::LeftToRight),
        ),
        (high, EguiLayout::right_to_left(Align::Center)),
    ] {
        let mut child = ui.new_child(UiBuilder::new().max_rect(strip).layout(layout));
        child.label(RichText::new(text).monospace().small());
    }
    let [low, name, high] = texts(vertical, "→");
    let room = strip_y.height() - text_width(ui, &low) - text_width(ui, &high) - NAME_MARGIN;
    let name = fit(&name, room, &|t| text_width(ui, t));
    // Turned to read upwards, the arrow points up the axis.
    let painter = ui.painter_at(strip_y);
    let colour = ui.visuals().text_color();
    let font = egui::TextStyle::Small.resolve(ui.style());
    let font = egui::FontId::monospace(font.size);
    let x = strip_y.center().x;
    for (text, y, anchor) in [
        (low, strip_y.max.y - 4.0, Align2::LEFT_CENTER),
        (name, strip_y.center().y, Align2::CENTER_CENTER),
        (high, strip_y.min.y + 4.0, Align2::RIGHT_CENTER),
    ] {
        let galley = painter.layout_no_wrap(text, font.clone(), colour);
        // The anchor's point of the unturned text lands on `(x, y)`, and the text turns about it.
        let a0 = anchor.pos_in_rect(&galley.rect).to_vec2();
        let shape = egui::epaint::TextShape::new(egui::pos2(x, y) - a0, galley, colour)
            .with_angle_and_anchor(-FRAC_PI_2, anchor);
        painter.add(shape);
    }
}

/// The least gap kept between a name and the end values beside it, points.
const NAME_MARGIN: f32 = 12.0;

#[cfg(test)]
mod free_fall_tests {
    use super::*;
    use crate::tests::support::rejects;
    use engine::contract::sim_config::Window;
    use engine::outcome_presets::Preset;

    // Pass criteria, written before the run. On the free-fall plane the axes are `ξ` and `η` over the key's own window:
    // at the preset's window ±1.5 each reads from −1.5 to +1.5; at centre (0.25, −0.5) half (2, 1) the horizontal axis
    // reads −1.75 to 2.25 and the vertical −1.5 to 0.5; over the zoomed span [¼, ¼, ¾, ¾] of the first, −0.75 to 0.75.
    // The badge reads "ξ × η", and the computed rulers' ends and ticks are the same numbers, ticks inside the window.
    // Control: the latent chart's axes of the same sim (names z_α, z_β, ends ±1) are not them.
    fn check_axes(sim: &SimConfig, latent: bool) {
        let axes = |span| {
            if latent {
                axes_over(&sim.plane, span)
            } else {
                axes_of(sim, span)
            }
        };
        let [x, y] = axes([0.0, 0.0, 1.0, 1.0]);
        assert_eq!((x.name.as_str(), y.name.as_str()), ("ξ", "η"));
        assert_eq!((x.low, x.high, y.low, y.high), (-1.5, 1.5, -1.5, 1.5));
        let [x, _] = axes([0.25, 0.25, 0.75, 0.75]);
        assert_eq!((x.low, x.high), (-0.75, 0.75));
        let name = if latent {
            crate::explore::manifold_view::View::read(sim).name()
        } else {
            chart_name(sim)
        };
        assert_eq!(name, "ξ × η");
        let figure = FigureAxes::compute(
            &if latent {
                FigureChart::latent(&sim.plane)
            } else {
                FigureChart::of(sim)
            },
            [0.0, 0.0, 1.0, 1.0],
            [900.0, 900.0],
            56.0,
        );
        let scale = &figure.scales[0][0];
        assert_eq!((scale.low, scale.high), (-1.5, 1.5));
        let majors = scale.majors.clone().expect("round values");
        assert!(majors.iter().all(|v| v.abs() <= 1.5) && majors.contains(&0.0));
        assert!(majors.contains(&1.0), "{majors:?}");
    }

    #[test]
    fn the_free_fall_planes_axes_follow_its_window() {
        let sim = Preset::FreeFall.sim();
        check_axes(&sim, false);
        rejects("the latent chart's axes of the same key", || {
            check_axes(&sim, true)
        });
        let mut moved = sim.clone();
        moved.chart.window = Window {
            centre: [0.25, -0.5],
            half: [2.0, 1.0],
        };
        let [x, y] = axes_of(&moved, [0.0, 0.0, 1.0, 1.0]);
        assert_eq!((x.low, x.high, y.low, y.high), (-1.75, 2.25, -1.5, 0.5));
        rejects("the unmoved window", || {
            let [x, _] = axes_of(&sim, [0.0, 0.0, 1.0, 1.0]);
            assert_eq!((x.low, x.high), (-1.75, 2.25));
        });
    }

    #[test]
    fn a_latent_key_keeps_the_latent_axes() {
        let same = |sim: &SimConfig| {
            assert_eq!(
                axes_of(sim, [0.0, 0.0, 1.0, 1.0]),
                axes_over(&sim.plane, [0.0, 0.0, 1.0, 1.0])
            )
        };
        let latent = crate::tests::support::state(0.0).0;
        assert_eq!(latent.chart.id, ChartId::Latent);
        same(&latent);
        rejects("the free-fall plane, which has its own axes", || {
            same(&Preset::FreeFall.sim())
        });
    }
}
