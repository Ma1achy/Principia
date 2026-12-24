//! The side-ratio plane at rest: `Φ(u, v) = (p, q) = (S₁/S₂, S₁/S₃)`, the frame of Parischewsky, Trani & Leigh (2023),
//! remapped onto the third-body plane. `S_k` is the side opposite body `k` counted from 1, so 0-based
//! `p = r₁₂/r₀₂`, `q = r₁₂/r₀₁`, and `a = r₀₂/r₀₁ = q/p`, `b = r₁₂/r₀₁ = q`.
//!
//! **The domain.** Over the common factor `S₁/(pq)` the sides are `S₁ = pq`, `S₂ = q`, `S₃ = p`, so `(p, q)` is a triangle
//! iff `p, q > 0` and the three gaps ([`gaps`]) are not negative. A gap of 0 is a collinear state, which is a system and in
//! the domain. Past it no three points have these sides: [`Chart::validate`] rejects the point, never projecting or
//! clamping it, and the decode is tagged. Don't clamp a negative gap to 0: the picture would then be filled with the
//! collinear edge's states.
//!
//! **The remap** ([`plane_of`]): `ξ = (a² − b²)/2 = q²(1 − p)(1 + p)/(2p²)` and
//! `η = √((p + q − pq)(pq + q − p)(pq + p − q)(pq + p + q))/(2p²)`, Heron's product over the gaps. Don't take
//! `η = √(a² − (ξ + ½)²)`: near the collinear edge it subtracts two nearly equal squares and loses the height.
//!
//! **Chirality.** The sides do not tell a triangle from its mirror. The chart is the half `η ≥ 0`, with the equilateral
//! point `L⁺` at `(1, 1)`; a state below it is off the chart, never folded onto its mirror.
//!
//! **The sides that go to 0.** `S₁ → 0` is the cusp at the origin, along `p = q`; `S₂ → 0` is `p → ∞` with `q → 1`; and
//! `S₃ → 0` is `q → ∞` with `p → 1`.
//!
//! The masses are held (`Σmᵢ = 1`) and hidden as in [`super::third_body`]: coordinates 6 and 7 are
//! `ln(m₁/m₀)`, `ln(m₂/m₀)` offsets. The momenta are not hidden coordinates, since every point is a rest start.
//! The plan is unclear here; chose the paper's own pair as the axes because a uniform grid is then its sample.

use spirv_std::num_traits::Float;

use super::hidden::{shifted, Hidden, Shift, Tiltable};
use super::{third_body, Chart, ChartOut, Constraint, ValidationResult};
use crate::decode::mass::{self, Masses};
use crate::decode::{self, Decoded, Degenerate, Ic};
use crate::generated::links::{LinkParams, LinkReal, Selection};
use crate::payload::PayloadReal;
use crate::Real;

/// The chart's name, in every dump header.
pub const NAME: &str = "SideRatio";

/// The side-ratio plane at rest: masses `m` (`Σmᵢ = 1`) and the window `(p, q) = centre + half·(2u − 1, 2v − 1)`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SideRatio<P> {
    /// The masses.
    pub m: [P; 3],
    /// The window's centre `(p, q)`.
    pub centre: [P; 2],
    /// The window's half-widths.
    pub half: [P; 2],
}

/// `t` where `c` holds, else `f`: both operands are computed before the choice, so it is a select, not a branch.
#[inline]
fn select<T: Copy>(c: bool, t: T, f: T) -> T {
    if c {
        t
    } else {
        f
    }
}

/// The triangle's three gaps, `[S₂ + S₃ − S₁, S₁ + S₂ − S₃, S₁ + S₃ − S₂]` over the common factor: each is 0 where one body
/// lies between the other two.
///
/// Don't write them all as sums with `pq`: at `p = 1`, `q > 1/ε` the first gap is exactly 1, and `(p + q) − pq` rounds
/// it to 0, a collinear state in place of the collision. Near 0 it is the forms in `1 − p` that cancel, hence the
/// choice by size.
#[inline]
pub fn gaps<R: Float>(p: R, q: R) -> [R; 3] {
    let one = R::one();
    let g0 = if p < q {
        p + q * (one - p)
    } else {
        q + p * (one - q)
    };
    let g1 = if p > one {
        q + p * (q - one)
    } else {
        p * q + (q - p)
    };
    let g2 = if q > one {
        p + q * (p - one)
    } else {
        p * q + (p - q)
    };
    [g0, g1, g2]
}

/// Whether `(p, q)` are the side ratios of a triangle, a collinear one included.
#[inline]
pub fn is_triangle<R: Float>(p: R, q: R) -> bool {
    let zero = R::zero();
    let [g0, g1, g2] = gaps(p, q);
    // Each comparison is false at a NaN.
    p > zero && q > zero && g0 >= zero && g1 >= zero && g2 >= zero
}

/// The third-body plane's point `(ξ, η)`, `η ≥ 0`, of the side ratios of a triangle ([`is_triangle`]).
#[inline]
pub fn plane_of<R: Float>(p: R, q: R) -> [R; 2] {
    let one = R::one();
    let two = one + one;
    let [g0, g1, g2] = gaps(p, q);
    let xi = (q * (one - p) / p) * (q * (one + p) / p) / two;
    let area = (g0 / p) * (g1 / p) * (g2 / p) * ((p * q + p + q) / p);
    [xi, Float::sqrt(area) / two]
}

/// The side ratios `(p, q)` at the third-body plane's point `(ξ, η)`, in either half.
#[inline]
pub fn ratios_at<R: Real + Float>(xi: R, eta: R) -> [R; 2] {
    let [a, b] = third_body::sides_of(xi, eta);
    [b / a, b]
}

/// The side ratios `(p, q)` of a state in any frame and at any scale, from its three separations. Where `S₂` or `S₃` is 0
/// the ratio over it is not finite.
#[inline]
pub fn ratios_of<R: Real + Float>(ic: &Ic<R>) -> [R; 2] {
    let s1 = (ic.r[2][0] - ic.r[1][0]).hypotenuse(ic.r[2][1] - ic.r[1][1]);
    let s2 = (ic.r[2][0] - ic.r[0][0]).hypotenuse(ic.r[2][1] - ic.r[0][1]);
    let s3 = (ic.r[1][0] - ic.r[0][0]).hypotenuse(ic.r[1][1] - ic.r[0][1]);
    [s1 / s2, s1 / s3]
}

/// The masses `m` over their sum. Don't take a held chart's masses as they stand: f32's ⅓ thrice is 1 + 3·10⁻⁸, and
/// `C`, which reads a sum of 1, stretches the triangle by the excess, so the sides miss the ratios asked of them.
#[inline]
fn unit_masses<R: LinkReal + PayloadReal>(m: [R; 3]) -> Masses<R> {
    let sum = m[0] + m[1] + m[2];
    mass::from_masses([m[0] / sum, m[1] / sum, m[2] / sum])
}

/// The decode at the side ratios `(p, q)`: the rest state at [`plane_of`], through the one shared `C`.
///
/// Where they are no triangle's, the tag says so, and the state is one fixed finite one below the axis, which no point of
/// the chart shows, so neither a non-finite value nor a neighbour's state stands for the refusal.
#[inline]
pub fn decode_at<R: LinkReal + PayloadReal>(m: &Masses<R>, p: R, q: R) -> Decoded<R> {
    let zero = R::zero();
    let triangle = is_triangle(p, q);
    let at = plane_of(p, q);
    let xi = select(triangle, at[0], zero);
    let eta = select(triangle, at[1], -R::one());
    // Don't write the tag into the decode inside the branch: a branch that merges two decodes merges the descriptor's
    // zero-length tail, an empty struct, which naga refuses.
    let degenerate = if triangle {
        m.degenerate
    } else {
        Some(Degenerate::InvariantInfeasible)
    };
    Decoded {
        degenerate,
        ..third_body::decode_at(m, xi, eta, [zero; 4])
    }
}

impl<P: Copy> SideRatio<P> {
    /// The side ratios `(p, q)` at `(u, v)`.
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
    fn decode_plain<R>(&self, u: R, v: R) -> Decoded<R>
    where
        R: LinkReal + PayloadReal + From<P>,
    {
        let w = <R as From<P>>::from;
        let [p, q] = self.point(u, v);
        decode_at(
            &unit_masses([w(self.m[0]), w(self.m[1]), w(self.m[2])]),
            p,
            q,
        )
    }

    fn decode_shift<R>(&self, u: R, v: R, s: &Shift<R>) -> Decoded<R>
    where
        R: LinkReal + PayloadReal + From<P>,
    {
        let w = <R as From<P>>::from;
        let [p, q] = self.point(u, v);
        // A shift on `μ_k` scales `m_k` and renormalises, so the masses stay positive and sum to 1.
        let e1 = Real::exponential(shifted(R::zero(), 6, s));
        let e2 = Real::exponential(shifted(R::zero(), 7, s));
        let t = [w(self.m[0]), w(self.m[1]) * e1, w(self.m[2]) * e2];
        decode_at(&unit_masses(t), p, q)
    }
}

impl<P: Copy> Chart for SideRatio<P>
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

    /// Every point is a rest start, so `L_z = 0` by construction.
    fn lz_hold(&self) -> super::LzHold {
        super::LzHold::Construction
    }

    #[inline]
    fn decode<S, R>(&self, u: R, v: R) -> Decoded<R>
    where
        S: Selection,
        R: LinkReal + PayloadReal + From<P>,
    {
        self.decode_plain(u, v)
    }

    fn phi_finite(&self, u: f64, v: f64) -> bool {
        let [p, q] = self.point(u, v);
        is_triangle(p, q) && plane_of(p, q).iter().all(|x| x.is_finite())
    }

    /// Valid where the sides close a triangle. A rejection, not a projection: the nearest triangle is another system.
    fn validate(&self, u: f64, v: f64) -> ValidationResult {
        let [p, q] = self.point(u, v);
        if is_triangle(p, q) {
            ValidationResult::Valid
        } else {
            ValidationResult::Reject {
                failed: Constraint::Triangle,
            }
        }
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

impl<P: Copy> super::ChartDecode for SideRatio<P>
where
    f64: From<P>,
{
    #[inline]
    fn decode_at<S, R>(&self, u: R, v: R) -> Decoded<R>
    where
        S: Selection,
        R: LinkReal + PayloadReal + super::invariant::WarpReal + From<P>,
    {
        self.decode_plain(u, v)
    }
}

impl<P: Copy> Hidden for SideRatio<P>
where
    f64: From<P>,
{
    fn hidden(&self, k: u32) -> bool {
        k == 6 || k == 7
    }

    /// `None`: the mass coordinates are offsets from the held masses, so there is no stored value to slice.
    fn sliced(&self, _k: u32, _value: P) -> Option<Self> {
        None
    }
}

impl<P: Copy> Tiltable for SideRatio<P>
where
    f64: From<P>,
{
    #[inline]
    fn decode_shifted<S, R>(&self, u: R, v: R, shift: &Shift<R>, _p: &LinkParams<R>) -> Decoded<R>
    where
        S: Selection,
        R: LinkReal + PayloadReal + From<P>,
    {
        self.decode_shift(u, v, shift)
    }
}
