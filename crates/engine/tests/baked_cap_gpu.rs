//! V1's decode-time measurement on the GPU (composition design § 13 V1), from the WGSL `cargo xtask build-kernel` wrote.
//! CI runs this file in the `gpu-kernel` job.
//!
//! **The criterion**, written before the first run: `baked_cap_v1_decode_time`: on a probe grid every arm decodes every
//! probe, untagged, to a finite state; the second linear arm's states equal the first's, and the power and log arms'
//! differ from linear's, so the warp word reaches the kernel and the timing compares different work. Then the four arms
//! are timed (`validation::warp_time`) and the reading printed with its backend, fixed-cost share and verdict, each
//! ratio finite. The time is a measurement: it is reported, never asserted, and no warp is baked on it here.
//!
//! **Control**, which must fail: the power arm with its warp word zeroed.
//!
//! **Domain** (pitfalls §10): the decode alone, its inputs held fixed; no trajectory.

use std::path::{Path, PathBuf};

use engine::contract::fast_math::FastMath;
use engine::decode_dispatch::DecodeStage;
use kernel::chart::warp::WarpKind;
use kernel::decode::Ic;
use kernel::stage::decode::{DecodeMode, MixedMu1AlphaDefaults};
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

/// The mixed entry's pipeline, which the arms' decodes and their timing share: one compile, not one each.
fn stage(h: &GpuHarness) -> DecodeStage<MixedMu1AlphaDefaults> {
    DecodeStage::<MixedMu1AlphaDefaults>::new(h.device(), &wgsl(), FastMath::default())
        .expect("the mixed entry compiles")
}

// ── baked_cap_v1_decode_time ─────────────────────────────────────────────────────────────────────────────────────

/// Each arm's decode on an 8 × 8 probe; `zeroed` gives the power arm linear's warp word, 0.
fn check_arms(h: &GpuHarness, stage: &DecodeStage<MixedMu1AlphaDefaults>, zeroed: bool) {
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
    let stage = stage(&h);
    check_arms(&h, &stage, false);
    let times = measure(&h, &stage).expect("the arms timed");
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
    {
        let h = harness();
        check_arms(&h, &stage(&h), true)
    }
);
