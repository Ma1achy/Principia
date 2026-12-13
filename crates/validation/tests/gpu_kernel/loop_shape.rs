//! The loop's shape on a device (`kernel::driver::march`; `kernel/tests/discipline_lint.rs` for the source side): the
//! loops exit through the `done` flag in their condition, with no `break`, so a march of a hundred ticks in one
//! dispatch is the CPU's, branch words included. The dispatch is the survey entry that binds
//! the word buffer, on this machine's backend (Metal through SPIR-V → MSL natively, Vulkan on lavapipe in CI); the
//! SPIR-V → WGSL → browser-compiler leg is the web build's.
//!
//! **The criteria, fixed before any run.** Fixtures: the figure-eight and a hierarchical triple, non-chaotic, so a
//! hundred macro-steps do not amplify a one-ulp difference; the key is the default's but for `dt_macro = 0.02` and
//! `horizon_steps = 100`, so a hundred macro-steps cover enough of the orbit to cross a branch. Then, per fixture:
//! - the GPU's `t_end_step` is 100 (the horizon's tick, sixteen landings) and its `state` and `detail` are the CPU's;
//! - the branch word (`sd` `last_symbol` and the word buffer's four words) is exactly the CPU's;
//! - the word is not empty on the CPU (`fgw_reduced_length ≥ 1`), so the equality is not two empty words.
//!
//! The control compares the GPU's march with a CPU march stopped one landing short.

use std::path::{Path, PathBuf};

use engine::contract::fast_math::FastMath;
use engine::first_slice::{narrow, uniforms, MarchKey};
use engine::flat_grid::{survey_uniforms, FlatGrid, Slots, Survey, SurveyPipelines};
use kernel::decode::Ic;
use kernel::payload::{fgw_reduced_length, sd_detail, sd_state, tm_t_end_step};
use kernel::stage::survey::{
    fresh, load_state, march_chunk, state_words, OneWord, SlotMark, SurveyOccupant,
};
use validation::gpu::GpuHarness;
use validation::negative_control;

const STEPS: u32 = 100;

fn modules() -> engine::variants::ModuleLoader {
    engine::variants::ModuleLoader::from_dir(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/spirv"),
    )
}

fn wgsl() -> String {
    std::fs::read_to_string(root().join("target/spirv/survey.wgsl"))
        .expect("target/spirv/survey.wgsl: run `cargo xtask build-kernel` first")
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn key() -> MarchKey {
    let mut k = uniforms(1.0).unwrap_or_else(|e| panic!("{e}"));
    k.loop_values.dt_macro = 0.02;
    k.loop_values.horizon_steps = STEPS;
    k
}

fn hierarchy() -> Ic<f64> {
    let m: [f64; 3] = [0.45, 0.45, 0.1];
    let a: f64 = 0.2;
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

fn fixtures() -> [(&'static str, Ic<f32>); 2] {
    [
        (
            "the figure-eight",
            narrow(&validation::drift::figure_eight().ic),
        ),
        ("a hierarchical triple", narrow(&hierarchy())),
    ]
}

/// The CPU's stop in landings short of the horizon, 0 for the check.
fn check(short: u32) {
    let h = GpuHarness::new().unwrap_or_else(|e| panic!("{e}"));
    let p = SurveyPipelines::new(h.device(), &wgsl(), modules(), FastMath::default())
        .unwrap_or_else(|e| panic!("{e}"));
    let k = key();
    let g = FlatGrid::new(0);
    let mut slots = Slots::with_capacity(g.samples());
    for i in 0..g.samples() {
        slots.push(&fixtures()[i % 2].1, None, k.radius, u32::MAX);
    }
    let s = Survey::new(h.device(), &g, &k, 0, &slots, true).unwrap_or_else(|e| panic!("{e}"));
    s.run(h.device(), h.queue(), &p)
        .unwrap_or_else(|e| panic!("{e}"));
    let states = s
        .states(h.device(), h.queue())
        .unwrap_or_else(|e| panic!("{e}"));
    let words = s
        .words(h.device(), h.queue())
        .unwrap_or_else(|e| panic!("{e}"))
        .expect("the word buffer");
    let u = survey_uniforms(&k, g.samples() as u32)
        .expect("the survey uniform")
        .marching_words(true);
    for (f, (name, ic)) in fixtures().iter().enumerate() {
        let gpu = load_state(&states, f * state_words());
        let mut word = OneWord {
            word: kernel::payload::fgw_pack([0; 4], 0),
        };
        let cpu = march_chunk::<SurveyOccupant>(
            ic,
            u.landings() - short,
            &u,
            &k.loop_values.thresholds,
            &fresh(),
            &mut SlotMark::default(),
            &mut word,
        );
        assert_eq!(
            (
                tm_t_end_step(gpu.times),
                sd_state(gpu.packed_a),
                sd_detail(gpu.packed_a)
            ),
            (
                tm_t_end_step(cpu.times),
                sd_state(cpu.packed_a),
                sd_detail(cpu.packed_a)
            ),
            "loop shape: {name}: the GPU's end differs from the CPU's"
        );
        assert_eq!(
            tm_t_end_step(gpu.times),
            STEPS,
            "loop shape: {name}: not a hundred ticks"
        );
        let gw = [0, 1, 2, 3].map(|j| words[f * 4 + j]);
        assert!(
            fgw_reduced_length(word.word) >= 1,
            "loop shape: {name}: the CPU's branch word is empty"
        );
        assert_eq!(
            gw, word.word,
            "loop shape: {name}: the branch word differs from the CPU's"
        );
        assert_eq!(
            gpu.packed_a, cpu.packed_a,
            "loop shape: {name}: the descriptor (last_symbol) differs from the CPU's"
        );
        eprintln!(
            "{name}: t_end_step {}, branch word length {}",
            tm_t_end_step(gpu.times),
            fgw_reduced_length(word.word)
        );
    }
}

#[test]
fn hundred_steps_one_dispatch() {
    check(0);
}

negative_control!(
    hundred_steps_one_dispatch,
    "the CPU march stopped one landing short",
    expected = "loop shape:",
    check(1)
);
