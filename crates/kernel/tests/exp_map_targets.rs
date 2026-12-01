//! `ExpMap<Target>` on the shape, momentum and mass spheres (`kernel::chart::exp_map`; composition § 5.2).
//!
//! Pass criteria, written before the first run:
//! - `exp_map_targets_shape`: `ExpMap<Shape>::point` equals `shape_sphere::exponential` bit for bit at every pixel.
//! - `exp_map_targets_momentum`: on a 17×17 grid of pixels at scales 1.2 and 2.2 (some past `r = π`), every lifted
//!   velocity holds `L_z = L*`, `K = K*` and `Σ mv = 0` to `FIELD_TOL_F64` (1e-12) absolute, at f64.
//! - `exp_map_targets_mass`: on a 41×41 grid at scale 2.4 (corners past `r = π`, and the cap leaving the octant) and
//!   at 4.2 (`r` up to 5.9, where the repeat past `r = π` re-enters the octant),
//!   every unblanked pixel has `n_i > 0`, `√m_i = n_i` to 1e-15, `Σ m = 1` to 1e-14; every pixel outside the octant
//!   (any `n_i ≤ 0`), under `ε_m`, or with `r ≥ π` is `Blank`; both kinds occur; no two unblanked pixels have mass
//!   sets closer than 1e-3 (max-norm), and each unblanked pixel is its own point's canonical pixel (`inverse` returns
//!   its `(u, v)` within 1e-9), so no two pixels, repeats included, give one mass set.
//! - `exp_map_targets_round_trip`: for pixels with `r ≤ 2.5` (`sin r ≥ 0.59`, so the logarithm's conditioning is at
//!   most 1.7), `inverse(forward(u, v))` returns `(u, v)` within `ROUND_TOL_F64` = 1e-12 at f64 and `ROUND_TOL_F32` =
//!   5e-5 at f32, on each target; and `forward(inverse(x))` returns `x` within the same.
//!
//! Each has a control arm that breaks the named property: a frame that is not orthonormal, a held value moved in the
//! lift, the mask removed from the squaring, a one-ulp frame change under the bitwise claim.

use kernel::chart::exp_map::{ExpMap, Mass, MassPoint, Momentum, Shape};
use kernel::chart::shape_sphere::exponential;
use validation::negative_control;

const FIELD_TOL_F64: f64 = 1e-12;
const ROUND_TOL_F64: f64 = 1e-12;
const ROUND_TOL_F32: f64 = 5e-5;
const PI: f64 = std::f64::consts::PI;

fn centre(i: usize, n: usize) -> f64 {
    (i as f64 + 0.5) / n as f64
}

fn axes<F: kernel::chart::Float>(scale: f64) -> ExpMap<F, Shape> {
    let f = |x: f64| F::from(x).unwrap();
    ExpMap {
        n0: [f(1.0), f(0.0), f(0.0)],
        e1: [f(0.0), f(1.0), f(0.0)],
        e2: [f(0.0), f(0.0), f(1.0)],
        scale: f(scale),
        target: Shape,
    }
}

// ── Shape: bitwise ─────────────────────────────────────────────────────────────────────────────────────────────────

fn check_shape(chart: &ExpMap<f64, Shape>, reference: &ExpMap<f64, Shape>) {
    for j in 0..17 {
        for i in 0..17 {
            let (u, v) = (centre(i, 17), centre(j, 17));
            let got = chart.point(u, v).0;
            let want = exponential(
                reference.n0,
                reference.e1,
                reference.e2,
                reference.scale,
                u,
                v,
            );
            for k in 0..3 {
                assert!(
                    got[k].to_bits() == want[k].to_bits(),
                    "shape target differs from the shape sphere's map at ({i},{j}) component {k}"
                );
            }
        }
    }
}

#[test]
fn exp_map_targets_shape() {
    let c = axes::<f64>(1.1);
    check_shape(&c, &c);
}

negative_control!(
    exp_map_targets_shape,
    "a one-ulp change of the extent breaks the bitwise claim",
    expected = "differs from the shape sphere's map",
    {
        let c = axes::<f64>(1.1);
        let mut bad = c;
        bad.scale = f64::from_bits(c.scale.to_bits() + 1);
        check_shape(&bad, &c);
    }
);

// ── Momentum ───────────────────────────────────────────────────────────────────────────────────────────────────────

const MASSES: [f64; 3] = [1.0, 1.5, 2.0];

fn momentum<F: kernel::chart::Float + kernel::real::Real>(l: f64, k: f64) -> Momentum<F> {
    let f = |x: f64| F::from(x).unwrap();
    // r₂ puts the centre of mass at the origin.
    let (r0, r1) = ([1.0, 0.0], [-0.3, 0.8]);
    let r2 = [
        -(MASSES[0] * r0[0] + MASSES[1] * r1[0]) / MASSES[2],
        -(MASSES[0] * r0[1] + MASSES[1] * r1[1]) / MASSES[2],
    ];
    Momentum {
        m: MASSES.map(f),
        pos: [r0, r1, r2].map(|p| p.map(f)),
        l: f(l),
        k: f(k),
    }
}

fn held(v: &[[f64; 2]; 3], pos: &[[f64; 2]; 3]) -> (f64, f64, [f64; 2]) {
    let (mut l, mut k, mut p) = (0.0, 0.0, [0.0; 2]);
    for b in 0..3 {
        let m = MASSES[b];
        l += m * (pos[b][0] * v[b][1] - pos[b][1] * v[b][0]);
        k += 0.5 * m * (v[b][0] * v[b][0] + v[b][1] * v[b][1]);
        p[0] += m * v[b][0];
        p[1] += m * v[b][1];
    }
    (l, k, p)
}

const L_HELD: f64 = 0.7;
const K_HELD: f64 = 2.0;

fn check_momentum(chart: &ExpMap<f64, Momentum<f64>>, l: f64, k: f64) {
    for j in 0..17 {
        for i in 0..17 {
            let v = chart.forward(centre(i, 17), centre(j, 17));
            let (lz, ke, p) = held(&v, &chart.target.pos);
            assert!(
                (lz - l).abs() <= FIELD_TOL_F64
                    && (ke - k).abs() <= FIELD_TOL_F64
                    && p[0].abs() <= FIELD_TOL_F64
                    && p[1].abs() <= FIELD_TOL_F64,
                "L_z, K or Σp not held at ({i},{j}): L_z {lz}, K {ke}, p {p:?}"
            );
        }
    }
}

fn momentum_chart(scale: f64) -> ExpMap<f64, Momentum<f64>> {
    let a = axes::<f64>(scale);
    ExpMap {
        n0: a.n0,
        e1: a.e1,
        e2: a.e2,
        scale,
        target: momentum(L_HELD, K_HELD),
    }
}

#[test]
fn exp_map_targets_momentum() {
    for s in [1.2, 2.2] {
        check_momentum(&momentum_chart(s), L_HELD, K_HELD);
    }
}

negative_control!(
    exp_map_targets_momentum,
    "a frame that is not orthonormal (e₁ not orthogonal to n₀) moves K off its held value",
    expected = "not held",
    {
        let mut c = momentum_chart(1.2);
        c.e1 = [0.6, 0.8, 0.0];
        check_momentum(&c, L_HELD, K_HELD);
    }
);

negative_control!(
    exp_map_targets_momentum_l,
    "a lift that holds another L_z than the one checked fails",
    expected = "not held",
    {
        let mut c = momentum_chart(1.2);
        c.target.l = L_HELD + 0.1;
        check_momentum(&c, L_HELD, K_HELD);
    }
);

// ── Mass ───────────────────────────────────────────────────────────────────────────────────────────────────────────

const EPS_M: f64 = 1e-4;
const MN: usize = 41;

/// The mass check over a grid of lifted pixels, with `lift` the pixel's classification under test.
fn check_mass(scale: f64, lift: impl Fn(&ExpMap<f64, Mass<f64>>, f64, f64) -> MassPoint<f64>) {
    let chart = ExpMap::<f64, Mass<f64>>::equal_masses(scale, EPS_M);
    let (mut sets, mut blanks) = (Vec::new(), 0usize);
    for j in 0..MN {
        for i in 0..MN {
            let (u, v) = (centre(i, MN), centre(j, MN));
            let (n, r) = chart.point(u, v);
            let outside = r >= PI || n.iter().any(|&x| x <= 0.0 || x * x < EPS_M);
            match lift(&chart, u, v) {
                MassPoint::Masses(m) => {
                    if n.iter().all(|&x| x > 0.0) {
                        let (u2, v2) = chart.inverse_point(n);
                        assert!(
                            (u2 - u).abs() <= 1e-9 && (v2 - v).abs() <= 1e-9,
                            "pixel ({i},{j}) and its canonical pixel give one mass set"
                        );
                    }
                    assert!(!outside, "an outside pixel ({i},{j}) is not blank");
                    for k in 0..3 {
                        assert!(n[k] > 0.0 && (m[k].sqrt() - n[k]).abs() <= 1e-15);
                    }
                    assert!((m.iter().sum::<f64>() - 1.0).abs() <= 1e-14);
                    sets.push(m);
                }
                MassPoint::Blank => {
                    assert!(outside, "an inside pixel ({i},{j}) is blank");
                    blanks += 1;
                }
            }
        }
    }
    assert!(
        !sets.is_empty() && blanks > 0,
        "the grid has no inside or no outside pixel"
    );
    for a in 0..sets.len() {
        for b in a + 1..sets.len() {
            let d = (0..3)
                .map(|k| (sets[a][k] - sets[b][k]).abs())
                .fold(0.0, f64::max);
            assert!(
                d >= 1e-3,
                "two unblanked pixels give one mass set (distance {d:e})"
            );
        }
    }
}

#[test]
fn exp_map_targets_mass() {
    for scale in [2.4, 4.2] {
        check_mass(scale, |c, u, v| c.forward(u, v));
    }
}

negative_control!(
    exp_map_targets_mass,
    "squaring with the mask removed (every pixel's n² read, past the octant and past r = π) fails",
    expected = "is not blank",
    {
        check_mass(2.4, |c, u, v| {
            let n = c.point(u, v).0;
            MassPoint::Masses([n[0] * n[0], n[1] * n[1], n[2] * n[2]])
        });
    }
);

negative_control!(
    exp_map_targets_mass_repeat,
    "the radius cut removed lets the repeat past r = π give one mass set twice",
    expected = "give one mass set",
    {
        check_mass(4.2, |c, u, v| {
            let (n, _) = c.point(u, v);
            kernel::chart::exp_map::SphereTarget::lift(&c.target, n, 0.0)
        });
    }
);

// ── Round trips, at both precisions ────────────────────────────────────────────────────────────────────────────────

/// The worst miss so far, with a NaN kept once seen. Don't use `f64::max`: it drops NaN, so a NaN miss would pass.
fn fold(worst: f64, d: f64) -> f64 {
    if worst.is_nan() || d <= worst {
        worst
    } else {
        d
    }
}

/// A NaN among the misses, before and after finite ones, must survive the fold.
fn fold_keeps_nan(f: fn(f64, f64) -> f64) {
    let w = [1e-12, f64::NAN, 1e-9, 0.0].into_iter().fold(0.0, f);
    assert!(w.is_nan(), "the fold dropped a non-finite miss: {w:e}");
}

#[test]
fn exp_map_targets_round_trip_fold() {
    fold_keeps_nan(fold);
}

negative_control!(
    exp_map_targets_round_trip_fold,
    "folding with f64::max drops the NaN",
    expected = "dropped a non-finite miss",
    {
        fold_keeps_nan(f64::max);
    }
);

fn round_trip<F, T>(chart: &ExpMap<F, T>, tol: f64) -> f64
where
    F: kernel::chart::Float + kernel::real::Real,
    T: kernel::chart::exp_map::SphereTarget<F>,
    T::Out: Clone,
{
    let mut worst = 0.0f64;
    for j in 0..13 {
        for i in 0..13 {
            let (u, v) = (centre(i, 13), centre(j, 13));
            let (_, r) = chart.point(F::from(u).unwrap(), F::from(v).unwrap());
            if r.to_f64().unwrap() > 2.5 {
                continue;
            }
            let (uf, vf) = (F::from(u).unwrap(), F::from(v).unwrap());
            let out = chart.forward(uf, vf);
            let Some((u2, v2)) = chart.inverse(&out) else {
                panic!("inside pixel has no inverse")
            };
            worst = fold(worst, (u2.to_f64().unwrap() - u).abs());
            worst = fold(worst, (v2.to_f64().unwrap() - v).abs());
            // forward(inverse(x)) = x, on the sphere point.
            let back = chart.forward(u2, v2);
            let (n1, n2) = (
                chart.target.lower(&out).unwrap(),
                chart.target.lower(&back).unwrap(),
            );
            for k in 0..3 {
                worst = fold(
                    worst,
                    (n1[k].to_f64().unwrap() - n2[k].to_f64().unwrap()).abs(),
                );
            }
        }
    }
    assert!(worst <= tol, "round trip off by {worst:e}, over {tol:e}");
    worst
}

fn all_targets<F: kernel::chart::Float + kernel::real::Real>(tol: f64) -> [f64; 3] {
    let a = axes::<F>(1.4);
    let shape = round_trip(&a, tol);
    let mom = round_trip(
        &ExpMap {
            n0: a.n0,
            e1: a.e1,
            e2: a.e2,
            scale: a.scale,
            target: momentum::<F>(L_HELD, K_HELD),
        },
        tol,
    );
    let mass = round_trip(
        &ExpMap::<F, Mass<F>>::equal_masses(F::from(0.35).unwrap(), F::from(EPS_M).unwrap()),
        tol,
    );
    [shape, mom, mass]
}

#[test]
fn exp_map_targets_round_trip_f64() {
    let w = all_targets::<f64>(ROUND_TOL_F64);
    println!("worst round trip f64 [shape, momentum, mass]: {w:?}");
}

#[test]
fn exp_map_targets_round_trip_f32() {
    let w = all_targets::<f32>(ROUND_TOL_F32);
    println!("worst round trip f32 [shape, momentum, mass]: {w:?}");
}

/// The round trip with the inverse's extent mutated by 0.1%: the property broken.
#[cfg(feature = "controls")]
fn mutated_round_trip<F: kernel::chart::Float + kernel::real::Real>(tol: f64) {
    let good = axes::<F>(1.4);
    let mut bad = good;
    bad.scale = F::from(1.4 * 1.001).unwrap();
    let (u, v) = (0.3, 0.8);
    let n = good.point(F::from(u).unwrap(), F::from(v).unwrap()).0;
    let (u2, v2) = bad.inverse_point(n);
    let worst = (u2.to_f64().unwrap() - u)
        .abs()
        .max((v2.to_f64().unwrap() - v).abs());
    assert!(worst <= tol, "round trip off by {worst:e}, over {tol:e}");
}

negative_control!(
    exp_map_targets_round_trip_f64,
    "an inverse with a mutated extent misses the f64 round trip",
    expected = "round trip off",
    {
        mutated_round_trip::<f64>(ROUND_TOL_F64);
    }
);

negative_control!(
    exp_map_targets_round_trip_f32,
    "an inverse with a mutated extent misses the f32 round trip",
    expected = "round trip off",
    {
        mutated_round_trip::<f32>(ROUND_TOL_F32);
    }
);
