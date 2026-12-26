//! The hover trace's path: the f64 march's own states, and the smooth line drawn through them.
//!
//! **The states** are the full f64 state at every step the march takes ([`Walker`] wraps the wrapper's own cadence, as
//! the Inspector's recorder does, and changes nothing): each completed step the cadence reports, thinned to those a
//! small distance apart so a close encounter's thousands of substeps stay a few, and every landing, which alone has a
//! physical time (`index · Δ_sync`). The steps between two landings are given times by their share of the interval's
//! path length, which is all the dense output below needs.
//!
//! **The line** is the cubic Hermite through consecutive states (positions and velocities `p/m`) projected, split
//! where two consecutive points are farther apart on the plane than `gap`, or the midpoint is farther than a quarter of
//! it off their chord, down to [`MAX_DEPTH`] halvings. A piece still too far apart there is a discontinuity, not a
//! fast path (a seam, a chart's edge), and breaks the line: don't join it, and don't raise [`MAX_DEPTH`] to hide one.
//! The march's own steps are never shortened to draw the line: a state in between is read off the Hermite curve,
//! which is the integrator's own to within its tolerance.

use kernel::chart::Latent;

use crate::field::chart::Held;
use kernel::decode::Ic;
use kernel::driver::advance::Cadence;
use kernel::driver::cadence::WrapperCadence;
use kernel::driver::carried::Carried;
use kernel::driver::march::{march, Pair};
use kernel::encode::project::{project, Projected};
use kernel::encode::{encode, Encoded};
use kernel::generated::links::Defaults;
use kernel::occupant::{Geom, State};
use kernel::payload::SimStateBaseOf;

use crate::precision::MarchKey64;

/// The most halvings of a piece of the path.
pub const MAX_DEPTH: u32 = ledger::constants::TRACE_MAX_DEPTH.number() as u32;

/// The most points a path may have: past it the rest of the line is cut, not thinned.
pub const MAX_POINTS: usize = ledger::constants::TRACE_MAX_POINTS.number() as usize;

/// The most the line may turn between two consecutive segments before a piece is halved, in radians, unless the piece is
/// already shorter than `gap / SHORTEST`.
pub const TURN: f64 = ledger::constants::TRACE_TURN.number();

/// How many times shorter than `gap` a piece may get on account of its turning alone.
pub const SHORTEST: f64 = ledger::constants::TRACE_SHORTEST.number();

/// The least distance, in the scale gauge's positions, between two states kept between boundaries.
pub const STEP_GAP: f64 = ledger::constants::TRACE_STEP_GAP.number();

/// What watches the f64 march.
pub trait Walk {
    /// A completed step landed on `state`; the boundary `index` of `quantum` where it is one.
    fn at(&mut self, state: &State<f64>, boundary: Option<(u32, f64)>);

    /// Whether the march should stop.
    fn stop(&self) -> bool;
}

/// The wrapper's cadence, every call forwarded, the states handed to `walk`.
struct Walker<'a> {
    inner: WrapperCadence<f64>,
    walk: &'a mut dyn Walk,
}

impl Cadence<f64> for Walker<'_> {
    fn after_step(&mut self, state: &mut State<f64>, geom: &mut Geom<f64>) {
        self.inner.after_step(state, geom);
        self.walk.at(state, None);
    }

    fn done(&self) -> bool {
        self.inner.done() || self.walk.stop()
    }

    fn sample(&mut self, state: &State<f64>, index: u32, quantum: f64) {
        self.inner.sample(state, index, quantum);
        self.walk.at(state, Some((index, quantum)));
    }

    fn bucket_d2(&self, r: &[[f64; 2]; 3]) -> f32 {
        self.inner.bucket_d2(r)
    }

    fn signals(&mut self, floored: bool, cap_hit: bool) {
        self.inner.signals(floored, cap_hit);
    }

    fn regularised_drift(&mut self, drift: f64) {
        self.inner.regularised_drift(drift);
    }

    fn clock(&mut self, completed: u32) {
        self.inner.clock(completed);
    }

    fn resume(&mut self, stored: &SimStateBaseOf<f64>) {
        self.inner.resume(stored);
    }

    fn latched(&mut self) {
        self.inner.latched();
    }

    fn finish(&self, out: SimStateBaseOf<f64>) -> SimStateBaseOf<f64> {
        self.inner.finish(out)
    }
}

/// The f64 march of `ic` by the pair `P` on the one loop, `walk` told each step. One pair's, bound in
/// `field::occupant::bind` beside the f32 march's.
pub fn march64<P: Pair>(ic: &Ic<f64>, key: &MarchKey64, walk: &mut dyn Walk) {
    let walker = Walker {
        inner: WrapperCadence::with_radius(&ic.m, &ic.r, &ic.p, key.radius)
            .stopping_on_escape(key.stop_on_escape),
        walk,
    };
    let u = key.loop_uniforms();
    let mut carried = Carried::unregistered();
    let _ = march::<P::Reg, P::Step, f64, _, ()>(
        ic,
        &u,
        walker,
        &mut (),
        &mut carried,
        u.landings,
        u32::MAX,
    );
}

/// A state of the march: its time where it is a sync boundary.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vertex {
    /// The physical time, at a sync boundary.
    pub t: Option<f64>,
    /// The state.
    pub state: State<f64>,
}

/// Collects the march's states, thinned between boundaries, up to `budget` boundaries and while `stop` says no.
pub struct Collect<'a> {
    /// The states so far, the IC first.
    pub vertices: Vec<Vertex>,
    /// The most boundaries, or none.
    pub budget: Option<u32>,
    /// The boundaries reached.
    pub boundaries: u32,
    /// The steps the march took, all of them, kept or thinned.
    pub steps: u64,
    /// The least distance between two bodies over every step.
    pub closest: f64,
    /// Set once the march was stopped by the budget or `stop`.
    pub cut: std::cell::Cell<bool>,
    /// The outside stop.
    pub stop: &'a dyn Fn() -> bool,
}

impl<'a> Collect<'a> {
    /// Nothing marched yet, from `start`.
    pub fn new(start: State<f64>, budget: Option<u32>, stop: &'a dyn Fn() -> bool) -> Self {
        Self {
            vertices: vec![Vertex {
                t: Some(0.0),
                state: start,
            }],
            budget,
            boundaries: 0,
            steps: 0,
            closest: f64::INFINITY,
            cut: std::cell::Cell::new(false),
            stop,
        }
    }
}

impl Walk for Collect<'_> {
    fn at(&mut self, state: &State<f64>, boundary: Option<(u32, f64)>) {
        if boundary.is_none() {
            self.steps += 1;
        }
        for (i, j) in [(0, 1), (0, 2), (1, 2)] {
            let d = libm::hypot(state.r[i][0] - state.r[j][0], state.r[i][1] - state.r[j][1]);
            self.closest = self.closest.min(d);
        }
        match boundary {
            Some((index, quantum)) => {
                let t = f64::from(index) * quantum;
                self.boundaries += 1;
                // The step that landed on the boundary reported its state just before: the boundary is that state.
                match self.vertices.last_mut() {
                    Some(last) if last.t.is_none() && last.state == *state => last.t = Some(t),
                    _ => self.vertices.push(Vertex {
                        t: Some(t),
                        state: *state,
                    }),
                }
            }
            None => {
                let far = self.vertices.last().is_none_or(|last| {
                    (0..3).any(|i| {
                        (0..2).any(|k| (state.r[i][k] - last.state.r[i][k]).abs() > STEP_GAP)
                    })
                });
                if far {
                    self.vertices.push(Vertex {
                        t: None,
                        state: *state,
                    });
                }
            }
        }
    }

    fn stop(&self) -> bool {
        let spent = self.budget.is_some_and(|b| self.boundaries >= b);
        let stopped = spent || (self.stop)();
        if stopped {
            self.cut.set(true);
        }
        stopped
    }
}

/// One point of the line.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    /// The plane point, or none where the line is broken.
    pub at: Option<[f64; 2]>,
    /// The opacity, `1` on the slice down to `FADE_FLOOR` off it.
    pub ink: f32,
}

/// The line's opacity off the slice never falls below this.
pub const FADE_FLOOR: f32 = ledger::constants::TRACE_FADE_FLOOR.number() as f32;

/// The distance off the slice over which the ink falls by a factor of `e`, in the latent controls' own units.
pub const FADE_SCALE: f64 = ledger::constants::TRACE_FADE_SCALE.number();

/// The distance of the controls `z` from the chart's slice plane: the part of `z − z₀` the plane's directions `q₁`, `q₂`
/// do not span.
pub fn off_slice(chart: &Latent<f32>, z: &[f64; 8]) -> f64 {
    let d: [f64; 8] = core::array::from_fn(|k| z[k] - f64::from(chart.z0[k]));
    let q1: [f64; 8] = chart.q1.map(f64::from);
    let q2: [f64; 8] = chart.q2.map(f64::from);
    let dot = |a: &[f64; 8], b: &[f64; 8]| a.iter().zip(b).map(|(x, y)| x * y).sum::<f64>();
    let n1 = dot(&q1, &q1);
    let a = if n1 > 0.0 { dot(&d, &q1) / n1 } else { 0.0 };
    let mut rest: [f64; 8] = core::array::from_fn(|k| d[k] - a * q1[k]);
    // `q₂` less its part along `q₁`, so the two need not be orthogonal.
    let c = if n1 > 0.0 { dot(&q2, &q1) / n1 } else { 0.0 };
    let q2o: [f64; 8] = core::array::from_fn(|k| q2[k] - c * q1[k]);
    let n2 = dot(&q2o, &q2o);
    let b = if n2 > 0.0 { dot(&rest, &q2o) / n2 } else { 0.0 };
    for k in 0..8 {
        rest[k] -= b * q2o[k];
    }
    dot(&rest, &rest).sqrt()
}

/// The ink at `distance` off the slice: `e^(-distance / FADE_SCALE)`, down to [`FADE_FLOOR`].
pub fn ink(distance: f64) -> f32 {
    if !distance.is_finite() {
        return FADE_FLOOR;
    }
    (libm::exp(-distance / FADE_SCALE) as f32).max(FADE_FLOOR)
}

/// What places the states of a run on the plane its line is drawn on.
pub trait Placer {
    /// Where `state` is and its ink, `previous` the place of the state before it on the line, none at its start and
    /// after a break. No place breaks the line.
    fn place(&self, state: &Ic<f64>, previous: Option<[f64; 2]>) -> Point;
}

/// The shared projection of the encoded state `e` onto `chart`; none for a chart no trace is placed on.
pub fn projected(chart: &Held, e: &Encoded<f64>) -> Option<Projected<f64>> {
    Some(match chart {
        Held::Latent(c) => project::<Defaults, f64, _>(c, e, 0.0),
        Held::ThirdBody(c) => project::<Defaults, f64, _>(c, e, 0.0),
        Held::SuvakovPlane(c) => project::<Defaults, f64, _>(c, e, 0.0),
        Held::InvariantLe(c) => project::<Defaults, f64, _>(&c.chart, e, 0.0),
        Held::MassSimplex(c) => project::<Defaults, f64, _>(&c.chart, e, 0.0),
        Held::BurrauThetaK(_)
        | Held::BurrauThetaLz(_)
        | Held::BurrauThetaDeltaM(_)
        | Held::ShapeSphere(_) => return None,
    })
}

/// A state's place on a chart with an inverse. Don't read `placed` alone: a shown control clamped by its link still has
/// a value, the clamp's, and the line would run along the edge of the control's range instead of breaking there.
impl Placer for Held {
    fn place(&self, state: &Ic<f64>, _previous: Option<[f64; 2]>) -> Point {
        let e = encode::<Defaults, f64>(state);
        Point {
            at: projected(self, &e)
                .filter(|p| p.placed && !p.leaves)
                .map(|p| p.point),
            ink: match self {
                Held::Latent(c) => ink(off_slice(c, &e.z.z)),
                // The third-body plane is the whole space at rest; the others have no off-slice distance.
                _ => 1.0,
            },
        }
    }
}

pub(crate) fn distance(a: [f64; 2], b: [f64; 2]) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
}

/// Whether the piece from `p` to `q` may pass the `view`: its box, grown by its own length, meets it.
fn near(view: [f64; 4], p: [f64; 2], q: [f64; 2]) -> bool {
    let grow = distance(p, q);
    p[0].min(q[0]) - grow <= view[2]
        && p[0].max(q[0]) + grow >= view[0]
        && p[1].min(q[1]) - grow <= view[3]
        && p[1].max(q[1]) + grow >= view[1]
}

/// The angle the path turns by at `m` between `p` and `q`.
pub fn turning(p: [f64; 2], m: [f64; 2], q: [f64; 2]) -> f64 {
    let (a, b) = ((m[0] - p[0], m[1] - p[1]), (q[0] - m[0], q[1] - m[1]));
    libm::atan2(a.0 * b.1 - a.1 * b.0, a.0 * b.0 + a.1 * b.1).abs()
}

/// How far `m` is off the chord `a`–`b`.
fn off_chord(a: [f64; 2], m: [f64; 2], b: [f64; 2]) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let len = libm::hypot(dx, dy);
    if len == 0.0 {
        return distance(a, m);
    }
    ((m[0] - a[0]) * dy - (m[1] - a[1]) * dx).abs() / len
}

/// The Hermite midpoint of two states `h` apart in time.
pub fn midstate(m: &[f64; 3], a: &State<f64>, b: &State<f64>, h: f64) -> State<f64> {
    let mut r = a.r;
    let mut p = a.p;
    for i in 0..3 {
        for k in 0..2 {
            let (va, vb) = (a.p[i][k] / m[i], b.p[i][k] / m[i]);
            let (ra, rb) = (a.r[i][k], b.r[i][k]);
            r[i][k] = 0.5 * (ra + rb) + h * (va - vb) / 8.0;
            let v = 1.5 * (rb - ra) / h - 0.25 * (va + vb);
            p[i][k] = m[i] * v;
        }
    }
    State { m: a.m, r, p }
}

/// The state read as an `Ic`.
pub fn ic_of(s: &State<f64>) -> Ic<f64> {
    Ic {
        m: s.m,
        r: s.r,
        p: s.p,
    }
}

/// The line through `vertices`, and where each sync boundary falls on it.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    /// The points.
    pub points: Vec<Point>,
    /// Each sync boundary's index into `points`, with its time.
    pub marks: Vec<(f64, usize)>,
    /// The pieces still `gap` apart after [`MAX_DEPTH`] halvings: breaks.
    pub seams: usize,
    /// The most halvings any piece took.
    pub depth: u32,
    /// Whether the path ran past [`MAX_POINTS`].
    pub truncated: bool,
}

/// The times of the states of `vertices`, all of them.
#[cfg(test)]
pub(crate) fn times(vertices: &[Vertex]) -> Vec<f64> {
    let mut t = Vec::new();
    while t.len() < vertices.len() {
        more_times(vertices, &mut t);
    }
    t
}

/// Adds to `t`, the times of the first of `vertices`, those as far as the next boundary: the interior ones by their share
/// of the path between boundaries.
fn more_times(vertices: &[Vertex], t: &mut Vec<f64>) {
    let next = t.len();
    if let Some(at) = vertices[next].t.filter(|at| !at.is_nan()) {
        t.push(at);
        return;
    }
    let from = next - 1;
    let known = |v: &Vertex| v.t.is_some_and(|t| !t.is_nan());
    let to = vertices[next..]
        .iter()
        .position(known)
        .map_or(vertices.len(), |n| next + n);
    // The march was cut inside an interval: the states after the last boundary have none after them, so `pace`
    // (the last whole interval's time per path length) stands in.
    let seg = |a: usize, b: usize| -> f64 {
        let (a, b) = (&vertices[a].state, &vertices[b].state);
        let mut s = 0.0;
        for k in 0..3 {
            s += libm::hypot(b.r[k][0] - a.r[k][0], b.r[k][1] - a.r[k][1]);
        }
        s.max(1e-300)
    };
    if to < vertices.len() {
        let span: Vec<f64> = (from..to).map(|k| seg(k, k + 1)).collect();
        let total: f64 = span.iter().sum();
        let dt = vertices[to].t.unwrap_or(f64::NAN) - t[from];
        let mut acc = 0.0;
        for s in &span[..to - next] {
            acc += s;
            t.push(t[from] + dt * acc / total);
        }
    } else if from >= 1 {
        let pace = (t[from] - t[from - 1]) / seg(from - 1, from);
        for n in next..to {
            t.push(t[n - 1] + seg(n - 1, n) * pace);
        }
    } else {
        t.resize(to, t[from]);
    }
}

/// The line through `vertices` as `chart` places them, no two points more than `gap` apart on the plane where it passes
/// the `view` (`[u₀, v₀, u₁, v₁]`); a piece wholly clear of it, by its own length, is left a chord, since it is never
/// seen. `start` is the first state's place where the caller knows it (the hovered pixel, whose state it is), so the
/// line starts there exactly, not a decode and an encode away.
pub fn line(
    chart: &dyn Placer,
    vertices: &[Vertex],
    start: Option<[f64; 2]>,
    gap: f64,
    view: [f64; 4],
) -> Line {
    let mut drawing = Drawing::new(chart, vertices, start);
    while drawing.piece(chart, vertices, gap, view) {}
    drawing.out
}

impl Line {
    /// The line without the points no eye would miss, a long march's steps being far finer than its curve needs: every
    /// point dropped is within `gap / 4` of the chord that stands for it (the bow [`refine`] leaves), or, where the
    /// pieces beside it are clear of the `view`, within half its own distance from it. The boundaries' points, the
    /// breaks and the ink's changes stay.
    pub fn thinned(&self, gap: f64, view: [f64; 4]) -> Self {
        let mut thinning = Thinning::new(self);
        while thinning.more(self, gap, view, self.points.len()) {}
        thinning.out
    }
}

/// [`Line::thinned`] some points at a time, for a caller that has only part of a frame to give it.
pub struct Thinning {
    /// The line so far.
    pub out: Line,
    cone: Cone,
    /// The point and the mark to read next.
    next: usize,
    mark: usize,
}

impl Thinning {
    /// Nothing read yet of `line`.
    pub fn new(line: &Line) -> Self {
        Self {
            out: Line {
                points: Vec::new(),
                marks: Vec::new(),
                ..*line
            },
            cone: Cone::open(),
            next: 0,
            mark: 0,
        }
    }

    /// Reads `count` more points of `line`; whether there are others.
    pub fn more(&mut self, line: &Line, gap: f64, view: [f64; 4], count: usize) -> bool {
        let (points, cone) = (&mut self.out.points, &mut self.cone);
        let at = |i: usize| line.points.get(i).and_then(|p| p.at);
        let reach = |i: usize, p: [f64; 2]| {
            let beside = [at(i.wrapping_sub(1)), at(i + 1)];
            if beside.into_iter().flatten().any(|q| near(view, p, q)) {
                return gap / 4.0;
            }
            let clear = f64::max(
                f64::max(view[0] - p[0], p[0] - view[2]),
                f64::max(view[1] - p[1], p[1] - view[3]),
            );
            f64::max(gap / 4.0, clear / 2.0)
        };
        let end = line.points.len().min(self.next + count);
        for (i, p) in line.points.iter().enumerate().take(end).skip(self.next) {
            // Whether the chord from the last kept point can run to this one past those between.
            let stands = |points: &[Point], cone: &Cone| match (points.last(), p.at) {
                (
                    Some(Point {
                        at: Some(from),
                        ink,
                    }),
                    Some(to),
                ) => (ink - p.ink).abs() <= 0.02 && cone.holds(*from, to),
                _ => false,
            };
            if i > 0 && !stands(points, cone) {
                // The point before ends the chord, unless it is the one kept last.
                if cone.past {
                    points.push(line.points[i - 1]);
                }
                *cone = Cone::open();
            }
            let marked = line.marks.get(self.mark).is_some_and(|m| m.1 == i);
            let from = points.last().and_then(|p| p.at);
            match (from, p.at) {
                (Some(from), Some(to)) if !marked && i + 1 < line.points.len() => {
                    cone.narrow(from, to, reach(i, to));
                }
                _ => {
                    points.push(*p);
                    *cone = Cone::open();
                }
            }
            while let Some((t, _)) = line.marks.get(self.mark).filter(|m| m.1 == i) {
                self.out.marks.push((*t, points.len() - 1));
                self.mark += 1;
            }
        }
        self.next = end;
        end < line.points.len()
    }
}

/// The directions a chord may leave a point in and pass every point since within its reach.
struct Cone {
    /// Where the directions are measured from, once a point is out of reach.
    zero: Option<f64>,
    low: f64,
    high: f64,
    /// The farthest point's distance: a chord to a nearer one would stop short of it.
    far: f64,
    /// Whether any point is past.
    past: bool,
}

impl Cone {
    /// Every direction: no point is past yet.
    fn open() -> Self {
        Self {
            zero: None,
            low: f64::NEG_INFINITY,
            high: f64::INFINITY,
            far: 0.0,
            past: false,
        }
    }

    fn turn(&self, from: [f64; 2], to: [f64; 2]) -> f64 {
        let angle = libm::atan2(to[1] - from[1], to[0] - from[0]);
        let two_pi = 2.0 * core::f64::consts::PI;
        let turn = angle - self.zero.unwrap_or(angle);
        turn - two_pi * libm::round(turn / two_pi)
    }

    fn holds(&self, from: [f64; 2], to: [f64; 2]) -> bool {
        let turn = self.turn(from, to);
        distance(from, to) >= self.far && self.low <= turn && turn <= self.high
    }

    fn narrow(&mut self, from: [f64; 2], to: [f64; 2], reach: f64) {
        self.past = true;
        let d = distance(from, to);
        // A point within reach of the chord's start is near it whatever way the chord goes.
        if d <= reach {
            return;
        }
        let turn = self.turn(from, to);
        if self.zero.is_none() {
            self.zero = Some(libm::atan2(to[1] - from[1], to[0] - from[0]));
        }
        let half = libm::asin(reach / d);
        self.low = self.low.max(turn - half);
        self.high = self.high.min(turn + half);
        self.far = self.far.max(d);
    }
}

/// [`line`] a piece at a time, for a caller that has only part of a frame to give it.
pub struct Drawing {
    /// The line so far.
    pub out: Line,
    /// The times of the vertices as far as they are needed.
    times: Vec<f64>,
    previous: Point,
    /// The piece to draw next: from this vertex to the one after it.
    next: usize,
}

impl Drawing {
    /// The line's first point.
    pub fn new(chart: &dyn Placer, vertices: &[Vertex], start: Option<[f64; 2]>) -> Self {
        let mut out = Line {
            points: Vec::new(),
            marks: Vec::new(),
            seams: 0,
            depth: 0,
            truncated: false,
        };
        let mut previous = Point { at: None, ink: 0.0 };
        if let Some(first) = vertices.first() {
            previous = chart.place(&ic_of(&first.state), start);
            previous.at = start.or(previous.at);
            out.points.push(previous);
            if let Some(t0) = first.t {
                out.marks.push((t0, 0));
            }
        }
        Self {
            out,
            times: Vec::new(),
            previous,
            next: 0,
        }
    }

    /// Draws one piece; whether there is another.
    pub fn piece(
        &mut self,
        chart: &dyn Placer,
        vertices: &[Vertex],
        gap: f64,
        view: [f64; 4],
    ) -> bool {
        let w = self.next;
        let Some([from, to]) = vertices.get(w..w + 2) else {
            return false;
        };
        while self.times.len() < w + 2 {
            more_times(vertices, &mut self.times);
        }
        let (a, b) = (&from.state, &to.state);
        let next = chart.place(&ic_of(b), self.previous.at);
        let h = self.times[w + 1] - self.times[w];
        if h > 0.0 && h.is_finite() {
            refine(
                chart,
                &a.m,
                (a, self.previous),
                (b, next),
                h,
                gap,
                view,
                0,
                &mut self.out,
            );
        }
        self.out.points.push(next);
        if let Some(tb) = to.t {
            self.out.marks.push((tb, self.out.points.len() - 1));
        }
        self.previous = next;
        self.next += 1;
        self.out.truncated = self.out.points.len() > MAX_POINTS;
        !self.out.truncated
    }
}

/// The points strictly between the states `a` and `b` (already placed), `h` apart in time, pushed into `out`: the
/// piece is halved at its Hermite midpoint while it is `gap` long or bows more than `gap / 4` off its chord.
#[allow(clippy::too_many_arguments)]
fn refine(
    chart: &dyn Placer,
    m: &[f64; 3],
    (a, pa): (&State<f64>, Point),
    (b, pb): (&State<f64>, Point),
    h: f64,
    gap: f64,
    view: [f64; 4],
    depth: u32,
    out: &mut Line,
) {
    let (Some(p), Some(q)) = (pa.at, pb.at) else {
        // An end with no value breaks the line by itself.
        return;
    };
    if !near(view, p, q) {
        return;
    }
    let mid = midstate(m, a, b, h);
    let pm = chart.place(&ic_of(&mid), Some(p));
    let Some(mp) = pm.at else {
        // The path leaves the plane's reach and returns inside the piece.
        out.points.push(Point { at: None, ink: 0.0 });
        return;
    };
    let long = distance(p, q);
    let wide = long > gap
        || off_chord(p, mp, q) > gap / 4.0
        || (turning(p, mp, q) > TURN && long > gap / SHORTEST);
    if !wide || out.points.len() > MAX_POINTS {
        return;
    }
    out.depth = out.depth.max(depth + 1);
    if depth >= MAX_DEPTH {
        // A piece this fine and still `gap` long is a discontinuity.
        if distance(p, q) > gap {
            out.points.push(Point { at: None, ink: 0.0 });
            out.seams += 1;
        }
        return;
    }
    refine(
        chart,
        m,
        (a, pa),
        (&mid, pm),
        h / 2.0,
        gap,
        view,
        depth + 1,
        out,
    );
    out.points.push(pm);
    refine(
        chart,
        m,
        (&mid, pm),
        (b, pb),
        h / 2.0,
        gap,
        view,
        depth + 1,
        out,
    );
}
