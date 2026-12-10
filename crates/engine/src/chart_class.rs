//! The samples' chart classification, CPU-side (REQ-COL-102; colour_composition §3, the validity lane's `forbidden`;
//! chart_decoder_contract Part 3; R-26, R-446; TASK-M2-32): whether chart_decoder_contract Part 3 hatches a sample's
//! chart point as forbidden, which the outcome view reads as `ctx.validity.forbidden` and draws with the hatch.
//!
//! **Inside `[0,1]²`** ([`forbidden`](crate::chart_class::forbidden)) the point is forbidden where the chart's
//! `validate` (R-26; inverse_encode_contract § "Chart-aware validation", layers 2 and 3) returns anything but `Valid`,
//! or where `Φ`, chart_reference §5.1's [`Chart::map`](kernel::chart::Chart::map), fails to evaluate: a non-finite
//! component of its output. The axes' primary ranges play no part (R-408's counting, not the hatch), and neither does
//! anything the shared decoder does after `Φ`: its `DEGENERATE` tags and a non-finite decode never set it (R-446). It
//! reads the chart alone, so the payload, its `decode_failed` detail among it, cannot reach it.
//!
//! **Past `[0,1]²`** the axes' extension types act first (chart_decoder_contract Part 3), a bounded axis past its edge
//! hatches the point, and `validate` and `Φ` then read the point the types give: [`hatched_params`] is that
//! classification, [`forbidden`](crate::chart_class::forbidden) classifies no point outside the square and returns
//! `None` there. The primary ranges play no part in the hatch (they decide what the area statistics count,
//! `kernel::chart::extension::classify`): a pixel past a pole is a repeat of a system and draws as one.
//!
//! **The active values** (chart_reference §0.1, "every chart reads the active value"; R-481 G4; REQ-DEC-048's
//! host-side checks): the hatch reads the chart's check at the tunable link parameters `p`
//! ([`forbidden_params`](crate::chart_class::forbidden_params), [`fill_params`](crate::chart_class::fill_params),
//! through [`Chart::validate_params`](kernel::chart::Chart::validate_params)), so a momentum axis is hatched past the
//! active `q_max` and not inside it; [`forbidden`](crate::chart_class::forbidden) and
//! [`fill`](crate::chart_class::fill) are these at `LinkParams::DEFAULT`.

use kernel::chart::{Chart, ChartOut, ValidationResult};
use kernel::generated::links::LinkParams;

use crate::synthetic::Synthetic;

/// Whether `Φ`'s output at a point evaluated: every component finite. Destructured whole, so a component a chart adds to
/// [`ChartOut`] fails to compile here until it is checked.
fn evaluated(out: &ChartOut<f64>) -> bool {
    let ChartOut { z } = out;
    z.z.iter().all(|c| c.is_finite())
}

/// Whether chart_decoder_contract Part 3 hatches `chart`'s point `(u, v)` as forbidden, for `(u, v)` in `[0,1]²`:
/// `validate` rejects it (any result but `Valid`: layer 2, or layer 3 on its decoded state), or `Φ` fails to evaluate
/// there. `None` outside `[0,1]²`, where the extension types decide first (TASK-M8-05).
pub fn forbidden<C: Chart<Param = f64>>(chart: &C, u: f64, v: f64) -> Option<bool> {
    forbidden_params(chart, u, v, &LinkParams::DEFAULT)
}

/// [`forbidden`] at the tunable parameters `p`: the chart's check at the active values ([`Chart::validate_params`]).
pub fn forbidden_params<C: Chart<Param = f64>>(
    chart: &C,
    u: f64,
    v: f64,
    p: &LinkParams<f64>,
) -> Option<bool> {
    let inside = |x: f64| (0.0..=1.0).contains(&x);
    if !(inside(u) && inside(v)) {
        return None;
    }
    let valid = chart.validate_params(u, v, p) == ValidationResult::Valid;
    Some(!valid || !evaluated(&chart.map(u, v)))
}

/// Whether chart_decoder_contract Part 3 hatches the pixel at `at`, inside `[0,1]²` or past it, at the tunable
/// parameters `p`: the domain's end, `validate` rejecting what the types gave, or `Φ` failing to evaluate. A hatched
/// pixel is labelled `decode_failed` and never integrated; inside the square this is [`forbidden_params`].
pub fn hatched_params<C: Chart<Param = f64>>(chart: &C, at: [f64; 2], p: &LinkParams<f64>) -> bool {
    kernel::chart::extension::classify_params(chart, at, p).hatched
}

/// Fills `set`'s chart classification from `chart`: sample `i` at its chart point `at(i)`, inside `[0,1]²`. A point
/// outside the square is refused, naming it: [`fill_extended`] classifies it.
pub fn fill<C: Chart<Param = f64>>(
    set: &mut Synthetic,
    chart: &C,
    at: impl Fn(u32) -> [f64; 2],
) -> Result<(), String> {
    fill_params(set, chart, at, &LinkParams::DEFAULT)
}

/// [`fill`] at the tunable parameters `p`: each sample classified by [`forbidden_params`] at the active values.
pub fn fill_params<C: Chart<Param = f64>>(
    set: &mut Synthetic,
    chart: &C,
    at: impl Fn(u32) -> [f64; 2],
    p: &LinkParams<f64>,
) -> Result<(), String> {
    for i in 0..set.grid().sample_count() {
        let [u, v] = at(i);
        let f = forbidden_params(chart, u, v, p).ok_or_else(|| {
            format!("sample {i}'s chart point ({u}, {v}) is outside [0,1]²: the extension types classify it")
        })?;
        set.set_forbidden(i, f);
    }
    Ok(())
}

/// [`fill`] for a window that reaches past `[0,1]²`: each sample classified by [`hatched_params`], the extension types
/// acting first, at the tunable parameters `p`. Inside the square the field is [`fill_params`]'s.
pub fn fill_extended<C: Chart<Param = f64>>(
    set: &mut Synthetic,
    chart: &C,
    at: impl Fn(u32) -> [f64; 2],
    p: &LinkParams<f64>,
) {
    for i in 0..set.grid().sample_count() {
        set.set_forbidden(i, hatched_params(chart, at(i), p));
    }
}

/// How a window pixel is labelled: a system the field integrates, or the `decode_failed` output of a pixel Part 3
/// hatches, which is never integrated.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Label {
    /// A system: the march decides its outcome.
    Integrate,
    /// Hatched: the outcome `decode_failed` with this `detail`.
    DecodeFailed(crate::field::Outcome),
}

/// The label of the window pixel at `at`, inside `[0,1]²` or past it, at the tunable parameters `p`. Every pixel has
/// one, so none is dropped. A pixel `Φ` fails to evaluate is `NON_FINITE_DECODE_OUTPUT`; any other hatched pixel, the
/// domain's end or a state `validate` rejects, is `INVALID_MASS_CONSTRUCTION`, the detail for a state that is no system.
pub fn label_params<C: Chart<Param = f64>>(chart: &C, at: [f64; 2], p: &LinkParams<f64>) -> Label {
    use kernel::payload::{
        DETAIL_DECODE_FAILED_INVALID_MASS_CONSTRUCTION as NOT_A_SYSTEM,
        DETAIL_DECODE_FAILED_NON_FINITE_DECODE_OUTPUT as NON_FINITE, STATE_DECODE_FAILED,
    };
    let c = kernel::chart::extension::classify_params(chart, at, p);
    if !c.hatched {
        return Label::Integrate;
    }
    let [u, v] = c.folded.at;
    let evaluates_only_phi_failed =
        !c.folded.domain_end && chart.validate_params(u, v, p) == ValidationResult::Valid;
    Label::DecodeFailed(crate::field::Outcome {
        state: STATE_DECODE_FAILED,
        detail: if evaluates_only_phi_failed {
            NON_FINITE
        } else {
            NOT_A_SYSTEM
        },
    })
}
