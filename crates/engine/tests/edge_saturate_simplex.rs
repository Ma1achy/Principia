//! Saturate wired into the evaluator on the mass simplex (`EdgeResolve for MassSimplex`).
//!
//! **Criteria**, written before the first run:
//! - inside `[0,1]²` (a 21² grid) the resolved decode is bitwise the chart's own and no kind acted;
//! - past each of the four edges, at three values of the other coordinate and at distances from 10⁻³ to 10³ square
//!   widths: no tag, every mass finite and positive, `M₀₁ ≥ ε_M01`, no NaN in the state, the pixel counted
//!   `Saturated` once past the squash's start, and the smallest mass strictly decreasing outward at every step;
//! - corners (past an edge on both axes, either axis the larger): untagged, every mass positive, `M₀₁ ≥ ε_M01`, not blank;
//! - controls, each must fail: the saturate arm swapped for blank, and the unmodified formula (the chart's own decode
//!   past the square, whose masses leave the simplex).

use engine::edge::resolve::{Control, EdgeResolve};
use engine::edge::saturate::EPS_M01;
use engine::edge::{Count, Kind, Resolved};
use kernel::chart::{Chart, MassSimplex};
use kernel::decode::Decoded;
use kernel::generated::links::Defaults;

fn chart() -> MassSimplex<f64> {
    MassSimplex {
        nu0: 0.5,
        eps_m: 1e-4,
    }
}

fn bits(d: &Decoded<f64>) -> Vec<u64> {
    let mut v: Vec<u64> = d.ic.r.iter().flatten().map(|x| x.to_bits()).collect();
    v.extend(d.ic.p.iter().flatten().map(|x| x.to_bits()));
    v.extend(d.ic.m.iter().map(|x| x.to_bits()));
    v
}

type Resolve<'a> = &'a dyn Fn([f64; 2]) -> (Decoded<f64>, Resolved);

fn check_inside(resolve: Resolve) {
    let c = chart();
    for i in 0..21 {
        for j in 0..21 {
            let at = [f64::from(i) / 20.0, f64::from(j) / 20.0];
            let (d, r) = resolve(at);
            assert_eq!(
                bits(&d),
                bits(&c.decode::<Defaults, f64>(at[0], at[1])),
                "inside: {at:?}"
            );
            assert!(r.applied.is_none(), "inside: a kind acted at {at:?}");
        }
    }
}

fn check_past(resolve: Resolve) {
    for (axis, sigma) in [(0, 1.0), (0, -1.0), (1, 1.0), (1, -1.0)] {
        for other in [0.2, 0.5, 0.8] {
            let mut last = f64::INFINITY;
            let mut saturated = 0;
            for k in 0..120 {
                let w = 1e-3 * (1e6f64).powf(f64::from(k) / 119.0);
                let mut at = [other; 2];
                at[axis] = if sigma > 0.0 { 1.0 + w } else { -w };
                let (d, r) = resolve(at);
                let m = d.masses.m;
                let ctx = format!("axis {axis} sigma {sigma} other {other} width {w:e}");
                assert!(d.degenerate.is_none(), "past: tagged, {ctx}");
                assert!(
                    m.iter().all(|x| x.is_finite() && *x > 0.0),
                    "past: a mass is not positive, {ctx}: {m:?}"
                );
                assert!(
                    d.masses.m01 >= EPS_M01,
                    "past: M₀₁ {:e} is below its fence, {ctx}",
                    d.masses.m01
                );
                assert!(
                    d.ic.r
                        .iter()
                        .chain(&d.ic.p)
                        .flatten()
                        .all(|x| x.is_finite()),
                    "past: NaN in the state, {ctx}"
                );
                let least = m[0].min(m[1]).min(m[2]);
                if r.count == Count::Saturated {
                    saturated += 1;
                    assert!(
                        least < last,
                        "past: the smallest mass {least:e} is not decreasing outward, {ctx}"
                    );
                }
                last = least;
            }
            assert!(saturated > 10, "past: squashed pixels met: {saturated}");
        }
    }
}

fn resolver(over: Option<Kind>) -> impl Fn([f64; 2]) -> (Decoded<f64>, Resolved) {
    let c = chart();
    let control = Control {
        over: [[over; 2]; 2],
        ..Control::default()
    };
    move |at| c.resolve_decode(at, &control)
}

#[test]
fn edge_saturate_simplex_inside_unchanged() {
    check_inside(&resolver(None));
}

validation::negative_control!(
    edge_saturate_simplex_inside_unchanged,
    "the decode shifted off the pixel",
    expected = "inside:",
    check_inside(&|at| {
        let c = chart();
        let (d, mut r) = c.resolve_decode([at[0] + 0.5, at[1]], &Control::default());
        r.at = at;
        (d, r)
    })
);

#[test]
fn edge_saturate_simplex_past_the_edges() {
    check_past(&resolver(None));
}

validation::negative_control!(
    edge_saturate_simplex_past_the_edges,
    "the saturate arm swapped for blank",
    expected = "past:",
    {
        check_past(&resolver(Some(Kind::Blank)));
    }
);

#[cfg(feature = "controls")]
mod edge_saturate_simplex_masses_positive {
    use super::*;

    validation::negative_control!(
        edge_saturate_simplex_past_the_edges,
        "the unmodified formula, whose masses leave the simplex",
        expected = "past: a mass is not positive",
        {
            let c = chart();
            check_past(&|at| {
                let (_, r) = c.resolve_decode(at, &Control::default());
                (c.decode::<Defaults, f64>(at[0], at[1]), r)
            });
        }
    );
}

fn check_corner(resolve: Resolve) {
    for at in [
        [1.4, 1.2],
        [1.2, 1.4],
        [-0.4, 1.2],
        [-0.2, -0.6],
        [3.0, -50.0],
        [-1e3, 1e3],
    ] {
        let (d, r) = resolve(at);
        let m = d.masses.m;
        assert!(d.degenerate.is_none(), "corner: tagged at {at:?}");
        assert!(
            m.iter().all(|x| x.is_finite() && *x > 0.0) && d.masses.m01 >= EPS_M01,
            "corner: masses {m:?} at {at:?}"
        );
        // Where `u ≥ 1` and `v` is the larger excess, `u` is held at the vertex and the masses are constant in `v`: no
        // mass decreases, nothing squashes, and the pixel is the vertex system, counted as itself.
        assert_ne!(r.count, Count::Blank, "corner: shown at {at:?}");
    }
}

#[test]
fn edge_saturate_simplex_corners() {
    check_corner(&resolver(None));
}

validation::negative_control!(
    edge_saturate_simplex_corners,
    "the unmodified formula at the corners",
    expected = "corner:",
    {
        let c = chart();
        check_corner(&|at| {
            let (_, r) = c.resolve_decode(at, &Control::default());
            (c.decode::<Defaults, f64>(at[0], at[1]), r)
        });
    }
);
