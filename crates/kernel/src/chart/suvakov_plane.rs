//! The Šuvakov plane: the two velocity parameters `(p₁, p₂)` of the collinear-start family of Šuvakov & Dmitrašinović
//! (2013, Phys. Rev. Lett. 110, 114301, Table I caption), at any middle mass `m₃`.
//!
//! **The construction** (paper units, `G = 1`, labels as the chart's: body 1 is the middle body). Bodies 0, 1, 2 start
//! at `(−1, 0)`, `(0, 0)`, `(+1, 0)`; the outer bodies have mass 1 and the same velocity `v = (p₁, p₂)`; the middle body
//! has mass `m₃` and velocity `−2v/m₃`, which is the one choice that makes the total momentum zero (`2v + m₃·w = 0`).
//! At `m₃ = 1` this is the paper's `ẋ₃ = −2ẋ₁`, `ẏ₃ = −2ẏ₁`. The centre of mass is at the origin at every `m₃`
//! (`−1 + 0 + 1 = 0`), and `L_z = 0` (collinear start, `v ∥` a common vector, `Σ mᵢ rᵢ × vᵢ = 0`).
//!
//! **Onto the third-body plane.** With the inner pair bodies 0, 1 (`ρ = (1, 0)` already unit), body 2 sits at
//! `(ξ, η) = (3/2, 0)` at every `m₃`: `d = (m₃ − 1)/(2(1 + m₃))`, `λ_x = (2 + m₃)/(1 + m₃)`, and the two sum to 3/2.
//! The Jacobi momenta are `p_λ = m₂v = v` and `p_ρ = −p₀ − (m₀/M₀₁)p₂ = −((2 + m₃)/(1 + m₃))v`. Going to the plane's
//! gauge (`ΣM = 1`) scales the masses by `κ = 1/(2 + m₃)`, the lengths by 1, and so the momenta by `κ^{3/2}` (velocities
//! by `√κ`). Don't scale `p` by `κ` alone: `G` is held at 1, so the time unit changes with the mass unit.
//!
//! **Decode** is [`third_body::decode_at`] at `(3/2, 0)` with that `q̄`, so `C` (the shared canonicalisation) does the
//! rest. **Inverse** ([`velocity_of`]) reads the plane point back (`(3/2, 0)`, else off the chart), `q̄ = q/√ℓ`,
//! `v = q̄_λ/κ^{3/2}`, and checks `q̄_ρ = −((2 + m₃)/(1 + m₃))q̄_λ`.
//!
//! **Symmetries.** `(p₁, p₂) → (−p₁, −p₂)` is time reversal; `(p₁, −p₂)` the `y`-mirror; `(−p₁, p₂)` the `x`-mirror with
//! the outer bodies swapped. The paper's figures show one quadrant.
//!
//! **Bound region.** `E < 0` iff `|v|²(1 + 2/m₃) < ½ + 2m₃` (paper units): a disc of radius [`bound_radius`].
//!
//! **In the registry** ([`super::REGISTRY`], last, so every earlier index holds): a registry name brings a digest row, an
//! edge row (all four edges affine, `engine::edge::table`), a slope declaration, a saved-chart parent index (`m₃` and the
//! window) and an encode by kind ([`coords_of`], the velocity the momenta name; the rest of the family is encode's
//! comparison).
//! `m₃` is the one hidden coordinate (index 2), a physical value like `FixedK`'s `k`.

use spirv_std::num_traits::{Float, FloatConst};

use super::hidden::{shifted, Hidden, Shift, Tiltable};
use super::third_body::{self, ell, jacobi_momentum, plane_at};
use super::{Chart, ChartOut, Constraint, ValidationResult};
use crate::decode::mass::{self, Masses};
use crate::decode::{self, Decoded, Ic};
use crate::generated::links::{LinkParams, LinkReal, Selection};
use crate::payload::PayloadReal;

/// The chart's name, in every dump header.
pub const NAME: &str = "SuvakovPlane";

/// The Šuvakov plane at middle mass `m3` (outer masses 1): the window `(p₁, p₂) = centre + half·(2u − 1, 2v − 1)`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SuvakovPlane<P> {
    /// The middle body's mass, in units of the outer bodies' (`> 0`).
    pub m3: P,
    /// The window's centre `(p₁, p₂)`.
    pub centre: [P; 2],
    /// The window's half-widths.
    pub half: [P; 2],
}

/// `3/2`, body 2's `ξ` at every `m₃` (the module's note).
#[inline]
fn xi_of_plane<R: Float>() -> R {
    let one = R::one();
    let two = one + one;
    (one + two) / two
}

/// The masses `(1, m₃, 1)/(2 + m₃)` of the plane's gauge.
#[inline]
pub fn masses<R: LinkReal + PayloadReal>(m3: R) -> Masses<R> {
    let total = m3 + R::one() + R::one();
    mass::from_masses([R::one() / total, m3 / total, R::one() / total])
}

/// `(2 + m₃)/(1 + m₃)`: `p_ρ = −this·p_λ`.
#[inline]
fn rho_ratio<R: Float>(m3: R) -> R {
    (m3 + R::one() + R::one()) / (m3 + R::one())
}

/// `κ^{3/2}`, `κ = 1/(2 + m₃)`: paper-unit momentum to the plane's gauge.
#[inline]
fn momentum_scale<R: Float>(m3: R) -> R {
    let k = R::one() / (m3 + R::one() + R::one());
    k * Float::sqrt(k)
}

/// `q̄` at the paper-unit velocity `v` of the outer bodies.
#[inline]
pub fn q_bar<R: Float>(m3: R, v: [R; 2]) -> [R; 4] {
    let s = momentum_scale(m3);
    let r = rho_ratio(m3);
    [-(r * v[0]) * s, -(r * v[1]) * s, v[0] * s, v[1] * s]
}

/// The decode at the velocity `v = (p₁, p₂)`: [`third_body::decode_at`] at `(3/2, 0)`.
#[inline]
pub fn decode_at<R: LinkReal + PayloadReal>(m3: R, v: [R; 2]) -> Decoded<R> {
    third_body::decode_at(&masses(m3), xi_of_plane::<R>(), R::zero(), q_bar(m3, v))
}

/// The velocity `(p₁, p₂)` the state's momenta name at its own masses, whether or not the state is of this family:
/// `q̄_λ` undone of `C`'s `√ℓ` and of the gauge's `κ^{3/2}`. The comparison of the rest is [`velocity_of`]'s and
/// encode's.
#[inline]
pub fn coords_of<R: LinkReal + PayloadReal>(ic: &Ic<R>) -> [R; 2] {
    let m3 = ic.m[1] / ic.m[0];
    let m = mass::from_masses(ic.m);
    let q = jacobi_momentum(&m, ic.p);
    // `C` multiplied q̄ by √ℓ, ℓ the plane's inertia radius at `(3/2, 0)`; undo it.
    let root = Float::sqrt(ell(&m, xi_of_plane::<R>(), R::zero()));
    let s = momentum_scale(m3);
    [q[2] / root / s, q[3] / root / s]
}

/// The velocity `(p₁, p₂)` of a canonical (or any-scale, any-frame) state of this family at its own masses, or `None`
/// where the state is off the chart: the outer masses unequal, body 2 not at `(3/2, 0)` of the third-body plane, or `q̄_ρ ≠ −((2 + m₃)/(1 + m₃))q̄_λ`,
/// each to a relative `tol`. The state's total momentum is taken out first, as the plane's `q̄` is.
#[inline]
pub fn velocity_of<R: LinkReal + PayloadReal>(ic: &Ic<R>, tol: R) -> Option<[R; 2]> {
    let m3 = ic.m[1] / ic.m[0];
    // The family's outer masses are equal; `coords_of` reads only `m[1] / m[0]`, so check `m[2]` here.
    if Float::abs(ic.m[2] - ic.m[0]) > tol * ic.m[0] {
        return None;
    }
    // The plane point is scale- and frame-free; the family sits at one point of it.
    let [xi, eta] = plane_at(ic);
    if Float::abs(xi - xi_of_plane::<R>()) > tol || Float::abs(eta) > tol {
        return None;
    }
    let m = mass::from_masses(ic.m);
    let q = jacobi_momentum(&m, ic.p);
    let root = Float::sqrt(ell(&m, xi_of_plane::<R>(), R::zero()));
    let q_bar = [q[0] / root, q[1] / root, q[2] / root, q[3] / root];
    let v = coords_of(ic);
    let s = momentum_scale(m3);
    let r = rho_ratio(m3);
    let scale = Float::abs(v[0]).max(Float::abs(v[1])).max(R::one()) * s;
    let miss = (q_bar[0] + r * q_bar[2])
        .abs()
        .max((q_bar[1] + r * q_bar[3]).abs());
    (miss <= tol * scale).then_some(v)
}

/// `E < 0` iff `|v| <` this: `√((½ + 2m₃)/(1 + 2/m₃))` (paper units).
#[inline]
pub fn bound_radius<R: Float>(m3: R) -> R {
    let one = R::one();
    let two = one + one;
    Float::sqrt((one / two + two * m3) / (one + two / m3))
}

/// The time to triple collision from rest at the central configuration `(p₁, p₂) = (0, 0)`, at `I = 1`, `ΣM = 1`,
/// `G = 1`: `π/(2√(2|U|))`, `U` the potential at the decoded state (the self-similar collinear fall).
#[inline]
pub fn collapse_time<R: LinkReal + PayloadReal + FloatConst>(m3: R) -> R {
    let d = decode_at(m3, [R::zero(); 2]);
    let ic = &d.ic;
    let dist = |a: usize, b: usize| {
        let (dx, dy) = (ic.r[a][0] - ic.r[b][0], ic.r[a][1] - ic.r[b][1]);
        Float::sqrt(dx * dx + dy * dy)
    };
    let u = ic.m[0] * ic.m[1] / dist(0, 1)
        + ic.m[0] * ic.m[2] / dist(0, 2)
        + ic.m[1] * ic.m[2] / dist(1, 2);
    let two = R::one() + R::one();
    let pi = <R as FloatConst>::PI();
    pi / (two * Float::sqrt(two * u))
}

impl<P: Copy> SuvakovPlane<P> {
    /// The velocity at `(u, v)`.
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
    fn decode_shift<R>(&self, u: R, v: R, s: &Shift<R>) -> Decoded<R>
    where
        R: LinkReal + PayloadReal + From<P>,
    {
        let m3 = shifted(<R as From<P>>::from(self.m3), 2, s);
        decode_at(m3, self.point(u, v))
    }
}

impl<P: Copy> Chart for SuvakovPlane<P>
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

    /// `L_z = 0` by construction: a hold's rotation after the decode would leave the family.
    fn lz_hold(&self) -> super::LzHold {
        super::LzHold::Construction
    }

    #[inline]
    fn decode<S, R>(&self, u: R, v: R) -> Decoded<R>
    where
        S: Selection,
        R: LinkReal + PayloadReal + From<P>,
    {
        self.decode_shift(u, v, &Shift::none())
    }

    fn phi_finite(&self, u: f64, v: f64) -> bool {
        let d = self.decode::<crate::generated::links::Defaults, f64>(u, v);
        d.ic.r
            .iter()
            .chain(&d.ic.p)
            .flatten()
            .all(|x| x.is_finite())
    }

    /// Valid wherever `m₃ > 0`: every finite `(p₁, p₂)` is a system.
    fn validate(&self, _u: f64, _v: f64) -> ValidationResult {
        if f64::from(self.m3) > 0.0 {
            ValidationResult::Valid
        } else {
            ValidationResult::Reject {
                failed: Constraint::MassPositive,
            }
        }
    }

    #[inline]
    fn decode_params<S, R>(&self, u: R, v: R, _p: &LinkParams<R>) -> Decoded<R>
    where
        S: Selection,
        R: LinkReal + PayloadReal + From<P>,
    {
        self.decode_shift(u, v, &Shift::none())
    }
}

impl<P: Copy> super::ChartDecode for SuvakovPlane<P>
where
    f64: From<P>,
{
    #[inline]
    fn decode_at<S, R>(&self, u: R, v: R) -> Decoded<R>
    where
        S: Selection,
        R: LinkReal + PayloadReal + super::invariant::WarpReal + From<P>,
    {
        self.decode_shift(u, v, &Shift::none())
    }
}

impl<P: Copy> Hidden for SuvakovPlane<P>
where
    f64: From<P>,
{
    fn hidden(&self, k: u32) -> bool {
        k == 2
    }

    /// `m₃` set; the window is the chart's axes.
    fn sliced(&self, k: u32, value: P) -> Option<Self> {
        (k == 2).then(|| {
            let mut c = *self;
            c.m3 = value;
            c
        })
    }
}

impl<P: Copy> Tiltable for SuvakovPlane<P>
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

    /// A tilt that takes `m₃` to zero or below leaves no system.
    fn refusal(&self, _a: f64, _b: f64, shift: &Shift<f64>) -> Option<Constraint> {
        (shifted(f64::from(self.m3), 2, shift) <= 0.0).then_some(Constraint::MassPositive)
    }
}
