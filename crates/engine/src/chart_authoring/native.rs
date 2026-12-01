//! Region D's exact read-back (composition design § 8.8): the third-body plane's `(ξ, η)` from a state at any masses,
//! in any paper's frame.
//!
//! **The ratio form.** For bodies 0, 1, 2 as complex numbers, `ρ = r₁ − r₀`, `λ = r₂ − (m₀r₀ + m₁r₁)/M₀₁`:
//! `ξ + iη = d + λ/ρ`, `d = (m₁ − m₀)/(2M₀₁)`. It is invariant under translation, rotation and scale, so it needs no
//! paper's origin or unit, and `η`'s sign is the triangle's orientation. Don't read it back through the shape sphere
//! (`d + √(μ_ρ/μ_λ)·n_v/(1 + n_u)`): equal in exact arithmetic, but it loses digits at large radius.
//!
//! Don't drop `d`: `λ = (ξ, η)` would centre the plane on the pair's centre of mass instead of the midpoint of
//! `A₁A₂`, and a round trip with `d` dropped on both sides still closes; only the paper's own separations see it.

use kernel::decode::mass::{self, Masses};
use kernel::decode::Ic;
use kernel::generated::links::LinkReal;
use kernel::real::IeeeBits;
use kernel::shape::weighted_jacobi;

/// `d`, where the inner pair's centre of mass sits on the plane's `x`-axis.
#[inline]
fn offset<R: LinkReal>(m: [R; 3]) -> R {
    (m[1] - m[0]) * R::LIT_1 / (m[0] + m[1])
}

/// `λ/ρ` for complex `λ`, `ρ`, as `(re, im)`.
#[inline]
fn ratio<R: LinkReal>(lambda: [R; 2], rho: [R; 2]) -> [R; 2] {
    let n = rho[0] * rho[0] + rho[1] * rho[1];
    [
        (lambda[0] * rho[0] + lambda[1] * rho[1]) / n,
        (lambda[1] * rho[0] - lambda[0] * rho[1]) / n,
    ]
}

/// `(ξ, η)` of positions `r` at masses `m`, in any frame (the module's note).
pub fn plane_of_positions<R: LinkReal>(m: [R; 3], r: [[R; 2]; 3]) -> [R; 2] {
    let m01 = m[0] + m[1];
    let rho = [r[1][0] - r[0][0], r[1][1] - r[0][1]];
    let lambda = [0, 1].map(|k| r[2][k] - (m[0] * r[0][k] + m[1] * r[1][k]) / m01);
    let w = ratio(lambda, rho);
    [offset(m) + w[0], w[1]]
}

/// `(ξ, η)` of the mass-weighted Jacobi blocks `ρ̃, λ̃`: `d + √(μ_ρ/μ_λ)·λ̃/ρ̃`, the read of a canonical state, well
/// conditioned at any `I`. Requires `Σm = 1`: `μ_λ = m₂M₀₁` carries no `M`, as `weighted_jacobi`'s.
pub fn plane_of_blocks<R: LinkReal>(m: &Masses<R>, rho_t: [R; 2], lambda_t: [R; 2]) -> [R; 2] {
    let mu_rho = m.m[0] * m.m[1] / m.m01;
    let mu_lambda = m.m[2] * m.m01;
    let s = (mu_rho / mu_lambda).square_root();
    let w = ratio(lambda_t, rho_t);
    [offset(m.m) + s * w[0], s * w[1]]
}

/// `(ξ, η)` of a state, read from its blocks.
pub fn plane_of_state<R: LinkReal + IeeeBits>(ic: &Ic<R>) -> [R; 2] {
    let (rho_t, lambda_t) = weighted_jacobi(ic.r, ic.m);
    plane_of_blocks(&mass::from_masses(ic.m), rho_t, lambda_t)
}

/// The paper's frame for every row that prints `(ξ, η)` or `(x, y)`: bodies 0 and 1 at `(∓½, 0)`, body 2 at `(ξ, η)`.
pub fn geometric_positions(xi: f64, eta: f64) -> [[f64; 2]; 3] {
    [[-0.5, 0.0], [0.5, 0.0], [xi, eta]]
}

/// What a frame fixes and a state can be checked against without the chart: the side ratios `(r₀₂/r₀₁, r₁₂/r₀₁)` and
/// the sign of the triangle's signed area (`+1` for `η > 0`), from positions alone.
pub fn separations(r: [[f64; 2]; 3]) -> ([f64; 2], f64) {
    let d = |i: usize, j: usize| libm::hypot(r[i][0] - r[j][0], r[i][1] - r[j][1]);
    let area =
        (r[1][0] - r[0][0]) * (r[2][1] - r[0][1]) - (r[1][1] - r[0][1]) * (r[2][0] - r[0][0]);
    ([d(0, 2) / d(0, 1), d(1, 2) / d(0, 1)], area.signum())
}
