//! The kernel's decode stage on the GPU (`kernel::stage::decode`, `engine::decode_dispatch`; TASK-M2-06), its f32 build,
//! `target/spirv/kernel.wgsl`, dispatched natively through the compute entry point, read back and checked against the
//! same source at f64 (`decode_only`). CI runs this file in the `gpu-kernel` job, after `cargo xtask build-kernel`.
//! - `decode_stage_identities`: dd_decoder §5 tests 1–4 on the kernel's actual output, the `(m, r, p)` the integrator
//!   reads, over the golden IC, fuzzed interiors and saturated controls (REQ-DEC-005).
//! - `decode_uniforms_no_recompile`: editing `z₀`, `q₁`, `q₂` and a slice value changes the decode and creates no
//!   pipeline (REQ-DEC-007).
//! - `decode_stage_descriptor`: the GPU `ICDescriptor` against the f64 decode's, within REQ-DEC-043's factor; at the
//!   poles, the GPU stores the bits the f64 decode does (REQ-TOOL-030, R-436).
//! - `decode_stage_rho_angle_signed_zero`: `ρ · λ = −0` exactly with `ρ × λ ≠ 0`: `rho_angle` is `±π/2` on CPU-f64,
//!   CPU-f32 and GPU-f32, Metal's `atan2(y, −0)` sign kept out by `angle`'s select (pitfalls §11; REQ-TOOL-030).
//! - `decode_stage_mode`: `DECODE_MODE` linearised writes nothing in the kernel and is refused by the host until M6
//!   (REQ-DEC-007).
//! - `decode_only_sim_key`: `decode_only` is the stage's source at f64, from the chart's parameters widened, and only
//!   the physics kernel decodes.
//! - `decode_stage_tanh_range`: dd_generation_root §3.9's `tanh` operator as the GPU evaluates it
//!   (`stage_decode_link_tanh`) stays in `[−1, 1]`, never NaN, at every f32 of `±[9, tanh_sat]`, where Metal's own
//!   `tanh` returns 1 + 2⁻²³ at about 1.5% of them, and past the bound, where Metal's fails (R-72; REQ-DEC-047).
//!
//! **Domain** (pitfalls §10): the decode alone, its inputs held fixed; no trajectory.

use std::path::{Path, PathBuf};

use engine::compute::pipelines_created;
use engine::contract::fast_math::FastMath;
use engine::contract::sim_config::KernelVariant;
use engine::decode_dispatch::{decode_only, describe_gpu, DecodeStage, UNWRITTEN};
use kernel::chart::Latent;
use kernel::decode::descriptor::{describe, pi_image};
use kernel::decode::{Degenerate, Ic};
use kernel::generated::constants::ChartConstants;
use kernel::generated::links::Defaults;
use kernel::stage::decode::{
    flags, sample, DecodeMode, DecodeOut, LatentDefaults, LatentStickBreaking, StickBreakingLinks,
};
use validation::decode_f32_eps::{interior, measure, physics_key, values, Batch, Fuzz, QUANTITIES};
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

/// The latent chart at the point `z`: `z₀ = z`, `q₁ = q₂ = 0`.
fn at(z: [f32; 8]) -> Latent<f32> {
    Latent {
        z0: z,
        q1: [0.0; 8],
        q2: [0.0; 8],
    }
}

/// The GPU's decodes of `batches` under the variant's stage.
fn gpu_decodes<V>(h: &GpuHarness, batches: &[Batch]) -> Vec<DecodeOut<f32>>
where
    V: kernel::stage::decode::DecodeVariant<Chart = Latent<f32>>,
{
    let stage = DecodeStage::<V>::new(h.device(), &wgsl(), FastMath::default())
        .expect("the decode stage's pipeline");
    batches
        .iter()
        .flat_map(|(chart, uv)| {
            stage
                .run(h.device(), h.queue(), chart, DecodeMode::Full, uv)
                .expect("the decode dispatch")
        })
        .collect()
}

/// The f64 decodes of `batches` under `Defaults`.
fn f64_decodes(batches: &[Batch]) -> Vec<DecodeOut<f64>> {
    let key = physics_key();
    batches
        .iter()
        .flat_map(|(chart, uv)| {
            let key = &key;
            uv.iter().map(move |p| {
                decode_only::<_, Defaults>(chart, p.map(f64::from), key).expect("decode_only")
            })
        })
        .collect()
}

/// The golden IC, `z = 0`.
fn golden() -> Batch {
    (at([0.0; 8]), vec![[0.5, 0.5]])
}

/// Saturated controls: each component at `±30` or `±1000` (past f32's and f64's `exp` overflow), the other components
/// fuzzed, at the chart's centre.
fn saturated() -> Vec<Batch> {
    let mut rng = validation::decode_f32_eps::SplitMix::new(7);
    let mut out = Vec::new();
    for k in 0..8 {
        for s in [-1000.0, -30.0, 30.0, 1000.0] {
            let mut z: [f32; 8] = core::array::from_fn(|_| rng.uniform(-2.0, 2.0));
            z[k] = s;
            out.push((at(z), vec![[0.5, 0.5]]));
        }
    }
    out
}

/// Every batch the identity suite decodes: the golden IC, a fuzzed interior and the saturated controls.
fn identity_batches() -> Vec<Batch> {
    let mut b = vec![golden()];
    b.extend(interior(Fuzz {
        seed: 3,
        charts: 16,
        per_chart: 64,
    }));
    b.extend(saturated());
    b
}

// ── decode_stage_identities (REQ-DEC-005) ───────────────────────────────────────────────────────────────────────

/// REQ-DEC-044's and REQ-DEC-045's proposals for test 1, in f32 eps (`kernel/tests/decode_blocks.rs`,
/// `decode_join.rs`): `Σmᵢ − 1`; the CoM relative to `Σmᵢ‖rᵢ‖`; `Σpᵢ` relative to `Σ‖pᵢ‖`; `I − 1`.
const SUM_EPS: f64 = 4.0;
const COM_EPS: f64 = 4.0;
const SUM_P_EPS: f64 = 4.0;
const INERTIA_EPS: f64 = 8.0;

const EPS: f64 = f32::EPSILON as f64;

/// Test 1 on one output: `Σmᵢ = 1`, CoM `= 0`, `Σpᵢ = 0`, `I = 1`, each within its proposal; and no NaN anywhere.
fn check_identities(ic: &Ic<f32>, at: &str) {
    let m = ic.m.map(f64::from);
    let r = ic.r.map(|v| v.map(f64::from));
    let p = ic.p.map(|v| v.map(f64::from));
    assert!(
        m.iter()
            .chain(r.iter().flatten())
            .chain(p.iter().flatten())
            .all(|x| x.is_finite()),
        "a non-finite (m, r, p) at {at}"
    );
    let sum = (m[0] + m[1] + m[2] - 1.0).abs() / EPS;
    assert!(sum <= SUM_EPS, "Σm − 1 = {sum} eps at {at}");
    let com = [0, 1].map(|k| (0..3).map(|i| m[i] * r[i][k]).sum::<f64>());
    let size: f64 = (0..3).map(|i| m[i] * r[i][0].hypot(r[i][1])).sum();
    let err = com[0].hypot(com[1]) / (size * EPS);
    assert!(err <= COM_EPS, "the CoM is {err} eps of Σm‖r‖ at {at}");
    let scale: f64 = p.iter().map(|v| v[0].hypot(v[1])).sum();
    for s in [0, 1].map(|k| (p[0][k] + p[1][k] + p[2][k]).abs()) {
        let err = if scale == 0.0 { s } else { s / (scale * EPS) };
        assert!(err <= SUM_P_EPS, "Σp = {s} ({err} eps of Σ‖p‖) at {at}");
    }
    let inertia: f64 = (0..3)
        .map(|i| m[i] * (r[i][0].powi(2) + r[i][1].powi(2)))
        .sum();
    let err = (inertia - 1.0).abs() / EPS;
    assert!(err <= INERTIA_EPS, "I − 1 = {err} eps at {at}");
}

/// Test 3 on one output, in the canonical frame: `ρ̃` on `+x` (`r₁ − r₀` with `y` exactly 0, `x ≥ 0`), `λ̃_y` of either
/// sign (no mirror step, R-865); `α ∈ [0, π/2]` as `rho_mag = cos α` and `lambda_mag = sin α` on `[0, 1]`, each read
/// back from the emitted `(m, r)`, so to the reconstruction's rounding, the `I = 1` bound [`INERTIA_EPS`]; `β` as
/// `rho_angle` on `[−π̂, π̂]`, exactly, its value selected (dd_decoder §3.6's `(−π, π]`); and `|p_λ| = |(q₂, q₃)| ≤
/// q_max`. *Was:* `λ̃_y ≥ 0` and `rho_angle` on `[0, π̂]`, under the mirror step.
fn check_ranges(out: &DecodeOut<f32>, at: &str) {
    let [r0, r1, _] = out.ic.r;
    assert_eq!(
        r1[1].to_bits(),
        r0[1].to_bits(),
        "ρ̃ is not on the x axis at {at}"
    );
    assert!(r1[0] >= r0[0], "ρ̃ points along −x at {at}");
    let d = &out.descriptor;
    for (what, x) in [("rho_mag", d.rho_mag), ("lambda_mag", d.lambda_mag)] {
        let top = 1.0 + INERTIA_EPS * EPS;
        assert!(
            (0.0..=top).contains(&f64::from(x)),
            "{what} = {x} is outside [0, 1] beyond the reconstruction's rounding at {at}"
        );
    }
    let pi = pi_image::<f32>();
    assert!(
        (-pi..=pi).contains(&d.rho_angle),
        "β = rho_angle = {} is outside [−π̂, π̂] at {at}",
        d.rho_angle
    );
    let q_max = <f32 as ChartConstants>::Q_MAX;
    assert!(
        out.ic.p[2].iter().all(|q| q.abs() <= q_max),
        "|p_λ| = {:?} passes q_max at {at}",
        out.ic.p[2]
    );
}

/// Test 4 on one output: tagged iff `M₀₁ < ε_M01`, `M₀₁` the emitted masses' one-rounding sum, as the kernel forms it.
fn check_tag(out: &DecodeOut<f32>, at: &str) -> bool {
    let m01 = out.ic.m[1].mul_add(1.0, out.ic.m[0]);
    let tiny = m01 < <f32 as ChartConstants>::EPS_M01;
    assert_eq!(
        out.degenerate,
        tiny.then_some(Degenerate::M01Tiny),
        "M₀₁ = {m01:e}: the tag is not M₀₁ < ε at {at}"
    );
    tiny
}

/// Test 2 on the output: along a line through `z` in one block's controls, the outputs another block alone decides
/// are bit-identical: config moved, `m` and `p` fixed; momentum moved, `m` and `r` fixed; mass moved, `p₂ = p_λ =
/// (q₂, q₃)` fixed.
fn check_independence(outs: &[(usize, Vec<DecodeOut<f32>>)]) {
    for (block, line) in outs {
        let first = &line[0].ic;
        for (j, o) in line.iter().enumerate().skip(1) {
            let bits = |v: &[f32]| v.iter().map(|x| x.to_bits()).collect::<Vec<_>>();
            let (m, r, p) = (&o.ic.m[..], o.ic.r.as_flattened(), o.ic.p.as_flattened());
            let (m0, r0, p0) = (&first.m[..], first.r.as_flattened(), first.p.as_flattened());
            match block {
                0 => assert!(
                    bits(m) == bits(m0) && bits(p) == bits(p0),
                    "moving z_cfg moved m or p at point {j}"
                ),
                2 => assert!(
                    bits(m) == bits(m0) && bits(r) == bits(r0),
                    "moving z_mom moved m or r at point {j}"
                ),
                _ => assert!(
                    bits(&o.ic.p[2]) == bits(&first.p[2]),
                    "moving z_μ moved p_λ at point {j}"
                ),
            }
            assert_ne!(
                o.ic, *first,
                "the line in block {block} moved nothing at point {j}"
            );
        }
    }
}

/// Lines through a fuzzed `z` along each block's first control (config `z[0]`, momentum `z[2]`, mass `z[6]`), at
/// eight points.
fn lines() -> Vec<(usize, Batch)> {
    let base = [0.4f32, -0.7, 0.3, -0.2, 0.5, 0.1, 0.6, -0.3];
    [0usize, 2, 6]
        .map(|k| {
            let mut q1 = [0.0; 8];
            q1[k] = 0.9;
            let chart = Latent {
                z0: base,
                q1,
                q2: [0.0; 8],
            };
            let uv = (0..8).map(|j| [j as f32 / 8.0, 0.5]).collect();
            (k, (chart, uv))
        })
        .to_vec()
}

#[test]
fn decode_stage_identities() {
    let h = harness();
    let batches = identity_batches();
    let outs = gpu_decodes::<LatentDefaults>(&h, &batches);
    let mut reached = false;
    for (i, o) in outs.iter().enumerate() {
        let at = format!("sample {i}");
        check_identities(&o.ic, &at);
        check_ranges(o, &at);
        assert!(!check_tag(o, &at), "the defaults tagged M01_TINY at {at}");
        reached |= o.descriptor.rho_angle == 0.0;
    }
    assert!(reached, "β = 0 is not reached at saturation (R-417)");
    let lines: Vec<(usize, Vec<DecodeOut<f32>>)> = lines()
        .into_iter()
        .map(|(k, b)| (k, gpu_decodes::<LatentDefaults>(&h, &[b])))
        .collect();
    check_independence(&lines);
    // Test 4 where it fires: stick_breaking along the mass corner, z_μ from 0 to 30.
    let corner = (
        at([0.3, -0.2, 0.1, 0.4, -0.3, 0.2, 0.0, 0.0]),
        (0..64).map(|j| [0.5, j as f32 / 63.0]).collect::<Vec<_>>(),
    );
    let mut corner = corner;
    corner.0.q2[6] = 15.0;
    corner.0.q2[7] = 15.0;
    corner.0.z0[6] = 15.0;
    corner.0.z0[7] = 15.0;
    let outs = gpu_decodes::<LatentStickBreaking>(&h, &[corner]);
    let tagged: Vec<bool> = outs
        .iter()
        .enumerate()
        .map(|(i, o)| {
            check_identities(&o.ic, &format!("stick_breaking sample {i}"));
            check_tag(o, &format!("stick_breaking sample {i}"))
        })
        .collect();
    assert!(
        tagged.contains(&true) && tagged.contains(&false),
        "the corner sweep does not cross the M01_TINY onset: {tagged:?}"
    );
}

negative_control!(
    decode_stage_identities,
    "an output whose p₀ is shifted, so Σp ≠ 0, must fail test 1",
    expected = "eps of Σ‖p‖",
    {
        let h = harness();
        let mut o = gpu_decodes::<LatentDefaults>(&h, &[golden()])[0];
        o.ic.p[0][0] += 0.25;
        check_identities(&o.ic, "the shifted golden IC")
    }
);

// ── decode_uniforms_no_recompile (REQ-DEC-007) ──────────────────────────────────────────────────────────────────

/// A navigation step: the chart before it and the chart after.
type Edit = fn(&mut Latent<f32>);

/// The edits: pan `z₀` in the plane, zoom `q₁`, `q₂`, tilt `q₁` into a third control, and change a slice value, a
/// component of `z₀` off the plane.
const EDITS: [(&str, Edit); 4] = [
    ("pan", |c| c.z0[0] += 0.25),
    ("zoom", |c| {
        c.q1[0] *= 0.5;
        c.q2[1] *= 0.5
    }),
    ("tilt", |c| c.q1[3] += 0.3),
    ("slice", |c| c.z0[5] -= 0.4),
];

/// Runs every edit in turn through `run`, a decode of the chart at four points, and checks that each edit moves the
/// decode and that no edit creates a pipeline: `pipelines_created` stays where it was after the stage was made.
fn check_no_recompile(run: &mut dyn FnMut(&Latent<f32>) -> Vec<DecodeOut<f32>>) {
    let mut chart = Latent {
        z0: [0.1, -0.2, 0.3, 0.0, 0.2, -0.1, 0.4, -0.5],
        q1: [0.6, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        q2: [0.0, 0.6, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
    };
    let mut before = run(&chart);
    let created = pipelines_created();
    for (what, edit) in EDITS {
        edit(&mut chart);
        let after = run(&chart);
        assert_eq!(
            pipelines_created(),
            created,
            "the {what} edit created a pipeline"
        );
        assert_ne!(after, before, "the {what} edit did not change the decode");
        before = after;
    }
}

const POINTS: [[f32; 2]; 4] = [[0.25, 0.25], [0.75, 0.25], [0.25, 0.75], [0.75, 0.75]];

#[test]
fn decode_uniforms_no_recompile() {
    let h = harness();
    let wgsl = wgsl();
    let start = pipelines_created();
    let stage = DecodeStage::<LatentDefaults>::new(h.device(), &wgsl, FastMath::default())
        .expect("the pipeline");
    assert_eq!(
        pipelines_created(),
        start + 1,
        "making the stage is one pipeline creation"
    );
    check_no_recompile(&mut |c| {
        stage
            .run(h.device(), h.queue(), c, DecodeMode::Full, &POINTS)
            .expect("the dispatch")
    });
}

negative_control!(
    decode_uniforms_no_recompile,
    "a dispatch that builds its pipeline per edit must fail",
    expected = "the pan edit created a pipeline",
    {
        let h = harness();
        let wgsl = wgsl();
        check_no_recompile(&mut |c| {
            DecodeStage::<LatentDefaults>::new(h.device(), &wgsl, FastMath::default())
                .expect("the pipeline")
                .run(h.device(), h.queue(), c, DecodeMode::Full, &POINTS)
                .expect("the dispatch")
        })
    }
);

// ── decode_stage_descriptor (REQ-TOOL-030) ──────────────────────────────────────────────────────────────────────

/// REQ-DEC-043's factor, as `fixtures/gates/decode-f32-eps/gate.json` proposes it (provisional until the M2 gate).
fn factor() -> f64 {
    let text = std::fs::read_to_string(root().join("fixtures/gates/decode-f32-eps/gate.json"))
        .expect("gate.json");
    let json: serde_json::Value = serde_json::from_str(&text).expect("gate.json is JSON");
    json["threshold"]["value"]
        .as_f64()
        .expect("a numeric threshold")
}

/// The GPU's descriptors against the f64 decode's, each of the twelve fields within `factor` f32 eps (the gate's
/// measure, `validation::decode_f32_eps::error`), and its masses the decode's masses, bit for bit.
fn check_descriptors(gpu: &[DecodeOut<f32>], cpu: &[DecodeOut<f64>], factor: f64) {
    let m = measure(gpu, cpu).expect("the measurement");
    for (k, w) in m.worst.iter().enumerate().skip(15) {
        assert!(
            w.eps <= factor,
            "ICDescriptor {} is {:.2} eps from the f64 decode at sample {}, beyond {factor}",
            QUANTITIES[k],
            w.eps,
            w.at
        );
    }
    for (i, o) in gpu.iter().enumerate() {
        let d = &o.descriptor;
        assert_eq!(
            [d.m0, d.m1, d.m2].map(f32::to_bits),
            o.ic.m.map(f32::to_bits),
            "the descriptor's masses are not the decode's at sample {i}"
        );
        assert_eq!(values(o)[15..18], values(o)[0..3], "sample {i}");
    }
}

/// `+∞`, `−∞` and `+0`'s bits at f32 and f64.
const POS32: u32 = 0x7F80_0000;
const NEG32: u32 = 0xFF80_0000;
const POS64: u64 = 0x7FF0_0000_0000_0000;
const NEG64: u64 = 0xFFF0_0000_0000_0000;

/// Equal masses, `r₀ = (−a, 0)`, `r₁ = (a, 0)`, `r₂ = (0, b)`, moving: `b = 0` is `‖λ̃‖ = 0`, `a = 0` a pair separation 0.
fn pole_ic(a: f64, b: f64) -> Ic<f64> {
    let t = 1.0 / 3.0;
    Ic {
        m: [t, t, t],
        r: [[-a, 0.0], [a, 0.0], [0.0, b]],
        p: [[0.5, 0.0], [-0.25, 0.1], [-0.25, -0.1]],
    }
}

fn narrow(ic: &Ic<f64>) -> Ic<f32> {
    Ic {
        m: ic.m.map(|x| x as f32),
        r: ic.r.map(|v| v.map(|x| x as f32)),
        p: ic.p.map(|v| v.map(|x| x as f32)),
    }
}

#[test]
fn decode_stage_descriptor() {
    let h = harness();
    let mut batches = vec![golden()];
    batches.extend(interior(Fuzz {
        seed: 2,
        charts: 32,
        per_chart: 64,
    }));
    check_descriptors(
        &gpu_decodes::<LatentDefaults>(&h, &batches),
        &f64_decodes(&batches),
        factor(),
    );

    // The α = 0 pole through the decode: z_α = −1000 underflows the link at f32 and f64 alike, and with equal masses
    // (z_μ = 0) the f64 decode leaves λ̃ exactly 0, so its rho_ratio is +∞'s bits. The GPU's ‖λ̃‖ there is the rounding
    // its reconstruction leaves, or 0 (dd_decoder §3.6; a backend may contract the inner pair's centre of mass into an
    // fma): its rho_ratio is +∞'s bits where its ‖λ̃‖ is 0, and the quotient elsewhere, never a value in between.
    let pole = vec![(
        at([-1000.0, 0.3, 0.2, -0.1, 0.4, 0.1, 0.0, 0.0]),
        vec![[0.5, 0.5]],
    )];
    let (g, c) = (
        &gpu_decodes::<LatentDefaults>(&h, &pole)[0],
        &f64_decodes(&pole)[0],
    );
    assert_eq!(
        c.descriptor.lambda_mag, 0.0,
        "‖λ̃‖ is not 0 at z_α = −1000 at f64"
    );
    assert_eq!(
        c.descriptor.rho_ratio.to_bits(),
        POS64,
        "the f64 decode's rho_ratio is not +∞'s bits"
    );
    let d = &g.descriptor;
    let want = if d.lambda_mag == 0.0 {
        POS32
    } else {
        (d.rho_mag / d.lambda_mag).to_bits()
    };
    assert_eq!(
        d.rho_ratio.to_bits(),
        want,
        "the GPU's rho_ratio at z_α = −1000, ‖λ̃‖ = {:e}",
        d.lambda_mag
    );

    // The descriptor writer on the GPU at each pole, against the f64 descriptor of the same (m, r, p): a pair
    // separation 0 (r₀ = r₁), where V_0 is −∞ for the whole sum and virial_ratio 0; ‖λ̃‖ = 0; and a step off each.
    let ics = [
        pole_ic(0.0, 1.0),
        pole_ic(0.5, 0.0),
        pole_ic(1e-3, 1.0),
        pole_ic(0.5, 1e-3),
    ];
    let narrowed: Vec<Ic<f32>> = ics.iter().map(narrow).collect();
    let gpu = describe_gpu(
        h.device(),
        h.queue(),
        &wgsl(),
        &narrowed,
        FastMath::default(),
    )
    .expect("describe");
    let cpu: Vec<_> = ics.iter().map(describe::<f64>).collect();
    let [collision, lambda0, near_collision, near_lambda0] = [0, 1, 2, 3];
    assert_eq!(
        (gpu[collision].V_0.to_bits(), cpu[collision].V_0.to_bits()),
        (NEG32, NEG64),
        "V_0 is not −∞'s bits where a pair separation is 0"
    );
    assert_eq!(
        (
            gpu[collision].virial_ratio.to_bits(),
            cpu[collision].virial_ratio.to_bits()
        ),
        (0, 0),
        "virial_ratio is not +0 where V_0 is non-finite"
    );
    assert_eq!(
        gpu[collision].r_min_pair_0.to_bits(),
        0,
        "r_min_pair_0 is not 0 at the collision pole"
    );
    assert_eq!(
        (
            gpu[lambda0].rho_ratio.to_bits(),
            cpu[lambda0].rho_ratio.to_bits()
        ),
        (POS32, POS64),
        "rho_ratio is not +∞'s bits where ‖λ̃‖ = 0"
    );
    for (i, what) in [(near_collision, "V_0"), (near_lambda0, "rho_ratio")] {
        let (g, c) = (&gpu[i], &cpu[i]);
        let (x, y) = if what == "V_0" {
            (g.V_0, c.V_0)
        } else {
            (g.rho_ratio, c.rho_ratio)
        };
        assert!(
            x.is_finite()
                && (f64::from(x) - y).abs()
                    <= factor() * f64::from(f32::EPSILON) * y.abs().max(1.0),
            "{what} one step off its pole is {x}, the f64 descriptor's {y}"
        );
    }
}

negative_control!(
    decode_stage_descriptor,
    "an f64 reference decoded at a z_α 10⁻³ away must fail the descriptor check",
    expected = "eps from the f64 decode",
    {
        let h = harness();
        let batches = interior(Fuzz {
            seed: 2,
            charts: 4,
            per_chart: 64,
        });
        let shifted: Vec<Batch> = batches
            .iter()
            .map(|(c, uv)| {
                let mut c = *c;
                c.z0[0] += 1e-3;
                (c, uv.clone())
            })
            .collect();
        check_descriptors(
            &gpu_decodes::<LatentDefaults>(&h, &batches),
            &f64_decodes(&shifted),
            factor(),
        )
    }
);

// ── decode_stage_rho_angle_signed_zero (REQ-TOOL-030; pitfalls §11) ─────────────────────────────────────────────

/// `rho_angle`'s limit off `±π/2`, in f32 eps of `π/2` (applied per R-369, a test tolerance): a backend reading
/// `ρ · λ = −0`'s sign turns it by `π`, `2²³` eps; WGSL's `atan2` is not correctly rounded, and 4 eps leaves it room.
const SIGNED_ZERO_EPS: f64 = 4.0;

/// States, masses `(¼, ¼, ½)`, whose `ρ · λ` is `−0` exactly and `ρ × λ ≠ 0`, `ρ` on the `y` axis and `λ` on the `x`
/// axis with zeros signed so both products of `ρ · λ` are `−0`; with `ρ × λ`'s sign, `rho_angle = ±π/2`.
fn signed_zero_dot() -> Vec<(&'static str, f64, Ic<f64>)> {
    let m = [0.25, 0.25, 0.5];
    let p = [[0.1, -0.2], [0.3, 0.05], [-0.4, 0.15]];
    [
        (
            "ρ = (−0, 2), λ = (1, −0)",
            -1.0,
            [0.0, -1.0],
            [-0.0, 1.0],
            [1.0, -0.0],
        ),
        (
            "ρ = (+0, 2), λ = (−1, −0)",
            1.0,
            [-0.0, -1.0],
            [0.0, 1.0],
            [-1.0, -0.0],
        ),
        (
            "ρ = (−0, −2), λ = (1, +0)",
            1.0,
            [0.0, 1.0],
            [-0.0, -1.0],
            [1.0, 0.0],
        ),
    ]
    .map(|(name, sign, r0, r1, r2)| {
        (
            name,
            sign,
            Ic {
                m,
                r: [r0, r1, r2],
                p,
            },
        )
    })
    .to_vec()
}

/// `angle` is `sign·π/2` within [`SIGNED_ZERO_EPS`] `eps` of `π/2`; returns the miss in `eps`.
fn check_quarter(angle: f64, sign: f64, eps: f64, at: &str) -> f64 {
    let quarter = std::f64::consts::FRAC_PI_2;
    let err = (angle - sign * quarter).abs() / (eps * quarter);
    assert!(
        err <= SIGNED_ZERO_EPS,
        "rho_angle = {angle:e} at {at}, not {}π/2 ({err:.3e} eps)",
        if sign < 0.0 { "−" } else { "+" }
    );
    err
}

/// `ρ · λ` and `ρ × λ` of `x`, formed as `describe` forms them.
fn dot_cross(x: &Ic<f32>) -> (f32, f32) {
    let [m0, m1, _] = x.m;
    let [r0, r1, r2] = x.r;
    let rho = [r1[0] - r0[0], r1[1] - r0[1]];
    let m01 = m0 + m1;
    let inner = [
        (m0 * r0[0] + m1 * r1[0]) / m01,
        (m0 * r0[1] + m1 * r1[1]) / m01,
    ];
    let lambda = [r2[0] - inner[0], r2[1] - inner[1]];
    (
        rho[0] * lambda[0] + rho[1] * lambda[1],
        rho[0] * lambda[1] - rho[1] * lambda[0],
    )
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
fn decode_stage_rho_angle_signed_zero() {
    let h = harness();
    let states = signed_zero_dot();
    let narrowed: Vec<Ic<f32>> = states.iter().map(|(_, _, x)| narrow(x)).collect();
    let gpu = describe_gpu(
        h.device(),
        h.queue(),
        &wgsl(),
        &narrowed,
        FastMath::default(),
    )
    .expect("describe");
    let mut worst = 0.0f64;
    for (k, (name, sign, x)) in states.iter().enumerate() {
        // The case is reached: `ρ · λ`, formed as `describe` forms it, is `−0`, and `ρ × λ` is not 0.
        let (dot, cross) = dot_cross(&narrowed[k]);
        assert_eq!(
            (dot.to_bits(), cross != 0.0),
            ((-0.0f32).to_bits(), true),
            "ρ · λ = {dot:e}, ρ × λ = {cross:e} at {name}"
        );
        check_quarter(describe(x).rho_angle, *sign, f64::EPSILON, name);
        check_quarter(describe(&narrowed[k]).rho_angle.into(), *sign, EPS, name);
        worst = worst.max(check_quarter(gpu[k].rho_angle.into(), *sign, EPS, name));
    }
    let info = h.adapter_info();
    eprintln!(
        "decode_stage_rho_angle_signed_zero: worst GPU-f32 rho_angle {worst:.2} f32 eps of π/2 on {} ({:?})",
        info.name, info.backend
    );
}

negative_control!(
    decode_stage_rho_angle_signed_zero,
    "rho_angle from Metal's atan2 with ρ · λ's zero sign kept, which turns it by π at ρ · λ = −0, must fail",
    expected = "not −π/2",
    {
        for (name, sign, x) in signed_zero_dot() {
            let (dot, cross) = dot_cross(&narrow(&x));
            check_quarter(metal_atan2(cross, dot).into(), sign, EPS, name);
        }
    }
);

// ── decode_stage_mode (REQ-DEC-007) ─────────────────────────────────────────────────────────────────────────────

/// Under `flag`, the kernel's words for three points: every tag still [`UNWRITTEN`] and every `(m, r, p)` word still
/// the NaN fill under the linearised flag; every one written under the full.
fn check_mode(flag_of_linearised: u32) {
    let h = harness();
    let stage = DecodeStage::<LatentDefaults>::new(h.device(), &wgsl(), FastMath::default())
        .expect("the pipeline");
    let chart = at([0.2, -0.1, 0.0, 0.3, -0.2, 0.1, 0.4, 0.0]);
    let uv = [[0.5, 0.5], [0.1, 0.9], [0.9, 0.1]];
    let nan = f32::NAN.to_bits();
    let w = stage
        .dispatch(h.device(), h.queue(), &chart, flag_of_linearised, &uv)
        .expect("the dispatch");
    assert!(
        w.tags.iter().all(|&t| t == UNWRITTEN)
            && w.ic.iter().chain(&w.descriptors).all(|&x| x == nan),
        "the kernel wrote under DECODE_MODE linearised, which the CPU expands"
    );
    let w = stage
        .dispatch(h.device(), h.queue(), &chart, flags(DecodeMode::Full), &uv)
        .expect("the dispatch");
    assert!(
        w.tags.iter().all(|&t| t != UNWRITTEN) && w.ic.iter().all(|&x| x != nan),
        "the kernel left a sample unwritten under DECODE_MODE full"
    );
    let refused = stage.run(h.device(), h.queue(), &chart, DecodeMode::Linearised, &uv);
    assert!(
        refused
            .as_ref()
            .is_err_and(|e| e.0.contains("expanded on the CPU")),
        "the host dispatched a linearised quad: {refused:?}"
    );
    assert!(
        stage
            .dispatch(h.device(), h.queue(), &chart, 0, &[])
            .expect("empty")
            .tags
            .is_empty(),
        "an empty dispatch read something back"
    );
}

#[test]
fn decode_stage_mode() {
    check_mode(flags(DecodeMode::Linearised));
}

negative_control!(
    decode_stage_mode,
    "the full flag passed off as linearised must fail",
    expected = "the kernel wrote under DECODE_MODE linearised",
    check_mode(flags(DecodeMode::Full))
);

// ── decode_only_sim_key ─────────────────────────────────────────────────────────────────────────────────────────

/// A `decode_only` on the latent chart: the chart, the point and the sim key, to the f64 decode or none.
type DecodeOnly =
    fn(&Latent<f32>, [f64; 2], &engine::contract::sim_config::SimConfig) -> Option<DecodeOut<f64>>;

/// `decode` is the stage's source at f64 on the chart's f32 parameters widened, under the physics kernel, and
/// refuses the bring-up mode.
fn check_decode_only(decode: DecodeOnly) {
    let chart = Latent {
        z0: [0.3, 0.1, -0.2, 0.4, 0.0, -0.3, 0.5, 0.2],
        q1: [0.1; 8],
        q2: [-0.05; 8],
    };
    let uv = [0.3, 0.6];
    let mut key = physics_key();
    let want = sample::<_, Defaults, f64>(&chart, 0.3, 0.6);
    assert_eq!(
        decode(&chart, uv, &key),
        Some(want),
        "decode_only is not the stage at f64"
    );
    let stick = sample::<_, StickBreakingLinks, f64>(&chart, 0.3, 0.6);
    assert_ne!(want, stick, "the link set does not reach the decode");
    key.kernel_variant = KernelVariant::BringUp;
    assert_eq!(
        decode(&chart, uv, &key),
        None,
        "decode_only decoded under the bring-up mode"
    );
}

#[test]
fn decode_only_sim_key() {
    check_decode_only(|c, uv, k| decode_only::<_, Defaults>(c, uv, k).ok());
}

negative_control!(
    decode_only_sim_key,
    "a decode_only that narrows the chart's parameters to f32's decode must fail",
    expected = "decode_only is not the stage at f64",
    check_decode_only(|c, uv, _| {
        let o = sample::<_, Defaults, f32>(c, uv[0] as f32, uv[1] as f32);
        let w = |x: f32| f64::from(x);
        Some(DecodeOut {
            ic: Ic {
                m: o.ic.m.map(w),
                r: o.ic.r.map(|v| v.map(w)),
                p: o.ic.p.map(|v| v.map(w)),
            },
            descriptor: describe::<f64>(&Ic {
                m: o.ic.m.map(w),
                r: o.ic.r.map(|v| v.map(w)),
                p: o.ic.p.map(|v| v.map(w)),
            }),
            degenerate: o.degenerate,
        })
    })
);

// ── decode_stage_tanh_range ─────────────────────────────────────────────────────────────────────────────────────

/// The operator at each of `xs` as the GPU evaluates it: the kernel's `stage_decode_link_tanh`, dispatched in chunks of
/// at most 65535 workgroups of 64.
fn gpu_link_tanh(h: &GpuHarness, wgsl: &str, xs: &[f32]) -> Vec<f32> {
    use wgpu::util::DeviceExt;
    let d = h.device();
    let kernel = engine::compute::pipeline(
        d,
        &engine::compute::ComputeShader {
            label: "link tanh",
            wgsl,
            entry: "stage_decode_link_tanh",
        },
        FastMath::default(),
    )
    .expect("the operator's pipeline");
    let bytes = |v: &[f32]| v.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>();
    let mut out = Vec::with_capacity(xs.len());
    for chunk in xs.chunks(65535 * 64) {
        let n = chunk.len();
        let input = d.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("link tanh input"),
            contents: &bytes(chunk),
            usage: wgpu::BufferUsages::STORAGE,
        });
        let output = d.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("link tanh output"),
            contents: &bytes(&vec![f32::NAN; n]),
            usage: wgpu::BufferUsages::STORAGE.union(wgpu::BufferUsages::COPY_SRC),
        });
        let read = d.create_buffer(&wgpu::BufferDescriptor {
            label: Some("link tanh readback"),
            size: (n * 4) as u64,
            usage: wgpu::BufferUsages::MAP_READ.union(wgpu::BufferUsages::COPY_DST),
            mapped_at_creation: false,
        });
        let bindings = kernel.bind(d, &[&[&input, &output]]).expect("the bindings");
        let mut encoder = d.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_compute_pass(&Default::default());
            kernel.set(&mut pass, &bindings);
            pass.dispatch_workgroups((n as u32).div_ceil(64), 1, 1);
        }
        encoder.copy_buffer_to_buffer(&output, 0, &read, 0, (n * 4) as u64);
        h.queue().submit([encoder.finish()]);
        let slice = read.slice(..);
        slice.map_async(wgpu::MapMode::Read, |r| r.expect("readback map"));
        d.poll(wgpu::PollType::wait_indefinitely())
            .expect("device poll");
        let view = slice.get_mapped_range().expect("readback range");
        out.extend(
            view.as_chunks::<4>()
                .0
                .iter()
                .map(|b| f32::from_le_bytes(*b)),
        );
        drop(view);
        read.unmap();
    }
    out
}

/// Every f32 of `[9, t]`, each negated too, and a few past `t`: 20.5, 43.671875, 44.5, 1e3, 1e30 and `MAX`, signed.
fn tanh_arguments(t: f32) -> Vec<f32> {
    let window = (9.0f32.to_bits()..=t.to_bits()).map(f32::from_bits);
    let past = [20.5f32, 43.671_875, 44.5, 1e3, 1e30, f32::MAX];
    window.chain(past).flat_map(|x| [x, -x]).collect()
}

/// Each of `ys`, the operator at `xs`, is in `[−1, 1]` and not NaN.
fn check_tanh_range(xs: &[f32], ys: &[f32]) {
    assert_eq!(xs.len(), ys.len(), "the operator's outputs");
    for (x, y) in xs.iter().zip(ys) {
        assert!(
            !y.is_nan() && y.abs() <= 1.0,
            "the GPU's tanh operator at {x:e} is {y:e} (bits {:#x}), outside [-1, 1]",
            y.to_bits()
        );
    }
}

#[test]
fn decode_stage_tanh_range() {
    let h = harness();
    let xs = tanh_arguments(kernel::generated::constants::tanh_sat::<f32>());
    let ys = gpu_link_tanh(&h, &wgsl(), &xs);
    check_tanh_range(&xs, &ys);
}

negative_control!(
    decode_stage_tanh_range,
    "an operator one ulp past 1 at an argument must fail",
    expected = "outside [-1, 1]",
    {
        let h = harness();
        let xs = tanh_arguments(kernel::generated::constants::tanh_sat::<f32>());
        let mut ys = gpu_link_tanh(&h, &wgsl(), &xs);
        ys[0] = f32::from_bits(1.0f32.to_bits() + 1);
        check_tanh_range(&xs, &ys)
    }
);

use crate::saturated;

/// The decode stage on the GPU against the CPU.
/// Tier N (parity_contract §2): each comparison feeds both pipelines the same f32 inputs, widened for f64, and compares
/// at once, never accumulating (§3).
///
/// **Domain** (pitfalls §10): the decode alone, its inputs held fixed; no trajectory.
///
/// Each test has a registered negative control.
mod decode_stage_checks {
    use std::path::{Path, PathBuf};

    use engine::compute::{pipeline, pipelines_created, ComputeShader};
    use engine::contract::fast_math::FastMath;
    use engine::decode_dispatch::{decode_only, describe_gpu, DecodeStage, UNWRITTEN};
    use kernel::chart::Latent;
    use kernel::decode::descriptor::describe;
    use kernel::decode::{Degenerate, Ic};
    use kernel::generated::constants::tanh_sat;
    use kernel::stage::decode::{
        sample, DecodeMode, DecodeOut, DecodeVariant, LatentDefaults, LatentStickBreaking,
    };
    use validation::decode_f32_eps::{
        error, interior, physics_key, Batch, DecodeF32EpsGate, Fuzz, Input, Perturb, Points,
    };
    use validation::gate::{GateConfig, Verdict};
    use validation::gpu::GpuHarness;
    use validation::negative_control;

    /// `MAGNITUDES` and `saturated`, shared with the CPU test of the same samples (`decode_saturated_beta`).
    use super::saturated::{saturated, MAGNITUDES};

    fn root() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
    }

    fn wgsl() -> String {
        std::fs::read_to_string(root().join("target/spirv/kernel.wgsl"))
            .expect("target/spirv/kernel.wgsl: run `cargo xtask build-kernel` first")
    }

    fn harness() -> GpuHarness {
        GpuHarness::new().expect("a GPU device")
    }

    const EPS: f64 = f32::EPSILON as f64;

    /// The gate's configuration as checked in: the proposed factor (provisional until the M2 gate).
    fn config() -> GateConfig {
        validation::gate::config(&root(), "decode-f32-eps").expect("gate.json")
    }

    /// the factor, in f32 eps.
    fn factor() -> f64 {
        config().threshold.value
    }

    /// the proposals for test 1 (`crates/kernel/tests/decode_blocks.rs`' header): `Σmᵢ − 1` 4 eps, the CoM 4
    /// eps of `Σmᵢ‖rᵢ‖`, `I − 1` 8 eps; the for `Σpᵢ`: 4 eps of `Σ‖pᵢ‖`.
    const SUM_M_EPS: f64 = 4.0;
    const COM_EPS: f64 = 4.0;
    const INERTIA_EPS: f64 = 8.0;
    const SUM_P_EPS: f64 = 4.0;

    /// The GPU decodes of `batches` through variant `V`'s entry.
    fn gpu<V: DecodeVariant<Chart = Latent<f32>>>(
        h: &GpuHarness,
        batches: &[Batch],
    ) -> Vec<DecodeOut<f32>> {
        let stage =
            DecodeStage::<V>::new(h.device(), &wgsl(), FastMath::default()).expect("the stage");
        batches
            .iter()
            .flat_map(|(c, uv)| {
                stage
                    .run(h.device(), h.queue(), c, DecodeMode::Full, uv)
                    .expect("the dispatch")
            })
            .collect()
    }

    /// The f64 decodes of `batches` under `V`'s selection.
    fn f64s<V: DecodeVariant<Chart = Latent<f32>>>(batches: &[Batch]) -> Vec<DecodeOut<f64>> {
        let key = physics_key();
        batches
            .iter()
            .flat_map(|(c, uv)| {
                uv.iter()
                    .map(|p| {
                        decode_only::<_, V::Links>(c, p.map(f64::from), &key).expect("decode_only")
                    })
                    .collect::<Vec<_>>()
            })
            .collect()
    }

    /// `(m, r, p)` as 15 values, widened.
    fn mrp<R: Copy + Into<f64>>(ic: &Ic<R>) -> [f64; 15] {
        let mut v = [0.0; 15];
        let flat =
            ic.m.iter()
                .chain(ic.r.iter().flatten())
                .chain(ic.p.iter().flatten());
        for (s, x) in v.iter_mut().zip(flat) {
            *s = (*x).into();
        }
        v
    }

    // ── Saturated controls ───────────────────────────────────────────────────────────────

    /// The worst `(m, r, p)` differences seen: the GPU against the same source at f32 natively (the backend's share), and
    /// the GPU against f64 (f32's own conditioning included), and the tags the f32 and f64 decodes disagree on.
    #[derive(Default)]
    struct Report {
        backend: f64,
        backend_at: String,
        precision: f64,
        precision_at: String,
        tag_differs: usize,
    }

    /// The f32 image of π the descriptor's `rho_angle` stays within, `fl↓(π)` (dd_decoder §3.6).
    const PI_HAT: f32 = f32::from_bits(0x4049_0FDA);

    /// One GPU output `g` at saturation, against the same source at f32 natively, `n`, and at f64, `c`: the `(m, r, p)`
    /// words finite; no NaN in the descriptor, and a non-finite descriptor field only at its pole; test 1 within
    /// /045; the masses on the simplex, each positive and at most 1 (dd_generation_root §5 test 8(a)); the
    /// descriptor's fields in dd_decoder §3.6's ranges (`q_mass` in `(0, 1]`, `rho_angle` in `(−π̂, π̂]`, the magnitudes,
    /// `r_min_pair_0`, `K_0` and `virial_ratio` at least 0, `V_0` at most 0); `M01_TINY` exactly where the GPU's own
    /// `m₀ + m₁ < ε_M01` (dd_decoder §5 test 4); and the GPU's tag the native f32 decode's (test 12's tag clause).
    /// The `(m, r, p)` differences from the native f32 and the f64 decodes are recorded, not asserted: the factor
    /// holds on its own domain, the defaults at `|zₖ| ≤ 2`, and the corpus gives none at saturation, where f32's own
    /// rounding dominates (the bodies of a tiny pair sit at `|r| ≈ 10³`, where `sin β` at β's f32 image of π is `10⁻⁷` of
    /// it).
    fn check_saturated(
        g: &DecodeOut<f32>,
        n: &DecodeOut<f32>,
        c: &DecodeOut<f64>,
        at: &str,
        report: &mut Report,
    ) {
        let v = mrp(&g.ic);
        assert!(
            v.iter().all(|x| x.is_finite()),
            "a non-finite (m, r, p) on the GPU at {at}: {v:?}"
        );
        let d = &g.descriptor;
        let fields = [
            d.m0,
            d.m1,
            d.m2,
            d.q_mass,
            d.rho_mag,
            d.lambda_mag,
            d.rho_ratio,
            d.rho_angle,
            d.K_0,
            d.V_0,
            d.virial_ratio,
            d.r_min_pair_0,
        ];
        assert!(
            fields.iter().all(|x| !x.is_nan()),
            "a NaN in the GPU's descriptor at {at}: {d:?}"
        );
        assert!(
            d.rho_ratio.is_finite()
                || (d.rho_ratio.to_bits() == 0x7F80_0000 && d.lambda_mag == 0.0),
            "rho_ratio = {} with ‖λ̃‖ = {:e} at {at}",
            d.rho_ratio,
            d.lambda_mag
        );
        assert!(
            d.V_0.is_finite() || (d.V_0.to_bits() == 0xFF80_0000 && d.r_min_pair_0 == 0.0),
            "V_0 = {} with r_min = {:e} at {at}",
            d.V_0,
            d.r_min_pair_0
        );
        for (what, x) in [
            ("q_mass", d.q_mass),
            ("rho_mag", d.rho_mag),
            ("lambda_mag", d.lambda_mag),
            ("rho_angle", d.rho_angle),
            ("K_0", d.K_0),
            ("virial_ratio", d.virial_ratio),
            ("r_min_pair_0", d.r_min_pair_0),
        ] {
            assert!(x.is_finite(), "{what} = {x} on the GPU at {at}");
        }
        // dd_decoder §3.6's ranges.
        for (what, ok) in [
            ("q_mass in (0, 1]", d.q_mass > 0.0 && d.q_mass <= 1.0),
            (
                "rho_angle in (−π̂, π̂]",
                d.rho_angle > -PI_HAT && d.rho_angle <= PI_HAT,
            ),
            ("rho_mag ≥ 0", d.rho_mag >= 0.0),
            ("lambda_mag ≥ 0", d.lambda_mag >= 0.0),
            ("rho_ratio ≥ 0", d.rho_ratio >= 0.0),
            ("r_min_pair_0 ≥ 0", d.r_min_pair_0 >= 0.0),
            ("K_0 ≥ 0", d.K_0 >= 0.0),
            ("virial_ratio ≥ 0", d.virial_ratio >= 0.0),
            ("V_0 ≤ 0", d.V_0 <= 0.0),
        ] {
            assert!(ok, "the GPU's descriptor breaks {what} at {at}: {d:?}");
        }
        // Test 1 (dd_decoder §5) on the GPU's output.
        let m = [v[0], v[1], v[2]];
        let r = [[v[3], v[4]], [v[5], v[6]], [v[7], v[8]]];
        let p = [[v[9], v[10]], [v[11], v[12]], [v[13], v[14]]];
        let sum = (m[0] + m[1] + m[2] - 1.0).abs() / EPS;
        assert!(sum <= SUM_M_EPS, "Σm − 1 = {sum} eps at {at}");
        assert!(
            m.iter().all(|&x| x > 0.0 && x <= 1.0),
            "the masses {m:?} leave the simplex at {at}"
        );
        let size: f64 = (0..3).map(|i| m[i] * r[i][0].hypot(r[i][1])).sum();
        let com = [0, 1].map(|k| (0..3).map(|i| m[i] * r[i][k]).sum::<f64>());
        let e = com[0].hypot(com[1]) / (size * EPS);
        assert!(e <= COM_EPS, "the CoM is {e} eps of Σm‖r‖ at {at}");
        let inertia: f64 = (0..3)
            .map(|i| m[i] * (r[i][0].powi(2) + r[i][1].powi(2)))
            .sum();
        let e = (inertia - 1.0).abs() / EPS;
        assert!(e <= INERTIA_EPS, "I − 1 = {e} eps at {at}");
        let scale: f64 = p.iter().map(|q| q[0].hypot(q[1])).sum();
        for (k, s) in [0, 1].map(|k| (k, (p[0][k] + p[1][k] + p[2][k]).abs())) {
            let e = if scale == 0.0 {
                s / EPS
            } else {
                s / (scale * EPS)
            };
            assert!(e <= SUM_P_EPS, "Σp_{k} is {e} eps of Σ‖p‖ at {at}");
        }
        let m01 = g.ic.m[0] + g.ic.m[1];
        assert_eq!(
            g.degenerate == Some(Degenerate::M01Tiny),
            m01 < kernel::decode::mass::m01_epsilon::<f32>(),
            "M01_TINY is not exactly where M₀₁ = {m01:e} < ε_M01 at {at}: the tag is {:?}",
            g.degenerate
        );
        assert_eq!(
            g.degenerate, n.degenerate,
            "the GPU's tag is not the f32 decode's at {at}"
        );
        if g.degenerate != c.degenerate {
            report.tag_differs += 1;
        }
        for (k, ((a, b), w)) in v.iter().zip(mrp(&n.ic)).zip(mrp(&c.ic)).enumerate() {
            let e = error(*a, b);
            if e > report.backend {
                report.backend = e;
                report.backend_at = format!("value {k} at {at}");
            }
            let e64 = error(*a, w);
            if e64 > report.precision {
                report.precision = e64;
                report.precision_at = format!("value {k} at {at}");
            }
        }
    }

    fn run_saturated<V: DecodeVariant<Chart = Latent<f32>>>(h: &GpuHarness) -> Report {
        let batches = saturated();
        let (g, c) = (gpu::<V>(h, &batches), f64s::<V>(&batches));
        let n: Vec<DecodeOut<f32>> = batches
            .iter()
            .flat_map(|(chart, uv)| {
                uv.iter()
                    .map(|p| sample::<_, V::Links, f32>(chart, p[0], p[1]))
                    .collect::<Vec<_>>()
            })
            .collect();
        assert_eq!((g.len(), n.len()), (c.len(), c.len()));
        let mut report = Report::default();
        for (i, ((g, n), c)) in g.iter().zip(&n).zip(&c).enumerate() {
            check_saturated(g, n, c, &format!("{} sample {i}", V::ENTRY), &mut report);
        }
        println!(
        "{}: {} saturated samples; GPU against native f32: worst {:.2} eps ({}); GPU against f64: worst {:.2} eps \
         ({}); f32 and f64 tags differ at {}",
        V::ENTRY,
        g.len(),
        report.backend,
        report.backend_at,
        report.precision,
        report.precision_at,
        report.tag_differs
    );
        report
    }

    #[test]
    fn gpu_saturated_controls() {
        let h = harness();
        println!("adapter: {}", h.adapter_info());
        run_saturated::<LatentDefaults>(&h);
        run_saturated::<LatentStickBreaking>(&h);
    }

    negative_control!(
        gpu_saturated_controls,
        "a GPU output with a NaN in its momenta, as Metal's unclamped tanh gives, must fail",
        expected = "a non-finite (m, r, p) on the GPU",
        {
            let h = harness();
            let batches = saturated();
            let mut g = gpu::<LatentDefaults>(&h, &batches[..1]);
            let c = f64s::<LatentDefaults>(&batches[..1]);
            let n = g[0];
            g[0].ic.p[1][0] = f32::NAN;
            check_saturated(&g[0], &n, &c[0], "the NaN'd sample", &mut Report::default())
        }
    );

    // ── The operator's bound on the GPU ──────────────────────────────────────────────────────────────

    /// Past `tanh_sat`: Metal's onset 43.671875, the saturated magnitudes, and the bound itself, each signed.
    fn bound_arguments(t: f32) -> Vec<f32> {
        let past = [t, 20.5].into_iter().chain(MAGNITUDES);
        past.flat_map(|x| [x, -x]).collect()
    }

    /// Each of `ys`, §3.9's `tanh` operator at `xs`, all at or past `±t`: not NaN, in `[−1, 1]`, of its argument's sign
    /// and not 0 (`tanh` is 0 only at 0), and the operator's own bits at `±t`, since the clamp gives every argument past
    /// the bound the bound itself (dd_generation_root §3.9's definition).
    fn check_tanh_bound(t: f32, xs: &[f32], ys: &[f32]) {
        assert_eq!(xs.len(), ys.len(), "the operator's outputs");
        let at = |s: f32| {
            xs.iter()
                .zip(ys)
                .find(|(x, _)| **x == s)
                .map(|(_, y)| *y)
                .expect("the arguments hold ±tanh_sat")
        };
        let (hi, lo) = (at(t), at(-t));
        for (&x, &y) in xs.iter().zip(ys) {
            assert!(
            !y.is_nan() && y.abs() <= 1.0 && y * x.signum() > 0.0,
            "the GPU's tanh operator at {x:e} is {y:e} (bits {:#x}): not in [-1, 1] with its argument's sign",
            y.to_bits()
        );
            let want = if x > 0.0 { hi } else { lo };
            assert_eq!(
                y.to_bits(),
                want.to_bits(),
                "the GPU's tanh operator at {x:e} is not its value at the bound"
            );
        }
    }

    #[test]
    fn gpu_saturated_tanh_bound() {
        let h = harness();
        let t = tanh_sat::<f32>();
        let xs = bound_arguments(t);
        let ys = gpu_tanh(&h, &wgsl(), "stage_decode_link_tanh", &xs);
        println!(
            "adapter: {}; the operator at ±tanh_sat: {:?}",
            h.adapter_info(),
            &ys[..2]
        );
        check_tanh_bound(t, &xs, &ys);
    }

    negative_control!(
        gpu_saturated_tanh_bound,
        "the GPU's own tanh, unclamped, which Metal gives 0 at 43.671875, must fail",
        expected = "not in [-1, 1] with its argument's sign",
        {
            let h = harness();
            let t = tanh_sat::<f32>();
            let xs = bound_arguments(t);
            let mut ys = gpu_tanh(&h, &wgsl(), "stage_decode_link_tanh", &xs);
            ys[4] = 0.0;
            check_tanh_bound(t, &xs, &ys)
        }
    );

    // ── The GPU's own tanh against tanh_sat ───────────────────────────────────────────────────────────

    const TANH_WGSL: &str = r"
@group(0) @binding(0) var<storage, read> xs: array<f32>;
@group(0) @binding(1) var<storage, read_write> ys: array<f32>;

@compute @workgroup_size(64)
fn tanh_entry(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    if (i < arrayLength(&xs)) {
        ys[i] = tanh(xs[i]);
    }
}
";

    /// The GPU's `entry` in `wgsl`, one f32 in and one out per word, at each of `xs`, through the compute entry point's
    /// path (fast-math off, as the stage is built).
    fn gpu_tanh(h: &GpuHarness, wgsl: &str, entry: &str, xs: &[f32]) -> Vec<f32> {
        use wgpu::util::DeviceExt;
        let device = h.device();
        let kernel = pipeline(
            device,
            &ComputeShader {
                label: "tanh",
                wgsl,
                entry,
            },
            FastMath::default(),
        )
        .expect("the tanh probe's pipeline");
        let bytes = |w: &[f32]| w.iter().flat_map(|x| x.to_le_bytes()).collect::<Vec<u8>>();
        let input = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("tanh in"),
            contents: &bytes(xs),
            usage: wgpu::BufferUsages::STORAGE,
        });
        let output = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("tanh out"),
            contents: &bytes(&vec![f32::NAN; xs.len()]),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        });
        let size = output.size();
        let readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("tanh readback"),
            size,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bindings = kernel.bind(device, &[&[&input, &output]]).expect("bind");
        let mut encoder = device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_compute_pass(&Default::default());
            kernel.set(&mut pass, &bindings);
            pass.dispatch_workgroups((xs.len() as u32).div_ceil(64), 1, 1);
        }
        encoder.copy_buffer_to_buffer(&output, 0, &readback, 0, size);
        h.queue().submit([encoder.finish()]);
        let slice = readback.slice(..);
        slice.map_async(wgpu::MapMode::Read, |r| r.expect("map"));
        device
            .poll(wgpu::PollType::wait_indefinitely())
            .expect("poll");
        let view = slice.get_mapped_range().expect("range");
        let out = view
            .chunks_exact(4)
            .map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]]))
            .collect();
        drop(view);
        readback.unmap();
        out
    }

    /// The sweep: 0 to 200 in steps of 1/64, then 10³ … 10³⁸ and f32's largest, both signs.
    fn sweep() -> Vec<f32> {
        let mut xs: Vec<f32> = (0..=12_800).map(|i| i as f32 / 64.0).collect();
        xs.extend((3..=38).map(|e| 10f32.powi(e)));
        xs.push(f32::MAX);
        let neg: Vec<f32> = xs.iter().map(|x| -x).collect();
        xs.extend(neg);
        xs
    }

    /// Where `ys = tanh(xs)` on the GPU: `t` lies below the least `|x|` at which the GPU's `tanh` fails as Metal's was
    /// measured to (0, then NaN), a non-finite value or one not of its argument's sign, 0 included (`tanh`
    /// is odd and 0 only at 0), and at `±t` it has not failed. No accuracy factor is asserted: the is the
    /// decode's, on its own domain.
    fn check_tanh_window(t: f32, xs: &[f32], ys: &[f32]) {
        let fails = |x: f32, y: f32| x != 0.0 && (!y.is_finite() || y * x.signum() <= 0.0);
        let first_fail = xs
            .iter()
            .zip(ys)
            .filter(|&(&x, &y)| fails(x, y))
            .map(|(x, _)| x.abs())
            .fold(f32::INFINITY, f32::min);
        println!("tanh_sat = {t}; the GPU's tanh first fails at |x| = {first_fail}");
        assert!(
            t < first_fail,
            "tanh_sat = {t} is not below where this GPU's tanh fails, |x| = {first_fail}"
        );
        let at: Vec<_> = xs.iter().zip(ys).filter(|(x, _)| x.abs() == t).collect();
        assert!(
            at.iter().any(|(x, _)| **x > 0.0) && at.iter().any(|(x, _)| **x < 0.0),
            "the sweep holds ±tanh_sat"
        );
        for (&x, &y) in at {
            assert!(!fails(x, y), "the GPU's tanh({x}) = {y} fails");
        }
    }

    #[test]
    fn gpu_tanh_window() {
        let h = harness();
        println!("adapter: {}", h.adapter_info());
        let t = tanh_sat::<f32>();
        let mut xs = sweep();
        xs.extend([t, -t]);
        let ys = gpu_tanh(&h, TANH_WGSL, "tanh_entry", &xs);
        check_tanh_window(t, &xs, &ys);
    }

    negative_control!(
    gpu_tanh_window,
    "a GPU tanh that is 0 from 43.671875, as Metal's measured, against a bound of 50, must fail",
    expected = "is not below where this GPU's tanh fails",
    {
        let mut xs = sweep();
        xs.extend([50.0, -50.0]);
        let ys: Vec<f32> = xs
            .iter()
            .map(|&x| if x.abs() >= 43.671_875 { 0.0 } else { x.tanh() })
            .collect();
        check_tanh_window(50.0, &xs, &ys)
    }
);

    // ── The poles on the GPU ─────────────────────────────────────────────────────────────────

    /// Equal masses at `r`, momenta summing to 0.
    fn ic32(r: [[f32; 2]; 3]) -> Ic<f32> {
        let t = 1.0f32 / 3.0;
        Ic {
            m: [t, t, t],
            r,
            p: [[0.5, 0.0], [-0.25, 0.1], [-0.25, -0.1]],
        }
    }

    fn widen(ic: &Ic<f32>) -> Ic<f64> {
        Ic {
            m: ic.m.map(f64::from),
            r: ic.r.map(|v| v.map(f64::from)),
            p: ic.p.map(|v| v.map(f64::from)),
        }
    }

    /// The poles and a step off each: each pair coincident, all three, `‖λ̃‖ = 0` with `ρ̃ ≠ 0`, and with both 0.
    const COLLIDE: [[[f32; 2]; 3]; 4] = [
        [[0.25, 0.0], [0.25, 0.0], [0.0, 1.0]],
        [[0.25, 0.0], [-0.5, 0.0], [0.25, 0.0]],
        [[0.0, 1.0], [0.25, 0.5], [0.25, 0.5]],
        [[0.1, 0.2], [0.1, 0.2], [0.1, 0.2]],
    ];
    const NEAR: [[[f32; 2]; 3]; 3] = [
        [[0.25, 0.0], [0.25 + 1e-3, 0.0], [0.0, 1.0]],
        [[-0.5, 0.0], [0.5, 0.0], [0.0, 1e-3]],
        [[-0.5, 0.0], [0.5, 0.0], [0.0, 1e-15]],
    ];
    const LAMBDA0: [[[f32; 2]; 3]; 2] = [
        [[-0.5, 0.0], [0.5, 0.0], [0.0, 0.0]],
        [[0.0, 0.0], [0.0, 0.0], [0.0, 0.0]],
    ];

    /// The GPU's descriptors `gpu` of `COLLIDE`, `LAMBDA0`, `NEAR`, in that order, against the f64 descriptors of the same
    /// `(m, r, p)`.
    fn check_pole_bits(gpu: &[kernel::payload::ICDescriptor], factor: f64) {
        let all: Vec<[[f32; 2]; 3]> = COLLIDE
            .iter()
            .chain(&LAMBDA0)
            .chain(&NEAR)
            .copied()
            .collect();
        let cpu: Vec<_> = all
            .iter()
            .map(|r| describe::<f64>(&widen(&ic32(*r))))
            .collect();
        for (k, g) in gpu.iter().enumerate() {
            // The select follows the GPU's own divisor, on both sides.
            assert_eq!(
                g.rho_ratio.to_bits() == 0x7F80_0000,
                g.lambda_mag == 0.0,
                "IC {k}: rho_ratio = {} where the GPU's ‖λ̃‖ = {:e}",
                g.rho_ratio,
                g.lambda_mag
            );
            assert_eq!(
                g.V_0.to_bits() == 0xFF80_0000,
                g.r_min_pair_0 == 0.0,
                "IC {k}: V_0 = {} where the GPU's r_min = {:e}",
                g.V_0,
                g.r_min_pair_0
            );
            if g.V_0.to_bits() == 0xFF80_0000 {
                assert_eq!(
                    g.virial_ratio.to_bits(),
                    0,
                    "IC {k}: virial_ratio is not +0's bits"
                );
            }
        }
        for k in 0..COLLIDE.len() {
            assert_eq!(
                (gpu[k].V_0.to_bits(), cpu[k].V_0.to_bits()),
                (0xFF80_0000, 0xFFF0_0000_0000_0000),
                "collision {k}: V_0 is not −∞'s bits at both widths"
            );
            assert_eq!(
                (gpu[k].virial_ratio.to_bits(), cpu[k].virial_ratio.to_bits()),
                (0, 0),
                "collision {k}: virial_ratio"
            );
        }
        for k in COLLIDE.len()..COLLIDE.len() + LAMBDA0.len() {
            assert_eq!(
                (gpu[k].rho_ratio.to_bits(), cpu[k].rho_ratio.to_bits()),
                (0x7F80_0000, 0x7FF0_0000_0000_0000),
                "‖λ̃‖ = 0 at IC {k}: rho_ratio is not +∞'s bits at both widths"
            );
        }
        for k in COLLIDE.len() + LAMBDA0.len()..all.len() {
            let (g, c) = (&gpu[k], &cpu[k]);
            for (what, a, b) in [
                ("V_0", g.V_0, c.V_0),
                ("rho_ratio", g.rho_ratio, c.rho_ratio),
                ("virial_ratio", g.virial_ratio, c.virial_ratio),
            ] {
                let e = error(f64::from(a), b);
                assert!(
                    a.is_finite() && e <= factor,
                    "IC {k} off its pole: {what} = {a} on the GPU, {b} at f64 ({e:.1} eps)"
                );
            }
        }
    }

    fn pole_ics() -> Vec<Ic<f32>> {
        COLLIDE
            .iter()
            .chain(&LAMBDA0)
            .chain(&NEAR)
            .map(|r| ic32(*r))
            .collect()
    }

    #[test]
    fn gpu_pole_bits() {
        let h = harness();
        let gpu = describe_gpu(
            h.device(),
            h.queue(),
            &wgsl(),
            &pole_ics(),
            FastMath::default(),
        )
        .expect("describe");
        check_pole_bits(&gpu, factor());
    }

    negative_control!(
    gpu_pole_bits,
    "a descriptor whose V_0 at a collision is the most negative finite value, not −∞, must fail",
    expected = "V_0 = ",
    {
        let h = harness();
        let mut gpu = describe_gpu(
            h.device(),
            h.queue(),
            &wgsl(),
            &pole_ics(),
            FastMath::default(),
        )
        .expect("describe");
        gpu[0].V_0 = -f32::MAX;
        check_pole_bits(&gpu, factor())
    }
);

    // ── Edits reach the kernel through the uniform, and create no pipeline ───────────────────────────

    type Edit = (&'static str, fn(&mut Latent<f32>));

    const EDITS: [Edit; 8] = [
        ("pan", |c| c.z0[1] -= 0.3),
        ("zoom in", |c| {
            c.q1 = c.q1.map(|x| x * 0.25);
            c.q2 = c.q2.map(|x| x * 0.25)
        }),
        ("tilt", |c| c.q2[4] += 0.5),
        ("slice", |c| c.z0[7] += 0.6),
        ("slice back", |c| c.z0[7] -= 0.6),
        ("to the edge", |c| c.z0[6] = 2.0),
        ("swap plane", |c| core::mem::swap(&mut c.q1, &mut c.q2)),
        ("pan far", |c| c.z0[0] = -1.8),
    ];

    const POINTS: [[f32; 2]; 5] = [[0.5, 0.5], [0.1, 0.2], [0.9, 0.3], [0.2, 0.8], [0.7, 0.7]];

    /// After each edit, `run`'s decode of the chart is the f64 decode of the edited chart, value by value within
    /// `factor`, every decoded `|zₖ| ≤ 2` (the domain), and no pipeline was created since the first decode.
    fn check_edits(run: &mut dyn FnMut(&Latent<f32>) -> Vec<DecodeOut<f32>>, factor: f64) {
        let mut chart = Latent {
            z0: [0.2, 0.1, -0.3, 0.4, 0.0, 0.3, -0.2, 0.1],
            q1: [0.7, 0.0, 0.2, 0.0, 0.0, 0.0, 0.0, 0.0],
            q2: [0.0, 0.7, 0.0, 0.0, -0.2, 0.0, 0.0, 0.0],
        };
        let _ = run(&chart);
        let created = pipelines_created();
        for (what, edit) in EDITS {
            edit(&mut chart);
            let got = run(&chart);
            assert_eq!(
                pipelines_created(),
                created,
                "the {what} edit created a pipeline"
            );
            for [u, v] in POINTS {
                for k in 0..8 {
                    let z =
                        chart.z0[k] + (2.0 * u - 1.0) * chart.q1[k] + (2.0 * v - 1.0) * chart.q2[k];
                    assert!(
                        z.abs() <= 2.0,
                        "after the {what} edit, z_{k} = {z} leaves the factor's domain"
                    );
                }
            }
            let want = f64s::<LatentDefaults>(&[(chart, POINTS.to_vec())]);
            for (i, (g, c)) in got.iter().zip(&want).enumerate() {
                for (k, (a, b)) in mrp(&g.ic).iter().zip(mrp(&c.ic)).enumerate() {
                    let e = error(*a, b);
                    assert!(
                    e <= factor,
                    "after the {what} edit, point {i} value {k} is {e:.1} eps from the edited chart's f64 decode"
                );
                }
            }
        }
    }

    #[test]
    fn gpu_edits_reach_the_kernel() {
        let h = harness();
        let stage = DecodeStage::<LatentDefaults>::new(h.device(), &wgsl(), FastMath::default())
            .expect("the stage");
        check_edits(
            &mut |c| {
                stage
                    .run(h.device(), h.queue(), c, DecodeMode::Full, &POINTS)
                    .expect("the dispatch")
            },
            factor(),
        );
    }

    negative_control!(
        gpu_edits_reach_the_kernel,
        "a stage that keeps the first chart's uniform, ignoring the edits, must fail",
        expected = "from the edited chart's f64 decode",
        {
            let h = harness();
            let stage =
                DecodeStage::<LatentDefaults>::new(h.device(), &wgsl(), FastMath::default())
                    .expect("the stage");
            let mut first: Option<Latent<f32>> = None;
            check_edits(
                &mut |c| {
                    let kept = *first.get_or_insert(*c);
                    stage
                        .run(h.device(), h.queue(), &kept, DecodeMode::Full, &POINTS)
                        .expect("the dispatch")
                },
                factor(),
            )
        }
    );

    // ── DECODE_MODE on the GPU: bit 0 of the flags word ─────────────────────────────────────────────────────────────

    /// Under each flags word, the kernel writes every sample, bit for bit the decode under 0, where the `DECODE_MODE` bit
    /// `mode` (bit 0) is 0, and writes nothing where it is 1 (a patch is expanded on the CPU), whatever the other 31 bits
    /// are.
    fn check_flags(mode: u32, words: &[u32]) {
        let h = harness();
        let stage = DecodeStage::<LatentDefaults>::new(h.device(), &wgsl(), FastMath::default())
            .expect("the stage");
        let chart = Latent {
            z0: [0.3, -0.1, 0.2, 0.0, -0.4, 0.1, 0.2, -0.2],
            q1: [0.5; 8],
            q2: [-0.25; 8],
        };
        let full = stage
            .dispatch(h.device(), h.queue(), &chart, 0, &POINTS)
            .expect("the dispatch");
        assert!(full.tags.iter().all(|&t| t != UNWRITTEN));
        let nan = f32::NAN.to_bits();
        for &w in words {
            let got = stage
                .dispatch(h.device(), h.queue(), &chart, w, &POINTS)
                .expect("the dispatch");
            if w & mode == 0 {
                assert_eq!(
                    got, full,
                    "flags {w:#010x}, bit 0 clear: not the full decode"
                );
            } else {
                assert!(
                    got.tags.iter().all(|&t| t == UNWRITTEN)
                        && got.ic.iter().chain(&got.descriptors).all(|&x| x == nan),
                    "flags {w:#010x}, bit 0 set: the kernel wrote"
                );
            }
        }
    }

    #[test]
    fn gpu_decode_mode_bit0() {
        check_flags(
            1,
            &[
                0,
                1,
                2,
                3,
                0xFFFF_FFFE,
                0xFFFF_FFFF,
                0x8000_0000,
                0x8000_0001,
                0x0000_0100,
                0xDEAD_BEEE,
                0xDEAD_BEEF,
            ],
        );
    }

    negative_control!(
        gpu_decode_mode_bit0,
        "a check told that bit 1 is DECODE_MODE must fail on the real kernel",
        expected = "bit 0 set: the kernel wrote",
        check_flags(2, &[0, 2])
    );

    // ── The link set is baked per variant ─────────────────────────────────────────────

    /// The worst of `g`'s `(m, r, p)` values' differences from `c`'s, in f32 eps (the gate's measure).
    fn worst_eps(g: &DecodeOut<f32>, c: &DecodeOut<f64>) -> f64 {
        mrp(&g.ic)
            .iter()
            .zip(mrp(&c.ic))
            .map(|(x, y)| error(*x, y))
            .fold(0.0, f64::max)
    }

    /// The same chart and points through the two entries: they differ; each sample is nearer its own selection's f64
    /// decode than the other selection's; and the defaults' is within `factor` of theirs (the domain is the
    /// defaults at `|zₖ| ≤ 2`, which `interior` stays in; the corpus gives `stick_breaking` no factor).
    fn check_variants(a: &[DecodeOut<f32>], b: &[DecodeOut<f32>], batches: &[Batch], factor: f64) {
        let (fa, fb) = (
            f64s::<LatentDefaults>(batches),
            f64s::<LatentStickBreaking>(batches),
        );
        assert_ne!(
            a.iter().map(|o| o.ic).collect::<Vec<_>>(),
            b.iter().map(|o| o.ic).collect::<Vec<_>>(),
            "the two variants decode alike: the link set is not baked"
        );
        for (name, g, own, other) in [("defaults", a, &fa, &fb), ("stick_breaking", b, &fb, &fa)] {
            for (i, ((g, c), o)) in g.iter().zip(own.iter()).zip(other.iter()).enumerate() {
                let (e, f) = (worst_eps(g, c), worst_eps(g, o));
                assert!(
                e < f,
                "the {name} entry at sample {i} is {e:.1} eps from its selection's f64 decode, {f:.1} from the other's"
            );
            }
        }
        for (i, (g, c)) in a.iter().zip(&fa).enumerate() {
            for (k, (x, y)) in mrp(&g.ic).iter().zip(mrp(&c.ic)).enumerate() {
                let e = error(*x, y);
                assert!(
                e <= factor,
                "the defaults entry at sample {i}, value {k}: {e:.1} eps from its selection's f64 decode"
            );
            }
        }
    }

    fn variant_batches() -> Vec<Batch> {
        interior(Fuzz {
            seed: 606,
            charts: 4,
            per_chart: 32,
        })
    }

    #[test]
    fn gpu_variants_baked() {
        let h = harness();
        let batches = variant_batches();
        let a = gpu::<LatentDefaults>(&h, &batches);
        let b = gpu::<LatentStickBreaking>(&h, &batches);
        check_variants(&a, &b, &batches, factor());
    }

    negative_control!(
        gpu_variants_baked,
        "the defaults' output passed off as stick_breaking's must fail",
        expected = "the two variants decode alike",
        {
            let h = harness();
            let batches = variant_batches();
            let a = gpu::<LatentDefaults>(&h, &batches);
            check_variants(&a, &a, &batches, factor())
        }
    );

    // ── The gate ─────────────────────────────────────────────────────────────────────────────────────

    /// The checked-in input `name`, without its `"expected"`, which must be `want`: the runner's own outcome for it.
    fn fixture(name: &str, want: &str) -> Input {
        let text = std::fs::read_to_string(root().join("fixtures/gates/decode-f32-eps").join(name))
            .expect(name);
        let mut v: serde_json::Value = serde_json::from_str(&text).expect("JSON");
        let expected = v
            .as_object_mut()
            .and_then(|o| o.remove("expected"))
            .expect("an expected outcome");
        assert_eq!(expected, want, "{name} does not expect {want}");
        serde_json::from_value(v).expect("a decode-f32-eps input")
    }

    /// The device and the defaults' decode stage every judgement below runs on. Don't give each judgement its own:
    /// opening the device and compiling the stage is most of a judgement's time, and a test judges a dozen times.
    fn judged_on() -> &'static (GpuHarness, DecodeStage<LatentDefaults>) {
        static ON: std::sync::OnceLock<(GpuHarness, DecodeStage<LatentDefaults>)> =
            std::sync::OnceLock::new();
        ON.get_or_init(|| {
            let h = harness();
            let stage =
                DecodeStage::<LatentDefaults>::new(h.device(), &wgsl(), FastMath::default())
                    .expect("the stage");
            (h, stage)
        })
    }

    /// `input` judged against `config` on the shared device.
    fn judge(config: &GateConfig, name: &str, input: &Input) -> validation::gate::GateReport {
        let (h, stage) = judged_on();
        DecodeF32EpsGate::judge_on(config, name, input, h, stage).expect("judged")
    }

    /// The checked-in perturbed input fails the gate; the interior passes it.
    fn check_fixtures(perturbed: &Input, interior: &Input) {
        let c = config();
        let bad = judge(&c, "perturbed.json", perturbed);
        assert_eq!(
            bad.verdict,
            Verdict::Fail,
            "the perturbed input passed the gate"
        );
        let good = judge(&c, "interior.json", interior);
        assert_eq!(good.verdict, Verdict::Pass, "the interior failed the gate");
    }

    #[test]
    fn gate_perturbed_fails() {
        check_fixtures(
            &fixture("perturbed.json", "fail"),
            &fixture("interior.json", "pass"),
        );
    }

    negative_control!(
        gate_perturbed_fails,
        "the perturbed input without its perturbation must fail the check",
        expected = "the perturbed input passed the gate",
        {
            let mut p = fixture("perturbed.json", "fail");
            p.perturb = None;
            check_fixtures(&p, &fixture("interior.json", "pass"))
        }
    );

    /// A smaller interior.
    fn small() -> Input {
        Input {
            description: "test".to_owned(),
            points: Points::Interior(Fuzz {
                seed: 11,
                charts: 8,
                per_chart: 64,
            }),
            perturb: None,
            recorded: None,
        }
    }

    /// The worst eps the gate reports for `input` (its first scatter line after the adapter's).
    fn worst(input: &Input, threshold: f64) -> (Verdict, f64) {
        let mut c = config();
        c.threshold.value = threshold;
        let r = judge(&c, "test", input);
        let line = r
            .scatter
            .iter()
            .find(|l| l.starts_with("worst "))
            .expect("the worst line")
            .clone();
        let eps: f64 = line["worst ".len()..]
            .split_whitespace()
            .next()
            .and_then(|s| s.parse().ok())
            .expect("a number");
        (r.verdict, eps)
    }

    /// The verdict turns at the threshold: at the measured worst, scaled by `at`, it passes; just below it, fails; and a
    /// perturbation of any one latent component by 10⁻² fails at the proposed factor.
    fn check_turn(at: f64) {
        let (_, w) = worst(&small(), factor());
        assert!(w > 0.0, "the measurement is 0");
        // The report prints two decimals: allow for the rounding.
        let (pass, _) = worst(&small(), (w + 0.005) * at);
        assert_eq!(
            pass,
            Verdict::Pass,
            "the gate fails at its measured worst {w}"
        );
        let (fail, _) = worst(&small(), (w - 0.005) * 0.99);
        assert_eq!(
            fail,
            Verdict::Fail,
            "the gate passes below its measured worst {w}"
        );
        for component in 0..8 {
            let mut p = small();
            p.perturb = Some(Perturb {
                component,
                by: 1e-2,
            });
            let (v, e) = worst(&p, factor());
            assert_eq!(
                v,
                Verdict::Fail,
                "z₀[{component}] moved by 10⁻² passes the gate ({e} eps)"
            );
        }
    }

    #[test]
    fn gate_turns_at_threshold() {
        check_turn(1.0);
    }

    negative_control!(
        gate_turns_at_threshold,
        "a threshold 2 % under the measured worst must fail the pass side",
        expected = "the gate fails at its measured worst",
        check_turn(0.98)
    );
}
