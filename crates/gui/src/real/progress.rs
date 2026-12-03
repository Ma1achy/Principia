//! The field computed a little at a time, on the calling thread: what a page with no worker threads draws while it
//! stays responsive. The samples are those [`engine::field::Cpu`] marches, each by [`Marcher`], so the finished
//! records are `Cpu`'s bit for bit; only their order is a schedule of passes, coarse first, each on a lattice twice as
//! fine as the one before ([`STRIDES`]). After a pass the picture is every cell at the nearest computed sample of that
//! lattice up and to the left of it, so the first picture comes from 1/64 of the work and the last is the field's.
//! Don't compute a coarser grid and scale it up: its samples are other points than the field's, and the finished
//! picture would not be `Cpu`'s.

use std::time::Duration;

use engine::contract::sim_config::SimConfig;
use engine::field::{Marcher, Outcome, Record, Stored};

use crate::clock::time::Instant;

/// The lattice spacings of the passes, in samples, coarsest first; the last is 1, the whole field.
pub const STRIDES: [usize; 4] = [8, 4, 2, 1];

/// What a frame spends on the field, of the 16.7 ms a 60 Hz page has: the rest is the page's own.
// The plan is unclear here (it names no share); chose 10 ms because the controls stay under a frame of lag.
pub const FRAME_BUDGET: Duration = Duration::from_millis(10);

/// A field being computed.
pub struct Progress {
    marcher: Marcher,
    size: [usize; 2],
    /// Every sample index, in the order the passes compute them.
    schedule: Vec<usize>,
    /// Where in `schedule` each pass ends.
    ends: Vec<usize>,
    done: Vec<Option<(Outcome, Record)>>,
    next: usize,
}

/// A picture of the field after a pass.
pub struct Picture {
    /// The records and outcomes of every cell, at the pass's lattice.
    pub stored: Stored,
    /// Whether this is the field itself: the last pass.
    pub finished: bool,
}

impl Progress {
    /// The march of `sim`'s chart over its window at `size` samples.
    pub fn new(sim: &SimConfig, size: [usize; 2]) -> Result<Self, String> {
        let marcher = Marcher::new(sim, sim.chart.window, size, true)
            .map_err(|e| format!("gui: the field: {e}"))?;
        let [w, h] = size;
        let mut seen = vec![false; w * h];
        let (mut schedule, mut ends) = (Vec::with_capacity(w * h), Vec::new());
        for stride in STRIDES {
            for y in (0..h).step_by(stride) {
                for x in (0..w).step_by(stride) {
                    let i = y * w + x;
                    if !std::mem::replace(&mut seen[i], true) {
                        schedule.push(i);
                    }
                }
            }
            ends.push(schedule.len());
        }
        Ok(Self {
            marcher,
            size,
            schedule,
            ends,
            done: vec![None; w * h],
            next: 0,
        })
    }

    /// Whether every sample is computed.
    pub fn finished(&self) -> bool {
        self.next == self.schedule.len()
    }

    /// How many samples are computed.
    pub fn computed(&self) -> usize {
        self.next
    }

    /// Computes samples until `budget` is spent, at least one, stopping early at the end of a pass: its picture, if
    /// this call finished one.
    pub fn step(&mut self, budget: Duration) -> Result<Option<Picture>, String> {
        let begun = Instant::now();
        while !self.finished() {
            let i = self.schedule[self.next];
            let sample = self
                .marcher
                .sample(i)
                .map_err(|e| format!("gui: the field: {e}"))?;
            self.done[i] = Some(sample);
            self.next += 1;
            if let Some(pass) = self.ends.iter().position(|&e| e == self.next) {
                return self.picture(pass).map(Some);
            }
            if begun.elapsed() >= budget {
                break;
            }
        }
        Ok(None)
    }

    /// The picture after pass `pass`, all of whose samples are computed.
    fn picture(&self, pass: usize) -> Result<Picture, String> {
        let stride = STRIDES[pass];
        let [w, h] = self.size;
        let (mut outcomes, mut records) = (Vec::with_capacity(w * h), Vec::with_capacity(w * h));
        for y in 0..h {
            for x in 0..w {
                let (o, r) = self.done[y / stride * stride * w + x / stride * stride]
                    .expect("a pass's lattice is computed");
                outcomes.push(o);
                records.push(r);
            }
        }
        let stored = self
            .marcher
            .stored(outcomes, records)
            .map_err(|e| format!("gui: the field: {e}"))?;
        Ok(Picture {
            stored,
            finished: pass + 1 == STRIDES.len(),
        })
    }
}
