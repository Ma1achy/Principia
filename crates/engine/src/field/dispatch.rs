//! What advances a field's slots: the one switch between where the physics kernel runs.
//!
//! **Everything above this is shared.** A field's samples are decoded into [`Slot`]s, each a resumable march that
//! takes a given number of counted steps per call and goes on from the step after. A [`Dispatch`] advances a batch of
//! slots by that many steps: [`Lanes`] on the host, a device later. Decode, the records, cancel, progress,
//! supersampling copies and the one-sample trace belong to the field, and none of them names the dispatch.
//!
//! **Uniform work.** A call advances every unsettled slot by the same count, wherever that leaves it, never to the next
//! sync boundary: a lane that has to land on a boundary takes the regularised occupant's landing step and goes on inside
//! its count ([`record::Journey`]), so no lane runs longer than another for where its boundaries fall. A slot the
//! dispatch-time label settles (a decode failure, a start inside `r_coll`) is settled at its first call.

use std::sync::Mutex;

use ledger::constants::DISPATCH_CHUNK_SUBSTEPS;

use super::record::{NoTap, Sampled, Slot};
use super::{Cancel, FieldError, Marcher, Outcome, Record};
use crate::compute::ComputeError;
use kernel::driver::carried::Carried;

/// The substeps one lane may march in one call, the register's `dispatch_chunk_substeps`: what a device that must
/// return before its driver's watchdog takes per call.
pub const CHUNK_SUBSTEPS: u32 = DISPATCH_CHUNK_SUBSTEPS.number() as u32;

/// What a [`Dispatch::advance`] call left of the batch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Poll {
    /// Every slot has ended.
    Done,
    /// Some slot has not: call again.
    More,
    /// The dispatch has work in flight it cannot read back yet (a browser's device): call again next frame. The host's
    /// lanes never return it.
    Pending,
}

/// A call with no steps never advances a march: refused.
pub fn check_work(work: u32) -> Result<(), ComputeError> {
    if work == 0 {
        return Err(ComputeError(
            "a bound of 0 substeps never advances the march".into(),
        ));
    }
    Ok(())
}

struct Cell {
    slot: Slot,
    descriptor: Option<kernel::payload::ICDescriptor>,
}

/// A batch's slots, one per sample and copy, copy-major: `copy·n + i`.
pub struct SlotBuffers {
    cells: Vec<Mutex<Cell>>,
    /// Samples per copy.
    n: usize,
}

impl SlotBuffers {
    /// `len` slots, none begun, of `n` samples per copy.
    pub fn new(len: usize, n: usize) -> Self {
        SlotBuffers {
            cells: (0..len)
                .map(|_| {
                    Mutex::new(Cell {
                        slot: Slot::Unstarted,
                        descriptor: None,
                    })
                })
                .collect(),
            n: n.max(1),
        }
    }

    /// How many slots.
    pub fn len(&self) -> usize {
        self.cells.len()
    }

    /// Whether there is no slot.
    pub fn is_empty(&self) -> bool {
        self.cells.is_empty()
    }

    fn cell(&self, j: usize) -> std::sync::MutexGuard<'_, Cell> {
        self.cells[j].lock().expect("a slot's lock")
    }

    /// Slots `a` and `b` exchanged: for a test that checks a wrong slot is seen.
    pub fn swap(&self, a: usize, b: usize) {
        if a != b {
            let (mut x, mut y) = (self.cell(a.min(b)), self.cell(a.max(b)));
            std::mem::swap(&mut *x, &mut *y);
        }
    }

    /// How many slots have ended.
    pub fn settled(&self) -> usize {
        (0..self.len())
            .filter(|&j| self.cell(j).slot.settled())
            .count()
    }

    /// The sync boundaries slot `j` has completed: the last its record stands on.
    pub fn boundary(&self, j: usize) -> u32 {
        self.cell(j).slot.boundary()
    }

    /// The least boundary over the slots not ended, which every slot in the batch has reached; `None` where every slot
    /// has ended. A picture of a march in progress shows each slot at its own latest boundary, and the readout names
    /// this one.
    pub fn common_boundary(&self) -> Option<u32> {
        (0..self.len())
            .filter_map(|j| {
                let c = self.cell(j);
                (!c.slot.settled()).then(|| c.slot.boundary())
            })
            .min()
    }

    /// Slot `j` set to `slot`, with the descriptor its record stores: a slot begun by the caller, for a batch whose
    /// slots take rows ([`SlotBuffers::want`]).
    pub fn put(&self, j: usize, slot: Slot, descriptor: kernel::payload::ICDescriptor) {
        let mut cell = self.cell(j);
        cell.slot = slot;
        cell.descriptor = Some(descriptor);
    }

    /// Asks slot `j`, begun, for the record on each grid point of `rows` ([`Slot::want`]): the next [`Dispatch::advance`]
    /// marches it to them. Rows may be asked again once taken, further on.
    pub fn want(&self, j: usize, rows: &[u32]) -> Result<(), super::record::ColumnRefused> {
        self.cell(j).slot.want(rows)
    }

    /// Slot `j`'s top raised to `to`'s ([`Slot::raise_top`]).
    pub fn raise_top(
        &self,
        j: usize,
        to: &super::record::Grid,
    ) -> Result<(), super::record::ColumnRefused> {
        self.cell(j).slot.raise_top(to)
    }

    /// The records slot `j` has taken since they were last taken, each with its grid point.
    pub fn take(&self, j: usize) -> Vec<(u32, Outcome, Record)> {
        let mut cell = self.cell(j);
        let ic = cell.descriptor.expect("a slot with rows has been begun");
        cell.slot
            .take()
            .into_iter()
            .map(|(row, s)| {
                let record = Record {
                    sim: s.sim,
                    word: s.word,
                    ic,
                };
                (row, s.outcome, record)
            })
            .collect()
    }

    /// The batch's outcomes and records, slot order; every slot has ended.
    pub fn into_samples(self) -> Vec<(Outcome, Record)> {
        let _ = self.n;
        self.cells
            .into_iter()
            .map(|cell| {
                let Cell { slot, descriptor } = cell.into_inner().expect("a slot's lock");
                let s: Sampled<Carried<f32>> = slot.finish();
                let record = Record {
                    sim: s.sim,
                    word: s.word,
                    ic: descriptor.expect("a slot ended has been begun"),
                };
                (s.outcome, record)
            })
            .collect()
    }
}

/// What a dispatch advances: the field's decode and march values, and the flag a job in flight reads.
pub struct Batch<'a> {
    /// Decodes and begins each slot.
    pub marcher: &'a Marcher,
    /// A job's cancel flag and progress count: checked before each slot is begun or advanced, ticked as each ends.
    pub cancel: Option<&'a Cancel>,
}

/// What advances a batch's slots by a count of steps: the only place the field names where the kernel runs.
pub trait Dispatch: Send + Sync {
    /// Advances every slot of `slots` that has not ended by `substeps` counted steps (at least one), beginning each
    /// first where it has not begun. A cancelled batch leaves the slots it did not reach as they were. The arithmetic
    /// is the same wherever the slots are in their march and however the steps are split between calls.
    fn advance(
        &self,
        batch: &Batch<'_>,
        slots: &SlotBuffers,
        substeps: u32,
    ) -> Result<Poll, FieldError>;
}

/// The host's lanes: the kernel's step on every slot, on a pool's workers or on the calling thread.
#[derive(Clone, Copy, Debug)]
pub struct Lanes<'p> {
    pool: Option<&'p crate::pool::Pool>,
}

impl Lanes<'static> {
    /// Lanes on the calling thread, for a caller with no worker threads (the browser) or already on one.
    pub fn inline() -> Self {
        Lanes { pool: None }
    }
}

impl<'p> Lanes<'p> {
    /// Lanes on the workers of `pool`: a slot's result is its own, so any worker count gives the same bits.
    pub fn on(pool: &'p crate::pool::Pool) -> Self {
        Lanes { pool: Some(pool) }
    }
}

impl Dispatch for Lanes<'_> {
    fn advance(
        &self,
        batch: &Batch<'_>,
        slots: &SlotBuffers,
        substeps: u32,
    ) -> Result<Poll, FieldError> {
        check_work(substeps).map_err(|e| FieldError::Shape(e.0))?;
        let n = slots.n;
        let one = |j: usize| -> Result<(), FieldError> {
            if batch.cancel.is_some_and(Cancel::is_set) {
                return Ok(());
            }
            let mut cell = slots.cell(j);
            if matches!(cell.slot, Slot::Unstarted) {
                let (slot, descriptor) = batch.marcher.begin(j % n, (j / n) as u32)?;
                cell.slot = slot;
                cell.descriptor = Some(descriptor);
            }
            let was = cell.slot.settled();
            if cell.slot.go(substeps, &mut NoTap) && !was {
                if let Some(cancel) = batch.cancel {
                    cancel.tick();
                }
            }
            Ok(())
        };
        match self.pool {
            Some(pool) => {
                pool.map(slots.len(), one)?;
            }
            None => {
                for j in 0..slots.len() {
                    one(j)?;
                }
            }
        }
        Ok(if slots.settled() == slots.len() {
            Poll::Done
        } else {
            Poll::More
        })
    }
}
