//! The one projection: the encode route of [`place`](super::place), the shown axes' chart point of an encoded state and
//! whether it leaves the chart (state map SM5), at any [`LinkReal`]. The host's `place` calls it at f64; the fragment's
//! generated WGSL is this function at f32 (`crate::stage::fragment`'s `project_*` entries), so Chart position and the
//! traces share one source. Nothing here is host-only: the SPIR-V build takes it.
//!
//! **Leaving.** A state leaves the chart when a latent control a shown axis reads with non-zero weight was clamped by
//! its link ([`Leaving::shown`] against `Inverted::clamped`), or when a shown coordinate has no value. Don't test the
//! decoded residual here: a clamped coordinate decodes to a state the chart can show, so only the clamp bits say it
//! left.
//!
//! The plan is unclear here (whether the fragment returns `place`'s residual); chose to leave the residual to the host,
//! because it needs the nine block coordinates, a second decode and a distance, none of which the fragment draws.

use spirv_std::num_traits::Float;

use super::by_kind::{ByKind, Coord};
use super::Encoded;
use crate::generated::links::{LinkReal, Selection};
use crate::payload::PayloadReal;
use crate::real::IeeeBits;

/// A chart with an inverse: the encode route's, and the rule for leaving it: which latent controls a shown axis reads
/// with non-zero weight. Bit `k` of [`Leaving::shown`] is `z[k]`, the layout of `Inverted::clamped`.
pub trait Leaving: ByKind {
    /// The latent controls the chart's shown axes read with non-zero weight.
    fn shown(&self) -> u32;
}

/// The controls with a non-zero entry in `q₁` or `q₂`.
impl<P: Copy + Float> Leaving for crate::chart::Latent<P> {
    #[inline]
    fn shown(&self) -> u32 {
        let reads = super::by_kind::lanes!(k => u32::from(self.q1[k] != P::zero() || self.q2[k] != P::zero()));
        reads[0]
            | (reads[1] << 1)
            | (reads[2] << 2)
            | (reads[3] << 3)
            | (reads[4] << 4)
            | (reads[5] << 5)
            | (reads[6] << 6)
            | (reads[7] << 7)
    }
}

/// The ternary plot's two axes read the mass controls.
impl<P: Copy> Leaving for crate::chart::MassSimplex<P>
where
    f64: From<P>,
{
    #[inline]
    fn shown(&self) -> u32 {
        0b1100_0000
    }
}

/// The shape sphere reads `n̂` off the state, not a clamped control.
impl<P: Copy + spirv_std::num_traits::FloatConst> Leaving for crate::chart::ShapeSphere<P> {
    #[inline]
    fn shown(&self) -> u32 {
        0
    }
}

/// The third-body plane reads the position of body 3 off the state, not a clamped control: it leaves only by being
/// unplaced (`ρ = 0`, the 0-1 collision, where the plane coordinate has no value).
impl<P: Copy + spirv_std::num_traits::FloatConst> Leaving for crate::chart::ThirdBody<P> {
    #[inline]
    fn shown(&self) -> u32 {
        0
    }
}

/// The Šuvakov plane reads the outer bodies' velocity off the momenta, not a clamped control.
impl<P: Copy> Leaving for crate::chart::SuvakovPlane<P>
where
    f64: From<P>,
{
    #[inline]
    fn shown(&self) -> u32 {
        0
    }
}

/// The side-ratio plane reads the three separations off the state, not a clamped control.
impl<P: Copy> Leaving for crate::chart::SideRatio<P>
where
    f64: From<P>,
{
    #[inline]
    fn shown(&self) -> u32 {
        0
    }
}

/// The invariant charts read `L_z` and `E` or `K` off the state directly, with no latent control to clamp.
macro_rules! invariant_leaving {
    ($chart:ident) => {
        impl<P: Copy> Leaving for crate::chart::$chart<P> {
            #[inline]
            fn shown(&self) -> u32 {
                0
            }
        }
    };
}

invariant_leaving!(InvariantLE);
invariant_leaving!(InvariantLK);

/// The projection of one encoded state.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Projected<R> {
    /// The chart point `(u, v)`, 0 where a shown axis placed nothing ([`Projected::placed`] false). An annotation axis
    /// reads 0.
    pub point: [R; 2],
    /// Whether every shown axis placed the state. Don't mark an unplaced point with a NaN: the kernel writes no NaN
    /// or infinity literal.
    pub placed: bool,
    /// Whether the state leaves the chart.
    pub leaves: bool,
}

/// One axis's coordinate: its value where it has one, and whether it has.
#[inline]
fn axis<R: LinkReal + IeeeBits>(c: Coord<R>) -> (R, bool) {
    match c {
        Coord::At(t) => (t, !t.non_finite_bits()),
        Coord::Annotation => (R::zero(), true),
        Coord::Unplaced => (R::zero(), false),
    }
}

/// The chart's point for the encoded state `e` and whether the state leaves, at the curve tolerance `tol`.
#[inline]
pub fn project<S, R, C>(chart: &C, e: &Encoded<R>, tol: R) -> Projected<R>
where
    S: Selection,
    R: LinkReal + PayloadReal + From<C::Param>,
    C: Leaving,
{
    let (coords, _) = chart.coords_within::<S, R>(e, tol);
    let (u, u_ok) = axis(coords[0]);
    let (v, v_ok) = axis(coords[1]);
    let placed = u_ok && v_ok;
    let clamped = e.blocks.clamped & chart.shown() != 0;
    Projected {
        point: [
            if placed { u } else { R::zero() },
            if placed { v } else { R::zero() },
        ],
        placed,
        leaves: clamped || !placed,
    }
}
