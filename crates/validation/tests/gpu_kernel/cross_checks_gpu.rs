//! The cross-checks on the payloads a device writes (`validation::cross_checks`), every landing of a kept march of the
//! capture's view read back: 16 × 16 samples to `T = 10`, `cross_backend_cpu/cross_checks.rs` with the backend alone
//! changed.
//!
//! Criteria: the CPU's, bound for bound, but for the phase, whose longitudes a device takes by its own `atan2`
//! ([`ATAN2_ERROR`]); the slope within the same register tolerance, and every word empty at landing 0.
//! The controls break one accumulator of the payloads read back.

use std::sync::OnceLock;

use engine::field::Stored;
use validation::cross_checks::{drift_shape, series, welford, winding, word, Broken};
use validation::gate::survey::gpu_field;
use validation::gpu::GpuHarness;
use validation::negative_control;
use validation::three_arm::zero_view;

/// The largest error of lavapipe's `atan2`, in radians: Mesa makes it from a degree-11 polynomial in `t = min/max` of the
/// magnitudes (`kernel/tests/arctan.rs`'s `mesa_like`), at most 3.32e-6 off `arctan t` at eight million evenly spaced `t`
/// in [0, 1], the largest at `t = 1`; the quadrants add rounding only. Metal's is far smaller. A device past it fails.
const ATAN2_ERROR: f64 = 3.4e-6;

fn check(broken: Option<Broken>) {
    static SERIES: OnceLock<Vec<Stored>> = OnceLock::new();
    let mut landings = SERIES
        .get_or_init(|| {
            let gpu = GpuHarness::new().unwrap_or_else(|e| panic!("{e}"));
            let field = gpu_field(&gpu).unwrap_or_else(|e| panic!("{e}"));
            series(&field, &zero_view(10.0), 16).unwrap_or_else(|e| panic!("{e}"))
        })
        .clone();
    if let Some(b) = broken {
        b.apply(&mut landings);
    }
    let phase = winding(&landings, ATAN2_ERROR).unwrap_or_else(|e| panic!("{e}"));
    let slope = welford(&landings).unwrap_or_else(|e| panic!("{e}"));
    let drift = drift_shape(&landings).unwrap_or_else(|e| panic!("{e}"));
    let words = word(&landings).unwrap_or_else(|e| panic!("{e}"));
    println!("winding {phase:?}\nslope {slope:?}\ndrift {drift:?}\nword {words:?}");
    let tolerance = ledger::constants::WELFORD_SLOPE_TOL_EPS.number();
    assert!(
        slope.worst <= tolerance,
        "a slope is {:.2} eps of the steepest off its fit, past {tolerance}",
        slope.worst
    );
    assert!(phase.stopped > 0 && drift.telling > 0 && words.telling > 0);
}

#[test]
fn cross_checks_gpu() {
    check(None);
}

negative_control!(
    cross_checks_gpu,
    "a stopped sample's phase running on",
    expected = "its accumulators move at",
    check(Some(Broken::PhaseRunsOn))
);

#[test]
fn cross_checks_gpu_winding_steps() {
    check(None);
}

negative_control!(
    cross_checks_gpu_winding_steps,
    "a phase a hundredth too fast",
    expected = "the phase steps by",
    check(Some(Broken::PhaseScaled))
);

#[test]
fn cross_checks_gpu_slope() {
    check(None);
}

negative_control!(
    cross_checks_gpu_slope,
    "the time deviation taken from the new mean",
    expected = "eps of the steepest off its fit",
    check(Some(Broken::TimeFromTheNewMean))
);

#[test]
fn cross_checks_gpu_word_from_empty() {
    check(None);
}

negative_control!(
    cross_checks_gpu_word_from_empty,
    "the lengths the symbols can't show one too long, from the start",
    expected = "at landing 0, before any crossing",
    check(Some(Broken::HiddenLengthOneLong))
);
