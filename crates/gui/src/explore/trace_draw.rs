//! The traces as egui draws them. Everything of a trace but its icons is the line system's ([`engine::render::lines::trace`]):
//! [`paint`] draws its marks as egui shapes, for the figure ([`draw`]) and the orbit views ([`Look`]) alike. The icons
//! are drawn here: the start star, the rings where the line leaves the chart and comes back, and how the run ended.
//!
//! What is drawn, and its look, is the proof of concept's (`docs/gui/reference/trace/trace_markers.html`): the same
//! shapes, sizes, inks and defaults ([`TraceStyle::default`], pinned in the tests to that table). Its page chrome is not
//! copied. Geometry runs in screen points; the figure's clip keeps the line to the figure, and an icon whose point is
//! past the figure's edge is pinned to it, faint.
//!
//! No trigonometry: a direction is a unit vector, a rotation is its components, and the star's vertices are the
//! tenth roots of unity written out.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock};

use eframe::egui::{
    self, epaint, pos2, vec2, Align2, Color32, FontId, Id, LayerId, Mesh, Order, Painter, Pos2,
    Rect, Shape, Stroke, Vec2,
};

use engine::render::lines::model::{Colouring, Dash, Library, LineStyle, Srgb8, Trace, TraceKind};
use engine::render::lines::polyline::Pt;
use engine::render::lines::trace::{self, Mark, Paint, Path, Site};

use super::hover_label::figure_pos;
use crate::side::{Ending, HoverPath};

/// The dark the outlines and halos are drawn in.
const HALO: Color32 = Color32::from_rgb(0x0b, 0x0b, 0x0e);

/// The light ink of icons.
const INK: Color32 = Color32::from_rgb(0xf5, 0xf4, 0xf0);

/// The dimmer light of icons' strokes.
pub(crate) const SOFT: Color32 = Color32::from_rgb(0xd6, 0xd3, 0xcb);

/// The escaping body's colour, bodies 1, 2, 3.
pub(crate) const BODY: [Color32; 3] = [
    Color32::from_rgb(0xf0, 0xde, 0x32),
    Color32::from_rgb(0xe0, 0x34, 0xc6),
    Color32::from_rgb(0x30, 0xc8, 0xdc),
];

/// The colliding pair's colour, 1–2, 1–3, 2–3.
pub(crate) const PAIR: [Color32; 3] = [
    Color32::from_rgb(0xde, 0x2d, 0x2d),
    Color32::from_rgb(0x2e, 0xbc, 0x4e),
    Color32::from_rgb(0x34, 0x62, 0xe0),
];

/// A triple collision's colour.
pub(crate) const TRIPLE: Color32 = Color32::from_rgb(0xf2, 0x96, 0x20);

/// A triple ejection's colour.
pub(crate) const EJECTION: Color32 = Color32::from_rgb(0x61, 0x15, 0x97);

/// What a trace is drawn with: the line system's trace, and the icons' settings.
#[derive(Clone, Debug, PartialEq)]
pub struct TraceStyle {
    /// The hover trace, whose look the pinned and kept ones share.
    pub trace: Trace,
    /// The icons' size, as a multiple of their own.
    pub icon_size: f32,
    /// Whether the icon of how the run ended is drawn.
    pub end_icon: bool,
    /// Whether an icon off the figure is pinned to its edge, faint.
    pub pin_icons: bool,
}

impl Default for TraceStyle {
    fn default() -> Self {
        Self {
            trace: Trace::new(TraceKind::Hover),
            icon_size: 1.4,
            end_icon: true,
            pin_icons: true,
        }
    }
}

impl TraceStyle {
    /// This style for the pinned trace.
    pub fn pinned(&self) -> Self {
        Self {
            trace: Trace {
                kind: TraceKind::Pinned,
                ..self.trace.clone()
            },
            ..self.clone()
        }
    }

    /// This style for the `i`-th kept orbit, in its colour.
    pub fn kept(&self, i: usize, library: &Library) -> Self {
        Self {
            trace: self.trace.kept(i, library),
            ..self.clone()
        }
    }
}

/// The unit vector from `a` to `b`, or none where they are one point.
fn toward(a: Pos2, b: Pos2) -> Option<Vec2> {
    let d = b - a;
    (d.length() > 1e-3).then(|| d.normalized())
}

/// One icon's frame: a point, the direction its `x` points, and its scale.
struct Frame {
    at: Pos2,
    dir: Vec2,
    scale: f32,
}

impl Frame {
    fn to(&self, x: f32, y: f32) -> Pos2 {
        let perp = vec2(-self.dir.y, self.dir.x);
        self.at + (self.dir * x + perp * y) * self.scale
    }

    fn width(&self, w: f32) -> f32 {
        w * self.scale
    }
}

fn halo_line(painter: &Painter, points: Vec<Pos2>, f: &Frame, w: f32, halo: f32, ink: Color32) {
    painter.add(Shape::line(
        points.clone(),
        Stroke::new(f.width(halo), HALO),
    ));
    painter.add(Shape::line(points, Stroke::new(f.width(w), ink)));
}

fn disc(painter: &Painter, f: &Frame, x: f32, y: f32, r: f32, fill: Color32) {
    painter.circle(
        f.to(x, y),
        f.width(r),
        fill,
        Stroke::new(f.width(1.4), HALO),
    );
}

/// An arrow of the icon sets: a shaft from `(x0, 0)` to `(x1, 0)` and its head.
fn arrow(painter: &Painter, f: &Frame, x0: f32, x1: f32, ink: Color32) {
    let s = (x1 - x0).signum();
    let head = x1 - s * 4.2;
    halo_line(
        painter,
        vec![f.to(x0, 0.0), f.to(head, 0.0)],
        f,
        1.7,
        4.1,
        ink,
    );
    let tip = [f.to(x1, 0.0), f.to(head, 3.4), f.to(head, -3.4)];
    painter.add(Shape::convex_polygon(
        tip.to_vec(),
        ink,
        Stroke::new(f.width(2.2), HALO),
    ));
}

/// A burst: a sixteen-pointed star of outer radius `r`, in `fill`.
fn burst(painter: &Painter, f: &Frame, r: f32, fill: Color32) {
    // The sixteen directions at odd multiples of 11.25°, written out as `(cos, sin)`.
    const DIRS: [(f32, f32); 16] = [
        (0.980_785, 0.195_090),
        (0.831_470, 0.555_570),
        (0.555_570, 0.831_470),
        (0.195_090, 0.980_785),
        (-0.195_090, 0.980_785),
        (-0.555_570, 0.831_470),
        (-0.831_470, 0.555_570),
        (-0.980_785, 0.195_090),
        (-0.980_785, -0.195_090),
        (-0.831_470, -0.555_570),
        (-0.555_570, -0.831_470),
        (-0.195_090, -0.980_785),
        (0.195_090, -0.980_785),
        (0.555_570, -0.831_470),
        (0.831_470, -0.555_570),
        (0.980_785, -0.195_090),
    ];
    let points: Vec<Pos2> = DIRS
        .iter()
        .enumerate()
        .map(|(k, (c, s))| {
            let ring = if k % 2 == 0 { r } else { r * 0.45 };
            f.to(c * ring, s * ring)
        })
        .collect();
    star_fan(painter, f.at, points, fill, f.width(2.6));
}

/// A star-shaped polygon about `centre`, the dark outline under its fill (the fill covers the outline's inner half),
/// the fill a fan from the centre: `Shape::convex_polygon` would fill a star wrongly.
fn star_fan(painter: &Painter, centre: Pos2, ring: Vec<Pos2>, fill: Color32, outline: f32) {
    painter.add(Shape::closed_line(ring.clone(), Stroke::new(outline, HALO)));
    let mut mesh = egui::epaint::Mesh::default();
    let vertex = |pos| egui::epaint::Vertex {
        pos,
        uv: egui::epaint::WHITE_UV,
        color: fill,
    };
    mesh.vertices.push(vertex(centre));
    mesh.vertices.extend(ring.iter().map(|p| vertex(*p)));
    let n = ring.len() as u32;
    for k in 0..n {
        mesh.indices.extend([0, 1 + k, 1 + (k + 1) % n]);
    }
    painter.add(Shape::mesh(mesh));
}

/// The five-pointed start star.
fn star(painter: &Painter, f: &Frame, fill: Color32) {
    // Vertices at the tenth roots of unity from the top, outer at even, inner at odd.
    const DIRS: [(f32, f32); 10] = [
        (0.0, -1.0),
        (0.587_785, -0.809_017),
        (0.951_057, -0.309_017),
        (0.951_057, 0.309_017),
        (0.587_785, 0.809_017),
        (0.0, 1.0),
        (-0.587_785, 0.809_017),
        (-0.951_057, 0.309_017),
        (-0.951_057, -0.309_017),
        (-0.587_785, -0.809_017),
    ];
    let points: Vec<Pos2> = DIRS
        .iter()
        .enumerate()
        .map(|(k, (c, s))| {
            let r = if k % 2 == 0 { 7.4 } else { 3.1 };
            f.to(c * r, s * r)
        })
        .collect();
    star_fan(painter, f.at, points, fill, f.width(2.6));
}

/// The three outward directions of a triple icon: up, and the two 120° from it.
const THREE: [(f32, f32); 3] = [(0.0, -1.0), (0.866_025, 0.5), (-0.866_025, 0.5)];

fn hourglass(painter: &Painter, f: &Frame) {
    let top = vec![f.to(-5.0, -7.0), f.to(5.0, -7.0), f.to(0.0, 0.0)];
    let bottom = vec![f.to(-5.0, 7.0), f.to(5.0, 7.0), f.to(0.0, 0.0)];
    for half in [top, bottom] {
        painter.add(Shape::convex_polygon(
            half,
            Color32::TRANSPARENT,
            Stroke::new(f.width(4.2), HALO),
        ));
    }
    for half in [
        vec![f.to(-5.0, -7.0), f.to(5.0, -7.0), f.to(0.0, 0.0)],
        vec![f.to(-5.0, 7.0), f.to(5.0, 7.0), f.to(0.0, 0.0)],
    ] {
        painter.add(Shape::convex_polygon(
            half,
            Color32::TRANSPARENT,
            Stroke::new(f.width(1.6), SOFT),
        ));
    }
}

fn question(painter: &Painter, f: &Frame) {
    let at = f.to(0.0, 0.5);
    let font = FontId::proportional(15.0 * f.scale);
    for (dx, dy) in [(-1.5f32, 0.0f32), (1.5, 0.0), (0.0, -1.5), (0.0, 1.5)] {
        painter.text(
            at + vec2(dx, dy),
            Align2::CENTER_CENTER,
            "?",
            font.clone(),
            HALO,
        );
    }
    painter.text(at, Align2::CENTER_CENTER, "?", font, SOFT);
}

fn icon(painter: &Painter, f: &Frame, ending: Ending, tint: Color32) {
    match ending {
        Ending::Escape(body) => {
            disc(
                painter,
                f,
                -7.0,
                0.0,
                5.0,
                tint_or(BODY[usize::from(body).min(2)], tint),
            );
            arrow(painter, f, -1.0, 15.0, INK);
        }
        Ending::Collision(pair) => {
            arrow(painter, f, -19.0, -9.0, INK);
            arrow(painter, f, 19.0, 9.0, INK);
            burst(
                painter,
                f,
                7.5,
                tint_or(PAIR[usize::from(pair).min(2)], tint),
            );
        }
        Ending::Triple => {
            for (c, s) in THREE {
                let to = Frame {
                    at: f.at,
                    dir: vec2(c, s),
                    scale: f.scale,
                };
                arrow(painter, &to, 19.0, 9.0, INK);
            }
            burst(painter, f, 7.5, tint_or(TRIPLE, tint));
        }
        Ending::Ejection => {
            for (c, s) in THREE {
                let out = Frame {
                    at: f.at,
                    dir: vec2(c, s),
                    scale: f.scale,
                };
                disc(painter, &out, 5.5, 0.0, 3.8, tint_or(EJECTION, tint));
                arrow(painter, &out, 10.0, 20.0, INK);
            }
        }
        Ending::Horizon => hourglass(painter, f),
        Ending::Incomplete => question(painter, f),
    }
}

/// `colour` with the alpha of `tint`: a pinned icon is faint.
fn tint_or(colour: Color32, tint: Color32) -> Color32 {
    Color32::from_rgba_unmultiplied(colour.r(), colour.g(), colour.b(), tint.a())
}

/// A ring marking where the line leaves the chart (dotted) or comes back (a centre dot).
fn ring(painter: &Painter, at: Pos2, leaves: bool, scale: f32) {
    painter.circle_stroke(at, 5.5 * scale, Stroke::new(3.4 * scale, HALO));
    if leaves {
        for shape in Shape::dashed_line(
            &ring_points(at, 5.5 * scale),
            Stroke::new(1.4 * scale, SOFT),
            2.0 * scale,
            2.0 * scale,
        ) {
            painter.add(shape);
        }
    } else {
        painter.circle_stroke(at, 5.5 * scale, Stroke::new(1.4 * scale, SOFT));
        painter.circle(at, 1.8 * scale, SOFT, Stroke::new(1.4 * scale, HALO));
    }
}

/// The ring of radius `r` as a closed polyline of twelve segments, for dashing.
fn ring_points(at: Pos2, r: f32) -> Vec<Pos2> {
    const DIRS: [(f32, f32); 13] = [
        (1.0, 0.0),
        (0.866_025, 0.5),
        (0.5, 0.866_025),
        (0.0, 1.0),
        (-0.5, 0.866_025),
        (-0.866_025, 0.5),
        (-1.0, 0.0),
        (-0.866_025, -0.5),
        (-0.5, -0.866_025),
        (0.0, -1.0),
        (0.5, -0.866_025),
        (0.866_025, -0.5),
        (1.0, 0.0),
    ];
    DIRS.iter().map(|(c, s)| at + vec2(c * r, s * r)).collect()
}

/// The icon point `p` pinned into `figure`, and whether it had to move.
fn pinned(figure: Rect, p: Pos2) -> (Pos2, bool) {
    let inset = figure.shrink(10.0);
    let q = pos2(
        p.x.clamp(inset.min.x, inset.max.x),
        p.y.clamp(inset.min.y, inset.max.y),
    );
    (q, q != p)
}

fn colour([r, g, b]: Srgb8, opacity: f64) -> Color32 {
    Color32::from_rgba_unmultiplied(r, g, b, (opacity.clamp(0.0, 1.0) * 255.0).round() as u8)
}

fn ink(paint: Paint) -> Color32 {
    colour(paint.colour, paint.opacity)
}

fn pos(p: Pt) -> Pos2 {
    pos2(p[0] as f32, p[1] as f32)
}

fn stroke(points: &[Pt], width: f64, paint: Paint) -> Shape {
    Shape::line(
        points.iter().copied().map(pos).collect(),
        Stroke::new(width as f32, ink(paint)),
    )
}

/// Draws `marks` in order.
pub fn paint(painter: &Painter, marks: &[Mark]) {
    let edge = |outline: &Option<(f64, Paint)>| {
        outline.map_or(Stroke::NONE, |(w, p)| Stroke::new(w as f32, ink(p)))
    };
    for mark in marks {
        match mark {
            Mark::Line {
                points,
                width,
                paint,
            } => {
                painter.add(stroke(points, *width, *paint));
            }
            Mark::Disc {
                centre,
                radius,
                fill,
                outline,
            } => {
                painter.circle(pos(*centre), *radius as f32, ink(*fill), edge(outline));
            }
            Mark::Polygon {
                points,
                fill,
                outline,
            } => {
                painter.add(Shape::convex_polygon(
                    points.iter().copied().map(pos).collect(),
                    ink(*fill),
                    edge(outline),
                ));
            }
            Mark::Text {
                at,
                text,
                size,
                colour: c,
                halo,
            } => label(
                painter,
                pos(*at),
                text,
                *size as f32,
                colour(*c, 1.0),
                halo.map(|(c, w)| (colour(c, 1.0), w as f32)),
            ),
        }
    }
}

fn clip_of(rect: Rect) -> [f64; 4] {
    [rect.min.x, rect.min.y, rect.max.x, rect.max.y].map(f64::from)
}

/// Draws the trace `path` over the figure, clipped to `figure`, `field` the rect of the field's `[0, 1]²`, its line in
/// the style `library` holds for it. `playhead` is the time the head stands at while the trace is being played; none
/// draws the whole trace.
pub fn draw(
    ctx: &egui::Context,
    (figure, field): (Rect, Rect),
    path: &HoverPath,
    style: &TraceStyle,
    library: &Library,
    playhead: Option<f64>,
) {
    let Some(line) = library.resolve(&style.trace.line) else {
        return;
    };
    let painter = ctx
        .layer_painter(LayerId::new(Order::Foreground, Id::new("hover trace")))
        .with_clip_rect(figure);
    let (kept, again) = kept(
        ctx,
        Drawn {
            rects: (figure, field),
            path: path.clone(),
            trace: style.trace.clone(),
            line,
            playhead,
            pixels_per_point: ctx.pixels_per_point(),
        },
    );
    let drawn = &kept.marks;
    let mut rest = &drawn.marks[..];
    if again {
        let (mesh, count) = kept.strokes(ctx);
        painter.add(Shape::mesh(mesh.clone()));
        rest = &rest[*count..];
    }
    paint(&painter, rest);
    icons(&painter, figure, drawn, path.ending, style);
    paint(&painter, &drawn.head);
}

/// What a trace is drawn from: two frames with the same draw the same.
#[derive(Clone, Debug, PartialEq)]
struct Drawn {
    rects: (Rect, Rect),
    path: HoverPath,
    trace: Trace,
    line: LineStyle,
    playhead: Option<f64>,
    pixels_per_point: f32,
}

/// A trace drawn, kept while the next frame draws it again: a run to a far horizon is thousands of points, too many to
/// stroke anew each frame.
struct Kept {
    of: Drawn,
    marks: trace::TraceDrawing,
    /// The strokes `marks` begins with, tessellated once a second frame asks for them, so a trace being played is not
    /// tessellated twice. Don't keep the texts so: egui moves its glyphs about its atlas.
    strokes: OnceLock<(Arc<Mesh>, usize)>,
    /// The pass it was last drawn in.
    pass: AtomicU64,
}

impl Kept {
    /// The strokes as one mesh, and how many marks they are.
    fn strokes(&self, ctx: &egui::Context) -> &(Arc<Mesh>, usize) {
        self.strokes.get_or_init(|| {
            let options = ctx.options(|o| o.tessellation_options);
            let mut tessellator =
                epaint::Tessellator::new(self.of.pixels_per_point, options, [1; 2], Vec::new());
            tessellator.set_clip_rect(self.of.rects.0);
            let mut mesh = Mesh::default();
            let mut count = 0;
            for mark in &self.marks.marks {
                let Mark::Line {
                    points,
                    width,
                    paint,
                } = mark
                else {
                    break;
                };
                tessellator.tessellate_shape(stroke(points, *width, *paint), &mut mesh);
                count += 1;
            }
            (Arc::new(mesh), count)
        })
    }
}

/// The trace of `of` as it was drawn last frame, or drawn now; and whether it was.
fn kept(ctx: &egui::Context, of: Drawn) -> (Arc<Kept>, bool) {
    let id = Id::new("traces drawn");
    let pass = ctx.cumulative_pass_nr();
    let mut all: Vec<Arc<Kept>> = ctx.data(|d| d.get_temp(id)).unwrap_or_default();
    all.retain(|k| k.pass.load(Ordering::Relaxed) + 1 >= pass);
    if let Some(found) = all.iter().find(|k| k.of == of).cloned() {
        found.pass.store(pass, Ordering::Relaxed);
        ctx.data_mut(|d| d.insert_temp(id, all));
        return (found, true);
    }
    let (figure, field) = of.rects;
    let points: Vec<Option<Pt>> = of
        .path
        .points
        .iter()
        .map(|p| {
            p.map(|[s, t]| {
                let at = figure_pos(field, s, t);
                [f64::from(at.x), f64::from(at.y)]
            })
        })
        .collect();
    let fades: Vec<f64> = of.path.ink.iter().copied().map(f64::from).collect();
    let marks = trace::draw(
        &of.trace,
        &of.line,
        &Path {
            points: &points,
            ink: &fades,
            marks: &of.path.marks,
            complete: of.path.complete,
        },
        clip_of(figure),
        of.playhead,
        Site::Figure,
    );
    let made = Arc::new(Kept {
        of,
        marks,
        strokes: OnceLock::new(),
        pass: AtomicU64::new(pass),
    });
    all.push(made.clone());
    ctx.data_mut(|d| d.insert_temp(id, all));
    (made, false)
}

/// The icons of a drawn trace: the rings at its breaks, the start star and how the run ended.
fn icons(
    painter: &Painter,
    figure: Rect,
    drawn: &trace::TraceDrawing,
    ending: Option<Ending>,
    style: &TraceStyle,
) {
    for run in &drawn.runs {
        if let (Some(first), false) = (run.points.first(), run.from_start) {
            ring(painter, pos(*first), false, 1.0);
        }
        if let (Some(last), false) = (run.points.last(), run.to_end) {
            ring(painter, pos(*last), true, 1.0);
        }
    }
    let scale = style.icon_size;
    if let Some(first) = drawn.runs.first().filter(|r| r.from_start) {
        let (at, off) = pin_or_not(figure, style, pos(first.points[0]));
        let tint = colour(drawn.start_colour, if off { 0.55 } else { 1.0 });
        let dir = vec2(1.0, 0.0);
        star(painter, &Frame { at, dir, scale }, tint);
    }
    if style.end_icon && drawn.finished {
        if let (Some(last), Some(ending)) = (drawn.runs.last(), ending) {
            let end = pos(*last.points.last().unwrap_or(&[0.0; 2]));
            // The direction it arrives in: from the point 10 points back along the line.
            let back = last
                .points
                .iter()
                .rev()
                .map(|p| pos(*p))
                .find(|p| (*p - end).length() >= 10.0)
                .unwrap_or(end);
            let dir = toward(back, end).unwrap_or(vec2(1.0, 0.0));
            let (at, off) = pin_or_not(figure, style, end);
            let tint = Color32::from_white_alpha(if off { 140 } else { 255 });
            icon(painter, &Frame { at, dir, scale }, ending, tint);
        }
    }
}

/// How an orbit view draws a trajectory: the trace it belongs to and the library its style is in.
#[derive(Clone, Copy)]
pub struct Look<'a> {
    /// The trace: the same value the figure draws.
    pub trace: &'a Trace,
    /// The style library.
    pub library: &'a Library,
}

/// The orbit views' widths, as a share of the figure's: their squares are a few hundred points across.
const ORBIT_SCALE: f64 = 0.55;

/// A trajectory projected into an orbit view.
#[derive(Clone, Copy)]
pub struct Projected<'a> {
    /// Its points; `None` breaks the line.
    pub points: &'a [Option<Pos2>],
    /// The view's own shading of each point, its opacity; a missing one is 1.
    pub shade: &'a [f64],
    /// Times and the indices of their points.
    pub marks: &'a [(f64, usize)],
}

impl Look<'_> {
    /// Draws the shape path in the trace's own line; in the colour and dash of `other` for a second run of the same
    /// trajectory.
    pub fn shape(&self, painter: &Painter, path: &Projected<'_>, other: Option<(Color32, Dash)>) {
        let Some(mut style) = self.library.resolve(&self.trace.line) else {
            return;
        };
        let mut trace = self.trace.clone();
        if let Some((c, dash)) = other {
            style.stroke.colour = [c.r(), c.g(), c.b()];
            style.dash = dash;
            trace.look.colouring = Colouring::Fixed;
        }
        orbit(painter, &trace, &style, path, ORBIT_SCALE);
    }

    /// Draws a body's path in the given colour, opacity and width, with no outline: three run together in one square.
    pub fn body(
        &self,
        painter: &Painter,
        path: &Projected<'_>,
        (c, opacity, width): (Color32, f64, f64),
        dash: Dash,
    ) {
        let Some(mut style) = self.library.resolve(&self.trace.line) else {
            return;
        };
        style.stroke.colour = [c.r(), c.g(), c.b()];
        style.stroke.opacity = opacity;
        style.stroke.width = width;
        style.outline = None;
        style.dash = dash;
        let mut trace = self.trace.clone();
        trace.look.colouring = Colouring::Fixed;
        orbit(painter, &trace, &style, path, 1.0);
    }
}

/// Draws `path` as `trace` in an orbit view: the line alone, by the line system's renderer.
fn orbit(painter: &Painter, trace: &Trace, style: &LineStyle, path: &Projected<'_>, scale: f64) {
    let points: Vec<Option<Pt>> = path
        .points
        .iter()
        .map(|p| p.map(|p| [f64::from(p.x), f64::from(p.y)]))
        .collect();
    let drawn = trace::draw(
        trace,
        style,
        &Path {
            points: &points,
            ink: path.shade,
            marks: path.marks,
            complete: true,
        },
        clip_of(painter.clip_rect()),
        None,
        Site::Orbit { scale },
    );
    paint(painter, &drawn.marks);
}

fn pin_or_not(figure: Rect, style: &TraceStyle, p: Pos2) -> (Pos2, bool) {
    if style.pin_icons {
        pinned(figure, p)
    } else {
        (p, false)
    }
}

/// `text` with its lower left corner at `at`: small monospace over its halo, drawn eight times round.
fn label(
    painter: &Painter,
    at: Pos2,
    text: &str,
    size: f32,
    ink: Color32,
    halo: Option<(Color32, f32)>,
) {
    let font = FontId::monospace(size);
    if let Some((halo, w)) = halo {
        let d = w * 0.733;
        for (dx, dy) in [
            (-w, 0.0f32),
            (w, 0.0),
            (0.0, -w),
            (0.0, w),
            (-d, -d),
            (d, -d),
            (-d, d),
            (d, d),
        ] {
            painter.text(
                at + vec2(dx, dy),
                Align2::LEFT_BOTTOM,
                text,
                font.clone(),
                halo,
            );
        }
    }
    painter.text(at, Align2::LEFT_BOTTOM, text, font, ink);
}
