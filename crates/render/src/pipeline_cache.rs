//! The fragment pipeline at runtime (lowering contract Part 2, Part 3's fragment side, Part 4, Part 5; render contract
//! Part 2): an assembled stain becomes a live wgpu pipeline, hashed, compiled asynchronously, cached, and kept
//! last-valid on failure, per node.
//!
//! **Key.** A compiled pipeline is identified by its [`PipelineKey`]: the stain's fragment key (the FNV-1a hash of its
//! canonical form, [`Canonical::fragment_key`](crate::assemble::Canonical::fragment_key)) plus the tier bits the
//! assembled source bakes, `has_ftle` and `has_word`. `has_ensemble` is not in it: the fragment side reads it as a
//! uniform (lowering Part 5; R-145). A node's params are not in it either: they are its uniform block's values
//! ([`CompiledStain::write_param`]), so a slider edit rebinds and never recompiles (lowering Part 3, Part 5).
//!
//! **Async compile.** [`PipelineCache::request`] answers a key already compiled at once and otherwise hands the stain
//! to one compile worker, a thread that assembles it and creates its pipeline while frames go on drawing the current
//! one. [`PipelineCache::poll`], called at the start of a frame, swaps in a finished pipeline; nothing on the frame's
//! path waits for a compiler (lowering Part 4). [`PipelineCache::prepare`] compiles without swapping, for the startup
//! precompile of the render presets (lowering Part 4).
//!
//! **Last-valid, per node** (render contract Part 2: "a broken custom keeps the last valid source in that node; the
//! other nodes are untouched"). The cache keeps, for each node by its caller's stable [`NodeKey`], the last occupant
//! that compiled. When a stain fails to assemble, each node whose occupant differs from its last valid one is tried
//! alone, every other such node at its last valid occupant; a node that fails alone takes its last valid occupant
//! back, the others keep their current ones, and the error is surfaced ([`CompileError::Node`]). Where that cannot
//! render — a failure no node with a last valid occupant explains (a new node's, or two nodes' together), or a stain
//! that fails even with the failing nodes at their last valid occupants — the previous pipeline stays and the error is
//! surfaced ([`CompileError::Stain`]). Only the live nodes, those the canonical form keeps, compile, so only they are
//! recorded as valid, and only for a request that becomes current: a superseded request's and a prepare's nodes are
//! not.
//!
//! **Node keys and node positions.** A compiled pipeline is shared by every stain of its key, whatever its nodes' keys
//! or the order its nodes were given in, so its node blocks are by canonical position ([`NodeBlock::position`]). The
//! current request's keys, by canonical position, are the cache's ([`PipelineCache::live_keys`]): a param edit goes
//! to the block at its node's position there.
//!
//! **The colour pass's entry.** The assembler's source has no entry point; the cache appends [`STAIN_ENTRY`], a
//! fragment entry that shades one sample per pixel, sample `y · width + x`, from the frame's uniform block
//! ([`FrameInputs`]; applied per R-369: the flat layout until the render context binds quads). Its vertex stage is the
//! compositor's full-target triangle ([`full_target_vertex`]).

use std::collections::HashMap;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;

use ledger::gen::prelude;
use wgpu::util::DeviceExt;

use crate::allow::{self, Held};
use crate::assemble::{
    AssembleError, Fragment, Occupant, Stain, Tier, Uniform, UniformBlock, UniformType,
};
use crate::compositor::{checked, full_target_vertex, LAYER_FORMAT};
use crate::custom::{settle, Settled};
use crate::sample_lane::{Lane, LANES};

/// A node's identity across edits, the caller's (the engine's stable node id): what the per-node last-valid state is
/// kept by. It is not in the canonical form or the key.
pub type NodeKey = u64;

/// What identifies a compiled pipeline (lowering contract Part 5): the fragment key and the tier bits the source
/// bakes. `has_ensemble` is a uniform and not in it (R-145).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PipelineKey {
    /// The fragment key: the FNV-1a hash of the stain's canonical form.
    pub fragment: u64,
    /// The tier bakes FTLE.
    pub has_ftle: bool,
    /// The tier binds the word.
    pub has_word: bool,
}

impl PipelineKey {
    /// `stain`'s key at `tier`.
    pub fn new(stain: &Stain, tier: Tier) -> PipelineKey {
        PipelineKey {
            fragment: stain.canonical().fragment_key(),
            has_ftle: tier.has_ftle,
            has_word: tier.has_word,
        }
    }

    /// The tier the key bakes.
    pub fn tier(self) -> Tier {
        Tier {
            has_ftle: self.has_ftle,
            has_word: self.has_word,
        }
    }
}

/// The colour pass's entry, appended to the assembled source: the frame's uniform block at `@group(2) @binding(0)`,
/// the hold's classes at [`HOLD_BINDING`], and the fragment entry `stain_fs`, which shades sample `y · width + x` at its
/// pixel and writes the colour, linear RGB, with alpha 1: the colour pass covers its layer opaquely (caching contract
/// Part 5).
///
/// **The hold** (`crate::frame_record::Hold`): with `hold` 0 every texel is shaded. Otherwise each texel has a class, two
/// bits of `stain_hold`, sixteen texels a word, and a pass shades only the class it is drawn for (`hold` 1 the
/// [`HOLD_FRESH`] texels, 2 the [`HOLD_BEHIND`] ones); every other texel is discarded, so the layer keeps the colour it
/// had. Don't move this test into the assembled stain: it is the pass's, not a node's, and a stain must shade from its
/// own sample alone.
pub const STAIN_ENTRY: &str = r"
// ── The colour pass's entry: one sample per pixel, sample y · width + x ──
struct StainFrame {
    masses: vec3<f32>,
    ensemble_spread: f32,
    @size(32) read: ReadParams,
    width: u32,
    hold: u32,
    _pad1: u32,
    _pad2: u32,
}
@group(2) @binding(0) var<uniform> stain_frame: StainFrame;
@group(2) @binding(1) var<storage, read> stain_hold: array<u32>;

@fragment
fn stain_fs(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    let i = u32(pos.y) * stain_frame.width + u32(pos.x);
    if stain_frame.hold != 0u {
        let held = (stain_hold[i >> 4u] >> ((i & 15u) * 2u)) & 3u;
        if held != select(0u, 2u, stain_frame.hold == 2u) {
            discard;
        }
    }
    let rgb = shade_sample(i, pos.xy, stain_frame.ensemble_spread, stain_frame.masses, stain_frame.read);
    return vec4<f32>(rgb, 1.0);
}
";

/// The binding of the hold's classes in the frame's group ([`STAIN_ENTRY`]).
pub const HOLD_BINDING: u32 = 1;

/// A texel the colour pass shades under the frame's inputs: its record is the landing the picture stands at.
pub const HOLD_FRESH: u32 = 0;
/// A texel the colour pass leaves: the layer keeps the colour it was last shaded with, at the landing before.
pub const HOLD_KEPT: u32 = 1;
/// A texel shaded in a second pass under the landing before's inputs: its record stands a landing behind and no colour
/// of it is kept.
pub const HOLD_BEHIND: u32 = 2;

/// The frame's uniform block's size in bytes: `StainFrame`, sixteen words.
pub const FRAME_BYTES: u64 = 64;

/// The prelude's uniform block's size in bytes, [`prelude::uniform_words`].
const PRELUDE_BYTES: u64 = 16;

/// What the colour pass reads each frame, as uniforms (lowering Part 3: view-only state is uniform; a change never
/// recompiles): the ensemble's copy count, for `has_ensemble` (R-145), and the read side's arguments.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FrameInputs {
    /// E, the ensemble's copy count: `has_ensemble` is `E ≥ 1`.
    pub ensemble: u32,
    /// The ensemble spread the read side passes through.
    pub ensemble_spread: f32,
    /// The three masses.
    pub masses: [f32; 3],
    /// `ReadParams.dt_macro`.
    pub dt_macro: f32,
    /// `ReadParams.delta_0`.
    pub delta_0: f32,
    /// `ReadParams.n_renorm`.
    pub n_renorm: u32,
    /// `ReadParams.horizon_steps`.
    pub horizon_steps: u32,
    /// `ReadParams.delta_sync`, `Δ_sync`, the landing grid.
    pub delta_sync: f32,
}

impl FrameInputs {
    /// The `StainFrame` block's words for a layer `width` pixels wide, in its declaration order.
    /// `ReadParams` is five words; in a uniform block the member after a struct starts at its size rounded up to 16
    /// bytes, so `width` is at word 12.
    pub fn words(&self, width: u32) -> [u32; 16] {
        [
            self.masses[0].to_bits(),
            self.masses[1].to_bits(),
            self.masses[2].to_bits(),
            self.ensemble_spread.to_bits(),
            self.dt_macro.to_bits(),
            self.delta_0.to_bits(),
            self.n_renorm,
            self.horizon_steps,
            self.delta_sync.to_bits(),
            0,
            0,
            0,
            width,
            0,
            0,
            0,
        ]
    }

    /// [`FrameInputs::words`] for the pass of the hold `pass` ([`STAIN_ENTRY`]): 0 shades every texel.
    pub fn words_held(&self, width: u32, pass: u32) -> [u32; 16] {
        let mut words = self.words(width);
        words[13] = pass;
        words
    }

    /// The prelude's uniform block's words (R-145), the canvas background the default
    /// (`crate::present::canvas_background`, R-467 D2).
    pub fn prelude_words(&self) -> [u32; 4] {
        self.prelude_words_on(crate::present::canvas_background())
    }

    /// The prelude's uniform block's words with the canvas background `background`, linear RGB, the colour the caller's
    /// window is cleared to (R-467 D2; REQ-COL-108).
    pub fn prelude_words_on(&self, background: [f32; 3]) -> [u32; 4] {
        prelude::uniform_words_with(self.ensemble, background)
    }
}

/// `words` as little-endian bytes.
pub fn bytes(words: &[u32]) -> Vec<u8> {
    words.iter().flat_map(|w| w.to_le_bytes()).collect()
}

// ── Node uniforms: the uniformSchema's block, by WGSL's uniform layout ────────────────────────────────────────────

/// A uniform type's alignment and size in bytes in the uniform address space (WGSL §"Alignment and Size").
fn align_size(ty: UniformType) -> (u64, u64) {
    match ty {
        UniformType::F32 | UniformType::I32 | UniformType::U32 => (4, 4),
        UniformType::Image | UniformType::Field => (4, 4),
        UniformType::Gradient(_) | UniformType::List { .. } | UniformType::Lut(_) => {
            crate::assemble::params::align_size(ty)
        }
        UniformType::Vec2 => (8, 8),
        UniformType::Vec3 => (16, 12),
        UniformType::Vec4 => (16, 16),
    }
}

/// Each member's byte offset in a block of `uniforms`, in order, and the block's size: each member at the next
/// multiple of its alignment, the size rounded up to 16, a uniform struct's alignment.
pub fn block_layout(uniforms: &[Uniform]) -> (Vec<u64>, u64) {
    let mut at: u64 = 0;
    let mut offsets = Vec::with_capacity(uniforms.len());
    for u in uniforms {
        let (align, size) = align_size(u.ty);
        at = at.next_multiple_of(align);
        offsets.push(at);
        at += size;
    }
    (offsets, at.next_multiple_of(16))
}

/// `value`, a value of type `ty`, as the block stores it: each component a little-endian `f32`, `i32` or `u32`.
pub fn encode(ty: UniformType, value: &[f64]) -> Vec<u8> {
    if let Some(bytes) = crate::assemble::params::encode(ty, value) {
        return bytes;
    }
    value
        .iter()
        .flat_map(|&v| match ty {
            UniformType::I32 => (v as i32).to_le_bytes(),
            UniformType::U32 => (v as u32).to_le_bytes(),
            _ => (v as f32).to_le_bytes(),
        })
        .collect()
}

/// One node's uniform block in a compiled stain: the node's canonical position, its buffer and its schema.
#[derive(Debug)]
pub struct NodeBlock {
    /// The node's position in the canonical form, the same in every stain of the key.
    pub position: usize,
    /// Its binding in group 0.
    pub binding: u32,
    /// The block's buffer, its defaults written at compile.
    pub buffer: wgpu::Buffer,
    /// The schema, in declaration order.
    pub uniforms: Vec<Uniform>,
    /// Each uniform's byte offset.
    pub offsets: Vec<u64>,
}

// ── Compiled stains ───────────────────────────────────────────────────────────────────────────────────────────────

/// A compiled stain: the pipeline, its bind group layouts (group 0: the prelude's block and the node blocks after it;
/// group 1: the stored `SimState` buffer, the word buffer where the tier binds it, and the `ICDescriptor` buffer where
/// the stain reads `ctx.ic` (RQ-227), at R-343's bindings, `ledger::payload::bindings`; group 2: the frame's block,
/// applied per R-369), and the node blocks, by canonical
/// position. Every stain of its key shares it: what is a request's own, the stain as it renders and its nodes' keys, is
/// the cache's ([`PipelineCache::rendered`], [`PipelineCache::live_keys`]).
#[derive(Debug)]
pub struct CompiledStain {
    key: PipelineKey,
    reads_ic: bool,
    source: String,
    pipeline: wgpu::RenderPipeline,
    layouts: [wgpu::BindGroupLayout; 3],
    blocks: Vec<NodeBlock>,
    /// The uniforms the proof left out of the blocks, by canonical position: a write to one changes nothing.
    dropped: Vec<(usize, Uniform)>,
}

impl CompiledStain {
    /// The key it compiled under.
    pub fn key(&self) -> PipelineKey {
        self.key
    }

    /// The WGSL it compiled from: the assembled stain and [`STAIN_ENTRY`].
    pub fn source(&self) -> &str {
        &self.source
    }

    /// The pipeline.
    pub fn pipeline(&self) -> &wgpu::RenderPipeline {
        &self.pipeline
    }

    /// The layout of bind group `g`, 0 to 2.
    pub fn layout(&self, g: usize) -> &wgpu::BindGroupLayout {
        &self.layouts[g]
    }

    /// The node uniform blocks, in binding order.
    pub fn blocks(&self) -> &[NodeBlock] {
        &self.blocks
    }

    /// Writes `value` to the uniform `name` of the node at canonical position `position`: a param edit, a buffer write
    /// that never recompiles (lowering Part 5). Refused when the node there declares no `name`, or `value` is not a
    /// value of it ([`Uniform::admits`]). A uniform the proof left out of the block takes the write and changes
    /// nothing, since it cannot change the picture.
    pub fn write_param(
        &self,
        queue: &wgpu::Queue,
        position: usize,
        name: &str,
        value: &[f64],
    ) -> Result<(), String> {
        if let Some((_, u)) = self
            .dropped
            .iter()
            .find(|(p, u)| *p == position && u.name == name)
        {
            return match u.admits(value) {
                true => Ok(()),
                false => Err(format!("{value:?} is not a value of `{name}`: {u:?}")),
            };
        }
        let (block, k) = self
            .blocks
            .iter()
            .find_map(|b| {
                let k = b.uniforms.iter().position(|u| u.name == name)?;
                (b.position == position).then_some((b, k))
            })
            .ok_or_else(|| {
                format!(
                    "the live node at canonical position {position} declares no uniform `{name}`"
                )
            })?;
        let u = &block.uniforms[k];
        if !u.admits(value) {
            return Err(format!("{value:?} is not a value of `{name}`: {u:?}"));
        }
        queue.write_buffer(&block.buffer, block.offsets[k], &encode(u.ty, value));
        Ok(())
    }

    /// Writes every node block's defaults: the blocks back as they compiled, before another stain of the key, whose
    /// nodes have their own params, is bound.
    pub fn write_defaults(&self, queue: &wgpu::Queue) {
        for b in &self.blocks {
            queue.write_buffer(&b.buffer, 0, &defaults(&b.uniforms));
        }
    }

    /// The bind group 0 for this stain: `prelude` at binding 0, then each node block's buffer.
    pub fn uniform_group(&self, device: &wgpu::Device, prelude: &wgpu::Buffer) -> wgpu::BindGroup {
        let mut entries = vec![wgpu::BindGroupEntry {
            binding: prelude::uniforms_binding().binding,
            resource: prelude.as_entire_binding(),
        }];
        entries.extend(self.blocks.iter().map(|b| wgpu::BindGroupEntry {
            binding: b.binding,
            resource: b.buffer.as_entire_binding(),
        }));
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("stain uniforms"),
            layout: &self.layouts[0],
            entries: &entries,
        })
    }

    /// Whether the stain reads its sample's `ICDescriptor`, `ctx.ic`, so its group 1 binds the `ICDescriptor` buffer
    /// (RQ-227).
    pub fn reads_ic(&self) -> bool {
        self.reads_ic
    }

    /// The bind group 1 for this stain: the stored `SimState` buffer, and the word buffer where the tier binds it.
    /// Refused when the word is given at a tier without it, or missing at a tier with it, and for a stain that reads
    /// `ctx.ic`, which needs [`CompiledStain::sim_group_ic`].
    pub fn sim_group(
        &self,
        device: &wgpu::Device,
        simstate: &wgpu::Buffer,
        word: Option<&wgpu::Buffer>,
    ) -> Result<wgpu::BindGroup, String> {
        self.sim_group_ic(device, simstate, word, None)
    }

    /// [`CompiledStain::sim_group`] with the `ICDescriptor` buffer, one element per sample, bound at its row of the
    /// ledger's table where the stain reads `ctx.ic` (RQ-227) and not bound where it does not. Refused, beyond
    /// `sim_group`'s refusals, when the stain reads `ctx.ic` and no `ICDescriptor` buffer is given.
    pub fn sim_group_ic(
        &self,
        device: &wgpu::Device,
        simstate: &wgpu::Buffer,
        word: Option<&wgpu::Buffer>,
        ic: Option<&wgpu::Buffer>,
    ) -> Result<wgpu::BindGroup, String> {
        if word.is_some() != self.key.has_word {
            return Err(format!(
                "the stain's tier has_word = {}; a word buffer was {}given",
                self.key.has_word,
                if word.is_some() { "" } else { "not " }
            ));
        }
        let [s, w] = ledger::payload::unpack_bindings();
        let mut entries = vec![wgpu::BindGroupEntry {
            binding: s.binding,
            resource: simstate.as_entire_binding(),
        }];
        entries.extend(word.map(|word| wgpu::BindGroupEntry {
            binding: w.binding,
            resource: word.as_entire_binding(),
        }));
        if self.reads_ic {
            let ic = ic.ok_or("the stain reads ctx.ic; no ICDescriptor buffer was given")?;
            entries.push(wgpu::BindGroupEntry {
                binding: ic_binding(),
                resource: ic.as_entire_binding(),
            });
        }
        Ok(device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("stain sim buffers"),
            layout: &self.layouts[1],
            entries: &entries,
        }))
    }

    /// The bind group 2: the frame's block, the hold's classes `hold` ([`STAIN_ENTRY`]), the target chart's decode
    /// uniform `projection` where the stain reads Chart position's projection ([`crate::chart_position::binds`]), and
    /// each of `lanes`, in [`Lane::ALL`]'s order, where it reads that ([`Lane::binds`]).
    pub fn frame_group(
        &self,
        device: &wgpu::Device,
        frame: &wgpu::Buffer,
        projection: &wgpu::Buffer,
        hold: &wgpu::Buffer,
        lanes: &[wgpu::Buffer; LANES],
    ) -> wgpu::BindGroup {
        let mut entries = vec![
            wgpu::BindGroupEntry {
                binding: 0,
                resource: frame.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: HOLD_BINDING,
                resource: hold.as_entire_binding(),
            },
        ];
        if crate::chart_position::binds(&self.source) {
            entries.push(wgpu::BindGroupEntry {
                binding: crate::chart_position::UNIFORM_BINDING,
                resource: projection.as_entire_binding(),
            });
        }
        for (lane, buffer) in Lane::ALL.into_iter().zip(lanes) {
            if lane.binds(&self.source) {
                entries.push(wgpu::BindGroupEntry {
                    binding: lane.binding(),
                    resource: buffer.as_entire_binding(),
                });
            }
        }
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("stain frame"),
            layout: &self.layouts[2],
            entries: &entries,
        })
    }
}

/// A uniform-buffer layout entry at `binding`, visible to the fragment stage.
fn uniform_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    buffer_entry(binding, wgpu::BufferBindingType::Uniform)
}

fn buffer_entry(binding: u32, ty: wgpu::BufferBindingType) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Buffer {
            ty,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

/// A block of `uniforms` holding each one's default, by [`block_layout`].
fn defaults(uniforms: &[Uniform]) -> Vec<u8> {
    pack(uniforms, &|u| u.default.clone())
}

/// A block of `uniforms` holding the value `value` gives each, by [`block_layout`]: the bytes the buffer holds.
pub fn pack(uniforms: &[Uniform], value: &dyn Fn(&Uniform) -> Vec<f64>) -> Vec<u8> {
    let (offsets, size) = block_layout(uniforms);
    let mut contents = vec![0u8; size as usize];
    for (u, &at) in uniforms.iter().zip(&offsets) {
        let v = encode(u.ty, &value(u));
        contents[at as usize..at as usize + v.len()].copy_from_slice(&v);
    }
    contents
}

/// `fragment`, an assembled stain at `key`'s tier, as a pipeline: the source with [`STAIN_ENTRY`] appended, its
/// layouts, and each node block's buffer with its defaults. A WGSL, validation or pipeline error is returned.
fn create(
    device: &wgpu::Device,
    key: PipelineKey,
    fragment: Fragment,
) -> Result<CompiledStain, String> {
    let source = format!("{}{STAIN_ENTRY}", fragment.source);
    let reads_ic = fragment.fields.iter().any(|f| f.starts_with("ic."));
    let dropped = fragment.dropped.uniforms.clone();
    checked(device, "the stain's pipeline", || {
        objects(device, key, reads_ic, &source, &fragment.uniforms)
    })
    .map(|(pipeline, layouts, blocks)| CompiledStain {
        key,
        reads_ic,
        source,
        pipeline,
        layouts,
        blocks,
        dropped,
    })
}

/// The `ICDescriptor` buffer's binding in group 1, from the ledger's one table (R-343; RQ-227).
fn ic_binding() -> u32 {
    let [_, _, ic, _] = ledger::payload::bindings();
    ic.binding
}

/// The wgpu objects of [`create`]: the pipeline, its three bind group layouts, and the node blocks. Group 1 holds the
/// `ICDescriptor` buffer when `reads_ic`.
fn objects(
    device: &wgpu::Device,
    key: PipelineKey,
    reads_ic: bool,
    source: &str,
    uniforms: &[UniformBlock],
) -> (
    wgpu::RenderPipeline,
    [wgpu::BindGroupLayout; 3],
    Vec<NodeBlock>,
) {
    let fs = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("stain"),
        source: wgpu::ShaderSource::Wgsl(source.into()),
    });
    let vs = full_target_vertex(device);
    let mut group0 = vec![uniform_entry(prelude::uniforms_binding().binding)];
    group0.extend(uniforms.iter().map(|b| uniform_entry(b.binding)));
    let read_only = wgpu::BufferBindingType::Storage { read_only: true };
    let [simstate, word] = ledger::payload::unpack_bindings();
    let mut group1 = vec![buffer_entry(simstate.binding, read_only)];
    if key.has_word {
        group1.push(buffer_entry(word.binding, read_only));
    }
    if reads_ic {
        group1.push(buffer_entry(ic_binding(), read_only));
    }
    // The target chart's decode uniform beside the frame's block, where the stain reads Chart position's projection.
    let mut frame_entries = vec![uniform_entry(0), buffer_entry(HOLD_BINDING, read_only)];
    if crate::chart_position::binds(source) {
        frame_entries.push(uniform_entry(crate::chart_position::UNIFORM_BINDING));
    }
    for lane in Lane::ALL {
        if lane.binds(source) {
            frame_entries.push(buffer_entry(lane.binding(), read_only));
        }
    }
    let layout = |label: &str, entries: &[wgpu::BindGroupLayoutEntry]| {
        device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some(label),
            entries,
        })
    };
    let layouts = [
        layout("stain uniforms", &group0),
        layout("stain sim buffers", &group1),
        layout("stain frame", &frame_entries),
    ];
    let refs: Vec<Option<&wgpu::BindGroupLayout>> = layouts.iter().map(Some).collect();
    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("stain"),
        bind_group_layouts: &refs,
        immediate_size: 0,
    });
    let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("stain"),
        layout: Some(&pipeline_layout),
        vertex: wgpu::VertexState {
            module: &vs,
            entry_point: Some("full_target"),
            compilation_options: Default::default(),
            buffers: &[],
        },
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        fragment: Some(wgpu::FragmentState {
            module: &fs,
            entry_point: Some("stain_fs"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format: LAYER_FORMAT,
                blend: None,
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        multiview_mask: None,
        cache: None,
    });
    let blocks = uniforms
        .iter()
        .map(|b| {
            let (offsets, _) = block_layout(&b.uniforms);
            let contents = defaults(&b.uniforms);
            NodeBlock {
                position: b.node,
                binding: b.binding,
                buffer: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some("node uniforms"),
                    contents: &contents,
                    usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                }),
                uniforms: b.uniforms.clone(),
                offsets,
            }
        })
        .collect();
    (pipeline, layouts, blocks)
}

/// A new prelude uniform buffer and a new frame uniform buffer, each writable, for the colour pass's groups 0 and 2.
pub fn frame_buffers(device: &wgpu::Device) -> (wgpu::Buffer, wgpu::Buffer) {
    let buffer = |label: &str, size: u64| {
        device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        })
    };
    (
        buffer("prelude uniforms", PRELUDE_BYTES),
        buffer("stain frame", FRAME_BYTES),
    )
}

// ── Errors ────────────────────────────────────────────────────────────────────────────────────────────────────────

/// A compile failure, surfaced by [`PipelineCache::errors`].
#[derive(Clone, Debug, PartialEq)]
pub enum CompileError {
    /// A node whose occupant failed on its own: it keeps its last valid occupant, the other nodes their current ones.
    Node {
        /// Its position in the stain requested.
        node: usize,
        /// Its key.
        key: NodeKey,
        /// Why its occupant failed.
        error: AssembleError,
    },
    /// The stain as requested cannot render: the previous pipeline stays.
    Stain(String),
}

impl std::fmt::Display for CompileError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CompileError::Node { node, key, error } => write!(
                f,
                "node {node} (key {key}) keeps its last valid source: {error}"
            ),
            CompileError::Stain(why) => write!(f, "the previous pipeline stays: {why}"),
        }
    }
}

/// What [`PipelineCache::request`] did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Requested {
    /// The key was compiled: its pipeline is current now.
    Hit,
    /// The stain went to the compile worker; [`PipelineCache::poll`] swaps it in when it is done.
    Queued,
    /// The same request is already with the worker.
    Pending,
}

/// Why a request was refused before it reached the worker.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RequestError(pub String);

impl std::fmt::Display for RequestError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for RequestError {}

// ── The cache and its worker ──────────────────────────────────────────────────────────────────────────────────────

/// One request for the worker. Only the latest request's ticket swaps in; a prepare's never does.
struct Job {
    ticket: u64,
    /// A [`PipelineCache::prepare`]'s job: never superseded, always compiled.
    prepare: bool,
    stain: Stain,
    keys: Vec<NodeKey>,
    tier: Tier,
}

/// A stain as it renders: its pipeline, the stain (a failed node at its last valid occupant), and its live nodes'
/// keys and occupants, by canonical position.
struct Rendered {
    compiled: Arc<CompiledStain>,
    stain: Stain,
    live: Vec<(NodeKey, Occupant)>,
}

impl Rendered {
    /// `stain`, keyed by `keys`, on `compiled`.
    fn new(compiled: Arc<CompiledStain>, stain: Stain, keys: &[NodeKey]) -> Rendered {
        let live = stain
            .canonical()
            .order()
            .iter()
            .map(|&i| (keys[i], stain.nodes()[i].occupant.clone()))
            .collect();
        Rendered {
            compiled,
            stain,
            live,
        }
    }
}

/// The worker's answer to a [`Job`].
struct Outcome {
    ticket: u64,
    rendered: Option<Rendered>,
    errors: Vec<CompileError>,
}

/// What the frame's side and the worker share: the device, the cache, each node's last valid occupant, the count
/// of pipelines created, and the ticket below which a request is superseded.
struct Shared {
    /// The device compiles are made on; [`PipelineCache::recover`] replaces it.
    device: Mutex<wgpu::Device>,
    /// Set when the device was lost ([`PipelineCache::mark_lost`], or wgpu's callback).
    lost: Arc<AtomicBool>,
    cache: Mutex<HashMap<PipelineKey, Arc<CompiledStain>>>,
    last_valid: Mutex<HashMap<NodeKey, Occupant>>,
    compiles: AtomicU64,
    /// A request job whose ticket is below it is superseded, by a later request or a hit: it can never become
    /// current, so the worker answers it without compiling, and the latest request waits behind none of them
    /// (lowering Part 4; caching contract Part 6 item 2).
    superseded_below: AtomicU64,
    /// Held by a test while it queues requests: the worker waits on it after taking a job.
    #[cfg(test)]
    hold: Mutex<()>,
    /// Set by a test: the worker's next job panics.
    #[cfg(test)]
    panics: std::sync::atomic::AtomicBool,
}

/// The lock's value, a panic in another holder notwithstanding: the maps hold no invariant a panic could break midway.
fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The fragment pipeline cache: compiled stains by key, the current one, the per-node last-valid state, and the
/// compile worker.
pub struct PipelineCache {
    shared: Arc<Shared>,
    jobs: Sender<Job>,
    outcomes: Receiver<Outcome>,
    /// Where a request compiled on the caller's thread answers: the same channel the worker answers on.
    answers: Sender<Outcome>,
    /// The compile worker, joined when the cache is dropped: `None` when it could not start, or the cache was made
    /// without one ([`PipelineCache::inline`]), and then a request is compiled by the caller's own thread.
    worker: Option<JoinHandle<()>>,
    current: Option<Arc<CompiledStain>>,
    /// The current request's stain as it renders.
    rendered: Option<Stain>,
    /// The current request's live nodes' keys, by canonical position.
    live_keys: Vec<NodeKey>,
    errors: Vec<CompileError>,
    next_ticket: u64,
    /// The latest request still with the worker, its ticket and key: only its outcome becomes current.
    latest: Option<(u64, PipelineKey)>,
    in_flight: usize,
    /// How many times the current request has changed: what a bind of the shared node blocks is checked against.
    generation: u64,
    /// The nodes the latest request held at their slot's default, and why ([`crate::allow`]).
    held: Vec<Held>,
    /// The latest request, as it was held: what a lost device had been asked to compile or draw.
    asked: Option<(Stain, Vec<NodeKey>)>,
    /// Stains handed to [`PipelineCache::prepare`] since the last recovery: a lost device may have been compiling one.
    prepared: Vec<(Stain, Vec<NodeKey>)>,
}

impl PipelineCache {
    /// An empty cache on `device`, its compile worker started. The worker stops when the cache is dropped, once it has
    /// finished the job it is on, and the drop waits for it ([`Drop`]).
    pub fn new(device: &wgpu::Device) -> PipelineCache {
        Self::build(device, true)
    }

    /// A cache with no worker thread: a request is compiled inside [`PipelineCache::request`], on the caller's thread,
    /// and answered by the next [`PipelineCache::poll`]. What [`PipelineCache::new`] becomes where no thread starts
    /// (a browser's main thread), so a request never fails for want of one.
    pub fn inline(device: &wgpu::Device) -> PipelineCache {
        Self::build(device, false)
    }

    fn build(device: &wgpu::Device, threaded: bool) -> PipelineCache {
        let lost = Arc::new(AtomicBool::new(false));
        watch(device, &lost);
        let shared = Arc::new(Shared {
            device: Mutex::new(device.clone()),
            lost,
            cache: Mutex::new(HashMap::new()),
            last_valid: Mutex::new(HashMap::new()),
            compiles: AtomicU64::new(0),
            superseded_below: AtomicU64::new(0),
            #[cfg(test)]
            hold: Mutex::new(()),
            #[cfg(test)]
            panics: Default::default(),
        });
        let (jobs, rx) = mpsc::channel::<Job>();
        let (tx, outcomes) = mpsc::channel::<Outcome>();
        let worker_shared = Arc::clone(&shared);
        let answers = tx.clone();
        // A worker that cannot start leaves `jobs` with no receiver: a request is then compiled by the caller.
        let worker = threaded
            .then(|| {
                std::thread::Builder::new()
                    .name("render-compile".into())
                    .spawn(move || {
                        for job in rx {
                            #[cfg(test)]
                            drop(lock(&worker_shared.hold));
                            if tx.send(answer(&worker_shared, &job)).is_err() {
                                break;
                            }
                        }
                    })
                    .ok()
            })
            .flatten();
        PipelineCache {
            shared,
            jobs,
            outcomes,
            answers,
            worker,
            current: None,
            rendered: None,
            live_keys: Vec::new(),
            errors: Vec::new(),
            next_ticket: 0,
            latest: None,
            in_flight: 0,
            generation: 0,
            held: Vec::new(),
            asked: None,
            prepared: Vec::new(),
        }
    }

    /// Asks for `stain` at `tier`, its nodes keyed by `keys` (one per node, distinct), as the current pipeline: at once
    /// when its key is compiled ([`Requested::Hit`]), else through the worker ([`Requested::Queued`]); a request equal
    /// to the latest one still with the worker is [`Requested::Pending`]. Either supersedes every earlier request still
    /// with the worker: the worker answers those without compiling them, so the latest waits behind none of them
    /// (lowering Part 4; caching contract Part 6 item 2). A prepare is never superseded.
    pub fn request(
        &mut self,
        stain: &Stain,
        keys: &[NodeKey],
        tier: Tier,
    ) -> Result<Requested, RequestError> {
        check_keys(stain, keys)?;
        let stain = &self.hold(stain)?;
        self.asked = Some((stain.clone(), keys.to_vec()));
        let key = PipelineKey::new(stain, tier);
        let hit = lock(&self.shared.cache).get(&key).cloned();
        if let Some(compiled) = hit {
            self.make_current(Rendered::new(compiled, stain.clone(), keys));
            self.errors.clear();
            self.latest = None;
            self.shared
                .superseded_below
                .store(self.next_ticket, Ordering::SeqCst);
            return Ok(Requested::Hit);
        }
        if self.latest.is_some_and(|(_, k)| k == key) {
            return Ok(Requested::Pending);
        }
        let ticket = self.send(stain, keys, tier, false)?;
        self.shared.superseded_below.store(ticket, Ordering::SeqCst);
        self.latest = Some((ticket, key));
        Ok(Requested::Queued)
    }

    /// Compiles `stain` at `tier` into the cache without making it current: the startup precompile of the render
    /// presets (lowering Part 4). A key already compiled is not compiled again.
    pub fn prepare(
        &mut self,
        stain: &Stain,
        keys: &[NodeKey],
        tier: Tier,
    ) -> Result<(), RequestError> {
        check_keys(stain, keys)?;
        let stain = &self.hold(stain)?;
        self.prepared.push((stain.clone(), keys.to_vec()));
        if !lock(&self.shared.cache).contains_key(&PipelineKey::new(stain, tier)) {
            self.send(stain, keys, tier, true)?;
        }
        Ok(())
    }

    /// `stain` with each node whose source waits or is off at its slot's default, before anything keys it: a lost
    /// device is refused here.
    fn hold(&mut self, stain: &Stain) -> Result<Stain, RequestError> {
        if self.is_lost() {
            return Err(RequestError(
                "the GPU was lost: recover the cache on a new device".into(),
            ));
        }
        let (stain, held) = allow::held(stain).map_err(|e| RequestError(e.to_string()))?;
        self.held = held;
        Ok(stain)
    }

    fn send(
        &mut self,
        stain: &Stain,
        keys: &[NodeKey],
        tier: Tier,
        prepare: bool,
    ) -> Result<u64, RequestError> {
        let ticket = self.next_ticket;
        let job = Job {
            ticket,
            prepare,
            stain: stain.clone(),
            keys: keys.to_vec(),
            tier,
        };
        if self.worker.is_some() {
            self.jobs
                .send(job)
                .map_err(|_| RequestError("the compile worker is not running".into()))?;
        } else {
            let outcome = answer(&self.shared, &job);
            self.answers
                .send(outcome)
                .map_err(|_| RequestError("the compile answers are not read".into()))?;
        }
        self.next_ticket += 1;
        self.in_flight += 1;
        Ok(ticket)
    }

    /// Takes the worker's finished answers without waiting, swapping in the latest request's pipeline when it
    /// compiled; whether the current pipeline changed. The start of each frame calls it.
    pub fn poll(&mut self) -> bool {
        let mut swapped = false;
        while let Ok(outcome) = self.outcomes.try_recv() {
            swapped |= self.take(outcome);
        }
        swapped
    }

    /// Waits until the worker has answered every request, swapping in as [`poll`](Self::poll) does; whether the
    /// current pipeline changed. For the startup precompile and the tests: a frame never waits.
    pub fn wait(&mut self) -> bool {
        let mut swapped = false;
        while self.in_flight > 0 {
            let Ok(outcome) = self.outcomes.recv() else {
                break;
            };
            swapped |= self.take(outcome);
        }
        swapped
    }

    fn take(&mut self, outcome: Outcome) -> bool {
        self.in_flight -= 1;
        if self.latest.is_none_or(|(t, _)| t != outcome.ticket) {
            return false;
        }
        self.latest = None;
        self.errors = outcome.errors;
        match outcome.rendered {
            Some(rendered) => {
                self.make_current(rendered);
                true
            }
            None => false,
        }
    }

    /// `rendered` as the current pipeline, its live nodes' occupants recorded as each one's last valid: a request's
    /// that becomes current, and no other's.
    fn make_current(&mut self, rendered: Rendered) {
        let mut last_valid = lock(&self.shared.last_valid);
        for (k, o) in &rendered.live {
            last_valid.insert(*k, o.clone());
        }
        let live_keys: Vec<NodeKey> = rendered.live.into_iter().map(|(k, _)| k).collect();
        let same = self
            .current
            .as_ref()
            .is_some_and(|c| Arc::ptr_eq(c, &rendered.compiled))
            && self.live_keys == live_keys;
        if !same {
            self.generation += 1;
        }
        self.live_keys = live_keys;
        self.rendered = Some(rendered.stain);
        self.current = Some(rendered.compiled);
    }

    /// The current pipeline, the one frames draw; `None` until a request compiles.
    pub fn current(&self) -> Option<&Arc<CompiledStain>> {
        self.current.as_ref()
    }

    /// The current request's stain as it renders: a failed node at its last valid occupant.
    pub fn rendered(&self) -> Option<&Stain> {
        self.rendered.as_ref()
    }

    /// The current request's live nodes' keys, by canonical position: the key of the node whose block is at each
    /// [`NodeBlock::position`] of the current pipeline. Empty until a request compiles.
    pub fn live_keys(&self) -> &[NodeKey] {
        &self.live_keys
    }

    /// How many times the current request has changed, by a hit or a swap, to another pipeline or to the same pipeline
    /// under other node keys, whose params differ from those the shared node blocks hold. A request for the current
    /// pipeline under its current node keys leaves it: the blocks hold that request's params already, a param edit
    /// made since included. 0 until a request compiles.
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// The canonical position of the node keyed `key` in the current stain: `None` when it is not live there.
    pub fn position(&self, key: NodeKey) -> Option<usize> {
        self.live_keys.iter().position(|&k| k == key)
    }

    /// The compiled pipeline of `key`, if it is in the cache.
    pub fn get(&self, key: PipelineKey) -> Option<Arc<CompiledStain>> {
        lock(&self.shared.cache).get(&key).cloned()
    }

    /// The errors of the latest request that finished: empty when it compiled whole.
    pub fn errors(&self) -> &[CompileError] {
        &self.errors
    }

    /// How many pipelines the worker has created or tried to: a cache hit creates none.
    pub fn compiles(&self) -> u64 {
        self.shared.compiles.load(Ordering::SeqCst)
    }

    /// How many requests are still with the worker.
    pub fn in_flight(&self) -> usize {
        self.in_flight
    }

    /// The nodes the latest request held at their slot's default, and why: the node says so.
    pub fn held(&self) -> &[Held] {
        &self.held
    }

    /// Whether the device was lost.
    pub fn is_lost(&self) -> bool {
        self.shared.lost.load(Ordering::SeqCst)
    }

    /// The device was lost: for a caller that learns it other than by wgpu's callback, which the cache sets on the
    /// device it was made with.
    pub fn mark_lost(&self) {
        self.shared.lost.store(true, Ordering::SeqCst);
    }

    /// Brings the cache back on `device` after a loss, and returns the keys of the nodes it turned off.
    ///
    /// Nothing compiled survives: each pipeline belongs to the dead device. Each node of your own that the latest
    /// request held, one the lost device was compiling or drawing, is turned off ([`allow::turn_off`]), and its last
    /// valid occupant forgotten so a failure cannot fall back into it. The caller asks again; the nodes come back
    /// at their slot's default, and the owner turns one on again if they want it.
    // The plan is unclear here; chose to turn off every custom node of the latest request, because the cache cannot
    // tell which of them hung the GPU, and one left running would lose the device again.
    pub fn recover(&mut self, device: &wgpu::Device) -> Vec<NodeKey> {
        // The worker may be on the dead device; its answer is dropped below.
        self.wait();
        let mut off = Vec::new();
        // `hold` runs before `asked` is set: a node that waits was never compiled, so it is not turned off here.
        for (stain, keys) in self.asked.iter().chain(&self.prepared) {
            for (n, key) in stain.nodes().iter().zip(keys) {
                if let Occupant::Custom(text) = &n.occupant {
                    allow::turn_off(text);
                    lock(&self.shared.last_valid).remove(key);
                    off.push(*key);
                }
            }
        }
        lock(&self.shared.cache).clear();
        *lock(&self.shared.device) = device.clone();
        self.shared.lost.store(false, Ordering::SeqCst);
        watch(device, &self.shared.lost);
        self.current = None;
        self.rendered = None;
        self.live_keys.clear();
        self.errors.clear();
        self.latest = None;
        self.asked = None;
        self.prepared.clear();
        self.held.clear();
        self.generation += 1;
        off
    }

    /// The last occupant of the node keyed `key` that compiled live in a stain made current.
    pub fn last_valid(&self, key: NodeKey) -> Option<Occupant> {
        lock(&self.shared.last_valid).get(&key).cloned()
    }
}

/// The cache's drop stops the compile worker and waits for it (TASK-M2-42, REQ-VAL-192). The worker holds a clone of
/// the device and, through the shared state, every compiled pipeline. Left running, it released them on its own thread
/// after the cache was gone, and where it was their last holder that was the device's and the instance's teardown:
/// on lavapipe, the Vulkan loader's dlclose of each driver and of `libvulkan.so.1`, on the worker, while the main
/// thread, every test passed, was in `exit` calling the exit handlers those libraries registered; one whose library
/// had just been unmapped faulted (SIGSEGV). Closing both channels stops the worker at its next send, which finds no
/// receiver, or, idle with no job queued, at its next receive, which finds no sender: it compiles at most one more
/// job, and the drop returns once the worker has released what it held.
impl Drop for PipelineCache {
    fn drop(&mut self) {
        drop(std::mem::replace(&mut self.jobs, mpsc::channel().0));
        drop(std::mem::replace(&mut self.outcomes, mpsc::channel().1));
        if let Some(worker) = self.worker.take() {
            // A worker that panicked has already stopped; its panic was reported on its own thread.
            let _ = worker.join();
        }
    }
}

/// Sets `lost` when `device` is lost: wgpu's one callback for it.
fn watch(device: &wgpu::Device, lost: &Arc<AtomicBool>) {
    let lost = Arc::clone(lost);
    device.set_device_lost_callback(move |_, _| lost.store(true, Ordering::SeqCst));
}

/// `keys` as `stain`'s node keys: one per node, distinct.
fn check_keys(stain: &Stain, keys: &[NodeKey]) -> Result<(), RequestError> {
    if keys.len() != stain.nodes().len() {
        return Err(RequestError(format!(
            "{} node keys for {} nodes",
            keys.len(),
            stain.nodes().len()
        )));
    }
    let mut seen = keys.to_vec();
    seen.sort_unstable();
    seen.dedup();
    if seen.len() != keys.len() {
        return Err(RequestError("two nodes share a key".into()));
    }
    Ok(())
}

/// The answer to `job`: its compile, or none where a later request superseded it.
fn answer(shared: &Shared, job: &Job) -> Outcome {
    let superseded = !job.prepare && job.ticket < shared.superseded_below.load(Ordering::SeqCst);
    let (rendered, errors) = if superseded {
        (None, Vec::new())
    } else {
        // Caught, so the job is answered: an unanswered one is in flight for ever.
        catch_unwind(AssertUnwindSafe(|| resolve(shared, job))).unwrap_or_else(|_| {
            let why = "the compile panicked".to_owned();
            (None, vec![CompileError::Stain(why)])
        })
    };
    Outcome {
        ticket: job.ticket,
        rendered,
        errors,
    }
}

/// The worker's work on `job`: the stain as it can render, each failing node at its last valid occupant
/// ([`settle`]), compiled or taken from the cache; and the errors to surface.
fn resolve(shared: &Shared, job: &Job) -> (Option<Rendered>, Vec<CompileError>) {
    #[cfg(test)]
    assert!(!shared.panics.swap(false, Ordering::SeqCst), "a panic");
    let last_valid = lock(&shared.last_valid).clone();
    let Settled {
        stain,
        fragment,
        failed,
    } = match settle(&job.stain, &job.keys, job.tier, &last_valid) {
        Ok(s) => s,
        Err(e) => return (None, vec![e]),
    };
    let errors: Vec<CompileError> = failed
        .iter()
        .map(|(i, e)| CompileError::Node {
            node: *i,
            key: job.keys[*i],
            error: e.clone(),
        })
        .collect();
    let key = PipelineKey::new(&stain, job.tier);
    let cached = lock(&shared.cache).get(&key).cloned();
    let compiled = match cached {
        Some(c) => c,
        None => {
            shared.compiles.fetch_add(1, Ordering::SeqCst);
            let device = lock(&shared.device).clone();
            match create(&device, key, fragment) {
                Ok(c) => {
                    let c = Arc::new(c);
                    lock(&shared.cache).insert(key, Arc::clone(&c));
                    c
                }
                Err(e) => return (None, vec![CompileError::Stain(e)]),
            }
        }
    };
    (Some(Rendered::new(compiled, stain, &job.keys)), errors)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assemble::{Kind, Node};
    use validation::gpu::GpuHarness;
    use validation::negative_control;

    /// The source of `ftle` into a colour drawing the grey `v`, the pass-through combiner, and OUT.
    fn grey(v: usize) -> Stain {
        let node = |kind, occupant, inputs: &[Option<usize>]| Node {
            kind,
            occupant,
            inputs: inputs.to_vec(),
        };
        let colour =
            format!("fn colour(ctx: Ctx) -> vec3<f32> {{ return vec3<f32>({v}.0 / 16.0); }}");
        Stain::new(vec![
            node(Kind::Source, Occupant::Field("ftle".into()), &[]),
            node(Kind::Map, Occupant::Custom(colour), &[Some(0)]),
            node(
                Kind::Combiner,
                Occupant::Named("pass_through".into()),
                &[Some(1), None],
            ),
            node(Kind::Out, Occupant::None, &[Some(2)]),
        ])
        .unwrap_or_else(|e| panic!("{e}"))
    }

    /// N = 10 requests for ten stains of ten keys, after a prepare of an eleventh, all queued while the worker is held
    /// (`hold`): the worker compiles only the latest request, which becomes current, and the prepare. Without `hold`,
    /// the control, each request is waited for before the next, none is superseded, and all compile (perf review
    /// 5410218466 P1).
    fn check_superseded(hold: bool) {
        const N: usize = 10;
        let h = GpuHarness::new().expect("a GPU device");
        let mut cache = PipelineCache::new(h.device());
        let keys = [0, 1, 2, 3];
        let shared = Arc::clone(&cache.shared);
        let held = hold.then(|| lock(&shared.hold));
        cache
            .prepare(&grey(N), &keys, Tier::FULL)
            .unwrap_or_else(|e| panic!("{e}"));
        for v in 0..N {
            assert_eq!(
                cache.request(&grey(v), &keys, Tier::FULL),
                Ok(Requested::Queued)
            );
            if !hold {
                cache.wait();
            }
        }
        drop(held);
        cache.wait();
        let latest = PipelineKey::new(&grey(N - 1), Tier::FULL);
        assert_eq!(cache.current().expect("the latest").key(), latest);
        assert!(
            cache.get(PipelineKey::new(&grey(N), Tier::FULL)).is_some(),
            "the prepare was skipped"
        );
        assert_eq!(
            cache.compiles(),
            2,
            "the superseded requests compiled: the latest and the prepare are the two"
        );
        assert_eq!(cache.in_flight(), 0);
    }

    /// The cache's drop waits for the worker (TASK-M2-42, REQ-VAL-192). With the worker held (`hold`) on a prepare's
    /// job, a drop on another thread has not returned after 500 ms; once the worker is let go, the drop returns and the
    /// worker has released the shared state, which holds the device and every compiled pipeline: only this test's
    /// clone is left. With `job` false, the control, the worker is idle, so the drop returns at once, and the check
    /// that it waits fails.
    fn check_drop_waits(job: bool) {
        let h = GpuHarness::new().expect("a GPU device");
        let mut cache = PipelineCache::new(h.device());
        let shared = Arc::clone(&cache.shared);
        let held = lock(&shared.hold);
        if job {
            cache
                .prepare(&grey(1), &[0, 1, 2, 3], Tier::FULL)
                .unwrap_or_else(|e| panic!("{e}"));
        }
        let dropping = std::thread::spawn(move || drop(cache));
        let start = std::time::Instant::now();
        while !dropping.is_finished() && start.elapsed() < std::time::Duration::from_millis(500) {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let returned = dropping.is_finished();
        drop(held);
        dropping.join().expect("the drop's thread");
        assert!(
            !returned,
            "the cache's drop returned while the worker was still on its job"
        );
        assert_eq!(
            Arc::strong_count(&shared),
            1,
            "the worker still holds the shared state after the cache's drop"
        );
    }

    /// With the worker's hold taken, a request on an inline cache has compiled before it returns, on this thread, and
    /// the next poll makes it current; on a threaded cache (`inline` false, the control) the worker, held, has compiled
    /// nothing, so the check that this thread did fails.
    fn check_inline(inline: bool) {
        let h = GpuHarness::new().expect("a GPU device");
        let mut cache = if inline {
            PipelineCache::inline(h.device())
        } else {
            PipelineCache::new(h.device())
        };
        let shared = Arc::clone(&cache.shared);
        let held = lock(&shared.hold);
        let keys = [0, 1, 2, 3];
        assert_eq!(
            cache.request(&grey(1), &keys, Tier::FULL),
            Ok(Requested::Queued)
        );
        assert_eq!(
            cache.compiles(),
            1,
            "the request was not compiled on the caller's thread"
        );
        assert!(cache.poll(), "the poll did not take the answer");
        assert_eq!(
            cache.current().expect("the stain").key(),
            PipelineKey::new(&grey(1), Tier::FULL)
        );
        assert_eq!(cache.in_flight(), 0);
        drop(held);
    }

    #[test]
    fn an_inline_cache_compiles_on_the_callers_thread() {
        check_inline(true);
    }

    negative_control!(
        an_inline_cache_compiles_on_the_callers_thread,
        "a threaded cache, whose held worker has compiled nothing",
        expected = "not compiled on the caller's thread",
        check_inline(false)
    );

    /// A stain whose compile panics keeps the last valid pipeline, is an error, is no longer in flight, and the next
    /// compiles; with no panic, the control, it is no error.
    fn check_panic(panics: bool) {
        let h = GpuHarness::new().expect("a GPU device");
        let mut cache = PipelineCache::new(h.device());
        let keys = [0, 1, 2, 3];
        let ask = |cache: &mut PipelineCache, v: usize| {
            cache
                .request(&grey(v), &keys, Tier::FULL)
                .unwrap_or_else(|e| panic!("{e}"));
            cache.wait();
            cache.current().expect("a pipeline").key()
        };
        let key = |v: usize| PipelineKey::new(&grey(v), Tier::FULL);
        assert_eq!(ask(&mut cache, 1), key(1));
        cache.shared.panics.store(panics, Ordering::SeqCst);
        let after = ask(&mut cache, 2);
        assert_eq!(cache.in_flight(), 0, "the panicked compile is in flight");
        assert_eq!(cache.errors().len(), 1, "the panicked compile is no error");
        assert_eq!(after, key(1));
        assert_eq!(ask(&mut cache, 3), key(3));
        assert_eq!(cache.errors(), []);
    }

    #[test]
    fn fragment_cache_a_panicked_compile_is_an_error() {
        check_panic(true);
    }

    negative_control!(
        fragment_cache_a_panicked_compile_is_an_error,
        "a compile that does not panic",
        expected = "the panicked compile is no error",
        check_panic(false)
    );

    #[test]
    fn pipeline_teardown_drop_waits_for_the_worker() {
        check_drop_waits(true);
    }

    negative_control!(
        pipeline_teardown_drop_waits_for_the_worker,
        "with no job on, the worker stops at once, and the drop returns without waiting",
        expected = "the cache's drop returned while the worker was still on its job",
        check_drop_waits(false)
    );

    #[test]
    fn fragment_cache_superseded_requests_never_compile() {
        check_superseded(true);
    }

    negative_control!(
        fragment_cache_superseded_requests_never_compile,
        "with each request waited for before the next, none is superseded and all compile",
        expected = "the superseded requests compiled",
        check_superseded(false)
    );

    /// A colour that never reads its `unused`, so the proof leaves it out of the block.
    const UNUSED: &str =
        "// @uniform gain: f32 = 0.5 [0, 1]\n// @uniform unused: f32 = 0.5 [0, 1]\n\
                          fn colour(ctx: Ctx) -> vec3<f32> { return vec3<f32>(uniforms.gain); }";

    /// The stain holding [`UNUSED`] compiled, and `name` written at its colour's position: the write must succeed,
    /// whether the uniform is in the block or was left out of it.
    fn check_dropped_write(name: &str) {
        let h = GpuHarness::new().expect("a GPU device");
        let mut cache = PipelineCache::new(h.device());
        let mut stain = grey(0).nodes().to_vec();
        stain[1].occupant = Occupant::Custom(UNUSED.into());
        let stain = Stain::new(stain).unwrap_or_else(|e| panic!("{e}"));
        cache
            .request(&stain, &[0, 1, 2, 3], Tier::FULL)
            .unwrap_or_else(|e| panic!("{e}"));
        cache.wait();
        let c = cache.current().expect("the stain compiled");
        let block: Vec<&str> = c
            .blocks()
            .iter()
            .flat_map(|b| b.uniforms.iter().map(|u| u.name.as_str()))
            .collect();
        assert_eq!(block, ["gain"], "the block holds what can matter");
        if let Err(e) = c.write_param(h.queue(), 1, name, &[0.25]) {
            panic!("the write of `{name}` was refused: {e}");
        }
    }

    #[test]
    fn pipeline_runtime_a_dropped_uniform_takes_its_write() {
        check_dropped_write("gain");
        check_dropped_write("unused");
    }

    negative_control!(
        pipeline_runtime_a_dropped_uniform_takes_its_write,
        "a uniform the node does not declare",
        expected = "was refused",
        check_dropped_write("undeclared")
    );
}
