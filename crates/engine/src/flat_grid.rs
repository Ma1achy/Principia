//! The flat grid: deep zoom's layer 0 on the GPU (deep_zoom §3; systems_architecture §5.5, "The shape"). Equal quads at
//! one depth cover the view, each `N × N` texels ([`QUAD_SIDE`], the register's `survey_quad_side`), and each is
//! dispatched as one workgroup of `N²` threads, one per texel, through the kernel's survey entry
//! (`kernel::stage::survey`). No texels-per-thread parameter exists: a thread marches one sample.
//!
//! **What the CPU does per frame** is form the records, write them, and dispatch. A record is a sample's starting state,
//! `(m, r, p)` evaluated on the CPU in f64 and narrowed once, and its stop index ([`FlatGrid::latent_records`]); the
//! GPU reads records and decodes nothing. A sample whose decode failed is written into its slot as `decode_failed`
//! before the first dispatch ([`Slots`]), so the march's gate skips it and the kernel reads no decode tag.
//!
//! **The buffers** ([`Survey`]): the records, the `SimState` slots (every copy, copy-major), the word buffer, a separate
//! allocation made only when symbolic features are on and freed without touching the slots
//! ([`Survey::free_words`]), and one `QuadReduction` per quad. The march writes each slot in place; there is no second
//! `SimState` buffer.
//!
//! **The dispatch** ([`plan`], [`Survey::run`]): copy `0..=E`, each the same survey pipeline with `copy_index` in its
//! own uniform, `quads` workgroups each, then the resolve pass, `⌈quads/64⌉` workgroups, the reduction buffer's only
//! writer. Before any of it the joint bound `horizon_steps × N_max ≤ 2³² − 1` is checked ([`survey_uniforms`]).
//!
//! **Domain** (pitfalls §10): one frame of one chart, its window, horizon and sim key held fixed.

use kernel::chart::Latent;
use kernel::decode::Ic;
use kernel::detect::collision::CollisionRadius;
use kernel::detect::t0::t0;
use kernel::driver::failure::decode_failed;
use kernel::driver::substep::NsubThresholds;
use kernel::generated::links::Defaults;
use kernel::payload::{SimStateBase, STATE_DECODE_FAILED};
use kernel::stage::decode::write_ic_at;
use kernel::stage::survey::{
    carried_words, fresh, record_words, state_words, store_state, ChunkUniforms, SurveyUniforms,
};
use ledger::constants::SURVEY_QUAD_SIDE;

use std::sync::{Mutex, OnceLock};

use crate::compute::{pipeline, ComputeError, ComputeKernel, ComputeShader};
use crate::contract::fast_math::FastMath;
use crate::contract::sim_config::{Integrator, Regularisation, SimConfig, Stepper, Window};
use crate::decode_dispatch::decode_only_with;
use crate::dispatch::validate::check_total_substeps;
use crate::field::FieldError;
use crate::first_slice::{narrow, MarchKey};
use crate::quad::QUAD_REDUCTION_SIZE;
use crate::variants::{plain_entry, ModuleLoader, SurveyVariant};

/// The quad side `N`, the register's `survey_quad_side`.
pub const QUAD_SIDE: u32 = SURVEY_QUAD_SIDE.number() as u32;

/// The texels of one quad and the threads of its workgroup, `N²`.
pub const QUAD_TEXELS: u32 = QUAD_SIDE * QUAD_SIDE;

/// The survey entry with symbolic features off, as naga names it.
pub const SURVEY_ENTRY: &str = "stage_survey_survey";

/// The survey entry with the word buffer bound.
pub const SURVEY_WORD_ENTRY: &str = "stage_survey_survey_word";

/// The chunked survey entry: [`SURVEY_ENTRY`] marching a bounded number of macro-steps per dispatch, with the carried
/// regularised state in a buffer of its own (`engine::field::CHUNK_SUBSTEPS`).
pub const SURVEY_CHUNK_ENTRY: &str = "stage_survey_survey_chunk";

/// The resolve pass's entry.
pub const RESOLVE_ENTRY: &str = "stage_survey_resolve";

/// One layer-0 quad: its centre `c` and half-width `h` in the window's `[0, 1]²`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct QuadCell {
    /// The centre.
    pub c: [f64; 2],
    /// The half-width.
    pub h: f64,
}

/// The layer-0 grid at one depth: `2^depth × 2^depth` equal quads covering the window, row by row from the bottom left,
/// so quad `q` is at column `q mod 2^depth`, row `q div 2^depth`.
#[derive(Clone, Debug, PartialEq)]
pub struct FlatGrid {
    /// The quads across, and up: `2^depth`.
    pub side: u32,
    /// Every quad.
    pub quads: Vec<QuadCell>,
}

impl FlatGrid {
    /// The grid at `depth`.
    pub fn new(depth: u32) -> Self {
        let side = 1u32 << depth;
        let h = 0.5 / f64::from(side);
        let quads = (0..side * side)
            .map(|q| QuadCell {
                c: [
                    (f64::from(q % side) + 0.5) / f64::from(side),
                    (f64::from(q / side) + 0.5) / f64::from(side),
                ],
                h,
            })
            .collect();
        FlatGrid { side, quads }
    }

    /// The samples in one copy, `N²` per quad.
    pub fn samples(&self) -> usize {
        self.quads.len() * QUAD_TEXELS as usize
    }

    /// The texels across the whole grid, and up: `N · 2^depth`.
    pub fn width(&self) -> usize {
        (self.side * QUAD_SIDE) as usize
    }

    /// The texel `(x, y)` of the whole grid that sample `i` is: lane `i mod N²` of quad `i div N²`, its column and row
    /// within the quad `lane mod N` and `lane div N`.
    pub fn texel(&self, i: usize) -> [usize; 2] {
        let (q, lane) = (i / QUAD_TEXELS as usize, i % QUAD_TEXELS as usize);
        let n = QUAD_SIDE as usize;
        let side = self.side as usize;
        [(q % side) * n + lane % n, (q / side) * n + lane / n]
    }

    /// The window point `(s, t)` of sample `i`: its texel's centre over the whole grid, `((x + ½)/W, (y + ½)/W)`,
    /// which lies inside its quad, `c ± h`. Formed from the texel, not from `c` and `h`, so it is bitwise the point
    /// a `W × W` field gives the same texel (`crate::first_slice::Quad::at`).
    pub fn point(&self, i: usize) -> [f64; 2] {
        let [x, y] = self.texel(i);
        let w = self.width() as f64;
        [(x as f64 + 0.5) / w, (y as f64 + 0.5) / w]
    }

    /// The sample of the whole grid's texel `(x, y)`: [`FlatGrid::texel`]'s inverse.
    pub fn sample_of(&self, x: usize, y: usize) -> usize {
        let n = QUAD_SIDE as usize;
        let q = (y / n) * self.side as usize + x / n;
        q * QUAD_TEXELS as usize + (y % n) * n + x % n
    }

    /// The records of copy 0 and their first slots on the latent chart `chart` over `window` under the sim key `sim`
    /// (its kernel variant), each sample decoded at f64 at its window point and narrowed once, its stop index
    /// `k_stop`.
    pub fn latent_records(
        &self,
        chart: &Latent<f32>,
        window: Window,
        sim: &SimConfig,
        radius: CollisionRadius,
        k_stop: u32,
    ) -> Result<Slots, ComputeError> {
        let mut out = Slots::with_capacity(self.samples());
        for i in 0..self.samples() {
            let [s, t] = self.point(i);
            let decoded =
                decode_only_with::<Latent<f32>, Defaults>(chart, window.at(s, t), sim, None)?;
            out.push(&narrow(&decoded.ic), decoded.degenerate, radius, k_stop);
        }
        Ok(out)
    }
}

/// Records and the slots they start in, sample by sample: the words [`Survey::new`] uploads.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Slots {
    /// [`record_words`] per sample: `(m, r, p)` then `k_stop`.
    pub records: Vec<u32>,
    /// [`state_words`] per sample: [`fresh`], or the decode's failed state.
    pub states: Vec<u32>,
}

impl Slots {
    /// Room for `n` samples.
    pub fn with_capacity(n: usize) -> Self {
        Slots {
            records: Vec::with_capacity(n * record_words()),
            states: Vec::with_capacity(n * state_words()),
        }
    }

    /// The samples held.
    pub fn len(&self) -> usize {
        self.records.len() / record_words()
    }

    /// Whether none is.
    pub fn is_empty(&self) -> bool {
        self.records.is_empty()
    }

    /// Appends the record `ic` with `k_stop`, and its slot: `decode_failed` with its detail where the dispatch-time
    /// label (`kernel::detect::t0`) of `ic` and its decode tag `degenerate` says so, otherwise [`fresh`]. A start
    /// already inside `r_coll` is left to the march, which labels it `collision` at `t_end_step = 0`.
    pub fn push(
        &mut self,
        ic: &Ic<f32>,
        degenerate: Option<kernel::decode::Degenerate>,
        radius: CollisionRadius,
        k_stop: u32,
    ) {
        let at = self.records.len();
        self.records.resize(at + record_words(), 0);
        write_ic_at(&mut self.records, at, ic);
        self.records[at + record_words() - 1] = k_stop;
        let start = t0(ic, degenerate, &radius);
        let slot: SimStateBase = if start.state == STATE_DECODE_FAILED {
            decode_failed(start.detail)
        } else {
            fresh()
        };
        let at = self.states.len();
        self.states.resize(at + state_words(), 0);
        store_state(&mut self.states, at, &slot);
    }

    /// The samples `range` of these: a batch of whole quads dispatched on its own.
    pub fn range(&self, range: std::ops::Range<usize>) -> Slots {
        let (r, s) = (record_words(), state_words());
        Slots {
            records: self.records[range.start * r..range.end * r].to_vec(),
            states: self.states[range.start * s..range.end * s].to_vec(),
        }
    }

    /// `copies + 1` copies of these samples, copy-major: what an ensemble with no copy offsets dispatches. The copy
    /// offsets are the baked variants' work; until then every copy starts where copy 0 does.
    pub fn repeated(&self, copies: u32) -> Slots {
        let n = copies as usize + 1;
        Slots {
            records: self.records.repeat(n),
            states: self.states.repeat(n),
        }
    }
}

/// The survey's uniform for copy `copy_index` of `samples` per copy, under `key`: the loop values, the collision
/// threshold and the stop option. An error where `horizon_steps × N_max` passes `2³² − 1`, which the exact
/// `total_substeps` u32 cannot hold (integrator_contract Part 5): the dispatch's bound, checked before anything is
/// dispatched. Don't turn it back into an assert: the key comes from a user's horizon.
pub fn survey_uniforms(
    key: &MarchKey,
    samples: u32,
    copy_index: u32,
) -> Result<SurveyUniforms, FieldError> {
    let l = &key.loop_values;
    check_total_substeps(l.horizon_steps, l.n_max)?;
    Ok(SurveyUniforms::new(
        l,
        key.radius,
        key.stop_on_escape,
        samples,
        copy_index,
    ))
}

/// One step of a frame's dispatch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// The survey pipeline over every quad, one workgroup each, for one copy.
    Survey {
        /// The copy, its uniform's `copy_index`.
        copy_index: u32,
        /// Workgroups: the quads.
        workgroups: u32,
    },
    /// The resolve pass, one lane per quad.
    Resolve {
        /// Workgroups: `⌈quads/64⌉`.
        workgroups: u32,
    },
}

/// A frame's dispatches for `quads` quads and `copies` copies beside copy 0, in order: one survey dispatch per copy,
/// then the resolve pass.
pub fn plan(quads: u32, copies: u32) -> Vec<Step> {
    let mut steps: Vec<Step> = (0..=copies)
        .map(|copy_index| Step::Survey {
            copy_index,
            workgroups: quads,
        })
        .collect();
    steps.push(Step::Resolve {
        workgroups: quads.div_ceil(QUAD_TEXELS),
    });
    steps
}

impl Step {
    /// The workgroups the step dispatches on `x`.
    pub fn workgroups(&self) -> u32 {
        match *self {
            Step::Survey { workgroups, .. } | Step::Resolve { workgroups } => workgroups,
        }
    }
}

/// `Err` where a step of `steps` dispatches more workgroups than the device's `max_per_dimension`
/// (`max_compute_workgroups_per_dimension`, 65535 by default): one workgroup per quad, so a grid past it is refused,
/// never dispatched short.
pub fn check_workgroups(steps: &[Step], max_per_dimension: u32) -> Result<(), ComputeError> {
    match steps.iter().find(|s| s.workgroups() > max_per_dimension) {
        Some(s) => Err(ComputeError(format!(
            "dispatch refused: {s:?} needs {} workgroups on x, past the device's {max_per_dimension}",
            s.workgroups()
        ))),
        None => Ok(()),
    }
}

/// One of the survey module's entries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Which {
    Survey,
    Resolve,
    Word,
    Chunk,
    /// The baked plain entry of a pair other than the default.
    Pair(Integrator),
}

impl Which {
    /// The plain survey entry that marches `integrator`: the default's own, or its pair's baked entry.
    fn plain(integrator: Integrator) -> Which {
        if integrator == Integrator::default() {
            Which::Survey
        } else {
            Which::Pair(integrator)
        }
    }

    fn entry(self) -> Result<&'static str, ComputeError> {
        Ok(match self {
            Which::Survey => SURVEY_ENTRY,
            Which::Resolve => RESOLVE_ENTRY,
            Which::Word => SURVEY_WORD_ENTRY,
            Which::Chunk => SURVEY_CHUNK_ENTRY,
            Which::Pair(integrator) => plain_entry(integrator).ok_or_else(|| {
                ComputeError(format!(
                    "the survey has no entry of {} × {}",
                    integrator.regularisation.label(),
                    integrator.stepper.label()
                ))
            })?,
        })
    }
}

/// The pairs the survey has an entry of: every regularisation with every stepper.
const PAIRS: usize = Regularisation::ALL.len() * Stepper::ALL.len();

/// The index of `integrator` among the [`PAIRS`].
fn pair_index(integrator: Integrator) -> usize {
    let r = Regularisation::ALL
        .iter()
        .position(|&r| r == integrator.regularisation)
        .unwrap_or(0);
    let s = Stepper::ALL
        .iter()
        .position(|&s| s == integrator.stepper)
        .unwrap_or(0);
    r * Stepper::ALL.len() + s
}

/// An entry's pipeline and the lock that keeps two threads from compiling it at once.
#[derive(Default)]
struct Slot {
    kernel: OnceLock<ComputeKernel>,
    making: Mutex<()>,
}

/// The survey's pipelines, each created on first use and then kept, and shareable across threads: a thread that wants an
/// entry another is compiling waits for it. Don't create entries up front: a pipeline is a full shader compile (the
/// survey's is the longest the GPU tests wait on), and a frame uses two of the four.
pub struct SurveyPipelines {
    device: wgpu::Device,
    /// The base module's text: given at [`SurveyPipelines::new`], or read from `modules` the first time an entry of
    /// the base module is made ([`SurveyPipelines::lazy`]).
    wgsl: OnceLock<String>,
    modules: ModuleLoader,
    setting: FastMath,
    slots: [Slot; 4],
    /// The baked entry of each pair other than the default, in [`pair_index`]'s order.
    pairs: [Slot; PAIRS],
}

impl SurveyPipelines {
    /// The pipelines from the base survey module `wgsl` (`target/spirv/survey.wgsl`: the default pair's entries, the
    /// resolve, the word buffer's and the chunked entry) and `modules`, which gives each other pair's own module when
    /// that pair is first marched, under the fast-math `setting`; none is created yet and no pair's module is read.
    pub fn new(
        device: &wgpu::Device,
        wgsl: &str,
        modules: ModuleLoader,
        setting: FastMath,
    ) -> Result<Self, ComputeError> {
        Ok(SurveyPipelines {
            device: device.clone(),
            wgsl: OnceLock::from(wgsl.to_owned()),
            modules,
            setting,
            slots: Default::default(),
            pairs: std::array::from_fn(|_| Slot::default()),
        })
    }

    /// Pipelines that read the base module from `modules` too, as the default pair's own module
    /// ([`SurveyVariant::wgsl_path`]), when an entry of it is first made: nothing is read before a pair is marched, and
    /// a pair's module is read only for that pair. Don't read the base here: the default pair may never be selected.
    pub fn lazy(device: &wgpu::Device, modules: ModuleLoader, setting: FastMath) -> Self {
        SurveyPipelines {
            device: device.clone(),
            wgsl: OnceLock::new(),
            modules,
            setting,
            slots: Default::default(),
            pairs: std::array::from_fn(|_| Slot::default()),
        }
    }

    /// The base module's text, read through the loader the first time where it was not given.
    fn base(&self) -> Result<&str, ComputeError> {
        if let Some(wgsl) = self.wgsl.get() {
            return Ok(wgsl);
        }
        let default = SurveyVariant::new(Integrator::default(), false)
            .map_err(|e| ComputeError(format!("no survey variant of {:?}", e.integrator)))?;
        let text = self.modules.load(default)?;
        Ok(self.wgsl.get_or_init(|| text))
    }

    /// Whether the module holds the chunked entry. A module built before the chunked entry existed has none; the
    /// chunked march is then unavailable, not an error for the unchunked survey.
    pub fn chunked(&self) -> bool {
        self.base()
            .is_ok_and(|wgsl| wgsl.contains(&format!("fn {SURVEY_CHUNK_ENTRY}(")))
    }

    /// How many entries have been created.
    pub fn created(&self) -> usize {
        self.slots
            .iter()
            .chain(&self.pairs)
            .filter(|s| s.kernel.get().is_some())
            .count()
    }

    fn slot(&self, which: Which) -> &Slot {
        match which {
            Which::Survey => &self.slots[0],
            Which::Resolve => &self.slots[1],
            Which::Word => &self.slots[2],
            Which::Chunk => &self.slots[3],
            Which::Pair(integrator) => &self.pairs[pair_index(integrator)],
        }
    }

    /// The entry's pipeline, created if no thread has.
    fn get(&self, which: Which) -> Result<&ComputeKernel, ComputeError> {
        let slot = self.slot(which);
        if let Some(kernel) = slot.kernel.get() {
            return Ok(kernel);
        }
        let _making = slot.making.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(kernel) = slot.kernel.get() {
            return Ok(kernel);
        }
        let entry = which.entry()?;
        let kernel = match which {
            Which::Pair(integrator) => {
                let variant = SurveyVariant::new(integrator, false).map_err(|e| {
                    ComputeError(format!("no survey variant of {:?}", e.integrator))
                })?;
                make_entry(
                    &self.device,
                    &self.modules.load(variant)?,
                    self.setting,
                    entry,
                )?
            }
            _ => make_entry(&self.device, self.base()?, self.setting, entry)?,
        };
        Ok(slot.kernel.get_or_init(|| kernel))
    }

    /// Creates the entries of `wanted` not yet created, each on its own thread: a software driver compiles an entry for
    /// minutes and entries do not depend on one another.
    fn prepare(&self, wanted: &[Which]) -> Result<(), ComputeError> {
        let mut missing: Vec<Which> = Vec::new();
        for &w in wanted {
            if self.slot(w).kernel.get().is_none() && !missing.contains(&w) {
                missing.push(w);
            }
        }
        match missing[..] {
            [] => Ok(()),
            [one] => self.get(one).map(drop),
            _ => std::thread::scope(|s| {
                let handles: Vec<_> = missing
                    .iter()
                    .map(|&w| s.spawn(move || self.get(w).map(drop)))
                    .collect();
                handles
                    .into_iter()
                    .try_for_each(|h| h.join().unwrap_or_else(|p| std::panic::resume_unwind(p)))
            }),
        }
    }

    /// The chunked entry's pipeline; `None` where the module has no such entry.
    fn chunk(&self) -> Result<Option<&ComputeKernel>, ComputeError> {
        if !self.chunked() {
            return Ok(None);
        }
        self.get(Which::Chunk).map(Some)
    }
}

fn make_entry(
    device: &wgpu::Device,
    wgsl: &str,
    setting: FastMath,
    entry: &str,
) -> Result<ComputeKernel, ComputeError> {
    pipeline(
        device,
        &ComputeShader {
            label: entry,
            wgsl,
            entry,
        },
        setting,
    )
}

/// What the chunked march adds to a [`Survey`]: the carried-state buffer, every copy's slot, and one uniform per copy
/// holding the chunk's work bound in substeps.
struct Chunking {
    carried: wgpu::Buffer,
    uniforms: Vec<wgpu::Buffer>,
}

/// One frame's buffers (the module's note).
pub struct Survey {
    quads: u32,
    copies: u32,
    records: wgpu::Buffer,
    states: wgpu::Buffer,
    words: Option<wgpu::Buffer>,
    reductions: wgpu::Buffer,
    thresholds: wgpu::Buffer,
    uniforms: Vec<wgpu::Buffer>,
    survey_uniforms: Vec<SurveyUniforms>,
    /// Each slot's stop index, from its record: what the chunked march's settled test reads.
    k_stops: Vec<u32>,
    resolve_uniform: wgpu::Buffer,
    chunking: Option<Chunking>,
    /// The pair the frame marches, the default until [`Survey::marching`] says otherwise.
    integrator: Integrator,
}

fn buffer(
    device: &wgpu::Device,
    label: &str,
    words: &[u32],
    usage: wgpu::BufferUsages,
) -> wgpu::Buffer {
    use wgpu::util::DeviceExt;
    let bytes: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
    device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some(label),
        contents: &bytes,
        usage,
    })
}

fn uniform_words(u: &SurveyUniforms) -> Vec<u32> {
    [u.key, u.slice].iter().flat_map(|r| r.to_array()).collect()
}

fn threshold_words(t: &NsubThresholds) -> Vec<u32> {
    t.rows.iter().flat_map(|r| r.to_array()).collect()
}

impl Survey {
    /// The buffers for `grid` under `key` with `copies` copies beside copy 0, from `slots`, which holds every copy's
    /// records and slots, copy-major ([`Slots::repeated`]); the word buffer allocated, empty, where `words`. Refused as
    /// [`survey_uniforms`] is.
    pub fn new(
        device: &wgpu::Device,
        grid: &FlatGrid,
        key: &MarchKey,
        copies: u32,
        slots: &Slots,
        words: bool,
    ) -> Result<Self, ComputeError> {
        let samples = grid.samples();
        let total = samples * (copies as usize + 1);
        if slots.len() != total {
            return Err(ComputeError(format!(
                "{} records for {total} slots ({samples} samples, {} copies)",
                slots.len(),
                copies + 1
            )));
        }
        let samples32 = u32::try_from(samples)
            .map_err(|_| ComputeError(format!("{samples} samples: more than a u32 counts")))?;
        let quads = grid.quads.len() as u32;
        let survey_uniforms: Vec<SurveyUniforms> = (0..=copies)
            .map(|k| survey_uniforms(key, samples32, k))
            .collect::<Result<_, _>>()?;
        let uniforms = survey_uniforms
            .iter()
            .map(|u| {
                buffer(
                    device,
                    "survey uniform",
                    &uniform_words(u),
                    wgpu::BufferUsages::UNIFORM,
                )
            })
            .collect();
        // The resolve pass's uniform, `kernel::stage::survey::ResolveUniforms`: the quads and the copies.
        let resolve = [quads, copies + 1, 0, 0];
        let rw = wgpu::BufferUsages::STORAGE
            .union(wgpu::BufferUsages::COPY_SRC)
            .union(wgpu::BufferUsages::COPY_DST);
        Ok(Survey {
            quads,
            copies,
            records: buffer(
                device,
                "survey records",
                &slots.records,
                wgpu::BufferUsages::STORAGE,
            ),
            states: buffer(device, "survey simstate", &slots.states, rw),
            words: words.then(|| {
                let empty = kernel::payload::fgw_pack([0; 4], 0);
                let w: Vec<u32> = (0..total).flat_map(|_| empty).collect();
                buffer(device, "survey words", &w, rw)
            }),
            reductions: buffer(
                device,
                "survey reductions",
                &vec![u32::MAX; quads as usize * QUAD_REDUCTION_SIZE / 4],
                rw,
            ),
            thresholds: buffer(
                device,
                "survey thresholds",
                &threshold_words(&key.loop_values.thresholds),
                wgpu::BufferUsages::UNIFORM,
            ),
            uniforms,
            survey_uniforms,
            k_stops: (0..total)
                .map(|i| kernel::stage::survey::read_record(&slots.records, i * record_words()).1)
                .collect(),
            resolve_uniform: buffer(
                device,
                "resolve uniform",
                &resolve,
                wgpu::BufferUsages::UNIFORM,
            ),
            chunking: None,
            integrator: Integrator::default(),
        })
    }

    /// Allocates the chunked march's buffers for a bound of `work` substeps a thread per dispatch: every sample's carried
    /// state, unregistered (all words 0), and one uniform per copy. The word buffer is not chunked: a symbolic frame runs
    /// [`Survey::run`].
    pub fn enable_chunking(
        &mut self,
        device: &wgpu::Device,
        work: u32,
    ) -> Result<(), ComputeError> {
        crate::field::dispatch::check_work(work)?;
        let rw = wgpu::BufferUsages::STORAGE
            .union(wgpu::BufferUsages::COPY_SRC)
            .union(wgpu::BufferUsages::COPY_DST);
        let slots = self.states.size() as usize / (state_words() * 4);
        let uniforms = self
            .survey_uniforms
            .iter()
            .map(|u| {
                let c = ChunkUniforms::new(u, work);
                let words: Vec<u32> = [c.key, c.slice, c.chunk]
                    .iter()
                    .flat_map(|r| r.to_array())
                    .collect();
                buffer(
                    device,
                    "survey chunk uniform",
                    &words,
                    wgpu::BufferUsages::UNIFORM,
                )
            })
            .collect();
        self.chunking = Some(Chunking {
            carried: buffer(
                device,
                "survey carried",
                &vec![0; slots * carried_words()],
                rw,
            ),
            uniforms,
        });
        Ok(())
    }

    /// Whether every slot of every copy is settled in `states` ([`kernel::stage::survey::slot_settled`]).
    fn settled(&self, states: &[u32]) -> bool {
        let n = self.survey_uniforms[0].samples() as usize;
        (0..self.k_stops.len()).all(|i| {
            let u = &self.survey_uniforms[i / n.max(1)];
            kernel::stage::survey::slot_settled(states, i * state_words(), self.k_stops[i], u)
        })
    }

    /// The chunked march: rounds of one submission each (every copy's chunk dispatch), the device waited on between
    /// them, so no one submission holds the device longer than a chunk, until every slot is settled; the slots are read
    /// back after each round to know. `after_round(rounds)` runs between rounds, the caller's chance to draw or stop
    /// (`false`). A thread stops a chunk at the first macro-step boundary after its bound of substeps
    /// ([`Survey::enable_chunking`]), so how many rounds a march takes is not known beforehand; each takes a macro-step
    /// of every unsettled slot, so the horizon's is the most. The resolve pass runs once, after the last round. Errors
    /// where [`Survey::enable_chunking`] was not called or the module has no chunked entry. Returns the rounds run.
    pub fn run_chunked(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        pipelines: &SurveyPipelines,
        mut after_round: impl FnMut(u32) -> bool,
    ) -> Result<u32, ComputeError> {
        let chunking = self
            .chunking
            .as_ref()
            .ok_or_else(|| ComputeError("run_chunked: enable_chunking was not called".into()))?;
        // The chunked entry carries the default pair's regularised state; no other pair has a chunked entry, so its whole
        // march is one dispatch, as the plain entries are.
        self.check_default_only("the chunked march")?;
        // Not before the guard below: preparing a module without the entry would compile a missing entry point.
        if pipelines.chunked() {
            pipelines.prepare(&[Which::Chunk, Which::Resolve])?;
        }
        let kernel = pipelines.chunk()?.ok_or_else(|| {
            ComputeError(format!(
                "run_chunked: the module has no {SURVEY_CHUNK_ENTRY}"
            ))
        })?;
        let rounds = plan(self.quads, self.copies);
        check_workgroups(
            &rounds,
            device.limits().max_compute_workgroups_per_dimension,
        )?;
        let most = self.survey_uniforms[0].key.y.max(1);
        let mut done = 0;
        while done < most {
            let mut encoder = device.create_command_encoder(&Default::default());
            for copy in 0..=self.copies {
                let mut pass = encoder.begin_compute_pass(&Default::default());
                let bindings = kernel.bind(
                    device,
                    &[&[
                        &chunking.uniforms[copy as usize],
                        &self.thresholds,
                        &self.records,
                        &self.states,
                        &chunking.carried,
                    ]],
                )?;
                kernel.set(&mut pass, &bindings);
                pass.dispatch_workgroups(self.quads, 1, 1);
            }
            queue.submit([encoder.finish()]);
            device
                .poll(wgpu::PollType::wait_indefinitely())
                .map_err(|e| ComputeError(format!("device poll failed: {e}")))?;
            done += 1;
            let states = self.states(device, queue)?;
            let carry_on = after_round(done);
            if self.settled(&states) || !carry_on {
                break;
            }
        }
        if let Some(&resolve) = rounds.last() {
            self.run_steps(device, queue, pipelines, &[resolve])?;
        }
        Ok(done)
    }

    /// The carried states' words, every copy, copy-major, where chunking is enabled.
    pub fn carried(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
    ) -> Result<Option<Vec<u32>>, ComputeError> {
        self.chunking
            .as_ref()
            .map(|c| read(device, queue, &c.carried))
            .transpose()
    }

    /// The frame marched by the pair `integrator`: [`SurveyPipelines`] dispatches that pair's baked entry. The word buffer
    /// and the chunked march are the default pair's alone ([`Survey::run_steps`], [`Survey::run_chunked`]).
    pub fn marching(mut self, integrator: Integrator) -> Self {
        self.integrator = integrator;
        self
    }

    /// Changes the pair the frame marches to `integrator`, restarting the march from the initial conditions: every slot is
    /// rewritten from `slots` (the frame's own, as [`Survey::new`] was given them) and the carried and reduced state
    /// cleared, so the next [`Survey::run`] is a fresh run of the new pair from `t = 0`. Don't change the pair with
    /// [`Survey::marching`] after a run: a slot the old pair finished is skipped by every later dispatch
    /// (`kernel::stage::survey::slot_finished`), so the new pair would return the old one's result. The same pair is not a
    /// change: the march is left where it is.
    pub fn restart_as(
        &mut self,
        queue: &wgpu::Queue,
        integrator: Integrator,
        slots: &Slots,
    ) -> Result<(), ComputeError> {
        if integrator == self.integrator {
            return Ok(());
        }
        let bytes =
            |words: &[u32]| -> Vec<u8> { words.iter().flat_map(|w| w.to_le_bytes()).collect() };
        if slots.states.len() as u64 * 4 != self.states.size() {
            return Err(ComputeError(format!(
                "{} state words for a frame of {} bytes",
                slots.states.len(),
                self.states.size()
            )));
        }
        queue.write_buffer(&self.states, 0, &bytes(&slots.states));
        if let Some(c) = &self.chunking {
            queue.write_buffer(&c.carried, 0, &vec![0u8; c.carried.size() as usize]);
        }
        queue.write_buffer(
            &self.reductions,
            0,
            &bytes(&vec![u32::MAX; self.reductions.size() as usize / 4]),
        );
        self.integrator = integrator;
        Ok(())
    }

    /// The pair the frame marches.
    pub fn integrator(&self) -> Integrator {
        self.integrator
    }

    /// Whether the word buffer is allocated.
    pub fn has_words(&self) -> bool {
        self.words.is_some()
    }

    /// Frees the word buffer, symbolic features off: the `SimState` buffer is not touched, and later frames dispatch
    /// the entry that binds no word buffer.
    pub fn free_words(&mut self) {
        if let Some(w) = self.words.take() {
            w.destroy();
        }
    }

    /// One frame: [`plan`]'s dispatches, in one submission, the survey entry that binds the word buffer where it is
    /// allocated. The uniforms were written at [`Survey::new`], so the frame writes nothing but the dispatch.
    pub fn run(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        pipelines: &SurveyPipelines,
    ) -> Result<(), ComputeError> {
        self.run_steps(device, queue, pipelines, &plan(self.quads, self.copies))
    }

    /// [`Survey::run`] with the dispatches `steps` in place of [`plan`]'s: for a test that leaves one out.
    pub fn run_steps(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        pipelines: &SurveyPipelines,
        steps: &[Step],
    ) -> Result<(), ComputeError> {
        check_workgroups(steps, device.limits().max_compute_workgroups_per_dimension)?;
        let survey = if self.words.is_some() {
            self.check_default_only("the word buffer")?;
            Which::Word
        } else {
            Which::plain(self.integrator)
        };
        let wanted: Vec<Which> = steps
            .iter()
            .map(|s| match s {
                Step::Survey { .. } => survey,
                Step::Resolve { .. } => Which::Resolve,
            })
            .collect();
        pipelines.prepare(&wanted)?;
        let mut encoder = device.create_command_encoder(&Default::default());
        for &step in steps {
            let mut pass = encoder.begin_compute_pass(&Default::default());
            match step {
                Step::Survey {
                    copy_index,
                    workgroups,
                } => {
                    let u = &self.uniforms[copy_index as usize];
                    let kernel = pipelines.get(survey)?;
                    let bindings = match &self.words {
                        Some(words) => kernel.bind(
                            device,
                            &[&[u, &self.thresholds, &self.records, &self.states, words]],
                        )?,
                        None => kernel.bind(
                            device,
                            &[&[u, &self.thresholds, &self.records, &self.states]],
                        )?,
                    };
                    kernel.set(&mut pass, &bindings);
                    pass.dispatch_workgroups(workgroups, 1, 1);
                }
                Step::Resolve { workgroups } => {
                    let resolve = pipelines.get(Which::Resolve)?;
                    let bindings =
                        resolve.bind(device, &[&[&self.resolve_uniform, &self.reductions]])?;
                    resolve.set(&mut pass, &bindings);
                    pass.dispatch_workgroups(workgroups, 1, 1);
                }
            }
        }
        queue.submit([encoder.finish()]);
        Ok(())
    }

    /// An error where the frame marches a pair other than the default, which has no entry of `what`.
    fn check_default_only(&self, what: &str) -> Result<(), ComputeError> {
        if self.integrator != Integrator::default() {
            return Err(ComputeError(format!(
                "{what} is baked for the default pair, and the frame marches another: {:?}",
                self.integrator
            )));
        }
        Ok(())
    }

    /// The `SimState` slots' words, every copy, copy-major.
    pub fn states(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
    ) -> Result<Vec<u32>, ComputeError> {
        read(device, queue, &self.states)
    }

    /// The word buffer's words, where it is allocated.
    pub fn words(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
    ) -> Result<Option<Vec<u32>>, ComputeError> {
        self.words
            .as_ref()
            .map(|w| read(device, queue, w))
            .transpose()
    }

    /// The `QuadReduction`s' words.
    pub fn reductions(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
    ) -> Result<Vec<u32>, ComputeError> {
        read(device, queue, &self.reductions)
    }

    /// The `SimState` buffer's size in bytes.
    pub fn state_bytes(&self) -> u64 {
        self.states.size()
    }
}

/// `b`'s words, read back.
fn read(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    b: &wgpu::Buffer,
) -> Result<Vec<u32>, ComputeError> {
    let readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("survey readback"),
        size: b.size(),
        usage: wgpu::BufferUsages::MAP_READ.union(wgpu::BufferUsages::COPY_DST),
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&Default::default());
    encoder.copy_buffer_to_buffer(b, 0, &readback, 0, b.size());
    queue.submit([encoder.finish()]);
    let slice = readback.slice(..);
    slice.map_async(wgpu::MapMode::Read, |r| r.expect("readback map failed"));
    device
        .poll(wgpu::PollType::wait_indefinitely())
        .map_err(|e| ComputeError(format!("device poll failed: {e}")))?;
    let view = slice
        .get_mapped_range()
        .map_err(|e| ComputeError(format!("readback range: {e:?}")))?;
    let words = view
        .as_chunks::<4>()
        .0
        .iter()
        .map(|c| u32::from_le_bytes(*c))
        .collect();
    Ok(words)
}
