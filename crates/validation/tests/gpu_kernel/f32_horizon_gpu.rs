//! The f32 horizon on the session's adapter (`validation::f32_horizon`), printed as its row of
//! `fixtures/gates/f32-horizon/record.json`, and the cross-check of held-out pixels against the committed row. Needs
//! `cargo xtask build-kernel`.
//!
//! **Criteria.** The f32 runs came from a GPU; every pair compared is together at the
//! first landing marched, its chord within the "faithful until" mark, a mechanics bound that says each slot read back is
//! the pixel it was given (landing 0 is the host's own record of the start, so it says nothing of the device); the row records a time after the
//! start. The horizon itself and the cross-check's verdicts are measurements: printed, never asserted.
//!
//! Control: each pixel's f32 run compared with the next pixel's f64 one.

use std::path::Path;

use engine::inspector::gpu_trace::FAITHFUL;
use validation::f32_horizon::{
    compare, compare_against, key, report, starts, Backend, Measured, Record, CHECK_SEED,
    MEASURE_SEED, PIXELS, T,
};
use validation::negative_control;

fn check(shift: usize, t: f64) {
    let backend = Backend::device().unwrap_or_else(|e| panic!("{e}"));
    assert!(backend.rounds.on_gpu());
    let sim = key(t);
    let pixels = starts(MEASURE_SEED, PIXELS).expect("the pixels");
    let mut doubles = pixels.clone();
    doubles.rotate_left(shift);
    let compared = compare_against(&*backend.rounds, &sim, &pixels, &doubles)
        .unwrap_or_else(|e| panic!("{e}"));
    let mut marched = 0;
    for c in compared.iter().filter(|c| !c.refused) {
        let Some(&(_, chord)) = c.pair.chords.iter().find(|x| x.0 == 1) else {
            continue;
        };
        marched += 1;
        assert!(
            chord <= FAITHFUL,
            "{:?}: {chord:.3e} apart at the first landing marched: not one pixel",
            c.start.uv
        );
    }
    assert!(marched * 2 > compared.len(), "{marched} pairs marched");
    let measured = Measured::of(backend.adapter.clone(), MEASURE_SEED, &sim, &compared);
    assert!(measured.charts.iter().all(|c| c.pairs > 0) && measured.horizon() > 0.0);
    let record = Record::read(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."))
        .unwrap_or_else(|e| panic!("{e}"));
    let horizon = record.horizon(&backend.name, &sim);
    println!(
        "{}",
        Record::default().with(&backend.name, measured).render()
    );

    let sim = key(horizon.unwrap_or(10.0) + 1.0);
    let held = starts(CHECK_SEED, PIXELS.map(|n| n / 8)).expect("the held-out pixels");
    let compared = compare(&*backend.rounds, &sim, &held).unwrap_or_else(|e| panic!("{e}"));
    println!(
        "{}: the recorded t_max(f32) is {horizon:?}\n{}",
        backend.name,
        report(horizon, sim.horizon.delta_sync, &compared).0
    );
}

#[test]
fn f32_horizon_gpu_measures() {
    check(0, T);
}

negative_control!(
    f32_horizon_gpu_measures,
    "each pixel compared with the next",
    expected = "not one pixel",
    check(1, 1.0)
);
