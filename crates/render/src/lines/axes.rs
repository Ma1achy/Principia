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
}

/// What the axes draw: the frame and ticks as lines, and the labels.
#[derive(Clone, Debug, Default)]
pub struct AxesDrawing {
    pub requests: Vec<Request>,
    pub texts: Vec<TickText>,
}

/// The gap between a tick's end and its label, base px.
const LABEL_GAP: f64 = 5.0;

/// Draws `axes` round the figure `rect = [x0, y0, x1, y1]` (screen, y down) whose horizontal axis runs over
/// `ranges[0]` from left to right and vertical axis over `ranges[1]` from bottom to top. `resolve` turns a line
/// reference into its style.
pub fn build(
    axes: &Axes,
    ranges: [[f64; 2]; 2],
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
    // Bottom, left, top, right; the first and third run along the horizontal axis.
    let sides = [&axes.bottom, &axes.left, &axes.top, &axes.right];
    for (k, side) in sides.iter().enumerate() {
        if matches!(side, Side::Off) {
            continue;
        }
        let horizontal = k % 2 == 0;
        let [low, high] = ranges[usize::from(!horizontal)];
        let px = if horizontal { x1 - x0 } else { y1 - y0 };
        let majors = major_values(&axes.major.which, low, high, px);
        let span = high - low;
        // The point of value `v` on this side's edge.
        let on_edge = |v: f64| -> Pt {
            let f = (v - low) / span;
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
        let tick = |v: f64, length: f64, direction: Direction| -> Polyline {
            let p = on_edge(v);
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
        if let Some((m, Some(style))) = &minor {
            for v in minor_values(&majors, m.per_major) {
                out.requests.push(Request {
                    line: tick(v, m.length_px, axes.major.direction),
                    style: style.clone(),
                    label: None,
                    text: None,
                });
            }
        }
        for &v in &majors {
            out.requests.push(Request {
                line: tick(v, axes.major.length_px, axes.major.direction),
                style: major_style.clone(),
                label: None,
                text: None,
            });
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
            for (n, &v) in majors.iter().enumerate() {
                if n % axes.labels.stride.max(1) != 0 {
                    continue;
                }
                // The label sits past the tick's outer end, or at its inner end when inside the figure.
                let length = axes.major.length_px;
                let reach = match (axes.labels.inside, axes.major.direction) {
                    (false, Direction::Out) => length + LABEL_GAP,
                    (false, Direction::Across) => length / 2.0 + LABEL_GAP,
                    (false, Direction::In) => LABEL_GAP,
                    (true, Direction::Out) => -LABEL_GAP,
                    (true, Direction::Across) => -(length / 2.0) - LABEL_GAP,
                    (true, Direction::In) => -(length + LABEL_GAP),
                };
                let p = on_edge(v);
                let at = [p[0] + out_of[0] * reach, p[1] + out_of[1] * reach];
                // Where the label's box touches `at`: the side of it facing the figure for an outside label, the
                // side facing the edge for an inside one.
                let facing = if axes.labels.inside {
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
                    halo: axes.labels.style.halo.clone(),
                    colour: if axes.labels.inside {
                        [255; 3]
                    } else {
                        AXIS_INK
                    },
                });
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lines::model::Library;
    use validation::negative_control;

    fn drawing(axes: &Axes) -> AxesDrawing {
        let lib = Library::default();
        build(axes, [[-1.0, 1.0]; 2], [50.0, 40.0, 300.0, 290.0], &|l| {
            lib.resolve(l)
        })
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
}
