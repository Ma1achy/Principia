//! The hidden coordinates of a chart (chart_decoder_contract Part 4): the controls its axes do not write, how a chart
//! decodes with an offset added to them, and the check at a shifted point.
//!
//! On the charts that hold their blocks by latent controls a hidden coordinate is a latent control of a block the axes
//! do not write, or on a mixed-axis chart a control its axes leave frozen, named by its index in the decoder's block
//! layout (`0..8`). Its offset is added to that control, the link's pre-image, never to the physical value, so a mass
//! offset keeps every pixel's masses positive and summing to 1. A chart whose hidden coordinate is a physical value (the
//! construction charts, [`super::construction`]) names it with an index of its own past the controls and adds the offset
//! to that value in its own [`Tiltable::decode_shifted`]. A cell whose shifted physical value leaves no system is refused
//! ([`Tiltable::refusal`]). What is said of a pixel's decode is said at that decode's precision: a refusal at f64 and at
//! the chart's own ([`Tiltable::refusal_own`]).
//!
//! Slicing sets a hidden coordinate's value at the slice centre ([`Hidden::sliced`]). The chart path (`engine::path`)
//! places pixels and chooses the offsets; this module is only what a chart answers.

use spirv_std::num_traits::Float;

use super::{Chart, Constraint, ValidationResult};
use crate::decode::Decoded;
use crate::generated::links::{LinkParams, LinkReal, Selection};
use crate::payload::PayloadReal;

/// The hidden offsets of one pixel: `dx` added to the hidden coordinate `x`, and with two targets `dy` to `y`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shift<R> {
    /// `τ₁`'s target.
    pub x: u32,
    /// Its offset, in its own units.
    pub dx: R,
    /// `τ₂`'s target.
    pub y: u32,
    /// Its offset, added only with two targets.
    pub dy: R,
    /// Whether `y` is a second target.
    pub two: bool,
}

/// `x` at the float `F`, rounded, `±∞` past its range, NaN kept: a cast between floats takes every value.
#[inline]
pub(super) fn narrow<R: Float, F: Float>(x: R) -> F {
    <F as spirv_std::num_traits::NumCast>::from(x).unwrap_or(F::nan())
}

impl<R: Float> Shift<R> {
    /// The same offsets at the float `F`, rounded, as a chart's own precision reads them; `±∞` past `F`'s range.
    #[inline]
    pub(super) fn at_precision<F: Float>(&self) -> Shift<F> {
        Shift {
            x: self.x,
            dx: narrow(self.dx),
            y: self.y,
            dy: narrow(self.dy),
            two: self.two,
        }
    }

    /// No offset: its targets name no coordinate (`u32::MAX`), so [`shift_controls`] and a chart's own physical
    /// coordinates take it with no arithmetic.
    #[inline]
    pub fn none() -> Self {
        Shift {
            x: u32::MAX,
            dx: R::zero(),
            y: u32::MAX,
            dy: R::zero(),
            two: false,
        }
    }
}

/// One hidden coordinate's value `z`, index `k`, with `shift`'s offsets added where it is a target.
#[inline]
pub(super) fn shifted<R: Float>(z: R, k: u32, shift: &Shift<R>) -> R {
    let z = if shift.x == k { z + shift.dx } else { z };
    if shift.two && shift.y == k {
        z + shift.dy
    } else {
        z
    }
}

/// The latent controls `z` with `shift`'s offsets added to its targets, each read by a literal index
/// (gpu_determinism_note rule 5); an index past the controls changes none.
#[inline]
pub fn shift_controls<R: Float>(z: [R; 8], shift: &Shift<R>) -> [R; 8] {
    [
        shifted(z[0], 0, shift),
        shifted(z[1], 1, shift),
        shifted(z[2], 2, shift),
        shifted(z[3], 3, shift),
        shifted(z[4], 4, shift),
        shifted(z[5], 5, shift),
        shifted(z[6], 6, shift),
        shifted(z[7], 7, shift),
    ]
}

/// A chart's hidden coordinates and its slice (the module's note).
pub trait Hidden: Chart + Sized {
    /// Whether the index `k` names one of the chart's hidden coordinates.
    fn hidden(&self, k: u32) -> bool;

    /// The chart with the hidden coordinate `k` set to `value` at the slice centre, nothing else changed; `None` where
    /// `k` is not hidden.
    fn sliced(&self, k: u32, value: Self::Param) -> Option<Self>;
}

/// A chart the tilt path runs on: its decode at its own parameters with the hidden offsets added (the module's note).
pub trait Tiltable: Hidden {
    /// `D ∘ Φ` at `(u, v)` with `shift` added to the hidden coordinates at the slice centre, at the tunable parameters
    /// `p`; at a zero shift the chart's own decode.
    fn decode_shifted<S, R>(&self, u: R, v: R, shift: &Shift<R>, p: &LinkParams<R>) -> Decoded<R>
    where
        S: Selection,
        R: LinkReal + PayloadReal + From<Self::Param>;

    /// The check at the chart point `(a, b)` with `shift` added to the hidden coordinates at the slice centre, at the
    /// tunable parameters `p`: by default the chart's own at `(a, b)`, where the axes' types act, every value of a
    /// latent control being a system; a chart whose hidden coordinate is a physical value adds [`Tiltable::refusal`],
    /// and a chart whose feasibility reads the pixel's own decode, a linear energy axis (`super::energy::Mapped`),
    /// overrides it.
    fn validate_shifted(
        &self,
        a: f64,
        b: f64,
        _shift: &Shift<f64>,
        p: &LinkParams<f64>,
    ) -> ValidationResult {
        self.validate_params(a, b, p)
    }

    /// The constraint the cell at `(a, b)` fails with `shift` added, a cell its tilted physical value leaves no system
    /// (`K < L_z²/2I` on the Burrau charts), refused, its area weight 0; none on a latent control.
    fn refusal(&self, _a: f64, _b: f64, _shift: &Shift<f64>) -> Option<Constraint> {
        None
    }

    /// What the chart's layer 2 and [`Tiltable::refusal`] find at the chart's own precision, `(a, b)` and `shift` that
    /// precision's placement of the pixel, read there, the rounding inside the chart's own map included: the chart path places
    /// it there, since the f64 placement narrowed misses the rounding inside it, and adds the chart's check on the
    /// placed values and layer 3 on the decode at that precision. None on a chart with no physical hidden coordinate,
    /// whose layer 2 only the check on the placed values reads.
    fn refusal_own(
        &self,
        _a: Self::Param,
        _b: Self::Param,
        _shift: &Shift<Self::Param>,
    ) -> Option<Constraint> {
        None
    }

    /// Whether `shift` takes a held energy's warp coordinate below `t = 0`, so that it is clamped at its floor,
    /// read at `R`, the decode's own precision, so that it answers as [`Tiltable::decode_shifted`] clamps; false on every
    /// chart but a warped held `K`.
    fn held_at_floor<R>(&self, _shift: &Shift<R>) -> bool
    where
        R: LinkReal + PayloadReal + From<Self::Param>,
    {
        false
    }
}
