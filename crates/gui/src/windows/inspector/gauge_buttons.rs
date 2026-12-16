//! The Inspector's gauge buttons: Reset, Randomise, Burrau-ish, Rotate 15°, Scale × 1.25 and Boost →.
//!
//! Rotate, Scale and Boost are the whole-system handles of the gauge, applied to the IC pane 1 holds
//! ([`PlainIc::rotate`], [`PlainIc::scale`], [`PlainIc::boost`]): the bodies really move, and the canonical
//! representative on pane 2 and the latent point `z` stay exactly where they were, which is what they are there to show.
//! They leave the edit un-stale: nothing is re-integrated for a move the chart cannot see. Reset, Randomise and
//! Burrau-ish replace the IC, so its latent point changes and the engine integrates the new one.
//!
//! Rotate and Scale act about the centre of mass, so the figure turns and grows where it is; Boost adds a share
//! ([`BOOST`]) of the system's own speed `I^{−1/4}` along `+x`, a share that reads the same at any size.

use engine::inspector::ic_edit::PlainIc;

use super::State;
use crate::keyboard::scopes::ScopeId;

/// The gauge buttons, in order, each with whether it acts.
pub const GAUGE_IDS: [(ScopeId, &str, bool); 6] = [
    ("in_reset", "Reset", true),
    ("in_randomise", "Randomise", true),
    ("in_burrau", "Burrau-ish", true),
    ("in_rotate", "Rotate 15°", true),
    ("in_scale", "Scale × 1.25", true),
    ("in_boost", "Boost →", true),
];

/// Rotate's step, in degrees.
pub const ROTATE_DEG: f64 = 15.0;
/// Scale's factor.
pub const SCALE: f64 = 1.25;
/// Boost's step, as a share of the system's own speed ([`PlainIc::speed_unit`]).
pub const BOOST: f64 = 0.25;

/// The button `id`, pressed: acts on `state`'s IC. Returns whether `id` is a gauge button.
pub fn act(id: &str, state: &mut State) -> bool {
    match id {
        "in_reset" => {
            if let Some(home) = state.home {
                state.ic = Some(home);
                state.edit.stale = true;
            }
        }
        "in_randomise" => {
            if state.ic.is_some() {
                state.ic = Some(PlainIc::random(&mut state.rng));
                state.edit.stale = true;
            }
        }
        "in_burrau" => {
            if state.ic.is_some() {
                state.ic = Some(PlainIc::burrau());
                state.edit.stale = true;
            }
        }
        "in_rotate" | "in_scale" | "in_boost" => {
            if let Some(ic) = &mut state.ic {
                let centre = ic.centre();
                match id {
                    "in_rotate" => {
                        let from = *ic;
                        ic.rotate(ROTATE_DEG.to_radians(), centre);
                        // Where `ρ̃ = 0` or is rounding alone, the constructor's held frame is the IC's only direction
                        // of `ρ`: it turns too.
                        state
                            .constructor
                            .frame
                            .turn(ROTATE_DEG.to_radians(), &from, ic);
                    }
                    "in_scale" => {
                        let from = *ic;
                        ic.scale(SCALE, centre);
                        // A scale about the centre keeps `ρ`'s direction: the held frame is carried, not read
                        // back from positions that may be rounding alone.
                        state.constructor.frame.carry(&from, ic);
                    }
                    _ => {
                        let step = BOOST * ic.speed_unit();
                        ic.boost([step, 0.0]);
                    }
                }
            }
        }
        _ => return false,
    }
    true
}
