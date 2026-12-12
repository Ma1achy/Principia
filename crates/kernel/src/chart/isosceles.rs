//! The planar isosceles problem on Zare & Chesley's section (Chaos 8, 475, 1998, eq. 11): two equal masses mirrored
//! across an axis, the third on it, velocities mirrored, `L_z = 0`, started where the third body crosses the pair's
//! line, `(Q₁, P₁)` on the half-disc `Q₁² + P₁² ≤ 1`, `Q₁ > 0`.
//!
//! **The circle.** The paper's return map is the open half-disc: on the circle `Q₁² + P₁² = 1` the apex's velocity
//! relative to the pair is zero, so it stays at the pair's centre of mass and never crosses the section again, while the
//! pair still moves along its line where `P₁ ≠ 0`. That is the homothetic collinear motion into the triple collision.
//! It is a valid start, and this chart includes it as the closed half-disc's boundary; it is not part of the return
//! map's domain.
//!
//! **Their eq. 11.** With `x` the base half-width, `y` the apex height, `u = ẋ`, `v = ẏ`, `α = m₃/M` and energy `h`
//! per `2m₁`: `h = ½(u² + αv²) − Gm₁/(4x) − Gm₃/√(x² + y²)`. Levi-Civita on the base, `x = Q₁²`, `P₁ = 2Q₁u`,
//! `Q₂ = y`, `P₂ = αv`. On `Q₂ = 0`, `P₂ = ±(√α/(2Q₁))(8hQ₁² + 2Gm₁ + 8Gm₃ − P₁²)^{1/2}`, and their units
//! (`G = 1`, `2(m₁ + 4m₃) = 1`, `−8h = 1`) make the radicand `1 − Q₁² − P₁²`.
//!
//! **Scale-free.** The section's configuration is one shape (the third body midway on the pair's line), and the two
//! numbers it leaves are scale-free: `T/|U| = 1 − Q₁²` and the pair's share of `T`, `T_ρ/T = P₁²/(1 − Q₁²)`. So the
//! decode builds the third-body plane's point `(d, 0)` (bodies 0 and 1 at `∓½`) with `p_ρ` along the pair's line and
//! `p_λ` across it, carrying those two numbers, and hands it to the one shared `C`. The paper's fixed `h` is a unit
//! conversion per pixel, not a hold: each pixel's clock is its own after `C`.
//!
//! **Past the half-disc.** `Q₁ < 0` is Levi-Civita's other sheet, the same state as `(−Q₁, −P₁)`; past the circle the
//! pair's share is clamped to 1 and past `Q₁ = ±1` the momenta to zero, so every finite `(Q₁, P₁)` decodes to a finite
//! state. [`Isosceles::validate`] keeps the half-disc only.
//!
//! The plan is unclear here; chose the `+` root of eq. 11 (`v ≥ 0`, the third body leaving the line towards `+y`),
//! because the `−` root is its mirror image across the pair's line, the same orbits reflected.
//! The plan is unclear here; chose to keep this chart out of [`super::REGISTRY`] and the GPU decode stage, as
//! [`super::FixedK`] is kept, because every start meets exact binary collisions, which the march passes at f64 under
//! `r_coll = 0` but mostly fails at the GPU's f32 (the engine preset's note), so a baked GPU entry would draw failures.

use spirv_std::num_traits::Float;

use super::third_body::{self, offset, physical, reduced};
use super::{Chart, ChartOut, Constraint, ValidationResult};
use crate::decode::mass::{self, Masses};
use crate::decode::{self, Decoded, Ic};
use crate::generated::links::{LinkParams, LinkReal, Selection};
use crate::payload::PayloadReal;

/// The chart's name, in every dump header.
pub const NAME: &str = "Isosceles";

/// Zare & Chesley's section: masses `m` (`m₀ = m₁`, `Σmᵢ = 1`) and the window
/// `(Q₁, P₁) = centre + half·(2u − 1, 2v − 1)`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Isosceles<P> {
    /// The masses; bodies 0 and 1 are the mirrored pair.
    pub m: [P; 3],
    /// The window's centre `(Q₁, P₁)`.
    pub centre: [P; 2],
    /// The window's half-widths.
    pub half: [P; 2],
}

/// `|U|` of `ic`, `G = 1`.
#[inline]
fn potential<R: Float>(ic: &Ic<R>) -> R {
    let d = |a: usize, b: usize| {
        let (x, y) = (ic.r[a][0] - ic.r[b][0], ic.r[a][1] - ic.r[b][1]);
        Float::sqrt(x * x + y * y)
    };
    ic.m[0] * ic.m[1] / d(0, 1) + ic.m[0] * ic.m[2] / d(0, 2) + ic.m[1] * ic.m[2] / d(1, 2)
}

/// The Jacobi momentum block `q̄ = (p_ρ, p_λ)` at the plane point `(d, 0)` for `(Q₁, P₁)` (the module's note): `p_ρ`
/// along `ρ = (1, 0)`, `p_λ` along `+y`, `T = (1 − Q₁²)|U|` and `T_ρ/T = P₁²/(1 − Q₁²)`, both clamped into `[0, 1]`.
#[inline]
pub fn momentum_block<R: LinkReal>(m: &Masses<R>, q1: R, p1: R) -> [R; 4] {
    let zero = R::zero();
    let at_rest = physical(m, offset(m), zero, [zero; 4]);
    let k = R::one() - q1 * q1;
    // Clamp with the comparisons a NaN fails, so a NaN `Q₁` or `P₁` reaches the momenta and the decode reads as
    // non-finite. Don't write `if k > zero { k } else { zero }`: it turns a NaN into a finite state at rest.
    let k = if k < zero { zero } else { k };
    let s = if k == zero { zero } else { p1 * p1 / k };
    let s = if s > R::one() { R::one() } else { s };
    let t = k * potential(&at_rest);
    let [mu_rho, mu_lambda] = reduced(m);
    let two = R::one() + R::one();
    // `u = P₁/(2Q₁)`: the pair separates where `P₁` and `Q₁` share a sign.
    let sense = if p1 * q1 < zero { -R::one() } else { R::one() };
    [
        sense * Float::sqrt(two * mu_rho * s * t),
        zero,
        zero,
        Float::sqrt(two * mu_lambda * (R::one() - s) * t),
    ]
}

/// The decode at `(Q₁, P₁)`: the plane point `(d, 0)` with [`momentum_block`], then the one shared `C`.
#[inline]
pub fn decode_at<R: LinkReal + PayloadReal>(m: &Masses<R>, q1: R, p1: R) -> Decoded<R> {
    third_body::decode_at(m, offset(m), R::zero(), momentum_block(m, q1, p1))
}

/// `(Q₁, P₁)` of a state, in any frame and at any scale: `Q₁ = √(1 − T/|U|)`, `P₁ = ±√(T_ρ/|U|)` with `T_ρ` the pair's
/// kinetic energy along `ρ` and the sign of `ρ·ṗ_ρ`'s dilation. The inverse of [`decode_at`] on the half-disc; `None`
/// where `T > |U|` (no real `Q₁`).
pub fn coordinates(ic: &Ic<f64>) -> Option<[f64; 2]> {
    let m = ic.m;
    let total: f64 = m.iter().sum();
    let m01 = m[0] + m[1];
    let (mu_rho, mu_lambda) = (m[0] * m[1] / m01, m[2] * m01 / total);
    let p_tot = [
        ic.p[0][0] + ic.p[1][0] + ic.p[2][0],
        ic.p[0][1] + ic.p[1][1] + ic.p[2][1],
    ];
    let b = |i: usize, a: usize| ic.p[i][a] - m[i] / total * p_tot[a];
    let w0 = m[0] / m01;
    let p_rho = [-b(0, 0) - w0 * b(2, 0), -b(0, 1) - w0 * b(2, 1)];
    let p_lambda = [b(2, 0), b(2, 1)];
    let rho = [ic.r[1][0] - ic.r[0][0], ic.r[1][1] - ic.r[0][1]];
    let n = Float::sqrt(rho[0] * rho[0] + rho[1] * rho[1]);
    let along = (p_rho[0] * rho[0] + p_rho[1] * rho[1]) / n;
    let t = (p_rho[0] * p_rho[0] + p_rho[1] * p_rho[1]) / (2.0 * mu_rho)
        + (p_lambda[0] * p_lambda[0] + p_lambda[1] * p_lambda[1]) / (2.0 * mu_lambda);
    let u = potential(ic);
    let k = t / u;
    (k <= 1.0 && n > 0.0).then(|| {
        let p1 = Float::sqrt(along * along / (2.0 * mu_rho) / u);
        [Float::sqrt(1.0 - k), if along < 0.0 { -p1 } else { p1 }]
    })
}

/// Whether `(Q₁, P₁)` is on the chart's closed half-disc `Q₁ > 0`, `Q₁² + P₁² ≤ 1`: the paper's open return-map domain and
/// the homothetic boundary (the module's note). `Q₁ = 0` is the triple collision at the
/// paper's `h`.
#[inline]
pub fn in_domain(q1: f64, p1: f64) -> bool {
    q1 > 0.0 && q1 * q1 + p1 * p1 <= 1.0
}

impl<P: Copy> Isosceles<P> {
    /// The section point at `(u, v)`.
    #[inline]
    pub fn point<F: Float + From<P>>(&self, u: F, v: F) -> [F; 2] {
        let w = <F as From<P>>::from;
        let two = F::one() + F::one();
        [
            (w(self.centre[0]) - w(self.half[0])) + (two * w(self.half[0])) * u,
            (w(self.centre[1]) - w(self.half[1])) + (two * w(self.half[1])) * v,
        ]
    }

    #[inline]
    fn decode_point<R>(&self, u: R, v: R) -> Decoded<R>
    where
        R: LinkReal + PayloadReal + From<P>,
    {
        let w = <R as From<P>>::from;
        let [q1, p1] = self.point(u, v);
        let m = [w(self.m[0]), w(self.m[1]), w(self.m[2])];
        decode_at(&mass::from_masses(m), q1, p1)
    }
}

impl<P: Copy> Chart for Isosceles<P>
where
    f64: From<P>,
{
    type Param = P;

    /// The zero vector: every `D ∘ Φ` entry decodes through [`Chart::decode`].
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

    /// `L_z = 0` by the mirror: a hold's rotation after the decode would break it.
    fn lz_hold(&self) -> super::LzHold {
        super::LzHold::Construction
    }

    #[inline]
    fn decode<S, R>(&self, u: R, v: R) -> Decoded<R>
    where
        S: Selection,
        R: LinkReal + PayloadReal + From<P>,
    {
        self.decode_point(u, v)
    }

    fn phi_finite(&self, u: f64, v: f64) -> bool {
        let d = self.decode::<crate::generated::links::Defaults, f64>(u, v);
        d.ic.r
            .iter()
            .chain(&d.ic.p)
            .flatten()
            .all(|x| x.is_finite())
    }

    /// Valid on the closed half-disc at a mirrored pair (`m₀ = m₁`), rejected elsewhere.
    fn validate(&self, u: f64, v: f64) -> ValidationResult {
        let [q1, p1] = self.point(u, v);
        if in_domain(q1, p1) && f64::from(self.m[0]) == f64::from(self.m[1]) {
            ValidationResult::Valid
        } else {
            ValidationResult::Reject {
                failed: Constraint::AxisDomain,
            }
        }
    }

    #[inline]
    fn decode_params<S, R>(&self, u: R, v: R, _p: &LinkParams<R>) -> Decoded<R>
    where
        S: Selection,
        R: LinkReal + PayloadReal + From<P>,
    {
        self.decode_point(u, v)
    }
}

impl<P: Copy> super::ChartDecode for Isosceles<P>
where
    f64: From<P>,
{
    #[inline]
    fn decode_at<S, R>(&self, u: R, v: R) -> Decoded<R>
    where
        S: Selection,
        R: LinkReal + PayloadReal + super::invariant::WarpReal + From<P>,
    {
        self.decode_point(u, v)
    }
}
