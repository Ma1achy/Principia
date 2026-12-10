//! The third-body plane (composition design § 8.2, § 8.3, § 8.6): `Φ(u, v) = (ξ, η)`, the position of body 2 with
//! bodies 0 and 1 at `A₁ = (−½, 0)`, `A₂ = (+½, 0)`, at any masses, and region D's chart is a window of it.
//!
//! **The closed form.** `ρ = A₂ − A₁ = (1, 0)` and `λ` runs from the inner pair's centre of mass, at `(d, 0)` with
//! `d = (m₁ − m₀)/(2M₀₁)`, to `A₃`: `λ = (ξ − d, η)`. Mass-weighted, `ρ̃ = √μ_ρ·ρ`, `λ̃ = √μ_λ·λ`, and
//! `ℓ² = I = μ_ρ + μ_λ((ξ − d)² + η²)`. The decode hands that state, positions and momenta in the plane's own gauge, to
//! the one shared `C`, which divides the positions by `ℓ` and multiplies the momenta by `√ℓ`: so a uniform `q̄` is
//! `√ℓ(ξ, η)·q̄` after `C` (§ 8.6). No `atan2`, no pole at `(0, 0)`.
//!
//! **Signed.** `C` has no mirror step, so a pixel below `η = 0` is its own system with `λ̃_y < 0` kept, and its state is
//! `Π` of the `(ξ, −η)` pixel's wherever the momenta have no `y` part (rest, and eq. 3's). Don't end the decode in a fold
//! onto `η ≥ 0`: it would double-count the half-plane and lose `L_z`'s sign.
//!
//! **The pairs** ([`sides_of`], [`angles_of`] and their inverses): side ratios `a = r₀₂/r₀₁`, `b = r₁₂/r₀₁` and the interior
//! angles `γ₀`, `γ₁` at `A₁` and `A₂`, each closed onto `(ξ, η)` for `η ≥ 0`; the mirror half is read by `|η|`.
//!
//! **In the registry** ([`super::REGISTRY`], last, so every earlier index holds): a registry name brings a digest row, an
//! edge row (all four edges affine, `engine::edge::table`), a slope declaration and a saved-chart parent index. At
//! `q̄ = 0` it is the free-fall plane: bodies 0 and 1 at `A₁`, `A₂`, released from rest, each pixel the position of the
//! third body, and the stereographic projection of the shape sphere from the 0–1 collision point.
//! The plan is unclear here; chose the physical masses and a physical `q̄` as the chart's held values, and the hidden
//! coordinates `2..6` (`q̄`) and `6, 7` (`μ₁ = ln(m₁/m₀)`, `μ₂ = ln(m₂/m₀)`) for the tilt, because the mass link's bound
//! `μ_max` could not set an arbitrary mass exactly.
//! The plan is unclear here; chose both axes affine past `[0,1]²` since every finite `(ξ, η)` is a system.

use spirv_std::num_traits::Float;

use super::hidden::{shifted, Hidden, Shift, Tiltable};
use super::{Chart, ChartOut, ValidationResult};
use crate::canon;
use crate::decode::config::{self, Config};
use crate::decode::mass::{self, Masses};
use crate::decode::momentum::{self, Momentum};
use crate::decode::{self, descriptor, Decoded, Ic};
use crate::generated::links::{LinkParams, LinkReal, Selection};
use crate::payload::PayloadReal;
use crate::Real;

/// The chart's name, in every dump header.
pub const NAME: &str = "ThirdBody";

/// The third-body plane: masses `m` (`Σmᵢ = 1`), the held Jacobi momentum block `q̄ = (p_ρ, p_λ)` in the plane's gauge
/// (`G = M = 1`), and the window `(ξ, η) = centre + half·(2u − 1, 2v − 1)`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ThirdBody<P> {
    /// The masses.
    pub m: [P; 3],
    /// `q̄`: all zero is exact rest.
    pub q: [P; 4],
    /// The window's centre `(ξ, η)`.
    pub centre: [P; 2],
    /// The window's half-widths.
    pub half: [P; 2],
}

/// `1/2` at `R`.
#[inline]
fn half<R: Float>() -> R {
    R::one() / (R::one() + R::one())
}

/// `d = (m₁ − m₀)/(2M₀₁)`: where the inner pair's centre of mass sits on the `x`-axis.
#[inline]
pub fn offset<R: Float>(m: &Masses<R>) -> R {
    (m.m[1] - m.m[0]) * half::<R>() / m.m01
}

/// `μ_ρ`, `μ_λ`.
#[inline]
pub fn reduced<R: Float>(m: &Masses<R>) -> [R; 2] {
    [m.m[0] * m.m[1] / m.m01, m.m[2] * m.m01]
}

/// `ℓ² = I`, the plane's inertia before `C`'s gauge, at `(ξ, η)`.
#[inline]
pub fn inertia<R: Float>(m: &Masses<R>, xi: R, eta: R) -> R {
    let [mu_rho, mu_lambda] = reduced(m);
    let x = xi - offset(m);
    mu_rho + mu_lambda * (x * x + eta * eta)
}

/// `ℓ(ξ, η)`.
#[inline]
pub fn ell<R: Float>(m: &Masses<R>, xi: R, eta: R) -> R {
    Float::sqrt(inertia(m, xi, eta))
}

/// The plane's state before `C`: masses, positions with `ρ = (1, 0)` and `λ = (ξ − d, η)` through the shared
/// reconstruction, and the particle momenta of `q`. Its CoM is at the origin and `I = ℓ²`.
#[inline]
pub fn physical<R: LinkReal>(m: &Masses<R>, xi: R, eta: R, q: [R; 4]) -> Ic<R> {
    let [mu_rho, mu_lambda] = reduced(m);
    let rho_t = [Float::sqrt(mu_rho), R::zero()];
    let s = Float::sqrt(mu_lambda);
    let lambda_t = [s * (xi - offset(m)), s * eta];
    let (_, _, r) = config::reconstruct(m, rho_t, lambda_t);
    let p = momentum::to_particles(m, [q[0], q[1]], [q[2], q[3]]);
    // `+ 0` clears the `−0` that `−p_ρ − w·p_λ` leaves at rest.
    let clear = |v: [R; 2]| [v[0] + R::zero(), v[1] + R::zero()];
    Ic {
        m: m.m,
        r,
        p: [clear(p[0]), clear(p[1]), clear(p[2])],
    }
}

/// The decode at `(ξ, η)`: [`physical`], then the one shared `C`.
#[inline]
pub fn decode_at<R: LinkReal + PayloadReal>(m: &Masses<R>, xi: R, eta: R, q: [R; 4]) -> Decoded<R> {
    let ic = canon::canonicalise(&physical(m, xi, eta, q)).ic;
    let cfg = canonical_config(m, xi, eta);
    let k = Float::sqrt(ell(m, xi, eta));
    let q_c = [q[0] * k, q[1] * k, q[2] * k, q[3] * k];
    let momentum = Momentum {
        q: q_c,
        p_rho: [q_c[0], q_c[1]],
        p_lambda: [q_c[2], q_c[3]],
        p: ic.p,
    };
    Decoded {
        ic,
        masses: *m,
        config: cfg,
        momentum,
        descriptor: descriptor::describe_decoded(&ic, &cfg),
        degenerate: m.degenerate,
    }
}

/// The configuration block at `I = 1`: the plane's `(ρ, λ)` through the shared explicit-Jacobi entry.
#[inline]
fn canonical_config<R: LinkReal>(m: &Masses<R>, xi: R, eta: R) -> Config<R> {
    config::from_jacobi(m, [R::one(), R::zero()], [xi - offset(m), eta])
}

/// The Jacobi momentum block `q̄ = (p_ρ, p_λ)` of particle momenta `p`, after `C`'s boost (`Σp = 0`): the inverse of
/// [`momentum::to_particles`], `p_λ = p₂` and `p_ρ = −p₀ − (m₀/M₀₁)p₂`.
#[inline]
pub fn jacobi_momentum<R: Float>(m: &Masses<R>, p: [[R; 2]; 3]) -> [R; 4] {
    let total = [p[0][0] + p[1][0] + p[2][0], p[0][1] + p[1][1] + p[2][1]];
    let b = |i: usize, a: usize| p[i][a] - m.m[i] * total[a];
    let w0 = m.m[0] / m.m01;
    [
        -b(0, 0) - w0 * b(2, 0),
        -b(0, 1) - w0 * b(2, 1),
        b(2, 0),
        b(2, 1),
    ]
}

/// The plane point of a canonical state: `(ξ, η) = (d + λ_x/ρ_x, λ_y/ρ_x)`, the inverse of [`decode_at`] for any `q`.
#[inline]
pub fn plane_of<R: Float>(m: &Masses<R>, ic: &Ic<R>) -> [R; 2] {
    let rho = [ic.r[1][0] - ic.r[0][0], ic.r[1][1] - ic.r[0][1]];
    let g = [
        (m.m[0] * ic.r[0][0] + m.m[1] * ic.r[1][0]) / m.m01,
        (m.m[0] * ic.r[0][1] + m.m[1] * ic.r[1][1]) / m.m01,
    ];
    let lambda = [ic.r[2][0] - g[0], ic.r[2][1] - g[1]];
    [offset(m) + lambda[0] / rho[0], lambda[1] / rho[0]]
}

/// The plane point of any state, in any frame and at any scale: `ξ = d + (ρ·λ)/|ρ|²`, `η = (ρ × λ)/|ρ|²`, its masses
/// its own. On a canonical state, where `ρ` lies on `+x`, it is [`plane_of`]; the signed `η` keeps the lower half.
#[inline]
pub fn plane_at<R: Float>(ic: &Ic<R>) -> [R; 2] {
    let m = ic.m;
    let m01 = m[0] + m[1];
    let rho = [ic.r[1][0] - ic.r[0][0], ic.r[1][1] - ic.r[0][1]];
    let g = [
        (m[0] * ic.r[0][0] + m[1] * ic.r[1][0]) / m01,
        (m[0] * ic.r[0][1] + m[1] * ic.r[1][1]) / m01,
    ];
    let lambda = [ic.r[2][0] - g[0], ic.r[2][1] - g[1]];
    let n2 = rho[0] * rho[0] + rho[1] * rho[1];
    let d = (m[1] - m[0]) * half::<R>() / m01;
    [
        d + (rho[0] * lambda[0] + rho[1] * lambda[1]) / n2,
        (rho[0] * lambda[1] - rho[1] * lambda[0]) / n2,
    ]
}

/// Side ratios `(a, b) = (r₀₂/r₀₁, r₁₂/r₀₁)` at `(ξ, η)` (`r₀₁ = 1`).
#[inline]
pub fn sides_of<R: Real + Float>(xi: R, eta: R) -> [R; 2] {
    let h = half::<R>();
    [(xi + h).hypotenuse(eta), (xi - h).hypotenuse(eta)]
}

/// `(ξ, |η|)` from the side ratios: `ξ = (a² − b²)/2`, `η = √(a² − (ξ + ½)²)`.
#[inline]
pub fn plane_from_sides<R: Float>(a: R, b: R) -> [R; 2] {
    let h = half::<R>();
    let xi = (a * a - b * b) * h;
    let e = a * a - (xi + h) * (xi + h);
    [xi, Float::sqrt(e)]
}

/// Interior angles `(γ₀, γ₁)` at `A₁` and `A₂`, for `|η|`. `atan2`, not the law of cosines' `acos`: the two are equal in
/// exact arithmetic and `acos` loses `γ` itself near 0.
#[inline]
pub fn angles_of<R: Real + Float>(xi: R, eta: R) -> [R; 2] {
    let h = half::<R>();
    let e = Float::abs(eta);
    [e.arctangent2(xi + h), e.arctangent2(h - xi)]
}

/// `(ξ, η)` from the interior angles: `η = 1/(cot γ₀ + cot γ₁)`, `ξ = −½ + η·cot γ₀`.
#[inline]
pub fn plane_from_angles<R: Real + Float>(g0: R, g1: R) -> [R; 2] {
    let cot = |g: R| g.cosine() / g.sine();
    let eta = R::one() / (cot(g0) + cot(g1));
    [eta * cot(g0) - half::<R>(), eta]
}

impl<P: Copy> ThirdBody<P> {
    /// The plane point at `(u, v)`.
    #[inline]
    pub fn point<F: Float + From<P>>(&self, u: F, v: F) -> [F; 2] {
        let w = <F as From<P>>::from;
        let two = F::one() + F::one();
        [
            (w(self.centre[0]) - w(self.half[0])) + (two * w(self.half[0])) * u,
            (w(self.centre[1]) - w(self.half[1])) + (two * w(self.half[1])) * v,
        ]
    }

    /// The decode at `(u, v)` with nothing shifted: the GPU's path, so no `Option` of a reference and no iterator, which
    /// rust-gpu cannot lower.
    #[inline]
    fn decode_plain<R>(&self, u: R, v: R) -> Decoded<R>
    where
        R: LinkReal + PayloadReal + From<P>,
    {
        let w = <R as From<P>>::from;
        let [xi, eta] = self.point(u, v);
        let q = [w(self.q[0]), w(self.q[1]), w(self.q[2]), w(self.q[3])];
        let m = [w(self.m[0]), w(self.m[1]), w(self.m[2])];
        decode_at(&mass::from_masses(m), xi, eta, q)
    }

    fn decode_shift<R>(&self, u: R, v: R, s: &Shift<R>) -> Decoded<R>
    where
        R: LinkReal + PayloadReal + From<P>,
    {
        let w = <R as From<P>>::from;
        let [xi, eta] = self.point(u, v);
        let q = [
            shifted(w(self.q[0]), 2, s),
            shifted(w(self.q[1]), 3, s),
            shifted(w(self.q[2]), 4, s),
            shifted(w(self.q[3]), 5, s),
        ];
        // A shift on `μ_k` scales `m_k` and renormalises, so the masses stay positive and sum to 1.
        let e1 = Real::exponential(shifted(R::zero(), 6, s));
        let e2 = Real::exponential(shifted(R::zero(), 7, s));
        let t = [w(self.m[0]), w(self.m[1]) * e1, w(self.m[2]) * e2];
        let sum = t[0] + t[1] + t[2];
        let m = [t[0] / sum, t[1] / sum, t[2] / sum];
        decode_at(&mass::from_masses(m), xi, eta, q)
    }
}

impl<P: Copy> Chart for ThirdBody<P> {
    type Param = P;

    /// The zero vector: the blocks are the chart's own, and every `D ∘ Φ` entry decodes through [`Chart::decode`].
    #[inline]
    fn map<F: Float + From<P>>(&self, _u: F, _v: F) -> ChartOut<F> {
        ChartOut {
            z: decode::Latent::new([F::zero(); 8]),
        }
    }

    fn name(&self) -> &str {
        NAME
    }

    fn requires_per_pixel_mass(&self) -> bool {
        false
    }

    #[inline]
    fn decode<S, R>(&self, u: R, v: R) -> Decoded<R>
    where
        S: Selection,
        R: LinkReal + PayloadReal + From<P>,
    {
        self.decode_plain(u, v)
    }

    fn phi_finite(&self, u: f64, v: f64) -> bool
    where
        f64: From<P>,
    {
        let d = self.decode::<crate::generated::links::Defaults, f64>(u, v);
        d.ic.r
            .iter()
            .chain(&d.ic.p)
            .flatten()
            .all(|x| x.is_finite())
    }

    /// Valid wherever the decode is finite: every finite `(ξ, η)` is a system, a collision with `A₁` or `A₂` included.
    fn validate(&self, _u: f64, _v: f64) -> ValidationResult {
        ValidationResult::Valid
    }

    #[inline]
    fn decode_params<S, R>(&self, u: R, v: R, _p: &LinkParams<R>) -> Decoded<R>
    where
        S: Selection,
        R: LinkReal + PayloadReal + From<P>,
    {
        self.decode_plain(u, v)
    }
}

impl<P: Copy> super::ChartDecode for ThirdBody<P> {
    #[inline]
    fn decode_at<S, R>(&self, u: R, v: R) -> Decoded<R>
    where
        S: Selection,
        R: LinkReal + PayloadReal + super::invariant::WarpReal + From<P>,
    {
        self.decode_plain(u, v)
    }
}

impl<P: Copy> Hidden for ThirdBody<P> {
    fn hidden(&self, k: u32) -> bool {
        (2..8).contains(&k)
    }

    /// `q̄` component `k − 2` set; the mass coordinates have no stored value to slice (they are offsets from the held
    /// masses), so a slice there is `None`.
    fn sliced(&self, k: u32, value: P) -> Option<Self> {
        match k {
            2..=5 => {
                let mut c = *self;
                c.q[(k - 2) as usize] = value;
                Some(c)
            }
            _ => None,
        }
    }
}

impl<P: Copy> Tiltable for ThirdBody<P> {
    #[inline]
    fn decode_shifted<S, R>(&self, u: R, v: R, shift: &Shift<R>, _p: &LinkParams<R>) -> Decoded<R>
    where
        S: Selection,
        R: LinkReal + PayloadReal + From<P>,
    {
        self.decode_shift(u, v, shift)
    }
}
