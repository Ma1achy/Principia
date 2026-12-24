//! The cross-checks on marched payloads (`validation::cross_checks`), the capture's view, 16 × 16 samples to `T = 10`,
//! on the survey's lanes on the CPU; `gpu_kernel/cross_checks_gpu.rs` runs the same on a device.
//!
//! Criteria, written before the first run: every seam holds at every landing within the bounds the module gives, the
//! slope within its register tolerance; each check goes over the case it would be empty without, a stopped sample, a
//! recovered drift and a word with symbols among them. Each control breaks one accumulator.
//!
//! The word's own symbols can't show a length out by leading `a`s, so every one of the 256 words is also empty at
//! landing 0. `cross_checks_word_from_empty`'s control moves only the lengths the symbols can't show, from landing 0 on;
//! `cross_checks_word_symbols_miss_a_leading_a` holds that the symbols alone do pass those, empty words and words with
//! symbols both among them, so the control is of the landing 0 check and nothing else.
//!
//! `welford_fit_vs_fit`: the same fit at f64 through `computeIC`, at three points of the view to `T = 2`, before any of them stops, each landing's
//! state read off the march's path: the streamed slope is the least-squares line's within the same tolerance in f64
//! `ε`. Control: the line through the landings but the first.

use std::sync::OnceLock;

use engine::field::Stored;
use engine::inspector::readouts::compute_ic;
use engine::quadtree::gpu::{OnCpu, SurveyField};
use kernel::driver::welford::{c_tt, chord2};
use kernel::payload::fgw_length_raw;
use kernel::shape::shape;
use validation::cross_checks::{
    drift_shape, fitted, series, slope_error, welford, winding, word, word_symbols, Broken, Went,
};
use validation::negative_control;
use validation::three_arm::zero_view;

fn marched() -> &'static [Stored] {
    static SERIES: OnceLock<Vec<Stored>> = OnceLock::new();
    SERIES.get_or_init(|| {
        series(&SurveyField::new(OnCpu), &zero_view(10.0), 16).unwrap_or_else(|e| panic!("{e}"))
    })
}

fn check(broken: Option<Broken>, seam: fn(&[Stored]) -> Result<Went, String>) -> Went {
    let mut landings = marched().to_vec();
    if let Some(b) = broken {
        b.apply(&mut landings);
    }
    let went = seam(&landings).unwrap_or_else(|e| panic!("{e}"));
    println!("{went:?}");
    went
}

fn check_winding(broken: Option<Broken>) {
    let went = check(broken, |s| winding(s, 0.0));
    assert!(went.records > 0 && went.stopped > 0, "{went:?}");
}

#[test]
fn cross_checks_winding() {
    check_winding(None);
}

negative_control!(
    cross_checks_winding,
    "a stopped sample's phase running on",
    expected = "its accumulators move at",
    check_winding(Some(Broken::PhaseRunsOn))
);

#[test]
fn cross_checks_winding_steps() {
    check_winding(None);
}

negative_control!(
    cross_checks_winding_steps,
    "a phase a hundredth too fast",
    expected = "the phase steps by",
    check_winding(Some(Broken::PhaseScaled))
);

fn check_welford(broken: Option<Broken>) {
    let went = check(broken, welford);
    let tolerance = ledger::constants::WELFORD_SLOPE_TOL_EPS.number();
    assert!(went.records > 0 && went.stopped > 0, "{went:?}");
    assert!(
        went.worst <= tolerance,
        "a slope is {:.2} eps of the steepest off its fit, past {tolerance}",
        went.worst
    );
}

#[test]
fn cross_checks_welford() {
    check_welford(None);
}

negative_control!(
    cross_checks_welford,
    "the time deviation taken from the new mean",
    expected = "eps of the steepest off its fit",
    check_welford(Some(Broken::TimeFromTheNewMean))
);

fn check_drift_shape(broken: Option<Broken>) {
    let went = check(broken, drift_shape);
    assert!(went.telling > 0, "no drift recovered: {went:?}");
}

#[test]
fn cross_checks_drift_shape() {
    check_drift_shape(None);
}

negative_control!(
    cross_checks_drift_shape,
    "a maximum that follows the drift",
    expected = "a largest energy drift of",
    check_drift_shape(Some(Broken::MaximumFollows))
);

fn check_word(broken: Option<Broken>) {
    let went = check(broken, word);
    assert!(went.telling > 0, "no word has a symbol: {went:?}");
}

#[test]
fn cross_checks_word() {
    check_word(None);
}

negative_control!(
    cross_checks_word,
    "every length past landing 0 one too long",
    expected = "is not the word its symbols make",
    check_word(Some(Broken::LengthOneLong))
);

#[test]
fn cross_checks_word_from_empty() {
    check_word(None);
}

negative_control!(
    cross_checks_word_from_empty,
    "the lengths the symbols can't show one too long, from the start",
    expected = "at landing 0, before any crossing",
    check_word(Some(Broken::HiddenLengthOneLong))
);

/// The symbols' check passes `broken`, which moves the lengths of empty words and of words with symbols.
fn check_hidden(broken: Broken) {
    let mut landings = marched().to_vec();
    broken.apply(&mut landings);
    let (mut empty, mut lettered) = (0, 0);
    for (stored, was) in landings.iter().zip(marched()) {
        for (a, b) in stored.records.iter().zip(&was.records) {
            let moved = usize::from(a.word != b.word);
            if fgw_length_raw(b.word) == 0 {
                empty += moved;
            } else {
                lettered += moved;
            }
        }
    }
    println!("lengths moved: {empty} of empty words, {lettered} of words with symbols");
    word_symbols(&landings).unwrap_or_else(|e| panic!("the symbols show it: {e}"));
    assert!(empty > 0 && lettered > 0, "one kind of word is not moved");
}

#[test]
fn cross_checks_word_symbols_miss_a_leading_a() {
    check_hidden(Broken::HiddenLengthOneLong);
}

negative_control!(
    cross_checks_word_symbols_miss_a_leading_a,
    "the length of every word with a symbol one too long",
    expected = "the symbols show it",
    check_hidden(Broken::LengthOneLong)
);

fn check_fit(from: usize) {
    let sim = zero_view(2.0);
    let (n, h) = (16, 0.125);
    for (alpha, beta) in [(-0.4, 0.2), (0.0, 0.0), (0.6, -0.3)] {
        let mut z = [0.0; 8];
        (z[0], z[1]) = (alpha, beta);
        let orbit = compute_ic(&sim, &z).unwrap_or_else(|e| panic!("{e:?}"));
        let m = orbit.ic.m;
        let n_0 = shape(orbit.ic.r, m);
        let ys: Vec<f64> = (1..=n)
            .map(|k| {
                let t = f64::from(k) * h;
                let at = orbit.index_at(t + 1e-9);
                assert!(
                    (orbit.times[at] - t).abs() < 1e-9,
                    "no state at landing {k}"
                );
                chord2(shape([0, 1, 2].map(|b| orbit.bodies[b][at]), m), n_0)
            })
            .collect();
        let streamed = orbit.sim_state.C_ty / c_tt(n, h);
        let error = slope_error(streamed, fitted(&ys[from..], h), ys.len(), h) / f64::EPSILON;
        println!("({alpha}, {beta}): slope {streamed}, {error:.2} eps off its fit");
        assert!(
            error <= ledger::constants::WELFORD_SLOPE_TOL_EPS.number(),
            "({alpha}, {beta}): the slope is {error:.2} eps off its fit"
        );
    }
}

#[test]
fn welford_fit_vs_fit() {
    check_fit(0);
}

negative_control!(
    welford_fit_vs_fit,
    "the line through every landing but the first",
    expected = "eps off its fit",
    check_fit(1)
);
