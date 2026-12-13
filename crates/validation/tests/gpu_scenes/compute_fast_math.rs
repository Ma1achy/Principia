//! The compute fast-math switch, measured through the entry point on the run's GPU: with the setting off, `(x + 0.5) /
//! 255.0` for every x in 0..256 and a fuzzed set of f32 divisions match the CPU's correctly rounded f32 division bit
//! for bit, and a fuzzed set of square roots the CPU's correctly rounded root (the jobs that measure it: Metal,
//! lavapipe and DX12; reported on any other driver); on Metal with the setting on, at least one input differs; the
//! session header records the setting asked for and each stage's mode as compiled. The expectations per backend are
//! written here, not read from the entry point's own table. The probe kernels are written here, not taken from the
//! harness. Each test registers its negative control.
//!
//! The probe is stateless (pitfalls §10): it certifies single divisions and roots given identical inputs, not a
//! trajectory.

#[path = "../support/harness_checks.rs"]
mod harness_checks;
#[path = "../support/printout_checks.rs"]
mod printout_checks;

use engine::contract::fast_math::{CompiledModes, FastMath, StageMode};
use engine::telemetry::session;
use serde_json::Map;
use validation::gpu::GpuHarness;
use validation::negative_control;

/// `(x + 0.5) / 255.0` for each word x, the arithmetic whose fast-math form differs, its bits written out.
const QA_HALFWAY: &str = r"
@group(0) @binding(0) var<storage, read> xs: array<u32>;
@group(0) @binding(1) var<storage, read_write> out: array<u32>;
@compute @workgroup_size(64)
fn qa_halfway(@builtin(global_invocation_id) gid: vec3<u32>) {
    let i = gid.x;
    if (i < arrayLength(&xs)) {
        let v = (f32(xs[i]) + 0.5) / 255.0;
        out[i] = bitcast<u32>(v);
    }
}
";

/// `n / d` for the bits of each pair of words.
const QA_DIVIDE: &str = r"
@group(0) @binding(0) var<storage, read> ns: array<u32>;
@group(0) @binding(1) var<storage, read> ds: array<u32>;
@group(0) @binding(2) var<storage, read_write> out: array<u32>;
@compute @workgroup_size(64)
fn qa_divide(@builtin(global_invocation_id) gid: vec3<u32>) {
    let i = gid.x;
    if (i < arrayLength(&ns)) {
        out[i] = bitcast<u32>(bitcast<f32>(ns[i]) / bitcast<f32>(ds[i]));
    }
}
";

/// A reference division: the CPU's correctly rounded one, or a control's stand-in.
type Reference = fn(f32, f32) -> f32;

fn correctly_rounded(n: f32, d: f32) -> f32 {
    n / d
}

/// Multiplication by the divisor's f32 reciprocal: the fast-math arithmetic, one ulp off on 94 of the 256
/// halfway columns.
fn reciprocal(n: f32, d: f32) -> f32 {
    n * (1.0 / d)
}

fn harness() -> GpuHarness {
    let h = GpuHarness::new().unwrap_or_else(|e| panic!("{e}"));
    eprintln!("{}", h.adapter_info());
    h
}

fn backend(h: &GpuHarness) -> wgpu::Backend {
    h.adapter_info().backend
}

/// The halfway inputs, x in 0..256.
fn halfway_inputs() -> Vec<u32> {
    (0..256).collect()
}

/// The indices at which `got` differs, bit for bit, from `reference` on the halfway inputs.
fn halfway_mismatches(got: &[u32], reference: Reference) -> Vec<u32> {
    assert_eq!(
        got.len(),
        256,
        "the halfway probe read back {} words",
        got.len()
    );
    (0..256u32)
        .filter(|&x| got[x as usize] != reference(x as f32 + 0.5, 255.0).to_bits())
        .collect()
}

/// A fuzzed set of f32 divisions, as the bits of dividends and divisors. Two parts:
/// - every quotient `(k + 0.5) / d` and `k / d` for k in 0..512 and odd d in 1..=255: small-integer divisions, the shape
///   fast-math form gets wrong, whose quotients' rounding a reciprocal multiply gets wrong on many columns;
/// - 2^15 pairs of normal operands of either sign, random significands, exponents within 2^±50 (xorshift64*, a fixed
///   seed), so every quotient is a normal f32 and subnormal handling stays out of the comparison;
/// - 2^12 divisors, each with the dividends that put the quotient within two floats of a power of two and within two
///   floats of the midpoint between two floats: where a correction that rounds the wrong way shows.
fn fuzzed() -> (Vec<u32>, Vec<u32>) {
    let mut ns = Vec::new();
    let mut ds = Vec::new();
    for k in 0..512u32 {
        for d in (1..=255u32).step_by(2) {
            for n in [k as f32 + 0.5, k as f32] {
                ns.push(n.to_bits());
                ds.push((d as f32).to_bits());
            }
        }
    }
    let mut s = 0x0A44_D1F1_DE5E_ED01_u64;
    let mut next = move || {
        s ^= s >> 12;
        s ^= s << 25;
        s ^= s >> 27;
        s.wrapping_mul(0x2545_F491_4F6C_DD1D)
    };
    let mut operand = move || {
        let r = next();
        let sign = ((r >> 63) as u32) << 31;
        let exp = (127 - 50 + ((r >> 40) % 101) as u32) << 23;
        sign | exp | (r as u32 & 0x007F_FFFF)
    };
    for _ in 0..(1 << 15) {
        ns.push(operand());
        ds.push(operand());
    }
    for _ in 0..(1 << 12) {
        let d = f32::from_bits(operand() & 0x7fff_ffff);
        let q = f32::from_bits(0x3f80_0000 | (operand() & 0x007f_ffff));
        let midpoint = (f64::from(q) + f64::from(f32::from_bits(q.to_bits() + 1))) / 2.0;
        for target in [
            f64::from(d) * 2.0,
            f64::from(d) * 0.5,
            midpoint * f64::from(d),
        ] {
            for step in -2..=2i32 {
                ns.push(
                    f32::from_bits((target as f32).to_bits().wrapping_add_signed(step)).to_bits(),
                );
                ds.push(d.to_bits());
            }
        }
    }
    (ns, ds)
}

/// The indices at which `got` differs, bit for bit, from `reference` on the fuzzed divisions.
fn fuzzed_mismatches(ns: &[u32], ds: &[u32], got: &[u32], reference: Reference) -> Vec<usize> {
    assert_eq!(
        got.len(),
        ns.len(),
        "the fuzzed probe read back {} words",
        got.len()
    );
    (0..ns.len())
        .filter(|&i| got[i] != reference(f32::from_bits(ns[i]), f32::from_bits(ds[i])).to_bits())
        .collect()
}

/// The halfway probe under `setting`: the compute stage's mode as compiled, and the mismatches against `reference`.
fn halfway(h: &GpuHarness, setting: FastMath, reference: Reference) -> (StageMode, Vec<u32>) {
    let xs = halfway_inputs();
    let prepared = h.prepare_with(QA_HALFWAY, "qa_halfway", &[&xs], setting);
    let mode = prepared.mode();
    (mode, halfway_mismatches(&prepared.run(), reference))
}

// ------------------------------------------------------------------------------------------------------------------
// With the setting off, the probe divides as the CPU does, on every backend
// ------------------------------------------------------------------------------------------------------------------

/// With the setting off, all 256 halfway quotients are the CPU's correctly rounded ones, bit for bit.
fn check_off_halfway(h: &GpuHarness, reference: Reference) {
    let (_, bad) = halfway(h, FastMath::Off, reference);
    eprintln!(
        "qa compute_fast_math: {:?}, setting off: {} of 256 (x + 0.5) / 255.0 differ from the CPU's",
        h.adapter_info().backend,
        bad.len()
    );
    assert!(
        bad.is_empty(),
        "with compute fast-math off, {} of 256 halfway quotients differ from the CPU's correctly rounded division \
         (x = {bad:?})",
        bad.len()
    );
}

#[test]
fn compute_fast_math_off_halfway_exact() {
    check_off_halfway(&harness(), correctly_rounded);
}

negative_control!(
    compute_fast_math_off_halfway_exact,
    "the halfway quotients compared with multiplication by f32(1/255), which differs on 94 columns",
    expected = "with compute fast-math off,",
    check_off_halfway(&harness(), reciprocal)
);

/// With the setting off, every fuzzed division is the CPU's correctly rounded one, bit for bit.
fn check_off_fuzzed(h: &GpuHarness, reference: Reference) {
    let (ns, ds) = fuzzed();
    let got = h.run_wgsl_with(QA_DIVIDE, "qa_divide", &[&ns, &ds], FastMath::Off);
    let bad = fuzzed_mismatches(&ns, &ds, &got, reference);
    eprintln!(
        "qa compute_fast_math: {:?}, setting off: {} of {} fuzzed divisions differ from the CPU's",
        h.adapter_info().backend,
        bad.len(),
        ns.len()
    );
    let first: Vec<_> = bad
        .iter()
        .take(8)
        .map(|&i| {
            (
                f32::from_bits(ns[i]),
                f32::from_bits(ds[i]),
                f32::from_bits(got[i]),
            )
        })
        .collect();
    assert!(
        bad.is_empty(),
        "with compute fast-math off, {} of {} fuzzed divisions differ from the CPU's correctly rounded division \
         (first: {first:?})",
        bad.len(),
        ns.len()
    );
}

#[test]
fn compute_fast_math_off_fuzzed_exact() {
    check_off_fuzzed(&harness(), correctly_rounded);
}

negative_control!(
    compute_fast_math_off_fuzzed_exact,
    "the fuzzed divisions compared with multiplication by the divisor's f32 reciprocal",
    expected = "with compute fast-math off,",
    check_off_fuzzed(&harness(), reciprocal)
);

/// The fuzzed set's own shape: its size, every operand and every CPU quotient a normal f32 (or zero for k = 0), and the
/// reciprocal multiply differing from correct rounding on some of it, so the set can tell the two apart.
fn check_fuzzed_set(ns: &[u32], ds: &[u32]) {
    assert_eq!(
        (ns.len(), ds.len()),
        (
            512 * 128 * 2 + (1 << 15) + 15 * (1 << 12),
            512 * 128 * 2 + (1 << 15) + 15 * (1 << 12)
        ),
        "the fuzzed set is not the stated size"
    );
    for (&n, &d) in ns.iter().zip(ds) {
        let q = f32::from_bits(n) / f32::from_bits(d);
        assert!(
            f32::from_bits(d).is_normal() && (q.is_normal() || q == 0.0),
            "the fuzzed set holds a division outside the normal range: {} / {}",
            f32::from_bits(n),
            f32::from_bits(d)
        );
    }
    let separating = ns
        .iter()
        .zip(ds)
        .filter(|(&n, &d)| {
            let (n, d) = (f32::from_bits(n), f32::from_bits(d));
            (n / d).to_bits() != reciprocal(n, d).to_bits()
        })
        .count();
    assert!(
        separating > 0,
        "the fuzzed set does not tell a reciprocal multiply from correct rounding"
    );
}

#[test]
fn compute_fast_math_fuzzed_set_shape() {
    let (ns, ds) = fuzzed();
    check_fuzzed_set(&ns, &ds);
}

negative_control!(
    compute_fast_math_fuzzed_set_shape,
    "a set with a subnormal divisor",
    expected = "the fuzzed set holds a division outside the normal range",
    {
        let (ns, mut ds) = fuzzed();
        ds[7] = 1;
        check_fuzzed_set(&ns, &ds);
    }
);

/// `sqrt(x)` for the bits of each word.
const QA_SQRT: &str = r"
@group(0) @binding(0) var<storage, read> xs: array<u32>;
@group(0) @binding(1) var<storage, read_write> out: array<u32>;
@compute @workgroup_size(64)
fn qa_sqrt(@builtin(global_invocation_id) gid: vec3<u32>) {
    let i = gid.x;
    if (i < arrayLength(&xs)) {
        out[i] = bitcast<u32>(sqrt(bitcast<f32>(xs[i])));
    }
}
";

/// A reference square root: the CPU's correctly rounded one, or a control's stand-in.
type Root = fn(f32) -> f32;

fn correctly_rounded_root(x: f32) -> f32 {
    x.sqrt()
}

/// `x · (1/√x)`: a fast-math form of the root, off correct rounding on part of the set.
#[cfg(feature = "controls")]
fn reciprocal_root(x: f32) -> f32 {
    x * (1.0 / x.sqrt())
}

/// A fuzzed set of f32 square roots, as bits: 2^16 positive normal operands, random significands, exponents within
/// 2^±50 (xorshift64*, a fixed seed); and, for 2^12 roots `r`, the operands within two floats of `m²`, `m` the midpoint
/// between `r` and the next float, where a root that rounds the wrong way shows.
fn fuzzed_roots() -> Vec<u32> {
    let mut s = 0x5EED_0F5C_A1E5_u64;
    let mut next = move || {
        s ^= s >> 12;
        s ^= s << 25;
        s ^= s >> 27;
        s.wrapping_mul(0x2545_F491_4F6C_DD1D)
    };
    let mut operand = move || {
        let r = next();
        let exp = (127 - 50 + ((r >> 40) % 101) as u32) << 23;
        exp | (r as u32 & 0x007F_FFFF)
    };
    let mut xs: Vec<u32> = (0..(1 << 16)).map(|_| operand()).collect();
    for _ in 0..(1 << 12) {
        let r = f32::from_bits(operand());
        let m = (f64::from(r) + f64::from(f32::from_bits(r.to_bits() + 1))) / 2.0;
        let target = ((m * m) as f32).to_bits();
        xs.extend((-2..=2i32).map(|step| target.wrapping_add_signed(step)));
    }
    xs
}

/// With the setting off, every fuzzed square root is the CPU's correctly rounded one, bit for bit.
fn check_off_roots(h: &GpuHarness, reference: Root) {
    let xs = fuzzed_roots();
    let got = h.run_wgsl_with(QA_SQRT, "qa_sqrt", &[&xs], FastMath::Off);
    let bad: Vec<usize> = (0..xs.len())
        .filter(|&i| got[i] != reference(f32::from_bits(xs[i])).to_bits())
        .collect();
    eprintln!(
        "qa compute_fast_math: {:?}, setting off: {} of {} fuzzed square roots differ from the CPU's",
        h.adapter_info().backend,
        bad.len(),
        xs.len()
    );
    let first: Vec<_> = bad
        .iter()
        .take(8)
        .map(|&i| (f32::from_bits(xs[i]), f32::from_bits(got[i])))
        .collect();
    assert!(
        bad.is_empty(),
        "with compute fast-math off, {} of {} fuzzed square roots differ from the CPU's correctly rounded root \
         (first: {first:?})",
        bad.len(),
        xs.len()
    );
}

#[test]
fn compute_fast_math_off_sqrt_exact() {
    check_off_roots(&harness(), correctly_rounded_root);
}

negative_control!(
    compute_fast_math_off_sqrt_exact,
    "the fuzzed roots compared with x times the reciprocal of the root",
    expected = "with compute fast-math off,",
    check_off_roots(&harness(), reciprocal_root)
);

// ------------------------------------------------------------------------------------------------------------------
// The switch acts on Metal; on DX12, on is the relaxed compile; on Vulkan, on compiles as off
// ------------------------------------------------------------------------------------------------------------------

/// Under `setting`, the compute stage compiles as `mode` and the halfway probe differs from the CPU's correctly rounded
/// division on at least one input when `differs` is `Some(true)`, on none when `Some(false)`; `None` leaves it
/// unasserted and reported (DX12 with the setting on: the compile permits fast-math, and whether the driver then
/// uses it is not the setting's to promise).
fn check_acts(h: &GpuHarness, setting: FastMath, mode: StageMode, differs: Option<bool>) {
    let (got, bad) = halfway(h, setting, correctly_rounded);
    eprintln!(
        "qa compute_fast_math: {:?}, setting {setting:?}, compute compiled {got:?}: {} of 256 halfway quotients \
         differ from the CPU's",
        h.adapter_info().backend,
        bad.len()
    );
    assert_eq!(
        got, mode,
        "the switch does not act as stated: setting {setting:?} compiled {got:?}"
    );
    if let Some(differs) = differs {
        assert_eq!(
            !bad.is_empty(),
            differs,
            "the switch does not act as stated: setting {setting:?} compiled {got:?} with {} of 256 differing",
            bad.len()
        );
    }
}

/// What each setting compiles to on this backend: on Metal, off is fast-math off and on is fast-math on, which differs
/// from correct rounding; on DX12, off is IEEE-strict and matches it, and on is the relaxed compile, reported; on
/// Vulkan, off is the rewrite with correctly rounded divisions and matches it, and on is the driver's own division,
/// whose difference from correct rounding is the driver's: reported.
fn check_switch_per_backend(h: &GpuHarness, flip: bool) {
    let backend = backend(h);
    for setting in [FastMath::Off, FastMath::On] {
        let on = (setting == FastMath::On) != flip;
        let mode = if on { StageMode::On } else { StageMode::Off };
        let differs = match (backend, setting) {
            (wgpu::Backend::Dx12 | wgpu::Backend::Vulkan, FastMath::On) => None,
            _ => Some(on),
        };
        check_acts(h, setting, mode, differs);
    }
}

#[test]
fn compute_fast_math_switch_per_backend() {
    check_switch_per_backend(&harness(), false);
}

negative_control!(
    compute_fast_math_switch_per_backend,
    "each setting required to compile to, and divide as, the other mode",
    expected = "the switch does not act as stated",
    check_switch_per_backend(&harness(), true)
);

/// The default setting is off, and the harness's default dispatch divides exactly as setting off does: on Metal, where
/// on differs, it would show ("off by default").
fn check_default(h: &GpuHarness, default: FastMath) {
    assert_eq!(
        default,
        FastMath::Off,
        "the compute fast-math default is not off"
    );
    let xs = halfway_inputs();
    let by_default = h.run_wgsl(QA_HALFWAY, "qa_halfway", &[&xs]);
    let off = h.run_wgsl_with(QA_HALFWAY, "qa_halfway", &[&xs], FastMath::Off);
    assert_eq!(
        by_default, off,
        "the compute fast-math default is not off: the default dispatch divides otherwise"
    );
    assert!(
        halfway_mismatches(&by_default, correctly_rounded).is_empty(),
        "the compute fast-math default is not off: the default dispatch is not correctly rounded"
    );
}

#[test]
fn compute_fast_math_default_off() {
    check_default(&harness(), FastMath::default());
}

negative_control!(
    compute_fast_math_default_off,
    "the setting on taken as the default",
    expected = "the compute fast-math default is not off",
    check_default(&harness(), FastMath::On)
);

// ------------------------------------------------------------------------------------------------------------------
// At the seam with the entry point: the header records what was compiled, and the probe shows it
// ------------------------------------------------------------------------------------------------------------------

/// The modes stated for this backend: on Metal, DX12 and Vulkan, compute as the setting asks and the display stages
/// on, wgpu's default compile (on Vulkan, the driver's own division).
fn stated(backend: wgpu::Backend, setting: FastMath) -> CompiledModes {
    if matches!(
        backend,
        wgpu::Backend::Metal | wgpu::Backend::Dx12 | wgpu::Backend::Vulkan
    ) {
        CompiledModes {
            compute: if setting == FastMath::On {
                StageMode::On
            } else {
                StageMode::Off
            },
            vertex: StageMode::On,
            fragment: StageMode::On,
        }
    } else {
        CompiledModes {
            compute: StageMode::Off,
            vertex: StageMode::Off,
            fragment: StageMode::Off,
        }
    }
}

/// For each setting, the header written for the harness's own adapter records the setting asked for; its compute mode
/// is the dispatch's, and the dispatch reads on exactly when the probe differs from correct rounding (DX12 with the
/// setting on excepted: reported, not asserted). The stages recorded are the stated modes for a driver on the measured
/// list, and every stage unknown with `driver_unverified` for any other. `adapter` is the session adapter the header is
/// written for.
fn check_header_is_the_dispatch(h: &GpuHarness, adapter: Option<&session::Adapter>) {
    let host = session::Host {
        cpu: "qa".to_owned(),
        cpu_cores_available: 1,
        cpu_cores_total: None,
        ram_bytes: Some(1 << 30),
    };
    let backend = backend(h);
    let measured = validation::gpu::header_api(backend)
        .is_some_and(|api| engine::compute::driver_measured(api, &h.adapter_info().name));
    for setting in [FastMath::Off, FastMath::On] {
        let header = session::header_with_fast_math(
            adapter,
            &host,
            session::build("qa", "dev", ""),
            Map::new(),
            setting,
        )
        .expect("no header");
        let (mode, bad) = halfway(h, setting, correctly_rounded);
        let stated = stated(backend, setting);
        let want = if measured {
            stated
        } else {
            CompiledModes {
                compute: StageMode::Unknown,
                vertex: StageMode::Unknown,
                fragment: StageMode::Unknown,
            }
        };
        assert_eq!(
            (
                header.fast_math.setting,
                header.fast_math.compiled,
                header.fast_math.driver_unverified
            ),
            (setting, Some(want), !measured),
            "the header does not record the dispatch as compiled"
        );
        assert_eq!(
            mode, stated.compute,
            "the header does not record the dispatch as compiled: the probe ran {mode:?}"
        );
        if !(matches!(backend, wgpu::Backend::Dx12 | wgpu::Backend::Vulkan)
            && setting == FastMath::On)
        {
            assert_eq!(
                mode == StageMode::On,
                !bad.is_empty(),
                "the header does not record the dispatch as compiled: the probe ran {mode:?} with {} of 256 differing",
                bad.len()
            );
        }
    }
}

#[test]
fn compute_fast_math_header_is_the_dispatch() {
    let h = harness();
    let adapter = h.session_adapter().expect("no session adapter").clone();
    check_header_is_the_dispatch(&h, Some(&adapter));
}

negative_control!(
    compute_fast_math_header_is_the_dispatch,
    "the header written as if no GPU were opened, so it records nothing compiled",
    expected = "the header does not record the dispatch as compiled",
    check_header_is_the_dispatch(&harness(), None)
);

/// The harness opens the backend `PRIN_GPU_BACKEND` selects, defaults by platform when unset, and says which it ran on.
mod gpu_backend_default {
    use std::process::Command;
    use validation::gpu::{backend_choice, backend_from, GpuHarness, BACKEND_VAR};
    use validation::spawn::Spawn;

    /// The platform default, from the spec (not from the implementation): metal on macOS, vulkan elsewhere.
    fn ruling_default() -> (&'static str, wgpu::Backends) {
        if cfg!(target_os = "macos") {
            ("metal", wgpu::Backends::METAL)
        } else {
            ("vulkan", wgpu::Backends::VULKAN)
        }
    }

    /// The backend that is not this platform's default.
    fn ruling_other() -> (&'static str, wgpu::Backends) {
        if cfg!(target_os = "macos") {
            ("vulkan", wgpu::Backends::VULKAN)
        } else {
            ("metal", wgpu::Backends::METAL)
        }
    }

    /// The selection for `value` is `want`, and its log line names `name` and not the other backend.
    fn check_selects(value: Option<&str>, want: wgpu::Backends, name: &str) {
        let (backends, log) =
            backend_choice(value).unwrap_or_else(|e| panic!("{BACKEND_VAR}={value:?}: {e}"));
        assert_eq!(
            backends, want,
            "{BACKEND_VAR}={value:?} selected {backends:?}"
        );
        assert_eq!(
            backend_from(value),
            Ok(want),
            "backend_from and backend_choice disagree for {value:?}"
        );
        let other = if name == "metal" { "vulkan" } else { "metal" };
        assert!(
            log.contains(name) && !log.contains(other),
            "{BACKEND_VAR}={value:?}: the log does not say it chose {name}: {log:?}"
        );
    }

    /// Unset selects the platform's backend and logs it; an explicit value overrides the default, including the backend
    /// that is not the platform's.
    #[test]
    fn unset_defaults_by_platform_and_explicit_overrides() {
        let (name, want) = ruling_default();
        check_selects(None, want, name);
        let (other_name, other) = ruling_other();
        check_selects(Some(other_name), other, other_name);
        check_selects(Some(name), want, name);
    }

    validation::negative_control!(
        unset_defaults_by_platform_and_explicit_overrides,
        "an unset variable claimed to select the other platform's backend must fail",
        expected = "PRIN_GPU_BACKEND=None selected",
        {
            let (other_name, other) = ruling_other();
            check_selects(None, other, other_name)
        }
    );

    /// `value` is refused with an error that names the variable.
    fn check_refused(value: &str) {
        let err =
            backend_from(Some(value)).expect_err(&format!("{BACKEND_VAR}={value:?} was accepted"));
        assert!(
            err.to_string().contains(BACKEND_VAR),
            "{BACKEND_VAR}={value:?}: the error does not name the variable: {err}"
        );
        assert!(
            backend_choice(Some(value)).is_err(),
            "{BACKEND_VAR}={value:?}: backend_choice accepted it"
        );
    }

    /// `value` selects DX12, as `dx12` does in a build with validation's `dx12` feature.
    #[cfg(feature = "dx12")]
    fn check_selects_dx12(value: &str) {
        assert_eq!(
            backend_from(Some(value)).map_err(|e| e.to_string()),
            Ok(wgpu::Backends::DX12),
            "{BACKEND_VAR}={value:?} did not select DX12 with the dx12 feature"
        );
    }

    /// An unknown value is still an error naming the variable: a set-but-empty value is a value, not "unset",
    /// and near-misses of the two names are not silently taken as the platform default. `dx12` is one only in a build
    /// without validation's `dx12` feature; with it, it makes `dx12` select DX12. `dx13` is unknown in
    /// every build, so the unknown-value case keeps a witness whatever the features.
    #[test]
    fn unknown_value_is_still_an_error() {
        #[cfg(not(feature = "dx12"))]
        check_refused("dx12");
        #[cfg(feature = "dx12")]
        check_selects_dx12("dx12");
        for value in [
            "",
            " ",
            "dx13",
            "DX12",
            "gl",
            "METAL",
            "Vulkan",
            " metal",
            "vulkan ",
            "metal,vulkan",
            "default",
        ] {
            check_refused(value);
        }
    }

    validation::negative_control!(
        unknown_value_is_still_an_error,
        "a known backend name must not be refused",
        expected = "was accepted",
        check_refused(ruling_default().0)
    );

    #[cfg(all(feature = "controls", feature = "dx12"))]
    mod dx13_is_not_dx12 {
        use super::*;
        validation::negative_control!(
            unknown_value_is_still_an_error,
            "an unknown value must not pass as selecting DX12 with the dx12 feature",
            expected = "did not select DX12 with the dx12 feature",
            check_selects_dx12("dx13")
        );
    }

    /// The opened adapter's backend is the one `backend_choice` selected for `value`, and its log names it.
    fn check_opened(value: Option<&str>, opened: wgpu::Backend) {
        let (want, log) = backend_choice(value).unwrap_or_else(|e| panic!("{e}"));
        let (got, name) = match opened {
            wgpu::Backend::Metal => (wgpu::Backends::METAL, "metal"),
            wgpu::Backend::Vulkan => (wgpu::Backends::VULKAN, "vulkan"),
            #[cfg(feature = "dx12")]
            wgpu::Backend::Dx12 => (wgpu::Backends::DX12, "dx12"),
            other => panic!("the harness opened {other:?}"),
        };
        assert_eq!(
            got, want,
            "{BACKEND_VAR}={value:?}: opened {opened:?}, selected {want:?}"
        );
        assert!(
            log.contains(name),
            "the log {log:?} does not name the opened {name}"
        );
    }

    /// `GpuHarness::new()` opens the backend selected for this run's variable, set or unset. Its child path, which prints
    /// the backend it opened for `harness_logs_the_backend_it_ran_on`, is the `child_body` body `opened_backend`.
    #[test]
    fn harness_opens_the_selected_backend() {
        let value = std::env::var(BACKEND_VAR).ok();
        let h = GpuHarness::new().unwrap_or_else(|e| panic!("{e}"));
        let opened = h.adapter_info().backend;
        check_opened(value.as_deref(), opened);
    }

    validation::negative_control!(
        harness_opens_the_selected_backend,
        "an adapter on the other backend must not pass as the selected one",
        expected = "PRIN_GPU_BACKEND=None: opened",
        {
            let (name, _) = ruling_default();
            let other = if name == "metal" {
                wgpu::Backend::Vulkan
            } else {
                wgpu::Backend::Metal
            };
            check_opened(None, other)
        }
    );

    #[cfg(all(feature = "controls", feature = "dx12"))]
    mod dx12_opened_when_unset {
        use super::*;
        validation::negative_control!(
        harness_opens_the_selected_backend,
        "with the dx12 feature, a DX12 adapter opened while the variable is unset must not pass as the selected one",
        expected = "PRIN_GPU_BACKEND=None: opened Dx12",
        check_opened(None, wgpu::Backend::Dx12)
    );
    }

    /// Runs the `child_body` body `opened_backend` in a child with `PRIN_GPU_BACKEND` set to `value` (or removed); returns
    /// (stdout, stderr).
    fn run_child(value: Option<&str>) -> (String, String) {
        let (ok, out, err) = spawn_child(value);
        assert!(ok, "{BACKEND_VAR}={value:?}: child failed:\n{out}\n{err}");
        (out, err)
    }

    /// `run_child` without the success assertion: (success, stdout, stderr).
    fn spawn_child(value: Option<&str>) -> (bool, String, String) {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_child_body"));
        cmd.arg("opened_backend");
        match value {
            Some(v) => cmd.env(BACKEND_VAR, v),
            None => cmd.env_remove(BACKEND_VAR),
        };
        let o = cmd.timed_output().expect("child_body ran");
        let out = String::from_utf8_lossy(&o.stdout).into_owned();
        let err = String::from_utf8_lossy(&o.stderr).into_owned();
        (o.status.success(), out, err)
    }

    /// The child opened `shown` (wgpu's `Debug` name) and its stderr has a line naming `name` and not the other backend.
    fn check_logged(out: &str, err: &str, name: &str, shown: &str) {
        assert!(
            out.contains(&format!("QA_R206_OPENED backend={shown}")),
            "the harness did not open {shown}:\n{out}"
        );
        let other = if name == "metal" { "vulkan" } else { "metal" };
        assert!(
            err.lines()
                .any(|l| l.to_lowercase().contains(name) && !l.to_lowercase().contains(other)),
            "no stderr line says the run used {name}:\n{err}"
        );
    }

    /// "Log which backend was chosen, so a test run always says what it ran on": `GpuHarness::new()` writes a
    /// line naming the backend to stderr, whether the variable is unset (the platform default) or set explicitly.
    #[test]
    fn harness_logs_the_backend_it_ran_on() {
        let (name, _) = ruling_default();
        let shown = if name == "metal" { "Metal" } else { "Vulkan" };
        for value in [None, Some(name)] {
            let (out, err) = run_child(value);
            check_logged(&out, &err, name, shown);
        }
    }

    validation::negative_control!(
        harness_logs_the_backend_it_ran_on,
        "a run on the platform's backend must not pass as logging the other one",
        expected = "no stderr line says the run used",
        {
            let (name, _) = ruling_default();
            let (other, _) = ruling_other();
            let (out, err) = run_child(None);
            let shown = if name == "metal" { "Metal" } else { "Vulkan" };
            check_logged(&out, &err, other, shown)
        }
    );

    /// With `PRIN_GPU_BACKEND` set to `value`, the harness never opens the platform default's backend: it opens the
    /// named one, or fails for want of an adapter (a macOS host has no Vulkan driver unless one is installed).
    fn check_not_the_default(value: Option<&str>) {
        let (name, _) = ruling_default();
        let shown = if name == "metal" { "Metal" } else { "Vulkan" };
        let (_, out, err) = spawn_child(value);
        assert!(
        !out.contains(&format!("QA_R206_OPENED backend={shown}")),
        "{BACKEND_VAR}={value:?}: the harness opened the platform default {shown} instead:\n{out}\n{err}"
    );
    }

    /// "An explicit value still overrides", at the harness: setting the other platform's backend does not open
    /// this platform's default.
    #[test]
    fn harness_explicit_value_overrides_the_default() {
        check_not_the_default(Some(ruling_other().0));
    }

    validation::negative_control!(
        harness_explicit_value_overrides_the_default,
        "an unset variable opens the default, so it must fail the check",
        expected = "the harness opened the platform default",
        check_not_the_default(None)
    );
}

/// The GPU harness's readbacks and backend variable, and the shared property config's seed and case count.
mod gpu_harness_and_prop {
    use crate::compute_fast_math::harness_checks;
    use harness_checks::*;
    use validation::gpu::BACKEND_VAR;
    use validation::prop;

    /// A 2^16-word fixture independent of the implementation's: 0, all ones, every single-bit word, every
    /// single-bit-cleared word, then xorshift32 words. Every bit position is exercised alone in both states.
    fn qa_fixture() -> Vec<u32> {
        let mut v = vec![0u32, u32::MAX];
        v.extend((0..32).map(|b| 1u32 << b));
        v.extend((0..32).map(|b| !(1u32 << b)));
        let mut x = 0x1234_5678u32;
        while v.len() < 1 << 16 {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            v.push(x);
        }
        v
    }

    /// A WGSL identity dispatch round-trips 2^16 u32 words bit-exact.
    #[test]
    fn gpu_harness_identity_round_trips_2_16_words_bit_exact() {
        let h = harness();
        let input = qa_fixture();
        assert_eq!(input.len(), 1 << 16);
        let out = h.run_wgsl(IDENTITY, "identity", &[&input]);
        check_bit_exact(&input, &out, h.adapter_info());
        // Control: a dispatch that flips one low bit must be seen at that word.
        let bad = h.run_wgsl(IDENTITY, "flip_low_bit", &[&input]);
        assert_eq!(
            diff_at(&input, &bad),
            Some(12345),
            "control: a one-bit fork went unseen"
        );
    }

    /// The harness dispatches over the whole buffer, not only whole workgroups: lengths off the workgroup size.
    #[test]
    fn gpu_harness_round_trips_lengths_off_the_workgroup_size() {
        let h = harness();
        let fixture = qa_fixture();
        for len in [1usize, 63, 64, 65, 1000, (1 << 16) - 1] {
            let input: Vec<u32> = fixture.iter().rev().take(len).map(|w| w | 1).collect();
            let out = h.run_wgsl(IDENTITY, "identity", &[&input]);
            check_length(len, &input, &out);
            // Control: a kernel that leaves the last word unwritten must differ there (every input word is nonzero).
            let bad = h.run_wgsl(IDENTITY, "skip_last", &[&input]);
            assert_eq!(
                diff_at(&input, &bad),
                Some(len - 1),
                "control: unwritten tail unseen at length {len}"
            );
        }
    }

    /// Under the default setting (off) a signed zero keeps its sign through the compute stage: all 2^16 `log16` codes
    /// come back with the host's bits, so the two zeros (0x0000 and 0x8000) stay two. Criterion, written before the
    /// run: no code differs, bit for bit.
    #[test]
    fn gpu_harness_keeps_a_signed_zero() {
        let miss = first_signed_zero_miss(&harness(), "keep");
        assert_eq!(miss, None, "a signed zero lost its sign: (code, got, want)");
    }

    /// `run_wgsl(module, entry, inputs)` takes several storage buffers; input k is binding k, output the next.
    #[test]
    fn gpu_harness_binds_several_inputs_in_order() {
        let h = harness();
        let a = qa_fixture();
        let b: Vec<u32> = a.iter().map(|w| w.rotate_left(7) ^ 0xA5A5_A5A5).collect();
        let want: Vec<u32> = a.iter().zip(&b).map(|(x, y)| x.wrapping_sub(*y)).collect();
        let got = h.run_wgsl(SUB, "sub", &[&a, &b]);
        check_sub(&want, &got);
        // Control: the swapped order gives b - a, which must differ, so the check above can tell the order.
        let swapped = h.run_wgsl(SUB, "sub", &[&b, &a]);
        assert!(
            diff_at(&want, &swapped).is_some(),
            "control: swapping the inputs changed nothing"
        );
    }

    /// Pitfalls §9 / acceptance `gpu_harness_can_fire`: on words with bit 31 set, the i32 `extractBits` overload
    /// sign-extends and the u32 one does not, for every field width ending at bit 31 below 32; at width 32 the two agree
    /// (nothing to extend), and with bit 31 clear they agree at every width. The harness's reachable output includes the
    /// sign-extension failure.
    #[test]
    fn gpu_harness_sees_extractbits_sign_extension_at_every_width() {
        let h = harness();
        let base = qa_fixture();
        let widths: Vec<u32> = (0..base.len()).map(|i| 1 + (i as u32 % 32)).collect();
        let high: Vec<u32> = base.iter().map(|w| w | 0x8000_0000).collect();
        let s = h.run_wgsl(EXTRACT, "as_i32", &[&high, &widths]);
        let u = h.run_wgsl(EXTRACT, "as_u32", &[&high, &widths]);
        for i in 0..high.len() {
            let w = widths[i];
            let want_u = if w == 32 {
                high[i]
            } else {
                high[i] >> (32 - w)
            };
            let want_s = ((high[i] as i32) >> (32 - w)) as u32;
            assert_eq!(u[i], want_u, "u32 extractBits wrong at word {i} width {w}");
            assert_eq!(s[i], want_s, "i32 extractBits wrong at word {i} width {w}");
            if w < 32 {
                check_overloads_differ(s[i], u[i], w, i);
            } else {
                assert_eq!(
                    s[i], u[i],
                    "control: at width 32 there is nothing to extend (word {i})"
                );
            }
        }
        // Control: bit 31 clear, the overloads agree at every width.
        let low: Vec<u32> = base.iter().map(|w| w & 0x7FFF_FFFF).collect();
        let s = h.run_wgsl(EXTRACT, "as_i32", &[&low, &widths]);
        let u = h.run_wgsl(EXTRACT, "as_u32", &[&low, &widths]);
        assert_eq!(
            diff_at(&s, &u),
            None,
            "control: overloads differ with bit 31 clear"
        );
    }

    /// Whether `line` is the harness's refusal for want of a DX12 adapter: `QA_OPEN_ERR no <backends> adapter (...)`,
    /// the backends named being DX12, and the line naming the variable.
    #[cfg(feature = "dx12")]
    fn is_no_dx12_adapter(line: &str) -> bool {
        line.strip_prefix("QA_OPEN_ERR no ")
            .and_then(|rest| rest.split_once(" adapter"))
            .is_some_and(|(backends, _)| backends.contains("DX12"))
            && line.contains(BACKEND_VAR)
    }

    /// `GpuHarness::new()`'s line for `PRIN_GPU_BACKEND=dx12` in a build with validation's `dx12` feature: it
    /// opened DX12, or it failed naming the variable for want of a DX12 adapter (off Windows); never another backend.
    #[cfg(feature = "dx12")]
    fn check_dx12_opens_dx12_or_no_adapter(line: &str) {
        assert!(
        line == "QA_OPEN_OK backend=Dx12" || is_no_dx12_adapter(line),
        "{BACKEND_VAR}=dx12 with the dx12 feature opened another backend or failed otherwise: {line}"
    );
    }

    /// The closing control of `gpu_backend_env_governs_harness_new`: `line`, the harness's outcome for the backend
    /// this run was given (`current`, or the platform default), opened exactly that backend. With validation's
    /// `dx12` feature, `dx12` (the PC's DX12 run) may instead fail for want of a DX12 adapter.
    fn check_configured_backend_opens(current: &str, line: &str) {
        let want = match current {
            "metal" => "Metal",
            "vulkan" => "Vulkan",
            #[cfg(feature = "dx12")]
            "dx12" => return check_dx12_opens_dx12_or_no_adapter(line),
            other => panic!("unexpected {BACKEND_VAR}={other}"),
        };
        assert_eq!(
            line,
            format!("QA_OPEN_OK backend={want}"),
            "control: the configured backend did not open"
        );
    }

    /// `GpuHarness::new()` itself (not only the parser) fails naming
    /// `PRIN_GPU_BACKEND` when it is an unknown value (`dx13`), empty or a wrong-case name, and `dx12` in a build without
    /// validation's `dx12` feature; with the feature, `dx12` opens DX12 or fails for want of a DX12 adapter.
    /// Unset opens the platform's backend and logs that it was the default; `metal` and `vulkan`
    /// select that backend and never another.
    #[test]
    fn gpu_backend_env_governs_harness_new() {
        #[cfg(feature = "dx12")]
        check_dx12_opens_dx12_or_no_adapter(&open_with(Some("dx12")));
        #[cfg(not(feature = "dx12"))]
        let refused = [
            Some("dx12"),
            Some("dx13"),
            Some(""),
            Some("Metal"),
            Some("gl"),
        ];
        #[cfg(feature = "dx12")]
        let refused = [Some("dx13"), Some(""), Some("Metal"), Some("gl")];
        for value in refused {
            let line = open_with(value);
            check_refused(value, &line);
            assert!(
                line.contains(BACKEND_VAR),
                "{BACKEND_VAR}={value:?}: error does not name the variable: {line}"
            );
        }
        for (value, backend) in [("metal", "Metal"), ("vulkan", "Vulkan")] {
            let line = open_with(Some(value));
            if line.starts_with("QA_OPEN_OK") {
                assert_eq!(
                    line,
                    format!("QA_OPEN_OK backend={backend}"),
                    "{BACKEND_VAR}={value} gave another backend"
                );
            }
        }
        let unset = text(&child("child_body_open_harness", &[(BACKEND_VAR, None)]));
        let default = platform_default();
        let shown = if default == "metal" {
            "Metal"
        } else {
            "Vulkan"
        };
        assert_eq!(
            marker(&unset, "QA_OPEN_"),
            format!("QA_OPEN_OK backend={shown}"),
            "unset {BACKEND_VAR} did not open the platform's backend"
        );
        assert!(
            unset.contains(&format!(
                "gpu backend: {default} (platform default, {BACKEND_VAR} unset)"
            )),
            "unset {BACKEND_VAR}: the harness did not log the default it chose: {unset}"
        );
        // Control: the backend this run was given (or the platform default) opens a device on exactly that
        // backend, so the refusals above are not unconditional; with the dx12 feature, a run given dx12 opens DX12 or
        // fails for want of a DX12 adapter.
        let current = std::env::var(BACKEND_VAR).unwrap_or_else(|_| default.to_owned());
        check_configured_backend_opens(&current, &open_with(Some(&current)));
    }

    fn seed_in(t: &str) -> u64 {
        let at = t
            .find("PROPTEST_RNG_SEED=")
            .unwrap_or_else(|| panic!("no seed printed on failure: {t}"));
        t[at + "PROPTEST_RNG_SEED=".len()..]
            .chars()
            .take_while(char::is_ascii_digit)
            .collect::<String>()
            .parse()
            .unwrap_or_else(|_| panic!("seed is not a number: {t}"))
    }

    /// Acceptance `prop_seed`: a property made to fail prints the seed it failed on, and re-running with that seed the
    /// way the message says (`PROPTEST_RNG_SEED=<seed>`, a fresh process) fails on the same case.
    #[test]
    fn prop_seed_printed_and_rerun_through_the_environment() {
        let first = child(
            "child_body_failing_property",
            &[("PROPTEST_RNG_SEED", None)],
        );
        let t1 = text(&first);
        assert!(!first.status.success(), "the failing property passed: {t1}");
        let seed = seed_in(&t1);
        let again = child(
            "child_body_failing_property",
            &[("PROPTEST_RNG_SEED", Some(&seed.to_string()))],
        );
        let t2 = text(&again);
        assert!(
            !again.status.success(),
            "re-run with the printed seed passed: {t2}"
        );
        assert_eq!(seed_in(&t2), seed, "the re-run reports a different seed");
        check_same_draw(&first_draw(&t1), &first_draw(&t2));
        // Control: another seed draws a different first failing case, so the match above is the seed's doing.
        let other = child(
            "child_body_failing_property",
            &[("PROPTEST_RNG_SEED", Some(&(seed ^ 0xDEAD_BEEF).to_string()))],
        );
        assert_ne!(
            first_draw(&t1),
            first_draw(&text(&other)),
            "control: two seeds drew the same failing case"
        );
    }

    /// 256 is marked confirmed, not provisional, and the printed status says so. "confirmed" alone
    /// would also match the provisional form ("provisional until confirmed at the M0 gate"), so the status must name its confirmation
    /// and must not say provisional.
    fn check_marked_confirmed(provisional: bool, status: &str) {
        assert!(
            !provisional,
            "256 was confirmed at the M0 gate, yet CASES is still marked provisional"
        );
        assert!(
            status.contains("256")
                && status.contains("confirmed")
                && status.contains("R-376")
                && !status.contains("provisional"),
            "status hides value or its confirmed status: {status}"
        );
    }

    #[cfg(all(feature = "controls", feature = "dx12"))]
    mod dx12_opened_another_backend {
        use super::*;
        validation::negative_control!(
        gpu_backend_env_governs_harness_new,
        "the platform's own backend, opened, must not pass as dx12's outcome with the dx12 feature",
        expected = "with the dx12 feature opened another backend",
        check_dx12_opens_dx12_or_no_adapter(&open_with(Some(platform_default())))
    );
    }

    #[cfg(all(feature = "controls", feature = "dx12"))]
    mod no_vulkan_adapter_is_not_no_dx12_adapter {
        use super::*;
        validation::negative_control!(
        gpu_backend_env_governs_harness_new,
        "a refusal for want of another backend's adapter must not pass as dx12's no-adapter outcome",
        expected = "with the dx12 feature opened another backend or failed otherwise",
        check_dx12_opens_dx12_or_no_adapter(
            "QA_OPEN_ERR no Backends(VULKAN) adapter (PRIN_GPU_BACKEND): No suitable graphics adapter found"
        )
    );
    }

    #[cfg(all(feature = "controls", feature = "dx12"))]
    mod configured_dx12_opened_another_backend {
        use super::*;
        validation::negative_control!(
        gpu_backend_env_governs_harness_new,
        "with the dx12 feature, a run configured for dx12 whose harness opened the platform's backend must fail the \
         closing control",
        expected = "PRIN_GPU_BACKEND=dx12 with the dx12 feature opened another backend",
        check_configured_backend_opens("dx12", &open_with(Some(platform_default())))
    );
    }

    #[cfg(feature = "controls")]
    mod marked_confirmed {
        use super::*;
        validation::negative_control!(
        prop_shared_config_runs_256_cases_marked_provisional,
        "the status line prop.rs prints while CASES is provisional, with the flag off",
        expected = "status hides value or its confirmed status",
        check_marked_confirmed(
            false,
            "prop::CASES = 256 (provisional until confirmed at the M0 gate; REQ-VAL-151, R-203, R-376)"
        )
    );
    }

    #[cfg(feature = "controls")]
    mod flag_provisional {
        use super::*;
        validation::negative_control!(
            prop_shared_config_runs_256_cases_marked_provisional,
            "CASES_PROVISIONAL still true",
            expected = "256 was confirmed at the M0 gate, yet CASES is still marked provisional",
            check_marked_confirmed(true, &prop::cases_status())
        );
    }

    /// The shared config runs 256 cases per property, and says the value is confirmed: it is no longer marked
    /// provisional. The test keeps its name, which the GPU harness tests cite.
    #[test]
    fn prop_shared_config_runs_256_cases_marked_provisional() {
        use std::sync::atomic::{AtomicU32, Ordering};
        let n = AtomicU32::new(0);
        prop::run(&proptest::prelude::any::<u64>(), |_| {
            n.fetch_add(1, Ordering::Relaxed);
            Ok(())
        });
        check_ran_256(n.load(Ordering::Relaxed));
        assert_eq!(
            prop::config(1).cases,
            256,
            "the shared config's case count is not the calibrated 256"
        );
        let status = prop::cases_status();
        println!("{status}");
        check_marked_confirmed(std::hint::black_box(prop::CASES_PROVISIONAL), &status);
        // Control: the counter sees a different case count when the config differs, so 256 above was measured.
        let m = AtomicU32::new(0);
        proptest::test_runner::TestRunner::new(proptest::test_runner::Config {
            cases: 255,
            ..prop::config(1)
        })
        .run(&proptest::prelude::any::<u64>(), |_| {
            m.fetch_add(1, Ordering::Relaxed);
            Ok(())
        })
        .unwrap();
        assert_ne!(
            m.load(Ordering::Relaxed),
            256,
            "control: the counter cannot see the case count"
        );
    }
}

#[cfg(feature = "controls")]
mod gpu_harness_and_prop_controls {
    use crate::compute_fast_math::harness_checks;
    use crate::compute_fast_math::printout_checks;
    use harness_checks::*;
    use printout_checks::*;
    use std::sync::atomic::{AtomicU32, Ordering};
    use validation::negative_control;
    use validation::prop;

    /// 2^16 nonzero words.
    fn words() -> Vec<u32> {
        (1..=1 << 16)
            .map(|w: u32| w.wrapping_mul(0x9E37_79B9) | 1)
            .collect()
    }

    negative_control!(
        gpu_harness_identity_round_trips_2_16_words_bit_exact,
        "a dispatch that flips one low bit must fail the bit-exact check",
        expected = "identity is not bit-exact",
        {
            let h = harness();
            let input = words();
            let out = h.run_wgsl(IDENTITY, "flip_low_bit", &[&input]);
            check_bit_exact(&input, &out, h.adapter_info());
        }
    );

    negative_control!(
    gpu_harness_round_trips_lengths_off_the_workgroup_size,
    "a dispatch that leaves the last word unwritten must fail at a length off the workgroup size",
    expected = "identity failed at length 65",
    {
        let input = &words()[..65];
        let out = harness().run_wgsl(IDENTITY, "skip_last", &[input]);
        check_length(65, input, &out);
    }
);

    negative_control!(
        gpu_harness_keeps_a_signed_zero,
        "a kernel that clears the sign of every value must fail the bit-exact check at the first negative code",
        expected = "a signed zero lost its sign",
        {
            let miss = first_signed_zero_miss(&harness(), "drop_sign");
            assert_eq!(miss, None, "a signed zero lost its sign: (code, got, want)");
        }
    );

    negative_control!(
        gpu_harness_binds_several_inputs_in_order,
        "inputs bound in the swapped order must fail the a - b check",
        expected = "a - b is wrong: inputs bound out of order or lost",
        {
            let a = words();
            let b: Vec<u32> = a.iter().map(|w| w.rotate_left(7) ^ 0xA5A5_A5A5).collect();
            let want: Vec<u32> = a.iter().zip(&b).map(|(x, y)| x.wrapping_sub(*y)).collect();
            let got = harness().run_wgsl(SUB, "sub", &[&b, &a]);
            check_sub(&want, &got);
        }
    );

    negative_control!(
    gpu_harness_sees_extractbits_sign_extension_at_every_width,
    "with bit 31 clear there is no sign to extend, so the overloads agree and the check must fail",
    expected = "i32 and u32 overloads agree at width",
    {
        let h = harness();
        let low: Vec<u32> = words().iter().map(|w| w & 0x7FFF_FFFF).collect();
        let widths: Vec<u32> = (0..low.len()).map(|i| 1 + (i as u32 % 31)).collect();
        let s = h.run_wgsl(EXTRACT, "as_i32", &[&low, &widths]);
        let u = h.run_wgsl(EXTRACT, "as_u32", &[&low, &widths]);
        for i in 0..low.len() {
            check_overloads_differ(s[i], u[i], widths[i], i);
        }
    }
);

    negative_control!(
        gpu_backend_env_governs_harness_new,
        "the platform's own backend opens a device, so the refusal check must fail on it",
        expected = "opened a device",
        {
            let value = Some(platform_default());
            check_refused(value, &open_with(value));
        }
    );

    negative_control!(
        prop_seed_printed_and_rerun_through_the_environment,
        "two different seeds must fail the same-failing-case check",
        expected = "the printed seed did not reproduce the failing case",
        {
            let draw = |seed: &str| {
                first_draw(&text(&child(
                    "child_body_failing_property",
                    &[("PROPTEST_RNG_SEED", Some(seed))],
                )))
            };
            check_same_draw(&draw("1"), &draw("2"));
        }
    );

    negative_control!(
        prop_shared_config_runs_256_cases_marked_provisional,
        "a runner of 255 cases must fail the 256-case count",
        expected = "prop::run did not run the 256 cases",
        {
            let n = AtomicU32::new(0);
            proptest::test_runner::TestRunner::new(proptest::test_runner::Config {
                cases: 255,
                ..prop::config(1)
            })
            .run(&proptest::prelude::any::<u64>(), |_| {
                n.fetch_add(1, Ordering::Relaxed);
                Ok(())
            })
            .unwrap();
            check_ran_256(n.load(Ordering::Relaxed));
        }
    );

    negative_control!(
        adapter_info_printout_names_the_backend,
        "a Metal adapter's printout must fail the check that it names Vulkan",
        expected = "adapter info does not name Vulkan",
        {
            check_names(&info(wgpu::Backend::Metal).to_string(), "Vulkan");
        }
    );

    negative_control!(
    prop_case_count_is_not_replaced_by_proptest_cases,
    "a shared count replaced as the default runner's is by PROPTEST_CASES=3 must fail the 256-case check",
    expected = "PROPTEST_CASES=3 changed the shared case count",
    {
        let measured = counts_with("3");
        let d = measured
            .rsplit_once("default=")
            .map(|(_, d)| d.trim())
            .unwrap_or_else(|| panic!("child printed no default count: {measured}"));
        check_count_kept("3", &format!("QA_CASES shared={d} config={d} default={d}"));
    }
);
}

/// The adapter printout names the backend, and a `PROPTEST_CASES` variable does not replace the shared case count.
mod adapter_printout_and_cases {
    use crate::compute_fast_math::printout_checks;
    use printout_checks::*;
    use validation::gpu::{AdapterInfo, GpuHarness};

    /// The printed adapter info names the backend, the adapter and the driver, so the CI log shows which
    /// backend each GPU job ran on.
    #[test]
    fn adapter_info_printout_names_the_backend() {
        for (backend, name) in [
            (wgpu::Backend::Metal, "Metal"),
            (wgpu::Backend::Vulkan, "Vulkan"),
        ] {
            let shown = info(backend).to_string();
            check_names(&shown, name);
            for field in ["qa-adapter-name", "qa-driver"] {
                assert!(
                    shown.contains(field),
                    "adapter info omits {field}: {shown:?}"
                );
            }
        }
        // Control: the printout discriminates: a Metal adapter's line does not name Vulkan, nor the reverse.
        assert!(!info(wgpu::Backend::Metal).to_string().contains("Vulkan"));
        assert!(!info(wgpu::Backend::Vulkan).to_string().contains("Metal"));

        // With validation's `dx12` feature, a run given `PRIN_GPU_BACKEND=dx12` (the PC's DX12 run)
        // expects a printout naming DX12; checked here on a constructed DX12 adapter, as the Mac has none.
        #[cfg(feature = "dx12")]
        check_live_names_selected(Ok("dx12"), &info(wgpu::Backend::Dx12));

        // The live harness's printout names the backend PRIN_GPU_BACKEND, or the platform default, selected.
        let h = GpuHarness::new().unwrap_or_else(|e| panic!("{e}"));
        let var = std::env::var("PRIN_GPU_BACKEND");
        check_live_names_selected(var.as_deref(), h.adapter_info());
    }

    /// `adapter_info_printout_names_the_backend`'s live check: `live`'s printout names the backend that `var`, the
    /// value of `PRIN_GPU_BACKEND`, selected (unset: the platform default; `dx12` only with validation's `dx12`
    /// feature) and the adapter's name.
    fn check_live_names_selected(var: Result<&str, &std::env::VarError>, live: &AdapterInfo) {
        let expected = match var {
            Ok("metal") => "Metal",
            Ok("vulkan") => "Vulkan",
            #[cfg(feature = "dx12")]
            Ok("dx12") => "Dx12",
            // Unset: the platform default.
            Err(std::env::VarError::NotPresent) if cfg!(target_os = "macos") => "Metal",
            Err(std::env::VarError::NotPresent) => "Vulkan",
            other => panic!("PRIN_GPU_BACKEND must be metal, vulkan or unset here: {other:?}"),
        };
        let shown = live.to_string();
        println!("{shown}");
        assert!(
            shown.contains(expected) && shown.contains(&live.name),
            "the harness's adapter info does not name {expected} and its adapter: {shown:?}"
        );
    }

    #[cfg(all(feature = "controls", feature = "dx12"))]
    mod dx12_printout_names_another_backend {
        use super::*;
        validation::negative_control!(
        adapter_info_printout_names_the_backend,
        "with the dx12 feature, a run given dx12 whose adapter info names another backend must fail",
        expected = "does not name Dx12 and its adapter",
        check_live_names_selected(Ok("dx12"), &info(wgpu::Backend::Metal))
    );
    }

    /// The shared config runs the calibrated 256 cases per property even when proptest's own
    /// `PROPTEST_CASES` says otherwise, so no environment silently replaces the value the human confirms at the M0 gate.
    #[test]
    fn prop_case_count_is_not_replaced_by_proptest_cases() {
        for n in ["3", "1000"] {
            let line = counts_with(n);
            check_count_kept(n, &line);
            // Control: the variable reached the child and does change a default proptest runner, so the 256 above
            // is the shared config's own value, not an environment the child never saw.
            assert!(
                line.ends_with(&format!("default={n}")),
                "control: PROPTEST_CASES={n} did not reach the child: {line}"
            );
        }
    }
}

/// A failing property reports the draw it fails on.
mod prop_failure_draw {
    use std::process::Command;
    use validation::negative_control;
    use validation::spawn::Spawn;

    /// The first failing draw the `failing_property` body prints, run with `PROPTEST_RNG_SEED=seed`.
    fn first_failing_draw(seed: &str) -> u32 {
        let o = Command::new(env!("CARGO_BIN_EXE_child_body"))
            .arg("failing_property")
            .env("PROPTEST_RNG_SEED", seed)
            .timed_output()
            .expect("run child_body");
        let t = format!(
            "{}{}",
            String::from_utf8_lossy(&o.stdout),
            String::from_utf8_lossy(&o.stderr)
        );
        assert!(!o.status.success(), "the failing property passed: {t}");
        let at = t
            .find("QA_FIRST_DRAW Some(")
            .unwrap_or_else(|| panic!("no failing draw printed: {t}"));
        t[at + "QA_FIRST_DRAW Some(".len()..]
            .split(')')
            .next()
            .and_then(|d| d.parse().ok())
            .unwrap_or_else(|| panic!("the failing draw is not a u32: {t}"))
    }

    /// The property fails exactly on draws with `x % 7 == 3`.
    fn check_fails_as_moved(draw: u32) {
        assert_eq!(
            draw % 7,
            3,
            "the reported failing draw {draw} is not one the moved property (x % 7 == 3) fails on"
        );
    }

    /// The moved `failing_property` body keeps what its parent test reads. The first
    /// failing draw it prints is one the property it was moved from fails on (`x % 7 == 3`, one draw in seven), so the
    /// parent's seed test reproduces a case reached after passing draws, not merely the first draw.
    #[test]
    fn moved_failing_property_reports_a_draw_the_property_fails_on() {
        for seed in ["1", "2", "3", "12345", "18446744073709551615"] {
            check_fails_as_moved(first_failing_draw(seed));
        }
    }

    negative_control!(
        moved_failing_property_reports_a_draw_the_property_fails_on,
        "the draw after the reported one is not 3 mod 7, so the check must fail on it",
        expected = "is not one the moved property (x % 7 == 3) fails on",
        check_fails_as_moved(first_failing_draw("1").wrapping_add(1))
    );
}

/// DX12 is an opt-in backend: off by default, refused without its feature, never selected by an unset variable.
mod dx12_opt_in {
    use std::path::{Path, PathBuf};
    use std::process::Command;
    use validation::gpu::{backend_choice, backend_from, BACKEND_VAR};
    use validation::spawn::Spawn;

    /// Whether this test build has validation's `dx12` feature, read by the test crate itself.
    const FEATURE: bool = cfg!(feature = "dx12");

    /// The words the opt-in is documented with.
    const DOC_WORDS: &str = "local testing only, untested in CI";

    /// A selection as `validation::gpu::backend_choice` gives it: the backends and the line logged for them, or the error.
    type Choice = Result<(wgpu::Backends, String), String>;

    fn this_build(value: Option<&str>) -> Choice {
        backend_choice(value).map_err(|e| e.to_string())
    }

    /// The platform default, from the spec: metal on macOS, vulkan elsewhere.
    fn platform() -> wgpu::Backends {
        if cfg!(target_os = "macos") {
            wgpu::Backends::METAL
        } else {
            wgpu::Backends::VULKAN
        }
    }

    /// What a refusal of `dx12` lacks, if anything: it must name the variable, and, once the variable's own setting
    /// (`PRIN_GPU_BACKEND="dx12"` or `=dx12`) is taken out, still name the feature: the word "feature" and `dx12`. Without
    /// taking it out, the value would name `dx12` for any refusal at all.
    fn refusal_lacks(err: &str) -> Option<String> {
        if !err.contains(BACKEND_VAR) {
            return Some(format!("does not name {BACKEND_VAR}: {err}"));
        }
        let mut rest = err.to_owned();
        for setting in ["=\"dx12\"", "='dx12'", "=dx12"] {
            rest = rest.replace(&format!("{BACKEND_VAR}{setting}"), BACKEND_VAR);
        }
        let rest = rest.to_lowercase();
        (!(rest.contains("feature") && rest.contains("dx12")))
            .then(|| format!("does not name the feature `dx12`: {err}"))
    }

    fn check_names_the_feature(err: &str) {
        if let Some(lack) = refusal_lacks(err) {
            panic!("the refusal of dx12 {lack}");
        }
    }

    /// `PRIN_GPU_BACKEND=dx12` as `choice` takes it in a build with the feature (`feature`) or without: with it, DX12 and
    /// only DX12, its log line naming dx12 (every run says what it ran on); without it, refused naming the variable
    /// and the feature, never another backend.
    fn check_dx12(choice: &dyn Fn(Option<&str>) -> Choice, feature: bool) {
        match (feature, choice(Some("dx12"))) {
            (true, Ok((backends, log))) => {
                assert_eq!(
                    backends,
                    wgpu::Backends::DX12,
                    "dx12 with the feature selected {backends:?}"
                );
                assert!(
                    log.to_lowercase().contains("dx12"),
                    "dx12 with the feature: the log does not name it: {log}"
                );
            }
            (true, Err(e)) => panic!("dx12 with the feature was refused: {e}"),
            (false, Ok((backends, _))) => {
                panic!("dx12 without the feature was accepted, as {backends:?}")
            }
            (false, Err(e)) => check_names_the_feature(&e),
        }
    }

    /// This build's own reading of `PRIN_GPU_BACKEND=dx12`, through both of the harness's parsers.
    #[test]
    fn dx12_as_this_build_reads_it() {
        check_dx12(&this_build, FEATURE);
        let from = backend_from(Some("dx12")).map_err(|e| e.to_string());
        assert_eq!(
            from.is_ok(),
            FEATURE,
            "backend_from and the build disagree on dx12: {from:?}"
        );
        if FEATURE {
            assert_eq!(from, Ok(wgpu::Backends::DX12));
        }
    }

    validation::negative_control!(
        dx12_as_this_build_reads_it,
        "this build read as the other one",
        expected = "dx12 with",
        check_dx12(&this_build, !FEATURE)
    );

    /// A build without the feature refuses `dx12` naming the variable and the feature, read through the library's
    /// both-arms entry so that it is tested in the feature build too.
    #[test]
    fn dx12_refusal_names_the_feature() {
        check_names_the_feature(&default_build_refusal("dx12"));
    }

    /// The refusal of `value` in a build without the feature.
    fn default_build_refusal(value: &str) -> String {
        validation::gpu::backend_choice_in(Some(value), false)
            .map(|(b, _)| panic!("{value} was accepted without the feature, as {b:?}"))
            .unwrap_or_else(|e| e.to_string())
    }

    validation::negative_control!(
        dx12_refusal_names_the_feature,
        "an unknown value's refusal, which names the variable and no feature",
        expected = "does not name the feature",
        check_names_the_feature(&default_build_refusal("gl"))
    );

    /// "An unset value never selects it": unset is the platform's backend, never DX12, in this build and in either
    /// arm of the selection.
    fn check_unset(choice: &dyn Fn(Option<&str>) -> Choice) {
        let (backends, _) = choice(None).unwrap_or_else(|e| panic!("unset was refused: {e}"));
        assert!(
            !backends.contains(wgpu::Backends::DX12),
            "unset {BACKEND_VAR} selected DX12: {backends:?}"
        );
        assert_eq!(backends, platform(), "unset is not the platform's backend");
    }

    #[test]
    fn unset_never_selects_dx12() {
        check_unset(&this_build);
        for feature in [false, true] {
            check_unset(&|v| {
                validation::gpu::backend_choice_in(v, feature).map_err(|e| e.to_string())
            });
        }
    }

    validation::negative_control!(
        unset_never_selects_dx12,
        "unset read as dx12 in a build with the feature",
        expected = "selected DX12",
        check_unset(
            &|v| validation::gpu::backend_choice_in(Some(v.unwrap_or("dx12")), true)
                .map_err(|e| e.to_string())
        )
    );

    /// The `child_body` body `open_harness` (`GpuHarness::new()`) with `PRIN_GPU_BACKEND` set to `value` or removed: its
    /// marker line and its whole output.
    fn open_harness(value: Option<&str>) -> (String, String) {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_child_body"));
        cmd.arg("open_harness");
        match value {
            Some(v) => cmd.env(BACKEND_VAR, v),
            None => cmd.env_remove(BACKEND_VAR),
        };
        let o = cmd.timed_output().expect("child_body ran");
        let text = format!(
            "{}{}",
            String::from_utf8_lossy(&o.stdout),
            String::from_utf8_lossy(&o.stderr)
        );
        assert!(o.status.success(), "the child crashed: {text}");
        let line = text
            .lines()
            .find(|l| l.starts_with("QA_OPEN_"))
            .unwrap_or_else(|| panic!("the child printed no QA_OPEN_ line: {text}"))
            .to_owned();
        (line, text)
    }

    /// `GpuHarness::new()` given `PRIN_GPU_BACKEND=dx12`, as its child printed it: with the feature, it opens DX12, logging
    /// dx12, or nothing (no DX12 adapter off Windows), never Metal or Vulkan; without it, it opens nothing and fails naming
    /// the variable and the feature.
    fn check_harness(feature: bool, line: &str, text: &str) {
        if feature {
            assert!(
                line == "QA_OPEN_OK backend=Dx12" || line.starts_with("QA_OPEN_ERR"),
                "dx12 at the harness, with the feature, opened another backend: {line}"
            );
            // A run says what it ran on. With no DX12 adapter (off Windows) nothing ran, so only an opened harness
            // is held to the log line.
            if line.starts_with("QA_OPEN_OK") {
                assert!(
                    text.lines()
                        .any(|l| l.starts_with("gpu backend:") && l.contains("dx12")),
                    "dx12 at the harness, with the feature, logged no dx12 line: {text}"
                );
            }
        } else {
            let err = line.strip_prefix("QA_OPEN_ERR ").unwrap_or_else(|| {
                panic!("dx12 at the harness, without the feature, opened: {line}")
            });
            if let Some(lack) = refusal_lacks(err) {
                panic!("dx12 at the harness, without the feature: the refusal {lack}");
            }
        }
    }

    /// At `GpuHarness::new()` itself, not only its parser.
    #[test]
    fn harness_reads_dx12_as_this_build() {
        let (line, text) = open_harness(Some("dx12"));
        check_harness(FEATURE, &line, &text);
    }

    validation::negative_control!(
        harness_reads_dx12_as_this_build,
        "the harness's output for an unset variable, which opens the platform's backend",
        expected = "dx12 at the harness",
        {
            let (line, text) = open_harness(None);
            check_harness(FEATURE, &line, &text)
        }
    );

    /// The workspace's root, two levels above this crate.
    fn root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
    }

    /// The `[features]` table's lines of `manifest`, up to the next table.
    fn features(manifest: &str) -> Vec<&str> {
        manifest
            .lines()
            .skip_while(|l| l.trim() != "[features]")
            .skip(1)
            .take_while(|l| !l.trim_start().starts_with('['))
            .collect()
    }

    /// The `wgpu = …` dependency line of `manifest`, if it has one.
    fn wgpu_line(manifest: &str) -> Option<&str> {
        manifest
            .lines()
            .find(|l| l.trim_start().starts_with("wgpu ") || l.trim_start().starts_with("wgpu="))
    }

    /// The crate's manifest (`name` for messages) declares `dx12`, enabling wgpu's DX12 backend, off by default: not in
    /// `default`, not among wgpu's own features, and documented, in the comment just above it, "local testing only,
    /// untested in CI".
    fn check_manifest(name: &str, manifest: &str) {
        let table = features(manifest);
        let at = table
            .iter()
            .position(|l| {
                l.trim_start().starts_with("dx12 ") || l.trim_start().starts_with("dx12=")
            })
            .unwrap_or_else(|| panic!("{name}: no `dx12` feature"));
        assert!(
            table[at].contains("\"wgpu/dx12\""),
            "{name}: the `dx12` feature does not enable wgpu's DX12 backend: {}",
            table[at]
        );
        if let Some(default) = table.iter().find(|l| l.trim_start().starts_with("default")) {
            assert!(
                !default.contains("dx12"),
                "{name}: `dx12` is on by default: {default}"
            );
        }
        let wgpu = wgpu_line(manifest).unwrap_or_else(|| panic!("{name}: no wgpu dependency"));
        assert!(
            !wgpu.contains("dx12"),
            "{name}: wgpu's DX12 backend is in the default build: {wgpu}"
        );
        let comment: String = table[..at]
            .iter()
            .rev()
            .take_while(|l| l.trim_start().starts_with('#'))
            .map(|l| l.trim_start().trim_start_matches('#').trim())
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect::<Vec<_>>()
            .join(" ");
        assert!(
            comment.contains(DOC_WORDS),
            "{name}: the `dx12` feature is not documented \"{DOC_WORDS}\": {comment:?}"
        );
    }

    /// The deliverable's crates: each that selects a backend from `PRIN_GPU_BACKEND` (validation, gui) and each that builds
    /// wgpu (engine, gui, validation).
    const CRATES: [&str; 3] = ["engine", "gui", "validation"];

    #[test]
    fn manifests_declare_dx12_off_by_default() {
        for name in CRATES {
            let path = root().join("crates").join(name).join("Cargo.toml");
            let manifest = std::fs::read_to_string(&path)
                .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            check_manifest(name, &manifest);
        }
    }

    /// A manifest as the deliverable has it, with `edit` applied.
    fn manifest_with(edit: (&str, &str)) -> String {
        let good = "[dependencies]\n\
                wgpu = { version = \"30\", default-features = false, features = [\"metal\", \"vulkan\"] }\n\
                \n\
                [features]\n\
                controls = []\n\
                # DX12, opt-in and off by default (R-862): local testing only, untested in CI.\n\
                dx12 = [\"wgpu/dx12\"]\n";
        good.replacen(edit.0, edit.1, 1)
    }

    validation::negative_control!(
        manifests_declare_dx12_off_by_default,
        "a manifest whose dx12 feature is on by default",
        expected = "is on by default",
        {
            check_manifest("good", &manifest_with(("", "")));
            check_manifest(
                "on by default",
                &manifest_with(("controls = []", "default = [\"dx12\"]")),
            )
        }
    );

    /// The other ways a manifest can miss the opt-in each fail the check: DX12 in wgpu's base features, the feature
    /// enabling nothing of wgpu's, no feature, and the feature undocumented.
    #[test]
    fn manifest_check_sees_each_miss() {
        for (edit, message) in [
            (
                ("\"vulkan\"] }", "\"vulkan\", \"dx12\"] }"),
                "in the default build",
            ),
            (("[\"wgpu/dx12\"]", "[]"), "does not enable wgpu's DX12"),
            (
                ("dx12 = [\"wgpu/dx12\"]", "nothing = []"),
                "no `dx12` feature",
            ),
            (
                ("local testing only, untested in CI", "opt-in"),
                "not documented",
            ),
        ] {
            let manifest = manifest_with(edit);
            let outcome = std::panic::catch_unwind(|| check_manifest("edited", &manifest))
                .expect_err(message);
            let said = outcome
                .downcast_ref::<String>()
                .cloned()
                .unwrap_or_default();
            assert!(said.contains(message), "{message:?}: {said}");
        }
    }

    validation::negative_control!(
        manifest_check_sees_each_miss,
        "the manifest as the deliverable has it, which the check passes",
        expected = "the check refused nothing",
        {
            let manifest = manifest_with(("", ""));
            std::panic::catch_unwind(|| check_manifest("good", &manifest))
                .expect_err("the check refused nothing");
        }
    );

    /// `line`, a wgpu dependency, keeps DX12 out of its base features.
    fn check_wgpu_base(name: &str, line: &str) {
        assert!(
            !line.contains("dx12"),
            "{name}: wgpu's DX12 backend is in the default build: {line}"
        );
    }

    /// Every wgpu dependency in the workspace keeps DX12 out of its base features, so a default build has no DX12.
    #[test]
    fn no_crate_builds_dx12_by_default() {
        let mut manifests = vec![root().join("xtask/Cargo.toml")];
        for entry in std::fs::read_dir(root().join("crates")).expect("crates/") {
            let path = entry.expect("an entry").path().join("Cargo.toml");
            if path.exists() {
                manifests.push(path);
            }
        }
        let mut read = 0;
        for path in manifests {
            let manifest = std::fs::read_to_string(&path).expect("a manifest");
            if let Some(line) = wgpu_line(&manifest) {
                read += 1;
                check_wgpu_base(&path.display().to_string(), line);
            }
        }
        assert!(read >= CRATES.len(), "read {read} wgpu dependencies");
    }

    validation::negative_control!(
        no_crate_builds_dx12_by_default,
        "a wgpu line with DX12 in its base features",
        expected = "wgpu's DX12 backend is in the default build",
        {
            let manifest = manifest_with(("\"vulkan\"] }", "\"vulkan\", \"dx12\"] }"));
            check_wgpu_base("edited", wgpu_line(&manifest).expect("a wgpu line"))
        }
    );

    /// Where the harness documents `PRIN_GPU_BACKEND`'s values (`validation/src/gpu.rs`'s module docs) and where the mock
    /// canvas does (`gui/src/mock/canvas.rs`'s), `dx12` is named with "local testing only, untested in CI".
    fn check_documented(name: &str, source: &str) {
        let docs: String = source
            .lines()
            .take_while(|l| l.starts_with("//!") || l.trim().is_empty())
            .map(|l| l.trim_start_matches("//!").trim())
            .collect::<Vec<_>>()
            .join(" ");
        assert!(
            docs.contains(BACKEND_VAR) && docs.contains("dx12") && docs.contains(DOC_WORDS),
            "{name}: the module docs on {BACKEND_VAR} do not document dx12 as \"{DOC_WORDS}\""
        );
    }

    #[test]
    fn values_documented_local_testing_only() {
        for file in [
            "crates/validation/src/gpu.rs",
            "crates/gui/src/mock/canvas.rs",
        ] {
            let source = std::fs::read_to_string(root().join(file)).expect("the source");
            check_documented(file, &source);
        }
    }

    validation::negative_control!(
    values_documented_local_testing_only,
    "module docs naming the variable's values without the opt-in's words",
    expected = "do not document dx12",
    check_documented(
        "synthetic",
        "//! `PRIN_GPU_BACKEND`'s values: `metal`, `vulkan`, and `dx12` with the feature.\n\nuse std::fmt;\n"
    )
);
}

/// The fast-math checks read the API from the opened adapter's backend.
mod api_from_opened_backend {
    use engine::contract::profile::Api;
    use validation::gpu::{header_api, session_adapter};
    use validation::negative_control;

    const RECORDED: [(wgpu::Backend, Api); 4] = [
        (wgpu::Backend::Metal, Api::Metal),
        (wgpu::Backend::Vulkan, Api::Vulkan),
        (wgpu::Backend::Dx12, Api::Dx12),
        (wgpu::Backend::BrowserWebGpu, Api::Webgpu),
    ];

    /// An adapter of `kind` on `backend`, with a driver named so the header reads no `sw_vers`.
    fn adapter(kind: wgpu::DeviceType, backend: wgpu::Backend) -> wgpu::AdapterInfo {
        let mut info = wgpu::AdapterInfo::new(kind, backend);
        info.name = "qa adapter".to_owned();
        info.driver = "qa driver".to_owned();
        info
    }

    /// For each recorded backend, `api` of an adapter reads the header's API, for an integrated adapter (which the header
    /// takes, and must agree) and a discrete one (which it refuses); for a backend the header doesn't record, none.
    fn check_api_of(api: impl Fn(&wgpu::AdapterInfo) -> Option<Api>) {
        for (backend, want) in RECORDED {
            let integrated = adapter(wgpu::DeviceType::IntegratedGpu, backend);
            let header = session_adapter(&integrated, wgpu::Features::empty())
                .expect("the header takes an integrated adapter")
                .api;
            assert_eq!(header, want, "the header's own API for {backend:?}");
            assert_eq!(
                api(&integrated),
                Some(want),
                "an integrated {backend:?} adapter's API is misread"
            );
            let discrete = adapter(wgpu::DeviceType::DiscreteGpu, backend);
            assert!(
                session_adapter(&discrete, wgpu::Features::empty()).is_err(),
                "the header no longer refuses a discrete {backend:?} adapter"
            );
            assert_eq!(
                api(&discrete),
                Some(want),
                "a discrete {backend:?} adapter's API is misread"
            );
        }
        for backend in [wgpu::Backend::Gl, wgpu::Backend::Noop] {
            assert_eq!(
                api(&adapter(wgpu::DeviceType::IntegratedGpu, backend)),
                None,
                "{backend:?} read as an API the header records"
            );
        }
    }

    #[test]
    fn the_api_comes_from_the_opened_backend() {
        check_api_of(|info| header_api(info.backend));
    }

    negative_control!(
        the_api_comes_from_the_opened_backend,
        "the API read through the session header, as the fast-math checks read it before",
        expected = "a discrete Metal adapter's API is misread",
        check_api_of(|info| session_adapter(info, wgpu::Features::empty())
            .ok()
            .map(|a| a.api))
    );
}

/// A prepared dispatch reloaded with new inputs reads the case's sentinel in every word it does not write.
mod prepared_reuse {
    use std::panic::{catch_unwind, AssertUnwindSafe};

    use validation::gpu::{GpuHarness, Prepared};
    use validation::negative_control;

    /// Writes `output[i] = input[i]` only where `input[i]` is even, and leaves the odd words' outputs unwritten.
    const PARTIAL_WGSL: &str = r"
@group(0) @binding(0) var<storage, read> input: array<u32>;
@group(0) @binding(1) var<storage, read_write> output: array<u32>;
@compute @workgroup_size(64)
fn partial(@builtin(global_invocation_id) id: vec3<u32>) {
    if (id.x < arrayLength(&input) && (input[id.x] & 1u) == 0u) { output[id.x] = input[id.x]; }
}
";

    /// Two inputs: `output[i] = a[i] ^ (b[i] * 0x9E3779B1)`, wrapping, so a change to either input changes every word.
    const MIX_WGSL: &str = r"
@group(0) @binding(0) var<storage, read> a: array<u32>;
@group(0) @binding(1) var<storage, read> b: array<u32>;
@group(0) @binding(2) var<storage, read_write> output: array<u32>;
@compute @workgroup_size(64)
fn mix(@builtin(global_invocation_id) id: vec3<u32>) {
    if (id.x < arrayLength(&a)) { output[id.x] = a[id.x] ^ (b[id.x] * 0x9E3779B1u); }
}
";

    /// [`MIX_WGSL`] on the host.
    fn mix(a: &[u32], b: &[u32]) -> Vec<u32> {
        a.iter()
            .zip(b)
            .map(|(x, y)| x ^ y.wrapping_mul(0x9E37_79B1))
            .collect()
    }

    /// Words per case: off the workgroup size, so the last workgroup is partial.
    const N: usize = 1000;

    /// Sentinels spanning the word: 0 (what a fresh output buffer holds), all ones, a single high bit, an arbitrary word.
    const SENTINELS: [u32; 4] = [0, u32::MAX, 1 << 31, 0x5A5A_0F0F];

    fn harness() -> GpuHarness {
        GpuHarness::new().unwrap_or_else(|e| panic!("no GPU harness: {e}"))
    }

    /// `len` xorshift32 words from `seed`, none zero.
    fn words(seed: u32, len: usize) -> Vec<u32> {
        let mut x = seed | 1;
        (0..len)
            .map(|_| {
                x ^= x << 13;
                x ^= x >> 17;
                x ^= x << 5;
                x
            })
            .collect()
    }

    fn evens(seed: u32) -> Vec<u32> {
        words(seed, N).into_iter().map(|w| w & !1).collect()
    }

    fn odds(seed: u32) -> Vec<u32> {
        words(seed, N).into_iter().map(|w| w | 1).collect()
    }

    // ---- A stale output never passes ---------------------------------------------------------------------------------

    /// [`PARTIAL_WGSL`]'s output for `input` loaded with `sentinel`: each even word copied, each odd word the sentinel.
    fn check_partial(input: &[u32], sentinel: u32, got: &[u32]) {
        assert_eq!(
            got.len(),
            input.len(),
            "the readback's length is not the input's"
        );
        for (i, (w, g)) in input.iter().zip(got).enumerate() {
            let want = if w & 1 == 0 { *w } else { sentinel };
            assert_eq!(
            *g, want,
            "stale output: word {i} (input {w:#010x}) read back {g:#010x}, not {want:#010x} (sentinel {sentinel:#010x})"
        );
        }
    }

    /// A case after a case that wrote every word: the words it does not write read back its own sentinel, not the earlier
    /// case's output, for every sentinel and for a case that writes half its words or none.
    fn stale_cases(h: &GpuHarness) -> (Prepared<'_>, Vec<(Vec<u32>, u32)>) {
        let first = evens(1);
        let prepared = h.prepare(PARTIAL_WGSL, "partial", &[&first]);
        check_partial(&first, 0, &prepared.run());
        let mut cases = Vec::new();
        for (k, &sentinel) in SENTINELS.iter().enumerate() {
            let seed = 10 + k as u32;
            cases.push((evens(seed), sentinel));
            cases.push((words(seed, N), sentinel));
            cases.push((odds(seed), sentinel));
        }
        (prepared, cases)
    }

    #[test]
    fn reuse_unwritten_words_read_the_cases_sentinel() {
        let h = harness();
        let (prepared, cases) = stale_cases(&h);
        for (input, sentinel) in &cases {
            prepared.load(&[input], *sentinel);
            check_partial(input, *sentinel, &prepared.run());
        }
    }

    negative_control!(
    reuse_unwritten_words_read_the_cases_sentinel,
    "the output a case writing nothing would read with no sentinel fill (the previous case's) must fail",
    expected = "stale output",
    {
        let h = harness();
        let (prepared, cases) = stale_cases(&h);
        let (written, _) = &cases[0];
        prepared.load(&[written], 0);
        let stale = prepared.run();
        let (unwritten, sentinel) = (odds(99), 0x5A5A_0F0F);
        check_partial(&unwritten, sentinel, &stale);
    }
);

    /// After `load`, before any dispatch, the output is the sentinel at every word.
    fn check_filled(sentinel: u32, got: &[u32]) {
        assert_eq!(got.len(), N, "the readback's length is not the input's");
        if let Some(i) = got.iter().position(|w| *w != sentinel) {
            panic!(
            "load did not fill the output with the sentinel: word {i} is {:#010x}, not {sentinel:#010x}",
            got[i]
        );
        }
    }

    /// Each load, after a run that wrote every word, fills the whole output with its own sentinel.
    #[test]
    fn reuse_load_fills_every_word_with_its_sentinel() {
        let h = harness();
        let input = evens(3);
        let prepared = h.prepare(PARTIAL_WGSL, "partial", &[&input]);
        for &sentinel in &SENTINELS {
            prepared.run();
            prepared.load(&[&input], sentinel);
            check_filled(sentinel, &prepared.read());
        }
    }

    negative_control!(
        reuse_load_fills_every_word_with_its_sentinel,
        "the output of a run with no load after it, read as if loaded, must fail",
        expected = "load did not fill the output with the sentinel",
        {
            let h = harness();
            let input = evens(3);
            let prepared = h.prepare(PARTIAL_WGSL, "partial", &[&input]);
            prepared.run();
            check_filled(0, &prepared.read());
        }
    );

    // ---- A mismatched input length or count is refused ---------------------------------------------------------------

    /// `load(inputs)` is refused: it panics rather than take inputs of other lengths or another number than prepared.
    fn check_refused(prepared: &Prepared<'_>, inputs: &[&[u32]]) {
        let lengths: Vec<usize> = inputs.iter().map(|i| i.len()).collect();
        let refused =
            catch_unwind(AssertUnwindSafe(|| prepared.load(inputs, 0xdead_beef))).is_err();
        assert!(
            refused,
            "load accepted inputs of lengths {lengths:?} on a pipeline prepared with two of {N}"
        );
    }

    /// The mismatched loads: too few inputs, too many, each one short or long, both off with the total unchanged, and
    /// both empty.
    fn mismatched<'a>(a: &'a [u32], b: &'a [u32], long: &'a [u32]) -> Vec<Vec<&'a [u32]>> {
        vec![
            vec![],
            vec![a],
            vec![a, b, b],
            vec![&a[..N - 1], b],
            vec![a, &b[..N - 1]],
            vec![long, b],
            vec![a, long],
            vec![long, &b[..N - 1]],
            vec![&a[..0], &b[..0]],
        ]
    }

    #[test]
    fn reuse_load_refuses_other_lengths_and_counts() {
        let h = harness();
        let (a, b) = (words(5, N), words(6, N));
        let long = words(7, N + 1);
        let prepared = h.prepare(MIX_WGSL, "mix", &[&a, &b]);
        for inputs in mismatched(&a, &b, &long) {
            check_refused(&prepared, &inputs);
        }
        // The refusals leave the pipeline usable: a load of the prepared lengths runs exactly.
        let (c, d) = (words(8, N), words(9, N));
        prepared.load(&[&c, &d], 0);
        assert_eq!(
            prepared.run(),
            mix(&c, &d),
            "a load after refused loads did not run exactly"
        );
    }

    negative_control!(
    reuse_load_refuses_other_lengths_and_counts,
    "a load of the prepared lengths and count, which must be taken, must fail the refusal check",
    expected = "load accepted inputs",
    {
        let h = harness();
        let (a, b) = (words(5, N), words(6, N));
        let prepared = h.prepare(MIX_WGSL, "mix", &[&a, &b]);
        check_refused(&prepared, &[&a, &b]);
    }
);

    // ---- A reload leaks no state between cases -----------------------------------------------------------------------

    /// Case `k`'s output on the reused pipeline is, bit for bit, the host's and a freshly prepared pipeline's.
    fn check_case(k: usize, host: &[u32], fresh: &[u32], got: &[u32]) {
        assert_eq!(
            host, fresh,
            "case {k}: a fresh pipeline disagrees with the host"
        );
        if let Some(i) = host.iter().zip(got).position(|(x, y)| x != y) {
            panic!(
                "reload leaked state: case {k}'s word {i} is {:#010x}, not {:#010x}",
                got[i], host[i]
            );
        }
        assert_eq!(
            got.len(),
            host.len(),
            "reload leaked state: case {k}'s length"
        );
    }

    /// The cases: each changes `a` only, `b` only, or both, from the one before; the last repeats the first.
    fn leak_cases() -> Vec<(Vec<u32>, Vec<u32>)> {
        let mut cases = vec![(words(20, N), words(21, N))];
        for k in 0..12u32 {
            let (a, b) = cases.last().cloned().unwrap();
            cases.push(match k % 3 {
                0 => (words(30 + k, N), b),
                1 => (a, words(50 + k, N)),
                _ => (words(70 + k, N), words(90 + k, N)),
            });
        }
        cases.push(cases[0].clone());
        cases
    }

    #[test]
    fn reuse_each_case_matches_a_fresh_pipeline() {
        let h = harness();
        let cases = leak_cases();
        let (a0, b0) = &cases[0];
        let prepared = h.prepare(MIX_WGSL, "mix", &[a0, b0]);
        for (k, (a, b)) in cases.iter().enumerate() {
            prepared.load(&[a, b], 0xdead_beef);
            let got = prepared.run();
            let fresh = h.run_wgsl(MIX_WGSL, "mix", &[a, b]);
            check_case(k, &mix(a, b), &fresh, &got);
        }
    }

    negative_control!(
    reuse_each_case_matches_a_fresh_pipeline,
    "the previous case's output, what a load that never reached `b` gives, must fail the case's check",
    expected = "reload leaked state",
    {
        let h = harness();
        let cases = leak_cases();
        // Case 2 changes only `b` from case 1.
        let ((a1, b1), (a2, b2)) = (&cases[1], &cases[2]);
        assert_eq!(a1, a2, "the control's case does not change `b` alone");
        let prepared = h.prepare(MIX_WGSL, "mix", &[a1, b1]);
        prepared.load(&[a1, b1], 0xdead_beef);
        let previous = prepared.run();
        let fresh = h.run_wgsl(MIX_WGSL, "mix", &[a2, b2]);
        check_case(2, &mix(a2, b2), &fresh, &previous);
    }
);
}
