//! Playback's step (scheduler contract Part 7, "Transport controls"): one frame of play moves the playhead by whole
//! landings of the sim key's `Δ_sync` grid, waits for the figure at the barrier, and loops.
//!
//! The transport's settings live in `ViewUI`, which the engine never reads: the GUI's clock hands them in as
//! [`Settings`] and sends the [`Step`] back as a playhead `SetField` marked "no history". Nothing here holds a state of
//! a simulation, so pause is taking no step, and restart is the playhead at 0: every quad asked for there is keyed at
//! landing 0 and is the decode itself.

use kernel::driver::terminal::finished;

use crate::contract::sim_config::Horizon;
use crate::field::Record;
use crate::time_coordinate::{index_at_or_before, TimeRefused};

/// The playhead's time `landings` landings on from `t`: `t` is read at the latest landing at or before it, as the
/// figure draws it, and the result is a whole landing `k·Δ_sync`, or the horizon `T` once the grid passes it. On a grid
/// the time coordinate refuses, `t` unmoved.
///
/// Don't add `landings·Δ_sync` to `t`: from a time scrubbed between landings every later frame would stand between
/// them, and the sum drifts off a grid whose `Δ_sync` has no exact float.
pub fn advance(horizon: &Horizon, t: f64, landings: u32) -> f64 {
    let k = match index_at_or_before(horizon.delta_sync, t) {
        Ok(k) => k,
        Err(TimeRefused::BeforeStart { .. }) => 0,
        Err(_) => return t,
    };
    let next = k.saturating_add(u64::from(landings)) as f64 * horizon.delta_sync;
    next.min(horizon.t)
}

/// Whether a sample drawn short of the horizon has latched: no later landing changes it. The kernel's own test, asked
/// under a horizon no landing reaches: a landing's records are those of a march that ends there, so a sample still
/// going reads `bounded` in them. An escape is final only under the stop option; without it the label is live.
pub fn latched(record: &Record, stop_on_escape: bool) -> bool {
    let s = &record.sim;
    finished(s.packed_a, s.times, s.budget_bits, u32::MAX, stop_on_escape)
}

/// What the clock reads of the transport.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    /// Landings per frame. Below 1 the playhead rests on each landing for several frames.
    pub speed: f64,
    /// Whether the end starts again from 0.
    pub looping: bool,
}

/// Where the figure stands at the frame's start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Figure {
    /// The live set is at the playhead's landing and drawn there: the barrier is passed.
    pub at_playhead: bool,
    /// Every visible sample has latched.
    pub latched: bool,
}

/// What one frame of play does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Step {
    /// The playhead stays.
    Hold,
    /// The playhead moves to this time: a whole landing, or the horizon.
    To(f64),
    /// The loop starts again: the playhead at 0.
    Restart,
}

/// Playback between frames: the part of a landing the frames so far are owed.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Playback {
    owed: f64,
}

impl Playback {
    /// One frame of play from the playhead `t`. The figure not yet at the playhead holds it there: don't let the
    /// playhead run on by the clock alone, or a march slower than the clock is asked for landings it never draws. The
    /// end, for the loop, is the horizon or every visible sample latched.
    ///
    /// The plan is unclear here; chose to play on to the horizon when every sample has latched and the loop is off,
    /// because the contract gives the latch to the loop alone.
    pub fn frame(&mut self, horizon: &Horizon, t: f64, settings: Settings, figure: Figure) -> Step {
        if !figure.at_playhead {
            return Step::Hold;
        }
        if settings.looping && (t >= horizon.t || (figure.latched && t > 0.0)) {
            self.owed = 0.0;
            return Step::Restart;
        }
        if t >= horizon.t || !settings.speed.is_finite() || settings.speed <= 0.0 {
            return Step::Hold;
        }
        self.owed += settings.speed;
        let whole = self.owed.floor();
        self.owed -= whole;
        if whole < 1.0 {
            return Step::Hold;
        }
        Step::To(advance(horizon, t, whole as u32))
    }
}
