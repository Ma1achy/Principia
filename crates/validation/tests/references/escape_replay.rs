//! The escape rule replayed on the harness march (`validation::escape_checks::replay`):
//! - `escape_replay_marks_are_the_kernels`: the replay's window marks at the register's window are the kernel's
//!   `is_mark`, on the sync grid and on a macro-step grid. Control: a window of 0.41.
//! - `escape_replay_is_the_detector`: on a `config stability` pixel that fires and on the Burrau anchor's march, the
//!   replay at the register's rule fires where the detector fired, with its escaper and `detail`. Control: the replay
//!   at another window.
//! - `escape_burrau_label_band`: the Burrau label's firing time against `tau`, as the PR reports it: 157.6 of S&P's
//!   units at `1e-3`, in `[50, 100]` at `3e-3`, naming the lightest body. Control: `2e-3`, which fires at 123.
//!
//! - `escape_study_runs_with_is_the_gates`: `tau_gap::runs_with` at the gate's judged time and truth is `runs`, edge for
//!   edge, and a judged time before the first mark changes the edges. Control: that time.
//! - `escape_study_region_d_is_the_lens_at_rest`: region D's pixels are exactly the lens's, at equal masses and zero
//!   momenta. Control: the unmasked window.
//! - `escape_study_reference_decode_is_not_the_default_links`: `config stability`'s slots decoded as the reference
//!   decodes them give other masses than under the default links, and sum to 1. Control: the default-links population
//!   against itself.
//!
//! **Domain**: f64, Heggie × RK4 as the field backend marches it; the population measurements are the gates'
//! (`cargo xtask gate tau-gap`, `escape-revalidation`, `escape-precision`, `escape-window-ladder`).

use validation::escape_checks::gate::Marched;
use validation::escape_checks::march;
use validation::escape_checks::replay::{self, Rule};
use validation::escape_checks::revalidation::{self, burrau_firing};
use validation::escape_checks::tau_gap;
use validation::escape_checks::{
    check2, config_stability, config_stability_glsl, region_d, GroundTruthOccupant, Population,
};
use validation::ground_truth::tiers::BURRAU_WINDOW;
use validation::negative_control;

fn check_marks(window: f64) {
    for quantum in [0.125, 1e-3, 0.0015808469148463273] {
        for index in 0..20_000u32 {
            assert_eq!(
                replay::is_mark(index, quantum, window),
                kernel::detect::escape::is_mark(index, quantum),
                "the replay's mark at index {index} of a grid of {quantum} is not the kernel's"
            );
        }
    }
}

#[test]
fn escape_replay_marks_are_the_kernels() {
    check_marks(Rule::register().window);
}

negative_control!(
    escape_replay_marks_are_the_kernels,
    "a window of 0.41 marks other sampling points",
    expected = "is not the kernel's",
    check_marks(0.41)
);

fn check_detector(window: f64) {
    let pop = config_stability(16, 50.0);
    let (ic, key) = (pop.ics[104], pop.keys[104]);
    let run = march::march_past::<GroundTruthOccupant>(&ic, &key, 60_000);
    let (bic, brun, _) = revalidation::burrau();
    for (name, ic, run) in [("config pixel 104", &ic, &run), ("Burrau", bic, brun)] {
        let own = run.firing.expect("the march fires").index;
        let again = replay::replay(
            run,
            ic,
            Rule {
                window,
                ..Rule::register()
            },
        )
        .map(|f| f.index);
        println!("{name}: the detector fired at index {own}, the replay at {again:?}");
        replay::reproduces(run, ic).expect("the replay at the register's rule");
        assert_eq!(
            again,
            Some(own),
            "{name}: the replay does not fire where the detector did"
        );
    }
}

#[test]
fn escape_replay_is_the_detector() {
    check_detector(Rule::register().window);
}

negative_control!(
    escape_replay_is_the_detector,
    "the replay at another window",
    expected = "the replay does not fire where the detector did",
    check_detector(0.8)
);

fn check_band(tau: f64) {
    let at = burrau_firing(Rule::at(1e-3)).expect("Burrau fires at 1e-3");
    println!("Burrau at tau 1e-3: {at:?}");
    assert!(
        (at.0 - 157.576).abs() < 0.01 && at.1 == 0,
        "Burrau at 1e-3 fires at {at:?}, not 157.576 naming body 0"
    );
    let f = burrau_firing(Rule::at(tau)).expect("Burrau fires");
    println!("Burrau at tau {tau:e}: {f:?}");
    assert!(
        (BURRAU_WINDOW[0]..=BURRAU_WINDOW[1]).contains(&f.0) && f.1 == 0,
        "Burrau at tau {tau:e} fires at {f:?}, outside {BURRAU_WINDOW:?}"
    );
}

#[test]
fn escape_burrau_label_band() {
    check_band(3e-3);
}

negative_control!(
    escape_burrau_label_band,
    "tau 2e-3 fires at 123",
    expected = "outside",
    check_band(2e-3)
);

/// One `config stability` pixel marched to a short harness horizon, as a one-pixel population.
fn one_pixel() -> Marched {
    let pop = config_stability(16, 50.0);
    let steps = 60_000;
    let run = march::march_past::<GroundTruthOccupant>(&pop.ics[104], &pop.keys[104], steps);
    Marched {
        pop: Population {
            ics: vec![pop.ics[104]],
            keys: vec![pop.keys[104]],
            scale: vec![pop.scale[104]],
            harness_steps: vec![steps],
            skipped: Vec::new(),
            ..pop
        },
        runs: vec![run],
        buffer_untouched: true,
    }
}

fn same_edges(a: &[tau_gap::RunGap], b: &[tau_gap::RunGap]) -> bool {
    a.len() == b.len()
        && a.iter().zip(b).all(|(x, y)| {
            x.truth == y.truth
                && x.fires_above.to_bits() == y.fires_above.to_bits()
                && x.wrong_above.to_bits() == y.wrong_above.to_bits()
        })
}

fn check_runs_with(fraction: f64) {
    let m = one_pixel();
    let w = Rule::register().window;
    let gate = tau_gap::runs(&m, w);
    let again = tau_gap::runs_with(
        &m,
        w,
        |i| fraction * m.pop.harness_horizon(i),
        |_, r| check2::truth(r),
    );
    println!("judged at {fraction} of the harness horizon: {again:?} against the gate's {gate:?}");
    assert!(
        same_edges(&gate, &again),
        "runs_with at {fraction} of the harness horizon is not the gate's runs"
    );
}

#[test]
fn escape_study_runs_with_is_the_gates() {
    check_runs_with(0.5);
}

negative_control!(
    escape_study_runs_with_is_the_gates,
    "a judged time before the first window mark leaves every edge infinite",
    expected = "is not the gate's runs",
    check_runs_with(1e-5)
);

fn check_region_d(masked: bool) {
    let n = 8;
    let pop = region_d(n, 50.0, 1e-3);
    let top = 3f64.sqrt() / 2.0;
    let expected = (0..n * n)
        .filter(|i| {
            let at = |k: usize, half: f64| half * (2.0 * k as f64 + 1.0) / n as f64;
            let (xi, eta) = (at(i % n, 0.25), at(i / n, top / 2.0));
            !masked || (xi + 0.5).powi(2) + eta * eta <= 1.0
        })
        .count();
    assert_eq!(
        pop.ics.len(),
        expected,
        "region D keeps {} pixels, the lens's window holds {expected}",
        pop.ics.len()
    );
    for ic in &pop.ics {
        assert!(
            ic.m.iter().all(|m| (m - 1.0 / 3.0).abs() < 1e-12),
            "equal masses: {:?}",
            ic.m
        );
        assert!(
            ic.p.iter().flatten().all(|&p| p == 0.0),
            "exact rest: {:?}",
            ic.p
        );
    }
}

#[test]
fn escape_study_region_d_is_the_lens_at_rest() {
    check_region_d(true);
}

negative_control!(
    escape_study_region_d_is_the_lens_at_rest,
    "the unmasked window holds pixels outside the lens",
    expected = "region D keeps",
    check_region_d(false)
);

fn check_reference_decode(against_default_links: bool) {
    let default = config_stability(4, 50.0);
    let other = if against_default_links {
        config_stability(4, 50.0)
    } else {
        config_stability_glsl(4, 50.0, 0.005)
    };
    assert_eq!(default.ics.len(), other.ics.len());
    for ic in &other.ics {
        assert!(
            (ic.m.iter().sum::<f64>() - 1.0).abs() < 1e-12,
            "masses sum to 1"
        );
    }
    let far = default
        .ics
        .iter()
        .zip(&other.ics)
        .map(|(a, b)| (a.m[1] - b.m[1]).abs())
        .fold(0.0, f64::max);
    assert!(
        far > 1e-2,
        "the two decodes agree on the masses (largest difference {far:e})"
    );
}

#[test]
fn escape_study_reference_decode_is_not_the_default_links() {
    check_reference_decode(false);
}

negative_control!(
    escape_study_reference_decode_is_not_the_default_links,
    "the default links against themselves agree",
    expected = "the two decodes agree",
    check_reference_decode(true)
);
