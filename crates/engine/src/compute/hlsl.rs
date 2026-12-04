//! DX12 compute with the setting off: naga's HLSL for the module, compiled here by FXC with IEEE strictness, and the
//! bytecode loaded through wgpu's passthrough.
//!
//! Don't hand the HLSL to wgpu's own HLSL passthrough: it reaches the same compile call as a WGSL module, whose flags
//! (language strictness only, for FXC and for DXC alike) have no IEEE-strict switch, and compilers without it may
//! reassociate and contract. Bytecode passed as DXIL goes into the pipeline's shader bytecode untouched, so the
//! flag is ours to set. FXC (`d3dcompiler_47.dll`) ships with Windows; DXC does not, and wgpu falls back to FXC
//! without it, so FXC is the one compiler every machine has. Shader model 5.1 is FXC's last.

use naga::back::hlsl;

use super::{error, Binding, ComputeError, Interface};

/// The compile target of a compute entry point: FXC's last shader model.
#[cfg_attr(not(all(windows, feature = "dx12")), allow(dead_code))]
pub const TARGET: &str = "cs_5_1";

/// The HLSL register class a buffer binding lives in, as wgpu's DX12 layout assigns it: uniform buffers are constant
/// buffer views, read-only storage is a shader resource view, read-write storage an unordered access view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Class {
    Cbv,
    Srv,
    Uav,
}

fn class(ty: wgpu::BufferBindingType) -> Class {
    match ty {
        wgpu::BufferBindingType::Uniform => Class::Cbv,
        wgpu::BufferBindingType::Storage { read_only: true } => Class::Srv,
        wgpu::BufferBindingType::Storage { read_only: false } => Class::Uav,
    }
}

/// Where wgpu's DX12 pipeline layout puts each buffer: register space 0, with a register counter per class running on
/// from one binding to the next, group after group in binding order. The root signature wgpu builds for the
/// pipeline has exactly these registers, so a shader bound elsewhere reads the wrong buffer.
pub(super) fn register_map(bindings: &[Binding]) -> hlsl::BindingMap {
    let mut next = [0u32; 3];
    let mut map = hlsl::BindingMap::new();
    for b in bindings {
        let slot = &mut next[class(b.ty) as usize];
        map.insert(
            naga::ResourceBinding {
                group: b.group,
                binding: b.binding,
            },
            hlsl::BindTarget {
                space: 0,
                register: *slot,
                binding_array_size: None,
                dynamic_storage_buffer_offsets_index: None,
                restrict_indexing: false,
            },
        );
        *slot += 1;
    }
    map
}

/// `module`'s entry point `entry` as HLSL for [`TARGET`], its buffers at [`register_map`]'s registers, and the
/// entry point's name in it. A runtime-sized buffer's length is read in the shader (`GetDimensions`), so no sizes
/// buffer is bound.
pub(super) fn hlsl_source(
    module: &naga::Module,
    info: &naga::valid::ModuleInfo,
    entry: &str,
    iface: &Interface,
) -> Result<(String, String), ComputeError> {
    let options = hlsl::Options {
        shader_model: hlsl::ShaderModel::V5_1,
        binding_map: register_map(&iface.bindings),
        fake_missing_bindings: false,
        // wgpu's checks on a module it creates, bounds restricted. Not its forced loop bounding: that rewrites the
        // loops the CPU reference runs unbounded.
        restrict_indexing: true,
        force_loop_bounding: false,
        zero_initialize_workgroup_memory: true,
        ..Default::default()
    };
    // The module holds this entry point alone (`interface` reduced it).
    let pipeline_options = hlsl::PipelineOptions {
        entry_point: Some((naga::ShaderStage::Compute, entry.to_owned())),
    };
    let mut source = String::new();
    let reflection = hlsl::Writer::new(&mut source, &options, &pipeline_options)
        .write(module, info, None)
        .map_err(|e| error(format!("HLSL translation of `{entry}`: {e}")))?;
    let name = reflection
        .entry_point_names
        .into_iter()
        .next()
        .ok_or_else(|| {
            error(format!(
                "HLSL translation of `{entry}` wrote no entry point"
            ))
        })?
        .map_err(|e| error(format!("HLSL translation of `{entry}`: {e}")))?;
    Ok((source, name))
}

/// `source`'s entry point `entry` compiled for [`TARGET`] with IEEE strictness, as shader bytecode.
#[cfg(all(windows, feature = "dx12"))]
pub(super) fn compile(source: &str, entry: &str) -> Result<Vec<u8>, ComputeError> {
    compile_with(source, entry, FXC_FLAGS)
}

/// [`compile`] under `flags`: the one call [`compile`] makes, so a test can vary the flags of the shipped call.
#[cfg(all(windows, feature = "dx12"))]
pub(super) fn compile_with(source: &str, entry: &str, flags: u32) -> Result<Vec<u8>, ComputeError> {
    use std::ffi::CString;
    use windows::core::PCSTR;
    use windows::Win32::Graphics::Direct3D::Fxc::D3DCompile;
    use windows::Win32::Graphics::Direct3D::ID3DBlob;

    let entry_c = CString::new(entry).map_err(|_| error("an entry point name with a NUL"))?;
    let target = CString::new(TARGET).map_err(|_| error("a target with a NUL"))?;
    let mut code: Option<ID3DBlob> = None;
    let mut errors: Option<ID3DBlob> = None;
    // SAFETY: the pointers are to `source`, the two NUL-terminated names and the two out-parameters, all alive for the
    // call; `D3DCompile` reads `source.len()` bytes and writes only the blobs.
    let result = unsafe {
        D3DCompile(
            source.as_ptr().cast(),
            source.len(),
            PCSTR::null(),
            None,
            None,
            PCSTR(entry_c.as_ptr().cast()),
            PCSTR(target.as_ptr().cast()),
            flags,
            0,
            &mut code,
            Some(&mut errors),
        )
    };
    let blob_bytes = |blob: &ID3DBlob| {
        // SAFETY: a blob's buffer is `GetBufferSize` bytes, alive while the blob is.
        unsafe {
            std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize())
        }
        .to_vec()
    };
    if let Err(e) = result {
        let message = errors
            .as_ref()
            .map(|b| String::from_utf8_lossy(&blob_bytes(b)).into_owned())
            .unwrap_or_default();
        return Err(error(format!("FXC compile of `{entry}`: {e}: {message}")));
    }
    code.as_ref()
        .map(blob_bytes)
        .ok_or_else(|| error(format!("FXC compile of `{entry}` wrote no bytecode")))
}

/// The assembly listing of `bytecode`, for a test to read what FXC emitted.
#[cfg(all(test, windows, feature = "dx12"))]
pub(super) fn disassemble(bytecode: &[u8]) -> Result<String, ComputeError> {
    use windows::core::PCSTR;
    use windows::Win32::Graphics::Direct3D::Fxc::D3DDisassemble;
    use windows::Win32::Graphics::Direct3D::ID3DBlob;
    // SAFETY: `bytecode` is a live slice read for its length; the blob is written by the call and read for its size.
    let blob: ID3DBlob =
        unsafe { D3DDisassemble(bytecode.as_ptr().cast(), bytecode.len(), 0, PCSTR::null()) }
            .map_err(|e| error(format!("disassembly: {e}")))?;
    // SAFETY: a blob's buffer is `GetBufferSize` bytes, alive while the blob is.
    let text = unsafe {
        std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize())
    };
    Ok(String::from_utf8_lossy(text).into_owned())
}

/// FXC's flags: language strictness, as wgpu compiles with, and IEEE strictness, which wgpu doesn't set: no
/// reassociation, and no contraction of a multiply and an add into one rounding.
#[cfg(all(windows, feature = "dx12"))]
pub const FXC_FLAGS: u32 = windows::Win32::Graphics::Direct3D::Fxc::D3DCOMPILE_ENABLE_STRICTNESS
    | windows::Win32::Graphics::Direct3D::Fxc::D3DCOMPILE_IEEE_STRICTNESS;

/// Without the feature, or off Windows, there is no DX12 backend to compile for.
#[cfg(not(all(windows, feature = "dx12")))]
pub(super) fn compile(_source: &str, _entry: &str) -> Result<Vec<u8>, ComputeError> {
    Err(error(
        "DX12 compute compilation needs Windows and the `dx12` feature",
    ))
}
