//! The side-ratio plane at rest (`kernel::chart::side_ratio`), at f64 and f32. Criteria, written before the first run;
//! `ε` is the float's epsilon and `k` the register's `EPS_PHYS` (64):
//!
//! - `side_ratio_exact_cases`: at the equilateral point `(1, 1)`, on the collinear edge (`(2, 2)`, `(½, 1)`, `(1, ½)`,
//!   `(3/2, 3)`), on the isosceles lines (`p = q`, `p = 1`, `q = 1`) and at three mass sets, the decoded triangle's three
//!   sides over the longest are `(pq, q, p)` over the longest within `kε`, its signed height is not negative, its
//!   momenta are exactly 0, and it encodes back to `(p, q)` within `kε·max(1, |x|)`. A collinear state's height is
//!   exactly 0 before `C`.
//! - `side_ratio_vanishing_side`: along the three approaches, the small side `2⁻ᵏ` for `k = 1..=40`, the small ratio
//!   (`S₁/S₂`, `S₂/S₁`, `S₃/S₁`) encodes back within `kε`, and it falls at every step where it is above `4ε`. Past `1/ε`
//!   too: a gap that rounds to 0 there puts a collinear state in place of the collision.
//! - `side_ratio_domain`: just inside each of the three collinear edges (a factor `1 ± 2⁻¹⁰` on the ratio) the point is
//!   valid and untagged; just outside, at a non-positive and at a non-finite ratio, `validate` rejects it, the decode is
//!   tagged, its numbers are finite, and its state is below the axis, where the chart shows none.
//! - `side_ratio_grid`: over a 201 × 201 grid of `[0, 2]²`, `(p, q)` encodes back within `kε` wherever the point is a
//!   triangle and the three separations agree with `third_body::plane_from_sides`' own answer within `kε/min(1, η)`; both
//!   outcomes, a triangle and none, occur.
//! - `side_ratio_windows`: a window's `(u, v)` reaches the ratio `centre + half·(2u − 1, 2v − 1)`, and a mass tilt moves
//!   the masses and neither ratio (`kε`).
//! - `side_ratio_held_masses`: the chart held at f32 at thirds, whose sum is 1 + 3·10⁻⁸, and at tenths, decodes at f64 to
//!   masses that sum to 1 and to its own ratios, each within `kε`.
//!
//! Controls: two sides swapped; the small side held at the step before; the nearest triangle standing in for a refused
//! point; the ratios inverted; the window's half-widths crossed; the held masses taken as
//! they stand.

use kernel::chart::hidden::{Shift, Tiltable};
use kernel::chart::side_ratio::{self, decode_at, is_triangle, plane_of, ratios_of, SideRatio};
use kernel::chart::{third_body, Chart, Constraint, ValidationResult};
use kernel::decode::mass::{self, Masses};
use kernel::decode::Ic;
use kernel::generated::links::{Defaults, LinkParams, LinkReal};
use kernel::payload::PayloadReal;
use spirv_std::num_traits::Float;
use validation::{negative_control, EPS_PHYS};

const MASS_SETS: [[f64; 3]; 3] = [
    [1.0 / 3.0, 1.0 / 3.0, 1.0 / 3.0],
    [0.5, 0.3, 0.2],
    [0.1, 0.6, 0.3],
];

fn num<R: Float>(x: f64) -> R {
    R::from(x).unwrap()
}

fn wide<R: Float>(x: R) -> f64 {
    x.to_f64().unwrap()
}

fn tol<R: Float>() -> f64 {
    EPS_PHYS.number() * wide(R::epsilon())
}

fn masses<R: LinkReal + PayloadReal>(m: [f64; 3]) -> Masses<R> {
    mass::from_masses(m.map(num))
}

/// `(S₁, S₂, S₃)`, the side opposite each body, measured on the state by hand.
fn sides<R: Float>(ic: &Ic<R>) -> [f64; 3] {
    let d = |i: usize, j: usize| {
        let (x, y) = (
            wide(ic.r[i][0]) - wide(ic.r[j][0]),
            wide(ic.r[i][1]) - wide(ic.r[j][1]),
        );
        libm::hypot(x, y)
    };
    [d(1, 2), d(0, 2), d(0, 1)]
}

/// The signed double area `(r₁ − r₀) × (r₂ − r₀)`.
fn cross<R: Float>(ic: &Ic<R>) -> f64 {
    let v = |i: usize, a: usize| wide(ic.r[i][a]) - wide(ic.r[0][a]);
    v(1, 0) * v(2, 1) - v(1, 1) * v(2, 0)
}

fn exact_cases<R: LinkReal + PayloadReal + Float>(swapped: bool) {
    let t = tol::<R>();
    let mut worst = [0.0f64; 2];
    let collinear = [[2.0, 2.0], [0.5, 1.0], [1.0, 0.5], [1.5, 3.0]];
    let open = [
        [1.0, 1.0],
        [0.25, 0.25],
        [1.75, 1.75],
        [1.0, 0.75],
        [1.0, 3.0],
        [0.75, 1.0],
        [4.0, 1.0],
    ];
    for m in MASS_SETS {
        let m = masses::<R>(m);
        for (k, [p, q]) in collinear.iter().chain(&open).copied().enumerate() {
            let (p_in, q_in) = if swapped { (q, p) } else { (p, q) };
            let d = decode_at(&m, num::<R>(p_in), num::<R>(q_in));
            assert!(d.degenerate.is_none(), "({p}, {q}) is refused");
            if k < collinear.len() {
                let [_, eta] = plane_of(num::<R>(p), num::<R>(q));
                assert!(eta == R::zero(), "({p}, {q}) is not collinear: {eta:?}");
            }
            let want = [p * q, q, p];
            let top = |s: [f64; 3]| s[0].max(s[1]).max(s[2]);
            let got = sides(&d.ic);
            for a in 0..3 {
                worst[0] = worst[0].max((got[a] / top(got) - want[a] / top(want)).abs() / t);
            }
            assert!(cross(&d.ic) >= 0.0, "({p}, {q}) is mirrored");
            assert!(
                d.ic.p.iter().flatten().all(|x| *x == R::zero()),
                "({p}, {q}) does not start at rest"
            );
            let back = ratios_of(&d.ic).map(wide);
            for (g, w) in back.into_iter().zip([p, q]) {
                worst[1] = worst[1].max((g - w).abs() / (t * w.abs().max(1.0)));
            }
        }
    }
    println!(
        "side_ratio_exact_cases: worst/tolerance [sides, encoded back] {worst:?} at ε = {:e}",
        wide(R::epsilon())
    );
    assert!(
        worst[0] <= 1.0 && worst[1] <= 1.0,
        "a decoded triangle misses its sides: {worst:?}"
    );
}

#[test]
fn side_ratio_exact_cases() {
    exact_cases::<f64>(false);
    exact_cases::<f32>(false);
}
negative_control!(
    side_ratio_exact_cases,
    "two sides swapped",
    expected = "a decoded triangle misses its sides",
    exact_cases::<f64>(true)
);

fn vanishing<R: LinkReal + PayloadReal + Float>(stuck: bool) {
    let t = tol::<R>();
    let m = masses::<R>(MASS_SETS[1]);
    let mut worst = 0.0f64;
    let mut last = [f64::INFINITY; 3];
    for k in 1..=40i32 {
        let small = libm::ldexp(1.0, -k);
        let s = if stuck { 2.0 * small } else { small };
        // S₁ → 0 at the cusp, S₂ → 0 at p → ∞, S₃ → 0 at q → ∞.
        for (a, (p, q)) in [(s, s), (1.0 / s, 1.0), (1.0, 1.0 / s)]
            .into_iter()
            .enumerate()
        {
            let d = decode_at(&m, num::<R>(p), num::<R>(q));
            assert!(d.degenerate.is_none(), "({p}, {q}) is refused");
            let [s1, s2, s3] = sides(&d.ic);
            let measured = [s1 / s2, s2 / s1, s3 / s1][a];
            let [bp, bq] = ratios_of(&d.ic).map(wide);
            let encoded = [bp, 1.0 / bp, 1.0 / bq][a];
            worst = worst
                .max((measured - small).abs() / t)
                .max((encoded - small).abs() / t);
            if small > 4.0 * wide(R::epsilon()) {
                assert!(measured < last[a], "side {a} stopped falling at 2^-{k}");
            }
            last[a] = measured;
        }
    }
    println!("side_ratio_vanishing_side: worst/tolerance {worst:.3}");
    assert!(worst <= 1.0, "a vanishing side is misread: {worst}");
}

#[test]
fn side_ratio_vanishing_side() {
    vanishing::<f64>(false);
    vanishing::<f32>(false);
}
negative_control!(
    side_ratio_vanishing_side,
    "the small side held at the step before",
    expected = "a vanishing side is misread",
    vanishing::<f64>(true)
);

/// The chart whose `(u, v)` is `(p, q)`.
fn identity(m: [f64; 3]) -> SideRatio<f64> {
    SideRatio {
        m,
        centre: [0.5; 2],
        half: [0.5; 2],
    }
}

/// `nearest`: the edge's own point stands in for a refused one.
fn domain(nearest: bool) {
    let c = identity(MASS_SETS[1]);
    let out = 1.0 + libm::ldexp(1.0, -10);
    let inn = 1.0 - libm::ldexp(1.0, -10);
    // A point on each edge and the direction out of the triangles: S₁ = S₂ + S₃, S₃ = S₁ + S₂, S₂ = S₁ + S₃.
    let edges = [
        ([1.5, 3.0], [1.5 * out, 3.0 * out], [1.5 * inn, 3.0 * inn]),
        ([1.0, 0.5], [1.0, 0.5 * inn], [1.0, 0.5 * out]),
        ([0.5, 1.0], [0.5 * inn, 1.0], [0.5 * out, 1.0]),
    ];
    let state = |[p, q]: [f64; 2]| Chart::decode::<Defaults, f64>(&c, p, q);
    for (edge, outside, inside) in edges {
        for [p, q] in [edge, inside] {
            assert_eq!(c.validate(p, q), ValidationResult::Valid, "({p}, {q})");
            assert!(state([p, q]).degenerate.is_none(), "({p}, {q}) is tagged");
        }
        let [p, q] = if nearest { edge } else { outside };
        let d = state([p, q]);
        assert!(
            d.degenerate.is_some()
                && c.validate(p, q)
                    == ValidationResult::Reject {
                        failed: Constraint::Triangle
                    },
            "({outside:?}) is no triangle but is given a system"
        );
        assert!(cross(&d.ic) < 0.0, "a state of the chart stands in");
    }
    for [p, q] in [
        [0.0, 0.0],
        [0.0, 1.0],
        [1.0, 0.0],
        [-1.0, 1.0],
        [-1.0, -1.0],
        [f64::NAN, 1.0],
        [f64::INFINITY, 1.0],
    ] {
        assert!(!c.phi_finite(p, q), "({p}, {q}) reads as a system");
        assert!(
            c.validate(p, q) != ValidationResult::Valid,
            "({p}, {q}) is valid"
        );
        let d = state([p, q]);
        assert!(d.degenerate.is_some(), "({p}, {q}) is untagged");
        assert!(
            d.ic.r
                .iter()
                .chain(&d.ic.p)
                .flatten()
                .all(|x| x.is_finite()),
            "({p}, {q}) decodes to a non-finite state"
        );
    }
}

#[test]
fn side_ratio_domain() {
    domain(false);
}
negative_control!(
    side_ratio_domain,
    "the nearest triangle stands in for a refused point",
    expected = "is no triangle but is given a system",
    domain(true)
);

fn grid<R: LinkReal + PayloadReal + Float>(inverted: bool) {
    let t = tol::<R>();
    let mut worst = [0.0f64; 2];
    let mut count = [0usize; 2];
    let m = masses::<R>(MASS_SETS[2]);
    for i in 0..=200 {
        for j in 0..=200 {
            let (p, q) = (num::<R>(i as f64 / 100.0), num::<R>(j as f64 / 100.0));
            let triangle = is_triangle(p, q);
            count[usize::from(triangle)] += 1;
            let d = decode_at(&m, p, q);
            assert_eq!(
                d.degenerate.is_none(),
                triangle,
                "the tag at ({p:?}, {q:?})"
            );
            if !triangle {
                continue;
            }
            let mut back = ratios_of(&d.ic);
            if inverted {
                back = back.map(|x| R::one() / x);
            }
            for (g, w) in back.into_iter().zip([p, q]) {
                worst[0] = worst[0].max((wide(g) - wide(w)).abs() / t);
            }
            let [xi, eta] = plane_of(p, q);
            let [ox, oe] = third_body::plane_from_sides(q / p, q);
            if wide(eta) > 0.05 {
                let budget = t / wide(eta).min(1.0) * wide(q / p).max(1.0).powi(2);
                worst[1] = worst[1]
                    .max((wide(xi) - wide(ox)).abs() / budget)
                    .max((wide(eta) - wide(oe)).abs() / budget);
            }
        }
    }
    println!(
        "side_ratio_grid: {} triangles, {} none; worst/tolerance [encoded back, against the sides' closed form] {worst:?}",
        count[1], count[0]
    );
    assert!(count[0] > 0 && count[1] > 0, "one outcome only: {count:?}");
    assert!(
        worst[0] <= 1.0 && worst[1] <= 1.0,
        "the grid does not encode back: {worst:?}"
    );
}

#[test]
fn side_ratio_grid() {
    grid::<f64>(false);
    grid::<f32>(false);
}
negative_control!(
    side_ratio_grid,
    "the ratios inverted",
    expected = "the grid does not encode back",
    grid::<f64>(true)
);

fn windows(crossed: bool) {
    let (centre, half) = ([1.0, 1.25], [0.25, 0.5]);
    let c = SideRatio {
        m: MASS_SETS[1],
        centre,
        half: if crossed { [half[1], half[0]] } else { half },
    };
    let t = tol::<f64>();
    let ln2 = core::f64::consts::LN_2;
    for (u, v) in [(0.0, 0.0), (0.5, 0.5), (1.0, 0.25), (0.75, 1.0)] {
        let want = [
            centre[0] + half[0] * (2.0 * u - 1.0),
            centre[1] + half[1] * (2.0 * v - 1.0),
        ];
        let plain = Chart::decode::<Defaults, f64>(&c, u, v);
        let shift = Shift::pair(6, ln2, 7, -ln2, true);
        let tilted = c.decode_shifted::<Defaults, f64>(u, v, &shift, &LinkParams::DEFAULT);
        for d in [&plain, &tilted] {
            assert!(d.degenerate.is_none());
            for (g, w) in side_ratio::ratios_of(&d.ic).into_iter().zip(want) {
                assert!((g - w).abs() <= t, "the window places {g} for {w}");
            }
        }
        let m = tilted.ic.m;
        let r = [m[1] / m[0] * 0.5 / 0.3, m[2] / m[0] * 0.5 / 0.2];
        assert!(
            (r[0] - 2.0).abs() <= t && (r[1] - 0.5).abs() <= t,
            "the tilt's masses {m:?}"
        );
    }
}

#[test]
fn side_ratio_windows() {
    windows(false);
}
negative_control!(
    side_ratio_windows,
    "the window's half-widths crossed",
    expected = "the window places",
    windows(true)
);

fn held_masses(as_they_stand: bool) {
    let t = tol::<f64>();
    let third = 1.0f32 / 3.0;
    for m in [[third; 3], [0.1, 0.6, 0.3]] {
        let c = SideRatio {
            m,
            centre: [1.0f32; 2],
            half: [1.0f32; 2],
        };
        for (u, v) in [(0.5, 0.5), (0.65, 0.4), (0.3, 0.375)] {
            let [p, q] = c.point::<f64>(u, v);
            let d = match as_they_stand {
                true => decode_at(&mass::from_masses(m.map(f64::from)), p, q),
                false => Chart::decode::<Defaults, f64>(&c, u, v),
            };
            let sum: f64 = d.ic.m.iter().sum();
            assert!((sum - 1.0).abs() <= t, "the masses {m:?} sum to {sum}");
            for (g, w) in ratios_of(&d.ic).into_iter().zip([p, q]) {
                assert!((g - w).abs() <= t, "masses {m:?}: {g} for the ratio {w}");
            }
        }
    }
}

#[test]
fn side_ratio_held_masses() {
    held_masses(false);
}
negative_control!(
    side_ratio_held_masses,
    "the held masses taken as they stand",
    expected = "sum to",
    held_masses(true)
);
