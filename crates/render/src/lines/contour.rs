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

    /// The range of the middle [`MIDDLE`] of the values, by how much of the grid has them, read from about [`SAMPLED`]
    /// nodes. `None` where that much of the grid is one value.
    fn middle(&self) -> Option<[f64; 2]> {
        // Don't take a step that shares a factor with the width: it would look down a few columns only.
        let mut step = self.values.len().div_ceil(SAMPLED);
        while gcd(step, self.size[0]) > 1 {
            step += 1;
        }
        let mut seen: Vec<f64> = self
            .values
            .iter()
            .step_by(step)
            .flatten()
            .copied()
            .collect();
        seen.sort_unstable_by(f64::total_cmp);
        let last = seen.len().checked_sub(1)? as f64;
        let at = |share: f64| seen[(share * last) as usize];
        let range = [at((1.0 - MIDDLE) / 2.0), at((1.0 + MIDDLE) / 2.0)];
        (!is_flat(range)).then_some(range)
    }
}

fn gcd(a: usize, b: usize) -> usize {
    if b == 0 {
        a
    } else {
        gcd(b, a % b)
    }
}

/// The share of the values in view [`Levels::Middle`] spreads its levels over.
const MIDDLE: f64 = 0.8;

/// The nodes looked at for it: sorting every node's value would take most of a browser's frame.
const SAMPLED: usize = 4096;

/// Whether `range` is one value but for the rounding of its evaluation, in units where the system is of size 1. Its
/// contours would be the noise.
fn is_flat([low, high]: [f64; 2]) -> bool {
    high - low <= SOLVE_TOLERANCE * low.abs().max(high.abs()).max(1.0)
}

/// The levels `set` draws over `grid`, whose values span `range`: none where the quantity is constant. `held` is
/// [`level_range`]'s.
pub fn set_levels(
    set: &ContourSet,
    grid: &Grid,
    range: [f64; 2],
    held: &mut Option<[f64; 2]>,
) -> Vec<f64> {
    if is_flat(range) {
        return Vec::new();
    }
    let view = match set.levels {
        Levels::Middle(_) => grid.middle().unwrap_or(range),
        _ => range,
    };
    levels(&set.levels, set.log_spacing, level_range(set, held, view))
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

/// The levels of a set over the values in view `[low, high]`: `Count(n)` puts one in the middle of each of `n` equal
/// parts, `Middle(n)` does so over the range [`set_levels`] gives it, `Step` takes the multiples of its step from its
/// start that fall in range, and `List` is as given. `log` spaces a count geometrically; it needs a positive range and
/// falls back to linear.
pub fn levels(spec: &Levels, log: bool, range: [f64; 2]) -> Vec<f64> {
    let [low, high] = range;
    match spec {
        Levels::List(v) => v.clone(),
        Levels::Count(n) | Levels::Middle(n) => {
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

/// The quantity between the samples.
#[derive(Clone, Copy)]
pub struct Value<'a> {
    /// Its value at a grid position, `None` where it has none.
    pub at: &'a dyn Fn(Pt) -> Option<f64>,
    /// Whether a jump is a line: so for a comparison's 0 to 1, and not where an angle turns over.
    pub steps: bool,
}

/// The most evaluations closing on one crossing takes, before [`passes`] takes as many again at most: a bracket halved this often is below an `f64`'s spacing.
const MAX_SOLVE: usize = 80;

/// How close to its level a solved crossing's value is, relative to the level or the distance of the edge's nearer end
/// from it, whichever is larger: a few hundred times `f64`'s rounding, which the quantity's own evaluation spends.
const SOLVE_TOLERANCE: f64 = 1e-13;

/// How far to either side of a closed bracket [`passes`] looks, in steps of the least move that changes the
/// quantity.
const LOOK: f64 = 64.0;

/// The share of a straight line's change over that distance a continuous quantity has at least.
const GROWTH: f64 = 1.0 / 8.0;

/// The most a quantity's own rounding scatters it, as a share of its size or of 1, whichever is larger: what an angle keeps
/// of its digits beside the end of its range. At a level near 0 the size says nothing of it, being what is left of a
/// difference of numbers of size 1.
const SCATTER: f64 = 1e-7;

/// The least a quantity made of steps like the last is off a smooth curve, as a share of the last. Beside a jump it is
/// next to nothing. Don't raise it to a typical share, a fifth: where the line passes close by a node only one side has room
/// to look, and now and then every look is low.
const ROUGH: f64 = 1.0 / 32.0;

/// The share of the edge's change that a scatter of any size may be, and that the whole edge may be off a smooth curve by: it
/// moves the line by too little of a cell to see. Don't raise it: a ratio of two roundings is mostly off by a
/// thirtieth of the change and more, and has no contours. Don't drop the look at the whole edge: the last step alone can be small by chance.
const UNSEEN: f64 = 1.0 / 64.0;

/// The most `f` is off its best cubic over `[0, 1]`, at a few places in it, all of which must have a value. Don't take a straight
/// line for the cubic: a quantity that bends would stray from it as rounding does.
fn off_a_curve(f: &dyn Fn(f64) -> Option<f64>) -> Option<f64> {
    const PLACES: usize = 8;
    // Both ends, and between them no even spacing: steps as far apart as the places are would lie on a line.
    let at: [f64; PLACES] = core::array::from_fn(|k| match k {
        0 => 0.0,
        _ => 1.0 - ((k - 1) as f64 * 0.618_033_988_749_895).fract(),
    });
    let mut off = [0.0; PLACES];
    for (off, x) in off.iter_mut().zip(at) {
        *off = f(x)?;
    }
    let dot =
        |a: &[f64; PLACES], b: &[f64; PLACES]| a.iter().zip(b).map(|(a, b)| a * b).sum::<f64>();
    let without = |v: &mut [f64; PLACES], part: &[f64; PLACES]| {
        let share = dot(v, part) / dot(part, part);
        v.iter_mut().zip(part).for_each(|(v, p)| *v -= share * p);
    };
    let mut powers = [[1.0; PLACES]; 4];
    for degree in 0..powers.len() {
        let (lower, rest) = powers.split_at_mut(degree);
        let power = &mut rest[0];
        if let Some(last) = lower.last() {
            *power = core::array::from_fn(|k| last[k] * at[k]);
        }
        lower.iter().for_each(|part| without(power, part));
        without(&mut off, power);
    }
    Some(off.iter().fold(0.0, |most, off| off.abs().max(most)))
}

/// One end of a closed bracket: its place on the edge, the quantity there less the level, and the nearest place outwards
/// of it seen to have another value.
#[derive(Clone, Copy)]
struct End {
    t: f64,
    f: f64,
    other: Option<f64>,
}

impl End {
    /// Moves the end inwards.
    fn close(&mut self, t: f64, f: f64) {
        if f != self.f {
            self.other = Some(self.t);
        }
        (self.t, self.f) = (t, f);
    }
}

/// Whether the quantity passes through the level between `lo` and `hi`, as near as places on the edge come, and does not
/// jump over it. `f` is the quantity less the level, `change` what it changes by over the edge and `size` its size there.
///
/// A continuous quantity, however steep, goes on changing outside the bracket as it does in it. One that moves in steps of
/// its own rounding has other such steps near the last, and scatters by as much about a smooth curve; beside a jump it lies
/// on the curve. Don't look for the first change outside instead: between its steps such a quantity can creep, as it does
/// beside a jump. Don't judge the last step by its size or its share of the edge's change alone: a steep quantity's is
/// large, a small jump's small. Don't compare it with the bracket's width either: deep in a zoom the chart's coordinates
/// move once in many of the edge's places.
///
/// Where nothing changes on either side as far as the edge's ends, the last step is the edge's whole change, and is taken
/// for a jump, unless it is itself no more than rounding: nothing on the edge says otherwise.
fn passes(lo: End, hi: End, (change, size): (f64, f64), f: &dyn Fn(f64) -> Option<f64>) -> bool {
    // An edge that lies along the line, its whole change one step of rounding, has no jump to refuse. Don't drop it: the
    // line would be cut wherever it runs up a column of nodes.
    if change.abs() <= SOLVE_TOLERANCE * size.max(1.0) {
        return true;
    }
    let last = hi.f - lo.f;
    if last.abs() > 0.5 * change.abs() {
        return false;
    }
    // The least move that changes the quantity, over by a few times at most.
    let step = [lo.other.map(|t| lo.t - t), hi.other.map(|t| t - hi.t)]
        .into_iter()
        .flatten()
        .fold(f64::INFINITY, f64::min);
    let sides = [(lo, -1.0, lo.t), (hi, 1.0, 1.0 - hi.t)];
    let grows = last.abs() < 0.5 * change.abs()
        && sides.iter().all(|(end, outwards, room)| {
            let steps = (room / step).min(LOOK);
            // Too near the edge's end to tell. An edge of a few steps, as deep as a zoom goes, has both ends so; a quantity
            // constant but for several jumps on one edge looks the same.
            steps < 1.0 / GROWTH
                || f(end.t + outwards * steps * step)
                    .is_some_and(|far| outwards * far / last >= GROWTH * steps)
        });
    let scatters = || {
        // The steps' spacing where the edge's whole change is made of steps like the last.
        let spacing = (last / change).abs();
        sides.iter().any(|(end, outwards, room)| {
            // The last two for an edge with a pole, whose change says nothing of the spacing here, and for two steps close by
            // each other and no more.
            let reaches = [
                8.0 * spacing,
                LOOK * spacing,
                LOOK * step,
                LOOK * LOOK * step,
            ];
            reaches.iter().any(|reach| {
                let reach = reach.min(*room);
                off_a_curve(&|x| f(end.t + outwards * reach * x))
                    .is_some_and(|off| off >= ROUGH * last.abs())
            })
        })
    };
    let unseen = UNSEEN * change.abs();
    let small = || {
        last.abs() <= SCATTER * size.max(1.0)
            || (last.abs() <= unseen && off_a_curve(f).is_some_and(|off| off <= unseen))
    };
    grows || (small() && scatters())
}

/// Where the quantity crosses `level` on the edge `e`: linear between the two samples, or, with `value`, solved on it.
/// `None` where the edge has no crossing though its ends lie either side of the level: the quantity has no value at a
/// point between them, or it jumps there. A finite jump is a crossing only where [`Value::steps`] says so, and a pole's,
/// which grows as the bracket closes, never.
fn crossing(grid: &Grid, level: f64, e: Edge, value: Option<Value>) -> Option<Pt> {
    let (kind, i, j) = e;
    let (fa, fb) = (
        grid.at(i, j)? - level,
        grid.at(i + usize::from(kind == 0), j + usize::from(kind == 1))? - level,
    );
    let linear = if fa == fb { 0.5 } else { fa / (fa - fb) };
    let Some(value) = value else {
        return Some(along(e, linear));
    };
    // Don't scale it by the edge's jump: beside a pole that is any number, and so would the vertex's value be.
    let size = fa.abs().min(fb.abs()).max(level.abs());
    let tolerance = SOLVE_TOLERANCE * size;
    // Regula falsi with the Illinois halving, a bisection every third step so a kink cannot stall it. Don't take a
    // free secant or Newton step: past the bracket is another cell, or no system.
    let end = |t, f| End { t, f, other: None };
    let (mut lo, mut hi) = (end(0.0, fa), end(1.0, fb));
    let (mut wa, mut wb) = (fa, fb);
    if fa == 0.0 {
        return Some(along(e, 0.0));
    }
    if fb == 0.0 {
        return Some(along(e, 1.0));
    }
    let of = |t: f64| (value.at)(along(e, t)).map(|v| v - level);
    for k in 0..MAX_SOLVE {
        let middle = 0.5 * (lo.t + hi.t);
        let t = if k % 3 == 2 {
            middle
        } else {
            let t = lo.t + (hi.t - lo.t) * (wa / (wa - wb));
            if t > lo.t && t < hi.t {
                t
            } else {
                middle
            }
        };
        if t <= lo.t || t >= hi.t {
            break;
        }
        let f = of(t)?;
        if f.abs() <= tolerance {
            return Some(along(e, t));
        }
        if (f > 0.0) == (lo.f > 0.0) {
            lo.close(t, f);
            wa = f;
            wb *= 0.5;
        } else {
            hi.close(t, f);
            wb = f;
            wa *= 0.5;
        }
    }
    let crosses = if value.steps {
        (hi.f - lo.f).abs() <= 2.0 * (fb - fa).abs()
    } else {
        passes(lo, hi, (fb - fa, size), &of)
    };
    crosses.then(|| along(e, if lo.f.abs() <= hi.f.abs() { lo.t } else { hi.t }))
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
    // is one line; beside a sample some 10³¹ high the level 400 of `1/h²` is where it is within 1e-12; a comparison's step
    // is one line at the step to 1e-12.
    fn check_solved(solve: bool) {
        let n = 21;
        let at = |p: Pt| p.map(|c| -1.0 + 2.0 * c / (n - 1) as f64);
        let lines_of = |src: &str, level: f64| {
            let e = Expr::parse(src, &["h", "v"]).unwrap();
            let value = |p: Pt| e.eval(&at(p));
            let value = Value {
                at: &value,
                steps: e.compares(),
            };
            trace(&field(src, n), level, &|_, _| false, solve.then_some(value))
        };
        for p in &lines_of("h^2 + v^2", 0.25)[0].0 {
            let [x, y] = at(*p);
            let off = (x * x + y * y - 0.25).abs();
            assert!(off < 1e-12, "a vertex is {off} off its level");
        }
        // Four in 10¹⁶ from the sample column `h = 0.1` the quantity is some 10³¹.
        for p in &lines_of("1/(h - 0.1000000000000004)^2", 400.0)[0].0 {
            let off = ((at(*p)[0] - 0.1).abs() - 0.05).abs();
            assert!(off < 1e-12, "a vertex beside a pole is {off} off");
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

    // Pass criteria, written before the run: a quantity that jumps from -1 to 1 at `h = 0.03` has no line at level 0.3,
    // the same jump added to `h`, larger or smaller than a cell's change, has none there and one where it does reach 0.8, and
    // both are lines once compared.
    fn check_jump(steps: bool) {
        let n = 21;
        let lines_of = |src: &str, level: f64| {
            let e = Expr::parse(src, &["h", "v"]).unwrap();
            let at = |p: Pt| e.eval(&p.map(|c| -1.0 + 2.0 * c / (n - 1) as f64));
            let value = Value {
                at: &at,
                steps: steps || e.compares(),
            };
            trace(&field(src, n), level, &|_, _| false, Some(value)).len()
        };
        let sign = "(h - 0.03)/abs(h - 0.03)";
        assert_eq!(lines_of(sign, 0.3), 0, "a line along a jump");
        let mixed = format!("h + 0.1*{sign}");
        assert_eq!(lines_of(&mixed, 0.04), 0, "a line along a jump");
        assert_eq!(lines_of(&mixed, 0.8), 1);
        let small = format!("h + 0.02*{sign}");
        assert_eq!(lines_of(&small, 0.03), 0, "a line along a jump");
        assert_eq!(lines_of(&format!("{sign} < 0.3"), 0.5), 1);
    }

    #[test]
    fn contour_jump() {
        check_jump(false);
    }

    negative_control!(
        contour_jump,
        "every finite step a crossing",
        expected = "a line along a jump",
        check_jump(true)
    );

    /// The vertices at `level`, as places in `h`, of `of` over 21 columns of a view `width` across from `h = -1` where it
    /// is 2, and from 0.37 where it is narrower; nothing varies up it. `h` is an `f64`, so in a narrow view it moves in
    /// steps.
    fn placed(width: f64, steps: bool, level: f64, of: &dyn Fn(f64) -> f64) -> Vec<f64> {
        let left = if width == 2.0 { -1.0 } else { 0.37 };
        let h = |x: f64| left + width * (x / 20.0);
        let at = |p: Pt| Some(of(h(p[0])));
        let grid = Grid {
            size: [21, 3],
            values: (0..63).map(|k| at([(k % 21) as f64, 0.0])).collect(),
        };
        let value = Value { at: &at, steps };
        trace(&grid, level, &|_, _| false, Some(value))
            .into_iter()
            .flat_map(|(points, _)| points)
            .map(|p| h(p[0]))
            .collect()
    }

    // Pass criteria, written before the run: `h` with a jump of `2k` in it at 0.03, over cells of 0.1, has no line at a
    // level in the jump for `k` from 0.2 down to 1e-10, nor has it scaled by a million either way, with either sign; nor in a
    // view 1e-11 wide, for a jump of a fifth of a cell; nor have two jumps of 1 in one cell, constant round them. The levels either side of the jump keep their line.
    fn check_small_jump(steps: bool) {
        let jumping = |k: f64| move |h: f64| h - 0.03 + if h < 0.03 { -k } else { k };
        for k in [0.2, 0.06, 0.02, 1e-3, 1e-6, 1e-10] {
            for scale in [1.0, -1.0, 1e-6, 1e6] {
                let of = |h: f64| scale * jumping(k)(h);
                for level in [0.0, 0.6 * k, -0.9 * k] {
                    let drawn = placed(2.0, steps, scale * level, &of);
                    assert!(drawn.is_empty(), "a line in a jump of {k} at {level}");
                }
                for level in [k + 0.3, -k - 0.3] {
                    assert_eq!(placed(2.0, steps, scale * level, &of).len(), 3);
                }
            }
        }
        // Two jumps in one cell and nothing else.
        let two = |h: f64| f64::from(h >= 0.03) + f64::from(h >= 0.045);
        for level in [0.4, 1.7] {
            let drawn = placed(2.0, steps, level, &two);
            assert!(drawn.is_empty(), "a line in a jump of two");
        }
        let cell = 1e-11 / 20.0;
        let at = 0.37 + 7.3 * cell;
        let of = |h: f64| h - at + if h < at { -0.1 } else { 0.1 } * cell;
        let drawn = placed(1e-11, steps, 0.0, &of);
        assert!(drawn.is_empty(), "a line in a jump, deep in a zoom");
    }

    #[test]
    fn contour_small_jump() {
        check_small_jump(false);
    }

    negative_control!(
        contour_small_jump,
        "every finite step a crossing",
        expected = "a line in a jump",
        check_small_jump(true)
    );

    // Pass criteria, written before the run: `x/√(1 + x²)` of `x = c·(h - 0.03)`, a step to the eye, keeps its line for
    // `c` up to 1e12 at every level tried, each vertex where it crosses to 1e-12; and in views down to 1e-11 across, a few
    // hundred of `h`'s own steps to a cell, `h`, `h²`, the difference `h² - 0.1369` and the same curve as steep as the
    // view is narrow keep theirs, to a cell.
    fn check_steep(curve: &dyn Fn(f64) -> f64) {
        for c in [1e3, 1e6, 1e9, 1e12] {
            for level in [0.0, 0.3, -0.7, 0.99] {
                let drawn = placed(2.0, false, level, &|h| curve(c * (h - 0.03)));
                assert_eq!(drawn.len(), 3, "a steep crossing is lost: {c} at {level}");
                let place = 0.03 + level / libm::sqrt(1.0 - level * level) / c;
                assert!(drawn.iter().all(|h| (h - place).abs() < 1e-12));
            }
        }
        for width in [1e-3, 1e-6, 1e-9, 1e-11] {
            let place = 0.37 + 0.337 * width;
            let ofs: [&dyn Fn(f64) -> f64; 4] = [&|h| h, &|h| h * h, &|h| h * h - 0.1369, &|h| {
                curve(10.0 / width * (h - place))
            }];
            for (k, of) in ofs.into_iter().enumerate() {
                let drawn = placed(width, false, of(place), of);
                assert_eq!(drawn.len(), 3, "a crossing is lost {width} deep: {k}");
                assert!(drawn.iter().all(|h| (h - place).abs() < width / 20.0));
            }
        }
    }

    #[test]
    fn contour_steep() {
        check_steep(&|x| x / libm::sqrt(1.0 + x * x));
    }

    negative_control!(
        contour_steep,
        "the jump the curve looks like in its place",
        expected = "a steep crossing is lost",
        check_steep(&f64::signum)
    );

    // Pass criteria, written before the run: `h` with a scatter of a billionth on it, another at every place, keeps its line
    // at each of 40 levels, within the scatter of where `h` crosses; and in views from 1e-4 to 1e-10 across so does the
    // level 0 of `h` less each of 40 places, under a scatter of 1e-15: the rounding of a difference.
    fn check_scatter(scatter: f64) {
        let scattered = |h: f64, scatter: f64| {
            let mixed = h.to_bits().wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 32;
            h + scatter * (mixed as f64 / f64::from(u32::MAX) - 0.5)
        };
        for k in 0..40 {
            let level = 0.113 + 0.02 * f64::from(k);
            let drawn = placed(2.0, false, level, &|h| scattered(h, scatter));
            assert_eq!(
                drawn.len(),
                3,
                "a crossing under scatter is lost at {level}"
            );
            assert!(drawn.iter().all(|h| (h - level).abs() <= scatter));
            for width in [1e-4, 1e-6, 1e-8, 1e-10] {
                let place = 0.37 + width * level;
                let less = |h: f64| scattered(h, 1e-15) - place;
                let drawn = placed(width, false, 0.0, &less);
                assert_eq!(drawn.len(), 3, "a difference's zero is lost at {place}");
                assert!(drawn.iter().all(|h| (h - place).abs() <= 1e-15));
            }
        }
    }

    #[test]
    fn contour_scatter() {
        check_scatter(1e-9);
    }

    negative_control!(
        contour_scatter,
        "a scatter of a cell's change, which is a jump at every place",
        expected = "a crossing under scatter is lost",
        check_scatter(0.1)
    );

    // Pass criterion, written before the run: a jump of 2k, for k from 1e-2 to 1e-6, on a quantity that bends over the
    // edge (h², eʰ, cos 9h: each rising there), of size 1, 1e-9 and 1e9, is no crossing of a level inside it.
    fn check_bent_jump(sign: &dyn Fn(f64) -> f64) {
        let bent: [fn(f64) -> f64; 3] = [|h| h * h, libm::exp, |h| libm::cos(9.0 * h)];
        for (which, bent) in bent.iter().enumerate() {
            for k in [1e-2, 1e-3, 1e-4, 1e-5, 1e-6] {
                for scale in [1.0, 1e-9, 1e9] {
                    let at = 0.4321;
                    let of = |h: f64| scale * (bent(h) + k * sign(h - at));
                    let drawn = placed(1.0, false, scale * bent(at), &of);
                    let near = drawn.iter().filter(|h| (*h - at).abs() < 0.05).count();
                    assert_eq!(near, 0, "a line along a bent jump: {which} {k:e} {scale:e}");
                }
            }
        }
    }

    #[test]
    fn contour_bent_jump() {
        check_bent_jump(&|x| libm::copysign(1.0, x));
    }

    negative_control!(
        contour_bent_jump,
        "no jump, a bent quantity through the level",
        expected = "a line along a bent jump",
        check_bent_jump(&|_| 0.0)
    );

    // Pass criteria, written before the run: `h` read as what is left of a number of size 1, so that it moves in steps of
    // that number's rounding and creeps between them, keeps its line in views from 1e-2 to 1e-9 across, on its level to a
    // step; and so where it is large, 1e6 of the same.
    fn check_creep(rounding: f64) {
        for width in [1e-2, 1e-4, 1e-6, 1e-9] {
            for scale in [1.0, 1e6] {
                let middle = 0.37 + 0.5 * width;
                let of = |h: f64| {
                    let x = h - middle;
                    scale * (0.5 * x + libm::round(0.5 * x / rounding) * rounding)
                };
                for part in [0.0, 0.21, -0.34] {
                    let drawn = placed(width, false, scale * part * width, &of);
                    assert_eq!(drawn.len(), 3, "a creeping crossing is lost: {width:e}");
                    let place = middle + part * width;
                    assert!(drawn.iter().all(|h| (h - place).abs() <= 4.0 * rounding));
                }
            }
        }
    }

    #[test]
    fn contour_creep() {
        check_creep(f64::EPSILON);
    }

    negative_control!(
        contour_creep,
        "steps of a cell's change, which are jumps",
        expected = "a creeping crossing is lost",
        check_creep(1e-3)
    );

    fn spread(src: &str, levels: Levels) -> (Vec<f64>, Grid) {
        let grid = field(src, 201);
        let set = ContourSet {
            name: String::new(),
            visible: true,
            expr: src.to_owned(),
            read_at: crate::lines::model::ReadAt::StartingState,
            levels,
            log_spacing: false,
            follow_view: false,
            line: crate::lines::model::LineRef::named(crate::lines::model::GRID),
        };
        let range = grid.range().unwrap();
        (set_levels(&set, &grid, range, &mut None), grid)
    }

    // Pass criteria, written before the run: over `h` in [-1, 1] the middle's levels are within 0.02 of ±0.64, ±0.32
    // and 0; over `1/(h - 0.0301)^2`, whose range is some thousands of times its middle's, each of its five levels has a
    // line at least 0.02 of `h` from the pole; over a grid nine tenths one value it still has levels.
    fn check_middle(spec: fn(u32) -> Levels) {
        let (levels, _) = spread("h", Levels::Middle(5));
        for (got, want) in levels.iter().zip([-0.64, -0.32, 0.0, 0.32, 0.64]) {
            assert!((got - want).abs() < 0.02, "{got}, not {want}");
        }
        let (levels, grid) = spread("1/(h - 0.0301)^2", spec(5));
        assert_eq!(levels.len(), 5);
        let pole = 1.0301 * 100.0;
        for level in levels {
            let far = extract(&grid, level)
                .iter()
                .any(|l| l.0.iter().all(|p| (p[0] - pole).abs() > 2.0));
            assert!(far, "level {level} is at the pole");
        }
        assert_eq!(spread("max(h, 0.9)", Levels::Middle(3)).0.len(), 3);
    }

    #[test]
    fn contour_middle() {
        check_middle(Levels::Middle);
    }

    negative_control!(
        contour_middle,
        "the levels spread over the whole range",
        expected = "is at the pole",
        check_middle(Levels::Count)
    );

    // Pass criteria, written before the run: `h²+v²+1-h²-v²`, 1 but for rounding, has no level however they are chosen;
    // one that varies by 1e-9 has all of its count.
    fn check_flat(levels_of: &dyn Fn(&str, Levels) -> Vec<f64>) {
        let one = "h^2 + v^2 + 1 - h^2 - v^2";
        let range = field(one, 201).range().unwrap();
        assert!(range[0] < range[1], "no rounding to draw");
        let step = Levels::Step {
            start: 0.0,
            step: 1.0,
        };
        for spec in [Levels::Count(4), Levels::Middle(4), step] {
            assert!(
                levels_of(one, spec).is_empty(),
                "the rounding of a constant is drawn"
            );
        }
        assert_eq!(levels_of("1 + h*0.000000001", Levels::Count(4)).len(), 4);
    }

    #[test]
    fn contour_flat() {
        check_flat(&|src, spec| spread(src, spec).0);
    }

    negative_control!(
        contour_flat,
        "levels over any range",
        expected = "the rounding of a constant is drawn",
        check_flat(&|src, spec| levels(&spec, false, field(src, 201).range().unwrap()))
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
