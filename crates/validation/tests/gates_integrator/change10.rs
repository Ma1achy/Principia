//! The change-10 re-run (TASK-M3-36; R-35; REQ-VAL-036): the kernel's Aarseth–Zare against the patched NumPy
//! reference's recorded dumps, under `validation::change10`'s criteria, fixed before the first run: at most `1e-13` at
//! `t ≤ 2`, at most `1e-10` at `t = 13`, the same reference body at every sync boundary.
//!
//! Control: the kernel without the landing fix, the overshoot change 10 removed, fails them.

use std::path::{Path, PathBuf};

use validation::change10::{judge, table, text, Landing};
use validation::negative_control;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn check(landing: Landing) {
    let rows = table(&root(), landing).expect("the dumps and the fixture load");
    println!("{}", text(&rows, landing));
    let bad = judge(&rows);
    assert!(
        bad.is_empty(),
        "the change-10 re-run misses its criteria: {}",
        bad.join("; ")
    );
}

#[test]
fn change10_rerun_matches_the_patched_reference() {
    check(Landing::Fix);
}

negative_control!(
    change10_rerun_matches_the_patched_reference,
    "the kernel without the landing fix must miss the criteria against the patched reference",
    expected = "misses its criteria",
    check(Landing::Off)
);

// ---------------------------------------------------------------------------------------------------------------
// The ensemble shadow run (the f64 horizon figure). Criteria, fixed before the first run:
//  - a copy shifted by zero differs from its original nowhere, at every boundary (the seed is the only source of
//    difference, so the figure measures amplification and not nondeterminism);
//  - the growth fit recovers a known rate from known spreads to 1e-9, and the horizon moves by ln(10)/λ when the seed
//    is divided by ten;
//  - from a seed of 1e-12 up the response is linear: the median difference at t = 13 per unit of seed agrees between
//    seeds 1e-12 and 1e-11 within a factor of two. (At 1e-14 the landing's own round-off adds to the seed and the
//    response is not proportional to it, so rescaling a figure measured there to another seed would be wrong.)
// The measured rate and horizon are compared with §7.2's (0.6-0.8, 52) in the gate's report, never asserted.
// ---------------------------------------------------------------------------------------------------------------

use validation::change10::{
    ensemble_grid, fit_spreads, shadow_histories, spreads, Horizon, Spread, Which, SIZE,
    SYNC_INTERVAL,
};

fn no_difference(seed: f64) {
    let ics = ensemble_grid(3);
    let hist = shadow_histories(&ics, seed, 12);
    assert_eq!(hist.len(), ics.len());
    for h in &hist {
        assert_eq!(h.len(), 12, "every pair marched all twelve intervals");
        assert!(
            h.iter().all(|d| *d == 0.0),
            "the shifted copy differs from the original"
        );
    }
}

#[test]
fn change10_shadow_unseeded_copy_is_identical() {
    no_difference(0.0);
}

negative_control!(
    change10_shadow_unseeded_copy_is_identical,
    "a copy shifted by a seed differs, so the zero-difference check must see it",
    expected = "differs from the original",
    no_difference(1e-12)
);

/// Spreads whose median is `e^b0 · e^(λt)` on every boundary from `t = 4`, 90th percentile ten times that.
fn synthetic(lambda: f64, b0: f64) -> Vec<Spread> {
    (1..=96)
        .map(|k| {
            let t = f64::from(k) * SYNC_INTERVAL;
            let m = (b0 + lambda * t).exp();
            Spread {
                t,
                alive: 100,
                q: [m / 10.0, m, m * 10.0],
            }
        })
        .collect()
}

fn recovers(truth: f64) {
    let h: Horizon =
        fit_spreads(&synthetic(truth, -30.0), 100, Which::Median, f64::INFINITY).expect("a fit");
    assert!(
        (h.lambda - 0.5).abs() < 1e-9 && (h.b + 30.0).abs() < 1e-9,
        "the fit did not recover the known rate: λ = {}, b = {}",
        h.lambda,
        h.b
    );
    let want = (SIZE.ln() + 30.0) / 0.5;
    assert!(
        (h.at_run_seed(1e-12) - want).abs() < 1e-6,
        "the horizon is wrong"
    );
    let later = h.at_seed(1e-12, 1e-13) - h.at_run_seed(1e-12);
    assert!(
        (later - 10f64.ln() / 0.5).abs() < 1e-6,
        "a tenth of the seed must move the horizon by ln(10)/λ, not {later}"
    );
}

#[test]
fn change10_shadow_fit_recovers_a_known_rate() {
    recovers(0.5);
}

negative_control!(
    change10_shadow_fit_recovers_a_known_rate,
    "spreads that grow at another rate must not pass as the known one",
    expected = "did not recover the known rate",
    recovers(0.4)
);

/// The median difference at `t = 13` per unit seed over sixteen start positions.
fn gain(seed: f64) -> f64 {
    let ics = ensemble_grid(4);
    let sp = spreads(&shadow_histories(&ics, seed, 32));
    sp.last().expect("boundaries").q[1] / seed
}

fn linear(small: f64, large: f64) {
    let (a, b) = (gain(small), gain(large));
    let r = a / b;
    assert!(
        (0.5..=2.0).contains(&r),
        "the response is not proportional to the seed: {a:.3e} against {b:.3e} per unit seed"
    );
}

#[test]
fn change10_shadow_response_is_linear_from_1e12() {
    linear(1e-12, 1e-11);
}

negative_control!(
    change10_shadow_response_is_linear_from_1e12,
    "at a seed of 1e-14 the landing's round-off dominates and the response is not proportional to the seed",
    expected = "not proportional to the seed",
    linear(1e-14, 1e-11)
);

/// A fit stops before the first boundary where the 90th percentile reaches the ceiling, and at its `last`.
fn window(growth: f64, last: f64) -> f64 {
    // median e^(-30 + growth t); the 90th percentile is ten times that, so it reaches 1e-2 where the median is 1e-3.
    fit_spreads(&synthetic(growth, -30.0), 100, Which::Median, last)
        .expect("a fit")
        .window[1]
}

#[test]
fn change10_shadow_fit_window_ends_at_the_ceiling_and_at_last() {
    // λ = 0.9: the median reaches 1e-3 at t = (ln 1e-3 + 30)/0.9 = 25.9, so the window ends just before.
    let end = window(0.9, f64::INFINITY);
    assert!(
        (25.0..=25.9).contains(&end),
        "the ceiling ends the fit at {end}"
    );
    let end = window(0.9, 12.0);
    assert!(end <= 12.0, "`last` ends the fit at {end}");
}

negative_control!(
    change10_shadow_fit_window_ends_at_the_ceiling_and_at_last,
    "a fit that ignores the ceiling runs to the end of the run",
    expected = "the ceiling ends the fit",
    {
        let end = window(0.1, f64::INFINITY);
        assert!(
            (25.0..=25.9).contains(&end),
            "the ceiling ends the fit at {end}"
        );
    }
);
