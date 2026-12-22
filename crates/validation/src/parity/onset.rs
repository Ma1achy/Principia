//! When a scene's f32 trace leaves its f64 one, on the device and on the CPU (parity contract § "Tier S").
//!
//! The trace is the survey's own march read at each landing (`engine::inspector::gpu_trace`), under the default pair. The
//! **onset** is the first landing where the two shapes are further apart than `gpu_trace::PARTED`; a trace that never is
//! has none, and counts as the landing after its last.
//!
//! **The criteria.**
//! - A regular scene has no onset on the device, and its trace is whole: the landings compared, the start among them,
//!   are at most one short of the f64 trace's. This blocks, and needs no other march. Don't drop the second half: a
//!   trace that hands back nothing has no onset either.
//! - A chaotic scene's is reported. The CPU gives three: its f32 march, the same from a start one ulp off, and the same
//!   with bodies 0 and 1 swapped, whose rounding is its own. PASS where the device's lies in their range widened on each
//!   side by its own width, at least a landing: a separation grows exponentially, so an onset's scatter is the rounding's
//!   and has no smaller scale than the CPU's own. Past that, EXPLAINED DIVERGENCE where the device's own one-ulp twin
//!   moves its onset at least as far as the device's lies outside the CPU's range.

use std::fmt;

use engine::inspector::gpu_trace::{
    run_f32, run_f64, OnHost, Pair, Rounds, Start, FAITHFUL, PARTED,
};
use kernel::decode::Ic;

use super::scenes::{sim, widen, Mark, Scene};
use super::Verdict;
use crate::three_arm::Occupant;

/// One scene's onsets, in landings.
#[derive(Clone, Debug, PartialEq)]
pub struct Onset {
    /// The scene's name.
    pub name: String,
    /// Its mark under the default pair.
    pub mark: Mark,
    /// The device's, if it has one.
    pub device: Option<u32>,
    /// The largest distance between its shape and the f64 one's.
    pub chord: f64,
    /// How many of its landings were compared, the start among them.
    pub compared: usize,
    /// The f64 trace's landings.
    pub landings: usize,
    /// What a chaotic scene's is read against.
    pub scatter: Option<Scatter>,
    /// The landing after the last one compared.
    pub end: u32,
}

/// How far rounding alone moves a chaotic scene's onset.
#[derive(Clone, Debug, PartialEq)]
pub struct Scatter {
    /// The device's one-ulp twin's onset.
    pub twin: Option<u32>,
    /// The CPU f32 march's, its one-ulp twin's and the swapped bodies'.
    pub cpu: [Option<u32>; 3],
}

fn swapped(ic: &Ic<f64>) -> Ic<f64> {
    let mut out = *ic;
    out.m.swap(0, 1);
    out.r.swap(0, 1);
    out.p.swap(0, 1);
    out
}

/// Measures `scene`, the device's traces by `rounds` from `given`: the scene's own start, but in a control.
pub fn measure(rounds: &dyn Rounds, scene: &Scene, given: &Ic<f32>) -> Result<Onset, String> {
    let sim = sim(Occupant::Default);
    let never = || false;
    let done = |run: Option<_>| run.ok_or_else(|| "a trace was stopped".to_owned());
    let own = scene.ic64();
    let start = Start::State(own);
    let reference = done(run_f64(&sim, &start, false, &never)?)?;
    let mut end = 0;
    let mut onset = |rounds: &dyn Rounds, start: &Start, twin: bool, f64: &_| {
        let run = done(run_f32(rounds, &sim, start, twin, &never)?)?;
        let pair = Pair::of(&run, f64, FAITHFUL, PARTED);
        end = end.max(pair.chords.last().map_or(0, |(k, _)| *k) + 1);
        Ok::<_, String>(pair)
    };
    let given = Start::State(widen(given));
    let own_pair = onset(rounds, &given, false, &reference)?;
    let scatter = if scene.default == Mark::Chaotic {
        let other = Start::State(swapped(&own));
        let other64 = done(run_f64(&sim, &other, false, &never)?)?;
        Some(Scatter {
            twin: onset(rounds, &given, true, &reference)?.parted_at,
            cpu: [
                onset(&OnHost, &start, false, &reference)?.parted_at,
                onset(&OnHost, &start, true, &reference)?.parted_at,
                onset(&OnHost, &other, false, &other64)?.parted_at,
            ],
        })
    } else {
        None
    };
    Ok(Onset {
        name: scene.name.clone(),
        mark: scene.default,
        device: own_pair.parted_at,
        chord: own_pair.chords.iter().fold(0.0, |a, (_, c)| c.max(a)),
        compared: own_pair.chords.len(),
        landings: reference.landings.len(),
        scatter,
        end,
    })
}

impl Onset {
    /// How it reads.
    pub fn verdict(&self) -> Verdict {
        let Some(scatter) = &self.scatter else {
            let whole = self.compared + 1 >= self.landings;
            return if whole && self.device.is_none() && self.chord <= PARTED {
                Verdict::Pass
            } else {
                Verdict::Unexplained
            };
        };
        let at = |k: Option<u32>| k.unwrap_or(self.end);
        let (device, twin) = (at(self.device), at(scatter.twin));
        let cpu = scatter.cpu.map(at);
        let (lo, hi) = (
            cpu.into_iter().fold(u32::MAX, u32::min),
            cpu.into_iter().fold(0, u32::max),
        );
        let outside = lo.saturating_sub(device).max(device.saturating_sub(hi));
        if outside <= (hi - lo).max(1) {
            Verdict::Pass
        } else if twin.abs_diff(device) >= outside {
            Verdict::Explained
        } else {
            Verdict::Unexplained
        }
    }

    /// Whether it blocks.
    pub fn blocks(&self) -> bool {
        self.mark == Mark::Regular && self.verdict() == Verdict::Unexplained
    }
}

impl fmt::Display for Onset {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let show = |k: &Option<u32>| k.map_or("never".to_owned(), |k| k.to_string());
        write!(
            f,
            "onset of {} ({:?}): {}: device {} of {} landings, {} compared of f64's {}, largest distance {:.1e}",
            self.name,
            self.mark,
            self.verdict(),
            show(&self.device),
            self.end,
            self.compared,
            self.landings,
            self.chord,
        )?;
        if let Some(Scatter { twin, cpu }) = &self.scatter {
            write!(
                f,
                ", its twin {}; CPU {}, its twin {}, swapped {}",
                show(twin),
                show(&cpu[0]),
                show(&cpu[1]),
                show(&cpu[2]),
            )?;
        }
        Ok(())
    }
}
