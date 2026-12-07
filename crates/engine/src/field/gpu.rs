//! The GPU backend of the field: the flat grid's survey (`crate::flat_grid`) marching the tile's `N × N` texels, behind
//! [`FieldBackend`], so the field service runs it exactly as it runs the CPU's.
//!
//! **What it computes.** Each texel is decoded on the CPU at f64 at the centre of its cell, the point the CPU backend
//! decodes (`Quad::at`), narrowed once, and written as a record; the survey entry of the sim key's pair
//! ([`SurveyVariant`]) marches the records and the slots come back. The tile is a flat grid at the depth `N =
//! QUAD_SIDE · 2^depth` names; its samples are quad-major and the field's are row by row from the bottom left, so every
//! sample goes through [`FlatGrid::texel`].
//!
//! **What the records hold.** The march's `SimState`, the shadow the failed one (no FTLE is marched, as for the CPU
//! backend), the decode's `ICDescriptor`, and a word that is `FGW_UNBOUND`: the survey entry that marches a word is the
//! default pair's alone and the tile does not use it, so a stain that reads the word reads it as invalid
//! (`last_symbol`, bits 8–9 of `packed_a`, differs from the CPU's for that reason alone).
//!
//! **Where it differs from the CPU backend's records**, measured on the host lanes of the default pair (the same
//! arithmetic as the CPU's, so a difference is structural; no other pair is measured): the outcome, `(r, p)`, `E_0`, `Lz_0`, `total_substeps` and the other `packed_a`
//! bits are the CPU's bit for bit; the step counts (`t_end_step`, `t_dmin_step`, `closure_step`) and the Welford
//! `mean_y` and `C_ty` are on the survey's macro-step grid, not the sync boundaries the regularised CPU occupant
//! counts, with [`Stored::read`] carrying that grid's spacing.
//!
//! **Cancel and progress.** One submission cannot be interrupted, so the grid is marched a row of quads at a time, each
//! its own submission and readback: the flag is read between rows and the samples of a finished row are ticked. The
//! decode stops at the flag too. Don't dispatch the whole grid at once: a cancelled key would wait for it.
//!
//! **What does the dispatch** is a [`Marching`]: [`Device`] on a `wgpu` device, [`Lanes`] on the host (the kernel's
//! own lanes, the CPU arm of the GPU's entries), so everything around the dispatch is tested with no device.
//!
//! **Domain** (pitfalls §10): one tile, its sim key held fixed.

use std::sync::Arc;

use kernel::chart::Latent;
use kernel::driver::failure::failed_shadow;
use kernel::generated::links::Defaults;
use kernel::payload::{sd_detail, sd_state, FGW_UNBOUND};
use kernel::stage::survey::{load_state, state_words};

use super::occupant::OccupantRefused;
use super::record::{narrow_descriptor, Grid, Record};
use super::{check_steps, latent, Cancel, Field, FieldBackend, FieldError, Outcome, Stored};
use crate::compute::ComputeError;
use crate::contract::fast_math::FastMath;
use crate::contract::sim_config::{EscapeRule, Integrator, SimConfig};
use crate::decode_dispatch::decode_only_with;
use crate::first_slice::{narrow, uniforms_for, MarchKey, Quad};
use crate::flat_grid::{
    survey_uniforms, FlatGrid, Slots, Step, Survey, SurveyPipelines, QUAD_SIDE, QUAD_TEXELS,
};
use crate::variants::{plain_lane, ModuleLoader, SurveyVariant};

/// One batch of the grid: whole quads, their records and the pair that marches them.
pub struct Batch<'a> {
    /// The pair whose entry marches the batch.
    pub integrator: Integrator,
    /// The sim key's march values.
    pub key: &'a MarchKey,
    /// The batch's quads: a grid of its own, `quads × N²` samples.
    pub grid: &'a FlatGrid,
    /// The batch's records and their first slots, in the grid's sample order.
    pub slots: &'a Slots,
}

/// What marches a batch of the flat grid: the slots' words after the march, `state_words` a sample, in the batch's
/// sample order.
pub trait Marching: Send + Sync {
    /// Marches `batch`.
    fn march(&self, batch: &Batch<'_>) -> Result<Vec<u32>, FieldError>;
}

/// The host's marching: the kernel's lane of the pair's entry on every sample, the arm the GPU's agreement is measured
/// against. Single-threaded.
#[derive(Clone, Copy, Debug, Default)]
pub struct Lanes;

impl Marching for Lanes {
    fn march(&self, batch: &Batch<'_>) -> Result<Vec<u32>, FieldError> {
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
pub struct Device {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipelines: Arc<SurveyPipelines>,
}

impl Device {
    /// The marching on `device` and `queue`, reading each pair's module through `modules`. The device must have the
    /// features of [`crate::compute::required_features`]; none is read or created yet.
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

impl Marching for Device {
    fn march(&self, batch: &Batch<'_>) -> Result<Vec<u32>, FieldError> {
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

impl From<ComputeError> for FieldError {
    fn from(e: ComputeError) -> Self {
        Self::Pipeline(e.0)
    }
}

/// The GPU backend ([the module](self)) over a [`Marching`].
pub struct Gpu<M> {
    marching: M,
}

impl<M: Marching> Gpu<M> {
    /// The backend marching through `marching`.
    pub fn new(marching: M) -> Self {
        Self { marching }
    }

    /// The marching, for a caller that reads what it made.
    pub fn marching(&self) -> &M {
        &self.marching
    }
}

/// The flat grid a tile of `size` samples is: square, its side `QUAD_SIDE · 2^depth`.
fn flat(size: [usize; 2]) -> Result<FlatGrid, FieldError> {
    let [w, h] = size;
    let quad = QUAD_SIDE as usize;
    if w != h || w < quad || !(w / quad).is_power_of_two() || w % quad != 0 {
        return Err(FieldError::Shape(format!(
            "a {w}×{h} tile is not a flat grid of {quad}×{quad} quads"
        )));
    }
    Ok(FlatGrid::new((w / quad).trailing_zeros()))
}

/// What the decode of one texel gives the march and the record.
struct Decoded {
    ic: kernel::decode::Ic<f32>,
    degenerate: Option<kernel::decode::Degenerate>,
    descriptor: kernel::payload::ICDescriptor,
}

impl<M: Marching> FieldBackend for Gpu<M> {
    fn field(&self, sim: &SimConfig, size: [usize; 2]) -> Result<Field, FieldError> {
        Ok(self.stored(sim, size)?.field)
    }

    fn stored(&self, sim: &SimConfig, size: [usize; 2]) -> Result<Stored, FieldError> {
        self.stored_until(sim, size, &Cancel::new())?
            .ok_or_else(|| FieldError::Shape("a job with no cancel flag was cancelled".to_owned()))
    }

    fn stored_until(
        &self,
        sim: &SimConfig,
        size: [usize; 2],
        cancel: &Cancel,
    ) -> Result<Option<Stored>, FieldError> {
        let grid = flat(size)?;
        // The survey labels with the default escape rule alone; another rule's labels would be this one's under its name.
        if sim.escape.rule != EscapeRule::default() {
            return Err(FieldError::Pipeline(format!(
                "the GPU field labels with the {:?} escape rule only, not {:?}",
                EscapeRule::default(),
                sim.escape.rule
            )));
        }
        let key = uniforms_for(sim)?;
        let variant =
            SurveyVariant::of_sim(sim, false).map_err(|e| OccupantRefused::NoGpuVariant {
                integrator: e.integrator,
            })?;
        // The survey counts the sim key's macro-steps, every pair alike; the CPU backend's regularised occupants count
        // sync boundaries. The records say which, so the read side turns either into the same physical time.
        let read = Grid::of(false, &key, sim.horizon.t).read();
        check_steps(sim, &read)?;
        let Some(decoded) = self.decode(sim, size, cancel)? else {
            return Ok(None);
        };
        let n = size[0];
        let mut slots = Slots::with_capacity(grid.samples());
        for i in 0..grid.samples() {
            let [x, y] = grid.texel(i);
            let d = &decoded[y * n + x];
            slots.push(
                &d.ic,
                d.degenerate,
                key.radius,
                key.loop_values.horizon_steps,
            );
        }
        // A row of quads a batch: the samples of a quad share a workgroup, a row is a contiguous run of quads.
        let side = grid.side as usize;
        let per_row = side * QUAD_TEXELS as usize;
        let mut states = Vec::with_capacity(grid.samples() * state_words());
        for row in 0..side {
            if cancel.is_set() {
                return Ok(None);
            }
            let batch_grid = FlatGrid {
                side: grid.side,
                quads: grid.quads[row * side..(row + 1) * side].to_vec(),
            };
            let batch_slots = slots.range(row * per_row..(row + 1) * per_row);
            let words = self.marching.march(&Batch {
                integrator: variant.integrator,
                key: &key,
                grid: &batch_grid,
                slots: &batch_slots,
            })?;
            if words.len() != per_row * state_words() {
                return Err(FieldError::Shape(format!(
                    "{} state words back for {per_row} samples",
                    words.len()
                )));
            }
            states.extend(words);
            cancel.tick_by(per_row as u64);
        }
        if cancel.is_set() {
            return Ok(None);
        }
        let mut outcomes = vec![Outcome::default(); n * n];
        let mut records = vec![Record::default(); n * n];
        for i in 0..grid.samples() {
            let [x, y] = grid.texel(i);
            let at = y * n + x;
            let base = load_state(&states, i * state_words());
            outcomes[at] = Outcome {
                state: sd_state(base.packed_a),
                detail: sd_detail(base.packed_a),
            };
            records[at] = Record {
                sim: failed_shadow(base),
                word: FGW_UNBOUND,
                ic: decoded[at].descriptor,
            };
        }
        Ok(Some(Stored {
            field: Field { size, outcomes },
            records,
            read,
        }))
    }
}

impl<M> Gpu<M> {
    /// Every texel decoded at its cell's centre, row by row from the bottom left, on the engine's worker pool; `None`
    /// where `cancel` was set first.
    fn decode(
        &self,
        sim: &SimConfig,
        size: [usize; 2],
        cancel: &Cancel,
    ) -> Result<Option<Vec<Decoded>>, FieldError> {
        let quad = Quad {
            chart: latent(sim),
            window: sim.chart.window,
            size,
        };
        let decode_key = SimConfig {
            kernel_variant: sim.kernel_variant,
            ..quad.sim_key()
        };
        let pool = super::shared_pool()?;
        let done = pool
            .map(quad.len(), |i| -> Result<Option<Decoded>, FieldError> {
                if cancel.is_set() {
                    return Ok(None);
                }
                let out = decode_only_with::<Latent<f32>, Defaults>(
                    &quad.chart,
                    quad.uv(i),
                    &decode_key,
                    None,
                )
                .map_err(|e| FieldError::Decode(e.0))?;
                Ok(Some(Decoded {
                    ic: narrow(&out.ic),
                    degenerate: out.degenerate,
                    descriptor: narrow_descriptor(&out.descriptor),
                }))
            })?
            .into_iter()
            .collect::<Option<Vec<_>>>();
        Ok(done)
    }
}
