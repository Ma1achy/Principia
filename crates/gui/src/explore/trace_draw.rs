//! The hover trace as the figure draws it: a smooth stroke over a dark outline, the time ticks and their labels, the
//! direction arrows, the start star and the icon of how the run ended. One place for everything drawn of a trace, so it
//! moves onto the line engine in one step.
//!
//! What is drawn, and its look, is the proof of concept's (`docs/gui/reference/trace/trace_markers.html`): the same
//! shapes, sizes, inks and defaults ([`TraceStyle::default`], pinned in the tests to that table). Its page chrome is not
//! copied. Geometry runs in screen points; the figure's clip keeps the line to the figure, and an icon whose point is
//! past the figure's edge is pinned to it, faint.
//!
//! No trigonometry: a direction is a unit vector, a rotation is its components, and the star's vertices are the
//! tenth roots of unity written out.

use eframe::egui::{
    self, pos2, vec2, Align2, Color32, FontId, Id, LayerId, Order, Painter, Pos2, Rect, Shape,
    Stroke, Vec2,
};

use super::hover_label::figure_pos;
use crate::side::{Ending, HoverPath};

/// The dark the outlines and halos are drawn in.
const HALO: Color32 = Color32::from_rgb(0x0b, 0x0b, 0x0e);

/// The light ink of icons.
const INK: Color32 = Color32::from_rgb(0xf5, 0xf4, 0xf0);

/// The dimmer light of icons' strokes.
const SOFT: Color32 = Color32::from_rgb(0xd6, 0xd3, 0xcb);

/// The escaping body's colour, bodies 1, 2, 3.
const BODY: [Color32; 3] = [
    Color32::from_rgb(0xf0, 0xde, 0x32),
    Color32::from_rgb(0xe0, 0x34, 0xc6),
    Color32::from_rgb(0x30, 0xc8, 0xdc),
];

/// The colliding pair's colour, 1–2, 1–3, 2–3.
const PAIR: [Color32; 3] = [
    Color32::from_rgb(0xde, 0x2d, 0x2d),
    Color32::from_rgb(0x2e, 0xbc, 0x4e),
    Color32::from_rgb(0x34, 0x62, 0xe0),
];

/// A triple collision's colour.
const TRIPLE: Color32 = Color32::from_rgb(0xf2, 0x96, 0x20);

/// A triple ejection's colour.
const EJECTION: Color32 = Color32::from_rgb(0x61, 0x15, 0x97);

/// How far along the line, in points, the direction at a place is read from, on each side.
const TANGENT_REACH: f32 = 6.0;

/// The shape of a direction arrow.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArrowShape {
    /// No arrows.
    Off,
    /// A filled triangle.
    Filled,
    /// An open chevron.
    Chevron,
    /// A half barb.
    Barb,
    /// A triangle with a notch in its tail.
    Notched,
    /// A dot.
    Dot,
}

/// What colours the line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Colouring {
    /// One colour, [`TraceStyle::colour`].
    Fixed,
    /// The colour ramp along the time of the run.
    Time,
}

/// The colour ramps of the proof of concept, each as its stops.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ramp {
    Sunset,
    Viridis,
    Magma,
    Ice,
    Ember,
    Aurora,
    Mono,
}

impl Ramp {
    /// Every ramp, in the proof of concept's order of listing.
    pub const ALL: [Ramp; 7] = [
        Ramp::Sunset,
        Ramp::Viridis,
        Ramp::Magma,
        Ramp::Ice,
        Ramp::Ember,
        Ramp::Aurora,
        Ramp::Mono,
    ];

    /// The ramp's name as listed.
    pub fn name(self) -> &'static str {
        match self {
            Ramp::Sunset => "Sunset",
            Ramp::Viridis => "Viridis",
            Ramp::Magma => "Magma",
            Ramp::Ice => "Ice",
            Ramp::Ember => "Ember",
            Ramp::Aurora => "Aurora",
            Ramp::Mono => "Mono",
        }
    }

    fn stops(self) -> &'static [[u8; 3]] {
        match self {
            Ramp::Sunset => &[
                [0xff, 0xf2, 0x7a],
                [0xff, 0x8a, 0x5b],
                [0xe0, 0x45, 0x7b],
                [0x7a, 0x4c, 0xff],
                [0x3b, 0xc7, 0xff],
            ],
            Ramp::Viridis => &[
                [0x44, 0x01, 0x54],
                [0x3b, 0x52, 0x8b],
                [0x21, 0x91, 0x8c],
                [0x5e, 0xc9, 0x62],
                [0xfd, 0xe7, 0x25],
            ],
            Ramp::Magma => &[
                [0x3b, 0x0f, 0x70],
                [0x8c, 0x29, 0x81],
                [0xde, 0x49, 0x68],
                [0xfe, 0x9f, 0x6d],
                [0xfc, 0xfd, 0xbf],
            ],
            Ramp::Ice => &[
                [0xf2, 0xfb, 0xff],
                [0x9e, 0xdc, 0xff],
                [0x4a, 0x9b, 0xff],
                [0x5b, 0x3b, 0xff],
            ],
            Ramp::Ember => &[
                [0xff, 0xf4, 0xd6],
                [0xff, 0xc1, 0x5a],
                [0xff, 0x6a, 0x2b],
                [0xb3, 0x12, 0x2e],
            ],
            Ramp::Aurora => &[
                [0xb7, 0xf2, 0x8a],
                [0x3b, 0xd6, 0xb0],
                [0x3b, 0x8b, 0xff],
                [0xc9, 0x4b, 0xff],
            ],
            Ramp::Mono => &[[0xff, 0xff, 0xff], [0x6a, 0x6d, 0x74]],
        }
    }

    /// The colour at `f` of the way along the ramp, `f` held to `[0, 1]`, rounded per channel.
    pub fn at(self, reverse: bool, f: f64) -> [u8; 3] {
        let stops = self.stops();
        let n = stops.len();
        let f = if reverse { 1.0 - f } else { f };
        let x = f.clamp(0.0, 1.0) * (n - 1) as f64;
        let i = (x.floor() as usize).min(n - 2);
        let u = x - i as f64;
        let mut out = [0u8; 3];
        for k in 0..3 {
            let (a, b) = (stops[i][k] as f64, stops[i + 1][k] as f64);
            out[k] = (a + (b - a) * u).round() as u8;
        }
        out
    }
}

/// How the direction arrows are spaced.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ArrowSpacing {
    /// Every `value × 6` points of path.
    Path,
    /// Every `value / 10` time units.
    Time,
    /// `⌈value / 5⌉` along the trace.
    Count,
}

/// What moves the trace's head.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Animation {
    /// The whole trace, always.
    Static,
    /// The trace up to the Trajectory panel's playhead while it plays.
    Playhead,
}

/// What the trace is drawn with. Every value starts at the proof of concept's own.
#[derive(Clone, Debug, PartialEq)]
pub struct TraceStyle {
    /// The line's colour.
    pub colour: [u8; 3],
    /// The line's width, in points.
    pub width: f32,
    /// How much wider than the line its dark outline is.
    pub outline: f32,
    /// Whether the line fades off the slice.
    pub fade: bool,
    /// The least the line's opacity falls to.
    pub fade_floor: f32,
    /// A time tick every this many time units; none draws none.
    pub tick_every: Option<f64>,
    /// Whether each tick is labelled.
    pub tick_labels: bool,
    /// The direction arrows' shape.
    pub arrow_shape: ArrowShape,
    /// The direction arrows' size, in points.
    pub arrow_size: f32,
    /// How arrows are spaced.
    pub arrow_spacing: ArrowSpacing,
    /// The spacing's value, `1..=100`.
    pub arrow_value: f32,
    /// Whether a long visible stretch with no arrow gets one by path length, over the spacing (not the proof of
    /// concept's: a fast stretch crosses the figure between two time steps).
    pub arrow_fill: bool,
    /// What colours the line.
    pub colouring: Colouring,
    /// The ramp, for colour by time.
    pub ramp: Ramp,
    /// Whether the ramp runs backwards.
    pub ramp_reverse: bool,
    /// What moves the head.
    pub animation: Animation,
    /// Whether the head is marked and labelled with its time, while animated.
    pub head_marker: bool,
    /// Whether, while animated, only the last `tail_dt` of the trace is drawn.
    pub tail: bool,
    /// The tail's length, in time units.
    pub tail_dt: f64,
    /// Whether, while animated, the rest of the trace is drawn faintly.
    pub ghost: bool,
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
            colour: [0xff, 0xf2, 0x7a],
            width: 2.2,
            outline: 2.2,
            fade: true,
            fade_floor: 0.18,
            tick_every: Some(2.0),
            tick_labels: true,
            arrow_shape: ArrowShape::Filled,
            arrow_size: 8.0,
            arrow_spacing: ArrowSpacing::Time,
            arrow_value: 10.0,
            arrow_fill: true,
            colouring: Colouring::Fixed,
            ramp: Ramp::Sunset,
            ramp_reverse: false,
            animation: Animation::Playhead,
            head_marker: true,
            tail: false,
            tail_dt: 3.0,
            ghost: false,
            icon_size: 1.4,
            end_icon: true,
            pin_icons: true,
        }
    }
}

impl TraceStyle {
    /// The opacity of a point of ink `ink`, quantised to twentieths so runs of equal opacity are one stroke.
    fn alpha(&self, ink: f32) -> f32 {
        if self.fade {
            (ink.max(self.fade_floor) * 20.0).round() / 20.0
        } else {
            1.0
        }
    }
}

/// The unit vector from `a` to `b`, or none where they are one point.
fn toward(a: Pos2, b: Pos2) -> Option<Vec2> {
    let d = b - a;
    (d.length() > 1e-3).then(|| d.normalized())
}

/// The direction of the line at point `i` of the run `run` (screen points): from the point `TANGENT_REACH` back along
/// the line to the one as far ahead.
fn tangent(run: &[Pos2], i: usize) -> Option<Vec2> {
    let reach = |step: isize| {
        let mut at = i as isize;
        let mut walked = 0.0;
        loop {
            let next = at + step;
            if next < 0 || next >= run.len() as isize {
                return run[at as usize];
            }
            walked += (run[next as usize] - run[at as usize]).length();
            at = next;
            if walked >= TANGENT_REACH {
                return run[at as usize];
            }
        }
    };
    toward(reach(-1), reach(1))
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

/// The runs of `points`: each stretch with a value, as the indices it covers.
pub fn runs(points: &[Option<Pos2>]) -> Vec<std::ops::Range<usize>> {
    let mut out = Vec::new();
    let mut from = None;
    for (i, p) in points.iter().enumerate() {
        match (p, from) {
            (Some(_), None) => from = Some(i),
            (None, Some(start)) => {
                out.push(start..i);
                from = None;
            }
            _ => {}
        }
    }
    if let Some(start) = from {
        out.push(start..points.len());
    }
    out
}

/// The longest stretch of visible line, in points, left without an arrow: past it, one is added by path length, since
/// a fast stretch of an orbit crosses the figure between two whole time steps and would otherwise show no direction.
pub const ARROW_FILL: f32 = 160.0;

/// The extra arrows: for each run, the points inside `figure` where `reach` of line has passed since the last arrow in
/// `placed` (indices into `points`), or since the line came into view.
pub fn fill_arrows(
    points: &[Option<Pos2>],
    spans: &[std::ops::Range<usize>],
    figure: Rect,
    placed: &[usize],
    reach: f32,
) -> Vec<usize> {
    let mut out = Vec::new();
    for run in spans {
        let mut since = 0.0;
        let mut last: Option<Pos2> = None;
        for i in run.clone() {
            let Some(p) = points[i] else { continue };
            if !figure.contains(p) {
                last = None;
                continue;
            }
            if let Some(q) = last {
                since += (p - q).length();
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

/// The time of each point of the line, by its place between the sync boundaries in `marks`.
fn point_times(len: usize, marks: &[(f64, usize)]) -> Vec<f64> {
    let mut t = vec![0.0; len];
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
    if let Some(&(tl, il)) = marks.last() {
        for slot in t.iter_mut().skip(il + 1) {
            *slot = tl;
        }
    }
    t
}

/// The last index whose time is at most `t`.
fn last_index(times: &[f64], t: f64) -> usize {
    times.partition_point(|&x| x <= t).saturating_sub(1)
}

/// Draws the hover trace `path` over the figure, clipped to `figure`, `field` the rect of the field's `[0, 1]²`.
/// `playhead` is the time the head stands at while the trace is being played; none draws the whole trace.
pub fn draw(
    ctx: &egui::Context,
    figure: Rect,
    field: Rect,
    path: &HoverPath,
    style: &TraceStyle,
    playhead: Option<f64>,
) {
    let painter = ctx
        .layer_painter(LayerId::new(Order::Foreground, Id::new("hover trace")))
        .with_clip_rect(figure);
    let points: Vec<Option<Pos2>> = path
        .points
        .iter()
        .map(|p| p.map(|[s, t]| figure_pos(field, s, t)))
        .collect();
    if points.is_empty() {
        return;
    }
    let faint = if path.complete { 1.0 } else { 0.6 };
    let spans = runs(&points);
    let times = point_times(points.len(), &path.marks);
    let t_end = path.marks.last().map_or(0.0, |m| m.0);
    let animated = playhead.is_some() && style.animation == Animation::Playhead;
    let head = match playhead {
        Some(t) if animated => t.min(t_end),
        _ => t_end,
    };
    let tail_on = animated && style.tail;
    let t0 = if tail_on { head - style.tail_dt } else { 0.0 };
    let i_head = last_index(&times, head);
    let i_t0 = if t0 > 0.0 { last_index(&times, t0) } else { 0 };
    let colour_at = |i: usize| -> [u8; 3] {
        match style.colouring {
            Colouring::Fixed => style.colour,
            Colouring::Time => {
                // Quantised to 1/64 of the ramp, so a gradient is a few dozen strokes, not one per point.
                let f = if t_end > 0.0 { times[i] / t_end } else { 0.0 };
                style.ramp.at(style.ramp_reverse, (f * 64.0).round() / 64.0)
            }
        }
    };

    // The line: every outline first, then every stroke, each stretch of equal opacity and colour one polyline.
    let stroke = |from: usize, to: usize, scale: f32| {
        for pass in [false, true] {
            for run in &spans {
                let mut i = run.start.max(from);
                let end = (run.end - 1).min(to);
                while i < end {
                    let key = |k: usize| {
                        (
                            style.alpha(path.ink.get(k).copied().unwrap_or(1.0) * scale) * faint,
                            colour_at(k),
                        )
                    };
                    let (alpha, colour) = key(i);
                    let mut j = i + 1;
                    while j < end && key(j) == (alpha, colour) {
                        j += 1;
                    }
                    let line: Vec<Pos2> = points[i..=j].iter().flatten().copied().collect();
                    let [r, g, b] = colour;
                    if pass {
                        painter.add(Shape::line(
                            line,
                            Stroke::new(
                                style.width,
                                Color32::from_rgba_unmultiplied(
                                    r,
                                    g,
                                    b,
                                    (alpha * 255.0).round() as u8,
                                ),
                            ),
                        ));
                    } else {
                        painter.add(Shape::line(
                            line,
                            Stroke::new(
                                style.width + style.outline,
                                Color32::from_rgba_unmultiplied(
                                    0x0b,
                                    0x0b,
                                    0x0e,
                                    ((alpha * 0.9).min(1.0) * 255.0).round() as u8,
                                ),
                            ),
                        ));
                    }
                    i = j;
                }
            }
        }
    };
    if animated && style.ghost {
        stroke(0, points.len() - 1, 0.22);
    }
    stroke(i_t0, i_head, 1.0);

    let run_of = |i: usize| spans.iter().find(|r| r.contains(&i));
    let screen = |i: usize| points.get(i).copied().flatten();
    let first_shown = if tail_on && !style.ghost { t0 } else { 0.0 };

    // Time ticks.
    if let Some(every) = style.tick_every.filter(|e| *e > 0.0) {
        let mut k = every;
        while k <= head.min(t_end) + 1e-9 {
            let t = k;
            k += every;
            if t < first_shown {
                continue;
            }
            let i = last_index(&times, t);
            let Some(at) = screen(i) else {
                continue;
            };
            if !figure.expand(8.0).contains(at) {
                continue;
            }
            let [r, g, b] = colour_at(i);
            painter.circle(at, 2.6, Color32::from_rgb(r, g, b), Stroke::new(1.5, HALO));
            let at_head = animated && style.head_marker && (t - head).abs() < 0.35;
            if style.tick_labels && !at_head {
                label(&painter, at + vec2(6.0, -6.0), &format!("{t}"), 10.0);
            }
        }
    }

    // Direction arrows.
    if style.arrow_shape != ArrowShape::Off && i_head > i_t0 {
        let value = (style.arrow_value as f64).max(1.0);
        let mut at_points: Vec<usize> = Vec::new();
        match style.arrow_spacing {
            ArrowSpacing::Time => {
                let step = value / 10.0;
                let mut t = step;
                while t < times[i_head] {
                    if t >= times[i_t0] {
                        at_points.push(last_index(&times, t));
                    }
                    t += step;
                }
            }
            ArrowSpacing::Count => {
                let n = (value / 5.0).ceil() as usize;
                for k in 1..=n {
                    let t = times[i_t0] + (times[i_head] - times[i_t0]) * k as f64 / (n + 1) as f64;
                    at_points.push(last_index(&times, t));
                }
            }
            ArrowSpacing::Path => {
                let step = value as f32 * 6.0;
                let mut acc = 0.0;
                for i in i_t0..i_head {
                    if let (Some(a), Some(b), true) = (
                        screen(i),
                        screen(i + 1),
                        run_of(i).is_some_and(|r| r.contains(&(i + 1))),
                    ) {
                        acc += (b - a).length();
                        if acc >= step {
                            at_points.push(i);
                            acc = 0.0;
                        }
                    }
                }
            }
        }
        if style.arrow_fill && style.arrow_spacing == ArrowSpacing::Time {
            let timed = at_points.clone();
            at_points.extend(fill_arrows(&points, &spans, figure, &timed, ARROW_FILL));
        }
        for i in at_points {
            let (Some(at), Some(run)) = (screen(i), run_of(i)) else {
                continue;
            };
            if !figure.expand(8.0).contains(at) {
                continue;
            }
            let line: Vec<Pos2> = points[run.clone()].iter().flatten().copied().collect();
            let Some(dir) = tangent(&line, i - run.start) else {
                continue;
            };
            let alpha = style.alpha(path.ink.get(i).copied().unwrap_or(1.0)) * faint;
            let [r, g, b] = colour_at(i);
            let ink = Color32::from_rgba_unmultiplied(r, g, b, (alpha * 255.0).round() as u8);
            arrow_head(&painter, style, at, dir, ink);
        }
    }

    // Where the line leaves the chart and where it comes back.
    for run in &spans {
        if run.start > 0 {
            if let Some(at) = screen(run.start) {
                ring(&painter, at, false, 1.0);
            }
        }
        if run.end < points.len() {
            if let Some(at) = screen(run.end - 1) {
                ring(&painter, at, true, 1.0);
            }
        }
    }

    // The start, and how the run ended.
    let scale = style.icon_size;
    if let Some(first) = spans.first().filter(|r| r.start == 0) {
        let line: Vec<Pos2> = points[first.clone()].iter().flatten().copied().collect();
        let dir = vec2(1.0, 0.0);
        let (at, off) = pin_or_not(figure, style, line[0]);
        let alpha: f32 = if off { 0.55 } else { 1.0 };
        let [r, g, b] = colour_at(0);
        let tint = Color32::from_rgba_unmultiplied(r, g, b, (alpha * 255.0).round() as u8);
        star(&painter, &Frame { at, dir, scale }, tint);
    }
    if style.end_icon && head >= t_end - 1e-12 {
        if let (Some(last), Some(ending)) = (spans.last(), path.ending) {
            let line: Vec<Pos2> = points[last.clone()].iter().flatten().copied().collect();
            let end = *line.last().unwrap_or(&Pos2::ZERO);
            // The direction it arrives in: from the point 10 points back along the line.
            let back = line
                .iter()
                .rev()
                .find(|p| (**p - end).length() >= 10.0)
                .copied()
                .unwrap_or(end);
            let dir = toward(back, end).unwrap_or(vec2(1.0, 0.0));
            let (at, off) = pin_or_not(figure, style, end);
            let tint = Color32::from_white_alpha(if off { 140 } else { 255 });
            icon(&painter, &Frame { at, dir, scale }, ending, tint);
        }
    }

    // The head, while the trace plays: a white disc on the line, labelled with its time.
    if animated && style.head_marker && head < t_end - 1e-9 {
        if let Some(at) = screen(i_head) {
            painter.circle(at, 5.5, Color32::WHITE, Stroke::new(2.2, HALO));
            label(
                &painter,
                at + vec2(9.0, -9.0),
                &format!("t = {head:.2}"),
                11.0,
            );
        }
    }
}

fn pin_or_not(figure: Rect, style: &TraceStyle, p: Pos2) -> (Pos2, bool) {
    if style.pin_icons {
        pinned(figure, p)
    } else {
        (p, false)
    }
}

fn arrow_head(painter: &Painter, style: &TraceStyle, at: Pos2, dir: Vec2, ink: Color32) {
    let size = style.arrow_size;
    let f = Frame {
        at,
        dir,
        scale: 1.0,
    };
    let (l, w) = (size, size * 0.6);
    let outline = Stroke::new(1.4, HALO);
    match style.arrow_shape {
        ArrowShape::Off => {}
        ArrowShape::Filled => {
            painter.add(Shape::convex_polygon(
                vec![f.to(l * 0.6, 0.0), f.to(-l * 0.4, -w), f.to(-l * 0.4, w)],
                ink,
                outline,
            ));
        }
        ArrowShape::Notched => {
            painter.add(Shape::convex_polygon(
                vec![
                    f.to(l * 0.6, 0.0),
                    f.to(-l * 0.5, -w),
                    f.to(-l * 0.15, 0.0),
                    f.to(-l * 0.5, w),
                ],
                ink,
                outline,
            ));
        }
        ArrowShape::Barb => {
            painter.add(Shape::convex_polygon(
                vec![f.to(l * 0.6, 0.0), f.to(-l * 0.4, -w), f.to(-l * 0.25, 0.0)],
                ink,
                outline,
            ));
        }
        ArrowShape::Chevron => {
            let line = vec![f.to(-l * 0.4, -w), f.to(l * 0.5, 0.0), f.to(-l * 0.4, w)];
            painter.add(Shape::line(line.clone(), Stroke::new(4.2, HALO)));
            painter.add(Shape::line(line, Stroke::new(2.0, ink)));
        }
        ArrowShape::Dot => {
            painter.circle(at, size * 0.32, ink, outline);
        }
    }
}

/// `text` in the trace's label style: small monospace with a dark halo.
fn label(painter: &Painter, at: Pos2, text: &str, size: f32) {
    let font = FontId::monospace(size);
    for (dx, dy) in [
        (-1.5f32, 0.0f32),
        (1.5, 0.0),
        (0.0, -1.5),
        (0.0, 1.5),
        (-1.1, -1.1),
        (1.1, -1.1),
        (-1.1, 1.1),
        (1.1, 1.1),
    ] {
        painter.text(
            at + vec2(dx, dy),
            Align2::LEFT_BOTTOM,
            text,
            font.clone(),
            HALO,
        );
    }
    painter.text(at, Align2::LEFT_BOTTOM, text, font, INK);
}
