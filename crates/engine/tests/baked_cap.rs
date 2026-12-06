//! V1's verdict on a warped axis's decode time (composition design § 13 V1; `validation::warp_time`), on the CPU. The
//! measurement it reads is `baked_cap_gpu.rs`.
//!
//! **The criteria**, each written before the first run:
//! - `baked_cap_v1_verdict`: a warped arm past +2% of linear reads `Bake`, within it `Uniform`, and a noise floor past
//!   2%, or a dispatch's time or a warped ratio not finite and positive, reads `Unresolved`.
//! - `baked_cap_v1_verdict_ratios`: a warped ratio of 0, −0.2 or NaN reads `Unresolved`, never `Uniform`.
//!
//! **Controls**, each of which must fail: a verdict that ignores the noise floor; one that skips the warped ratios'
//! positivity.

use validation::negative_control;
use validation::warp_time::{read, verdict, Reading, Times, Verdict, BAKE_RATIO};

// ── baked_cap_v1_verdict ─────────────────────────────────────────────────────────────────────────────────────────

/// A reading at `noise`, `power` and `log` over a linear median of 1.
fn reading(noise: f64, power: f64, log: f64) -> Reading {
    Reading {
        linear: 1.0,
        noise,
        power,
        log,
    }
}

fn check_verdicts(verdict: fn(&Reading) -> Verdict) {
    let times = Times {
        linear: vec![1.0, 3.0, 2.0],
        linear_again: vec![2.02, 2.02, 1.0],
        power: vec![2.1, 9.0, 1.0],
        log: vec![2.0, 2.0, 2.0],
        overhead: vec![0.1],
    };
    let r = read(&times);
    assert_eq!((r.linear, r.noise, r.power, r.log), (2.0, 1.01, 1.05, 1.0));
    let cases = [
        (reading(1.005, 1.03, 1.0), Verdict::Bake),
        (reading(0.995, 1.0, 1.021), Verdict::Bake),
        (reading(1.005, 1.015, 0.99), Verdict::Uniform),
        (reading(1.0, BAKE_RATIO, 1.0), Verdict::Uniform),
        (reading(1.03, 1.10, 1.0), Verdict::Unresolved),
        (reading(0.97, 1.0, 1.0), Verdict::Unresolved),
        (reading(f64::NAN, 1.0, 1.0), Verdict::Unresolved),
        (
            Reading {
                linear: 0.0,
                ..reading(1.0, 1.03, 1.0)
            },
            Verdict::Unresolved,
        ),
    ];
    for (r, want) in cases {
        assert_eq!(verdict(&r), want, "V1's verdict on {r:?}");
    }
    check_unread_ratios(verdict);
}

/// A warped ratio of zero, below zero or NaN was read from nothing, so the verdict is unresolved, never `Uniform`.
fn check_unread_ratios(verdict: fn(&Reading) -> Verdict) {
    for r in [
        reading(1.0, 0.0, 1.0),
        reading(1.0, -0.2, 1.0),
        reading(1.0, 1.0, f64::NAN),
    ] {
        assert_eq!(
            verdict(&r),
            Verdict::Unresolved,
            "a ratio read from nothing decided: {r:?}"
        );
    }
}

#[test]
fn baked_cap_v1_verdict() {
    check_verdicts(verdict);
}

#[cfg(feature = "controls")]
fn ignores_noise(r: &Reading) -> Verdict {
    if r.power > BAKE_RATIO || r.log > BAKE_RATIO {
        Verdict::Bake
    } else {
        Verdict::Uniform
    }
}

negative_control!(
    baked_cap_v1_verdict,
    "a verdict that ignores the noise floor",
    expected = "V1's verdict on",
    check_verdicts(ignores_noise)
);

#[test]
fn baked_cap_v1_verdict_ratios() {
    check_unread_ratios(verdict);
}

/// The verdict's noise and linear checks with the warped ratios' positivity skipped.
#[cfg(feature = "controls")]
fn skips_positivity(r: &Reading) -> Verdict {
    if !(r.linear > 0.0 && (r.noise - 1.0).abs() <= BAKE_RATIO - 1.0) {
        Verdict::Unresolved
    } else if r.power > BAKE_RATIO || r.log > BAKE_RATIO {
        Verdict::Bake
    } else {
        Verdict::Uniform
    }
}

negative_control!(
    baked_cap_v1_verdict_ratios,
    "a verdict that skips the warped ratios' positivity",
    expected = "a ratio read from nothing decided",
    check_unread_ratios(skips_positivity)
);
