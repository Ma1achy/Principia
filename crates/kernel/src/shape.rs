//! The live shape readout and the unwrapped phase (dd_integrator §3.7): the shape vector `n` derived from the state
//! each macro-step, never stored, and the running accumulator `θ̃`, the equatorial longitude `atan2(n_v, n_u)`
//! unwrapped by adding each step's principal-value delta. `orbit_count = ⌊|θ̃|/2π⌋` and `retrograde = θ̃ < 0` are
//! derived at read from `θ̃` (dd_simstate_payload §5; the read side's `orbit_count` and `retrograde`).
//!
//! **The start and the poles.** `θ̃` starts at 0 whatever `n(0)`'s longitude. Inside the pole disc,
//! polar radius `√(n_u² + n_v²) < r_pole`, the longitude is not trusted: `θ̃` holds, with the last longitude outside the
//! disc frozen as its reference, and on exit adds `wrap(exit longitude − reference)`. A difference of exactly ±π, per
//! step or on exit, adds +π: the wrap's interval is (−π, π]. An IC that starts inside the disc has no reference, so its
//! first exit adds nothing and `θ̃` counts from the exit longitude. `r_pole` is a calibration, so
//! it is passed in, as a sim-key value, never a constant here.
//!
//! **The branch inputs** (gpu_determinism_note, "The discipline", rules 1, 2 and 6). The pole disc's test has two
//! forms, and only the march's, on `Wide`s, is built so that every backend takes the same path: the float form's
//! explicit `fma` is not fused on every backend (CI's lavapipe rounds the product, then the add), so the march never
//! branches on it. With `wrap`'s `d`, the branch inputs are:
//! - **The disc's squared radius**, [`DiscInput`]: `ρ²_I` against `r_pole²·I²`, `r_pole² = r_pole·r_pole` (one
//!   multiply), strict `<`, so a point at exactly `r_pole` is outside ([`in_disc`]). The test is homogeneous in the
//!   point, so the kernel decides it on the point scaled by `M₀₁ = m₀ + m₁`, built from the positions and masses by
//!   [`disc_input`] with no division and no `sqrt`: with `ρ = r₁ − r₀` and `Λ = M₀₁r₂ − (m₀r₀ + m₁r₁)`
//!   (`= M₀₁λ`), and `μ_ρμ_λ = m₀m₁m₂` (`M = 1`), `M₀₁u = U = m₀m₁‖ρ‖² − m₂‖Λ‖²`, `M₀₁v = 2√(m₀m₁m₂) ρ·Λ` and
//!   `M₀₁w = 2√(m₀m₁m₂) ρ×Λ`, so `ρ²_I = U² + 4m₀m₁m₂(ρ·Λ)²` and `I² = ρ²_I + 4m₀m₁m₂(ρ×Λ)²`. Every sum of
//!   products is an explicit `fma`, every other operation a lone one. [`theta_step_config`] steps on it; for a given
//!   shape point, [`point_disc_input`] is the point's own `(fma(v, v, u·u), fma(w, w, fma(v, v, u·u)))`, which
//!   [`theta_step`] uses.
//! - **The march's disc test**, [`config_in_disc`]: the same test on the same scaled point, every
//!   quantity a `crate::canon` `Wide`, a mantissa in `[1, 2)` and an integer exponent, its operations the products,
//!   sums and differences `crate::canon`'s module note proves: no float it rounds is subnormal or overflows, for any
//!   configuration whose coordinates and masses are 0 or normal, whatever their scale or spread, and each rounds alike
//!   on every IEEE backend, fused, contracted or flushing. `Λ` is taken from the pair differences,
//!   `m₀(r₂ − r₀) + m₁(r₂ − r₁)`, each difference a `Wide` difference of the coordinates, so no centre of mass enters
//!   and two bodies closer than the float's least normal still differ. The comparison is on the `Wide`s, exponent
//!   first. The march decides "inside the hold" by it, on the current state at every macro-step and at a resume
//!   (`crate::driver::shape`); [`disc_input`]'s float form stays for the synthetic paths of [`theta_step_config`].
//! - **`wrap`'s `d`**, in [`wrap`]: `longitude(n) − reference`, a difference of two `atan2` longitudes, against `π`
//!   (`d > π`) and `−π` (`d ≤ −π`). This is the one transcendental deciding a branch, and the unwrap rule requires
//!   it: θ̃ adds the principal value of the longitude difference, into (−π, π], exactly ±π giving +π (dd_integrator
//!   §3.7), and no form of that rule avoids a sign decision at the ±π tie. The longitude is [`shape`]'s normalised
//!   point's.
//!
//! **The map on the Jacobi vectors and the landmarks** (chart_reference §3.1, §3.4).
//! [`shape_vec`] is §3.1's forward map written on the mass-weighted Jacobi vectors `ρ̃`, `λ̃` themselves, the form the
//! shape-sphere chart's closed-form inverse (§3.2, `crate::chart::shape_sphere`) inverts; [`weighted_jacobi`] takes a
//! configuration to them. [`shape`] is the same map on the positions, kept in its own operation order because the
//! WGSL read side mirrors it operation for operation (`ledger::gen::read`). [`landmarks`] are the binary collisions and
//! the Lagrange poles, each `n` of a configuration of that kind under the current masses through [`shape`], never a
//! hard-coded point (dd_integrator §3.7; chart_reference §3.4). The Euler landmarks are not here: they belong to the
//! physics site generators.
//!
//! Generic over the kernel's `Real`, f32 on the GPU and f64 natively. The float functions are called through
//! `Float`, as the read side calls them: the rust-gpu toolchain's `core` has no inherent `f32` math.

use spirv_std::num_traits::{Float, FloatConst};

use crate::canon::{
    difference, wide, wide_add, wide_greater, wide_mul, wide_norm2, wide_state, wide_sub,
};
use crate::generated::links::LinkReal;
use crate::real::IeeeBits;
use crate::Real;

/// The shape-sphere point `n = (u, v, w)/I` of the configuration `r` (each body's position) with masses `m`, by
/// Montgomery's map from the mass-weighted Jacobi vectors (dd_integrator §3.7; chart_reference §0.2, §3.1):
/// `ρ = r₁ − r₀` and `λ = r₂ − r₀₁`, `r₀₁` the pair's centre of mass, weighted as `ρ̃ = √μ_ρ ρ` and `λ̃ = √μ_λ λ`
/// with `μ_ρ = m₀m₁/M₀₁` and `μ_λ = m₂M₀₁` (`M = 1`, chart_reference §0.2); then `u = ‖ρ̃‖² − ‖λ̃‖²`, `v = 2 ρ̃·λ̃`,
/// `w = 2 ρ̃ ∧ λ̃` (the standard cross) and `I = ‖ρ̃‖² + ‖λ̃‖²`. The collision of bodies 0 and 1 is
/// `(−1, 0, 0)`; `L⁺`, the triangle 0 → 1 → 2 anticlockwise, is `(0, 0, 1)` at equal masses.
///
/// Every product that feeds a sum, and the root, is [`IeeeBits::exact_product`] and [`IeeeBits::exact_root`]: the
/// march recomputes `n` from stored positions at a resume, and a driver that fuses `a·b + c·d` at one site and not at
/// the other, or whose `sqrt` is an ulp low, would store a different word than the uncut march. At f64 they are the
/// plain operations, and at f32 they are the CPU's plain operations bit for bit. Don't write a product here as `*`.
#[inline]
pub fn shape<R: Real + Float + IeeeBits>(r: [[R; 2]; 3], m: [R; 3]) -> [R; 3] {
    let two = R::one() + R::one();
    let m01 = m[0] + m[1];
    let mu_rho = m[0] * m[1] / m01;
    let mu_lambda = m[2] * m01;
    let rho = [r[1][0] - r[0][0], r[1][1] - r[0][1]];
    let r01 = [
        (m[0].exact_product(r[0][0]) + m[1].exact_product(r[1][0])) / m01,
        (m[0].exact_product(r[0][1]) + m[1].exact_product(r[1][1])) / m01,
    ];
    let lambda = [r[2][0] - r01[0], r[2][1] - r01[1]];
    let a = mu_rho.exact_product(rho[0].exact_product(rho[0]) + rho[1].exact_product(rho[1]));
    let b = mu_lambda
        .exact_product(lambda[0].exact_product(lambda[0]) + lambda[1].exact_product(lambda[1]));
    let s = (mu_rho * mu_lambda).exact_root();
    let p = s.exact_product(rho[0].exact_product(lambda[0]) + rho[1].exact_product(lambda[1]));
    let q = s.exact_product(rho[0].exact_product(lambda[1]) - rho[1].exact_product(lambda[0]));
    let i = a + b;
    [(a - b) / i, two * p / i, two * q / i]
}

/// `shape_vec`, chart_reference §3.1's forward map on the mass-weighted Jacobi vectors: `a = ‖ρ̃‖²`,
/// `b = ‖λ̃‖²`, `I = a + b`, `p = ρ̃ₓλ̃ₓ + ρ̃_yλ̃_y`, `q = ρ̃ₓλ̃_y − ρ̃_yλ̃ₓ` (the standard cross, `ρ̃ ∧ λ̃`), and
/// `n = ((a − b)/I, 2p/I, 2q/I)`, a unit vector since `(a − b)² + 4p² + 4q² = I²`. `ρ̃ = 0` (the collision of bodies 0
/// and 1) is `(−1, 0, 0)`; `L⁺`, the equilateral triangle with bodies 0 → 1 → 2 anticlockwise, has `w > 0`, and is
/// `(0, 0, 1)` at equal masses.
#[inline]
pub fn shape_vec<R: Real + Float>(rho_t: [R; 2], lambda_t: [R; 2]) -> [R; 3] {
    let two = R::one() + R::one();
    let a = rho_t[0] * rho_t[0] + rho_t[1] * rho_t[1];
    let b = lambda_t[0] * lambda_t[0] + lambda_t[1] * lambda_t[1];
    let p = rho_t[0] * lambda_t[0] + rho_t[1] * lambda_t[1];
    let q = rho_t[0] * lambda_t[1] - rho_t[1] * lambda_t[0];
    let i = a + b;
    [(a - b) / i, two * p / i, two * q / i]
}

/// The mass-weighted Jacobi vectors `(ρ̃, λ̃)` of the configuration `r` with masses `m` (chart_reference §0.2, `M = 1`):
/// `ρ = r₁ − r₀`, `λ = r₂ − r₀₁` with `r₀₁ = (m₀r₀ + m₁r₁)/M₀₁`, `ρ̃ = √μ_ρ·ρ` and `λ̃ = √μ_λ·λ`, `μ_ρ = m₀m₁/M₀₁` and
/// `μ_λ = m₂M₀₁`.
#[inline]
pub fn weighted_jacobi<R: Real + Float>(r: [[R; 2]; 3], m: [R; 3]) -> ([R; 2], [R; 2]) {
    let m01 = m[0] + m[1];
    let sqrt_mu_rho = Float::sqrt(m[0] * m[1] / m01);
    let sqrt_mu_lambda = Float::sqrt(m[2] * m01);
    let rho = [r[1][0] - r[0][0], r[1][1] - r[0][1]];
    let r01 = [
        (m[0] * r[0][0] + m[1] * r[1][0]) / m01,
        (m[0] * r[0][1] + m[1] * r[1][1]) / m01,
    ];
    let lambda = [r[2][0] - r01[0], r[2][1] - r01[1]];
    (
        [sqrt_mu_rho * rho[0], sqrt_mu_rho * rho[1]],
        [sqrt_mu_lambda * lambda[0], sqrt_mu_lambda * lambda[1]],
    )
}

/// The shape sphere's collision and Lagrange landmarks under one set of masses (chart_reference §3.4; dd_integrator
/// §3.7): each the `n` of a configuration of its kind, through [`shape`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Landmarks<R> {
    /// The binary collisions, by pair id: `bc[k]` is the collision of the side opposite body `k`, so `bc[0]` is
    /// `BC₁₂`, `bc[1]` is `BC₂₀` and `bc[2]` is `BC₀₁`, always `(−1, 0, 0)`. Every one lies on the equator, `w = 0`.
    pub bc: [[R; 3]; 3],
    /// `L⁺`, the equilateral triangle with bodies 0 → 1 → 2 anticlockwise: `(0, 0, +1)` at equal masses.
    pub l_plus: [R; 3],
    /// `L⁻`, the equilateral triangle with bodies 0 → 1 → 2 clockwise, `L⁺`'s mirror: `(0, 0, −1)` at equal masses.
    pub l_minus: [R; 3],
}

/// The landmarks of the masses `m` (`Σmᵢ = 1`), computed from the shape map, never hard-coded: a binary
/// collision is `n` at a configuration with that pair coincident, `(0, 0)`, and the third body at `(1, 0)`; `L±` is `n`
/// at the unit equilateral triangle `r₀ = (0, 0)`, `r₁ = (1, 0)`, `r₂ = (½, ±√3/2)`. Each point is the same for every
/// configuration of its kind, as `n` quotients translation, rotation and scale. The collisions move with the masses
/// (mass-weighted); so do `L±`, at `w = ±√(3m₀m₁m₂)/(m₀m₁ + m₀m₂ + m₁m₂)`, the poles at equal masses only.
#[inline]
pub fn landmarks<R: Real + Float + IeeeBits>(m: [R; 3]) -> Landmarks<R> {
    let zero = R::zero();
    let one = R::one();
    let two = one + one;
    let origin = [zero, zero];
    let unit = [one, zero];
    let half = one / two;
    let height = Float::sqrt(two + one) / two;
    Landmarks {
        bc: [
            shape([unit, origin, origin], m),
            shape([origin, unit, origin], m),
            shape([origin, origin, unit], m),
        ],
        l_plus: shape([origin, unit, [half, height]], m),
        l_minus: shape([origin, unit, [half, -height]], m),
    }
}

/// The pole disc's branch input for a point: its squared polar radius `ρ²_I` and its squared norm `I²`, of the point
/// or of any positive multiple of it (the module's list).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DiscInput<R> {
    /// `ρ²_I = u² + v²`, scaled.
    pub rho2: R,
    /// `I² = u² + v² + w²`, scaled alike.
    pub i2: R,
}

/// The disc input of the configuration `r` with masses `m`, the shape point scaled by `M₀₁`, in its float form: no
/// division, no `sqrt`, every sum of products an explicit `fma` (the module's list). Not the same on every backend, so
/// for the synthetic paths only; the march decides with [`config_in_disc`].
#[inline]
pub fn disc_input<R: Real + Float>(r: [[R; 2]; 3], m: [R; 3]) -> DiscInput<R> {
    let two = R::one() + R::one();
    let m01 = m[0] + m[1];
    let rho = [r[1][0] - r[0][0], r[1][1] - r[0][1]];
    let big_lambda = [
        Float::mul_add(m01, r[2][0], -Float::mul_add(m[0], r[0][0], m[1] * r[1][0])),
        Float::mul_add(m01, r[2][1], -Float::mul_add(m[0], r[0][1], m[1] * r[1][1])),
    ];
    let m0m1 = m[0] * m[1];
    let four_m012 = two * two * (m0m1 * m[2]);
    let rr = Float::mul_add(rho[1], rho[1], rho[0] * rho[0]);
    let ll = Float::mul_add(big_lambda[1], big_lambda[1], big_lambda[0] * big_lambda[0]);
    let u = Float::mul_add(m0m1, rr, -(m[2] * ll));
    let dot = Float::mul_add(rho[1], big_lambda[1], rho[0] * big_lambda[0]);
    let cross = Float::mul_add(rho[0], big_lambda[1], -(rho[1] * big_lambda[0]));
    let rho2 = Float::mul_add(four_m012 * dot, dot, u * u);
    let i2 = Float::mul_add(four_m012 * cross, cross, rho2);
    DiscInput { rho2, i2 }
}

/// The disc input of the shape point `n = (u, v, w)`, or of any positive multiple of it: `ρ²_I = fma(v, v, u·u)` and
/// `I² = fma(w, w, ρ²_I)`, `‖(u, v, w)‖ = I` being the map's identity.
#[inline]
pub fn point_disc_input<R: Real + Float>(n: [R; 3]) -> DiscInput<R> {
    let rho2 = Float::mul_add(n[1], n[1], n[0] * n[0]);
    DiscInput {
        rho2,
        i2: Float::mul_add(n[2], n[2], rho2),
    }
}

/// Whether the point of disc input `d` lies inside the pole disc, polar radius below `r_pole`: its longitude
/// is not trusted there. `ρ²_I < r_pole·r_pole·I²`, strict: a point at exactly `r_pole` is outside.
#[inline]
pub fn in_disc<R: Real + Float>(d: DiscInput<R>, r_pole: R) -> bool {
    d.rho2 < r_pole * r_pole * d.i2
}

/// The equatorial longitude of `n`, `atan2(n_v, n_u)` (dd_integrator §3.7), in [−π, π].
#[inline]
pub fn longitude<R: Real + Float>(n: [R; 3]) -> R {
    Real::arctangent2(n[1], n[0])
}

/// Whether the shape point `n` lies inside the pole disc: [`in_disc`] on [`point_disc_input`].
#[inline]
pub fn in_pole_disc<R: Real + Float>(n: [R; 3], r_pole: R) -> bool {
    in_disc(point_disc_input(n), r_pole)
}

/// `d`, a difference of two longitudes in [−2π, 2π], wrapped into (−π, π]: the principal value, so exactly ±π gives
/// +π. `d` is a branch input (see the module's list).
#[inline]
pub fn wrap<R: Real + Float + FloatConst>(d: R) -> R {
    let pi = R::PI();
    let tau = pi + pi;
    if d > pi {
        d - tau
    } else if d <= -pi {
        d + tau
    } else {
        d
    }
}

/// The unwrapped phase's running state: `θ̃` itself, and the longitude frozen on entering the pole disc, which a
/// step out of the disc differences against. `frozen` is meaningful only when `has_frozen`, which entering the
/// disc from outside sets; an IC that starts inside the disc has none.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Theta<R> {
    /// `θ̃`, the net turning since the IC.
    pub theta: R,
    /// The last longitude outside the disc, stored on entering it.
    pub frozen: R,
    /// Whether `frozen` holds a longitude.
    pub has_frozen: bool,
}

impl<R: Real + Float> Theta<R> {
    /// `θ̃(0) = 0`, whatever `n(0)`'s longitude, with no frozen longitude. The first step's reference is
    /// `n(0)`'s longitude when `n(0)` lies outside the disc; when it lies inside, there is none.
    #[inline]
    pub fn start() -> Self {
        Theta {
            theta: R::zero(),
            frozen: R::zero(),
            has_frozen: false,
        }
    }
}

/// One macro-step of `θ̃`, from the shape point `n_prev` before the step to `n` after it, each point's side of the pole
/// disc decided on the point itself ([`in_pole_disc`]): for a given path of shape points. The kernel steps by
/// [`theta_step_config`].
#[inline]
pub fn theta_step<R: Real + Float + FloatConst>(
    theta: Theta<R>,
    n_prev: [R; 3],
    n: [R; 3],
    r_pole: R,
) -> Theta<R> {
    theta_step_held(
        theta,
        n_prev,
        n,
        in_pole_disc(n_prev, r_pole),
        in_pole_disc(n, r_pole),
    )
}

/// One macro-step of `θ̃` from the configuration `r_prev` to `r`, masses `m`: the longitudes [`shape`]'s, each side of
/// the pole disc decided on [`disc_input`], the fixed form (the module's list).
#[inline]
pub fn theta_step_config<R: Real + Float + FloatConst + IeeeBits>(
    theta: Theta<R>,
    r_prev: [[R; 2]; 3],
    r: [[R; 2]; 3],
    m: [R; 3],
    r_pole: R,
) -> Theta<R> {
    theta_step_held(
        theta,
        shape(r_prev, m),
        shape(r, m),
        in_disc(disc_input(r_prev, m), r_pole),
        in_disc(disc_input(r, m), r_pole),
    )
}

/// One macro-step of `θ̃`, from the shape point `n_prev` before the step to `n` after it, with whether each lies inside
/// the pole disc decided (dd_integrator §3.7). The reference is the last trusted longitude: `n_prev`'s
/// when it lies outside the disc, otherwise the one frozen on entering.
/// - `n` inside the disc: no delta; on entering (`n_prev` outside) `n_prev`'s longitude is frozen, and while inside the
///   frozen one is kept.
/// - `n` outside: `wrap(longitude(n) − reference)` is added, the per-step principal-value delta, or on exit the wrapped
///   exit-minus-frozen difference; with no reference (an IC inside the disc, at its first exit) nothing is added, and
///   `θ̃` counts from this longitude on.
#[inline]
pub fn theta_step_held<R: Real + Float + FloatConst>(
    theta: Theta<R>,
    n_prev: [R; 3],
    n: [R; 3],
    prev_inside: bool,
    inside: bool,
) -> Theta<R> {
    let (reference, has_reference) = if prev_inside {
        (theta.frozen, theta.has_frozen)
    } else {
        (longitude(n_prev), true)
    };
    if inside {
        return Theta {
            theta: theta.theta,
            frozen: reference,
            has_frozen: has_reference,
        };
    }
    let delta = if has_reference {
        wrap(longitude(n) - reference)
    } else {
        R::zero()
    };
    Theta {
        theta: theta.theta + delta,
        ..theta
    }
}

/// Whether the configuration `r` with masses `m` lies inside the pole disc, `ρ²_I < r_pole²·I²` on the point scaled by
/// `M₀₁` (the module's list): the march's disc test, every quantity a `Wide`, so no intermediate is
/// subnormal and every IEEE backend decides it alike. With `ρ = r₁ − r₀` and `Λ = m₀(r₂ − r₀) + m₁(r₂ − r₁)`,
/// `U = m₀m₁‖ρ‖² − m₂‖Λ‖²`, `ρ²_I = U² + 4m₀m₁m₂(ρ·Λ)²` and `I² = ρ²_I + 4m₀m₁m₂(ρ×Λ)²`, [`disc_input`]'s
/// quantities in exact arithmetic. Strict, as [`in_disc`]: a point exactly at `r_pole` is outside. Coordinates and
/// masses are 0 or normal (a subnormal one, which a flushing backend reads as 0 before the march runs, is taken in
/// exactly where it is kept).
#[inline]
pub fn config_in_disc<R: LinkReal + IeeeBits>(r: [[R; 2]; 3], m: [R; 3], r_pole: R) -> bool {
    let (mass, x) = wide_state(m, r);
    let rho = difference(x[0], x[1]);
    let d20 = difference(x[0], x[2]);
    let d21 = difference(x[1], x[2]);
    let big_lambda = [
        wide_add(wide_mul(mass[0], d20[0]), wide_mul(mass[1], d21[0])),
        wide_add(wide_mul(mass[0], d20[1]), wide_mul(mass[1], d21[1])),
    ];
    let two = R::one() + R::one();
    let m0m1 = wide_mul(mass[0], mass[1]);
    let four_m012 = wide_mul(wide(two + two), wide_mul(m0m1, mass[2]));
    let u = wide_sub(
        wide_mul(m0m1, wide_norm2(rho)),
        wide_mul(mass[2], wide_norm2(big_lambda)),
    );
    let dot = wide_add(
        wide_mul(rho[0], big_lambda[0]),
        wide_mul(rho[1], big_lambda[1]),
    );
    let cross = wide_sub(
        wide_mul(rho[0], big_lambda[1]),
        wide_mul(rho[1], big_lambda[0]),
    );
    let rho2 = wide_add(wide_mul(u, u), wide_mul(four_m012, wide_mul(dot, dot)));
    let i2 = wide_add(rho2, wide_mul(four_m012, wide_mul(cross, cross)));
    let pole = wide(r_pole);
    wide_greater(wide_mul(wide_mul(pole, pole), i2), rho2)
}
