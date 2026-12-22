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

use super::dispatch::{Batch, Dispatch, Lanes, Poll, SlotBuffers};
use super::{shared_pool, Cancel, FieldError, Marcher, Outcome, Record, Stored};
use crate::checkerboard::Checker;
use crate::contract::sim_config::SimConfig;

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
}

/// The CPU's kept march ([the module](self)).
pub struct CpuKept {
    sim: SimConfig,
    marcher: Marcher,
    slots: SlotBuffers,
    stands: Option<u32>,
    /// The landing each texel's march stands on, `None` before its first row; kept through a cancel, so a texel a
    /// cancelled landing reached is known to stand there. Only the landing: a held texel's record is its slot's own,
    /// asked for again at the landing it stands on, which re-reads the march where it stopped and steps nothing. Don't
    /// keep a copy of the records here: it is a quarter again of the march's resident bytes.
    at: Vec<Option<u32>>,
    /// [`Kept::texels`]: `at`'s landings after the last landing reached.
    texels: Vec<u32>,
    marched: usize,
    #[cfg(feature = "controls")]
    fault: Option<Fault>,
    #[cfg(feature = "controls")]
    stash: Vec<(Outcome, Record)>,
}

impl CpuKept {
    /// Copy `copy` of `sim`'s quad of `size` samples, decoded and begun, not yet marched.
    pub fn new(sim: &SimConfig, size: [usize; 2], copy: u32) -> Result<Self, FieldError> {
        // The march's top is the horizon's: a row below it is what a march topped there stores.
        let marcher = Marcher::new(sim, size, true)?.at_copy(copy);
        let n = marcher.len();
        let slots = SlotBuffers::new(n, n);
        shared_pool()?.map(n, |i| {
            let (slot, descriptor) = marcher.begin(i, 0)?;
            slots.put(i, slot, descriptor);
            Ok::<_, FieldError>(())
        })?;
        Ok(Self {
            sim: sim.clone(),
            marcher,
            slots,
            stands: None,
            at: vec![None; n],
            texels: Vec::new(),
            marched: 0,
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
        // The horizon's grid is the one topped at its own landing: `None` reads as the top. The horizon is never
        // checkered: the run's last frame is whole.
        let checker = checker.filter(|_| landing.is_some_and(|k| k > 0));
        let landing = landing.unwrap_or(self.top());
        check_landing(self.stands, self.top(), landing)?;
        #[cfg(feature = "controls")]
        if self.fault == Some(Fault::ForgetCarried) && self.stands.is_some() {
            for j in 0..self.slots.len() {
                self.slots.forget_carried(j);
            }
        }
        self.stands = Some(landing);
        self.texels.clear();
        let target = |j: usize| match checker {
            Some(c) if !c.marches(j) => landing - 1,
            _ => landing,
        };
        let mut marched = 0;
        for j in 0..self.slots.len() {
            let t = target(j);
            let row = match self.at[j] {
                Some(k) if k >= t => k,
                _ => {
                    marched += 1;
                    t
                }
            };
            self.slots
                .want(j, &[row])
                .map_err(|e| FieldError::Shape(format!("landing {row} refused: {e:?}")))?;
        }
        let batch = Batch {
            marcher: &self.marcher,
            cancel: Some(cancel),
        };
        let done = Lanes::on(shared_pool()?).advance(&batch, &self.slots, u32::MAX)? == Poll::Done;
        // Every row a slot took is where it stands now, the landing reached or not.
        let rows: Vec<_> = (0..self.slots.len())
            .map(|j| self.slots.take(j).pop())
            .collect();
        for (at, row) in self.at.iter_mut().zip(&rows) {
            if let Some((k, _, _)) = row {
                *at = Some(*k);
            }
        }
        if !done || cancel.is_set() {
            return Ok(None);
        }
        let (mut outcomes, mut records): (Vec<Outcome>, Vec<Record>) =
            (Vec::with_capacity(self.slots.len()), Vec::new());
        records.reserve(self.slots.len());
        for (j, row) in rows.into_iter().enumerate() {
            let (row, outcome, record) =
                row.ok_or_else(|| FieldError::Shape(format!("sample {j} took no row")))?;
            if row < target(j) || row > landing {
                return Err(FieldError::Shape(format!(
                    "sample {j} stands on landing {row}, not {}",
                    target(j)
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
        Ok(Some(stored))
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
