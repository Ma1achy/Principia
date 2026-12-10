//! The collinear-perpendicular Jacobi plane `(a, c; L)`: equal masses, a collinear configuration on the `x` axis and
//! velocities perpendicular to it, the plane behind the Three Body Orbits atlas's BHH orbits.
//!
//! **The source.** Janković, Dmitrašinović & Šuvakov 2020, "A guide to hunting periodic three-body orbits with
//! non-vanishing angular momentum", Computer Physics Communications 250, 107052, § 3.2 (p. 5 to 6) and § 3.3 (p. 6 to
//! 7), eqs. 3 to 5. Equal masses `m = 1`, `G = 1`; the Jacobi vectors `ρ = (r₁ − r₂)/√2`, `λ = (r₁ + r₂ − 2r₃)/√6`.
//! The start is collinear, `ρ₀ = (a, 0)`, `λ₀ = (b, 0)`, with velocities perpendicular to the line,
//! `ρ̇₀ = c ŷ`, `λ̇₀ = d ŷ`, so `Ṙ(0) = 0`; the size is fixed by `b = 1`. Then `L = ac + bd`, so `d = L − ac`, and the
//! search space is `(a, c; L)`, `L` the chart's third, held coordinate. The paper's `E = ½(c² + d²) − V` is not an
//! input: it follows (eq. 5) and is an output of the plane.
//!
//! **Into the plane's gauge.** The paper's body 3 is this crate's body 2, its body 1 is body 1 and its body 2 is body
//! 0, so `ρ` here is `+√2a·x̂` and the configuration is [`third_body`]'s line `η = 0` at
//! `ξ = −(√3/2)(b/a) = −√3/(2a)`. With paper masses `1` (total 3) and inner separation `√2a`, the plane gauge
//! (`Σm = 1`, `|ρ| = 1`) is `κ = ⅓` on masses and `s = 1/(√2a)` on lengths, and momenta scale by
//! `κ^{3/2}s^{−1/2} = 3^{−3/2}(√2a)^{1/2}`. The physical Jacobi momenta there are `p_ρ = μ_ρρ̇ = (0, c/√2)·k`,
//! `p_λ = μ_λλ̇ = (0, −√(2/3)d)·k`, with `μ_ρ = ½`, `μ_λ = ⅔` (paper masses 1) and this crate's
//! `λ̇ = ẏ₂ − (ẏ₀ + ẏ₁)/2 = −(√6/2)d`. The decode is then [`third_body::decode_at`] and the one shared `C`;
//! `L_z` keeps the paper's sign through it.
//!
//! **`a < 0`** is the same formulas rotated by `π` (the paper restricts to `a > 0`): `ρ` pointing the other way is
//! `b → −b` and the velocities negated, so `ξ = −√3/(2a)` is positive and the momentum scale takes `a`'s sign. `L`
//! is unchanged. [`JacobiAc::validate`] still rejects `a ≤ 0`, which has no paper counterpart; the decode stays finite
//! there so a pan past the edge draws something. Don't "fix" it with `|a|`: that is the mirror system.
//!
//! Equal masses only: a general-mass version needs a mass-weighted Jacobi normalisation.
//!
//! `L` is the one hidden coordinate (index 2) and is held by construction: it is set by the chart's own momentum block,
//! so a hold's rotation after the decode would change `d`.

use spirv_std::num_traits::Float;

use super::hidden::{shifted, Hidden, Shift, Tiltable};
use super::third_body::{self, jacobi_momentum};
use super::{Chart, ChartOut, Constraint, ValidationResult};
use crate::decode::mass::{self, Masses};
use crate::decode::{self, Decoded, Ic};
use crate::generated::links::{LinkParams, LinkReal, Selection};
use crate::payload::PayloadReal;

/// The chart's name, in every dump header.
pub const NAME: &str = "JacobiAc";

/// The plane: the paper's `L` (at `b = 1`) and the window `(a, c) = centre + half·(2u − 1, 2v − 1)`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct JacobiAc<P> {
    /// The paper's angular momentum `L = ac + bd` at `b = 1`.
    pub l: P,
    /// The window's centre `(a, c)`.
    pub centre: [P; 2],
    /// The window's half-widths.
    pub half: [P; 2],
}

/// `3` at `R`.
#[inline]
fn three<R: Float>() -> R {
    R::one() + R::one() + R::one()
}

/// The equal masses `⅓` of the chart, as the decoder holds them.
#[inline]
pub fn equal_masses<R: LinkReal + PayloadReal>() -> Masses<R> {
    let t = R::one() / three::<R>();
    mass::from_masses([t, t, t])
}

/// The plane's `ξ = −√3/(2a)`: the third body's place, in units of the inner pair's separation `√2a`, when it is
/// `(√3/√2)b` from the pair's centre at `b = 1`.
#[inline]
pub fn xi_of<R: Float>(a: R) -> R {
    -(Float::sqrt(three::<R>()) / ((R::one() + R::one()) * a))
}

/// The momentum scale `3^{−3/2}(√2|a|)^{1/2}`, signed like `a` (the module's note on `a < 0`).
#[inline]
pub fn momentum_scale<R: Float>(a: R) -> R {
    let two = R::one() + R::one();
    let k =
        Float::sqrt(Float::sqrt(two) * Float::abs(a)) / (three::<R>() * Float::sqrt(three::<R>()));
    if a < R::zero() {
        -k
    } else {
        k
    }
}

/// The physical Jacobi momentum block `q̄ = (p_ρx, p_ρy, p_λx, p_λy)` of `(a, c; L)` in the plane's gauge.
#[inline]
pub fn jacobi_block<R: Float>(a: R, c: R, l: R) -> [R; 4] {
    let two = R::one() + R::one();
    let k = momentum_scale(a);
    let d = l - a * c;
    [
        R::zero(),
        k * c / Float::sqrt(two),
        R::zero(),
        -(k * Float::sqrt(two / three::<R>()) * d),
    ]
}

/// The decode at `(a, c; L)`: the line `η = 0` of the third-body plane at [`xi_of`], with [`jacobi_block`], through
/// the one shared `C`.
#[inline]
pub fn decode_at<R: LinkReal + PayloadReal>(a: R, c: R, l: R) -> Decoded<R> {
    third_body::decode_at(
        &equal_masses::<R>(),
        xi_of(a),
        R::zero(),
        jacobi_block(a, c, l),
    )
}

/// The paper's `(a, c, L)` of a state, in any frame and at any scale, the inverse of [`decode_at`]. Equal masses are
/// assumed (the chart's), and `b = 1` is the scale. A state whose `ρ` is zero has none. It reads only the
/// components across `ρ` and `ξ`; a state off the plane is read as its projection.
#[inline]
pub fn coords_of<R: Float>(ic: &Ic<R>) -> [R; 3] {
    let (r_len, _, across) = frame(ic);
    let xi = third_body::plane_at(ic)[0];
    let a = xi_to_a(xi);
    let m = Masses {
        m: ic.m,
        m01: ic.m[0] + ic.m[1],
        degenerate: None,
    };
    let q = jacobi_momentum(&m, ic.p);
    let s = Float::sqrt(r_len);
    let q_rho = across(q[0], q[1]) * s;
    let q_lam = across(q[2], q[3]) * s;
    let two = R::one() + R::one();
    let k = momentum_scale(a);
    let c = q_rho * Float::sqrt(two) / k;
    let d = -(q_lam / (k * Float::sqrt(two / three::<R>())));
    [a, c, a * c + d]
}

/// `a = −√3/(2ξ)`, the inverse of [`xi_of`].
#[inline]
pub fn xi_to_a<R: Float>(xi: R) -> R {
    -(Float::sqrt(three::<R>()) / ((R::one() + R::one()) * xi))
}

/// `|ρ|` of the state and the two projections onto `ρ̂` and its quarter turn.
#[inline]
fn frame<R: Float>(ic: &Ic<R>) -> (R, impl Fn(R, R) -> R, impl Fn(R, R) -> R) {
    let rho = [ic.r[1][0] - ic.r[0][0], ic.r[1][1] - ic.r[0][1]];
    let len = Float::sqrt(rho[0] * rho[0] + rho[1] * rho[1]);
    let u = [rho[0] / len, rho[1] / len];
    (
        len,
        move |x, y| x * u[0] + y * u[1],
        move |x, y| -x * u[1] + y * u[0],
    )
}

impl<P: Copy> JacobiAc<P> {
    /// The plane point `(a, c)` at `(u, v)`.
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
    fn decode_with_l<R>(&self, u: R, v: R, l: R) -> Decoded<R>
    where
        R: LinkReal + PayloadReal + From<P>,
    {
        let [a, c] = self.point(u, v);
        decode_at(a, c, l)
    }
}

impl<P: Copy> Chart for JacobiAc<P>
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

    /// `L` is the chart's own coordinate: a hold's rotation after the decode would change `d`.
    fn lz_hold(&self) -> super::LzHold {
        super::LzHold::Construction
    }

    #[inline]
    fn decode<S, R>(&self, u: R, v: R) -> Decoded<R>
    where
        S: Selection,
        R: LinkReal + PayloadReal + From<P>,
    {
        self.decode_with_l(u, v, <R as From<P>>::from(self.l))
    }

    fn phi_finite(&self, u: f64, v: f64) -> bool {
        let d = self.decode::<crate::generated::links::Defaults, f64>(u, v);
        d.ic.r
            .iter()
            .chain(&d.ic.p)
            .flatten()
            .all(|x| x.is_finite())
    }

    /// Valid for `a > 0` (the paper's half-line); `a = 0` is the 1–2 collision and below it the paper has no system.
    fn validate(&self, u: f64, v: f64) -> ValidationResult {
        let [a, c] = self.point(u, v);
        if a > 0.0 && a.is_finite() && c.is_finite() {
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
        self.decode_with_l(u, v, <R as From<P>>::from(self.l))
    }
}

impl<P: Copy> super::ChartDecode for JacobiAc<P>
where
    f64: From<P>,
{
    #[inline]
    fn decode_at<S, R>(&self, u: R, v: R) -> Decoded<R>
    where
        S: Selection,
        R: LinkReal + PayloadReal + super::invariant::WarpReal + From<P>,
    {
        self.decode_with_l(u, v, <R as From<P>>::from(self.l))
    }
}

impl<P: Copy> Hidden for JacobiAc<P>
where
    f64: From<P>,
{
    fn hidden(&self, k: u32) -> bool {
        k == 2
    }

    /// `L` set.
    fn sliced(&self, k: u32, value: P) -> Option<Self> {
        (k == 2).then(|| {
            let mut c = *self;
            c.l = value;
            c
        })
    }
}

impl<P: Copy> Tiltable for JacobiAc<P>
where
    f64: From<P>,
{
    #[inline]
    fn decode_shifted<S, R>(&self, u: R, v: R, shift: &Shift<R>, _p: &LinkParams<R>) -> Decoded<R>
    where
        S: Selection,
        R: LinkReal + PayloadReal + From<P>,
    {
        self.decode_with_l(u, v, shifted(<R as From<P>>::from(self.l), 2, shift))
    }
}
