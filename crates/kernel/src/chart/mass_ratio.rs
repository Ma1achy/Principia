//! The extreme-mass-ratio chart: the masses on a log scale, `(x, y) = (log₁₀(m₁/m₀), log₁₀(m₂/m₀))`, on one fixed
//! geometry, each small body started on the circular orbit it would have about body 0 alone.
//!
//! **Why it exists.** The latent mass link realises ratios to body 0 of at most `e^μ_max` (`e⁵ ≈ 148` by default,
//! `e¹⁰` at the registered ceiling), and the mass simplex's buffer holds every mass at `10⁻⁴` or more. This chart sets
//! the masses themselves, through [`crate::decode::mass::from_masses`] as [`super::ThirdBody`] does, so neither bound
//! applies, and its axes are the masses' own logarithms: a log mass-ratio axis is its native form, and the log warp
//! (`lo·(hi/lo)^t`) of the mass-ratio axis in [`super::physical::MixedMassRatio`] is the same map `t ↦ 10^(x_lo + t·Δ)`
//! with the endpoints in `log₁₀`.
//!
//! **The map.** `q₁ = 10^x`, `q₂ = 10^y`, `m₀ = 1/(1 + q₁ + q₂)`, `m₁ = q₁m₀`, `m₂ = q₂m₀`: `Σm = 1`, `m₁/m₀ = q₁`,
//! `m₂/m₀ = q₂`, so `(x, y)` is read back from a state's masses alone ([`axes_of`]). `(0, 0)` is `(⅓, ⅓, ⅓)`. The window
//! is `(x, y) = centre + half·(2u − 1, 2v − 1)` in `log₁₀`; `u` and `v` are the warp's `t`.
//!
//! **The held start** (the chart's own: no source prints a start for the paper's masses). The plane's gauge is
//! [`super::third_body`]'s: bodies 0 and 1 at `(∓½, 0)`, body 2 at `pos = (ξ, η)`. Body 0 starts at rest; body `k` starts
//! at `f_k·√((m₀ + m_k)/r_k)` about body 0, perpendicular to `r_k`, counter-clockwise: the exact circular speed of the
//! pair `(0, k)` alone, so at every pixel the bodies are the star and two planets on the orbits each would have without the
//! other, and as `q → 0` the field approaches the restricted problem on circular orbits. `f = 1` is circular, `f = 0`
//! rest. Don't hold the Jacobi momenta `q̄` instead: they scale with the masses, and a held `q̄` is a different speed, and
//! a different orbit, at every pixel. The particle momenta `mₖvₖ` are boosted to the centre of mass by
//! [`super::third_body::jacobi_momentum`] and handed to [`super::third_body::decode_at`], the one shared `C`.
//!
//! **Scale.** `C` takes `I = 1`, and `I ≈ m₁r₁² + m₂r₂²` shrinks with the small masses, so the decoded lengths grow like
//! `m^(−1/2)` and the times like `m^(−3/4)`: the decoded state is the same system in other units, not another system.
//!
//! **The limits.** Outside [`limits`] (f64) or [`limits_f32`] (a chart whose parameter type is `f32`) a mass is outside
//! what the decoder and integrator were measured at (the mass-ladder test in `crates/kernel/tests/decode_blocks.rs`,
//! which runs `m₁, m₂ ≤ m₀` only); [`Chart::validate`] clamps an axis there. `M₀₁ = m₀ + m₁` below `ε_M01` tags the decode, as everywhere, so put the large body at index 0 or 1.
//!
//! The chart stays out of [`super::REGISTRY`] and the GPU decode stage, as [`super::FixedK`] does: a registry name
//! brings a digest row, an edge row and a saved-chart parent index, and the stage a WGSL entry. The hidden coordinates
//! are `2, 3` (`ξ`, `η`) and `4, 5` (`f₁`, `f₂`) for the tilt, the masses being the axes.

use spirv_std::num_traits::Float;

use super::hidden::{shifted, Hidden, Shift, Tiltable};
use super::third_body::{self, jacobi_momentum};
use super::{Chart, ChartOut, Constraint, ValidationResult};
use crate::decode::mass::{self, Masses};
use crate::decode::{self, Decoded};
use crate::generated::links::{LinkParams, LinkReal, Selection};
use crate::payload::PayloadReal;
use crate::Real;

/// The chart's name, in every dump header.
pub const NAME: &str = "MassRatio";

/// The mass-ratio plane: body 2's held position, the held fractions of circular speed, and the window in
/// `(log₁₀(m₁/m₀), log₁₀(m₂/m₀))`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MassRatio<P> {
    /// Body 2's position `(ξ, η)` in the plane's gauge.
    pub pos: [P; 2],
    /// `(f₁, f₂)`: bodies 1 and 2's speeds about body 0, as fractions of the circular speed.
    pub spin: [P; 2],
    /// The window's centre `(x, y)`, in `log₁₀` of the mass ratios.
    pub centre: [P; 2],
    /// The window's half-widths, in decades.
    pub half: [P; 2],
}

/// `ln 10`, from `10 = 2³ + 2` built by exact sums.
#[inline]
fn ln_ten<R: Float + Real>() -> R {
    let two = R::one() + R::one();
    let four = two * two;
    Real::logarithm(four * two + two)
}

/// The masses at `log₁₀` ratios `(x, y)`: `m₀ = 1/(1 + q₁ + q₂)`, `m₁ = q₁m₀`, `m₂ = q₂m₀`.
#[inline]
pub fn masses_at<R: Float + Real>(x: R, y: R) -> [R; 3] {
    let ten = ln_ten::<R>();
    let q1 = Real::exponential(x * ten);
    let q2 = Real::exponential(y * ten);
    let m0 = R::one() / (R::one() + q1 + q2);
    [m0, q1 * m0, q2 * m0]
}

/// `(log₁₀(m₁/m₀), log₁₀(m₂/m₀))` of any masses: the inverse of [`masses_at`].
#[inline]
pub fn axes_of<R: Float + Real>(m: [R; 3]) -> [R; 2] {
    let ten = ln_ten::<R>();
    [
        Real::logarithm(m[1] / m[0]) / ten,
        Real::logarithm(m[2] / m[0]) / ten,
    ]
}

/// The particle momenta of the held start at masses `m`: body 0 at rest, bodies 1 and 2 at `f_k` times the circular speed
/// about body 0, counter-clockwise. Positions are the plane's before the centre-of-mass shift.
#[inline]
pub fn start_momenta<R: Float + Real>(m: [R; 3], pos: [R; 2], spin: [R; 2]) -> [[R; 2]; 3] {
    let h = R::one() / (R::one() + R::one());
    // Body k's offset from body 0 at `(−½, 0)`: body 1 at `(1, 0)`, body 2 at `(ξ + ½, η)`.
    let s = [[R::one(), R::zero()], [pos[0] + h, pos[1]]];
    let mut p = [[R::zero(); 2]; 3];
    for k in 0..2 {
        let r = Float::sqrt(s[k][0] * s[k][0] + s[k][1] * s[k][1]);
        let speed = spin[k] * Float::sqrt((m[0] + m[k + 1]) / r);
        let mass = m[k + 1];
        p[k + 1] = [-(mass * speed) * s[k][1] / r, (mass * speed) * s[k][0] / r];
    }
    p
}

/// The decode at the masses `m`: the held start, then the one shared `C`.
#[inline]
pub fn decode_masses<R: LinkReal + PayloadReal>(
    m: &Masses<R>,
    pos: [R; 2],
    spin: [R; 2],
) -> Decoded<R> {
    let q = jacobi_momentum(m, start_momenta(m.m, pos, spin));
    third_body::decode_at(m, pos[0], pos[1], q)
}

impl<P: Copy> MassRatio<P> {
    /// The `log₁₀` mass ratios at `(u, v)`.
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
    fn decode_shift<R>(&self, u: R, v: R, s: Option<&Shift<R>>) -> Decoded<R>
    where
        R: LinkReal + PayloadReal + From<P>,
    {
        let w = <R as From<P>>::from;
        let [x, y] = self.point(u, v);
        let m = mass::from_masses(masses_at(x, y));
        let (pos, spin) = match s {
            Some(s) => (
                [shifted(w(self.pos[0]), 2, s), shifted(w(self.pos[1]), 3, s)],
                [
                    shifted(w(self.spin[0]), 4, s),
                    shifted(w(self.spin[1]), 5, s),
                ],
            ),
            None => (
                [w(self.pos[0]), w(self.pos[1])],
                [w(self.spin[0]), w(self.spin[1])],
            ),
        };
        decode_masses(&m, pos, spin)
    }
}

impl<P: Copy> Chart for MassRatio<P>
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

    /// `true`: the masses are the pixel's.
    fn requires_per_pixel_mass(&self) -> bool {
        true
    }

    #[inline]
    fn decode<S, R>(&self, u: R, v: R) -> Decoded<R>
    where
        S: Selection,
        R: LinkReal + PayloadReal + From<P>,
    {
        self.decode_shift(u, v, None)
    }

    fn phi_finite(&self, u: f64, v: f64) -> bool {
        let d = self.decode::<crate::generated::links::Defaults, f64>(u, v);
        d.ic.r
            .iter()
            .chain(&d.ic.p)
            .flatten()
            .all(|x| x.is_finite())
    }

    /// Valid where both `log₁₀` ratios are finite and inside [`limits`], or [`limits_f32`] when the parameter type is
    /// `f32`; a ratio past one is clamped to it, a non-finite one refused.
    fn validate(&self, u: f64, v: f64) -> ValidationResult {
        let [x, y] = self.point(u, v);
        if !(x.is_finite() && y.is_finite()) {
            return ValidationResult::Reject {
                failed: Constraint::MassPositive,
            };
        }
        let [lo, hi] = if core::mem::size_of::<P>() <= 4 {
            limits_f32()
        } else {
            limits()
        };
        let (cx, cy) = (x.clamp(lo, hi), y.clamp(lo, hi));
        if cx == x && cy == y {
            return ValidationResult::Valid;
        }
        // The window's own `(u, v)` of the clamped ratios.
        let back = |c: f64, centre: f64, half: f64, t: f64| {
            if half == 0.0 {
                t
            } else {
                (c - (centre - half)) / (2.0 * half)
            }
        };
        let (cu, cv) = (
            back(cx, f64::from(self.centre[0]), f64::from(self.half[0]), u),
            back(cy, f64::from(self.centre[1]), f64::from(self.half[1]), v),
        );
        ValidationResult::Clamp {
            u: cu,
            v: cv,
            moved: [cx != x, cy != y],
            failed: Constraint::MassPositive,
        }
    }

    #[inline]
    fn decode_params<S, R>(&self, u: R, v: R, _p: &LinkParams<R>) -> Decoded<R>
    where
        S: Selection,
        R: LinkReal + PayloadReal + From<P>,
    {
        self.decode_shift(u, v, None)
    }
}

/// The `log₁₀` mass ratios the chart is valid over at f64, `[lowest, highest]`. The lowest is the mass-ladder test's f64
/// floor; the highest is 0, body 0 the largest, the only side the ladder measures.
#[inline]
pub fn limits() -> [f64; 2] {
    [-7.0, 0.0]
}

/// [`limits`] at f32, where the march loses a small body's motion beside two large ones first (the mass-ladder test).
#[inline]
pub fn limits_f32() -> [f64; 2] {
    [-4.0, 0.0]
}

impl<P: Copy> super::ChartDecode for MassRatio<P>
where
    f64: From<P>,
{
    #[inline]
    fn decode_at<S, R>(&self, u: R, v: R) -> Decoded<R>
    where
        S: Selection,
        R: LinkReal + PayloadReal + super::invariant::WarpReal + From<P>,
    {
        self.decode_shift(u, v, None)
    }
}

impl<P: Copy> Hidden for MassRatio<P>
where
    f64: From<P>,
{
    fn hidden(&self, k: u32) -> bool {
        (2..6).contains(&k)
    }

    /// The held position or speed fraction set; the masses are the axes, not hidden.
    fn sliced(&self, k: u32, value: P) -> Option<Self> {
        let mut c = *self;
        match k {
            2 | 3 => c.pos[(k - 2) as usize] = value,
            4 | 5 => c.spin[(k - 4) as usize] = value,
            _ => return None,
        }
        Some(c)
    }
}

impl<P: Copy> Tiltable for MassRatio<P>
where
    f64: From<P>,
{
    #[inline]
    fn decode_shifted<S, R>(&self, u: R, v: R, shift: &Shift<R>, _p: &LinkParams<R>) -> Decoded<R>
    where
        S: Selection,
        R: LinkReal + PayloadReal + From<P>,
    {
        self.decode_shift(u, v, Some(shift))
    }
}
