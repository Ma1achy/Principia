//! The GPU's survey against the CPU's, structurally: the three-arm test on a device (`validation::three_arm`, whose note
//! states the criteria). The judge's own controls, a fault in the kernel's march each, need no device and are
//! `cross_backend_cpu`'s `three_arm`; the control here plants one in what the device is given.
//!
//! **Domain**: the zero view under both pairs, at `T = 10` and `T = 50`. CI marches a grid lavapipe can in minutes; the
//! 256² grid is [`three_arm_full_grid_gpu`]'s, for a real card.

use std::path::Path;
use std::time::Instant;

use engine::flat_grid::Slots;
use validation::negative_control;
use validation::parity::device::Device;
use validation::three_arm::{judge, landing_ticks, Case, Cpu, Occupant};

/// The three arms on one case, the device handed `given(records)`.
fn check(occupant: Occupant, t: f64, n: usize, given: impl Fn(&Slots) -> Slots) {
    let case = Case { occupant, t, n };
    let slots = case.records();
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let device = Device::open(&root).unwrap_or_else(|e| panic!("{e}"));
    let start = Instant::now();
    let on_gpu = device
        .march(&case, &given(&slots))
        .unwrap_or_else(|e| panic!("{e}"));
    let gpu_s = start.elapsed().as_secs_f64();
    let cpu = Cpu::march(&case, &slots);
    let report = judge(&on_gpu, &cpu, n, landing_ticks(&case.key()));
    println!(
        "{}\n{case:?}, the GPU in {gpu_s:.0} s: {report}",
        device.gpu.adapter_info()
    );
    report.check();
}

fn as_is(slots: &Slots) -> Slots {
    Slots {
        records: slots.records.clone(),
        states: slots.states.clone(),
    }
}

#[cfg(feature = "controls")]
fn sign_swapped(slots: &Slots) -> Slots {
    validation::three_arm::faulty_starts(slots, validation::three_arm::Fault::DecodeSign)
}

#[test]
fn three_arm_default_pair_gpu() {
    check(Occupant::Default, 10.0, 32, as_is);
}

negative_control!(
    three_arm_default_pair_gpu,
    "the device handed starts with a sign swapped",
    expected = "label UNEXPLAINED, past twice its allowance",
    check(Occupant::Default, 10.0, 32, sign_swapped)
);

#[test]
fn three_arm_none_kdk_gpu() {
    check(Occupant::NoneKdk, 10.0, 32, as_is);
}

negative_control!(
    three_arm_none_kdk_gpu,
    "the device handed starts with a sign swapped",
    expected = "label UNEXPLAINED, past twice its allowance",
    check(Occupant::NoneKdk, 10.0, 32, sign_swapped)
);

#[test]
fn three_arm_default_pair_long_gpu() {
    check(Occupant::Default, 50.0, 16, as_is);
}

negative_control!(
    three_arm_default_pair_long_gpu,
    "the device handed starts with a sign swapped",
    expected = "label UNEXPLAINED, past twice its allowance",
    check(Occupant::Default, 50.0, 16, sign_swapped)
);

#[test]
fn three_arm_none_kdk_long_gpu() {
    check(Occupant::NoneKdk, 50.0, 16, as_is);
}

negative_control!(
    three_arm_none_kdk_long_gpu,
    "the device handed starts with a sign swapped",
    expected = "label UNEXPLAINED, past twice its allowance",
    check(Occupant::NoneKdk, 50.0, 16, sign_swapped)
);

/// Every case of `cases` at `n × n`, each reported before any fails. A panic that is not the judge's is passed on.
fn check_every(cases: &[(Occupant, f64)], n: usize, given: fn(&Slots) -> Slots) {
    let mut red = Vec::new();
    for &(occupant, t) in cases {
        if let Err(e) = std::panic::catch_unwind(|| check(occupant, t, n, given)) {
            let judged = e
                .downcast_ref::<String>()
                .is_some_and(|m| m.contains("the three arms do not agree"));
            if !judged {
                std::panic::resume_unwind(e);
            }
            red.push((occupant, t));
        }
    }
    assert!(red.is_empty(), "red on the cases {red:?}");
}

/// Both pairs and both horizons at 256². `none` × KDK can go red here on a card with nothing wrong (`three_arm`'s note, the
/// noise arm): read its counts against a CPU f32 march with bodies 0 and 1 swapped before blaming the card.
#[test]
#[ignore = "for a real card, release: cargo test --release -p validation --test gpu_kernel -- three_arm_gpu::three_arm_full_grid_gpu --exact --include-ignored --nocapture"]
fn three_arm_full_grid_gpu() {
    let cases = [
        (Occupant::Default, 10.0),
        (Occupant::Default, 50.0),
        (Occupant::NoneKdk, 10.0),
        (Occupant::NoneKdk, 50.0),
    ];
    check_every(&cases, 256, as_is);
}

negative_control!(
    three_arm_full_grid_gpu,
    "one case handed starts with a sign swapped",
    expected = "red on the cases [(Default, 10.0)]",
    {
        // The same grid is green without the fault; red here, its message is not the one expected.
        check(Occupant::Default, 10.0, 8, as_is);
        check_every(&[(Occupant::Default, 10.0)], 8, sign_swapped)
    }
);
