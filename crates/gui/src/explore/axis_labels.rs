//! The figure's axis labels (render_gui_spec §G2, "Axis labels carry the short axis name and the range at each end";
//! GUI_DESIGN_NOTES § "01 Explore"): each axis's short name and its value at each end of the figure, in the strips
//! beside the figure, never over it (§G1). They are the computed axis's (`engine::computed_axes`): its name, and its
//! value at `s = 0` and `s = 1` (`t = 0` and `t = 1`) through the figure's centre, so a pan updates them. A registered
//! chart's axes are its own (`engine::computed_axes::chart`): its registry names, its quantities through its window.
//! With the ticks on, the ticks carry the values and [`paint_titles`] the names, centred beyond the tick labels.

use std::f32::consts::FRAC_PI_2;

use eframe::egui::{self, Align, Align2, Layout as EguiLayout, Rect, RichText, Ui, UiBuilder};
use engine::computed_axes::chart::ChartAxes;
use engine::computed_axes::{
    computed_axes, edge_axis, marks as marks_of, round_values, Chart, LinearWindow, Mark, Ruler,
    Side,
};
use engine::contract::sim_config::{Plane, SimConfig};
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

/// The window of a chart whose parameter is its coordinates (the free-fall plane's `(ξ, η)`, the Šuvakov plane's
/// `(p₁, p₂)`, the side-ratio plane's two ratios), over its registry names: the key's own window, which is what the
/// quads are cells of. `None` on the latent chart and on a nonlinear chart.
pub fn linear_window(sim: &SimConfig) -> Option<LinearWindow> {
    let axes = ChartAxes::of(sim).filter(ChartAxes::is_linear)?;
    Some(LinearWindow::chart(
        axes.names,
        sim.chart.window.centre,
        sim.chart.window.half,
    ))
}

/// The names of `sim`'s horizontal and vertical axes: a registered chart's registry names, else the latent plane's
/// computed axes' ([`axes_over`]).
pub fn axis_names(sim: &SimConfig) -> [String; 2] {
    match ChartAxes::of(sim) {
        Some(axes) => axes.names.map(str::to_owned),
        None => axes_over(&sim.plane, [0.0, 0.0, 1.0, 1.0]).map(|a| a.name),
    }
}

/// The horizontal and the vertical axis of `sim`'s chart over `span`: a registered chart's own axes through the key's
/// window ([`ChartAxes`]), else the latent plane's ([`axes_over`]).
pub fn axes_of(sim: &SimConfig, span: [f64; 4]) -> [Axis; 2] {
    let Some(chart) = ChartAxes::of(sim) else {
        return axes_over(&sim.plane, span);
    };
    [Side::Bottom, Side::Left].map(|side| {
        let k = usize::from(side == Side::Left);
        match chart.edge(side, span, 2, TICK_TOL) {
            Ok(e) => {
                let t = &e.terms[0];
                Axis {
                    name: e.name,
                    low: t.offset,
                    high: t.offset + t.slope,
                }
            }
            // No scale along the edge: the value there, at the edge's start.
            Err(_) => {
                let v = chart.value(k, chart.point(side, span, 0.0));
                Axis {
                    name: chart.names[k].to_owned(),
                    low: v,
                    high: v,
                }
            }
        }
    })
}

/// How close a warped ruler's tick lies to its round value, relative to `max(1, |value|)`. Don't loosen it to a
/// pixel's worth of value: where the quantity is flat (`K = K_max·v²` at `v = 0`) a value tolerance `ε` places the tick
/// up to `√ε` of the edge off.
const TICK_TOL: f64 = 1e-13;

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
    /// A nonlinear chart's own axes, each read through the kernel's forward of its parameter.
    Quantity(Box<ChartAxes>),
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

    /// The chart of `sim` as the figure shows it: a chart whose parameter is its coordinates as its window, with the
    /// kinds the registry declares on its edges; a nonlinear chart by its quantities; else the latent plane's.
    pub fn of(sim: &SimConfig) -> Self {
        match ChartAxes::of(sim) {
            None => Self::latent(&sim.plane),
            Some(axes) if axes.is_linear() => FigureChart::Window(Box::new(ChartLeaf {
                window: LinearWindow::chart(
                    axes.names,
                    sim.chart.window.centre,
                    sim.chart.window.half,
                ),
                kinds: axes.kinds.unwrap_or([[Kind::Affine; 2]; 2]),
                squash: [[None; 2]; 2],
                paper: None,
            })),
            Some(axes) => FigureChart::Quantity(Box::new(axes)),
        }
    }

    /// The leaves the computed axis draws a ruler for, in its order: a blend at an end share is that end alone.
    fn leaves(&self) -> Vec<&ChartLeaf> {
        match self {
            FigureChart::Window(leaf) => vec![leaf.as_ref()],
            FigureChart::Quantity(_) => Vec::new(),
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

    /// The engine's chart, each window cut to the part the figure shows; `None` where a part is a nonlinear chart,
    /// which has no window.
    fn engine(&self, span: [f64; 4]) -> Option<Chart> {
        Some(match self {
            FigureChart::Window(leaf) => Chart::Window(shown(&leaf.window, span)),
            FigureChart::Quantity(_) => return None,
            FigureChart::Blend { a, b, s } => Chart::Blend {
                a: Box::new(a.engine(span)?),
                b: Box::new(b.engine(span)?),
                s: *s,
            },
        })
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
    /// A nonlinear chart's axes and the span they were read over: the hover reads its true values from them.
    pub quantity: Option<(Box<ChartAxes>, [f64; 4])>,
}

impl FigureAxes {
    /// The axes of `chart` for the figure showing `span` of the unit square, `px` points across: about one major tick
    /// per `min_px` points, and a saturated stretch starting where the squash departs from the affine value by half a
    /// point.
    pub fn compute(chart: &FigureChart, span: [f64; 4], px: [f64; 2], min_px: f64) -> Self {
        if let FigureChart::Quantity(axes) = chart {
            return Self::of_quantity(axes, span, px, min_px);
        }
        let Some(engine) = chart.engine(span) else {
            return Self::default();
        };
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

    /// The axes of a nonlinear chart: on each side its quantity's ruler, the round values where the quantity takes them.
    fn of_quantity(axes: &ChartAxes, span: [f64; 4], px: [f64; 2], min_px: f64) -> Self {
        let mut out = FigureAxes {
            quantity: Some((Box::new(axes.clone()), span)),
            ..Self::default()
        };
        for (k, side) in SIDES.into_iter().enumerate() {
            let along = px[k % 2].max(1.0);
            let want = ((along / min_px.max(1.0)).round() as usize).clamp(2, 40);
            let Ok(axis) = axes.edge(side, span, want, TICK_TOL) else {
                continue;
            };
            let t = &axis.terms[0];
            out.scales[k] = vec![Scale {
                low: t.offset,
                high: t.offset + t.slope,
                majors: Some(axis.ticks.iter().map(|t| t.value).collect()),
                positions: Some(axis.ticks.iter().map(|t| t.x).collect()),
                fade: 1.0,
                marks: Vec::new(),
            }];
            out.rulers[k] = vec![Ruler { axis, fade: 1.0 }];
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
        positions: None,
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
    if let Some((chart, span)) = &axes.quantity {
        // A warped ruler has no `offset + slope·x`: its quantity at the pointer, on the edge the ruler reads.
        return axes.rulers[side]
            .iter()
            .map(|r| {
                let k = usize::from(matches!(r.axis.side, Side::Left | Side::Right));
                (
                    chart.names[k],
                    chart.value(k, chart.point(r.axis.side, *span, x)),
                )
            })
            .collect();
    }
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
    let font = egui::FontId::monospace(egui::TextStyle::Small.resolve(ui.style()).size);
    paint_vertical(
        &ui.painter_at(strip_y),
        (font, ui.visuals().text_color()),
        strip_y,
        vertical,
        &|t| text_width(ui, t),
    );
}

/// The least gap kept between a name and the end values beside it, points.
const NAME_MARGIN: f32 = 12.0;

/// Where the axes' titles go while the ticks label the values, beside the figure and never over it: the horizontal one
/// centred on the figure's width, [`TITLE_GAP`] under the lowest of the bottom ruler's labels `ticks[0]` (or the
/// figure's edge, with none); the vertical one turned to read upwards, centred on the figure's height, [`TITLE_GAP`]
/// left of the leftmost of the left ruler's labels `ticks[1]`. `sizes` are the two texts' sizes unturned.
pub fn title_rects(figure: Rect, ticks: &[Vec<Rect>; 2], sizes: [egui::Vec2; 2]) -> [Rect; 2] {
    let [h, v] = sizes;
    let below = ticks[0].iter().fold(figure.max.y, |y, r| y.max(r.max.y)) + TITLE_GAP;
    let beside = ticks[1].iter().fold(figure.min.x, |x, r| x.min(r.min.x)) - TITLE_GAP;
    [
        Rect::from_center_size(
            egui::pos2(figure.center().x, below + 0.5 * h.y),
            egui::vec2(h.x, h.y),
        ),
        Rect::from_center_size(
            egui::pos2(beside - 0.5 * v.y, figure.center().y),
            egui::vec2(v.y, v.x),
        ),
    ]
}

/// The axes' titles while the ticks label the values: each axis's name, and its unit in brackets where the chart has
/// one ("θ (°)").
/// The plan is unclear here; chose "name (unit)" because it is the plotting convention and leaves the name as the
/// registry spells it.
pub fn titles(sim: &SimConfig) -> [String; 2] {
    let units = ChartAxes::of(sim).map_or([None, None], |axes| axes.units());
    let names = axis_names(sim);
    [0, 1].map(|k| match units[k] {
        Some(unit) => format!("{} ({unit})", names[k]),
        None => names[k].clone(),
    })
}

/// The face of the axes' titles: the UI's label face, the body text's, so a title reads as the axis's name and not
/// as one more tick.
pub fn title_font(style: &egui::Style) -> egui::FontId {
    egui::TextStyle::Body.resolve(style)
}

/// Paints the axes' `titles` ([`titles`]) with `painter` where [`title_rects`] puts them beyond the tick labels
/// `ticks` ([`crate::explore::lines::tick_rects`]), in [`title_font`] and the strong text colour (the plain one is
/// dimmer than the tick labels, and the title would read as the lesser text). Each is cut to the figure's side ([`fit`]), the
/// whole name the hover's. Returns their rects.
pub fn paint_titles(
    painter: &egui::Painter,
    style: &egui::Style,
    figure: Rect,
    ticks: &[Vec<Rect>; 2],
    titles: &[String; 2],
) -> [Rect; 2] {
    let colour = style.visuals.strong_text_color();
    let font = title_font(style);
    let size = |t: &str| {
        painter
            .layout_no_wrap(t.to_owned(), font.clone(), colour)
            .size()
    };
    let room = [figure.width(), figure.height()];
    let texts = [0, 1].map(|k| fit(&titles[k], room[k], &|t| size(t).x));
    let rects = title_rects(figure, ticks, [0, 1].map(|k| size(&texts[k])));
    let [h, v] = texts;
    painter.text(
        rects[0].center(),
        Align2::CENTER_CENTER,
        h,
        font.clone(),
        colour,
    );
    upwards(
        painter,
        (font, colour),
        v,
        rects[1].center(),
        Align2::CENTER_CENTER,
    );
    rects
}

/// `text` turned to read upwards, its `anchor` point (of the unturned text) at `at`.
fn upwards(
    painter: &egui::Painter,
    (font, colour): (egui::FontId, egui::Color32),
    text: String,
    at: egui::Pos2,
    anchor: Align2,
) {
    let galley = painter.layout_no_wrap(text, font, colour);
    let a0 = anchor.pos_in_rect(&galley.rect).to_vec2();
    painter.add(
        egui::epaint::TextShape::new(at - a0, galley, colour)
            .with_angle_and_anchor(-FRAC_PI_2, anchor),
    );
}

/// The figure's own rect in `canvas`, the view square `field` where it lies in the canvas, and the span of the field it
/// shows; the canvas and its span where the square is not in it. The axes are drawn against this rect: don't draw them
/// at the canvas's edges, which stand off the square's wherever the canvas is not square.
pub fn figure_in(canvas: Rect, field: Rect) -> (Rect, [f64; 4]) {
    let figure = canvas.intersect(field);
    let figure = if figure.is_positive() { figure } else { canvas };
    (figure, crate::layout::span_of(figure, field))
}

/// The strips beside `figure`: under it, [`crate::layout::AXIS_X_H`] tall, and left of it,
/// [`crate::layout::AXIS_Y_W`] wide.
pub fn strips(figure: Rect) -> (Rect, Rect) {
    (
        Rect::from_min_max(
            egui::pos2(figure.min.x, figure.max.y),
            egui::pos2(figure.max.x, figure.max.y + crate::layout::AXIS_X_H),
        ),
        Rect::from_min_max(
            egui::pos2(figure.min.x - crate::layout::AXIS_Y_W, figure.min.y),
            egui::pos2(figure.min.x, figure.max.y),
        ),
    )
}

/// Where each ruler's hover reads the pointer: its room off the canvas. Over the canvas the pointer hovers the figure,
/// the plane beside the square included (`crate::explore::hover_label::figure_point`), so the two hovers never share a
/// point. The vertical ruler's room runs from `left` to the canvas; the horizontal one's is its strip below the canvas.
pub fn hover_strips((strip_x, strip_y): (Rect, Rect), canvas: Rect, left: f32) -> (Rect, Rect) {
    let x = Rect::from_min_max(
        egui::pos2(strip_x.min.x, strip_x.min.y.max(canvas.max.y)),
        strip_x.max,
    );
    let y = Rect::from_min_max(
        egui::pos2(left, strip_y.min.y),
        egui::pos2(strip_y.max.x.min(canvas.min.x).max(left), strip_y.max.y),
    );
    (x, y)
}

/// The figure's axes' whole room: the strips under and left of `figure`, the vertical one reaching left to `left`
/// ([`left_room`]), and the corner between them. The titles and the tick labels lie in it.
pub fn axes_room(figure: Rect, left: f32) -> Rect {
    Rect::from_min_max(
        egui::pos2(left, figure.min.y),
        egui::pos2(figure.max.x, figure.max.y + crate::layout::AXIS_X_H),
    )
}

/// How far left the vertical ruler's labels may reach: its strip's left edge, or the layout's own vertical strip's
/// (`axis_y`, beside the canvas) where that lies further out, the room the canvas's margin leaves when the figure is
/// narrower than the canvas. A value's label is five characters (`−0.18`), wider than the strip less the tick.
pub fn left_room(figure: Rect, axis_y: Rect) -> f32 {
    axis_y.min.x.min(figure.min.x - crate::layout::AXIS_Y_W)
}

/// The ends-only labels of `axes` as [`show`] lays them out, painted with `painter` in `style`'s small face: the
/// figure's layer paints the part that lies over the canvas.
pub fn paint_ends(
    painter: &egui::Painter,
    style: &egui::Style,
    (strip_x, strip_y): (Rect, Rect),
    figure: Rect,
    axes: &[Axis; 2],
) {
    let colour = style.visuals.text_color();
    let font = egui::FontId::monospace(egui::TextStyle::Small.resolve(style).size);
    let width = |t: &str| {
        painter
            .layout_no_wrap(t.to_owned(), font.clone(), colour)
            .size()
            .x
    };
    let [horizontal, vertical] = axes;
    let [low, name, high] = texts(horizontal, "→");
    let strip = Rect::from_min_max(egui::pos2(figure.min.x, strip_x.min.y), strip_x.max)
        .shrink2(egui::vec2(4.0, 0.0));
    let room = strip.width() - width(&low) - width(&high) - NAME_MARGIN;
    let name = fit(&name, room, &width);
    let y = strip.center().y;
    for (text, x, anchor) in [
        (low, strip.min.x, Align2::LEFT_CENTER),
        (name, strip.center().x, Align2::CENTER_CENTER),
        (high, strip.max.x, Align2::RIGHT_CENTER),
    ] {
        painter.text(egui::pos2(x, y), anchor, text, font.clone(), colour);
    }
    paint_vertical(painter, (font.clone(), colour), strip_y, vertical, &width);
}

/// The vertical axis's three texts in `strip_y`, turned to read upwards: the low end at its bottom, the name at its
/// middle, the high end at its top, each 4 points in from its end.
fn paint_vertical(
    painter: &egui::Painter,
    (font, colour): (egui::FontId, egui::Color32),
    strip_y: Rect,
    vertical: &Axis,
    width: &dyn Fn(&str) -> f32,
) {
    let [low, name, high] = texts(vertical, "→");
    let room = strip_y.height() - width(&low) - width(&high) - NAME_MARGIN;
    let name = fit(&name, room, width);
    let x = strip_y.center().x;
    for (text, y, anchor) in [
        (low, strip_y.max.y - 4.0, Align2::LEFT_CENTER),
        (name, strip_y.center().y, Align2::CENTER_CENTER),
        (high, strip_y.min.y + 4.0, Align2::RIGHT_CENTER),
    ] {
        upwards(
            painter,
            (font.clone(), colour),
            text,
            egui::pos2(x, y),
            anchor,
        );
    }
}

/// The gap between an axis's title and its outermost tick label, points.
pub const TITLE_GAP: f32 = 2.0;

#[cfg(test)]
mod free_fall_tests {
    use super::*;
    use crate::tests::support::rejects;
    use engine::contract::sim_config::Window;
    use engine::outcome_presets::Preset;

    // Pass criteria, written before the run. On the free-fall plane the axes are `ξ` and `η` over the key's own window:
    // at the preset's window ±1.5 each reads from −1.5 to +1.5; at centre (0.25, −0.5) half (2, 1) the horizontal axis
    // reads −1.75 to 2.25 and the vertical −1.5 to 0.5; over the zoomed span [¼, ¼, ¾, ¾] of the first, −0.75 to 0.75.
    // The axes are named "ξ" and "η", and the computed rulers' ends and ticks are the same numbers, ticks inside the window.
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
        let names = if latent {
            axes_over(&sim.plane, [0.0, 0.0, 1.0, 1.0]).map(|a| a.name)
        } else {
            axis_names(sim)
        };
        assert_eq!(names, ["ξ".to_owned(), "η".to_owned()]);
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
        assert_eq!(
            latent.chart.id,
            engine::contract::sim_config::ChartId::Latent
        );
        same(&latent);
        rejects("the free-fall plane, which has its own axes", || {
            same(&Preset::FreeFall.sim())
        });
    }
}
