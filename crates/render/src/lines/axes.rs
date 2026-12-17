//! The axes as lines and labels (principia_lines.md §8b): the frame, the major and minor ticks, and the tick labels,
//! drawn from the style library like any contour. The primary scale is the chart's own coordinates, linear in the
//! window, so a tick at value `v` is at the fraction `(v − low) / (high − low)` of the edge. A secondary scale in
//! another quantity needs the chart map solved along the edge, and is not here.

use super::draw::Request;
use super::label::format_value;
use super::model::{
    Axes, Cap, Direction, Halo, Ink, Join, LabelStyle, LineRef, Major, Minor, Outline,
    OutlineChoice, Overrides, Position, Side, Stroke, TickLabels, Ticks, GRID,
};
use super::polyline::{Polyline, Pt};

/// The most ticks one axis draws: a guard against a degenerate window.
const MAX_TICKS: usize = 400;

/// The grey of the axis ink on the chrome, the mock-up's.
pub const AXIS_INK: [u8; 3] = [0xB9, 0xB6, 0xAD];

/// The grey of the ticks, the mock-up's.
pub const TICK_INK: [u8; 3] = [0x9B, 0x99, 0x8F];

/// The settings the mock-up's variants board shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Preset {
    Sparse,
    Screen,
    DenseMinor,
    CountStride,
    FourFramed,
    Across,
    Inside,
    EndsOnly,
}

impl Preset {
    pub const ALL: [Preset; 8] = [
        Preset::Sparse,
        Preset::Screen,
        Preset::DenseMinor,
        Preset::CountStride,
        Preset::FourFramed,
        Preset::Across,
        Preset::Inside,
        Preset::EndsOnly,
    ];

    /// The name the menu and the command line use.
    pub fn name(self) -> &'static str {
        match self {
            Preset::Sparse => "sparse",
            Preset::Screen => "default",
            Preset::DenseMinor => "dense",
            Preset::CountStride => "stride",
            Preset::FourFramed => "four",
            Preset::Across => "across",
            Preset::Inside => "inside",
            Preset::EndsOnly => "ends",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.name() == name)
    }
}

fn axis_line(colour: [u8; 3], width: f64, outline: Option<Outline>) -> LineRef {
    LineRef {
        style: GRID.to_owned(),
        overrides: Overrides {
            stroke: Some(Stroke {
                colour,
                width,
                opacity: 1.0,
                cap: Cap::Butt,
                join: Join::Miter,
            }),
            outline: Some(outline.map_or(OutlineChoice::Off, OutlineChoice::On)),
            ink: Some(Ink::Fixed),
            ..Overrides::default()
        },
    }
}

fn mono_labels() -> LabelStyle {
    LabelStyle {
        show: true,
        prefix: String::new(),
        size: 11.0,
        precision: 3,
        trim_zeros: true,
        halo: None,
        position: Position::OnLine,
        offset_px: 3.0,
        gap_under_label: false,
        upright: true,
        spacing: 0.0,
    }
}

impl Axes {
    /// The Screen preset, the dev default: no frame, outward ticks, minor ticks, mono labels.
    pub fn screen() -> Self {
        Self::preset(Preset::Screen)
    }

    pub fn preset(preset: Preset) -> Self {
        let line = axis_line(TICK_INK, 1.0, None);
        let side = |on: bool| if on { Side::Primary } else { Side::Off };
        let mut a = Axes {
            bottom: side(true),
            left: side(true),
            top: side(false),
            right: side(false),
            frame: None,
            major: Ticks {
                which: Major::Auto(56.0),
                length_px: 7.0,
                direction: Direction::Out,
                line: line.clone(),
            },
            minor: Some(Minor {
                per_major: 5,
                length_px: 4.0,
                line: line.clone(),
            }),
            labels: TickLabels {
                stride: 1,
                on: [true, true, false, false],
                inside: false,
                style: mono_labels(),
            },
            ends_only: false,
        };
        match preset {
            Preset::Screen => {}
            Preset::Sparse => {
                a.major.which = Major::List(vec![-1.0, 0.0, 1.0]);
                a.minor = None;
            }
            Preset::DenseMinor => {
                a.minor
                    .as_mut()
                    .expect("the preset has minor ticks")
                    .per_major = 10
            }
            Preset::CountStride => {
                a.major.which = Major::Count(11);
                a.minor = None;
                a.labels.stride = 2;
            }
            Preset::FourFramed => {
                a.top = side(true);
                a.right = side(true);
                a.frame = Some(line.clone());
                a.major.direction = Direction::In;
                a.minor = Some(Minor {
                    per_major: 5,
                    length_px: 4.0,
                    line,
                });
            }
            Preset::Across => {
                a.bottom = side(false);
                a.left = side(false);
                a.top = side(true);
                a.right = side(true);
                a.major.direction = Direction::Across;
                a.major.line = axis_line(
                    [255; 3],
                    1.2,
                    Some(Outline {
                        colour: [0x0B, 0x0B, 0x0E],
                        width: 0.8,
                        opacity: 1.0,
                    }),
                );
                a.minor = None;
                a.labels.on = [false, false, true, true];
            }
            Preset::Inside => {
                a.major.direction = Direction::In;
                a.major.length_px = 14.0;
                a.major.line = axis_line(
                    [255; 3],
                    1.2,
                    Some(Outline {
                        colour: [0x0B, 0x0B, 0x0E],
                        width: 0.8,
                        opacity: 1.0,
                    }),
                );
                a.minor = None;
                a.labels.inside = true;
                a.labels.style.halo = Some(Halo {
                    colour: [0x0B, 0x0B, 0x0E],
                    width: 1.5,
                });
                a.major.which = Major::Auto(70.0);
            }
            Preset::EndsOnly => {
                a.major.which = Major::List(Vec::new());
                a.minor = None;
                a.ends_only = true;
            }
        }
        a
    }
}

/// The round step (1, 2 or 5 times a power of ten) nearest `target` from above.
pub fn nice_step(target: f64) -> f64 {
    if !target.is_finite() || target <= 0.0 {
        return 1.0;
    }
    let decade = libm::pow(10.0, libm::floor(libm::log10(target)));
    [1.0, 2.0, 5.0, 10.0]
        .into_iter()
        .map(|m| m * decade)
        .find(|s| *s >= target * (1.0 - 1e-12))
        .unwrap_or(10.0 * decade)
}

/// The multiples of `step` within `[low, high]`, ascending.
fn multiples(low: f64, high: f64, step: f64) -> Vec<f64> {
    let (lo, hi) = (low.min(high), low.max(high));
    let first = libm::ceil(lo / step - 1e-9) as i64;
    let last = libm::floor(hi / step + 1e-9) as i64;
    (first..=last)
        .take(MAX_TICKS)
        .map(|k| k as f64 * step)
        .collect()
}

/// The major tick values over `[low, high]` for an edge `px` long, ascending.
pub fn major_values(which: &Major, low: f64, high: f64, px: f64) -> Vec<f64> {
    let span = (high - low).abs();
    if !span.is_finite() || span == 0.0 {
        return Vec::new();
    }
    let (lo, hi) = (low.min(high), low.max(high));
    match which {
        Major::Every(step) if *step > 0.0 => multiples(lo, hi, *step),
        Major::Every(_) => Vec::new(),
        Major::Auto(min_px) => multiples(lo, hi, nice_step(span * min_px / px.max(1.0))),
        Major::Count(n) => (0..*n)
            .map(|k| {
                if *n == 1 {
                    0.5 * (lo + hi)
                } else {
                    lo + (hi - lo) * k as f64 / (*n - 1) as f64
                }
            })
            .collect(),
        Major::List(v) => {
            let mut v: Vec<f64> = v
                .iter()
                .copied()
                .filter(|x| (lo..=hi).contains(x))
                .collect();
            v.sort_by(f64::total_cmp);
            v
        }
    }
}

/// The values of the minor ticks: each interval between consecutive major values divided into `per_major`.
fn minor_values(majors: &[f64], per_major: u32) -> Vec<f64> {
    if per_major < 2 {
        return Vec::new();
    }
    majors
        .windows(2)
        .flat_map(|w| {
            (1..per_major).map(move |k| w[0] + (w[1] - w[0]) * f64::from(k) / f64::from(per_major))
        })
        .collect()
}

/// A tick label: its text, the point it is anchored at, and which point of its box that is, as fractions of its width
/// and height from the top left (`[0.5, 0.0]` is the top centre).
#[derive(Clone, Debug, PartialEq)]
pub struct TickText {
    pub text: String,
    pub at: Pt,
    pub anchor: [f64; 2],
    pub size: f64,
    pub halo: Option<Halo>,
    pub colour: [u8; 3],
    /// The ruler's share: the label fades with it.
    pub opacity: f64,
}

/// What the axes draw: the frame and ticks as lines, and the labels.
#[derive(Clone, Debug, Default)]
pub struct AxesDrawing {
    pub requests: Vec<Request>,
    pub texts: Vec<TickText>,
}

/// What a mark on an edge asks the figure to show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MarkKind {
    /// A seam or a fold: one taller tick at `from`.
    Landmark,
    /// A run of constant numbers over `from..to`: no ticks there, one label of its value.
    Constant,
    /// A saturated stretch over `from..to`: the axis line thicker there.
    Saturated,
}

/// One mark on one ruler, at fractions `from..to` of the edge, from its low end.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EdgeMark {
    pub kind: MarkKind,
    pub from: f64,
    pub to: f64,
    /// The coefficient of the term the mark belongs to, `1` on an untilted edge: the mark is that much fainter.
    pub strength: f64,
    /// A constant run's number.
    pub value: f64,
}

/// One ruler of a side's axis line: the values at the edge's two ends, the round values the computed axis ticks, the
/// share it draws at, and its marks.
#[derive(Clone, Debug, PartialEq)]
pub struct Scale {
    /// The value at the edge's low end (left, or bottom).
    pub low: f64,
    /// The value at its high end.
    pub high: f64,
    /// The computed axis's round values. `None`, or any preset rule but the automatic one, takes the preset's rule
    /// over `low..high`.
    pub majors: Option<Vec<f64>>,
    /// Where each of `majors` sits, as a fraction of the edge from its low end: a warped axis's, whose values are not
    /// linear in the edge. `None` places each value linearly between `low` and `high`.
    pub positions: Option<Vec<f64>>,
    /// `1` for a chart alone; a blend's end draws at its share.
    pub fade: f64,
    pub marks: Vec<EdgeMark>,
}

impl Scale {
    /// A plain ruler over `low..high`, the preset's rule choosing the ticks.
    pub fn range(low: f64, high: f64) -> Self {
        Scale {
            low,
            high,
            majors: None,
            positions: None,
            fade: 1.0,
            marks: Vec::new(),
        }
    }
}

/// The gap between a tick's end and its label, base px.
const LABEL_GAP: f64 = 5.0;
/// The length of a seam's or a fold's tick, base px.
pub const LANDMARK_LENGTH_PX: f64 = 14.0;
/// The width of the axis line over a saturated stretch, base px.
pub const SATURATED_WIDTH_PX: f64 = 3.0;
/// How far a constant run's line stands off the edge, base px.
const RUN_OFFSET_PX: f64 = 3.0;
/// The halo a label inside the figure takes where the style has none.
const INSIDE_HALO: Halo = Halo {
    colour: [0x0B, 0x0B, 0x0E],
    width: 1.5,
};

/// `style` drawn at `opacity` of its own.
fn faded(style: &super::model::LineStyle, opacity: f64) -> super::model::LineStyle {
    let mut s = style.clone();
    s.stroke.opacity *= opacity.clamp(0.0, 1.0);
    s
}

/// Draws `axes` round the figure `rect = [x0, y0, x1, y1]` (screen, y down). `sides` holds each side's rulers, bottom,
/// left, top, right: the horizontal sides run over their scale's `low..high` from left to right, the vertical ones
/// from bottom to top. One ruler draws as the preset says; two or more are a dual ruler on one axis line, the first
/// ruler's ticks and labels outside the figure, the second's inside, each fading with its share. `resolve` turns a
/// line reference into its style.
pub fn build(
    axes: &Axes,
    sides: &[Vec<Scale>; 4],
    rect: [f64; 4],
    resolve: &dyn Fn(&LineRef) -> Option<super::model::LineStyle>,
) -> AxesDrawing {
    let mut out = AxesDrawing::default();
    if axes.ends_only {
        return out;
    }
    let [x0, y0, x1, y1] = rect;
    if let Some(frame) = axes.frame.as_ref().and_then(resolve) {
        out.requests.push(Request {
            line: Polyline::rect([x0, y0, x1, y1]),
            style: frame,
            label: None,
            text: None,
        });
    }
    let (Some(major_style), minor) = (
        resolve(&axes.major.line),
        axes.minor.as_ref().map(|m| (m, resolve(&m.line))),
    ) else {
        return out;
    };
    let sides_on = [&axes.bottom, &axes.left, &axes.top, &axes.right];
    for (k, side) in sides_on.iter().enumerate() {
        if matches!(side, Side::Off) {
            continue;
        }
        let horizontal = k % 2 == 0;
        let px = if horizontal { x1 - x0 } else { y1 - y0 };
        // The point at the fraction `f` of this side's edge, from its low end.
        let at_f = |f: f64| -> Pt {
            match k {
                0 => [x0 + f * (x1 - x0), y1],
                1 => [x0, y1 - f * (y1 - y0)],
                2 => [x0 + f * (x1 - x0), y0],
                _ => [x1, y1 - f * (y1 - y0)],
            }
        };
        // The unit vector pointing out of the figure on this side.
        let out_of = match k {
            0 => [0.0, 1.0],
            1 => [-1.0, 0.0],
            2 => [0.0, -1.0],
            _ => [1.0, 0.0],
        };
        let tick = |f: f64, length: f64, direction: Direction| -> Polyline {
            let p = at_f(f);
            let (a, b) = match direction {
                Direction::Out => (0.0, length),
                Direction::In => (-length, 0.0),
                Direction::Across => (-length / 2.0, length / 2.0),
            };
            Polyline::open(vec![
                [p[0] + out_of[0] * a, p[1] + out_of[1] * a],
                [p[0] + out_of[0] * b, p[1] + out_of[1] * b],
            ])
        };
        let dual = sides[k].len() > 1;
        for (n_ruler, scale) in sides[k].iter().enumerate() {
            let (low, high) = (scale.low, scale.high);
            let span = high - low;
            if !span.is_finite() || span == 0.0 {
                continue;
            }
            let direction = match (dual, n_ruler) {
                (false, _) => axes.major.direction,
                (true, 0) => Direction::Out,
                (true, _) => Direction::In,
            };
            let inside = axes.labels.inside || (dual && n_ruler > 0);
            let fraction = |v: f64| (v - low) / span;
            let in_run = |f: f64| {
                scale
                    .marks
                    .iter()
                    .any(|m| m.kind == MarkKind::Constant && f > m.from && f < m.to)
            };
            // Each major with its fraction of the edge. A warped ruler's values sit where it places them, whatever the
            // preset's rule: don't place them linearly between the ends, its values are not linear in the edge.
            let placed: Vec<(f64, f64)> =
                match (&axes.major.which, &scale.majors, &scale.positions) {
                    (_, Some(values), Some(at)) => values
                        .iter()
                        .copied()
                        .zip(at.iter().copied())
                        .collect::<Vec<_>>(),
                    (Major::Auto(_), Some(values), None) => {
                        values.iter().map(|&v| (v, fraction(v))).collect::<Vec<_>>()
                    }
                    (which, _, _) => major_values(which, low, high, px)
                        .into_iter()
                        .map(|v| (v, fraction(v)))
                        .collect::<Vec<_>>(),
                }
                .into_iter()
                .filter(|(_, f)| !in_run(*f))
                .collect();
            let majors: Vec<f64> = placed.iter().map(|(v, _)| *v).collect();
            let make = |style: &super::model::LineStyle, strength: f64| {
                faded(style, scale.fade * strength)
            };
            // A warped ruler has no linear stretch between its majors to put minors on.
            if let (Some((m, Some(style))), None) = (&minor, &scale.positions) {
                let style = make(style, 1.0);
                for v in minor_values(&majors, m.per_major) {
                    if in_run(fraction(v)) {
                        continue;
                    }
                    out.requests.push(Request {
                        line: tick(fraction(v), m.length_px, direction),
                        style: style.clone(),
                        label: None,
                        text: None,
                    });
                }
            }
            let ruler_style = make(&major_style, 1.0);
            for &(_, f) in &placed {
                out.requests.push(Request {
                    line: tick(f, axes.major.length_px, direction),
                    style: ruler_style.clone(),
                    label: None,
                    text: None,
                });
            }
            for m in &scale.marks {
                let strength = m.strength.clamp(0.0, 1.0);
                match m.kind {
                    MarkKind::Landmark => out.requests.push(Request {
                        line: tick(m.from, LANDMARK_LENGTH_PX, direction),
                        style: make(&major_style, strength),
                        label: None,
                        text: None,
                    }),
                    MarkKind::Saturated => {
                        let mut style = make(&major_style, strength);
                        style.stroke.width = SATURATED_WIDTH_PX;
                        out.requests.push(Request {
                            line: Polyline::open(vec![at_f(m.from), at_f(m.to)]),
                            style,
                            label: None,
                            text: None,
                        });
                    }
                    MarkKind::Constant => {
                        let stand_off = |f: f64| {
                            let p = at_f(f);
                            [
                                p[0] + out_of[0] * RUN_OFFSET_PX,
                                p[1] + out_of[1] * RUN_OFFSET_PX,
                            ]
                        };
                        let mut style = make(&major_style, strength);
                        style.dash = super::model::Dash::Dotted;
                        out.requests.push(Request {
                            line: Polyline::open(vec![stand_off(m.from), stand_off(m.to)]),
                            style,
                            label: None,
                            text: None,
                        });
                        if axes.labels.on[k] {
                            let p = at_f(0.5 * (m.from + m.to));
                            let reach = RUN_OFFSET_PX + LABEL_GAP;
                            out.texts.push(TickText {
                                text: format_value(m.value, precision_of(&[m.value]), true),
                                at: [p[0] + out_of[0] * reach, p[1] + out_of[1] * reach],
                                anchor: [0.5 - 0.5 * out_of[0], 0.5 - 0.5 * out_of[1]],
                                size: axes.labels.style.size,
                                halo: axes.labels.style.halo.clone(),
                                colour: AXIS_INK,
                                opacity: scale.fade * strength,
                            });
                        }
                    }
                }
            }
            if axes.labels.on[k] {
                let step = majors
                    .windows(2)
                    .map(|w| w[1] - w[0])
                    .fold(f64::INFINITY, f64::min);
                let precision = if step.is_finite() && step > 0.0 {
                    (-libm::floor(libm::log10(step))).clamp(0.0, 9.0) as usize
                } else {
                    3
                };
                for (n, &(v, f)) in placed.iter().enumerate() {
                    if n % axes.labels.stride.max(1) != 0 {
                        continue;
                    }
                    // The label sits past the tick's outer end, or at its inner end when inside the figure.
                    let length = axes.major.length_px;
                    let reach = match (inside, direction) {
                        (false, Direction::Out) => length + LABEL_GAP,
                        (false, Direction::Across) => length / 2.0 + LABEL_GAP,
                        (false, Direction::In) => LABEL_GAP,
                        (true, Direction::Out) => -LABEL_GAP,
                        (true, Direction::Across) => -(length / 2.0) - LABEL_GAP,
                        (true, Direction::In) => -(length + LABEL_GAP),
                    };
                    let p = at_f(f);
                    let at = [p[0] + out_of[0] * reach, p[1] + out_of[1] * reach];
                    // Where the label's box touches `at`: the side of it facing the figure for an outside label, the
                    // side facing the edge for an inside one.
                    let facing = if inside {
                        [-out_of[0], -out_of[1]]
                    } else {
                        out_of
                    };
                    let anchor = [0.5 - 0.5 * facing[0], 0.5 - 0.5 * facing[1]];
                    out.texts.push(TickText {
                        text: format_value(v, precision, true),
                        at,
                        anchor,
                        size: axes.labels.style.size,
                        halo: if inside {
                            axes.labels.style.halo.clone().or(Some(INSIDE_HALO))
                        } else {
                            axes.labels.style.halo.clone()
                        },
                        colour: if inside { [255; 3] } else { AXIS_INK },
                        opacity: scale.fade,
                    });
                }
            }
        }
    }
    out
}

/// Decimals enough to write `values`' own digits: none for an integer, at most nine.
fn precision_of(values: &[f64]) -> usize {
    values
        .iter()
        .map(|v| {
            (0..=9usize)
                .find(|d| {
                    let scaled = v * libm::pow(10.0, *d as f64);
                    (scaled - libm::round(scaled)).abs() < 1e-9
                })
                .unwrap_or(9)
        })
        .max()
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lines::model::Library;
    use validation::negative_control;

    fn drawing(axes: &Axes) -> AxesDrawing {
        let lib = Library::default();
        build(
            axes,
            &std::array::from_fn(|_| vec![Scale::range(-1.0, 1.0)]),
            [50.0, 40.0, 300.0, 290.0],
            &|l| lib.resolve(l),
        )
    }

    fn texts(d: &AxesDrawing) -> Vec<String> {
        d.texts.iter().map(|t| t.text.clone()).collect()
    }

    /// Ticks stand at the values' own fractions of the edge, labels read with a true minus, and a label stride
    /// labels every n-th tick.
    fn ticks_hold(skew: f64) {
        let d = drawing(&Axes::preset(Preset::CountStride));
        // Count 11 over [-1, 1]: ticks every 0.2; stride 2 labels −1, −0.6, −0.2, 0.2, 0.6, 1 on each labelled side.
        let want = ["\u{2212}1", "\u{2212}0.6", "\u{2212}0.2", "0.2", "0.6", "1"];
        let bottom: Vec<String> = texts(&d)[..6].to_vec();
        assert_eq!(bottom, want, "the stride's labels");
        // The bottom ticks are the first eleven requests: each starts on the bottom edge at its value's fraction.
        for (k, r) in d.requests.iter().take(11).enumerate() {
            let want_x = 50.0 + (k as f64 / 10.0) * 250.0 + skew;
            let x = r.line.points[0][0];
            assert!(
                (x - want_x).abs() < 1e-9,
                "tick {k} is off its value by {}",
                x - want_x
            );
            assert_eq!(r.line.points[0][1], 290.0);
        }
        assert!(
            texts(&d).iter().all(|t| !t.contains('-')),
            "a hyphen, not a minus"
        );
    }

    #[test]
    fn axis_ticks() {
        ticks_hold(0.0);
        // The default preset's auto step lands on round values, with minor ticks between them.
        let d = drawing(&Axes::preset(Preset::Screen));
        let t = texts(&d);
        assert_eq!(&t[..5], ["\u{2212}1", "\u{2212}0.5", "0", "0.5", "1"]);
        // 4 intervals × 4 minor between + 5 major, on two sides.
        assert_eq!(d.requests.len(), 2 * (5 + 16));
        // The variants board's settings: ends only draws no line, four sides is framed on every side, and labels
        // inside the figure sit on a halo.
        assert!(drawing(&Axes::preset(Preset::EndsOnly)).requests.is_empty());
        let four = Axes::preset(Preset::FourFramed);
        assert!(four.frame.is_some() && four.top == Side::Primary && four.right == Side::Primary);
        assert!(drawing(&Axes::preset(Preset::Inside))
            .texts
            .iter()
            .all(|t| t.halo.is_some()));
        assert_eq!(Preset::parse("stride"), Some(Preset::CountStride));
    }

    negative_control!(
        axis_ticks,
        "every tick drawn a pixel off its value",
        expected = "is off its value by",
        ticks_hold(1.0)
    );

    /// Each side's ticks point out of the figure, in, or across it.
    fn directions(flip: bool) {
        let mut axes = Axes::preset(Preset::Screen);
        axes.minor = None;
        for (direction, outward, inward) in [
            (Direction::Out, 7.0, 0.0),
            (Direction::In, 0.0, 7.0),
            (Direction::Across, 3.5, 3.5),
        ] {
            axes.major.direction = if flip && direction == Direction::Out {
                Direction::In
            } else {
                direction
            };
            let d = drawing(&axes);
            let p = &d.requests[0].line.points;
            // The first request is a bottom tick on y = 290; out is down the screen.
            assert!(
                (p[1][1].max(p[0][1]) - 290.0 - outward).abs() < 1e-9,
                "{direction:?} reaches out {outward}"
            );
            assert!(
                (290.0 - p[1][1].min(p[0][1]) - inward).abs() < 1e-9,
                "{direction:?} reaches in {inward}"
            );
        }
    }

    #[test]
    fn tick_directions() {
        directions(false);
    }

    negative_control!(
        tick_directions,
        "outward ticks drawn inward",
        expected = "reaches out",
        directions(true)
    );

    /// The bottom side holds `scales`; the others none.
    fn bottom(scales: Vec<Scale>) -> [Vec<Scale>; 4] {
        [scales, vec![], vec![], vec![]]
    }

    fn draw(scales: Vec<Scale>) -> AxesDrawing {
        let lib = Library::default();
        let mut axes = Axes::preset(Preset::Screen);
        axes.minor = None;
        build(&axes, &bottom(scales), [50.0, 40.0, 300.0, 290.0], &|l| {
            lib.resolve(l)
        })
    }

    fn ruler(majors: &[f64], fade: f64, marks: Vec<EdgeMark>) -> Scale {
        Scale {
            low: -1.0,
            high: 1.0,
            majors: Some(majors.to_vec()),
            positions: None,
            fade,
            marks,
        }
    }

    /// A warped ruler's majors and their labels sit at the fractions it gives, not linearly between its ends.
    /// Criterion: a ruler over `0..1` whose major `0.5` it places at fraction `0.75` draws that label at x = 237.5 on the
    /// 250 px edge from x = 50, to 1e-9 px, and draws its three majors alone, no minor. Control: the same ruler with its
    /// positions dropped puts `0.5` at fraction `0.5`, x = 175.
    fn warped_ruler_holds(drop_positions: bool) {
        let mut scale = ruler(&[0.0, 0.5, 1.0], 1.0, Vec::new());
        scale.low = 0.0;
        if !drop_positions {
            scale.positions = Some(vec![0.0, 0.75, 1.0]);
        }
        let lib = Library::default();
        let axes = Axes::preset(Preset::Screen);
        let d = build(
            &axes,
            &bottom(vec![scale]),
            [50.0, 40.0, 300.0, 290.0],
            &|l| lib.resolve(l),
        );
        let label = d
            .texts
            .iter()
            .find(|t| t.text == "0.5")
            .expect("the label 0.5");
        assert!(
            (label.at[0] - 237.5).abs() < 1e-9,
            "the warped major is not where its value is: label at {}",
            label.at[0]
        );
        let ticks = d
            .requests
            .iter()
            .filter(|r| r.line.points.len() == 2 && r.label.is_none())
            .filter(|r| (r.line.points[0][1] - 290.0).abs() < 1e-9)
            .count();
        assert_eq!(ticks, 3, "a warped ruler draws its majors alone");
    }

    #[test]
    fn warped_ruler_places_its_majors() {
        warped_ruler_holds(false);
    }

    negative_control!(
        warped_ruler_places_its_majors,
        "the positions dropped, the majors placed linearly",
        expected = "the warped major is not where its value is",
        warped_ruler_holds(true)
    );

    fn mark(kind: MarkKind, from: f64, to: f64, strength: f64, value: f64) -> EdgeMark {
        EdgeMark {
            kind,
            from,
            to,
            strength,
            value,
        }
    }

    /// The edge marks: a taller tick at a seam or a fold, constant numbers on a clamp run (no tick inside it, one label of
    /// its number), a thicker axis line on a saturated stretch, each mark fainter by its coefficient. `suppress` draws
    /// the same ruler with its marks left out.
    fn edge_marks_hold(suppress: bool) {
        let marks = if suppress {
            Vec::new()
        } else {
            vec![
                mark(MarkKind::Landmark, 0.25, 0.25, 1.0, 0.0),
                mark(MarkKind::Constant, 0.5, 0.9, 1.0, 3.0),
                mark(MarkKind::Saturated, 0.1, 0.2, 0.5, 0.0),
            ]
        };
        let d = draw(vec![ruler(&[-1.0, -0.6, -0.2, 0.2, 0.6, 1.0], 1.0, marks)]);
        let at = |x: f64| {
            d.requests
                .iter()
                .find(|r| (r.line.points[0][0] - x).abs() < 1e-9 && r.line.points.len() == 2)
        };
        let seam = at(50.0 + 0.25 * 250.0).expect("a tick at the seam");
        let long = (seam.line.points[1][1] - seam.line.points[0][1]).abs();
        assert!(
            (long - LANDMARK_LENGTH_PX).abs() < 1e-9,
            "the seam's tick is not the taller one"
        );
        // The ticks of 0.6 (fraction 0.8) lie in the run 0.5..0.9, and so does none other.
        assert!(
            at(50.0 + 0.8 * 250.0).is_none(),
            "a tick stands on the clamp run"
        );
        let labels: Vec<String> = d.texts.iter().map(|t| t.text.clone()).collect();
        assert!(
            labels.contains(&"3".to_owned()),
            "the clamp run's number is not labelled"
        );
        let thick = d
            .requests
            .iter()
            .find(|r| (r.style.stroke.width - SATURATED_WIDTH_PX).abs() < 1e-9)
            .expect("a thicker axis line on the saturated stretch");
        assert!(
            (thick.style.stroke.opacity - 0.5).abs() < 1e-9,
            "the mark is not fainter by its coefficient"
        );
    }

    #[test]
    fn axis_edge_marks() {
        edge_marks_hold(false);
    }

    negative_control!(
        axis_edge_marks,
        "the marks left out",
        expected = "a tick at the seam",
        edge_marks_hold(true)
    );

    /// A dual ruler is one axis line: the first ruler's ticks and labels outside the figure, the second's inside, each at
    /// its share. `one` draws the first ruler alone.
    fn dual_ruler_holds(one: bool) {
        let mut rulers = vec![ruler(&[-1.0, 0.0, 1.0], 0.7, vec![])];
        if !one {
            rulers.push(ruler(&[-0.5, 0.5], 0.3, vec![]));
        }
        let d = draw(rulers);
        let inside: Vec<_> = d
            .requests
            .iter()
            .filter(|r| r.line.points.iter().all(|p| p[1] <= 290.0))
            .collect();
        assert_eq!(inside.len(), 2, "the second ruler's ticks are not inside");
        assert!(inside
            .iter()
            .all(|r| (r.style.stroke.opacity - 0.3).abs() < 1e-9));
        let outside = d.requests.len() - inside.len();
        assert_eq!(outside, 3, "the first ruler's ticks are not outside");
        let faint = d.texts.iter().filter(|t| t.opacity == 0.3).count();
        assert_eq!(faint, 2, "the second ruler's labels do not fade with it");
    }

    /// A value just under a round one needs no more decimals than the round one: its distance to the nearest integer,
    /// not its fractional part, is what counts.
    fn decimals(values: &[f64], round: bool) -> usize {
        if round {
            precision_of(values)
        } else {
            values
                .iter()
                .map(|v| {
                    (0..=9usize)
                        .find(|d| (v * libm::pow(10.0, *d as f64)).fract().abs() < 1e-9)
                        .unwrap_or(9)
                })
                .max()
                .unwrap_or(0)
        }
    }

    #[test]
    fn axis_precision() {
        let values = [2.9999999999999996, 0.5];
        assert_eq!(decimals(&values, true), 1);
        assert_eq!(precision_of(&[1.0, 2.0, 3.0]), 0);
        assert_eq!(precision_of(&[0.125]), 3);
    }

    negative_control!(
        axis_precision,
        "the fractional part read where the distance to the round value is meant",
        expected = "left: 9",
        assert_eq!(decimals(&[2.9999999999999996, 0.5], false), 1)
    );

    #[test]
    fn axis_dual_ruler() {
        dual_ruler_holds(false);
    }

    negative_control!(
        axis_dual_ruler,
        "the target's ruler left out",
        expected = "the second ruler's ticks are not inside",
        dual_ruler_holds(true)
    );
}
