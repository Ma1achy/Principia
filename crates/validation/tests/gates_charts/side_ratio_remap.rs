//! The side-ratio remap onto the shape sphere at rest. Criteria, written before the first run, at f64 with
//! `t = EPS_PHYS·ε`, `EPS_PHYS` the register's 64:
//!
//! - `side_ratio_remap_equilateral`: `(1, 1)` decodes to the pole `(0, 0, 1)` of the shape sphere at equal masses, and at
//!   four other mass sets to `L⁺`, at `n₂ = √(3m₀m₁m₂)/(m₀m₁ + m₀m₂ + m₁m₂)` (chart_reference §3.4), each within `t`.
//! - `side_ratio_remap_round_trip`: over a 101 × 101 grid of the preset's window at each mass set, a triangle's shape
//!   vector is that of the three points built from its sides by the law of cosines (component by component within
//!   `t/min(1, h)`, `h` the height over the longest side: the height is a square root of the gap, so a last bit of the gap
//!   is `1/h` of them in it), it reads back as `(p, q)` within `t`, and every start is at rest. At least a third of the
//!   grid is a triangle and at least a quarter is none.
//!
//! Controls: the pole asked of unequal masses; two sides swapped.

use kernel::chart::side_ratio::{decode_at, is_triangle, ratios_of};
use kernel::decode::mass;
use kernel::shape::{shape_vec, weighted_jacobi};
use validation::{negative_control, EPS_PHYS};

const MASS_SETS: [[f64; 3]; 5] = [
    [1.0 / 3.0; 3],
    [0.5, 0.3, 0.2],
    [0.1, 0.6, 0.3],
    [0.25, 0.25, 0.5],
    [3.0 / 12.0, 4.0 / 12.0, 5.0 / 12.0],
];

fn tol() -> f64 {
    EPS_PHYS.number() * f64::EPSILON
}

fn shape(r: [[f64; 2]; 3], m: [f64; 3]) -> [f64; 3] {
    let (rho, lambda) = weighted_jacobi(r, m);
    shape_vec(rho, lambda)
}

fn check_equilateral(sets: &[[f64; 3]], w: fn([f64; 3]) -> f64) {
    let mut worst = 0.0f64;
    for &m in sets {
        let d = decode_at(&mass::from_masses(m), 1.0, 1.0);
        let n = shape(d.ic.r, d.ic.m);
        let miss = (n[2] - w(m)).abs();
        worst = worst.max(miss / tol());
        assert!(
            miss <= tol(),
            "masses {m:?}: the equilateral point is at {n:?}, not at n₂ = {}",
            w(m)
        );
    }
    let d = decode_at(&mass::from_masses(MASS_SETS[0]), 1.0, 1.0);
    let n = shape(d.ic.r, d.ic.m);
    let off = n[0].abs().max(n[1].abs());
    println!(
        "equilateral: worst/tolerance {worst:.4}, off the pole's axis {:.4}",
        off / tol()
    );
    assert!(off <= tol(), "equal masses: {n:?} is off the pole");
}

fn lagrange(m: [f64; 3]) -> f64 {
    libm::sqrt(3.0 * m[0] * m[1] * m[2]) / (m[0] * m[1] + m[0] * m[2] + m[1] * m[2])
}

#[test]
fn side_ratio_remap_equilateral() {
    check_equilateral(&MASS_SETS, lagrange);
}

negative_control!(
    side_ratio_remap_equilateral,
    "the pole asked of unequal masses",
    expected = "the equilateral point is at",
    check_equilateral(&MASS_SETS, |_| 1.0)
);

/// Bodies 0 and 1 a distance `s[2]` apart on the axis and body 2 above it by the law of cosines, `s[k]` the side
/// opposite body `k`, and its height over the longest side.
fn built(s: [f64; 3]) -> ([[f64; 2]; 3], f64) {
    let x = (s[1] * s[1] + s[2] * s[2] - s[0] * s[0]) / (2.0 * s[2]);
    // Heron's product, not `√(s₁² − x²)`, which loses a thin triangle's height.
    let half = 0.5 * (s[0] + s[1] + s[2]);
    let area = libm::sqrt((half * (half - s[0]) * (half - s[1]) * (half - s[2])).max(0.0));
    let y = 2.0 * area / s[2];
    let longest = s[0].max(s[1]).max(s[2]);
    (
        [[0.0, 0.0], [s[2], 0.0], [x, y]],
        2.0 * area / (longest * longest),
    )
}

fn check_round_trip(swap: bool) {
    const N: usize = 101;
    let (mut triangles, mut none) = (0, 0);
    let mut worst = [0.0f64; 2];
    for m in MASS_SETS {
        let masses = mass::from_masses(m);
        for j in 0..N {
            for i in 0..N {
                let at = |k: usize| 2.0 * (k as f64 + 0.5) / N as f64;
                let (p, q) = (at(i), at(j));
                if !is_triangle(p, q) {
                    none += 1;
                    continue;
                }
                triangles += 1;
                let d = decode_at(&masses, p, q);
                assert!(
                    d.ic.p.iter().flatten().all(|x| *x == 0.0),
                    "({p}, {q}) is not at rest"
                );
                // `p = s₀/s₁`, `q = s₀/s₂`.
                let mut s = [1.0, 1.0 / p, 1.0 / q];
                if swap {
                    s.swap(0, 1);
                }
                let (r, h) = built(s);
                let (n, want) = (shape(d.ic.r, d.ic.m), shape(r, d.ic.m));
                let miss = (0..3).map(|k| (n[k] - want[k]).abs()).fold(0.0, f64::max);
                let bound = tol() / h.min(1.0);
                worst[0] = worst[0].max(miss / bound);
                assert!(
                    miss <= bound,
                    "masses {m:?}, ({p}, {q}): the shape {n:?} is not its sides' {want:?}"
                );
                let back = ratios_of(&d.ic);
                let miss = (back[0] - p).abs().max((back[1] - q).abs());
                worst[1] = worst[1].max(miss / tol());
                assert!(miss <= tol(), "({p}, {q}) reads back as {back:?}");
            }
        }
    }
    println!(
        "round trip: {triangles} triangles, {none} none; worst/tolerance [shape, ratios] {worst:?}"
    );
    let all = triangles + none;
    assert!(
        3 * triangles >= all && 4 * none >= all,
        "{triangles} triangles and {none} none"
    );
}

#[test]
fn side_ratio_remap_round_trip() {
    check_round_trip(false);
}

negative_control!(
    side_ratio_remap_round_trip,
    "two sides swapped",
    expected = "is not its sides'",
    check_round_trip(true)
);
