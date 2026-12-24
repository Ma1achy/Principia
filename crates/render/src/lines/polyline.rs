//! Polylines in screen space: arc length, dashes by arc length, and the tessellation of a stroke into triangles.
//!
//! The dash pattern is laid along the whole line's arc length and only then cut into pieces. Don't restart it per
//! segment: a polyline of many short segments then draws solid, because every segment ends inside its first dash.

use super::model::{Cap, Join};

/// A point in base px.
pub type Pt = [f64; 2];

/// A polyline: a list of vertices, closed when its last segment joins the last vertex to the first.
#[derive(Clone, Debug, PartialEq)]
pub struct Polyline {
    pub points: Vec<Pt>,
    pub closed: bool,
}

/// A polyline's vertices and their arc lengths, built once so many points and slices cost a search each, not a rebuild.
pub(super) struct Arc {
    v: Vec<Pt>,
    c: Vec<f64>,
}

impl Arc {
    pub(super) fn new(line: &Polyline) -> Self {
        Self {
            v: line.vertices(),
            c: line.cumulative(),
        }
    }

    fn at(&self, s: f64) -> (Pt, Pt) {
        let (v, c) = (&self.v, &self.c);
        if v.len() < 2 {
            return (v.first().copied().unwrap_or([0.0; 2]), [1.0, 0.0]);
        }
        let s = s.clamp(0.0, *c.last().unwrap());
        let i = c.partition_point(|&x| x <= s).clamp(1, v.len() - 1);
        let (a, b) = (v[i - 1], v[i]);
        let seg = sub(b, a);
        let l = len(seg);
        if l == 0.0 {
            return (a, [1.0, 0.0]);
        }
        let t = (s - c[i - 1]) / l;
        (
            [a[0] + seg[0] * t, a[1] + seg[1] * t],
            [seg[0] / l, seg[1] / l],
        )
    }

    pub(super) fn slice(&self, from: f64, to: f64) -> Vec<Pt> {
        let mut out = vec![self.at(from).0];
        let first = self.c.partition_point(|&s| s <= from);
        let last = self.c.partition_point(|&s| s < to);
        if first < last {
            out.extend_from_slice(&self.v[first..last]);
        }
        out.push(self.at(to).0);
        out
    }
}

/// An interval of arc length, `[from, to]`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Span {
    pub from: f64,
    pub to: f64,
}

/// Triangles: vertices and index triples.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mesh {
    pub vertices: Vec<Pt>,
    pub triangles: Vec<[u32; 3]>,
}

fn sub(a: Pt, b: Pt) -> Pt {
    [a[0] - b[0], a[1] - b[1]]
}

fn len(a: Pt) -> f64 {
    libm::hypot(a[0], a[1])
}

/// The part of the segment `a`..`b` inside the box `r`, an end inside it kept bit for bit; `None` where it misses.
fn clipped(a: Pt, b: Pt, r: [f64; 4]) -> Option<[Pt; 2]> {
    let d = sub(b, a);
    let (mut from, mut to) = (0.0_f64, 1.0_f64);
    for k in 0..2 {
        let (low, high) = (r[k] - a[k], r[k + 2] - a[k]);
        if d[k] == 0.0 {
            if low > 0.0 || high < 0.0 {
                return None;
            }
            continue;
        }
        let (p, q) = (low / d[k], high / d[k]);
        from = from.max(p.min(q));
        to = to.min(p.max(q));
    }
    // Written so that a point with no number is outside.
    if !(from < to) {
        return None;
    }
    let at = |s: f64| [a[0] + d[0] * s, a[1] + d[1] * s];
    Some([
        if from == 0.0 { a } else { at(from) },
        if to == 1.0 { b } else { at(to) },
    ])
}

impl Polyline {
    /// An open polyline through `points`.
    pub fn open(points: Vec<Pt>) -> Self {
        Self {
            points,
            closed: false,
        }
    }

    /// The polyline round the rectangle `[x0, y0, x1, y1]`, from its lower left.
    pub fn rect(r: [f64; 4]) -> Self {
        Self {
            points: vec![[r[0], r[1]], [r[2], r[1]], [r[2], r[3]], [r[0], r[3]]],
            closed: true,
        }
    }

    /// The parts of the line inside the box `[x0, y0, x1, y1]`, in order and open; the line itself where all of it is
    /// inside. A closed line whose start is inside comes back with its last part running into its first.
    pub fn within(self, r: [f64; 4]) -> Vec<Self> {
        let inside = |p: &Pt| r[0] <= p[0] && p[0] <= r[2] && r[1] <= p[1] && p[1] <= r[3];
        if self.points.iter().all(inside) {
            return vec![self];
        }
        let v = self.vertices();
        let mut parts: Vec<Vec<Pt>> = Vec::new();
        let mut running = false;
        for w in v.windows(2) {
            let Some([from, to]) = clipped(w[0], w[1], r) else {
                running = false;
                continue;
            };
            match parts.last_mut() {
                Some(part) if running && from == w[0] => part.push(to),
                _ => parts.push(vec![from, to]),
            }
            running = to == w[1];
        }
        if self.closed && running && parts.len() > 1 && parts[0][0] == v[0] {
            let first = parts.remove(0);
            let last = parts.last_mut().expect("two parts or more");
            last.extend_from_slice(&first[1..]);
        }
        parts.into_iter().map(Self::open).collect()
    }

    /// The vertices with the closing one repeated, so every segment is `v[i]..v[i + 1]`.
    pub fn vertices(&self) -> Vec<Pt> {
        let mut v = self.points.clone();
        if self.closed && v.len() > 1 {
            v.push(v[0]);
        }
        v
    }

    /// The arc length at each of [`Polyline::vertices`].
    pub fn cumulative(&self) -> Vec<f64> {
        let v = self.vertices();
        let mut out = Vec::with_capacity(v.len());
        let mut s = 0.0;
        for (i, p) in v.iter().enumerate() {
            if i > 0 {
                s += len(sub(*p, v[i - 1]));
            }
            out.push(s);
        }
        out
    }

    /// The whole arc length.
    pub fn length(&self) -> f64 {
        self.cumulative().last().copied().unwrap_or(0.0)
    }

    /// The point at arc length `s` and the unit tangent there; `s` is clamped to the line.
    pub fn at(&self, s: f64) -> (Pt, Pt) {
        Arc::new(self).at(s)
    }

    /// The vertices from arc length `from` to `to`, the ends interpolated.
    pub fn slice(&self, from: f64, to: f64) -> Vec<Pt> {
        Arc::new(self).slice(from, to)
    }

    /// The polyline with extra vertices so no segment is longer than `step`: where smart ink is read, a border of four
    /// vertices would otherwise get one ink per corner.
    pub fn resampled(&self, step: f64) -> Polyline {
        let v = self.vertices();
        let mut points = Vec::new();
        for w in v.windows(2) {
            let n = (len(sub(w[1], w[0])) / step).ceil().max(1.0) as usize;
            for k in 0..n {
                let t = k as f64 / n as f64;
                points.push([
                    w[0][0] + (w[1][0] - w[0][0]) * t,
                    w[0][1] + (w[1][1] - w[0][1]) * t,
                ]);
            }
        }
        if !self.closed {
            if let Some(last) = v.last() {
                points.push(*last);
            }
        }
        Polyline {
            points,
            closed: self.closed,
        }
    }
}

/// The spans of arc length `[0, length]` the pattern `on, off, on, off, …` draws, starting `phase` into the pattern.
/// An empty pattern is one solid span; a zero-length `on` is a zero-length span (a dot, drawn with round caps).
pub fn dash_spans(length: f64, pattern: &[f64], phase: f64) -> Vec<Span> {
    let period: f64 = pattern.iter().sum();
    if pattern.is_empty() || period <= 0.0 {
        return vec![Span {
            from: 0.0,
            to: length,
        }];
    }
    let mut spans = Vec::new();
    // Start in the pattern at `phase`, then walk the pattern's pieces across the whole line.
    let mut offset = phase.rem_euclid(period);
    let mut index = 0;
    while offset > 0.0 && offset >= pattern[index] {
        offset -= pattern[index];
        index = (index + 1) % pattern.len();
    }
    let mut s = -offset;
    let mut guard = 0usize;
    while s < length && guard < 1_000_000 {
        let piece = pattern[index];
        if index % 2 == 0 {
            let (from, to) = (s.max(0.0), (s + piece).min(length));
            if to >= from && s + piece >= 0.0 {
                spans.push(Span { from, to });
            }
        }
        s += piece;
        index = (index + 1) % pattern.len();
        guard += 1;
    }
    spans
}

/// The sides of a round cap's circle; a round join takes its share of them.
const ROUND: usize = 16;

impl Mesh {
    fn vertex(&mut self, p: Pt) -> u32 {
        self.vertices.push(p);
        (self.vertices.len() - 1) as u32
    }

    fn tri(&mut self, a: Pt, b: Pt, c: Pt) {
        let (a, b, c) = (self.vertex(a), self.vertex(b), self.vertex(c));
        self.triangles.push([a, b, c]);
    }

    fn disc(&mut self, c: Pt, r: f64) {
        let n = ROUND;
        for k in 0..n {
            let (a0, a1) = (
                core::f64::consts::TAU * k as f64 / n as f64,
                core::f64::consts::TAU * (k + 1) as f64 / n as f64,
            );
            self.tri(
                c,
                [c[0] + r * libm::cos(a0), c[1] + r * libm::sin(a0)],
                [c[0] + r * libm::cos(a1), c[1] + r * libm::sin(a1)],
            );
        }
    }

    /// The gap a turn by `turn` leaves on the outer side of the path at `c`, filled round; `right` is half the width to the
    /// right of the way in. Don't draw a whole disc: it paints the line twice, so one that is partly clear comes out too
    /// solid, and a contour turns at every vertex, which made discs most of what the figure sent the GPU each frame.
    fn wedge(&mut self, c: Pt, right: Pt, turn: f64) {
        let side = if turn > 0.0 { 1.0 } else { -1.0 };
        let from = [right[0] * side, right[1] * side];
        let n = libm::ceil(turn.abs() * ROUND as f64 / core::f64::consts::TAU).max(1.0) as usize;
        let at = |k: usize| {
            let a = turn * k as f64 / n as f64;
            let (sin, cos) = (libm::sin(a), libm::cos(a));
            [
                c[0] + from[0] * cos - from[1] * sin,
                c[1] + from[0] * sin + from[1] * cos,
            ]
        };
        for k in 0..n {
            self.tri(c, at(k), at(k + 1));
        }
    }

    fn quad(&mut self, a: Pt, b: Pt, c: Pt, d: Pt) {
        self.tri(a, b, c);
        self.tri(a, c, d);
    }

    /// Adds `other`'s triangles.
    pub fn append(&mut self, other: &Mesh) {
        let base = self.vertices.len() as u32;
        self.vertices.extend(&other.vertices);
        self.triangles.extend(
            other
                .triangles
                .iter()
                .map(|t| [t[0] + base, t[1] + base, t[2] + base]),
        );
    }
}

/// The triangles of the stroke `width` wide along the open path `points`.
pub fn stroke_path(points: &[Pt], width: f64, cap: Cap, join: Join) -> Mesh {
    let mut mesh = Mesh::default();
    let h = width / 2.0;
    let mut p: Vec<Pt> = Vec::new();
    for q in points {
        if p.last().is_none_or(|l| len(sub(*q, *l)) > 1e-9) {
            p.push(*q);
        }
    }
    if p.len() < 2 {
        // A zero-length dash: a dot with round caps, a square with square caps, nothing with butt.
        if let Some(c) = p.first().or(points.first()) {
            match cap {
                Cap::Round => mesh.disc(*c, h),
                Cap::Square => mesh.quad(
                    [c[0] - h, c[1] - h],
                    [c[0] + h, c[1] - h],
                    [c[0] + h, c[1] + h],
                    [c[0] - h, c[1] + h],
                ),
                Cap::Butt => {}
            }
        }
        return mesh;
    }
    let dirs: Vec<Pt> = p
        .windows(2)
        .map(|w| {
            let d = sub(w[1], w[0]);
            let l = len(d);
            [d[0] / l, d[1] / l]
        })
        .collect();
    for (i, w) in p.windows(2).enumerate() {
        let d = dirs[i];
        let n = [-d[1] * h, d[0] * h];
        let (mut a, mut b) = (w[0], w[1]);
        if i == 0 && cap == Cap::Square {
            a = [a[0] - d[0] * h, a[1] - d[1] * h];
        }
        if i == dirs.len() - 1 && cap == Cap::Square {
            b = [b[0] + d[0] * h, b[1] + d[1] * h];
        }
        mesh.quad(
            [a[0] + n[0], a[1] + n[1]],
            [b[0] + n[0], b[1] + n[1]],
            [b[0] - n[0], b[1] - n[1]],
            [a[0] - n[0], a[1] - n[1]],
        );
    }
    if cap == Cap::Round {
        mesh.disc(p[0], h);
        mesh.disc(*p.last().unwrap(), h);
    }
    for i in 1..p.len() - 1 {
        let (d0, d1) = (dirs[i - 1], dirs[i]);
        let cross = d0[0] * d1[1] - d0[1] * d1[0];
        let dot = d0[0] * d1[0] + d0[1] * d1[1];
        // Don't skip a path that turns straight back: its end is open.
        if cross.abs() < 1e-12 && dot > 0.0 {
            continue;
        }
        match join {
            Join::Round => mesh.wedge(p[i], [d0[1] * h, -d0[0] * h], libm::atan2(cross, dot)),
            Join::Bevel | Join::Miter => {
                // The outer side of the turn: the side the path turns away from.
                let s = if cross > 0.0 { -1.0 } else { 1.0 };
                let n0 = [-d0[1] * h * s, d0[0] * h * s];
                let n1 = [-d1[1] * h * s, d1[0] * h * s];
                let c = p[i];
                let (a, b) = ([c[0] + n0[0], c[1] + n0[1]], [c[0] + n1[0], c[1] + n1[1]]);
                mesh.tri(c, a, b);
                if join == Join::Miter {
                    let m = [n0[0] + n1[0], n0[1] + n1[1]];
                    let ml2 = m[0] * m[0] + m[1] * m[1];
                    // The miter tip is at distance h²·2/|m| from the vertex; beyond four widths, stay bevelled.
                    if ml2 > 1e-12 {
                        let k = 2.0 * h * h / ml2;
                        let tip = [c[0] + m[0] * k, c[1] + m[1] * k];
                        if len(sub(tip, c)) <= 2.0 * width {
                            mesh.tri(a, tip, b);
                        }
                    }
                }
            }
        }
    }
    mesh
}

/// The stroke of `line` over the arc-length `spans`, each span its own sub-path: the dashes of a whole line, cut after
/// the pattern was laid along it.
pub fn stroke_spans(line: &Polyline, spans: &[Span], width: f64, cap: Cap, join: Join) -> Mesh {
    let mut mesh = Mesh::default();
    let arc = Arc::new(line);
    for s in spans {
        mesh.append(&stroke_path(&arc.slice(s.from, s.to), width, cap, join));
    }
    mesh
}

#[cfg(test)]
mod tests {
    use super::*;
    use validation::negative_control;

    /// A long dashed contour, a circle of 5000 short segments, cut either by arc length or, in the broken variant, per
    /// segment. Every dash is measured along the line (the span lengths) and must equal the pattern's on length to 0.5
    /// px; the outline and the stroke, cut from the same spans, align exactly.
    fn dashes_continuous(per_segment: bool) {
        const ON: f64 = 8.0;
        const OFF: f64 = 5.0;
        let n = 5000;
        let r = 400.0;
        let points: Vec<Pt> = (0..n)
            .map(|k| {
                let a = core::f64::consts::TAU * k as f64 / n as f64;
                [r * libm::cos(a), r * libm::sin(a)]
            })
            .collect();
        let line = Polyline {
            points,
            closed: true,
        };
        let pattern = [ON, OFF];
        let spans: Vec<Span> = if per_segment {
            // The renderer that restarts the pattern at each segment.
            let c = line.cumulative();
            c.windows(2)
                .flat_map(|w| {
                    dash_spans(w[1] - w[0], &pattern, 0.0)
                        .into_iter()
                        .map(move |s| Span {
                            from: w[0] + s.from,
                            to: w[0] + s.to,
                        })
                })
                .collect()
        } else {
            dash_spans(line.length(), &pattern, 0.0)
        };
        // Measure each dash by the arc length its drawn polyline covers.
        let mut worst: f64 = 0.0;
        let total = line.length();
        for s in &spans {
            if s.to >= total - 1e-9 {
                continue;
            }
            let drawn: f64 = line
                .slice(s.from, s.to)
                .windows(2)
                .map(|w| len(sub(w[1], w[0])))
                .sum();
            worst = worst.max((drawn - ON).abs());
        }
        assert!(
            worst <= 0.5,
            "a dash's length strays {worst} px from {ON}: the pattern restarts"
        );
        // The outline's dashes are the stroke's: one set of spans cut at two widths has the same centreline.
        let stroke = stroke_spans(&line, &spans[..4], 1.5, Cap::Butt, Join::Round);
        let outline = stroke_spans(&line, &spans[..4], 3.5, Cap::Butt, Join::Round);
        assert!(!stroke.triangles.is_empty() && !outline.triangles.is_empty());
        // A dash carries over a vertex, and the phase shifts every dash.
        let bent = Polyline::open(vec![[0.0, 0.0], [10.0, 0.0], [10.0, 30.0]]);
        let bent_spans = dash_spans(bent.length(), &[8.0, 5.0], 0.0);
        assert_eq!(
            bent_spans[1],
            Span {
                from: 13.0,
                to: 21.0
            }
        );
        let shifted = dash_spans(bent.length(), &[8.0, 5.0], 3.0);
        assert_eq!(shifted[0], Span { from: 0.0, to: 5.0 });
        assert_eq!(
            shifted[1],
            Span {
                from: 10.0,
                to: 18.0
            }
        );
    }

    #[test]
    fn dash_continuity() {
        dashes_continuous(false);
    }

    negative_control!(
        dash_continuity,
        "the per-segment renderer restarts the pattern at every segment",
        expected = "the pattern restarts",
        dashes_continuous(true)
    );

    /// Whether `m` covers `q`.
    fn covers(m: &Mesh, q: Pt) -> bool {
        m.triangles.iter().any(|t| {
            let [a, b, c] = t.map(|k| m.vertices[k as usize]);
            let side = |a: Pt, b: Pt| (b[0] - a[0]) * (q[1] - a[1]) - (b[1] - a[1]) * (q[0] - a[0]);
            let s = [side(a, b), side(b, c), side(c, a)];
            s.iter().all(|x| *x >= 0.0) || s.iter().all(|x| *x <= 0.0)
        })
    }

    /// `points` stroked with a whole disc at every inner point.
    fn with_discs(points: &[Pt], width: f64) -> Mesh {
        let mut mesh = Mesh::default();
        for pair in points.windows(2) {
            mesh.append(&stroke_path(pair, width, Cap::Butt, Join::Round));
        }
        for p in &points[1..points.len() - 1] {
            mesh.disc(*p, width / 2.0);
        }
        mesh
    }

    /// A path of 60 segments `length` long, each turned by up to `turn` from the last.
    fn wandering(length: f64, turn: f64) -> Vec<Pt> {
        let (mut p, mut a) = (vec![[0.0, 0.0]], 0.0);
        for k in 1..=60 {
            a += turn * libm::sin(f64::from(k * k) * 0.7);
            let [x, y] = *p.last().unwrap();
            p.push([x + length * libm::cos(a), y + length * libm::sin(a)]);
        }
        p
    }

    /// The pixels `a` covers the centre of, and those one of `a` and `b` does and the other does not. A pixel
    /// just past a flat end is left out: a disc one point in from the end sticks out there.
    fn pixels(points: &[Pt], a: &Mesh, b: &Mesh) -> [usize; 2] {
        let bounds = |k: usize| {
            let of = |f: fn(f64, f64) -> f64| points.iter().map(|p| p[k]).reduce(f).unwrap();
            of(f64::min) as i32 - 4..of(f64::max) as i32 + 4
        };
        let past = |q: Pt, end: Pt, inner: Pt| {
            let (out, to) = (sub(end, inner), sub(q, end));
            len(to) < 4.0 && out[0] * to[0] + out[1] * to[1] > 0.0
        };
        let n = points.len();
        let mut count = [0; 2];
        for i in bounds(0) {
            for j in bounds(1) {
                let q = [f64::from(i) + 0.5, f64::from(j) + 0.5];
                let near = |p: &Pt| len(sub(*p, q)) < 4.0;
                if !points.iter().any(near)
                    || past(q, points[0], points[1])
                    || past(q, points[n - 1], points[n - 2])
                {
                    continue;
                }
                let covered = [covers(a, q), covers(b, q)];
                count[0] += usize::from(covered[0]);
                count[1] += usize::from(covered[0] != covered[1]);
            }
        }
        count
    }

    // Pass criteria, written before the run: a path that bends as a contour does (segments of 1 to 4 px, turns to 0.3), 1.5
    // and 3.5 px wide, covers the pixels a disc at every point does; it takes at most 9 vertices a point; and a path that
    // turns straight back, or nearly, is round at the turn, within the circle's flat sides.
    fn check_round_joins(stroke: &dyn Fn(&[Pt], f64) -> Mesh) {
        for width in [1.5, 3.5] {
            for (length, turn) in [(1.0, 0.1), (2.0, 0.05), (2.0, 0.3), (4.0, 0.3)] {
                let points = wandering(length, turn);
                let drawn = stroke(&points, width);
                let [covered, other] = pixels(&points, &with_discs(&points, width), &drawn);
                assert!(covered > 40);
                assert_eq!(other, 0, "other pixels: {length} {turn} {width}");
                assert!(
                    drawn.vertices.len() <= 9 * points.len(),
                    "too many vertices"
                );
            }
            for off in [0.0, 1e-13, 1e-3, -1e-3] {
                let drawn = stroke(&[[0.0, 0.0], [10.0, 0.0], [0.0, off]], width);
                for k in -7..=7 {
                    let a = f64::from(k) * 0.2;
                    let r = 0.97 * width / 2.0;
                    let q = [10.0 + r * libm::cos(a), r * libm::sin(a)];
                    assert!(covers(&drawn, q), "a hole at a turn back: {off:e} {a}");
                }
            }
        }
    }

    #[test]
    fn round_joins() {
        check_round_joins(&|p, w| stroke_path(p, w, Cap::Butt, Join::Round));
    }

    mod round_joins_flat {
        use super::*;

        negative_control!(
            round_joins,
            "bevelled joins",
            expected = "a hole at a turn back",
            check_round_joins(&|p, w| stroke_path(p, w, Cap::Butt, Join::Bevel))
        );
    }

    mod round_joins_discs {
        use super::*;

        negative_control!(
            round_joins,
            "a disc at every point",
            expected = "too many vertices",
            check_round_joins(&with_discs)
        );
    }

    // Pass criteria, written before the run: a line inside the box comes back as it is. Of a line that leaves it, every
    // point 0.01 px or more inside is on a part to 1e-9 px and no part leaves the box by more, at 1 and at 1e6 times the
    // box's size; a line that misses gives nothing; and a closed line that leaves once is one part.
    fn check_within(within: &dyn Fn(Polyline, [f64; 4]) -> Vec<Polyline>) {
        const BOX: [f64; 4] = [0.0, 0.0, 100.0, 60.0];
        let small = Polyline::rect([10.0, 10.0, 20.0, 20.0]);
        assert_eq!(within(small.clone(), BOX), [small], "a line inside changed");
        let off = Polyline::open(vec![[-50.0, 10.0], [50.0, 130.0]]);
        assert!(within(off, BOX).is_empty(), "a line that misses");
        let to = |p: Pt, part: &Polyline| {
            let v = part.vertices();
            v.windows(2)
                .map(|w| {
                    let d = sub(w[1], w[0]);
                    let q = sub(p, w[0]);
                    let s =
                        ((q[0] * d[0] + q[1] * d[1]) / (d[0] * d[0] + d[1] * d[1])).clamp(0.0, 1.0);
                    len(sub(q, [d[0] * s, d[1] * s]))
                })
                .fold(f64::INFINITY, f64::min)
        };
        for reach in [1.0, 1e6] {
            let r = reach * 100.0;
            let line = Polyline {
                points: vec![
                    [50.0, 30.0],
                    [50.0 + r, 30.0],
                    [50.0 + r, 50.0],
                    [-r, 50.0],
                    [20.0, 5.0],
                ],
                closed: true,
            };
            let parts = within(line.clone(), BOX);
            assert_eq!(parts.len(), 2, "the parts at {reach}");
            for part in &parts {
                for p in &part.points {
                    let out = (-p[0]).max(p[0] - 100.0).max(-p[1]).max(p[1] - 60.0);
                    assert!(out <= 1e-9, "a part outside by {out}");
                }
            }
            for w in line.vertices().windows(2) {
                let Some([a, b]) = clipped(w[0], w[1], BOX) else {
                    continue;
                };
                for k in 0..=100 {
                    let s = f64::from(k) / 100.0;
                    let p = [a[0] + (b[0] - a[0]) * s, a[1] + (b[1] - a[1]) * s];
                    let near = parts.iter().map(|q| to(p, q)).fold(f64::INFINITY, f64::min);
                    assert!(near <= 1e-9, "a point left out: {p:?} by {near}");
                }
            }
        }
    }

    #[test]
    fn a_line_cut_to_a_box() {
        check_within(&|line, r| line.within(r));
    }

    mod cut_by_vertices {
        use super::*;

        negative_control!(
            a_line_cut_to_a_box,
            "only the vertices inside kept",
            expected = "the parts at 1",
            check_within(&|line, r| {
                if line.clone().within(r) == [line.clone()] {
                    return vec![line];
                }
                let points: Vec<Pt> = line
                    .points
                    .into_iter()
                    .filter(|p| r[0] <= p[0] && p[0] <= r[2] && r[1] <= p[1] && p[1] <= r[3])
                    .collect();
                if points.is_empty() {
                    Vec::new()
                } else {
                    vec![Polyline::open(points)]
                }
            })
        );
    }
}
