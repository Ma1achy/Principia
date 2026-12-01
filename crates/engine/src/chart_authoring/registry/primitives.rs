//! The rows of the 6 Nov table that are pure algebra on a state: the momentum block's splits, scales and directions
//! (design § 3.1). Each has a forward, its own closed inverse and a stated `Holds`.
//!
//! The Jacobi momenta are `p_ρ = (m₀p₁ − m₁p₀)/(m₀ + m₁)` and `p_λ = p₂` (the total momentum is zero), conjugate to
//! the unweighted `ρ = r₁ − r₀` and `λ = r₂ − r₀₁`. `K = K_ρ + K_λ` and `L_z = L_ρ + L_λ` exactly. Headings are
//! measured from the Jacobi vector `ρ`, the canonical frame's `+x`, so a rotation of the whole state leaves them
//! alone.
//!
//! Every inverse that moves one Jacobi vector rebuilds the three momenta from `(p_ρ, p_λ)`, so `Σp = 0` holds by
//! construction. A row that moves the whole momentum block (`h`, `K_shape`, `L²E`) builds its parts from `r` and `m`.

use kernel::chazy::chazy_qk;
use kernel::decode::Ic;

use super::{
    angular_momentum, energy, inertia, invariant, jacobi, kinetic, norm, potential,
    set_angular_momentum, Extension, Row, Scale,
};

pub(super) type V = [f64; 2];

pub(super) fn dot(a: V, b: V) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}

pub(super) fn cross(a: V, b: V) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}

pub(super) fn perp(a: V) -> V {
    [-a[1], a[0]]
}

pub(super) fn scaled(a: V, c: f64) -> V {
    [c * a[0], c * a[1]]
}

pub(super) fn add(a: V, b: V) -> V {
    [a[0] + b[0], a[1] + b[1]]
}

/// The Jacobi momenta `(p_ρ, p_λ)`.
pub fn jacobi_momenta(ic: &Ic<f64>) -> (V, V) {
    let [m0, m1, _] = ic.m;
    let s = m0 + m1;
    let p_rho = [
        (m0 * ic.p[1][0] - m1 * ic.p[0][0]) / s,
        (m0 * ic.p[1][1] - m1 * ic.p[0][1]) / s,
    ];
    (p_rho, ic.p[2])
}

/// `ic` with the momenta rebuilt from `(p_ρ, p_λ)`.
pub(super) fn with_jacobi_momenta(ic: &Ic<f64>, p_rho: V, p_lambda: V) -> Ic<f64> {
    let [m0, m1, _] = ic.m;
    let s = m0 + m1;
    let mut out = *ic;
    out.p[0] = add(scaled(p_lambda, -m0 / s), scaled(p_rho, -1.0));
    out.p[1] = add(scaled(p_lambda, -m1 / s), p_rho);
    out.p[2] = p_lambda;
    out
}

pub(super) fn mu_rho(ic: &Ic<f64>) -> f64 {
    ic.m[0] * ic.m[1] / (ic.m[0] + ic.m[1])
}

pub(super) fn mu_lambda(ic: &Ic<f64>) -> f64 {
    ic.m[2] * (ic.m[0] + ic.m[1]) / (ic.m[0] + ic.m[1] + ic.m[2])
}

/// `Σ rᵢ·pᵢ`, the dilation momentum.
fn radial_sum(ic: &Ic<f64>) -> f64 {
    (0..3).map(|i| dot(ic.r[i], ic.p[i])).sum()
}

/// `h`'s forward: `Σ r·p · I^(−1/4)`, scale-free.
fn dilation(ic: &Ic<f64>) -> f64 {
    radial_sum(ic) * libm::pow(inertia(ic), -0.25)
}

/// The momenta with `Σ rᵢ·pᵢ` moved to `s`, by `pᵢ += c mᵢ rᵢ` (`Σ mᵢrᵢ = 0`, and `r ∧ r = 0` keeps `L_z`).
fn with_radial_sum(ic: &Ic<f64>, s: f64) -> Option<Ic<f64>> {
    if !s.is_finite() {
        return None;
    }
    let c = (s - radial_sum(ic)) / inertia(ic);
    let mut out = *ic;
    for i in 0..3 {
        out.p[i] = add(ic.p[i], scaled(ic.r[i], c * ic.m[i]));
    }
    Some(out)
}

fn set_dilation(ic: &Ic<f64>, x: f64) -> Option<Ic<f64>> {
    with_radial_sum(ic, x * libm::pow(inertia(ic), 0.25))
}

fn k_dil(ic: &Ic<f64>) -> f64 {
    radial_sum(ic).powi(2) / (2.0 * inertia(ic))
}

fn k_rot(ic: &Ic<f64>) -> f64 {
    angular_momentum(ic).powi(2) / (2.0 * inertia(ic))
}

fn k_shape(ic: &Ic<f64>) -> f64 {
    kinetic(ic) - k_dil(ic) - k_rot(ic)
}

/// The sign of `x`, `+1` at zero: `K_dil` and `K_rot` lose it, so their inverse keeps the state's.
pub(super) fn sign(x: f64) -> f64 {
    if x < 0.0 {
        -1.0
    } else {
        1.0
    }
}

fn set_k_dil(ic: &Ic<f64>, x: f64) -> Option<Ic<f64>> {
    (x >= 0.0).then_some(())?;
    with_radial_sum(ic, sign(radial_sum(ic)) * (2.0 * inertia(ic) * x).sqrt())
}

fn set_k_rot(ic: &Ic<f64>, x: f64) -> Option<Ic<f64>> {
    (x >= 0.0).then_some(())?;
    set_angular_momentum(
        ic,
        sign(angular_momentum(ic)) * (2.0 * inertia(ic) * x).sqrt(),
    )
}

/// The momenta's `Jr` part at the state's own `L_z`: `(L_z/I) mᵢ Jrᵢ`.
fn rigid_part(ic: &Ic<f64>) -> [V; 3] {
    let c = angular_momentum(ic) / inertia(ic);
    std::array::from_fn(|i| scaled(perp(ic.r[i]), c * ic.m[i]))
}

/// The momenta's dilation part: `(Σ r·p / I) mᵢ rᵢ`.
fn dilation_part(ic: &Ic<f64>) -> [V; 3] {
    let c = radial_sum(ic) / inertia(ic);
    std::array::from_fn(|i| scaled(ic.r[i], c * ic.m[i]))
}

/// `ic` with `p = fixed + c·(p − fixed)`.
fn scale_about(ic: &Ic<f64>, fixed: [V; 3], c: f64) -> Ic<f64> {
    let mut out = *ic;
    for (i, f) in fixed.iter().enumerate() {
        out.p[i] = add(*f, scaled([ic.p[i][0] - f[0], ic.p[i][1] - f[1]], c));
    }
    out
}

fn set_k_shape(ic: &Ic<f64>, x: f64) -> Option<Ic<f64>> {
    let now = k_shape(ic);
    (now > 0.0 && x >= 0.0 && x.is_finite()).then_some(())?;
    let (d, r) = (dilation_part(ic), rigid_part(ic));
    let fixed = std::array::from_fn(|i| add(d[i], r[i]));
    Some(scale_about(ic, fixed, (x / now).sqrt()))
}

/// `L²E`, `−L_z²·E`: positive where bound, a scale-free number at `ε = 0`.
fn l2e(ic: &Ic<f64>) -> f64 {
    -angular_momentum(ic).powi(2) * energy(ic)
}

/// `L²E = x`, `E` held: `L_z` to `±√(x/−E)` (the state's sign), then the part of the momenta off `Jr` rescaled to
/// restore `E`. Loses `L_z`'s sign and has its pole at `L_z = 0`: `None` at `E = 0` and where the rest has no energy
/// left.
fn set_l2e(ic: &Ic<f64>, x: f64) -> Option<Ic<f64>> {
    let e = energy(ic);
    let l2 = x / -e;
    (e != 0.0 && l2 >= 0.0 && l2.is_finite()).then_some(())?;
    let l = sign(angular_momentum(ic)) * l2.sqrt();
    let i = inertia(ic);
    let rest_now = kinetic(ic) - k_rot(ic);
    let rest_then = (e - potential(ic)) - l * l / (2.0 * i);
    (rest_now > 0.0 && rest_then >= 0.0).then_some(())?;
    let old = rigid_part(ic);
    let jr: [V; 3] = std::array::from_fn(|k| scaled(perp(ic.r[k]), l / i * ic.m[k]));
    let mut out = *ic;
    let c = (rest_then / rest_now).sqrt();
    for k in 0..3 {
        let rest = [ic.p[k][0] - old[k][0], ic.p[k][1] - old[k][1]];
        out.p[k] = add(jr[k], scaled(rest, c));
    }
    Some(out)
}

fn k_rho(ic: &Ic<f64>) -> f64 {
    let (p, _) = jacobi_momenta(ic);
    dot(p, p) / (2.0 * mu_rho(ic))
}

fn k_lambda(ic: &Ic<f64>) -> f64 {
    let (_, p) = jacobi_momenta(ic);
    dot(p, p) / (2.0 * mu_lambda(ic))
}

fn set_k_rho(ic: &Ic<f64>, x: f64) -> Option<Ic<f64>> {
    let now = k_rho(ic);
    (now > 0.0 && x >= 0.0 && x.is_finite()).then_some(())?;
    let (p_rho, p_lambda) = jacobi_momenta(ic);
    Some(with_jacobi_momenta(
        ic,
        scaled(p_rho, (x / now).sqrt()),
        p_lambda,
    ))
}

fn set_k_lambda(ic: &Ic<f64>, x: f64) -> Option<Ic<f64>> {
    let now = k_lambda(ic);
    (now > 0.0 && x >= 0.0 && x.is_finite()).then_some(())?;
    let (p_rho, p_lambda) = jacobi_momenta(ic);
    Some(with_jacobi_momenta(
        ic,
        p_rho,
        scaled(p_lambda, (x / now).sqrt()),
    ))
}

fn l_rho(ic: &Ic<f64>) -> f64 {
    let (rho, _) = jacobi(ic);
    cross(rho, jacobi_momenta(ic).0)
}

fn l_lambda(ic: &Ic<f64>) -> f64 {
    let (_, lambda) = jacobi(ic);
    cross(lambda, jacobi_momenta(ic).1)
}

/// `ic` with the part of `p_ρ` across `ρ` moved so that `L_ρ = x`, `p_ρ`'s part along `ρ` held.
fn set_l_rho(ic: &Ic<f64>, x: f64) -> Option<Ic<f64>> {
    x.is_finite().then_some(())?;
    let (rho, _) = jacobi(ic);
    let (p_rho, p_lambda) = jacobi_momenta(ic);
    let c = (x - cross(rho, p_rho)) / dot(rho, rho);
    Some(with_jacobi_momenta(
        ic,
        add(p_rho, scaled(perp(rho), c)),
        p_lambda,
    ))
}

fn set_l_lambda(ic: &Ic<f64>, x: f64) -> Option<Ic<f64>> {
    x.is_finite().then_some(())?;
    let (_, lambda) = jacobi(ic);
    let (p_rho, p_lambda) = jacobi_momenta(ic);
    let c = (x - cross(lambda, p_lambda)) / dot(lambda, lambda);
    Some(with_jacobi_momenta(
        ic,
        p_rho,
        add(p_lambda, scaled(perp(lambda), c)),
    ))
}

/// The inner share of `L_z`, `L_ρ/L_z`. Counter-rotating is `s < 0` or `s > 1`, not the sign of `s`.
fn inner_share(ic: &Ic<f64>) -> f64 {
    l_rho(ic) / angular_momentum(ic)
}

/// `L_ρ/L_z = x`, `L_z` held: the two across-parts move together. `None` at the pole `L_z = 0`.
fn set_inner_share(ic: &Ic<f64>, x: f64) -> Option<Ic<f64>> {
    let l = angular_momentum(ic);
    (l != 0.0 && x.is_finite()).then_some(())?;
    let (rho, lambda) = jacobi(ic);
    let (p_rho, p_lambda) = jacobi_momenta(ic);
    let c_rho = (x * l - cross(rho, p_rho)) / dot(rho, rho);
    let c_lambda = ((1.0 - x) * l - cross(lambda, p_lambda)) / dot(lambda, lambda);
    Some(with_jacobi_momenta(
        ic,
        add(p_rho, scaled(perp(rho), c_rho)),
        add(p_lambda, scaled(perp(lambda), c_lambda)),
    ))
}

/// The angle of `p` from `axis`, in `(−π, π]`.
fn from_axis(axis: V, p: V) -> f64 {
    libm::atan2(cross(axis, p), dot(axis, p))
}

/// `p`'s length at the angle `x` from `axis`.
fn at_angle(axis: V, p: V, x: f64) -> Option<V> {
    let (n, a) = (norm(p), norm(axis));
    (n > 0.0 && a > 0.0 && x.is_finite()).then_some(())?;
    let u = scaled(axis, 1.0 / a);
    Some(scaled(
        add(scaled(u, libm::cos(x)), scaled(perp(u), libm::sin(x))),
        n,
    ))
}

/// Body `i`'s momentum, and which Jacobi vector its row holds: bodies 0 and 1 hold `p_λ`, body 2 holds `p_ρ`.
fn with_body_momentum(ic: &Ic<f64>, i: usize, p: V) -> Ic<f64> {
    let [m0, m1, _] = ic.m;
    let s = m0 + m1;
    let (p_rho, p_lambda) = jacobi_momenta(ic);
    match i {
        0 => with_jacobi_momenta(
            ic,
            add(scaled(p, -1.0), scaled(p_lambda, -m0 / s)),
            p_lambda,
        ),
        1 => with_jacobi_momenta(ic, add(p, scaled(p_lambda, m1 / s)), p_lambda),
        _ => with_jacobi_momenta(ic, p_rho, p),
    }
}

fn speed_of(ic: &Ic<f64>, i: usize) -> f64 {
    norm(ic.p[i]) / ic.m[i]
}

fn set_speed_of(ic: &Ic<f64>, x: f64, i: usize) -> Option<Ic<f64>> {
    let n = norm(ic.p[i]);
    (n > 0.0 && x >= 0.0 && x.is_finite()).then_some(())?;
    Some(with_body_momentum(ic, i, scaled(ic.p[i], ic.m[i] * x / n)))
}

fn heading_of(ic: &Ic<f64>, i: usize) -> f64 {
    from_axis(jacobi(ic).0, ic.p[i])
}

fn set_heading_of(ic: &Ic<f64>, x: f64, i: usize) -> Option<Ic<f64>> {
    Some(with_body_momentum(
        ic,
        i,
        at_angle(jacobi(ic).0, ic.p[i], x)?,
    ))
}

fn speed_0(ic: &Ic<f64>) -> f64 {
    speed_of(ic, 0)
}
fn set_speed_0(ic: &Ic<f64>, x: f64) -> Option<Ic<f64>> {
    set_speed_of(ic, x, 0)
}
fn heading_0(ic: &Ic<f64>) -> f64 {
    heading_of(ic, 0)
}
fn set_heading_0(ic: &Ic<f64>, x: f64) -> Option<Ic<f64>> {
    set_heading_of(ic, x, 0)
}
fn speed_1(ic: &Ic<f64>) -> f64 {
    speed_of(ic, 1)
}
fn set_speed_1(ic: &Ic<f64>, x: f64) -> Option<Ic<f64>> {
    set_speed_of(ic, x, 1)
}
fn heading_1(ic: &Ic<f64>) -> f64 {
    heading_of(ic, 1)
}
fn set_heading_1(ic: &Ic<f64>, x: f64) -> Option<Ic<f64>> {
    set_heading_of(ic, x, 1)
}
fn speed_2(ic: &Ic<f64>) -> f64 {
    speed_of(ic, 2)
}
fn set_speed_2(ic: &Ic<f64>, x: f64) -> Option<Ic<f64>> {
    set_speed_of(ic, x, 2)
}
fn heading_2(ic: &Ic<f64>) -> f64 {
    heading_of(ic, 2)
}
fn set_heading_2(ic: &Ic<f64>, x: f64) -> Option<Ic<f64>> {
    set_heading_of(ic, x, 2)
}

/// `γ_ρ`, `p_ρ`'s angle from `ρ` (the canonical frame's `∠p_ρ`).
fn gamma_rho(ic: &Ic<f64>) -> f64 {
    from_axis(jacobi(ic).0, jacobi_momenta(ic).0)
}

fn set_gamma_rho(ic: &Ic<f64>, x: f64) -> Option<Ic<f64>> {
    let (rho, _) = jacobi(ic);
    let (p_rho, p_lambda) = jacobi_momenta(ic);
    Some(with_jacobi_momenta(ic, at_angle(rho, p_rho, x)?, p_lambda))
}

/// `γ_λ`, `p_λ`'s angle from `λ`: `∠p_λ − β`.
fn gamma_lambda(ic: &Ic<f64>) -> f64 {
    from_axis(jacobi(ic).1, ic.p[2])
}

fn set_gamma_lambda(ic: &Ic<f64>, x: f64) -> Option<Ic<f64>> {
    let (_, lambda) = jacobi(ic);
    let (p_rho, p_lambda) = jacobi_momenta(ic);
    Some(with_jacobi_momenta(
        ic,
        p_rho,
        at_angle(lambda, p_lambda, x)?,
    ))
}

/// The third body's speed against escape, `√chazy_qk[2]`: below 1 bound, 1 parabolic.
fn third_against_escape(ic: &Ic<f64>) -> f64 {
    chazy_qk(ic.m, ic.r, ic.p)[2].sqrt()
}

/// `p_λ` scaled to the ratio `x`, `p_ρ` and the direction of `p_λ` held (the ratio is `∝ ‖p_λ‖`).
fn set_third_against_escape(ic: &Ic<f64>, x: f64) -> Option<Ic<f64>> {
    let now = third_against_escape(ic);
    (now > 0.0 && x >= 0.0 && x.is_finite()).then_some(())?;
    let (p_rho, p_lambda) = jacobi_momenta(ic);
    Some(with_jacobi_momenta(ic, p_rho, scaled(p_lambda, x / now)))
}

const fn affine(row: Row) -> Row {
    Row {
        extension: Extension::Affine,
        ..row
    }
}

const fn angle(row: Row) -> Row {
    Row {
        extension: Extension::Periodic,
        angle_like: true,
        scale: Scale::Free,
        ..row
    }
}

const fn free(row: Row) -> Row {
    Row {
        scale: Scale::Free,
        ..row
    }
}

const V_HOLD: &str = "the heading, and the other Jacobi vector";
const H_HOLD: &str = "the speed, and the other Jacobi vector";

/// The rows of this module.
pub static ROWS: &[Row] = &[
    invariant("K_ρ", k_rho, set_k_rho, "p_ρ's direction, and p_λ"),
    invariant("K_λ", k_lambda, set_k_lambda, "p_λ's direction, and p_ρ"),
    affine(invariant(
        "L_ρ",
        l_rho,
        set_l_rho,
        "p_ρ's part along ρ, and p_λ",
    )),
    affine(invariant(
        "L_λ",
        l_lambda,
        set_l_lambda,
        "p_λ's part along λ, and p_ρ",
    )),
    free(affine(invariant(
        "h",
        dilation,
        set_dilation,
        "L_z, and the shape momenta",
    ))),
    invariant("K_dil", k_dil, set_k_dil, "L_z, and the shape momenta"),
    invariant("K_rot", k_rot, set_k_rot, "the momenta off Jr"),
    invariant(
        "K_shape",
        k_shape,
        set_k_shape,
        "the dilation and rotation parts",
    ),
    free(invariant(
        "L²E",
        l2e,
        set_l2e,
        "E, and the direction of the momenta off Jr",
    )),
    free(affine(invariant(
        "L_ρ/L_z",
        inner_share,
        set_inner_share,
        "L_z, and the parts of p_ρ, p_λ along ρ, λ",
    ))),
    invariant("v₀", speed_0, set_speed_0, V_HOLD),
    invariant("v₁", speed_1, set_speed_1, V_HOLD),
    invariant("v₂", speed_2, set_speed_2, "the heading, and p_ρ"),
    angle(invariant("ψ₀", heading_0, set_heading_0, H_HOLD)),
    angle(invariant("ψ₁", heading_1, set_heading_1, H_HOLD)),
    angle(invariant(
        "ψ₂",
        heading_2,
        set_heading_2,
        "the speed, and p_ρ",
    )),
    angle(invariant("γ_ρ", gamma_rho, set_gamma_rho, "‖p_ρ‖, and p_λ")),
    angle(invariant(
        "γ_λ",
        gamma_lambda,
        set_gamma_lambda,
        "‖p_λ‖, and p_ρ",
    )),
    free(invariant(
        "v₂/v_esc",
        third_against_escape,
        set_third_against_escape,
        "p_λ's direction, and p_ρ",
    )),
];
