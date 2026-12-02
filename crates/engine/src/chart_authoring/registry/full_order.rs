//! The rows of the full order's table that are state functions (design § 3.2): the Tanikawa–Mikkola velocity pair
//! `(α₂, β₁)`, the focal pair `(Z, σ)` and three forward-only overlays (the binding ratio, the tidal ratio and the
//! homology radius). Routh's `γ` is a mass row and lives with the other mass rows in `registry.rs`.
//!
//! **`(α₂, β₁)`** build the whole momentum block: `V₁ = −2α₂R₁ + β₁R₂`, `V₂ = α₂R₁ − 2β₁R₂`, `V₃ = −V₁ − V₂`, the `Rᵢ`
//! taken from the true centre of mass. That makes `L = Σ mᵢ Rᵢ × Vᵢ = 0` at any masses, because `m₃R₃ = −m₁R₁ − m₂R₂`
//! cancels the other two terms. `Σ mᵢVᵢ` is not zero unless the masses are equal, so the boost that removes it comes
//! last: it adds `(Σ m R) × c = 0` to `L`, which it leaves alone. A centroid in place of the true centre of mass
//! breaks the cancellation, and so does an unweighted sum.
//!
//! **`(Z, σ)`** are the focal coordinates of body 2 about the foci at bodies 0 and 1: `Z = |r₂₀ − r₂₁|/(r₂₀ + r₂₁)`,
//! `σ = (r₂₀ + r₂₁)/r₀₁`. Inverted by `τ = ±Zσ`, `ξ = στ/2`, `η = ½√((σ² − 1)(1 − τ²))`, the sign of `τ` and the
//! orientation of the triangle kept. `σ = 1` is `η = 0`, where the root loses digits as `1/η`.

use kernel::decode::Ic;
use kernel::dual::Dual;
use kernel::slope::Kink;

use super::primitives::{cross, dot, jacobi_momenta, mu_rho};
use super::{base, derived, exact, set_alpha, set_beta, Extension, Row, CONFIG, MOMENTUM};

type V = [f64; 2];

fn sub(a: V, b: V) -> V {
    [a[0] - b[0], a[1] - b[1]]
}

fn dist(ic: &Ic<f64>, i: usize, j: usize) -> f64 {
    libm::hypot(ic.r[i][0] - ic.r[j][0], ic.r[i][1] - ic.r[j][1])
}

// ── (α₂, β₁) ─────────────────────────────────────────────────────────────────────────────────────────────────────

/// The positions about the true centre of mass.
fn about_centre(ic: &Ic<f64>) -> [V; 3] {
    let m: f64 = ic.m.iter().sum();
    let c = [
        (0..3).map(|i| ic.m[i] * ic.r[i][0]).sum::<f64>() / m,
        (0..3).map(|i| ic.m[i] * ic.r[i][1]).sum::<f64>() / m,
    ];
    std::array::from_fn(|i| sub(ic.r[i], c))
}

fn velocity(ic: &Ic<f64>, i: usize) -> V {
    [ic.p[i][0] / ic.m[i], ic.p[i][1] / ic.m[i]]
}

/// The coefficient of `R_a` in `V_a − V₃`, which is `−3` times it for a state of the family, whatever boost is added.
/// The plan is unclear here; chose the projection on `R_a` because the forward must read any state, and the cross
/// form blows up when `R₁ ∥ R₂` where this one stays finite.
fn coefficient(ic: &Ic<f64>, a: usize) -> f64 {
    let r = about_centre(ic);
    let d = sub(velocity(ic, a), velocity(ic, 2));
    -dot(d, r[a]) / (3.0 * dot(r[a], r[a]))
}

fn alpha_2(ic: &Ic<f64>) -> f64 {
    coefficient(ic, 0)
}

fn beta_1(ic: &Ic<f64>) -> f64 {
    coefficient(ic, 1)
}

/// The state at `(α₂, β₁)`, positions and masses held, total momentum removed.
fn with_pair(ic: &Ic<f64>, alpha: f64, beta: f64) -> Option<Ic<f64>> {
    (alpha.is_finite() && beta.is_finite()).then_some(())?;
    let r = about_centre(ic);
    let w: [V; 3] = [
        [
            -2.0 * alpha * r[0][0] + beta * r[1][0],
            -2.0 * alpha * r[0][1] + beta * r[1][1],
        ],
        [
            alpha * r[0][0] - 2.0 * beta * r[1][0],
            alpha * r[0][1] - 2.0 * beta * r[1][1],
        ],
        [
            alpha * r[0][0] + beta * r[1][0],
            alpha * r[0][1] + beta * r[1][1],
        ],
    ];
    let m: f64 = ic.m.iter().sum();
    let boost = [
        (0..3).map(|i| ic.m[i] * w[i][0]).sum::<f64>() / m,
        (0..3).map(|i| ic.m[i] * w[i][1]).sum::<f64>() / m,
    ];
    let mut out = *ic;
    for (i, wi) in w.iter().enumerate() {
        out.p[i] = [ic.m[i] * (wi[0] - boost[0]), ic.m[i] * (wi[1] - boost[1])];
    }
    out.p.iter().flatten().all(|x| x.is_finite()).then_some(out)
}

fn set_alpha_2(ic: &Ic<f64>, x: f64) -> Option<Ic<f64>> {
    with_pair(ic, x, beta_1(ic))
}

fn set_beta_1(ic: &Ic<f64>, x: f64) -> Option<Ic<f64>> {
    with_pair(ic, alpha_2(ic), x)
}

type DV = [Dual; 2];

fn dcoefficient(ic: &Ic<Dual>, a: usize) -> Dual {
    let m: Dual = ic.m[0] + ic.m[1] + ic.m[2];
    let c: DV = [
        (0..3)
            .map(|i| ic.m[i] * ic.r[i][0])
            .fold(Dual::constant(0.0), |s, x| s + x)
            / m,
        (0..3)
            .map(|i| ic.m[i] * ic.r[i][1])
            .fold(Dual::constant(0.0), |s, x| s + x)
            / m,
    ];
    let r: DV = [ic.r[a][0] - c[0], ic.r[a][1] - c[1]];
    let d: DV = [
        ic.p[a][0] / ic.m[a] - ic.p[2][0] / ic.m[2],
        ic.p[a][1] / ic.m[a] - ic.p[2][1] / ic.m[2],
    ];
    -(d[0] * r[0] + d[1] * r[1]) / (Dual::constant(3.0) * (r[0] * r[0] + r[1] * r[1]))
}

fn dalpha_2(ic: &Ic<Dual>) -> Dual {
    dcoefficient(ic, 0)
}

fn dbeta_1(ic: &Ic<Dual>) -> Dual {
    dcoefficient(ic, 1)
}

// ── (Z, σ) ───────────────────────────────────────────────────────────────────────────────────────────────────────

fn focal_sigma(ic: &Ic<f64>) -> f64 {
    (dist(ic, 2, 0) + dist(ic, 2, 1)) / dist(ic, 0, 1)
}

fn focal_z(ic: &Ic<f64>) -> f64 {
    (dist(ic, 2, 0) - dist(ic, 2, 1)).abs() / (dist(ic, 2, 0) + dist(ic, 2, 1))
}

/// Which side of the bisector of the foci body 2 is on: `τ`'s sign, `+` on the axis.
fn side(ic: &Ic<f64>) -> f64 {
    if dist(ic, 2, 0) < dist(ic, 2, 1) {
        -1.0
    } else {
        1.0
    }
}

/// The triangle with the foci at `(∓½, 0)` and body 2 at focal coordinates `(σ, τ)`, on the orientation of `ic`,
/// the masses and momentum controls held; `None` where `σ ≤ 1` or `|τ| ≥ 1` leave no triangle.
fn set_focal(ic: &Ic<f64>, sigma: f64, tau: f64) -> Option<Ic<f64>> {
    (sigma > 1.0 && tau.abs() < 1.0).then_some(())?;
    let xi = 0.5 * sigma * tau;
    let eta = 0.5 * libm::sqrt((sigma * sigma - 1.0) * (1.0 - tau * tau));
    let flip = cross(sub(ic.r[1], ic.r[0]), sub(ic.r[2], ic.r[0])) < 0.0;
    let r = [[-0.5, 0.0], [0.5, 0.0], [xi, if flip { -eta } else { eta }]];
    let n = kernel::shape::shape(r, ic.m);
    let norm = libm::sqrt(n[0] * n[0] + n[1] * n[1] + n[2] * n[2]);
    let n0 = (n[0] / norm).clamp(-1.0, 1.0);
    // The poles `n₀ = ±1` are a collision and the escape of body 2: no `β` there.
    (norm.is_finite() && n0.abs() < 1.0).then_some(())?;
    set_beta(
        &set_alpha(ic, 0.5 * libm::acos(n0))?,
        libm::atan2(n[2], n[1]),
    )
}

fn set_focal_z(ic: &Ic<f64>, x: f64) -> Option<Ic<f64>> {
    (x >= 0.0).then_some(())?;
    let sigma = focal_sigma(ic);
    set_focal(ic, sigma, side(ic) * x * sigma)
}

fn set_focal_sigma(ic: &Ic<f64>, x: f64) -> Option<Ic<f64>> {
    set_focal(ic, x, side(ic) * focal_z(ic) * x)
}

fn ddist(ic: &Ic<Dual>, i: usize, j: usize) -> Dual {
    kernel::Real::hypotenuse(ic.r[i][0] - ic.r[j][0], ic.r[i][1] - ic.r[j][1])
}

fn dfocal_sigma(ic: &Ic<Dual>) -> Dual {
    (ddist(ic, 2, 0) + ddist(ic, 2, 1)) / ddist(ic, 0, 1)
}

fn dfocal_z(ic: &Ic<Dual>) -> Dual {
    let (a, b) = (ddist(ic, 2, 0), ddist(ic, 2, 1));
    let d = a - b;
    (if d.v < 0.0 { -d } else { d }) / (a + b)
}

// ── Overlays ─────────────────────────────────────────────────────────────────────────────────────────────────────

/// `b = q/(1 + q)`, `q = K/|U|` of the pair 0, 1 in its own centre-of-mass frame.
fn binding_ratio(ic: &Ic<f64>) -> f64 {
    let (p_rho, _) = jacobi_momenta(ic);
    let k = dot(p_rho, p_rho) / (2.0 * mu_rho(ic));
    let u = ic.m[0] * ic.m[1] / dist(ic, 0, 1);
    let q = k / u;
    q / (1.0 + q)
}

fn dbinding_ratio(ic: &Ic<Dual>) -> Dual {
    let [m0, m1, _] = ic.m;
    let s = m0 + m1;
    let p_rho: DV = [
        (m0 * ic.p[1][0] - m1 * ic.p[0][0]) / s,
        (m0 * ic.p[1][1] - m1 * ic.p[0][1]) / s,
    ];
    let k = (p_rho[0] * p_rho[0] + p_rho[1] * p_rho[1]) * s / (Dual::constant(2.0) * m0 * m1);
    let q = k * ddist(ic, 0, 1) / (m0 * m1);
    q / (Dual::constant(1.0) + q)
}

/// `2 m₂/(m₀ + m₁) · (r₀₁/d_out)³`, `d_out` the distance of body 2 from the pair's centre of mass.
fn tidal_ratio(ic: &Ic<f64>) -> f64 {
    let [m0, m1, m2] = ic.m;
    let s = m0 + m1;
    let c = [
        (m0 * ic.r[0][0] + m1 * ic.r[1][0]) / s,
        (m0 * ic.r[0][1] + m1 * ic.r[1][1]) / s,
    ];
    let d_out = libm::hypot(ic.r[2][0] - c[0], ic.r[2][1] - c[1]);
    let x = dist(ic, 0, 1) / d_out;
    2.0 * m2 / s * x * x * x
}

fn dtidal_ratio(ic: &Ic<Dual>) -> Dual {
    let [m0, m1, m2] = ic.m;
    let s = m0 + m1;
    let c: DV = [
        (m0 * ic.r[0][0] + m1 * ic.r[1][0]) / s,
        (m0 * ic.r[0][1] + m1 * ic.r[1][1]) / s,
    ];
    let d_out = kernel::Real::hypotenuse(ic.r[2][0] - c[0], ic.r[2][1] - c[1]);
    let x = ddist(ic, 0, 1) / d_out;
    Dual::constant(2.0) * m2 / s * x * x * x
}

/// The homology radius: the shortest side over the longest.
fn homology_radius(ic: &Ic<f64>) -> f64 {
    let d = [dist(ic, 0, 1), dist(ic, 1, 2), dist(ic, 0, 2)];
    d.iter().copied().fold(f64::INFINITY, f64::min) / d.iter().copied().fold(0.0, f64::max)
}

fn dhomology_radius(ic: &Ic<Dual>) -> Dual {
    let d = [ddist(ic, 0, 1), ddist(ic, 1, 2), ddist(ic, 0, 2)];
    let pick = |want_min: bool| {
        d.iter().copied().fold(d[0], |a, b| {
            if (b.v < a.v) == want_min && b.v != a.v {
                b
            } else {
                a
            }
        })
    };
    pick(true) / pick(false)
}

const fn overlay(name: &'static str, f: super::Forward) -> Row {
    Row {
        forward: Some(f),
        ..base(name, MOMENTUM)
    }
}

const FOCAL_HOLD: &str =
    "the other focal coordinate, the side of the bisector, the orientation, the masses and the momentum controls";
const PAIR_HOLD: &str = "the other coefficient, the positions and the masses";

/// The rows of this module.
pub static ROWS: &[Row] = &[
    exact(
        Row {
            extension: Extension::Affine,
            scale: super::Scale::Gauge,
            holds: PAIR_HOLD,
            ..derived("α₂", MOMENTUM, alpha_2, set_alpha_2)
        },
        dalpha_2,
        &[Kink::Pole],
    ),
    exact(
        Row {
            extension: Extension::Affine,
            scale: super::Scale::Gauge,
            holds: PAIR_HOLD,
            ..derived("β₁", MOMENTUM, beta_1, set_beta_1)
        },
        dbeta_1,
        &[Kink::Pole],
    ),
    exact(
        Row {
            holds: FOCAL_HOLD,
            ..derived("Z", CONFIG, focal_z, set_focal_z)
        },
        dfocal_z,
        &[Kink::ClampEdge],
    ),
    exact(
        Row {
            holds: FOCAL_HOLD,
            ..derived("σ", CONFIG, focal_sigma, set_focal_sigma)
        },
        dfocal_sigma,
        &[Kink::Pole],
    ),
    exact(
        overlay("binding ratio b", binding_ratio),
        dbinding_ratio,
        &[],
    ),
    exact(
        overlay("tidal ratio", tidal_ratio),
        dtidal_ratio,
        &[Kink::Pole],
    ),
    exact(
        overlay("homology radius R_H", homology_radius),
        dhomology_radius,
        &[Kink::OrderSwitch],
    ),
];
