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

use kernel::chart::fixed_k::rigid_momenta;
use kernel::chart::Float;
use kernel::chazy::chazy_qk;
use kernel::decode::Ic;
use kernel::dual::Dual;
use kernel::slope::Kink;
use kernel::Real;

use super::{
    angular_momentum, dangular_momentum, denergy, dinertia, djacobi, dkinetic, dnorm, dpotential,
    energy, exact, inertia, invariant, jacobi, kinetic, no_slope, norm, potential,
    set_angular_momentum, Extension, Hold, Row, Scale,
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

/// `k = T/|U|`, the virial coefficient: half the virial ratio `Q`.
fn virial_coefficient(ic: &Ic<f64>) -> f64 {
    kinetic(ic) / -potential(ic)
}

/// `k = x`: the momenta replaced by the rigid rotation of the state's configuration at `k = x`, counter-clockwise
/// (`L_z ≥ 0`). The whole momentum block is rebuilt, so neither the direction nor the scale of the old momenta is kept.
fn set_virial_coefficient(ic: &Ic<f64>, x: f64) -> Option<Ic<f64>> {
    (x >= 0.0 && x.is_finite()).then_some(())?;
    let total: f64 = ic.m.iter().sum();
    let c: V = std::array::from_fn(|a| (0..3).map(|j| ic.m[j] * ic.r[j][a]).sum::<f64>() / total);
    let about: [V; 3] = std::array::from_fn(|j| [ic.r[j][0] - c[0], ic.r[j][1] - c[1]]);
    let mut out = *ic;
    out.p = rigid_momenta(ic.m, about, x, false);
    Some(out)
}

fn dvirial_coefficient(ic: &Ic<Dual>) -> Dual {
    dkinetic(ic) / -dpotential(ic)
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

// ── Forwards on the dual numbers ──────────────────────────────────────────────────────────────────────────────────

// Each is the f64 forward above written once more over `Dual`: the same formula, so its value is the forward's and its
// slope the exact one. A norm, a square root of a sum of squares and an angle of a vector are not differentiable where
// the vector is zero: that is the row's `Pole`.

type DV = [Dual; 2];

fn ddot(a: DV, b: DV) -> Dual {
    a[0] * b[0] + a[1] * b[1]
}

fn dcross(a: DV, b: DV) -> Dual {
    a[0] * b[1] - a[1] * b[0]
}

fn djacobi_momenta(ic: &Ic<Dual>) -> (DV, DV) {
    let [m0, m1, _] = ic.m;
    let s = m0 + m1;
    (
        [
            (m0 * ic.p[1][0] - m1 * ic.p[0][0]) / s,
            (m0 * ic.p[1][1] - m1 * ic.p[0][1]) / s,
        ],
        ic.p[2],
    )
}

fn dmu_rho(ic: &Ic<Dual>) -> Dual {
    ic.m[0] * ic.m[1] / (ic.m[0] + ic.m[1])
}

fn dmu_lambda(ic: &Ic<Dual>) -> Dual {
    ic.m[2] * (ic.m[0] + ic.m[1]) / (ic.m[0] + ic.m[1] + ic.m[2])
}

fn dradial_sum(ic: &Ic<Dual>) -> Dual {
    (0..3)
        .map(|i| ddot(ic.r[i], ic.p[i]))
        .fold(Dual::constant(0.0), |a, b| a + b)
}

fn ddilation(ic: &Ic<Dual>) -> Dual {
    dradial_sum(ic) * Real::power(dinertia(ic), Dual::constant(-0.25))
}

fn dk_dil(ic: &Ic<Dual>) -> Dual {
    let s = dradial_sum(ic);
    s * s / (Dual::constant(2.0) * dinertia(ic))
}

fn dk_rot(ic: &Ic<Dual>) -> Dual {
    let l = dangular_momentum(ic);
    l * l / (Dual::constant(2.0) * dinertia(ic))
}

fn dk_shape(ic: &Ic<Dual>) -> Dual {
    dkinetic(ic) - dk_dil(ic) - dk_rot(ic)
}

fn dl2e(ic: &Ic<Dual>) -> Dual {
    let l = dangular_momentum(ic);
    -(l * l) * denergy(ic)
}

fn dk_rho(ic: &Ic<Dual>) -> Dual {
    let (p, _) = djacobi_momenta(ic);
    ddot(p, p) / (Dual::constant(2.0) * dmu_rho(ic))
}

fn dk_lambda(ic: &Ic<Dual>) -> Dual {
    let (_, p) = djacobi_momenta(ic);
    ddot(p, p) / (Dual::constant(2.0) * dmu_lambda(ic))
}

fn dl_rho(ic: &Ic<Dual>) -> Dual {
    dcross(djacobi(ic).0, djacobi_momenta(ic).0)
}

fn dl_lambda(ic: &Ic<Dual>) -> Dual {
    dcross(djacobi(ic).1, djacobi_momenta(ic).1)
}

fn dinner_share(ic: &Ic<Dual>) -> Dual {
    dl_rho(ic) / dangular_momentum(ic)
}

fn dspeed(ic: &Ic<Dual>, i: usize) -> Dual {
    dnorm(ic.p[i]) / ic.m[i]
}

fn dfrom_axis(axis: DV, p: DV) -> Dual {
    Real::arctan2(dcross(axis, p), ddot(axis, p))
}

fn dspeed_0(ic: &Ic<Dual>) -> Dual {
    dspeed(ic, 0)
}
fn dspeed_1(ic: &Ic<Dual>) -> Dual {
    dspeed(ic, 1)
}
fn dspeed_2(ic: &Ic<Dual>) -> Dual {
    dspeed(ic, 2)
}
fn dheading_0(ic: &Ic<Dual>) -> Dual {
    dfrom_axis(djacobi(ic).0, ic.p[0])
}
fn dheading_1(ic: &Ic<Dual>) -> Dual {
    dfrom_axis(djacobi(ic).0, ic.p[1])
}
fn dheading_2(ic: &Ic<Dual>) -> Dual {
    dfrom_axis(djacobi(ic).0, ic.p[2])
}

fn dgamma_rho(ic: &Ic<Dual>) -> Dual {
    dfrom_axis(djacobi(ic).0, djacobi_momenta(ic).0)
}

fn dgamma_lambda(ic: &Ic<Dual>) -> Dual {
    dfrom_axis(djacobi(ic).1, ic.p[2])
}

/// `√(K/U)` of body 2 against the centre of mass of 0, 1: `chazy_qk`'s `out_kup` formula, which is generic over a
/// width trait the dual does not take, so it is written again here.
fn dthird_against_escape(ic: &Ic<Dual>) -> Dual {
    let [m0, m1, m2] = ic.m;
    let mp = m0 + m1;
    let v = |i: usize| [ic.p[i][0] / ic.m[i], ic.p[i][1] / ic.m[i]];
    let (v0, v1, v2) = (v(0), v(1), v(2));
    let c = [
        (m0 * ic.r[0][0] + m1 * ic.r[1][0]) / mp,
        (m0 * ic.r[0][1] + m1 * ic.r[1][1]) / mp,
    ];
    let w = [
        (m0 * v0[0] + m1 * v1[0]) / mp,
        (m0 * v0[1] + m1 * v1[1]) / mp,
    ];
    let dr = [ic.r[2][0] - c[0], ic.r[2][1] - c[1]];
    let dv = [v2[0] - w[0], v2[1] - w[1]];
    let mu = m2 * mp / (m2 + mp);
    let d = dnorm(dr);
    let k = Dual::constant(0.5) * mu * ddot(dv, dv);
    Float::sqrt(k / (m2 * mp / d))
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

// ── Zare & Chesley's isosceles section `(Q₁, P₁)` ───────────────────────────────────────────────────────────────

/// `Q₁ = √(1 − T/|U|)`, the virial coefficient read as Zare & Chesley's Levi-Civita base coordinate on their section
/// (`kernel::chart::isosceles`), and `−√(T/|U| − 1)` past `E = 0`.
/// The plan is unclear here; chose `−√(k − 1)` past `E = 0`, where the paper has no `Q₁`, so the row is finite on every
/// state and a monotone warp of `k`; the chart rejects `Q₁ ≤ 0`.
fn zc_q1(ic: &Ic<f64>) -> f64 {
    let d = 1.0 - virial_coefficient(ic);
    if d < 0.0 {
        -(-d).sqrt()
    } else {
        d.sqrt()
    }
}

/// `ρ̂` and `p_ρ`'s part along it.
fn rho_along(ic: &Ic<f64>) -> Option<(V, f64)> {
    let (rho, _) = jacobi(ic);
    let n = norm(rho);
    (n > 0.0).then_some(())?;
    let u = scaled(rho, 1.0 / n);
    Some((u, dot(jacobi_momenta(ic).0, u)))
}

/// `P₁ = (p_ρ·ρ̂)/√(2μ_ρ|U|)`: the pair's kinetic energy along its line over `|U|`, signed by the pair separating. On the
/// section `P₁² + Q₁² ≤ 1`.
fn zc_p1(ic: &Ic<f64>) -> f64 {
    rho_along(ic).map_or(f64::NAN, |(_, a)| {
        a / (2.0 * mu_rho(ic) * -potential(ic)).sqrt()
    })
}

/// `ic` with `p_ρ`'s part along `ρ` set to `along` and the rest of the momenta (`p_ρ` across `ρ`, and `p_λ`) scaled as one
/// so that `T = t`. `None` where `t` leaves the rest a negative energy, or a positive one it has no direction to take.
fn with_pair_part(ic: &Ic<f64>, along: f64, t: f64) -> Option<Ic<f64>> {
    let (u, a) = rho_along(ic)?;
    let (p_rho, p_lambda) = jacobi_momenta(ic);
    let across = add(p_rho, scaled(u, -a));
    let rest = (dot(across, across) / mu_rho(ic) + dot(p_lambda, p_lambda) / mu_lambda(ic)) / 2.0;
    let then = t - along * along / (2.0 * mu_rho(ic));
    (then >= 0.0 && then.is_finite() && (rest > 0.0 || then == 0.0)).then_some(())?;
    let c = if then == 0.0 {
        0.0
    } else {
        (then / rest).sqrt()
    };
    Some(with_jacobi_momenta(
        ic,
        add(scaled(across, c), scaled(u, along)),
        scaled(p_lambda, c),
    ))
}

/// `Q₁ = x`, `P₁` held: the rest of the momenta scaled so that `T/|U| = 1 − x²`. `None` off `[0, 1]` and past the disc.
fn set_zc_q1(ic: &Ic<f64>, x: f64) -> Option<Ic<f64>> {
    (0.0..=1.0).contains(&x).then_some(())?;
    let (_, a) = rho_along(ic)?;
    with_pair_part(ic, a, (1.0 - x * x) * -potential(ic))
}

/// `P₁ = x`, `Q₁` held: `p_ρ`'s part along `ρ` set, and the rest of the momenta scaled to keep `T`. `None` past the disc.
fn set_zc_p1(ic: &Ic<f64>, x: f64) -> Option<Ic<f64>> {
    x.is_finite().then_some(())?;
    let along = x * (2.0 * mu_rho(ic) * -potential(ic)).sqrt();
    with_pair_part(ic, along, kinetic(ic))
}

// ── Mikkola–Hietarinta `(R, θ)` ─────────────────────────────────────────────────────────────────────────────────

/// `R_MAX`, `R` at `k = 0`: Mikkola & Hietarinta 1989's `|U| = 2.5/R` at their unit masses and `E = −1`.
fn mh_r_max() -> f64 {
    2.0 + 1.0 / 2.0
}

/// `R = R_MAX·(1 − k)`, the virial coefficient read as the paper's start distance.
fn mh_r(ic: &Ic<f64>) -> f64 {
    mh_r_max() * (1.0 - virial_coefficient(ic))
}

/// The momenta scaled whole, so `T/|U|` is `1 − x/R_MAX` and every direction is held. `None` past `R_MAX` (no real
/// `T`) and where the state has no momentum to scale.
fn set_mh_r(ic: &Ic<f64>, x: f64) -> Option<Ic<f64>> {
    let (now, then) = (virial_coefficient(ic), 1.0 - x / mh_r_max());
    (now > 0.0 && then >= 0.0 && then.is_finite()).then_some(())?;
    Some(scale_about(ic, [[0.0; 2]; 3], (then / now).sqrt()))
}

/// The mass-weighted momentum block along `ρ̂`: `(p_ρ·ρ̂/√μ_ρ, p_λ·ρ̂/√μ_λ)`, the pair whose polar angle is `θ`.
fn mh_block(ic: &Ic<f64>) -> Option<([f64; 2], f64, f64)> {
    let (rho, _) = jacobi(ic);
    let n = norm(rho);
    (n > 0.0).then_some(())?;
    let u = scaled(rho, 1.0 / n);
    let (p_rho, p_lambda) = jacobi_momenta(ic);
    Some((
        u,
        dot(p_rho, u) / mu_rho(ic).sqrt(),
        dot(p_lambda, u) / mu_lambda(ic).sqrt(),
    ))
}

/// `θ`, the polar angle of the mass-weighted momentum block along `ρ̂`: `atan2(p̃_λ, p̃_ρ)`. `θ = 0, π` is `λ̇ = 0`, the
/// homothetic Euler motion; `π/2` is `ρ̇ = 0`.
fn mh_theta(ic: &Ic<f64>) -> f64 {
    mh_block(ic).map_or(f64::NAN, |(_, a, b)| libm::atan2(b, a))
}

/// The block's polar angle moved to `x` at its own length, so `T` and the parts off `ρ̂` are held.
fn set_mh_theta(ic: &Ic<f64>, x: f64) -> Option<Ic<f64>> {
    let (u, a, b) = mh_block(ic)?;
    let s = libm::hypot(a, b);
    (s > 0.0 && x.is_finite()).then_some(())?;
    let (p_rho, p_lambda) = jacobi_momenta(ic);
    let (da, db) = (s * libm::cos(x) - a, s * libm::sin(x) - b);
    Some(with_jacobi_momenta(
        ic,
        add(p_rho, scaled(u, da * mu_rho(ic).sqrt())),
        add(p_lambda, scaled(u, db * mu_lambda(ic).sqrt())),
    ))
}

/// The rows of this module.
pub static ROWS: &[Row] = &[
    exact(
        invariant("K_ρ", k_rho, set_k_rho, "p_ρ's direction, and p_λ"),
        dk_rho,
        &[],
    ),
    exact(
        invariant("K_λ", k_lambda, set_k_lambda, "p_λ's direction, and p_ρ"),
        dk_lambda,
        &[],
    ),
    exact(
        affine(invariant(
            "L_ρ",
            l_rho,
            set_l_rho,
            "p_ρ's part along ρ, and p_λ",
        )),
        dl_rho,
        &[],
    ),
    exact(
        affine(invariant(
            "L_λ",
            l_lambda,
            set_l_lambda,
            "p_λ's part along λ, and p_ρ",
        )),
        dl_lambda,
        &[],
    ),
    exact(
        free(affine(invariant(
            "h",
            dilation,
            set_dilation,
            "L_z, and the shape momenta",
        ))),
        ddilation,
        &[],
    ),
    exact(
        invariant("K_dil", k_dil, set_k_dil, "L_z, and the shape momenta"),
        dk_dil,
        &[],
    ),
    exact(
        invariant("K_rot", k_rot, set_k_rot, "the momenta off Jr"),
        dk_rot,
        &[],
    ),
    exact(
        invariant(
            "K_shape",
            k_shape,
            set_k_shape,
            "the dilation and rotation parts",
        ),
        dk_shape,
        &[],
    ),
    exact(
        free(invariant(
            "L²E",
            l2e,
            set_l2e,
            "E, and the direction of the momenta off Jr",
        )),
        dl2e,
        &[],
    ),
    exact(
        free(affine(invariant(
            "L_ρ/L_z",
            inner_share,
            set_inner_share,
            "L_z, and the parts of p_ρ, p_λ along ρ, λ",
        ))),
        dinner_share,
        &[Kink::Pole],
    ),
    exact(
        invariant("v₀", speed_0, set_speed_0, V_HOLD),
        dspeed_0,
        &[Kink::Pole],
    ),
    exact(
        invariant("v₁", speed_1, set_speed_1, V_HOLD),
        dspeed_1,
        &[Kink::Pole],
    ),
    exact(
        invariant("v₂", speed_2, set_speed_2, "the heading, and p_ρ"),
        dspeed_2,
        &[Kink::Pole],
    ),
    exact(
        angle(invariant("ψ₀", heading_0, set_heading_0, H_HOLD)),
        dheading_0,
        &[Kink::Pole],
    ),
    exact(
        angle(invariant("ψ₁", heading_1, set_heading_1, H_HOLD)),
        dheading_1,
        &[Kink::Pole],
    ),
    exact(
        angle(invariant(
            "ψ₂",
            heading_2,
            set_heading_2,
            "the speed, and p_ρ",
        )),
        dheading_2,
        &[Kink::Pole],
    ),
    exact(
        angle(invariant("γ_ρ", gamma_rho, set_gamma_rho, "‖p_ρ‖, and p_λ")),
        dgamma_rho,
        &[Kink::Pole],
    ),
    exact(
        angle(invariant(
            "γ_λ",
            gamma_lambda,
            set_gamma_lambda,
            "‖p_λ‖, and p_ρ",
        )),
        dgamma_lambda,
        &[Kink::Pole],
    ),
    exact(
        free(invariant(
            "v₂/v_esc",
            third_against_escape,
            set_third_against_escape,
            "p_λ's direction, and p_ρ",
        )),
        dthird_against_escape,
        &[Kink::Pole],
    ),
    exact(
        Row {
            fixed_by: Some(Hold::E),
            also_fixed_by: Some(Hold::Lz),
            ..free(invariant(
                "k",
                virial_coefficient,
                set_virial_coefficient,
                "the configuration and masses; the momenta are the rigid rotation, counter-clockwise",
            ))
        },
        dvirial_coefficient,
        &[],
    ),
    no_slope(Row {
        fixed_by: Some(Hold::E),
        ..free(invariant(
            "Q₁",
            zc_q1,
            set_zc_q1,
            "P₁, and the direction of p_ρ's part across ρ with p_λ, as one",
        ))
    }),
    no_slope(free(invariant(
        "P₁",
        zc_p1,
        set_zc_p1,
        "T, and the direction of p_ρ's part across ρ with p_λ, as one",
    ))),
    no_slope(Row {
        fixed_by: Some(Hold::E),
        also_fixed_by: Some(Hold::Lz),
        ..free(invariant(
            "R_MH",
            mh_r,
            set_mh_r,
            "the momenta's direction, every part of it",
        ))
    }),
    no_slope(angle(invariant(
        "θ_MH",
        mh_theta,
        set_mh_theta,
        "T, and the momenta's parts off ρ̂",
    ))),
];
