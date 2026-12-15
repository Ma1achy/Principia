//! The survey's march on Metal and DX12, where naga's MSL and HLSL writers print a loop's continuing block above its
//! body (`engine::compute`'s continuing-block pinning): a regularised pair's march loop misread that way never sees
//! its interval land. Vulkan's SPIR-V keeps the body's values and the CI shards already compare every pair there, so
//! on any other backend these tests print that they skipped; no CI job runs them.
//!
//! **The criteria, fixed before the run:**
//! - `regularised_march_returns`: a quad of figure-eights at `T = 1`, to the horizon's landing 8 (tick 1000), marched
//!   by Heggie × KDK, Aarseth–Zare × RK4 and logH × RK4: the march returns within 120 s of its first dispatch, the
//!   frame's pipelines created before the clock starts, and every lane ends at `t_end_step` 1000 with the CPU lane's
//!   label and exactly the CPU lane's `total_substeps`.
//! - `inertia_accumulates`: a hierarchical triple whose third body, off the centre of mass, flies outward, marched by
//!   none × RK4 to the same stop: every lane's stored `I_max` level, a ratio of two moments of inertia, is the CPU
//!   lane's, and so are its label and `t_end_step`. A moment of inertia that lost its last body's term would store
//!   another level: the test first checks, on the CPU, that it does for this start.
//!
//! **Controls**, on the CPU so that they fail on every backend: the CPU lanes stopped at landing 4 taken as the words
//! under test, and the CPU lanes with the level of the inertia without the third body's term.

use std::path::{Path, PathBuf};
use std::sync::{mpsc, OnceLock};
use std::time::{Duration, Instant};

use engine::contract::fast_math::FastMath;
use engine::contract::sim_config::{Integrator, Regularisation, Stepper};
use engine::first_slice::{narrow, uniforms, MarchKey};
use engine::flat_grid::{cpu_rounds, survey_uniforms, FlatGrid, Slots, Survey, SurveyPipelines};
use engine::variants::plain_lane;
use kernel::chazy::{i_max_code, inertia};
use kernel::decode::Ic;
use kernel::payload::{sd_I_max, sd_detail, sd_state, tm_t_end_step, SimStateBase};
use kernel::stage::survey::{load_state, state_words};
use validation::gpu::GpuHarness;
use validation::negative_control;

/// The horizon's tick at `T = 1`: landing 8 of `Δ_sync = 1/8` at a tick of 0.001.
const STOP: u32 = 1000;

/// Halfway, in landings.
#[cfg(feature = "controls")]
const HALF: u32 = 4;
const WATCHDOG: Duration = Duration::from_secs(120);

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn harness() -> &'static GpuHarness {
    static HARNESS: OnceLock<GpuHarness> = OnceLock::new();
    HARNESS.get_or_init(|| GpuHarness::new().unwrap_or_else(|e| panic!("{e}")))
}

/// Whether the run's GPU translates through naga's MSL or HLSL writer; prints the skip otherwise.
fn hoisting_backend() -> bool {
    let backend = harness().adapter_info().backend;
    let hoists = matches!(backend, wgpu::Backend::Metal | wgpu::Backend::Dx12);
    if !hoists {
        eprintln!("skipped: {backend:?} translates through SPIR-V, whose continuing blocks keep the body's values");
    }
    hoists
}

fn pipelines() -> &'static SurveyPipelines {
    static PIPELINES: OnceLock<SurveyPipelines> = OnceLock::new();
    PIPELINES.get_or_init(|| {
        let wgsl = std::fs::read_to_string(root().join("target/spirv/survey.wgsl"))
            .expect("target/spirv/survey.wgsl: run `cargo xtask build-kernel` first");
        let modules = engine::variants::ModuleLoader::from_dir(root().join("target/spirv"));
        SurveyPipelines::new(harness().device(), &wgsl, modules, FastMath::default())
            .unwrap_or_else(|e| panic!("{e}"))
    })
}

fn key() -> MarchKey {
    uniforms(1.0).unwrap_or_else(|e| panic!("{e}"))
}

fn pair(regularisation: Regularisation, stepper: Stepper) -> Integrator {
    Integrator {
        regularisation,
        stepper,
    }
}

/// One quad of `ic`, each lane to `stop`.
fn quad(ic: &Ic<f32>, stop: u32) -> Slots {
    let k = key();
    let g = FlatGrid::new(0);
    let mut slots = Slots::with_capacity(g.samples());
    for _ in 0..g.samples() {
        slots.push(ic, None, k.radius, stop);
    }
    slots
}

/// The GPU's words after `integrator` marches `slots`, the frame cut off at [`WATCHDOG`]. The frame's pipelines are
/// created first, outside the watchdog: don't start the clock before [`SurveyPipelines::prepare_frame`], since DXC and
/// the driver compile a march entry for minutes on a busy runner, and a slow compile is not a march that never returns.
fn gpu(integrator: Integrator, slots: Slots) -> Vec<u32> {
    let compiling = Instant::now();
    pipelines()
        .prepare_frame(integrator)
        .unwrap_or_else(|e| panic!("{e}"));
    eprintln!(
        "{integrator:?}: the frame's pipelines created in {:.1} s",
        compiling.elapsed().as_secs_f64()
    );
    let (tx, rx) = mpsc::channel();
    let started = Instant::now();
    std::thread::spawn(move || {
        let h = harness();
        let survey = Survey::new(h.device(), &FlatGrid::new(0), &key(), 0, &slots, false)
            .unwrap_or_else(|e| panic!("{e}"))
            .marching(integrator);
        survey
            .run(h.device(), h.queue(), pipelines())
            .unwrap_or_else(|e| panic!("{e}"));
        let _ = tx.send(
            survey
                .states(h.device(), h.queue())
                .unwrap_or_else(|e| panic!("{e}")),
        );
    });
    let words = rx
        .recv_timeout(WATCHDOG)
        .unwrap_or_else(|_| panic!("{integrator:?}: the march did not return within {WATCHDOG:?}"));
    eprintln!(
        "{integrator:?}: returned in {:.1} s",
        started.elapsed().as_secs_f64()
    );
    words
}

/// The CPU lanes' words for `slots` under `integrator`, each lane stopped at `stop` (a record's own stop index is
/// [`STOP`]).
fn cpu(integrator: Integrator, slots: &Slots, ic: &Ic<f32>, stop: u32) -> Vec<u32> {
    let lane = plain_lane(integrator).expect("the pair has an entry");
    let k = key();
    let slots = if stop == STOP {
        slots.clone()
    } else {
        quad(ic, stop)
    };
    let u = survey_uniforms(&k, slots.len() as u32).unwrap_or_else(|e| panic!("{e}"));
    cpu_rounds(lane, &u, &k.loop_values.thresholds, &slots, |_, _| true)
        .0
        .states
}

fn lanes(words: &[u32]) -> Vec<SimStateBase> {
    (0..words.len() / state_words())
        .map(|i| load_state(words, i * state_words()))
        .collect()
}

fn summary(s: &SimStateBase) -> (u32, u32, u32) {
    (
        sd_state(s.packed_a),
        sd_detail(s.packed_a),
        tm_t_end_step(s.times),
    )
}

/// Where the words under test come from: the GPU's march (`None` on a backend these tests skip), or a control's.
type Words = fn(Integrator, Slots, &Ic<f32>) -> Option<Vec<u32>>;

fn gpu_words(integrator: Integrator, slots: Slots, _: &Ic<f32>) -> Option<Vec<u32>> {
    hoisting_backend().then(|| gpu(integrator, slots))
}

/// The figure-eight marched by each regularised pair: every lane of `words` at `t_end_step` [`STOP`] with the CPU
/// lane's label and substeps.
fn check_regularised(words: Words) {
    let eight = narrow(&validation::drift::figure_eight().ic);
    for integrator in [
        pair(Regularisation::Heggie, Stepper::Kdk),
        pair(Regularisation::AarsethZare, Stepper::Rk4),
        pair(Regularisation::LogH, Stepper::Rk4),
    ] {
        let slots = quad(&eight, STOP);
        let want = lanes(&cpu(integrator, &slots, &eight, STOP));
        let Some(got) = words(integrator, slots, &eight) else {
            return;
        };
        let got = lanes(&got);
        for (i, (g, c)) in got.iter().zip(&want).enumerate() {
            assert_eq!(
                (summary(g), g.total_substeps),
                (summary(c), c.total_substeps),
                "{integrator:?} lane {i}: (state, detail, t_end_step) and total_substeps differ from the CPU's"
            );
            assert_eq!(
                tm_t_end_step(g.times),
                STOP,
                "{integrator:?} lane {i}: the march ended early"
            );
        }
        eprintln!(
            "{integrator:?}: every lane at t_end_step {} with {} substeps, the CPU's",
            tm_t_end_step(got[0].times),
            got[0].total_substeps
        );
    }
}

#[test]
fn regularised_march_returns() {
    check_regularised(gpu_words);
}

negative_control!(
    regularised_march_returns,
    "the CPU lanes stopped at landing 4 as the words under test",
    expected = "differ from the CPU's",
    check_regularised(|integrator, slots, ic| Some(cpu(integrator, &slots, ic, HALF)))
);

/// A hierarchical triple, `m = (0.45, 0.45, 0.1)`: a binary of separation 0.2 and the third body at distance 1 from
/// it, flying outward at three times the binary's orbital speed, canonicalised.
fn outbound() -> Ic<f32> {
    let m: [f64; 3] = [0.45, 0.45, 0.1];
    let a: f64 = 0.2;
    let v = ((m[0] + m[1]) / a).sqrt();
    let mut ic = Ic {
        m,
        r: [[-a / 2.0, 0.0], [a / 2.0, 0.0], [1.0, 0.0]],
        p: [
            [0.0, -m[0] * v / 2.0],
            [0.0, m[1] * v / 2.0],
            [m[2] * 3.0 * v, 0.0],
        ],
    };
    let total: f64 = m.iter().sum();
    let com = [0, 1].map(|k| (0..3).map(|j| m[j] * ic.r[j][k]).sum::<f64>() / total);
    let pcom = [0, 1].map(|k| (0..3).map(|j| ic.p[j][k]).sum::<f64>() / total);
    for ((r, p), mj) in ic.r.iter_mut().zip(ic.p.iter_mut()).zip(m) {
        *r = [r[0] - com[0], r[1] - com[1]];
        *p = [p[0] - mj * pcom[0], p[1] - mj * pcom[1]];
    }
    narrow(&kernel::canon::canonicalise(&ic).ic)
}

/// The moment of inertia about the centre of mass without the third body's term: a loop that dropped its last pass.
fn two_term_inertia(m: &[f32; 3], r: &[[f32; 2]; 3]) -> f32 {
    let total = m[0] + m[1] + m[2];
    let c = [0, 1].map(|k| (m[0] * r[0][k] + m[1] * r[1][k] + m[2] * r[2][k]) / total);
    (0..2)
        .map(|j| m[j] * ((r[j][0] - c[0]).powi(2) + (r[j][1] - c[1]).powi(2)))
        .sum()
}

/// [`outbound`] marched by none × RK4: each lane of `words` with the CPU lane's `I_max` level, label and end step.
/// First, on the CPU: the level from the full moment of inertia is not the two-term one's.
fn check_inertia(words: Words) {
    let ic = outbound();
    let integrator = pair(Regularisation::None, Stepper::Rk4);
    let slots = quad(&ic, STOP);
    let want = lanes(&cpu(integrator, &slots, &ic, STOP));
    let full = sd_I_max(want[0].packed_a);
    let end = i_max_code(inertia(&ic.m, &want[0].r), inertia(&ic.m, &ic.r));
    eprintln!(
        "CPU: I_max level {full}, the final state's own {end}; without the third body's term {}; (state, detail, \
         t_end_step) {:?}",
        dropped_level(&ic, &want[0]),
        summary(&want[0])
    );
    assert_ne!(
        full,
        dropped_level(&ic, &want[0]),
        "the start does not tell a moment of inertia from one without its last term"
    );
    let Some(got) = words(integrator, slots, &ic) else {
        return;
    };
    for (i, (g, c)) in lanes(&got).iter().zip(&want).enumerate() {
        assert_eq!(
            (sd_I_max(g.packed_a), summary(g)),
            (sd_I_max(c.packed_a), summary(c)),
            "{integrator:?} lane {i}: the I_max level, label or end step differs from the CPU's"
        );
    }
    eprintln!("{integrator:?}: every lane's I_max level {full}, the CPU's");
}

/// The `I_max` level a march whose moment of inertia lost the third body's term would store, from `s`'s final state.
fn dropped_level(ic: &Ic<f32>, s: &SimStateBase) -> u32 {
    i_max_code(
        two_term_inertia(&ic.m, &s.r),
        two_term_inertia(&ic.m, &ic.r),
    )
}

#[test]
fn inertia_accumulates() {
    check_inertia(gpu_words);
}

negative_control!(
    inertia_accumulates,
    "the CPU lanes with the I_max level of the moment of inertia without the third body's term",
    expected = "differs from the CPU's",
    check_inertia(|integrator, slots, ic| {
        let mut words = cpu(integrator, &slots, ic, STOP);
        for i in 0..slots.len() {
            let at = i * state_words();
            let s = load_state(&words, at);
            let level = dropped_level(ic, &s);
            let mut s2 = s;
            s2.packed_a = (s.packed_a & !(0x1f << 10)) | (level << 10);
            kernel::stage::survey::store_state(&mut words, at, &s2);
        }
        Some(words)
    })
);
