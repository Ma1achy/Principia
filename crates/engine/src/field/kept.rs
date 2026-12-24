//! A quad's march kept between landings: the playhead plays forward one landing a frame, and a march that went on from
//! the last landing costs one landing's work where a march from `t = 0` costs every landing before it.
//!
//! **What a landing's records are.** The records a kept march gives at landing `k` are those of a march whose horizon is
//! `k` ([`super::FieldBackend::stored_at`]), bit for bit: the samples still undecided there read `bounded`, and the read
//! side's values are the topped grid's. A kept march only goes forward; a landing before the furthest asked for is a
//! new march from 0 ([`Kept::stands`]), and a scrub back is drawn from the snapshots the cache holds.
//!
//! **The CPU's** ([`CpuKept`]): every sample a [`Slot`](super::record::Slot) in column mode, asked for the one row of the
//! landing, so each stops there and stores what a march topped there stores ([`super::record::Slot::want`]), then goes
//! on from where it stands. The GPU's is a survey kept on the device (`crate::quadtree::gpu`).
//!
//! **On one thread** ([`Kept::step`]) a landing is marched a few whole texels a call, so a page keeps its frames. A
//! landing dropped part way is a cancelled one: every texel stands on the landing before or on this one, and the rows
//! taken for it are dropped. A texel already on it, asked again, re-reads the same record where its march stopped.

use super::dispatch::{advance_slot, Batch, Dispatch, Lanes, Poll, SlotBuffers};
use super::{shared_pool, Cancel, FieldError, Marcher, Outcome, Record, Stored};
use crate::checkerboard::Checker;
use crate::contract::sim_config::SimConfig;

/// What one [`Kept::step`] did.
#[derive(Clone, Debug)]
pub struct Step {
    /// The work it spent: a texel is one, and one more for each landing it marched.
    pub work: u64,
    /// The quad's records, once every texel stands on its landing.
    pub stored: Option<Stored>,
}

/// A quad's march kept between landings ([the module](self)).
pub trait Kept: Send {
    /// The furthest landing asked for, `None` before the first: a landing before it is another march.
    fn stands(&self) -> Option<u32>;

    /// The horizon's own landing, the march's top.
    fn top(&self) -> u32;

    /// The march on to `landing`, at most [`Kept::top`] (`None` the horizon's own, as
    /// [`super::FieldBackend::stored_at`] reads it), and the quad's records there; `None` where `cancel` was set first,
    /// the march left where it got to. Refused before [`Kept::stands`].
    fn to(&mut self, landing: Option<u32>, cancel: &Cancel) -> Result<Option<Stored>, FieldError> {
        self.to_checkered(landing, None, cancel)
    }

    /// [`Kept::to`] with `checker` (`crate::checkerboard`): each texel ends on the landing on its phase and on the
    /// landing before off it, a texel short of that marching there and one at it held, its record the one it stands on
    /// and its march state where it is. `None` marches every texel. The horizon's own landing and landing 0 are never
    /// checkered.
    fn to_checkered(
        &mut self,
        landing: Option<u32>,
        checker: Option<Checker>,
        cancel: &Cancel,
    ) -> Result<Option<Stored>, FieldError>;

    /// [`Kept::to_checkered`] on the calling thread, a share a call: at least one texel, then more until `work` is
    /// spent, a texel's march never split. Called again with the same landing and checker, it goes on until it gives the
    /// records; called with another, it begins that one, the last left as a cancel leaves it. `cancel` counts the texels;
    /// where it is set, nothing marches and the landing part done is dropped.
    ///
    /// Under a counter (`super::interval_steps`) a landing jumped to takes a call more: the one before it is its own.
    ///
    /// The whole landing by default, whatever `work`: a march on a device has no texel to stop at.
    // The plan is unclear here; chose to leave a device's march whole because the browser has no GPU quad source, and
    // one needs a readback spread over frames (`dispatch::Poll::Pending`), which is not built.
    fn step(
        &mut self,
        landing: Option<u32>,
        checker: Option<Checker>,
        _work: u64,
        cancel: &Cancel,
    ) -> Result<Step, FieldError> {
        let from = self.stands().unwrap_or(0);
        let to = landing.unwrap_or(self.top());
        let stored = self.to_checkered(landing, checker, cancel)?;
        if stored.is_none() && !cancel.is_set() {
            return Err(stopped());
        }
        let work = self.marched() as u64 * (1 + u64::from(to.saturating_sub(from)));
        Ok(Step { work, stored })
    }

    /// The landing each texel stands on after the last landing that was reached, row by row; empty before the first.
    fn texels(&self) -> &[u32];

    /// The texels the last landing reached marched (not held).
    fn marched(&self) -> usize;

    /// The bytes the march holds between landings, on the host and on a device.
    fn bytes(&self) -> usize;

    /// Whether the quad lies wholly outside its chart's domain and nothing marches (`crate::quadtree::domain`).
    fn outside(&self) -> bool {
        false
    }
}

/// A march that stopped with nothing asking it to.
pub(crate) fn stopped() -> FieldError {
    FieldError::Shape("the march stopped before its quad was done".into())
}

/// Refuses `landing` behind `stands` or past `top`.
pub(crate) fn check_landing(stands: Option<u32>, top: u32, landing: u32) -> Result<(), FieldError> {
    if landing > top {
        return Err(FieldError::Shape(format!(
            "landing {landing} · past the horizon's {top}"
        )));
    }
    if let Some(at) = stands.filter(|&at| landing < at) {
        return Err(FieldError::Shape(format!(
            "landing {landing} · behind the kept march's {at}"
        )));
    }
    Ok(())
}

/// A fault a test's control puts in a kept march.
#[cfg(feature = "controls")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    /// Before every landing but the first, each sample's carried regularised state is dropped: the march goes on from
    /// its stored record alone.
    ForgetCarried,
    /// A checkered landing stashes a copy of the held texels' records beside the march: an allocation the mask adds.
    StashHeld,
    /// A landing dropped part way leaves the rows its texels took.
    LeaveRows,
    /// Each share ends one texel past the last it marched.
    SkipAtShare,
}

/// A landing being marched a share at a time.
struct Aim {
    landing: u32,
    checker: Option<Checker>,
    /// The first texel not yet on its landing.
    next: usize,
    marched: usize,
}

/// The landing texel `j` is to stand on for `landing` under `checker`.
fn target(landing: u32, checker: Option<Checker>, j: usize) -> u32 {
    match checker {
        Some(c) if !c.marches(j) => landing - 1,
        _ => landing,
    }
}

/// The CPU's kept march ([the module](self)).
pub struct CpuKept {
    sim: SimConfig,
    marcher: Marcher,
    slots: SlotBuffers,
    stands: Option<u32>,
    /// The landing each texel's march stands on, `None` before its first row, read from the rows as they are taken
    /// ([`CpuKept::row`]); kept through a cancel, so a texel a cancelled landing reached is known to stand there. Only
    /// the landing: a held texel's record is its slot's own, asked for again at the landing it stands on, which re-reads
    /// the march where it stopped and steps nothing. Don't keep a copy of the records here: it is a quarter again of the
    /// march's resident bytes.
    at: Vec<Option<u32>>,
    /// [`Kept::texels`]: `at`'s landings after the last landing reached.
    texels: Vec<u32>,
    marched: usize,
    /// The landing [`Kept::step`] is part way through.
    aim: Option<Aim>,
    #[cfg(feature = "controls")]
    fault: Option<Fault>,
    #[cfg(feature = "controls")]
    stash: Vec<(Outcome, Record)>,
}

impl CpuKept {
    /// Copy `copy` of `sim`'s quad of `size` samples, none begun: each texel is decoded by the first landing that asks
    /// it. Don't decode them here: on a page's one thread a whole quad's decode is a stall of its own.
    pub fn new(sim: &SimConfig, size: [usize; 2], copy: u32) -> Result<Self, FieldError> {
        // The march's top is the horizon's: a row below it is what a march topped there stores.
        let marcher = Marcher::new(sim, size, true)?.at_copy(copy);
        let n = marcher.len();
        let slots = SlotBuffers::new(n, n);
        Ok(Self {
            sim: sim.clone(),
            marcher,
            slots,
            stands: None,
            at: vec![None; n],
            texels: Vec::new(),
            marched: 0,
            aim: None,
            #[cfg(feature = "controls")]
            fault: None,
            #[cfg(feature = "controls")]
            stash: Vec::new(),
        })
    }

    /// [`CpuKept::new`] with `fault` in it: a control's.
    #[cfg(feature = "controls")]
    pub fn faulty(
        sim: &SimConfig,
        size: [usize; 2],
        copy: u32,
        fault: Fault,
    ) -> Result<Self, FieldError> {
        Ok(Self {
            fault: Some(fault),
            ..Self::new(sim, size, copy)?
        })
    }
}

impl CpuKept {
    /// The bytes a control's stash holds.
    fn stashed(&self) -> usize {
        #[cfg(feature = "controls")]
        return self.stash.capacity() * size_of::<(Outcome, Record)>();
        #[cfg(not(feature = "controls"))]
        0
    }

    /// Takes `landing` as the one marched to: the checker it is marched under and the landing itself, the horizon's own
    /// where it is `None`. The horizon is never checkered: the run's last frame is whole.
    fn begin(
        &mut self,
        landing: Option<u32>,
        checker: Option<Checker>,
    ) -> Result<(u32, Option<Checker>), FieldError> {
        let (landing, checker) = self.aimed(landing, checker);
        check_landing(self.stands, self.top(), landing)?;
        self.drop_part();
        #[cfg(feature = "controls")]
        if self.fault == Some(Fault::ForgetCarried) && self.stands.is_some() {
            for j in 0..self.slots.len() {
                self.slots.forget_carried(j);
            }
        }
        self.stands = Some(landing);
        self.texels.clear();
        Ok((landing, checker))
    }

    /// The horizon's grid is the one topped at its own landing: `None` reads as the top, never checkered.
    fn aimed(&self, landing: Option<u32>, checker: Option<Checker>) -> (u32, Option<Checker>) {
        let checker = checker.filter(|_| landing.is_some_and(|k| k > 0));
        (landing.unwrap_or(self.top()), checker)
    }

    /// Texel `j` begun where it is not and asked for the row it is to stand on, `t` or, where it is held, the row it
    /// stands on; whether it marches.
    fn ask(&self, j: usize, t: u32) -> Result<(u32, bool), FieldError> {
        if !self.slots.begun(j) {
            let (slot, descriptor) = self.marcher.begin(j, 0)?;
            self.slots.put(j, slot, descriptor);
        }
        let (row, marches) = match self.at[j] {
            Some(k) if k >= t => (k, false),
            _ => (t, true),
        };
        self.slots
            .want(j, &[row])
            .map_err(|e| FieldError::Shape(format!("landing {row} refused: {e:?}")))?;
        Ok((row, marches))
    }

    /// The row texel `j` took, none left to take again: where the texel stands now, its landing reached or not.
    fn row(&mut self, j: usize) -> Option<(u32, Outcome, Record)> {
        if !self.slots.begun(j) {
            return None;
        }
        let row = self.slots.take(j).pop()?;
        self.at[j] = Some(row.0);
        Some(row)
    }

    /// Every texel's [`CpuKept::row`].
    fn rows(&mut self) -> Vec<Option<(u32, Outcome, Record)>> {
        (0..self.slots.len()).map(|j| self.row(j)).collect()
    }

    /// Drops the landing [`CpuKept::step`] is part way through, and the rows taken for it. Don't keep them for a job
    /// that asks the landing again: a march cut often would hold every one, and [`Kept::bytes`] does not count them.
    fn drop_part(&mut self) {
        if self.aim.take().is_none() {
            return;
        }
        #[cfg(feature = "controls")]
        if self.fault == Some(Fault::LeaveRows) {
            return;
        }
        for j in 0..self.slots.len() {
            self.row(j);
        }
    }

    /// The records of `rows`, every texel on its landing, `marched` of them marched there.
    fn landed(
        &mut self,
        rows: Vec<Option<(u32, Outcome, Record)>>,
        landing: u32,
        checker: Option<Checker>,
        marched: usize,
    ) -> Result<Stored, FieldError> {
        let mut outcomes = Vec::with_capacity(rows.len());
        let mut records = Vec::with_capacity(rows.len());
        for (j, row) in rows.into_iter().enumerate() {
            let (row, outcome, record) =
                row.ok_or_else(|| FieldError::Shape(format!("sample {j} took no row")))?;
            let t = target(landing, checker, j);
            if row < t || row > landing {
                return Err(FieldError::Shape(format!(
                    "sample {j} stands on landing {row}, not {t}"
                )));
            }
            outcomes.push(outcome);
            records.push(record);
            self.texels.push(row);
        }
        #[cfg(feature = "controls")]
        if self.fault == Some(Fault::StashHeld) && checker.is_some() {
            self.stash = (0..self.slots.len())
                .filter(|&j| self.texels[j] < landing)
                .map(|j| (outcomes[j], records[j]))
                .collect();
        }
        self.marched = marched;
        let stored = self.marcher.stored_on(landing, outcomes, records)?;
        super::check_steps(&self.sim, &stored.read)?;
        Ok(stored)
    }
}

impl Kept for CpuKept {
    fn stands(&self) -> Option<u32> {
        self.stands
    }

    fn top(&self) -> u32 {
        self.marcher.top()
    }

    /// Each texel's target is the landing on its phase and the landing before off it: a texel short of its target
    /// marches there (a texel of a copy that is behind catches up to the landing before, never only on its phase), one
    /// at it is held with the record it stands on. So where each texel stands after a checkered landing depends on its
    /// address, texel and the landing alone, whatever this copy's history.
    fn to_checkered(
        &mut self,
        landing: Option<u32>,
        checker: Option<Checker>,
        cancel: &Cancel,
    ) -> Result<Option<Stored>, FieldError> {
        let (landing, checker) = self.begin(landing, checker)?;
        let pool = shared_pool()?;
        let marched = pool
            .map(self.slots.len(), |j| {
                self.ask(j, target(landing, checker, j)).map(|(_, m)| m)
            })?
            .into_iter()
            .filter(|&m| m)
            .count();
        let batch = Batch {
            marcher: &self.marcher,
            cancel: Some(cancel),
        };
        let done = Lanes::on(pool).advance(&batch, &self.slots, u32::MAX)? == Poll::Done;
        let rows = self.rows();
        if !done || cancel.is_set() {
            return Ok(None);
        }
        self.landed(rows, landing, checker, marched).map(Some)
    }

    fn step(
        &mut self,
        landing: Option<u32>,
        checker: Option<Checker>,
        work: u64,
        cancel: &Cancel,
    ) -> Result<Step, FieldError> {
        let (to, on) = self.aimed(landing, checker);
        let going_on = |aim: &mut Aim| aim.landing == to && aim.checker == on;
        let mut aim = match self.aim.take_if(going_on) {
            Some(aim) => aim,
            None => {
                let (landing, checker) = self.begin(landing, checker)?;
                Aim {
                    landing,
                    checker,
                    next: 0,
                    marched: 0,
                }
            }
        };
        let mut spent = 0;
        while aim.next < self.slots.len() && (spent == 0 || spent < work) && !cancel.is_set() {
            let j = aim.next;
            let from = self.at[j].unwrap_or(0);
            let (row, marches) = self.ask(j, target(aim.landing, aim.checker, j))?;
            let batch = Batch {
                marcher: &self.marcher,
                cancel: Some(cancel),
            };
            advance_slot(&batch, &self.slots, j, u32::MAX)?;
            aim.marched += usize::from(marches);
            aim.next += 1;
            spent += 1 + u64::from(row - from);
        }
        #[cfg(feature = "controls")]
        if self.fault == Some(Fault::SkipAtShare) && aim.next < self.slots.len() {
            aim.next += 1;
        }
        let stored = if aim.next < self.slots.len() || cancel.is_set() {
            self.aim = Some(aim);
            if cancel.is_set() {
                self.drop_part();
            }
            None
        } else {
            let rows = self.rows();
            Some(self.landed(rows, aim.landing, aim.checker, aim.marched)?)
        };
        Ok(Step {
            work: spent,
            stored,
        })
    }

    fn texels(&self) -> &[u32] {
        &self.texels
    }

    fn marched(&self) -> usize {
        self.marched
    }

    fn bytes(&self) -> usize {
        size_of::<Self>()
            + self.slots.bytes()
            + self.texels.capacity() * size_of::<u32>()
            + self.at.capacity() * size_of::<Option<u32>>()
            + self.stashed()
    }
}
