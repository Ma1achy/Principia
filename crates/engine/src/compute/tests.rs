//! The compute-pipeline entry point: the per-backend modes the session header records, the path each backend and
//! setting take, the passthrough's MSL (fast-math off first, the buffers at wgpu's indices, their sizes beside them),
//! the HLSL for DX12 (the buffers at the registers wgpu's root signature gives them), the interface they are built
//! from, and a dispatch through it on the run's GPU, its buffers and their sizes bound. Each test registers the
//! control that must make it fail.

use super::*;

/// Buffers out of order across two groups, one unused, runtime-sized arrays read for their lengths, a private, and a
/// two-dimensional workgroup: `out[i] = a[i] + 1000·len(b) + 100000·len(a)` for each of the 16 invocations.
const LENGTHS: &str = r"
@group(1) @binding(0) var<storage, read_write> out: array<u32>;
@group(0) @binding(2) var<storage, read> b: array<u32>;
@group(0) @binding(0) var<storage, read> a: array<u32>;
@group(0) @binding(1) var<storage, read> unused: array<u32>;
var<private> scale: u32 = 1000u;
@compute @workgroup_size(8, 2, 1)
fn lengths(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.y * 8u + id.x;
    if (i < arrayLength(&out)) { out[i] = a[i] + scale * arrayLength(&b) + 100u * scale * arrayLength(&a); }
}
";

/// A uniform and a fixed-size buffer only, so no buffer's length is read.
const FIXED: &str = r"
@group(0) @binding(3) var<uniform> k: vec4<u32>;
@group(0) @binding(1) var<storage, read_write> out: array<u32, 4>;
@compute @workgroup_size(4)
fn fixed(@builtin(global_invocation_id) id: vec3<u32>) {
    out[id.x] = k[id.x];
}
";

/// Workgroup memory, which the passthrough can't size.
const SHARED: &str = r"
@group(0) @binding(0) var<storage, read_write> out: array<u32, 64>;
var<workgroup> scratch: array<u32, 64>;
@compute @workgroup_size(64)
fn staged(@builtin(local_invocation_index) i: u32) {
    scratch[i] = i;
    workgroupBarrier();
    out[i] = scratch[63u - i];
}
";

/// A texture, which the entry point doesn't bind, and a vertex entry point.
const TEXTURE: &str = r"
@group(0) @binding(0) var t: texture_2d<f32>;
@group(0) @binding(1) var<storage, read_write> out: array<f32>;
@compute @workgroup_size(1)
fn texel() {
    out[0] = textureLoad(t, vec2<i32>(0, 0), 0).x;
}
@vertex
fn vertex() -> @builtin(position) vec4<f32> {
    return vec4<f32>(0.0);
}
";

/// The modes under test, or a control's broken ones.
type Modes = fn(Api, FastMath) -> Option<CompiledModes>;

fn modes(compute: StageMode, display: StageMode) -> Option<CompiledModes> {
    Some(CompiledModes {
        compute,
        vertex: display,
        fragment: display,
    })
}

/// Metal, DX12 and Vulkan: compute follows the setting, the display stages on; WebGPU: unknown; no GPU: nothing
/// compiled.
fn check_modes(modes_of: Modes) {
    use StageMode::{Off, On, Unknown};
    for (api, setting, want) in [
        (Api::Metal, FastMath::Off, modes(Off, On)),
        (Api::Metal, FastMath::On, modes(On, On)),
        (Api::Vulkan, FastMath::Off, modes(Off, On)),
        (Api::Vulkan, FastMath::On, modes(On, On)),
        (Api::Dx12, FastMath::Off, modes(Off, On)),
        (Api::Dx12, FastMath::On, modes(On, On)),
        (Api::Webgpu, FastMath::On, modes(Unknown, Unknown)),
        (Api::None, FastMath::On, None),
    ] {
        assert_eq!(
            modes_of(api, setting),
            want,
            "compiled_modes({api:?}, {setting:?}) is not the modes its backend compiles"
        );
    }
}

#[test]
fn compute_entry_compiled_modes() {
    check_modes(compiled_modes);
}

validation::negative_control!(
    compute_entry_compiled_modes,
    "modes that ignore the setting, as if fast-math were inherited from wgpu's default",
    expected = "compiled_modes(Metal, Off) is not the modes its backend compiles",
    check_modes(|api, _| compiled_modes(api, FastMath::On))
);

/// The path under test, or a control's broken one.
type PathOf = fn(wgpu::Backend, FastMath) -> Result<(Path, StageMode), ComputeError>;

/// Metal off is the passthrough, compiled off; DX12 off is the HLSL path, compiled off; Vulkan off is wgpu's path on
/// the module with correctly rounded divisions, compiled off; Metal on, DX12 on and Vulkan on are wgpu's own path,
/// compiled on; another backend has no path. The features are the passthrough's on Metal
/// and DX12 and none elsewhere.
fn check_paths(path_of: PathOf) {
    use StageMode::{Off, On};
    for (backend, setting, want) in [
        (
            wgpu::Backend::Metal,
            FastMath::Off,
            (Path::Passthrough, Off),
        ),
        (wgpu::Backend::Metal, FastMath::On, (Path::Wgpu, On)),
        (wgpu::Backend::Vulkan, FastMath::Off, (Path::Strict, Off)),
        (wgpu::Backend::Vulkan, FastMath::On, (Path::Wgpu, On)),
        (wgpu::Backend::Dx12, FastMath::Off, (Path::Hlsl, Off)),
        (wgpu::Backend::Dx12, FastMath::On, (Path::Wgpu, On)),
    ] {
        assert_eq!(
            path_of(backend, setting),
            Ok(want),
            "{backend:?} with the setting {setting:?} takes the wrong path"
        );
    }
    for backend in [wgpu::Backend::Gl, wgpu::Backend::BrowserWebGpu] {
        let err =
            path_of(backend, FastMath::Off).expect_err("a backend with no known path is accepted");
        assert!(err.0.contains(&format!("{backend:?}")), "{err}");
        assert_eq!(
            err.to_string(),
            err.0,
            "the error does not display its message"
        );
    }
    assert_eq!(
        required_features(wgpu::Backend::Metal),
        wgpu::Features::PASSTHROUGH_SHADERS
    );
    assert_eq!(
        required_features(wgpu::Backend::Dx12),
        wgpu::Features::PASSTHROUGH_SHADERS
    );
    assert_eq!(
        required_features(wgpu::Backend::Vulkan),
        wgpu::Features::PASSTHROUGH_SHADERS
    );
}

#[test]
fn compute_entry_path() {
    check_paths(path);
}

validation::negative_control!(
    compute_entry_path,
    "a path that ignores the setting, so Metal off takes wgpu's own path",
    expected = "Metal with the setting Off takes the wrong path",
    check_paths(|backend, _| path(backend, FastMath::On))
);

fn binding(group: u32, binding: u32, read_only: bool) -> Binding {
    Binding {
        group,
        binding,
        ty: wgpu::BufferBindingType::Storage { read_only },
    }
}

/// The interface under test, or a control's broken one.
type Read = fn(&str, &str) -> Result<Interface, ComputeError>;

/// The interfaces of [`LENGTHS`], [`FIXED`] and [`SHARED`] as read, and the modules it refuses.
fn check_interface(read: Read) {
    let lengths = read(LENGTHS, "lengths").expect("LENGTHS is refused");
    assert_eq!(
        lengths,
        Interface {
            bindings: vec![
                binding(0, 0, true),
                binding(0, 2, true),
                binding(1, 0, false)
            ],
            sized: vec![Some((1, 0)), Some((0, 2)), Some((0, 0)), None],
            workgroup_size: [8, 2, 1],
            uses_workgroup_memory: false,
        },
        "LENGTHS's interface is misread"
    );
    assert_eq!(
        lengths.groups(),
        vec![
            vec![binding(0, 0, true), binding(0, 2, true)],
            vec![binding(1, 0, false)]
        ],
        "LENGTHS's groups are misread"
    );
    assert!(lengths.needs_sizes(), "LENGTHS reads no length");
    let fixed = read(FIXED, "fixed").expect("FIXED is refused");
    let uniform = Binding {
        group: 0,
        binding: 3,
        ty: wgpu::BufferBindingType::Uniform,
    };
    assert_eq!(
        fixed.bindings,
        vec![binding(0, 1, false), uniform],
        "FIXED's interface is misread"
    );
    assert!(!fixed.needs_sizes(), "FIXED reads a length");
    let shared = read(SHARED, "staged").expect("SHARED is refused");
    assert!(
        shared.uses_workgroup_memory,
        "SHARED uses no workgroup memory"
    );
    for (wgsl, entry, says) in [
        (TEXTURE, "texel", "binds buffers only"),
        (TEXTURE, "vertex", "no @compute entry point"),
        (LENGTHS, "missing", "no @compute entry point"),
        ("fn f( {", "f", "expected"),
    ] {
        let err = read(wgsl, entry).expect_err("a module the entry point can't build is accepted");
        assert!(err.0.contains(says), "`{entry}` refused for {err}");
    }
}

#[test]
fn compute_entry_interface() {
    check_interface(|wgsl, entry| interface(wgsl, entry).map(|(_, _, i)| i));
}

validation::negative_control!(
    compute_entry_interface,
    "the sizes read in the reverse of declaration order",
    expected = "LENGTHS's interface is misread",
    check_interface(|wgsl, entry| {
        interface(wgsl, entry).map(|(_, _, mut i)| {
            i.sized.reverse();
            i
        })
    })
);

/// The passthrough's MSL under test, or a control's broken one.
type Translate = fn(&str, &str) -> Result<(String, String), ComputeError>;

fn translate(wgsl: &str, entry: &str) -> Result<(String, String), ComputeError> {
    let (module, info, iface) = interface(wgsl, entry)?;
    passthrough_msl(&module, &info, entry, &iface)
}

/// The MSL begins with the fast-math-off prelude; each buffer is at the index wgpu's layout gives it, group after group
/// in binding order, and the sizes buffer after them when a length is read, none otherwise; workgroup memory is
/// refused.
fn check_msl(translate: Translate) {
    let (msl, name) = translate(LENGTHS, "lengths").expect("LENGTHS is not translated");
    assert!(
        msl.starts_with(FAST_MATH_OFF_PRELUDE),
        "the MSL does not begin with the fast-math-off prelude:\n{msl}"
    );
    assert_eq!(name, "lengths");
    for arg in [
        "// language: metal3.2",
        "metal::min(",
        "a [[buffer(0)]]",
        "b [[buffer(1)]]",
        "out [[buffer(2)]]",
        "_buffer_sizes [[buffer(3)]]",
        "kernel void lengths(",
    ] {
        assert!(
            msl.contains(arg),
            "the MSL does not hold `{arg}`: MSL 3.2, bounds restricted, and each buffer where wgpu's layout puts \
             it:\n{msl}"
        );
    }
    let (fixed, _) = translate(FIXED, "fixed").expect("FIXED is not translated");
    assert!(
        fixed.contains("out [[buffer(0)]]") && fixed.contains("k [[buffer(1)]]"),
        "the MSL does not bind `out` and `k` where wgpu's layout puts them:\n{fixed}"
    );
    assert!(
        !fixed.contains("_buffer_sizes"),
        "the MSL reads sizes no length needs:\n{fixed}"
    );
    let err = translate(SHARED, "staged").expect_err("workgroup memory is passed through");
    assert!(err.0.contains("workgroup memory"), "{err}");
    let (module, info, mut iface) = interface(LENGTHS, "lengths").expect("LENGTHS is refused");
    iface.bindings.pop();
    let err = msl_source(&module, &info, "lengths", &iface, Some(3))
        .expect_err("a buffer with no index is translated");
    assert!(err.0.contains("MSL translation of `lengths`"), "{err}");
}

#[test]
fn compute_entry_msl_fast_math_off() {
    check_msl(translate);
}

validation::negative_control!(
    compute_entry_msl_fast_math_off,
    "MSL as wgpu writes it, without the prelude",
    expected = "the MSL does not begin with the fast-math-off prelude",
    check_msl(|wgsl, entry| {
        translate(wgsl, entry).map(|(msl, name)| (msl.replacen(FAST_MATH_OFF_PRELUDE, "", 1), name))
    })
);

/// Every function of [`PRECISE_FORMS`], on a scalar and on a vector.
const MATH: &str = r"
@group(0) @binding(0) var<storage, read_write> out: array<f32>;
@compute @workgroup_size(1)
fn math(@builtin(global_invocation_id) id: vec3<u32>) {
    let x = out[id.x];
    let v = vec2<f32>(x, 0.5);
    out[id.x] = sqrt(x) + inverseSqrt(x) + exp(x) + exp2(x) + log(x) + log2(x) + pow(x, 0.5) + sin(x) + cos(x) + tan(x)
        + asin(x) + acos(x) + atan(x) + atan2(x, 0.5) + sinh(x) + cosh(x) + tanh(x) + asinh(x) + acosh(x) + atanh(x)
        + length(v) + distance(v, v) + normalize(v).x + sqrt(v).y;
}
";

/// Each standard-library function with a fast and a precise form is called in its precise form, and none in the form
/// the compile's fast-math default picks.
fn check_precise(translate: Translate) {
    let (msl, _) = translate(MATH, "math").expect("MATH is not translated");
    for name in PRECISE_FORMS {
        assert!(
            msl.contains(&format!("metal::precise::{name}("))
                && !msl.contains(&format!("metal::{name}(")),
            "`{name}` is not called in its precise form:\n{msl}"
        );
    }
}

#[test]
fn compute_entry_msl_precise_functions() {
    check_precise(translate);
}

validation::negative_control!(
    compute_entry_msl_precise_functions,
    "MSL as naga writes it, the library's functions unqualified",
    expected = "is not called in its precise form",
    check_precise(|wgsl, entry| {
        translate(wgsl, entry).map(|(msl, name)| (msl.replace("metal::precise::", "metal::"), name))
    })
);

/// The passthrough's module descriptor under test, or a control's broken one.
type Describe = for<'a> fn(&'a str, String, &'a str, [u32; 3]) -> PassthroughDescriptor<'a>;

/// The descriptor holds the label, the MSL and nothing else to compile, and the one entry point with its workgroup
/// size.
fn check_descriptor(describe: Describe) {
    let wrong = "the passthrough descriptor is not the MSL's";
    let d = describe("probe", "kernel void k() {}".to_owned(), "k", [8, 2, 1]);
    assert_eq!(d.label, Some("probe"), "{wrong}");
    assert_eq!(d.msl.as_deref(), Some("kernel void k() {}"), "{wrong}");
    assert!(
        d.spirv.is_none() && d.metallib.is_none() && d.wgsl.is_none(),
        "{wrong}"
    );
    let entries: Vec<_> = d
        .entry_points
        .iter()
        .map(|e| (e.name.as_ref(), e.workgroup_size))
        .collect();
    assert_eq!(entries, [("k", (8, 2, 1))], "{wrong}");
}

#[test]
fn compute_entry_passthrough_descriptor() {
    check_descriptor(passthrough_descriptor);
}

/// The DX12 descriptor under test, or a control's broken one.
type DescribeDxbc = for<'a> fn(&'a str, Vec<u8>, &'a str, [u32; 3]) -> PassthroughDescriptor<'a>;

/// The descriptor holds the label, the bytecode in the `dxil` field and nothing else to compile, and the one entry
/// point with its workgroup size.
fn check_dxbc_descriptor(describe: DescribeDxbc) {
    let wrong = "the DX12 passthrough descriptor is not the bytecode's";
    let d = describe("probe", b"DXBC".to_vec(), "k", [8, 2, 1]);
    assert_eq!(d.label, Some("probe"), "{wrong}");
    assert_eq!(d.dxil.as_deref(), Some(b"DXBC".as_slice()), "{wrong}");
    assert!(
        d.hlsl.is_none() && d.msl.is_none() && d.spirv.is_none() && d.wgsl.is_none(),
        "{wrong}: wgpu compiles an `hlsl` field itself, without IEEE strictness"
    );
    let entries: Vec<_> = d
        .entry_points
        .iter()
        .map(|e| (e.name.as_ref(), e.workgroup_size))
        .collect();
    assert_eq!(entries, [("k", (8, 2, 1))], "{wrong}");
}

#[test]
fn compute_entry_dxbc_descriptor() {
    check_dxbc_descriptor(dxbc_descriptor);
}

validation::negative_control!(
    compute_entry_dxbc_descriptor,
    "a descriptor that also carries HLSL source, which wgpu would compile itself",
    expected = "wgpu compiles an `hlsl` field itself",
    check_dxbc_descriptor(|label, bytecode, name, size| {
        let mut d = dxbc_descriptor(label, bytecode, name, size);
        d.hlsl = Some("[numthreads(1, 1, 1)] void k() {}".into());
        d
    })
);

validation::negative_control!(
    compute_entry_passthrough_descriptor,
    "a descriptor whose workgroup size is reversed",
    expected = "the passthrough descriptor is not the MSL's",
    check_descriptor(|label, msl, name, [x, y, z]| {
        passthrough_descriptor(label, msl, name, [z, y, x])
    })
);

/// The sizes under test, or a control's broken ones.
type Words =
    fn(&[Option<(u32, u32)>], &[Vec<Binding>], &[Vec<u64>]) -> Result<Vec<u32>, ComputeError>;

/// Each runtime-sized global's buffer size, in declaration order, 0 for one not bound; an unbound binding and a size
/// past u32 are refused.
fn check_words(words_of: Words) {
    let groups = vec![
        vec![binding(0, 0, true), binding(0, 2, true)],
        vec![binding(1, 0, false)],
    ];
    let sizes = vec![vec![64, 12], vec![256]];
    let members = [Some((1, 0)), Some((0, 2)), Some((0, 0)), None];
    assert_eq!(
        words_of(&members, &groups, &sizes),
        Ok(vec![256, 12, 64, 0]),
        "the sizes are not each buffer's, in declaration order"
    );
    for (member, sizes, says) in [
        ((0, 1), vec![vec![64, 12], vec![256]], "not bound"),
        ((2, 0), vec![vec![64, 12], vec![256]], "not bound"),
        ((1, 0), vec![vec![64, 12], vec![1 << 32]], "over 4 GiB"),
    ] {
        let err =
            words_of(&[Some(member)], &groups, &sizes).expect_err("an unreadable size is accepted");
        assert!(err.0.contains(says), "{err}");
    }
}

#[test]
fn compute_entry_size_words() {
    check_words(size_words);
}

validation::negative_control!(
    compute_entry_size_words,
    "the sizes in reverse",
    expected = "the sizes are not each buffer's, in declaration order",
    check_words(|m, g, s| {
        size_words(m, g, s).map(|mut w| {
            w.reverse();
            w
        })
    })
);

/// `kernel` dispatched once, one workgroup, over `bindings`, and `out` read back.
fn dispatch(
    h: &validation::gpu::GpuHarness,
    kernel: &ComputeKernel,
    bindings: &Bindings,
    out: &wgpu::Buffer,
) -> Vec<u32> {
    dispatch_groups(h, kernel, bindings, out, 1)
}

/// `kernel` dispatched once, `groups` workgroups, over `bindings`, and `out` read back.
fn dispatch_groups(
    h: &validation::gpu::GpuHarness,
    kernel: &ComputeKernel,
    bindings: &Bindings,
    out: &wgpu::Buffer,
    groups: u32,
) -> Vec<u32> {
    let device = h.device();
    let readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: out.size(),
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&Default::default());
    {
        let mut pass = encoder.begin_compute_pass(&Default::default());
        kernel.set(&mut pass, bindings);
        pass.dispatch_workgroups(groups, 1, 1);
    }
    encoder.copy_buffer_to_buffer(out, 0, &readback, 0, out.size());
    h.queue().submit([encoder.finish()]);
    let slice = readback.slice(..);
    slice.map_async(wgpu::MapMode::Read, |r| r.expect("readback map failed"));
    device
        .poll(wgpu::PollType::wait_indefinitely())
        .expect("device poll failed");
    let view = slice.get_mapped_range().expect("readback range");
    let words = view
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| u32::from_le_bytes(*b))
        .collect();
    drop(view);
    words
}

/// Whether the passthrough's sizes group is expected on `backend` under `setting`, or a control's wrong expectation.
type SizesExpected = fn(wgpu::Backend, FastMath) -> bool;

/// [`LENGTHS`] built through the entry point on the run's GPU under `setting`, compiled as the header records, bound
/// and dispatched: every invocation of its 8 × 2 workgroup writes `a[i]` plus the lengths of `b` (3) and `a` (16), read
/// from the sizes the passthrough binds or from wgpu's own; its bind groups are the module's two, and the sizes' where
/// `sizes_expected`. A bind with the wrong groups or buffers, and a module the device can't run, are errors.
fn check_dispatch(setting: FastMath, sizes_expected: SizesExpected) {
    use wgpu::util::DeviceExt;
    let h = validation::gpu::GpuHarness::new().unwrap_or_else(|e| panic!("{e}"));
    let device = h.device();
    let shader = ComputeShader {
        label: "lengths",
        wgsl: LENGTHS,
        entry: "lengths",
    };
    let kernel = pipeline(device, &shader, setting).unwrap_or_else(|e| panic!("{e}"));
    let backend = h.adapter_info().backend;
    let api = match backend {
        wgpu::Backend::Metal => Api::Metal,
        wgpu::Backend::Dx12 => Api::Dx12,
        _ => Api::Vulkan,
    };
    assert_eq!(
        Some(kernel.mode()),
        compiled_modes(api, setting).map(|m| m.compute),
        "the kernel's mode is not the one the header records"
    );
    let words = |n: u32| -> Vec<u8> { (0..n).flat_map(|i| (i * 7).to_le_bytes()).collect() };
    let buffer = |contents: &[u8], usage| {
        device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: None,
            contents,
            usage,
        })
    };
    let a = buffer(&words(16), wgpu::BufferUsages::STORAGE);
    let b = buffer(&words(3), wgpu::BufferUsages::STORAGE);
    let out = buffer(
        &words(16),
        wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
    );
    let bindings = kernel
        .bind(device, &[&[&a, &b], &[&out]])
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        bindings.groups.len(),
        2 + usize::from(sizes_expected(backend, setting)),
        "the bind groups are not the module's two, and the sizes' on the passthrough alone"
    );
    let want: Vec<u32> = (0..16).map(|i| i * 7 + 3000 + 1_600_000).collect();
    assert_eq!(
        dispatch(&h, &kernel, &bindings, &out),
        want,
        "the dispatch through the entry point did not read its buffers and their lengths"
    );
    let wrong: [(&[&[&wgpu::Buffer]], &str); 2] = [
        (&[&[&a, &b]], "bind groups given"),
        (&[&[&a], &[&out]], "buffers given"),
    ];
    for (buffers, says) in wrong {
        let err = kernel
            .bind(device, buffers)
            .err()
            .expect("a bind with the wrong buffers is accepted");
        assert!(err.0.contains(says), "{err}");
    }
    let f64_module = ComputeShader {
        label: "f64",
        wgsl: "@group(0) @binding(0) var<storage, read_write> o: array<f64>;\n\
               @compute @workgroup_size(1) fn f() { o[0] = 1.0lf; }",
        entry: "f",
    };
    assert!(
        pipeline(device, &f64_module, setting).is_err(),
        "a module the device can't run (f64, no SHADER_F64) is accepted"
    );
}

/// The passthrough, Metal with the setting off, alone binds the sizes' group.
fn passthrough_binds_sizes(backend: wgpu::Backend, setting: FastMath) -> bool {
    backend == wgpu::Backend::Metal && setting == FastMath::Off
}

#[test]
fn compute_entry_dispatch() {
    check_dispatch(FastMath::Off, passthrough_binds_sizes);
    check_dispatch(FastMath::On, passthrough_binds_sizes);
}

validation::negative_control!(
    compute_entry_dispatch,
    "the sizes' group expected on wgpu's own path too",
    expected = "the bind groups are not the module's two",
    check_dispatch(FastMath::On, |_, _| true)
);

/// The HLSL under test, or a control's broken one.
type TranslateHlsl = fn(&str, &str) -> Result<(String, String), ComputeError>;

fn translate_hlsl(wgsl: &str, entry: &str) -> Result<(String, String), ComputeError> {
    let (_, _, iface) = interface(wgsl, entry)?;
    hlsl::hlsl_source(wgsl, entry, &iface)
}

/// Each buffer is at the register of its class that wgpu's DX12 root signature gives it, counted on across groups in
/// binding order (`a`, `b` read-only, so `t0`, `t1`; `out` read-write, so `u0`; a uniform is `b0`), a runtime-sized
/// buffer's length is read in the shader, so no sizes buffer is bound, workgroup memory is allowed, and the entry
/// point keeps its name and workgroup size.
fn check_hlsl(translate: TranslateHlsl) {
    let (lengths, name) = translate(LENGTHS, "lengths").expect("LENGTHS is not translated");
    assert_eq!(name, "lengths");
    for arg in [
        "ByteAddressBuffer a : register(t0);",
        "ByteAddressBuffer b : register(t1);",
        "RWByteAddressBuffer out_ : register(u0);",
        "GetDimensions",
        "[numthreads(8, 2, 1)]",
        "void lengths(",
    ] {
        assert!(
            lengths.contains(arg),
            "the HLSL does not hold `{arg}`: each buffer at the register wgpu's root signature gives it:\n{lengths}"
        );
    }
    let (fixed, _) = translate(FIXED, "fixed").expect("FIXED is not translated");
    assert!(
        fixed.contains("cbuffer k : register(b0)")
            && fixed.contains("RWByteAddressBuffer out_ : register(u0);"),
        "the HLSL does not bind the uniform at `b0` and the buffer at `u0`:\n{fixed}"
    );
    let (shared, _) = translate(SHARED, "staged").expect("workgroup memory is refused");
    assert!(
        shared.contains("groupshared uint scratch[64];"),
        "the HLSL does not declare the workgroup memory:\n{shared}"
    );
}

#[test]
fn compute_entry_hlsl_registers() {
    check_hlsl(translate_hlsl);
}

validation::negative_control!(
    compute_entry_hlsl_registers,
    "HLSL with every buffer in the one register class, as if the layout didn't tell them apart",
    expected = "the HLSL does not hold `ByteAddressBuffer a : register(t0);`",
    check_hlsl(|wgsl, entry| {
        translate_hlsl(wgsl, entry).map(|(hlsl, name)| (hlsl.replace("(t", "(u"), name))
    })
);

/// The register map counts each class apart, on across groups, all in space 0: two uniforms, two read-only and two
/// read-write buffers interleaved over two groups.
fn check_register_map(map_of: fn(&[Binding]) -> naga::back::hlsl::BindingMap) {
    use wgpu::BufferBindingType::{Storage, Uniform};
    let bindings = [
        (0, 0, Uniform),
        (0, 1, Storage { read_only: true }),
        (0, 2, Storage { read_only: false }),
        (1, 0, Uniform),
        (1, 1, Storage { read_only: false }),
        (1, 2, Storage { read_only: true }),
    ]
    .map(|(group, binding, ty)| Binding { group, binding, ty });
    let map = map_of(&bindings);
    // Each binding's register and space: constant buffers from `b0`, read-only from `t0`, read-write from `u0`.
    for ((group, binding), want) in [
        ((0, 0), 0),
        ((0, 1), 0),
        ((0, 2), 0),
        ((1, 0), 1),
        ((1, 1), 1),
        ((1, 2), 1),
    ] {
        let target = map
            .get(&naga::ResourceBinding { group, binding })
            .unwrap_or_else(|| panic!("@group({group}) @binding({binding}) has no register"));
        assert_eq!(
            (target.space, target.register),
            (0, want),
            "@group({group}) @binding({binding}) is not at the register wgpu's root signature gives it"
        );
    }
}

#[test]
fn compute_entry_hlsl_register_map() {
    check_register_map(hlsl::register_map);
}

validation::negative_control!(
    compute_entry_hlsl_register_map,
    "one register counter for every class",
    expected = "is not at the register wgpu's root signature gives it",
    check_register_map(|bindings| {
        let mut map = naga::back::hlsl::BindingMap::new();
        for (register, b) in (0u32..).zip(bindings) {
            map.insert(
                naga::ResourceBinding {
                    group: b.group,
                    binding: b.binding,
                },
                naga::back::hlsl::BindTarget {
                    register,
                    ..Default::default()
                },
            );
        }
        map
    })
);

/// Whether `principia_div` rewrites the division: `a` and `b` normal, and the driver's quotient `h` normal with room
/// for three floats (exponent field 4 to 252).
fn in_domain(a: f32, b: f32, h: f32) -> bool {
    let normal = |v: f32| (0x0080_0000..=0x7f7f_ffff).contains(&(v.to_bits() & 0x7fff_ffff));
    normal(a) && normal(b) && (0x0200_0000..=0x7e00_0000).contains(&(h.to_bits() & 0x7fff_ffff))
}

/// `principia_div` in `division.rs`, line for line on the CPU: `base` is the driver's quotient.
fn model_division(a: f32, b: f32, base: &dyn Fn(f32, f32) -> f32) -> f32 {
    let h = base(a, b);
    let (ab, bb, hb) = (
        a.to_bits() & 0x7fff_ffff,
        b.to_bits() & 0x7fff_ffff,
        h.to_bits() & 0x7fff_ffff,
    );
    let inside = (0x0080_0000..=0x7f7f_ffff).contains(&ab)
        && (0x0080_0000..=0x7f7f_ffff).contains(&bb)
        && (0x0200_0000..=0x7e00_0000).contains(&hb);
    // The shader's arithmetic wraps where a step's operands are nonsense (outside the domain), and so does this.
    let mut q = hb;
    for _ in 0..3 {
        let significand = |bits: u32| (bits & 0x7f_ffff) | 0x80_0000;
        let (qm, xm, ym) = (significand(q), significand(ab), significand(bb));
        let shift = ((ab >> 23) as i32 - (q >> 23) as i32 - (bb >> 23) as i32 + 150) as u32;
        let r = xm.wrapping_shl(shift).wrapping_sub(qm.wrapping_mul(ym)) as i32;
        let m = ym as i32;
        let up = r.wrapping_mul(2) > m;
        let dn = r.wrapping_mul(if qm == 0x80_0000 { -4 } else { -2 }) > m;
        q = if up {
            q.wrapping_add(1)
        } else if dn {
            q.wrapping_sub(1)
        } else {
            q
        };
    }
    let sign = (a.to_bits() ^ b.to_bits()) & 0x8000_0000;
    if inside {
        f32::from_bits(q | sign)
    } else {
        h
    }
}

/// The IEEE quotient moved by `k` floats in magnitude: a driver `k` ulp off, never past zero or infinity.
fn driver_off_by(k: i32) -> impl Fn(f32, f32) -> f32 {
    move |a, b| {
        let h = a / b;
        if !h.is_normal() {
            return h;
        }
        let magnitude = (h.to_bits() & 0x7fff_ffff).wrapping_add_signed(k);
        f32::from_bits(magnitude | (h.to_bits() & 0x8000_0000))
    }
}

/// The inputs the division is held to: the probe's `(x + 0.5) / 255` and small-integer quotients, random normal
/// operands of either sign (exponents within 2^±50, and within 2^±120 so the domain's edge is met), quotients on a
/// binade's edge, quotients within a few `2^-25` ulp of a midpoint, and operands outside the domain: zeros, subnormals,
/// infinities, NaN, the extremes.
fn division_inputs() -> Vec<(f32, f32)> {
    let mut all = Vec::new();
    for x in 0..256u32 {
        all.push((x as f32 + 0.5, 255.0));
    }
    for k in 0..128u32 {
        for d in (1..=255u32).step_by(2) {
            all.push((k as f32 + 0.5, d as f32));
            all.push((k as f32 + 1.0, d as f32));
        }
    }
    let mut s = 0x0A44_D1F1_DE5E_ED01_u64;
    let mut next = move || {
        s ^= s >> 12;
        s ^= s << 25;
        s ^= s >> 27;
        s.wrapping_mul(0x2545_F491_4F6C_DD1D)
    };
    let operand = |next: &mut dyn FnMut() -> u64, spread: u64| {
        let r = next();
        let sign = ((r >> 63) as u32) << 31;
        let exp = (127 - spread as u32 + ((r >> 40) % (2 * spread + 1)) as u32) << 23;
        f32::from_bits(sign | exp | (r as u32 & 0x007F_FFFF))
    };
    for spread in [50, 120] {
        for _ in 0..30_000 {
            all.push((operand(&mut next, spread), operand(&mut next, spread)));
        }
    }
    let neighbours =
        |v: f32| (-2..=2).map(move |d: i32| f32::from_bits(v.to_bits().wrapping_add_signed(d)));
    for _ in 0..4_000 {
        let b = operand(&mut next, 20).abs();
        for n in -3..=3 {
            let target = (2.0f64.powi(n) * f64::from(b)) as f32;
            all.extend(neighbours(target).map(|a| (a, b)));
        }
        let q = f32::from_bits(0x3f80_0000 | (next() as u32 & 0x007f_ffff));
        let mid = (f64::from(q) + f64::from(f32::from_bits(q.to_bits() + 1))) / 2.0;
        all.extend(neighbours((mid * f64::from(b)) as f32).map(|a| (a, b)));
    }
    let special = [
        0.0,
        -0.0,
        1.0e-40,
        -1.0e-40,
        f32::MIN_POSITIVE,
        f32::from_bits(0x0080_0001),
        f32::from_bits(0x3f7f_ffff),
        1.0,
        3.0,
        f32::from_bits(0x7f7f_ffff),
        f32::MAX,
        f32::INFINITY,
        f32::NEG_INFINITY,
        f32::NAN,
        -3.0,
    ];
    for a in special {
        for b in special {
            all.push((a, b));
        }
    }
    all
}

fn same_quotient(got: f32, want: f32) -> bool {
    got.to_bits() == want.to_bits() || (got.is_nan() && want.is_nan())
}

/// Criterion, written before the run: with the driver's quotient `k` floats off, for every `k` in `range`, the helper
/// returns the CPU's IEEE quotient bit for bit on every input inside the domain, and, outside it, the driver's quotient
/// unchanged, whatever that is. The 2.5 ulp Vulkan allows is within three floats, so `-3..=3` is the claim.
fn check_division(range: std::ops::RangeInclusive<i32>) {
    let inputs = division_inputs();
    for k in range {
        let driver = driver_off_by(k);
        let mut inside = 0;
        for &(a, b) in &inputs {
            let got = model_division(a, b, &driver);
            if in_domain(a, b, driver(a, b)) {
                inside += 1;
                assert!(
                    same_quotient(got, a / b),
                    "the helper's quotient is not the correctly rounded one: {a:e} / {b:e} with the driver {k} off gives {got:e} (bits {:#x}), the CPU's {:e} (bits {:#x})",
                    got.to_bits(),
                    a / b,
                    (a / b).to_bits()
                );
            } else {
                assert!(
                    same_quotient(got, driver(a, b)),
                    "outside the domain the helper does not return the driver's quotient: {a:e} / {b:e} gives {got:e}"
                );
            }
        }
        assert!(
            inside > inputs.len() / 2,
            "the inputs are mostly outside the domain: {inside} of {}",
            inputs.len()
        );
    }
}

#[test]
fn compute_entry_division_is_correctly_rounded() {
    check_division(-3..=3);
}

validation::negative_control!(
    compute_entry_division_is_correctly_rounded,
    "a driver four floats off, past the three steps' reach",
    expected = "the helper's quotient is not the correctly rounded one",
    check_division(4..=4)
);

/// Float and integer divisions in a function, an entry point, an `if`, a loop's body and its `continuing`, a compound
/// assignment, and a vector by a scalar and a scalar by a vector.
const DIVISIONS: &str = r"
@group(0) @binding(0) var<storage, read_write> out: array<f32>;
fn twice(a: f32, b: f32) -> f32 { return (a / b) / b; }
@compute @workgroup_size(1)
fn divisions(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    let a = f32(i) + 1.5;
    var s = a / 3.0;
    s /= f32(i + 2u);
    let v = vec3<f32>(a, 2.0, 3.0) / vec3<f32>(5.0, 7.0, 11.0);
    let w = vec2<f32>(a, 1.0) / a;
    let u = a / vec4<f32>(1.0, 2.0, 4.0, 8.0);
    let n = i / 3u + u32(i32(i) / 2);
    if (i > 0u) { s = s + twice(a, 9.0); }
    var k = 0u;
    loop {
        if (k >= 2u) { break; }
        s = s + f32(k) / a;
        continuing { k = k + 1u; s = s / 2.0; }
    }
    out[i] = s + v.x + w.y + u.w + f32(n);
}
";

/// The f32 divisions in [`DIVISIONS`]: `a / 3.0`, `s /= …`, vec3 by vec3, vec2 by scalar, scalar by vec4, `twice`'s two,
/// the loop's `f32(k) / a` and its `continuing`'s `s / 2.0`.
const FLOAT_DIVISIONS: usize = 9;

type Rewrite = fn(&str) -> Result<division::Strict, ComputeError>;

/// Criterion, written before the run: of the module's f32 divisions, all `FLOAT_DIVISIONS` are replaced and none is
/// left outside the helpers, the two integer divisions stay, and the module validates.
fn check_rewrite(rewrite: Rewrite) {
    let original = naga::front::wgsl::parse_str(DIVISIONS).expect("the probe parses");
    assert_eq!(
        division::float_ops_left(&original).0,
        FLOAT_DIVISIONS,
        "the probe's float divisions are not the ones counted"
    );
    let strict = rewrite(DIVISIONS).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        division::float_ops_left(&strict.module).0,
        0,
        "float divisions remain outside the helpers"
    );
    assert_eq!(
        strict.divisions, FLOAT_DIVISIONS,
        "the rewrite counted the wrong number"
    );
    let integer = |m: &naga::Module| {
        m.entry_points[0]
            .function
            .expressions
            .iter()
            .filter(|(_, e)| {
                matches!(
                    e,
                    naga::Expression::Binary {
                        op: naga::BinaryOperator::Divide,
                        ..
                    }
                )
            })
            .count()
    };
    assert_eq!(
        integer(&strict.module),
        2,
        "an integer division was rewritten"
    );
}

#[test]
fn compute_entry_division_rewrite() {
    check_rewrite(division::strict);
}

validation::negative_control!(
    compute_entry_division_rewrite,
    "a rewrite that leaves the module as parsed",
    expected = "float divisions remain outside the helpers",
    check_rewrite(|wgsl| {
        let source = format!("{wgsl}\n");
        let module = naga::front::wgsl::parse_str(&source).expect("parses");
        let info = naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .expect("validates");
        Ok(division::Strict {
            module,
            info,
            divisions: FLOAT_DIVISIONS,
            roots: 0,
            tanhs: 0,
        })
    })
);

/// Whether `principia_sqrt` corrects the root: `a` and the driver's root `h` positive and normal.
fn in_root_domain(a: f32, h: f32) -> bool {
    let normal = |v: f32| (0x0080_0000..=0x7f7f_ffff).contains(&v.to_bits());
    normal(a) && normal(h)
}

/// `principia_sqrt` in `sqrt.rs`, line for line on the CPU: `base` is the driver's root.
fn model_sqrt(a: f32, base: &dyn Fn(f32) -> f32) -> f32 {
    let h = base(a);
    let (ab, hb) = (a.to_bits(), h.to_bits());
    let inside =
        (0x0080_0000..=0x7f7f_ffff).contains(&ab) && (0x0080_0000..=0x7f7f_ffff).contains(&hb);
    if !inside {
        return h;
    }
    let mut q = hb;
    for _ in 0..14 {
        let significand = |bits: u32| (bits & 0x7f_ffff) | 0x80_0000;
        let (qm, xm) = (significand(q), significand(ab));
        let shift = ((ab >> 23) as i32 - 2 * (q >> 23) as i32 + 150) as u32;
        let r = xm.wrapping_shl(shift).wrapping_sub(qm.wrapping_mul(qm)) as i32;
        let m = qm as i32;
        let up = r > m;
        let dn = if qm == 0x80_0000 {
            r.wrapping_mul(-2) >= m
        } else {
            r.wrapping_neg() >= m
        };
        let next = if up {
            q.wrapping_add(1)
        } else if dn {
            q.wrapping_sub(1)
        } else {
            q
        };
        if next == q {
            break;
        }
        q = next;
    }
    f32::from_bits(q)
}

/// The correctly rounded root moved by `k` floats: a driver `k` floats off, never past zero or infinity.
fn root_off_by(k: i32) -> impl Fn(f32) -> f32 {
    move |a| {
        let h = a.sqrt();
        if !h.is_normal() {
            return h;
        }
        f32::from_bits(h.to_bits().wrapping_add_signed(k))
    }
}

/// The inputs the root is held to: random positive normal operands (exponents within 2^±50, and across the whole
/// normal range so both exponent parities and the domain's edges are met), operands within two floats of a perfect
/// square, of a power of two and of `m²`, `m` the midpoint between a root and the next float, where a root that rounds
/// the wrong way shows; and operands outside the domain: zeros, subnormals, infinities, NaN, negatives.
fn root_inputs() -> Vec<f32> {
    let mut s = 0x5EED_0F5C_A1E5_u64;
    let mut next = move || {
        s ^= s >> 12;
        s ^= s << 25;
        s ^= s >> 27;
        s.wrapping_mul(0x2545_F491_4F6C_DD1D)
    };
    let operand = |next: &mut dyn FnMut() -> u64, lo: u32, hi: u32| {
        let r = next();
        let exp = (lo + ((r >> 40) % u64::from(hi - lo + 1)) as u32) << 23;
        f32::from_bits(exp | (r as u32 & 0x007F_FFFF))
    };
    let neighbours =
        |v: f32| (-2..=2).map(move |d: i32| f32::from_bits(v.to_bits().wrapping_add_signed(d)));
    let mut all: Vec<f32> = Vec::new();
    for _ in 0..30_000 {
        all.push(operand(&mut next, 127 - 50, 127 + 50));
        all.push(operand(&mut next, 1, 254));
    }
    for _ in 0..4_000 {
        let r = operand(&mut next, 127 - 50, 127 + 50);
        let m = (f64::from(r) + f64::from(f32::from_bits(r.to_bits() + 1))) / 2.0;
        all.extend(neighbours((m * m) as f32));
        all.extend(neighbours(r * r));
        let i = (next() % (1 << 12)) as f32 + 1.0;
        all.extend(neighbours(i * i));
    }
    for e in 1..=254u32 {
        all.extend(neighbours(f32::from_bits(e << 23)));
    }
    // Roots up to 14 floats either side of a power of two, where `|D|` is largest within the reach.
    for e in [64u32, 100, 126, 127, 128, 129, 150, 190] {
        for j in -14..=14 {
            let r = f64::from(f32::from_bits((e << 23).wrapping_add_signed(j)));
            all.extend(neighbours((r * r) as f32));
        }
    }
    all.extend([
        0.0,
        -0.0,
        1.0e-40,
        f32::from_bits(1),
        f32::from_bits(0x007f_ffff),
        f32::MIN_POSITIVE,
        f32::MAX,
        f32::INFINITY,
        f32::NEG_INFINITY,
        f32::NAN,
        -1.0,
        -f32::MIN_POSITIVE,
        -4.0,
    ]);
    all
}

/// A square root model: an operand and the driver's root give the helper's root.
type RootModel = fn(f32, &dyn Fn(f32) -> f32) -> f32;

/// Criterion, written before the run: with the driver's root `k` floats off, for every `k` in `offsets`, the helper
/// returns the CPU's correctly rounded root bit for bit on every input inside the domain, and, outside it, the driver's
/// root unchanged, whatever that is. The helper's stated reach is 14 floats, so `-14..=14` is the claim, and `k = 0`
/// is a driver already correct (lavapipe, Metal's precise root), which the helper must leave as it is.
fn check_sqrt(model: RootModel, offsets: &[i32]) {
    let inputs = root_inputs();
    for &k in offsets {
        let driver = root_off_by(k);
        let mut inside = 0;
        for &a in &inputs {
            let got = model(a, &driver);
            if in_root_domain(a, driver(a)) {
                inside += 1;
                assert!(
                    got.to_bits() == a.sqrt().to_bits(),
                    "the helper's root is not the correctly rounded one: sqrt({a:e}) with the driver {k} off gives {got:e} (bits {:#x}), the CPU's {:e} (bits {:#x})",
                    got.to_bits(),
                    a.sqrt(),
                    a.sqrt().to_bits()
                );
            } else {
                assert!(
                    same_quotient(got, driver(a)),
                    "outside the domain the helper does not return the driver's root: sqrt({a:e}) gives {got:e}"
                );
            }
        }
        assert!(
            inside > inputs.len() * 9 / 10,
            "the inputs are mostly outside the domain: {inside} of {}",
            inputs.len()
        );
    }
}

#[test]
fn compute_entry_sqrt_is_correctly_rounded() {
    check_sqrt(model_sqrt, &(-14..=14).collect::<Vec<_>>());
}

validation::negative_control!(
    compute_entry_sqrt_is_correctly_rounded,
    "the correction dropped, with the driver one to three floats off",
    expected = "the helper's root is not the correctly rounded one",
    check_sqrt(|a, base| base(a), &[-3, -2, -1, 1, 2, 3])
);

/// The helper's WGSL with an entry that corrects, for each operand `xs[i]`, the starting root `starts[i]`.
fn sqrt_steps_probe() -> String {
    format!(
        "{}{}",
        sqrt::SCALAR,
        r"
@group(0) @binding(0) var<storage, read> xs: array<u32>;
@group(0) @binding(1) var<storage, read> starts: array<u32>;
@group(0) @binding(2) var<storage, read_write> out: array<u32>;
@compute @workgroup_size(64)
fn steps(@builtin(global_invocation_id) gid: vec3<u32>) {
    let i = gid.x;
    if (i < arrayLength(&xs)) {
        out[i] = bitcast<u32>(principia_sqrt_from(bitcast<f32>(xs[i]), bitcast<f32>(starts[i])));
    }
}
"
    )
}

/// Criterion, written before the run: the helper's own WGSL, run on the run's GPU from the correctly rounded root
/// moved by `k` floats, for every `k` in `offsets`, returns the CPU's correctly rounded root bit for bit on every input
/// inside the domain and the start unchanged outside it. The module is compiled with the setting on, so the helper
/// runs as written, unrewritten; it holds no float arithmetic for the setting to change.
fn check_sqrt_steps_on_gpu(offsets: &[i32]) {
    use wgpu::util::DeviceExt;
    let h = validation::gpu::GpuHarness::new().unwrap_or_else(|e| panic!("{e}"));
    let device = h.device();
    let probe = sqrt_steps_probe();
    let shader = ComputeShader {
        label: "sqrt steps",
        wgsl: &probe,
        entry: "steps",
    };
    let kernel = pipeline(device, &shader, FastMath::On).unwrap_or_else(|e| panic!("{e}"));
    let inputs = root_inputs();
    let words = |w: &[u32]| {
        device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: None,
            contents: &w.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>(),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        })
    };
    let xs = words(&inputs.iter().map(|a| a.to_bits()).collect::<Vec<_>>());
    let groups = (inputs.len() as u32).div_ceil(64);
    for &k in offsets {
        let driver = root_off_by(k);
        let starts = words(
            &inputs
                .iter()
                .map(|&a| driver(a).to_bits())
                .collect::<Vec<_>>(),
        );
        // A fresh output each run, so a dispatch that did not run reads zeros, not the last run's roots.
        let out = words(&vec![0; inputs.len()]);
        let bindings = kernel
            .bind(device, &[&[&xs, &starts, &out]])
            .unwrap_or_else(|e| panic!("{e}"));
        let got = dispatch_groups(&h, &kernel, &bindings, &out, groups);
        let bad: Vec<(f32, f32)> = inputs
            .iter()
            .zip(&got)
            .filter(|&(&a, &g)| {
                let want = if in_root_domain(a, driver(a)) {
                    a.sqrt()
                } else {
                    driver(a)
                };
                !same_quotient(f32::from_bits(g), want)
            })
            .map(|(&a, &g)| (a, f32::from_bits(g)))
            .collect();
        assert!(
            bad.is_empty(),
            "{:?}: from roots {k} floats off, the helper's WGSL leaves {} of {} roots not correctly rounded (first: {:?})",
            h.adapter_info().backend,
            bad.len(),
            inputs.len(),
            &bad[..bad.len().min(4)]
        );
    }
}

#[test]
fn compute_entry_sqrt_steps_on_gpu() {
    check_sqrt_steps_on_gpu(&(-14..=14).collect::<Vec<_>>());
}

validation::negative_control!(
    compute_entry_sqrt_steps_on_gpu,
    "roots fifteen floats off, one past the loop's reach",
    expected = "the helper's WGSL leaves",
    check_sqrt_steps_on_gpu(&[15])
);

/// Scalar and vector roots of each width, through the strict pipeline: on Vulkan with the setting off, the rewritten
/// module and its vector helpers.
const STRICT_ROOTS: &str = r"
@group(0) @binding(0) var<storage, read> xs: array<u32>;
@group(0) @binding(1) var<storage, read_write> out: array<u32>;
@compute @workgroup_size(64)
fn strict_roots(@builtin(global_invocation_id) gid: vec3<u32>) {
    let i = gid.x * 4u;
    if (i + 3u < arrayLength(&xs)) {
        let v = bitcast<vec4<f32>>(vec4<u32>(xs[i], xs[i + 1u], xs[i + 2u], xs[i + 3u]));
        let r4 = sqrt(v);
        let r3 = sqrt(v.xyz);
        let r2 = sqrt(v.xy);
        let r1 = sqrt(v.x);
        out[i] = select(0u, bitcast<u32>(r4.x), all(vec3<f32>(r3.x, r2.x, r1) == vec3<f32>(r4.x)));
        out[i + 1u] = select(0u, bitcast<u32>(r4.y), all(vec2<f32>(r3.y, r2.y) == vec2<f32>(r4.y)));
        out[i + 2u] = select(0u, bitcast<u32>(r4.z), r3.z == r4.z);
        out[i + 3u] = bitcast<u32>(r4.w);
    }
}
";

/// A reference root: the CPU's correctly rounded one, or a control's stand-in.
type RootReference = fn(f32) -> f32;

/// Criterion, written before the run: through the compute entry point with the setting off on the run's GPU, every
/// root of the fuzzed positive normal set, taken as a `vec4`, `vec3`, `vec2` and scalar root that agree, is the
/// reference's bit for bit.
fn check_strict_roots(reference: RootReference) {
    use wgpu::util::DeviceExt;
    let h = validation::gpu::GpuHarness::new().unwrap_or_else(|e| panic!("{e}"));
    let device = h.device();
    let shader = ComputeShader {
        label: "strict roots",
        wgsl: STRICT_ROOTS,
        entry: "strict_roots",
    };
    let kernel = pipeline(device, &shader, FastMath::Off).unwrap_or_else(|e| panic!("{e}"));
    let mut inputs: Vec<f32> = root_inputs()
        .into_iter()
        .filter(|a| (0x0080_0000..=0x7f7f_ffff).contains(&a.to_bits()))
        .collect();
    inputs.truncate(inputs.len() / 4 * 4);
    let words = |w: &[u32]| {
        device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: None,
            contents: &w.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>(),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        })
    };
    let xs = words(&inputs.iter().map(|a| a.to_bits()).collect::<Vec<_>>());
    let out = words(&vec![0; inputs.len()]);
    let bindings = kernel
        .bind(device, &[&[&xs, &out]])
        .unwrap_or_else(|e| panic!("{e}"));
    let got = dispatch_groups(
        &h,
        &kernel,
        &bindings,
        &out,
        (inputs.len() as u32 / 4).div_ceil(64),
    );
    let bad = inputs
        .iter()
        .zip(&got)
        .filter(|&(&a, &g)| g != reference(a).to_bits())
        .count();
    assert_eq!(
        bad,
        0,
        "{:?}: with the setting off, {bad} of {} roots differ from the reference",
        h.adapter_info().backend,
        inputs.len()
    );
}

/// `x · (1/√x)`: a fast-math form of the root, off correct rounding on part of the set.
#[cfg(feature = "controls")]
fn reciprocal_root(x: f32) -> f32 {
    x * (1.0 / x.sqrt())
}

#[test]
fn compute_entry_sqrt_strict_dispatch() {
    check_strict_roots(f32::sqrt);
}

validation::negative_control!(
    compute_entry_sqrt_strict_dispatch,
    "the roots compared with x times the reciprocal of the root",
    expected = "with the setting off,",
    check_strict_roots(reciprocal_root)
);

/// Square roots of f32 scalars and vectors of each width in a function, an entry point, an `if`, a loop's body and its
/// `continuing`, of a quotient and nested; beside `inverseSqrt` and `length`, which the rewrite leaves.
const ROOTS: &str = r"
@group(0) @binding(0) var<storage, read_write> out: array<f32>;
fn hyp(a: f32, b: f32) -> f32 { return sqrt(a * a + b * b); }
@compute @workgroup_size(1)
fn roots(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    let a = f32(i) + 1.5;
    var s = sqrt(a);
    let v2 = sqrt(vec2<f32>(a, 2.0));
    let v3 = sqrt(vec3<f32>(a, 2.0, 3.0));
    let v4 = sqrt(vec4<f32>(a, 2.0, 3.0, 5.0));
    let q = sqrt(a / 3.0);
    let n = sqrt(sqrt(a));
    if (i > 0u) { s = s + hyp(a, 9.0); }
    var k = 0u;
    loop {
        if (k >= 2u) { break; }
        s = s + sqrt(f32(k) + a);
        continuing { k = k + 1u; s = sqrt(s); }
    }
    out[i] = s + v2.y + v3.z + v4.w + q + n + inverseSqrt(a) + length(v2);
}
";

/// The f32 square roots in [`ROOTS`]: `sqrt(a)`, the three vectors, `sqrt(a / 3.0)`, the nested two, `hyp`'s, the
/// loop's and its `continuing`'s.
const FLOAT_ROOTS: usize = 10;

/// Criterion, written before the run: of the module's f32 square roots, all `FLOAT_ROOTS` are replaced and none is
/// left outside the helpers, the one division is replaced too, `inverseSqrt` and `length` are left as they are, and
/// the module validates.
fn check_root_rewrite(rewrite: Rewrite) {
    let original = naga::front::wgsl::parse_str(ROOTS).expect("the probe parses");
    assert_eq!(
        division::float_ops_left(&original),
        (1, FLOAT_ROOTS),
        "the probe's divisions and roots are not the ones counted"
    );
    let strict = rewrite(ROOTS).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        division::float_ops_left(&strict.module),
        (0, 0),
        "f32 square roots or divisions remain outside the helpers"
    );
    assert_eq!(
        (strict.divisions, strict.roots),
        (1, FLOAT_ROOTS),
        "the rewrite counted the wrong number"
    );
    let left = |fun: naga::MathFunction| {
        strict.module.entry_points[0]
            .function
            .expressions
            .iter()
            .filter(|(_, e)| matches!(e, naga::Expression::Math { fun: f, .. } if *f == fun))
            .count()
    };
    assert_eq!(
        (
            left(naga::MathFunction::InverseSqrt),
            left(naga::MathFunction::Length)
        ),
        (1, 1),
        "the rewrite touched inverseSqrt or length"
    );
}

#[test]
fn compute_entry_sqrt_rewrite() {
    check_root_rewrite(division::strict);
}

validation::negative_control!(
    compute_entry_sqrt_rewrite,
    "a rewrite that leaves the module as parsed",
    expected = "f32 square roots or divisions remain outside the helpers",
    check_root_rewrite(|wgsl| {
        let module = naga::front::wgsl::parse_str(wgsl).expect("parses");
        let info = naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .expect("validates");
        Ok(division::Strict {
            module,
            info,
            divisions: 1,
            roots: FLOAT_ROOTS,
            tanhs: 0,
        })
    })
);

/// DXC compiles the translation with IEEE strictness, and refuses broken source; run on Windows with the `dx12`
/// feature, where the compiler is.
#[cfg(all(windows, feature = "dx12"))]
mod dxc {
    use super::*;

    type Compile = fn(&str, &str) -> Result<Vec<u8>, ComputeError>;

    /// `LENGTHS` compiles to a DXIL container, which begins `DXBC` like FXC's, and source that is not HLSL is an error
    /// naming DXC.
    fn check_compile(compile: Compile) {
        let (_, _, iface) = interface(LENGTHS, "lengths").expect("LENGTHS is refused");
        let (source, name) = hlsl::hlsl_source(LENGTHS, "lengths", &iface).expect("HLSL");
        let bytes = compile(&source, &name).unwrap_or_else(|e| panic!("{e}"));
        assert!(bytes.starts_with(b"DXBC"), "DXC wrote no DXIL container");
        let err = compile("not hlsl {", &name).expect_err("source that is not HLSL compiles");
        assert!(err.0.contains("DXC compile of"), "{err}");
    }

    #[test]
    fn compute_entry_dxc_compile() {
        check_compile(hlsl::compile);
    }

    validation::negative_control!(
        compute_entry_dxc_compile,
        "a compile that returns source text, not bytecode",
        expected = "DXC wrote no DXIL container",
        check_compile(|source, _| Ok(source.as_bytes().to_vec()))
    );

    /// A multiply and an add of runtime values, which a relaxed compile may fuse into one `mad`.
    const MULTIPLY_ADD: &str = "ByteAddressBuffer x : register(t0);\n\
        RWByteAddressBuffer o : register(u0);\n\
        [numthreads(1, 1, 1)] void k() {\n\
            o.Store(0, asuint(asfloat(x.Load(0)) * asfloat(x.Load(4)) + asfloat(x.Load(8))));\n\
        }";

    /// The same arithmetic written as the fused operation itself: a source whose listing must show one.
    #[cfg_attr(not(feature = "controls"), allow(dead_code))]
    const EXPLICIT_MAD: &str = "ByteAddressBuffer x : register(t0);\n\
        RWByteAddressBuffer o : register(u0);\n\
        [numthreads(1, 1, 1)] void k() {\n\
            o.Store(0, asuint(mad(asfloat(x.Load(0)), asfloat(x.Load(4)), asfloat(x.Load(8)))));\n\
        }";

    /// DXIL's three-operand float operation, `FMad`: the only fused multiply-add a shader can ask for.
    const FUSED: &str = "dx.op.tertiary.f32";

    /// What a compile emits for `source` holds no fused operation: the multiply and the add stay two roundings.
    /// Written before the run on the nightly: the strict listing of [`MULTIPLY_ADD`] has `fmul` and `fadd`, and no
    /// call of [`FUSED`].
    fn check_no_contraction(compile: Compile, source: &str) {
        let bytes = compile(source, "k").unwrap_or_else(|e| panic!("{e}"));
        let listing = hlsl::disassemble(&bytes).unwrap_or_else(|e| panic!("{e}"));
        assert!(
            !listing.contains(FUSED),
            "the compile fused a multiply and an add:\n{listing}"
        );
    }

    #[test]
    fn compute_entry_dxc_no_contraction() {
        check_no_contraction(hlsl::compile, MULTIPLY_ADD);
    }

    // The control writes the fused operation out and compiles it without strictness, so the listing names it however
    // DXC treats a plain multiply and add: the check fails here only if it can see a fused operation.
    validation::negative_control!(
        compute_entry_dxc_no_contraction,
        "source that asks for a fused multiply-add, compiled without IEEE strictness",
        expected = "the compile fused a multiply and an add",
        check_no_contraction(|s, e| hlsl::compile_with(s, e, false), EXPLICIT_MAD)
    );
}

/// Two loops. The first's continuing block reads three of its body's values: `c` after the continuing block's own
/// store to `i` (in `i = c + 1u`, `prev = c` and the `break if`), and `d` after the body's own later store to `j`. The
/// second's `break if` reads a value its continuing block takes before storing to `x`. In WGSL each read is the value
/// where it is taken: four passes of each (`c` and `a` = 0 to 3), so `out` is `[4, 3, 30, 4, 4]`. Read where naga's
/// MSL writer evaluates them, `c` is the next pass's `i`, `d` is `j` after `+ 10` and `a` is `x` after `+ 1`: three
/// passes of each and `[3, 3, 30, 3, 3]`.
const CONTINUING: &str = r"
@group(0) @binding(0) var<storage, read_write> out: array<u32, 5>;
@compute @workgroup_size(1)
fn passes() {
    var i: u32 = 0u;
    var j: u32 = 0u;
    var n: u32 = 0u;
    var prev: u32 = 99u;
    var last: u32 = 99u;
    loop {
        let c = i;
        let d = j;
        j = d + 10u;
        n = n + 1u;
        continuing {
            i = c + 1u;
            prev = c;
            last = d;
            break if !(c < 3u);
        }
    }
    var x: u32 = 0u;
    var m: u32 = 0u;
    loop {
        m = m + 1u;
        continuing {
            let a = x;
            x = a + 1u;
            break if a >= 3u;
        }
    }
    out[0] = n;
    out[1] = prev;
    out[2] = last;
    out[3] = i;
    out[4] = m;
}
";

/// `CONTINUING`'s source in one shading language, or a control's.
type Source = fn(&str, &str) -> String;

fn words(s: &str) -> Vec<String> {
    s.split(|ch: char| !(ch.is_ascii_alphanumeric() || ch == '_'))
        .filter(|w| !w.is_empty())
        .map(str::to_owned)
        .collect()
}

/// Each continuing block as `text` prints it above its loop's body, between `if (!loop_init` and the gate's `= false`:
/// its break reads the pinned locals and none of `i`, `j`, `x`; its stores to `i`, `prev` and `last` read neither `i`
/// nor `j`; and the body stores the pinned locals.
fn check_continuing(source: Source, lang: &str) {
    check_hoisted(source(CONTINUING, "passes"), lang, 2);
}

/// [`check_continuing`] on `text`, which holds `loops` loops; with `loops` 2, `CONTINUING`'s, whose first loop's body
/// stores pinned locals.
fn check_hoisted(text: String, lang: &str, loops: usize) {
    let mut hoisted = Vec::new();
    let mut from = 0;
    while let Some(at) = text[from..].find("if (!loop_init") {
        let start = from + at;
        let gate = &text[start + "if (!".len()..];
        let gate = &gate[..gate.find(')').unwrap_or(0)];
        let end = start
            + text[start..]
                .find(&format!("{gate} = false"))
                .unwrap_or_else(|| {
                    panic!("{lang}: a hoisted continuing block has no end:\n{text}")
                });
        hoisted.push(&text[start..end]);
        from = end;
    }
    assert_eq!(
        hoisted.len(),
        loops,
        "{lang}: not the loops' hoisted continuing blocks:\n{text}"
    );
    for block in hoisted {
        // A pinned local read more than once is first copied into a temporary of the hoisted block, `uint _e36 =
        // continuing_in;`: reading that is reading the local.
        let mut pinned = Vec::new();
        for line in block.lines().skip(1) {
            let w = words(line);
            if w.len() == 3 && w[2].starts_with("continuing_") && line.contains('=') {
                pinned.push(w[1].clone());
            }
        }
        for line in block.lines().skip(1).map(str::trim) {
            let reads =
                |vars: &[&str], rhs: &str| words(rhs).iter().any(|w| vars.contains(&w.as_str()));
            if let Some(condition) = line.strip_prefix("if (") {
                assert!(
                    !reads(&["i", "j", "x"], condition),
                    "{lang}: the break reads a variable, not the value WGSL tests: `{line}`\n{block}"
                );
                assert!(
                    words(condition)
                        .iter()
                        .any(|w| w.starts_with("continuing_") || pinned.contains(w)),
                    "{lang}: the break does not read the pinned local: `{line}`\n{block}"
                );
            }
            for store in ["i = ", "prev = ", "last = "] {
                if let Some(rhs) = line.strip_prefix(store) {
                    assert!(
                        !reads(&["i", "j"], rhs),
                        "{lang}: the continuing block reads a variable, not the body's value: `{line}`\n{block}"
                    );
                }
            }
        }
    }
    assert!(
        loops < 2 || text.matches("continuing_in").count() > 2,
        "{lang}: the body does not store the pinned locals:\n{text}"
    );
}

/// `CONTINUING`'s second loop alone: its `break if` reads a value the continuing block takes before its store to `x`,
/// which naga's MSL writer, leaving the block before it prints the break, reads as `x`.
const BREAK_AFTER_STORE: &str = r"
@group(0) @binding(0) var<storage, read_write> out: array<u32, 1>;
@compute @workgroup_size(1)
fn passes() {
    var x: u32 = 0u;
    var m: u32 = 0u;
    loop {
        m = m + 1u;
        continuing {
            let a = x;
            x = a + 1u;
            break if a >= 3u;
        }
    }
    out[0] = m;
}
";

/// [`BREAK_AFTER_STORE`]'s MSL, or a control's: its break reads the local the continuing block stored last, not `x`.
fn check_break_after_store(source: Source) {
    check_hoisted(source(BREAK_AFTER_STORE, "passes"), "MSL", 1);
}

#[test]
fn compute_entry_break_after_store_msl() {
    check_break_after_store(msl_text);
}

validation::negative_control!(
    compute_entry_break_after_store_msl,
    "naga's MSL of the module as parsed",
    expected = "MSL: the break reads a variable",
    check_break_after_store(naga_msl)
);

fn msl_text(wgsl: &str, entry: &str) -> String {
    translate(wgsl, entry).unwrap_or_else(|e| panic!("{e}")).0
}

fn hlsl_text(wgsl: &str, entry: &str) -> String {
    translate_hlsl(wgsl, entry)
        .unwrap_or_else(|e| panic!("{e}"))
        .0
}

/// naga's MSL writer on the module as parsed, without the pinning.
#[cfg(feature = "controls")]
fn naga_msl(wgsl: &str, entry: &str) -> String {
    let (module, info, _) = interface(wgsl, entry).unwrap_or_else(|e| panic!("{e}"));
    let options = msl::Options {
        lang_version: (3, 2),
        ..Default::default()
    };
    msl::write_string(&module, &info, &options, &Default::default())
        .unwrap_or_else(|e| panic!("{e}"))
        .0
}

/// naga's HLSL writer on the module as parsed, without the pinning.
#[cfg(feature = "controls")]
fn naga_hlsl(wgsl: &str, entry: &str) -> String {
    let (module, info, _) = interface(wgsl, entry).unwrap_or_else(|e| panic!("{e}"));
    let mut text = String::new();
    naga::back::hlsl::Writer::new(
        &mut text,
        &Default::default(),
        &naga::back::hlsl::PipelineOptions {
            entry_point: Some((naga::ShaderStage::Compute, entry.to_owned())),
        },
    )
    .write(&module, &info, None)
    .unwrap_or_else(|e| panic!("{e}"));
    text
}

#[test]
fn compute_entry_continuing_reads_the_body_msl() {
    check_continuing(msl_text, "MSL");
}

validation::negative_control!(
    compute_entry_continuing_reads_the_body_msl,
    "naga's MSL of the module as parsed",
    expected = "MSL: the",
    check_continuing(naga_msl, "MSL")
);

#[test]
fn compute_entry_continuing_reads_the_body_hlsl() {
    check_continuing(hlsl_text, "HLSL");
}

validation::negative_control!(
    compute_entry_continuing_reads_the_body_hlsl,
    "naga's HLSL of the module as parsed",
    expected = "HLSL: the",
    check_continuing(naga_hlsl, "HLSL")
);

/// `CONTINUING` built through the entry point on the run's GPU under `setting` and dispatched: `out` is WGSL's
/// `[4, 3, 30, 4, 4]`, `want` for a control.
fn check_continuing_dispatch(setting: FastMath, want: [u32; 5]) {
    use wgpu::util::DeviceExt;
    let h = validation::gpu::GpuHarness::new().unwrap_or_else(|e| panic!("{e}"));
    let device = h.device();
    let shader = ComputeShader {
        label: "passes",
        wgsl: CONTINUING,
        entry: "passes",
    };
    let kernel = pipeline(device, &shader, setting).unwrap_or_else(|e| panic!("{e}"));
    let out = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: None,
        contents: &[0u8; 20],
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
    });
    let bindings = kernel
        .bind(device, &[&[&out]])
        .unwrap_or_else(|e| panic!("{e}"));
    let got = dispatch(&h, &kernel, &bindings, &out);
    assert_eq!(
        got,
        want,
        "{:?}, setting {setting:?}: the loop's passes and the values its continuing block read are not WGSL's",
        h.adapter_info().backend
    );
}

#[test]
fn compute_entry_continuing_dispatch() {
    for setting in [FastMath::Off, FastMath::On] {
        check_continuing_dispatch(setting, [4, 3, 30, 4, 4]);
    }
}

validation::negative_control!(
    compute_entry_continuing_dispatch,
    "the values read where naga's writers print the continuing block expected",
    expected = "are not WGSL's",
    check_continuing_dispatch(FastMath::Off, [3, 3, 30, 3, 3])
);

/// A loop whose `continue` skips the `let` its continuing block reads, which WGSL forbids and naga accepts.
const CONTINUE_SKIPS: &str = r"
@group(0) @binding(0) var<storage, read_write> out: array<u32, 1>;
@compute @workgroup_size(1)
fn passes() {
    var k: u32 = 0u;
    loop {
        if (k > 5u) { break; }
        if (k == 2u) { k = k + 2u; continue; }
        let c = k;
        continuing { k = c + 1u; }
    }
    out[0] = k;
}
";

/// The same loop with the `let` before the `continue`, which WGSL allows.
#[cfg(feature = "controls")]
const CONTINUE_AFTER: &str = r"
@group(0) @binding(0) var<storage, read_write> out: array<u32, 1>;
@compute @workgroup_size(1)
fn passes() {
    var k: u32 = 0u;
    loop {
        if (k > 5u) { break; }
        let c = k;
        if (k == 2u) { k = k + 2u; continue; }
        continuing { k = c + 1u; }
    }
    out[0] = k;
}
";

/// `wgsl`, which naga accepts, is refused by the MSL and HLSL translations: its continuing block would read a value a
/// `continue` skipped.
fn check_continue_refused(wgsl: &str) {
    assert!(
        interface(wgsl, "passes").is_ok(),
        "naga refuses the module itself"
    );
    for (lang, translate) in [("MSL", translate as Translate), ("HLSL", translate_hlsl)] {
        let err = translate(wgsl, "passes").err().unwrap_or_else(|| {
            panic!("{lang}: a continue that skips the continuing block's value is translated")
        });
        assert!(err.0.contains("a `continue` skips"), "{lang}: {err}");
    }
}

#[test]
fn compute_entry_continue_skipping_a_pinned_value_is_refused() {
    check_continue_refused(CONTINUE_SKIPS);
}

validation::negative_control!(
    compute_entry_continue_skipping_a_pinned_value_is_refused,
    "the loop with its let before the continue",
    expected = "is translated",
    check_continue_refused(CONTINUE_AFTER)
);

/// `a * b + c` from a buffer, so the compiler can't fold it.
const MULTIPLY_ADD_PROBE: &str = r"
@group(0) @binding(0) var<storage, read_write> v: array<f32, 4>;
@compute @workgroup_size(1)
fn mad() {
    v[3] = v[0] * v[1] + v[2];
}
";

/// [`MULTIPLY_ADD_PROBE`] on the run's GPU with the setting off, at `a = b = 1 + 2⁻¹²`, `c = −(1 + 2⁻¹¹)`: the
/// product rounds to `1 + 2⁻¹¹` and the sum to 0, as the CPU's two roundings give; a fused multiply-add gives `2⁻²⁴`.
/// `want` is a control's.
fn check_no_fused_multiply_add(want: fn(f32, f32, f32) -> f32) {
    use wgpu::util::DeviceExt;
    let h = validation::gpu::GpuHarness::new().unwrap_or_else(|e| panic!("{e}"));
    let device = h.device();
    let shader = ComputeShader {
        label: "mad",
        wgsl: MULTIPLY_ADD_PROBE,
        entry: "mad",
    };
    let kernel = pipeline(device, &shader, FastMath::Off).unwrap_or_else(|e| panic!("{e}"));
    let (a, c) = (1.0 + 2f32.powi(-12), -(1.0 + 2f32.powi(-11)));
    let input: Vec<u8> = [a, a, c, 0.0]
        .iter()
        .flat_map(|x| x.to_le_bytes())
        .collect();
    let v = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: None,
        contents: &input,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
    });
    let bindings = kernel
        .bind(device, &[&[&v]])
        .unwrap_or_else(|e| panic!("{e}"));
    let got = f32::from_bits(dispatch(&h, &kernel, &bindings, &v)[3]);
    assert_eq!(
        got.to_bits(),
        want(a, a, c).to_bits(),
        "{:?}: a * b + c is {got:e}, not the CPU's two roundings",
        h.adapter_info().backend
    );
}

#[test]
fn compute_entry_multiply_add_rounds_twice() {
    check_no_fused_multiply_add(|a, b, c| a * b + c);
}

validation::negative_control!(
    compute_entry_multiply_add_rounds_twice,
    "a fused multiply-add expected",
    expected = "not the CPU's two roundings",
    check_no_fused_multiply_add(f32::mul_add)
);

/// Every float arithmetic form naga writes for ordinary WGSL: a negation, a sum, a difference, a product, a quotient
/// (the division helpers' own), a remainder, a vector scaled, a matrix times a vector and a dot product, from buffers.
const CONTRACTION_PROBE: &str = r"
@group(0) @binding(0) var<storage, read_write> v: array<f32, 8>;
@compute @workgroup_size(1)
fn arithmetic() {
    let s = -v[0] * v[1] + v[2] - v[3];
    let q = s / v[4] % v[5];
    let u = vec2<f32>(v[6], v[7]) * q;
    let m = mat2x2<f32>(u, u.yx) * u;
    v[0] = dot(m, u);
}
";

/// The float arithmetic instructions [`CONTRACTION_PROBE`] must hold, so the check below sees each one decorated.
const PROBE_ARITHMETIC: [::spirv::Op; 9] = [
    ::spirv::Op::FNegate,
    ::spirv::Op::FAdd,
    ::spirv::Op::FSub,
    ::spirv::Op::FMul,
    ::spirv::Op::FDiv,
    ::spirv::Op::FRem,
    ::spirv::Op::VectorTimesScalar,
    ::spirv::Op::MatrixTimesVector,
    ::spirv::Op::Dot,
];

/// The strict Vulkan module under test, or a control's.
type Strict = fn(&str, &str, &Interface) -> Result<Vec<u32>, ComputeError>;

/// `strict`'s words for `entry` of `wgsl`, with the interface the pipeline reads.
fn strict_words(strict: Strict, wgsl: &str, entry: &str) -> Vec<u32> {
    let (_, _, iface) = interface(wgsl, entry).unwrap_or_else(|e| panic!("{e}"));
    strict(wgsl, entry, &iface).unwrap_or_else(|e| panic!("{e}"))
}

/// Written before the run: the strict SPIR-V of [`CONTRACTION_PROBE`] holds each of [`PROBE_ARITHMETIC`]; every float
/// arithmetic result id in it is decorated `NoContraction`, exactly once, and nothing else is; the decorations sit in
/// the annotation section, before the first type.
fn check_no_contraction(strict: Strict) {
    let words = strict_words(strict, CONTRACTION_PROBE, "arithmetic");
    let d = contraction::decorations(&words);
    for op in PROBE_ARITHMETIC {
        assert!(
            d.results.iter().any(|&(o, _)| o == op as u32),
            "the probe's SPIR-V holds no {op:?}"
        );
    }
    let mut results: Vec<u32> = d.results.iter().map(|&(_, id)| id).collect();
    let mut decorated = d.decorated.clone();
    results.sort_unstable();
    decorated.sort_unstable();
    let undecorated: Vec<_> = d
        .results
        .iter()
        .filter(|(_, id)| !decorated.contains(id))
        .collect();
    assert!(
        undecorated.is_empty(),
        "float arithmetic results left undecorated (opcode, id): {undecorated:?}"
    );
    assert_eq!(
        decorated, results,
        "the decorated ids are not the results, once each"
    );
    assert!(
        d.last_decoration < d.first_type,
        "a decoration after the annotation section: {d:?}"
    );
}

#[test]
fn compute_entry_strict_spirv_no_contraction() {
    check_no_contraction(contraction::strict_spirv);
}

validation::negative_control!(
    compute_entry_strict_spirv_no_contraction,
    "the decoration pass skipped",
    expected = "float arithmetic results left undecorated",
    check_no_contraction(contraction::undecorated)
);

/// Written before the run: the strict SPIR-V of [`CONTRACTION_PROBE`] and of [`LENGTHS`] reads back through naga's
/// SPIR-V reader, which refuses an instruction out of its section, and the module it reads validates, with the entry
/// point there.
fn check_reads_back(strict: Strict) {
    for (wgsl, entry) in [(CONTRACTION_PROBE, "arithmetic"), (LENGTHS, "lengths")] {
        let words = strict_words(strict, wgsl, entry);
        let bytes: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
        let module = naga::front::spv::parse_u8_slice(&bytes, &Default::default())
            .unwrap_or_else(|e| panic!("`{entry}`: the strict SPIR-V does not read back: {e:?}"));
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        )
        .validate(&module)
        .unwrap_or_else(|e| panic!("`{entry}`: the module read back does not validate: {e:?}"));
        assert!(
            module.entry_points.iter().any(|e| e.name == entry),
            "`{entry}` is missing from the module read back"
        );
    }
}

#[test]
fn compute_entry_strict_spirv_reads_back() {
    check_reads_back(contraction::strict_spirv);
}

// The control moves the decorations to the end of the module, among the functions, where the layout forbids them.
validation::negative_control!(
    compute_entry_strict_spirv_reads_back,
    "the decorations placed after the functions",
    expected = "does not read back",
    check_reads_back(|wgsl, entry, iface| {
        let plain = contraction::undecorated(wgsl, entry, iface)?;
        let strict = contraction::strict_spirv(wgsl, entry, iface)?;
        let added = strict.len() - plain.len();
        let at = contraction::decorations(&strict)
            .first_type
            .expect("a type");
        let mut moved = strict[..at - added].to_vec();
        moved.extend_from_slice(&strict[at..]);
        moved.extend_from_slice(&strict[at - added..at]);
        Ok(moved)
    })
);

/// Switches of every shape the DX12 path's chaining meets: rust-gpu's, a `u32` selector over `0..=7` setting two bools;
/// an `i32` selector with grouped values and `default` grouped in the middle of the list; a switch nested in a case; a
/// `continue` in a case; a case body ending in `break`; and one a `break` inside an `if` leaves, which stays a switch.
/// Each of the 64 invocations runs them on its own selector, `i − 8`, and writes one word.
const SWITCHES: &str = r"
@group(0) @binding(0) var<storage, read_write> out: array<u32, 64>;
fn phis(s: u32) -> u32 {
    var a: bool;
    var b: bool;
    switch s {
        case 0u: { a = true; b = false; }
        case 1u: { a = true; b = false; }
        case 2u: { a = true; b = false; }
        case 3u: { a = false; b = true; }
        case 4u: { a = false; b = false; }
        case 5u: { a = true; b = false; }
        case 6u: { a = false; b = true; }
        case 7u: { a = true; b = false; }
        default: { a = false; b = false; }
    }
    return select(0u, 1u, a) | select(0u, 2u, b);
}
fn grouped(s: i32) -> u32 {
    var r = 0u;
    switch s {
        case -3, 1, 2: { r = 10u; }
        case 5, default: { r = 20u; }
        case 3: {
            switch s - 3 {
                case 0: { r = 31u; }
                default: { r = 32u; }
            }
        }
        case 7: { r = 70u; break; }
        case 9: { r = 90u; }
    }
    return r;
}
fn looped(s: i32) -> u32 {
    var r = 0u;
    for (var k = 0; k < 4; k++) {
        switch (s + k) & 3 {
            case 0: { continue; }
            case 1: { r += 1u; }
            default: { r += 100u; }
        }
        r += 1000u;
    }
    switch s {
        case 2: {
            if (r > 0u) { break; }
            r = 7u;
        }
        default: { r += 5u; }
    }
    return r;
}
@compute @workgroup_size(64)
fn cases(@builtin(local_invocation_index) i: u32) {
    let s = i32(i) - 8;
    out[i] = phis(bitcast<u32>(s)) | (grouped(s) << 4u) | (looped(s) << 12u);
}
";

/// The DX12 path's HLSL of [`SWITCHES`] holds no `switch` but the one a `break` leaves: rust-gpu's shape, which DXC
/// before 1.10 makes a bitmap it then refuses, is an `if` chain.
fn check_switches_chained(translate: TranslateHlsl) {
    let (hlsl, _) = translate(SWITCHES, "cases").expect("SWITCHES is not translated");
    let switches = hlsl.matches("switch(").count();
    assert_eq!(
        switches, 1,
        "the HLSL holds {switches} switches, not the one a break leaves:\n{hlsl}"
    );
}

#[test]
fn compute_entry_hlsl_switches_chained() {
    check_switches_chained(translate_hlsl);
}

validation::negative_control!(
    compute_entry_hlsl_switches_chained,
    "the HLSL with the switches kept",
    expected = "switches, not the one a break leaves",
    check_switches_chained(hlsl::dx12_hlsl_switches_kept)
);

/// `module`'s `cases`, written back out as WGSL, built through the entry point under `setting` and dispatched on the
/// run's GPU: its 64 words.
fn dispatch_module(
    h: &validation::gpu::GpuHarness,
    module: &naga::Module,
    info: &naga::valid::ModuleInfo,
    setting: FastMath,
) -> Vec<u32> {
    use wgpu::util::DeviceExt;
    let wgsl = naga::back::wgsl::write_string(module, info, naga::back::wgsl::WriterFlags::empty())
        .unwrap_or_else(|e| panic!("the chained module as WGSL: {e}"));
    let device = h.device();
    let shader = ComputeShader {
        label: "cases",
        wgsl: &wgsl,
        entry: "cases",
    };
    let kernel = pipeline(device, &shader, setting).unwrap_or_else(|e| panic!("{e}"));
    let out = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: None,
        contents: &[0u8; 256],
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
    });
    let bindings = kernel
        .bind(device, &[&[&out]])
        .unwrap_or_else(|e| panic!("{e}"));
    dispatch(h, &kernel, &bindings, &out)
}

/// Whether the chaining keeps fall-through groups, or a control's rewrite that doesn't.
type Chain = fn(&naga::Module) -> Result<(naga::Module, naga::valid::ModuleInfo), ComputeError>;

/// [`SWITCHES`]'s word at selector `s`, as its WGSL reads.
fn switches_word(s: i32) -> u32 {
    let phis = match s as u32 {
        0 | 1 | 2 | 5 | 7 => 1,
        3 | 6 => 2,
        _ => 0,
    };
    let grouped = match s {
        -3 | 1 | 2 => 10,
        3 => 31,
        7 => 70,
        9 => 90,
        _ => 20,
    };
    let mut looped = 0u32;
    for k in 0..4 {
        match (s + k) & 3 {
            0 => continue,
            1 => looped += 1,
            _ => looped += 100,
        }
        looped += 1000;
    }
    if s != 2 {
        looped += 5;
    }
    phis | (grouped << 4) | (looped << 12)
}

/// [`SWITCHES`] with its switches chained by `chain` runs on the run's GPU, under both settings, to the words the WGSL
/// gives at every selector from −8 to 55: the `if` chain takes the branch the switch takes. The words are compared
/// with the WGSL's as read by hand ([`switches_word`]), not with the module as parsed run on the GPU: wgpu's own DX12
/// compile of that may be a DXC that refuses its bool switch.
fn check_switches_dispatch(chain: Chain) {
    let parsed = naga::front::wgsl::parse_str(SWITCHES).expect("SWITCHES parses");
    let (chained, info) = chain(&parsed).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        hlsl::switches::count(&chained),
        1,
        "the chained module keeps switches other than the one a break leaves"
    );
    let h = validation::gpu::GpuHarness::new().unwrap_or_else(|e| panic!("{e}"));
    for setting in [FastMath::Off, FastMath::On] {
        let got = dispatch_module(&h, &chained, &info, setting);
        for (i, g) in got.iter().enumerate() {
            let s = i32::try_from(i).expect("in range") - 8;
            let w = switches_word(s);
            assert_eq!(
                *g, w,
                "setting {setting:?}, selector {s}: the chained module writes {g:#x}, the switch {w:#x}"
            );
        }
    }
}

#[test]
fn compute_entry_switches_chained_dispatch() {
    check_switches_dispatch(hlsl::switches::chain_with_groups);
}

validation::negative_control!(
    compute_entry_switches_chained_dispatch,
    "each case its own group, a fall-through case testing its value for its own empty body",
    expected = "the chained module writes",
    check_switches_dispatch(|m| hlsl::switches::chain_with(m, false))
);

/// Square roots, `tanh` and a division of f32 scalars and vectors, in a function and an entry point.
const DX12_STRICT: &str = r"
@group(0) @binding(0) var<storage, read_write> out: array<f32>;
fn link(z: f32) -> f32 { return 5.0 * tanh(z); }
@compute @workgroup_size(1)
fn dx12_strict(@builtin(global_invocation_id) id: vec3<u32>) {
    let a = f32(id.x) + 0.5;
    let t2 = tanh(vec2<f32>(a, -a));
    let t3 = tanh(vec3<f32>(a, 0.25, -2.0));
    let t4 = tanh(vec4<f32>(a, 0.25, -2.0, 9.0));
    out[id.x] = link(a) + t2.y + t3.z + t4.w + sqrt(a) + sqrt(vec2<f32>(a, 2.0)).y + a / 3.0;
}
";

/// The f32 `tanh` calls in [`DX12_STRICT`]: `link`'s and the three vectors.
const FLOAT_TANHS: usize = 4;

/// The DX12 path's rewrite, or a control's.
type Dx12Rewrite = fn(&str) -> Result<division::Strict, ComputeError>;

/// Criterion, written before the run: DX12's rewrite of [`DX12_STRICT`] leaves no f32 square root or `tanh` outside the
/// helpers, counts its two roots and four `tanh`, and leaves its one division as it is; the HLSL the DX12 path writes
/// for it calls both helpers and declares no division helper.
fn check_dx12_rewrite(rewrite: Dx12Rewrite) {
    let original = naga::front::wgsl::parse_str(DX12_STRICT).expect("the probe parses");
    assert_eq!(
        (
            division::float_ops_left(&original),
            division::tanh_left(&original)
        ),
        ((1, 2), FLOAT_TANHS),
        "the probe's divisions, roots and tanh are not the ones counted"
    );
    let strict = rewrite(DX12_STRICT).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        (
            division::float_ops_left(&strict.module),
            division::tanh_left(&strict.module)
        ),
        ((1, 0), 0),
        "f32 square roots or tanh remain outside the helpers, or the division was replaced"
    );
    assert_eq!(
        (strict.divisions, strict.roots, strict.tanhs),
        (0, 2, FLOAT_TANHS),
        "the rewrite counted the wrong number"
    );
}

/// The probe's DX12 HLSL calls the tanh and square-root helpers and no division helper: the rewrite reaches the text
/// DXC compiles.
fn check_dx12_hlsl(translate: Translate) {
    let (hlsl, _) = translate(DX12_STRICT, "dx12_strict").unwrap_or_else(|e| panic!("{e}"));
    for (call, wanted) in [
        ("principia_tanh(", true),
        ("principia_sqrt(", true),
        ("principia_div(", false),
    ] {
        assert_eq!(
            hlsl.contains(call),
            wanted,
            "the DX12 path's HLSL {} `{call}`",
            if wanted { "never calls" } else { "calls" }
        );
    }
}

#[test]
fn compute_entry_dx12_rewrite() {
    check_dx12_rewrite(|wgsl| division::strict_with(wgsl, division::DX12, &tanh::helpers()));
}

validation::negative_control!(
    compute_entry_dx12_rewrite,
    "a DX12 rewrite that replaces the roots and leaves tanh",
    expected = "f32 square roots or tanh remain outside the helpers",
    check_dx12_rewrite(|wgsl| {
        let roots_only = division::Replaced {
            tanh: false,
            ..division::DX12
        };
        division::strict_with(wgsl, roots_only, &tanh::helpers())
    })
);

#[test]
fn compute_entry_dx12_hlsl_calls_the_helpers() {
    check_dx12_hlsl(hlsl::dx12_hlsl);
}

validation::negative_control!(
    compute_entry_dx12_hlsl_calls_the_helpers,
    "HLSL translated from a module whose tanh were left",
    expected = "never calls `principia_tanh(`",
    check_dx12_hlsl(|wgsl, entry| {
        let roots_only = division::Replaced {
            tanh: false,
            ..division::DX12
        };
        hlsl::dx12_hlsl_replacing(wgsl, entry, roots_only)
    })
);

/// The tanh helper's WGSL, renamed out of the reserved prefix so the strict paths take it as a module's own code, with
/// an entry that writes, for each `xs[i]`, the helper's result and the `exp` its large branch takes, `exp(2·min(|x|, 10))`.
fn tanh_probe(helpers: &str) -> String {
    format!(
        "{}{}",
        helpers.replace(tanh::PREFIX, "probe_tanh"),
        r"
@group(0) @binding(0) var<storage, read> xs: array<u32>;
@group(0) @binding(1) var<storage, read_write> out: array<u32>;
@compute @workgroup_size(64)
fn tanh_probe(@builtin(global_invocation_id) gid: vec3<u32>) {
    let i = gid.x;
    if (i < arrayLength(&xs)) {
        let x = bitcast<f32>(xs[i]);
        out[2u * i] = bitcast<u32>(probe_tanh(x));
        out[2u * i + 1u] = bitcast<u32>(exp(2.0 * min(abs(x), 10.0)));
    }
}
"
    )
}

/// `got`'s distance from `want`, in units of the f32 spacing in `want`'s binade. Don't take the spacing above
/// `want as f32` alone: a `want` just under a power of two rounds up to it, and the spacing above is twice its own.
fn ulps(got: f32, want: f64) -> f64 {
    let at = (want.abs() as f32).max(f32::MIN_POSITIVE);
    let spacing = f64::from(if f64::from(at) > want.abs() {
        at - f32::from_bits(at.to_bits() - 1)
    } else {
        f32::from_bits(at.to_bits() + 1) - at
    });
    (f64::from(got) - want).abs() / spacing
}

/// The probe's arguments: every 256th f32 of `[2^-20, 10]`, 4096 log-spaced ones down to 1e-30, the switch and its
/// neighbours, each also negated; and ±0, ±∞, NaN and ±1e30.
fn tanh_inputs() -> Vec<f32> {
    let mut xs: Vec<f32> = (2f32.powi(-20).to_bits()..=10f32.to_bits())
        .step_by(256)
        .map(f32::from_bits)
        .collect();
    xs.extend((0..4096).map(|k| 10f32.powf(-30.0 + 29.0 * k as f32 / 4096.0)));
    let switch = 0.625f32.to_bits();
    xs.extend((switch - 2..=switch + 2).map(f32::from_bits));
    let negated: Vec<f32> = xs.iter().map(|x| -x).collect();
    xs.extend(negated);
    xs.extend([
        0.0,
        -0.0,
        f32::INFINITY,
        f32::NEG_INFINITY,
        f32::NAN,
        1e30,
        -1e30,
    ]);
    xs
}

/// Criterion, written before the run (the helper's bound, `tanh.rs`): through the compute entry point with the setting
/// off on the run's GPU, the helper's `tanh` of every finite input is within `1.35 + 0.7·u` ulp of the f64 `tanh`,
/// where `u` is the largest ulp error of the GPU's own `exp` at the arguments the helper's large branch takes, measured
/// in the same dispatch; ±0 and ±∞ give ±0 and ±1 exactly and NaN gives NaN.
fn check_tanh_on_gpu(helpers: &str) {
    use wgpu::util::DeviceExt;
    let h = validation::gpu::GpuHarness::new().unwrap_or_else(|e| panic!("{e}"));
    let device = h.device();
    let probe = tanh_probe(helpers);
    let shader = ComputeShader {
        label: "tanh probe",
        wgsl: &probe,
        entry: "tanh_probe",
    };
    let kernel = pipeline(device, &shader, FastMath::Off).unwrap_or_else(|e| panic!("{e}"));
    let inputs = tanh_inputs();
    let words = |w: &[u32]| {
        device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: None,
            contents: &w.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>(),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        })
    };
    let xs = words(&inputs.iter().map(|a| a.to_bits()).collect::<Vec<_>>());
    let out = words(&vec![0; 2 * inputs.len()]);
    let bindings = kernel
        .bind(device, &[&[&xs, &out]])
        .unwrap_or_else(|e| panic!("{e}"));
    let got = dispatch_groups(
        &h,
        &kernel,
        &bindings,
        &out,
        (inputs.len() as u32).div_ceil(64),
    );
    let backend = h.adapter_info().backend;
    let mut exp_worst = 0f64;
    for (&x, pair) in inputs.iter().zip(got.chunks(2)) {
        let a = x.abs().min(10.0);
        if x.is_finite() && a >= 0.625 {
            let arg = f64::from(2.0 * a);
            exp_worst = exp_worst.max(ulps(f32::from_bits(pair[1]), libm::exp(arg)));
        }
    }
    let bound = 1.35 + 0.7 * exp_worst;
    let mut worst = (0f64, 0f32);
    let mut wrong = Vec::new();
    for (&x, pair) in inputs.iter().zip(got.chunks(2)) {
        let t = f32::from_bits(pair[0]);
        if x.is_nan() {
            if !t.is_nan() {
                wrong.push((x, t));
            }
        } else if x == 0.0 || x.is_infinite() {
            let want = if x == 0.0 { x } else { x.signum() };
            if t.to_bits() != want.to_bits() {
                wrong.push((x, t));
            }
        } else {
            let e = ulps(t, libm::tanh(f64::from(x)));
            if e > worst.0 {
                worst = (e, x);
            }
            if e > bound {
                wrong.push((x, t));
            }
        }
    }
    eprintln!(
        "{backend:?}: the tanh helper's worst error {:.2} ulp at {:e}; the GPU's exp {exp_worst:.2} ulp at its large \
         branch's arguments, so the bound {bound:.2} ulp",
        worst.0, worst.1
    );
    assert!(
        wrong.is_empty(),
        "{backend:?}: {} of {} tanh off the helper's bound of {bound:.2} ulp or its special values (first: {:?})",
        wrong.len(),
        inputs.len(),
        &wrong[..wrong.len().min(4)]
    );
}

#[test]
fn compute_entry_tanh_helper_on_gpu() {
    check_tanh_on_gpu(&tanh::helpers());
}

validation::negative_control!(
    compute_entry_tanh_helper_on_gpu,
    "the helper with its series switched off, the exp form taken down to zero",
    expected = "tanh off the helper's bound",
    check_tanh_on_gpu(&tanh::helpers_switching_at("0.0"))
);
