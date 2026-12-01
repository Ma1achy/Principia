//! The 6 Nov rows that read the shape of the triangle (design § 3.1): interior angles, the bodies' polar angles about
//! the centre of mass, signed area, elongation and the distance to the equilateral shapes.
//!
//! Every inverse here moves the configuration controls `(z_α, z_β)` alone, so the masses and the momentum controls
//! are held, as the registry's `α` and `β` rows hold them. The shape is `ρ̃ = (cos α, 0)`, `λ̃ = sin α·(cos β, sin β)`
//! in the canonical frame, so a target shape is read back into `(α, β)` through `n = (cos 2α, ½ sin 2α·cos β·2, …)`:
//! `α = ½ acos n₀`, `β = atan2(n₂, n₁)`.

use std::f64::consts::{PI, TAU};

use kernel::chart::Float;
use kernel::decode::Ic;
use kernel::dual::Dual;
use kernel::shape::{landmarks, shape};
use kernel::slope::Kink;
use kernel::Real;

use super::{base, derived, exact, set_alpha, set_beta, Extension, Row, CONFIG};

type V = [f64; 2];

fn cross(a: V, b: V) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}

fn dot(a: V, b: V) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

fn sub(a: V, b: V) -> V {
    [a[0] - b[0], a[1] - b[1]]
}

fn n_of(ic: &Ic<f64>) -> [f64; 3] {
    shape(ic.r, ic.m)
}

/// `ic` at the shape `n`, the masses and momentum controls held.
fn set_shape(ic: &Ic<f64>, n: [f64; 3]) -> Option<Ic<f64>> {
    let norm = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
    (norm.is_finite() && norm > 0.0).then_some(())?;
    let n0 = (n[0] / norm).clamp(-1.0, 1.0);
    // The poles `n₀ = ±1` are a collision and the escape of body 2: no `β` there.
    (n0.abs() < 1.0).then_some(())?;
    let alpha = 0.5 * libm::acos(n0);
    let beta = libm::atan2(n[2], n[1]);
    set_beta(&set_alpha(ic, alpha)?, beta)
}

/// `ic` at the triangle with positions `r`, the masses and momentum controls held.
fn set_triangle(ic: &Ic<f64>, r: [V; 3]) -> Option<Ic<f64>> {
    set_shape(ic, shape(r, ic.m))
}

fn side(ic: &Ic<f64>, i: usize, j: usize) -> V {
    sub(ic.r[j], ic.r[i])
}

/// The interior angle at body `I`.
fn interior_at(ic: &Ic<f64>, i: usize) -> f64 {
    let (e1, e2) = (side(ic, i, (i + 1) % 3), side(ic, i, (i + 2) % 3));
    libm::atan2(cross(e1, e2).abs(), dot(e1, e2))
}

/// The interior angle at body `I` set to `x`, the angle at body `(I + 1) mod 3` held, the orientation kept.
fn set_interior_at(ic: &Ic<f64>, x: f64, i: usize) -> Option<Ic<f64>> {
    let (j, k) = ((i + 1) % 3, (i + 2) % 3);
    let held = interior_at(ic, j);
    let third = PI - x - held;
    (x > 0.0 && x.is_finite() && third > 0.0).then_some(())?;
    // The law of sines: the side opposite an angle is proportional to its sine.
    let opposite_k = libm::sin(third);
    let opposite_j = libm::sin(held);
    let mut r = [[0.0; 2]; 3];
    r[j] = [opposite_k, 0.0];
    r[k] = [opposite_j * libm::cos(x), opposite_j * libm::sin(x)];
    let area = |r: &[V; 3]| cross(sub(r[1], r[0]), sub(r[2], r[0]));
    if area(&r) * area(&ic.r) < 0.0 {
        r[k][1] = -r[k][1];
    }
    set_triangle(ic, r)
}

fn interior_0(ic: &Ic<f64>) -> f64 {
    interior_at(ic, 0)
}
fn interior_1(ic: &Ic<f64>) -> f64 {
    interior_at(ic, 1)
}
fn interior_2(ic: &Ic<f64>) -> f64 {
    interior_at(ic, 2)
}
fn set_interior_0(ic: &Ic<f64>, x: f64) -> Option<Ic<f64>> {
    set_interior_at(ic, x, 0)
}
fn set_interior_1(ic: &Ic<f64>, x: f64) -> Option<Ic<f64>> {
    set_interior_at(ic, x, 1)
}
fn set_interior_2(ic: &Ic<f64>, x: f64) -> Option<Ic<f64>> {
    set_interior_at(ic, x, 2)
}
fn gap_1(ic: &Ic<f64>) -> f64 {
    gap_at(ic, 1)
}
fn gap_2(ic: &Ic<f64>) -> f64 {
    gap_at(ic, 2)
}

fn centre(ic: &Ic<f64>) -> V {
    let m = ic.m[0] + ic.m[1] + ic.m[2];
    [
        (0..3).map(|i| ic.m[i] * ic.r[i][0]).sum::<f64>() / m,
        (0..3).map(|i| ic.m[i] * ic.r[i][1]).sum::<f64>() / m,
    ]
}

/// The polar angle of body `I` about the centre of mass, from body 0's, in `[0, 2π)`.
fn gap_at(ic: &Ic<f64>, which: usize) -> f64 {
    let c = centre(ic);
    let phi = |i: usize| {
        let d = sub(ic.r[i], c);
        libm::atan2(d[1], d[0])
    };
    (phi(which) - phi(0)).rem_euclid(TAU)
}

/// The two gaps `(φ₁ − φ₀, φ₂ − φ₀)` set to `(g1, g2)`: a 2 × 2 solve from `Σ m r = 0`. Where every gap between
/// neighbouring rays is under `π` (the centre of mass inside the triangle) both radii are positive.
fn set_gaps(ic: &Ic<f64>, g1: f64, g2: f64) -> Option<Ic<f64>> {
    let [m0, m1, m2] = ic.m;
    let (s1, c1) = (libm::sin(g1), libm::cos(g1));
    let det = m0 * m1 * s1;
    (det.abs() > 1e-12).then_some(())?;
    let rho2 = 1.0;
    let rho1 = -m2 * libm::sin(g2) * rho2 / (m1 * s1);
    let rho0 = (-m2 * libm::cos(g2) * rho2 - m1 * rho1 * c1) / m0;
    (rho0 > 0.0 && rho1 > 0.0).then_some(())?;
    let at = |rho: f64, g: f64| [rho * libm::cos(g), rho * libm::sin(g)];
    set_triangle(ic, [at(rho0, 0.0), at(rho1, g1), at(rho2, g2)])
}

fn set_gap_1(ic: &Ic<f64>, x: f64) -> Option<Ic<f64>> {
    set_gaps(ic, x.rem_euclid(TAU), gap_at(ic, 2))
}

fn set_gap_2(ic: &Ic<f64>, x: f64) -> Option<Ic<f64>> {
    set_gaps(ic, gap_at(ic, 1), x.rem_euclid(TAU))
}

/// `√(μ_ρ μ_λ)` at `M = 1`.
fn mu_product(ic: &Ic<f64>) -> f64 {
    let s = ic.m[0] + ic.m[1];
    (ic.m[0] * ic.m[1] / s * ic.m[2] * s).sqrt()
}

/// The signed area `½ ρ ∧ λ = n_w/(4√(μ_ρ μ_λ))` of the shape (scale-free: `n` is).
fn signed_area(ic: &Ic<f64>) -> f64 {
    n_of(ic)[2] / (4.0 * mu_product(ic))
}

/// `n_w` set from the area, the azimuth `atan2(n₁, n₀)` held.
fn set_signed_area(ic: &Ic<f64>, x: f64) -> Option<Ic<f64>> {
    let w = 4.0 * mu_product(ic) * x;
    (w.abs() < 1.0).then_some(())?;
    let n = n_of(ic);
    let s = (n[0] * n[0] + n[1] * n[1]).sqrt();
    (s > 0.0).then_some(())?;
    let k = (1.0 - w * w).sqrt() / s;
    set_shape(ic, [n[0] * k, n[1] * k, w])
}

/// The principal-moment ratio `I₁/I₂ = (1 − √(1 − n_w²))/(1 + √(1 − n_w²))`, in `[0, 1]`.
fn elongation(ic: &Ic<f64>) -> f64 {
    let s = (1.0 - n_of(ic)[2].powi(2)).max(0.0).sqrt();
    (1.0 - s) / (1.0 + s)
}

/// The elongation set to `x`, the azimuth and the sign of `n_w` held (one orientation).
fn set_elongation(ic: &Ic<f64>, x: f64) -> Option<Ic<f64>> {
    (0.0..=1.0).contains(&x).then_some(())?;
    let n = n_of(ic);
    let s = (1.0 - x) / (1.0 + x);
    let w = (1.0 - s * s).sqrt() * if n[2] < 0.0 { -1.0 } else { 1.0 };
    let h = (n[0] * n[0] + n[1] * n[1]).sqrt();
    (h > 0.0).then_some(())?;
    set_shape(ic, [n[0] * s / h, n[1] * s / h, w])
}

fn dot3(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// The arc distance `acos(n̂·n̂_k)` to the equilateral shape `L⁺`, which moves with the masses.
fn distance_plus(ic: &Ic<f64>) -> f64 {
    libm::acos(dot3(n_of(ic), landmarks(ic.m).l_plus).clamp(-1.0, 1.0))
}

/// The distance set to `x` along the great circle from `n̂_k` through the state's own shape (its azimuth about
/// `n̂_k` held).
fn set_distance_plus(ic: &Ic<f64>, x: f64) -> Option<Ic<f64>> {
    (0.0..=PI).contains(&x).then_some(())?;
    let (n, k) = (n_of(ic), landmarks(ic.m).l_plus);
    let c = dot3(n, k);
    let u = [n[0] - c * k[0], n[1] - c * k[1], n[2] - c * k[2]];
    let un = dot3(u, u).sqrt();
    (un > 1e-12).then_some(())?;
    let (cx, sx) = (libm::cos(x), libm::sin(x));
    set_shape(ic, std::array::from_fn(|i| cx * k[i] + sx * u[i] / un))
}

/// The overlay: the distance to the nearer of `L⁺` and `L⁻`, forward only (a `min` has seams at the bisectors).
fn distance_nearest(ic: &Ic<f64>) -> f64 {
    let (n, l) = (n_of(ic), landmarks(ic.m));
    let d = |k| libm::acos(dot3(n, k).clamp(-1.0, 1.0));
    d(l.l_plus).min(d(l.l_minus))
}

// ── Forwards on the dual numbers ──────────────────────────────────────────────────────────────────────────────────

// Each is the f64 forward above written once more over `Dual`: the same formula, so its value is the forward's and its
// slope the exact one. An angle's wrap is `rem_euclid`'s, a step in the value whose slope is the angle's on either side
// (no kink); an angle of a vector is undefined where the vector is zero (a `Pole`).

type DV = [Dual; 2];

fn dcross(a: DV, b: DV) -> Dual {
    a[0] * b[1] - a[1] * b[0]
}

fn ddot(a: DV, b: DV) -> Dual {
    a[0] * b[0] + a[1] * b[1]
}

fn dsub(a: DV, b: DV) -> DV {
    [a[0] - b[0], a[1] - b[1]]
}

fn dn_of(ic: &Ic<Dual>) -> [Dual; 3] {
    shape(ic.r, ic.m)
}

/// `|cross|` is `max(cross, −cross)`: the angle is a kink where the triangle is degenerate (collinear).
fn dinterior_at(ic: &Ic<Dual>, i: usize) -> Dual {
    let side = |a: usize, b: usize| dsub(ic.r[b], ic.r[a]);
    let (e1, e2) = (side(i, (i + 1) % 3), side(i, (i + 2) % 3));
    Real::arctan2(Float::abs(dcross(e1, e2)), ddot(e1, e2))
}

fn dinterior_0(ic: &Ic<Dual>) -> Dual {
    dinterior_at(ic, 0)
}
fn dinterior_1(ic: &Ic<Dual>) -> Dual {
    dinterior_at(ic, 1)
}
fn dinterior_2(ic: &Ic<Dual>) -> Dual {
    dinterior_at(ic, 2)
}

fn dgap_at(ic: &Ic<Dual>, which: usize) -> Dual {
    let m = ic.m[0] + ic.m[1] + ic.m[2];
    let c = [
        (0..3)
            .map(|i| ic.m[i] * ic.r[i][0])
            .fold(Dual::constant(0.0), |a, b| a + b)
            / m,
        (0..3)
            .map(|i| ic.m[i] * ic.r[i][1])
            .fold(Dual::constant(0.0), |a, b| a + b)
            / m,
    ];
    let phi = |i: usize| {
        let d = dsub(ic.r[i], c);
        Real::arctan2(d[1], d[0])
    };
    let g = phi(which) - phi(0);
    if g.v < 0.0 {
        g + Dual::constant(TAU)
    } else {
        g
    }
}

fn dgap_1(ic: &Ic<Dual>) -> Dual {
    dgap_at(ic, 1)
}
fn dgap_2(ic: &Ic<Dual>) -> Dual {
    dgap_at(ic, 2)
}

fn dmu_product(ic: &Ic<Dual>) -> Dual {
    let s = ic.m[0] + ic.m[1];
    Float::sqrt(ic.m[0] * ic.m[1] / s * ic.m[2] * s)
}

fn dsigned_area(ic: &Ic<Dual>) -> Dual {
    dn_of(ic)[2] / (Dual::constant(4.0) * dmu_product(ic))
}

/// `max(1 − n_w², 0)` under a root: an edge at `|n_w| = 1`.
fn delongation(ic: &Ic<Dual>) -> Dual {
    let w = dn_of(ic)[2];
    let one = Dual::constant(1.0);
    let s = Float::sqrt(Float::max(one - w * w, Dual::constant(0.0)));
    (one - s) / (one + s)
}

fn ddot3(a: [Dual; 3], b: [Dual; 3]) -> Dual {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn dacos_clamped(x: Dual) -> Dual {
    let one = Dual::constant(1.0);
    Real::arccosine(Float::max(Float::min(x, one), -one))
}

fn ddistance_plus(ic: &Ic<Dual>) -> Dual {
    dacos_clamped(ddot3(dn_of(ic), landmarks(ic.m).l_plus))
}

fn ddistance_nearest(ic: &Ic<Dual>) -> Dual {
    let (n, l) = (dn_of(ic), landmarks(ic.m));
    Float::min(
        dacos_clamped(ddot3(n, l.l_plus)),
        dacos_clamped(ddot3(n, l.l_minus)),
    )
}

const fn periodic(row: Row, holds: &'static str) -> Row {
    Row {
        extension: Extension::Periodic,
        angle_like: true,
        holds,
        ..row
    }
}

const fn bounded_angle(row: Row, holds: &'static str) -> Row {
    Row {
        angle_like: true,
        holds,
        ..row
    }
}

const fn held(row: Row, holds: &'static str) -> Row {
    Row { holds, ..row }
}

const ANGLE_HOLD: &str =
    "the interior angle at the next body, the masses and the momentum controls";
const POLAR_HOLD: &str = "the other gap, the masses and the momentum controls";
const AZIMUTH_HOLD: &str = "the azimuth, the masses and the momentum controls";

/// The rows of this module.
pub static ROWS: &[Row] = &[
    exact(
        bounded_angle(
            derived("γ₀", CONFIG, interior_0, set_interior_0),
            ANGLE_HOLD,
        ),
        dinterior_0,
        &[Kink::OrderSwitch],
    ),
    exact(
        bounded_angle(
            derived("γ₁", CONFIG, interior_1, set_interior_1),
            ANGLE_HOLD,
        ),
        dinterior_1,
        &[Kink::OrderSwitch],
    ),
    exact(
        bounded_angle(
            derived("γ₂", CONFIG, interior_2, set_interior_2),
            ANGLE_HOLD,
        ),
        dinterior_2,
        &[Kink::OrderSwitch],
    ),
    exact(
        periodic(derived("φ₁ − φ₀", CONFIG, gap_1, set_gap_1), POLAR_HOLD),
        dgap_1,
        &[Kink::Pole],
    ),
    exact(
        periodic(derived("φ₂ − φ₀", CONFIG, gap_2, set_gap_2), POLAR_HOLD),
        dgap_2,
        &[Kink::Pole],
    ),
    exact(
        held(
            derived("signed area", CONFIG, signed_area, set_signed_area),
            AZIMUTH_HOLD,
        ),
        dsigned_area,
        &[],
    ),
    exact(
        held(
            derived("elongation", CONFIG, elongation, set_elongation),
            AZIMUTH_HOLD,
        ),
        delongation,
        &[Kink::ClampEdge],
    ),
    exact(
        bounded_angle(
            derived(
                "distance to the equilateral shape",
                CONFIG,
                distance_plus,
                set_distance_plus,
            ),
            AZIMUTH_HOLD,
        ),
        ddistance_plus,
        &[Kink::ClampEdge],
    ),
    exact(
        Row {
            forward: Some(distance_nearest),
            ..base("distance to the nearest equilateral shape", CONFIG)
        },
        ddistance_nearest,
        &[Kink::OrderSwitch, Kink::ClampEdge],
    ),
];
