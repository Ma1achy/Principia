//! The live shape readout and the unwrapped phase `θ̃` (`kernel::shape`; dd_integrator §3.7), on
//! synthetic `n(t)` paths, not a real orbit:
//! - `theta_unwrap_circulating`: paths circulating the `w` axis, both ways, from starting longitudes on both sides of
//!   the ±π cut, accumulate with no 2π jump; `orbit_count` is the path's completed turns and `retrograde` its
//!   direction, by the read side's own derivations; the hold never fires on them.
//! - `theta_unwrap_starts_at_zero`: `θ̃(0) = 0` whatever `n(0)`'s longitude.
//! - `theta_unwrap_pole_passage`: a path through the pole disc adds nothing inside and exactly `wrap(exit − stored)` on
//!   exit, the stored longitude the last one outside; a run ending inside adds nothing for that passage.
//! - `theta_unwrap_exact_pi`: a per-step difference, and an exit-minus-stored difference, of exactly ±π each add +π;
//!   the wrap's edges either side of ±π.
//! - `theta_unwrap_pole_boundary`: a point at exactly `r_pole` is outside, the next float below it inside.
//! - `theta_unwrap_pole_disc_squared`: the disc's branch input, `fma(v, v, u·u)` against `r_pole²·I²`: exactly
//!   `r_pole²` is outside, the next float below it inside, at f32 and f64, normalised and unnormalised.
//! - `theta_unwrap_disc_input`: the kernel's disc input from the configuration, with no division and no `sqrt`, is the
//!   shape point's at equal and unequal masses; exactly on its squared edge a configuration is outside, one float
//!   inward inside, at f32 and f64.
//! - `theta_unwrap_ic_inside`: an IC inside the disc leaves `θ̃` at 0 at its first exit and counts from the exit
//!   longitude; a later passage adds `wrap(exit − stored)`.
//! - `theta_unwrap_r_pole_evidence`: the evidence for `r_pole`, the longitude's round-off against `ρ = √(n_u² + n_v²)`
//!   at f32 and f64, measured against an exact reference, and the proposed `r_pole`'s error.
//! - `shape_landmarks`: the shape map's landmarks (dd_integrator §3.7).
//!
//! Each runs at f64 and, where its path is exact at f32, at f32 too. `r_pole` is a calibration, read from
//! the constants register: provisional until M3. Each check takes the step it
//! tests as an argument, so its control runs the same check on a faulty one.

use std::f64::consts::{FRAC_PI_2, PI, TAU};

use kernel::payload::{orbit_count, retrograde};
use kernel::shape::{
    disc_input, in_disc, in_pole_disc, longitude, shape, theta_step, theta_step_config,
    theta_step_held, wrap, DiscInput, Theta,
};
use kernel::Real;
use spirv_std::num_traits::{Float, FloatConst};
use validation::negative_control;

/// The pole radius, the constants register's `r_pole`, read from there rather than defined here.
const R_POLE: f64 = validation::R_POLE.number();

/// The step arc on the sphere of every synthetic path here stays below `π·r_pole`, about 0.031 rad, where it passes
/// near the disc: past that, a step's longitude change near the disc's edge can exceed π, and the principal value picks
/// the wrong branch.
const POLE_ARC: f64 = 2e-3;

/// One macro-step of `θ̃`: [`theta_step`], or a control's faulty one.
type Step<R> = fn(Theta<R>, [R; 3], [R; 3], R) -> Theta<R>;

/// `x` at the precision `R`.
fn real<R: Real + Float>(x: f64) -> R {
    <R as spirv_std::num_traits::NumCast>::from(x).expect("a finite f64")
}

/// The point at longitude `lon` and polar radius `rho` on the sphere, north (`w > 0`) or south.
fn point(lon: f64, rho: f64, north: bool) -> [f64; 3] {
    let w = (1.0 - rho * rho).sqrt();
    [rho * lon.cos(), rho * lon.sin(), if north { w } else { -w }]
}

/// `p` at the precision `R`.
fn at<R: Real + Float>(p: [f64; 3]) -> [R; 3] {
    p.map(real)
}

/// `θ̃` along `path` (`path[0]` the IC), stepped by `step` with pole radius `r_pole`: its value after each point,
/// `θ̃(0)` first.
fn run<R: Real + Float>(step: Step<R>, path: &[[R; 3]], r_pole: R) -> Vec<R> {
    let mut theta = Theta::start();
    let mut out = vec![theta.theta];
    for w in path.windows(2) {
        theta = step(theta, w[0], w[1], r_pole);
        out.push(theta.theta);
    }
    out
}

/// The principal value of `d` as dd_integrator §3.7 defines it, written here independently of `kernel::shape::wrap`:
/// `d − 2πk` in (−π, π], so exactly ±π gives +π.
fn principal(d: f64) -> f64 {
    let k = ((d - PI) / TAU).ceil();
    let r = d - k * TAU;
    if r <= -PI {
        r + TAU
    } else {
        r
    }
}

// ── Circulating paths ───────────────────────────────────────────────────────────────────────────────────────────────

/// A latitude circle at polar radius `rho`, from longitude `lon0`, `turns` turns in direction `dir` (±1), in
/// `per_turn` steps a turn.
fn circle(lon0: f64, rho: f64, dir: f64, turns: f64, per_turn: usize) -> Vec<[f64; 3]> {
    let steps = (turns * per_turn as f64).round() as usize;
    (0..=steps)
        .map(|s| point(lon0 + dir * TAU * s as f64 / per_turn as f64, rho, true))
        .collect()
}

/// A great circle tilted `tilt` from the equator, through `(cos lon0, sin lon0, 0)`: it circulates the `w` axis, its
/// polar radius never below `cos tilt`.
fn tilted(lon0: f64, tilt: f64, dir: f64, turns: f64, per_turn: usize) -> Vec<[f64; 3]> {
    let steps = (turns * per_turn as f64).round() as usize;
    let e1 = [lon0.cos(), lon0.sin(), 0.0];
    let e2 = [
        -lon0.sin() * tilt.cos(),
        lon0.cos() * tilt.cos(),
        tilt.sin(),
    ];
    (0..=steps)
        .map(|s| {
            let a = dir * TAU * s as f64 / per_turn as f64;
            [0, 1, 2].map(|c| a.cos() * e1[c] + a.sin() * e2[c])
        })
        .collect()
}

/// `θ̃` along a path circulating the `w` axis `turns` times in direction `dir`: 0 at the start, no step's increment
/// past π/2 (no 2π jump), the total `dir · 2π · turns`, `orbit_count` the completed turns and `retrograde` the
/// direction; and the hold never fires, `θ̃` the same with `r_pole = 0`.
fn check_circulating<R: Real + Float + FloatConst>(
    step: Step<R>,
    path: &[[f64; 3]],
    dir: f64,
    turns: f64,
    tol: f64,
) {
    let path: Vec<[R; 3]> = path.iter().map(|&p| at(p)).collect();
    let theta = run(step, &path, real(R_POLE));
    assert_eq!(theta[0], R::zero(), "θ̃(0) is not 0");
    for (k, w) in theta.windows(2).enumerate() {
        let inc: f64 = (w[1] - w[0]).to_f64().unwrap();
        assert!(
            inc.abs() < FRAC_PI_2,
            "θ̃ jumps by {inc} at step {k}, a 2π jump"
        );
    }
    let last: f64 = theta.last().unwrap().to_f64().unwrap();
    assert!(
        (last - dir * TAU * turns).abs() < tol,
        "θ̃ is {last} after {turns} turns, not {}",
        dir * TAU * turns
    );
    let last32 = last as f32;
    assert_eq!(
        orbit_count(last32),
        turns.floor() as u32,
        "orbit_count is not the path's completed turns"
    );
    assert_eq!(
        retrograde(last32),
        dir < 0.0,
        "retrograde is not the path's direction"
    );
    let unheld = run(step, &path, R::zero());
    assert_eq!(theta, unheld, "the hold fired on a circulating path");
}

/// The circulating cases: latitude circles at polar radii 0.6 and 0.05 (step arc ≈ 0.059 and ≈ 0.0049 rad) and a
/// great circle tilted 60°, each way, from longitudes on both sides of the ±π cut.
fn circulating_cases() -> Vec<(Vec<[f64; 3]>, f64, f64)> {
    let mut cases = Vec::new();
    for lon0 in [0.0, 2.5, PI, -PI + 1e-3, -2.0] {
        for dir in [1.0, -1.0] {
            cases.push((circle(lon0, 0.6, dir, 3.25, 64), dir, 3.25));
            cases.push((circle(lon0, 0.05, dir, 2.5, 64), dir, 2.5));
            cases.push((tilted(lon0, PI / 3.0, dir, 4.75, 96), dir, 4.75));
        }
    }
    cases
}

#[test]
fn theta_unwrap_circulating() {
    for (path, dir, turns) in circulating_cases() {
        check_circulating::<f64>(theta_step, &path, dir, turns, 1e-9);
        check_circulating::<f32>(theta_step, &path, dir, turns, 1e-3);
    }
}

/// A step that adds the raw longitude difference, unwrapped: its first crossing of the ±π cut jumps by 2π.
#[cfg(feature = "controls")]
fn raw_step(theta: Theta<f64>, n_prev: [f64; 3], n: [f64; 3], _r_pole: f64) -> Theta<f64> {
    Theta {
        theta: theta.theta + longitude(n) - longitude(n_prev),
        ..theta
    }
}

negative_control!(
    theta_unwrap_circulating,
    "a step adding the raw longitude difference must jump by 2π at the cut",
    expected = "a 2π jump",
    check_circulating::<f64>(raw_step, &circle(2.5, 0.6, 1.0, 3.25, 64), 1.0, 3.25, 1e-9)
);

// ── The start ───────────────────────────────────────────────────────────────────────────────────────────────────────

/// `θ̃` from a start `start(n(0))`, one step of `π/8` east from each longitude `lon0`: `θ̃(0) = 0`, and the step adds
/// `π/8` whatever `lon0`.
fn check_start(start: fn([f64; 3]) -> Theta<f64>) {
    for k in -16..=16 {
        let lon0 = PI * k as f64 / 16.0;
        let (n0, n1) = (point(lon0, 0.5, true), point(lon0 + PI / 8.0, 0.5, true));
        let t0 = start(n0);
        assert_eq!(
            t0.theta, 0.0,
            "θ̃(0) is {} at n(0)'s longitude {lon0}",
            t0.theta
        );
        let t1 = theta_step(t0, n0, n1, R_POLE);
        assert!(
            (t1.theta - PI / 8.0).abs() < 1e-12,
            "θ̃(0) is {} at n(0)'s longitude {lon0}, after one step of π/8",
            t1.theta - PI / 8.0
        );
    }
}

#[test]
fn theta_unwrap_starts_at_zero() {
    check_start(|_| Theta::start());
    let f32_start: Theta<f32> = Theta::start();
    assert_eq!(
        (f32_start.theta, f32_start.has_frozen),
        (0.0, false),
        "θ̃(0) is not 0 at f32"
    );
}

negative_control!(
    theta_unwrap_starts_at_zero,
    "a θ̃ starting at n(0)'s longitude must fail the start check",
    expected = "θ̃(0) is",
    check_start(|n0| Theta {
        theta: longitude(n0),
        ..Theta::start()
    })
);

// ── The pole passage ────────────────────────────────────────────────────────────────────────────────────────────────

/// A path along the meridian at `lon_in` from polar radius 0.3 into the disc, a wander inside it through longitudes
/// all round, and out along the meridian at `lon_out` to polar radius 0.3; every step's arc at most [`POLE_ARC`]. The
/// path and the index of its last point outside before the disc and of its first point outside after it.
fn passage(lon_in: f64, lon_out: f64, end_inside: bool) -> (Vec<[f64; 3]>, usize, usize) {
    let rho_step = POLE_ARC;
    let mut path = Vec::new();
    let mut rho = 0.3;
    while rho >= R_POLE {
        // Spiral in: the longitude drifts as it approaches, so the last point outside differs from the first.
        path.push(point(lon_in + (0.3 - rho), rho, true));
        rho -= rho_step;
    }
    let last_out = path.len() - 1;
    let stored = lon_in + (0.3 - (rho + rho_step));
    for k in 0..40 {
        path.push(point(stored + 0.35 + 0.7 * k as f64, R_POLE * 0.5, true));
    }
    if end_inside {
        return (path, last_out, usize::MAX);
    }
    let first_out = path.len();
    let mut rho = R_POLE;
    while rho <= 0.3 {
        path.push(point(lon_out, rho, true));
        rho += rho_step;
    }
    (path, last_out, first_out)
}

/// `θ̃` along a pole passage from `lon_in` to `lon_out`: unchanged at every point inside, and on exit exactly
/// `wrap(longitude(exit) − longitude(last point outside))`; for a run ending inside, unchanged from the entry on.
fn check_passage(step: Step<f64>, lon_in: f64, lon_out: f64, end_inside: bool) {
    let (path, last_out, first_out) = passage(lon_in, lon_out, end_inside);
    let theta = run(step, &path, R_POLE);
    let held = theta[last_out];
    let inside_end = if end_inside { path.len() } else { first_out };
    for (k, t) in theta.iter().enumerate().take(inside_end).skip(last_out + 1) {
        assert_eq!(*t, held, "θ̃ changed inside the disc, at point {k}");
    }
    if end_inside {
        return;
    }
    let want = principal(longitude(path[first_out]) - longitude(path[last_out]));
    assert_eq!(
        theta[first_out],
        held + want,
        "the exit adds {}, not wrap(exit − stored) = {want}",
        theta[first_out] - held
    );
}

#[test]
fn theta_unwrap_pole_passage() {
    for (lon_in, lon_out) in [(0.2, 1.4), (2.9, -2.9), (-1.0, 2.0), (0.5, 0.5 + PI - 0.1)] {
        check_passage(theta_step, lon_in, lon_out, false);
        check_passage(theta_step, lon_in, lon_out, true);
    }
}

/// A step with no hold: it differences every consecutive pair, the disc's untrusted longitudes included.
#[cfg(feature = "controls")]
fn unheld_step(theta: Theta<f64>, n_prev: [f64; 3], n: [f64; 3], _r_pole: f64) -> Theta<f64> {
    theta_step(theta, n_prev, n, 0.0)
}

/// A step that, on exit, differences against the first longitude inside the disc rather than the last outside.
#[cfg(feature = "controls")]
fn entry_inside_step(theta: Theta<f64>, n_prev: [f64; 3], n: [f64; 3], r_pole: f64) -> Theta<f64> {
    let next = theta_step(theta, n_prev, n, r_pole);
    if in_pole_disc(n, r_pole) && !in_pole_disc(n_prev, r_pole) {
        return Theta {
            frozen: longitude(n),
            ..next
        };
    }
    next
}

negative_control!(
    theta_unwrap_pole_passage,
    "a step with no hold must change θ̃ inside the disc",
    expected = "θ̃ changed inside the disc",
    check_passage(unheld_step, 0.2, 1.4, false)
);

#[cfg(feature = "controls")]
mod stored_control {
    use super::*;

    negative_control!(
        theta_unwrap_pole_passage,
        "a hold storing the first longitude inside, not the last outside, must fail the exit's delta",
        expected = "not wrap(exit − stored)",
        check_passage(entry_inside_step, 0.2, 1.4, false)
    );
}

// ── Exactly ±π ──────────────────────────────────────────────────────────────────────────────────────────────────────

/// A wrap: [`wrap`], or a control's faulty one.
type Wrap = fn(f64) -> f64;

/// `wrap` at and either side of ±π and ±2π: exactly ±π gives +π; just past +π wraps to just past −π; just inside −π
/// stays; ±2π gives 0.
fn check_wrap(wrap: Wrap) {
    let above_pi = f64::from_bits(PI.to_bits() + 1);
    let above_minus_pi = f64::from_bits((-PI).to_bits() - 1);
    let cases = [
        (PI, PI),
        (-PI, PI),
        (above_pi, above_pi - TAU),
        (above_minus_pi, above_minus_pi),
        (TAU, 0.0),
        (-TAU, 0.0),
        (0.25, 0.25),
        (-0.25, -0.25),
        (3.0 * FRAC_PI_2, -FRAC_PI_2),
        (-3.0 * FRAC_PI_2, FRAC_PI_2),
    ];
    for (d, want) in cases {
        assert_eq!(wrap(d), want, "wrap({d}) adds {}, not {want}", wrap(d));
    }
}

/// Two points at polar radius `scale`, a power of two, whose longitudes differ by exactly π at the precision `R`:
/// `west` on the negative `u` axis, at the longitude the platform's `atan2` gives it (π itself at f64; at f32 the
/// native `atan2` gives the float one below π), and `east` just off the positive `u` axis at that longitude minus π,
/// a difference exact by Sterbenz's lemma, which `atan2` returns unchanged as `y/x` is tiny. `(east, west)`; panics
/// unless their longitudes differ by exactly π.
fn antipodes<R: Real + Float + FloatConst>(scale: R, w: R) -> ([R; 3], [R; 3]) {
    let west = [-scale, R::zero(), w];
    let y = longitude(west) - R::PI();
    let east = [scale, scale * y, w];
    assert_eq!(
        longitude(west) - longitude(east),
        R::PI(),
        "the test's antipodes do not differ by exactly π"
    );
    (east, west)
}

/// A step's, and a passage's, exact ±π differences each add +π, at the precision `R`.
fn check_exact_pi<R: Real + Float + FloatConst>(step: Step<R>) {
    let pi = R::PI();
    let r_pole: R = real(R_POLE);
    // Per step: east → west is +π, west → east −π.
    let (east, west) = antipodes(R::one(), R::zero());
    for (from, to) in [(east, west), (west, east)] {
        let t = step(Theta::start(), from, to, r_pole);
        assert_eq!(
            t.theta, pi,
            "a step of exactly ±π adds {:?}, not +π",
            t.theta
        );
    }
    // A pole passage, entering and leaving at polar radius 1/32, outside the disc, inside at r_pole/2.
    let scale: R = real(1.0 / 32.0);
    let w = Float::sqrt(R::one() - scale * scale);
    let (east, west) = antipodes(scale, w);
    let inside = [R::zero(), r_pole / (R::one() + R::one()), w];
    for (enter, exit) in [(east, west), (west, east)] {
        let t = step(Theta::start(), enter, inside, r_pole);
        let t = step(t, inside, inside, r_pole);
        let t = step(t, inside, exit, r_pole);
        assert_eq!(
            t.theta, pi,
            "a passage of exactly ±π adds {:?}, not +π",
            t.theta
        );
    }
}

#[test]
fn theta_unwrap_exact_pi() {
    check_wrap(wrap::<f64>);
    check_exact_pi::<f64>(theta_step);
    check_exact_pi::<f32>(theta_step);
    let pi32 = std::f32::consts::PI;
    assert_eq!(wrap(pi32), pi32, "wrap(π) at f32 is not +π");
    assert_eq!(wrap(-pi32), pi32, "wrap(−π) at f32 is not +π");
}

/// A wrap into [−π, π): exactly +π gives −π.
#[cfg(feature = "controls")]
fn half_open_low(d: f64) -> f64 {
    if d >= PI {
        d - TAU
    } else if d < -PI {
        d + TAU
    } else {
        d
    }
}

/// A step wrapping into [−π, π).
#[cfg(feature = "controls")]
fn low_step(theta: Theta<f64>, n_prev: [f64; 3], n: [f64; 3], r_pole: f64) -> Theta<f64> {
    let next = theta_step(theta, n_prev, n, r_pole);
    if next.theta - theta.theta == PI {
        return Theta {
            theta: theta.theta - PI,
            ..next
        };
    }
    next
}

negative_control!(
    theta_unwrap_exact_pi,
    "a wrap into [−π, π) must fail at exactly +π",
    expected = "adds",
    check_wrap(half_open_low)
);

#[cfg(feature = "controls")]
mod exact_pi_step_control {
    use super::*;

    negative_control!(
        theta_unwrap_exact_pi,
        "a step adding −π for an exact ±π difference must fail",
        expected = "a step of exactly ±π adds",
        check_exact_pi::<f64>(low_step)
    );
}

// ── The disc's edge ─────────────────────────────────────────────────────────────────────────────────────────────────

/// A float's neighbours, for the disc's edge.
trait Ulp: Real + Float + FloatConst + std::fmt::Debug {
    /// The next float below `self`, `self` positive.
    fn below(self) -> Self;
    /// The next float above `self`, `self` positive.
    fn above(self) -> Self;
}

impl Ulp for f64 {
    fn below(self) -> Self {
        f64::from_bits(self.to_bits() - 1)
    }
    fn above(self) -> Self {
        f64::from_bits(self.to_bits() + 1)
    }
}

impl Ulp for f32 {
    fn below(self) -> Self {
        f32::from_bits(self.to_bits() - 1)
    }
    fn above(self) -> Self {
        f32::from_bits(self.to_bits() + 1)
    }
}

/// The `w ≥ 0` for which the disc's `I² = fma(w, w, rho2)` is exactly 1, near `√(1 − rho2)`: so `r_pole²·I²` is
/// `r_pole²` exactly, and a point's side of the edge is its `ρ²_I`'s.
fn unit_w<R: Ulp>(rho2: R) -> R {
    let mut w = Float::sqrt(R::one() - rho2);
    for _ in 0..16 {
        let i2 = Float::mul_add(w, w, rho2);
        if i2 == R::one() {
            return w;
        }
        w = if i2 > R::one() {
            w.below()
        } else {
            w + (w - w.below())
        };
    }
    panic!("no w puts I² at exactly 1 for ρ²_I = {rho2:?}")
}

/// A shape point `(u, v, w)` whose disc input `fma(v, v, u·u)` is exactly `rho2` and whose `I²` is exactly 1, `rho2`
/// near `r_pole²`: `u` at or just below `√rho2`, `v` the small remainder, tuned to the float.
fn on_rho2<R: Ulp>(rho2: R) -> [R; 3] {
    let mut u = Float::sqrt(rho2);
    for _ in 0..64 {
        if u * u <= rho2 {
            let mut v = Float::sqrt(rho2 - u * u);
            for _ in 0..64 {
                let got = Float::mul_add(v, v, u * u);
                if got == rho2 {
                    return [u, v, unit_w(rho2)];
                }
                if got > rho2 {
                    break;
                }
                v = v + (v - v.below()).max(R::min_positive_value());
            }
        }
        u = u.below();
    }
    panic!("no point has ρ²_I = {rho2:?} exactly")
}

/// The disc's squared edge: a point with `ρ²_I` exactly `r_pole²` (`I² = 1`) is outside, and one with `ρ²_I`
/// the next float below it is inside; both the same scaled by 16, as a multiple of the point.
fn check_squared_edge<R: Ulp>(disc: fn([R; 3], R) -> bool) {
    let r_pole: R = real(R_POLE);
    let r2 = r_pole * r_pole;
    let sixteen: R = real(16.0);
    for (rho2, inside, side) in [
        (r2, false, "exactly r_pole²"),
        (r2.below(), true, "just below r_pole²"),
    ] {
        let n = on_rho2(rho2);
        assert_eq!(
            disc(n, r_pole),
            inside,
            "a point with ρ²_I {side} is {}",
            if inside { "outside" } else { "inside" }
        );
        assert_eq!(
            disc(n.map(|x| x * sixteen), r_pole),
            inside,
            "the unnormalised point with ρ²_I {side} is on the other side"
        );
    }
}

#[test]
fn theta_unwrap_pole_disc_squared() {
    check_squared_edge::<f64>(in_pole_disc);
    check_squared_edge::<f32>(in_pole_disc);
}

/// A closed disc, `ρ²_I ≤ r_pole²·I²`.
#[cfg(feature = "controls")]
fn closed_disc(n: [f64; 3], r_pole: f64) -> bool {
    let rho2 = n[1].mul_add(n[1], n[0] * n[0]);
    rho2 <= r_pole * r_pole * n[2].mul_add(n[2], rho2)
}

negative_control!(
    theta_unwrap_pole_disc_squared,
    "a closed disc must hold a point at exactly r_pole²",
    expected = "with ρ²_I exactly r_pole² is inside",
    check_squared_edge::<f64>(closed_disc)
);

#[cfg(feature = "controls")]
mod squared_edge_control {
    use super::*;

    /// The disc of the next float below `r_pole`.
    fn narrow_disc(n: [f32; 3], r_pole: f32) -> bool {
        in_pole_disc(n, r_pole.below())
    }

    negative_control!(
        theta_unwrap_pole_disc_squared,
        "a disc one float narrower must leave a point just below r_pole² outside",
        expected = "with ρ²_I just below r_pole² is outside",
        check_squared_edge::<f32>(narrow_disc)
    );
}

// ── The disc's input from the configuration ─────────────────────────────────────────────────────────────────────────

/// The mass sets the configuration's disc input is checked at: equal (`M₀₁ = 2/3`), and two unequal, `M₀₁ = 3/4` and
/// `M₀₁ = 0.7`.
const DISC_MASSES: [[f64; 3]; 3] = [[1.0 / 3.0; 3], [0.5, 0.25, 0.25], [0.2, 0.5, 0.3]];

/// A configuration with masses `m` whose shape point lies at polar radius about `eps` from the pole: bodies 0 and 1
/// at (0, 0) and (1, 0), body 2 off their centre of mass where `ρ̃ ⟂ λ̃` and `‖λ̃‖ = (1 + eps)‖ρ̃‖`; then the whole
/// turned by `turn`, scaled by 1.7 and moved by (0.3, −0.7), so no coordinate is 0 or 1.
fn near_pole(m: [f64; 3], eps: f64, turn: f64) -> [[f64; 2]; 3] {
    let (mu_rho, mu_lambda) = (m[0] * m[1] / (m[0] + m[1]), m[2] * (m[0] + m[1]));
    let l = (mu_rho / mu_lambda).sqrt() * (1.0 + eps);
    let x01 = m[1] / (m[0] + m[1]);
    let (c, s) = (turn.cos(), turn.sin());
    [[0.0, 0.0], [1.0, 0.0], [x01, l]].map(|p| {
        [
            1.7 * (c * p[0] - s * p[1]) + 0.3,
            1.7 * (s * p[0] + c * p[1]) - 0.7,
        ]
    })
}

/// Over configurations from the poles to the equator, at each mass set: [`disc_input`]'s `ρ²_I/I²` is the normalised
/// shape point's `n_u² + n_v²`, so the disc decides the side [`shape`]'s point has, away from the edge; at `L⁺`
/// (equal masses) it is inside, and at the collision of 0 and 1 it is `ρ²_I = I²`.
fn check_disc_input(input: fn([[f64; 2]; 3], [f64; 3]) -> DiscInput<f64>) {
    for m in DISC_MASSES {
        for k in 0..400 {
            let eps = 1e-4 * 1.04f64.powi(k);
            let r = near_pole(m, eps, 0.37 * k as f64);
            let n = shape(r, m);
            let d = input(r, m);
            let want = n[0] * n[0] + n[1] * n[1];
            assert!(
                (d.rho2 / d.i2 - want).abs() <= 1e-12 * want.max(1e-6),
                "masses {m:?}, ε {eps}: ρ²_I/I² is {}, not the shape point's {want}",
                d.rho2 / d.i2
            );
            if (want.sqrt() - R_POLE).abs() > 1e-6 {
                assert_eq!(
                    in_disc(d, R_POLE),
                    in_pole_disc(n, R_POLE),
                    "masses {m:?}, ε {eps}: the configuration's disc and the shape point's disagree"
                );
            }
        }
    }
    let h = 3f64.sqrt() / 2.0;
    let l_plus = input([[0.0, 0.0], [1.0, 0.0], [0.5, h]], [1.0 / 3.0; 3]);
    assert!(
        l_plus.rho2 <= 1e-15 * l_plus.i2,
        "L+ is not at the pole: {l_plus:?}"
    );
    let bc01 = input([[0.3, 0.2], [0.3, 0.2], [1.0, -0.4]], [0.5, 0.25, 0.25]);
    assert_eq!(bc01.rho2, bc01.i2, "BC01 is not on the equator: {bc01:?}");
}

/// A configuration of masses `m` near the pole, at the precision `R`, and the `r_pole` whose squared edge it lies on
/// exactly: `r_pole·r_pole·I² == ρ²_I` in `R`'s arithmetic. Searched over the polar radius and the floats near
/// `√(ρ²_I/I²)`.
fn on_edge<R: Ulp>(m: [f64; 3]) -> ([[R; 2]; 3], [R; 3], R) {
    let mr = m.map(real::<R>);
    for k in 0..200 {
        let r = near_pole(m, 0.01 + 1e-5 * k as f64, 0.2).map(|p| p.map(real::<R>));
        let d = disc_input(r, mr);
        let mut r_pole = Float::sqrt(d.rho2 / d.i2);
        for _ in 0..8 {
            r_pole = r_pole.below();
        }
        for _ in 0..16 {
            if r_pole * r_pole * d.i2 == d.rho2 {
                return (r, mr, r_pole);
            }
            r_pole = r_pole.above();
        }
    }
    panic!("no configuration of masses {m:?} lies exactly on a squared edge")
}

/// At each mass set, the configuration exactly on the squared edge, `ρ²_I = r_pole²·I²`, is outside: its step adds
/// its delta, by [`theta_step_config`]. With `ρ²_I` one float below, or the next wider disc, it is inside, held.
fn check_config_edge<R: Ulp>(disc: fn(DiscInput<R>, R) -> bool) {
    for m in DISC_MASSES {
        let (r, mr, r_pole) = on_edge::<R>(m);
        let d = disc_input(r, mr);
        assert!(
            !disc(d, r_pole),
            "masses {m:?}: a configuration with ρ²_I exactly r_pole²·I² is inside"
        );
        let below = DiscInput {
            rho2: d.rho2.below(),
            ..d
        };
        assert!(
            disc(below, r_pole),
            "masses {m:?}: ρ²_I one float below r_pole²·I² is outside"
        );
        // The next r_pole whose squared edge moves: r_pole·r_pole·I² can round to ρ²_I one float above r_pole too.
        let mut wider = r_pole.above();
        while wider * wider * d.i2 == d.rho2 {
            wider = wider.above();
        }
        assert!(
            disc(d, wider),
            "masses {m:?}: the configuration is outside the next wider disc"
        );
        // From the equator, a step onto the edge adds its delta; onto the same point with the next wider disc, nothing.
        let from = [
            [R::zero(), R::zero()],
            [R::one(), R::zero()],
            [R::zero(), R::one()],
        ];
        let step = theta_step_config(Theta::start(), from, r, mr, r_pole);
        let want = wrap(longitude(shape(r, mr)) - longitude(shape(from, mr)));
        assert_eq!(
            step.theta, want,
            "masses {m:?}: the step onto the edge adds {:?}, not its delta",
            step.theta
        );
        let held = theta_step_config(Theta::start(), from, r, mr, wider);
        assert_eq!(
            held,
            theta_step_held(Theta::start(), shape(from, mr), shape(r, mr), false, true),
            "masses {m:?}: the step into the next wider disc is not held"
        );
    }
}

#[test]
fn theta_unwrap_disc_input() {
    check_disc_input(disc_input);
    check_config_edge::<f64>(in_disc);
    check_config_edge::<f32>(in_disc);
}

/// The disc input with the cross-term factor 4 left out: `m₀m₁m₂` for `4m₀m₁m₂`.
#[cfg(feature = "controls")]
fn missing_four(r: [[f64; 2]; 3], m: [f64; 3]) -> DiscInput<f64> {
    let d = disc_input(r, m);
    let m01 = m[0] + m[1];
    let rho = [r[1][0] - r[0][0], r[1][1] - r[0][1]];
    let l = [
        m01 * r[2][0] - (m[0] * r[0][0] + m[1] * r[1][0]),
        m01 * r[2][1] - (m[0] * r[0][1] + m[1] * r[1][1]),
    ];
    let k = m[0] * m[1] * m[2];
    let (dot, cross) = (rho[0] * l[0] + rho[1] * l[1], rho[0] * l[1] - rho[1] * l[0]);
    let u2 = d.rho2 - 4.0 * k * dot * dot;
    let rho2 = u2 + k * dot * dot;
    DiscInput {
        rho2,
        i2: rho2 + k * cross * cross,
    }
}

negative_control!(
    theta_unwrap_disc_input,
    "a disc input without the cross terms' factor 4 must miss the shape point",
    expected = "not the shape point's",
    check_disc_input(missing_four)
);

#[cfg(feature = "controls")]
mod config_edge_control {
    use super::*;

    /// A closed disc, `ρ²_I ≤ r_pole²·I²`.
    fn closed(d: DiscInput<f32>, r_pole: f32) -> bool {
        d.rho2 <= r_pole * r_pole * d.i2
    }

    negative_control!(
        theta_unwrap_disc_input,
        "a closed disc must hold a configuration exactly on the squared edge",
        expected = "exactly r_pole²·I² is inside",
        check_config_edge::<f32>(closed)
    );
}

/// A point at exactly `r_pole` is outside, its step's delta added; the next float below `r_pole` is inside, held. Each
/// point's `I²` is exactly 1.
fn check_edge<R: Ulp>(step: Step<R>) {
    let r_pole: R = real(R_POLE);
    let w = unit_w(r_pole * r_pole);
    let from = [real::<R>(0.5), R::zero(), w];
    let on_edge = [R::zero(), r_pole, w];
    let t = step(Theta::start(), from, on_edge, r_pole);
    assert_eq!(
        t.theta,
        R::FRAC_PI_2(),
        "a point at exactly r_pole is held, not outside"
    );
    let below = r_pole.below();
    let inside = [R::zero(), below, unit_w(below * below)];
    let t = step(Theta::start(), from, inside, r_pole);
    assert_eq!(t.theta, R::zero(), "a point just inside r_pole is not held");
    // Back out, onto the edge on the u axis: the passage adds the wrapped exit-minus-stored, 0.
    let t = step(t, inside, [r_pole, R::zero(), w], r_pole);
    assert_eq!(
        t.theta,
        R::zero(),
        "the edge exit adds {:?}, not 0",
        t.theta
    );
}

#[test]
fn theta_unwrap_pole_boundary() {
    check_edge::<f64>(theta_step);
    check_edge::<f32>(theta_step);
}

/// A step whose disc is closed, `ρ ≤ r_pole`.
#[cfg(feature = "controls")]
fn closed_disc_step(theta: Theta<f64>, n_prev: [f64; 3], n: [f64; 3], r_pole: f64) -> Theta<f64> {
    theta_step(theta, n_prev, n, f64::from_bits(r_pole.to_bits() + 1))
}

negative_control!(
    theta_unwrap_pole_boundary,
    "a closed disc must hold a point at exactly r_pole",
    expected = "a point at exactly r_pole is held",
    check_edge::<f64>(closed_disc_step)
);

// ── An IC inside the disc ───────────────────────────────────────────────────────────────────────────────────────────

/// An IC at longitude 2.0 inside the disc, a wander inside, a first exit along the meridian at `lon_exit`, a turn and
/// a half east at polar radius 0.3, and a second pole passage. `θ̃` is 0 throughout and at the first exit, then
/// counts from the exit longitude, and the second passage adds `wrap(exit − stored)`.
fn check_ic_inside(step: Step<f64>, lon_exit: f64) {
    let mut path: Vec<[f64; 3]> = (0..20)
        .map(|k| point(2.0 + 0.9 * k as f64, R_POLE * 0.4, true))
        .collect();
    let first_exit = path.len();
    let mut rho = R_POLE;
    while rho <= 0.3 {
        path.push(point(lon_exit, rho, true));
        rho += POLE_ARC;
    }
    let circled = path.len();
    path.extend(circle(lon_exit, 0.3, 1.0, 1.5, 128).into_iter().skip(1));
    let (passage, last_out, first_out) = passage(lon_exit + PI + 0.3, lon_exit + 0.4, false);
    let offset = path.len();
    path.extend(passage);
    let theta = run(step, &path, R_POLE);
    for (k, t) in theta.iter().enumerate().take(first_exit + 1) {
        assert_eq!(
            *t, 0.0,
            "θ̃ is {t} at point {k}, inside or at the first exit"
        );
    }
    let turned = theta[circled + 191] - theta[circled - 1];
    assert!(
        (turned - 1.5 * TAU).abs() < 1e-9,
        "θ̃ turned {turned} in a turn and a half from the exit"
    );
    let (last_out, first_out) = (offset + last_out, offset + first_out);
    let want = principal(longitude(path[first_out]) - longitude(path[last_out]));
    assert_eq!(
        theta[first_out],
        theta[last_out] + want,
        "the later passage adds {}, not wrap(exit − stored) = {want}",
        theta[first_out] - theta[last_out]
    );
}

#[test]
fn theta_unwrap_ic_inside() {
    for lon_exit in [-2.5, 0.0, 1.0, PI] {
        check_ic_inside(theta_step, lon_exit);
    }
}

/// A step that, at an IC-inside first exit, differences against the IC's longitude, not the
/// longitude at the first exit: the wrong count.
#[cfg(feature = "controls")]
fn from_ic_step(theta: Theta<f64>, n_prev: [f64; 3], n: [f64; 3], r_pole: f64) -> Theta<f64> {
    let theta = if theta.has_frozen || theta.theta != 0.0 {
        theta
    } else {
        Theta {
            frozen: 2.0,
            has_frozen: true,
            ..theta
        }
    };
    theta_step(theta, n_prev, n, r_pole)
}

negative_control!(
    theta_unwrap_ic_inside,
    "a first exit differencing against the IC's longitude must fail R-392",
    expected = "inside or at the first exit",
    check_ic_inside(from_ic_step, 0.0)
);

// ── The `r_pole` evidence: the longitude's round-off against ρ ──────────────────────────────────────────────────────

/// A small deterministic generator (splitmix64), so the evidence is the same every run.
struct Mix(u64);

impl Mix {
    fn next(&mut self) -> f64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// The masses the evidence uses, `(1/4, 1/4, 1/2)`: exact in binary, and with them the exact longitude of a
/// configuration of dyadic positions is `atan2(√8 ρ·λ, |ρ|² − 2|λ|²)` (μ_ρ = 1/8, μ_λ = 1/4), whose two arguments are
/// exact integers in units of 2⁻⁴⁸.
const MASSES: [f64; 3] = [0.25, 0.25, 0.5];

/// The grids positions are on, as the units' reciprocals: for f32, integers in units of 2⁻²³; for f64, in units of
/// 2⁻⁵¹. Positions stay below 2 in magnitude, so the integers stay below 2²⁴ and 2⁵², exact at their precision, and
/// the f64 ones use its whole significand: on the f32 grid the f64 map would be exact, and measure nothing.
const GRID32: f64 = (1u64 << 23) as f64;
const GRID64: f64 = (1u64 << 51) as f64;

/// A configuration near the shape `point(lon, rho, north)`, rotated by `gamma` and scaled by `scale` (at most 0.8, so
/// every position is below 2 in magnitude), its positions rounded to `grid`: the integer positions.
fn configuration(
    lon: f64,
    rho: f64,
    north: bool,
    gamma: f64,
    scale: f64,
    grid: f64,
) -> [[i64; 2]; 3] {
    let n = point(lon, rho, north);
    // The canonical frame (chart_reference §0.2): n = (cos 2α, sin 2α cos β, sin 2α sin β).
    let alpha = n[0].clamp(-1.0, 1.0).acos() / 2.0;
    let beta = n[2].atan2(n[1]);
    let (c, s) = (gamma.cos(), gamma.sin());
    let rot = |v: [f64; 2]| [scale * (c * v[0] - s * v[1]), scale * (s * v[0] + c * v[1])];
    let (mu_rho, mu_lambda) = (1.0 / 8.0, 1.0 / 4.0);
    let rho_v = rot([alpha.cos() / mu_rho.sqrt(), 0.0]);
    let lam_v = rot([
        alpha.sin() * beta.cos() / mu_lambda.sqrt(),
        alpha.sin() * beta.sin() / mu_lambda.sqrt(),
    ]);
    // Positions (chart_reference §0.2, M = 1): r01 = −m2 λ, r2 = M01 λ, r0 = r01 − (m1/M01) ρ, r1 = r01 + (m0/M01) ρ.
    let r01 = lam_v.map(|x| -MASSES[2] * x);
    let r2 = lam_v.map(|x| (MASSES[0] + MASSES[1]) * x);
    let r0 = [r01[0] - 0.5 * rho_v[0], r01[1] - 0.5 * rho_v[1]];
    let r1 = [r01[0] + 0.5 * rho_v[0], r01[1] + 0.5 * rho_v[1]];
    [r0, r1, r2].map(|r| r.map(|x| (x * grid).round() as i64))
}

/// The configuration's exact longitude, to about 2 ulp, and its exact polar radius `ρ`.
fn exact(n: [[i64; 2]; 3]) -> (f64, f64) {
    let [n0, n1, n2] = n.map(|v| v.map(i128::from));
    let p = [2 * (n1[0] - n0[0]), 2 * (n1[1] - n0[1])];
    let l = [2 * n2[0] - n0[0] - n1[0], 2 * n2[1] - n0[1] - n1[1]];
    let pp = p[0] * p[0] + p[1] * p[1];
    let ll = l[0] * l[0] + l[1] * l[1];
    let x = (pp - 2 * ll) as f64;
    let y = 8f64.sqrt() * (p[0] * l[0] + p[1] * l[1]) as f64;
    (y.atan2(x), x.hypot(y) / (pp + 2 * ll) as f64)
}

/// The longitude `map` gives the configuration on `grid` at the precision `R`.
fn measured<R: Real + Float>(
    n: [[i64; 2]; 3],
    grid: f64,
    map: fn([[R; 2]; 3], [R; 3]) -> [R; 3],
) -> f64 {
    let r = n.map(|v| v.map(|x| real::<R>(x as f64 / grid)));
    longitude(map(r, MASSES.map(real))).to_f64().unwrap()
}

/// One decade of ρ: its bounds, the samples in it, and at each precision the largest longitude error and the largest
/// error × ρ / ε, the error's constant if it grows as ε/ρ.
#[derive(Debug, Default, Clone, Copy)]
struct Row {
    lo: f64,
    count32: usize,
    count64: usize,
    max32: f64,
    c32: f64,
    max64: f64,
    c64: f64,
}

/// The measurement: 4000 configurations per target ρ, at ρ from 10⁻¹ down to 10⁻⁶, binned by their exact ρ into
/// decades, the longitude `map` gives at f32 and f64 against the exact one.
fn measure(
    map32: fn([[f32; 2]; 3], [f32; 3]) -> [f32; 3],
    map64: fn([[f64; 2]; 3], [f64; 3]) -> [f64; 3],
) -> Vec<Row> {
    let mut rows: Vec<Row> = (1..=7)
        .map(|d| Row {
            lo: 10f64.powi(-d),
            ..Row::default()
        })
        .collect();
    let mut mix = Mix(0x5eed_0086);
    for target in [
        1e-1, 3e-2, 1e-2, 3e-3, 1e-3, 3e-4, 1e-4, 3e-5, 1e-5, 3e-6, 1e-6,
    ] {
        for _ in 0..4000 {
            let (lon, gamma) = (TAU * mix.next() - PI, TAU * mix.next());
            let (north, scale) = (mix.next() < 0.5, 0.4 + 0.4 * mix.next());
            for (grid, f32_row) in [(GRID32, true), (GRID64, false)] {
                let n = configuration(lon, target, north, gamma, scale, grid);
                let (lon_exact, rho) = exact(n);
                let Some(row) = rows.iter_mut().find(|r| rho >= r.lo) else {
                    continue;
                };
                if f32_row {
                    let e = principal(measured::<f32>(n, grid, map32) - lon_exact).abs();
                    row.count32 += 1;
                    row.max32 = row.max32.max(e);
                    row.c32 = row.c32.max(e * rho / f64::from(f32::EPSILON));
                } else {
                    let e = principal(measured::<f64>(n, grid, map64) - lon_exact).abs();
                    row.count64 += 1;
                    row.max64 = row.max64.max(e);
                    row.c64 = row.c64.max(e * rho / f64::EPSILON);
                }
            }
        }
    }
    rows
}

/// The evidence's claims, at both precisions: in every decade of ρ holding samples, the error is at most `4·ε/ρ`; and
/// in every decade below 10⁻², at least `ε/(4ρ)`, so the measurement sees the round-off it bounds and grows as 1/ρ
/// (pitfalls §3, "check the measurement can fire"). The table is the evidence for `r_pole`.
fn check_evidence(rows: &[Row]) {
    eprintln!("ρ decade        n f32   max err f32   C f32     n f64   max err f64   C f64   (err ≤ C·ε/ρ)");
    for r in rows {
        eprintln!(
            "[{:.0e}, {:.0e})  {:>7}   {:>11.3e}   {:>5.2}   {:>7}   {:>11.3e}   {:>5.2}",
            r.lo,
            r.lo * 10.0,
            r.count32,
            r.max32,
            r.c32,
            r.count64,
            r.max64,
            r.c64
        );
    }
    for r in rows {
        for (name, count, c) in [("f32", r.count32, r.c32), ("f64", r.count64, r.c64)] {
            if count == 0 {
                continue;
            }
            assert!(
                c <= 4.0,
                "the {name} longitude's error in ρ ∈ [{:.0e}, {:.0e}) is past 4·ε/ρ: C = {c}",
                r.lo,
                r.lo * 10.0
            );
            assert!(
                r.lo >= 1e-2 || c >= 0.25,
                "the {name} longitude's error in ρ ∈ [{:.0e}, {:.0e}) is below ε/(4ρ), C = {c}: the measurement does \
                 not see the round-off",
                r.lo,
                r.lo * 10.0
            );
        }
    }
    for (name, decades) in [
        ("f32", rows.iter().filter(|r| r.count32 > 0).count()),
        ("f64", rows.iter().filter(|r| r.count64 > 0).count()),
    ] {
        assert!(
            decades >= 6,
            "the {name} measurement covers {decades} decades of ρ, not six"
        );
    }
}

#[test]
fn theta_unwrap_r_pole_evidence() {
    check_evidence(&measure(shape::<f32>, shape::<f64>));
}

/// The shape map weighted with the wrong masses, equal thirds, whose `μ_λ/μ_ρ` is 4/3, not 2.
#[cfg(feature = "controls")]
fn unweighted<R: Real + Float>(r: [[R; 2]; 3], _m: [R; 3]) -> [R; 3] {
    let one = R::one();
    let third = one / (one + one + one);
    shape(r, [third, third, third])
}

negative_control!(
    theta_unwrap_r_pole_evidence,
    "a shape map with the wrong masses must fail the round-off bound",
    expected = "is past 4·ε/ρ",
    check_evidence(&measure(unweighted::<f32>, unweighted::<f64>))
);

// ── The shape map's landmarks ───────────────────────────────────────────────────────────────────────────────────────

/// The landmarks for equal masses: the collision of 0 and 1 at (−1, 0, 0), of 1 and 2 at (1/2, √3/2, 0), of 2 and 0
/// at (1/2, −√3/2, 0); `L⁺`, 0 → 1 → 2 anticlockwise, at (0, 0, 1), `L⁻` at (0, 0, −1); a rotated, translated and
/// scaled configuration at the same `n`.
fn check_landmarks(map: fn([[f64; 2]; 3], [f64; 3]) -> [f64; 3]) {
    let m = [1.0 / 3.0; 3];
    let h = 3f64.sqrt() / 2.0;
    let cases = [
        (
            "BC01",
            [[0.3, 0.2], [0.3, 0.2], [1.0, -0.4]],
            [-1.0, 0.0, 0.0],
        ),
        ("BC12", [[0.0, 0.0], [1.0, 0.0], [1.0, 0.0]], [0.5, h, 0.0]),
        ("BC20", [[0.0, 0.0], [1.0, 0.0], [0.0, 0.0]], [0.5, -h, 0.0]),
        ("L+", [[0.0, 0.0], [1.0, 0.0], [0.5, h]], [0.0, 0.0, 1.0]),
        ("L-", [[0.0, 0.0], [1.0, 0.0], [0.5, -h]], [0.0, 0.0, -1.0]),
    ];
    for (name, r, want) in cases {
        let n = map(r, m);
        for c in 0..3 {
            assert!(
                (n[c] - want[c]).abs() < 1e-12,
                "{name} is at {n:?}, not {want:?}"
            );
        }
    }
    let r = [[0.1, -0.7], [0.9, 0.2], [-0.3, 0.5]];
    let m = [0.2, 0.5, 0.3];
    let n = map(r, m);
    let norm = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
    assert!((norm - 1.0).abs() < 1e-12, "|n| is {norm}, not 1");
    let (c, s, k) = (0.6f64.cos(), 0.6f64.sin(), 2.5);
    let moved = r.map(|p| {
        [
            k * (c * p[0] - s * p[1]) + 3.0,
            k * (s * p[0] + c * p[1]) - 1.0,
        ]
    });
    let n2 = map(moved, m);
    for c in 0..3 {
        assert!(
            (n[c] - n2[c]).abs() < 1e-12,
            "a rotated, translated, scaled configuration moves n from {n:?} to {n2:?}"
        );
    }
}

#[test]
fn shape_landmarks() {
    check_landmarks(shape::<f64>);
}

/// The shape map with `w` negated, which puts `L⁺` at the opposite pole.
#[cfg(feature = "controls")]
fn negated_cross(r: [[f64; 2]; 3], m: [f64; 3]) -> [f64; 3] {
    let n = shape(r, m);
    [n[0], n[1], -n[2]]
}

negative_control!(
    shape_landmarks,
    "the shape map with the cross negated must put L+ at the south pole",
    expected = "L+ is at",
    check_landmarks(negated_cross)
);

/// The shape-sphere winding `θ̃`, the shape map and the bring-up variant, written from the spec, not
/// from the code:
/// - `θ̃` (dd_integrator §3.7) is a running accumulator adding the principal-value delta
///   of `atan2(n_v, n_u)` each step, `θ̃(0) = 0` whatever `n(0)`'s longitude; below the pole radius it holds with a
///   frozen reference (the last longitude outside), adding `wrap(exit − stored)` into (−π, π] on exit; a difference of
///   exactly ±π, per step or on exit, adds +π; an IC inside the disc adds nothing at its first exit and counts from the
///   exit longitude; `orbit_count = ⌊|θ̃|/2π⌋` and `retrograde = θ̃ < 0` derived at read (payload §5).
/// - The shape map `n` (dd_integrator §3.7; chart_reference §0.2, §3.1), checked against chart_reference §0.2's
///   canonical-frame decode, whose `n` is `(cos 2α, sin 2α cos β, sin 2α sin β)` by §3.1's forward map, and the
///   landmarks §3.7 lists.
/// - The kernel's debug variants are exactly the bring-up variant, a baked variant selected by type that reads nothing
///   but the sample's index; its output decodes through the normal unpack path to colour_composition Appendix A's
///   pattern, written here from Appendix A's table.
///
/// Every test whose name holds `theta_unwrap` or `debug_variants` runs under the acceptance commands. `r_pole` is a
/// provisional calibration value, 0.01: the rule's tests run at several radii, that value among them, since the rule
/// holds whatever its value. Each test has its negative control.
mod winding_and_shape_map {
    #![allow(non_snake_case)]

    use std::f64::consts::{FRAC_PI_2, PI, TAU};

    use kernel::bringup::{pattern, write_words, BringUp, Variant, VARIANTS};
    use kernel::payload::{
        canonical_nan, orbit_count, retrograde, sim_state_from_ftle, PayloadReal, ReadParams,
        SimStateFTLE, SimStateFTLEOf, FGW_UNBOUND,
    };
    use kernel::shape::{shape, theta_step, Theta};
    use proptest::prelude::*;
    use validation::negative_control;

    // ----- θ̃: the reference written from the requirement -----

    /// One macro-step of `θ̃` at f64: `kernel::shape::theta_step`, or a control's faulty one.
    type Step = fn(Theta<f64>, [f64; 3], [f64; 3], f64) -> Theta<f64>;

    /// `r_pole`'s provisional calibration value, 0.01, and two radii either side of it: the rule is stated for any radius,
    /// so each passage test runs at each.
    const RADII: [f64; 3] = [1e-3, 1e-2, 0.1];

    /// The wrap, written from the rule's words: `d − 2πk` in (−π, π], closed at +π, open at −π.
    fn principal(d: f64) -> f64 {
        let mut x = d;
        while x > PI {
            x -= TAU;
        }
        while x <= -PI {
            x += TAU;
        }
        x
    }

    /// The equatorial longitude `atan2(n_v, n_u)` (dd_integrator §3.7).
    fn lon(n: [f64; 3]) -> f64 {
        n[1].atan2(n[0])
    }

    /// The polar radius `√(n_u² + n_v²)`.
    fn rho(n: [f64; 3]) -> f64 {
        (n[0] * n[0] + n[1] * n[1]).sqrt()
    }

    /// The point on the sphere at longitude `l` and polar radius `r`, in the north (`w > 0`) or south hemisphere.
    fn pt(l: f64, r: f64, north: bool) -> [f64; 3] {
        let w = (1.0 - r * r).max(0.0).sqrt();
        [r * l.cos(), r * l.sin(), if north { w } else { -w }]
    }

    /// `θ̃` after each point of `path` (`path[0]` the IC, `θ̃(0)` first), by `step` with pole radius `r_pole`.
    fn run(step: Step, path: &[[f64; 3]], r_pole: f64) -> Vec<f64> {
        let mut t = Theta::start();
        let mut out = vec![t.theta];
        for w in path.windows(2) {
            t = step(t, w[0], w[1], r_pole);
            out.push(t.theta);
        }
        out
    }

    /// `θ̃` after each point of `path`, by the rule as dd_integrator §3.7 words it: start at 0; a point inside
    /// `ρ < r_pole` adds nothing, and on entering, the last longitude outside is stored; a point outside adds the wrapped
    /// difference from the last trusted longitude (the previous point's, or the stored one on exit); with no trusted
    /// longitude yet (an IC inside, at its first exit), nothing.
    fn expected(path: &[[f64; 3]], r_pole: f64) -> Vec<f64> {
        let mut theta = 0.0;
        let mut trusted: Option<f64> = (rho(path[0]) >= r_pole).then(|| lon(path[0]));
        let mut out = vec![theta];
        for &n in &path[1..] {
            if rho(n) >= r_pole {
                if let Some(reference) = trusted {
                    theta += principal(lon(n) - reference);
                }
                trusted = Some(lon(n));
            }
            out.push(theta);
        }
        out
    }

    /// Round-off bound on a `θ̃` of at most 10⁴ f64 steps of at most π each: 10⁴ · 4π · 2⁻⁵² ≈ 3·10⁻¹¹, rounded up; any 2π
    /// jump, a missed or doubled delta, or a delta from the wrong reference is at least 10⁻³ on these paths.
    const TOL64: f64 = 1e-9;

    /// `θ̃` from `step` along `path` agrees with the rule, point by point, at `r_pole`.
    fn check_path(step: Step, path: &[[f64; 3]], r_pole: f64, what: &str) {
        let got = run(step, path, r_pole);
        let want = expected(path, r_pole);
        for (k, (g, w)) in got.iter().zip(&want).enumerate() {
            assert!(
                (g - w).abs() <= TOL64,
                "{what}: θ̃ after point {k} is {g}, the rule's {w} (r_pole {r_pole})"
            );
        }
    }

    /// A path circulating the `w` axis: `steps` steps from longitude `l0`, a total turning `total` (signed), its polar
    /// radius wobbling about `r0` by `wobble` (never into the disc), in the north or south hemisphere.
    fn circulate(
        l0: f64,
        total: f64,
        steps: usize,
        r0: f64,
        wobble: f64,
        north: bool,
    ) -> Vec<[f64; 3]> {
        (0..=steps)
            .map(|k| {
                let s = k as f64 / steps as f64;
                pt(l0 + total * s, r0 + wobble * (7.0 * TAU * s).sin(), north)
            })
            .collect()
    }

    /// On a circulating path: `θ̃` follows the true turning with no 2π jump; at the end it is the total turning, and the
    /// read side's `orbit_count` and `retrograde` (payload §5), on `θ̃` stored as the f32 payload's `theta`, give the
    /// path's completed turns and its direction; the hold never fires (the same `θ̃` with no disc at all).
    fn check_circulating(step: Step, path: &[[f64; 3]], total: f64, r_pole: f64) {
        let got = run(step, path, r_pole);
        let n = path.len() - 1;
        for (k, g) in got.iter().enumerate() {
            let truth = total * k as f64 / n as f64;
            assert!(
                (g - truth).abs() <= TOL64,
                "θ̃ after point {k} is {g}, the path's turning {truth}: a 2π jump or a lost delta"
            );
        }
        let theta = *got.last().unwrap();
        let no_disc = run(step, path, 0.0);
        assert_eq!(
            got, no_disc,
            "the hold fired on a path circulating away from the poles (r_pole {r_pole})"
        );
        let turns = (total.abs() / TAU).floor() as u32;
        assert_eq!(
            orbit_count(theta as f32),
            turns,
            "orbit_count of θ̃ = {theta} is not the path's {turns} completed turns"
        );
        assert_eq!(
            retrograde(theta as f32),
            total < 0.0,
            "retrograde of θ̃ = {theta} is not the path's direction (turning {total})"
        );
    }

    #[test]
    fn theta_unwrap_circulating_paths() {
        // Fixed cases: both directions, starting on and either side of the ±π cut, north and south, whole and part turns.
        for &(l0, total, north) in &[
            (PI, 3.0 * TAU + 1.0, true),
            (-PI + 1e-9, -(3.0 * TAU + 1.0), true),
            (PI - 1e-9, 2.0 * TAU + 0.5, false),
            (0.0, -(5.0 * TAU + 3.0), false),
            (2.0, 0.75 * TAU, true),
            (-2.5, -0.4 * TAU, true),
        ] {
            for r_pole in RADII {
                let path = circulate(l0, total, 2000, 0.5, 0.3, north);
                check_circulating(theta_step, &path, total, r_pole);
            }
        }
    }

    #[test]
    fn theta_unwrap_circulating_property() {
        check_circulating_property(theta_step);
    }

    /// `check_circulating` over random circulating paths, stepped by `step`.
    fn check_circulating_property(step: Step) {
        // Any start, direction, turn count (fraction kept away from a whole turn, where f32 rounding of θ̃ would decide
        // orbit_count), step count with every step's turning below π, and latitude away from the pole disc.
        let strategy = (
            -PI..=PI,
            prop_oneof![Just(1.0), Just(-1.0)],
            0u32..6,
            0.05f64..0.95,
            16usize..400,
            0.15f64..0.95,
            any::<bool>(),
        );
        validation::prop::run(&strategy, |(l0, dir, k, f, per_turn, r0, north)| {
            let total = dir * TAU * (f64::from(k) + f);
            let steps = ((f64::from(k) + f) * per_turn as f64).ceil() as usize + 1;
            let wobble = (r0 - 0.12).min(0.99 - r0).min(0.1);
            let path = circulate(l0, total, steps, r0, wobble, north);
            check_circulating(step, &path, total, 1e-2);
            Ok(())
        });
    }

    /// A step that adds the raw longitude difference, never wrapped: its first crossing of the ±π cut jumps by 2π.
    #[cfg(feature = "controls")]
    fn unwrapped_step(t: Theta<f64>, a: [f64; 3], b: [f64; 3], _r: f64) -> Theta<f64> {
        Theta {
            theta: t.theta + (lon(b) - lon(a)),
            ..t
        }
    }

    negative_control!(
        theta_unwrap_circulating_paths,
        "a step that does not wrap the longitude difference must fail the circulating path",
        expected = "a 2π jump or a lost delta",
        check_circulating(
            unwrapped_step,
            &circulate(PI, 3.0 * TAU + 1.0, 2000, 0.5, 0.3, true),
            3.0 * TAU + 1.0,
            1e-2
        )
    );

    /// A step whose disc swallows the whole sphere's equatorial band below polar radius 0.6: on a path at polar radius
    /// 0.2–0.8 it holds where it must not.
    #[cfg(feature = "controls")]
    fn wide_disc_step(t: Theta<f64>, a: [f64; 3], b: [f64; 3], r: f64) -> Theta<f64> {
        theta_step(t, a, b, if r > 0.0 { 0.6 } else { r })
    }

    #[cfg(feature = "controls")]
    mod circulating_hold_control {
        use super::*;

        mod property {
            use super::*;

            negative_control!(
            theta_unwrap_circulating_property,
            "a step that does not wrap the longitude difference must fail the random circulating paths",
            expected = "a 2π jump or a lost delta",
            check_circulating_property(unwrapped_step)
        );
        }

        negative_control!(
            theta_unwrap_circulating_paths,
            "a hold that fires away from the poles must fail the circulating path",
            expected = "θ̃ after point",
            check_circulating(
                wide_disc_step,
                &circulate(0.0, 2.0 * TAU + 0.5, 2000, 0.5, 0.3, true),
                2.0 * TAU + 0.5,
                1e-2
            )
        );
    }

    // ----- θ̃(0) = 0 -----

    /// From each starting longitude, `θ̃(0) = 0`, and one step east by 0.25 rad gives `θ̃ = 0.25`: the start's longitude
    /// is never counted. `start` builds the state from `n(0)`.
    fn check_start(start: fn([f64; 3]) -> Theta<f64>) {
        for k in 0..64 {
            let l0 = -PI + TAU * (k as f64 + 0.5) / 64.0;
            let n0 = pt(l0, 0.7, k % 2 == 0);
            let t0 = start(n0);
            assert!(
                t0.theta == 0.0,
                "θ̃(0) is {} at starting longitude {l0}, not 0",
                t0.theta
            );
            let t1 = theta_step(t0, n0, pt(l0 + 0.25, 0.7, k % 2 == 0), 1e-2);
            assert!(
                (t1.theta - 0.25).abs() <= TOL64,
                "θ̃(0) is {} at starting longitude {l0}, not 0: a step of 0.25 gives {}",
                t0.theta,
                t1.theta
            );
        }
    }

    #[test]
    fn theta_unwrap_starts_at_zero() {
        check_start(|_| Theta::start());
        assert_eq!(Theta::<f32>::start().theta, 0.0, "θ̃(0) at f32 is not 0");
    }

    negative_control!(
        theta_unwrap_starts_at_zero,
        "a start at n(0)'s longitude must fail θ̃(0) = 0",
        expected = "θ̃(0) is",
        check_start(|n| Theta {
            theta: lon(n),
            ..Theta::start()
        })
    );

    // ----- The pole passage -----

    /// A pole passage: a spiral in from polar radius 0.3 at `l_in` (the longitude turning as it closes, so the last point
    /// outside is not at the spiral's earlier longitudes), first point inside at another longitude, a wander inside
    /// through every longitude at radii below `r_pole`, out at `l_out` (first point outside at exactly that longitude),
    /// and a spiral out. The path, the last point outside before, and the first point outside after.
    fn passage(l_in: f64, l_out: f64, r_pole: f64, north: bool) -> (Vec<[f64; 3]>, usize, usize) {
        let mut path = Vec::new();
        for k in 0..40 {
            let s = k as f64 / 40.0;
            let r = 0.3 + (1.5 * r_pole - 0.3) * s;
            path.push(pt(l_in - 0.6 * (1.0 - s), r, north));
        }
        path.push(pt(l_in, 1.01 * r_pole, north));
        let last_out = path.len() - 1;
        for k in 0..30 {
            path.push(pt(
                l_in + 1.7 + 0.9 * k as f64,
                r_pole * (0.9 - 0.85 * (k as f64 / 30.0).sin()),
                north,
            ));
        }
        path.push(pt(l_out, r_pole * 1.02, north));
        let first_out = path.len() - 1;
        for k in 1..40 {
            let s = k as f64 / 40.0;
            let r = 1.02 * r_pole + (0.3 - 1.02 * r_pole) * s;
            path.push(pt(l_out + 0.5 * s, r, north));
        }
        (path, last_out, first_out)
    }

    /// Along a passage from `l_in` to `l_out`: `θ̃` is held, bit for bit, from the last point outside through every point
    /// inside, adds exactly `wrap(longitude(first out) − longitude(last out))` on exit, and then follows the rule.
    fn check_passage(step: Step, l_in: f64, l_out: f64, r_pole: f64, north: bool) {
        let (path, last_out, first_out) = passage(l_in, l_out, r_pole, north);
        let got = run(step, &path, r_pole);
        for k in last_out + 1..first_out {
            assert!(
            got[k].to_bits() == got[last_out].to_bits(),
            "inside the disc θ̃ moved: {} at point {k}, {} on entry (l_in {l_in}, l_out {l_out}, r_pole {r_pole})",
            got[k],
            got[last_out]
        );
        }
        let want = principal(lon(path[first_out]) - lon(path[last_out]));
        let added = got[first_out] - got[last_out];
        assert!(
        (added - want).abs() <= TOL64,
        "the exit added {added}, not wrap(exit − stored) = {want} (l_in {l_in}, l_out {l_out}, r_pole {r_pole})"
    );
        check_path(step, &path, r_pole, "pole passage");
    }

    #[test]
    fn theta_unwrap_pole_passage() {
        // Exits on either side of the stored longitude, across the ±π cut, and with raw differences past ±π, where only
        // the wrap gives (−π, π]: 3 → −3 wraps −6 to 2π − 6; 2 → −1.5 wraps −3.5 to 2π − 3.5; −2.9 → 2.9 wraps 5.8.
        let cases = [
            (0.5, 2.5),
            (2.5, 0.5),
            (3.0, -3.0),
            (-3.0, 3.0),
            (2.0, -1.5),
            (-2.9, 2.9),
            (1.0, 1.0),
            (-0.3, 2.6),
        ];
        for r_pole in RADII {
            for (l_in, l_out) in cases {
                for north in [true, false] {
                    check_passage(theta_step, l_in, l_out, r_pole, north);
                }
            }
        }
    }

    #[test]
    fn theta_unwrap_pole_passage_property() {
        check_passage_property(theta_step);
    }

    /// `check_passage` over random entry and exit longitudes, radii and hemispheres, stepped by `step`.
    fn check_passage_property(step: Step) {
        let strategy = (-PI..PI, -PI..PI, 1e-4f64..0.2, any::<bool>());
        validation::prop::run(&strategy, |(l_in, l_out, r_pole, north)| {
            check_passage(step, l_in, l_out, r_pole, north);
            Ok(())
        });
    }

    #[test]
    fn theta_unwrap_run_ending_inside() {
        check_ending_inside(theta_step);
    }

    /// A run that terminates inside the disc adds nothing for that passage (dd_integrator §3.7): θ̃ stays at its value on
    /// entry.
    fn check_ending_inside(step: Step) {
        for r_pole in RADII {
            let (path, last_out, first_out) = passage(2.0, -2.0, r_pole, true);
            let got = run(step, &path[..first_out], r_pole);
            assert_eq!(
                got.last().unwrap().to_bits(),
                got[last_out].to_bits(),
                "a run ending inside the disc moved θ̃"
            );
        }
    }

    /// A step with no hold: it differences every pair of consecutive points, the disc's untrusted ones included.
    #[cfg(feature = "controls")]
    fn unheld(t: Theta<f64>, a: [f64; 3], b: [f64; 3], _r: f64) -> Theta<f64> {
        theta_step(t, a, b, 0.0)
    }

    /// A step that stores the first longitude inside the disc on entering, not the last one outside.
    #[cfg(feature = "controls")]
    fn stores_first_inside(t: Theta<f64>, a: [f64; 3], b: [f64; 3], r: f64) -> Theta<f64> {
        let next = theta_step(t, a, b, r);
        if rho(a) >= r && rho(b) < r {
            return Theta {
                frozen: lon(b),
                has_frozen: true,
                ..next
            };
        }
        next
    }

    /// A step whose exit difference is not wrapped.
    #[cfg(feature = "controls")]
    fn unwrapped_exit(t: Theta<f64>, a: [f64; 3], b: [f64; 3], r: f64) -> Theta<f64> {
        if rho(a) < r && rho(b) >= r && t.has_frozen {
            return Theta {
                theta: t.theta + (lon(b) - t.frozen),
                ..t
            };
        }
        theta_step(t, a, b, r)
    }

    negative_control!(
        theta_unwrap_pole_passage,
        "a step that does not hold inside the disc must fail the pole passage",
        expected = "inside the disc θ̃ moved",
        check_passage(unheld, 0.5, 2.5, 1e-2, true)
    );

    #[cfg(feature = "controls")]
    mod passage_controls {
        use super::*;

        mod property {
            use super::*;

            negative_control!(
                theta_unwrap_pole_passage_property,
                "a step that does not hold inside the disc must fail the random passages",
                expected = "inside the disc θ̃ moved",
                check_passage_property(unheld)
            );
        }

        mod ending_inside {
            use super::*;

            negative_control!(
                theta_unwrap_run_ending_inside,
                "a step that does not hold inside the disc must fail a run ending there",
                expected = "a run ending inside the disc moved θ̃",
                check_ending_inside(unheld)
            );
        }

        negative_control!(
            theta_unwrap_pole_passage,
            "storing the first longitude inside, not the last outside, must fail the exit",
            expected = "not wrap(exit − stored)",
            check_passage(stores_first_inside, 0.5, 2.5, 1e-2, true)
        );

        mod unwrapped {
            use super::*;

            negative_control!(
                theta_unwrap_pole_passage,
                "an exit difference not wrapped into (−π, π] must fail",
                expected = "not wrap(exit − stored)",
                check_passage(unwrapped_exit, 3.0, -3.0, 1e-2, true)
            );
        }
    }

    // ----- The exact-π case -----

    /// Each step, and each pole passage, whose longitude difference is exactly ±π at f64 adds exactly +π.
    fn check_exact_pi(step: Step) {
        // Per step. atan2(0, −1) = π and atan2(−0, −1) = −π exactly; atan2(±1, 0) = ±π/2, whose difference is π exactly.
        let east = [1.0, 0.0, 0.0];
        let west_up = [-1.0, 0.0, 0.0];
        let west_down = [-1.0, -0.0, 0.0];
        let north_v = [0.0, 1.0, 0.0];
        let south_v = [0.0, -1.0, 0.0];
        let pairs = [
            (east, west_up),
            (west_up, east),
            (east, west_down),
            (west_down, east),
            (south_v, north_v),
            (north_v, south_v),
        ];
        for (a, b) in pairs {
            assert_eq!(
                (lon(b) - lon(a)).abs(),
                PI,
                "the test's pair is not exactly π apart"
            );
            let t = step(Theta::start(), a, b, 1e-2);
            assert!(
                t.theta == PI,
                "a step from {a:?} to {b:?}, longitude difference {}, adds {}, not +π",
                lon(b) - lon(a),
                t.theta
            );
        }
        // A pole passage: stored and exit longitudes exactly π apart, at polar radius 1/4 (exact), outside a disc of
        // radius 1/8; inside it, the pole itself and a point at another longitude.
        let r: f64 = 0.25;
        let r_pole = 0.125;
        let w = (1.0 - r * r).sqrt();
        let e = [r, 0.0, w];
        let wu = [-r, 0.0, w];
        let wd = [-r, -0.0, w];
        let pole = [0.0, 0.0, 1.0];
        for (enter, exit) in [(e, wu), (wu, e), (e, wd), (wd, e)] {
            let inside = [0.05, -0.03, w];
            assert!(
                rho(inside) < r_pole && rho(enter) >= r_pole,
                "the test's passage is not through the disc"
            );
            let t = step(Theta::start(), enter, pole, r_pole);
            let t = step(t, pole, inside, r_pole);
            let t = step(t, inside, exit, r_pole);
            assert!(
                t.theta == PI,
                "a passage stored at {} and leaving at {} adds {}, not +π",
                lon(enter),
                lon(exit),
                t.theta
            );
        }
    }

    #[test]
    fn theta_unwrap_exact_pi() {
        check_exact_pi(theta_step);
        // At f32 the step's own arithmetic: ±π/2 are exact at f32 too, and their difference is f32's π, which adds +π.
        let s = theta_step::<f32>(Theta::start(), [0.0, 1.0, 0.0], [0.0, -1.0, 0.0], 1e-2);
        assert_eq!(
            s.theta,
            std::f32::consts::PI,
            "f32: a step of −π adds {}",
            s.theta
        );
        let s = theta_step::<f32>(Theta::start(), [0.0, -1.0, 0.0], [0.0, 1.0, 0.0], 1e-2);
        assert_eq!(
            s.theta,
            std::f32::consts::PI,
            "f32: a step of +π adds {}",
            s.theta
        );
        // The f32 longitude of the negative u axis, for the review (atan2f's rounding of π).
        eprintln!(
            "f32 atan2(+0, −1) = {:e}, f32 π = {:e}",
            0.0f32.atan2(-1.0),
            std::f32::consts::PI
        );
    }

    /// A step that wraps into [−π, π): an exact ±π adds −π.
    #[cfg(feature = "controls")]
    fn low_wrap(t: Theta<f64>, a: [f64; 3], b: [f64; 3], r: f64) -> Theta<f64> {
        let next = theta_step(t, a, b, r);
        if next.theta - t.theta == PI {
            return Theta {
                theta: t.theta - PI,
                ..next
            };
        }
        next
    }

    /// A step that adds `d` itself for an exact ±π, so −π stays −π.
    #[cfg(feature = "controls")]
    fn signed_pi(t: Theta<f64>, a: [f64; 3], b: [f64; 3], r: f64) -> Theta<f64> {
        let next = theta_step(t, a, b, r);
        if rho(b) >= r && rho(a) >= r && lon(b) - lon(a) == -PI {
            return Theta {
                theta: t.theta - PI,
                ..next
            };
        }
        next
    }

    negative_control!(
        theta_unwrap_exact_pi,
        "a wrap into [−π, π) must fail the exact-π case",
        expected = "not +π",
        check_exact_pi(low_wrap)
    );

    #[cfg(feature = "controls")]
    mod exact_pi_control {
        use super::*;

        negative_control!(
            theta_unwrap_exact_pi,
            "a step keeping −π as −π must fail the exact-π case",
            expected = "not +π",
            check_exact_pi(signed_pi)
        );
    }

    // ----- The disc's edge -----

    /// `ρ = r_pole` exactly is outside (the disc is `ρ < r_pole`): a step to it adds its delta.
    fn check_edge(step: Step) {
        let r_pole = 0.5;
        let w = (0.75f64).sqrt();
        let a = pt(0.3, 0.6, true);
        let on_edge = [0.5, 0.0, w];
        assert_eq!(rho(on_edge), r_pole, "the test's point is not on the edge");
        let t = step(Theta::start(), a, on_edge, r_pole);
        assert!(
            (t.theta - (-0.3)).abs() <= TOL64,
            "a step to ρ = r_pole adds {}, not its delta −0.3: the edge is outside",
            t.theta
        );
    }

    #[test]
    fn theta_unwrap_disc_edge() {
        check_edge(theta_step);
    }

    negative_control!(
        theta_unwrap_disc_edge,
        "a closed disc, ρ ≤ r_pole, must fail the edge",
        expected = "the edge is outside",
        check_edge(|t, a, b, r| theta_step(t, a, b, r * (1.0 + 1e-12)))
    );

    // ----- An IC inside the disc -----

    /// An IC inside the disc at longitude `l_ic` (or on the pole itself), a wander inside, a first exit at `l_exit`, one
    /// and a quarter turns east outside, and a second passage: `θ̃` is 0 through the first exit, then follows the rule
    /// (counting from the exit longitude), the second passage adding `wrap(exit − stored)`.
    fn check_ic_inside(step: Step, l_ic: f64, l_exit: f64, on_pole: bool, r_pole: f64) {
        let mut path = vec![if on_pole {
            [0.0, 0.0, 1.0]
        } else {
            pt(l_ic, 0.5 * r_pole, true)
        }];
        for k in 0..20 {
            path.push(pt(l_ic + 2.1 * k as f64, r_pole * 0.6, true));
        }
        path.push(pt(l_exit, 1.05 * r_pole, true));
        let first_exit = path.len() - 1;
        for k in 1..=500 {
            let s = k as f64 / 500.0;
            path.push(pt(
                l_exit + 1.25 * TAU * s,
                1.05 * r_pole + (0.4 - 1.05 * r_pole) * (PI * s).sin(),
                true,
            ));
        }
        let tail = passage(lon(*path.last().unwrap()), l_exit - 2.0, r_pole, true).0;
        path.extend(tail);
        let got = run(step, &path, r_pole);
        for (k, g) in got.iter().enumerate().take(first_exit + 1) {
            assert!(
                *g == 0.0,
                "an IC inside the disc: θ̃ is {g} at point {k}, at or before its first exit, not 0"
            );
        }
        let after = got[first_exit + 500];
        assert!(
        (after - 1.25 * TAU).abs() <= TOL64,
        "an IC inside the disc: θ̃ is {after} after 1.25 turns from the exit, not counted from the exit longitude"
    );
        check_path(step, &path, r_pole, "IC inside the disc");
    }

    #[test]
    fn theta_unwrap_ic_inside() {
        for r_pole in RADII {
            for (l_ic, l_exit) in [(2.0, -2.0), (-1.0, 1.0), (3.1, -3.1), (0.0, PI)] {
                for on_pole in [false, true] {
                    check_ic_inside(theta_step, l_ic, l_exit, on_pole, r_pole);
                }
            }
        }
    }

    /// A step that, at an IC-inside first exit, adds the wrapped difference from the IC's longitude, which the rule
    /// rejects: an IC inside the disc has no trusted longitude.
    #[cfg(feature = "controls")]
    fn from_ic(t: Theta<f64>, a: [f64; 3], b: [f64; 3], r: f64) -> Theta<f64> {
        if !t.has_frozen && rho(a) < r && rho(b) >= r && t.theta == 0.0 {
            return Theta {
                theta: principal(lon(b) - 2.0),
                ..t
            };
        }
        theta_step(t, a, b, r)
    }

    negative_control!(
        theta_unwrap_ic_inside,
        "a first exit that differences against the IC's longitude must fail",
        expected = "not 0",
        check_ic_inside(from_ic, 2.0, -2.0, false, 1e-2)
    );

    // ----- Derived at read (payload §5) -----

    /// `orbit_count = ⌊|θ̃|/2π⌋` and `retrograde = θ̃ < 0`, through the generated unpack of a `SimStateFTLE` holding `θ̃`.
    fn check_derived(read: fn(f32) -> (u32, bool)) {
        let cases: [(f32, u32, bool); 8] = [
            (0.0, 0, false),
            (1.0, 0, false),
            (-1.0, 0, true),
            (6.2, 0, false),
            (6.3, 1, false),
            (-6.3, 1, true),
            ((3.0 * TAU + 0.5) as f32, 3, false),
            (-(7.0 * TAU + 2.0) as f32, 7, true),
        ];
        for (theta, count, retro) in cases {
            assert_eq!(
                read(theta),
                (count, retro),
                "θ̃ = {theta}: (orbit_count, retrograde) is not ({count}, {retro})"
            );
        }
    }

    /// `θ̃` stored in a fresh `SimStateFTLE` and read through `sim_state_from_ftle`.
    fn read_through_unpack(theta: f32) -> (u32, bool) {
        let s = SimStateFTLE {
            theta,
            ..SimStateFTLE::default()
        };
        let params = ReadParams {
            dt_macro: 1.0,
            delta_0: 1.0,
            n_renorm: 0,
            horizon_steps: 1,
        };
        let read = sim_state_from_ftle(
            &s,
            FGW_UNBOUND,
            false,
            canonical_nan(),
            false,
            [1.0 / 3.0; 3],
            &params,
        );
        (read.orbit_count, read.retrograde)
    }

    #[test]
    fn theta_unwrap_derived_at_read() {
        check_derived(read_through_unpack);
        // End to end: 2.6 turns clockwise, θ̃ accumulated at f64, stored at f32, read: 2 turns, retrograde.
        let path = circulate(1.0, -2.6 * TAU, 1200, 0.6, 0.2, true);
        let theta = *run(theta_step, &path, 1e-2).last().unwrap();
        assert_eq!(
            read_through_unpack(theta as f32),
            (2, true),
            "2.6 turns clockwise read wrongly"
        );
    }

    negative_control!(
        theta_unwrap_derived_at_read,
        "a retrograde read as θ̃ > 0 must fail",
        expected = "(orbit_count, retrograde) is not",
        check_derived(|t| {
            let (c, r) = read_through_unpack(t);
            (c, !r)
        })
    );

    // ----- The shape map (dd_integrator §3.7; chart_reference §0.2, §3.1) -----

    /// chart_reference §0.2's canonical-frame decode at `(α, β)` with masses `m` (summing to 1), then rotated by `g`,
    /// scaled by `sc` and translated by `t`: the bodies' positions.
    fn decode(alpha: f64, beta: f64, m: [f64; 3], g: f64, sc: f64, t: [f64; 2]) -> [[f64; 2]; 3] {
        let m01 = m[0] + m[1];
        let mu_rho = m[0] * m[1] / m01;
        let mu_lambda = m[2] * m01;
        let rt = [alpha.cos(), 0.0];
        let lt = [alpha.sin() * beta.cos(), alpha.sin() * beta.sin()];
        let rho_v = [rt[0] / mu_rho.sqrt(), rt[1] / mu_rho.sqrt()];
        let lam = [lt[0] / mu_lambda.sqrt(), lt[1] / mu_lambda.sqrt()];
        let r01 = [-m[2] * lam[0], -m[2] * lam[1]];
        let r2 = [m01 * lam[0], m01 * lam[1]];
        let r0 = [
            r01[0] - m[1] / m01 * rho_v[0],
            r01[1] - m[1] / m01 * rho_v[1],
        ];
        let r1 = [
            r01[0] + m[0] / m01 * rho_v[0],
            r01[1] + m[0] / m01 * rho_v[1],
        ];
        let place = |p: [f64; 2]| {
            [
                sc * (g.cos() * p[0] - g.sin() * p[1]) + t[0],
                sc * (g.sin() * p[0] + g.cos() * p[1]) + t[1],
            ]
        };
        [place(r0), place(r1), place(r2)]
    }

    /// `‖a − b‖∞ ≤ tol`, else a panic naming `what`.
    fn close(a: [f64; 3], b: [f64; 3], tol: f64, what: &str) {
        let d = (0..3).map(|k| (a[k] - b[k]).abs()).fold(0.0, f64::max);
        assert!(d <= tol, "{what}: n = {a:?}, expected {b:?} (off by {d:e})");
    }

    /// The shape map against the decode's `n = (cos 2α, sin 2α cos β, sin 2α sin β)` (§3.1 on §0.2's `ρ̃`, `λ̃`), for any
    /// masses, rotation, scale and translation; and the landmarks of dd_integrator §3.7 at equal masses.
    fn check_shape(map: fn([[f64; 2]; 3], [f64; 3]) -> [f64; 3]) {
        let third = 1.0 / 3.0;
        let eq = [third; 3];
        let s3 = 3f64.sqrt();
        // Landmarks: collisions 01, 12, 20; Euler 2-in-the-middle (−b₀₁); L⁺ (0 → 1 → 2 anticlockwise) and L⁻.
        type Landmark = ([[f64; 2]; 3], [f64; 3], &'static str);
        let landmarks: [Landmark; 6] = [
            (
                [[0.3, 0.2], [0.3, 0.2], [1.1, -0.4]],
                [-1.0, 0.0, 0.0],
                "collision 01",
            ),
            (
                [[0.0, 0.0], [1.0, 0.5], [1.0, 0.5]],
                [0.5, s3 / 2.0, 0.0],
                "collision 12",
            ),
            (
                [[0.0, 0.0], [1.0, 0.5], [0.0, 0.0]],
                [0.5, -s3 / 2.0, 0.0],
                "collision 20",
            ),
            (
                [[-1.0, 0.0], [1.0, 0.0], [0.0, 0.0]],
                [1.0, 0.0, 0.0],
                "Euler e01 = −b01",
            ),
            (
                [[0.0, 0.0], [1.0, 0.0], [0.5, s3 / 2.0]],
                [0.0, 0.0, 1.0],
                "L+",
            ),
            (
                [[0.0, 0.0], [1.0, 0.0], [0.5, -s3 / 2.0]],
                [0.0, 0.0, -1.0],
                "L−",
            ),
        ];
        for (r, want, what) in landmarks {
            close(map(r, eq), want, 1e-12, what);
        }
        let strategy = (
            0.02f64..1.0,
            0.02f64..1.0,
            0.02f64..1.0,
            0.01f64..(FRAC_PI_2 - 0.01),
            -PI..PI,
            -PI..PI,
            0.1f64..10.0,
            (-5.0f64..5.0, -5.0f64..5.0),
        );
        validation::prop::run(&strategy, |(a, b, c, alpha, beta, g, sc, (tx, ty))| {
            let total = a + b + c;
            let m = [a / total, b / total, c / total];
            let r = decode(alpha, beta, m, g, sc, [tx, ty]);
            let want = [
                (2.0 * alpha).cos(),
                (2.0 * alpha).sin() * beta.cos(),
                (2.0 * alpha).sin() * beta.sin(),
            ];
            // The positions are O(10) and the map is a ratio of quadratics; f64 round-off is far below 10⁻⁹.
            close(map(r, m), want, 1e-9, "the decode's n");
            Ok(())
        });
    }

    #[test]
    fn theta_unwrap_shape_map() {
        check_shape(shape::<f64>);
    }

    negative_control!(
    theta_unwrap_shape_map,
    "a shape map with the cross negated (chart_reference §3.1's superseded version) must fail L+",
    expected = "L+",
    check_shape(|r, m| {
        let n = shape::<f64>(r, m);
        [n[0], n[1], -n[2]]
    })
);

    #[cfg(feature = "controls")]
    mod shape_weight_control {
        use super::*;

        negative_control!(
            theta_unwrap_shape_map,
            "a shape map weighting every configuration as equal masses must fail at unequal masses",
            expected = "the decode's n",
            check_shape(|r, _m| shape::<f64>(r, [1.0 / 3.0; 3]))
        );
    }

    // ----- The bring-up variant (colour_composition Appendix A) -----

    /// Appendix A's pattern for sample `i`, from its table: the 31 real slots `32·i + k` in the ledger's member order, and
    /// `packed_a`, `packed_b`, `times`, `total_substeps`, `closure_step`, `_reserved` as words. `packed_a`'s bits by the
    /// payload's §2 layout: `state` 0–2, `detail` 3–4, `saturated` 5, `dmin_pair` 6–7, `last_symbol` 8–9, reserved 10–15
    /// zero, `d_min` 16–31 unset, f16 +∞ (`0x7c00`).
    struct Expected {
        reals: [f64; 31],
        packed_a: u32,
        packed_b: u32,
        times: u32,
        total_substeps: u32,
        closure_step: u16,
        reserved: u16,
    }

    fn appendix_a(i: u32) -> Expected {
        let j = i % 65536;
        let mut reals = [0.0; 31];
        for (k, r) in reals.iter_mut().enumerate() {
            *r = 32.0 * f64::from(i) + k as f64;
        }
        Expected {
            reals,
            packed_a: (i % 6)
                | ((i / 2 % 4) << 3)
                | ((i / 8 % 2) << 5)
                | ((i / 16 % 4) << 6)
                | ((i / 64 % 4) << 8)
                | (0x7c00 << 16),
            packed_b: 0,
            times: j | ((65535 - j) << 16),
            total_substeps: i,
            closure_step: j as u16,
            reserved: 0,
        }
    }

    /// The real slots of `s` in the ledger's member order, `r[b][c]` at `2b + c`.
    fn slots<R: PayloadReal + Copy + Into<f64>>(s: &SimStateFTLEOf<R>) -> [f64; 31] {
        let mut out = [0.0; 31];
        let vecs = [s.r, s.p, s.r_sh, s.p_sh];
        for (v, block) in vecs.iter().enumerate() {
            for b in 0..3 {
                for c in 0..2 {
                    out[6 * v + 2 * b + c] = block[b][c].into();
                }
            }
        }
        let scalars = [s.S, s.theta, s.mean_y, s.C_ty, s.E_0, s.Lz_0, s.closure_min];
        for (k, x) in scalars.iter().enumerate() {
            out[24 + k] = (*x).into();
        }
        out
    }

    /// `s`, sample `i`'s stored state, is Appendix A's pattern: every real slot and every word, and read through the
    /// generated unpack (lowering Part 3a) each decoded field Appendix A's.
    fn check_sample<R: PayloadReal + Copy + Into<f64>>(
        i: u32,
        s: &SimStateFTLEOf<R>,
        narrow: &SimStateFTLE,
    ) {
        let e = appendix_a(i);
        let got = slots(s);
        for (k, (g, w)) in got.iter().zip(&e.reals).enumerate() {
            assert!(
                g == w,
                "sample {i}: real slot {k} holds {g}, not Appendix A's {w}"
            );
        }
        let words = [
            ("packed_a", s.packed_a, e.packed_a),
            ("packed_b", s.packed_b, e.packed_b),
            ("times", s.times, e.times),
            ("total_substeps", s.total_substeps, e.total_substeps),
            (
                "closure_step",
                u32::from(s.closure_step),
                u32::from(e.closure_step),
            ),
            ("_reserved", u32::from(s._reserved), u32::from(e.reserved)),
        ];
        for (name, g, w) in words {
            assert!(
                g == w,
                "sample {i}: `{name}` is {g:#x}, not Appendix A's {w:#x}"
            );
        }
        let params = ReadParams {
            dt_macro: 1.0,
            delta_0: 1.0,
            n_renorm: 0,
            horizon_steps: 65535,
        };
        let read = sim_state_from_ftle(
            narrow,
            FGW_UNBOUND,
            false,
            canonical_nan(),
            false,
            [1.0 / 3.0; 3],
            &params,
        );
        let j = i % 65536;
        let decoded = [
            ("state", read.state, i % 6),
            ("detail", read.detail, i / 2 % 4),
            ("saturated", u32::from(read.saturated), i / 8 % 2),
            ("dmin_pair", read.dmin_pair, i / 16 % 4),
            ("last_symbol", read.last_symbol, i / 64 % 4),
            ("t_end_step", read.t_end_step, j),
            ("t_dmin_step", read.t_dmin_step, 65535 - j),
            ("total_substeps", read.total_substeps, i),
            ("closure_step", read.closure_step, j),
        ];
        for (name, g, w) in decoded {
            assert!(
                g == w,
                "sample {i}: decoded `{name}` is {g}, not Appendix A's {w}"
            );
        }
        assert!(
            read.d_min == f32::INFINITY,
            "sample {i}: decoded d_min is {}, not unset (+∞)",
            read.d_min
        );
        assert!(
            read.dE_max.to_bits() == 0 && read.dLz_max.to_bits() == 0,
            "sample {i}: decoded drift maxima are {} and {}, not +0",
            read.dE_max,
            read.dLz_max
        );
        let decoded_reals = [
            (read.r[0][0], 0),
            (read.r[2][1], 5),
            (read.p[0][0], 6),
            (read.p[2][1], 11),
            (read.S, 24),
            (read.theta, 25),
            (read.mean_y, 26),
            (read.C_ty, 27),
            (read.E_0, 28),
            (read.Lz_0, 29),
            (read.closure_min, 30),
        ];
        for (g, k) in decoded_reals {
            assert!(
                f64::from(g) == e.reals[k],
                "sample {i}: decoded real slot {k} is {g}, not Appendix A's {}",
                e.reals[k]
            );
        }
    }

    /// The samples checked: every packed field's full cycle (0–255), `j`'s wrap at 2¹⁶, and the last sample the pattern
    /// is exact for at f32, 2¹⁹ − 1.
    fn indices() -> Vec<u32> {
        let mut v: Vec<u32> = (0..256).collect();
        v.extend([65534, 65535, 65536, 65537, 300_001, (1 << 19) - 1]);
        v
    }

    /// The f64 native instantiation, narrowed (exactly: every value is an integer below 2²⁴) for the unpack.
    fn narrow(s: &SimStateFTLEOf<f64>) -> SimStateFTLE {
        let v = |a: [[f64; 2]; 3]| a.map(|p| p.map(|x| x as f32));
        SimStateFTLE {
            r: v(s.r),
            p: v(s.p),
            r_sh: v(s.r_sh),
            p_sh: v(s.p_sh),
            S: s.S as f32,
            theta: s.theta as f32,
            mean_y: s.mean_y as f32,
            C_ty: s.C_ty as f32,
            E_0: s.E_0 as f32,
            Lz_0: s.Lz_0 as f32,
            packed_a: s.packed_a,
            packed_b: s.packed_b,
            times: s.times,
            total_substeps: s.total_substeps,
            closure_min: s.closure_min as f32,
            closure_step: s.closure_step,
            _reserved: s._reserved,
            ..SimStateFTLE::default()
        }
    }

    /// Both instantiations of the bring-up writer, f64 and f32, are Appendix A's pattern at every checked sample.
    fn check_variant(
        f64_writer: fn(u32) -> SimStateFTLEOf<f64>,
        f32_writer: fn(u32) -> SimStateFTLE,
    ) {
        for i in indices() {
            let s64 = f64_writer(i);
            check_sample(i, &s64, &narrow(&s64));
            let s32 = f32_writer(i);
            check_sample(i, &s32, &s32);
        }
    }

    #[test]
    fn debug_variants_exactly_the_bring_up_mode() {
        // One debug mode; UV, DECODE and ROUNDTRIP are not kernel variants.
        assert_eq!(
            VARIANTS.len(),
            1,
            "the kernel has {} variants listed, not the bring-up mode alone",
            VARIANTS.len()
        );
        let debug: Vec<&str> = VARIANTS.iter().filter(|v| v.1).map(|v| v.0).collect();
        assert_eq!(
            debug,
            vec![BringUp::NAME],
            "the kernel's debug variants are {debug:?}"
        );
        assert_eq!(
            (BringUp::NAME, <BringUp as Variant>::DEBUG),
            ("bring_up", true),
            "the bring-up variant is not a debug mode by its type"
        );
        for name in ["uv", "decode", "roundtrip", "round_trip"] {
            assert!(
                !VARIANTS.iter().any(|v| v.0.to_lowercase().contains(name)),
                "`{name}` is a kernel variant"
            );
        }
        // Selected by its type, baked; the writer's inputs are the sample's index alone (and the output buffer), so
        // no flags word, `DEBUG_MODE` bit or uniform can reach it. A signature change fails this at compile time.
        let _native: fn(u32) -> SimStateFTLEOf<f64> = pattern::<f64>;
        let _words: fn(u32, &mut [u32]) = write_words;
        check_variant(pattern::<f64>, pattern::<f32>);
    }

    negative_control!(
        debug_variants_exactly_the_bring_up_mode,
        "a writer one slot off must fail Appendix A's pattern (pitfalls §9)",
        expected = "not Appendix A's",
        check_variant(
            |i| {
                let mut s = pattern::<f64>(i);
                s.theta = s.S;
                s
            },
            pattern::<f32>
        )
    );

    #[cfg(feature = "controls")]
    mod variant_controls {
        use super::*;

        negative_control!(
            debug_variants_exactly_the_bring_up_mode,
            "a reserved bit of packed_a set must fail, though the unpack masks it",
            expected = "`packed_a` is",
            check_variant(pattern::<f64>, |i| {
                let mut s = pattern::<f32>(i);
                s.packed_a |= 1 << 12;
                s
            })
        );

        mod times_control {
            use super::*;

            negative_control!(
                debug_variants_exactly_the_bring_up_mode,
                "times with its halves swapped must fail",
                expected = "not Appendix A's",
                check_variant(
                    |i| {
                        let mut s = pattern::<f64>(i);
                        s.times = s.times.rotate_left(16);
                        s
                    },
                    pattern::<f32>
                )
            );
        }
    }
}

/// Tests, second round: `θ̃`'s pole hold stepped from the configuration, the form the kernel steps
/// by (`theta_step_config`), written from the requirements, not from the code:
/// - The unwrap (dd_integrator §3.7): `θ̃` starts at 0, adds the principal-value delta of
///   `atan2(n_v, n_u)` each step, and inside the pole disc `√(n_u² + n_v²) < r_pole` holds with the last longitude
///   outside frozen, adding `wrap(exit − stored)` on exit; an IC inside adds nothing at its first exit. The disc is
///   strict: a point at exactly `r_pole` is outside, and one a hair inside is held.
/// - The pole hold: the hold fires on a pole passage and never on a path circulating the `w` axis away from the
///   poles, at the shared kernel's two precisions, f32 and f64.
///
/// The configurations are chart_reference §0.2's canonical-frame decode of a chosen shape point, rotated, scaled and
/// translated, so the rule is evaluated on the chosen point `n` itself, never on the code's `shape`. Masses sum to 1
/// (`M = 1`, chart_reference §0.2). Every test name holds `theta_unwrap`, so `cargo test -p kernel theta_unwrap` runs
/// it. Each test has its negative control.
mod pole_hold_config {
    #![allow(non_snake_case)]

    use std::f64::consts::{FRAC_PI_2, PI, TAU};

    #[cfg(feature = "controls")]
    use kernel::shape::{disc_input, in_disc, theta_step_held};
    use kernel::shape::{shape, theta_step_config, Theta};
    use validation::negative_control;

    // ----- The rule, written from its statement: the pole hold, and an IC inside the disc -----

    /// The rule's wrap: `d − 2πk` in (−π, π].
    fn principal(d: f64) -> f64 {
        let mut x = d;
        while x > PI {
            x -= TAU;
        }
        while x <= -PI {
            x += TAU;
        }
        x
    }

    /// The longitude `atan2(n_v, n_u)`.
    fn lon(n: [f64; 3]) -> f64 {
        n[1].atan2(n[0])
    }

    /// The polar radius `√(n_u² + n_v²)`.
    fn rho(n: [f64; 3]) -> f64 {
        (n[0] * n[0] + n[1] * n[1]).sqrt()
    }

    /// The shape point at longitude `l` and polar radius `r`, north (`w > 0`) or south.
    fn pt(l: f64, r: f64, north: bool) -> [f64; 3] {
        let w = (1.0 - r * r).max(0.0).sqrt();
        [r * l.cos(), r * l.sin(), if north { w } else { -w }]
    }

    /// `θ̃` after each point of a path of shape points, by the rule's words.
    fn expected(path: &[[f64; 3]], r_pole: f64) -> Vec<f64> {
        let mut theta = 0.0;
        let mut trusted: Option<f64> = (rho(path[0]) >= r_pole).then(|| lon(path[0]));
        let mut out = vec![theta];
        for &n in &path[1..] {
            if rho(n) >= r_pole {
                if let Some(reference) = trusted {
                    theta += principal(lon(n) - reference);
                }
                trusted = Some(lon(n));
            }
            out.push(theta);
        }
        out
    }

    // ----- Configurations from shape points (chart_reference §0.2, §3.1) -----

    /// chart_reference §0.2's canonical-frame decode at `(α, β)`, masses `m` summing to 1, rotated by `g`, scaled by `sc`
    /// and translated by `t`. Its shape point is `(cos 2α, sin 2α cos β, sin 2α sin β)` (§3.1).
    fn decode(alpha: f64, beta: f64, m: [f64; 3], g: f64, sc: f64, t: [f64; 2]) -> [[f64; 2]; 3] {
        let m01 = m[0] + m[1];
        let mu_rho = m[0] * m[1] / m01;
        let mu_lambda = m[2] * m01;
        let rho_v = [alpha.cos() / mu_rho.sqrt(), 0.0];
        let lam = [
            alpha.sin() * beta.cos() / mu_lambda.sqrt(),
            alpha.sin() * beta.sin() / mu_lambda.sqrt(),
        ];
        let r01 = [-m[2] * lam[0], -m[2] * lam[1]];
        let r2 = [m01 * lam[0], m01 * lam[1]];
        let r0 = [
            r01[0] - m[1] / m01 * rho_v[0],
            r01[1] - m[1] / m01 * rho_v[1],
        ];
        let r1 = [
            r01[0] + m[0] / m01 * rho_v[0],
            r01[1] + m[0] / m01 * rho_v[1],
        ];
        let place = |p: [f64; 2]| {
            [
                sc * (g.cos() * p[0] - g.sin() * p[1]) + t[0],
                sc * (g.sin() * p[0] + g.cos() * p[1]) + t[1],
            ]
        };
        [place(r0), place(r1), place(r2)]
    }

    /// A frame: masses (summing to 1), rotation, scale, translation.
    type Frame = ([f64; 3], f64, f64, [f64; 2]);

    /// Unequal and equal masses, in frames that rotate, scale and translate the triangle.
    const FRAMES: [Frame; 4] = [
        ([1.0 / 3.0, 1.0 / 3.0, 1.0 / 3.0], 0.0, 1.0, [0.0, 0.0]),
        ([0.2, 0.3, 0.5], 0.7, 2.0, [0.4, -0.3]),
        ([0.6, 0.25, 0.15], -2.1, 0.5, [-0.8, 0.6]),
        ([0.1, 0.45, 0.45], 2.9, 1.3, [0.2, 0.9]),
    ];

    /// The configuration, in `frame`, whose shape point is the unit point `n`.
    fn config(n: [f64; 3], frame: Frame) -> [[f64; 2]; 3] {
        let (m, g, sc, t) = frame;
        let alpha = n[0].clamp(-1.0, 1.0).acos() / 2.0;
        let beta = n[2].atan2(n[1]);
        decode(alpha, beta, m, g, sc, t)
    }

    /// `θ̃` after each configuration of `path`, by `theta_step_config` at f64.
    fn run64(path: &[[[f64; 2]; 3]], m: [f64; 3], r_pole: f64, step: Step64) -> Vec<f64> {
        let mut t = Theta::start();
        let mut out = vec![t.theta];
        for w in path.windows(2) {
            t = step(t, w[0], w[1], m, r_pole);
            out.push(t.theta);
        }
        out
    }

    /// `θ̃` after each configuration of `path`, by `theta_step_config` at f32 (positions and masses rounded to f32).
    fn run32(path: &[[[f64; 2]; 3]], m: [f64; 3], r_pole: f64) -> Vec<f64> {
        let to32 = |c: [[f64; 2]; 3]| c.map(|p| p.map(|x| x as f32));
        let m32 = m.map(|x| x as f32);
        let mut t = Theta::<f32>::start();
        let mut out = vec![t.theta as f64];
        for w in path.windows(2) {
            t = theta_step_config(t, to32(w[0]), to32(w[1]), m32, r_pole as f32);
            out.push(t.theta as f64);
        }
        out
    }

    /// `θ̃` along a configuration path at f32: [`run32`], or a control's faulty one.
    type Run32 = fn(&[Config], [f64; 3], f64) -> Vec<f64>;

    /// The bodies' positions.
    type Config = [[f64; 2]; 3];

    /// One f64 macro-step from configurations: `theta_step_config`, or a control's faulty one.
    type Step64 = fn(Theta<f64>, [[f64; 2]; 3], [[f64; 2]; 3], [f64; 3], f64) -> Theta<f64>;

    /// f64 tolerance: the configurations carry the decode's round-off, `O(10⁻¹⁵)` in `n`, so a longitude at polar radius
    /// at least `1.01·10⁻³` (the smallest radius outside on these paths) is within 10⁻¹² of the chosen one; `θ̃` telescopes,
    /// so its error is two longitudes' plus the sum's round-off, 150 steps · 20 · 2⁻⁵². A missed or doubled delta, or one
    /// from the wrong reference, is at least 10⁻² on these paths.
    const TOL64: f64 = 1e-9;

    /// f32 tolerance at `r_pole`: two trusted longitudes' error, `64·2⁻²⁴/ρ` each at the smallest radius outside
    /// (`1.01·r_pole`; 64 the conditioning of the frames, whose scale and translation are at most 2 and 1), plus the
    /// sum's round-off, 150 steps · |θ̃| ≤ 20 · 2⁻²⁴.
    fn tol32(r_pole: f64) -> f64 {
        let eps = 2f64.powi(-24);
        2.0 * 64.0 * eps / (1.01 * r_pole) + 150.0 * 20.0 * eps
    }

    /// The radii the f64 paths run at: the proposed `r_pole` is among them, and the rule holds at any radius.
    const RADII: [f64; 3] = [1e-3, 1e-2, 0.1];

    /// At f32 the longitude near `r_pole = 10⁻³` carries `~10⁻⁴` of round-off, which is the calibration's evidence, not
    /// this rule's; the f32 paths run at the larger two.
    const RADII32: [f64; 2] = [1e-2, 0.1];

    // ----- Paths -----

    /// A circulating path away from the poles: polar radius 0.4 ± 0.2, `total` turning.
    fn circulating(l0: f64, total: f64, north: bool) -> Vec<[f64; 3]> {
        let steps = 120;
        (0..=steps)
            .map(|k| {
                let s = k as f64 / steps as f64;
                pt(l0 + total * s, 0.4 + 0.2 * (5.0 * TAU * s).sin(), north)
            })
            .collect()
    }

    /// A pole passage: in from polar radius 0.3 to `1.01·r_pole` at `l_in`, a wander inside at radii below `r_pole`
    /// through every longitude, out at `1.02·r_pole` at `l_out`, and back to 0.3. The path, the last point outside before
    /// and the first one after.
    fn passage(l_in: f64, l_out: f64, r_pole: f64, north: bool) -> (Vec<[f64; 3]>, usize, usize) {
        let mut path = Vec::new();
        for k in 0..30 {
            let s = k as f64 / 30.0;
            path.push(pt(
                l_in - 0.5 * (1.0 - s),
                0.3 + (1.5 * r_pole - 0.3) * s,
                north,
            ));
        }
        path.push(pt(l_in, 1.01 * r_pole, north));
        let last_out = path.len() - 1;
        for k in 0..20 {
            path.push(pt(
                l_in + 1.3 + 1.1 * k as f64,
                r_pole * (0.9 - 0.8 * (k as f64 / 20.0).sin()),
                north,
            ));
        }
        path.push(pt(l_out, 1.02 * r_pole, north));
        let first_out = path.len() - 1;
        for k in 1..30 {
            let s = k as f64 / 30.0;
            path.push(pt(
                l_out + 0.4 * s,
                1.02 * r_pole + (0.3 - 1.02 * r_pole) * s,
                north,
            ));
        }
        (path, last_out, first_out)
    }

    /// An IC inside the disc: inside at `l_ic`, a wander inside, out at `l_exit`, then on.
    fn ic_inside(l_ic: f64, l_exit: f64, r_pole: f64, north: bool) -> (Vec<[f64; 3]>, usize) {
        let mut path = vec![pt(l_ic, 0.5 * r_pole, north)];
        for k in 1..10 {
            path.push(pt(
                l_ic + 0.8 * k as f64,
                r_pole * (0.5 + 0.04 * k as f64),
                north,
            ));
        }
        path.push(pt(l_exit, 1.02 * r_pole, north));
        let first_out = path.len() - 1;
        for k in 1..30 {
            let s = k as f64 / 30.0;
            path.push(pt(
                l_exit - 0.6 * s,
                1.02 * r_pole + (0.3 - 1.02 * r_pole) * s,
                north,
            ));
        }
        (path, first_out)
    }

    /// The paths each configuration test runs: (shape-point path, what it is).
    fn paths(r_pole: f64) -> Vec<(Vec<[f64; 3]>, String)> {
        let mut out = Vec::new();
        for (l0, total, north) in [
            (0.3, 3.0 * TAU + 1.0, true),
            (-2.0, -2.0 * TAU - 0.5, false),
        ] {
            out.push((
                circulating(l0, total, north),
                format!("circulating {total}"),
            ));
        }
        // No exit-minus-stored difference of exactly ±π here: from a configuration its longitudes carry round-off, so
        // which side of the tie it lands on is not the rule's; the tie is the point paths' (`winding_and_shape_map`).
        for (l_in, l_out, north) in [(0.2, 2.9, true), (2.5, -2.6, false), (-1.0, 2.0, true)] {
            let (p, _, _) = passage(l_in, l_out, r_pole, north);
            out.push((p, format!("passage {l_in} -> {l_out}")));
        }
        for (l_ic, l_exit, north) in [(1.0, -2.0, true), (-0.5, 2.2, false)] {
            let (p, _) = ic_inside(l_ic, l_exit, r_pole, north);
            out.push((p, format!("IC inside, exit at {l_exit}")));
        }
        out
    }

    // ----- The configuration path follows the rule -----

    /// On every path, in every frame and at every radius, `θ̃` stepped from the configurations agrees point by point with
    /// the rule on the chosen shape points: circulation with no 2π jump and no hold, the hold through a pole passage with
    /// `wrap(exit − stored)` on exit, and an IC inside adding nothing at its first exit.
    fn check_config_paths(step: Step64) {
        for r_pole in RADII {
            for frame in FRAMES {
                for (path, what) in paths(r_pole) {
                    let configs: Vec<_> = path.iter().map(|&n| config(n, frame)).collect();
                    let got = run64(&configs, frame.0, r_pole, step);
                    let want = expected(&path, r_pole);
                    for (k, (g, w)) in got.iter().zip(&want).enumerate() {
                        assert!(
                        (g - w).abs() <= TOL64,
                        "configuration path: {what}, masses {:?}, r_pole {r_pole}: θ̃ after point {k} is {g}, \
                         the rule's {w}",
                        frame.0
                    );
                    }
                }
            }
        }
    }

    #[test]
    fn theta_unwrap_config_paths() {
        check_config_paths(theta_step_config);
    }

    negative_control!(
        theta_unwrap_config_paths,
        "a configuration step that never holds must fail the pole passage",
        expected = "configuration path",
        check_config_paths(|t, a, b, m, _r| theta_step_held(
            t,
            shape(a, m),
            shape(b, m),
            false,
            false
        ))
    );

    #[cfg(feature = "controls")]
    mod config_paths_unnormalised {
        use super::*;

        negative_control!(
        theta_unwrap_config_paths,
        "a disc decided on the scaled ρ²_I alone, not against r_pole²·I², must fail in scaled frames",
        expected = "configuration path",
        check_config_paths(|t, a, b, m, r| {
            let inside = |c| disc_input(c, m).rho2 < r * r;
            theta_step_held(t, shape(a, m), shape(b, m), inside(a), inside(b))
        })
    );
    }

    #[cfg(feature = "controls")]
    mod config_paths_equal_masses {
        use super::*;

        negative_control!(
            theta_unwrap_config_paths,
            "a disc decided as if the masses were equal must fail at unequal masses",
            expected = "configuration path",
            check_config_paths(|t, a, b, m, r| {
                let eq = [1.0 / 3.0; 3];
                theta_step_held(
                    t,
                    shape(a, m),
                    shape(b, m),
                    in_disc(disc_input(a, eq), r),
                    in_disc(disc_input(b, eq), r),
                )
            })
        );
    }

    // ----- The same at f32, the GPU's precision -----

    /// The f32 configuration step on the same paths, against the rule within [`tol32`]: the hold fires on the passages and
    /// never on the circulating paths at f32 too.
    fn check_config_paths_f32(run: Run32) {
        for r_pole in RADII32 {
            let tol = tol32(r_pole);
            for frame in FRAMES {
                for (path, what) in paths(r_pole) {
                    let configs: Vec<_> = path.iter().map(|&n| config(n, frame)).collect();
                    let got = run(&configs, frame.0, r_pole);
                    let want = expected(&path, r_pole);
                    for (k, (g, w)) in got.iter().zip(&want).enumerate() {
                        assert!(
                        (g - w).abs() <= tol,
                        "f32 configuration path: {what}, masses {:?}, r_pole {r_pole}: θ̃ after point {k} is {g}, \
                         the rule's {w} (tolerance {tol:e})",
                        frame.0
                    );
                    }
                }
            }
        }
    }

    #[test]
    fn theta_unwrap_config_paths_f32() {
        check_config_paths_f32(run32);
    }

    negative_control!(
        theta_unwrap_config_paths_f32,
        "an f32 step whose disc is ten times too wide must hold where the rule does not",
        expected = "f32 configuration path",
        check_config_paths_f32(|p, m, r| run32(p, m, 10.0 * r))
    );

    // ----- Inside iff ρ < r_pole, over the configuration space -----

    /// For any configuration, in any frame and at any radius: a step from a point well outside (polar radius 0.95, so
    /// outside for every `r_pole < 0.9`) to the configuration holds `θ̃` at 0 exactly when the configuration's shape point
    /// has `√(n_u² + n_v²) < r_pole`, and otherwise adds the wrapped longitude difference. Cases within 10⁻⁹ (relative)
    /// of the edge, inside f64 round-off of the decode, are left to the exact edge test below.
    fn check_disc_property(step: Step64) {
        let strategy = (
            (0.02f64..1.0, 0.02f64..1.0, 0.02f64..1.0),
            0.0f64..FRAC_PI_2,
            -PI..PI,
            (-PI..PI, 0.1f64..10.0, -5.0f64..5.0, -5.0f64..5.0),
            1e-4f64..0.9,
        );
        validation::prop::run(
            &strategy,
            |((a, b, c), alpha, beta, (g, sc, tx, ty), r_pole)| {
                let total = a + b + c;
                let m = [a / total, b / total, c / total];
                let n = [
                    (2.0 * alpha).cos(),
                    (2.0 * alpha).sin() * beta.cos(),
                    (2.0 * alpha).sin() * beta.sin(),
                ];
                if (rho(n) - r_pole).abs() <= 1e-9 * r_pole {
                    return Ok(());
                }
                let from_n = pt(lon(n) + 1.0, 0.95, n[2] >= 0.0);
                let frame = (m, g, sc, [tx, ty]);
                let from = config(from_n, frame);
                let to = decode(alpha, beta, m, g, sc, [tx, ty]);
                let t = step(Theta::start(), from, to, m, r_pole);
                let want = expected(&[from_n, n], r_pole)[1];
                assert!(
            (t.theta - want).abs() <= 1e-6,
            "the disc decision: ρ = {}, r_pole {r_pole}, masses {m:?}: θ̃ is {}, the rule's {want} (held when ρ < r_pole)",
            rho(n),
            t.theta
        );
                Ok(())
            },
        );
    }

    #[test]
    fn theta_unwrap_config_disc_property() {
        check_disc_property(theta_step_config);
    }

    negative_control!(
    theta_unwrap_config_disc_property,
    "a disc decided on ρ²_I < r_pole² without I² must fail where the configuration is not unit-scaled",
    expected = "the disc decision",
    check_disc_property(|t, a, b, m, r| {
        let inside = |c| disc_input(c, m).rho2 < r * r;
        theta_step_held(t, shape(a, m), shape(b, m), inside(a), inside(b))
    })
);

    #[cfg(feature = "controls")]
    mod disc_property_radius {
        use super::*;

        negative_control!(
            theta_unwrap_config_disc_property,
            "a disc of radius r_pole² rather than r_pole must fail",
            expected = "the disc decision",
            check_disc_property(|t, a, b, m, r| theta_step_config(t, a, b, m, r * r))
        );
    }

    // ----- The exact edge: at r_pole is outside, a hair inside is held -----

    // A configuration whose shape point lies exactly on the circle of polar radius 1/2, every quantity of the hold's
    // squared test exact at f32 and f64. Masses (3/4, 1/8, 1/8), so M₀₁ = 7/8 and μ_ρμ_λ = m₀m₁m₂ = 3/256 (M = 1). Bodies
    // at (0, 0), (14, 0) and (2, 8): ρ = r₁ − r₀ = (14, 0) and M₀₁λ = M₀₁r₂ − (m₀r₀ + m₁r₁) = (7/4, 7) − (7/4, 0) = (0, 7),
    // so ρ ⟂ λ (n_v = 0). Scaled by M₀₁: u = m₀m₁‖ρ‖² − m₂‖M₀₁λ‖² = (3/32)·196 − 49/8 = 49/4 and w = 2√(3/256)·(14·7),
    // so u² = 2401/16, w² = (3/64)·98² = 7203/16 = 3u² and I² = u² + w² = 4u²: √(n_u² + n_v²) = u/I = 1/2 exactly, and
    // n = (1/2, 0, √3/2), the triangle 0 → 1 → 2 anticlockwise. Every product above is a small dyadic, exact in f32.
    const EDGE_M: [f64; 3] = [0.75, 0.125, 0.125];
    const EDGE: [[f64; 2]; 3] = [[0.0, 0.0], [14.0, 0.0], [2.0, 8.0]];

    /// The edge test at one precision, through a step function on that precision's configurations; `next_up` is the
    /// smallest float above 1/2 at that precision.
    macro_rules! edge_check {
    ($name:ident, $t:ty, $tol:expr) => {
        fn $name(step: fn(Theta<$t>, [[$t; 2]; 3], [[$t; 2]; 3], [$t; 3], $t) -> Theta<$t>) {
            let m = EDGE_M.map(|x| x as $t);
            let edge = EDGE.map(|p| p.map(|x| x as $t));
            let half: $t = 0.5;
            let next_up = <$t>::from_bits(half.to_bits() + 1);
            // A point outside at longitude 0.4, and one at longitude 1.0, polar radius 0.6, in the edge's masses.
            let frame = (EDGE_M, 0.0, 1.0, [0.0, 0.0]);
            let cast = |c: [[f64; 2]; 3]| c.map(|p| p.map(|x| x as $t));
            let a = cast(config(pt(0.4, 0.6, true), frame));
            let b = cast(config(pt(1.0, 0.6, true), frame));
            // At r_pole = 1/2 the edge point is outside: the step adds its delta, 0 − 0.4.
            let t = step(Theta::start(), a, edge, m, half);
            assert!(
                ((t.theta as f64) - (-0.4)).abs() <= $tol,
                "a step to polar radius exactly r_pole added {}, not its delta −0.4: the edge is outside",
                t.theta
            );
            // At the next float above 1/2 it is inside: held, and the exit adds wrap(1.0 − 0.4).
            let t = step(Theta::start(), a, edge, m, next_up);
            assert!(
                t.theta == 0.0,
                "a step to a point just inside the disc (r_pole one ulp above its radius) added {}: just inside is held",
                t.theta
            );
            let t = step(t, edge, b, m, next_up);
            assert!(
                ((t.theta as f64) - 0.6).abs() <= $tol,
                "the exit from just inside added {}, not wrap(1.0 − 0.4) = 0.6: just inside is held",
                t.theta
            );
        }
    };
}

    // f64: the points a and b carry the decode's round-off, 10⁻¹⁵. f32: rounding a and b's positions, 2⁻²⁴ relative,
    // moves their longitudes by at most 16·2⁻²⁴ at polar radius 0.6.
    edge_check!(edge64, f64, 1e-12);
    edge_check!(edge32, f32, 1e-5);

    #[test]
    fn theta_unwrap_config_disc_edge() {
        // The fixture is on the edge: the shape point the code maps it to is (1/2, 0, √3/2).
        let n = shape(EDGE, EDGE_M);
        let want = [0.5, 0.0, 3f64.sqrt() / 2.0];
        for k in 0..3 {
            assert!(
                (n[k] - want[k]).abs() <= 1e-15,
                "the edge fixture maps to {n:?}, not {want:?}"
            );
        }
        edge64(theta_step_config);
        edge32(theta_step_config);
    }

    negative_control!(
        theta_unwrap_config_disc_edge,
        "a closed disc, ρ²_I ≤ r_pole²·I², must fail the edge",
        expected = "the edge is outside",
        edge32(|t, a, b, m, r| {
            let inside = |c| {
                let d = disc_input(c, m);
                d.rho2 <= r * r * d.i2
            };
            theta_step_held(t, shape(a, m), shape(b, m), inside(a), inside(b))
        })
    );

    #[cfg(feature = "controls")]
    mod edge_closed_f64 {
        use super::*;

        negative_control!(
            theta_unwrap_config_disc_edge,
            "a closed disc at f64 must fail the edge",
            expected = "the edge is outside",
            edge64(|t, a, b, m, r| {
                let inside = |c| {
                    let d = disc_input(c, m);
                    d.rho2 <= r * r * d.i2
                };
                theta_step_held(t, shape(a, m), shape(b, m), inside(a), inside(b))
            })
        );
    }

    #[cfg(feature = "controls")]
    mod edge_loose {
        use super::*;

        negative_control!(
            theta_unwrap_config_disc_edge,
            "a disc a millionth narrower than r_pole must fail to hold just inside",
            expected = "just inside is held",
            edge32(|t, a, b, m, r| theta_step_config(t, a, b, m, r * (1.0 - 1e-6)))
        );
    }
}
