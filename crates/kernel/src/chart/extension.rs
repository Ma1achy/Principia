//! Past the chart's `[0,1]²`: the axes' extension types acting before `Φ`, and the classification of a visible pixel
//! (chart_decoder_contract Part 3, "Past the unit square" and "Area statistics past `[0,1]²`"; CPU-side f64).
//!
//! [`fold`] is step 0: an affine axis passes its coordinate through, a periodic one wraps it, a pole-crossing one
//! reflects it over the pole and shifts its periodic partner by half a period; a bounded axis past its edge is the
//! domain's end. [`classify`] then runs the contract's order on what the types give: the domain's end, a repeat
//! outside a primary range (not counted), `validate` (layers 2 and 3) before `Φ`, a failed `Φ` the domain's end.
//! It reads the chart, never the payload's `decode_failed` detail, which cannot tell the two hatches apart.
//!
//! The hatch ([`Classified::hatched`]) and the count differ on purpose: a repeat that fails `validate` is hatched and
//! not counted, and the hatch ignores the primary ranges, so a pixel past a pole draws as the system it repeats.
//! A pixel inside `[0,1]²` comes back with its input bits. A tilt's hidden offsets are not folded here: a repeat
//! on a tilted view is the edge kinds' (`engine::edge`), which decide it on the stored angles.

pub use super::energy::primary_range;
use super::energy::{count, Count, ExtensionType, Sides};
use super::{Chart, ValidationResult};
use crate::generated::links::LinkParams;

/// A pixel after the types acted (step 0).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Folded {
    /// The chart point `Φ` and `validate` read.
    pub at: [f64; 2],
    /// A bounded axis past its edge, or a coordinate that is not a number: the domain's end.
    pub domain_end: bool,
    /// A periodic or pole-crossing axis past its edge: the pixel repeats a point of the primary range.
    pub repeat: bool,
}

/// The side of `x` past `[0, 1]`, `None` inside.
fn past(s: Sides, x: f64) -> Option<ExtensionType> {
    if x < 0.0 {
        Some(s.below)
    } else if x > 1.0 {
        Some(s.above)
    } else {
        None
    }
}

/// Step 0 at `at`, `[s, t]`, under `types`.
///
/// A pole-crossing axis has period 2 (pole to pole and back): `k = |⌊x⌋|` poles are crossed, the point reflects to
/// `x − 2⌊x/2⌋` (or `2 − ` that above 1), and the periodic partner moves by `k` half periods. Wrapping the partner
/// comes last, so the shift lands in `[0, 1]`. Don't wrap with `x − ⌊x⌋` on a pole axis: that repeats the far side of
/// the pole instead of crossing it.
pub fn fold(types: [Sides; 2], at: [f64; 2]) -> Folded {
    let mut out = Folded {
        at,
        domain_end: false,
        repeat: false,
    };
    let mut shift = [0.0f64; 2];
    for axis in 0..2 {
        let x = at[axis];
        if !x.is_finite() {
            out.domain_end = true;
            continue;
        }
        match past(types[axis], x) {
            None | Some(ExtensionType::Affine) => {}
            Some(ExtensionType::Bounded) => out.domain_end = true,
            Some(ExtensionType::Periodic) => {
                out.repeat = true;
                out.at[axis] = x - x.floor();
            }
            Some(ExtensionType::PoleCrossing) => {
                out.repeat = true;
                let y = x - 2.0 * (x / 2.0).floor();
                out.at[axis] = if y > 1.0 { 2.0 - y } else { y };
                if types[1 - axis].below == ExtensionType::Periodic {
                    shift[1 - axis] += 0.5 * x.floor().abs();
                }
            }
        }
    }
    for (axis, shift) in shift.into_iter().enumerate() {
        if shift != 0.0 && !out.domain_end {
            let y = out.at[axis] + shift;
            out.at[axis] = if (0.0..=1.0).contains(&y) {
                y
            } else {
                y - y.floor()
            };
        }
    }
    out
}

/// One visible pixel classified.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Classified {
    /// What the types gave: the point decoded.
    pub folded: Folded,
    /// How the pixel counts in the area statistics.
    pub count: Count,
    /// Whether Part 3 hatches the pixel as not a system: the domain's end, `validate` rejecting, or `Φ` failing to
    /// evaluate. It is decided from the chart alone and ignores the primary ranges. Such a pixel is labelled
    /// `decode_failed`, never integrated, and drawn as the canvas background outside the debug views.
    pub hatched: bool,
}

/// [`classify_params`] at the default link parameters.
pub fn classify<C: Chart<Param = f64>>(chart: &C, at: [f64; 2]) -> Classified {
    classify_params(chart, at, &LinkParams::DEFAULT)
}

/// The pixel `at`, `[s, t]`, of `chart` at the active link parameters `p`.
///
/// Layer 1 (the hypercube bounds) is the encode path's and never applied here. `validate` runs before `Φ`: a pixel
/// where both reject is forbidden, one where only `Φ` fails the domain's end. `validate` folds layers 2 and 3 into one
/// answer, so a layer-3 failure after `Φ` is forbidden here as well.
pub fn classify_params<C: Chart<Param = f64>>(
    chart: &C,
    at: [f64; 2],
    p: &LinkParams<f64>,
) -> Classified {
    let types = chart.axis_extension();
    let folded = fold(types, at);
    if folded.domain_end {
        return Classified {
            folded,
            count: Count::DomainEnd,
            hatched: true,
        };
    }
    let [u, v] = folded.at;
    let valid = chart.validate_params(u, v, p) == ValidationResult::Valid;
    let evaluates = valid && chart.phi_finite(u, v);
    let counted = count(types, at, valid);
    Classified {
        folded,
        count: if counted == Count::System && !evaluates {
            Count::DomainEnd
        } else {
            counted
        },
        hatched: !evaluates,
    }
}
