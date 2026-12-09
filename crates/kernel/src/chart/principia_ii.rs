//! `PrincipiaII { z0, q1, q2 }`: the latent plane of the original app and of prin-rs, held in their
//! coordinates and decoded here.
//!
//! **The plane.** `z′(u, v) = z₀ + (2u − 1)·q₁ + (2v − 1)·q₂`, affine in the reference's own latent coordinates
//! `z′`, which are laid out as this decoder's controls are: `(z′_α, z′_β, z′_q0…z′_q3, z′_μ1, z′_μ2)`. Their links
//! differ from this crate's defaults:
//!
//! | control | reference | this crate's default | the control handed to the shared decoder |
//! |---|---|---|---|
//! | `α` | `α_min + (π/2 − 2α_min)·σ(z′)` | `(π/2)·σ(z)` | `z = ln(α/(π/2 − α))` |
//! | `β` | `π·σ(z′)`, `(0, π)` | `z + π/2` | `z = π·σ(z′) − π/2` |
//! | `p_ρ`, `p_λ` | `q_max·(2σ(z′) − 1)` | `q_max·(2σ(z) − 1)` | `z = z′` |
//! | masses | `μ_max·(2σ(z′) − 1) = μ_max·tanh(z′/2)` | `μ_max·tanh(z)` | `z = z′/2` |
//!
//! Each is closed and exact, so [`PrincipiaII::controls`] hands the shared decoder the controls whose default links
//! give the reference's own `α`, `β`, momenta and masses, and `D` is not forked. The conversion is made at the
//! controls and never on the basis: the plane is affine in `z′`, and a conversion of `q₁` and `q₂` alone is a
//! different, wrong plane. The reference's `z′₂`, `z′₃` slots are dead in its decode and have no control here.
//!
//! **`map` and `decode`.** [`Chart::map`] has only `Float` to work with, and the conversion needs `exp` and `ln`,
//! so `map` returns `z′`, the plane's own coordinates, and [`Chart::decode`] converts. Don't hand `map(u, v).z` to
//! the shared decoder: that decodes the reference's coordinates through this crate's links, a different system.
//! The conversion belongs to the default link selection, the one the reference's links are written against; under
//! another selection the picture is that selection's, not the reference's.
//!
//! **The margin `α_min`** is the register's `principia_ii_alpha_min`, read through [`Held`] at the type the chart is
//! held at, so no f64 reaches the GPU and the chart's uniform is `z₀′, q₁′, q₂′` alone, which fill it.
//!
//! **Validation.** The plane has no layer-2 constraint and no clamp: every `(u, v)` decodes, `α ∈ [α_min,
//! π/2 − α_min]` never reaching a collision, `β` never periodic.

use spirv_std::num_traits::Float;

use super::latent::place;
use super::{Chart, ChartOut, ValidationResult};
use crate::decode::{self, Decoded};
use crate::generated::constants::PRINCIPIA_II_ALPHA_MIN;
use crate::generated::links::{LinkParams, LinkReal, Selection};
use crate::payload::PayloadReal;
use crate::Real;

/// The chart's name, in every dump header.
pub const NAME: &str = "PrincipiaII";

/// The float types a [`PrincipiaII`] is held at, each with the reference's `α_min` rounded to it once, as a constant.
pub trait Held: Float {
    /// `α_min` of the reference's `α` link: the register's `principia_ii_alpha_min`.
    const ALPHA_MIN: Self;
}

impl Held for f32 {
    const ALPHA_MIN: f32 = PRINCIPIA_II_ALPHA_MIN as f32;
}

impl Held for f64 {
    const ALPHA_MIN: f64 = PRINCIPIA_II_ALPHA_MIN;
}

/// The reference plane `z′ = z₀ + (2u − 1)·q₁ + (2v − 1)·q₂` in its own latent coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PrincipiaII<P> {
    /// The plane's centre `z₀′`.
    pub z0: [P; 8],
    /// The horizontal direction `q₁′`.
    pub q1: [P; 8],
    /// The vertical direction `q₂′`.
    pub q2: [P; 8],
}

/// `σ(x) = 1/(1 + e⁻ˣ)`.
#[inline]
fn sigmoid<R: LinkReal>(x: R) -> R {
    R::one() / (R::one() + Real::exponential(-x))
}

/// The controls whose default links decode to the reference's `α`, `β`, momenta and masses at the reference
/// coordinates `zp` (the module's table).
#[inline]
pub fn convert<R: LinkReal>(zp: [R; 8], alpha_min: R) -> [R; 8] {
    let alpha = alpha_min + (R::LIT_6 - R::LIT_3 * alpha_min) * sigmoid(zp[0]);
    [
        Real::logarithm(alpha / (R::LIT_6 - alpha)),
        R::PI_IMAGE * sigmoid(zp[1]) - R::LIT_6,
        zp[2],
        zp[3],
        zp[4],
        zp[5],
        zp[6] * R::LIT_1,
        zp[7] * R::LIT_1,
    ]
}

/// The reference coordinates whose [`convert`] is `z`: the closed inverse, for a `z` whose `α` lies in
/// `(α_min, π/2 − α_min)` and `β` in `(−π/2, π/2)`; a `z` outside is not the image of any `z′` and gives a
/// non-finite coordinate.
#[inline]
pub fn unconvert<R: LinkReal>(z: [R; 8], alpha_min: R) -> [R; 8] {
    let logit = |s: R| Real::logarithm(s / (R::one() - s));
    let alpha = R::LIT_6 * sigmoid(z[0]);
    [
        logit((alpha - alpha_min) / (R::LIT_6 - R::LIT_3 * alpha_min)),
        logit((z[1] + R::LIT_6) / R::PI_IMAGE),
        z[2],
        z[3],
        z[4],
        z[5],
        z[6] * R::LIT_3,
        z[7] * R::LIT_3,
    ]
}

impl<P: Held> PrincipiaII<P> {
    /// The chart zoomed by `k` about its centre: `q₁′` and `q₂′` scaled by `k`, `z₀′` kept.
    #[inline]
    pub fn zoomed(&self, k: P) -> Self {
        PrincipiaII {
            q1: self.q1.map(|q| q * k),
            q2: self.q2.map(|q| q * k),
            ..*self
        }
    }
}

impl<P: Held> PrincipiaII<P> {
    /// The controls handed to the shared decoder at `(u, v)`: [`convert`] of the plane's point `z′`.
    #[inline]
    pub fn controls<R: LinkReal + From<P>>(&self, u: R, v: R) -> decode::Latent<R> {
        let zp = self.map::<R>(u, v).z.z;
        decode::Latent::new(convert(zp, <R as From<P>>::from(P::ALPHA_MIN)))
    }

    /// The plane's coordinates `(u, v)` of the point `z′` on it: the least-squares solve of `z′ − z₀′ = a·q₁′ +
    /// b·q₂′`, `u = (a + 1)/2`, exact where `z′` is on the plane, and `None` for a plane whose directions are
    /// parallel.
    pub fn plane_point<R: LinkReal + From<P>>(&self, zp: [R; 8]) -> Option<[R; 2]> {
        let (mut s11, mut s12, mut s22, mut t1, mut t2) =
            (R::zero(), R::zero(), R::zero(), R::zero(), R::zero());
        for (k, &zk) in zp.iter().enumerate() {
            let (a, b) = (
                <R as From<P>>::from(self.q1[k]),
                <R as From<P>>::from(self.q2[k]),
            );
            let d = zk - <R as From<P>>::from(self.z0[k]);
            s11 = s11 + a * a;
            s12 = s12 + a * b;
            s22 = s22 + b * b;
            t1 = t1 + a * d;
            t2 = t2 + b * d;
        }
        let det = s11 * s22 - s12 * s12;
        if det.is_nan() || det <= R::zero() {
            return None;
        }
        let (a, b) = ((s22 * t1 - s12 * t2) / det, (s11 * t2 - s12 * t1) / det);
        let half = R::LIT_1;
        Some([(a + R::one()) * half, (b + R::one()) * half])
    }
}

impl<P: Held> Chart for PrincipiaII<P> {
    type Param = P;

    /// `z′(u, v) = z₀′ + (2u − 1)·q₁′ + (2v − 1)·q₂′`: the plane in the reference's coordinates (the module's note),
    /// not the controls the decoder reads ([`PrincipiaII::controls`]).
    #[inline]
    fn map<F: Float + From<P>>(&self, u: F, v: F) -> ChartOut<F> {
        let a = u + u - F::one();
        let b = v + v - F::one();
        ChartOut {
            z: decode::Latent::new([
                place(self.z0[0], self.q1[0], self.q2[0], a, b),
                place(self.z0[1], self.q1[1], self.q2[1], a, b),
                place(self.z0[2], self.q1[2], self.q2[2], a, b),
                place(self.z0[3], self.q1[3], self.q2[3], a, b),
                place(self.z0[4], self.q1[4], self.q2[4], a, b),
                place(self.z0[5], self.q1[5], self.q2[5], a, b),
                place(self.z0[6], self.q1[6], self.q2[6], a, b),
                place(self.z0[7], self.q1[7], self.q2[7], a, b),
            ]),
        }
    }

    fn name(&self) -> &str {
        NAME
    }

    /// `true`: the masses are the plane's `z′_μ`, which `q₁′` or `q₂′` may sweep.
    fn requires_per_pixel_mass(&self) -> bool {
        true
    }

    /// Whether the converted controls at `(u, v)` are finite.
    fn phi_finite(&self, u: f64, v: f64) -> bool
    where
        f64: From<P>,
    {
        self.controls::<f64>(u, v).z.iter().all(|x| x.is_finite())
    }

    /// [`ValidationResult::Valid`] at every `(u, v)` (the module's note).
    fn validate(&self, _u: f64, _v: f64) -> ValidationResult {
        ValidationResult::Valid
    }

    /// [`Chart::decode_params`] at the defaults.
    #[inline]
    fn decode<S, R>(&self, u: R, v: R) -> Decoded<R>
    where
        S: Selection,
        R: LinkReal + PayloadReal + From<P>,
    {
        self.decode_params::<S, R>(u, v, &LinkParams::DEFAULT)
    }

    /// The shared decoder on [`PrincipiaII::controls`], at the tunable parameters `p`.
    #[inline]
    fn decode_params<S, R>(&self, u: R, v: R, p: &LinkParams<R>) -> Decoded<R>
    where
        S: Selection,
        R: LinkReal + PayloadReal + From<P>,
    {
        decode::decode_at::<S, R>(&self.controls::<R>(u, v), p)
    }
}
