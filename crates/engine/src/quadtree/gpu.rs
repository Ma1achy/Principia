//! The GPU as a quad source: the survey (`crate::flat_grid`) behind the same [`FieldBackend`] the CPU's march is, so a
//! quad from either is one [`Body::Stored`](crate::field_service::Body) of the same layout and the quadtree, its cache
//! and its draw list do not know which produced it. Only the quad's key does: [`gpu_source`] keys its quads on the
//! adapter, driver and module ([`Device`]), so a GPU quad never serves a CPU view nor the reverse.
//!
//! **The split.** Everything but the march is the CPU field's own code: [`Marcher`] decodes each sample at f64 and
//! narrows it once, gives its `ICDescriptor`, the march's top and the read side's values, and checks the horizon. The
//! survey marches the narrowed starts to that top ([`SurveyRun`]); its `SimState` slot, as the full tier's record with the
//! failed shadow, and its word make the sample's [`Record`], exactly as [`Cpu`](crate::field::Cpu) forms its own. So
//! the GPU's quad differs from the CPU's only by the survey's arithmetic on the device (speed-first, f32, its own
//! compiler), never by the layout or the bookkeeping.
//!
//! **Two runs of the survey.** [`OnGpu`] dispatches it on a device in rounds of the register's chunk, each ended at a
//! landing, so no dispatch trips a driver's watchdog and a cancelled quad stops at the next round. [`OnCpu`] runs the
//! same lane functions on the host ([`crate::flat_grid::cpu_rounds`]): what the GPU's kernel computes, without a GPU,
//! for the tests that run where no kernel is built.
//!
//! **What the survey marches.** The default escape rule only (the survey's cadence is the wrapper's default) and every
//! pair the survey bakes an entry of; anything else is refused, so the front end shows why instead of a quad marched
//! under another rule.

use std::sync::Arc;

use kernel::driver::failure::failed_shadow;
use kernel::driver::ticks::Ticks;
use kernel::payload::{sd_detail, sd_state};
use kernel::stage::survey::{load_state, record_words, state_words, store_state};

use super::device::{Device, Gpu, ModuleHash};
use super::march::Threaded;
use crate::compute::ComputeError;
use crate::contract::fast_math::FastMath;
use crate::contract::sim_config::{EscapeRule, Integrator, SimConfig};
use crate::field::record::narrow_descriptor;
use crate::field::{Cancel, Field, FieldBackend, FieldError, Marcher, Outcome, Record, Stored};
use crate::first_slice::{narrow, uniforms_for, MarchKey};
use crate::flat_grid::{
    cpu_rounds, survey_uniforms, Chunk, FlatGrid, Index, Slots, Survey, SurveyPipelines,
};
use crate::variants::{plain_lane, ModuleLoader};

/// The survey's slots after their march, every sample in slot order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Marched {
    /// [`state_words`] a slot.
    pub states: Vec<u32>,
    /// Four words a slot.
    pub words: Vec<u32>,
}

/// What marches a quad's survey slots: the survey on a device ([`OnGpu`]) or its lanes on the host ([`OnCpu`]).
pub trait SurveyRun: Send + Sync {
    /// `slots` marched under `key` by `integrator`'s survey entry, the words marched: every slot to its end, or `None`
    /// where `cancel` was set first.
    fn run(
        &self,
        key: &MarchKey,
        integrator: Integrator,
        slots: &Slots,
        cancel: &Cancel,
    ) -> Result<Option<Marched>, FieldError>;
}

/// The survey on a wgpu device: the pipelines it holds are compiled on first use and kept.
pub struct OnGpu {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipelines: SurveyPipelines,
}

impl OnGpu {
    /// The survey on `device` from the base module `wgsl` and the pairs' `modules`, compiled under `setting`.
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        wgsl: &str,
        modules: ModuleLoader,
        setting: FastMath,
    ) -> Result<Self, ComputeError> {
        Ok(Self {
            device: device.clone(),
            queue: queue.clone(),
            pipelines: SurveyPipelines::new(device, wgsl, modules, setting)?,
        })
    }
}

fn pipeline(e: ComputeError) -> FieldError {
    FieldError::Pipeline(e.0)
}

impl SurveyRun for OnGpu {
    fn run(
        &self,
        key: &MarchKey,
        integrator: Integrator,
        slots: &Slots,
        cancel: &Cancel,
    ) -> Result<Option<Marched>, FieldError> {
        let grid = flat_grid_of(slots.len());
        let survey = Survey::new(&self.device, &grid, key, 0, slots, true)
            .map_err(pipeline)?
            .marching(integrator);
        let mut stopped = false;
        survey
            .rounds(
                &self.device,
                &self.queue,
                &self.pipelines,
                Chunk::MARCH,
                &Index::Compacted,
                None,
                |_, _| {
                    stopped = cancel.is_set();
                    !stopped
                },
            )
            .map_err(pipeline)?;
        if stopped {
            return Ok(None);
        }
        let states = survey
            .states(&self.device, &self.queue)
            .map_err(|e| FieldError::Readback(e.0))?;
        let words = survey
            .words(&self.device, &self.queue)
            .map_err(|e| FieldError::Readback(e.0))?
            .ok_or_else(|| FieldError::Readback("the survey kept no words".into()))?;
        Ok(Some(Marched { states, words }))
    }
}

/// The survey's lanes on the host, one slot after another: the kernel functions the GPU's entries are compiled from.
#[derive(Clone, Copy, Debug, Default)]
pub struct OnCpu;

impl SurveyRun for OnCpu {
    fn run(
        &self,
        key: &MarchKey,
        integrator: Integrator,
        slots: &Slots,
        cancel: &Cancel,
    ) -> Result<Option<Marched>, FieldError> {
        let lane = plain_lane(integrator).ok_or_else(|| no_entry(integrator))?;
        let u = Chunk::MARCH
            .applied_to(survey_uniforms(key, slots.len() as u32)?, integrator)
            .marching_words(true);
        let mut stopped = cancel.is_set();
        if stopped {
            return Ok(None);
        }
        let (b, _) = cpu_rounds(lane, &u, &key.loop_values.thresholds, slots, |_, _| {
            stopped = cancel.is_set();
            !stopped
        });
        Ok((!stopped).then_some(Marched {
            states: b.states,
            words: b.words,
        }))
    }
}

fn no_entry(integrator: Integrator) -> FieldError {
    FieldError::Pipeline(format!("the survey bakes no entry of {integrator:?}"))
}

/// The smallest flat grid holding `n` slots: its count is `N² · 4^depth`, so a quad of another count is padded.
pub(crate) fn flat_grid_of(n: usize) -> FlatGrid {
    let mut depth = 0;
    while FlatGrid::new(depth).samples() < n {
        depth += 1;
    }
    FlatGrid::new(depth)
}

/// A fault a test's control puts in the field, to show the test that guards the property fails without it.
#[cfg(feature = "controls")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    /// Each sample takes the slot of its mirror, `n − 1 − i`: the slots read back in the wrong order.
    Reversed,
    /// Every copy marched at the centres: copy 0 served under copy `k`'s key.
    IgnoreCopy,
    /// Every quad marched to the horizon: the horizon's records served under a landing's key.
    IgnoreLanding,
    /// A landing's slots stopped there under the horizon's loop values, which label an undecided sample `running`.
    UncappedKey,
}

/// The survey's quads as a field ([the module](self)): the CPU field's decode and bookkeeping, `run`'s march.
pub struct SurveyField<R> {
    run: R,
    #[cfg(feature = "controls")]
    fault: Option<Fault>,
}

impl<R: SurveyRun> SurveyField<R> {
    /// The field marched by `run`.
    pub fn new(run: R) -> Self {
        Self {
            run,
            #[cfg(feature = "controls")]
            fault: None,
        }
    }

    /// The field with `fault` in it: a control's.
    #[cfg(feature = "controls")]
    pub fn faulty(run: R, fault: Fault) -> Self {
        Self {
            run,
            fault: Some(fault),
        }
    }

    fn reversed(&self) -> bool {
        #[cfg(feature = "controls")]
        return self.fault == Some(Fault::Reversed);
        #[cfg(not(feature = "controls"))]
        false
    }

    /// The copy marched for `copy`: itself, or the centres under a control's fault.
    fn marched_copy(&self, copy: u32) -> u32 {
        #[cfg(feature = "controls")]
        if self.fault == Some(Fault::IgnoreCopy) {
            return 0;
        }
        copy
    }

    fn uncapped(&self) -> bool {
        #[cfg(feature = "controls")]
        return self.fault == Some(Fault::UncappedKey);
        #[cfg(not(feature = "controls"))]
        false
    }

    fn marched_landing(&self, landing: Option<u32>) -> Option<u32> {
        #[cfg(feature = "controls")]
        if self.fault == Some(Fault::IgnoreLanding) {
            return None;
        }
        landing
    }
}

/// Refuses what the survey does not march: an escape rule but the default.
fn check_survey(sim: &SimConfig) -> Result<(), FieldError> {
    if sim.escape.rule != EscapeRule::default() {
        return Err(FieldError::Pipeline(format!(
            "the GPU survey classifies escapes by the {:?} rule only, not {:?}",
            EscapeRule::default(),
            sim.escape.rule
        )));
    }
    crate::field::occupant::check_gpu(sim.integrator)?;
    Ok(())
}

impl<R: SurveyRun> FieldBackend for SurveyField<R> {
    fn field(&self, sim: &SimConfig, size: [usize; 2]) -> Result<Field, FieldError> {
        Ok(self.stored(sim, size)?.field)
    }

    fn stored(&self, sim: &SimConfig, size: [usize; 2]) -> Result<Stored, FieldError> {
        self.stored_until(sim, size, &Cancel::new())?
            .ok_or_else(|| FieldError::Shape("a quad with no cancel flag stopped".into()))
    }

    fn stored_until(
        &self,
        sim: &SimConfig,
        size: [usize; 2],
        cancel: &Cancel,
    ) -> Result<Option<Stored>, FieldError> {
        self.stored_copy_until(sim, size, 0, cancel)
    }

    /// Copy `copy` ([`Marcher::at_copy`]): the survey marches whatever starts it is given, so a copy differs from the
    /// centres only by the points decoded.
    fn stored_copy_until(
        &self,
        sim: &SimConfig,
        size: [usize; 2],
        copy: u32,
        cancel: &Cancel,
    ) -> Result<Option<Stored>, FieldError> {
        self.stored_at(sim, size, copy, None, cancel)
    }

    /// Copy `copy` to landing `landing`: the survey's loop values are topped there ([`topped`]) and each slot is given
    /// that top, so every lane ends as a march whose horizon is that landing ends.
    fn stored_at(
        &self,
        sim: &SimConfig,
        size: [usize; 2],
        copy: u32,
        landing: Option<u32>,
        cancel: &Cancel,
    ) -> Result<Option<Stored>, FieldError> {
        check_survey(sim)?;
        let landing = self.marched_landing(landing);
        let marcher = Marcher::new(sim, size, true)?
            .at_copy(self.marched_copy(copy))
            .at_landing(landing)?;
        let key = match landing {
            Some(top) if !self.uncapped() => topped(uniforms_for(sim)?, top)?,
            _ => uniforms_for(sim)?,
        };
        let n = marcher.len();
        let pool = crate::pool::shared().map_err(|e| FieldError::Pool(e.0))?;
        let decoded = pool.map(n, |i| {
            marcher.decoded(i).map(|d| {
                (
                    narrow(&d.ic),
                    d.degenerate,
                    narrow_descriptor(&d.descriptor),
                )
            })
        })?;
        if cancel.is_set() {
            return Ok(None);
        }
        let mut slots = Slots::with_capacity(flat_grid_of(n).samples());
        for (ic, degenerate, _) in &decoded {
            slots.push(ic, *degenerate, key.radius, marcher.top());
        }
        pad(&mut slots, flat_grid_of(n).samples());
        let Some(marched) = self.run.run(&key, sim.integrator, &slots, cancel)? else {
            return Ok(None);
        };
        let (mut outcomes, mut records) = (Vec::with_capacity(n), Vec::with_capacity(n));
        for (i, (_, _, descriptor)) in decoded.iter().enumerate() {
            let s = if self.reversed() { n - 1 - i } else { i };
            let base = load_state(&marched.states, s * state_words());
            outcomes.push(Outcome {
                state: sd_state(base.packed_a),
                detail: sd_detail(base.packed_a),
            });
            let w = &marched.words[s * 4..s * 4 + 4];
            records.push(Record {
                sim: failed_shadow(base),
                word: [w[0], w[1], w[2], w[3]],
                ic: *descriptor,
            });
        }
        marcher.stored(outcomes, records).map(Some)
    }
}

/// `key` with its march topped at landing `top`, as [`crate::field::record::Grid::with_top`] tops the CPU field's: the
/// horizon's tick count lowered to landing `top`'s tick, so the loop values' `landings` is `top` and `τ`, `Δ_sync` and
/// everything else stay the key's. A lane ends there as at its horizon, an undecided sample `bounded`. Don't only stop
/// each slot at `top` under the horizon's values: a march stopped short of its horizon labels it `running`. Don't
/// rebuild the key from landing `top`'s time either: past 65.535 the tick depends on the horizon.
fn topped(key: MarchKey, top: u32) -> Result<MarchKey, FieldError> {
    let ticks = Ticks::new(key.delta_sync, key.loop_values.dt_macro);
    let mut capped = key;
    capped.loop_values.horizon_steps = ticks.landing(top);
    let landings = capped.loop_uniforms().landings;
    if landings != top {
        return Err(FieldError::Shape(format!(
            "the survey topped at landing {top} marches {landings} landings"
        )));
    }
    Ok(capped)
}

/// Fills `slots` to `count` with slots the march skips: settled at the start, stopped at landing 0.
pub(crate) fn pad(slots: &mut Slots, count: usize) {
    let skipped = kernel::driver::failure::decode_failed::<f32>(0);
    while slots.len() < count {
        slots.records.extend(std::iter::repeat_n(0, record_words()));
        let at = slots.states.len();
        slots.states.resize(at + state_words(), 0);
        store_state(&mut slots.states, at, &skipped);
    }
}

/// The quad source over `field`, keyed on `device`: one worker, as the device runs one survey at a time and a second
/// would only queue behind it.
pub fn gpu_source<R: SurveyRun + 'static>(field: SurveyField<R>, device: Device) -> Threaded {
    Threaded::keyed(Arc::new(field), 1, device)
}

/// Where `cargo xtask build-kernel` writes the survey's modules: `PRIN_SPIRV_DIR` where set, else this workspace's
/// `target/spirv`.
pub fn module_dir() -> std::path::PathBuf {
    std::env::var_os(SPIRV_VAR).map_or_else(
        || std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/spirv"),
        std::path::PathBuf::from,
    )
}

/// The environment variable that overrides [`module_dir`].
pub const SPIRV_VAR: &str = "PRIN_SPIRV_DIR";

/// The survey's modules as one build wrote them, read once: the base module and every pair's own. The source compiles
/// from these texts and keys its quads on all of them ([`Modules::hash`]). Don't read a pair's module from disk when it
/// is first marched: a rebuild in between would compile code the key does not name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Modules {
    /// The base module, `survey.wgsl`: the default pair, the list's passes and the resolve.
    pub base: String,
    /// Each other pair's shadow-off module that the build wrote, in [`crate::variants::SurveyVariant`]'s order.
    pub variants: Vec<(crate::variants::SurveyVariant, String)>,
}

impl Modules {
    /// The modules under `dir` as `cargo xtask build-kernel` writes them; an error where the base is missing. A pair whose
    /// module is missing is left out, and refused when it is marched.
    pub fn read(dir: &std::path::Path) -> Result<Self, String> {
        let path = dir.join("survey.wgsl");
        let base = std::fs::read_to_string(&path).map_err(|e| {
            format!(
                "{}: {e}; the GPU survey is built by `cargo xtask build-kernel`",
                path.display()
            )
        })?;
        let mut variants: Vec<_> = crate::variants::SurveyVariant::all()
            .into_iter()
            .filter(|v| !v.ftle && v.integrator != Integrator::default())
            .filter_map(|v| {
                std::fs::read_to_string(dir.join(v.wgsl_path()))
                    .ok()
                    .map(|text| (v, text))
            })
            .collect();
        variants.sort_by_key(|(v, _)| *v);
        Ok(Self { base, variants })
    }

    /// The hash of every module under `setting`: the base, then each pair's entry and text, so a pair's module rebuilt
    /// with the base unchanged is another module.
    pub fn hash(&self, setting: FastMath) -> ModuleHash {
        let mut all = self.base.clone();
        for (v, text) in &self.variants {
            all.push('\0');
            all.push_str(v.entry());
            all.push('\0');
            all.push_str(text);
        }
        ModuleHash::of(&all, setting)
    }

    /// A loader that gives each pair's module from these texts, never from disk.
    pub fn loader(&self) -> ModuleLoader {
        let variants = self.variants.clone();
        ModuleLoader::new(move |want| {
            variants
                .iter()
                .find(|(v, _)| *v == want)
                .map(|(_, text)| text.clone())
                .ok_or_else(|| {
                    ComputeError(format!(
                        "{}: not built; run `cargo xtask build-kernel`",
                        want.wgsl_path()
                    ))
                })
        })
    }
}

/// The GPU's quad source on `device` (opened from `adapter`), its survey modules read once from `dir` ([`Modules`]),
/// compiled under `setting`, and the identity its quads are keyed on. `driver` is the driver's version where the
/// adapter reports none (Metal: the system's); an error where the modules are not built or the adapter cannot be keyed.
pub fn open_source(
    adapter: &wgpu::AdapterInfo,
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    dir: &std::path::Path,
    driver: Option<&str>,
    setting: FastMath,
) -> Result<Threaded, String> {
    let modules = Modules::read(dir)?;
    let reported = super::device::reported_driver(adapter);
    let driver = if reported.is_empty() {
        driver.unwrap_or_default().to_owned()
    } else {
        reported
    };
    let identity = Gpu::native(adapter, &driver, modules.hash(setting))?;
    let run =
        OnGpu::new(device, queue, &modules.base, modules.loader(), setting).map_err(|e| e.0)?;
    Ok(gpu_source(SurveyField::new(run), identity))
}

#[cfg(test)]
mod tests;
