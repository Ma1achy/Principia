//! Tier L on the native GPU (parity contract § "Tier L"): one plain step on identical inputs, the GPU's decisions against
//! the CPU's at f32 and at f64, with the compute shaders' fast-math off, the default. Run by CI on lavapipe, and by the
//! Mac's job on Metal; the adapter is printed.
//!
//! **Criteria, written before the first run.** For every state the GPU read as the CPU's arms did (the entry echoes
//! its input; a state read differently is a harness failure, counted apart and never a fork), `N_sub`, `d²`'s bits and
//! the collision verdict are identical across the GPU, CPU f32 and CPU f64: 0 forks, in the boundary states, in the
//! pairs on either side of `r_coll`, and in the fuzzed pairs down to squares below f32's smallest normal. The `E_0`
//! sign is a measurement: its forks are reported with their distance from 0 in ulps, and none is reconciled.
//!
//! **What this does not cover.** The escape decisions and the terminal and `SIM_FAILED` words have no GPU entry yet, so
//! they are read on the CPU in `tier_l`. The runtime-`pow` control runs on the CPU in `tier_l`, not as a shader.
//!
//! **Domain** (pitfalls §10): fixed inputs, per step. Nothing here says anything about a label along a trajectory.

use kernel::occupant::State;
use validation::gpu::GpuHarness;
use validation::harness::{
    check_shared, cpu_step_once, plain_inputs, Call, Parity, Plain, PlainParams,
};
use validation::negative_control;
use validation::tier_l::{
    app_key, boundary_states, decisions, e0_report, e0_states, forks, fuzz_pairs, pairs_near, SEED,
};

fn root() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn harness() -> GpuHarness {
    GpuHarness::new().unwrap_or_else(|e| panic!("{e}"))
}

fn parity(gpu: &GpuHarness) -> Parity<'_> {
    Parity::new(gpu, &root()).unwrap_or_else(|e| panic!("{e}"))
}

/// A state with bodies 0 and 1 at `a` and `b`, the pair whose `d²` is under test, and body 2 far off.
fn pair_state(a: [f32; 2], b: [f32; 2]) -> State<f32> {
    State {
        m: [1.0; 3],
        r: [a, b, [8.0, 8.0]],
        p: [[0.0; 2]; 3],
    }
}

/// The three arms' decisions on `states`, the GPU's read back only where it read the states as the CPU's arms did.
fn arms(gpu: &GpuHarness, states: &[State<f32>], skew: bool) -> [Vec<[u32; 3]>; 3] {
    let (key, params, _) = app_key();
    let inputs = plain_inputs(states, key.dt_macro as f32, &params);
    let parity = parity(gpu);
    let got = parity
        .gpu_step_once(Plain::Kdk, &inputs, &params)
        .unwrap_or_else(|e| panic!("{e}"));
    let mut cpu = inputs.clone();
    if skew {
        cpu.rotate_left(1);
    }
    [
        decisions(&got),
        decisions(&cpu_step_once::<f32>(Plain::Kdk, &cpu, &params)),
        decisions(&cpu_step_once::<f64>(Plain::Kdk, &cpu, &params)),
    ]
}

fn report(what: &str, gpu: &GpuHarness, states: &[State<f32>], skew: bool, words: &[usize]) {
    println!("{}", gpu.adapter_info());
    let [g, a, b] = arms(gpu, states, skew);
    let project = |d: &[[u32; 3]]| -> Vec<[u32; 3]> {
        d.iter()
            .map(|x| core::array::from_fn(|i| if words.contains(&i) { x[i] } else { 0 }))
            .collect()
    };
    let (g, a, b) = (project(&g), project(&a), project(&b));
    let capped = a.iter().filter(|d| d[0] == app_key().1.n_max).count();
    let (gf32, gf64, f32f64) = (forks(&g, &a), forks(&g, &b), forks(&a, &b));
    println!(
        "{what}: {} states, {capped} at the cap; forks: GPU/CPU f32 {}, GPU/CPU f64 {}, CPU f32/f64 {}",
        states.len(),
        gf32.len(),
        gf64.len(),
        f32f64.len()
    );
    assert!(
        gf32.is_empty() && gf64.is_empty() && f32f64.is_empty(),
        "{what}: the decisions fork at states {gf32:?} {gf64:?} {f32f64:?}"
    );
}

/// Dispatches `states` with the last input word's low bits changed by `flip` and checks the echo against the CPU's.
fn shared(gpu: &GpuHarness, states: &[State<f32>], flip: u32) {
    let (key, params, _): (_, PlainParams, _) = app_key();
    let inputs = plain_inputs(states, key.dt_macro as f32, &params);
    let call = Call::plain(Plain::Kdk, &inputs, &params);
    let mut given = call.clone();
    let last = given.inputs[0].len() - call.layout.input;
    given.inputs[0][last] ^= flip;
    let out = parity(gpu).words(&given, true);
    check_shared(&call.inputs[0], &out, &call.layout).unwrap_or_else(|e| panic!("{e}"));
}

fn pairs(n: usize) -> Vec<State<f32>> {
    fuzz_pairs(n, SEED)
        .into_iter()
        .map(|(a, b)| pair_state(a, b))
        .collect()
}

fn near(n: usize) -> Vec<State<f32>> {
    let r2 = app_key().1.radius.squared();
    pairs_near(r2, n, SEED)
        .into_iter()
        .map(|(a, b)| pair_state(a, b))
        .collect()
}

fn check_d2(flip: u32, skew: bool) {
    let gpu = harness();
    shared(&gpu, &pairs(129), flip);
    report("d²", &gpu, &pairs(2_000), skew, &[1]);
}

#[test]
fn tier_l_d2_gpu() {
    check_d2(0, false);
}

negative_control!(
    tier_l_d2_gpu,
    "a state one bit from the CPU's arms' is not shared",
    expected = "the states are not shared",
    check_d2(1, false)
);

fn check_collision(skew: bool) {
    let gpu = harness();
    shared(&gpu, &near(129), 0);
    report("collision", &gpu, &near(2_000), skew, &[2]);
}

#[test]
fn tier_l_collision_gpu() {
    check_collision(false);
}

negative_control!(
    tier_l_collision_gpu,
    "the CPU's arms reading other pairs' states decide differently",
    expected = "the decisions fork",
    check_collision(true)
);

fn check_branches(skew: bool) {
    let gpu = harness();
    report("branches", &gpu, &boundary_states(512), skew, &[0, 1, 2]);
}

#[test]
fn tier_l_branches_gpu() {
    check_branches(false);
}

negative_control!(
    tier_l_branches_gpu,
    "the CPU's arms reading other states decide differently",
    expected = "the decisions fork",
    check_branches(true)
);

fn check_boundary_states(skew: bool) {
    let gpu = harness();
    let states = boundary_states(512);
    shared(&gpu, &states, 0);
    report("boundary states", &gpu, &states, skew, &[0, 1, 2]);
}

#[test]
fn tier_l_boundary_states_gpu() {
    check_boundary_states(false);
}

negative_control!(
    tier_l_boundary_states_gpu,
    "the CPU's arms reading other states decide differently",
    expected = "the decisions fork",
    check_boundary_states(true)
);

/// The energy of each shared state on each arm, `E_0`'s sources.
fn energy_of(samples: &[validation::harness::report::Sample]) -> Vec<f64> {
    samples
        .iter()
        .map(|s| {
            s.reals
                .iter()
                .find(|r| r.0 == "H of the shared state")
                .expect("the energy")
                .1[0]
        })
        .collect()
}

fn check_e0(perturb: bool) {
    let gpu = harness();
    println!("{}", gpu.adapter_info());
    let (key, params, _) = app_key();
    let states = e0_states(40, SEED);
    let inputs = plain_inputs(&states, key.dt_macro as f32, &params);
    let got = parity(&gpu)
        .gpu_step_once(Plain::Kdk, &inputs, &params)
        .unwrap_or_else(|e| panic!("{e}"));
    let name = gpu.adapter_info().to_string();
    let backends = [name.as_str(), "CPU f32", "CPU f64"];
    let on_gpu = energy_of(&got);
    let others = [
        energy_of(&cpu_step_once::<f32>(Plain::Kdk, &inputs, &params)),
        energy_of(&cpu_step_once::<f64>(Plain::Kdk, &inputs, &params)),
    ];
    let build = |gpu_energies: Vec<f64>| {
        let all = [gpu_energies, others[0].clone(), others[1].clone()];
        e0_report(&backends, &all, &states, 8.0).expect("every state is covered")
    };
    let measured = build(on_gpu.clone());
    println!(
        "{} states, {} forks of E_0 > 0, the widest {:.2} ulps, {} past the width 8",
        measured.rows.len(),
        measured.forks().len(),
        measured.widest(),
        measured.past_width().len()
    );
    let mut perturbed = on_gpu;
    if perturb {
        let far = others[1]
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.abs().total_cmp(&b.1.abs()))
            .unwrap()
            .0;
        perturbed[far] = -others[1][far];
    }
    let past = build(perturbed).past_width().len() - measured.past_width().len();
    assert_eq!(
        past, 1,
        "the report does not name the perturbed state as past the width"
    );
}

/// The measurement: forks are reported with their distance from 0, and none reconciled. The assertion is that the report
/// names nothing past the width unless a state was perturbed past it.
#[test]
fn tier_l_e0_sign_gpu() {
    check_e0(true);
}

negative_control!(
    tier_l_e0_sign_gpu,
    "with no energy perturbed past the width, none is reported as past it",
    expected = "the report does not name the perturbed state as past the width",
    check_e0(false)
);
