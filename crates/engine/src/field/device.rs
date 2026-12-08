//! The device behind [`Dispatch`]: the flat grid's survey ([`crate::flat_grid`]) marching a batch's slots on a `wgpu`
//! device, so the field around it (decode, records, copies, cancel, progress, the step-count check) is the host's, once.
//!
//! **What the field does and the device does not.** The host decodes every sample ([`Marcher::begin_with_ic`]) and
//! decides the dispatch-time label there, once, for every dispatch: a sample the label ends (a decode failure, a start
//! inside `r_coll`) is a settled slot and never reaches the device. The rest go to the survey as records (IC and the
//! horizon in grid points), in whole quads; the last quad's spare lanes carry the first sample with a stop at point 0,
//! which a lane does not march. The slots come back as `SimState` words and become settled slots again, carrying the
//! descriptor the decode made: the record is the host's record, a device or not.
//!
//! **What the survey's records differ in**, measured on the host lanes of the default pair, which run the device's
//! arithmetic: the outcome, `(r, p)`, `E_0`, `Lz_0`, `total_substeps` and the other `packed_a` bits are the host
//! lanes' bit for bit; the step counts and the Welford sums are on the survey's macro-step grid, not the sync
//! boundaries a regularised occupant counts, and [`Marcher::read`] carries the host grid's spacing. The shadow is the
//! failed one and the word is `FGW_UNBOUND`, so a stain that reads the word reads it as invalid. Pairs and escape rules
//! the survey has no entry for are refused with the reason, never marched as another.
//!
//! **Bounded work.** A call marches the slots of one batch of quads at a time, each a submission and a readback, and
//! reads the cancel flag between batches: a cancelled call leaves the slots it did not reach as they were. The count of
//! steps a call takes is ignored; every call that is not cancelled ends every slot (the device's own bound, a row of
//! quads, stands for it).
//!
//! **What marches** is a [`Marching`]: [`Wgpu`] on a device, [`HostLanes`] on the host (the kernel's own lanes, the CPU
//! arm of the device's entries), so everything around the march is tested with no device.

use std::sync::Arc;

use kernel::driver::failure::failed_shadow;
use kernel::payload::{sd_detail, sd_state, FGW_UNBOUND};
use kernel::stage::survey::{load_state, state_words};

use super::dispatch::{Batch, Dispatch, Poll, SlotBuffers};
use super::occupant::OccupantRefused;
use super::record::{Sampled, Slot};
use super::{FieldError, Outcome};
use crate::compute::ComputeError;
use crate::contract::fast_math::FastMath;
use crate::contract::sim_config::{EscapeRule, Integrator};
use crate::first_slice::MarchKey;
use crate::flat_grid::{
    survey_uniforms, FlatGrid, Slots, Step, Survey, SurveyPipelines, QUAD_TEXELS,
};
use crate::variants::{plain_lane, ModuleLoader};

impl From<ComputeError> for FieldError {
    fn from(e: ComputeError) -> Self {
        Self::Pipeline(e.0)
    }
}

/// One batch of whole quads and the pair that marches it.
pub struct SurveyBatch<'a> {
    /// The pair whose entry marches the batch.
    pub integrator: Integrator,
    /// The sim key's march values.
    pub key: &'a MarchKey,
    /// The batch's quads.
    pub grid: &'a FlatGrid,
    /// The batch's records and their first slots, in the grid's sample order.
    pub slots: &'a Slots,
}

/// What marches a batch of the survey: the slots' words after the march, `state_words` a sample, in the batch's
/// sample order.
pub trait Marching: Send + Sync {
    /// Marches `batch`.
    fn march(&self, batch: &SurveyBatch<'_>) -> Result<Vec<u32>, FieldError>;
}

/// The host's marching: the kernel's lane of the pair's entry on every sample, the arm a device's agreement is measured
/// against. Single-threaded.
#[derive(Clone, Copy, Debug, Default)]
pub struct HostLanes;

impl Marching for HostLanes {
    fn march(&self, batch: &SurveyBatch<'_>) -> Result<Vec<u32>, FieldError> {
        let lane = plain_lane(batch.integrator).ok_or(OccupantRefused::NoGpuVariant {
            integrator: batch.integrator,
        })?;
        let samples = batch.grid.samples();
        let u = survey_uniforms(batch.key, samples as u32, 0)?;
        let mut states = batch.slots.states.clone();
        for i in 0..samples {
            lane(
                i as u32,
                &u,
                &batch.key.loop_values.thresholds,
                &batch.slots.records,
                &mut states,
            );
        }
        Ok(states)
    }
}

/// The marching on a `wgpu` device: each pair's pipeline made on its first use from its own module
/// ([`SurveyPipelines::lazy`]), so a module is read when its pair is first marched and never before.
pub struct Wgpu {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipelines: Arc<SurveyPipelines>,
}

impl Wgpu {
    /// The marching on `device` and `queue`, reading each pair's module through `modules`. The device must have the
    /// features of [`crate::compute::required_features`].
    pub fn new(
        device: wgpu::Device,
        queue: wgpu::Queue,
        modules: ModuleLoader,
        setting: FastMath,
    ) -> Self {
        let pipelines = Arc::new(SurveyPipelines::lazy(&device, modules, setting));
        Self::with_pipelines(device, queue, pipelines)
    }

    /// The marching on `device` and `queue` through `pipelines` made on that device, which a caller may share: a
    /// pipeline is minutes of shader compile on a software driver.
    pub fn with_pipelines(
        device: wgpu::Device,
        queue: wgpu::Queue,
        pipelines: Arc<SurveyPipelines>,
    ) -> Self {
        Self {
            device,
            queue,
            pipelines,
        }
    }

    /// The pipelines, for a caller that reads which were made.
    pub fn pipelines(&self) -> &SurveyPipelines {
        &self.pipelines
    }
}

impl Marching for Wgpu {
    fn march(&self, batch: &SurveyBatch<'_>) -> Result<Vec<u32>, FieldError> {
        let survey = Survey::new(&self.device, batch.grid, batch.key, 0, batch.slots, false)?
            .marching(batch.integrator);
        // The resolve pass reduces each quad's samples for the survey's readers; the field reads the slots, so it is
        // not dispatched and its entry is never compiled.
        let steps = [Step::Survey {
            copy_index: 0,
            workgroups: batch.grid.quads.len() as u32,
        }];
        survey.run_steps(&self.device, &self.queue, &self.pipelines, &steps)?;
        Ok(survey.states(&self.device, &self.queue)?)
    }
}

/// The device [`Dispatch`] over a [`Marching`].
pub struct Device<M> {
    marching: M,
    /// Quads a submission marches: the cancel flag is read between submissions.
    batch_quads: usize,
}

impl<M: Marching> Device<M> {
    /// The dispatch marching through `marching`, `batch_quads` quads (at least one) a submission.
    pub fn new(marching: M, batch_quads: usize) -> Self {
        Self {
            marching,
            batch_quads: batch_quads.max(1),
        }
    }

    /// The marching, for a caller that reads what it made.
    pub fn marching(&self) -> &M {
        &self.marching
    }
}

/// The flat grid of `quads` whole quads: the first `quads` of the smallest square grid that holds them.
fn grid_of(quads: usize) -> FlatGrid {
    let mut depth = 0;
    while (1usize << (2 * depth)) < quads {
        depth += 1;
    }
    let mut grid = FlatGrid::new(depth as u32);
    grid.quads.truncate(quads);
    grid
}

impl<M: Marching> Dispatch for Device<M> {
    fn advance(
        &self,
        batch: &Batch<'_>,
        slots: &SlotBuffers,
        _substeps: u32,
    ) -> Result<Poll, FieldError> {
        let key = batch.marcher.key();
        // The survey labels with the default escape rule alone; another rule's labels would be this one's under its name.
        if batch.marcher.rule() != EscapeRule::default() {
            return Err(FieldError::Pipeline(format!(
                "the device labels with the {:?} escape rule only, not {:?}",
                EscapeRule::default(),
                batch.marcher.rule()
            )));
        }
        let integrator = batch.marcher.integrator();
        let cancelled = || batch.cancel.is_some_and(super::Cancel::is_set);
        let n = slots.n;
        // Decode every slot not begun, in order; the ones the label settles are done, the rest are marched.
        let mut pending = Vec::new();
        let mut ics = Vec::new();
        for j in 0..slots.len() {
            if cancelled() {
                return Ok(Poll::More);
            }
            let mut cell = slots.cell(j);
            match cell.slot {
                Slot::Done(_) => continue,
                Slot::Marching(_) => {
                    return Err(FieldError::Shape(
                        "the device marches whole slots, not one the host began".to_owned(),
                    ))
                }
                Slot::Unstarted => {}
            }
            let begun = batch.marcher.begin_with_ic(j % n, (j / n) as u32)?;
            cell.descriptor = Some(begun.descriptor);
            if begun.slot.settled() {
                cell.slot = begun.slot;
                if let Some(c) = batch.cancel {
                    c.tick();
                }
            } else {
                pending.push(j);
                ics.push((begun.ic, begun.degenerate));
            }
        }
        let per = self.batch_quads * QUAD_TEXELS as usize;
        for (chunk, ics) in pending.chunks(per).zip(ics.chunks(per)) {
            if cancelled() {
                return Ok(Poll::More);
            }
            let quads = chunk.len().div_ceil(QUAD_TEXELS as usize);
            let grid = grid_of(quads);
            let mut records = Slots::with_capacity(grid.samples());
            for (ic, degenerate) in ics {
                records.push(ic, *degenerate, key.radius, key.loop_values.horizon_steps);
            }
            // The last quad's spare lanes: the first sample, stopped at point 0.
            let (spare, tag) = &ics[0];
            for _ in chunk.len()..grid.samples() {
                records.push(spare, *tag, key.radius, 0);
            }
            let words = self.marching.march(&SurveyBatch {
                integrator,
                key,
                grid: &grid,
                slots: &records,
            })?;
            if words.len() != grid.samples() * state_words() {
                return Err(FieldError::Shape(format!(
                    "{} state words back for {} samples",
                    words.len(),
                    grid.samples()
                )));
            }
            for (i, &j) in chunk.iter().enumerate() {
                let base = load_state(&words, i * state_words());
                let mut cell = slots.cell(j);
                cell.slot = Slot::Done(Box::new(Sampled {
                    outcome: Outcome {
                        state: sd_state(base.packed_a),
                        detail: sd_detail(base.packed_a),
                    },
                    sim: failed_shadow(base),
                    word: FGW_UNBOUND,
                    end: None,
                }));
            }
            if let Some(c) = batch.cancel {
                c.tick_by(chunk.len() as u64);
            }
        }
        Ok(Poll::Done)
    }
}
