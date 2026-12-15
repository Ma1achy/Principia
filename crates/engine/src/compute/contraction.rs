//! Vulkan compute with the setting off: our own SPIR-V, every float arithmetic result decorated `NoContraction`.
//!
//! A Vulkan driver may fuse `a * b + c` into one rounding (NVIDIA's does), and reassociate, unless the SPIR-V forbids
//! it on the instruction; naga's SPIR-V writer never does, and wgpu has no switch. So the module, its divisions and square roots already
//! replaced by correctly rounded ones ([`super::division`], [`super::sqrt`]), is written to SPIR-V here with naga, wgpu's own writer,
//! and each result of a float arithmetic instruction gets `OpDecorate <id> NoContraction` in the annotation section.
//! The words are loaded through wgpu's passthrough, for this compute pipeline only.
//!
//! `NoContraction` reaches the arithmetic instructions alone: an extended instruction (`fma`, `mix`, `length`,
//! `cross`, ...) is the driver's own implementation, and `fma` is meant to fuse.
//!
//! The writer's options are wgpu's own for Vulkan, so the decorations are the only intended difference from wgpu's
//! path, except where wgpu's depend on the device, which the passthrough cannot read: there the choice valid on every
//! device, SPIR-V 1.0 (the storage-buffer class by its extension, core since Vulkan 1.1), bounds checks by clamping
//! whether or not the device is robust, and workgroup memory zeroed by the shader. The bindings are wgpu's too: on
//! Vulkan, wgpu numbers a group's bindings densely, in binding order, so `@binding(2)` of a group whose layout holds
//! bindings 0 and 2 is Vulkan's binding 1. Don't write the WGSL's own numbers (naga's `fake_missing_bindings`): the
//! module would read the wrong buffer wherever a group skips a binding.

use spirv::{Decoration, Op};

use super::{error, ComputeError, Interface};

/// The float arithmetic instructions: the SPIR-V specification's arithmetic instructions whose operands are floats.
/// Each has its result id in its second operand word.
pub(super) const ARITHMETIC: [Op; 14] = [
    Op::FNegate,
    Op::FAdd,
    Op::FSub,
    Op::FMul,
    Op::FDiv,
    Op::FRem,
    Op::FMod,
    Op::VectorTimesScalar,
    Op::MatrixTimesScalar,
    Op::VectorTimesMatrix,
    Op::MatrixTimesVector,
    Op::MatrixTimesMatrix,
    Op::OuterProduct,
    Op::Dot,
];

/// The instructions a module's layout puts before its types: the capabilities, extensions, imports, memory model,
/// entry points and execution modes, the debug section and the annotation section.
const PREAMBLE: [Op; 22] = [
    Op::Capability,
    Op::Extension,
    Op::ExtInstImport,
    Op::MemoryModel,
    Op::EntryPoint,
    Op::ExecutionMode,
    Op::ExecutionModeId,
    Op::String,
    Op::SourceExtension,
    Op::Source,
    Op::SourceContinued,
    Op::Name,
    Op::MemberName,
    Op::ModuleProcessed,
    Op::Decorate,
    Op::MemberDecorate,
    Op::DecorationGroup,
    Op::GroupDecorate,
    Op::GroupMemberDecorate,
    Op::DecorateId,
    Op::DecorateString,
    Op::MemberDecorateString,
];

/// The strict SPIR-V of `wgsl`'s compute entry point `entry`: its divisions and square roots replaced, written by naga, and every float
/// arithmetic result decorated `NoContraction`, its buffers at the bindings wgpu's layout of `iface` gives them. What
/// [`super::pipeline`] hands the driver on Vulkan with the setting off.
pub(super) fn strict_spirv(
    wgsl: &str,
    entry: &str,
    iface: &Interface,
) -> Result<Vec<u32>, ComputeError> {
    no_contraction(&undecorated(wgsl, entry, iface)?)
}

/// [`strict_spirv`] without the decorations: naga's SPIR-V of the module with its divisions and square roots
/// replaced.
pub(super) fn undecorated(
    wgsl: &str,
    entry: &str,
    iface: &Interface,
) -> Result<Vec<u32>, ComputeError> {
    let strict = super::division::strict(wgsl)?;
    // As wgpu does before writing: the module reduced to this entry point, its overrides at their defaults.
    let (module, info) = naga::back::pipeline_constants::process_overrides(
        &strict.module,
        &strict.info,
        Some((naga::ShaderStage::Compute, entry)),
        &Default::default(),
    )
    .map_err(|e| error(format!("`{entry}`: {e}")))?;
    let mut binding_map = naga::back::spv::BindingMap::new();
    for (group, bindings) in (0u32..).zip(iface.groups()) {
        for (index, b) in (0u32..).zip(bindings) {
            binding_map.insert(
                naga::ResourceBinding {
                    group,
                    binding: b.binding,
                },
                naga::back::spv::BindingInfo {
                    descriptor_set: group,
                    binding: index,
                    binding_array_size: None,
                },
            );
        }
    }
    let restrict = naga::proc::BoundsCheckPolicy::Restrict;
    let options = naga::back::spv::Options {
        lang_version: (1, 0),
        flags: naga::back::spv::WriterFlags::FORCE_POINT_SIZE
            | naga::back::spv::WriterFlags::LABEL_VARYINGS,
        capabilities: None,
        bounds_check_policies: naga::proc::BoundsCheckPolicies {
            index: restrict,
            buffer: restrict,
            image_load: restrict,
            binding_array: naga::proc::BoundsCheckPolicy::Unchecked,
        },
        zero_initialize_workgroup_memory:
            naga::back::spv::ZeroInitializeWorkgroupMemoryMode::Polyfill,
        force_loop_bounding: true,
        ray_query_initialization_tracking: true,
        use_storage_input_output_16: false,
        fake_missing_bindings: false,
        binding_map,
        debug_info: None,
        task_dispatch_limits: None,
        mesh_shader_primitive_indices_clamp: true,
        trace_ray_argument_validation: true,
        emit_int_div_checks: true,
    };
    let pipeline = naga::back::spv::PipelineOptions {
        shader_stage: naga::ShaderStage::Compute,
        entry_point: entry.to_owned(),
    };
    naga::back::spv::write_vec(&module, &info, &options, Some(&pipeline))
        .map_err(|e| error(format!("SPIR-V of `{entry}`: {e}")))
}

/// One instruction of a SPIR-V module: its opcode and its words, the first included.
fn instructions(words: &[u32]) -> impl Iterator<Item = Result<(u32, &[u32]), ComputeError>> {
    let mut rest = words.get(HEADER..).unwrap_or_default();
    std::iter::from_fn(move || {
        let &first = rest.first()?;
        let count = (first >> 16) as usize;
        if count == 0 || count > rest.len() {
            let left = rest.len();
            rest = &[];
            return Some(Err(error(format!(
                "SPIR-V: an instruction of {count} words with {left} left"
            ))));
        }
        let (instruction, tail) = rest.split_at(count);
        rest = tail;
        Some(Ok((first & 0xffff, instruction)))
    })
}

/// A SPIR-V module's header, before its first instruction: one word per field.
#[allow(dead_code)]
#[repr(C)]
struct Header {
    magic: u32,
    version: u32,
    generator: u32,
    bound: u32,
    schema: u32,
}

/// The words of [`Header`].
const HEADER: usize = std::mem::size_of::<Header>() / std::mem::size_of::<u32>();

/// `words` with `OpDecorate <id> NoContraction` for the result `<id>` of each [`ARITHMETIC`] instruction, placed at
/// the end of the annotation section, before the first type. The bound is unchanged: no id is new.
pub(super) fn no_contraction(words: &[u32]) -> Result<Vec<u32>, ComputeError> {
    if words.len() < HEADER || words[0] != spirv::MAGIC_NUMBER {
        return Err(error("SPIR-V: no module header"));
    }
    let arithmetic: Vec<u32> = ARITHMETIC.iter().map(|&op| op as u32).collect();
    let preamble: Vec<u32> = PREAMBLE.iter().map(|&op| op as u32).collect();
    let mut at = None;
    let mut offset = HEADER;
    let mut results = Vec::new();
    for instruction in instructions(words) {
        let (op, instruction) = instruction?;
        if at.is_none() && !preamble.contains(&op) {
            at = Some(offset);
        }
        if arithmetic.contains(&op) {
            let &id = instruction
                .get(2)
                .ok_or_else(|| error("SPIR-V: an arithmetic instruction with no result"))?;
            results.push(id);
        }
        offset += instruction.len();
    }
    let at = at.ok_or_else(|| error("SPIR-V: a module with no types"))?;
    let decorate = (3 << 16) | Op::Decorate as u32;
    let mut out = Vec::with_capacity(words.len() + 3 * results.len());
    out.extend_from_slice(&words[..at]);
    for id in results {
        out.extend([decorate, id, Decoration::NoContraction as u32]);
    }
    out.extend_from_slice(&words[at..]);
    Ok(out)
}

/// What a module holds against contraction, for the tests: each [`ARITHMETIC`] instruction's opcode and result id, the
/// ids decorated `NoContraction`, each in order, and the offsets in words of the last such decoration and of the first
/// instruction after the annotation section.
#[cfg(test)]
#[derive(Debug, Default)]
pub(super) struct Decorations {
    pub results: Vec<(u32, u32)>,
    pub decorated: Vec<u32>,
    pub last_decoration: Option<usize>,
    pub first_type: Option<usize>,
}

#[cfg(test)]
pub(super) fn decorations(words: &[u32]) -> Decorations {
    let mut d = Decorations::default();
    let mut offset = HEADER;
    for instruction in instructions(words) {
        let (op, instruction) = instruction.expect("the module parses");
        if ARITHMETIC.iter().any(|&a| a as u32 == op) {
            d.results.push((op, instruction[2]));
        }
        if op == Op::Decorate as u32 && instruction[2] == Decoration::NoContraction as u32 {
            d.decorated.push(instruction[1]);
            d.last_decoration = Some(offset);
        }
        if d.first_type.is_none() && !PREAMBLE.iter().any(|&p| p as u32 == op) {
            d.first_type = Some(offset);
        }
        offset += instruction.len();
    }
    d
}
