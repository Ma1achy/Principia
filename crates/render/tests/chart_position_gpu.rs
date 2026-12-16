//! Chart position on the device: the occupant's own WGSL placement (`render::chart_position::block`, the generated
//! projection's section, the encode and the side) drawn per state and compared with the native build of the one Rust
//! source (`validation::chart_position::native`).
//!
//! **Criteria, written before the runs.** `F` is the decode-f32-eps gate's threshold (256 f32 eps), the register's one
//! tolerance for an f32 route through the links; the identity's calibration (the calibration register) is not built,
//! so `F·ε_f32` in chart units stands in for it and the prototype's figures are reported beside the measured worst.
//! - Identity: per target, the state decoded at f64 from each of an 8 × 8 lattice of chart points in `[0.1, 0.9]²`,
//!   rounded to f32, is placed back within `F·ε_f32` of its own point, on the chart.
//! - Sphere identity: over a 12 × 6 lattice of the shape sphere `(θ, φ)` covering both hemispheres, the state the chart's
//!   own inverse builds for `n(θ, φ)`, rounded to f32 and drawn through the State map at the sphere, has its signed `n̂`
//!   back from the drawn colour (the result node's linear map) within `F·ε_f32` on each component.
//! - Invariance: one shape as three states, the chart's own, the same turned by an angle, scaled and moved, drawn on
//!   the sphere: the three `n̂` back from the colours agree within `F·ε_f32` on each component, over 24 shapes.
//! - Shared projection: over seeded states (random interiors, and either side of the momentum, mass and `α` margins),
//!   the device's point is within `F·ε_f32·max(1, |x|)` of the native one where no control is within f32's reach of its
//!   clamp, and its status (leaves and sides) equal for every state outside the band where 16 ulps on any word change
//!   the native status; the band's count is reported.
//! - Controls: a reflected state in place of the turned one fails the invariance; the mirror option on (a lower-hemisphere shape read as its mirror image) fails the sphere identity; a
//!   copied projection with one constant changed, a wrong projection (the axes swapped) and a side read
//!   from the wrong direction each fail.

use render::chart_position::{Placed, Target};
use validation::chart_position::{self as cp, canonical, narrow, ChartConstants, Ic, LinkParams};
use validation::gpu::GpuHarness;
use validation::negative_control;

const EPS: f64 = f32::EPSILON as f64;

/// The prototype's identity figures, in chart units, reported beside the measurement.
fn prototype(target: Target) -> &'static str {
    match target {
        Target::Latent => "4e-7",
        Target::MassSimplex => "5e-6",
        Target::InvariantLE | Target::InvariantLK => "none",
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[cfg_attr(not(feature = "controls"), allow(dead_code))]
enum Fault {
    None,
    /// A constant of the copied projection changed.
    Constant,
    /// The projection's axes swapped.
    Swapped,
    /// The side of `u` read from `q₂`.
    WrongDirection,
}

fn rewrite(fault: Fault) -> impl Fn(String) -> String {
    move |text: String| match fault {
        Fault::None => text,
        Fault::Constant => {
            // The constant 0.5 of the copied projection, the chart's centre among its uses, changed.
            assert!(
                text.contains("0.5f"),
                "the projection has no constant 0.5 to change"
            );
            text.replace("0.5f", "0.5001f")
        }
        Fault::Swapped => text.replace(
            "return ChartPositionPlaced(o.point,",
            "return ChartPositionPlaced(o.point.yx,",
        ),
        Fault::WrongDirection => text.replace(
            "chart_position_side(2u, clamped",
            "chart_position_side(4u, clamped",
        ),
    }
}

fn harness() -> GpuHarness {
    GpuHarness::new().unwrap_or_else(|e| panic!("{e}"))
}

fn check_identity(fault: Fault) {
    let gpu = harness();
    let tol = cp::factor() * EPS;
    for target in Target::ALL {
        let u = cp::uniforms(target);
        let mut points = Vec::new();
        let mut states = Vec::new();
        for j in 0..8 {
            for i in 0..8 {
                let uv = [
                    0.1 + 0.8 * f64::from(i) / 7.0,
                    0.1 + 0.8 * f64::from(j) / 7.0,
                ];
                points.push(uv);
                states.push(narrow(&cp::decoded(target, &u, uv)));
            }
        }
        let drawn = cp::drawn(gpu.device(), gpu.queue(), target, &states, &rewrite(fault))
            .unwrap_or_else(|e| panic!("{target:?}: {e}"));
        let mut worst = 0.0f64;
        for ((uv, p), ic) in points.iter().zip(&drawn).zip(&states) {
            assert!(
                !p.leaves,
                "{target:?} at {uv:?}: its own point leaves the chart ({ic:?})"
            );
            let d = (0..2)
                .map(|k| (f64::from(p.point[k]) - uv[k]).abs())
                .fold(0.0, f64::max);
            worst = worst.max(d);
        }
        eprintln!(
            "chart_position_identity: {target:?}: worst |projected − own point| {worst:.3e} chart units (criterion \
             {tol:.3e}; the prototype's {})",
            prototype(target)
        );
        assert!(
            worst <= tol,
            "{target:?}: the projection of a chart point is {worst:e} from it, past {tol:e}"
        );
    }
}

#[test]
fn chart_position_identity() {
    check_identity(Fault::None);
}

negative_control!(
    chart_position_identity,
    "a copied projection with one constant changed must fail",
    expected = "the projection of a chart point is",
    check_identity(Fault::Constant)
);

/// The shape sphere's `n(θ, φ)` at chart point `(s, t)` (`kernel::chart::shape_sphere::spherical`): `θ = 2πs`,
/// `φ = π(1 − t)`, `n = (sin φ cos θ, sin φ sin θ, cos φ)`.
fn sphere_point(s: f64, t: f64) -> [f64; 3] {
    let (theta, phi) = (std::f64::consts::TAU * s, std::f64::consts::PI * (1.0 - t));
    [phi.sin() * theta.cos(), phi.sin() * theta.sin(), phi.cos()]
}

fn check_sphere_identity(mirror: bool) {
    let gpu = harness();
    let tol = cp::factor() * EPS;
    let ns: Vec<[f64; 3]> = (0..6)
        .flat_map(|j| {
            (0..12)
                .map(move |i| sphere_point((f64::from(i) + 0.5) / 12.0, (f64::from(j) + 0.5) / 6.0))
        })
        .collect();
    let drawn = cp::sphere_drawn(gpu.device(), gpu.queue(), &ns, [0.25, 0.375, 0.375], mirror)
        .unwrap_or_else(|e| panic!("{e}"));
    let (mut north, mut south) = (0.0f64, 0.0f64);
    for (n, lab) in ns.iter().zip(&drawn) {
        // The result node's map on the sphere: OKLab (0.64 + 0.20 n₃, 0.095 n₁, 0.095 n₂).
        let back = [lab[1] / 0.095, lab[2] / 0.095, (lab[0] - 0.64) / 0.20];
        let d = (0..3).map(|k| (back[k] - n[k]).abs()).fold(0.0, f64::max);
        let worst = if n[2] >= 0.0 { &mut north } else { &mut south };
        *worst = worst.max(d);
    }
    eprintln!(
        "chart_position_identity: ShapeSphere: worst |n̂ drawn − n̂| {north:.3e} upper hemisphere, {south:.3e} lower \
         (criterion {tol:.3e}; the prototype's 1.5e-6)"
    );
    assert!(
        north.max(south) <= tol,
        "the sphere: a shape's n̂ is drawn {:e} from it, past {tol:e}",
        north.max(south)
    );
}

#[test]
fn chart_position_sphere_identity() {
    check_sphere_identity(false);
}

negative_control!(
    chart_position_sphere_identity,
    "the mirror option on: a lower-hemisphere shape is drawn as its mirror image",
    expected = "a shape's n̂ is drawn",
    check_sphere_identity(true)
);

/// `ic` turned by `angle` about the origin, scaled by `k` (momenta by `1/√k`) and moved by `shift`: the same shape.
fn moved(ic: &Ic<f64>, angle: f64, k: f64, shift: [f64; 2], reflect: bool) -> Ic<f64> {
    let (c, s) = (angle.cos(), angle.sin());
    let turn = |v: [f64; 2]| {
        let v = if reflect { [v[0], -v[1]] } else { v };
        [c * v[0] - s * v[1], s * v[0] + c * v[1]]
    };
    Ic {
        m: ic.m,
        r: ic.r.map(|v| {
            let t = turn(v);
            [k * t[0] + shift[0], k * t[1] + shift[1]]
        }),
        p: ic.p.map(|v| turn(v).map(|x| x / k.sqrt())),
    }
}

fn check_invariance(reflect: bool) {
    let gpu = harness();
    let tol = cp::factor() * EPS;
    let mut seed = 0x9e37_79b9_7f4a_7c15u64;
    let mut next = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 11) as f64 / (1u64 << 53) as f64
    };
    let mut ics = Vec::new();
    for _ in 0..24 {
        let n = sphere_point(next(), 0.05 + 0.9 * next());
        // Any state of this shape will do: ρ̃ on +x and λ̃ at its angle, |ρ̃|² + |λ̃|² = 1.
        let a = ((1.0 + n[0]) / 2.0).sqrt();
        let b = ((1.0 - n[0]) / 2.0).sqrt();
        let psi = n[2].atan2(n[1]);
        let ic = canonical(
            [0.25, 0.375, 0.375],
            [a, b * psi.cos(), b * psi.sin()],
            [0.0; 2],
            [0.0; 2],
        );
        let (angle, k, shift) = (
            next() * std::f64::consts::TAU,
            0.5 + next(),
            [next() - 0.5, next() - 0.5],
        );
        ics.push(narrow(&ic));
        ics.push(narrow(&moved(&ic, angle, k, shift, false)));
        ics.push(narrow(&moved(
            &ic,
            angle,
            1.0 / k,
            [-shift[1], shift[0]],
            reflect,
        )));
    }
    let drawn = cp::sphere_drawn_states(gpu.device(), gpu.queue(), &ics, false)
        .unwrap_or_else(|e| panic!("{e}"));
    let mut worst = 0.0f64;
    for three in drawn.chunks(3) {
        for other in &three[1..] {
            let d = (0..3)
                .map(|k| (other[k] - three[0][k]).abs())
                .fold(0.0, f64::max);
            // OKLab components scale n̂ by 0.20 (L) and 0.095 (a, b): compare in n̂ units.
            worst = worst.max(d / 0.095);
        }
    }
    eprintln!(
        "chart_position_invariance: worst n̂ difference between three states of one shape {worst:.3e} (criterion \
         {tol:.3e})"
    );
    assert!(
        worst <= tol,
        "one shape as three states is drawn {worst:e} apart, past {tol:e}"
    );
}

#[test]
fn chart_position_invariance() {
    check_invariance(false);
}

negative_control!(
    chart_position_invariance,
    "a reflected state in place of a turned one: its n̂ is the mirror image",
    expected = "one shape as three states is drawn",
    check_invariance(true)
);

/// The seeded states: random interiors, and either side of the momentum, mass and `α` margins.
fn seeded() -> Vec<Ic<f32>> {
    let mut seed = 0x5eed_0047_0000_0001u64;
    let mut next = || {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed >> 11) as f64 / (1u64 << 53) as f64
    };
    let params = LinkParams::<f64>::DEFAULT;
    let (q_max, mu_max) = (params.q_max, params.mu_max);
    let eps_q = <f64 as ChartConstants>::EPS_Q;
    let eps_mu = <f64 as ChartConstants>::EPS_MU;
    let eps_z = <f64 as ChartConstants>::EPS_Z;
    let mut out = Vec::new();
    for _ in 0..48 {
        let w = [0.2 + next(), 0.2 + next(), 0.2 + next()];
        let t: f64 = w.iter().sum();
        let (a, b, c) = (0.1 + 0.9 * next(), 2.0 * next() - 1.0, 2.0 * next() - 1.0);
        let n = (a * a + b * b + c * c).sqrt();
        let mut p = || [(next() - 0.5) * 1.2 * q_max, (next() - 0.5) * 1.2 * q_max];
        let (pr, pl) = (p(), p());
        out.push(narrow(&canonical(
            w.map(|x| x / t),
            [a / n, b / n, c / n],
            pr,
            pl,
        )));
    }
    for delta in [2e-7, 2e-6, 2e-5] {
        for sign in [-1.0, 1.0] {
            let q = (1.0 - 2.0 * eps_q + sign * delta) * q_max;
            for q in [q, -q] {
                out.push(narrow(&canonical(
                    [1.0 / 3.0; 3],
                    [0.8, 0.36, 0.48],
                    [q, 0.1],
                    [0.05, -0.04],
                )));
            }
            let mu1 = (1.0 - eps_mu + sign * delta) * mu_max;
            let w = [1.0, mu1.exp(), 0.1f64.exp()];
            let t: f64 = w.iter().sum();
            out.push(narrow(&canonical(
                w.map(|x| x / t),
                [0.8, 0.36, 0.48],
                [0.05, 0.1],
                [0.05, -0.04],
            )));
            let alpha = eps_z * core::f64::consts::FRAC_PI_2 * (1.0 + sign * 0.5);
            let (a, bc) = (alpha.cos(), alpha.sin());
            out.push(narrow(&canonical(
                [1.0 / 3.0; 3],
                [a, bc * 0.6, bc * 0.8],
                [0.05, 0.1],
                [0.05, -0.04],
            )));
        }
    }
    out
}

/// Whether a control of `ic`'s f32 encode is within f32's reach of its clamp: the link's slope `cosh²(z)` past `F`.
fn near_clamp(ic: &Ic<f32>, f: f64) -> bool {
    cp::clamped(ic)
        .1
        .iter()
        .any(|&z| f64::from(z).cosh().powi(2) > f)
}

fn check_shared(fault: Fault) {
    let gpu = harness();
    let f = cp::factor();
    let states = seeded();
    let (mut band, mut compared, mut left) = (0, 0, 0);
    for target in Target::ALL {
        let u = cp::uniforms(target);
        let drawn = cp::drawn(gpu.device(), gpu.queue(), target, &states, &rewrite(fault))
            .unwrap_or_else(|e| panic!("{target:?}: {e}"));
        for (i, (ic, d)) in states.iter().zip(&drawn).enumerate() {
            let n: Placed = cp::native(target, &u, ic);
            if cp::in_band(target, &u, ic, 16) {
                band += 1;
                continue;
            }
            assert_eq!(
                (d.leaves, d.sides),
                (n.leaves, n.sides),
                "{target:?} state {i}: the occupant's status differs from the native build"
            );
            left += usize::from(n.leaves);
            if near_clamp(ic, f) || n.leaves {
                continue;
            }
            compared += 1;
            for k in 0..2 {
                let x = f64::from(n.point[k]);
                let gap = (f64::from(d.point[k]) - x).abs();
                assert!(
                    gap <= f * EPS * x.abs().max(1.0),
                    "{target:?} state {i}: the occupant's point differs from the native build by {gap:e} on axis {k}"
                );
            }
        }
    }
    eprintln!(
        "shared_projection_callers (Chart position): {} states × {} targets; {band} in the 16-ulp band, {left} left \
         outside it, {compared} points compared within F·ε",
        states.len(),
        Target::ALL.len()
    );
    assert!(band > 0, "no seeded state lies in the band");
    assert!(left > 0, "no seeded state leaves outside the band");
    assert!(compared > 0, "no point was compared: the test cannot fire");
}

#[test]
fn shared_projection_callers_chart_position() {
    check_shared(Fault::None);
}

negative_control!(
    shared_projection_callers_chart_position,
    "a projection with its axes swapped, and a side read from the wrong direction, must each fail",
    expected = "every shared-projection control failed",
    {
        for fault in [Fault::Swapped, Fault::WrongDirection] {
            assert!(
                std::panic::catch_unwind(|| check_shared(fault)).is_err(),
                "the control {fault:?} passed"
            );
        }
        panic!("every shared-projection control failed");
    }
);
