//! The comparison's f32 trace on a GPU (`engine::inspector::gpu_trace::OnDevice`) against the same trace on the survey's
//! lanes on the host (`OnHost`): the device the app opens the trace on when the kernel is built.
//!
//! **The criteria, fixed before the run.** The figure-eight (a regular orbit), injected directly, marched to `T = 2`:
//! - the device's run ends in the host run's class, state and detail, at the same `t_end`, bit for bit, and lands at
//!   the same landings;
//! - at every landing, every body's `|r_device − r_host|` over the configuration's extent is at most `10⁻⁴`, as the two
//!   are the same f32 arithmetic on a regular orbit;
//! - a comparison through `OnDevice` says it ran on the GPU.
//!
//! **Controls.** The host run started from the figure-eight with body 0 moved by `10⁻²`, and a comparison through the
//! host lanes read as the device's, each of which must fail.

use std::path::Path;
use std::sync::OnceLock;

use engine::contract::fast_math::FastMath;
use engine::contract::sim_config::{Horizon, SimConfig, Window};
use engine::first_slice::Quad;
use engine::inspector::gpu_trace::{
    compare, run_f32, OnDevice, OnHost, Run, Start, FAITHFUL, PARTED,
};
use engine::inspector::ic_edit::PlainIc;
use engine::inspector::readouts::as_built;
use engine::precision::built_ic;
use kernel::chart::Latent;
use kernel::decode::Ic;
use validation::gpu::GpuHarness;
use validation::negative_control;

/// `a.max(b)`, refusing a NaN `b`, which `f64::max` would drop silently.
fn finite_max(a: f64, b: f64) -> f64 {
    assert!(!b.is_nan(), "a NaN measurement");
    a.max(b)
}

fn harness() -> &'static GpuHarness {
    static HARNESS: OnceLock<GpuHarness> = OnceLock::new();
    HARNESS.get_or_init(|| GpuHarness::new().unwrap_or_else(|e| panic!("{e}")))
}

fn device() -> OnDevice {
    let h = harness();
    OnDevice::open(
        h.device(),
        h.queue(),
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/spirv"),
        FastMath::default(),
    )
    .unwrap_or_else(|e| panic!("the survey's modules: run `cargo xtask build-kernel` first: {e}"))
}

fn key() -> SimConfig {
    let quad = Quad {
        chart: Latent::<f32> {
            z0: [0.0; 8],
            q1: [0.0; 8],
            q2: [0.0; 8],
        },
        window: Window::SQUARE,
        size: [1, 1],
    };
    SimConfig {
        horizon: Horizon::at(2.0),
        ..quad.sim_key()
    }
}

/// The figure-eight, body 0 moved by `moved`, its velocities divided by `√(GM)` as `PlainIc` makes the masses ratios.
fn figure_eight(moved: f64) -> Ic<f64> {
    let f = ledger::fixtures::figure_eight();
    let [x, y] = f.x1;
    let root = libm::sqrt(3.0);
    let v3 = f.v3.map(|v| v / root);
    let v1 = [-v3[0] / 2.0, -v3[1] / 2.0];
    let ic = PlainIc {
        m: [1.0; 3],
        r: [[x + moved, y], [0.0, 0.0], [-x, -y]],
        v: [v1, v3, v1],
    };
    built_ic(&as_built(&ic).expect("a state"))
}

fn run(rounds: &dyn engine::inspector::gpu_trace::Rounds, moved: f64) -> Run {
    run_f32(
        rounds,
        &key(),
        &Start::State(figure_eight(moved)),
        false,
        &|| false,
    )
    .expect("a run")
    .expect("not stopped")
}

fn check_device(host_moved: f64) {
    let on_device = run(&device(), 0.0);
    let on_host = run(&OnHost, host_moved);
    assert_eq!(
        (on_device.state, on_device.detail, on_device.t_end.to_bits()),
        (on_host.state, on_host.detail, on_host.t_end.to_bits()),
        "the device's class is not the host's"
    );
    let ks = |r: &Run| r.landings.iter().map(|l| l.k).collect::<Vec<_>>();
    assert_eq!(ks(&on_device), ks(&on_host), "the device lands elsewhere");
    let mut worst = 0.0f64;
    for (a, b) in on_device.landings.iter().zip(&on_host.landings) {
        let extent = (0..3)
            .map(|i| libm::hypot(b.r[i][0], b.r[i][1]))
            .fold(0.0, finite_max);
        for i in 0..3 {
            worst = finite_max(
                worst,
                libm::hypot(a.r[i][0] - b.r[i][0], a.r[i][1] - b.r[i][1]) / extent,
            );
        }
    }
    println!(
        "device {:?} against the host: {} landings; worst gap / extent {worst:.3e}",
        harness().adapter_info().name,
        on_device.landings.len()
    );
    assert!(
        worst <= 1e-4,
        "the device's landings are not the host's: {worst:.3e}"
    );
}

#[test]
fn gpu_trace_on_device_is_the_host_lanes() {
    check_device(0.0);
}

negative_control!(
    gpu_trace_on_device_is_the_host_lanes,
    "the host run started from the figure-eight with body 0 moved by 1e-2",
    expected = "the device's landings are not the host's",
    check_device(1e-2)
);

fn check_says_gpu(rounds: &dyn engine::inspector::gpu_trace::Rounds) {
    let c = compare(
        rounds,
        &key(),
        &Start::State(figure_eight(0.0)),
        (FAITHFUL, PARTED),
        &|| false,
    )
    .expect("a comparison")
    .expect("not stopped");
    assert!(c.on_gpu, "a comparison through the device says host");
}

#[test]
fn gpu_trace_on_device_says_gpu() {
    check_says_gpu(&device());
}

negative_control!(
    gpu_trace_on_device_says_gpu,
    "the comparison through the host lanes",
    expected = "says host",
    check_says_gpu(&OnHost)
);
