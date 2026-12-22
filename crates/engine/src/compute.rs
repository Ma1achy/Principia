//! The compute-pipeline entry point (R-297; REQ-SYS-074): every compute pipeline is created here, through
//! [`pipeline`], under an explicit fast-math setting ([`FastMath`], off by default). The harness's
//! dispatches go through it now, and the kernel's variant table later (TASK-M4-06). `cargo xtask lint
//! compute-pipelines` fails on a compute pipeline created anywhere else, and on a passthrough module anywhere else.
//!
//! What each backend compiles (parity contract §4, R-297's Applied note):
//! - **Metal, setting off:** wgpu 30 compiles MSL with the default `MTLCompileOptions`, which has fast-math on, and
//!   offers no switch (R-296's Result). So the module is translated to MSL here, with naga, wgpu's own translator, and
//!   given an in-source math-mode pragma, `#pragma METAL fp math_mode(safe)`, with the standard library's math functions
//!   taken in their precise forms: fast-math off. It is loaded through wgpu's passthrough, for this compute pipeline
//!   only. Vertex and fragment pipelines, the display, keep wgpu's own path, and may keep fast-math on.
//! - **Metal, setting on:** wgpu's own path, which compiles with fast-math on, given the module with its loops'
//!   continuing blocks pinned ([`continuing`]), as every Metal and DX12 translation here is.
//! - **Vulkan, setting off:** Vulkan's division is allowed 2.5 ulp, its square root inherits a reciprocal's and a
//!   reciprocal root's error, a driver may fuse a multiply and an add, and the compile offers no switch for any of them.
//!   So the module is rewritten first, each f32 division and square root replaced by a correctly rounded one
//!   ([`division`], [`sqrt`]), then written to SPIR-V here, with naga, from the module after both rewrites, and every
//!   float arithmetic result decorated `NoContraction` ([`contraction`]): no fused multiply-add, no reassociation. It is
//!   loaded through wgpu's passthrough, for this compute pipeline only. The correct rounding is for normal operands: a
//!   subnormal, zero, infinite or NaN one keeps the driver's own result, which may flush a subnormal or give
//!   `sqrt(-0.0)` either sign.
//! - **Vulkan, setting on:** wgpu's own path on the module as it is: the driver's own division and square root.
//! - **DX12, setting off:** wgpu compiles HLSL with FXC or DXC, whichever it finds, with language strictness and no
//!   IEEE strictness, and has no switch for it (its flags are fixed, for a WGSL module and an HLSL passthrough alike).
//!   So the module is translated to HLSL here, with naga, compiled with DXC (shader model 6.0) under IEEE strictness
//!   (the [`hlsl`] module), and the signed DXIL loaded through wgpu's passthrough, for this compute pipeline only.
//!   IEEE strictness stops reassociation and contraction, but its division and square root are the driver's, which need
//!   not be correctly rounded, and its `tanh` the driver's `Htan`, which need not be close: the module is rewritten
//!   first, each f32 division and square root replaced by a correctly rounded one ([`division`], [`sqrt`]) and each
//!   `tanh` by one built from `exp` ([`tanh`]), by Vulkan's pass.
//! - **DX12, setting on:** wgpu's own path, whose compile is the relaxed one, given the pinned module. Where that is FXC
//!   it fails on the survey, and wgpu panics: don't offer this setting for a march on DX12 before it compiles with DXC.
//!
//! [`compiled_modes`] states the same per backend, for a driver whose compile is measured; [`recorded_modes`] is what
//! the session header records, and withholds "Off" from a driver that is not on [`MEASURED`].
//!
//! [`pipeline`]: crate::compute::pipeline
//! [`FastMath`]: crate::contract::fast_math::FastMath
//! [`compiled_modes`]: crate::compute::compiled_modes
//! [`recorded_modes`]: crate::compute::recorded_modes
//! [`MEASURED`]: crate::compute::MEASURED

use std::cell::Cell;
use std::fmt;

use naga::back::msl;

mod continuing;
mod contraction;
mod division;
mod hlsl;
mod sqrt;
mod tanh;

pub use hlsl::{
    compile as dx12_compile, compute_entries, dx12_hlsl, dx12_hlsl_switches_kept,
    FLAGS as DXC_FLAGS, IEEE as DXC_IEEE, TARGET as DXC_TARGET,
};

use crate::contract::fast_math::{CompiledModes, FastMath, StageMode};
use crate::contract::profile::Api;

/// The pragma that compiles our MSL with fast-math off (MSL 3.2's math-mode pragma), the one that keeps each multiply
/// and add its own rounding, and the line that asks for the standard library's math functions in their precise forms,
/// as `MTLCompileOptions` with fast-math off does: the library picks its fast forms only while the compiler defines
/// `__METAL_MATH_FP32_FUNCTIONS_FAST__`. That line alone does not reach `metal::sqrt`, so the calls are also named in
/// their precise forms ([`precise_calls`]). Don't drop `contract(off)`: the safe math mode still fuses `a * b + c`,
/// and fuses one inlined copy of a function and not another, so a march resumed from a chunk boundary leaves the one
/// long dispatch's words.
pub const FAST_MATH_OFF_PRELUDE: &str =
    "#pragma METAL fp math_mode(safe)\n#pragma METAL fp contract(off)\n#undef __METAL_MATH_FP32_FUNCTIONS_FAST__\n";

/// A driver whose compute compile has been measured: the probe's divisions (`(x + 0.5) / 255.0` and a fuzzed set) match
/// the CPU's correctly rounded f32 division bit for bit with the setting off. Only a driver on this list is recorded as
/// compiled "off"; any other driver is recorded as wgpu's path with `driver_unverified` (a driver not measured, not one
/// measured to fail: a driver measured to fail is not listed).
///
/// An entry is keyed by the API and the start of the adapter's reported name, so one entry covers a driver's versions;
/// it names the run that measured it: the job and the tests that ran on that adapter and passed. Add an entry only with
/// such a run, never from a table or by analogy with another driver. The plan is unclear here; chose the adapter name
/// over the driver version because Metal reports no driver version of its own and lavapipe's changes with each Mesa.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MeasuredDriver {
    /// The graphics API.
    pub api: Api,
    /// The start of the adapter's reported name.
    pub adapter_prefix: &'static str,
    /// The run: the job, and the tests in it that measured the driver.
    pub run: &'static str,
}

/// The measured drivers: Metal on Apple's GPUs and lavapipe.
pub const MEASURED: &[MeasuredDriver] = &[
    MeasuredDriver {
        api: Api::Metal,
        adapter_prefix: "Apple",
        run: "the Mac's job queue (`orch/`): validation's compute_fast_math_* tests, \
              PRIN_GPU_BACKEND=metal",
    },
    MeasuredDriver {
        api: Api::Vulkan,
        adapter_prefix: "llvmpipe",
        run: "CI's gpu-shard jobs on Mesa lavapipe: validation's compute_fast_math_* tests, \
              PRIN_GPU_BACKEND=vulkan",
    },
];

/// Whether the adapter `name` on `api` is on [`MEASURED`].
pub fn driver_measured(api: Api, name: &str) -> bool {
    MEASURED
        .iter()
        .any(|m| m.api == api && name.starts_with(m.adapter_prefix))
}

/// What the session header records for the adapter `name` on `api` under `setting`: the stages' modes, and whether the
/// driver is unverified. On a driver not on [`MEASURED`] whose own path gives no switch (Vulkan), the table's "off"
/// would be a claim nothing observed, so each stage is recorded `Unknown` (wgpu's path, unobserved) and the driver as
/// unverified. Metal's and DX12's compute modes are our own compile's, but what the driver then executes is
/// unmeasured, and their display stages are wgpu's, so an unmeasured adapter is unverified the same way.
pub fn recorded_modes(api: Api, name: &str, setting: FastMath) -> Option<(CompiledModes, bool)> {
    let modes = compiled_modes(api, setting)?;
    if driver_measured(api, name) || api == Api::Webgpu {
        return Some((modes, false));
    }
    let unknown = CompiledModes {
        compute: StageMode::Unknown,
        vertex: StageMode::Unknown,
        fragment: StageMode::Unknown,
    };
    Some((unknown, true))
}

/// The mode each shader stage is compiled with on `api` when the compute setting is `setting`: what
/// [`pipeline`] does for the compute stage, and what wgpu's own path does for the display stages
/// (telemetry §5). `None` for a session that opens no GPU. On Metal, compute follows the setting and the display
/// stages compile with fast-math on (wgpu's default); on DX12, the same: compute follows the setting, and the display
/// stages compile with wgpu's flags, which are not IEEE-strict, so on; on Vulkan, the same: compute follows the setting (off is
/// the rewrite with correctly rounded divisions and square roots) and the display stages are wgpu's, on; on a backend that gives no
/// fast-math control and doesn't say, each is unknown. DX12's `On` says
/// the compile is wgpu's, without the IEEE flag; it is not a measurement that the compiler reassociates. A driver's "off" is recorded
/// only for one on [`MEASURED`]; [`recorded_modes`] is the header's.
pub fn compiled_modes(api: Api, setting: FastMath) -> Option<CompiledModes> {
    let all = |mode| CompiledModes {
        compute: mode,
        vertex: mode,
        fragment: mode,
    };
    match api {
        Api::None => None,
        Api::Metal | Api::Dx12 => Some(CompiledModes {
            compute: match setting {
                FastMath::Off => StageMode::Off,
                FastMath::On => StageMode::On,
            },
            vertex: StageMode::On,
            fragment: StageMode::On,
        }),
        Api::Vulkan => Some(CompiledModes {
            compute: match setting {
                FastMath::Off => StageMode::Off,
                FastMath::On => StageMode::On,
            },
            vertex: StageMode::On,
            fragment: StageMode::On,
        }),
        Api::Webgpu => Some(all(StageMode::Unknown)),
    }
}

/// The device features [`pipeline`] needs on `backend`: wgpu's passthrough on Metal, DX12 and Vulkan, none elsewhere.
pub fn required_features(backend: wgpu::Backend) -> wgpu::Features {
    match backend {
        wgpu::Backend::Metal | wgpu::Backend::Dx12 | wgpu::Backend::Vulkan => {
            wgpu::Features::PASSTHROUGH_SHADERS
        }
        _ => wgpu::Features::empty(),
    }
}

/// A compute shader: WGSL source and the entry point to build.
#[derive(Clone, Copy, Debug)]
pub struct ComputeShader<'a> {
    /// The pipeline's debug label.
    pub label: &'a str,
    /// The WGSL source.
    pub wgsl: &'a str,
    /// The `@compute` entry point.
    pub entry: &'a str,
}

/// Why a compute pipeline was not created, or not bound.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ComputeError(pub String);

impl fmt::Display for ComputeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ComputeError {}

fn error(message: impl Into<String>) -> ComputeError {
    ComputeError(message.into())
}

/// How the pipeline is built: our own MSL with fast-math off through the passthrough (Metal), our own HLSL compiled
/// with IEEE strictness through the passthrough (DX12), our own SPIR-V with no contraction through the passthrough
/// (Vulkan), or wgpu's own path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Path {
    Passthrough,
    Hlsl,
    Wgpu,
    /// Our own SPIR-V of the module with its f32 divisions and square roots replaced by correctly rounded ones
    /// ([`division`], [`sqrt`]) and every float arithmetic result decorated `NoContraction` ([`contraction`]).
    Strict,
}

/// The path for `setting` on `backend`, and the compute stage's mode as compiled; an error on a backend with no path
/// known to compile under the setting.
fn path(backend: wgpu::Backend, setting: FastMath) -> Result<(Path, StageMode), ComputeError> {
    let api = match backend {
        wgpu::Backend::Metal => Api::Metal,
        wgpu::Backend::Vulkan => Api::Vulkan,
        wgpu::Backend::Dx12 => Api::Dx12,
        other => {
            return Err(error(format!(
                "{other:?}: no compute path known to compile under the fast-math setting"
            )))
        }
    };
    let mode = compiled_modes(api, setting).map_or(StageMode::Unknown, |m| m.compute);
    let path = match (api, setting) {
        (Api::Metal, FastMath::Off) => Path::Passthrough,
        (Api::Dx12, FastMath::Off) => Path::Hlsl,
        (Api::Vulkan, FastMath::Off) => Path::Strict,
        _ => Path::Wgpu,
    };
    Ok((path, mode))
}

/// One buffer the entry point binds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Binding {
    group: u32,
    binding: u32,
    ty: wgpu::BufferBindingType,
}

/// The module's interface for one entry point: its buffers, sorted by group then binding; for each runtime-sized global,
/// in declaration order, its binding if the entry point uses it; its workgroup size; and whether it uses workgroup
/// memory.
#[derive(Debug, PartialEq, Eq)]
struct Interface {
    bindings: Vec<Binding>,
    sized: Vec<Option<(u32, u32)>>,
    workgroup_size: [u32; 3],
    uses_workgroup_memory: bool,
}

impl Interface {
    /// Whether the entry point reads a runtime-sized buffer's length, so its MSL needs the buffers' sizes.
    fn needs_sizes(&self) -> bool {
        self.sized.iter().any(Option::is_some)
    }

    /// The buffers of each group, `@group(0)` to the highest the entry point uses, empty for a group it doesn't.
    fn groups(&self) -> Vec<Vec<Binding>> {
        let count = self.bindings.last().map_or(0, |b| b.group + 1);
        (0..count)
            .map(|g| {
                self.bindings
                    .iter()
                    .filter(|b| b.group == g)
                    .copied()
                    .collect()
            })
            .collect()
    }
}

/// Parses and validates `wgsl`, and reads the interface of `entry`, which must be a compute entry point binding
/// buffers only.
fn interface(
    wgsl: &str,
    entry: &str,
) -> Result<(naga::Module, naga::valid::ModuleInfo, Interface), ComputeError> {
    let parsed = naga::front::wgsl::parse_str(wgsl).map_err(|e| error(e.emit_to_string(wgsl)))?;
    let validated = naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::all(),
    )
    .validate(&parsed)
    .map_err(|e| error(e.emit_to_string(wgsl)))?;
    // As wgpu does before translating: the module reduced to this entry point, its overrides at their defaults. The
    // interface is read from what is translated, so the buffer sizes' order is the translation's.
    let (module, info) = naga::back::pipeline_constants::process_overrides(
        &parsed,
        &validated,
        Some((naga::ShaderStage::Compute, entry)),
        &Default::default(),
    )
    .map_err(|e| error(format!("`{entry}`: {e}")))?;
    let (module, info) = (module.into_owned(), info.into_owned());
    let index = module
        .entry_points
        .iter()
        .position(|ep| ep.name == entry && ep.stage == naga::ShaderStage::Compute)
        .ok_or_else(|| error(format!("no @compute entry point `{entry}`")))?;
    let ep_info = info.get_entry_point(index);
    let mut bindings = Vec::new();
    let mut sized = Vec::new();
    let mut uses_workgroup_memory = false;
    for (handle, var) in module.global_variables.iter() {
        let used = !ep_info[handle].is_empty();
        let inner = &module.types[var.ty].inner;
        let br = var.binding.as_ref().map(|b| (b.group, b.binding));
        if inner.needs_host_buffer_byte_size(&module.types) {
            sized.push(br.filter(|_| used));
        }
        if !used {
            continue;
        }
        let ty = match var.space {
            naga::AddressSpace::WorkGroup => {
                uses_workgroup_memory = true;
                continue;
            }
            naga::AddressSpace::Private => continue,
            naga::AddressSpace::Storage { access } => wgpu::BufferBindingType::Storage {
                read_only: !access.contains(naga::StorageAccess::STORE),
            },
            naga::AddressSpace::Uniform => wgpu::BufferBindingType::Uniform,
            other => {
                return Err(error(format!(
                    "`{entry}` binds {other:?}: the compute entry point binds buffers only"
                )))
            }
        };
        if let naga::TypeInner::BindingArray { .. } = inner {
            return Err(error(format!(
                "`{entry}` binds a binding array: the compute entry point binds single buffers only"
            )));
        }
        let (group, binding) = br.ok_or_else(|| error("a buffer global with no binding"))?;
        bindings.push(Binding { group, binding, ty });
    }
    bindings.sort_by_key(|b| (b.group, b.binding));
    let workgroup_size = module.entry_points[index].workgroup_size;
    Ok((
        module,
        info,
        Interface {
            bindings,
            sized,
            workgroup_size,
            uses_workgroup_memory,
        },
    ))
}

/// The Metal buffer index `n`; Metal binds 31 buffers per stage, and wgpu's limits fewer, so a larger one is refused
/// before it is reached.
fn metal_slot(n: usize) -> Result<u8, ComputeError> {
    u8::try_from(n).map_err(|_| error(format!("buffer index {n}: more buffers than Metal binds")))
}

/// The passthrough's MSL for `entry`, and the entry point's name in it: [`msl_source`], the runtime-sized buffers'
/// byte sizes read from the buffer after the module's own, which [`ComputeKernel::bind`] binds in a group of its own.
/// Workgroup memory is refused: the passthrough gives it no length.
fn passthrough_msl(
    module: &naga::Module,
    info: &naga::valid::ModuleInfo,
    entry: &str,
    iface: &Interface,
) -> Result<(String, String), ComputeError> {
    if iface.uses_workgroup_memory {
        return Err(error(format!(
            "`{entry}` uses workgroup memory, which wgpu's passthrough gives no length"
        )));
    }
    let sizes = if iface.needs_sizes() {
        Some(metal_slot(iface.bindings.len())?)
    } else {
        None
    };
    msl_source(module, info, entry, iface, sizes)
}

/// `module`'s entry point `entry` as MSL, its buffers at the Metal buffer indices wgpu's pipeline layout gives them
/// (each group's bindings in order, group after group), the runtime-sized buffers' byte sizes read from the buffer at
/// `sizes`, and [`FAST_MATH_OFF_PRELUDE`] first. Returns the source and the entry point's name in it.
fn msl_source(
    module: &naga::Module,
    info: &naga::valid::ModuleInfo,
    entry: &str,
    iface: &Interface,
    sizes: Option<u8>,
) -> Result<(String, String), ComputeError> {
    let (module, info) = continuing::pin(module, info)?;
    let mut resources = msl::BindingMap::new();
    for (slot, b) in iface.bindings.iter().enumerate() {
        let target = msl::BindTarget {
            buffer: Some(metal_slot(slot)?),
            ..Default::default()
        };
        let br = naga::ResourceBinding {
            group: b.group,
            binding: b.binding,
        };
        resources.insert(br, target);
    }
    let options = msl::Options {
        // MSL 3.2, the first with the math-mode pragma: macOS 15's, the hosted runner's (R-186).
        lang_version: (3, 2),
        per_entry_point_map: msl::EntryPointResourceMap::from([(
            entry.to_owned(),
            msl::EntryPointResources {
                resources,
                immediates_buffer: None,
                sizes_buffer: sizes,
            },
        )]),
        fake_missing_bindings: false,
        // wgpu's own checks on a module it creates (`ShaderRuntimeChecks::checked`): bounds restricted.
        bounds_check_policies: naga::proc::BoundsCheckPolicies {
            index: naga::proc::BoundsCheckPolicy::Restrict,
            buffer: naga::proc::BoundsCheckPolicy::Restrict,
            image_load: naga::proc::BoundsCheckPolicy::Restrict,
            binding_array: naga::proc::BoundsCheckPolicy::Unchecked,
        },
        ..Default::default()
    };
    // The module holds this entry point alone ([`interface`] reduced it), so every entry point is this one.
    let pipeline_options = msl::PipelineOptions::default();
    let (source, translated) = msl::write_string(&module, &info, &options, &pipeline_options)
        .map_err(|e| error(format!("MSL translation of `{entry}`: {e}")))?;
    let name = translated
        .entry_point_names
        .into_iter()
        .next()
        .ok_or_else(|| error(format!("MSL translation of `{entry}` wrote no entry point")))?
        .map_err(|e| error(format!("MSL translation of `{entry}`: {e}")))?;
    Ok((
        format!("{FAST_MATH_OFF_PRELUDE}{}", precise_calls(&source)),
        name,
    ))
}

/// The standard library's float functions whose fast and precise forms differ, as naga's MSL calls them
/// (`metal::name(`).
const PRECISE_FORMS: [&str; 23] = [
    "sqrt",
    "rsqrt",
    "exp",
    "exp2",
    "log",
    "log2",
    "pow",
    "sin",
    "cos",
    "tan",
    "asin",
    "acos",
    "atan",
    "atan2",
    "sinh",
    "cosh",
    "tanh",
    "asinh",
    "acosh",
    "atanh",
    "length",
    "distance",
    "normalize",
];

/// `source` with each call of a [`PRECISE_FORMS`] function named in its precise form, `metal::precise::name(`. Don't
/// rely on the prelude's `#undef` for this: with it, `metal::sqrt` is still up to 2 ulp off the correctly rounded root
/// on an Apple M3 Pro (28 % of a fuzzed set), where `metal::precise::sqrt` matches it bit for bit, and one ulp in the
/// energy a regulariser freezes at registration grows over a march.
fn precise_calls(source: &str) -> String {
    let mut out = source.to_owned();
    for name in PRECISE_FORMS {
        out = out.replace(
            &format!("metal::{name}("),
            &format!("metal::precise::{name}("),
        );
    }
    out
}

/// The byte size of each runtime-sized global's buffer, in declaration order, as naga's MSL reads them: `members`
/// gives each one's binding when the entry point uses it, 0 otherwise; `groups` and `buffers` give the bound buffers'
/// sizes, group by group, in binding order.
fn size_words(
    members: &[Option<(u32, u32)>],
    groups: &[Vec<Binding>],
    sizes: &[Vec<u64>],
) -> Result<Vec<u32>, ComputeError> {
    let size_of = |(group, binding): (u32, u32)| -> Result<u32, ComputeError> {
        let g = group as usize;
        let k = groups
            .get(g)
            .and_then(|bs| bs.iter().position(|b| b.binding == binding))
            .ok_or_else(|| error(format!("@group({group}) @binding({binding}) is not bound")))?;
        u32::try_from(sizes[g][k])
            .map_err(|_| error(format!("@group({group}) @binding({binding}) is over 4 GiB")))
    };
    members
        .iter()
        .map(|m| Ok(m.map(size_of).transpose()?.unwrap_or(0)))
        .collect()
}

/// A buffer's bytes `offset..offset + size`, as one binding sees them.
#[derive(Clone, Copy, Debug)]
pub struct Range<'a> {
    /// The buffer.
    pub buffer: &'a wgpu::Buffer,
    /// The first byte, a multiple of the device's offset alignment.
    pub offset: u64,
    /// The bytes.
    pub size: u64,
}

impl<'a> Range<'a> {
    /// The whole of `buffer`.
    pub fn whole(buffer: &'a wgpu::Buffer) -> Self {
        Range {
            buffer,
            offset: 0,
            size: buffer.size(),
        }
    }

    /// The range bound at its own size, not as "the rest of the buffer": DX12 pads a buffer that can be a uniform up
    /// to 256 bytes, and an unsized binding is the padded size, so the shader's `arrayLength` would read the padding as
    /// elements.
    fn resource(&self) -> wgpu::BindingResource<'a> {
        match wgpu::BufferSize::new(self.size) {
            Some(size) => wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                buffer: self.buffer,
                offset: self.offset,
                size: Some(size),
            }),
            None => self.buffer.as_entire_binding(),
        }
    }
}

/// The runtime-sized buffers' sizes, for the passthrough path: its own bind group, after the module's, holding one
/// uniform buffer of one u32 per runtime-sized global, in declaration order.
struct Sizes {
    layout: wgpu::BindGroupLayout,
    members: Vec<Option<(u32, u32)>>,
}

/// A compute pipeline built by [`pipeline`], with its bind group layouts. Bind its buffers with
/// [`ComputeKernel::bind`] and set it on a pass with [`ComputeKernel::set`].
pub struct ComputeKernel {
    pipeline: wgpu::ComputePipeline,
    layouts: Vec<wgpu::BindGroupLayout>,
    groups: Vec<Vec<Binding>>,
    sizes: Option<Sizes>,
    mode: StageMode,
}

/// The bind groups of one [`ComputeKernel`]'s buffers, from [`ComputeKernel::bind`].
pub struct Bindings {
    groups: Vec<wgpu::BindGroup>,
}

thread_local! {
    /// The calls of [`pipeline`] on this thread, from none: a count, not a number the constants register holds
    /// (dd_generation_root §3.8 reads the crates' settled defaults and thresholds from it), so it starts at the count's
    /// default.
    static CREATED: Cell<u64> = Cell::default();
}

/// The compute pipelines [`pipeline`] has been asked to create on this thread, each a shader module and its pipeline,
/// whether or not the creation succeeded: what a caller reads to show that an edit created none (REQ-DEC-007, a
/// uniform edit recompiles nothing). Per thread, so that tests running side by side do not count each other's.
pub fn pipelines_created() -> u64 {
    CREATED.with(Cell::get)
}

/// Each loop of the WGSL module `wgsl` that naga's MSL or HLSL writer would misread, one line each: its continuing block
/// or `break if` reads a value the loop's body computes, which the writers re-evaluate after the continuing block's
/// stores, or its `break if` is evaluated after the continuing block, where the MSL writer re-evaluates the block's own
/// values. In the module as parsed, or with `pinned`, as the Metal and DX12 paths translate it, where there are none.
pub fn continuing_misreads(wgsl: &str, pinned: bool) -> Result<Vec<String>, ComputeError> {
    let module = naga::front::wgsl::parse_str(wgsl).map_err(|e| error(e.emit_to_string(wgsl)))?;
    if !pinned {
        return continuing::hazards(&module);
    }
    let info = naga::valid::Validator::new(
        naga::valid::ValidationFlags::all(),
        naga::valid::Capabilities::all(),
    )
    .validate(&module)
    .map_err(|e| error(e.emit_to_string(wgsl)))?;
    continuing::hazards(&continuing::pin(&module, &info)?.0)
}

/// Creates the compute pipeline for `shader` on `device` under the fast-math `setting`. On Metal with the
/// setting off, the module is compiled from our own MSL with fast-math off and loaded through wgpu's passthrough; on
/// DX12 with the setting off, from our own HLSL compiled with IEEE strictness and loaded the same way; on Vulkan with
/// the setting off, from our own SPIR-V with no contraction, loaded the same way; the device must have
/// [`required_features`]. Otherwise wgpu's own path builds it. Either way wgpu validates the WGSL as
/// it does any module, and an error, from the WGSL, the translation or wgpu, is returned, not raised on the device.
/// The layout is explicit: the entry point's buffers, by group and binding, `@group(n)` for each group up to the
/// highest it uses. The passthrough paths bind buffers only, and Metal's no workgroup memory.
pub fn pipeline(
    device: &wgpu::Device,
    shader: &ComputeShader<'_>,
    setting: FastMath,
) -> Result<ComputeKernel, ComputeError> {
    CREATED.with(|n| n.set(n.get() + 1));
    let backend = device.adapter_info().backend;
    let (path, mode) = path(backend, setting)?;
    let ComputeShader { label, wgsl, entry } = *shader;
    // wgpu validates the module first, against the device's features, as it does any module; only a module it accepts
    // is translated.
    let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let validated = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some(label),
        source: wgpu::ShaderSource::Wgsl(wgsl.into()),
    });
    if let Some(e) = pollster::block_on(scope.pop()) {
        return Err(error(format!("compute shader `{entry}`: {e}")));
    }
    let (module, info, iface) = interface(wgsl, entry)?;
    let native = match path {
        Path::Passthrough => Some(Native::Msl(passthrough_msl(&module, &info, entry, &iface)?)),
        Path::Hlsl => {
            let (source, name) = hlsl::hlsl_source(wgsl, entry, &iface)?;
            Some(Native::Dxil(hlsl::compile(&source, &name)?, name))
        }
        Path::Strict => Some(Native::Spirv(contraction::strict_spirv(
            wgsl, entry, &iface,
        )?)),
        Path::Wgpu => None,
    };
    // wgpu's own path on Metal and DX12 runs the same MSL and HLSL writers, so it is handed the pinned module too.
    // Vulkan's SPIR-V keeps a continuing block's values the body's, and is left as it is.
    let pinned = (path == Path::Wgpu
        && matches!(backend, wgpu::Backend::Metal | wgpu::Backend::Dx12))
    .then(|| continuing::pin(&module, &info))
    .transpose()?;
    let groups = iface.groups();
    let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
    let layouts: Vec<wgpu::BindGroupLayout> = groups
        .iter()
        .map(|bindings| {
            let entries: Vec<_> = bindings
                .iter()
                .map(|b| buffer_entry(b.binding, b.ty))
                .collect();
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some(label),
                entries: &entries,
            })
        })
        .collect();
    let sizes = (matches!(native, Some(Native::Msl(..))) && iface.needs_sizes()).then(|| Sizes {
        layout: device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("buffer sizes"),
            entries: &[buffer_entry(0, wgpu::BufferBindingType::Uniform)],
        }),
        members: iface.sized.clone(),
    });
    let mut all: Vec<Option<&wgpu::BindGroupLayout>> = layouts.iter().map(Some).collect();
    all.extend(sizes.as_ref().map(|s| Some(&s.layout)));
    let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some(label),
        bind_group_layouts: &all,
        immediate_size: 0,
    });
    let (shader_module, entry_point) = match native {
        None => match pinned {
            None => (validated, entry.to_owned()),
            Some((pinned, _)) => {
                let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                    label: Some(label),
                    source: wgpu::ShaderSource::Naga(std::borrow::Cow::Owned(pinned)),
                });
                (module, entry.to_owned())
            }
        },
        Some(Native::Msl((msl, name))) => {
            let descriptor = passthrough_descriptor(label, msl, &name, iface.workgroup_size);
            // SAFETY: the MSL is naga's translation of the module wgpu validates above, its buffers at the indices
            // wgpu's layout gives them and their sizes bound beside them; nothing else is passed through.
            let module = unsafe { device.create_shader_module_passthrough(descriptor) };
            (module, name)
        }
        Some(Native::Dxil(bytes, name)) => {
            let descriptor = dxbc_descriptor(label, bytes, &name, iface.workgroup_size);
            // SAFETY: the bytecode is DXC's compile of naga's translation of the module wgpu validates above, its
            // buffers at the registers wgpu's root signature gives them; nothing else is passed through.
            let module = unsafe { device.create_shader_module_passthrough(descriptor) };
            (module, name)
        }
        Some(Native::Spirv(words)) => {
            let descriptor = spirv_descriptor(label, words, entry, iface.workgroup_size);
            // SAFETY: the words are naga's SPIR-V of the module wgpu validates above (its divisions and square roots replaced), with
            // decorations added and nothing else changed; its buffers at the sets and bindings wgpu's layout gives them.
            let module = unsafe { device.create_shader_module_passthrough(descriptor) };
            (module, entry.to_owned())
        }
    };
    let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: Some(label),
        layout: Some(&layout),
        module: &shader_module,
        entry_point: Some(&entry_point),
        compilation_options: Default::default(),
        cache: None,
    });
    if let Some(e) = pollster::block_on(scope.pop()) {
        return Err(error(format!("compute pipeline `{entry}`: {e}")));
    }
    Ok(ComputeKernel {
        pipeline,
        layouts,
        groups,
        sizes,
        mode,
    })
}

/// wgpu's passthrough module descriptor, named here alone (`cargo xtask lint compute-pipelines`).
type PassthroughDescriptor<'a> = wgpu::ShaderModuleDescriptorPassthrough<'a>;

/// A module's native code for the passthrough: MSL and its entry point's name, shader bytecode and its name, or
/// SPIR-V words, whose entry point keeps the module's name.
enum Native {
    Msl((String, String)),
    Dxil(Vec<u8>, String),
    Spirv(Vec<u32>),
}

/// The passthrough module of `msl`, labelled `label`, its one entry point `name` with its workgroup size: MSL alone,
/// for Metal.
fn passthrough_descriptor<'a>(
    label: &'a str,
    msl: String,
    name: &'a str,
    workgroup_size: [u32; 3],
) -> PassthroughDescriptor<'a> {
    let [x, y, z] = workgroup_size;
    PassthroughDescriptor {
        label: Some(label),
        entry_points: vec![wgpu::PassthroughShaderEntryPoint {
            name: name.into(),
            workgroup_size: (x, y, z),
        }]
        .into(),
        msl: Some(msl.into()),
        ..Default::default()
    }
}

/// The passthrough module of `bytecode`, labelled `label`, its one entry point `name` with its workgroup size:
/// shader bytecode (a DXBC container) alone, for DX12 (wgpu's `dxil` field takes it untouched).
fn dxbc_descriptor<'a>(
    label: &'a str,
    bytecode: Vec<u8>,
    name: &'a str,
    workgroup_size: [u32; 3],
) -> PassthroughDescriptor<'a> {
    let [x, y, z] = workgroup_size;
    PassthroughDescriptor {
        label: Some(label),
        entry_points: vec![wgpu::PassthroughShaderEntryPoint {
            name: name.into(),
            workgroup_size: (x, y, z),
        }]
        .into(),
        dxil: Some(bytecode.into()),
        ..Default::default()
    }
}

/// The passthrough module of `words`, labelled `label`, its one entry point `name` with its workgroup size: SPIR-V
/// alone, for Vulkan.
fn spirv_descriptor<'a>(
    label: &'a str,
    words: Vec<u32>,
    name: &'a str,
    workgroup_size: [u32; 3],
) -> PassthroughDescriptor<'a> {
    let [x, y, z] = workgroup_size;
    PassthroughDescriptor {
        label: Some(label),
        entry_points: vec![wgpu::PassthroughShaderEntryPoint {
            name: name.into(),
            workgroup_size: (x, y, z),
        }]
        .into(),
        spirv: Some(words.into()),
        ..Default::default()
    }
}

fn buffer_entry(binding: u32, ty: wgpu::BufferBindingType) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Buffer {
            ty,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

impl ComputeKernel {
    /// The compute stage's fast-math mode as compiled.
    pub fn mode(&self) -> StageMode {
        self.mode
    }

    /// The bind groups for `buffers`: one slice per group, from `@group(0)` to the highest the entry point uses (an
    /// empty slice for a group it doesn't), each holding a whole buffer for each of the group's bindings in order. On
    /// the passthrough path, a last group holds the runtime-sized buffers' sizes.
    pub fn bind(
        &self,
        device: &wgpu::Device,
        buffers: &[&[&wgpu::Buffer]],
    ) -> Result<Bindings, ComputeError> {
        let ranges: Vec<Vec<Range<'_>>> = buffers
            .iter()
            .map(|group| group.iter().map(|&b| Range::whole(b)).collect())
            .collect();
        let groups: Vec<&[Range<'_>]> = ranges.iter().map(Vec::as_slice).collect();
        self.bind_ranges(device, &groups)
    }

    /// [`ComputeKernel::bind`] with each buffer bound over a range of its bytes ([`Range`]).
    pub fn bind_ranges(
        &self,
        device: &wgpu::Device,
        buffers: &[&[Range<'_>]],
    ) -> Result<Bindings, ComputeError> {
        if buffers.len() != self.groups.len() {
            return Err(error(format!(
                "{} bind groups given; the entry point has {}",
                buffers.len(),
                self.groups.len()
            )));
        }
        let mut groups = Vec::new();
        for (g, (bindings, given)) in self.groups.iter().zip(buffers).enumerate() {
            if bindings.len() != given.len() {
                return Err(error(format!(
                    "group {g}: {} buffers given; the entry point binds {}",
                    given.len(),
                    bindings.len()
                )));
            }
            let entries: Vec<_> = bindings
                .iter()
                .zip(given.iter())
                .map(|(b, range)| wgpu::BindGroupEntry {
                    binding: b.binding,
                    resource: range.resource(),
                })
                .collect();
            groups.push(device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: &self.layouts[g],
                entries: &entries,
            }));
        }
        if let Some(sizes) = &self.sizes {
            let bytes: Vec<Vec<u64>> = buffers
                .iter()
                .map(|group| group.iter().map(|r| r.size).collect())
                .collect();
            let words = size_words(&sizes.members, &self.groups, &bytes)?;
            groups.push(sizes_group(device, &sizes.layout, &words));
        }
        Ok(Bindings { groups })
    }

    /// [`ComputeKernel::bind_ranges`] for an entry of one group whose buffers are given by binding number: `buffers[b]`
    /// is binding `b`'s. A binding the entry does not read is skipped: naga drops an unread binding from the module, so
    /// one entry of a family (a pair whose march reads no `N_sub` table) binds fewer than its declaration lists, and a
    /// positional bind would shift every buffer after it.
    pub fn bind_by_binding(
        &self,
        device: &wgpu::Device,
        buffers: &[Range<'_>],
    ) -> Result<Bindings, ComputeError> {
        if self.groups.len() != 1 {
            return Err(error(format!(
                "one bind group given; the entry point has {}",
                self.groups.len()
            )));
        }
        let mut used = Vec::new();
        for b in &self.groups[0] {
            let range = buffers.get(b.binding as usize).ok_or_else(|| {
                error(format!(
                    "binding {} read by the entry point; {} buffers given",
                    b.binding,
                    buffers.len()
                ))
            })?;
            used.push(*range);
        }
        self.bind_ranges(device, &[&used])
    }

    /// Sets the pipeline and `bindings` on `pass`, ready to dispatch.
    pub fn set(&self, pass: &mut wgpu::ComputePass<'_>, bindings: &Bindings) {
        pass.set_pipeline(&self.pipeline);
        for (g, group) in bindings.groups.iter().enumerate() {
            pass.set_bind_group(g as u32, group, &[]);
        }
    }
}

/// The bind group holding `words`, the runtime-sized buffers' byte sizes, in a uniform buffer.
fn sizes_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    words: &[u32],
) -> wgpu::BindGroup {
    use wgpu::util::DeviceExt;
    let bytes: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
    let buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("buffer sizes"),
        contents: &bytes,
        usage: wgpu::BufferUsages::UNIFORM,
    });
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("buffer sizes"),
        layout,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: buffer.as_entire_binding(),
        }],
    })
}

#[cfg(test)]
mod tests;
