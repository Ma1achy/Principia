//! Encode `E` on the GPU (`kernel::stage::encode`, `engine::decode_dispatch::{encode_gpu, beta_gpu}`; TASK-M2-15): the
//! kernel's f32 build, `target/spirv/kernel.wgsl`, dispatched natively, read back and checked against the same source on
//! the CPU at f64 and f32. CI runs this file in the `gpu-kernel` job, after `cargo xtask build-kernel`, and on Metal and
//! lavapipe.
//! - `encode_beta_half_axis`: `β` on the `−x` half-axis, `λ̃_y = ±0` and `λ̃_x < 0`, is `π̂` by the select, never
//!   `atan2`'s value, on CPU-f64, CPU-f32 and GPU-f32, `±0` operands included; at `λ̃ = (±0, ±0)` it is 0; and collinear
//!   states with body 2 on the `−x` side encode on the GPU as on the CPU (R-438; REQ-ENC-007).
//! - `encode_beta_collinear_residue`: collinear states in random gauge, whose rotated `λ̃_y` is a rounding residue of
//!   either sign, subnormal residues included: where the terms of `C`'s decision are exact the GPU's `β` is `+0` or
//!   `π̂`, the CPU's bits; where the state is collinear only to rounding the GPU's `β` is on the side CPU-f32's `C`
//!   decided, never across the seam's two values, 0 and `2π̂` (dd_encode §3.2, "The signed encode of `β`"; REQ-DEC-002).
//! - `encode_beta_signed_zero`: `λ̃_x = ±0` with `λ̃_y ≠ 0`: `β` is `π/2` where `λ̃_y > 0` and `3π/2` where `λ̃_y < 0`,
//!   the signed encode (R-865), on CPU-f64, CPU-f32 and GPU-f32, Metal's `atan2(y, −0)` sign kept out by `beta`'s
//!   select (pitfalls §11; REQ-ENC-007).
//! - `encode_exact_poles`: configurations with `‖λ̃‖ = 0` and `‖ρ̃‖ = 0` exactly, `±0` components included: no NaN,
//!   the output identical on repeat, bit for bit, and on CPU-f64, CPU-f32 and GPU-f32 to the precision (`z` against
//!   CPU-f32's, the angles and the decoded state against CPU-f64's), the notices identical, and `lookup_clamped` set, the
//!   encode clamp flag (R-133; REQ-DEC-014).
//!
//! **Tolerances** (applied per R-369, a test decision): `z` and the angles agree across backends to [`AGREE_EPS`] f32
//! eps over `1 + |z|`, set from the worst case measured on Metal and lavapipe, each printed with its backend, with
//! headroom: WGSL's `atan2`, `log` and `√` are not correctly rounded, so the backends' last bits can differ; the selects
//! and notices are compared exactly.
//! Against CPU-f64, the comparison is in physical units (dd_encode §3.5; [`check_physical`]).
//!
//! **Domain** (pitfalls §10): encode alone, on states held fixed; no trajectory.

use std::path::{Path, PathBuf};

use engine::contract::fast_math::FastMath;
use engine::decode_dispatch::{beta_gpu, encode_gpu};
use kernel::decode::{decode, Ic, Latent};
use kernel::encode::{blocks, encode, Encoded};
use kernel::generated::links::{Defaults, LinkReal};
use kernel::stage::encode::EncodeOut;
use validation::decode_f32_eps::SplitMix;
use validation::gpu::GpuHarness;
use validation::negative_control;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The WGSL `cargo xtask build-kernel` wrote.
fn wgsl() -> String {
    std::fs::read_to_string(root().join("target/spirv/kernel.wgsl"))
        .expect("target/spirv/kernel.wgsl: run `cargo xtask build-kernel` first")
}

fn harness() -> GpuHarness {
    GpuHarness::new().expect("a GPU device")
}

fn gpu_encode(h: &GpuHarness, ics: &[Ic<f32>]) -> Vec<EncodeOut> {
    encode_gpu(h.device(), h.queue(), &wgsl(), ics, FastMath::default())
        .expect("the encode dispatch")
}

fn gpu_beta(h: &GpuHarness, pairs: &[[f32; 2]]) -> Vec<f32> {
    beta_gpu(h.device(), h.queue(), &wgsl(), pairs, FastMath::default()).expect("the β dispatch")
}

fn narrow(ic: &Ic<f64>) -> Ic<f32> {
    Ic {
        m: ic.m.map(|x| x as f32),
        r: ic.r.map(|v| v.map(|x| x as f32)),
        p: ic.p.map(|v| v.map(|x| x as f32)),
    }
}

const EPS32: f64 = f32::EPSILON as f64;

/// The cross-backend limit on `z`, the angles and the decoded state, in f32 eps over `1 + |x|` (R-85, R-110; applied per
/// R-369, a test tolerance). Measured worst, each backend's whole run, by [`Worst::check`]'s print:
/// - Metal: 0.5 (`encode_beta_half_axis`) and 1.3 (`encode_exact_poles`) on an Apple M3 Pro, locally; 2.0 and 1.7 on
///   CI's Apple Paravirtual device (`gpu-metal`, run 38972849213).
/// - lavapipe: 21.1 (output 0, `z_α`, at the half-axis states) and 22.4 (output 1, `z_β`, at the turned `‖ρ̃‖ = 0` pole,
///   `β = π/4`) on llvmpipe, LLVM 20.1.2 (`gpu-lavapipe`, runs 38972849213 and 38977653340; first seen failing 16 in
///   jobs 117191742262 and 117191741963).
///
/// 64 is about 2.9 times lavapipe's 22.4. WGSL's own accuracy bounds these states only at about `3.9·10³` eps (`z_α`,
/// `atan2`'s 4096 ULP) and `1.7·10³` (`z_β` at `π/4`), so the limit is the measured spread, not the spec. The failures
/// these tests target are far past it: `−π` for `π̂` moves `z_β` by `2·logit(1 − ε_z) ≈ 27.6`, about `10⁸` eps; the
/// selects and notices are compared exactly.
const AGREE_EPS: f64 = 64.0;

/// One encode's comparable outputs at any precision: `z`, `α`, `β`, and the notices `(coincident, clamped controls)`
/// (no mirror notice: `C` has no mirror step, R-865).
#[derive(Clone, Debug, PartialEq)]
struct Out {
    values: Vec<f64>,
    notices: (bool, u32),
}

fn out_of<R: LinkReal + Into<f64>>(e: &Encoded<R>) -> Out {
    let r = &e.report;
    Out {
        values: e
            .z
            .z
            .iter()
            .chain(&[e.blocks.alpha, e.blocks.beta])
            .map(|x| (*x).into())
            .collect(),
        notices: (r.coincident, r.clamped_controls),
    }
}

fn out_of_gpu(o: &EncodeOut) -> Out {
    let r = &o.report;
    Out {
        values: o
            .z
            .iter()
            .chain(&[o.alpha, o.beta])
            .map(|x| f64::from(*x))
            .collect(),
        notices: (r.coincident, r.clamped_controls),
    }
}

/// The worst cross-backend difference seen, in f32 eps, and where. A NaN difference is the worst there is: [`Worst::see`]
/// keeps it (pitfalls §9), though [`check_agree`] has asserted every value finite before it gets here.
#[derive(Debug, Default)]
struct Worst {
    eps: f64,
    at: String,
}

impl Worst {
    fn see(&mut self, e: f64, at: impl FnOnce() -> String) {
        if e.is_nan() || e > self.eps {
            self.eps = e;
            self.at = at();
        }
    }

    /// Prints the worst with the backend it was measured on, then holds it to [`AGREE_EPS`]: the whole run is measured
    /// before the limit is applied, so a failing run still prints the spread.
    fn check(&self, h: &GpuHarness, test: &str) {
        let info = h.adapter_info();
        eprintln!(
            "{test}: worst cross-backend difference {:.1} f32 eps on {} ({:?}), at {}",
            self.eps, info.name, info.backend, self.at
        );
        assert!(
            self.eps <= AGREE_EPS,
            "{test}: {:.1} f32 eps on {} ({:?}), over AGREE_EPS = {AGREE_EPS}, at {}",
            self.eps,
            info.name,
            info.backend,
            self.at
        );
    }
}

/// `a` against `b`, both at f32: the notices equal and every value finite in both, asserted; each value's difference in
/// f32 eps over `1 + |b|` goes to `worst`.
fn check_agree(a: &Out, b: &Out, what: &str, worst: &mut Worst) {
    assert_eq!(
        a.notices, b.notices,
        "the notices differ, {what}: {:?} against {:?}",
        a.notices, b.notices
    );
    for (k, (x, y)) in a.values.iter().zip(&b.values).enumerate() {
        assert!(
            x.is_finite() && y.is_finite(),
            "output {k} is not finite, {what}: {x} against {y}"
        );
        let e = (x - y).abs() / (EPS32 * (1.0 + y.abs()));
        worst.see(e, || format!("output {k}, {what}: {x:e} against {y:e}"));
    }
}

/// The decoded state of `z` at f64, its masses, positions and momenta in one list.
fn decoded(z: [f64; 8]) -> Vec<f64> {
    let ic = decode::<Defaults, f64>(&Latent::new(z)).ic;
    ic.m.iter()
        .chain(ic.r.as_flattened())
        .chain(ic.p.as_flattened())
        .copied()
        .collect()
}

/// The GPU's f32 encode `a` against the CPU's f64 encode `b`, compared in physical units (dd_encode §3.5): the notices
/// equal; `α` and `β` in f32 eps over `1 + |b|`; and the state each `z` decodes to at f64, over `1 + |x|`, each to
/// `worst`. Not `z` itself: at a clamp, `z = logit(1 − ε_z)` reads `1 − ε_z` rounded to each precision, and `logit`'s
/// slope there, `10⁶`, makes f32's rounding of it about `10⁴` f32 eps of `z`, but nothing in the state.
fn check_physical(a: &Out, b: &Out, what: &str, worst: &mut Worst) {
    let angles = |o: &Out| Out {
        values: o.values[8..].to_vec(),
        notices: o.notices,
    };
    check_agree(&angles(a), &angles(b), what, worst);
    let z = |o: &Out| -> [f64; 8] { std::array::from_fn(|k| o.values[k]) };
    for (k, (x, y)) in decoded(z(a)).iter().zip(&decoded(z(b))).enumerate() {
        assert!(
            x.is_finite() && y.is_finite(),
            "the decoded state's component {k} is not finite, {what}: {x} against {y}"
        );
        let e = (x - y).abs() / (EPS32 * (1.0 + y.abs()));
        worst.see(e, || {
            format!("the decoded state's component {k}, {what}: {x:e} against {y:e}")
        });
    }
}

// ── encode_beta_half_axis (REQ-ENC-007; R-438) ──────────────────────────────────────────────────────────────────

/// The `−x` half-axis's operands, `λ̃_y` each sign of zero, `λ̃_x` from `−1` to the smallest normal.
fn half_axis() -> Vec<[f32; 2]> {
    let mut pairs = Vec::new();
    for x in [-1.0f32, -0.6, -1e-3, -1e-20, -f32::MIN_POSITIVE] {
        pairs.push([x, 0.0]);
        pairs.push([x, -0.0]);
    }
    pairs
}

/// The half-axis's `β` on one backend: `π̂`'s bits at every operand.
fn check_half_axis<R: LinkReal>(betas: &[R], pairs: &[[f32; 2]], backend: &str) {
    let pi = R::PI_IMAGE;
    assert_eq!(
        betas.len(),
        pairs.len(),
        "{} β for {} operands on {backend}",
        betas.len(),
        pairs.len()
    );
    for (b, pair) in betas.iter().zip(pairs) {
        assert!(
            b.to_f64().unwrap().to_bits() == pi.to_f64().unwrap().to_bits(),
            "β = {:e}, not π̂ = {:e}, on the −x half-axis at {pair:?} on {backend}",
            b.to_f64().unwrap(),
            pi.to_f64().unwrap()
        );
    }
}

/// Collinear states with body 2 on the `−x` side, `λ̃_y = ±0`: masses `(0.2, 0.3, 0.5)`, `ρ̃ = (0.8, 0)` and
/// `λ̃ = (−0.6, ±0)`, reconstructed by the decoder's own map, with interior momenta.
fn collinear_states() -> Vec<Ic<f64>> {
    use kernel::decode::config::reconstruct;
    use kernel::decode::mass::from_masses;
    use kernel::decode::momentum::to_particles;
    let masses = from_masses([0.2, 0.3, 0.5]);
    [0.0f64, -0.0]
        .iter()
        .map(|y| {
            let (_, _, r) = reconstruct(&masses, [0.8, 0.0], [-0.6, *y]);
            Ic {
                m: masses.m,
                r,
                p: to_particles(&masses, [0.3, -0.2], [-0.4, 0.25]),
            }
        })
        .collect()
}

#[test]
fn encode_beta_half_axis() {
    let h = harness();
    let pairs = half_axis();
    let wide: Vec<[f64; 2]> = pairs.iter().map(|p| p.map(f64::from)).collect();
    check_half_axis(&gpu_beta(&h, &pairs), &pairs, "GPU-f32");
    check_half_axis(
        &pairs.iter().map(|p| blocks::beta(*p)).collect::<Vec<f32>>(),
        &pairs,
        "CPU-f32",
    );
    check_half_axis(
        &wide.iter().map(|p| blocks::beta(*p)).collect::<Vec<f64>>(),
        &pairs,
        "CPU-f64",
    );
    // The pole, each sign of each zero: 0 on every backend.
    let poles = [[0.0f32, 0.0], [-0.0, 0.0], [0.0, -0.0], [-0.0, -0.0]];
    let at_poles = gpu_beta(&h, &poles);
    assert_eq!(
        at_poles.len(),
        poles.len(),
        "{} β for {} poles",
        at_poles.len(),
        poles.len()
    );
    for (b, pair) in at_poles.iter().zip(&poles) {
        assert_eq!(*b, 0.0, "β = {b:e}, not 0, at the pole {pair:?} on GPU-f32");
    }
    assert!(gpu_beta(&h, &[]).is_empty(), "β of no operands");
    // Collinear states through the whole encode: the GPU's `β` is `π̂`, and its encode is the CPU's.
    let states = collinear_states();
    let narrowed: Vec<Ic<f32>> = states.iter().map(narrow).collect();
    let mut worst = Worst::default();
    for (o, (x64, x32)) in gpu_encode(&h, &narrowed)
        .iter()
        .zip(states.iter().zip(&narrowed))
    {
        assert_eq!(
            o.beta.to_bits(),
            f32::from_bits(0x4049_0FDA).to_bits(),
            "the GPU's encode gives β = {:e}, not π̂, at {x32:?}",
            o.beta
        );
        let g = out_of_gpu(o);
        check_agree(
            &g,
            &out_of(&encode::<Defaults, f32>(x32)),
            &format!("GPU-f32 against CPU-f32 at {x32:?}"),
            &mut worst,
        );
        check_physical(
            &g,
            &out_of(&encode::<Defaults, f64>(x64)),
            &format!("GPU-f32 against CPU-f64 at {x32:?}"),
            &mut worst,
        );
    }
    worst.check(&h, "encode_beta_half_axis");
}

negative_control!(
    encode_beta_half_axis,
    "atan2's value where the zero's sign is read as −0, as WGSL may read it, −π, must fail the select's π̂",
    expected = "not π̂",
    {
        let pairs = [[-0.6f32, 0.0]];
        check_half_axis(&[(-0.0f32).atan2(-0.6)], &pairs, "atan2");
    }
);

// ── encode_beta_collinear_residue (REQ-DEC-002; dd_encode §3.2, "The signed encode of β") ──────────────────────

/// `2^e` at f32, `e` in the normal range.
fn pow2(e: i32) -> f32 {
    f32::from_bits(((e + 127) as u32) << 23)
}

/// The exact collinear states' number, and the rounded ones'.
const EXACT: usize = 2000;
const ROUNDED: usize = 2000;

/// Collinear f32 states in a random rational gauge whose terms of `C`'s decision, `ρ × Λ` and `ρ · Λ`, are exact, as
/// `crates/kernel/tests/beta_case.rs` builds them (the bodies at `tᵢ·(a, b) + o` in few-bit integers and quarters,
/// times a power of two; one in four turned only `2⁻⁴⁰` to `2⁻⁵⁰` off `±x`, two masses in five with `m₂` at `2⁻⁹⁰` and
/// `2⁻¹²⁰`, where the rotated `λ̃_y`'s residue is subnormal); with body 2 off the pair's centre of mass, so no state is
/// at the `α = 0` pole.
fn exact_states() -> Vec<Ic<f32>> {
    let mut rng = SplitMix::new(0x0057_e2c0);
    let mut int = move |lo: i32, hi: i32| lo + (rng.next_u64() % (hi - lo + 1) as u64) as i32;
    (0..EXACT)
        .map(|n| {
            let m = match n % 5 {
                0 => [0.25, 0.25, 0.5],
                1 => [0.5, 0.25, 0.25],
                2 => [0.125, 0.375, 0.5],
                3 => [0.5, 0.5, pow2(-90)],
                _ => [0.5, 0.5, pow2(-120)],
            };
            let mut nonzero = || {
                let v = int(1, 15);
                if int(0, 1) == 0 {
                    v
                } else {
                    -v
                }
            };
            let (a, b) = (nonzero(), nonzero());
            let t0 = int(-16, 16);
            let t1 = (t0 + 16 + int(1, 32)) % 33 - 16;
            // Body 2 off the pair's centre of mass, M₀₁t₂ ≠ m₀t₀ + m₁t₁, exact in f32 on these few bits.
            let t2 = loop {
                let t = int(-16, 16);
                if (m[0] + m[1]) * t as f32 != m[0] * t0 as f32 + m[1] * t1 as f32 {
                    break t;
                }
            };
            let o = [int(-8, 8), int(-8, 8)];
            let k = pow2(int(-30, 30));
            let flat = if n % 4 == 3 { pow2(-int(40, 50)) } else { 1.0 };
            let at = |t: i32| {
                [
                    (t as f32 * 0.25 * a as f32 + o[0] as f32) * k,
                    (t as f32 * 0.25 * b as f32 + o[1] as f32) * k * flat,
                ]
            };
            let q = |j: i32| 0.125 * (j % 5 - 2) as f32;
            Ic {
                m,
                r: [at(t0), at(t1), at(t2)],
                p: [[q(t0), q(t1)], [q(t2), q(a)], [q(b), q(o[0])]],
            }
        })
        .collect()
}

/// States collinear only to rounding: f64 collinear states, random masses, the bodies at random places on a line with
/// body 2 at least 0.1 from the pair's centre of mass, turned by a random angle, moved and scaled, then rounded to f32.
fn rounded_states() -> Vec<Ic<f32>> {
    let mut rng = SplitMix::new(0x0057_5eed);
    (0..ROUNDED)
        .map(|_| {
            let mut u = |lo: f32, hi: f32| f64::from(rng.uniform(lo, hi));
            let w = [u(0.2, 1.2), u(0.2, 1.2), u(0.2, 1.2)];
            let total: f64 = w.iter().sum();
            let (t0, t1) = (u(-1.0, -0.2), u(0.2, 1.0));
            let com = (w[0] * t0 + w[1] * t1) / (w[0] + w[1]);
            let off = u(0.1, 1.5);
            let t2 = if u(0.0, 1.0) < 0.5 {
                com + off
            } else {
                com - off
            };
            let (s, c) = u(-3.2, 3.2).sin_cos();
            let (o, k) = ([u(-2.0, 2.0), u(-2.0, 2.0)], u(0.1, 10.0));
            narrow(&Ic {
                m: w.map(|x| x / total),
                r: [t0, t1, t2].map(|t| [(t * c + o[0]) * k, (t * s + o[1]) * k]),
                p: [0; 3].map(|_| [u(-0.5, 0.5), u(-0.5, 0.5)]),
            })
        })
        .collect()
}

/// What the residue check measured.
#[derive(Debug, Default)]
struct Residues {
    /// The CPU's float `λ̃_y` above 0, below 0, and subnormal and nonzero, on the exact states.
    exact: [usize; 3],
    /// Rounded states decided below with the CPU's float `λ̃_y` not below 0, and decided above with it below 0.
    disagree: [usize; 2],
    /// The backends' `β` apart on the circle, the worst, in f32 eps of a radian.
    worst: f64,
}

/// One backend's `β`, `betas`, on the exact states then the rounded ones, against CPU-f32's `C` and encode on the same
/// inputs. The criteria, written before the first run:
/// - an exact state is decided on the axis, and the backend's `β` is the CPU's bits: `+0` with body 2 ahead of the
///   pair, `π̂` with it behind;
/// - a rounded state's `β` is on the side CPU-f32's `C` decided: decided below, in `[π̂ − 1 ulp, 2π̂]` and above `3π/2`
///   where body 2 is decided ahead; decided above, in `[+0, π̂]` and below `π/2` where it is ahead; decided on the
///   axis, the CPU's bits;
/// - the inputs put the residue to the test: on the exact states the CPU's float `λ̃_y` is above 0 on some, below 0 on
///   others and subnormal and nonzero on some; among the rounded states some are decided below with a float `λ̃_y` not
///   below 0, and some above with one below 0.
///
/// Measured and printed, not asserted: how far apart on the circle the backends' `β` are, which is their rotations'
/// rounding over `‖λ̃‖`, not a case.
fn check_residue(betas: &[f32], states: &[Ic<f32>], backend: &str) -> Residues {
    assert_eq!(betas.len(), states.len(), "β for every state on {backend}");
    let pi = f32::from_bits(0x4049_0FDA);
    let tau = pi + pi;
    let turn = std::f64::consts::TAU;
    let mut seen = Residues::default();
    for (n, (b, x)) in betas.iter().zip(states).enumerate() {
        let cpu = encode::<Defaults, f32>(x);
        let (signs, y) = (cpu.canonical.signs, cpu.canonical.lambda_t_y);
        let ahead = !(signs.x_negative | signs.x_zero);
        let d = (f64::from(*b) - f64::from(cpu.blocks.beta)).abs() % turn;
        seen.worst = seen.worst.max(d.min(turn - d) / EPS32);
        if n < EXACT {
            seen.exact[0] += usize::from(y > 0.0);
            seen.exact[1] += usize::from(y < 0.0);
            seen.exact[2] += usize::from(y != 0.0 && y.abs() < f32::MIN_POSITIVE);
            assert!(
                signs.y_zero && !signs.x_zero,
                "exact state {n} is not decided on the axis and off the pole: {signs:?}"
            );
        }
        if signs.y_zero {
            let want = if signs.x_negative { pi } else { 0.0 };
            assert!(
                b.to_bits() == want.to_bits() && cpu.blocks.beta.to_bits() == want.to_bits(),
                "β = {b:e} on {backend} and {:e} on CPU-f32, not {want:e}, on the other side of a state decided on \
                 the axis, state {n} (CPU float λ̃_y = {y:e}): {x:?}",
                cpu.blocks.beta
            );
        } else if signs.y_negative {
            seen.disagree[0] += usize::from(y >= 0.0);
            assert!(
                *b >= pi.next_down() && *b <= tau && (!ahead || f64::from(*b) > 0.75 * turn),
                "β = {b:e} on {backend} is on the other side of a state decided below, state {n} (CPU β = {:e}, \
                 float λ̃_y = {y:e}): {x:?}",
                cpu.blocks.beta
            );
        } else {
            seen.disagree[1] += usize::from(y < 0.0);
            assert!(
                b.to_bits() != (-0.0f32).to_bits()
                    && *b >= 0.0
                    && *b <= pi
                    && (!ahead || f64::from(*b) < 0.25 * turn),
                "β = {b:e} on {backend} is on the other side of a state decided above, state {n} (CPU β = {:e}, \
                 float λ̃_y = {y:e}): {x:?}",
                cpu.blocks.beta
            );
        }
    }
    assert!(
        seen.exact.iter().all(|k| *k > 0) && seen.disagree.iter().all(|k| *k > 0),
        "the residue of λ̃_y is not put to the test: {seen:?}"
    );
    seen
}

/// The exact states, then the rounded ones.
fn residue_states() -> Vec<Ic<f32>> {
    let mut states = exact_states();
    states.extend(rounded_states());
    states
}

#[test]
fn encode_beta_collinear_residue() {
    let h = harness();
    let states = residue_states();
    let outs = gpu_encode(&h, &states);
    let betas: Vec<f32> = outs.iter().map(|o| o.beta).collect();
    let seen = check_residue(&betas, &states, "GPU-f32");
    // The notices are the CPU's on every state: β's case sets none, the circle having no edge to clamp at.
    for (n, (o, x)) in outs.iter().zip(&states).enumerate() {
        let cpu = EncodeOut::of(&encode::<Defaults, f32>(x));
        assert_eq!(
            (o.report.coincident, o.report.clamped_controls),
            (cpu.report.coincident, cpu.report.clamped_controls),
            "the notices differ at state {n}"
        );
    }
    let info = h.adapter_info();
    eprintln!(
        "encode_beta_collinear_residue: {EXACT} exact collinear states (the CPU's float λ̃_y above 0 on {}, below on \
         {}, subnormal on {}), β the CPU's bits on every one; {ROUNDED} collinear to rounding ({} decided below with a \
         float λ̃_y not below 0, {} above with one below 0), β on the decided side on every one; the backends' β at \
         most {:.1} f32 eps of a radian apart on the circle (measured), on {} ({:?})",
        seen.exact[0],
        seen.exact[1],
        seen.exact[2],
        seen.disagree[0],
        seen.disagree[1],
        seen.worst,
        info.name,
        info.backend
    );
}

negative_control!(
    encode_beta_collinear_residue,
    "the superseded encode, β's case read off the rotated float λ̃, lands across the seam wherever the residue \
     disagrees with the decision and must fail",
    expected = "on the other side of a state decided",
    {
        let states = residue_states();
        let betas: Vec<f32> = states
            .iter()
            .map(|x| blocks::beta(blocks::jacobi(&kernel::canon::canonicalise(x).ic).lambda_t))
            .collect();
        check_residue(&betas, &states, "the superseded encode");
    }
);

// ── encode_beta_signed_zero (REQ-ENC-007; pitfalls §11) ─────────────────────────────────────────────────────────

/// `β`'s limit off `π/2` or `3π/2`, in f32 eps of it (applied per R-369, a test tolerance): a backend reading
/// `λ̃_x = −0`'s sign turns `β` by `π`, `2²³` eps; WGSL's `atan2` is not correctly rounded, and 4 eps leaves it room.
const SIGNED_ZERO_EPS: f64 = 4.0;

/// The `y` axis's operands, `λ̃_x` each sign of zero, `λ̃_y` of each sign from 3 to the smallest normal: `β = π/2`
/// above, `3π/2` below.
fn y_axis() -> Vec<[f32; 2]> {
    let mut pairs = Vec::new();
    for y in [3.0f32, 1.0, -1.0, 0.5, 1e-3, -1e-20, f32::MIN_POSITIVE] {
        pairs.push([-0.0, y]);
        pairs.push([0.0, y]);
    }
    pairs
}

/// `β` is `π/2` where `λ̃_y > 0` and `3π/2` where `λ̃_y < 0`, the signed encode (R-865), within [`SIGNED_ZERO_EPS`]
/// `eps` of it at each operand; returns the worst miss in `eps`.
fn check_y_axis<R: LinkReal>(betas: &[R], pairs: &[[f32; 2]], eps: f64, backend: &str) -> f64 {
    assert_eq!(
        betas.len(),
        pairs.len(),
        "{} β for {} operands on {backend}",
        betas.len(),
        pairs.len()
    );
    let quarter = std::f64::consts::FRAC_PI_2;
    let mut worst = 0.0f64;
    for (b, pair) in betas.iter().zip(pairs) {
        let b = b.to_f64().unwrap();
        let (want, name) = if pair[1] < 0.0 {
            (3.0 * quarter, "3π/2")
        } else {
            (quarter, "π/2")
        };
        let err = (b - want).abs() / (eps * want);
        assert!(
            err <= SIGNED_ZERO_EPS,
            "β = {b:e}, not {name} ({err:.3e} eps), on the y axis at {pair:?} on {backend}"
        );
        worst = worst.max(err);
    }
    worst
}

/// A model of Metal's own `atan2` at its default math mode (naga passes the call through; pitfalls §11), consistent
/// with the outputs measured at the four sites, not taken from Metal's implementation: `atan(y/x)`, turned by `π` to
/// `y`'s side where `x < 0`; a `−0` `x` is not below 0, so `atan2(y, −0)` is `atan(∓∞)`, the opposite sign of `π/2` to
/// IEEE's.
#[cfg(feature = "controls")]
fn metal_atan2(y: f32, x: f32) -> f32 {
    let t = (y / x).atan();
    match (x < 0.0, y >= 0.0) {
        (true, true) => t + std::f32::consts::PI,
        (true, false) => t - std::f32::consts::PI,
        _ => t,
    }
}

#[test]
fn encode_beta_signed_zero() {
    let h = harness();
    let pairs = y_axis();
    let wide: Vec<[f64; 2]> = pairs.iter().map(|p| p.map(f64::from)).collect();
    let worst = check_y_axis(&gpu_beta(&h, &pairs), &pairs, EPS32, "GPU-f32");
    check_y_axis(
        &pairs.iter().map(|p| blocks::beta(*p)).collect::<Vec<f32>>(),
        &pairs,
        EPS32,
        "CPU-f32",
    );
    check_y_axis(
        &wide.iter().map(|p| blocks::beta(*p)).collect::<Vec<f64>>(),
        &pairs,
        f64::EPSILON,
        "CPU-f64",
    );
    let info = h.adapter_info();
    eprintln!(
        "encode_beta_signed_zero: worst GPU-f32 β {worst:.2} f32 eps of π/2 or 3π/2 on {} ({:?})",
        info.name, info.backend
    );
}

negative_control!(
    encode_beta_signed_zero,
    "β from Metal's atan2 with λ̃_x's zero sign kept, which turns β by π at λ̃_x = −0, wrapped onto [0, 2π̂] as the \
     signed encode wraps, must fail",
    expected = "not π/2",
    {
        let pairs = y_axis();
        let tau = std::f32::consts::PI + std::f32::consts::PI;
        let betas: Vec<f32> = pairs
            .iter()
            .map(|[x, y]| {
                let a = metal_atan2(*y, *x);
                if a < 0.0 {
                    a + tau
                } else {
                    a
                }
            })
            .collect();
        check_y_axis(&betas, &pairs, EPS32, "Metal's atan2");
    }
);

// ── encode_exact_poles (REQ-DEC-014; R-133, R-437) ──────────────────────────────────────────────────────────────

/// States at the exact `α`-poles, masses `(¼, ¼, ½)`, every product of a mass and a coordinate exact, so `C` keeps
/// them on the pole: `‖λ̃‖ = 0`, body 2 at the inner pair's centre of mass, `r₀ = (−1, ±0)`, `r₁ = (1, ±0)`,
/// `r₂ = (±0, ±0)`; and `‖ρ̃‖ = 0`, the inner pair coincident, `r₀ = r₁ = (−1, ±0)`, `r₂ = (1, ∓0)`, and turned,
/// `r₀ = r₁ = (−½, −½)`, `r₂ = (½, ½)`. Momenta interior.
fn pole_states() -> Vec<(Ic<f64>, &'static str)> {
    let m = [0.25, 0.25, 0.5];
    let p = [[0.1, -0.2], [0.3, 0.05], [-0.2, 0.075]];
    let mut states = Vec::new();
    for (y0, y2) in [(0.0, 0.0), (-0.0, 0.0), (0.0, -0.0), (-0.0, -0.0)] {
        for x2 in [0.0, -0.0] {
            states.push((
                Ic {
                    m,
                    r: [[-1.0, y0], [1.0, y0], [x2, y2]],
                    p,
                },
                "‖λ̃‖ = 0",
            ));
        }
        states.push((
            Ic {
                m,
                r: [[-1.0, y0], [-1.0, y0], [1.0, y2]],
                p,
            },
            "‖ρ̃‖ = 0",
        ));
    }
    states.push((
        Ic {
            m,
            r: [[-0.5, -0.5], [-0.5, -0.5], [0.5, 0.5]],
            p,
        },
        "‖ρ̃‖ = 0, turned",
    ));
    states
}

/// One pole's encode at one precision: `lookup_clamped` set, `α` the pole's (0, or `π/2` to rounding), `β` 0 by the
/// select at `‖λ̃‖ = 0`, the coincident notice iff `‖ρ̃‖ = 0`, and no NaN.
fn check_pole(o: &Out, kind: &str, at: &str) {
    let (coincident, controls) = o.notices;
    assert!(
        coincident || controls != 0,
        "lookup_clamped is not set at {kind}, {at}"
    );
    assert!(
        o.values.iter().all(|v| !v.is_nan()),
        "a NaN at {kind}, {at}: {:?}",
        o.values
    );
    let (alpha, beta) = (o.values[8], o.values[9]);
    if kind == "‖λ̃‖ = 0" {
        assert!(!coincident, "the coincident notice at {kind}, {at}");
        assert_eq!(alpha, 0.0, "α = {alpha:e} at {kind}, {at}");
        assert_eq!(
            beta.to_bits(),
            0.0f64.to_bits(),
            "β = {beta:e}, not +0 by the select, at {kind}, {at}"
        );
    } else {
        assert!(coincident, "no coincident notice at {kind}, {at}");
        assert!(
            (alpha - std::f64::consts::FRAC_PI_2).abs() <= 4.0 * EPS32,
            "α = {alpha:e}, not π/2, at {kind}, {at}"
        );
    }
}

#[test]
fn encode_exact_poles() {
    let h = harness();
    let states = pole_states();
    let narrowed: Vec<Ic<f32>> = states.iter().map(|(x, _)| narrow(x)).collect();
    let gpu = gpu_encode(&h, &narrowed);
    let again = gpu_encode(&h, &narrowed);
    let mut worst = Worst::default();
    for (i, ((x64, kind), x32)) in states.iter().zip(&narrowed).enumerate() {
        let at = format!("state {i}, r = {:?}", x64.r);
        let (g, cpu32, cpu64) = (
            out_of_gpu(&gpu[i]),
            out_of(&encode::<Defaults, f32>(x32)),
            out_of(&encode::<Defaults, f64>(x64)),
        );
        for (o, backend) in [(&g, "GPU-f32"), (&cpu32, "CPU-f32"), (&cpu64, "CPU-f64")] {
            check_pole(o, kind, &format!("{at} on {backend}"));
        }
        assert_eq!(
            out_of_gpu(&again[i]),
            g,
            "the GPU's encode differs on repeat at {at}"
        );
        assert_eq!(
            out_of(&encode::<Defaults, f64>(x64)),
            cpu64,
            "the CPU-f64 encode differs on repeat at {at}"
        );
        check_agree(
            &g,
            &cpu32,
            &format!("GPU-f32 against CPU-f32 at {at}"),
            &mut worst,
        );
        check_physical(
            &g,
            &cpu64,
            &format!("GPU-f32 against CPU-f64 at {at}"),
            &mut worst,
        );
    }
    assert!(gpu_encode(&h, &[]).is_empty(), "the encode of no states");
    eprintln!("encode_exact_poles: {} states", states.len());
    worst.check(&h, "encode_exact_poles");
}

negative_control!(
    encode_exact_poles,
    "an off-pole state, its body 2 off the inner pair's centre, read as the ‖λ̃‖ = 0 pole must fail",
    expected = "lookup_clamped is not set",
    {
        let x = Ic {
            m: [0.25, 0.25, 0.5],
            r: [[-1.0, 0.0], [1.0, 0.0], [0.3, 0.4]],
            p: [[0.0; 2]; 3],
        };
        check_pole(
            &out_of(&encode::<Defaults, f64>(&x)),
            "‖λ̃‖ = 0",
            "an off-pole state",
        );
    }
);

/// The encode stage on the GPU against the CPU.
/// The test names carry `encode_` so CI's Metal and lavapipe steps select them. The binary reads
/// `target/spirv/kernel.wgsl`, which `cargo xtask build-kernel` writes. Operands are normal or zero: a subnormal may be
/// flushed on the GPU, which the requirements do not cover.
///
/// **Tolerances** (applied per, test decisions): an angle `atan2` computes compares within WGSL's stated accuracy
/// for `atan2`, 4096 ULP of an f32 result ([`ATAN2_TOL`]), so a backend that meets the WGSL spec passes, Metal and
/// lavapipe alike; the selects (`+0`, `π̂`) and the notices compare exactly.
///
/// **Domain** (pitfalls §10): encode alone, on states held fixed; no trajectory. **PIT-10:** each state is one
/// `Ic<f32>` handed to every backend.
///
/// Each test has a registered negative control.
mod encode_stage_checks {
    use std::f64::consts::{FRAC_PI_2, PI};
    use std::path::Path;

    use engine::contract::fast_math::FastMath;
    use engine::decode_dispatch::{beta_gpu, encode_gpu};
    use kernel::decode::Ic;
    use kernel::encode::{blocks, encode};
    use kernel::generated::links::Defaults;
    use kernel::stage::encode::EncodeOut;
    use validation::gpu::GpuHarness;
    use validation::negative_control;

    fn wgsl() -> String {
        std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/spirv/kernel.wgsl"),
        )
        .expect("target/spirv/kernel.wgsl: run `cargo xtask build-kernel` first")
    }

    fn gpu_encode(h: &GpuHarness, ics: &[Ic<f32>]) -> Vec<EncodeOut> {
        encode_gpu(h.device(), h.queue(), &wgsl(), ics, FastMath::default())
            .expect("the encode dispatch")
    }

    fn gpu_beta(h: &GpuHarness, pairs: &[[f32; 2]]) -> Vec<f32> {
        beta_gpu(h.device(), h.queue(), &wgsl(), pairs, FastMath::default())
            .expect("the β dispatch")
    }

    /// f32's π̂: the image of π rounded toward zero.
    fn pi_hat() -> f32 {
        let nearest = PI as f32;
        if f64::from(nearest) > PI {
            f32::from_bits(nearest.to_bits() - 1)
        } else {
            nearest
        }
    }

    const ZEROS: [f32; 2] = [0.0, -0.0];

    /// WGSL's accuracy for `atan2` at f32, 4096 ULP, taken at the angles' scale, `π/2` (WGSL § "Floating Point
    /// Accuracy"): the bound any conforming backend's `atan2` meets.
    const ATAN2_TOL: f32 = 4096.0 * f32::EPSILON * std::f32::consts::FRAC_PI_2;
    const P: [[f32; 2]; 3] = [[0.1, 0.2], [-0.3, 0.05], [0.2, -0.25]];

    /// `‖λ̃‖ = 0` exactly (`m₀ = m₁`, body 2 at the inner pair's centre) and `‖ρ̃‖ = 0` exactly (bodies 0 and 1 together),
    /// every sign of the zero components; dyadic masses and symmetric positions keep every product exact.
    fn pole_states() -> (Vec<Ic<f32>>, Vec<Ic<f32>>) {
        let (mut lam, mut rho) = (Vec::new(), Vec::new());
        for a in ZEROS {
            for b in ZEROS {
                for c in ZEROS {
                    lam.push(Ic {
                        m: [0.25, 0.25, 0.5],
                        r: [[-1.0, a], [1.0, b], [c, a]],
                        p: P,
                    });
                    rho.push(Ic {
                        m: [0.25, 0.25, 0.5],
                        r: [[-1.0, a], [-1.0, b], [1.0, c]],
                        p: P,
                    });
                }
            }
        }
        (lam, rho)
    }

    fn notices(o: &EncodeOut) -> (bool, u32, bool) {
        (
            o.report.lookup_clamped(),
            o.report.clamped_controls,
            o.report.coincident,
        )
    }

    fn words(o: &EncodeOut) -> Vec<u32> {
        let mut w: Vec<u32> = o.z.iter().map(|v| v.to_bits()).collect();
        w.extend([
            o.alpha.to_bits(),
            o.beta.to_bits(),
            o.report.lambda.to_bits(),
        ]);
        w.push(o.report.clamped_controls);
        w.push(u32::from(o.report.coincident));
        w
    }

    /// Checks one pole family's GPU outputs `g` (and `again`, a second dispatch) against the CPU on the same states.
    fn check_poles(
        name: &str,
        states: &[Ic<f32>],
        g: &[EncodeOut],
        again: &[EncodeOut],
        alpha: f64,
        lam_pole: bool,
    ) {
        let tol = f64::from(ATAN2_TOL);
        for (i, x) in states.iter().enumerate() {
            let what = format!("{name} state {i} ({:?})", x.r);
            let o = &g[i];
            assert!(
                o.z.iter().chain([&o.alpha, &o.beta]).all(|v| v.is_finite()),
                "{what}: a NaN or infinity on the GPU: {o:?}"
            );
            assert_eq!(
                words(o),
                words(&again[i]),
                "{what}: the GPU gave two results"
            );
            let c32 = EncodeOut::of(&encode::<Defaults, f32>(x));
            let x64 = Ic {
                m: x.m.map(f64::from),
                r: x.r.map(|v| v.map(f64::from)),
                p: x.p.map(|v| v.map(f64::from)),
            };
            let c64 = encode::<Defaults, f64>(&x64);
            let n64 = (
                c64.report.lookup_clamped(),
                c64.report.clamped_controls,
                c64.report.coincident,
            );
            assert_eq!(
                notices(o),
                notices(&c32),
                "{what}: the notices differ from CPU-f32's"
            );
            assert_eq!(notices(o), n64, "{what}: the notices differ from CPU-f64's");
            assert!(
                o.report.lookup_clamped(),
                "{what}: lookup_clamped not set on the GPU"
            );
            assert!(
                (f64::from(o.alpha) - alpha).abs() <= tol
                    && (f64::from(o.alpha) - c64.blocks.alpha).abs() <= tol,
                "{what}: GPU α = {}, CPU-f64 α = {}, the pole's {alpha}",
                o.alpha,
                c64.blocks.alpha
            );
            assert!(
                (f64::from(o.beta) - c64.blocks.beta).abs() <= tol,
                "{what}: GPU β = {}, CPU-f64 β = {}",
                o.beta,
                c64.blocks.beta
            );
            if lam_pole {
                assert!(
                    o.beta.to_bits() == 0.0f32.to_bits(),
                    "{what}: GPU β = {:?}, not the specified 0",
                    o.beta
                );
            }
        }
    }

    #[test]
    fn encode_gpu_poles() {
        let h = GpuHarness::new().expect("a GPU device");
        let (lam, rho) = pole_states();
        check_poles(
            "λ̃ = 0",
            &lam,
            &gpu_encode(&h, &lam),
            &gpu_encode(&h, &lam),
            0.0,
            true,
        );
        check_poles(
            "ρ̃ = 0",
            &rho,
            &gpu_encode(&h, &rho),
            &gpu_encode(&h, &rho),
            FRAC_PI_2,
            false,
        );
    }

    negative_control!(
        encode_gpu_poles,
        "a GPU β of −π at the λ̃ pole (atan2(−0, −0)) must fail",
        expected = "not the specified 0",
        {
            let h = GpuHarness::new().expect("a GPU device");
            let (lam, _) = pole_states();
            let mut g = gpu_encode(&h, &lam);
            // −0: the zero's sign leaking through, which the select pins to +0.
            g[3].beta = -0.0;
            let again = g.clone();
            check_poles("λ̃ = 0", &lam, &g, &again, 0.0, true);
        }
    );

    /// Just off the `−x` half-axis, `λ̃_y = ±|λ̃_x|·2⁻ᵏ`: the true `β` is below π by about `2⁻ᵏ`, under half an f32 ulp of
    /// π for `k ≥ 23`, so an `atan2` that rounds to nearest returns f32's nearest π, above π̂; `β ∈ [0, π̂]` (
    /// ) must hold there too. Each pair comes with its mirror image, below the axis, whose `β` is `2π̂` less
    /// `atan2`'s value: at least `2π̂` less f32's nearest π, one step under π̂.
    fn near_half_axis() -> Vec<[f32; 2]> {
        let mut v = Vec::new();
        for e in [-6, -1, 0, 3] {
            let x = -(2f32).powi(e) * 1.37;
            for k in (12..=48).step_by(3) {
                let y = -x * (2f32).powi(-k);
                v.push([x, y]);
                v.push([x, -y]);
            }
        }
        v
    }

    /// `β` operands: the `−x` half-axis with `±0`, operands just off it, the pole, and random pairs with their mirror images.
    fn pairs() -> Vec<[f32; 2]> {
        let mut v = Vec::new();
        for e in -30..=30 {
            let x = -(2f32).powi(e) * 1.37;
            v.push([x, 0.0]);
            v.push([x, -0.0]);
        }
        for x in ZEROS {
            for y in ZEROS {
                v.push([x, y]);
            }
        }
        v.extend(near_half_axis());
        let mut s = 0x2150_0005u64;
        for _ in 0..512 {
            s = s
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            let x = ((s >> 40) as f32 / (1u64 << 24) as f32) * 4.0 - 2.0;
            s = s
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            let y = ((s >> 40) as f32 / (1u64 << 24) as f32) * 4.0 - 2.0;
            v.push([x, y]);
            v.push([x, -y]);
        }
        v
    }

    fn check_half_axis(p: &[[f32; 2]], g: &[f32]) {
        let tau = pi_hat() + pi_hat();
        // Below the axis `β` is `atan2 + 2π̂`, and `atan2` is no lower than f32's nearest π negated.
        let floor = tau - std::f32::consts::PI;
        for (k, &[x, y]) in p.iter().enumerate() {
            let b = g[k];
            let cpu = blocks::beta([x, y]);
            if y < 0.0 {
                assert!(
                    (floor..=tau).contains(&b),
                    "GPU β({x:e}, {y:e}) = {b} ∉ [2π̂ − π, 2π̂], below the x-axis"
                );
            } else {
                assert!(
                    (0.0..=pi_hat()).contains(&b),
                    "GPU β({x:e}, {y:e}) = {b} ∉ [0, π̂]"
                );
            }
            if y == 0.0 && x < 0.0 {
                assert!(
                b.to_bits() == pi_hat().to_bits() && cpu.to_bits() == b.to_bits(),
                "GPU β({x:e}, {y:?}) = {b:?}, CPU-f32 {cpu:?}: not π̂ by the select on the −x half-axis"
            );
                assert!(
                    (f64::from(b) - blocks::beta([f64::from(x), f64::from(y)])).abs()
                        <= f64::from(f32::EPSILON) * PI,
                    "GPU β({x:e}, {y:?}) = {b} is not CPU-f64's π to f32 rounding"
                );
            }
            if x == 0.0 && y == 0.0 {
                assert!(
                    b.to_bits() == 0.0f32.to_bits(),
                    "GPU β({x:?}, {y:?}) = {b:?}, not the specified 0"
                );
            }
            assert!(
                (b - cpu).abs() <= ATAN2_TOL,
                "GPU β({x:e}, {y:e}) = {b}, CPU-f32 {cpu}"
            );
        }
        check_mirror_images(p, g);
    }

    /// The bound on `β(x, y) + β(x, −y) − 2π̂` off the axis, in f32 eps of `2π̂`, the one `kernel`'s encode holds
    /// the CPU to: the lower half's `β` is `atan2 + 2π̂`, one rounded add onto a rounded constant, and the upper half's
    /// `atan2` is its mirror's to an ulp. (On CPU-f32 the sum is `2π̂` exactly on every pair of [`pairs`] whose upper `β`
    /// was not capped at π̂, and one ulp of π under it on those that were.)
    const IMAGE_EPS: f32 = 4.0;

    /// Each pair above the axis against its mirror image below: `β → 2π̂ − β`, within [`IMAGE_EPS`]. Returns the number of
    /// pairs compared.
    fn check_mirror_images(p: &[[f32; 2]], g: &[f32]) -> usize {
        let tau = pi_hat() + pi_hat();
        let mut n = 0;
        for k in (0..p.len()).filter(|&k| p[k][1] > 0.0) {
            if let Some(m) = (0..p.len()).find(|&m| p[m] == [p[k][0], -p[k][1]]) {
                assert!(
                    (f64::from(g[k]) + f64::from(g[m]) - f64::from(tau)).abs()
                        <= f64::from(IMAGE_EPS * f32::EPSILON * tau),
                    "GPU β({:e}, {:e}) = {} but {} mirrored: not the mirror image's 2π̂ − β",
                    p[k][0],
                    p[k][1],
                    g[k],
                    g[m]
                );
                n += 1;
            }
        }
        n
    }

    /// Collinear states with body 2 on the `−x` side, `λ̃_y = ±0`, through the whole encode on the GPU.
    fn collinear() -> Vec<Ic<f32>> {
        let mut v = Vec::new();
        for y in ZEROS {
            // Body 2 left of the pair: λ̃_x < 0 once ρ̃ is on +x.
            v.push(Ic {
                m: [0.25, 0.25, 0.5],
                r: [[0.5, y], [1.5, y], [-1.0, y]],
                p: P,
            });
            v.push(Ic {
                m: [0.25, 0.5, 0.25],
                r: [[-0.5, y], [0.75, -y], [-1.5, y]],
                p: P,
            });
        }
        v
    }

    #[test]
    fn encode_gpu_half_axis() {
        let h = GpuHarness::new().expect("a GPU device");
        let p = pairs();
        check_half_axis(&p, &gpu_beta(&h, &p));
        let states = collinear();
        for (i, o) in gpu_encode(&h, &states).iter().enumerate() {
            let cpu = EncodeOut::of(&encode::<Defaults, f32>(&states[i]));
            assert!(
            o.beta.to_bits() == pi_hat().to_bits() && cpu.beta.to_bits() == o.beta.to_bits(),
            "collinear state {i}: GPU β = {:?}, CPU-f32 β = {:?}, not π̂ (body 2 on the −x side)",
            o.beta,
            cpu.beta
        );
            // `β = π̂` is inside the circle, which has no edge to clamp at.
            assert!(
            !o.report.lookup_clamped() && notices(o) == notices(&cpu),
            "collinear state {i}: GPU notices {:?}, CPU-f32 {:?}, lookup_clamped at β = π̂ or not the CPU's",
            notices(o),
            notices(&cpu)
        );
        }
    }

    negative_control!(
        encode_gpu_half_axis,
        "a GPU β of atan2's −π on the −x half-axis must fail",
        expected = "∉ [0, π̂]",
        {
            let h = GpuHarness::new().expect("a GPU device");
            let p = pairs();
            let mut g = gpu_beta(&h, &p);
            g[1] = (-0.0f32).atan2(p[1][0]);
            check_half_axis(&p, &g);
        }
    );

    #[test]
    fn encode_gpu_mirror_image() {
        let h = GpuHarness::new().expect("a GPU device");
        let p = pairs();
        let n = check_mirror_images(&p, &gpu_beta(&h, &p));
        assert!(n >= 256, "only {n} pairs with a mirror image compared");
        eprintln!("encode_gpu_mirror_image: {n} pairs, each image 2π̂ − β within {IMAGE_EPS} eps");
    }

    negative_control!(
    encode_gpu_mirror_image,
    "a β that is the same on both sides of the x-axis, atan2(|λ̃_y|, λ̃_x), the unsigned encode, must fail",
    expected = "not the mirror image's 2π̂ − β",
    {
        let p = pairs();
        let g: Vec<f32> = p.iter().map(|&[x, y]| blocks::beta([x, y.abs()])).collect();
        check_mirror_images(&p, &g);
    }
);

    negative_control!(
        encode_gpu_near_half_axis,
        "a GPU β of f32's nearest π just off the −x half-axis, above π̂, must fail",
        expected = "∉ [0, π̂]",
        {
            let h = GpuHarness::new().expect("a GPU device");
            let p = pairs();
            let mut g = gpu_beta(&h, &p);
            let near = near_half_axis();
            // The last pair above the axis (its mirror image follows it).
            let k = p
                .iter()
                .position(|q| *q == near[near.len() - 2])
                .expect("a near pair");
            // An uncapped round-to-nearest atan2: f32's nearest π, one ulp above π̂.
            g[k] = std::f32::consts::PI;
            check_half_axis(&p, &g);
        }
    );

    #[test]
    fn encode_gpu_near_half_axis() {
        let h = GpuHarness::new().expect("a GPU device");
        let p = near_half_axis();
        let g = gpu_beta(&h, &p);
        check_half_axis(&p, &g);
        let cpu_above = p
            .iter()
            .filter(|&&[x, y]| f64::from(y.abs().atan2(x)) > f64::from(pi_hat()))
            .count();
        eprintln!(
            "encode_gpu_near_half_axis: {} pairs; CPU-f32 atan2 above π̂ at {cpu_above}",
            p.len()
        );
    }
}
