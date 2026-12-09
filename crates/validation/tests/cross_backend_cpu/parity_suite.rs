//! The parity suite on the dispatch seam (`validation::survey::parity`; parity contract §2, §6): the whole `SimState` of
//! every pixel of a fixture on two dispatches, diffed field by field at each field's tier, with the label flips reported.
//!
//! **Criteria, written before any run.**
//! - `parity_suite_lanes_agree`: on the non-chaotic fixture and on the chaotic one, `Lanes` on the calling thread in one
//!   call and `Lanes` on three workers, 97 steps a call, differ in no field of any pixel, and pass `assert_parity`. No
//!   tolerance: the two run the same code.
//! - `parity_suite_tier_b_exact`: a tier B field changed in one pixel is reported as differing in one pixel and fails a
//!   non-chaotic fixture.
//! - `parity_suite_tier_n_close`: `E_0` moved by 1e-3 relative fails a non-chaotic fixture; by 1e-8 passes.
//! - `tier_s_structural`: on a chaotic fixture a label, an end state and an end time that differ in every pixel fail
//!   nothing; the same differences on a non-chaotic fixture fail.
//! - `parity_suite_flips_are_reported`: two dispatches that march different horizons flip some pixels of the chaotic
//!   fixture; the report states the domain and counts them, and the suite passes; the report's flips are what the diff
//!   found.
//!
//! **Controls**: a dispatch that marches another horizon fails the non-chaotic fixture; a changed tier B field and a moved
//! `E_0` fail it; the same flips on a fixture marked non-chaotic fail.
//!
//! **Domain** (pitfalls §10): full trajectories on two fixed grids. A flip says the inputs drifted apart, not that an
//! operation disagreed on identical inputs, which the report states as not measured.

use std::num::NonZeroUsize;

use engine::field::{Dispatch, Lanes, Marcher};
use engine::pool::Pool;
use kernel::payload::SimState;
use validation::negative_control;
use validation::survey::parity::{assert_parity, diff, tier, Fixture, FlipReport, Tier};
use validation::survey::states;

use super::survey_agreement::Skewed;

fn root() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn stable() -> Fixture {
    Fixture::load(&root(), "stable_corner")
}

fn whole() -> Fixture {
    Fixture::load(&root(), "whole_square")
}

fn on(d: &dyn Dispatch, f: &Fixture, steps: u32) -> Vec<SimState> {
    states(d, &f.sim(), f.size, steps).expect("the states")
}

fn skewed<'a>(lanes: &'a Lanes<'a>, f: &Fixture, horizon: f64) -> Skewed<'a> {
    let mut sim = f.sim();
    sim.horizon.t = horizon;
    Skewed {
        inner: lanes,
        other: Marcher::new(&sim, f.size, true).expect("the march"),
    }
}

fn lanes_agree(f: &Fixture, other: &dyn Dispatch, steps: u32) {
    let whole_call = on(&Lanes::inline(), f, u32::MAX);
    let other = on(other, f, steps);
    let d = diff(&whole_call, &other);
    assert!(
        d.fields.iter().all(|x| x.differing == 0) && d.flips.is_empty(),
        "the two dispatches differ in {:?}",
        d.fields
            .iter()
            .filter(|x| x.differing > 0)
            .map(|x| x.name)
            .collect::<Vec<_>>()
    );
    assert_parity(&d, f.chaotic);
}

#[test]
fn parity_suite_lanes_agree() {
    let workers = Pool::with_threads(NonZeroUsize::new(3).expect("3")).expect("the pool");
    let pool = Lanes::on(&workers);
    for f in [stable(), whole()] {
        lanes_agree(&f, &pool, 97);
    }
}

negative_control!(
    parity_suite_lanes_agree,
    "a dispatch that marches another horizon is not the same dispatch",
    expected = "the two dispatches differ in",
    {
        let f = stable();
        let lanes = Lanes::inline();
        lanes_agree(&f, &skewed(&lanes, &f, 0.5), u32::MAX);
    }
);

/// The stable fixture's states, and the same with `change` applied to pixel 0.
fn changed(change: impl Fn(&mut SimState)) -> (Vec<SimState>, Vec<SimState>) {
    let f = stable();
    let a = on(&Lanes::inline(), &f, u32::MAX);
    let mut b = a.clone();
    change(&mut b[0]);
    (a, b)
}

fn judged(change: impl Fn(&mut SimState)) {
    let (a, b) = changed(change);
    assert_parity(&diff(&a, &b), false);
}

#[test]
fn parity_suite_tier_b_exact() {
    judged(|_| {});
    let (a, b) = changed(|s| s.t_end_step += 1);
    let d = diff(&a, &b);
    let f = d
        .fields
        .iter()
        .find(|f| f.name == "t_end_step")
        .expect("the field");
    assert_eq!(
        (f.tier, f.differing),
        (Tier::B, 1),
        "one pixel's step index moved"
    );
}

negative_control!(
    parity_suite_tier_b_exact,
    "a changed integer field fails a non-chaotic fixture",
    expected = "tier B field t_end_step differs",
    judged(|s| s.t_end_step += 1)
);

#[test]
fn parity_suite_tier_n_close() {
    judged(|s| s.E_0 *= 1.0 + 1e-8);
    assert_eq!(tier("E_0"), Some(Tier::N));
}

negative_control!(
    parity_suite_tier_n_close,
    "E_0 moved by 1e-3 is not close",
    expected = "tier N field E_0 differs",
    judged(|s| s.E_0 *= 1.001)
);

/// Every pixel's label, end state and end time moved, judged as `chaotic` says.
fn scrambled(chaotic: bool) {
    let f = whole();
    let a = on(&Lanes::inline(), &f, u32::MAX);
    let b: Vec<SimState> = a
        .iter()
        .map(|s| SimState {
            state: s.state + 1,
            detail: s.detail + 1,
            t_end_fraction: s.t_end_fraction + 0.5,
            r: [[1.0; 2]; 3],
            ..*s
        })
        .collect();
    let d = diff(&a, &b);
    assert_eq!(d.flips.len(), a.len(), "every pixel's label was moved");
    assert_parity(&d, chaotic);
}

#[test]
fn tier_s_structural() {
    scrambled(true);
}

negative_control!(
    tier_s_structural,
    "labels that differ in every pixel fail a fixture marked non-chaotic",
    expected = "changed label",
    scrambled(false)
);

fn flips_of(chaotic_marked: bool) {
    let f = whole();
    let lanes = Lanes::inline();
    let a = on(&lanes, &f, u32::MAX);
    let b = on(&skewed(&lanes, &f, 8.0), &f, u32::MAX);
    let d = diff(&a, &b);
    assert!(!d.flips.is_empty(), "the two horizons flipped no pixel");
    let report = FlipReport {
        fixture: f.name.clone(),
        chaotic: chaotic_marked,
        dispatches: ["lanes".into(), "lanes at another horizon".into()],
        pixels: d.pixels,
        flips: d.flips.clone(),
    };
    let text = report.render();
    println!("{}", text.lines().take(3).collect::<Vec<_>>().join("\n"));
    assert!(
        text.contains("domain: full trajectories"),
        "the report does not state its domain"
    );
    assert!(
        text.contains(&format!("flips: {} of {} pixels", d.flips.len(), d.pixels)),
        "the report miscounts the flips"
    );
    assert_parity(&d, chaotic_marked);
}

#[test]
fn parity_suite_flips_are_reported() {
    flips_of(true);
}

negative_control!(
    parity_suite_flips_are_reported,
    "the same flips on a fixture marked non-chaotic fail",
    expected = "changed label",
    flips_of(false)
);
