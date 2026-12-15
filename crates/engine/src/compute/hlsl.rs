//! DX12 compute with the setting off: naga's HLSL for the module, its square roots and `tanh` first replaced by
//! helpers ([`super::sqrt`], [`super::tanh`]), compiled here by DXC with IEEE strictness, and the DXIL loaded through
//! wgpu's passthrough.
//!
//! Don't hand the HLSL to wgpu's own HLSL passthrough: it reaches the same compile call as a WGSL module, whose flags
//! (language strictness only, for FXC and for DXC alike) have no IEEE-strict switch, and compilers without it may
//! reassociate and contract. Bytecode passed as DXIL goes into the pipeline's shader bytecode untouched, so the
//! flag is ours to set.
//!
//! Don't compile with FXC (`d3dcompiler_47.dll`, shader model 5.1): it fails on the survey and decode stages (an
//! internal error on a negated operand, loops it was told to unroll and cannot, an `if` it flattens past its nesting
//! limit with side effects inside), however the HLSL is phrased. DXC (shader model 6.0) takes them. DXC is not part of
//! Windows: [`locate`] finds `dxcompiler.dll` and `dxil.dll` together, and says where it looked when it cannot. A DXC
//! without `dxil.dll` writes unsigned DXIL, which D3D12 refuses, so a directory holding one alone does not count.

use naga::back::hlsl;

use super::{error, Binding, ComputeError, Interface};

pub(super) mod switches;

/// The compile target of a compute entry point: DXC's first shader model, the lowest it compiles for, so that no
/// driver is asked for more than it needs.
pub const TARGET: &str = "cs_6_0";

/// DXC's flags besides the entry point and target, in the order [`compile`] passes them: naga's HLSL is not written for
/// HLSL 2021, so 2018; a warning is not a failure, the status is (wgpu's own compile fails on any message); language
/// strictness (`-Ges`). [`IEEE`] follows when IEEE strictness is on.
pub const FLAGS: [&str; 4] = ["-HV", "2018", "-no-warnings", "-Ges"];

/// DXC's IEEE strictness flag, which [`compile`] passes.
pub const IEEE: &str = "-Gis";

/// The compute entry points of the WGSL module `wgsl`, by name, in the module's order.
pub fn compute_entries(wgsl: &str) -> Result<Vec<String>, ComputeError> {
    let module = naga::front::wgsl::parse_str(wgsl).map_err(|e| error(e.emit_to_string(wgsl)))?;
    Ok(module
        .entry_points
        .iter()
        .filter(|ep| ep.stage == naga::ShaderStage::Compute)
        .map(|ep| ep.name.clone())
        .collect())
}

/// The HLSL the DX12 path with the setting off hands DXC for `entry` of the WGSL module `wgsl`, and the entry point's
/// name in it: what [`compile`] compiles, so a test can compile it with any DXC.
pub fn dx12_hlsl(wgsl: &str, entry: &str) -> Result<(String, String), ComputeError> {
    let (_, _, iface) = super::interface(wgsl, entry)?;
    hlsl_source(wgsl, entry, &iface)
}

/// [`dx12_hlsl`] with the module's switches left as switches, not made `if` chains: a control's translation.
pub fn dx12_hlsl_switches_kept(wgsl: &str, entry: &str) -> Result<(String, String), ComputeError> {
    let (_, _, iface) = super::interface(wgsl, entry)?;
    let (module, info) = strict_module(wgsl, entry, &super::tanh::helpers())?;
    translate(&module, &info, entry, &iface, false)
}

/// `wgsl` with its f32 square roots and `tanh` replaced ([`super::division::DX12`]), `tanh`'s helpers from
/// `tanh_helpers`, reduced to the compute entry point `entry` with its overrides at their defaults, as wgpu does
/// before translating. Its divisions are left: DXC's IEEE-strict compile rounds them correctly.
pub(super) fn strict_module(
    wgsl: &str,
    entry: &str,
    tanh_helpers: &str,
) -> Result<(naga::Module, naga::valid::ModuleInfo), ComputeError> {
    replaced_module(wgsl, entry, super::division::DX12, tanh_helpers)
}

/// [`dx12_hlsl`] with only `which`'s operations replaced: a control's translation.
#[cfg(all(test, feature = "controls"))]
pub(super) fn dx12_hlsl_replacing(
    wgsl: &str,
    entry: &str,
    which: super::division::Replaced,
) -> Result<(String, String), ComputeError> {
    let (_, _, iface) = super::interface(wgsl, entry)?;
    let (module, info) = replaced_module(wgsl, entry, which, &super::tanh::helpers())?;
    translate(&module, &info, entry, &iface, true)
}

/// [`strict_module`] with `which`'s operations replaced.
fn replaced_module(
    wgsl: &str,
    entry: &str,
    which: super::division::Replaced,
    tanh_helpers: &str,
) -> Result<(naga::Module, naga::valid::ModuleInfo), ComputeError> {
    let strict = super::division::strict_with(wgsl, which, tanh_helpers)?;
    let (module, info) = naga::back::pipeline_constants::process_overrides(
        &strict.module,
        &strict.info,
        Some((naga::ShaderStage::Compute, entry)),
        &Default::default(),
    )
    .map_err(|e| error(format!("`{entry}`: {e}")))?;
    Ok((module.into_owned(), info.into_owned()))
}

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

/// `wgsl`'s entry point `entry` as HLSL for [`TARGET`], its square roots and `tanh` replaced ([`strict_module`]), its
/// buffers at [`register_map`]'s registers, and the entry point's name in it. A runtime-sized buffer's length is read
/// in the shader (`GetDimensions`), so no sizes buffer is bound. Its switches are `if` chains ([`switches`]) and its
/// continuing blocks pinned.
pub(super) fn hlsl_source(
    wgsl: &str,
    entry: &str,
    iface: &Interface,
) -> Result<(String, String), ComputeError> {
    let (module, info) = strict_module(wgsl, entry, &super::tanh::helpers())?;
    translate(&module, &info, entry, iface, true)
}

/// [`hlsl_source`], its switches made `if` chains only with `chain`.
fn translate(
    module: &naga::Module,
    info: &naga::valid::ModuleInfo,
    entry: &str,
    iface: &Interface,
    chain: bool,
) -> Result<(String, String), ComputeError> {
    // Before the pinning, which then pins the chains' reads like any others.
    let chained = chain.then(|| switches::chain(module)).transpose()?;
    let (module, info) = chained.as_ref().map_or((module, info), |(m, i)| (m, i));
    let (module, info) = super::continuing::pin(module, info)?;
    let options = hlsl::Options {
        shader_model: hlsl::ShaderModel::V6_0,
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
        .write(&module, &info, None)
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

/// The directories [`locate`] tries, in order, and what each is: `PRIN_DXC_DIR`, then the Windows SDK's redistributable
/// folder and its newest `bin` folder, then the running executable's own.
#[cfg(all(windows, feature = "dx12"))]
fn search_dirs() -> Vec<std::path::PathBuf> {
    use std::path::PathBuf;
    let mut dirs = Vec::new();
    if let Some(dir) = std::env::var_os(DXC_DIR_VAR) {
        dirs.push(PathBuf::from(dir));
    }
    let sdk = std::env::var_os("ProgramFiles(x86)")
        .map_or_else(|| PathBuf::from(r"C:\Program Files (x86)"), PathBuf::from)
        .join("Windows Kits")
        .join("10");
    dirs.push(sdk.join("Redist").join("D3D").join("x64"));
    if let Ok(versions) = std::fs::read_dir(sdk.join("bin")) {
        let mut versions: Vec<PathBuf> = versions
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.is_dir())
            .collect();
        // Folder names are `10.0.<build>.0`, equal in width, so the text order is the version order.
        versions.sort();
        dirs.extend(versions.into_iter().rev().map(|v| v.join("x64")));
    }
    if let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(std::path::Path::to_path_buf))
    {
        dirs.push(dir);
    }
    dirs
}

/// The environment variable naming a directory that holds `dxcompiler.dll` and `dxil.dll`, tried first.
#[cfg(all(windows, feature = "dx12"))]
pub const DXC_DIR_VAR: &str = "PRIN_DXC_DIR";

/// `DxcCreateInstance` of the first directory in [`search_dirs`] that holds both DLLs, as an address, or the list of
/// everything tried. Both DLLs are loaded by full path, `dxil.dll` first and kept loaded: DXC finds its signer by name
/// afterwards, and a name search could pick another copy.
#[cfg(all(windows, feature = "dx12"))]
fn locate() -> &'static Result<usize, String> {
    use std::os::windows::ffi::OsStrExt;
    use std::sync::OnceLock;
    use windows::core::{s, PCWSTR};
    use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

    static FOUND: OnceLock<Result<usize, String>> = OnceLock::new();
    FOUND.get_or_init(|| {
        let load = |path: &std::path::Path| {
            let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
            // SAFETY: `wide` is a NUL-terminated path alive for the call.
            unsafe { LoadLibraryW(PCWSTR(wide.as_ptr())) }
        };
        let mut tried = Vec::new();
        for dir in search_dirs() {
            let (dxil, compiler) = (dir.join("dxil.dll"), dir.join("dxcompiler.dll"));
            if !dxil.is_file() || !compiler.is_file() {
                tried.push(format!("{} (needs both DLLs)", dir.display()));
                continue;
            }
            let loaded = load(&dxil).and_then(|_| load(&compiler));
            let module = match loaded {
                Ok(module) => module,
                Err(e) => {
                    tried.push(format!("{} (loading failed: {e})", dir.display()));
                    continue;
                }
            };
            // SAFETY: `module` is a loaded library and the name a NUL-terminated literal.
            if let Some(create) = unsafe { GetProcAddress(module, s!("DxcCreateInstance")) } {
                return Ok(create as usize);
            }
            tried.push(format!("{} (no DxcCreateInstance)", dir.display()));
        }
        Err(format!(
            "DXC (dxcompiler.dll with dxil.dll) was not found; set {DXC_DIR_VAR} to a folder holding both. Tried: {}",
            tried.join("; ")
        ))
    })
}

/// A DXC compiler instance, from [`locate`]'s library.
#[cfg(all(windows, feature = "dx12"))]
fn compiler() -> Result<windows::Win32::Graphics::Direct3D::Dxc::IDxcCompiler3, ComputeError> {
    use windows::core::{Interface, GUID, HRESULT};
    use windows::Win32::Graphics::Direct3D::Dxc::{CLSID_DxcCompiler, IDxcCompiler3};

    type Create =
        unsafe extern "system" fn(*const GUID, *const GUID, *mut *mut core::ffi::c_void) -> HRESULT;
    let address = locate().as_ref().map_err(|e| error(e.clone()))?;
    // SAFETY: `address` is `DxcCreateInstance`'s, whose signature is `Create`'s; the library stays loaded.
    let create: Create = unsafe { std::mem::transmute::<usize, Create>(*address) };
    let mut out: Option<IDxcCompiler3> = None;
    // SAFETY: the two GUIDs and the out-pointer are alive for the call, which writes an `IDxcCompiler3` or nothing.
    unsafe {
        create(
            &CLSID_DxcCompiler,
            &IDxcCompiler3::IID,
            (&raw mut out).cast(),
        )
    }
    .ok()
    .map_err(|e| error(format!("DxcCreateInstance: {e}")))?;
    out.ok_or_else(|| error("DxcCreateInstance wrote no compiler"))
}

/// `source`'s entry point `entry` compiled for [`TARGET`] with IEEE strictness, as signed DXIL.
#[cfg(all(windows, feature = "dx12"))]
pub fn compile(source: &str, entry: &str) -> Result<Vec<u8>, ComputeError> {
    compile_with(source, entry, true)
}

/// [`compile`] with IEEE strictness `ieee` on or off: the one call [`compile`] makes, so a test can vary the flag of
/// the shipped call.
#[cfg(all(windows, feature = "dx12"))]
pub(super) fn compile_with(source: &str, entry: &str, ieee: bool) -> Result<Vec<u8>, ComputeError> {
    use windows::core::PCWSTR;
    use windows::Win32::Graphics::Direct3D::Dxc::{
        DxcBuffer, IDxcBlob, IDxcBlobUtf8, IDxcResult, DXC_CP_UTF8, DXC_OUT_ERRORS, DXC_OUT_OBJECT,
    };

    let compiler = compiler()?;
    let wide: Vec<Vec<u16>> = ["-E", entry, "-T", TARGET]
        .into_iter()
        .chain(FLAGS)
        .chain(ieee.then_some(IEEE))
        .map(|s| s.encode_utf16().chain([0]).collect())
        .collect();
    let args: Vec<PCWSTR> = wide.iter().map(|w| PCWSTR(w.as_ptr())).collect();
    let buffer = DxcBuffer {
        Ptr: source.as_ptr().cast(),
        Size: source.len(),
        Encoding: DXC_CP_UTF8.0,
    };
    // SAFETY: `buffer` and every argument string (`wide`) are alive for the call, which reads `source.len()` bytes.
    let result: IDxcResult = unsafe { compiler.Compile(&raw const buffer, Some(&args), None) }
        .map_err(|e| error(format!("DXC compile of `{entry}`: {e}")))?;
    let messages = || {
        let mut blob: Option<IDxcBlobUtf8> = None;
        // SAFETY: the out-pointers are alive for the call.
        unsafe { result.GetOutput(DXC_OUT_ERRORS, &mut None, &mut blob) }
            .ok()
            .and(blob)
            .map(|b| {
                // SAFETY: a UTF-8 blob's string is `GetStringLength` bytes, alive while the blob is.
                let bytes = unsafe {
                    std::slice::from_raw_parts(b.GetStringPointer().0, b.GetStringLength())
                };
                String::from_utf8_lossy(bytes).into_owned()
            })
            .unwrap_or_default()
    };
    // SAFETY: a plain call on a live result.
    let status = unsafe { result.GetStatus() }
        .and_then(|hr| hr.ok())
        .map_err(|e| error(format!("DXC compile of `{entry}`: {e}: {}", messages())));
    status?;
    let mut code: Option<IDxcBlob> = None;
    // SAFETY: the out-pointers are alive for the call.
    unsafe { result.GetOutput(DXC_OUT_OBJECT, &mut None, &mut code) }
        .map_err(|e| error(format!("DXC compile of `{entry}` wrote no bytecode: {e}")))?;
    let code = code.ok_or_else(|| error(format!("DXC compile of `{entry}` wrote no bytecode")))?;
    // SAFETY: a blob's buffer is `GetBufferSize` bytes, alive while the blob is.
    Ok(unsafe {
        std::slice::from_raw_parts(code.GetBufferPointer().cast::<u8>(), code.GetBufferSize())
    }
    .to_vec())
}

/// The listing of `bytecode`, for a test to read what DXC emitted.
#[cfg(all(test, windows, feature = "dx12"))]
pub(super) fn disassemble(bytecode: &[u8]) -> Result<String, ComputeError> {
    use windows::Win32::Graphics::Direct3D::Dxc::{
        DxcBuffer, IDxcBlobUtf8, IDxcResult, DXC_CP_ACP, DXC_OUT_DISASSEMBLY,
    };
    let compiler = compiler()?;
    let buffer = DxcBuffer {
        Ptr: bytecode.as_ptr().cast(),
        Size: bytecode.len(),
        Encoding: DXC_CP_ACP.0,
    };
    // SAFETY: `buffer` is alive for the call, which reads `bytecode.len()` bytes.
    let result: IDxcResult = unsafe { compiler.Disassemble(&raw const buffer) }
        .map_err(|e| error(format!("disassembly: {e}")))?;
    let mut text: Option<IDxcBlobUtf8> = None;
    // SAFETY: the out-pointers are alive for the call.
    unsafe { result.GetOutput(DXC_OUT_DISASSEMBLY, &mut None, &mut text) }
        .map_err(|e| error(format!("disassembly: {e}")))?;
    let text = text.ok_or_else(|| error("disassembly wrote no text"))?;
    // SAFETY: a UTF-8 blob's string is `GetStringLength` bytes, alive while the blob is.
    let bytes =
        unsafe { std::slice::from_raw_parts(text.GetStringPointer().0, text.GetStringLength()) };
    Ok(String::from_utf8_lossy(bytes).into_owned())
}

/// Without the feature, or off Windows, there is no DX12 backend to compile for.
#[cfg(not(all(windows, feature = "dx12")))]
pub fn compile(_source: &str, _entry: &str) -> Result<Vec<u8>, ComputeError> {
    Err(error(
        "DX12 compute compilation needs Windows and the `dx12` feature",
    ))
}
