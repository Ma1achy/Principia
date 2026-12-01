//! Osculating elements at the labelled pairs, and the overlays built on them (design § 3.1): the inner orbit is the
//! pair 0, 1 about its own centre of mass, the outer orbit body 2 about that centre. They mean an orbit only where the
//! triple is a hierarchy, so the pair is the labelled one, never chosen by nearness (that would add a seam).
//!
//! The axes are `a` and `e` of each orbit. Each inverse keeps the Jacobi vector (the orbit's position) and the sign of
//! its radial velocity and of its angular momentum, and solves the speed's two components from `a` and `e`: the
//! radial-sign branch. `ω` and `f` are not rows: in the canonical frame `ρ` is on `+x`, so `ω = −f`, and an absolute
//! `ω` is the rotation gauge, which is rejected as an axis.
//!
//! Overlays, forward only, blank (`NaN`) off their domain: the periapsis ratio, the distance from Mardling–Aarseth
//! stability and the distance from Hill stability.

use kernel::chart::Float;
use kernel::decode::Ic;
use kernel::dual::Dual;
use kernel::slope::Kink;
use kernel::Real;

use super::angular_momentum;
use super::primitives::{
    add, cross, dot, jacobi_momenta, mu_lambda, mu_rho, perp, scaled, sign, with_jacobi_momenta, V,
};
use super::{
    base, djacobi, dnorm, energy, exact, invariant, jacobi, no_slope, Extension, Row, Scale,
    MOMENTUM,
};

/// One orbit's position, velocity and total mass.
struct Orbit {
    r: V,
    v: V,
    mass: f64,
}

fn inner(ic: &Ic<f64>) -> Orbit {
    let (rho, _) = jacobi(ic);
    let (p, _) = jacobi_momenta(ic);
    Orbit {
        r: rho,
        v: scaled(p, 1.0 / mu_rho(ic)),
        mass: ic.m[0] + ic.m[1],
    }
}

fn outer(ic: &Ic<f64>) -> Orbit {
    let (_, lam) = jacobi(ic);
    let (_, p) = jacobi_momenta(ic);
    Orbit {
        r: lam,
        v: scaled(p, 1.0 / mu_lambda(ic)),
        mass: ic.m[0] + ic.m[1] + ic.m[2],
    }
}

/// `(a, e)` of the two-body orbit: `a = −M/2ε`, `e = √(1 + 2εh²/M²)`, `h = r ∧ v`.
fn kepler(o: &Orbit) -> (f64, f64, f64) {
    let rr = dot(o.r, o.r).sqrt();
    let eps = 0.5 * dot(o.v, o.v) - o.mass / rr;
    let h = cross(o.r, o.v);
    (
        -o.mass / (2.0 * eps),
        (1.0 + 2.0 * eps * h * h / (o.mass * o.mass))
            .max(0.0)
            .sqrt(),
        h,
    )
}

fn a_in(ic: &Ic<f64>) -> f64 {
    kepler(&inner(ic)).0
}
fn e_in(ic: &Ic<f64>) -> f64 {
    kepler(&inner(ic)).1
}
fn a_out(ic: &Ic<f64>) -> f64 {
    kepler(&outer(ic)).0
}
fn e_out(ic: &Ic<f64>) -> f64 {
    kepler(&outer(ic)).1
}

/// The velocity at `o.r` of the orbit `(a, e)`, the radial sign and the sense of rotation of `o` kept. `None` where
/// `r` lies outside the orbit's apsides, or `a` is not finite and nonzero (the parabola).
fn velocity_at(o: &Orbit, a: f64, e: f64) -> Option<V> {
    let rr = dot(o.r, o.r).sqrt();
    let h2 = o.mass * a * (1.0 - e * e);
    (a.is_finite() && a != 0.0 && e >= 0.0 && e.is_finite() && h2 >= 0.0).then_some(())?;
    let v2 = 2.0 * (-o.mass / (2.0 * a) + o.mass / rr);
    let vt = h2.sqrt() / rr * sign(cross(o.r, o.v));
    let vr2 = v2 - vt * vt;
    (vr2 >= 0.0).then_some(())?;
    let vr = vr2.sqrt() * sign(dot(o.r, o.v));
    let u = scaled(o.r, 1.0 / rr);
    Some(add(scaled(u, vr), scaled(perp(u), vt)))
}

fn set_inner(ic: &Ic<f64>, a: f64, e: f64) -> Option<Ic<f64>> {
    let v = velocity_at(&inner(ic), a, e)?;
    let (_, p_lam) = jacobi_momenta(ic);
    Some(with_jacobi_momenta(ic, scaled(v, mu_rho(ic)), p_lam))
}

fn set_outer(ic: &Ic<f64>, a: f64, e: f64) -> Option<Ic<f64>> {
    let v = velocity_at(&outer(ic), a, e)?;
    let (p_rho, _) = jacobi_momenta(ic);
    Some(with_jacobi_momenta(ic, p_rho, scaled(v, mu_lambda(ic))))
}

fn set_a_in(ic: &Ic<f64>, x: f64) -> Option<Ic<f64>> {
    set_inner(ic, x, e_in(ic))
}
fn set_e_in(ic: &Ic<f64>, x: f64) -> Option<Ic<f64>> {
    set_inner(ic, a_in(ic), x)
}
fn set_a_out(ic: &Ic<f64>, x: f64) -> Option<Ic<f64>> {
    set_outer(ic, x, e_out(ic))
}
fn set_e_out(ic: &Ic<f64>, x: f64) -> Option<Ic<f64>> {
    set_outer(ic, a_out(ic), x)
}

/// The periapsis ratio `a_out (1 − e_out)/a_in`; blank at `a_in ≤ 0` or `e_out ≥ 1`.
fn periapsis_ratio(ic: &Ic<f64>) -> f64 {
    let ((ai, _, _), (ao, eo, _)) = (kepler(&inner(ic)), kepler(&outer(ic)));
    if ai > 0.0 && eo < 1.0 {
        ao * (1.0 - eo) / ai
    } else {
        f64::NAN
    }
}

/// The distance from Mardling–Aarseth stability, the periapsis ratio over the bound
/// `2.8 [(1 + q_out)(1 + e_out)/√(1 − e_out)]^0.4 × f`, `q_out = m₂/M₀₁`, `f` 1 prograde and 0.7 retrograde: above 1
/// stable. Blank unless `a_in > 0`, `a_out > 0` and `e_out < 1`.
fn mardling_aarseth(ic: &Ic<f64>) -> f64 {
    let ((ai, _, hi), (ao, eo, ho)) = (kepler(&inner(ic)), kepler(&outer(ic)));
    if !(ai > 0.0 && ao > 0.0 && eo < 1.0) {
        return f64::NAN;
    }
    let q = ic.m[2] / (ic.m[0] + ic.m[1]);
    let f = if hi * ho >= 0.0 { 1.0 } else { 0.7 };
    let bound = 2.8 * libm::pow((1.0 + q) * (1.0 + eo) / (1.0 - eo).sqrt(), 0.4) * f;
    ao * (1.0 - eo) / ai / bound
}

/// `f_k = I U²/2` at the Euler configuration with body `k` in the middle, scale-free; `NaN` where the quintic has no
/// root bracketed (it has exactly one, for positive masses).
pub fn hill_threshold(m: [f64; 3], k: usize) -> f64 {
    let (i, j) = ((k + 1) % 3, (k + 2) % 3);
    let positions = |lambda: f64| {
        let mut x = [0.0; 3];
        (x[i], x[k], x[j]) = (0.0, 1.0, 1.0 + lambda);
        x
    };
    // `ω²` from each outer body: equal at the central configuration.
    let g = |lambda: f64| {
        let x = positions(lambda);
        let total: f64 = m.iter().sum();
        let c = (0..3).map(|n| m[n] * x[n]).sum::<f64>() / total;
        let w2 = |n: usize| {
            let acc: f64 = (0..3)
                .filter(|&l| l != n)
                .map(|l| m[l] * (x[l] - x[n]) / (x[l] - x[n]).abs().powi(3))
                .sum();
            acc / (c - x[n])
        };
        w2(i) - w2(j)
    };
    let (mut lo, mut hi) = (libm::log(1e-6), libm::log(1e6));
    let (glo, ghi) = (g(libm::exp(lo)), g(libm::exp(hi)));
    if glo * ghi >= 0.0 || glo.is_nan() || ghi.is_nan() {
        return f64::NAN;
    }
    for _ in 0..200 {
        let mid = 0.5 * (lo + hi);
        if g(libm::exp(mid)) * glo > 0.0 {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let x = positions(libm::exp(0.5 * (lo + hi)));
    let total: f64 = m.iter().sum();
    let c = (0..3).map(|n| m[n] * x[n]).sum::<f64>() / total;
    let inertia: f64 = (0..3).map(|n| m[n] * (x[n] - c).powi(2)).sum();
    let u: f64 = -(m[0] * m[1] / (x[0] - x[1]).abs()
        + m[0] * m[2] / (x[0] - x[2]).abs()
        + m[1] * m[2] / (x[1] - x[2]).abs());
    inertia * u * u / 2.0
}

/// The distance from Hill stability at the labelled pair 0, 1: `c/max(f₀, f₁) − 1`, `c = L_z²|E|`; above 0 the pair is
/// cut off from body 2. Blank at `E ≥ 0`. At `ε ≠ 0` the threshold is no longer a function of `c`: the label, not this.
fn hill_distance(ic: &Ic<f64>) -> f64 {
    let e = energy(ic);
    if e >= 0.0 {
        return f64::NAN;
    }
    let c = angular_momentum(ic).powi(2) * -e;
    let f = hill_threshold(ic.m, 0).max(hill_threshold(ic.m, 1));
    c / f - 1.0
}

// ── Forwards on the dual numbers ──────────────────────────────────────────────────────────────────────────────────

// Each is the f64 forward above written once more over `Dual`: the same formula, so its value is the forward's and its
// slope the exact one. The labelled pair is fixed, so there is no hierarchy switch to flag. `a` has its pole at
// `ε = 0`, the parabola; `e` has `max(·, 0)` under its root, the circular orbit.

type DV = [Dual; 2];

struct DOrbit {
    r: DV,
    v: DV,
    mass: Dual,
}

fn dinner(ic: &Ic<Dual>) -> DOrbit {
    let (rho, _) = djacobi(ic);
    let [m0, m1, _] = ic.m;
    let s = m0 + m1;
    let mu = m0 * m1 / s;
    let p = [
        (m0 * ic.p[1][0] - m1 * ic.p[0][0]) / s,
        (m0 * ic.p[1][1] - m1 * ic.p[0][1]) / s,
    ];
    DOrbit {
        r: rho,
        v: [p[0] / mu, p[1] / mu],
        mass: s,
    }
}

fn douter(ic: &Ic<Dual>) -> DOrbit {
    let (_, lam) = djacobi(ic);
    let [m0, m1, m2] = ic.m;
    let mu = m2 * (m0 + m1) / (m0 + m1 + m2);
    DOrbit {
        r: lam,
        v: [ic.p[2][0] / mu, ic.p[2][1] / mu],
        mass: m0 + m1 + m2,
    }
}

/// `(a, e, h)`.
fn dkepler(o: &DOrbit) -> (Dual, Dual, Dual) {
    let (one, two) = (Dual::constant(1.0), Dual::constant(2.0));
    let rr = dnorm(o.r);
    let eps = Dual::constant(0.5) * (o.v[0] * o.v[0] + o.v[1] * o.v[1]) - o.mass / rr;
    let h = o.r[0] * o.v[1] - o.r[1] * o.v[0];
    (
        -o.mass / (two * eps),
        Float::sqrt(Float::max(
            one + two * eps * h * h / (o.mass * o.mass),
            Dual::constant(0.0),
        )),
        h,
    )
}

fn da_in(ic: &Ic<Dual>) -> Dual {
    dkepler(&dinner(ic)).0
}
fn de_in(ic: &Ic<Dual>) -> Dual {
    dkepler(&dinner(ic)).1
}
fn da_out(ic: &Ic<Dual>) -> Dual {
    dkepler(&douter(ic)).0
}
fn de_out(ic: &Ic<Dual>) -> Dual {
    dkepler(&douter(ic)).1
}

/// Blank (`NaN`, slope `NaN`) off the domain: the branch is the feasibility boundary.
fn dperiapsis_ratio(ic: &Ic<Dual>) -> Dual {
    let ((ai, _, _), (ao, eo, _)) = (dkepler(&dinner(ic)), dkepler(&douter(ic)));
    if ai.v > 0.0 && eo.v < 1.0 {
        ao * (Dual::constant(1.0) - eo) / ai
    } else {
        Dual::constant(f64::NAN)
    }
}

/// The prograde/retrograde factor `f` steps between 1 and 0.7 where `L_in·L_out` changes sign: a step in the value,
/// the plan's seed-switch kink.
fn dmardling_aarseth(ic: &Ic<Dual>) -> Dual {
    let ((ai, _, hi), (ao, eo, ho)) = (dkepler(&dinner(ic)), dkepler(&douter(ic)));
    if !(ai.v > 0.0 && ao.v > 0.0 && eo.v < 1.0) {
        return Dual::constant(f64::NAN);
    }
    let one = Dual::constant(1.0);
    let q = ic.m[2] / (ic.m[0] + ic.m[1]);
    let f = if hi.v * ho.v >= 0.0 { 1.0 } else { 0.7 };
    let bound = Dual::constant(2.8 * f)
        * Real::power(
            (one + q) * (one + eo) / Float::sqrt(one - eo),
            Dual::constant(0.4),
        );
    ao * (one - eo) / ai / bound
}

const fn orbit_row(
    name: &'static str,
    f: super::Forward,
    i: super::Invert,
    holds: &'static str,
) -> Row {
    Row {
        extension: Extension::Bounded,
        scale: Scale::Free,
        holds,
        ..invariant(name, f, i, holds)
    }
}

const fn overlay(name: &'static str, f: super::Forward) -> Row {
    Row {
        forward: Some(f),
        ..base(name, MOMENTUM)
    }
}

const INNER_HOLD: &str = "the other element, ρ, the radial sign and p_λ";
const OUTER_HOLD: &str = "the other element, λ, the radial sign and p_ρ";

/// The rows of this module.
pub static ROWS: &[Row] = &[
    exact(
        Row {
            scale: Scale::Gauge,
            extension: Extension::Affine,
            ..orbit_row("a_in", a_in, set_a_in, INNER_HOLD)
        },
        da_in,
        &[Kink::Pole],
    ),
    exact(
        orbit_row("e_in", e_in, set_e_in, INNER_HOLD),
        de_in,
        &[Kink::ClampEdge],
    ),
    exact(
        Row {
            scale: Scale::Gauge,
            extension: Extension::Affine,
            ..orbit_row("a_out", a_out, set_a_out, OUTER_HOLD)
        },
        da_out,
        &[Kink::Pole],
    ),
    exact(
        orbit_row("e_out", e_out, set_e_out, OUTER_HOLD),
        de_out,
        &[Kink::ClampEdge],
    ),
    exact(
        overlay("periapsis ratio", periapsis_ratio),
        dperiapsis_ratio,
        &[Kink::FeasibilityBoundary],
    ),
    exact(
        overlay("distance from Mardling–Aarseth", mardling_aarseth),
        dmardling_aarseth,
        &[Kink::FeasibilityBoundary, Kink::SeedSwitch],
    ),
    // The threshold is the root of a quintic found by bisection: its slope is the implicit-function rule's, which
    // the registry has no tier for, so the row has none and each sample is evaluated on the CPU.
    no_slope(overlay("distance from Hill stability", hill_distance)),
];
