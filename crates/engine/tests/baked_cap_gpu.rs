//! The baked entries on the GPU (composition design § 11, § 13 V1; `engine::variants`), from the WGSL `cargo xtask
//! build-kernel` wrote. CI runs this file in the `gpu-kernel` job.
//!
//! **The criteria**, each written before the first run:
//! - `baked_cap_created_once_gpu`: making the decode pipelines creates none; the first switch to the virial pair
//!   creates its pipeline, the one creation of the run, through the compute entry point on the device; a second switch
//!   and a switch to the latent plane create none.
//! - `baked_cap_v1_decode_time`: on a probe grid every arm decodes every probe, untagged, to a finite state; the
//!   second linear arm's states equal the first's, and the power and log arms' differ from linear's, so the warp word
//!   reaches the kernel and the timing compares different work. Then the four arms are timed (`validation::warp_time`)
//!   and the reading printed with its backend, fixed-cost share and verdict, each ratio finite. The time is a
//!   measurement: it is reported, never asserted, and no warp is baked on it here.
//!
//! **Controls**, each of which must fail: the pipelines made anew at each switch; the power arm with its warp word
//! zeroed.
//!
//! **Domain** (pitfalls §10): the decode alone, its inputs held fixed; no trajectory.

use std::path::{Path, PathBuf};

use engine::chart_authoring::lowering::{resolve_spec, Lowering};
use engine::chart_authoring::registry::{AxisSpec, ChartSpec, Registry};
use engine::chart_authoring::validate::validate_spec;
use engine::compute::pipelines_created;
use engine::contract::fast_math::FastMath;
use engine::decode_dispatch::DecodeStage;
use engine::variants::DecodePipelines;
use kernel::chart::warp::WarpKind;
use kernel::decode::Ic;
use kernel::stage::decode::{
    DecodeMode, DecodeVariant, MixedAlphaVirialDefaults, MixedMu1AlphaDefaults,
};
use validation::gpu::GpuHarness;
use validation::negative_control;
use validation::warp_time::{grid, measure, overhead, read, verdict, Arm, REPEATS, ROUNDS, SIDE};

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

fn lowering(h: &str, v: &str) -> Lowering {
    let spec = ChartSpec::new(AxisSpec::pick(h), AxisSpec::pick(v), [0.0; 8]);
    let valid = validate_spec(&Registry::standard(), &spec).expect("a registered pair validates");
    resolve_spec(&valid).lowering
}

// ── baked_cap_created_once_gpu ───────────────────────────────────────────────────────────────────────────────────

/// Switches to the virial pair twice, then to the latent plane; `fresh` makes the pipelines anew at each switch.
fn check_created_once_gpu(fresh: bool) {
    let h = harness();
    let wgsl = wgsl();
    let virial = lowering("α", "Q");
    let latent = lowering("z_α", "z_β");
    let before = pipelines_created();
    let mut pipelines = DecodePipelines::new(wgsl.clone(), FastMath::default());
    assert_eq!(
        pipelines_created(),
        before,
        "making the pipelines created one"
    );
    for _ in 0..2 {
        if fresh {
            pipelines = DecodePipelines::new(wgsl.clone(), FastMath::default());
        }
        let made = pipelines
            .apply(h.device(), &virial)
            .expect("the virial entry compiles");
        assert!(made.is_some(), "the virial pair has its pipeline");
    }
    let none = pipelines.apply(h.device(), &latent).expect("no entry");
    assert!(none.is_none(), "a uniform chart has no entry");
    let created = pipelines_created() - before;
    assert_eq!(
        created, 1,
        "the baked pair's pipeline created {created} times, not once"
    );
    assert_eq!(
        pipelines.made().collect::<Vec<_>>(),
        [MixedAlphaVirialDefaults::ENTRY]
    );
}

#[test]
fn baked_cap_created_once_gpu() {
    check_created_once_gpu(false);
}

negative_control!(
    baked_cap_created_once_gpu,
    "the pipelines made anew at each chart switch",
    expected = "not once",
    check_created_once_gpu(true)
);

// ── baked_cap_v1_decode_time ─────────────────────────────────────────────────────────────────────────────────────

/// Each arm's decode on an 8 × 8 probe; `zeroed` gives the power arm linear's warp word, 0.
fn check_arms(h: &GpuHarness, wgsl: &str, zeroed: bool) {
    let stage = DecodeStage::<MixedMu1AlphaDefaults>::new(h.device(), wgsl, FastMath::default())
        .expect("the mixed entry compiles");
    let uv = grid(8);
    let decode = |arm: Arm| {
        let mut chart = arm.chart();
        if zeroed && arm == Arm::Power {
            chart.warps[1].kind = WarpKind::Linear;
        }
        let out = stage
            .run(h.device(), h.queue(), &chart, DecodeMode::Full, &uv)
            .expect("every probe written");
        let ics: Vec<Ic<f32>> = out.iter().map(|o| o.ic).collect();
        assert!(
            out.iter().all(|o| o.degenerate.is_none())
                && ics.iter().all(|ic| ic
                    .m
                    .iter()
                    .chain(ic.r.iter().flatten())
                    .chain(ic.p.iter().flatten())
                    .all(|x| x.is_finite())),
            "{arm:?} decodes every probe to a finite state"
        );
        ics
    };
    let linear = decode(Arm::Linear);
    assert_eq!(
        decode(Arm::LinearAgain),
        linear,
        "the two linear arms are the same work"
    );
    for arm in [Arm::Power, Arm::Log] {
        assert_ne!(
            decode(arm),
            linear,
            "{arm:?}: the warp word did not reach the kernel"
        );
    }
}

#[test]
fn baked_cap_v1_decode_time() {
    let h = harness();
    let wgsl = wgsl();
    check_arms(&h, &wgsl, false);
    let times = measure(&h, &wgsl).expect("the arms timed");
    let r = read(&times);
    let info = h.adapter_info();
    println!(
        "V1 decode time on {} ({:?}, {}): {SIDE}² samples, the slope from {REPEATS} to twice that many dispatches, median of {ROUNDS} rounds",
        info.name, info.backend, info.driver
    );
    println!(
        "  linear       {:.3} ms a dispatch; fixed cost {:.1}% of {REPEATS} dispatches' time",
        r.linear * 1e3,
        overhead(&times) * 100.0
    );
    println!(
        "  linear again {:+.2}% (the noise floor)",
        (r.noise - 1.0) * 100.0
    );
    println!("  power on α   {:+.2}%", (r.power - 1.0) * 100.0);
    println!("  log on α     {:+.2}%", (r.log - 1.0) * 100.0);
    println!("  verdict: {:?}", verdict(&r));
    println!("  rounds (s): {times:?}");
    assert!(
        [r.linear, r.noise, r.power, r.log]
            .iter()
            .all(|x| x.is_finite()),
        "a time is not finite: {r:?}"
    );
}

negative_control!(
    baked_cap_v1_decode_time,
    "the power arm with its warp word zeroed",
    expected = "the warp word did not reach the kernel",
    check_arms(&harness(), &wgsl(), true)
);
