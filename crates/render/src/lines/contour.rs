//! Contour extraction (principia_lines.md §4.3, §4.4): the levels of a set, and marching squares on a grid of values
//! with linear interpolation along the cell edges. A saddle cell is resolved by the cell-centre value, a cell with a
//! non-finite corner yields no segment, and the segments are joined into polylines so dashes and labels run along
//! the whole line.
//!
//! Points come out in grid units: sample `(i, j)` is at `[i, j]`. Joining is by the identity of the cell edge a
//! point is on, never by comparing coordinates, so two segments that share an edge always join.
//!
//! [`trace`] places a crossing with the quantity itself where the caller can evaluate it between the samples. Linear
//! interpolation is off by the square of the cell's size, so a line labelled `E = c` would hold `c` to the grid's
//! resolution only; solved along the cell edge it holds `c` to rounding on any grid, and the grid decides only which
//! features are found.

use std::collections::HashMap;

use super::model::{ContourSet, Levels};
use super::polyline::Pt;

/// Values on a regular grid, `size[0]` columns by `size[1]` rows, row-major; `None` where the quantity has no value.
#[derive(Clone, Debug, PartialEq)]
pub struct Grid {
    pub size: [usize; 2],
    pub values: Vec<Option<f64>>,
}

impl Grid {
    fn at(&self, i: usize, j: usize) -> Option<f64> {
        self.values[j * self.size[0] + i]
    }

    /// The least and greatest value on the grid; `None` where it has none.
    pub fn range(&self) -> Option<[f64; 2]> {
        self.values
            .iter()
            .flatten()
            .fold(None, |r: Option<[f64; 2]>, &v| {
                Some(r.map_or([v, v], |[lo, hi]| [lo.min(v), hi.max(v)]))
            })
    }
}

/// The most levels a set draws.
const MAX_LEVELS: usize = 10_000;

/// The range `set`'s levels are spread over while the values in view are `view`: with "follow the view's range" on, the
/// view's own; off, the range `held` since the set was first drawn on the chart, so a pan or a zoom moves no level. The
/// caller clears `held` where the set's quantity or the chart is another one.
///
/// The plan is unclear here; chose the view's range for a step whether it follows or not because a step's levels are
/// fixed multiples wherever the view is, and a held range would leave the ground a pan uncovers without lines.
pub fn level_range(set: &ContourSet, held: &mut Option<[f64; 2]>, view: [f64; 2]) -> [f64; 2] {
    if set.follow_view || matches!(set.levels, Levels::Step { .. }) {
        view
    } else {
        *held.get_or_insert(view)
    }
}

/// The levels of a set over the values in view `[low, high]`: `Count(n)` puts one in the middle of
/// each of `n` equal parts, `Step` takes the multiples of its step from its start that fall in range, and
/// `List` is as given. `log` spaces a count geometrically; it needs a positive range and falls back to linear.
pub fn levels(spec: &Levels, log: bool, range: [f64; 2]) -> Vec<f64> {
    let [low, high] = range;
    match spec {
        Levels::List(v) => v.clone(),
        Levels::Count(n) => {
            let n = (*n as usize).min(MAX_LEVELS);
            // Don't put a level on an end of the range: the line there is a speck round the extremum, or nothing.
            let t = |k: usize| (k as f64 + 0.5) / n as f64;
            if log && low > 0.0 && high > 0.0 {
                let (a, b) = (libm::log(low), libm::log(high));
                (0..n).map(|k| libm::exp(a + t(k) * (b - a))).collect()
            } else {
                (0..n).map(|k| low + t(k) * (high - low)).collect()
            }
        }
        Levels::Step { start, step } => {
            if step.is_nan() || *step <= 0.0 || !low.is_finite() || !high.is_finite() {
                return Vec::new();
            }
            let first = libm::ceil((low - start) / step - 1e-9) as i64;
            let last = libm::floor((high - start) / step + 1e-9) as i64;
            (first..=last)
                .take(MAX_LEVELS)
                .map(|k| start + k as f64 * step)
                .collect()
        }
    }
}

/// A cell edge: horizontal `(0, i, j)` between samples `(i, j)` and `(i + 1, j)`, vertical `(1, i, j)` between `(i, j)`
/// and `(i, j + 1)`.
type Edge = (u8, usize, usize);

/// The position `t` along the edge `e`, in grid units.
fn along(e: Edge, t: f64) -> Pt {
    let (kind, i, j) = e;
    if kind == 0 {
        [i as f64 + t, j as f64]
    } else {
        [i as f64, j as f64 + t]
    }
}

/// The quantity at a grid position between the samples, `None` where it has no value.
pub type Value<'a> = &'a dyn Fn(Pt) -> Option<f64>;

/// The most evaluations one crossing takes: a bracket halved this often is below an `f64`'s spacing.
const MAX_SOLVE: usize = 80;

/// How close to its level a solved crossing's value is, relative to the level or the edge's own jump, whichever is
/// larger: a few hundred times `f64`'s rounding, which the quantity's own evaluation spends.
const SOLVE_TOLERANCE: f64 = 1e-13;

/// Where the quantity crosses `level` on the edge `e`: linear between the two samples, or, with `value`, solved on it.
/// `None` where the edge has no crossing though its ends lie either side of the level: the quantity has no value at a
/// point between them, or it is a pole, whose jump grows as the bracket closes. A finite step (a comparison's 0 to 1)
/// keeps its jump and is a crossing.
fn crossing(grid: &Grid, level: f64, e: Edge, value: Option<Value>) -> Option<Pt> {
    let (kind, i, j) = e;
    let (fa, fb) = (
        grid.at(i, j)? - level,
        grid.at(i + usize::from(kind == 0), j + usize::from(kind == 1))? - level,
    );
    let jump = (fb - fa).abs();
    let linear = if fa == fb { 0.5 } else { fa / (fa - fb) };
    let Some(value) = value else {
        return Some(along(e, linear));
    };
    let tolerance = SOLVE_TOLERANCE * jump.max(level.abs());
    // Regula falsi with the Illinois halving, a bisection every third step so a kink cannot stall it. Don't take a
    // free secant or Newton step: past the bracket is another cell, or no system.
    let (mut lo, mut hi) = ((0.0, fa), (1.0, fb));
    let (mut wa, mut wb) = (fa, fb);
    if fa == 0.0 {
        return Some(along(e, 0.0));
    }
    if fb == 0.0 {
        return Some(along(e, 1.0));
    }
    for k in 0..MAX_SOLVE {
        let middle = 0.5 * (lo.0 + hi.0);
        let t = if k % 3 == 2 {
            middle
        } else {
            let t = lo.0 + (hi.0 - lo.0) * (wa / (wa - wb));
            if t > lo.0 && t < hi.0 {
                t
            } else {
                middle
            }
        };
        if t <= lo.0 || t >= hi.0 {
            break;
        }
        let f = value(along(e, t))? - level;
        if f.abs() <= tolerance {
            return Some(along(e, t));
        }
        if (f > 0.0) == (lo.1 > 0.0) {
            lo = (t, f);
            wa = f;
            wb *= 0.5;
        } else {
            hi = (t, f);
            wb = f;
            wa *= 0.5;
        }
    }
    let (a, b) = (lo.1.abs(), hi.1.abs());
    ((hi.1 - lo.1).abs() <= 2.0 * jump).then(|| along(e, if a <= b { lo.0 } else { hi.0 }))
}

/// The segments of the cell with lower-left sample `(i, j)`, as pairs of edges.
fn cell(grid: &Grid, level: f64, i: usize, j: usize) -> Vec<(Edge, Edge)> {
    let corners = [(i, j), (i + 1, j), (i + 1, j + 1), (i, j + 1)];
    let mut v = [0.0; 4];
    for (k, (x, y)) in corners.iter().enumerate() {
        match grid.at(*x, *y) {
            Some(value) => v[k] = value,
            None => return Vec::new(),
        }
    }
    let high = v.map(|x| x >= level);
    let bottom: Edge = (0, i, j);
    let right: Edge = (1, i + 1, j);
    let top: Edge = (0, i, j + 1);
    let left: Edge = (1, i, j);
    let index = high
        .iter()
        .enumerate()
        .fold(0, |acc, (k, h)| acc | (usize::from(*h) << k));
    match index {
        0 | 15 => Vec::new(),
        1 | 14 => vec![(left, bottom)],
        2 | 13 => vec![(bottom, right)],
        3 | 12 => vec![(left, right)],
        4 | 11 => vec![(right, top)],
        6 | 9 => vec![(bottom, top)],
        7 | 8 => vec![(left, top)],
        // The saddles: corners 0 and 2 high (5), or 1 and 3 high (10). The centre value decides whether the high
        // corners are joined across the cell or kept apart.
        5 | 10 => {
            let centre = v.iter().sum::<f64>() / 4.0 >= level;
            let joined = centre == (index == 5);
            if joined {
                vec![(left, top), (bottom, right)]
            } else {
                vec![(left, bottom), (right, top)]
            }
        }
        _ => Vec::new(),
    }
}

/// The contour polylines of `grid` at `level`, in grid units, its crossings linear between the samples. A closed contour
/// is returned closed.
pub fn extract(grid: &Grid, level: f64) -> Vec<(Vec<Pt>, bool)> {
    trace(grid, level, &|_, _| false, None)
}

/// [`extract`] with each crossing solved on `value` where it is given, and no segment in a cell `(i, j)` that is `cut`:
/// one an angle's seam runs through, where the quantity jumps by a turn and crosses no level.
pub fn trace(
    grid: &Grid,
    level: f64,
    cut: &dyn Fn(usize, usize) -> bool,
    value: Option<Value>,
) -> Vec<(Vec<Pt>, bool)> {
    let mut tracer = Tracer::default();
    tracer.advance(grid, level, cut, value, &|| true);
    tracer.join()
}

/// A [`trace`] part done: the segments of the cells looked at so far, in row order.
#[derive(Debug, Default)]
pub struct Tracer {
    /// The next cell.
    next: [usize; 2],
    placed: HashMap<Edge, Option<Pt>>,
    segments: Vec<(Edge, Edge)>,
}

impl Tracer {
    /// Looks at cells while `more` says so, asking after each cell the line is in and each row; whether every cell is
    /// looked at. The other arguments are [`trace`]'s, the same at every call.
    pub fn advance(
        &mut self,
        grid: &Grid,
        level: f64,
        cut: &dyn Fn(usize, usize) -> bool,
        value: Option<Value>,
        more: &dyn Fn() -> bool,
    ) -> bool {
        let [w, h] = grid.size.map(|n| n.saturating_sub(1));
        while self.next[1] < h {
            let j = self.next[1];
            while self.next[0] < w {
                let i = self.next[0];
                self.next[0] += 1;
                let found = cell(grid, level, i, j);
                if found.is_empty() || cut(i, j) {
                    continue;
                }
                for (a, b) in found {
                    let [a_at, b_at] = [a, b].map(|e| {
                        *self
                            .placed
                            .entry(e)
                            .or_insert_with(|| crossing(grid, level, e, value))
                    });
                    if a_at.is_some() && b_at.is_some() {
                        self.segments.push((a, b));
                    }
                }
                if !more() {
                    return false;
                }
            }
            self.next = [0, j + 1];
            if self.next[1] < h && !more() {
                return false;
            }
        }
        true
    }

    /// The segments joined into polylines.
    pub fn join(self) -> Vec<(Vec<Pt>, bool)> {
        join(&self.placed, &self.segments)
    }
}

fn join(placed: &HashMap<Edge, Option<Pt>>, segments: &[(Edge, Edge)]) -> Vec<(Vec<Pt>, bool)> {
    // Each edge is shared by at most two segments, the cell either side of it.
    let mut at_edge: HashMap<Edge, Vec<usize>> = HashMap::new();
    for (k, (a, b)) in segments.iter().enumerate() {
        at_edge.entry(*a).or_default().push(k);
        at_edge.entry(*b).or_default().push(k);
    }
    let mut used = vec![false; segments.len()];
    let mut out = Vec::new();
    let other = |k: usize, e: Edge| {
        let (a, b) = segments[k];
        if a == e {
            b
        } else {
            a
        }
    };
    let next = |used: &[bool], e: Edge| {
        at_edge
            .get(&e)
            .and_then(|ks| ks.iter().copied().find(|k| !used[*k]))
    };
    // Open chains start at an edge with one segment; whatever is left afterwards is a closed loop.
    let mut order: Vec<usize> = (0..segments.len()).collect();
    order.sort_by_key(|k| {
        let (a, b) = segments[*k];
        let ends = at_edge[&a].len().min(at_edge[&b].len());
        usize::from(ends > 1)
    });
    for start in order {
        if used[start] {
            continue;
        }
        used[start] = true;
        let (a, b) = segments[start];
        let (mut head, mut tail) = (vec![a], b);
        let mut chain = vec![];
        let mut closed = false;
        loop {
            chain.push(tail);
            match next(&used, tail) {
                Some(k) => {
                    used[k] = true;
                    tail = other(k, tail);
                }
                None => break,
            }
            if tail == a && chain.len() > 1 {
                chain.push(tail);
                closed = true;
                break;
            }
        }
        if !closed {
            // Extend backwards from the first edge too.
            let mut front = a;
            while let Some(k) = next(&used, front) {
                used[k] = true;
                front = other(k, front);
                head.push(front);
            }
            head.reverse();
        }
        let edges: Vec<Edge> = head.into_iter().chain(chain).collect();
        let mut points: Vec<Pt> = edges.iter().filter_map(|e| placed[e]).collect();
        if closed {
            points.pop();
        }
        out.push((points, closed));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lines::expr::Expr;
    use validation::negative_control;

    /// A grid of `expr` over `x` in `[-1, 1]` and `y` in `[-1, 1]`, `n` samples each way, with the chart's `h` and
    /// `v` as the variables.
    fn field(src: &str, n: usize) -> Grid {
        let e = Expr::parse(src, &["h", "v"]).unwrap();
        let at = |k: usize| -1.0 + 2.0 * k as f64 / (n - 1) as f64;
        let values = (0..n * n)
            .map(|k| e.eval(&[at(k % n), at(k / n)]))
            .collect();
        Grid {
            size: [n, n],
            values,
        }
    }

    /// A contour of `h` at `level` lies on the axis: every vertex is at the grid column where `h = level`. The
    /// expression is `src`, so a contour of `h + 0.001` is checked against the axis of `h`.
    fn exact(src: &str) {
        let n = 21;
        let g = field(src, n);
        let level = 0.5;
        let lines = extract(&g, level);
        assert_eq!(lines.len(), 1, "one vertical line");
        // `h = 0.5` is at grid x = (0.5 + 1) / 2 · (n − 1) = 15.
        let want = (level + 1.0) / 2.0 * (n - 1) as f64;
        for p in &lines[0].0 {
            assert!(
                (p[0] - want).abs() < 1e-9,
                "the contour is {} samples off the tick",
                (p[0] - want).abs()
            );
        }
    }

    #[test]
    fn contour_exactness() {
        exact("h");
    }

    negative_control!(
        contour_exactness,
        "a contour of h + 0.001 is off the tick",
        expected = "samples off the tick",
        exact("h + 0.001")
    );

    /// With a NaN in the middle of the field, no vertex is within a cell of it; without it the contour runs through.
    fn gap(inject: bool) {
        let n = 21;
        let mut g = field("h", n);
        let hole = (15, 10);
        if inject {
            g.values[hole.1 * n + hole.0] = None;
        }
        let lines = extract(&g, 0.5);
        let near =
            |p: &Pt| (p[0] - hole.0 as f64).abs() < 1.0 && (p[1] - hole.1 as f64).abs() < 1.0;
        let touching = lines.iter().flat_map(|l| &l.0).filter(|p| near(p)).count();
        assert_eq!(touching, 0, "the contour runs through the missing sample");
        // A gap splits the line in two rather than shortening it.
        assert_eq!(lines.len(), 2, "two pieces either side of the gap");
    }

    #[test]
    fn contour_totality() {
        gap(true);
    }

    negative_control!(
        contour_totality,
        "no NaN injected: the contour runs through the sample",
        expected = "runs through the missing sample",
        gap(false)
    );

    /// A circle is one closed polyline, and the saddle of `h·v` is resolved by its centre value.
    type Loops = Vec<(Vec<Pt>, bool)>;
    type LevelsFn<'a> = &'a dyn Fn(&Levels, bool, [f64; 2]) -> Vec<f64>;

    fn joined(cut: &dyn Fn(Loops) -> Loops) {
        let g = field("h^2 + v^2", 41);
        let lines = cut(extract(&g, 0.25));
        assert_eq!(lines.len(), 1, "one loop");
        assert!(lines[0].1, "the loop is closed");
        // Every vertex is on the circle of radius 0.5 within the interpolation's error.
        for p in &lines[0].0 {
            let (x, y) = (p[0] / 40.0 * 2.0 - 1.0, p[1] / 40.0 * 2.0 - 1.0);
            assert!((libm::hypot(x, y) - 0.5).abs() < 2e-3);
        }
    }

    #[test]
    fn contour_joins() {
        joined(&|lines| lines);
        // The saddle `h·v` at level 0 has two lines crossing at the origin, a cross, not four pieces.
        let g = field("h * v + 0.0001", 21);
        let lines = extract(&g, 0.0);
        assert_eq!(lines.len(), 2, "the two branches of the saddle");
    }

    negative_control!(
        contour_joins,
        "the edges left as separate two-point pieces, as when no edge is joined to the next",
        expected = "one loop",
        joined(&|lines| {
            lines
                .into_iter()
                .flat_map(|(pts, _)| {
                    pts.windows(2)
                        .map(|w| (w.to_vec(), false))
                        .collect::<Vec<_>>()
                })
                .collect()
        })
    );

    // Pass criteria, written before the run: on a grid of 21 samples each way the level 0.25 of `h² + v²` is solved to
    // 1e-12 at every vertex (the linear crossing is about 1e-3 off); the poles of `1/h` are no contour of level 5, which
    // is one line; a comparison's step is one line at the step to 1e-12.
    fn check_solved(solve: bool) {
        let n = 21;
        let at = |p: Pt| p.map(|c| -1.0 + 2.0 * c / (n - 1) as f64);
        let lines_of = |src: &str, level: f64| {
            let e = Expr::parse(src, &["h", "v"]).unwrap();
            let value = move |p: Pt| e.eval(&at(p));
            trace(
                &field(src, n),
                level,
                &|_, _| false,
                solve.then_some(&value as Value),
            )
        };
        for p in &lines_of("h^2 + v^2", 0.25)[0].0 {
            let [x, y] = at(*p);
            let off = (x * x + y * y - 0.25).abs();
            assert!(off < 1e-12, "a vertex is {off} off its level");
        }
        // `h = 0.03` is the pole, off every sample column.
        assert_eq!(lines_of("1/(h - 0.03)", 5.0).len(), 1, "the pole is drawn");
        let step = lines_of("h < 0.03", 0.5);
        assert_eq!(step.len(), 1, "the step is drawn");
        assert!(step[0].0.iter().all(|p| (at(*p)[0] - 0.03).abs() < 1e-12));
    }

    #[test]
    fn contour_solved() {
        check_solved(true);
    }

    negative_control!(
        contour_solved,
        "the crossings left linear between the samples",
        expected = "off its level",
        check_solved(false)
    );

    // Pass criterion, written before the run: `atan2(v, h)` at level 1 is one ray, drawn on the side of positive `h`
    // only; the seam along negative `h`, where the angle jumps by a turn, is no line.
    fn check_seam(cut_it: bool) {
        let n = 20;
        let g = field("atan2(v, h)", n);
        let cut = |i: usize, j: usize| {
            let c = [(i, j), (i + 1, j), (i, j + 1), (i + 1, j + 1)].map(|(i, j)| g.at(i, j));
            let (lo, hi) = c
                .iter()
                .flatten()
                .fold((f64::MAX, f64::MIN), |(l, h), v| (l.min(*v), h.max(*v)));
            cut_it && hi - lo > core::f64::consts::PI
        };
        let lines = trace(&g, 1.0, &cut, None);
        let middle = (n - 1) as f64 / 2.0;
        assert!(
            lines
                .iter()
                .flat_map(|l| &l.0)
                .all(|p| p[0] >= middle - 1.0),
            "a line along the seam"
        );
        assert!(!lines.is_empty());
    }

    #[test]
    fn contour_seam() {
        check_seam(true);
    }

    negative_control!(
        contour_seam,
        "the seam's cells traced like any other",
        expected = "a line along the seam",
        check_seam(false)
    );

    // Pass criteria, written before the run: with follow off a pan (the values in view from [0, 3] to [1, 7]) leaves a
    // count's levels as they were; with it on they are the new view's; a step's are its multiples in the new view.
    fn check_follow(follow_by_default: bool) {
        let mut set = ContourSet {
            name: String::new(),
            visible: true,
            expr: "h".to_owned(),
            read_at: crate::lines::model::ReadAt::StartingState,
            levels: Levels::Count(3),
            log_spacing: false,
            follow_view: follow_by_default,
            line: crate::lines::model::LineRef::named(crate::lines::model::GRID),
        };
        let mut held = None;
        let mut over = |set: &ContourSet, view| {
            levels(
                &set.levels,
                set.log_spacing,
                level_range(set, &mut held, view),
            )
        };
        assert_eq!(over(&set, [0.0, 3.0]), [0.5, 1.5, 2.5]);
        assert_eq!(
            over(&set, [1.0, 7.0]),
            [0.5, 1.5, 2.5],
            "a pan moved the levels"
        );
        set.follow_view = true;
        assert_eq!(over(&set, [1.0, 7.0]), [2.0, 4.0, 6.0]);
        set.follow_view = false;
        set.levels = Levels::Step {
            start: 0.0,
            step: 1.0,
        };
        assert_eq!(over(&set, [1.0, 3.0]), [1.0, 2.0, 3.0]);
    }

    #[test]
    fn contour_levels_follow() {
        check_follow(false);
    }

    negative_control!(
        contour_levels_follow,
        "a set that follows the view by default",
        expected = "a pan moved the levels",
        check_follow(true)
    );

    fn check_levels(levels: LevelsFn) {
        assert_eq!(
            levels(&Levels::Count(5), false, [0.0, 5.0]),
            [0.5, 1.5, 2.5, 3.5, 4.5],
            "levels by count"
        );
        assert_eq!(levels(&Levels::Count(1), false, [0.0, 2.0]), [1.0]);
        let step = Levels::Step {
            start: 0.0,
            step: 0.5,
        };
        assert_eq!(
            levels(&step, false, [0.2, 1.6]),
            [0.5, 1.0, 1.5],
            "levels by step"
        );
        assert_eq!(
            levels(&Levels::List(vec![3.0, 1.0]), false, [0.0, 1.0]),
            [3.0, 1.0]
        );
        let l = levels(&Levels::Count(3), true, [1.0, 100.0]);
        assert!((l[1] - 10.0).abs() < 1e-9, "log levels");
    }

    #[test]
    fn contour_levels() {
        check_levels(&levels);
    }

    negative_control!(
        contour_levels,
        "a count with a level on the range's end, where a line is a speck round the extremum",
        expected = "levels by count",
        check_levels(&|spec, log, range| match spec {
            Levels::Count(n) if !log => (0..*n)
                .map(|k| range[0] + (range[1] - range[0]) * f64::from(k) / f64::from(*n))
                .collect(),
            _ => levels(spec, log, range),
        })
    );
}
