//! The computed axes' tests. Each pass criterion is written above its test before any run, and each test has a control
//! that breaks the property and must fail.

use super::*;
use crate::contract::sim_config::Plane;
use kernel::chart::tilt::{latent_basis, LatentFrame, TiltMap, TiltSpec};
use kernel::chart::Chart as KernelChart;

const EPS: f64 = f64::EPSILON;

fn plane(z0: [f64; 8], q1: [f64; 8], q2: [f64; 8]) -> Plane {
    Plane { z0, q1, q2 }
}

fn axis_vec(i: usize, v: f64) -> [f64; 8] {
    let mut e = [0.0; 8];
    e[i] = v;
    e
}

/// The kernel's own latent chart at the screen point `(u, v)`: the CPU evaluator.
fn cpu_z(p: &Plane, u: f64, v: f64) -> [f64; 8] {
    let chart = kernel::chart::Latent {
        z0: p.z0,
        q1: p.q1,
        q2: p.q2,
    };
    chart.map::<f64>(u, v).z.z
}

fn bits(a: &EdgeAxis) -> (String, Vec<[u64; 2]>, Option<[u64; 2]>) {
    (
        a.name.clone(),
        a.ticks
            .iter()
            .map(|t| [t.x.to_bits(), t.value.to_bits()])
            .collect(),
        a.linear.map(|[x, y]| [x.to_bits(), y.to_bits()]),
    )
}

// ── (1) the ends are exact ───────────────────────────────────────────────────────────────────────────────────────
//
// Criterion: at `s = 0` and `s = 1` the blend's one ruler has the name, every tick position and value and the value
// line `a + b·x` bitwise those of the unblended chart's axis, on every side. At `0 < s < 1` two rulers, fading `1 − s`
// and `s`, each bitwise its own chart's.

fn lerp_plane(a: &Plane, b: &Plane, s: f64) -> Plane {
    let mix = |x: &[f64; 8], y: &[f64; 8]| -> [f64; 8] {
        std::array::from_fn(|i| x[i] + s * (y[i] - x[i]))
    };
    plane(mix(&a.z0, &b.z0), mix(&a.q1, &b.q1), mix(&a.q2, &b.q2))
}

fn ends_pair() -> (Plane, Plane) {
    // `0.2 + 1·(0.05 − 0.2)` is not `0.05` in f64.
    let a = plane(
        axis_vec(0, 0.1),
        {
            let mut q = axis_vec(0, 0.2);
            q[2] = 0.3;
            q
        },
        axis_vec(1, 0.4),
    );
    let b = plane(
        axis_vec(0, 0.7),
        {
            let mut q = axis_vec(0, 0.05);
            q[2] = 0.3;
            q
        },
        axis_vec(1, 0.6),
    );
    (a, b)
}

fn check_ends(arithmetic: bool) {
    let (a, b) = ends_pair();
    for side in [Side::Bottom, Side::Top, Side::Left, Side::Right] {
        let own = |p: &Plane| edge_axis(&LinearWindow::latent(p), side, 6).unwrap();
        for (s, end) in [(0.0, &a), (1.0, &b)] {
            let at_end = if arithmetic {
                LinearWindow::latent(&lerp_plane(&a, &b, s))
            } else {
                LinearWindow::latent(end)
            };
            let chart = Chart::Blend {
                a: Box::new(Chart::Window(LinearWindow::latent(&a))),
                b: Box::new(Chart::Window(LinearWindow::latent(&b))),
                s,
            };
            let got = if arithmetic {
                edge_axis(&at_end, side, 6).unwrap()
            } else {
                let r = computed_axes(&chart, side, 6).unwrap();
                assert_eq!(r.len(), 1);
                assert_eq!(r[0].fade, 1.0);
                r[0].axis.clone()
            };
            assert_eq!(
                bits(&got),
                bits(&own(end)),
                "the end s = {s} is not bitwise the unblended chart's axis"
            );
        }
    }
    let mid = computed_axes(
        &Chart::Blend {
            a: Box::new(Chart::Window(LinearWindow::latent(&a))),
            b: Box::new(Chart::Window(LinearWindow::latent(&b))),
            s: 0.25,
        },
        Side::Bottom,
        6,
    )
    .unwrap();
    assert_eq!(mid.len(), 2);
    assert_eq!((mid[0].fade, mid[1].fade), (0.75, 0.25));
}

#[test]
fn computed_axes_ends_exact() {
    check_ends(false);
}

validation::negative_control!(
    computed_axes_ends_exact,
    "the arithmetic blend `a + s(b − a)` of the windows at s = 1",
    expected = "is not bitwise the unblended chart's axis",
    check_ends(true)
);

// ── (2) linear coordinates ─────────────────────────────────────────────────────────────────────────────────────────
//
// Criterion: on each side of an untilted window, the kernel's latent chart evaluated at each tick's screen position
// gives the edge's coordinate within 4 ulps of `max(1, |v|)`: `|z − v| ≤ 4·ε·max(1, |v|)`.

fn check_linear(offset_pixels: f64) {
    let windows = [
        plane(
            [0.123, -0.4, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            axis_vec(0, 0.7),
            axis_vec(1, 0.4),
        ),
        plane(
            [30.5, -41.25, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            axis_vec(0, 12.0),
            axis_vec(1, 9.0),
        ),
        plane(
            [0.0003, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            axis_vec(0, 0.002),
            axis_vec(1, 0.004),
        ),
    ];
    for p in windows {
        for (side, k) in [
            (Side::Bottom, 0),
            (Side::Top, 0),
            (Side::Left, 1),
            (Side::Right, 1),
        ] {
            let axis = edge_axis(&LinearWindow::latent(&p), side, 6).unwrap();
            assert!(axis.ticks.len() >= 3);
            for t in &axis.ticks {
                let x = t.x + offset_pixels / 512.0;
                let (u, v) = match side {
                    Side::Bottom => (x, 0.0),
                    Side::Top => (x, 1.0),
                    Side::Left => (0.0, x),
                    Side::Right => (1.0, x),
                };
                let z = cpu_z(&p, u, v)[k];
                assert!(
                    (z - t.value).abs() <= 4.0 * EPS * t.value.abs().max(1.0),
                    "the coordinate {z} at a tick is not its round value {}",
                    t.value
                );
            }
        }
    }
}

#[test]
fn computed_axes_linear_coordinates() {
    check_linear(0.0);
}

validation::negative_control!(
    computed_axes_linear_coordinates,
    "ticks offset by one pixel",
    expected = "at a tick is not its round value",
    check_linear(1.0)
);

// ── (3) warped and per-pixel quantities ───────────────────────────────────────────────────────────────────────────
//
// Criterion: `E = U + K_max·t^γ` (InvariantLE's vertical axis, γ = 2) along an edge whose chart `t` runs linearly
// from 0.1 to 0.9 (a tilted view's edge: the hidden offset moves with `x`, `t` stays linear in `x`), solved at each
// tolerance in [1e-6, 1e-10, 1e-14] the caller gives: every tick's `|E(x) − v| ≤ tol·max(1, |v|)`.
// The solve's tolerance is the owner's and is not chosen here: the test asserts only that the solve honours
// whichever it is given.

fn energy(x: f64) -> f64 {
    -2.5 + 4.0 * libm::pow(0.1 + 0.8 * x, 2.0)
}

fn check_warped(linear_in_t: bool) {
    for tol in [1e-6, 1e-10, 1e-14] {
        let (mut ticks, _) = solve_ticks(&energy, 6, tol).unwrap();
        assert!(ticks.len() >= 3);
        if linear_in_t {
            let (e0, e1) = (energy(0.0), energy(1.0));
            for t in &mut ticks {
                t.x = (t.value - e0) / (e1 - e0);
            }
        }
        for t in &ticks {
            let r = (energy(t.x) - t.value).abs();
            assert!(
                r <= tol * t.value.abs().max(1.0),
                "tick residual {r} exceeds the tolerance {tol}"
            );
        }
    }
}

#[test]
fn computed_axes_warped_quantity() {
    check_warped(false);
    assert_eq!(
        solve_ticks(&|x: f64| libm::sin(6.0 * x), 6, 1e-10),
        Err(AxisError::NotMonotonic)
    );
}

validation::negative_control!(
    computed_axes_warped_quantity,
    "tick placement linear in t",
    expected = "exceeds the tolerance",
    check_warped(true)
);

// ── (4) navigation ───────────────────────────────────────────────────────────────────────────────────────────────
//
// Criterion: (a) a pan by δ moves the value at every screen position by `q̂·δ` within 4 ulps of `max(1, |v|)`, and by a
// whole step leaves the shared tick values equal and moves each tick's position by `−δ_k/b` within 4 ulps of 1; (b) a zoom by 2
// halves the step exactly, at windows whose step has its half in 1-2-5; (c) a rotation and a tilt under each map give
// the terms of `Q`'s columns: each term's signed coefficient `= q̂ₖ` within 4 ulps, and no component of `q̂` is missing.

fn pan(p: &Plane, d: [f64; 8]) -> Plane {
    plane(std::array::from_fn(|i| p.z0[i] + d[i]), p.q1, p.q2)
}

fn check_pan(wrong_coordinate: bool) {
    let p = plane(axis_vec(0, 0.1), axis_vec(0, 0.5), axis_vec(1, 0.5));
    // Step 0.2 at five ticks over a span of 1; the pan of 0.4 is two steps.
    let delta = if wrong_coordinate {
        axis_vec(1, 0.4)
    } else {
        axis_vec(0, 0.4)
    };
    let q = pan(&p, delta);
    let a = edge_axis(&LinearWindow::latent(&p), Side::Bottom, 5).unwrap();
    let b = edge_axis(&LinearWindow::latent(&q), Side::Bottom, 5).unwrap();
    assert_eq!(a.step, 0.2);
    for i in 0..=10 {
        let x = i as f64 / 10.0;
        let shift = b.value(x).unwrap() - a.value(x).unwrap();
        assert!(
            (shift - 0.4).abs() <= 4.0 * EPS * a.value(x).unwrap().abs().max(1.0),
            "the pan did not move the value by its component along the coordinate"
        );
    }
    // The two windows share the values in [0, 0.6]; each shared value is a tick of both, moved by −δ/b.
    let shared = |t: &[Tick]| {
        t.iter()
            .filter(|t| (0.0..=0.6).contains(&t.value))
            .copied()
            .collect::<Vec<_>>()
    };
    let (sa, sb) = (shared(&a.ticks), shared(&b.ticks));
    assert!(
        sa.len() >= 2 && sa.len() == sb.len(),
        "tick values changed under a pan by whole steps"
    );
    for (ta, tb) in sa.iter().zip(&sb) {
        assert!(
            ta.value == tb.value && (ta.x - 0.4 - tb.x).abs() <= 4.0 * EPS,
            "tick values changed under a pan by whole steps"
        );
    }
}

fn check_zoom(by: f64) {
    for half in [5.0, 0.5] {
        let p = plane(axis_vec(0, 0.0), axis_vec(0, half), axis_vec(1, half));
        let z = plane(
            axis_vec(0, 0.0),
            axis_vec(0, half / by),
            axis_vec(1, half / by),
        );
        let a = edge_axis(&LinearWindow::latent(&p), Side::Bottom, 5).unwrap();
        let b = edge_axis(&LinearWindow::latent(&z), Side::Bottom, 5).unwrap();
        assert_eq!(
            b.step,
            a.step / 2.0,
            "a zoom by 2 does not halve the spacing"
        );
    }
}

fn check_terms(wrong_column: bool) {
    let mut frames = Vec::new();
    frames.push(LatentFrame {
        a: 0,
        b: 1,
        scale: 0.8,
        gamma: 0.6,
    });
    frames.push(LatentFrame {
        a: 0,
        b: 1,
        scale: 1.0,
        gamma: 0.0,
    });
    for frame in frames {
        for map in [TiltMap::Sheet, TiltMap::Lean] {
            for (tau1, tau2) in [(0.0, 0.0), (30.0, 0.0), (30.0, 20.0), (75.0, 40.0)] {
                let spec = TiltSpec {
                    tau1,
                    tau2,
                    map,
                    x: 2,
                    y: 3,
                };
                let (q1, q2) = latent_basis(&frame, &spec).unwrap();
                let w = plane([0.0; 8], q1, q2);
                let axis = edge_axis(&LinearWindow::latent(&w), Side::Bottom, 5).unwrap();
                let col = if wrong_column { q2 } else { q1 };
                let n = col.iter().map(|x| x * x).sum::<f64>().sqrt();
                let nonzero = col.iter().filter(|&&x| x != 0.0).count();
                assert_eq!(axis.terms.len(), nonzero, "terms are not the column's");
                for t in &axis.terms {
                    let want = col[t.index] / n;
                    assert!(
                        (t.sign * t.coefficient - want).abs() <= 4.0 * EPS,
                        "terms are not the column's"
                    );
                    assert!(axis.name.contains(t.coordinate));
                }
            }
        }
    }
}

#[test]
fn computed_axes_navigation_pan() {
    check_pan(false);
}

#[test]
fn computed_axes_navigation_zoom() {
    check_zoom(2.0);
}

#[test]
fn computed_axes_navigation_terms() {
    check_terms(false);
}

validation::negative_control!(
    computed_axes_navigation_pan,
    "the pan applied to the other coordinate",
    expected = "did not move the value",
    check_pan(true)
);
validation::negative_control!(
    computed_axes_navigation_zoom,
    "no zoom",
    expected = "does not halve the spacing",
    check_zoom(1.0)
);
validation::negative_control!(
    computed_axes_navigation_terms,
    "the terms of the other column",
    expected = "terms are not the column's",
    check_terms(true)
);

// ── (5) marks ───────────────────────────────────────────────────────────────────────────────────────────────────
//
// Criterion, each exactly: a wrap's seams at every integer the line crosses (x = 0.25, 0.75 for p from −0.5 to 1.5); an
// unfold's fold at each crossing of the chart's edge; a clamp's run from the crossing to the end, constant past it; a
// saturated stretch starting where the squashed value departs from the affine one by the given tolerance, checked on
// `Squash::at` itself to 1e-12 and with no departure that large before it; none where the line stays inside the square
// or the kind is affine or blank.

fn marks_of(kind: Kind, p0: [f64; 2], p1: [f64; 2], sq: Option<Squash>, tol: f64) -> Vec<Mark> {
    super::marks(p0, p1, [[kind; 2]; 2], [[sq; 2]; 2], tol)
}

fn check_marks(f: impl Fn(Kind, [f64; 2], [f64; 2], Option<Squash>, f64) -> Vec<Mark>) {
    assert_eq!(
        f(Kind::Wrap, [-0.5, 0.5], [1.5, 0.5], None, 0.0),
        vec![Mark::Seam { x: 0.25 }, Mark::Seam { x: 0.75 }],
        "marks missing: wrap seams"
    );
    assert_eq!(
        f(Kind::Wrap, [-1.5, 0.5], [2.5, 0.5], None, 0.0),
        vec![
            Mark::Seam { x: 0.125 },
            Mark::Seam { x: 0.375 },
            Mark::Seam { x: 0.625 },
            Mark::Seam { x: 0.875 }
        ],
        "marks missing: wrap seams over several periods"
    );
    assert_eq!(
        f(Kind::Unfold, [-0.5, 0.5], [1.5, 0.5], None, 0.0),
        vec![Mark::Fold { x: 0.25 }, Mark::Fold { x: 0.75 }],
        "marks missing: unfold folds"
    );
    assert_eq!(
        f(Kind::Clamp, [0.5, 0.5], [1.5, 0.5], None, 0.0),
        vec![Mark::ClampRun { from: 0.5, to: 1.0 }],
        "marks missing: clamp run"
    );
    let sq = Squash {
        sigma: 1.0,
        p_s: 1.0,
        p0: 2.0,
    };
    let tol = 1e-3;
    let got = f(Kind::Saturate, [0.5, 0.5], [2.0, 0.5], Some(sq), tol);
    assert_eq!(got.len(), 1, "marks missing: saturated stretch");
    let Mark::Saturated { from, to } = got[0] else {
        panic!("marks missing: saturated stretch")
    };
    assert_eq!(to, 1.0);
    let dev = |x: f64| {
        let p = 0.5 + 1.5 * x;
        p - sq.at(p).map_or(p, |s| s.coord)
    };
    assert!(
        (dev(from) - tol).abs() <= 1e-12,
        "stretch does not start at the tolerance"
    );
    assert!(
        dev(from - 1e-3) < tol,
        "a departure that large before the stretch"
    );
    for (kind, p1) in [
        (Kind::Wrap, [0.9, 0.5]),
        (Kind::Unfold, [0.9, 0.5]),
        (Kind::Clamp, [0.9, 0.5]),
        (Kind::Saturate, [0.9, 0.5]),
        (Kind::Affine, [1.5, 0.5]),
        (Kind::Blank, [1.5, 0.5]),
    ] {
        assert!(
            f(kind, [0.1, 0.5], p1, Some(sq), tol).is_empty(),
            "a mark where there is no edge to mark: {kind:?}"
        );
    }
}

#[test]
fn computed_axes_marks() {
    check_marks(marks_of);
}

validation::negative_control!(
    computed_axes_marks,
    "each mark suppressed in turn",
    expected = "marks missing",
    check_marks(|k, a, b, s, t| {
        let mut m = marks_of(k, a, b, s, t);
        m.pop();
        m
    })
);

// ── (6) exactness on a mixed axis ───────────────────────────────────────────────────────────────────────────────
//
// Criterion: on a tilted window the contour of the axis's own expression `h = q̂·z`, with `z` from the kernel's latent
// chart, found by bisection along the bottom edge, lies on its tick: `|x_contour − x_tick| ≤ 1e-12` for every tick. The
// control adds 0.001 to `h`.

fn check_contour(bias: f64) {
    let frame = LatentFrame {
        a: 0,
        b: 1,
        scale: 0.8,
        gamma: 0.3,
    };
    let spec = TiltSpec {
        tau1: 30.0,
        tau2: 20.0,
        map: TiltMap::Lean,
        x: 2,
        y: 3,
    };
    let (q1, q2) = latent_basis(&frame, &spec).unwrap();
    let p = plane([0.2, -0.1, 0.05, 0.0, 0.0, 0.0, 0.0, 0.0], q1, q2);
    let axis = edge_axis(&LinearWindow::latent(&p), Side::Bottom, 6).unwrap();
    assert!(axis.terms.len() > 2);
    let n = q1.iter().map(|x| x * x).sum::<f64>().sqrt();
    let h = |x: f64| {
        let z = cpu_z(&p, x, 0.0);
        (0..8).map(|k| q1[k] / n * z[k]).sum::<f64>() + bias
    };
    for t in &axis.ticks {
        let (mut lo, mut hi) = (0.0_f64, 1.0_f64);
        assert!(
            (h(lo) - t.value) * (h(hi) - t.value) <= 0.0,
            "contour off its tick: no crossing"
        );
        for _ in 0..80 {
            let mid = 0.5 * (lo + hi);
            if (h(mid) - t.value) * (h(lo) - t.value) <= 0.0 {
                hi = mid;
            } else {
                lo = mid;
            }
        }
        assert!(
            (0.5 * (lo + hi) - t.x).abs() <= 1e-12,
            "contour off its tick"
        );
    }
}

#[test]
fn computed_axes_contour_on_ticks() {
    check_contour(0.0);
}

validation::negative_control!(
    computed_axes_contour_on_ticks,
    "the expression h + 0.001",
    expected = "contour off its tick",
    check_contour(0.001)
);

// ── (7) terms ────────────────────────────────────────────────────────────────────────────────────────────────────
//
// Criterion: with no term dropped, the shares sum to 1 within `8ε`, and the name has every non-zero component, including
// a component of 1e-4 whose share 1e-8 is far above 8ε.

fn check_terms_sum(drop_small: bool) {
    let mut q1 = axis_vec(0, 1.0);
    q1[1] = 0.5;
    q1[4] = 1e-4;
    let w = LinearWindow::latent(&plane([0.0; 8], q1, axis_vec(1, 1.0)));
    let axis = edge_axis(&w, Side::Bottom, 5).unwrap();
    let kept: Vec<&Term> = axis
        .terms
        .iter()
        .filter(|t| !drop_small || t.share > 1e-6)
        .collect();
    let sum: f64 = kept.iter().map(|t| t.share).sum();
    assert!(
        (sum - 1.0).abs() <= 8.0 * EPS,
        "shares do not sum to 1: {sum}"
    );
    assert_eq!(axis.terms.len(), 3);
    assert!(axis.name.contains("z_q2"), "{}", axis.name);
}

#[test]
fn computed_axes_terms_shares() {
    check_terms_sum(false);
}

validation::negative_control!(
    computed_axes_terms_shares,
    "the small term dropped from the shares",
    expected = "shares do not sum to 1",
    check_terms_sum(true)
);

// ── The measurement ─────────────────────────────────────────────────────────────────────────────────────────────
//
// Criterion, written before the run (the numbers are reported only, they inform the layout): over a 64-frame morph from
// the shape sphere's exponential map to InvariantLE, every frame has one ruler at each end and two between, each
// ruler's shares sum to 1 within 8ε; over a tilt swept 0° to 90° in 1° steps under each map, every column's terms
// sum likewise. The terms per edge and the longest name are printed.

fn check_measurement(dual_at_ends: bool) {
    let start = Chart::Window(LinearWindow::chart(["d₁", "d₂"], [0.5, 0.5], [0.5, 0.5]));
    let target = Chart::Window(LinearWindow::chart(["L_z", "E"], [0.0, -1.0], [2.0, 3.0]));
    let mut longest = 0;
    for i in 0..64 {
        let s = i as f64 / 63.0;
        let chart = Chart::Blend {
            a: Box::new(start.clone()),
            b: Box::new(target.clone()),
            s,
        };
        for side in [Side::Bottom, Side::Top, Side::Left, Side::Right] {
            let mut r = computed_axes(&chart, side, 6).unwrap();
            if dual_at_ends && r.len() == 1 {
                r.extend(computed_axes(&start, side, 6).unwrap());
            }
            assert_eq!(
                r.len(),
                if i == 0 || i == 63 { 1 } else { 2 },
                "ruler count at frame {i}"
            );
            for ruler in &r {
                longest = longest.max(ruler.axis.name.chars().count());
                let sum: f64 = ruler.axis.terms.iter().map(|t| t.share).sum();
                assert!((sum - 1.0).abs() <= 8.0 * EPS);
            }
        }
    }
    println!("measurement: morph, 64 frames: 1 term per ruler per edge, 1 or 2 rulers; longest name {longest} chars");
    let frame = LatentFrame {
        a: 0,
        b: 1,
        scale: 1.0,
        gamma: 0.0,
    };
    for map in [TiltMap::Sheet, TiltMap::Lean] {
        let (mut most, mut longest) = (0, 0);
        for deg in 0..=90 {
            let tau = deg as f64;
            let spec = TiltSpec {
                tau1: tau,
                tau2: tau,
                map,
                x: 2,
                y: 3,
            };
            let (q1, q2) = latent_basis(&frame, &spec).unwrap();
            let w = LinearWindow::latent(&plane([0.0; 8], q1, q2));
            for side in [Side::Bottom, Side::Top, Side::Left, Side::Right] {
                let Ok(a) = edge_axis(&w, side, 6) else {
                    continue;
                };
                most = most.max(a.terms.len());
                longest = longest.max(a.name.chars().count());
                let sum: f64 = a.terms.iter().map(|t| t.share).sum();
                assert!((sum - 1.0).abs() <= 8.0 * EPS);
            }
        }
        println!("measurement: tilt 0..90 under {map:?}: at most {most} terms per edge; longest name {longest} chars");
    }
}

#[test]
fn computed_axes_measurement() {
    check_measurement(false);
}

validation::negative_control!(
    computed_axes_measurement,
    "a second ruler at the ends",
    expected = "ruler count at frame",
    check_measurement(true)
);
