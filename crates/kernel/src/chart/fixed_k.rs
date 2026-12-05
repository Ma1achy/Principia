//! The fixed-`k` chart: the third-body plane `(ξ, η)` with every pixel started on the rigid rotation of virial
//! coefficient `k = T/|U|`, over Tanikawa & Mikkola's `D₁₁ ∪ D₁₂`.
//!
//! **The construction.** The configuration is [`third_body`]'s: bodies 0 and 1 at `(∓½, 0)`, body 2 at `(ξ, η)`, masses
//! `m`. The momenta are `pᵢ = mᵢ·ω·J rᵢ` with `J` the quarter turn, `r` about the centre of mass and
//! `ω² = 2k|U|/I`. Then `T = ½ω²I = k|U|` exactly, and `L_z = ω·I` has the sign of `ω`. The canonicalising `C` that
//! follows scales `K` and `U` alike, so `k` survives it, and `ω` is built before it, at the plane's own gauge.
//!
//! **The rotation sense.** `ω > 0`, counter-clockwise, `L_z > 0`, the sense the decoder gives a positive `L_z`
//! (`v = L_z·Jr/I`); [`FixedK::clockwise`] flips it. The sense is not a cosmetic choice: reversing every momentum is
//! time reversal, so the clockwise map shows the same systems run backwards. Don't mirror the plane instead
//! (`η → −η` with the other sense is the same system reflected, not the other sense on the same pixel).
//!
//! **The domain.** `D₁₁ ∪ D₁₂ = {ξ ≥ 0, η ≥ 0, (ξ − ½)² + η² ≤ 1}`, bodies 2 and 3 of the paper at `∓½` being this
//! chart's bodies 0 and 1 and the paper's body 1 this chart's body 2, as printed and not mirrored. A pixel outside it, or
//! on a collision (`A₁`, `A₂`), is rejected.
//!
//! The plan is unclear here; chose to keep this chart out of [`super::REGISTRY`] and the GPU decode stage, as
//! [`super::ThirdBody`]'s registry entry is kept, because a registry name brings a digest row, an edge row and a
//! saved-chart parent index, and the stage a WGSL entry, none of which the plan gives it yet.
//! The plan is unclear here; chose the one hidden coordinate `k` (index 2) for the tilt, the masses being held.

use spirv_std::num_traits::Float;

use super::hidden::{shifted, Hidden, Shift, Tiltable};
use super::third_body::{jacobi_momentum, offset, physical};
use super::{Chart, ChartOut, Constraint, ValidationResult};
use crate::canon;
use crate::decode::config;
use crate::decode::mass::{self, Masses};
use crate::decode::momentum::Momentum;
use crate::decode::{self, descriptor, Decoded, Ic};
use crate::generated::links::{LinkParams, LinkReal, Selection};
use crate::payload::PayloadReal;

/// The chart's name, in every dump header.
pub const NAME: &str = "FixedK";

/// The fixed-`k` plane: masses `m` (`Σmᵢ = 1`), the virial coefficient `k`, the rotation's sense, and the window
/// `(ξ, η) = centre + half·(2u − 1, 2v − 1)`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FixedK<P> {
    /// The masses.
    pub m: [P; 3],
    /// `k = T/|U|`, `≥ 0`.
    pub k: P,
    /// Whether the rotation is clockwise (`L_z < 0`); counter-clockwise by default.
    pub clockwise: bool,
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

/// Whether `(ξ, η)` is in `D₁₁ ∪ D₁₂` (the module's note).
#[inline]
pub fn in_domain(xi: f64, eta: f64) -> bool {
    let x = xi - 0.5;
    xi >= 0.0 && eta >= 0.0 && x * x + eta * eta <= 1.0
}

/// The particle momenta of the rigid rotation of `ic`'s configuration at `k`, counter-clockwise (`ω ≥ 0`) or clockwise.
/// `ic.r` is about the centre of mass.
#[inline]
pub fn rigid_momenta<R: Float>(m: [R; 3], r: [[R; 2]; 3], k: R, clockwise: bool) -> [[R; 2]; 3] {
    let sq = |a: usize, b: usize| {
        let (dx, dy) = (r[a][0] - r[b][0], r[a][1] - r[b][1]);
        Float::sqrt(dx * dx + dy * dy)
    };
    let u = m[0] * m[1] / sq(0, 1) + m[0] * m[2] / sq(0, 2) + m[1] * m[2] / sq(1, 2);
    let i = (0..3).fold(R::zero(), |s, j| {
        s + m[j] * (r[j][0] * r[j][0] + r[j][1] * r[j][1])
    });
    let two = R::one() + R::one();
    let w = Float::sqrt(two * k * u / i);
    let w = if clockwise { -w } else { w };
    core::array::from_fn(|j| [-(m[j] * w) * r[j][1], (m[j] * w) * r[j][0]])
}

/// The decode at `(ξ, η)`: the configuration, the rotation, then the one shared `C`.
#[inline]
pub fn decode_at<R: LinkReal + PayloadReal>(
    m: &Masses<R>,
    xi: R,
    eta: R,
    k: R,
    clockwise: bool,
) -> Decoded<R> {
    let at_rest = physical(m, xi, eta, [R::zero(); 4]);
    let ic = Ic {
        m: at_rest.m,
        r: at_rest.r,
        p: rigid_momenta(at_rest.m, at_rest.r, k, clockwise),
    };
    let ic = canon::canonicalise(&ic).ic;
    let cfg = config::from_jacobi(m, [R::one(), R::zero()], [xi - offset(m), eta]);
    let q = jacobi_momentum(m, ic.p);
    Decoded {
        ic,
        masses: *m,
        config: cfg,
        momentum: Momentum {
            q,
            p_rho: [q[0], q[1]],
            p_lambda: [q[2], q[3]],
            p: ic.p,
        },
        descriptor: descriptor::describe_decoded(&ic, &cfg),
        degenerate: m.degenerate,
    }
}

impl<P: Copy> FixedK<P> {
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

    #[inline]
    fn decode_shift<R>(&self, u: R, v: R, s: Option<&Shift<R>>) -> Decoded<R>
    where
        R: LinkReal + PayloadReal + From<P>,
    {
        let w = <R as From<P>>::from;
        let [xi, eta] = self.point(u, v);
        let k = match s {
            Some(s) => shifted(w(self.k), 2, s),
            None => w(self.k),
        };
        let m = [w(self.m[0]), w(self.m[1]), w(self.m[2])];
        decode_at(&mass::from_masses(m), xi, eta, k, self.clockwise)
    }
}

impl<P: Copy> Chart for FixedK<P>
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

    /// The chart holds `L_z` by its construction: a hold's rotation after the decode would change `k`.
    fn lz_hold(&self) -> super::LzHold {
        super::LzHold::Construction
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

    /// Valid in `D₁₁ ∪ D₁₂` away from the two collisions, rejected elsewhere.
    fn validate(&self, u: f64, v: f64) -> ValidationResult {
        let [xi, eta] = self.point(u, v);
        let h = half::<f64>();
        let collision = eta == 0.0 && (xi == h || xi == -h);
        if in_domain(xi, eta) && !collision && f64::from(self.k) >= 0.0 {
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
        self.decode_shift(u, v, None)
    }
}

impl<P: Copy> super::ChartDecode for FixedK<P>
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

impl<P: Copy> Hidden for FixedK<P>
where
    f64: From<P>,
{
    fn hidden(&self, k: u32) -> bool {
        k == 2
    }

    /// `k` set; the masses are the chart's and not coordinates.
    fn sliced(&self, k: u32, value: P) -> Option<Self> {
        (k == 2).then(|| {
            let mut c = *self;
            c.k = value;
            c
        })
    }
}

impl<P: Copy> Tiltable for FixedK<P>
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
