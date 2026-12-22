//! Styled lines to a backend-neutral [`Drawing`]: coloured triangle meshes in draw order, outline first and then
//! stroke, and the placed labels. The CPU pass ([`super::pass`]) rasterises the meshes into a frame; the GUI hands the
//! same meshes to egui and draws the label text with its own font.

use super::ink::{self, Ground, Linear, Pick};
use super::label::{self, Labelled, Placed};
use super::model::{Ink, LineStyle};
use super::polyline::{dash_spans, stroke_spans, Mesh, Polyline, Span};

/// One line to draw.
#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    pub line: Polyline,
    pub style: LineStyle,
    /// The value its labels show; `None` for a line with no labels.
    pub label: Option<f64>,
    /// The text the label shows in place of `label`'s number, for a line named by words (a quad's address).
    pub text: Option<String>,
}

/// A mesh in one colour.
#[derive(Clone, Debug)]
pub struct Item {
    pub mesh: Mesh,
    pub colour: Linear,
    pub opacity: f64,
}

/// A placed label in its ink.
#[derive(Clone, Debug)]
pub struct Text {
    pub placed: Placed,
    pub size: f64,
    pub colour: Linear,
    /// The halo's colour and width.
    pub halo: Option<(Linear, f64)>,
}

/// What a set of lines draws: the meshes in order, then the labels.
#[derive(Clone, Debug, Default)]
pub struct Drawing {
    pub items: Vec<Item>,
    pub labels: Vec<Text>,
}

/// How far apart the ink is read along a line, base px.
const INK_STEP: f64 = 3.0;

/// A run of one ink along a line.
struct Run {
    span: Span,
    pick: Pick,
    /// The ground's mean luminance over the run.
    y: f64,
}

/// The runs of equal pick along `line`: the pick of each resampled vertex holds to the midpoints either side of it.
fn runs(line: &Polyline, style: &LineStyle, ground: &dyn Ground) -> Vec<Run> {
    let Ink::Smart {
        radius, hysteresis, ..
    } = style.ink
    else {
        return Vec::new();
    };
    let fine = line.resampled(INK_STEP.min(radius.max(1.0)));
    let points = fine.vertices();
    let cum = fine.cumulative();
    let ys: Vec<f64> = points
        .iter()
        .map(|p| ink::disc_luminance(ground, *p, radius))
        .collect();
    let mut chooser = ink::Chooser::new(hysteresis);
    let picks: Vec<Pick> = ys.iter().map(|y| chooser.next(*y)).collect();
    let total = line.length();
    let mut out: Vec<Run> = Vec::new();
    for k in 0..points.len() {
        let from = if k == 0 {
            0.0
        } else {
            0.5 * (cum[k - 1] + cum[k])
        };
        let to = if k + 1 == points.len() {
            total
        } else {
            0.5 * (cum[k] + cum[k + 1])
        };
        match out.last_mut() {
            Some(r) if r.pick == picks[k] => {
                let n = (r.span.to - r.span.from).max(1e-9);
                let m = (to - from).max(1e-9);
                r.y = (r.y * n + ys[k] * m) / (n + m);
                r.span.to = to;
            }
            _ => out.push(Run {
                span: Span { from, to },
                pick: picks[k],
                y: ys[k],
            }),
        }
    }
    out
}

fn restrict(spans: &[Span], within: Span) -> Vec<Span> {
    spans
        .iter()
        .filter_map(|s| {
            let (from, to) = (s.from.max(within.from), s.to.min(within.to));
            (to >= from && (to > from || (s.from >= within.from && s.from < within.to)))
                .then_some(Span { from, to })
        })
        .collect()
}

/// Draws `requests` over `ground`. `measure` gives a label's width and height in base px from its text and size; the
/// label order is the request order, so an earlier request wins a collision.
pub fn build(
    requests: &[Request],
    ground: &dyn Ground,
    measure: &dyn Fn(&str, f64) -> [f64; 2],
) -> Drawing {
    let mut drawing = Drawing::default();
    let labelled: Vec<(usize, Labelled)> = requests
        .iter()
        .enumerate()
        .filter_map(|(i, r)| {
            r.label.filter(|_| r.style.label.show).map(|value| {
                (
                    i,
                    Labelled {
                        line: r.line.clone(),
                        style: r.style.label.clone(),
                        value,
                        text: r.text.clone(),
                    },
                )
            })
        })
        .collect();
    let items: Vec<Labelled> = labelled.iter().map(|(_, l)| l.clone()).collect();
    let order: Vec<usize> = (0..items.len()).collect();
    let placed = label::place(&items, &order, measure);
    let gaps = label::gaps(&placed, &items);

    for (r, request) in requests.iter().enumerate() {
        let style = &request.style;
        let own_gaps: &[Span] = labelled
            .iter()
            .position(|(i, _)| *i == r)
            .map_or(&[][..], |k| &gaps[k]);
        let total = request.line.length();
        let spans = label::cut(&dash_spans(total, &style.dash.pattern(), 0.0), own_gaps);
        let (stroke_colour, outline_colour) = (
            ink::to_linear(style.stroke.colour),
            style.outline.as_ref().map(|o| ink::to_linear(o.colour)),
        );
        // Each ink run's share of the dashes. Fixed ink is one run over the whole line.
        let pieces: Vec<(Vec<Span>, Linear, Option<Linear>)> = match style.ink {
            Ink::Fixed => vec![(spans.clone(), stroke_colour, outline_colour)],
            Ink::Smart { mode, .. } => runs(&request.line, style, ground)
                .iter()
                .map(|run| {
                    let c = ink::colour(run.pick, mode, stroke_colour, run.y);
                    let o = ink::colour(
                        run.pick.opposite(),
                        super::model::SmartMode::LightDark,
                        stroke_colour,
                        run.y,
                    );
                    (
                        restrict(&spans, run.span),
                        c,
                        style.outline.as_ref().map(|_| o),
                    )
                })
                .collect(),
        };
        if let Some(outline) = &style.outline {
            for (spans, _, o) in &pieces {
                drawing.items.push(Item {
                    mesh: stroke_spans(
                        &request.line,
                        spans,
                        style.stroke.width + 2.0 * outline.width,
                        style.stroke.cap,
                        style.stroke.join,
                    ),
                    colour: o.unwrap_or(stroke_colour),
                    opacity: style.stroke.opacity * outline.opacity,
                });
            }
        }
        for (spans, c, _) in &pieces {
            drawing.items.push(Item {
                mesh: stroke_spans(
                    &request.line,
                    spans,
                    style.stroke.width,
                    style.stroke.cap,
                    style.stroke.join,
                ),
                colour: *c,
                opacity: style.stroke.opacity,
            });
        }
    }

    for p in placed {
        let request = &requests[labelled[p.item].0];
        let style = &request.style;
        let (colour, halo) = match style.ink {
            Ink::Fixed => (
                ink::to_linear(style.stroke.colour),
                style
                    .label
                    .halo
                    .as_ref()
                    .map(|h| (ink::to_linear(h.colour), h.width)),
            ),
            Ink::Smart { radius, mode, .. } => {
                let y = ink::disc_luminance(ground, p.centre, radius.max(p.size[1] / 2.0));
                let pick = ink::Chooser::new(0.0).next(y);
                (
                    ink::colour(pick, mode, ink::to_linear(style.stroke.colour), y),
                    style.label.halo.as_ref().map(|h| {
                        (
                            ink::colour(
                                pick.opposite(),
                                super::model::SmartMode::LightDark,
                                [0.0; 3],
                                y,
                            ),
                            h.width,
                        )
                    }),
                )
            }
        };
        drawing.labels.push(Text {
            size: style.label.size,
            placed: p,
            colour,
            halo,
        });
    }
    drawing
}
