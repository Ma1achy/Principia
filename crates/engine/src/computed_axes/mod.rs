//! The computed axes, the maths: from a window `(c, Q)` the terms, the name, the value along an edge, the tick
//! positions and values, and the marks, per screen edge. Non-visual, CPU only.
//!
//! **The value.** A window maps the screen point `(u, v)` to `z = c + (2u − 1)·q₁ + (2v − 1)·q₂`; a registry map's
//! window `(centre, half)` is the same form with `Q = diag(half)`. An edge runs along one column `q`, the other column
//! fixed at the edge, so `z(x) = z_edge + (2x − 1)·q`. The axis shows **one number in window units**: `h = q̂·z`,
//! `q̂ = q/‖q‖`. Its terms are the non-zero components of `q̂`, each named: no term is dropped for being small, and the
//! shares `q̂ₖ²` sum to 1. An untilted edge has the one term `±1` on its own coordinate, so its ticks are that
//! coordinate's round values. The number is never a sum of unlike quantities: where two charts meet in a blend each keeps
//! its own ruler ([`computed_axes`]).
//!
//! **Ticks.** A linear value `h(x) = a + b·x` has round ticks on a 1-2-5 step, each value the nearest `f64` to its
//! decimal ([`round_values`]) and its position `(v − a)/b`, exact arithmetic. A warped or per-pixel quantity has no
//! such form: [`solve_ticks`] places each round value by bracketing and bisection on the quantity itself, to a
//! tolerance the caller owns; this module chooses none.
//!
//! **Marks.** Where the line of the edge crosses an edge of the chart's own square, the declared kind says what the
//! viewer must see ([`marks`]): a wrap's seam, an unfold's fold, a clamp's constant run, a saturated stretch.

use crate::contract::sim_config::Plane;
use crate::edge::saturate::Squash;
use crate::edge::Kind;

pub mod chart;

#[cfg(test)]
mod tests;

/// The latent coordinates' names, in the decoder's block layout.
pub const LATENT_NAMES: [&str; 8] = ["z_α", "z_β", "z_q0", "z_q1", "z_q2", "z_q3", "z_μ1", "z_μ2"];

/// Why an axis is not computed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AxisError {
    /// A window value is not finite.
    NonFinite,
    /// The edge's column is zero: the window has no extent along it.
    NoExtent,
    /// The quantity is not strictly monotonic along the edge, so it has no scale there.
    NotMonotonic,
    /// The solve did not reach the requested tolerance.
    NotConverged,
}

/// A window `(c, Q)` over named coordinates.
#[derive(Clone, Debug, PartialEq)]
pub struct LinearWindow {
    /// The coordinates' names.
    pub names: Vec<&'static str>,
    /// The centre `c`.
    pub c: Vec<f64>,
    /// The columns `q₁`, `q₂` of `Q`.
    pub q: [Vec<f64>; 2],
}

impl LinearWindow {
    /// The latent map's window.
    pub fn latent(plane: &Plane) -> Self {
        LinearWindow {
            names: LATENT_NAMES.to_vec(),
            c: plane.z0.to_vec(),
            q: [plane.q1.to_vec(), plane.q2.to_vec()],
        }
    }

    /// A registry map's window `(centre, half)` over its two coordinates, `Q = diag(half)`.
    pub fn chart(names: [&'static str; 2], centre: [f64; 2], half: [f64; 2]) -> Self {
        LinearWindow {
            names: names.to_vec(),
            c: centre.to_vec(),
            q: [vec![half[0], 0.0], vec![0.0, half[1]]],
        }
    }
}

/// A screen edge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    /// `v = 0`, running along `u`.
    Bottom,
    /// `v = 1`, running along `u`.
    Top,
    /// `u = 0`, running along `v`.
    Left,
    /// `u = 1`, running along `v`.
    Right,
}

impl Side {
    /// The column the edge runs along, and the other column's fixed position `y ∈ {0, 1}`.
    fn along(self) -> (usize, f64) {
        match self {
            Side::Bottom => (0, 0.0),
            Side::Top => (0, 1.0),
            Side::Left => (1, 0.0),
            Side::Right => (1, 1.0),
        }
    }
}

/// One term of an axis's name.
#[derive(Clone, Debug, PartialEq)]
pub struct Term {
    /// The coordinate's index in the window.
    pub index: usize,
    /// Its name.
    pub coordinate: &'static str,
    /// `|q̂ₖ|`.
    pub coefficient: f64,
    /// `+1` or `−1`.
    pub sign: f64,
    /// `q̂ₖ²`.
    pub share: f64,
    /// The coordinate's true value along the edge is `offset + slope·x`.
    pub offset: f64,
    /// See `offset`.
    pub slope: f64,
}

/// A tick: its position along the edge, `x ∈ [0, 1]`, and its round value.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tick {
    /// The position.
    pub x: f64,
    /// The value.
    pub value: f64,
}

/// What a viewer must see at a place on an edge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mark {
    /// A wrap's seam, where the value crosses a period.
    Seam {
        /// The position.
        x: f64,
    },
    /// An unfold's fold, `L_z = ±L_max`.
    Fold {
        /// The position.
        x: f64,
    },
    /// A clamp's run of constant values.
    ClampRun {
        /// Where the run starts.
        from: f64,
        /// Where it ends.
        to: f64,
    },
    /// A saturated stretch.
    Saturated {
        /// Where it starts.
        from: f64,
        /// Where it ends.
        to: f64,
    },
}

/// One edge's axis.
#[derive(Clone, Debug, PartialEq)]
pub struct EdgeAxis {
    /// The edge.
    pub side: Side,
    /// Every non-zero term.
    pub terms: Vec<Term>,
    /// The name.
    pub name: String,
    /// The value along the edge is `a + b·x`; a warped axis has no such form and holds `None`.
    pub linear: Option<[f64; 2]>,
    /// The ticks.
    pub ticks: Vec<Tick>,
    /// The tick step, a 1-2-5 step.
    pub step: f64,
    /// The marks.
    pub marks: Vec<Mark>,
}

impl EdgeAxis {
    /// The axis's number at `x`; `None` for a warped axis, whose value is its quantity's.
    pub fn value(&self, x: f64) -> Option<f64> {
        self.linear.map(|[a, b]| a + b * x)
    }

    /// Every true value at `x`, for hover: each term's own coordinate, in the window's units.
    pub fn true_values(&self, x: f64) -> Vec<(&'static str, f64)> {
        self.terms
            .iter()
            .map(|t| (t.coordinate, t.offset + t.slope * x))
            .collect()
    }
}

/// Square root of the sum of squares.
fn norm(v: &[f64]) -> f64 {
    v.iter().map(|x| x * x).sum::<f64>().sqrt()
}

/// `10^e`, exact where `|e| ≤ 22`.
fn pow10(e: i32) -> f64 {
    if e.abs() <= 22 {
        let mut p = 1.0;
        for _ in 0..e.abs() {
            p *= 10.0;
        }
        if e < 0 {
            1.0 / p
        } else {
            p
        }
    } else {
        libm::pow(10.0, e as f64)
    }
}

/// The nearest `f64` to the decimal `n·10^e`.
fn decimal(n: i64, e: i32) -> f64 {
    if e >= 0 {
        n as f64 * pow10(e)
    } else {
        n as f64 / pow10(-e)
    }
}

/// The round values in `[lo, hi]`, about `want` of them, on a 1-2-5 step; and the step. The plan is unclear here (no
/// step rule is written); chose 1-2-5 because a zoom by 2 then halves the step where the sequence has the half and
/// lands on the adjacent step otherwise.
pub fn round_values(lo: f64, hi: f64, want: usize) -> (Vec<f64>, f64) {
    let raw = (hi - lo) / want.max(1) as f64;
    let e = libm::floor(libm::log10(raw)) as i32;
    let m = raw / pow10(e);
    let (m, e) = if m < 1.5 {
        (1, e)
    } else if m < 3.5 {
        (2, e)
    } else if m < 7.5 {
        (5, e)
    } else {
        (1, e + 1)
    };
    let step = decimal(m, e);
    let k0 = libm::floor(lo / step) as i64 - 1;
    let k1 = libm::ceil(hi / step) as i64 + 1;
    let values = (k0..=k1)
        .map(|k| decimal(k * m, e))
        .filter(|v| (lo..=hi).contains(v))
        .collect();
    (values, step)
}

/// The axis of one edge of a linear window: terms, name, value, ticks (`want` about), no marks yet.
pub fn edge_axis(w: &LinearWindow, side: Side, want: usize) -> Result<EdgeAxis, AxisError> {
    let (along, y) = side.along();
    let (qa, qo) = (&w.q[along], &w.q[1 - along]);
    if !w.c.iter().chain(qa).chain(qo).all(|v| v.is_finite()) {
        return Err(AxisError::NonFinite);
    }
    let n = norm(qa);
    if n == 0.0 {
        return Err(AxisError::NoExtent);
    }
    let unit: Vec<f64> = qa.iter().map(|q| q / n).collect();
    // z(x) = base + 2x·q, with `base` the edge's start.
    let base: Vec<f64> = (0..w.c.len())
        .map(|k| w.c[k] + (2.0 * y - 1.0) * qo[k] - qa[k])
        .collect();
    let a = unit.iter().zip(&base).map(|(u, z)| u * z).sum::<f64>();
    let b = 2.0 * n;
    let terms: Vec<Term> = (0..unit.len())
        .filter(|&k| unit[k] != 0.0)
        .map(|k| Term {
            index: k,
            coordinate: w.names[k],
            coefficient: unit[k].abs(),
            sign: if unit[k] < 0.0 { -1.0 } else { 1.0 },
            share: unit[k] * unit[k],
            offset: base[k],
            slope: 2.0 * qa[k],
        })
        .collect();
    let (values, step) = round_values(a, a + b, want);
    let ticks = values
        .iter()
        .map(|&value| Tick {
            x: (value - a) / b,
            value,
        })
        .collect();
    Ok(EdgeAxis {
        side,
        name: name_of(&terms),
        terms,
        linear: Some([a, b]),
        ticks,
        step,
        marks: Vec::new(),
    })
}

/// A coefficient to three significant places, in scientific form below a thousandth so no small term reads as zero.
fn coefficient(c: f64) -> String {
    if c >= 1e-3 {
        let s = format!("{c:.3}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    } else {
        format!("{c:.2e}")
    }
}

/// The name: every term, in the window's order.
fn name_of(terms: &[Term]) -> String {
    if let [t] = terms {
        if t.coefficient == 1.0 {
            return format!("{}{}", if t.sign < 0.0 { "−" } else { "" }, t.coordinate);
        }
    }
    let mut s = String::new();
    for (i, t) in terms.iter().enumerate() {
        match (i, t.sign < 0.0) {
            (0, false) => {}
            (0, true) => s.push('−'),
            (_, false) => s.push_str(" + "),
            (_, true) => s.push_str(" − "),
        }
        s.push_str(&coefficient(t.coefficient));
        s.push(' ');
        s.push_str(t.coordinate);
    }
    s
}

/// A chart or a blend of charts.
#[derive(Clone, Debug, PartialEq)]
pub enum Chart {
    /// A chart's window.
    Window(LinearWindow),
    /// The blend of `a` and `b` at the share `s`.
    Blend {
        /// The starting chart.
        a: Box<Chart>,
        /// The target chart.
        b: Box<Chart>,
        /// The share of `b`, in `[0, 1]`.
        s: f64,
    },
}

/// One ruler of the axis line: a chart's own axis and the weight it is drawn at.
#[derive(Clone, Debug, PartialEq)]
pub struct Ruler {
    /// The chart's axis.
    pub axis: EdgeAxis,
    /// Its share, `1` for a chart alone: the starting chart's `1 − s`, the target's `s`, nested blends multiplying.
    pub fade: f64,
}

/// The computed axis of one edge: one ruler for a chart, an end alone at `s = 0` or `s = 1`, and two or more in a
/// blend, the starting chart's on one side of the line and the target's on the other, each fading with its share.
/// `s` is compared exactly: `0.0` is `a`'s own axis and `1.0` `b`'s, never an arithmetic blend of the windows.
pub fn computed_axes(chart: &Chart, side: Side, want: usize) -> Result<Vec<Ruler>, AxisError> {
    rulers(chart, side, want, 1.0)
}

fn rulers(chart: &Chart, side: Side, want: usize, fade: f64) -> Result<Vec<Ruler>, AxisError> {
    match chart {
        Chart::Window(w) => Ok(vec![Ruler {
            axis: edge_axis(w, side, want)?,
            fade,
        }]),
        Chart::Blend { a, b, s } => {
            if *s == 0.0 {
                return rulers(a, side, want, fade);
            }
            if *s == 1.0 {
                return rulers(b, side, want, fade);
            }
            let mut out = rulers(a, side, want, fade * (1.0 - s))?;
            out.extend(rulers(b, side, want, fade * s)?);
            Ok(out)
        }
    }
}

/// Round ticks of a warped or per-pixel quantity `f` along an edge, `x ∈ [0, 1]`: each round value of `f`'s range
/// placed at the `x` where `f(x) = value`, `|f(x) − value| ≤ tol·max(1, |value|)`. [`AxisError::NotMonotonic`] where
/// `f` is not strictly monotonic (sampled at 64 interior points); [`AxisError::NotConverged`] where the bracket
/// collapses first. Don't place the ticks linearly in `x` between the ends: a warped `f` puts them off its round values.
pub fn solve_ticks(
    f: &dyn Fn(f64) -> f64,
    want: usize,
    tol: f64,
) -> Result<(Vec<Tick>, f64), AxisError> {
    let (f0, f1) = (f(0.0), f(1.0));
    if !f0.is_finite() || !f1.is_finite() {
        return Err(AxisError::NonFinite);
    }
    let up = f1 > f0;
    let mut prev = f0;
    for i in 1..=64 {
        let v = f(i as f64 / 65.0);
        if !(if up { v > prev } else { v < prev }) {
            return Err(AxisError::NotMonotonic);
        }
        prev = v;
    }
    if !(if up { f1 > prev } else { f1 < prev }) {
        return Err(AxisError::NotMonotonic);
    }
    let (values, step) = round_values(f0.min(f1), f0.max(f1), want);
    let mut ticks = Vec::with_capacity(values.len());
    for value in values {
        let (mut lo, mut hi) = (0.0_f64, 1.0_f64);
        let mut x = 0.5;
        let mut done = false;
        for _ in 0..200 {
            x = 0.5 * (lo + hi);
            let r = f(x) - value;
            if r.abs() <= tol * value.abs().max(1.0) {
                done = true;
                break;
            }
            if (r > 0.0) == up {
                hi = x;
            } else {
                lo = x;
            }
            if hi <= lo {
                break;
            }
        }
        if !done {
            return Err(AxisError::NotConverged);
        }
        ticks.push(Tick { x, value });
    }
    Ok((ticks, step))
}

/// The marks along an edge whose line in the chart's own coordinates is `p(x) = p0 + x·(p1 − p0)`, from the kind in
/// force on each of the chart's edges, `kinds[axis][side]` (side 0 past `0`, side 1 past `1`), and the squash of a
/// saturating edge.
///
/// A wrap's period is 1 in the chart coordinate: a seam at every integer the line crosses. An unfold marks its fold at
/// the edge. A clamp marks the run past the edge, where the value is constant. A saturated stretch starts where the
/// squashed coordinate departs from the affine one by more than `saturate_tol`, `d²/(Δ + d) = tol` in the squash's
/// outward distance `d`: never a hand-picked point. `saturate_tol` is the caller's; this module chooses none.
pub fn marks(
    p0: [f64; 2],
    p1: [f64; 2],
    kinds: [[Kind; 2]; 2],
    squash: [[Option<Squash>; 2]; 2],
    saturate_tol: f64,
) -> Vec<Mark> {
    let mut out = Vec::new();
    for axis in 0..2 {
        let (q0, dq) = (p0[axis], p1[axis] - p0[axis]);
        if dq == 0.0 {
            continue;
        }
        let at = |value: f64| (value - q0) / dq;
        let inside = |x: f64| (0.0..=1.0).contains(&x);
        for side in 0..2 {
            let edge = side as f64;
            let past = |x: f64| {
                let p = q0 + dq * x;
                if side == 0 {
                    p < 0.0
                } else {
                    p > 1.0
                }
            };
            // The interval of `x ∈ [0, 1]` past this edge.
            let x_edge = at(edge);
            let run = match (side == 0) == (dq < 0.0) {
                true => (x_edge.max(0.0), 1.0),
                false => (0.0, x_edge.min(1.0)),
            };
            let outside = run.0 < run.1 && past(0.5 * (run.0 + run.1));
            match kinds[axis][side] {
                Kind::Wrap | Kind::PoleCrossing | Kind::Repeat => {
                    let (lo, hi) = (q0.min(q0 + dq), q0.max(q0 + dq));
                    let mut k = libm::ceil(lo) as i64;
                    while (k as f64) <= hi {
                        let x = at(k as f64);
                        // The edge's own side only: a seam at each of 0 and 1 and every period beyond.
                        let on_side = if side == 0 {
                            (k as f64) <= 0.0
                        } else {
                            (k as f64) >= 1.0
                        };
                        if on_side && inside(x) {
                            out.push(Mark::Seam { x });
                        }
                        k += 1;
                    }
                }
                Kind::Unfold if inside(x_edge) => out.push(Mark::Fold { x: x_edge }),
                Kind::Clamp if outside => out.push(Mark::ClampRun {
                    from: run.0,
                    to: run.1,
                }),
                Kind::Saturate => {
                    if let Some(sq) = squash[axis][side] {
                        let w = sq.width();
                        let d = 0.5
                            * (saturate_tol
                                + (saturate_tol * saturate_tol + 4.0 * saturate_tol * w).sqrt());
                        // Outward distance d past p_s, in the line's own coordinate.
                        let x_start = at(sq.sigma * (sq.p_s + d));
                        let (from, to) = match (sq.sigma > 0.0) == (dq > 0.0) {
                            true => (x_start.max(0.0), 1.0),
                            false => (0.0, x_start.min(1.0)),
                        };
                        if from < to {
                            out.push(Mark::Saturated { from, to });
                        }
                    }
                }
                _ => {}
            }
        }
    }
    out.sort_by(|a, b| key(a).total_cmp(&key(b)));
    out.dedup();
    out
}

fn key(m: &Mark) -> f64 {
    match *m {
        Mark::Seam { x } | Mark::Fold { x } => x,
        Mark::ClampRun { from, .. } | Mark::Saturated { from, .. } => from,
    }
}
