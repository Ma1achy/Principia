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
    fn to(&mut self, landing: Option<u32>, cancel: &Cancel) -> Result<Option<Stored>, FieldError>;

    /// The bytes the march holds between landings, on the host and on a device.
    fn bytes(&self) -> usize;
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
}

/// The CPU's kept march ([the module](self)).
pub struct CpuKept {
    sim: SimConfig,
    marcher: Marcher,
    slots: SlotBuffers,
    stands: Option<u32>,
    #[cfg(feature = "controls")]
    fault: Option<Fault>,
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
            #[cfg(feature = "controls")]
            fault: None,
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

impl Kept for CpuKept {
    fn stands(&self) -> Option<u32> {
        self.stands
    }

    fn top(&self) -> u32 {
        self.marcher.top()
    }

    fn to(&mut self, landing: Option<u32>, cancel: &Cancel) -> Result<Option<Stored>, FieldError> {
        // The horizon's grid is the one topped at its own landing: `None` reads as the top.
        let landing = landing.unwrap_or(self.top());
        check_landing(self.stands, self.top(), landing)?;
        #[cfg(feature = "controls")]
        if self.fault == Some(Fault::ForgetCarried) && self.stands.is_some() {
            for j in 0..self.slots.len() {
                self.slots.forget_carried(j);
            }
        }
        self.stands = Some(landing);
        for j in 0..self.slots.len() {
            self.slots
                .want(j, &[landing])
                .map_err(|e| FieldError::Shape(format!("landing {landing} refused: {e:?}")))?;
        }
        let batch = Batch {
            marcher: &self.marcher,
            cancel: Some(cancel),
        };
        if Lanes::on(shared_pool()?).advance(&batch, &self.slots, u32::MAX)? != Poll::Done
            || cancel.is_set()
        {
            return Ok(None);
        }
        let (mut outcomes, mut records): (Vec<Outcome>, Vec<Record>) =
            (Vec::with_capacity(self.slots.len()), Vec::new());
        records.reserve(self.slots.len());
        for j in 0..self.slots.len() {
            // A cancelled call leaves the rows of the slots it reached: the last row taken is this landing's.
            let (row, outcome, record) = self
                .slots
                .take(j)
                .pop()
                .ok_or_else(|| FieldError::Shape(format!("sample {j} took no row")))?;
            if row != landing {
                return Err(FieldError::Shape(format!(
                    "sample {j} stopped on landing {row}, not {landing}"
                )));
            }
            outcomes.push(outcome);
            records.push(record);
        }
        let stored = self.marcher.stored_on(landing, outcomes, records)?;
        super::check_steps(&self.sim, &stored.read)?;
        Ok(Some(stored))
    }

    fn bytes(&self) -> usize {
        size_of::<Self>() + self.slots.bytes()
    }
}
