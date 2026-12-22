//! Tier S on the device (`validation::parity`, whose modules state the criteria): the scenes' ends and traces against the
//! CPU's. The faults a kernel could carry are planted without a device in `cross_backend_cpu`'s `parity_suite`; the
//! controls here plant one in what the device is given.
//!
//! **Domain**: the scenes to `T = 50`, the ends under both pairs, the traces under the default.

use std::path::{Path, PathBuf};

use engine::flat_grid::Slots;
use engine::inspector::gpu_trace::OnDevice;
use kernel::decode::Ic;
use validation::gpu::GpuHarness;
use validation::negative_control;
use validation::parity::device::Device;
use validation::parity::onset::measure;
use validation::parity::scenes::{self, first, slots, Mark};
use validation::parity::tier_s::judge;
use validation::three_arm::{cpu_f32, cpu_f64, landing_ticks, Occupant};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The scenes' ends under `occupant`, the device handed `given(starts)`.
fn ends(occupant: Occupant, given: impl Fn(Slots) -> Slots) {
    let scenes = scenes::load(&root()).unwrap_or_else(|e| panic!("{e}"));
    let case = scenes::case(occupant);
    let starts = slots(&case, &scenes);
    let once = first(&starts, scenes.len());
    let device = Device::open(&root()).unwrap_or_else(|e| panic!("{e}"));
    println!("{}", device.gpu.adapter_info());
    let gpu = device
        .march(&case, &given(starts))
        .unwrap_or_else(|e| panic!("{e}"));
    let report = judge(
        &scenes,
        occupant,
        landing_ticks(&case.key()),
        &gpu,
        &cpu_f32(&case, &once),
        &cpu_f64(&case, &once),
    );
    println!("{report}");
    report.check();
}

#[cfg(feature = "controls")]
fn sign_swapped(s: Slots) -> Slots {
    validation::three_arm::faulty_starts(&s, validation::three_arm::Fault::DecodeSign)
}

#[test]
fn tier_s_structural_default_gpu() {
    ends(Occupant::Default, |s| s);
}

negative_control!(
    tier_s_structural_default_gpu,
    "the device handed starts with a sign swapped",
    expected = "UNEXPLAINED in t_end",
    ends(Occupant::Default, sign_swapped)
);

#[test]
fn tier_s_structural_none_kdk_gpu() {
    ends(Occupant::NoneKdk, |s| s);
}

negative_control!(
    tier_s_structural_none_kdk_gpu,
    "the device handed starts with a sign swapped",
    expected = "UNEXPLAINED in t_end",
    ends(Occupant::NoneKdk, sign_swapped)
);

/// The onset of every regular scene, the device's start changed by `f`; `gate label-flip-report` reports the others'.
fn onsets(f: impl Fn(&mut Ic<f32>)) {
    let gpu = GpuHarness::new().unwrap_or_else(|e| panic!("{e}"));
    println!("{}", gpu.adapter_info());
    let rounds = OnDevice::open(gpu.device(), gpu.queue(), &root().join("target/spirv"))
        .unwrap_or_else(|e| panic!("run `cargo xtask build-kernel` first: {e}"));
    let mut scenes = scenes::load(&root()).unwrap_or_else(|e| panic!("{e}"));
    scenes.retain(|s| s.default == Mark::Regular);
    assert!(!scenes.is_empty(), "no scene is marked regular");
    for s in scenes {
        let mut given = s.ic();
        f(&mut given);
        let o = measure(&rounds, &s, &given).unwrap_or_else(|e| panic!("{e}"));
        println!("{o}");
        assert!(
            !o.blocks(),
            "a regular scene's trace leaves f64's or stops short: {o}"
        );
    }
}

#[test]
fn parity_suite_onset_gpu() {
    onsets(|_| ());
}

negative_control!(
    parity_suite_onset_gpu,
    "the device handed a start whose third body is on the other side in y",
    expected = "a regular scene's trace leaves f64's",
    onsets(|ic| ic.r[2][1] = -ic.r[2][1] + 0.1)
);
