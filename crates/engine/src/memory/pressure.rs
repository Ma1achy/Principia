//! Memory pressure as three states, a value the planner reads (dd_telemetry_and_tiers §6.2). Pressure is continuous, not
//! an error: the app is comfortable and grows, pressured and holds what it has, or reclaiming and evicts. The state is
//! re-evaluated from the used bytes and the cap every frame, so a budget that drops mid-session moves it.

use ledger::constants::{PRESSURE_HYSTERESIS, PRESSURE_ONSET};

/// How full the hard cap is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Pressure {
    /// Below the onset: the tree may grow.
    #[default]
    Comfortable,
    /// At or past the onset: stop growing, keep serving, report cap-bound.
    Pressured,
    /// At or past the cap: evict.
    Reclaiming,
}

/// What the planner reads each frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reading {
    /// The state.
    pub state: Pressure,
    /// The bytes in use.
    pub used: u64,
    /// The hard cap.
    pub cap: u64,
    /// The bytes to evict to leave reclaiming; 0 in the other states.
    pub over: u64,
}

impl Reading {
    /// Whether the tree may grow.
    pub fn grow_allowed(&self) -> bool {
        self.state == Pressure::Comfortable
    }

    /// Whether the cap, not the time budget or the convergence target, is what bounds the work.
    pub fn cap_bound(&self) -> bool {
        self.state != Pressure::Comfortable
    }
}

/// The state machine: a state is left only once use is the hysteresis below its threshold.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Governor {
    state: Pressure,
}

impl Governor {
    /// Re-evaluates the state for `used` bytes against `cap`.
    pub fn observe(&mut self, used: u64, cap: u64) -> Reading {
        let at = |fraction: f64| (cap as f64 * fraction) as u64;
        let (onset, hysteresis) = (
            at(PRESSURE_ONSET.number()),
            at(PRESSURE_HYSTERESIS.number()),
        );
        let (reclaim_exit, onset_exit) = (
            cap.saturating_sub(hysteresis),
            onset.saturating_sub(hysteresis),
        );
        self.state = match self.state {
            _ if used >= cap => Pressure::Reclaiming,
            Pressure::Reclaiming if used >= reclaim_exit => Pressure::Reclaiming,
            Pressure::Comfortable if used < onset => Pressure::Comfortable,
            Pressure::Pressured | Pressure::Reclaiming if used < onset_exit => {
                Pressure::Comfortable
            }
            _ => Pressure::Pressured,
        };
        Reading {
            state: self.state,
            used,
            cap,
            over: if self.state == Pressure::Reclaiming {
                used.saturating_sub(reclaim_exit) + 1
            } else {
                0
            },
        }
    }
}

/// One resident piece of the cache.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Entry {
    /// Its bytes.
    pub bytes: u64,
    /// What it costs to lose, per byte: eviction takes the lowest first.
    pub resistance: f64,
    /// Whether the picture on screen stands on it.
    pub pinned: bool,
}

/// Evicts the lowest resistance first until `over` bytes are freed or nothing unpinned is left; returns the bytes freed.
/// Don't evict a pinned entry to reach the target: the frame would blank, and a cap too low to hold the picture is
/// reported as cap-bound instead.
pub fn reclaim(entries: &mut Vec<Entry>, over: u64) -> u64 {
    let mut freed = 0;
    while freed < over {
        let victim = entries
            .iter()
            .enumerate()
            .filter(|(_, e)| !e.pinned)
            .min_by(|a, b| a.1.resistance.total_cmp(&b.1.resistance))
            .map(|(i, _)| i);
        let Some(i) = victim else { break };
        freed += entries.swap_remove(i).bytes;
    }
    freed
}
