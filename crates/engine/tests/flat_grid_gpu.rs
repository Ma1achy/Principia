//! The flat grid on a GPU (`engine::flat_grid`, `kernel::stage::survey`): the survey's march against the CPU's march of
//! the same records, the march in place and its gate across dispatches, the word buffer's separability, and the resolve
//! pass's one write. The GPU is the harness's (`validation::gpu::GpuHarness`): lavapipe in CI.
//!
//! **The CPU arm** is the same kernel function, `kernel::stage::survey::march`, at f32 on the CPU, on the very records
//! the GPU reads. A difference is the arithmetic's or the shader compiler's.
//!
//! **The criteria, fixed before any run** (parity contract §2, §4). A march is Tier S: chaos amplifies a one-ulp
//! difference, so a grid's labels and final states are reported, never asserted. What blocks:
//! - mechanics: every slot of a sample to march is written, and a slot the host wrote `decode_failed` keeps every
//!   word;
//! - Tier N at `t = 0`, non-amplifying: each marched sample's `E_0` and `Lz_0` within `1e-6·max(1, |x|)` of the
//!   CPU's, the contract's starting tolerance for the monitored invariants at `t = 0`;
//! - Tier L/S on non-chaotic fixtures, short horizon (`T = 1`): the figure-eight and a hierarchical triple (inner
//!   binary well inside, third body far out), each `state` and `detail` exactly the CPU's, `t_end_step` exactly the
//!   CPU's, and the final `(r, p)` within `1e-5·max(1, |x|)` per component, twenty times the largest difference
//!   measured on lavapipe;
//! - the gate: a second dispatch leaves every finished slot's words as the first left them;
//! - the slot's words at `k_stop = 0`, no step taken so nothing amplifies: every word exactly the CPU's (the shared
//!   `closure_step`/`_reserved` word among them, packed differently on the GPU) but `E_0`, held to Tier N, and
//!   `_nhat_lag_0`, held to [`n0_bound`]: the shape point's first component is a chain of four divisions and sums of
//!   products, which WGSL bounds at 2.5 ulp where the CPU's are correctly rounded and which a backend may fuse.
//!
//! **Domain** (pitfalls §10): one frame of one plane at `T = 1`, on this machine's GPU backend.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Instant;

use engine::contract::fast_math::FastMath;
use engine::contract::sim_config::{Horizon, SimConfig, Window};
use engine::field::latent;
use engine::first_slice::{narrow, uniforms, MarchKey, Quad};
use engine::flat_grid::{survey_uniforms, FlatGrid, Slots, Survey, SurveyPipelines};
use kernel::chart::Latent;
use kernel::decode::Ic;
use kernel::payload::{
    sd_detail, sd_is_finished, sd_state, tm_t_end_step, SimStateBase, STATE_DECODE_FAILED,
};
use kernel::stage::survey::{
    load_state, march, read_record, record_words, state_words, SurveyUniforms,
};
use validation::gpu::GpuHarness;
use validation::negative_control;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn modules() -> engine::variants::ModuleLoader {
    engine::variants::ModuleLoader::from_dir(root().join("target/spirv"))
}

fn wgsl() -> String {
    std::fs::read_to_string(root().join("target/spirv/survey.wgsl"))
        .expect("target/spirv/survey.wgsl: run `cargo xtask build-kernel` first")
}

/// The one device of this process, and its survey pipelines: a pipeline is a shader compile of minutes on lavapipe, so
/// every test in the process shares each entry's, created by the first test that dispatches it.
fn harness() -> &'static GpuHarness {
    static HARNESS: OnceLock<GpuHarness> = OnceLock::new();
    HARNESS.get_or_init(|| GpuHarness::new().unwrap_or_else(|e| panic!("{e}")))
}

fn pipelines() -> &'static SurveyPipelines {
    static PIPELINES: OnceLock<SurveyPipelines> = OnceLock::new();
    PIPELINES.get_or_init(|| {
        SurveyPipelines::new(harness().device(), &wgsl(), modules(), FastMath::default())
            .unwrap_or_else(|e| panic!("{e}"))
    })
}

/// The horizon: short, so a march stays near its pre-divergence stretch, and lavapipe marches a grid in seconds.
const T: f64 = 1.0;

/// The landings to `k`'s horizon: what a record's stop index counts.
#[cfg(feature = "controls")]
fn landings(k: &MarchKey) -> u32 {
    kernel::driver::march::LoopUniforms::defaults(&k.loop_values).landings
}

fn key() -> MarchKey {
    uniforms(T).unwrap_or_else(|e| panic!("{e}"))
}

/// The plane the CPU field's tests sample (`tests/pool.rs`), on its `z_α × z_β` axes, at zero tilts.
fn sim() -> SimConfig {
    let e = |k: usize| {
        let mut q = [0.0f32; 8];
        q[k] = 1.0;
        q
    };
    let quad = Quad {
        chart: Latent {
            z0: [0.180, 0.410, 0.0, -0.227, 0.0, 0.312, 0.333, 0.333].map(|x: f64| x as f32),
            q1: e(0),
            q2: e(1),
        },
        window: Window::SQUARE,
        size: [1, 1],
    };
    SimConfig {
        horizon: Horizon::at(T),
        ..quad.sim_key()
    }
}

/// The grid at depth 1, four quads of 64 samples, and its records.
fn grid() -> (FlatGrid, Slots) {
    let g = FlatGrid::new(1);
    let s = sim();
    let k = key();
    let slots = g
        .latent_records(
            &latent(&s),
            Window::SQUARE,
            &s,
            k.radius,
            k.loop_values.horizon_steps,
        )
        .unwrap_or_else(|e| panic!("{e}"));
    (g, slots)
}

/// The GPU's slots after one frame of `copies` copies beside copy 0, the word buffer bound where `words`, and the
/// frame's wall time.
fn gpu_frame(
    h: &GpuHarness,
    g: &FlatGrid,
    slots: &Slots,
    copies: u32,
    words: bool,
) -> (Survey, Vec<u32>, f64) {
    let p = pipelines();
    let s =
        Survey::new(h.device(), g, &key(), copies, slots, words).unwrap_or_else(|e| panic!("{e}"));
    let t = Instant::now();
    s.run(h.device(), h.queue(), p)
        .unwrap_or_else(|e| panic!("{e}"));
    let out = s
        .states(h.device(), h.queue())
        .unwrap_or_else(|e| panic!("{e}"));
    let dt = t.elapsed().as_secs_f64();
    (s, out, dt)
}

/// The CPU's slots for `slots`: each unfinished slot marched from its record by the same kernel function, the rest
/// as written.
fn cpu_frame(slots: &Slots, u: &SurveyUniforms) -> Vec<u32> {
    let k = key();
    let mut out = slots.states.clone();
    for i in 0..slots.len() {
        let at = i * state_words();
        let s = load_state(&out, at);
        if !sd_is_finished(s.packed_a) {
            let (ic, k_stop) = read_record(&slots.records, i * record_words());
            let m = march(&ic, k_stop, u, &k.loop_values.thresholds);
            kernel::stage::survey::store_state(&mut out, at, &m);
        }
    }
    out
}

fn close(a: f32, b: f32, rel: f32) -> bool {
    (a - b).abs() <= rel * a.abs().max(1.0)
}

/// The blocking checks on a grid (the module's note), and the report of the rest; `shift` compares GPU sample `i`
/// with CPU sample `i + shift`, 0 for the check itself.
fn check_grid(h: &GpuHarness, shift: usize) -> String {
    let (g, slots) = grid();
    let u = survey_uniforms(&key(), g.samples() as u32).expect("the survey uniform");
    let (_, gpu, dt) = gpu_frame(h, &g, &slots, 0, false);
    let t = Instant::now();
    let cpu = cpu_frame(&slots, &u);
    let cpu_dt = t.elapsed().as_secs_f64();
    let n = g.samples();
    let (mut marched, mut same_class, mut same_end, mut bitwise) = (0, 0, 0, 0);
    let mut worst_state = 0f32;
    for i in 0..n {
        let at = i * state_words();
        let before = load_state(&slots.states, at);
        let gs = load_state(&gpu, at);
        let cs = load_state(&cpu, ((i + shift) % n) * state_words());
        if sd_state(before.packed_a) == STATE_DECODE_FAILED {
            assert_eq!(
                &gpu[at..at + state_words()],
                &slots.states[at..at + state_words()],
                "sample {i}: a decode_failed slot was rewritten"
            );
            continue;
        }
        marched += 1;
        assert!(gs != before, "sample {i}: the slot was not written");
        assert!(
            close(gs.E_0, cs.E_0, 1e-6) && close(gs.Lz_0, cs.Lz_0, 1e-6),
            "sample {i}: E_0 or Lz_0 at t = 0 off the CPU's: GPU ({}, {}), CPU ({}, {})",
            gs.E_0,
            gs.Lz_0,
            cs.E_0,
            cs.Lz_0
        );
        same_class += usize::from(
            (sd_state(gs.packed_a), sd_detail(gs.packed_a))
                == (sd_state(cs.packed_a), sd_detail(cs.packed_a)),
        );
        same_end += usize::from(tm_t_end_step(gs.times) == tm_t_end_step(cs.times));
        bitwise += usize::from(gpu[at..at + state_words()] == cpu[at..at + state_words()]);
        for (a, b) in
            gs.r.iter()
                .flatten()
                .chain(gs.p.iter().flatten())
                .zip(cs.r.iter().flatten().chain(cs.p.iter().flatten()))
        {
            worst_state = worst_state.max((a - b).abs() / a.abs().max(1.0));
        }
    }
    let mut states = [0usize; 8];
    for i in 0..n {
        states[sd_state(load_state(&gpu, i * state_words()).packed_a) as usize & 7] += 1;
    }
    format!(
        "GPU states by code 0..7: {states:?}; flat grid on {:?} ({}), T = {T}, {n} samples in {} quads: {marched} marched; class agrees on {same_class}, \
         t_end_step on {same_end}, every word on {bitwise}; largest final (r, p) difference {worst_state:.3e} of \
         max(1, |x|); GPU frame {dt:.3} s, CPU arm {cpu_dt:.3} s",
        h.adapter_info().backend,
        h.adapter_info().name,
        g.quads.len()
    )
}

#[test]
fn flat_grid_gpu_agrees_with_the_cpu_at_t0() {
    let h = harness();
    eprintln!("{}", check_grid(h, 0));
}

negative_control!(
    flat_grid_gpu_agrees_with_the_cpu_at_t0,
    "the CPU's samples compared one along",
    expected = "at t = 0 off the CPU's",
    {
        let h = harness();
        check_grid(h, 1);
    }
);

/// The grid's records with `k_stop = 0`: the sample at `t = 0`, its detectors run on the IC and no step taken.
fn grid_at_t0() -> (FlatGrid, Slots) {
    let g = FlatGrid::new(1);
    let s = sim();
    let k = key();
    let slots = g
        .latent_records(&latent(&s), Window::SQUARE, &s, k.radius, 0)
        .unwrap_or_else(|e| panic!("{e}"));
    (g, slots)
}

/// The slot word that holds `E_0`, the one word the GPU's rounding moves at `t = 0` (one ulp on 9 of 256 samples on
/// lavapipe).
const E_0_WORD: usize = std::mem::offset_of!(SimStateBase, E_0) / 4;

/// The slot word that holds `_nhat_lag_0`, `n̂₀(0) = (a − b)/(a + b)` of `kernel::shape::shape` at the IC.
const N0_WORD: usize = std::mem::offset_of!(SimStateBase, _nhat_lag_0) / 4;

/// One ulp's relative size ceiling, `2⁻²³`: `ulp(x) ≤ 2⁻²³·|x|` for a normal f32.
const ULP: f64 = 1.0 / 8_388_608.0;

/// `x·y + z·w` as a backend may evaluate it: `fused` 0 rounds both products, 1 fuses the first (`fma(x, y, z·w)`), 2
/// the second (`fma(z, w, x·y)`).
fn sum2(fused: u32, x: f32, y: f32, z: f32, w: f32) -> f32 {
    match fused {
        0 => x * y + z * w,
        1 => x.mul_add(y, z * w),
        _ => z.mul_add(w, x * y),
    }
}

/// `n̂₀` of `kernel::shape::shape` in its operation order, with `div` for each of its four divisions: `μ_ρ = m₀m₁/M₀₁`,
/// the pair's centre of mass `(m₀r₀ + m₁r₁)/M₀₁` in `x` and `y`, and `(a − b)/(a + b)`; and with `fused` for every sum of
/// two products ([`sum2`]).
fn n0_with(ic: &Ic<f32>, fused: u32, div: &mut dyn FnMut(f32, f32) -> f32) -> f32 {
    let (m, r) = (ic.m, ic.r);
    let m01 = m[0] + m[1];
    let mu_rho = div(m[0] * m[1], m01);
    let mu_lambda = m[2] * m01;
    let rho = [r[1][0] - r[0][0], r[1][1] - r[0][1]];
    let r01 = [
        div(sum2(fused, m[0], r[0][0], m[1], r[1][0]), m01),
        div(sum2(fused, m[0], r[0][1], m[1], r[1][1]), m01),
    ];
    let lambda = [r[2][0] - r01[0], r[2][1] - r01[1]];
    let a = mu_rho * sum2(fused, rho[0], rho[0], rho[1], rho[1]);
    let b = mu_lambda * sum2(fused, lambda[0], lambda[0], lambda[1], lambda[1]);
    div(a - b, a + b)
}

/// The most `_nhat_lag_0` can differ between the GPU and the CPU at the IC `ic`, first order in the arithmetic's
/// relative errors, in units of the value. `n₀ = (a − b)/(a + b)`, `a = μ_ρ‖ρ‖²`, `b = μ_λ‖λ‖²`, so `n₀` moves by
/// `c·δa/a` and `c·δb/b`, with `c = 2ab/(a + b)² ≤ ½`, and by its own division's error.
/// - Each division is within 2.5 ulp on the GPU (WGSL, "Floating Point Accuracy": `x/y` for `|y|` in `[2⁻¹²⁶, 2¹²⁶]`)
///   and 0.5 ulp on the CPU: its two results differ by at most `3·ULP` relative.
/// - A sum of two products, fused or not, differs by one rounding of its terms, `0.5·ULP` of the larger partial result:
///   relative to the sum for the non-negative `ρₓ² + ρ_y²` and `λₓ² + λ_y²`, but absolute, in the terms, for the centre
///   of mass's numerator `m₀r₀ₖ + m₁r₁ₖ`, which cancels when the bodies are on opposite sides of the origin.
/// - `δa/a`: `μ_ρ`'s division (`3·ULP`) and the sum `ρₓ² + ρ_y²` (`0.5·ULP`).
/// - `δb/b`: `λ = r₂ − r₀₁` inherits each component of `r₀₁`: its division (`3·ULP·|r₀₁ₖ|`) and its numerator
///   (`0.5·ULP·(m₀|r₀ₖ| + m₁|r₁ₖ|)/M₀₁`), so `‖δλ‖` is the norm of those, and `‖λ‖²` doubles the relative error, plus its
///   own sum's `0.5·ULP`.
/// - The final division: `3·ULP·|n₀|`.
///
/// `a`, `b` and `λ` are those of the f64 evaluation of the same f32 inputs. Second order terms, `ULP²`, are dropped.
fn n0_bound(ic: &Ic<f32>) -> f64 {
    let m = ic.m.map(f64::from);
    let r = ic.r.map(|v| v.map(f64::from));
    let m01 = m[0] + m[1];
    let mu_rho = m[0] * m[1] / m01;
    let mu_lambda = m[2] * m01;
    let rho = [r[1][0] - r[0][0], r[1][1] - r[0][1]];
    let r01 = [
        (m[0] * r[0][0] + m[1] * r[1][0]) / m01,
        (m[0] * r[0][1] + m[1] * r[1][1]) / m01,
    ];
    let lambda = [r[2][0] - r01[0], r[2][1] - r01[1]];
    let norm = |v: [f64; 2]| v[0].hypot(v[1]);
    let a = mu_rho * norm(rho).powi(2);
    let b = mu_lambda * norm(lambda).powi(2);
    let n0 = (a - b) / (a + b);
    let c = 2.0 * a * b / ((a + b) * (a + b));
    let d_lambda = [0, 1].map(|k| {
        3.0 * ULP * r01[k].abs() + 0.5 * ULP * (m[0] * r[0][k].abs() + m[1] * r[1][k].abs()) / m01
    });
    let da = 3.5 * ULP;
    let db = 2.0 * norm(d_lambda) / norm(lambda) + 0.5 * ULP;
    c * (da + db) + 3.0 * ULP * n0.abs()
}

/// Every slot of a `k_stop = 0` frame against the CPU's, word by word: nothing amplifies, so every word agrees exactly,
/// the word `closure_step` and `_reserved` share (packed as one `u32` on the GPU) among them, but `E_0`, held to Tier N,
/// `1e-6·max(1, |x|)`, and `_nhat_lag_0`, held to [`n0_bound`]. `shift` as in [`check_grid`].
fn check_t0_words(h: &GpuHarness, shift: usize) -> String {
    let (g, slots) = grid_at_t0();
    let u = survey_uniforms(&key(), g.samples() as u32).expect("the survey uniform");
    let (_, gpu, _) = gpu_frame(h, &g, &slots, 0, false);
    let cpu = cpu_frame(&slots, &u);
    let n = g.samples();
    let mut bitwise = 0;
    // Which words differ, over the samples: (how many, the largest difference of their bit patterns).
    let mut per_word = vec![(0usize, 0u32); state_words()];
    for i in 0..n {
        let at = i * state_words();
        let cat = ((i + shift) % n) * state_words();
        for w in 0..state_words() {
            let (a, b) = (gpu[at + w], cpu[cat + w]);
            if w == E_0_WORD {
                let (x, y) = (f32::from_bits(a), f32::from_bits(b));
                assert!(
                    a == b || close(x, y, 1e-6),
                    "sample {i}: E_0 at k_stop = 0 off the CPU's: GPU {x}, CPU {y}"
                );
            } else if w == N0_WORD {
                let (x, y) = (f32::from_bits(a), f32::from_bits(b));
                let (ic, _) = read_record(&slots.records, i * record_words());
                let bound = n0_bound(&ic);
                assert!(
                    a == b || f64::from((x - y).abs()) <= bound,
                    "sample {i}: _nhat_lag_0 (word {w}) at k_stop = 0 off the CPU's by more than {bound:e}: GPU {x}, CPU {y}"
                );
            } else {
                assert_eq!(a, b, "sample {i}: word {w} at k_stop = 0 off the CPU's");
            }
        }
        bitwise += usize::from(gpu[at..at + state_words()] == cpu[at..at + state_words()]);
        for (w, tally) in per_word.iter_mut().enumerate() {
            let (a, b) = (gpu[at + w], cpu[cat + w]);
            if a != b {
                tally.0 += 1;
                tally.1 = tally.1.max(a.abs_diff(b));
            }
        }
    }
    let differing: Vec<String> = per_word
        .iter()
        .enumerate()
        .filter(|(_, t)| t.0 > 0)
        .map(|(w, t)| {
            format!(
                "word {w}: {} samples, largest bit-pattern difference {}",
                t.0, t.1
            )
        })
        .collect();
    format!(
        "k_stop = 0 frame: {n} samples, every word equal on {bitwise}; {}",
        differing.join("; ")
    )
}

#[test]
fn flat_grid_gpu_slot_words_at_k_stop_0() {
    let h = harness();
    eprintln!("{}", check_t0_words(h, 0));
}

negative_control!(
    flat_grid_gpu_slot_words_at_k_stop_0,
    "the CPU's samples compared one along",
    expected = "at k_stop = 0 off the CPU's",
    {
        let h = harness();
        check_t0_words(h, 1);
    }
);

/// `n̂₀` with every division of [`n0_with`] off by `±2·ULP` relative before its f32 rounding (which adds at most
/// 0.5 ulp: 2.5 ulp in all, WGSL's bound), `signs` choosing each one's direction, and its sums of products fused as
/// `fused` says; `scale` widens the division error.
fn n0_off(ic: &Ic<f32>, fused: u32, signs: u32, scale: f64) -> f32 {
    let mut k = 0;
    n0_with(ic, fused, &mut |a, b| {
        let s = if signs >> k & 1 == 1 { 1.0 } else { -1.0 };
        k += 1;
        (f64::from(a) / f64::from(b) * (1.0 + s * scale * 2.0 * ULP)) as f32
    })
}

/// The widest `|n̂₀(GPU) − n̂₀(CPU)|` over the grid's records, every direction of the four divisions' errors and every
/// fusing of the sums of products, at `scale` times WGSL's 2.5 ulp, against [`n0_bound`]: the ratio of the largest
/// difference to its sample's bound, and how many samples have a cancelling centre-of-mass numerator
/// (`m₀|r₀ₖ| + m₁|r₁ₖ|` over `|m₀r₀ₖ + m₁r₁ₖ|` above 4).
fn worst_n0_ratio(scale: f64) -> (f64, usize) {
    let (_, slots) = grid_at_t0();
    let (mut worst, mut cancelling) = (0.0f64, 0);
    for i in 0..slots.len() {
        let (ic, _) = read_record(&slots.records, i * record_words());
        let cpu = n0_with(&ic, 0, &mut |a, b| a / b);
        for fused in 0..3 {
            for signs in 0..16 {
                let d = f64::from((n0_off(&ic, fused, signs, scale) - cpu).abs());
                worst = worst.max(d / n0_bound(&ic));
            }
        }
        let (m, r) = (ic.m.map(f64::from), ic.r.map(|v| v.map(f64::from)));
        cancelling += usize::from((0..2).any(|k| {
            (m[0] * r[0][k].abs() + m[1] * r[1][k].abs())
                > 4.0 * (m[0] * r[0][k] + m[1] * r[1][k]).abs()
        }));
    }
    (worst, cancelling)
}

#[test]
fn flat_grid_gpu_n0_bound_holds_for_wgsl_division() {
    let (ratio, cancelling) = worst_n0_ratio(1.0);
    eprintln!(
        "largest |n̂₀ difference| / bound over the grid, divisions at 2.5 ulp, sums fused three ways: {ratio:.3}; \
         {cancelling} samples with a cancelling numerator"
    );
    assert!(
        ratio <= 1.0,
        "a division within WGSL's 2.5 ulp moves n̂₀ by more than n0_bound: ratio {ratio}"
    );
}

negative_control!(
    flat_grid_gpu_n0_bound_holds_for_wgsl_division,
    "divisions 40 times WGSL's 2.5 ulp must exceed the bound",
    expected = "moves n̂₀ by more than n0_bound",
    {
        let (ratio, _) = worst_n0_ratio(40.0);
        assert!(
            ratio <= 1.0,
            "a division within WGSL's 2.5 ulp moves n̂₀ by more than n0_bound: ratio {ratio}"
        );
    }
);

/// A hierarchical triple: an inner equal-mass binary on a near-circular orbit, a light third body far out at rest
/// relative to the binary's centre of mass, so nothing amplifies over a short horizon. In the canonical frame (CoM at
/// rest).
fn hierarchy() -> Ic<f64> {
    let m: [f64; 3] = [0.45, 0.45, 0.1];
    let a: f64 = 0.2;
    // The binary's relative circular speed, `√(G (m₀ + m₁) / a)`.
    let v = ((m[0] + m[1]) / a).sqrt();
    let mut ic = Ic {
        m,
        r: [[-a / 2.0, 0.0], [a / 2.0, 0.0], [3.0, 0.0]],
        p: [[0.0, -m[0] * v / 2.0], [0.0, m[1] * v / 2.0], [0.0, 0.0]],
    };
    let total: f64 = m.iter().sum();
    let com = [0, 1].map(|k| (0..3).map(|j| m[j] * ic.r[j][k]).sum::<f64>() / total);
    for r in &mut ic.r {
        r[0] -= com[0];
        r[1] -= com[1];
    }
    kernel::canon::canonicalise(&ic).ic
}

/// The non-chaotic fixtures, narrowed once.
fn fixtures() -> [(&'static str, Ic<f32>); 2] {
    [
        (
            "the figure-eight",
            narrow(&validation::drift::figure_eight().ic),
        ),
        ("a hierarchical triple", narrow(&hierarchy())),
    ]
}

/// The bound on the fixtures' final `(r, p)`, relative to `max(1, |x|)`: twenty times the largest difference measured
/// on lavapipe (5.1e-7, the hierarchical triple; 6.0e-8, the figure-eight).
const FIXTURE_BOUND: f32 = 1e-5;

/// The fixtures marched by the GPU and the CPU (the module's note's Tier L/S criteria); the CPU arm stopped at
/// `k_stop` (the horizon for the check), and its first coordinate moved by `nudge` of `max(1, |x|)` (0 for the check).
fn check_fixtures(h: &GpuHarness, k_stop: u32, nudge: f32) -> String {
    let k = key();
    let g = FlatGrid::new(0);
    let mut slots = Slots::with_capacity(g.samples());
    // One quad: the fixtures first, then the figure-eight again to fill the quad's lanes.
    for i in 0..g.samples() {
        let (_, ic) = &fixtures()[i.min(1)];
        slots.push(ic, None, k.radius, k.loop_values.horizon_steps);
    }
    let (_, gpu, _) = gpu_frame(h, &g, &slots, 0, false);
    let u = survey_uniforms(&k, g.samples() as u32).expect("the survey uniform");
    let mut report = String::new();
    for (i, (name, ic)) in fixtures().iter().enumerate() {
        let gs = load_state(&gpu, i * state_words());
        let mut cs = march(ic, k_stop, &u, &k.loop_values.thresholds);
        cs.r[0][0] += nudge * cs.r[0][0].abs().max(1.0);
        assert_eq!(
            (
                sd_state(gs.packed_a),
                sd_detail(gs.packed_a),
                tm_t_end_step(gs.times)
            ),
            (
                sd_state(cs.packed_a),
                sd_detail(cs.packed_a),
                tm_t_end_step(cs.times)
            ),
            "{name}: the label or t_end_step differs from the CPU's"
        );
        let pairs =
            gs.r.iter()
                .flatten()
                .chain(gs.p.iter().flatten())
                .zip(cs.r.iter().flatten().chain(cs.p.iter().flatten()));
        let mut worst = 0f32;
        for (a, b) in pairs {
            assert!(
                close(*a, *b, FIXTURE_BOUND),
                "{name}: the final state is off the CPU's: {a} against {b}"
            );
            worst = worst.max((a - b).abs() / a.abs().max(1.0));
        }
        report.push_str(&format!(
            "{name}: state {} detail {} at t_end_step {}; total_substeps GPU {} CPU {}; largest (r, p) difference \
             {worst:.3e}\n",
            sd_state(gs.packed_a),
            sd_detail(gs.packed_a),
            tm_t_end_step(gs.times),
            gs.total_substeps,
            cs.total_substeps
        ));
    }
    report
}

#[test]
fn flat_grid_gpu_fixtures_match_the_cpu() {
    let h = harness();
    let k = key();
    eprintln!("{}", check_fixtures(h, k.loop_values.horizon_steps, 0.0));
}

negative_control!(
    flat_grid_gpu_fixtures_match_the_cpu,
    "the CPU's march stopped at half the horizon",
    expected = "differs from the CPU's",
    {
        let h = harness();
        check_fixtures(h, landings(&key()) / 2, 0.0);
    }
);

negative_control!(
    flat_grid_gpu_fixtures_match_the_cpu_state,
    "the CPU's final state moved by twice the bound",
    expected = "the final state is off the CPU's",
    {
        let h = harness();
        check_fixtures(h, key().loop_values.horizon_steps, 2.0 * FIXTURE_BOUND);
    }
);

/// A second frame over the slots the first left: every finished slot's words as the first frame left them. With
/// `reset`, one finished slot is put back to fresh before the second frame, which the gate then marches.
fn check_redispatch(h: &GpuHarness, reset: bool) {
    let (g, slots) = grid();
    let (_, first, _) = gpu_frame(h, &g, &slots, 0, false);
    let finished: Vec<usize> = (0..g.samples())
        .filter(|&i| sd_is_finished(load_state(&first, i * state_words()).packed_a))
        .collect();
    assert!(!finished.is_empty(), "no slot finished in the first frame");
    let mut again = Slots {
        records: slots.records.clone(),
        states: first.clone(),
    };
    if reset {
        let at = finished[0] * state_words();
        kernel::stage::survey::store_state(&mut again.states, at, &kernel::stage::survey::fresh());
    }
    let (_, second, _) = gpu_frame(h, &g, &again, 0, false);
    for &i in &finished {
        let at = i * state_words();
        assert_eq!(
            &second[at..at + state_words()],
            &again.states[at..at + state_words()],
            "sample {i}: re-dispatched"
        );
    }
}

#[test]
fn finished_gate_gpu() {
    let h = harness();
    check_redispatch(h, false);
}

negative_control!(
    finished_gate_gpu,
    "a finished slot reset to fresh, which the gate then marches",
    expected = "re-dispatched",
    {
        let h = harness();
        check_redispatch(h, true);
    }
);

/// Symbolic features on, then off: the word buffer allocated and written, then freed; the `SimState`
/// buffer's size and every word unchanged by the free, and the words-off frame's slots the words-on frame's but for
/// `last_symbol`.
fn check_words(h: &GpuHarness) {
    let (g, slots) = grid();
    let (mut on, with, _) = gpu_frame(h, &g, &slots, 0, true);
    let words = on
        .words(h.device(), h.queue())
        .unwrap_or_else(|e| panic!("{e}"))
        .expect("the word buffer");
    assert_eq!(words.len(), g.samples() * 4);
    let bytes = on.state_bytes();
    on.free_words(h.device(), h.queue());
    assert!(!on.has_words(), "the word buffer was not freed");
    let after = on
        .states(h.device(), h.queue())
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(
        on.state_bytes(),
        bytes,
        "word buffer separable: the SimState allocation changed"
    );
    assert_eq!(
        after, with,
        "word buffer separable: freeing the words changed the SimState"
    );
    let (_, without, _) = gpu_frame(h, &g, &slots, 0, false);
    let strip = |w: &[u32]| -> Vec<SimStateBase> {
        (0..g.samples())
            .map(|i| {
                let s = load_state(w, i * state_words());
                SimStateBase {
                    packed_a: kernel::payload::set_last_symbol(s.packed_a, 0),
                    ..s
                }
            })
            .collect()
    };
    let differ = strip(&with)
        .iter()
        .zip(strip(&without).iter())
        .filter(|(a, b)| a != b)
        .count();
    assert_eq!(
        differ, 0,
        "word buffer separable: {differ} slots differ beyond last_symbol"
    );
}

#[test]
fn word_buffer_separable() {
    let h = harness();
    check_words(h);
}

negative_control!(
    word_buffer_separable,
    "the comparison taking in last_symbol, which the word writes",
    expected = "word buffer separable",
    {
        // The words-off frame compared whole, `last_symbol` included: the words-on frame's mirror of its word differs
        // wherever the word is not empty, which the grid's marches give.
        let h = harness();
        let (g, slots) = grid();
        let (_, with, _) = gpu_frame(h, &g, &slots, 0, true);
        let (_, without, _) = gpu_frame(h, &g, &slots, 0, false);
        assert_eq!(
            with, without,
            "word buffer separable: the slots differ in last_symbol"
        );
    }
);

/// The resolve pass writes every word of every quad's reduction (the host fills the buffer with `u32::MAX` first), and
/// two copies march: copy 1's slots are written too. `resolve` runs the pass after the march, as a frame does.
fn check_resolve(h: &GpuHarness, resolve: bool) {
    let (g, slots) = grid();
    let two = slots.repeated(1);
    let p = pipelines();
    let s = Survey::new(h.device(), &g, &key(), 1, &two, false).unwrap_or_else(|e| panic!("{e}"));
    s.march(h.device(), h.queue(), p)
        .unwrap_or_else(|e| panic!("{e}"));
    if resolve {
        s.resolve(h.device(), h.queue(), p)
            .unwrap_or_else(|e| panic!("{e}"));
    }
    let states = s
        .states(h.device(), h.queue())
        .unwrap_or_else(|e| panic!("{e}"));
    let reductions = s
        .reductions(h.device(), h.queue())
        .unwrap_or_else(|e| panic!("{e}"));
    assert!(
        reductions.iter().all(|&w| w == 0),
        "a reduction word the resolve pass did not write"
    );
    let n = g.samples() * state_words();
    assert_eq!(
        &states[..n],
        &states[n..],
        "copy 1, from copy 0's records, marched otherwise"
    );
}

#[test]
fn resolve_pass_writes_each_reduction_after_the_copies() {
    check_resolve(harness(), true);
}

negative_control!(
    resolve_pass_writes_each_reduction_after_the_copies,
    "a frame with the resolve pass left out",
    expected = "a reduction word the resolve pass did not write",
    check_resolve(harness(), false)
);

/// The neutral band's `k'` on a GPU-computed reference (render contract Part 5, "The neutral band"): the
/// fragment's `K` 6 and `|V|` 11 ulp with the GPU reference's own, so `|x| ≤ 22·2⁻²³·(K + |V|)` on the energy and
/// `6·2⁻²³·S` on `L_z`, against the CPU reference's 15 and 5.
const K_GPU: (f32, f32) = (22.0, 6.0);
const K_CPU: (f32, f32) = (15.0, 5.0);

/// Each marched sample read fresh, at its record's state, against the reference `E_0` and `Lz_0` the GPU wrote, each
/// moved by `nudge` bands: its drifts within the GPU reference's band. Returns the report, with how many would fall
/// outside the CPU reference's band, which the app's views use while they read CPU references.
fn check_gpu_band(h: &GpuHarness, nudge: f32) -> String {
    let (g, slots) = grid();
    let (_, gpu, _) = gpu_frame(h, &g, &slots, 0, false);
    let ulp = 2f32.powi(-23);
    let (mut n, mut past_cpu, mut worst) = (0, 0, (0f32, 0f32));
    for i in 0..g.samples() {
        let s = load_state(&gpu, i * state_words());
        if sd_state(load_state(&slots.states, i * state_words()).packed_a) == STATE_DECODE_FAILED {
            continue;
        }
        n += 1;
        let (ic, _) = read_record(&slots.records, i * record_words());
        let scale_e = render::present::drift_rounding_energy(ic.r, ic.p, ic.m);
        let scale_l = render::present::drift_rounding_lz(ic.r, ic.p);
        let e = kernel::payload::energy_drift(
            ic.r,
            ic.p,
            ic.m,
            s.E_0 + nudge * K_GPU.0 * ulp * scale_e,
        );
        let l = kernel::payload::Lz_drift(ic.r, ic.p, s.Lz_0 + nudge * K_GPU.1 * ulp * scale_l);
        let (ke, kl) = (
            e.abs() / (ulp * scale_e),
            l.abs() / (ulp * scale_l.max(f32::MIN_POSITIVE)),
        );
        worst = (worst.0.max(ke), worst.1.max(kl));
        assert!(
            e.abs() <= K_GPU.0 * ulp * scale_e && l.abs() <= K_GPU.1 * ulp * scale_l,
            "sample {i}: a fresh sample on its GPU reference reads outside the band: {ke:.2} and {kl:.2} ulp of scale"
        );
        past_cpu +=
            usize::from(e.abs() > K_CPU.0 * ulp * scale_e || l.abs() > K_CPU.1 * ulp * scale_l);
    }
    format!(
        "GPU reference band: {n} fresh samples, largest |ΔE| {:.2} and |ΔL_z| {:.2} in 2⁻²³ of their scales (bands {} \
         and {}); {past_cpu} past the CPU reference's band ({} and {})",
        worst.0, worst.1, K_GPU.0, K_GPU.1, K_CPU.0, K_CPU.1
    )
}

#[test]
fn drift_band_fresh_sample_on_a_gpu_reference() {
    let h = harness();
    eprintln!("{}", check_gpu_band(h, 0.0));
}

negative_control!(
    drift_band_fresh_sample_on_a_gpu_reference,
    "each reference moved by twice its band: a real drift, not a fresh sample",
    expected = "reads outside the band",
    {
        let h = harness();
        check_gpu_band(h, 2.0);
    }
);

mod survey_variants_gpu {
    //! The survey's baked variants on a GPU (`engine::variants`, `kernel::stage::survey_variants`): each compiled
    //! (regularisation, stepper, shadow) entry against the CPU lane of the same kernel function at the entry's own type, on
    //! the records of one quad. The GPU is the harness's: lavapipe in CI; any figure here is lavapipe's, never a GPU's.
    //!
    //! **The criteria, fixed before the first run** (parity contract §2, §4; the survey's own, `flat_grid_gpu.rs`):
    //! - mechanics: every slot of a sample to march is written by every variant, and every variant's pipeline is created
    //!   through the table once;
    //! - Tier N at `t = 0`: each marched sample's `E_0` and `Lz_0` within `1e-6·max(1, |x|)` of the CPU lane's;
    //! - the shadow: a shadow-on variant writes a non-zero shadow word for at least one sample, and a shadow-off variant
    //!   binds no shadow buffer (the table's four bindings);
    //! - the shadow changes nothing of the sample, at `k_stop = 0` where nothing amplifies: for each stepper, every word of
    //!   the shadow-on slot equals the shadow-off slot's but the `S` word.
    //!
    //! **The time budget, fixed before the run**: pipeline creation is the cost on lavapipe (about two minutes per entry
    //! alone, and the grid is one 64-sample workgroup with escape, bounded and collision samples all present, so a smaller
    //! grid saves nothing). Each test creates the entries it needs concurrently (`SurveyVariantPipelines::prepare`); each
    //! must finish within 10 minutes on lavapipe, against 41 minutes before.
    //!
    //! A march is Tier S (chaos amplifies a one-ulp difference), so a grid's classes are reported here, never asserted.
    //!
    //! **Every pair's agreement criteria, fixed before the first GPU run** (`survey_variants_regularised_gpu`, and the
    //! `none` pairs inside `survey_variants_gpu`): each of the fifteen pairs but the default (the default's are the bitwise
    //! suite's), marching the figure-eight and the hierarchical triple in two runs, one to the horizon of `T = 1` and one
    //! stopped at landing [`STOPPED_AT`] (the records' stop index), against the pair's own CPU lane. The bound is the
    //! pair's own: [`BOUND_MARGIN`] times the largest relative change in the final `(r, p)` that a one-ulp change of one
    //! start component made to that pair's CPU lane in that run (measured on the host in the same test, before any GPU
    //! dispatch), never less than [`BOUND_FLOOR`]; where a one-ulp change flips a fixture's label or detail, or changes
    //! the final state by more than [`SENSITIVITY_CEILING`] (the pair's own march amplifies it past what a bound can
    //! hold), that fixture has no bound and its label alone is compared. Per fixture, labels exactly; where the CPU lane ends `bounded` (the
    //! horizon run) or `running` at the stop (the stopped run) and the fixture has a bound: detail and end step exactly,
    //! `total_substeps` within 1 %, `(r, p)` within the bound of `max(1, |x|)`. A pair whose CPU lane runs out of its
    //! step budget on both fixtures at the horizon (the measured-bad pairs may) compares labels there; the stopped run is
    //! where every pair, those too, must compare numbers: at least one fixture with a bound, and compared. The production path
    //! (`survey_variants_regularised_gpu_production_path`): the frame `Survey::marching(logH × RK4)` dispatches has every
    //! word of that pair's entry through the variant table.
    //!
    //! **Their time budget, fixed before the run**: each pair has a module of its own, compiled concurrently, the whole
    //! test within 25 minutes on lavapipe; the production path's test creates the survey's two entries and one variant,
    //! within 15.
    //!
    //! **Controls**: each runs the test's check on the CPU lane, with no pipeline (a pipeline costs minutes on lavapipe):
    //! a lane's slot compared with the next sample's, and a shadow-on lane compared with another occupant's shadow-off
    //! lane. They show the checks tell a wrong slot from a right one; the GPU runs are the tests'.

    use std::path::Path;

    use engine::contract::fast_math::FastMath;
    use engine::contract::sim_config::{Horizon, Regularisation, SimConfig, Window};
    use engine::field::latent;
    use engine::first_slice::{uniforms, MarchKey, Quad};
    use engine::flat_grid::{cpu_rounds, survey_uniforms, FlatGrid, Slots};
    use engine::variants::{plain_lane, SurveyVariant, SurveyVariantPipelines};
    use kernel::chart::Latent;
    use kernel::driver::benettin::BenettinParams;
    use kernel::payload::{sd_state, STATE_DECODE_FAILED};
    use kernel::stage::survey::{
        load_mark, load_state, mark_words, record_words, slot_settled, state_words, SurveyUniforms,
    };
    use kernel::stage::survey_variants::{ftle_lane, shadow_words, FtleUniforms};
    use validation::gpu::GpuHarness;
    use validation::negative_control;

    fn modules() -> engine::variants::ModuleLoader {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        engine::variants::ModuleLoader::from_dir(root.join("target/spirv"))
    }

    fn bench(t: f64) -> (Slots, MarchKey) {
        let e = |k: usize| {
            let mut q = [0.0f32; 8];
            q[k] = 1.0;
            q
        };
        let quad = Quad {
            chart: Latent {
                z0: [0.180, 0.410, 0.0, -0.227, 0.0, 0.312, 0.333, 0.333].map(|x: f64| x as f32),
                q1: e(0),
                q2: e(1),
            },
            window: Window::SQUARE,
            size: [1, 1],
        };
        let sim = SimConfig {
            horizon: Horizon::at(t),
            ..quad.sim_key()
        };
        let key = uniforms(t).unwrap_or_else(|e| panic!("{e}"));
        let slots = FlatGrid::new(0)
            .latent_records(
                &latent(&sim),
                Window::SQUARE,
                &sim,
                key.radius,
                key.loop_values.horizon_steps,
            )
            .unwrap_or_else(|e| panic!("{e}"));
        (slots, key)
    }

    /// A module with the default pair's entries and the survey's bindings, and no physics: the live-slot list stays
    /// zero, so a march of it ends after one round. Don't build the survey itself with fast math on in a test DX12 runs:
    /// wgpu compiles that mode with FXC, which cannot unroll the survey's loops (`engine::compute`'s `hlsl`). Each
    /// invocation writes its own element: FXC refuses a write that all of them make to one (X3694).
    fn stand_in() -> String {
        use engine::flat_grid::{COUNT_ENTRY, SCAN_ENTRY, SCATTER_ENTRY, SURVEY_ENTRY};
        // Each entry's buffers after its first uniform, by binding. An entry uses all of them, or its layout would lack
        // the rest; `min` with what is there leaves a zero list at zero.
        let entries: [(&str, &[&str]); 4] = [
            (
                SURVEY_ENTRY,
                &[
                    "uniform",
                    "read",
                    "read_write",
                    "read_write",
                    "read_write",
                    "read",
                ],
            ),
            (COUNT_ENTRY, &["read", "read", "read", "read_write"]),
            (SCAN_ENTRY, &["read_write", "read_write"]),
            (
                SCATTER_ENTRY,
                &["read", "read", "read", "read", "read_write"],
            ),
        ];
        let mut out = String::new();
        for (e, (entry, buffers)) in entries.iter().enumerate() {
            out += &format!("@group(0) @binding(0) var<uniform> u{e}: vec4<u32>;\n");
            let mut body = format!("    var x = u{e}.x;\n");
            for (b, kind) in buffers.iter().enumerate() {
                let (name, at) = (format!("b{e}_{b}"), b + 1);
                if *kind == "uniform" {
                    out += &format!("@group(0) @binding({at}) var<uniform> {name}: vec4<u32>;\n");
                    body += &format!("    x += {name}.x;\n");
                    continue;
                }
                out +=
                    &format!("@group(0) @binding({at}) var<storage, {kind}> {name}: array<u32>;\n");
                body += &match *kind {
                    "read" => format!("    x += {name}[0];\n"),
                    _ => format!("    {name}[id.x] = min({name}[id.x], x);\n"),
                };
            }
            out += &format!(
                "@compute @workgroup_size(64)\nfn {entry}(@builtin(global_invocation_id) id: vec3<u32>) {{\n{body}}}\n"
            );
        }
        out
    }

    /// Pass criterion, written before the run: a quad's march under a key in one math mode creates pipelines compiled
    /// with that mode and none with the other, for each mode in turn on one device.
    fn check_binds_the_keys_mode(key_in: fn(MarchKey, FastMath) -> MarchKey) {
        use engine::quadtree::gpu::{OnGpu, SurveyRun};
        let h = GpuHarness::new().unwrap_or_else(|e| panic!("{e}"));
        let wgsl = stand_in();
        let (slots, key) = bench(0.5);
        for (mode, other) in [(FastMath::Off, FastMath::On), (FastMath::On, FastMath::Off)] {
            let gpu = OnGpu::new(h.device(), h.queue(), &wgsl, modules())
                .unwrap_or_else(|e| panic!("{e}"));
            gpu.run(
                &key_in(key, mode),
                Default::default(),
                &slots,
                &engine::field::Cancel::new(),
            )
            .unwrap_or_else(|e| panic!("{e}"))
            .expect("the march is not cancelled");
            assert_eq!(gpu.pipelines().of(mode).setting(), mode, "the mode's set");
            assert!(
                gpu.pipelines().of(mode).created() > 0 && gpu.pipelines().of(other).created() == 0,
                "a march in mode {mode:?} binds pipelines of another mode"
            );
        }
    }

    #[test]
    fn a_march_binds_the_pipelines_of_its_keys_math_mode() {
        check_binds_the_keys_mode(|key, fast_math| MarchKey { fast_math, ..key });
    }

    negative_control!(
        a_march_binds_the_pipelines_of_its_keys_math_mode,
        "a march key that ignores the mode asked for",
        expected = "binds pipelines of another mode",
        check_binds_the_keys_mode(|key, _| key)
    );

    fn buffer(device: &wgpu::Device, words: &[u32], usage: wgpu::BufferUsages) -> wgpu::Buffer {
        use wgpu::util::DeviceExt;
        let bytes: Vec<u8> = words.iter().flat_map(|w| w.to_le_bytes()).collect();
        device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: None,
            contents: &bytes,
            usage,
        })
    }

    fn read(h: &GpuHarness, b: &wgpu::Buffer) -> Vec<u32> {
        let readback = h.device().create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: b.size(),
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut enc = h.device().create_command_encoder(&Default::default());
        enc.copy_buffer_to_buffer(b, 0, &readback, 0, b.size());
        h.queue().submit([enc.finish()]);
        readback
            .slice(..)
            .map_async(wgpu::MapMode::Read, |r| r.expect("map"));
        h.device()
            .poll(wgpu::PollType::wait_indefinitely())
            .expect("poll");
        let view = readback.slice(..).get_mapped_range().expect("range");
        view.as_chunks::<4>()
            .0
            .iter()
            .map(|c| u32::from_le_bytes(*c))
            .collect()
    }

    /// The most rounds a plain variant's march is dispatched in before the test gives up on it settling.
    const MAX_ROUNDS: u32 = 10_000;

    /// The GPU's slots and shadows after `variant`'s march of `slots`: a shadow-off variant's in rounds of the register's
    /// chunk (`Chunk::MARCH`, what `Survey::march` dispatches) until every slot has settled, so that no dispatch does
    /// more than a production one; a shadow-on variant's, whose march does not resume, in one dispatch
    /// ([`check_one_dispatch`] bounds it).
    fn gpu(
        h: &GpuHarness,
        pipes: &mut SurveyVariantPipelines,
        variant: SurveyVariant,
        slots: &Slots,
        key: &MarchKey,
        params: BenettinParams<f32>,
    ) -> (Vec<u32>, Vec<u32>) {
        let n = slots.len();
        let u = survey_uniforms(key, n as u32).unwrap_or_else(|e| panic!("{e}"));
        let u = if variant.ftle {
            u
        } else {
            engine::flat_grid::Chunk::MARCH.applied_to(u, variant.integrator)
        };
        let rw = wgpu::BufferUsages::STORAGE
            | wgpu::BufferUsages::COPY_SRC
            | wgpu::BufferUsages::COPY_DST;
        let uw: Vec<u32> = [u.key, u.slice, u.chunk, u.sync]
            .iter()
            .flat_map(|r| r.to_array())
            .collect();
        let tw: Vec<u32> = key
            .loop_values
            .thresholds
            .rows
            .iter()
            .flat_map(|r| r.to_array())
            .collect();
        let (ub, tb) = (
            buffer(h.device(), &uw, wgpu::BufferUsages::UNIFORM),
            buffer(h.device(), &tw, wgpu::BufferUsages::UNIFORM),
        );
        let (rb, sb) = (
            buffer(h.device(), &slots.records, wgpu::BufferUsages::STORAGE),
            buffer(h.device(), &slots.states, rw),
        );
        let shadows = buffer(h.device(), &vec![0u32; n * shadow_words().max(1)], rw);
        let f = FtleUniforms::new(params);
        let marks = buffer(h.device(), &vec![0u32; n * mark_words()], rw);
        let words = buffer(h.device(), &vec![0u32; n * 4], rw);
        let mut list = vec![0u32; 4 + n];
        list[3] = n as u32;
        for (j, w) in list[4..].iter_mut().enumerate() {
            *w = j as u32;
        }
        let lb = buffer(h.device(), &list, wgpu::BufferUsages::STORAGE);
        let fb = buffer(
            h.device(),
            &f.shadow.to_array(),
            wgpu::BufferUsages::UNIFORM,
        );
        let kernel = pipes
            .get(h.device(), variant)
            .unwrap_or_else(|e| panic!("{e}"));
        let bound = if variant.ftle {
            kernel.bind(h.device(), &[&[&ub, &tb, &rb, &sb, &shadows, &fb]])
        } else {
            let whole = engine::compute::Range::whole;
            kernel.bind_by_binding(
                h.device(),
                &[
                    whole(&ub),
                    whole(&tb),
                    whole(&rb),
                    whole(&sb),
                    whole(&marks),
                    whole(&words),
                    whole(&lb),
                ],
            )
        }
        .unwrap_or_else(|e| panic!("{e}"));
        for round in 1..=MAX_ROUNDS {
            let mut enc = h.device().create_command_encoder(&Default::default());
            {
                let mut pass = enc.begin_compute_pass(&Default::default());
                kernel.set(&mut pass, &bound);
                pass.dispatch_workgroups(n.div_ceil(64) as u32, 1, 1);
            }
            h.queue().submit([enc.finish()]);
            if variant.ftle {
                break;
            }
            let (states, m) = (read(h, &sb), read(h, &marks));
            if (0..n).all(|s| slot_settled(&slots.records, &states, &m, s, &u)) {
                break;
            }
            assert!(
                round < MAX_ROUNDS,
                "{variant:?}: unsettled after {MAX_ROUNDS} rounds"
            );
        }
        (read(h, &sb), read(h, &shadows))
    }

    fn params() -> BenettinParams<f32> {
        BenettinParams {
            delta_0: 1e-5,
            n_renorm: 10,
        }
    }

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() <= 1e-6 * a.abs().max(1.0)
    }

    /// The CPU lane's slots for `variant`: the same kernel function, on the host, at the entry's own type.
    fn cpu(variant: SurveyVariant, slots: &Slots, key: &MarchKey, u: &SurveyUniforms) -> Vec<u32> {
        use engine::contract::sim_config::Stepper as S;
        use kernel::occupant::{kdk::Kdk, rk4::Rk4, yoshida4::Yoshida4, yoshida6::Yoshida6};
        use kernel::regularisation::{Composed, NoRegularisation};
        let t = &key.loop_values.thresholds;
        if !variant.ftle {
            let lane = plain_lane(variant.integrator).expect("a lane");
            return cpu_rounds(lane, u, t, slots, |_, _| true).0.states;
        }
        let mut states = slots.states.clone();
        let mut shadows = vec![0u32; slots.len() * shadow_words()];
        let f = FtleUniforms::new(params());
        for i in 0..slots.len() as u32 {
            macro_rules! shadowed {
                ($a:ty) => {
                    ftle_lane::<Composed<$a, NoRegularisation>>(
                        i,
                        u,
                        t,
                        &f,
                        &slots.records,
                        &mut states,
                        &mut shadows,
                    )
                };
            }
            match variant.integrator.stepper {
                S::Kdk => shadowed!(Kdk),
                S::Yoshida4 => shadowed!(Yoshida4),
                S::Yoshida6 => shadowed!(Yoshida6),
                S::Rk4 => shadowed!(Rk4),
            }
        }
        states
    }

    fn check_tier_n(gpu: &[u32], cpu: &[u32], slots: &Slots, shift: usize) {
        let n = slots.len();
        let mut marched = 0;
        for i in 0..n {
            let at = i * state_words();
            if sd_state(load_state(&slots.states, at).packed_a) == STATE_DECODE_FAILED {
                continue;
            }
            marched += 1;
            let (g, c) = (
                load_state(gpu, at),
                load_state(cpu, ((i + shift) % n) * state_words()),
            );
            assert!(
                g != load_state(&slots.states, at),
                "sample {i}: the slot was not written"
            );
            assert!(
                close(g.E_0, c.E_0) && close(g.Lz_0, c.Lz_0),
                "sample {i}: E_0 or Lz_0 at t = 0 off the CPU's"
            );
        }
        assert!(marched > 0, "no sample was marched");
    }

    /// The variants this file's first tests run: the `none` pairs, shadow off and on, and the default. The regularised
    /// pairs have their own test below, so no pipeline is created twice in one run.
    fn unregularised() -> Vec<SurveyVariant> {
        SurveyVariant::all()
            .into_iter()
            .filter(|v| {
                v.integrator.regularisation == Regularisation::None
                    || v.integrator == engine::contract::sim_config::Integrator::default()
            })
            .collect()
    }

    #[test]
    fn survey_variants_gpu() {
        let h = GpuHarness::new().unwrap_or_else(|e| panic!("{e}"));
        let (slots, key) = bench(1.0);
        let u = survey_uniforms(&key, slots.len() as u32).unwrap_or_else(|e| panic!("{e}"));
        let mut pipes = SurveyVariantPipelines::new(modules(), FastMath::default());
        let wanted = unregularised();
        pipes
            .prepare(h.device(), &wanted)
            .unwrap_or_else(|e| panic!("{e}"));
        let (shadow_slots, shadow_key) = bench(SHADOW_T);
        let shadow_u = survey_uniforms(&shadow_key, shadow_slots.len() as u32)
            .unwrap_or_else(|e| panic!("{e}"));
        for v in wanted.iter().copied() {
            let (slots, key, u) = if v.ftle {
                check_one_dispatch(v, &shadow_slots, &shadow_key);
                (&shadow_slots, &shadow_key, &shadow_u)
            } else {
                (&slots, &key, &u)
            };
            let (states, shadows) = gpu(&h, &mut pipes, v, slots, key, params());
            check_tier_n(&states, &cpu(v, slots, key, u), slots, 0);
            if v.ftle {
                assert!(
                    shadows.iter().any(|&w| w != 0),
                    "{v:?}: no shadow was written"
                );
            } else {
                assert_eq!(
                    v.bindings(),
                    7,
                    "{v:?}: a shadow-off variant binds a shadow buffer"
                );
                check_pair(&h, &mut pipes, v);
            }
        }
        assert_eq!(pipes.made().count(), wanted.len());
    }

    negative_control!(
        survey_variants_gpu,
        "a CPU lane's slot compared with the next sample's slot of the same lane",
        expected = "off the CPU's",
        {
            let (slots, key) = bench(1.0);
            let u = survey_uniforms(&key, slots.len() as u32).unwrap_or_else(|e| panic!("{e}"));
            let v = SurveyVariant::all()[1];
            let states = cpu(v, &slots, &key, &u);
            check_tier_n(&states, &states, &slots, 1);
        }
    );

    /// With no step taken (`k_stop = 0`) a shadow-on slot is the shadow-off slot's but for the `S` word.
    fn check_shadow_changes_nothing(on: &[u32], off: &[u32], n: usize) {
        for i in 0..n {
            for w in 0..state_words() {
                if w != 12 {
                    assert_eq!(
                        on[i * state_words() + w],
                        off[i * state_words() + w],
                        "sample {i} word {w}: the shadow changed the sample"
                    );
                }
            }
        }
    }

    fn at_rest(slots: &Slots) -> Slots {
        let mut s = slots.clone();
        for i in 0..s.len() {
            s.records[(i + 1) * record_words() - 1] = 0;
        }
        s
    }

    #[test]
    fn survey_variants_gpu_shadow_changes_nothing() {
        let h = GpuHarness::new().unwrap_or_else(|e| panic!("{e}"));
        let (slots, key) = bench(SHADOW_T);
        let slots = at_rest(&slots);
        let mut pipes = SurveyVariantPipelines::new(modules(), FastMath::default());
        let pairs: Vec<(SurveyVariant, SurveyVariant)> = SurveyVariant::all()
            .into_iter()
            .filter(|v| v.ftle)
            .map(|on| {
                (
                    on,
                    SurveyVariant::new(on.integrator, false).expect("compiled"),
                )
            })
            .collect();
        let wanted: Vec<SurveyVariant> = pairs.iter().flat_map(|&(on, off)| [on, off]).collect();
        pipes
            .prepare(h.device(), &wanted)
            .unwrap_or_else(|e| panic!("{e}"));
        let (whole, _) = bench(SHADOW_T);
        let last = at_last_landing(&whole, &key);
        for (o, off) in pairs {
            check_one_dispatch(o, &last, &key);
            let (a, _) = gpu(&h, &mut pipes, o, &slots, &key, params());
            let (b, _) = gpu(&h, &mut pipes, off, &slots, &key, params());
            check_shadow_changes_nothing(&a, &b, slots.len());
            let (a, _) = gpu(&h, &mut pipes, o, &last, &key, params());
            let (b, _) = gpu(&h, &mut pipes, off, &last, &key, params());
            check_reaches_the_horizon(&a, &b, last.len());
        }
    }

    /// `slots` with every record's stop at the last landing: a march that is not shortened.
    fn at_last_landing(slots: &Slots, key: &MarchKey) -> Slots {
        let landings = survey_uniforms(key, 1)
            .unwrap_or_else(|e| panic!("{e}"))
            .landings();
        let mut s = slots.clone();
        for i in 0..s.len() {
            s.records[(i + 1) * record_words() - 1] = landings;
        }
        s
    }

    /// A record stopped at the last landing reaches the horizon with the shadow on as with it off: no sample the
    /// shadow-off march labels `bounded` is `running` with the shadow on, and at least one is `bounded`. The two marches
    /// both march the loop; their words are `flat_grid.rs`'s `occupant_ftle_baked_same_sample`'s to compare, so only the
    /// label is compared here.
    fn check_reaches_the_horizon(on: &[u32], off: &[u32], n: usize) {
        use kernel::payload::{STATE_BOUNDED, STATE_RUNNING};
        let mut bounded = 0;
        for i in 0..n {
            let (a, b) = (
                sd_state(load_state(on, i * state_words()).packed_a),
                sd_state(load_state(off, i * state_words()).packed_a),
            );
            if b == STATE_BOUNDED {
                bounded += 1;
                assert_ne!(
                    a, STATE_RUNNING,
                    "sample {i}: the shadow-on march stopped at the last landing reads running"
                );
            }
        }
        assert!(bounded > 0, "no sample reached the horizon bounded");
    }

    negative_control!(
        survey_variants_gpu_shadow_last_landing,
        "the shadow-on lane relabelled by its stop in landings against the horizon in ticks",
        expected = "reads running",
        {
            let (whole, key) = bench(1.0);
            let last = at_last_landing(&whole, &key);
            let u = survey_uniforms(&key, last.len() as u32).unwrap_or_else(|e| panic!("{e}"));
            let all = SurveyVariant::all();
            let on = *all.iter().find(|v| v.ftle).expect("a shadow-on variant");
            let off = SurveyVariant::new(on.integrator, false).expect("compiled");
            let mut a = cpu(on, &last, &key, &u);
            let landings = u.landings();
            for i in 0..last.len() {
                let mut s = load_state(&a, i * state_words());
                if landings < key.loop_values.horizon_steps
                    && sd_state(s.packed_a) == kernel::payload::STATE_BOUNDED
                {
                    s.packed_a =
                        kernel::payload::set_state(s.packed_a, kernel::payload::STATE_RUNNING);
                    kernel::stage::survey::store_state(&mut a, i * state_words(), &s);
                }
            }
            check_reaches_the_horizon(&a, &cpu(off, &last, &key, &u), last.len());
        }
    );

    negative_control!(
        survey_variants_gpu_shadow_changes_nothing,
        "a shadow-on CPU lane compared with another occupant's shadow-off lane",
        expected = "the shadow changed the sample",
        {
            let (slots, key) = bench(1.0);
            let u = survey_uniforms(&key, slots.len() as u32).unwrap_or_else(|e| panic!("{e}"));
            // One landing, so two occupants' states differ.
            let mut one = slots.clone();
            for i in 0..one.len() {
                one.records[(i + 1) * record_words() - 1] = 1;
            }
            let all = SurveyVariant::all();
            let on = *all.iter().find(|v| v.ftle).expect("a shadow-on variant");
            let off = *all
                .iter()
                .find(|v| {
                    !v.ftle
                        && v.integrator.stepper != on.integrator.stepper
                        && v.integrator.regularisation == Regularisation::None
                })
                .expect("another occupant");
            let (a, b) = (cpu(on, &one, &key, &u), cpu(off, &one, &key, &u));
            check_shadow_changes_nothing(&a, &b, one.len());
        }
    );

    /// The regularised pairs' entries: every plain pair with a regularisation but the default.
    fn regularised() -> Vec<SurveyVariant> {
        SurveyVariant::all()
            .into_iter()
            .filter(|v| {
                !v.ftle
                    && v.integrator.regularisation != Regularisation::None
                    && v.integrator != engine::contract::sim_config::Integrator::default()
            })
            .collect()
    }

    /// The landing the stopped run's records stop at: the first, the shortest stop a record holds.
    const STOPPED_AT: u32 = 1;
    /// Times the largest one-ulp change of a pair's own lane: a pair's GPU–CPU bound.
    const BOUND_MARGIN: f32 = 4.0;
    /// The least bound: ten times the largest GPU–CPU difference the default survey showed on these fixtures (6e-8 to
    /// 5.1e-7, `FIXTURE_BOUND`'s note) at the stopped run's depth.
    const BOUND_FLOOR: f32 = 1e-6;
    /// The most a one-ulp change may move a fixture's final state before the fixture has no bound: past it the pair's own
    /// march is too sensitive for a GPU–CPU comparison of numbers to say anything.
    const SENSITIVITY_CEILING: f32 = 1e-3;

    /// One quad: the figure-eight and the hierarchical triple in its first two lanes, the figure-eight again in the rest,
    /// each marched to the horizon of `T = 1`, or stopped at landing `stop`.
    fn fixture_slots(stop: Option<u32>) -> (Slots, MarchKey) {
        let key = uniforms(1.0).unwrap_or_else(|e| panic!("{e}"));
        let g = FlatGrid::new(0);
        let mut slots = Slots::with_capacity(g.samples());
        let k_stop = stop.unwrap_or(key.loop_values.horizon_steps);
        for i in 0..g.samples() {
            let (_, ic) = &super::fixtures()[i.min(1)];
            slots.push(ic, None, key.radius, k_stop);
        }
        (slots, key)
    }

    /// Each fixture's sensitivity under `lane`: the largest change, relative to `max(1, |x|)`, in the final `(r, p)` when
    /// one start component of `r` or `p` is moved by one ulp; `None` for a fixture where any such change flips the label or
    /// the detail (its march is not a smooth function of its start, so it has no bound).
    fn sensitivity(
        lane: kernel::stage::survey_variants::PlainLane,
        stop: Option<u32>,
    ) -> [Option<f32>; 2] {
        let key = uniforms(1.0).unwrap_or_else(|e| panic!("{e}"));
        let k_stop = stop.unwrap_or(key.loop_values.horizon_steps);
        let fixtures = super::fixtures();
        let mut slots = Slots::with_capacity(2 * 13);
        for (_, ic) in &fixtures {
            slots.push(ic, None, key.radius, k_stop);
            for c in 0..12 {
                let mut moved = *ic;
                let x = if c < 6 {
                    &mut moved.r[c / 2][c % 2]
                } else {
                    &mut moved.p[(c - 6) / 2][c % 2]
                };
                *x = f32::from_bits(x.to_bits() + 1);
                slots.push(&moved, None, key.radius, k_stop);
            }
        }
        let u = survey_uniforms(&key, slots.len() as u32).unwrap_or_else(|e| panic!("{e}"));
        let states = cpu_rounds(lane, &u, &key.loop_values.thresholds, &slots, |_, _| true)
            .0
            .states;
        std::array::from_fn(|f| {
            let base = load_state(&states, f * 13 * state_words());
            let mut worst = 0f32;
            for c in 1..13 {
                let m = load_state(&states, (f * 13 + c) * state_words());
                if (sd_state(m.packed_a), kernel::payload::sd_detail(m.packed_a))
                    != (
                        sd_state(base.packed_a),
                        kernel::payload::sd_detail(base.packed_a),
                    )
                {
                    return None;
                }
                for (a, b) in final_rp(&m).zip(final_rp(&base)) {
                    worst = worst.max((a - b).abs() / b.abs().max(1.0));
                }
            }
            Some(worst)
        })
    }

    fn final_rp(s: &kernel::payload::SimStateBase) -> impl Iterator<Item = f32> {
        s.r.into_iter().flatten().chain(s.p.into_iter().flatten())
    }

    /// The bound of a fixture with the sensitivity `s`: [`BOUND_MARGIN`] times it, at least [`BOUND_FLOOR`]; none past
    /// [`SENSITIVITY_CEILING`].
    fn bound_of(s: Option<f32>) -> Option<f32> {
        s.filter(|&s| s <= SENSITIVITY_CEILING)
            .map(|s| (BOUND_MARGIN * s).max(BOUND_FLOOR))
    }

    /// Panics unless `gpu` is `cpu` as the module's criteria say, with each fixture's `bounds`; returns the largest `(r, p)`
    /// difference compared and how many fixtures were compared as numbers. `stopped` is the stopped run: a fixture that
    /// ends `running` is compared there, `bounded` at the horizon.
    fn check_regularised(
        gpu: &[u32],
        cpu: &[u32],
        what: &str,
        bounds: [Option<f32>; 2],
        stopped: bool,
    ) -> (f32, usize) {
        use kernel::payload::{STATE_BOUNDED, STATE_RUNNING};
        let compared_label = if stopped {
            STATE_RUNNING
        } else {
            STATE_BOUNDED
        };
        let mut worst = 0f32;
        let mut compared = 0;
        for (lane, bound) in bounds.into_iter().enumerate() {
            let (g, c) = (
                load_state(gpu, lane * state_words()),
                load_state(cpu, lane * state_words()),
            );
            assert_eq!(
                sd_state(g.packed_a),
                sd_state(c.packed_a),
                "{what}, fixture {lane}: the label is off the CPU's"
            );
            let Some(bound) = bound else { continue };
            if sd_state(c.packed_a) != compared_label {
                continue;
            }
            assert_eq!(
                (
                    kernel::payload::sd_detail(g.packed_a),
                    kernel::payload::tm_t_end_step(g.times)
                ),
                (
                    kernel::payload::sd_detail(c.packed_a),
                    kernel::payload::tm_t_end_step(c.times)
                ),
                "{what}, fixture {lane}: the detail or t_end_step is off the CPU's"
            );
            compared += 1;
            let sub = (g.total_substeps as f64 - c.total_substeps as f64).abs();
            assert!(
                sub <= 0.01 * c.total_substeps as f64,
                "{what}, fixture {lane}: total_substeps {} is off the CPU's {}",
                g.total_substeps,
                c.total_substeps
            );
            for (a, b) in final_rp(&g).zip(final_rp(&c)) {
                assert!(
                    (a - b).abs() <= bound * a.abs().max(1.0),
                    "{what}, fixture {lane}: the final state is off the CPU's: {a} against {b}, bound {bound:.2e}"
                );
                worst = worst.max((a - b).abs() / a.abs().max(1.0));
            }
        }
        (worst, compared)
    }

    /// Panics unless a fixture of the stopped run has a bound.
    fn check_ceiling(v: SurveyVariant, bounds: [Option<f32>; 2]) {
        assert!(
            bounds.iter().flatten().next().is_some(),
            "{:?}: no fixture has a bound at landing {STOPPED_AT}: {bounds:?}",
            v.integrator
        );
    }

    /// Panics unless a stopped run compared at least one fixture as numbers.
    fn check_compared(compared: usize, what: &str) {
        assert!(
            compared > 0,
            "{what}: no fixture was compared as numbers at landing {STOPPED_AT}"
        );
    }

    /// The host half of a pair's test: its bounds and, from the CPU lane, the states the GPU is held to, for the run
    /// `stop`; panics where the stopped run's criteria cannot be met by the pair at all.
    fn expectation(
        v: SurveyVariant,
        stop: Option<u32>,
    ) -> (Slots, MarchKey, Vec<u32>, [Option<f32>; 2]) {
        let lane = plain_lane(v.integrator).expect("a lane");
        let bounds = sensitivity(lane, stop).map(bound_of);
        let (slots, key) = fixture_slots(stop);
        let u = survey_uniforms(&key, slots.len() as u32).unwrap_or_else(|e| panic!("{e}"));
        let states = cpu(v, &slots, &key, &u);
        if stop.is_some() {
            check_ceiling(v, bounds);
        }
        (slots, key, states, bounds)
    }

    /// The work one thread may do in a dispatch of these tests before it starts the dispatch's last interval: the
    /// register's chunk bound.
    const DISPATCH_BUDGET: u64 = engine::field::CHUNK_WORK as u64;

    /// The most work one thread may do in any one dispatch of these tests, its last interval too: half a second at the
    /// costliest unit measured on a card (about 6.6 µs, Heggie on an RTX 2080 SUPER), a quarter of the 2 s a Windows
    /// driver allows. Criterion, fixed before the run.
    const ONE_SHOT_BUDGET: u64 = 75_000;

    /// A slot's stepper calls since `t = 0` in `b`: the carried running total, every call and landing retake counted,
    /// where the pair keeps one, else its accepted substeps (`none`, which retakes nothing).
    fn calls(b: &engine::flat_grid::CpuSurvey, s: usize) -> u32 {
        let carried = load_mark(&b.marks, s * mark_words()).carried.steps;
        carried.max(load_state(&b.states, s * state_words()).total_substeps)
    }

    /// The fixtures' march by `pair`'s CPU lane in rounds of `u`'s chunk: per round, per slot, the calls before the
    /// round and after it.
    fn rounds_of(
        pair: engine::contract::sim_config::Integrator,
        slots: &Slots,
        key: &MarchKey,
        u: &SurveyUniforms,
    ) -> Vec<Vec<(u32, u32)>> {
        let lane = plain_lane(pair).expect("a lane");
        let mut last = vec![0u32; slots.len()];
        let mut rounds = Vec::new();
        let mut note = |b: &engine::flat_grid::CpuSurvey| {
            let round: Vec<(u32, u32)> = (0..slots.len())
                .map(|s| {
                    let now = calls(b, s);
                    let r = (last[s], now);
                    last[s] = now;
                    r
                })
                .collect();
            rounds.push(round);
        };
        let (b, _) = cpu_rounds(lane, u, &key.loop_values.thresholds, slots, |_, b| {
            note(b);
            true
        });
        note(&b);
        rounds
    }

    /// Panics unless every dispatch `pair`'s test issues over the fixtures (to the horizon of `T = 1`, and stopped at
    /// [`STOPPED_AT`]) in rounds of `chunk_of(pair, u)` does under [`DISPATCH_BUDGET`] units of work before its last
    /// interval and at most [`ONE_SHOT_BUDGET`] in all. Each call, retakes too, costs the pair's
    /// [`engine::field::call_work`]. Where each interval ends is read off the same march one interval a round.
    fn check_rounds(
        pair: engine::contract::sim_config::Integrator,
        chunk_of: fn(engine::contract::sim_config::Integrator, SurveyUniforms) -> SurveyUniforms,
    ) {
        let unit = u64::from(engine::field::call_work(pair));
        for stop in [None, Some(STOPPED_AT)] {
            let (slots, key) = fixture_slots(stop);
            let u = survey_uniforms(&key, slots.len() as u32).unwrap_or_else(|e| panic!("{e}"));
            let ends = rounds_of(pair, &slots, &key, &u.chunked(1, u32::MAX));
            let (mut before_last, mut whole) = (0, 0);
            for (round, slot_calls) in rounds_of(pair, &slots, &key, &chunk_of(pair, u))
                .iter()
                .enumerate()
            {
                for (s, &(from, to)) in slot_calls.iter().enumerate() {
                    if to == from {
                        continue;
                    }
                    let start = ends
                        .iter()
                        .map(|r| r[s].1)
                        .filter(|&e| e < to)
                        .max()
                        .unwrap_or(0)
                        .max(from);
                    let (b, w) = (u64::from(start - from) * unit, u64::from(to - from) * unit);
                    (before_last, whole) = (before_last.max(b), whole.max(w));
                    assert!(
                        b < DISPATCH_BUDGET,
                        "{pair:?} stopped at {stop:?}, round {round}, slot {s}: {b} units of work before the \
                         round's last interval, over the bound of {DISPATCH_BUDGET}"
                    );
                    assert!(
                        w <= ONE_SHOT_BUDGET,
                        "{pair:?} stopped at {stop:?}, round {round}, slot {s}: {w} units of work in one dispatch, \
                         over the one-shot budget of {ONE_SHOT_BUDGET}"
                    );
                }
            }
            eprintln!(
                "{pair:?} stopped at {stop:?}: the most work of a dispatch before its last interval {before_last}, in \
                 all {whole}"
            );
        }
    }

    /// The register's chunk, the one [`gpu`] dispatches a shadow-off variant in.
    fn production(
        pair: engine::contract::sim_config::Integrator,
        u: SurveyUniforms,
    ) -> SurveyUniforms {
        engine::flat_grid::Chunk::MARCH.applied_to(u, pair)
    }

    /// Every dispatch the pair tests issue, on every pair with a shadow-off entry, holds both bounds.
    #[test]
    fn survey_variants_dispatch_budget() {
        for v in SurveyVariant::all().into_iter().filter(|v| !v.ftle) {
            check_rounds(v.integrator, production);
        }
    }

    negative_control!(
        survey_variants_dispatch_budget,
        "the chunk counted in calls, whatever a call costs: the interval cap's 16384 of them",
        expected = "before the round's last interval, over the bound",
        for v in SurveyVariant::all().into_iter().filter(|v| !v.ftle) {
            check_rounds(v.integrator, |_, u| {
                u.chunked(
                    u32::MAX,
                    kernel::generated::constants::DISPATCH_CHUNK_SUBSTEPS,
                )
            });
        }
    );

    /// Panics unless a shadow-on `variant`'s march of `slots`, one dispatch, does at most [`ONE_SHOT_BUDGET`] units of
    /// work on every slot. The work is the CPU lane's calls at the pair's cost, twice that for the shadow, which
    /// marches a second trajectory beside each call.
    fn check_one_dispatch(variant: SurveyVariant, slots: &Slots, key: &MarchKey) {
        let u = survey_uniforms(key, slots.len() as u32).unwrap_or_else(|e| panic!("{e}"));
        let states = cpu(variant, slots, key, &u);
        let unit = u64::from(engine::field::call_work(variant.integrator)) * 2;
        let work = (0..slots.len())
            .map(|i| u64::from(load_state(&states, i * state_words()).total_substeps) * unit)
            .max()
            .unwrap_or(0);
        eprintln!(
            "{:?} (shadow {}): one dispatch, at most {work} units of work a thread",
            variant.integrator, variant.ftle
        );
        assert!(
            work <= ONE_SHOT_BUDGET,
            "{:?} (shadow {}): one dispatch does {work} units of work a thread, over the one-shot budget of \
             {ONE_SHOT_BUDGET}",
            variant.integrator,
            variant.ftle
        );
    }

    /// The horizon of the shadow-on variants' marches. Their march does not resume, so it is one dispatch, held to
    /// [`ONE_SHOT_BUDGET`]; their checks (the state at `t = 0`, a shadow written, the horizon reached) hold at any
    /// horizon. Don't lengthen it: at `T = 1` `none` × Yoshida-6's shadowed march is over the budget.
    const SHADOW_T: f64 = 0.5;

    /// The shadow-on variants' single dispatches (`survey_variants_gpu`, `survey_variants_gpu_shadow_changes_nothing`)
    /// do at most [`ONE_SHOT_BUDGET`] units of work a thread. Criterion, fixed before the run: every shadow-on variant
    /// those tests dispatch, on their records (the bench quad to [`SHADOW_T`], its own stops and stopped at the last
    /// landing), on the CPU lane.
    #[test]
    fn survey_variants_single_dispatch_budget() {
        let (slots, key) = bench(SHADOW_T);
        let last = at_last_landing(&slots, &key);
        for v in SurveyVariant::all().into_iter().filter(|v| v.ftle) {
            check_one_dispatch(v, &slots, &key);
            check_one_dispatch(v, &last, &key);
        }
    }

    negative_control!(
        survey_variants_single_dispatch_budget,
        "a shadow-on variant's march of the bench quad to T = 60 in one dispatch",
        expected = "over the one-shot budget",
        {
            let (slots, key) = bench(60.0);
            let v = SurveyVariant::all()
                .into_iter()
                .find(|v| v.ftle)
                .expect("a shadow-on variant");
            check_one_dispatch(v, &at_last_landing(&slots, &key), &key);
        }
    );

    /// The pair's GPU dispatch against its expectation, both runs; returns the stopped run's compared count.
    fn check_pair(h: &GpuHarness, pipes: &mut SurveyVariantPipelines, v: SurveyVariant) {
        let what = format!(
            "{:?} × {:?}",
            v.integrator.regularisation, v.integrator.stepper
        );
        for stop in [None, Some(STOPPED_AT)] {
            let (slots, key, cpu_states, bounds) = expectation(v, stop);
            let (states, shadows) = gpu(h, pipes, v, &slots, &key, params());
            assert!(shadows.iter().all(|&w| w == 0), "{v:?}: a shadow was bound");
            let (worst, compared) =
                check_regularised(&states, &cpu_states, &what, bounds, stop.is_some());
            if stop.is_some() {
                check_compared(compared, &what);
            }
            eprintln!(
                "{what}, {}: largest (r, p) difference {worst:.3e} over {compared} fixture(s), bounds {bounds:?}",
                if stop.is_some() { "stopped" } else { "horizon" }
            );
        }
    }

    #[test]
    fn survey_variants_regularised_gpu() {
        let h = GpuHarness::new().unwrap_or_else(|e| panic!("{e}"));
        let mut pipes = SurveyVariantPipelines::new(modules(), FastMath::default());
        let wanted = regularised();
        assert_eq!(wanted.len(), 11, "the regularised entries");
        pipes
            .prepare(h.device(), &wanted)
            .unwrap_or_else(|e| panic!("{e}"));
        for v in wanted.iter().copied() {
            check_pair(&h, &mut pipes, v);
        }
        assert_eq!(pipes.made().count(), wanted.len());
    }

    /// The frame `Survey::marching` dispatches is the pair's entry's, word for word.
    #[test]
    fn survey_variants_regularised_gpu_production_path() {
        use engine::flat_grid::{Survey, SurveyPipelines};
        let h = GpuHarness::new().unwrap_or_else(|e| panic!("{e}"));
        let pair = engine::contract::sim_config::Integrator {
            regularisation: Regularisation::LogH,
            stepper: engine::contract::sim_config::Stepper::Rk4,
        };
        let variant = SurveyVariant::new(pair, false).expect("compiled");
        let (slots, key) = fixture_slots(None);
        let mut pipes = SurveyVariantPipelines::new(modules(), FastMath::default());
        let (by_table, _) = gpu(&h, &mut pipes, variant, &slots, &key, params());
        let base = std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/spirv/survey.wgsl"),
        )
        .expect("target/spirv/survey.wgsl: run `cargo xtask build-kernel` first");
        let p = SurveyPipelines::new(h.device(), &base, modules(), FastMath::default())
            .unwrap_or_else(|e| panic!("{e}"));
        let survey = Survey::new(h.device(), &FlatGrid::new(0), &key, 0, &slots, false)
            .map(|s| s.marching(pair))
            .unwrap_or_else(|e| panic!("{e}"));
        survey
            .march(h.device(), h.queue(), &p)
            .unwrap_or_else(|e| panic!("{e}"));
        let by_survey = survey
            .states(h.device(), h.queue())
            .unwrap_or_else(|e| panic!("{e}"));
        check_same_words(&by_survey, &by_table);
        // The pair's own entry and the list's three passes: the march needs nothing else.
        assert_eq!(
            p.created(),
            4,
            "the march created more than the pair's entry and the list's passes"
        );
    }

    /// The pairs of the restart test: a `none` pair and a regularised one, which differ in every sample's march.
    fn restart_pairs() -> [engine::contract::sim_config::Integrator; 2] {
        use engine::contract::sim_config::{Integrator, Stepper};
        [Regularisation::None, Regularisation::LogH].map(|regularisation| Integrator {
            regularisation,
            stepper: Stepper::Rk4,
        })
    }

    /// Panics unless `restarted` is `fresh`, word for word.
    fn check_restart(restarted: &[u32], fresh: &[u32]) {
        assert!(
            restarted == fresh,
            "the restarted run is not the fresh run's"
        );
    }

    /// Changing the pair after a run restarts from the initial conditions: `Survey::restart_as` after pair A's run gives
    /// the states a fresh frame of pair B gives, bit for bit (criterion fixed before the run: every word equal; and the two
    /// pairs' fresh states differ, so the comparison tells a restart from a reuse).
    #[test]
    fn survey_variants_integrator_change_restarts() {
        use engine::flat_grid::{Survey, SurveyPipelines};
        let h = GpuHarness::new().unwrap_or_else(|e| panic!("{e}"));
        let (slots, key) = fixture_slots(None);
        let [a, b] = restart_pairs();
        let base = std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/spirv/survey.wgsl"),
        )
        .expect("target/spirv/survey.wgsl: run `cargo xtask build-kernel` first");
        let p = SurveyPipelines::new(h.device(), &base, modules(), FastMath::default())
            .unwrap_or_else(|e| panic!("{e}"));
        let run = |s: &Survey| {
            s.march(h.device(), h.queue(), &p)
                .unwrap_or_else(|e| panic!("{e}"));
            s.states(h.device(), h.queue())
                .unwrap_or_else(|e| panic!("{e}"))
        };
        let frame = |pair| {
            Survey::new(h.device(), &FlatGrid::new(0), &key, 0, &slots, false)
                .map(|s| s.marching(pair))
                .unwrap_or_else(|e| panic!("{e}"))
        };
        let fresh = run(&frame(b));
        let mut mid = frame(a);
        let by_a = run(&mid);
        assert!(by_a != fresh, "the two pairs marched the same words");
        mid.restart_as(h.queue(), b, &slots)
            .unwrap_or_else(|e| panic!("{e}"));
        check_restart(&run(&mid), &fresh);
        // The same pair is no change: the march is left where it is.
        mid.restart_as(h.queue(), b, &slots)
            .unwrap_or_else(|e| panic!("{e}"));
        check_restart(&run(&mid), &fresh);
    }

    negative_control!(
        survey_variants_integrator_change_restarts,
        "the new pair marched over the old pair's finished slots, no restart",
        expected = "the restarted run is not the fresh run's",
        {
            // `lane` over `slots` on top of `states`, as the lane's dispatch does: a slot already finished is left as it is.
            fn host_run(
                lane: kernel::stage::survey_variants::PlainLane,
                states: Vec<u32>,
                slots: &Slots,
                key: &MarchKey,
            ) -> Vec<u32> {
                let u = survey_uniforms(key, slots.len() as u32).unwrap_or_else(|e| panic!("{e}"));
                let on_top = Slots {
                    records: slots.records.clone(),
                    states,
                };
                cpu_rounds(lane, &u, &key.loop_values.thresholds, &on_top, |_, _| true)
                    .0
                    .states
            }
            let (slots, key) = fixture_slots(None);
            let [a, b] = restart_pairs();
            let lane = |i| plain_lane(i).expect("a lane");
            let fresh = host_run(lane(b), slots.states.clone(), &slots, &key);
            let by_a = host_run(lane(a), slots.states.clone(), &slots, &key);
            assert!(by_a != fresh, "the two pairs marched the same words");
            let reused = host_run(lane(b), by_a, &slots, &key);
            check_restart(&reused, &fresh);
        }
    );

    fn check_same_words(a: &[u32], b: &[u32]) {
        assert!(a == b, "the frame's words are not the pair's entry's");
    }

    /// The host half of the pair tests, for every pair, with no GPU: each pair's lane has a bound, and at the stopped run
    /// the criteria can be met.
    #[test]
    fn survey_variants_pair_bounds() {
        for v in regularised().into_iter().chain(
            SurveyVariant::all()
                .into_iter()
                .filter(|v| !v.ftle && v.integrator.regularisation == Regularisation::None),
        ) {
            let (_, _, _, bounds) = expectation(v, Some(STOPPED_AT));
            let (_, _, _, at_horizon) = expectation(v, None);
            eprintln!(
                "{:?}: stopped {bounds:?}, horizon {at_horizon:?}",
                v.integrator
            );
        }
    }

    negative_control!(
        survey_variants_pair_bounds,
        "a pair that amplifies a one-ulp change past the ceiling at the stopped run",
        expected = "no fixture has a bound at landing",
        {
            check_ceiling(
                regularised()[0],
                [bound_of(Some(2.0 * SENSITIVITY_CEILING)); 2],
            );
        }
    );

    negative_control!(
        survey_variants_regularised_gpu,
        "the CPU lane of logH × RK4 compared with the lane of no regularisation × RK4",
        expected = "is off the CPU's",
        {
            let (slots, key) = fixture_slots(None);
            let u = survey_uniforms(&key, slots.len() as u32).unwrap_or_else(|e| panic!("{e}"));
            let rk4 = |regularisation| {
                SurveyVariant::new(
                    engine::contract::sim_config::Integrator {
                        regularisation,
                        stepper: engine::contract::sim_config::Stepper::Rk4,
                    },
                    false,
                )
                .expect("compiled")
            };
            check_regularised(
                &cpu(rk4(Regularisation::None), &slots, &key, &u),
                &cpu(rk4(Regularisation::LogH), &slots, &key, &u),
                "none × RK4 against logH × RK4",
                [Some(BOUND_FLOOR); 2],
                false,
            );
        }
    );

    negative_control!(
        survey_variants_regularised_gpu_bound,
        "the CPU lane's final state moved by twice the bound",
        expected = "the final state is off the CPU's",
        {
            let v = regularised()[0];
            let (slots, key) = fixture_slots(None);
            let u = survey_uniforms(&key, slots.len() as u32).unwrap_or_else(|e| panic!("{e}"));
            let cpu_states = cpu(v, &slots, &key, &u);
            let mut moved = cpu_states.clone();
            let mut s = load_state(&moved, 0);
            s.r[0][0] += 2.0 * BOUND_FLOOR * s.r[0][0].abs().max(1.0);
            kernel::stage::survey::store_state(&mut moved, 0, &s);
            check_regularised(
                &moved,
                &cpu_states,
                "a moved state",
                [Some(BOUND_FLOOR); 2],
                false,
            );
        }
    );

    negative_control!(
        survey_variants_regularised_gpu_stopped,
        "a stopped run whose two fixtures have no bound compares no numbers",
        expected = "no fixture was compared as numbers",
        {
            let v = regularised()[0];
            let (slots, key) = fixture_slots(Some(STOPPED_AT));
            let u = survey_uniforms(&key, slots.len() as u32).unwrap_or_else(|e| panic!("{e}"));
            let states = cpu(v, &slots, &key, &u);
            let (_, compared) = check_regularised(&states, &states, "no bounds", [None; 2], true);
            check_compared(compared, "no bounds");
        }
    );

    negative_control!(
        survey_variants_regularised_gpu_production_path,
        "the default pair's entry compared with logH × RK4's",
        expected = "are not the pair's entry's",
        {
            let (slots, key) = fixture_slots(None);
            let u = survey_uniforms(&key, slots.len() as u32).unwrap_or_else(|e| panic!("{e}"));
            let at = |regularisation| {
                SurveyVariant::new(
                    engine::contract::sim_config::Integrator {
                        regularisation,
                        stepper: engine::contract::sim_config::Stepper::Rk4,
                    },
                    false,
                )
                .expect("compiled")
            };
            check_same_words(
                &cpu(at(Regularisation::Heggie), &slots, &key, &u),
                &cpu(at(Regularisation::LogH), &slots, &key, &u),
            );
        }
    );
}

mod quad_source {
    //! The GPU's quad source on a GPU (`engine::quadtree::gpu`): the same quad asked of it and of the CPU's source. The GPU
    //! is the harness's (`validation::gpu::GpuHarness`): lavapipe in CI, Metal on the Mac.
    //!
    //! **The criteria, fixed before any run.** The GPU's march is the survey's speed-first f32 on the device, so its quad
    //! is the CPU's structurally, not bit for bit; chaos carries a last-place difference across a basin's edge.
    //! - Layout, exact: both bodies stored, the same size, one outcome and one record a sample, the same read-side values,
    //!   and every sample's `ICDescriptor` the CPU's bit for bit (the decode is the CPU's own in both); the GPU's source
    //!   keyed on a GPU, not the CPU.
    //! - Agreement, counted: a sample whose outcome class (its state) differs from the CPU's is explained where it lies on a
    //!   basin's edge of the CPU's quad, where one of its eight neighbours there has the GPU's class: the band in which a
    //!   rounding difference moves a sample's class. The quad agrees when no differing sample is unexplained and at most
    //!   [`GROSS_MISMATCH`] of the samples differ, the line `examples/gpu_field_render.rs` holds its cross-check to.
    //!   Reported: the samples, the differing ones, explained and not, and those of the same class with another detail.
    //! - Control: the GPU's slots read back in mirrored order, which moves classes far from any edge.
    //!
    //! **Domain**: one quad of one plane at `T = 4`, the default pair and escape rule, on this machine's GPU backend.

    use std::path::PathBuf;
    use std::time::{Duration, Instant};

    use engine::contract::sim_config::{Horizon, SimConfig, Window};
    use engine::field::{Cpu, FieldBackend, Stored};
    use engine::field_service::Body;
    use engine::first_slice::Quad as SliceQuad;
    use engine::quadtree::cache::{QuadKey, Source};
    use engine::quadtree::device::{Device, Gpu};
    use engine::quadtree::gpu::{gpu_source, Modules, OnGpu, SurveyField};
    use engine::quadtree::march::Threaded;
    use engine::quadtree::planner::{QuadSource, Request};
    use engine::quadtree::{Quad, QuadAddress};
    use kernel::chart::Latent;

    use super::{harness, root};

    /// The most samples that may change class, as a fraction of the quad.
    const GROSS_MISMATCH: f64 = 0.05;

    /// The quad's texels across.
    const N: usize = 32;

    /// The horizon: samples collide, escape and stay bound by it.
    const HORIZON: f64 = 4.0;

    /// How long a test waits for a quad.
    const WAIT: Duration = Duration::from_secs(1800);

    fn spirv() -> PathBuf {
        root().join("target/spirv")
    }

    /// The harness's device as a quad key holds it.
    fn identity(modules: &Modules) -> Device {
        let opened = harness().adapter_info();
        let mut info = wgpu::AdapterInfo::new(wgpu::DeviceType::Other, opened.backend);
        info.name = opened.name.clone();
        info.driver = opened.driver.clone();
        info.driver_info = opened.driver_info.clone();
        let reported = engine::quadtree::device::reported_driver(&info);
        let driver = if reported.is_empty() {
            validation::cross_backend::os_build().unwrap_or_default()
        } else {
            reported
        };
        Gpu::native(&info, &driver, modules.hash()).unwrap_or_else(|e| panic!("{e}"))
    }

    /// The GPU's quad source on the harness's device, its slots read back in mirrored order where `mirrored`.
    fn gpu(mirrored: bool) -> Threaded {
        gpu_with(|run| {
            if mirrored {
                faulty(run)
            } else {
                SurveyField::new(run)
            }
        })
    }

    /// The GPU's quad source on the harness's device, its field `field` makes of the device's march.
    fn gpu_with(field: impl FnOnce(OnGpu) -> SurveyField<OnGpu>) -> Threaded {
        let modules = Modules::read(&spirv()).unwrap_or_else(|e| panic!("{e}"));
        let h = harness();
        let run = OnGpu::new(h.device(), h.queue(), &modules.base, modules.loader())
            .unwrap_or_else(|e| panic!("{e}"));
        gpu_source(field(run), identity(&modules))
    }

    #[cfg(feature = "controls")]
    fn faulty(run: OnGpu) -> SurveyField<OnGpu> {
        SurveyField::faulty(run, engine::quadtree::gpu::Fault::Reversed)
    }

    #[cfg(not(feature = "controls"))]
    fn faulty(_: OnGpu) -> SurveyField<OnGpu> {
        unreachable!("the mirrored source is a control's")
    }

    /// The plane the flat grid's GPU tests sample, at `HORIZON`.
    fn anchor() -> SimConfig {
        let e = |k: usize| core::array::from_fn(|i| if i == k { 1.0f32 } else { 0.0 });
        let quad = SliceQuad {
            chart: Latent {
                z0: [0.180, 0.410, 0.0, -0.227, 0.0, 0.312, 0.333, 0.333].map(|x: f64| x as f32),
                q1: e(0),
                q2: e(1),
            },
            window: Window::SQUARE,
            size: [1, 1],
        };
        SimConfig {
            horizon: Horizon::at(HORIZON),
            ..quad.sim_key()
        }
    }

    /// The root quad's request with its records at `landing`.
    fn request_at(source: &dyn QuadSource, landing: Option<u32>) -> Request {
        let anchor = anchor();
        let quad = Quad {
            address: QuadAddress {
                level: 0,
                i: 0,
                j: 0,
            },
            n: N,
        };
        Request {
            quad,
            sim: quad.sim(&anchor),
            key: QuadKey::from(&anchor, &quad, Source::Real(source.device())).at_landing(landing),
            checker: None,
        }
    }

    fn deliver(source: &mut dyn QuadSource) -> (Stored, Request) {
        deliver_at(source, None)
    }

    fn deliver_at(source: &mut dyn QuadSource, landing: Option<u32>) -> (Stored, Request) {
        let request = request_at(source, landing);
        let job = source.submit(&request);
        let end = Instant::now() + WAIT;
        loop {
            if let Some(d) = source.poll(1).into_iter().next() {
                assert_eq!(d.job, job);
                return match d.result.unwrap_or_else(|e| panic!("{e}")) {
                    Body::Stored(s) => (s, request),
                    Body::Outcomes { why, .. } => panic!("no records: {why}"),
                };
            }
            assert!(Instant::now() < end, "the quad was never delivered");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Two different quads asked for before either is polled, each against the same quad marched with nothing beside it,
    /// every sample's outcome and record bit for bit; `whose` is the lone quad an answer is held to.
    fn check_two_at_once(whose: fn(usize) -> usize) {
        const SIDE: usize = 8;
        let mut source = gpu(false);
        let anchor = anchor();
        let asks = [0, 1].map(|i| {
            let address = QuadAddress { level: 1, i, j: 0 };
            let quad = Quad { address, n: SIDE };
            Request {
                quad,
                sim: quad.sim(&anchor),
                key: QuadKey::from(&anchor, &quad, Source::Real(source.device())),
                checker: None,
            }
        });
        let mut march = |asks: &[Request]| -> Vec<Stored> {
            // No march kept from the time before, or the second time would only read it again.
            source.keep(&[]);
            let jobs: Vec<_> = asks.iter().map(|r| source.submit(r)).collect();
            let mut got: Vec<Option<Stored>> = jobs.iter().map(|_| None).collect();
            let end = Instant::now() + WAIT;
            while got.iter().any(Option::is_none) {
                for d in source.poll(usize::MAX) {
                    let at = jobs
                        .iter()
                        .position(|j| *j == d.job)
                        .expect("a job asked for");
                    match d.result.unwrap_or_else(|e| panic!("{e}")) {
                        Body::Stored(s) => got[at] = Some(s),
                        Body::Outcomes { why, .. } => panic!("no records: {why}"),
                    }
                }
                assert!(Instant::now() < end, "the quads were never delivered");
                std::thread::sleep(Duration::from_millis(5));
            }
            got.into_iter().flatten().collect()
        };
        let alone = [march(&asks[..1]).remove(0), march(&asks[1..]).remove(0)];
        assert!(alone[0].records != alone[1].records, "the quads are alike");
        for (i, together) in march(&asks).iter().enumerate() {
            let alone = &alone[whose(i)];
            assert!(
                together.field == alone.field && together.records == alone.records,
                "a quad marched beside another is not the quad marched alone"
            );
        }
    }

    #[test]
    fn two_quads_at_once_on_the_gpu_are_each_as_marched_alone() {
        check_two_at_once(|i| i);
    }

    validation::negative_control!(
        two_quads_at_once_on_the_gpu_are_each_as_marched_alone,
        "the two answers taken for each other",
        expected = "a quad marched beside another is not the quad marched alone",
        {
            check_two_at_once(|i| 1 - i);
        }
    );

    /// What the agreement counted.
    #[derive(Debug, Default)]
    struct Agreement {
        samples: usize,
        differing: usize,
        explained: usize,
        unexplained: Vec<(usize, usize, u32, u32)>,
        detail_only: usize,
    }

    fn agreement(cpu: &Stored, gpu: &Stored) -> Agreement {
        let [w, h] = cpu.field.size;
        let state = |s: &Stored, x: usize, y: usize| s.field.outcomes[y * w + x].state;
        let mut a = Agreement {
            samples: w * h,
            ..Agreement::default()
        };
        for y in 0..h {
            for x in 0..w {
                let (c, g) = (state(cpu, x, y), state(gpu, x, y));
                if c == g {
                    if cpu.field.outcomes[y * w + x] != gpu.field.outcomes[y * w + x] {
                        a.detail_only += 1;
                    }
                    continue;
                }
                a.differing += 1;
                let edge = (y.saturating_sub(1)..(y + 2).min(h)).any(|v| {
                    (x.saturating_sub(1)..(x + 2).min(w))
                        .any(|u| (u, v) != (x, y) && state(cpu, u, v) == g)
                });
                if edge {
                    a.explained += 1;
                } else {
                    a.unexplained.push((x, y, c, g));
                }
            }
        }
        a
    }

    fn check(mirrored: bool) {
        let mut cpu = Threaded::with_workers(std::sync::Arc::new(Cpu), 2);
        let mut on_gpu = gpu(mirrored);
        assert!(
            matches!(on_gpu.device(), Device::Gpu(_)),
            "the GPU's source is keyed on the CPU"
        );
        let (c, to_cpu) = deliver(&mut cpu);
        let started = Instant::now();
        let (g, to_gpu) = deliver(&mut on_gpu);
        println!(
            "quad source gpu: {N}×{N} at T = {HORIZON} on {} in {:.1} s",
            on_gpu.device(),
            started.elapsed().as_secs_f64()
        );
        assert_ne!(to_cpu.key, to_gpu.key, "the two quads share a key");
        assert_eq!(c.field.size, g.field.size, "the sizes differ");
        assert_eq!(
            (g.field.outcomes.len(), g.records.len()),
            (N * N, N * N),
            "the GPU's quad is not one outcome and one record a sample"
        );
        assert_eq!(c.read, g.read, "the read-side values differ");
        let descriptors = (0..N * N)
            .filter(|&i| c.records[i].ic != g.records[i].ic)
            .count();
        assert_eq!(descriptors, 0, "an ICDescriptor differs from the CPU's");
        assert_eq!(
            c.field.outcomes,
            Cpu.stored(&to_cpu.sim, [N, N])
                .expect("the CPU's quad")
                .field
                .outcomes,
            "the CPU's source is not the CPU's field"
        );
        let a = agreement(&c, &g);
        println!(
            "quad source gpu: {} samples, {} differ in class ({:.2} %, line {:.0} %): {} explained by a basin edge, {} \
             unexplained {:?}; {} of the same class with another detail",
            a.samples,
            a.differing,
            100.0 * a.differing as f64 / a.samples as f64,
            100.0 * GROSS_MISMATCH,
            a.explained,
            a.unexplained.len(),
            a.unexplained.iter().take(8).collect::<Vec<_>>(),
            a.detail_only
        );
        println!("quad source gpu: CPU classes {:?}", c.field.histogram());
        println!("quad source gpu: GPU classes {:?}", g.field.histogram());
        assert!(
            a.unexplained.is_empty(),
            "a sample changed class away from any basin edge"
        );
        assert!(
            a.differing as f64 <= GROSS_MISMATCH * a.samples as f64,
            "more samples changed class than the line allows"
        );
    }

    #[test]
    fn a_gpu_quad_agrees_with_the_cpus_structurally() {
        check(false);
    }

    validation::negative_control!(
        a_gpu_quad_agrees_with_the_cpus_structurally,
        "the GPU's slots read back in mirrored order",
        expected = "a sample changed class away from any basin edge",
        {
            check(true);
        }
    );

    /// The landing the quads are asked at: `t = 2` of the horizon 4, `Δ_sync = 1/8`.
    const LANDING: u32 = 16;

    /// Pass criteria, written before the run: the root quad asked at landing 16 of the GPU's source is delivered with
    /// the CPU's read-side values at that landing (its `horizon_steps`), one outcome and one record a sample, and the
    /// same agreement in class as at the horizon: no sample changes class away from a basin edge, and at most
    /// `GROSS_MISMATCH` of them change at all. Controls: the GPU's field marching every quad to the horizon delivers the
    /// horizon's read-side values under the landing's key; and its slots stopped at the landing under the horizon's
    /// loop values label the samples undecided there `running`, away from any basin edge.
    fn check_landing(field: impl FnOnce(OnGpu) -> SurveyField<OnGpu>) {
        let mut cpu = Threaded::with_workers(std::sync::Arc::new(Cpu), 2);
        let mut on_gpu = gpu_with(field);
        let (c, to_cpu) = deliver_at(&mut cpu, Some(LANDING));
        let (g, _) = deliver_at(&mut on_gpu, Some(LANDING));
        let own = Cpu
            .stored_at(
                &to_cpu.sim,
                [N, N],
                0,
                Some(LANDING),
                &engine::field::Cancel::new(),
            )
            .expect("the CPU's quad at the landing")
            .expect("a march nothing cancelled");
        assert_eq!(
            c.read, own.read,
            "the CPU's source is not the CPU's quad at the landing"
        );
        assert_eq!(
            g.read, c.read,
            "the GPU's quad is not at the landing asked for"
        );
        assert_eq!(
            (g.field.outcomes.len(), g.records.len()),
            (N * N, N * N),
            "the GPU's quad is not one outcome and one record a sample"
        );
        let a = agreement(&c, &g);
        println!(
            "quad source gpu at landing {LANDING}: {} samples, {} differ in class: {} explained by a basin edge, {} \
             unexplained; CPU classes {:?}; GPU classes {:?}",
            a.samples,
            a.differing,
            a.explained,
            a.unexplained.len(),
            c.field.histogram(),
            g.field.histogram()
        );
        assert!(
            a.unexplained.is_empty(),
            "a sample changed class away from any basin edge"
        );
        assert!(
            a.differing as f64 <= GROSS_MISMATCH * a.samples as f64,
            "more samples changed class than the line allows"
        );
    }

    #[test]
    fn a_gpu_quad_at_a_landing_agrees_with_the_cpus() {
        check_landing(SurveyField::new);
    }

    validation::negative_control!(
        a_gpu_quad_at_a_landing_agrees_with_the_cpus,
        "the GPU's field marching every quad to the horizon",
        expected = "the GPU's quad is not at the landing asked for",
        {
            check_landing(|run| {
                SurveyField::faulty(run, engine::quadtree::gpu::Fault::IgnoreLanding)
            });
        }
    );

    /// The survey's field on the harness's device, `field` making it of the device's march.
    fn field_with(field: impl FnOnce(OnGpu) -> SurveyField<OnGpu>) -> SurveyField<OnGpu> {
        let modules = Modules::read(&spirv()).unwrap_or_else(|e| panic!("{e}"));
        let h = harness();
        let run = OnGpu::new(h.device(), h.queue(), &modules.base, modules.loader())
            .unwrap_or_else(|e| panic!("{e}"));
        field(run)
    }

    /// Pass criteria, written before the run: the root quad of the plane, kept on the device ([`SurveyField::kept`]) and
    /// asked for landings 1 to 32 in turn and then the horizon, is at every landing the device's own march from 0 to it
    /// ([`FieldBackend::stored_at`] on the same device) bit for bit: every sample's outcome and record, and the read-side
    /// values. Against the CPU's kept march at the same landings it agrees structurally, as a quad at a landing does: the
    /// same read-side values, no sample changing class away from a basin edge, at most `GROSS_MISMATCH` changing at all.
    /// Control: the kept survey with its carried states zeroed before every landing but its first differs from the
    /// device's march from 0.
    fn check_kept(field: impl FnOnce(OnGpu) -> SurveyField<OnGpu>) {
        let kept_field = field_with(field);
        let from_zero = field_with(SurveyField::new);
        let request = request_at(&Threaded::with_workers(std::sync::Arc::new(Cpu), 1), None);
        let (sim, size) = (request.sim.clone(), [N, N]);
        let mut kept = kept_field
            .kept(&sim, size, 0)
            .expect("the survey keeps its march")
            .unwrap_or_else(|e| panic!("{e}"));
        let mut cpu = engine::field::CpuKept::new(&sim, size, 0).unwrap_or_else(|e| panic!("{e}"));
        let top = kept.top();
        for landing in (1..=top).map(Some).chain([None]) {
            let cancel = engine::field::Cancel::new();
            let got = kept
                .to(landing, &cancel)
                .unwrap_or_else(|e| panic!("{e}"))
                .expect("a landing nothing cancelled");
            let want = from_zero
                .stored_at(&sim, size, 0, landing, &cancel)
                .unwrap_or_else(|e| panic!("{e}"))
                .expect("a march nothing cancelled");
            let differ = (0..N * N)
                .filter(|&i| {
                    got.field.outcomes[i] != want.field.outcomes[i]
                        || got.records[i] != want.records[i]
                })
                .count();
            let on_cpu = engine::field::Kept::to(&mut cpu, landing, &cancel)
                .unwrap_or_else(|e| panic!("{e}"))
                .expect("a landing nothing cancelled");
            let a = agreement(&on_cpu, &got);
            println!(
                "kept on the device at landing {landing:?}: {differ} of {} differ from the device's march from 0; \
                 against the CPU's kept march {} differ in class, {} unexplained",
                N * N,
                a.differing,
                a.unexplained.len()
            );
            assert_eq!(
                differ, 0,
                "the kept survey on the device differs from its march from 0"
            );
            assert_eq!(got.read, want.read, "the read-side values differ");
            assert_eq!(got.read, on_cpu.read, "the CPU's read-side values differ");
            assert!(
                a.unexplained.is_empty(),
                "a sample changed class away from any basin edge"
            );
            assert!(
                a.differing as f64 <= GROSS_MISMATCH * a.samples as f64,
                "more samples changed class than the line allows"
            );
        }
    }

    #[test]
    fn a_kept_gpu_quad_is_the_devices_march_from_zero_at_every_landing() {
        check_kept(SurveyField::new);
    }

    #[cfg(feature = "controls")]
    mod kept_forgets_carried {
        use super::*;
        validation::negative_control!(
            a_kept_gpu_quad_is_the_devices_march_from_zero_at_every_landing,
            "the kept survey's carried states zeroed before every landing but its first",
            expected = "the kept survey on the device differs from its march from 0",
            {
                check_kept(|run| {
                    SurveyField::faulty(run, engine::quadtree::gpu::Fault::ForgetCarried)
                });
            }
        );
    }

    /// Pass criteria, written before the run: the root quad marched on the device from 0 to landing 16, and kept on it
    /// to landings 1, 16 and then the horizon, carries an echo whose every value the device received as the CPU sent
    /// it, bit for bit, and as the CPU's own march to that landing holds it. Control: the field marching every quad to
    /// the horizon, whose device received the horizon's landings.
    fn check_echo(field: impl Fn(OnGpu) -> SurveyField<OnGpu>) {
        let on_gpu = field_with(field);
        let request = request_at(&Threaded::with_workers(std::sync::Arc::new(Cpu), 1), None);
        let (sim, size) = (request.sim.clone(), [N, N]);
        let cancel = engine::field::Cancel::new();
        let check = |how: &str, landing: Option<u32>, got: Option<engine::field::Stored>| {
            let got = got.expect("a march nothing cancelled").echo;
            let got = got.expect("a march on the device echoes its uniforms");
            let cpu = Cpu
                .stored_at(&sim, size, 0, landing, &cancel)
                .unwrap_or_else(|e| panic!("{e}"))
                .expect("a march nothing cancelled")
                .echo
                .expect("the CPU's march echoes its uniforms");
            assert_eq!(
                got.received, cpu.sent,
                "{how} at {landing:?}: the device received other values than the CPU's"
            );
            assert!(
                got.agrees(),
                "{how} at {landing:?}: received otherwise than sent"
            );
        };
        let mut kept = on_gpu
            .kept(&sim, size, 0)
            .expect("the survey keeps its march")
            .unwrap_or_else(|e| panic!("{e}"));
        for landing in [Some(1), Some(LANDING), None] {
            let got = kept.to(landing, &cancel).unwrap_or_else(|e| panic!("{e}"));
            check("kept", landing, got);
        }
        let from_zero = on_gpu.stored_at(&sim, size, 0, Some(LANDING), &cancel);
        let from_zero = from_zero.unwrap_or_else(|e| panic!("{e}"));
        check("from 0", Some(LANDING), from_zero);
    }

    #[test]
    fn a_gpu_quad_echoes_the_cpus_uniforms() {
        check_echo(SurveyField::new);
    }

    validation::negative_control!(
        a_gpu_quad_echoes_the_cpus_uniforms,
        "the GPU's field marching every quad to the horizon",
        expected = "the device received other values than the CPU's",
        check_echo(|run| { SurveyField::faulty(run, engine::quadtree::gpu::Fault::IgnoreLanding) })
    );

    /// Pass criteria, written before the run: the root quad kept on the device, landing 1 whole, then landings 2 to 8
    /// checkered ([`engine::checkerboard::Checker`] of the root at each): every texel's record is the device's own march
    /// from 0 bit for bit at the landing its phase puts it on (the landing on its phase, the one before off it). The
    /// count of texels marched is the host's count of the parity it set, so it is printed and not asserted: the records
    /// are what the device did. Control: the checkered landings dispatched with no parity in the uniform, so the held
    /// texels march to the landing.
    fn check_checkered(field: impl FnOnce(OnGpu) -> SurveyField<OnGpu>) {
        let kept_field = field_with(field);
        let from_zero = field_with(SurveyField::new);
        let request = request_at(&Threaded::with_workers(std::sync::Arc::new(Cpu), 1), None);
        let (sim, size) = (request.sim.clone(), [N, N]);
        let mut kept = kept_field
            .kept(&sim, size, 0)
            .expect("the survey keeps its march")
            .unwrap_or_else(|e| panic!("{e}"));
        let mut reference = std::collections::HashMap::new();
        for k in 1..=8u32 {
            let cancel = engine::field::Cancel::new();
            let checker = (k > 1).then(|| {
                engine::checkerboard::Checker::at(engine::quadtree::QuadAddress::root(), size, k)
            });
            let got = kept
                .to_checkered(Some(k), checker, &cancel)
                .unwrap_or_else(|e| panic!("{e}"))
                .expect("a landing nothing cancelled");
            let mut differ = 0;
            for i in 0..N * N {
                let t = match checker {
                    Some(c) if !c.marches(i) => k - 1,
                    _ => k,
                };
                let want = reference.entry(t).or_insert_with(|| {
                    from_zero
                        .stored_at(&sim, size, 0, Some(t), &cancel)
                        .unwrap_or_else(|e| panic!("{e}"))
                        .expect("a march nothing cancelled")
                });
                differ += usize::from(
                    got.field.outcomes[i] != want.field.outcomes[i]
                        || got.records[i] != want.records[i],
                );
            }
            println!(
                "checkered on the device at landing {k}: {} of {} texels set to march; {differ} differ from the device's \
                 march from 0 at their own landing",
                kept.marched(),
                N * N
            );
            assert_eq!(
                differ, 0,
                "a checkered texel on the device differs from the device's march from 0 at its own landing"
            );
        }
    }

    #[test]
    fn a_checkered_gpu_quad_holds_half_its_texels_one_landing_behind() {
        check_checkered(SurveyField::new);
    }

    #[cfg(feature = "controls")]
    mod checkered_without_parity {
        use super::*;
        validation::negative_control!(
            a_checkered_gpu_quad_holds_half_its_texels_one_landing_behind,
            "the checkered landings dispatched with no parity in the uniform",
            expected = "differs from the device's march from 0 at its own landing",
            {
                check_checkered(|run| {
                    SurveyField::faulty(run, engine::quadtree::gpu::Fault::IgnoreParity)
                });
            }
        );
    }

    /// The device's own labels: the read-side values are the landing's, but the survey's loop values the horizon's, so
    /// a sample undecided at the landing reads `running`, a class no CPU sample has.
    #[cfg(feature = "controls")]
    mod landing_uncapped {
        use super::*;
        validation::negative_control!(
            a_gpu_quad_at_a_landing_agrees_with_the_cpus,
            "the GPU's slots stopped at the landing under the horizon's loop values",
            expected = "a sample changed class away from any basin edge",
            {
                check_landing(|run| {
                    SurveyField::faulty(run, engine::quadtree::gpu::Fault::UncappedKey)
                });
            }
        );
    }
}
