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
//! **Nothing waits on the frame's thread.** The source is the march's own ([`Threaded`]): a job is submitted, polled and
//! cancelled without touching the device, and its worker reads the device back without holding it
//! ([`crate::dispatch::readback`]). A job is delivered unless it was cancelled, whatever plane it is of: which jobs the
//! view has left behind is the planner's to say ([`super::planner::superseded`]).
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
use ledger::constants::GPU_JOBS_IN_FLIGHT;

use super::device::{Device, Gpu, ModuleHash};
use super::march::Threaded;
use crate::checkerboard::Checker;
use crate::compute::ComputeError;
use crate::contract::sim_config::{EscapeRule, Integrator, SimConfig};
use crate::field::kept::check_landing;
use crate::field::{
    Cancel, Field, FieldBackend, FieldError, Kept, Marcher, Outcome, Record, Stored,
};
use crate::first_slice::{uniforms_for, MarchKey};
use crate::flat_grid::{
    cpu_rounds, cpu_rounds_on, survey_uniforms, Chunk, CpuSurvey, FlatGrid, Index, Slots, Survey,
    SurveyModes,
};
use crate::uniform_echo::{Echo, Pass, Words};
use crate::variants::{plain_lane, ModuleLoader};

/// The survey's slots after their march, every sample in slot order.
#[derive(Clone, Debug, PartialEq)]
pub struct Marched {
    /// [`state_words`] a slot.
    pub states: Vec<u32>,
    /// Four words a slot.
    pub words: Vec<u32>,
    /// The march's uniforms as what ran it received them.
    pub uniforms: Words,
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

    /// `slots` kept for a march that goes on landing by landing under `integrator`'s survey entry: the survey's
    /// buffers held where it runs, not yet marched.
    fn keep(
        &self,
        key: &MarchKey,
        integrator: Integrator,
        slots: Slots,
    ) -> Result<Box<dyn KeptRun>, FieldError>;
}

/// A survey kept between landings: its slots, marks and words stay where they run, so each landing goes on from the
/// last. A slot's stop is the horizon's top; the landing it stops at is the key's top, raised a landing at a time.
pub trait KeptRun: Send {
    /// Every slot marched on under `key`, the survey's key topped at the landing ([`topped`]), the words as they now
    /// stand; `None` where `cancel` was set first, every slot left at a landing it reached. `checker`, the uniform's
    /// checkerboard bits ([`kernel::stage::survey::SurveyUniforms::checkered`]), holds the slots off its phase that
    /// stand one landing behind.
    fn run_to(
        &mut self,
        key: &MarchKey,
        checker: Option<(u32, u32)>,
        cancel: &Cancel,
    ) -> Result<Option<Marched>, FieldError>;

    /// The bytes the survey holds where it runs.
    fn bytes(&self) -> usize;

    /// Each slot's carried regularised state zeroed in its mark, the landing, positions and the `marched` flag kept:
    /// the march then goes on from its stored record alone. A control's fault.
    #[cfg(feature = "controls")]
    fn forget_carried(&mut self) -> Result<(), FieldError>;

    /// The first `slots` slots' stop rewritten to landing `k`: with the horizon's key, the slots stop there under the
    /// horizon's loop values. A control's fault.
    #[cfg(feature = "controls")]
    fn restop(&mut self, slots: usize, k: u32);
}

/// The bytes a kept survey of `slots` slots holds: its `SimState` slots, records, marks and words.
fn survey_bytes(slots: usize) -> usize {
    slots * (state_words() + record_words() + kernel::stage::survey::mark_words() + 4) * 4
}

/// `marks` with every slot's carried state zeroed ([`KeptRun::forget_carried`]).
#[cfg(feature = "controls")]
fn zero_carried(marks: &mut [u32]) {
    let (stride, carried) = (
        kernel::stage::survey::mark_words(),
        kernel::stage::survey::carried_words(),
    );
    for slot in marks.chunks_mut(stride) {
        slot[..carried].fill(0);
    }
}

/// The survey on a wgpu device: the pipelines it holds are compiled on first use and kept.
pub struct OnGpu {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipelines: Arc<SurveyModes>,
    echo: Arc<Pass>,
}

impl OnGpu {
    /// The survey on `device` from the base module `wgsl` and the pairs' `modules`, each march compiled in its
    /// key's math mode.
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        wgsl: &str,
        modules: ModuleLoader,
    ) -> Result<Self, ComputeError> {
        Ok(Self {
            device: device.clone(),
            queue: queue.clone(),
            pipelines: Arc::new(SurveyModes::new(device, wgsl, modules)?),
            echo: Arc::default(),
        })
    }

    /// The pipelines of each math mode, those marched so far created.
    pub fn pipelines(&self) -> &SurveyModes {
        &self.pipelines
    }
}

fn pipeline(e: ComputeError) -> FieldError {
    FieldError::Pipeline(e.0)
}

/// Every slot of `survey` as its last round left it.
fn marched(
    survey: &Survey,
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    echo: &Pass,
) -> Result<Marched, FieldError> {
    let landing = survey
        .read_landing(device, queue, echo)
        .map_err(|e| FieldError::Readback(e.0))?;
    let words = landing
        .words
        .ok_or_else(|| FieldError::Readback("the survey kept no words".into()))?;
    Ok(Marched {
        states: landing.states,
        words,
        uniforms: landing.uniforms,
    })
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
                self.pipelines.of(key.fast_math),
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
        marched(&survey, &self.device, &self.queue, &self.echo).map(Some)
    }

    fn keep(
        &self,
        key: &MarchKey,
        integrator: Integrator,
        slots: Slots,
    ) -> Result<Box<dyn KeptRun>, FieldError> {
        let grid = flat_grid_of(slots.len());
        let survey = Survey::new(&self.device, &grid, key, 0, &slots, true)
            .map_err(pipeline)?
            .marching(integrator);
        Ok(Box::new(KeptOnGpu {
            device: self.device.clone(),
            queue: self.queue.clone(),
            pipelines: Arc::clone(&self.pipelines),
            echo: Arc::clone(&self.echo),
            survey,
            slots: slots.len(),
        }))
    }
}

/// A survey kept on a device.
struct KeptOnGpu {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipelines: Arc<SurveyModes>,
    echo: Arc<Pass>,
    survey: Survey,
    slots: usize,
}

impl KeptRun for KeptOnGpu {
    fn run_to(
        &mut self,
        key: &MarchKey,
        checker: Option<(u32, u32)>,
        cancel: &Cancel,
    ) -> Result<Option<Marched>, FieldError> {
        self.survey.retop(key, checker).map_err(pipeline)?;
        let mut stopped = cancel.is_set();
        if stopped {
            return Ok(None);
        }
        self.survey
            .rounds(
                &self.device,
                &self.queue,
                self.pipelines.of(key.fast_math),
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
        marched(&self.survey, &self.device, &self.queue, &self.echo).map(Some)
    }

    fn bytes(&self) -> usize {
        survey_bytes(self.slots)
    }

    #[cfg(feature = "controls")]
    fn forget_carried(&mut self) -> Result<(), FieldError> {
        let mut marks = self
            .survey
            .marks(&self.device, &self.queue)
            .map_err(|e| FieldError::Readback(e.0))?;
        zero_carried(&mut marks);
        self.survey.write_marks(&self.queue, &marks);
        Ok(())
    }

    #[cfg(feature = "controls")]
    fn restop(&mut self, slots: usize, k: u32) {
        self.survey.write_stops(&self.queue, slots, k);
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
            uniforms: Words::of_survey(&u, &key.loop_values.thresholds),
        }))
    }

    fn keep(
        &self,
        key: &MarchKey,
        integrator: Integrator,
        slots: Slots,
    ) -> Result<Box<dyn KeptRun>, FieldError> {
        let lane = plain_lane(integrator).ok_or_else(|| no_entry(integrator))?;
        let empty = kernel::payload::fgw_pack([0; 4], 0);
        let n = slots.len();
        Ok(Box::new(KeptOnCpu {
            lane,
            integrator,
            thresholds: key.loop_values.thresholds,
            buffers: CpuSurvey {
                states: slots.states.clone(),
                marks: vec![0; n * kernel::stage::survey::mark_words()],
                words: (0..n).flat_map(|_| empty).collect(),
            },
            slots,
        }))
    }
}

/// A survey's lanes kept on the host: [`OnCpu`]'s rounds, going on from the buffers the last landing left.
struct KeptOnCpu {
    lane: kernel::stage::survey_variants::PlainLane,
    integrator: Integrator,
    thresholds: kernel::driver::substep::NsubThresholds,
    slots: Slots,
    buffers: CpuSurvey,
}

impl KeptRun for KeptOnCpu {
    fn run_to(
        &mut self,
        key: &MarchKey,
        checker: Option<(u32, u32)>,
        cancel: &Cancel,
    ) -> Result<Option<Marched>, FieldError> {
        let u = Chunk::MARCH
            .applied_to(
                survey_uniforms(key, self.slots.len() as u32)?,
                self.integrator,
            )
            .marching_words(true)
            .checkered(checker);
        let mut stopped = cancel.is_set();
        if stopped {
            return Ok(None);
        }
        cpu_rounds_on(
            self.lane,
            &u,
            &self.thresholds,
            &self.slots,
            &mut self.buffers,
            |_, _| {
                stopped = cancel.is_set();
                !stopped
            },
        );
        Ok((!stopped).then(|| Marched {
            states: self.buffers.states.clone(),
            words: self.buffers.words.clone(),
            uniforms: Words::of_survey(&u, &self.thresholds),
        }))
    }

    fn bytes(&self) -> usize {
        survey_bytes(self.slots.len())
    }

    #[cfg(feature = "controls")]
    fn forget_carried(&mut self) -> Result<(), FieldError> {
        zero_carried(&mut self.buffers.marks);
        Ok(())
    }

    #[cfg(feature = "controls")]
    fn restop(&mut self, slots: usize, k: u32) {
        for s in 0..slots {
            self.slots.records[(s + 1) * record_words() - 1] = k;
        }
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
    /// A kept survey's carried states zeroed before every landing but its first ([`KeptRun::forget_carried`]).
    ForgetCarried,
    /// A kept survey's checkered landings dispatched with no parity in the uniform: every slot marches.
    IgnoreParity,
    /// A kept survey keeps a copy of each held texel's record on the host.
    StashHeld,
    /// A kept survey counts as marched only the texels on the landing's phase, not those a catch-up brought up.
    CountOnPhase,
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

    fn ignores_parity(&self) -> bool {
        #[cfg(feature = "controls")]
        return self.fault == Some(Fault::IgnoreParity);
        #[cfg(not(feature = "controls"))]
        false
    }

    fn forgets_carried(&self) -> bool {
        #[cfg(feature = "controls")]
        return self.fault == Some(Fault::ForgetCarried);
        #[cfg(not(feature = "controls"))]
        false
    }

    /// Copy `copy` of `sim`'s quad decoded once into slots whose stop is the horizon's top, and kept where `run` runs.
    fn keep(&self, sim: &SimConfig, size: [usize; 2], copy: u32) -> Result<SurveyKept, FieldError> {
        check_survey(sim)?;
        let marcher = Marcher::new(sim, size, true)?.at_copy(self.marched_copy(copy));
        let key = uniforms_for(sim)?;
        let n = marcher.len();
        let pool = crate::pool::shared().map_err(|e| FieldError::Pool(e.0))?;
        let decoded = pool.map(n, |i| marcher.start(i, 0))?;
        let mut slots = Slots::with_capacity(flat_grid_of(n).samples());
        for (ic, degenerate, _) in &decoded {
            slots.push(ic, *degenerate, key.radius, marcher.top());
        }
        pad(&mut slots, flat_grid_of(n).samples());
        let run = self.run.keep(&key, sim.integrator, slots)?;
        Ok(SurveyKept {
            run,
            marcher,
            texels: Vec::new(),
            marched: 0,
            descriptors: decoded.into_iter().map(|(_, _, d)| d).collect(),
            key,
            stands: None,
            reversed: self.reversed(),
            #[cfg(feature = "controls")]
            uncapped: self.uncapped(),
            ignore_landing: self.marched_landing(Some(0)).is_none(),
            forget: self.forgets_carried(),
            ignore_parity: self.ignores_parity(),
            #[cfg(feature = "controls")]
            stash: (self.fault == Some(Fault::StashHeld)).then(Vec::new),
            #[cfg(feature = "controls")]
            on_phase: self.fault == Some(Fault::CountOnPhase),
        })
    }
}

/// The survey's quad kept between landings ([`Kept`]): the decode and bookkeeping of [`SurveyField::stored_at`], the
/// march a [`KeptRun`] that goes on from the last landing, its key topped at each.
pub struct SurveyKept {
    run: Box<dyn KeptRun>,
    marcher: Marcher,
    /// Each texel's landing after the last landing reached, as the host set the parity: not read back from the device,
    /// whose records alone show what it marched. Empty before the first and after a cancel.
    texels: Vec<u32>,
    /// The texels the last landing moved, counted as the CPU's kept march counts them.
    marched: usize,
    descriptors: Vec<kernel::payload::ICDescriptor>,
    /// The horizon's key: each landing tops it.
    key: MarchKey,
    stands: Option<u32>,
    reversed: bool,
    #[cfg(feature = "controls")]
    uncapped: bool,
    ignore_landing: bool,
    forget: bool,
    ignore_parity: bool,
    /// The held texels' records, under the stash fault.
    #[cfg(feature = "controls")]
    stash: Option<Vec<Record>>,
    /// The fault that counts only the texels on the phase as marched.
    #[cfg(feature = "controls")]
    on_phase: bool,
}

impl SurveyKept {
    /// The bytes the stash fault holds; none otherwise.
    fn stashed(&self) -> usize {
        #[cfg(feature = "controls")]
        if let Some(stash) = &self.stash {
            return stash.capacity() * size_of::<Record>();
        }
        0
    }
}

impl Kept for SurveyKept {
    fn stands(&self) -> Option<u32> {
        self.stands
    }

    fn top(&self) -> u32 {
        self.marcher.top()
    }

    fn to_checkered(
        &mut self,
        landing: Option<u32>,
        checker: Option<Checker>,
        cancel: &Cancel,
    ) -> Result<Option<Stored>, FieldError> {
        let landing = if self.ignore_landing { None } else { landing };
        let checker = checker.filter(|_| landing.is_some_and(|k| k > 0));
        let at = landing.unwrap_or(self.top());
        check_landing(self.stands, self.top(), at)?;
        if self.forget && self.stands.is_some() {
            #[cfg(feature = "controls")]
            self.run.forget_carried()?;
        }
        self.stands = Some(at);
        // The device holds a slot off the phase only where its mark stands exactly one landing behind
        // (`slot_settled`), so a texel to be held that stands further back (a copy marched from 0, a landing skipped, a
        // cancel the host can't see into) is first brought to the landing before, unchecked: then every texel ends on
        // its phase's landing. A texel on its phase marches to the landing from wherever it stands, so in a steady walk
        // (the held half one landing behind, coming round to march) there is nothing to bring up and no second pass.
        let known = std::mem::take(&mut self.texels);
        let behind = |c: Checker, before: u32| {
            known.len() != self.descriptors.len()
                || known
                    .iter()
                    .enumerate()
                    .any(|(i, &t)| !c.marches(i) && t < before)
        };
        if let Some(before) = checker
            .zip(at.checked_sub(1))
            .filter(|&(c, b)| behind(c, b))
            .map(|(_, b)| b)
        {
            if self
                .run
                .run_to(&topped(self.key, before)?, None, cancel)?
                .is_none()
            {
                return Ok(None);
            }
        }
        // `None` marches under the horizon's own key, as `stored_at` does: its tick may sit short of the top landing's.
        let key = match landing {
            // The fault: the slots stop at the landing under the horizon's loop values, as `stored_at`'s do.
            #[cfg(feature = "controls")]
            Some(top) if self.uncapped => {
                self.run.restop(self.descriptors.len(), top);
                self.key
            }
            Some(top) => topped(self.key, top)?,
            None => self.key,
        };
        let parity = checker.filter(|_| !self.ignore_parity).map(|c| c.uniform());
        let Some(marched) = self.run.run_to(&key, parity, cancel)? else {
            return Ok(None);
        };
        let n = self.descriptors.len();
        self.texels = (0..n)
            .map(|i| match checker {
                Some(c) if !c.marches(i) => at - 1,
                _ => at,
            })
            .collect();
        // Every texel that moved, as the CPU counts: a held texel a catch-up brought up counts too. After a cancel the
        // host can't see where the slots stopped, so every texel counts.
        let fresh = known.len() != n;
        self.marched = self
            .texels
            .iter()
            .enumerate()
            .filter(|&(i, &t)| fresh || known[i] < t)
            .count();
        #[cfg(feature = "controls")]
        if self.on_phase {
            self.marched = self.texels.iter().filter(|&&k| k == at).count();
        }
        let (mut outcomes, mut records) = (Vec::with_capacity(n), Vec::with_capacity(n));
        for (i, descriptor) in self.descriptors.iter().enumerate() {
            let s = if self.reversed { n - 1 - i } else { i };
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
        #[cfg(feature = "controls")]
        if let Some(stash) = self.stash.as_mut() {
            stash.extend((0..n).filter(|&i| self.texels[i] < at).map(|i| records[i]));
        }
        let stored = match landing {
            Some(k) => self.marcher.stored_on(k, outcomes, records)?,
            None => self.marcher.stored(outcomes, records)?,
        };
        Ok(Some(echoed(stored, &key, marched.uniforms)))
    }

    fn texels(&self) -> &[u32] {
        &self.texels
    }

    fn marched(&self) -> usize {
        self.marched
    }

    fn bytes(&self) -> usize {
        size_of::<Self>()
            + self.descriptors.len() * size_of::<kernel::payload::ICDescriptor>()
            + self.texels.capacity() * size_of::<u32>()
            + self.run.bytes()
            + self.stashed()
    }
}

/// `stored` with the uniforms of the survey that marched it: `key`'s, and `received`, what ran it was given.
fn echoed(stored: Stored, key: &MarchKey, received: Words) -> Stored {
    Stored {
        echo: Some(Arc::new(Echo {
            sent: Words::of_key(key),
            received,
        })),
        ..stored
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
    fn skips_outside(&self, sim: &SimConfig) -> bool {
        check_survey(sim).is_ok()
    }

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
        let decoded = pool.map(n, |i| marcher.start(i, 0))?;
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
        let stored = marcher.stored(outcomes, records)?;
        Ok(Some(echoed(stored, &key, marched.uniforms)))
    }

    fn kept(
        &self,
        sim: &SimConfig,
        size: [usize; 2],
        copy: u32,
    ) -> Option<Result<Box<dyn Kept>, FieldError>> {
        Some(
            self.keep(sim, size, copy)
                .map(|k| Box::new(k) as Box<dyn Kept>),
        )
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

/// The quad source over `field`, keyed on `device`: the register's number of quads marched at once, a worker each, the
/// rest waiting off the device, where a cancel costs nothing. While one quad's round is read back the others' are on
/// the device.
pub fn gpu_source<R: SurveyRun + 'static>(field: SurveyField<R>, device: Device) -> Threaded {
    let in_flight = GPU_JOBS_IN_FLIGHT.number() as usize;
    Threaded::keyed(Arc::new(field), in_flight, device)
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

    /// The hash of every module: the base, then each pair's entry and text, so a pair's module rebuilt
    /// with the base unchanged is another module.
    pub fn hash(&self) -> ModuleHash {
        let mut all = self.base.clone();
        for (v, text) in &self.variants {
            all.push('\0');
            all.push_str(v.entry());
            all.push('\0');
            all.push_str(text);
        }
        ModuleHash::of(&all)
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
/// and the identity its quads are keyed on. `driver` is the driver's version where the
/// adapter reports none (Metal: the system's); an error where the modules are not built or the adapter cannot be keyed.
pub fn open_source(
    adapter: &wgpu::AdapterInfo,
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    dir: &std::path::Path,
    driver: Option<&str>,
) -> Result<Threaded, String> {
    let modules = Modules::read(dir)?;
    let reported = super::device::reported_driver(adapter);
    let driver = if reported.is_empty() {
        driver.unwrap_or_default().to_owned()
    } else {
        reported
    };
    let identity = Gpu::native(adapter, &driver, modules.hash())?;
    let run = OnGpu::new(device, queue, &modules.base, modules.loader()).map_err(|e| e.0)?;
    Ok(gpu_source(SurveyField::new(run), identity))
}

#[cfg(test)]
#[path = "gpu/tests/queue.rs"]
mod queue_tests;
#[cfg(test)]
mod tests;
