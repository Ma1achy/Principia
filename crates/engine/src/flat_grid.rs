//! The flat grid: deep zoom's layer 0 on the GPU (deep_zoom §3; systems_architecture §5.5, "The shape"). Equal quads at
//! one depth cover the view, each `N × N` texels ([`QUAD_SIDE`], the register's `survey_quad_side`), each sample one
//! slot marched by one thread through the pair's march entry (`kernel::stage::survey`). No texels-per-thread parameter
//! exists: a thread marches one sample.
//!
//! **What the CPU does per frame** is form the records, write them, and dispatch. A record is a sample's starting state,
//! `(m, r, p)` evaluated on the CPU in f64 and narrowed once, and its stop index in landings ([`FlatGrid::latent_records`]);
//! the GPU reads records and decodes nothing. A sample whose decode failed is written into its slot as `decode_failed`
//! before the first dispatch ([`Slots`]), so the march's gate skips it and the kernel reads no decode tag.
//!
//! **The buffers** ([`Survey`]): the records, the `SimState` slots (every copy, copy-major), the marks (each slot's
//! carried state and where its march stopped), the word buffer, a separate allocation made only when symbolic features
//! are on and freed without touching the slots ([`Survey::free_words`]), the live-slot list, and one `QuadReduction` per
//! quad. The march writes each slot in place; there is no second `SimState` buffer.
//!
//! **The dispatch** ([`Survey::rounds`]): rounds, each one chunk of the march (at most so many intervals, ended at the
//! first landing past at most `CHUNK_WORK` units of work, [`Chunk`]) of the slots the live-slot list holds, one dispatch per tile of [`DEFAULT_TILE`] slots, the tiles one after
//! another; then the list rebuilt on the GPU and its total read back, four bytes, until it is 0. The resolve pass runs
//! after the last round, `⌈quads/64⌉` workgroups, the reduction buffer's only writer. Before any of it the joint bound
//! `horizon_steps × N_max ≤ 2³² − 1` is checked ([`survey_uniforms`]).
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
    blocks, fresh, mark_words, record_words, segment_at, segment_words, state_words, store_state,
    SurveyUniforms,
};
use ledger::constants::{SURVEY_QUAD_SIDE, SURVEY_TILE_SIDE};

use std::sync::{Mutex, OnceLock};

use crate::compute::{pipeline, ComputeError, ComputeKernel, ComputeShader, Range};
use crate::contract::fast_math::FastMath;
use crate::contract::sim_config::{Integrator, Regularisation, SimConfig, Stepper, Window};
use crate::decode_dispatch::decode_only_with;
use crate::dispatch::readback::Readback;
use crate::dispatch::validate::check_total_substeps;
use crate::field::{call_work, FieldError, CHUNK_WORK};
use crate::first_slice::{narrow, MarchKey};
use crate::quadtree::QUAD_REDUCTION_SIZE;
use crate::uniform_echo;
use crate::variants::{plain_entry, ModuleLoader, SurveyVariant};

/// The quad side `N`, the register's `survey_quad_side`.
pub const QUAD_SIDE: u32 = SURVEY_QUAD_SIDE.number() as u32;

/// The texels of one quad and the threads of its workgroup, `N²`.
pub const QUAD_TEXELS: u32 = QUAD_SIDE * QUAD_SIDE;

/// The list's count pass, as naga names it.
pub const COUNT_ENTRY: &str = "stage_survey_compact_count";

/// The list's scan.
pub const SCAN_ENTRY: &str = "stage_survey_compact_scan";

/// The list's scatter pass.
pub const SCATTER_ENTRY: &str = "stage_survey_compact_scatter";

/// The default pair's march entry, in the base module.
pub const SURVEY_ENTRY: &str = "stage_survey_variants_survey_heggie_rk4_plain";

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

/// The slots of one tile by default: each march dispatch covers one tile's segment of the live-slot list, the tiles one
/// after another, so the threads in flight at once are a tile's at most.
pub const DEFAULT_TILE: u32 = TILE_SIDE * TILE_SIDE;

/// The side of a default tile, `ledger::constants::SURVEY_TILE_SIDE`.
pub const TILE_SIDE: u32 = SURVEY_TILE_SIDE.number() as u32;

/// The survey's uniform for `slots` slots in tiles of [`DEFAULT_TILE`] under `key`: the loop values (`kernel::driver::march`'s,
/// at the key's `Δ_sync` and the default `η`), the collision threshold and the stop option; [`Survey::rounds`] sets the chunk. An error
/// where `horizon_steps × N_max` passes `2³² − 1`, which the exact `total_substeps` u32 cannot hold (integrator_contract
/// Part 5): the dispatch's bound, checked before anything is dispatched. Don't turn it back into an assert: the key comes
/// from a user's horizon.
pub fn survey_uniforms(key: &MarchKey, slots: u32) -> Result<SurveyUniforms, FieldError> {
    let l = &key.loop_values;
    check_total_substeps(l.horizon_steps, l.n_max)?;
    Ok(SurveyUniforms::new(
        &key.loop_uniforms(),
        key.radius,
        key.stop_on_escape,
        slots,
        DEFAULT_TILE,
    ))
}

/// A tile of `tile` slots on a device of at most `limit` workgroups a dimension: a positive multiple of 64 whose march
/// dispatch, one workgroup per 64 slots, is within the limit. The list's passes and the resolve are far inside it.
pub fn check_tile(tile: u32, limit: u32) -> Result<(), ComputeError> {
    if tile == 0 || !tile.is_multiple_of(64) {
        return Err(ComputeError(format!(
            "a tile of {tile} slots: a positive multiple of 64"
        )));
    }
    if tile / 64 > limit {
        return Err(ComputeError(format!(
            "dispatch refused: a tile of {tile} slots is {} workgroups, past the device's {limit}",
            tile / 64
        )));
    }
    Ok(())
}

/// Which slots a round's march dispatch is given.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Index {
    /// The live-slot list the GPU built after the last round: the slots still to march, in slot order.
    Compacted,
    /// Every slot, in slot order: each lane's own gate skips the settled ones.
    Every,
    /// Every slot through a map: lane `j` of the tiles' segments marches slot `map[j]`. A permutation of the slots
    /// marches what [`Index::Every`] marches; anything else is a test's fault.
    Mapped(Vec<u32>),
}

/// One of the survey module's entries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Which {
    /// The march entry of a pair: the default's in the base module, any other's in its own.
    March(Integrator),
    Count,
    Scan,
    Scatter,
    Resolve,
}

impl Which {
    fn entry(self) -> Result<&'static str, ComputeError> {
        Ok(match self {
            Which::Count => COUNT_ENTRY,
            Which::Scan => SCAN_ENTRY,
            Which::Scatter => SCATTER_ENTRY,
            Which::Resolve => RESOLVE_ENTRY,
            Which::March(integrator) => plain_entry(integrator).ok_or_else(|| {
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

/// The survey's pipelines under each compute math mode, one set a mode: a march binds its key's
/// ([`MarchKey::fast_math`]), so a change of mode never runs code compiled with the other. A mode no march asks for
/// compiles nothing.
pub struct SurveyModes {
    off: SurveyPipelines,
    on: SurveyPipelines,
}

impl SurveyModes {
    /// Both modes' pipelines from the base survey module `wgsl` and the pairs' `modules`; none is created yet.
    pub fn new(
        device: &wgpu::Device,
        wgsl: &str,
        modules: ModuleLoader,
    ) -> Result<Self, ComputeError> {
        Ok(Self {
            off: SurveyPipelines::new(device, wgsl, modules.clone(), FastMath::Off)?,
            on: SurveyPipelines::new(device, wgsl, modules, FastMath::On)?,
        })
    }

    /// The pipelines compiled with `mode`.
    pub fn of(&self, mode: FastMath) -> &SurveyPipelines {
        match mode {
            FastMath::Off => &self.off,
            FastMath::On => &self.on,
        }
    }
}

/// The survey's pipelines, each created on first use and then kept, and shareable across threads: a thread that wants an
/// entry another is compiling waits for it. Don't create entries up front: a pipeline is a full shader compile (the
/// march's is the longest the GPU tests wait on), and a frame uses the march, the list's three passes and the resolve.
pub struct SurveyPipelines {
    device: wgpu::Device,
    wgsl: String,
    modules: ModuleLoader,
    setting: FastMath,
    /// The list's three passes and the resolve, in [`Which`]'s order.
    slots: [Slot; 4],
    /// The march entry of each pair, in [`pair_index`]'s order.
    pairs: [Slot; PAIRS],
}

impl SurveyPipelines {
    /// The pipelines from the base survey module `wgsl` (`target/spirv/survey.wgsl`: the default pair's march, the list's
    /// passes and the resolve) and `modules`, which gives each other pair's own module when that pair is first marched,
    /// under the fast-math `setting`; none is created yet and no pair's module is read.
    pub fn new(
        device: &wgpu::Device,
        wgsl: &str,
        modules: ModuleLoader,
        setting: FastMath,
    ) -> Result<Self, ComputeError> {
        Ok(SurveyPipelines {
            device: device.clone(),
            wgsl: wgsl.to_owned(),
            modules,
            setting,
            slots: Default::default(),
            pairs: std::array::from_fn(|_| Slot::default()),
        })
    }

    /// The math mode they are compiled with.
    pub fn setting(&self) -> FastMath {
        self.setting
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
            Which::Count => &self.slots[0],
            Which::Scan => &self.slots[1],
            Which::Scatter => &self.slots[2],
            Which::Resolve => &self.slots[3],
            Which::March(integrator) => &self.pairs[pair_index(integrator)],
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
            Which::March(integrator) if integrator != Integrator::default() => {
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
            _ => make_entry(&self.device, &self.wgsl, self.setting, entry)?,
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
}

impl SurveyPipelines {
    /// Creates the march entries of `pairs` not yet created, concurrently: what a caller that marches several pairs
    /// waits on once.
    pub fn prepare_marches(&self, pairs: &[Integrator]) -> Result<(), ComputeError> {
        let wanted: Vec<Which> = pairs.iter().map(|&i| Which::March(i)).collect();
        self.prepare(&wanted)
    }

    /// Creates every entry a frame of `integrator` runs ([`Survey::run`]) not yet created, concurrently: its march, the
    /// list's three passes and the resolve. A caller that times a frame calls this first, so the time is the dispatches'
    /// and not the compiles'.
    pub fn prepare_frame(&self, integrator: Integrator) -> Result<(), ComputeError> {
        self.prepare(&[
            Which::March(integrator),
            Which::Count,
            Which::Scan,
            Which::Scatter,
            Which::Resolve,
        ])
    }
}

/// `entry`'s pipeline from the module `wgsl`, under the fast-math `setting`.
pub fn make_entry(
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

/// One frame's buffers (the module's note).
pub struct Survey {
    quads: u32,
    uniform: SurveyUniforms,
    uniform_buffer: wgpu::Buffer,
    records: wgpu::Buffer,
    states: wgpu::Buffer,
    marks: wgpu::Buffer,
    /// The word buffer where symbolic features are on, else a stand-in no lane reads.
    words: wgpu::Buffer,
    words_on: bool,
    reductions: wgpu::Buffer,
    thresholds: wgpu::Buffer,
    /// The per-block counts, then offsets, of the list's passes.
    counts: wgpu::Buffer,
    /// The live-slot list the passes build.
    list: wgpu::Buffer,
    /// A list the host writes for [`Index::Every`] and [`Index::Mapped`].
    fixed: wgpu::Buffer,
    resolve_uniform: wgpu::Buffer,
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

fn bytes(words: &[u32]) -> Vec<u8> {
    words.iter().flat_map(|w| w.to_le_bytes()).collect()
}

fn uniform_words(u: &SurveyUniforms) -> Vec<u32> {
    [u.key, u.slice, u.chunk, u.sync]
        .iter()
        .flat_map(|r| r.to_array())
        .collect()
}

fn threshold_words(t: &NsubThresholds) -> Vec<u32> {
    t.rows.iter().flat_map(|r| r.to_array()).collect()
}

/// The tiles of `slots` slots in tiles of `tile`.
fn tiles(slots: u32, tile: u32) -> u32 {
    slots.div_ceil(tile)
}

/// A list's words for `slots` slots in tiles of `tile` (the module's note in `kernel::stage::survey`).
fn list_words(slots: u32, tile: u32) -> usize {
    segment_at(tiles(slots, tile), tile)
}

/// The list giving lane `j` of the tiles' segments the slot `map[j]`, every segment full: what [`Index::Every`] and
/// [`Index::Mapped`] dispatch.
fn mapped_list(map: &[u32], tile: u32) -> Vec<u32> {
    let slots = map.len() as u32;
    let mut list = vec![0; list_words(slots, tile)];
    list[0] = slots;
    for t in 0..tiles(slots, tile) {
        let at = segment_at(t, tile);
        let first = (t * tile) as usize;
        let here = map[first..map.len().min(first + tile as usize)].to_vec();
        list[at] = (here.len() as u32).div_ceil(64);
        list[at + 1] = 1;
        list[at + 2] = 1;
        list[at + 3] = here.len() as u32;
        list[at + 4..at + 4 + here.len()].copy_from_slice(&here);
    }
    list
}

impl Survey {
    /// The buffers for `grid` under `key` with `copies` copies beside copy 0, from `slots`, which holds every copy's
    /// records and slots, copy-major ([`Slots::repeated`]), in tiles of [`DEFAULT_TILE`]; the word buffer allocated,
    /// empty, where `words`. Refused as [`survey_uniforms`] is.
    pub fn new(
        device: &wgpu::Device,
        grid: &FlatGrid,
        key: &MarchKey,
        copies: u32,
        slots: &Slots,
        words: bool,
    ) -> Result<Self, ComputeError> {
        Self::tiled(device, grid, key, copies, slots, words, DEFAULT_TILE)
    }

    /// [`Survey::new`] in tiles of `tile` slots, a positive multiple of 64.
    pub fn tiled(
        device: &wgpu::Device,
        grid: &FlatGrid,
        key: &MarchKey,
        copies: u32,
        slots: &Slots,
        words: bool,
        tile: u32,
    ) -> Result<Self, ComputeError> {
        check_tile(tile, device.limits().max_compute_workgroups_per_dimension)?;
        let samples = grid.samples();
        let total = samples * (copies as usize + 1);
        if slots.len() != total {
            return Err(ComputeError(format!(
                "{} records for {total} slots ({samples} samples, {} copies)",
                slots.len(),
                copies + 1
            )));
        }
        let n = u32::try_from(total)
            .map_err(|_| ComputeError(format!("{total} slots: more than a u32 counts")))?;
        let quads = grid.quads.len() as u32;
        let uniform = survey_uniforms(key, n)
            .map_err(|e| ComputeError(e.to_string()))?
            .tiled(tile)
            .marching_words(words);
        let rw = wgpu::BufferUsages::STORAGE
            .union(wgpu::BufferUsages::COPY_SRC)
            .union(wgpu::BufferUsages::COPY_DST);
        let listed = rw.union(wgpu::BufferUsages::INDIRECT);
        let empty = kernel::payload::fgw_pack([0; 4], 0);
        let word_slots = if words { total } else { 1 };
        let every: Vec<u32> = (0..n).collect();
        Ok(Survey {
            quads,
            uniform,
            uniform_buffer: buffer(
                device,
                "survey uniform",
                &uniform_words(&uniform),
                wgpu::BufferUsages::UNIFORM.union(wgpu::BufferUsages::COPY_DST),
            ),
            records: buffer(
                device,
                "survey records",
                &slots.records,
                wgpu::BufferUsages::STORAGE.union(wgpu::BufferUsages::COPY_DST),
            ),
            states: buffer(device, "survey simstate", &slots.states, rw),
            marks: buffer(device, "survey marks", &vec![0; total * mark_words()], rw),
            words: buffer(
                device,
                "survey words",
                &(0..word_slots).flat_map(|_| empty).collect::<Vec<_>>(),
                rw,
            ),
            words_on: words,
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
            counts: buffer(
                device,
                "survey block counts",
                &vec![0; blocks(n) as usize],
                rw,
            ),
            list: buffer(
                device,
                "survey live slots",
                &vec![0; list_words(n, tile)],
                listed,
            ),
            fixed: buffer(
                device,
                "survey fixed slots",
                &mapped_list(&every, tile),
                listed,
            ),
            resolve_uniform: buffer(
                device,
                "resolve uniform",
                &[quads, copies + 1, 0, 0],
                wgpu::BufferUsages::UNIFORM,
            ),
            integrator: Integrator::default(),
        })
    }

    /// The frame marched by the pair `integrator`: [`SurveyPipelines`] dispatches that pair's entry.
    pub fn marching(mut self, integrator: Integrator) -> Self {
        self.integrator = integrator;
        self
    }

    /// Changes the pair the frame marches to `integrator`, restarting the march from the initial conditions: every slot is
    /// rewritten from `slots` (the frame's own, as [`Survey::new`] was given them), the marks, the words and the reduced
    /// state cleared, so the next run is a fresh run of the new pair from `t = 0`. Don't change the pair with
    /// [`Survey::marching`] after a run: a slot the old pair finished is settled for every later round, so the new pair
    /// would return the old one's result. The same pair is not a change: the march is left where it is.
    pub fn restart_as(
        &mut self,
        queue: &wgpu::Queue,
        integrator: Integrator,
        slots: &Slots,
    ) -> Result<(), ComputeError> {
        if integrator == self.integrator {
            return Ok(());
        }
        if slots.states.len() as u64 * 4 != self.states.size() {
            return Err(ComputeError(format!(
                "{} state words for a frame of {} bytes",
                slots.states.len(),
                self.states.size()
            )));
        }
        queue.write_buffer(&self.states, 0, &bytes(&slots.states));
        queue.write_buffer(&self.marks, 0, &vec![0u8; self.marks.size() as usize]);
        let empty = kernel::payload::fgw_pack([0; 4], 0);
        let words: Vec<u32> = (0..self.words.size() / 16).flat_map(|_| empty).collect();
        queue.write_buffer(&self.words, 0, &bytes(&words));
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
        self.words_on
    }

    /// Frees the word buffer, symbolic features off: the `SimState` buffer is not touched, and later rounds march no
    /// word.
    pub fn free_words(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        if self.words_on {
            self.words.destroy();
            let empty = kernel::payload::fgw_pack([0; 4], 0);
            self.words = buffer(
                device,
                "survey words",
                &empty,
                wgpu::BufferUsages::STORAGE.union(wgpu::BufferUsages::COPY_DST),
            );
            self.words_on = false;
            self.uniform = self.uniform.marching_words(false);
            self.send(queue, &self.uniform);
        }
    }

    /// The frame to the end of every slot's march, then the resolve pass: [`Survey::march`] then [`Survey::resolve`].
    pub fn run(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        pipelines: &SurveyPipelines,
    ) -> Result<(), ComputeError> {
        self.march(device, queue, pipelines)?;
        self.resolve(device, queue, pipelines)
    }

    /// Every slot marched to its end: rounds of the register's chunk ([`Chunk::MARCH`]) over the live-slot list until none
    /// is live. Returns the rounds run.
    pub fn march(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        pipelines: &SurveyPipelines,
    ) -> Result<u32, ComputeError> {
        self.rounds(
            device,
            queue,
            pipelines,
            Chunk::MARCH,
            &Index::Compacted,
            None,
            |_, _| true,
        )
    }

    /// The chunked march: [`Survey::rounds`] at `chunk` over the live-slot list, then the resolve pass. Returns the
    /// rounds run.
    pub fn run_chunked(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        pipelines: &SurveyPipelines,
        chunk: Chunk,
        after_round: impl FnMut(u32, u32) -> bool,
    ) -> Result<u32, ComputeError> {
        let rounds = self.rounds(
            device,
            queue,
            pipelines,
            chunk,
            &Index::Compacted,
            None,
            after_round,
        )?;
        self.resolve(device, queue, pipelines)?;
        Ok(rounds)
    }

    /// Rounds of one submission each, until no slot is live or `after_round(round, live)` says stop (`false`): each
    /// round one chunk ([`Chunk`]) of the slots `index` gives, a dispatch per tile, then the live-slot list rebuilt and
    /// its total read back, four bytes, never the slots. The march entry is `kernel`'s where given (a measurement's
    /// entry with the pair's bindings), else the pair's. Returns the rounds run.
    #[allow(clippy::too_many_arguments)]
    pub fn rounds(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        pipelines: &SurveyPipelines,
        chunk: Chunk,
        index: &Index,
        kernel: Option<&ComputeKernel>,
        mut after_round: impl FnMut(u32, u32) -> bool,
    ) -> Result<u32, ComputeError> {
        let mut wanted = vec![Which::Count, Which::Scan, Which::Scatter];
        if kernel.is_none() {
            wanted.push(Which::March(self.integrator));
        }
        pipelines.prepare(&wanted)?;
        let march = match kernel {
            Some(k) => k,
            None => pipelines.get(Which::March(self.integrator))?,
        };
        let u = chunk.applied_to(self.uniform, self.integrator);
        self.send(queue, &u);
        let marched_list = match index {
            Index::Compacted => &self.list,
            Index::Every => {
                let every: Vec<u32> = (0..u.slots()).collect();
                queue.write_buffer(&self.fixed, 0, &bytes(&mapped_list(&every, u.tile())));
                &self.fixed
            }
            Index::Mapped(map) => {
                if map.len() != u.slots() as usize {
                    return Err(ComputeError(format!(
                        "a map of {} slots for {}",
                        map.len(),
                        u.slots()
                    )));
                }
                queue.write_buffer(&self.fixed, 0, &bytes(&mapped_list(map, u.tile())));
                &self.fixed
            }
        };
        let tile = u.tile();
        let segment = segment_words(tile) as u64 * 4;
        let marches = (0..tiles(u.slots(), tile))
            .map(|t| {
                march.bind_by_binding(
                    device,
                    &[
                        Range::whole(&self.uniform_buffer),
                        Range::whole(&self.thresholds),
                        Range::whole(&self.records),
                        Range::whole(&self.states),
                        Range::whole(&self.marks),
                        Range::whole(&self.words),
                        Range {
                            buffer: marched_list,
                            offset: segment_at(t, tile) as u64 * 4,
                            size: segment,
                        },
                    ],
                )
            })
            .collect::<Result<Vec<_>, _>>()?;
        let (count, scan, scatter) = (
            pipelines.get(Which::Count)?,
            pipelines.get(Which::Scan)?,
            pipelines.get(Which::Scatter)?,
        );
        let count_bind = count.bind(
            device,
            &[&[
                &self.uniform_buffer,
                &self.records,
                &self.states,
                &self.marks,
                &self.counts,
            ]],
        )?;
        let scan_bind = scan.bind(device, &[&[&self.uniform_buffer, &self.counts, &self.list]])?;
        let scatter_bind = scatter.bind(
            device,
            &[&[
                &self.uniform_buffer,
                &self.records,
                &self.states,
                &self.marks,
                &self.counts,
                &self.list,
            ]],
        )?;
        let block_groups = blocks(u.slots()).div_ceil(64);
        let compact = |encoder: &mut wgpu::CommandEncoder| {
            let mut pass = encoder.begin_compute_pass(&Default::default());
            count.set(&mut pass, &count_bind);
            pass.dispatch_workgroups(block_groups, 1, 1);
            scan.set(&mut pass, &scan_bind);
            pass.dispatch_workgroups(1, 1, 1);
            scatter.set(&mut pass, &scatter_bind);
            pass.dispatch_workgroups(block_groups, 1, 1);
        };
        let total = Readback::new(device, &[(&self.list, 0, 4)]);
        let mut round = 0;
        loop {
            let mut encoder = device.create_command_encoder(&Default::default());
            if round == 0 && *index == Index::Compacted {
                compact(&mut encoder);
            }
            for (t, bindings) in marches.iter().enumerate() {
                let mut pass = encoder.begin_compute_pass(&Default::default());
                march.set(&mut pass, bindings);
                pass.dispatch_workgroups_indirect(
                    marched_list,
                    segment_at(t as u32, tile) as u64 * 4,
                );
            }
            compact(&mut encoder);
            let live = total.read_after(queue, encoder).wait(device)?[0][0];
            round += 1;
            if live == 0 || !after_round(round, live) {
                return Ok(round);
            }
        }
    }

    /// The resolve pass, the reduction buffer's only writer, one lane per quad.
    pub fn resolve(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        pipelines: &SurveyPipelines,
    ) -> Result<(), ComputeError> {
        pipelines.prepare(&[Which::Resolve])?;
        let resolve = pipelines.get(Which::Resolve)?;
        let bindings = resolve.bind(device, &[&[&self.resolve_uniform, &self.reductions]])?;
        let mut encoder = device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_compute_pass(&Default::default());
            resolve.set(&mut pass, &bindings);
            pass.dispatch_workgroups(self.quads.div_ceil(QUAD_TEXELS), 1, 1);
        }
        queue.submit([encoder.finish()]);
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

    /// Writes the uniform `u` into the buffer every entry binds.
    pub fn send(&self, queue: &wgpu::Queue, u: &SurveyUniforms) {
        queue.write_buffer(&self.uniform_buffer, 0, &bytes(&uniform_words(u)));
    }

    /// Writes `words` over the uniform as they are: a control's fault, a value at another's offset.
    #[cfg(feature = "controls")]
    pub fn send_words(&self, queue: &wgpu::Queue, words: &[u32; 16]) {
        queue.write_buffer(&self.uniform_buffer, 0, &bytes(words));
    }

    /// The march as its last round left it: the uniforms the device received ([`crate::uniform_echo`]), the `SimState`
    /// slots' words and, where the word buffer is allocated, the words', in one round trip.
    pub fn read_landing(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        echo: &uniform_echo::Pass,
    ) -> Result<Landing, ComputeError> {
        let mut encoder = device.create_command_encoder(&Default::default());
        let received = echo.record(device, &mut encoder, &self.uniform_buffer, &self.thresholds)?;
        let mut buffers = vec![&received, &self.states];
        buffers.extend(self.words_on.then_some(&self.words));
        let sections = Readback::whole(device, &buffers)
            .read_after(queue, encoder)
            .wait(device)?;
        let mut sections = sections.into_iter();
        let (Some(received), Some(states)) = (sections.next(), sections.next()) else {
            return Err(ComputeError("a readback with sections missing".into()));
        };
        Ok(Landing {
            uniforms: uniform_echo::Words::of_device(&received)
                .ok_or_else(|| ComputeError("the uniform echo's words are short".into()))?,
            states,
            words: sections.next(),
        })
    }

    /// The marks' words ([`kernel::stage::survey::mark_words`] a slot): the carried states and where each march stopped.
    pub fn marks(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
    ) -> Result<Vec<u32>, ComputeError> {
        read(device, queue, &self.marks)
    }

    /// Writes `words` over the marks: a control's fault, or a march taken up from marks saved elsewhere.
    pub fn write_marks(&self, queue: &wgpu::Queue, words: &[u32]) {
        queue.write_buffer(&self.marks, 0, &bytes(words));
    }

    /// Writes `k_stop` over the stop of the first `slots` slots' records: a control's fault.
    pub fn write_stops(&self, queue: &wgpu::Queue, slots: usize, k_stop: u32) {
        let word = std::mem::size_of::<u32>();
        for s in 0..slots {
            let at = ((s + 1) * record_words() - 1) * word;
            queue.write_buffer(&self.records, at as u64, &bytes(&[k_stop]));
        }
    }

    /// The word buffer's words, where it is allocated.
    pub fn words(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
    ) -> Result<Option<Vec<u32>>, ComputeError> {
        if self.words_on {
            read(device, queue, &self.words).map(Some)
        } else {
            Ok(None)
        }
    }

    /// The `QuadReduction`s' words.
    pub fn reductions(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
    ) -> Result<Vec<u32>, ComputeError> {
        read(device, queue, &self.reductions)
    }

    /// The live-slot list's words as the last round left them.
    pub fn list(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
    ) -> Result<Vec<u32>, ComputeError> {
        read(device, queue, &self.list)
    }

    /// The `SimState` buffer's size in bytes.
    pub fn state_bytes(&self) -> u64 {
        self.states.size()
    }

    /// The uniform the rounds dispatch under, but for the chunk each sets.
    pub fn uniform(&self) -> SurveyUniforms {
        self.uniform
    }

    /// The rounds after this marched under `key`'s loop values, the tile and words as they are: a survey kept between
    /// landings goes on to `key`'s top, its slots, marks and words where the last round left them. The thresholds
    /// buffer is not rewritten: `key` is the survey's own key with another top. `checker` holds the texels off its
    /// phase one landing behind ([`SurveyUniforms::checkered`]): a parity in the uniform, no buffer.
    pub fn retop(
        &mut self,
        key: &MarchKey,
        checker: Option<(u32, u32)>,
    ) -> Result<(), ComputeError> {
        self.uniform = survey_uniforms(key, self.uniform.slots())
            .map_err(|e| ComputeError(e.to_string()))?
            .tiled(self.uniform.tile())
            .marching_words(self.words_on)
            .checkered(checker);
        Ok(())
    }
}

/// What [`Survey::read_landing`] reads back.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Landing {
    /// The march's uniforms as the device received them.
    pub uniforms: uniform_echo::Words,
    /// The `SimState` slots' words.
    pub states: Vec<u32>,
    /// The word buffer's, where it is allocated.
    pub words: Option<Vec<u32>>,
}

/// A chunk: at most `intervals` intervals, ended at the first landing past `work` units of work, `work` at most
/// [`CHUNK_WORK`]. A unit is a force evaluation, and a stepper call, retakes too, costs its pair's
/// ([`crate::field::call_work`]): the march counts calls, so the chunk hands it `work / call_work` of them. It tests the
/// bound before each interval, so a thread's work in one dispatch is under `CHUNK_WORK` and one interval's. The
/// fields are private so that every chunk comes through a constructor that holds the bound. Don't add an unbounded
/// chunk, not even for a test's reference, and don't bound calls or accepted steps instead of work: a dispatch that runs
/// for seconds trips a driver's watchdog (Windows resets a GPU after about 2 s), the reset loses the device in every
/// process on the card, and a call of a heavy pair costs several of a light one's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Chunk {
    intervals: u32,
    work: u32,
}

impl Chunk {
    /// The register's chunk, the one every march dispatches ([`Survey::march`]): no bound on intervals, ended at the first
    /// landing past [`CHUNK_WORK`].
    pub const MARCH: Chunk = Chunk {
        intervals: u32::MAX,
        work: CHUNK_WORK,
    };

    /// At most `intervals` intervals, and ended at the first landing past [`CHUNK_WORK`] where that comes first.
    pub fn intervals(intervals: u32) -> Chunk {
        Chunk {
            intervals,
            work: CHUNK_WORK,
        }
    }

    /// Ended at the first landing past `work` units: refused at 0, which never advances the march, and past
    /// [`CHUNK_WORK`], which a driver's watchdog may cut.
    pub fn work(work: u32) -> Result<Chunk, ComputeError> {
        crate::field::dispatch::check_work(work)?;
        if work > CHUNK_WORK {
            return Err(ComputeError(format!(
                "a chunk of {work} units is past the dispatch bound of {CHUNK_WORK}"
            )));
        }
        Ok(Chunk {
            intervals: u32::MAX,
            work,
        })
    }

    /// The intervals a chunk takes at most.
    pub fn max_intervals(self) -> u32 {
        self.intervals
    }

    /// The units of work after which a chunk ends at its next landing.
    pub fn work_bound(self) -> u32 {
        self.work
    }

    /// The stepper calls of `integrator` after which a chunk ends at its next landing: its work over a call's
    /// ([`call_work`]), at least one, so that every chunk advances the march.
    pub fn calls(self, integrator: Integrator) -> u32 {
        (self.work / call_work(integrator)).max(1)
    }

    /// `u` dispatching this chunk of `integrator`'s march: what [`Survey::rounds`] writes to the uniform, and what
    /// [`cpu_rounds`] takes to march the same rounds on the CPU.
    pub fn applied_to(self, u: SurveyUniforms, integrator: Integrator) -> SurveyUniforms {
        u.chunked(self.intervals, self.calls(integrator))
    }
}

/// `b`'s words, read back. Waits as [`Readback`] does: on a worker thread.
fn read(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    b: &wgpu::Buffer,
) -> Result<Vec<u32>, ComputeError> {
    let encoder = device.create_command_encoder(&Default::default());
    let mut words = Readback::whole(device, &[b])
        .read_after(queue, encoder)
        .wait(device)?;
    Ok(words.swap_remove(0))
}

/// A survey's buffers on the CPU: the words of [`Survey::states`], [`Survey::marks`] and [`Survey::words`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CpuSurvey {
    /// The `SimState` slots.
    pub states: Vec<u32>,
    /// The marks.
    pub marks: Vec<u32>,
    /// The words, four a slot (empty words where the uniform marches none).
    pub words: Vec<u32>,
}

/// The CPU arm of [`Survey::rounds`] over every slot ([`Index::Every`]): `lane`, a pair entry's own lane function
/// (`crate::variants::plain_lane`), run on every slot of `slots` a round at a time under `u` until every slot is
/// settled or `between(round, &mut buffers)` says stop (`false`); `between` may also change the buffers, a control's
/// fault. Returns the buffers and the rounds run.
pub fn cpu_rounds(
    lane: kernel::stage::survey_variants::PlainLane,
    u: &SurveyUniforms,
    thresholds: &NsubThresholds,
    slots: &Slots,
    between: impl FnMut(u32, &mut CpuSurvey) -> bool,
) -> (CpuSurvey, u32) {
    let n = slots.len();
    let empty = kernel::payload::fgw_pack([0; 4], 0);
    let mut b = CpuSurvey {
        states: slots.states.clone(),
        marks: vec![0; n * mark_words()],
        words: (0..n).flat_map(|_| empty).collect(),
    };
    let rounds = cpu_rounds_on(lane, u, thresholds, slots, &mut b, between);
    (b, rounds)
}

/// [`cpu_rounds`] going on from the buffers `b` as an earlier run left them: a survey kept between landings. Returns
/// the rounds run.
pub fn cpu_rounds_on(
    lane: kernel::stage::survey_variants::PlainLane,
    u: &SurveyUniforms,
    thresholds: &NsubThresholds,
    slots: &Slots,
    b: &mut CpuSurvey,
    mut between: impl FnMut(u32, &mut CpuSurvey) -> bool,
) -> u32 {
    let n = slots.len();
    let mut list = vec![0; 4 + n];
    list[3] = n as u32;
    for (j, s) in list[4..].iter_mut().enumerate() {
        *s = j as u32;
    }
    let mut round = 0;
    loop {
        for i in 0..n as u32 {
            lane(
                i,
                u,
                thresholds,
                &slots.records,
                &mut b.states,
                &mut b.marks,
                &mut b.words,
                &list,
            );
        }
        round += 1;
        let live = (0..n).any(|s| {
            !kernel::stage::survey::slot_settled(&slots.records, &b.states, &b.marks, s, u)
        });
        if !live || !between(round, b) {
            return round;
        }
    }
}
