//! Traces: a trajectory drawn as a line (principia_lines.md §8). [`draw`] takes a [`Trace`] (how it looks), its line's
//! resolved style and a [`Path`] (where it runs, in base px, `y` down) and gives [`Mark`]s in draw order: every outline,
//! then every stroke, then the time ticks and the direction arrows; the head's marks come apart, since the icons a front
//! end adds go under them. The figure's hover, pinned and kept traces and the orbit views all draw through it; only the
//! path and the [`Site`] differ.
//!
//! A mark is a shape, not a mesh: egui draws a translucent mesh triangle by triangle, so the overlaps of round joins
//! darken, and it antialiases shapes only.
//!
//! The dash pattern runs along the whole trace's arc length: across a change of colour, and across a break, which adds
//! no length.

use std::ops::Range;

use super::model::{
    Animation, ArrowShape, ArrowSpacing, Cap, Colouring, Dash, Length, LineStyle, Srgb8, Trace,
    LIGHT_INK,
};
use super::polyline::{dash_spans, Arc, Polyline, Pt, Span};

/// The dark the marks are outlined in.
pub const HALO: Srgb8 = [0x0B, 0x0B, 0x0E];

/// How far along the line, in base px, the direction at a place is read from, on each side.
const TANGENT_REACH: f64 = 6.0;

/// The longest stretch of visible line, in base px, left without an arrow under [`super::model::Arrows::fill`].
pub const ARROW_FILL: f64 = 160.0;

/// The length of line, in base px, drawn dashed at the end of an incomplete run.
/// The plan is unclear here (it gives no length for "the last stretch"); chose 48 px because it shows three dashes.
pub const INCOMPLETE_STRETCH: f64 = 48.0;

/// The opacity of the rest of the trace while it plays, under [`super::model::TraceLook::ghost`].
const GHOST: f64 = 0.22;

/// How far outside the clip a tick or an arrow is still drawn, base px.
const EDGE: f64 = 8.0;

/// The trajectory a trace is drawn along, projected into the view: the caller's projection, never this module's.
#[derive(Clone, Copy, Debug)]
pub struct Path<'a> {
    /// The line's points; `None` where the path has no place in the view, which breaks the line.
    pub points: &'a [Option<Pt>],
    /// The opacity of each point; a missing one is 1.
    pub ink: &'a [f64],
    /// Times and their indices into `points`, ascending; a point between two is timed by its place between them.
    pub marks: &'a [(f64, usize)],
    /// Whether the run reached its own end; a run cut short is drawn with its last stretch dashed.
    pub complete: bool,
}

/// Where a trace is drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Site {
    /// The figure: everything the trace's look asks for.
    Figure,
    /// An orbit view: the line alone, its widths scaled, the path's ink the view's own shading, drawn whatever the
    /// trace's fade says.
    Orbit { scale: f64 },
}

/// A colour and its opacity.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Paint {
    pub colour: Srgb8,
    pub opacity: f64,
}

impl Paint {
    fn solid(colour: Srgb8) -> Self {
        Self {
            colour,
            opacity: 1.0,
        }
    }
}

/// One shape of a trace.
#[derive(Clone, Debug, PartialEq)]
pub enum Mark {
    Line {
        points: Vec<Pt>,
        width: f64,
        paint: Paint,
    },
    /// A disc with an outline `(width, paint)` centred on its edge.
    Disc {
        centre: Pt,
        radius: f64,
        fill: Paint,
        outline: Option<(f64, Paint)>,
    },
    /// A polygon every point of which is seen from its first vertex, outlined as a disc is.
    Polygon {
        points: Vec<Pt>,
        fill: Paint,
        outline: Option<(f64, Paint)>,
    },
    /// Text whose lower left corner is `at`, on a halo.
    Text {
        at: Pt,
        text: String,
        size: f64,
        colour: Srgb8,
        halo: Option<(Srgb8, f64)>,
    },
}

/// One unbroken stretch of the line.
#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    pub points: Vec<Pt>,
    /// Whether it starts where the run starts; the path comes back into the view there otherwise.
    pub from_start: bool,
    /// Whether it ends where the run ends; the path leaves the view there otherwise.
    pub to_end: bool,
}

/// What a trace draws.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TraceDrawing {
    /// The line, its ticks and its arrows, in draw order.
    pub marks: Vec<Mark>,
    /// The head's marks, over everything else.
    pub head: Vec<Mark>,
    /// The unbroken stretches of the whole path, for the marks at its ends and breaks.
    pub runs: Vec<Run>,
    /// The line's colour at `t = 0`.
    pub start_colour: Srgb8,
    /// Whether the head stands at the run's end.
    pub finished: bool,
}

/// The placed points of a path, with their times, arc lengths and runs.
struct Placement {
    points: Vec<Pt>,
    ink: Vec<f64>,
    times: Vec<f64>,
    /// The arc length up to each point, a break adding none.
    arc: Vec<f64>,
    runs: Vec<Range<usize>>,
    /// Each path point's place in `points`, and its time.
    index: Vec<Option<usize>>,
    path_times: Vec<f64>,
}

impl Placement {
    fn new(path: &Path<'_>, breaks: bool) -> Self {
        let path_times = point_times(path.points.len(), path.marks);
        let mut out = Self {
            points: Vec::new(),
            ink: Vec::new(),
            times: Vec::new(),
            arc: Vec::new(),
            runs: Vec::new(),
            index: Vec::with_capacity(path.points.len()),
            path_times,
        };
        let mut broken = true;
        for (i, p) in path.points.iter().enumerate() {
            let Some(p) = p else {
                broken |= breaks;
                out.index.push(None);
                continue;
            };
            let k = out.points.len();
            let step = if broken {
                out.runs.push(k..k);
                0.0
            } else {
                length(sub(*p, out.points[k - 1]))
            };
            out.arc.push(out.arc.last().copied().unwrap_or(0.0) + step);
            out.points.push(*p);
            out.ink.push(path.ink.get(i).copied().unwrap_or(1.0));
            out.times.push(out.path_times[i]);
            out.index.push(Some(k));
            if let Some(run) = out.runs.last_mut() {
                run.end = k + 1;
            }
            broken = false;
        }
        out
    }

    /// The point the run stands at at time `t`; none where the path has no place in the view then.
    fn at(&self, t: f64) -> Option<usize> {
        *self.index.get(last_index(&self.path_times, t))?
    }

    fn run_of(&self, i: usize) -> Option<&Range<usize>> {
        self.runs.iter().find(|r| r.contains(&i))
    }
}

/// The time of each point of the path, by its place between the timed ones.
fn point_times(len: usize, marks: &[(f64, usize)]) -> Vec<f64> {
    let mut t = vec![0.0; len];
    if len == 0 {
        return t;
    }
    for w in marks.windows(2) {
        let ((t0, i0), (t1, i1)) = (w[0], w[1]);
        for (k, slot) in t.iter_mut().enumerate().take(i1.min(len - 1) + 1).skip(i0) {
            let u = if i1 > i0 {
                (k - i0) as f64 / (i1 - i0) as f64
            } else {
                0.0
            };
            *slot = t0 + (t1 - t0) * u;
        }
    }
    if let Some(&(last, at)) = marks.last() {
        for slot in t.iter_mut().skip(at + 1) {
            *slot = last;
        }
    }
    t
}

/// The last index whose time is at most `t`.
fn last_index(times: &[f64], t: f64) -> usize {
    times.partition_point(|&x| x <= t).saturating_sub(1)
}

fn sub(a: Pt, b: Pt) -> Pt {
    [a[0] - b[0], a[1] - b[1]]
}

fn length(a: Pt) -> f64 {
    libm::hypot(a[0], a[1])
}

/// Whether `p` is in `clip` (`[x₀, y₀, x₁, y₁]`) grown by `grow`.
fn within(clip: [f64; 4], grow: f64, p: Pt) -> bool {
    p[0] >= clip[0] - grow
        && p[0] <= clip[2] + grow
        && p[1] >= clip[1] - grow
        && p[1] <= clip[3] + grow
}

/// The unit direction of the line at point `i` of `run`: from the point `TANGENT_REACH` back along it to the one as far
/// ahead.
pub fn tangent(run: &[Pt], i: usize) -> Option<Pt> {
    let mut back = i;
    let mut walked = 0.0;
    while back > 0 && walked < TANGENT_REACH {
        walked += length(sub(run[back], run[back - 1]));
        back -= 1;
    }
    let mut ahead = i;
    walked = 0.0;
    while ahead + 1 < run.len() && walked < TANGENT_REACH {
        walked += length(sub(run[ahead + 1], run[ahead]));
        ahead += 1;
    }
    let d = sub(run[ahead], run[back]);
    let l = length(d);
    (l > 1e-3).then(|| [d[0] / l, d[1] / l])
}

/// What of a trace's line is drawn, in points of its placement: from, to and the head's time.
struct Extent {
    from: usize,
    to: usize,
    start: f64,
    end: f64,
}

/// The line drawn by its spans of arc length: solid, dashed by its style, or solid with the last stretch dashed where the
/// run was cut short.
struct Pattern {
    dashes: Vec<f64>,
    /// Where the incomplete stretch starts, in arc length.
    cut: f64,
}

impl Pattern {
    fn new(style: &LineStyle, arc: f64, complete: bool) -> Self {
        Self {
            dashes: style.dash.pattern(),
            cut: if complete {
                f64::INFINITY
            } else {
                arc - INCOMPLETE_STRETCH
            },
        }
    }

    /// The drawn spans of the piece of line from arc length `a` to `b`, measured from `a`.
    fn spans(&self, a: f64, b: f64) -> Vec<Span> {
        if !self.dashes.is_empty() || b <= self.cut {
            return dash_spans(b - a, &self.dashes, a);
        }
        let from = self.cut.max(a);
        let mut out: Vec<Span> = dash_spans(b - from, &Dash::Dashed.pattern(), from - self.cut)
            .into_iter()
            .map(|s| Span {
                from: s.from + from - a,
                to: s.to + from - a,
            })
            .collect();
        if from > a {
            out.insert(
                0,
                Span {
                    from: 0.0,
                    to: from - a,
                },
            );
        }
        out
    }
}

/// Draws `trace`, its line in `style`, along `path` within `clip` (`[x₀, y₀, x₁, y₁]`), `playhead` the time its head
/// stands at while it plays.
///
/// The colour is the style's stroke or the look's ramp: a trace reads no smart ink, since its colour tells it apart from
/// the others.
pub fn draw(
    trace: &Trace,
    style: &LineStyle,
    path: &Path<'_>,
    clip: [f64; 4],
    playhead: Option<f64>,
    site: Site,
) -> TraceDrawing {
    let at = Placement::new(path, trace.break_at_chart_exit);
    let look = &trace.look;
    let end = path.marks.last().map_or(0.0, |m| m.0);
    let head_time = playhead.filter(|_| look.animation == Animation::Playhead);
    let head = head_time.map_or(end, |t| t.min(end));
    let colour_at = |i: usize| -> Srgb8 {
        match look.colouring {
            Colouring::Fixed => style.stroke.colour,
            Colouring::Time { ramp, reverse } => {
                // To 1/64 of the ramp, so a gradient is a few dozen strokes and not one per point.
                let f = if end > 0.0 { at.times[i] / end } else { 0.0 };
                ramp.at(reverse, (f * 64.0).round() / 64.0)
            }
        }
    };
    let mut out = TraceDrawing {
        finished: head >= end - 1e-12,
        start_colour: if at.points.is_empty() {
            style.stroke.colour
        } else {
            colour_at(0)
        },
        runs: at
            .runs
            .iter()
            .map(|r| Run {
                points: at.points[r.clone()].to_vec(),
                from_start: at.index.first() == Some(&Some(r.start)),
                to_end: at.index.last() == Some(&Some(r.end - 1)),
            })
            .collect(),
        ..TraceDrawing::default()
    };
    if at.points.is_empty() {
        return out;
    }
    let (start, stop) = match trace.length {
        Length::ToPlayhead => (0.0, head),
        Length::LastDt(dt) => (head - dt, head),
        Length::Window(a, b) => (a, b),
    };
    let extent = Extent {
        from: if start > 0.0 {
            last_index(&at.times, start)
        } else {
            0
        },
        to: last_index(&at.times, stop),
        start,
        end: stop.min(end),
    };
    // Twentieths, so a run of nearly equal opacity is one stroke.
    let alpha = |i: usize, scale: f64| -> f64 {
        let ink = at.ink[i] * scale;
        let ink = match (site, look.fade) {
            (Site::Orbit { .. }, _) => ink,
            (Site::Figure, Some(floor)) => (ink.max(floor) * 20.0).round() / 20.0,
            (Site::Figure, None) => scale,
        };
        ink * style.stroke.opacity
    };
    let scale = match site {
        Site::Figure => 1.0,
        Site::Orbit { scale } => scale,
    };
    let pattern = Pattern::new(style, *at.arc.last().unwrap_or(&0.0), path.complete);
    let mut stroke = |from: usize, to: usize, faint: f64| {
        let key = |i: usize| (alpha(i, faint), colour_at(i));
        let line = Stroked {
            style,
            scale,
            pattern: &pattern,
        };
        let pieces = pieces(&at, from, to, key);
        line.outlines(&at, &pieces, &mut out.marks);
        line.strokes(&at, &pieces, &mut out.marks);
    };
    if head_time.is_some() && look.ghost {
        stroke(0, at.points.len() - 1, GHOST);
    }
    stroke(extent.from, extent.to, 1.0);
    if site != Site::Figure {
        return out;
    }
    let shown = |t: f64| -> Option<(usize, Pt)> {
        let i = at.at(t)?;
        within(clip, EDGE, at.points[i]).then(|| (i, at.points[i]))
    };
    let head_marked = head_time.is_some() && look.head_marker;
    if let Some(ticks) = look.ticks.as_ref().filter(|t| t.every > 0.0) {
        let from = if head_time.is_some() && look.ghost {
            0.0
        } else {
            extent.start
        };
        // Counted, not accumulated, so a late tick sits at its own multiple.
        let first = ((from / ticks.every).ceil()).max(1.0) as usize;
        let last = ((extent.end + 1e-9) / ticks.every).floor().max(0.0) as usize;
        for k in first..=last {
            let t = k as f64 * ticks.every;
            let Some((i, p)) = shown(t) else {
                continue;
            };
            out.marks.push(Mark::Disc {
                centre: p,
                radius: 2.6,
                fill: Paint::solid(colour_at(i)),
                outline: Some((1.5, Paint::solid(HALO))),
            });
            let at_head = head_marked && (t - head).abs() < 0.35;
            if ticks.labels && style.label.show && !at_head {
                let d = style.label.offset_px;
                out.marks.push(text(
                    style,
                    [p[0] + d, p[1] - d],
                    format!("{t}"),
                    style.label.size,
                ));
            }
        }
    }
    if look.arrows.shape != ArrowShape::Off && extent.to > extent.from {
        for i in arrow_places(trace, &at, &extent, clip) {
            let p = at.points[i];
            let Some(run) = at.run_of(i).filter(|_| within(clip, EDGE, p)) else {
                continue;
            };
            let Some(dir) = tangent(&at.points[run.clone()], i - run.start) else {
                continue;
            };
            let ink = Paint {
                colour: colour_at(i),
                opacity: alpha(i, 1.0),
            };
            arrow_head(look.arrows.shape, look.arrows.size, p, dir, ink, &mut out);
        }
    }
    if head_marked && head < end - 1e-9 {
        if let Some(i) = at.at(head) {
            let p = at.points[i];
            out.head.push(Mark::Disc {
                centre: p,
                radius: 5.5,
                fill: Paint::solid([0xFF; 3]),
                outline: Some((2.2, Paint::solid(HALO))),
            });
            out.head.push(text(
                style,
                [p[0] + 9.0, p[1] - 9.0],
                format!("t = {head:.2}"),
                11.0,
            ));
        }
    }
    out
}

fn text(style: &LineStyle, at: Pt, text: String, size: f64) -> Mark {
    Mark::Text {
        at,
        text,
        size,
        colour: LIGHT_INK,
        halo: style.label.halo.as_ref().map(|h| (h.colour, h.width)),
    }
}

/// A stretch of points `[from, to]` of one run drawn at one opacity in one colour.
struct Piece {
    from: usize,
    to: usize,
    alpha: f64,
    colour: Srgb8,
}

/// The points `[from, to]` cut into pieces at every break and every change of `key`; neighbours share a point.
fn pieces(
    at: &Placement,
    from: usize,
    to: usize,
    key: impl Fn(usize) -> (f64, Srgb8),
) -> Vec<Piece> {
    let mut out = Vec::new();
    for run in &at.runs {
        let mut i = run.start.max(from);
        let end = (run.end - 1).min(to);
        while i < end {
            let (alpha, colour) = key(i);
            let mut j = i + 1;
            while j < end && key(j) == (alpha, colour) {
                j += 1;
            }
            out.push(Piece {
                from: i,
                to: j,
                alpha,
                colour,
            });
            i = j;
        }
    }
    out
}

/// A trace's line being stroked.
struct Stroked<'a> {
    style: &'a LineStyle,
    scale: f64,
    pattern: &'a Pattern,
}

impl Stroked<'_> {
    fn outlines(&self, at: &Placement, pieces: &[Piece], out: &mut Vec<Mark>) {
        let Some(outline) = &self.style.outline else {
            return;
        };
        let width = (self.style.stroke.width + 2.0 * outline.width) * self.scale;
        for piece in pieces {
            let paint = Paint {
                colour: outline.colour,
                opacity: piece.alpha * outline.opacity,
            };
            self.piece(at, piece, width, paint, out);
        }
    }

    fn strokes(&self, at: &Placement, pieces: &[Piece], out: &mut Vec<Mark>) {
        let width = self.style.stroke.width * self.scale;
        for piece in pieces {
            let paint = Paint {
                colour: piece.colour,
                opacity: piece.alpha,
            };
            self.piece(at, piece, width, paint, out);
        }
    }

    fn piece(&self, at: &Placement, p: &Piece, width: f64, paint: Paint, out: &mut Vec<Mark>) {
        let points = &at.points[p.from..=p.to];
        let (a, b) = (at.arc[p.from], at.arc[p.to]);
        let spans = self.pattern.spans(a, b);
        if spans
            == [Span {
                from: 0.0,
                to: b - a,
            }]
        {
            out.push(Mark::Line {
                points: points.to_vec(),
                width,
                paint,
            });
            return;
        }
        let arc = Arc::new(&Polyline::open(points.to_vec()));
        for s in spans {
            let line = arc.slice(s.from, s.to);
            // A zero-length dash is a dot, drawn only by round caps.
            if s.to > s.from {
                out.push(Mark::Line {
                    points: line,
                    width,
                    paint,
                });
            } else if self.style.stroke.cap == Cap::Round {
                out.push(Mark::Disc {
                    centre: line[0],
                    radius: width / 2.0,
                    fill: paint,
                    outline: None,
                });
            }
        }
    }
}

/// The points the direction arrows sit at.
fn arrow_places(trace: &Trace, at: &Placement, extent: &Extent, clip: [f64; 4]) -> Vec<usize> {
    let arrows = &trace.look.arrows;
    let (from, to) = (at.times[extent.from], at.times[extent.to]);
    let mut places = Vec::new();
    match arrows.spacing {
        ArrowSpacing::Time(step) if step > 0.0 => {
            let mut k = 1.0;
            while k * step < to {
                if k * step >= from {
                    places.extend(at.at(k * step));
                }
                k += 1.0;
            }
            if arrows.fill {
                let timed = places.clone();
                places.extend(fill_arrows(&at.points, &at.runs, clip, &timed, ARROW_FILL));
                places.retain(|i| (extent.from..=extent.to).contains(i));
            }
        }
        ArrowSpacing::Count(n) => {
            for k in 1..=n {
                places.extend(at.at(from + (to - from) * k as f64 / (n + 1) as f64));
            }
        }
        ArrowSpacing::Path(step) if step > 0.0 => {
            let mut since = at.arc[extent.from];
            for i in extent.from..extent.to {
                if at.arc[i + 1] - since >= step {
                    places.push(i);
                    since = at.arc[i + 1];
                }
            }
        }
        _ => {}
    }
    places
}

/// The extra arrows: for each run, the points in `clip` where `reach` of line has passed since the last arrow in
/// `placed`, or since the line came into view.
pub fn fill_arrows(
    points: &[Pt],
    runs: &[Range<usize>],
    clip: [f64; 4],
    placed: &[usize],
    reach: f64,
) -> Vec<usize> {
    let mut out = Vec::new();
    for run in runs {
        let mut since = 0.0;
        let mut last: Option<Pt> = None;
        for i in run.clone() {
            let p = points[i];
            if !within(clip, 0.0, p) {
                last = None;
                continue;
            }
            if let Some(q) = last {
                since += length(sub(p, q));
            }
            last = Some(p);
            if placed.contains(&i) {
                since = 0.0;
            } else if since >= reach {
                out.push(i);
                since = 0.0;
            }
        }
    }
    out
}

/// A direction arrow of `shape` at `at`, pointing along `dir`.
fn arrow_head(shape: ArrowShape, size: f64, at: Pt, dir: Pt, ink: Paint, out: &mut TraceDrawing) {
    let to = |x: f64, y: f64| {
        [
            at[0] + dir[0] * x - dir[1] * y,
            at[1] + dir[1] * x + dir[0] * y,
        ]
    };
    let (l, w) = (size, size * 0.6);
    let outline = Some((1.4, Paint::solid(HALO)));
    let polygon = |points: Vec<Pt>| Mark::Polygon {
        points,
        fill: ink,
        outline,
    };
    match shape {
        ArrowShape::Off => {}
        ArrowShape::Filled => out.marks.push(polygon(vec![
            to(l * 0.6, 0.0),
            to(-l * 0.4, -w),
            to(-l * 0.4, w),
        ])),
        ArrowShape::Notched => out.marks.push(polygon(vec![
            to(l * 0.6, 0.0),
            to(-l * 0.5, -w),
            to(-l * 0.15, 0.0),
            to(-l * 0.5, w),
        ])),
        ArrowShape::Barb => out.marks.push(polygon(vec![
            to(l * 0.6, 0.0),
            to(-l * 0.4, -w),
            to(-l * 0.25, 0.0),
        ])),
        ArrowShape::Chevron => {
            let points = vec![to(-l * 0.4, -w), to(l * 0.5, 0.0), to(-l * 0.4, w)];
            for (width, paint) in [(4.2, Paint::solid(HALO)), (2.0, ink)] {
                out.marks.push(Mark::Line {
                    points: points.clone(),
                    width,
                    paint,
                });
            }
        }
        ArrowShape::Dot => out.marks.push(Mark::Disc {
            centre: at,
            radius: size * 0.32,
            fill: ink,
            outline,
        }),
    }
}

#[cfg(test)]
mod tests {
    //! Pass criteria, written before the runs:
    //!
    //! - **Breaks.** A path with points missing in the middle is drawn as two runs, and no stroke crosses the gap.
    //!   Control: the trace whose line is joined where the path leaves.
    //! - **Dashes run on.** Along a dashed trace whose colour changes on the way and which is broken once, a place is inked
    //!   exactly where its arc length along the whole trace is in a dash, at every half px but those within half a px of a
    //!   dash's end. Control: the second run dashed from its own start.
    //! - **A run cut short** is drawn solid but for its last `INCOMPLETE_STRETCH` px, which are dashed. Control: the same
    //!   path of a run that reached its end.
    //! - **Arrows fill.** 1000 px of line with no arrow gets one every `ARROW_FILL`: six. A line that has one every 100 px
    //!   gets none, and so does one outside the clip. Control: the fill told nothing of the arrows placed.
    //! - **One trace, two views.** The strokes of one `Trace` along one path run through the same points in the same colours
    //!   on the figure and in an orbit view. Control: the orbit view given another trace.
    //! - **Length.** The last `Δt` before the head is drawn, and nothing before it. Control: the trace drawn whole.

    use validation::negative_control;

    use super::super::model::{Library, Ramp, TraceKind};
    use super::*;

    const CLIP: [f64; 4] = [0.0, 0.0, 1000.0, 100.0];

    /// A level line of `n` points 10 px apart, its times a tenth of a unit a point.
    fn level(n: usize) -> (Vec<Option<Pt>>, Vec<(f64, usize)>) {
        let points = (0..n).map(|k| Some([k as f64 * 10.0, 50.0])).collect();
        let marks = (0..n).map(|k| (k as f64 * 0.1, k)).collect();
        (points, marks)
    }

    fn path<'a>(points: &'a [Option<Pt>], marks: &'a [(f64, usize)]) -> Path<'a> {
        Path {
            points,
            ink: &[],
            marks,
            complete: true,
        }
    }

    /// The trace, its line with no outline, so every line mark is a stroke, and no arrows or ticks.
    fn plain() -> (Trace, LineStyle) {
        let mut trace = Trace::new(TraceKind::Hover);
        trace.look.ticks = None;
        trace.look.arrows.shape = ArrowShape::Off;
        let mut style = Library::default().resolve(&trace.line).expect("a style");
        style.outline = None;
        (trace, style)
    }

    fn lines(drawn: &TraceDrawing) -> Vec<(&[Pt], Paint)> {
        drawn
            .marks
            .iter()
            .filter_map(|m| match m {
                Mark::Line { points, paint, .. } => Some((points.as_slice(), *paint)),
                _ => None,
            })
            .collect()
    }

    fn check_breaks(joined: bool) {
        let (mut points, marks) = level(40);
        points[15..20].fill(None);
        let (mut trace, style) = plain();
        trace.break_at_chart_exit = !joined;
        let drawn = draw(
            &trace,
            &style,
            &path(&points, &marks),
            CLIP,
            None,
            Site::Figure,
        );
        let longest = lines(&drawn)
            .iter()
            .flat_map(|(p, _)| p.windows(2))
            .map(|w| length(sub(w[1], w[0])))
            .fold(0.0, f64::max);
        assert!(longest <= 10.0 + 1e-9, "a stroke crosses {longest} px");
        let runs: Vec<_> = drawn
            .runs
            .iter()
            .map(|r| (r.points.len(), r.from_start, r.to_end))
            .collect();
        assert_eq!(runs, [(15, true, false), (20, false, true)]);
    }

    #[test]
    fn line_traces_break_and_resume() {
        check_breaks(false);
    }

    negative_control!(
        line_traces_break_and_resume,
        "a trace joined across the outside",
        expected = "a stroke crosses 60 px",
        check_breaks(true)
    );

    fn check_dashes(restart: bool) {
        let (mut points, marks) = level(60);
        points[25..30].fill(None);
        let (mut trace, mut style) = plain();
        style.dash = Dash::Pattern(vec![17.0, 6.0]);
        trace.look.colouring = Colouring::Time {
            ramp: Ramp::Sunset,
            reverse: false,
        };
        let drawn = if restart {
            let mut both = TraceDrawing::default();
            for part in [0..25, 30..60] {
                let mut only = vec![None; 60];
                only[part.clone()].copy_from_slice(&points[part]);
                let one = draw(
                    &trace,
                    &style,
                    &path(&only, &marks),
                    CLIP,
                    None,
                    Site::Figure,
                );
                both.marks.extend(one.marks);
            }
            both
        } else {
            draw(
                &trace,
                &style,
                &path(&points, &marks),
                CLIP,
                None,
                Site::Figure,
            )
        };
        let lines = lines(&drawn);
        let inked = |x: f64| {
            lines.iter().any(|(p, _)| {
                p.windows(2)
                    .any(|w| w[0][0] - 1e-9 <= x && x <= w[1][0] + 1e-9)
            })
        };
        // The first run is 240 px long; the second starts at x = 300, where the trace's length is still 240.
        for k in 0..1180 {
            let x = k as f64 / 2.0;
            let arc = match x {
                x if x <= 240.0 => x,
                x if x >= 300.0 => x - 60.0,
                _ => continue,
            };
            let phase = arc % 23.0;
            let near = [0.0, 17.0, 23.0].iter().any(|e| (phase - e).abs() < 0.5);
            assert!(
                near || inked(x) == (phase < 17.0),
                "the dashes are out of step at {x} px"
            );
        }
    }

    #[test]
    fn line_traces_dashes_run_on() {
        check_dashes(false);
    }

    negative_control!(
        line_traces_dashes_run_on,
        "each run dashed from its own start",
        expected = "the dashes are out of step at 30",
        check_dashes(true)
    );

    fn check_cut_short(complete: bool) {
        let (points, marks) = level(40);
        let (trace, style) = plain();
        let run = Path {
            complete,
            ..path(&points, &marks)
        };
        let drawn = draw(&trace, &style, &run, CLIP, None, Site::Figure);
        let lines = lines(&drawn);
        let cut = 390.0 - INCOMPLETE_STRETCH;
        let reach = |x: f64| {
            lines
                .iter()
                .any(|(p, _)| p[0][0] <= x && p[p.len() - 1][0] >= x)
        };
        assert!((0..=cut as usize).all(|x| reach(x as f64)), "not solid");
        assert!(
            (cut as usize..390).any(|x| !reach(x as f64 + 0.5)),
            "the last stretch is not dashed"
        );
    }

    #[test]
    fn line_traces_dash_the_end_of_a_run_cut_short() {
        check_cut_short(false);
    }

    negative_control!(
        line_traces_dash_the_end_of_a_run_cut_short,
        "a run that reached its end",
        expected = "the last stretch is not dashed",
        check_cut_short(true)
    );

    fn check_fill(told: bool) {
        let points: Vec<Pt> = (0..=100).map(|k| [k as f64 * 10.0, 50.0]).collect();
        let whole = 0..points.len();
        let runs = std::slice::from_ref(&whole);
        let added = fill_arrows(&points, runs, CLIP, &[], ARROW_FILL);
        assert_eq!(added.len(), 6);
        assert!(added.windows(2).all(|w| (w[1] - w[0]) * 10 >= 160));
        let placed: Vec<usize> = (1..10).map(|k| k * 10).collect();
        let told = if told { &placed[..] } else { &[] };
        let more = fill_arrows(&points, runs, CLIP, told, ARROW_FILL);
        assert!(
            more.is_empty(),
            "{} arrows more than are needed",
            more.len()
        );
    }

    #[test]
    fn line_traces_arrows_fill_a_long_stretch() {
        check_fill(true);
    }

    negative_control!(
        line_traces_arrows_fill_a_long_stretch,
        "a fill told nothing of the arrows already placed",
        expected = "6 arrows more than are needed",
        check_fill(false)
    );

    fn check_fill_in_view(clip: [f64; 4]) {
        let points: Vec<Pt> = (0..=100).map(|k| [k as f64 * 10.0, 50.0]).collect();
        let whole = 0..points.len();
        let added = fill_arrows(&points, std::slice::from_ref(&whole), clip, &[], ARROW_FILL);
        assert!(added.is_empty(), "{} arrows out of view", added.len());
    }

    #[test]
    fn line_traces_arrows_fill_only_in_view() {
        check_fill_in_view([0.0, 500.0, 1000.0, 600.0]);
    }

    negative_control!(
        line_traces_arrows_fill_only_in_view,
        "a clip the line passes through",
        expected = "arrows out of view",
        check_fill_in_view(CLIP)
    );

    fn check_one_trace(other: bool) {
        let (points, marks) = level(40);
        let (trace, style) = plain();
        let library = Library::default();
        let (orbit, orbit_style) = if other {
            let kept = trace.kept(0, &library);
            let mut style = library.resolve(&kept.line).expect("a style");
            style.outline = None;
            (kept, style)
        } else {
            (trace.clone(), style.clone())
        };
        let on =
            |t: &Trace, s: &LineStyle, site| draw(t, s, &path(&points, &marks), CLIP, None, site);
        let figure = on(&trace, &style, Site::Figure);
        let view = on(&orbit, &orbit_style, Site::Orbit { scale: 0.5 });
        assert!(!lines(&figure).is_empty());
        assert_eq!(
            lines(&figure),
            lines(&view),
            "the orbit view draws another trace"
        );
    }

    #[test]
    fn line_traces_share_one_trace_with_the_orbit_views() {
        check_one_trace(false);
    }

    negative_control!(
        line_traces_share_one_trace_with_the_orbit_views,
        "the orbit view given a kept orbit's trace",
        expected = "the orbit view draws another trace",
        check_one_trace(true)
    );

    fn check_length(last: Length) {
        let (points, marks) = level(41);
        let (mut trace, style) = plain();
        trace.length = last;
        let drawn = draw(
            &trace,
            &style,
            &path(&points, &marks),
            CLIP,
            Some(3.0),
            Site::Figure,
        );
        let xs: Vec<f64> = lines(&drawn)
            .iter()
            .flat_map(|(p, _)| p.iter().map(|p| p[0]))
            .collect();
        let (lo, hi) = xs
            .iter()
            .fold((f64::MAX, f64::MIN), |(a, b), x| (a.min(*x), b.max(*x)));
        // The head is at x = 300 and a unit of time is 100 px.
        assert!((hi - 300.0).abs() <= 10.0, "the line ends at {hi}");
        assert!((lo - 200.0).abs() <= 10.0, "the line starts at {lo}");
    }

    #[test]
    fn line_traces_show_the_last_stretch_of_time() {
        check_length(Length::LastDt(1.0));
    }

    negative_control!(
        line_traces_show_the_last_stretch_of_time,
        "the trace drawn from its start",
        expected = "the line starts at 0",
        check_length(Length::ToPlayhead)
    );
}
