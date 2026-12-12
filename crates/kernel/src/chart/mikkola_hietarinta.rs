//! The Mikkola–Hietarinta collinear `(R, θ)` chart: the one-dimensional three-body problem at a fixed energy, every
//! pixel started from the symmetric collinear configuration.
//!
//! **The construction** (Mikkola & Hietarinta 1989, CeMDA 46, 1, pp. 2–3, eqs. 2 to 7). Three bodies on a line, the
//! middle one `q₁ = q₂ = R` from each outer one. At the paper's `E = −1` and unit masses the potential is
//! `|U| = 2.5/R`, so `T = 2.5/R − 1` and the virial coefficient is `k = T/|U| = 1 − R/2.5`. The momenta are fixed by
//! their direction: `q̇₁ = 2√T cos(θ − π/3)`, `q̇₂ = 2√T cos(θ + π/3)` (eq. 6), `θ` running over `(0, π)` in the paper's
//! grid. Everything is on the `x` axis, so `L = 0` and every `y` component is exactly zero.
//!
//! **In the third-body plane.** The outer bodies are this chart's bodies 0 (left) and 1 (right), the middle one body 2:
//! the point `(ξ, η) = (0, 0)` of [`super::third_body`]'s plane at equal masses, so `ρ = q₁ + q₂ = 2R` and
//! `λ = (q₁ − q₂)/2 = 0`. `R` is the virial coefficient, `R = R_MAX·(1 − k)` with `R_MAX = 5/2`. `θ` is the polar angle
//! of the mass-weighted momentum block: with `p̃_ρ = p_ρ/√μ_ρ` and `p̃_λ = p_λ/√μ_λ`, `p̃_ρ = √(2T) cos θ` and
//! `p̃_λ = √(2T) sin θ` (`q̇₁ + q̇₂ = ρ̇ = 2√T cos θ`; `q̇₁ − q̇₂ = 2λ̇ = 2√3·√T sin θ` at unit masses). `θ = π/2` is
//! `ρ̇ = 0`; `θ = 0, π` is `λ̇ = 0`, the homothetic Euler motion, a triple collision. The paper's `E = −1` is a unit
//! conversion: the shared `C` rescales every pixel.
//!
//! **The masses.** The paper is at equal masses. At other masses the chart is the same plane point `(0, 0)` and the
//! same two coordinates, `R` still read as `R_MAX·(1 − k)`; the figure `R_MAX = 5/2` is the equal-mass value of
//! `|U|·R/|E_paper|` and has no other meaning there.
//!
//! **Why exact collisions matter.** Every orbit of the collinear problem meets repeated head-on binary collisions. A
//! march that ends at the first `d² < r_coll²` renders the chart in one colour, and at `r_coll = 0` no occupant passes
//! the first meeting, so the engine's preset refuses to march (`MikkolaHietarintaPreset::marchable`).
//!
//! The plan is unclear here; chose to keep this chart out of [`super::REGISTRY`] and the GPU decode stage, as
//! [`super::FixedK`] is kept, because a registry name brings a digest row, an edge row and a saved-chart parent index.

use spirv_std::num_traits::Float;

use super::hidden::{Hidden, Shift, Tiltable};
use super::third_body::{decode_at as plane_decode, jacobi_momentum, plane_at, reduced};
use super::{Chart, ChartOut, Constraint, ValidationResult};
use crate::decode::mass::{self, Masses};
use crate::decode::{self, Decoded, Ic};
use crate::generated::links::{LinkParams, LinkReal, Selection};
use crate::payload::PayloadReal;
use crate::Real;

/// The chart's name, in every dump header.
pub const NAME: &str = "MikkolaHietarinta";

/// `R_MAX = 5/2`: `R` at rest (`k = 0`), built from `1` and `½` so no literal reaches the kernel.
#[inline]
pub fn r_max<R: Float>() -> R {
    let one = R::one();
    let two = one + one;
    two + one / two
}

/// The Mikkola–Hietarinta plane: masses `m` (`Σmᵢ = 1`) and the window `(R, θ) = centre + half·(2u − 1, 2v − 1)`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MikkolaHietarinta<P> {
    /// The masses.
    pub m: [P; 3],
    /// The window's centre `(R, θ)`.
    pub centre: [P; 2],
    /// The window's half-widths.
    pub half: [P; 2],
}

/// `|U|` of the plane's gauge at `(ξ, η) = (0, 0)`: bodies 0, 1 a unit apart, body 2 half a unit from each.
#[inline]
fn potential_at_origin<R: Float>(m: &[R; 3]) -> R {
    let one = R::one();
    let two = one + one;
    m[0] * m[1] + two * (m[0] * m[2] + m[1] * m[2])
}

/// The decode at `(R, θ)` (the module's note): the momentum block of kinetic energy `k|U|` at polar angle `θ`, body 2
/// at the origin of the plane, then the one shared `C`.
#[inline]
pub fn decode_at<R: LinkReal + PayloadReal>(m: &Masses<R>, r: R, theta: R) -> Decoded<R> {
    let k = R::one() - r / r_max::<R>();
    let t = k * potential_at_origin(&m.m);
    let [mu_rho, mu_lambda] = reduced(m);
    let s = Float::sqrt((R::one() + R::one()) * t);
    let q = [
        Float::sqrt(mu_rho) * s * Real::cosine(theta),
        R::zero(),
        Float::sqrt(mu_lambda) * s * Real::sine(theta),
        R::zero(),
    ];
    plane_decode(m, R::zero(), R::zero(), q)
}

/// The chart point `(R, θ)` of a canonical state, `None` where the state is off the chart: its plane point is not
/// `(0, 0)` or a momentum has a `y` part, each to `tol` (relative to the state's own scale).
///
/// `θ` is the polar angle `atan2(p̃_λ, p̃_ρ)` in `(−π, π]`; the paper's grid is `(0, π)`.
pub fn coordinates<R: LinkReal + crate::real::IeeeBits>(ic: &Ic<R>, tol: R) -> Option<[R; 2]> {
    let [xi, eta] = plane_at(ic);
    let m = mass::from_masses(ic.m);
    let q = jacobi_momentum(&m, ic.p);
    let scale = q.iter().fold(R::zero(), |a, x| a.max(Float::abs(*x)));
    let on_plane = Float::abs(xi) <= tol && Float::abs(eta) <= tol;
    let on_line = Float::abs(q[1]) <= tol * scale && Float::abs(q[3]) <= tol * scale;
    if !(on_plane && on_line) {
        return None;
    }
    let [mu_rho, mu_lambda] = reduced(&m);
    let theta = (q[2] / Float::sqrt(mu_lambda)).arctangent2(q[0] / Float::sqrt(mu_rho));
    let kinetic = ic.p.iter().zip(ic.m).fold(R::zero(), |s, (p, mi)| {
        s + (p[0] * p[0] + p[1] * p[1]) / ((R::one() + R::one()) * mi)
    });
    let k = kinetic / ic_potential(ic);
    Some([r_max::<R>() * (R::one() - k), theta])
}

/// `|U|` of a state.
#[inline]
fn ic_potential<R: Float>(ic: &Ic<R>) -> R {
    let d = |a: usize, b: usize| {
        let (dx, dy) = (ic.r[a][0] - ic.r[b][0], ic.r[a][1] - ic.r[b][1]);
        Float::sqrt(dx * dx + dy * dy)
    };
    ic.m[0] * ic.m[1] / d(0, 1) + ic.m[0] * ic.m[2] / d(0, 2) + ic.m[1] * ic.m[2] / d(1, 2)
}

impl<P: Copy> MikkolaHietarinta<P> {
    /// The chart point `(R, θ)` at `(u, v)`.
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
        let [r, theta] = self.point(u, v);
        let m = [w(self.m[0]), w(self.m[1]), w(self.m[2])];
        decode_at(&mass::from_masses(m), r, theta)
    }
}

impl<P: Copy> Chart for MikkolaHietarinta<P>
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

    #[inline]
    fn decode<S, R>(&self, u: R, v: R) -> Decoded<R>
    where
        S: Selection,
        R: LinkReal + PayloadReal + From<P>,
    {
        self.decode_plain(u, v)
    }

    fn phi_finite(&self, u: f64, v: f64) -> bool {
        let d = self.decode::<crate::generated::links::Defaults, f64>(u, v);
        d.ic.r
            .iter()
            .chain(&d.ic.p)
            .flatten()
            .all(|x| x.is_finite())
    }

    /// Valid for `R ≤ R_MAX`, where `T ≥ 0`: past it the kinetic energy is imaginary.
    fn validate(&self, u: f64, v: f64) -> ValidationResult {
        let [r, theta] = self.point(u, v);
        if r <= r_max::<f64>() && r.is_finite() && theta.is_finite() {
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
        self.decode_plain(u, v)
    }
}

impl<P: Copy> super::ChartDecode for MikkolaHietarinta<P>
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

/// No hidden coordinate: the masses are the chart's and the configuration is its one point.
impl<P: Copy> Hidden for MikkolaHietarinta<P>
where
    f64: From<P>,
{
    fn hidden(&self, _k: u32) -> bool {
        false
    }

    fn sliced(&self, _k: u32, _value: P) -> Option<Self> {
        None
    }
}

impl<P: Copy> Tiltable for MikkolaHietarinta<P>
where
    f64: From<P>,
{
    #[inline]
    fn decode_shifted<S, R>(&self, u: R, v: R, _shift: &Shift<R>, _p: &LinkParams<R>) -> Decoded<R>
    where
        S: Selection,
        R: LinkReal + PayloadReal + From<P>,
    {
        self.decode_plain(u, v)
    }
}
