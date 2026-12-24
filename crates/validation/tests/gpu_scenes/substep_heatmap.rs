//! The live effort heatmap over a real march (`validation::check_scene`, `substep-heatmap`): the capture's view at three
//! landings. Held, each criterion written before its run:
//!
//! - the hot samples (at least twice the picture's median steps) at each landing are not those of the landing before: at
//!   most half are shared, and their mean distance from the middle row falls, since the encounters pass inward from the
//!   top and the bottom edge alike (the picture is its own mirror image, so a mean row would stand still);
//! - they are close encounters: at the last landing one sample at least, once hot, has a largest energy error at least 100
//!   times the error it is left with, eight landings on;
//! - the fragment draws the march's counts: every hot sample is brighter than every sample at the median.

use validation::check_scene::{heatmap, marched, HEATMAP_LANDINGS, HEATMAP_SIZE, NAMES};
use validation::gpu::GpuHarness;
use validation::negative_control;

/// The samples that took at least twice the median's steps, of `steps`; and the median.
fn hot(steps: &[u32]) -> (Vec<usize>, u32) {
    let mut sorted = steps.to_vec();
    sorted.sort_unstable();
    let median = sorted[sorted.len() / 2];
    let hot = (0..steps.len())
        .filter(|&i| steps[i] >= 2 * median)
        .collect();
    (hot, median)
}

fn check_moves(landings: [u32; 3]) {
    let gpu = GpuHarness::new().unwrap_or_else(|e| panic!("{e}"));
    let mut before: Option<(Vec<usize>, f64)> = None;
    for k in landings {
        let stored = marched(k).unwrap_or_else(|e| panic!("{e}"));
        let steps = stored.steps.clone().expect("the march counts its steps");
        let (now, median) = hot(&steps);
        assert!(!now.is_empty(), "landing {k} has no hot sample");
        let middle = (HEATMAP_SIZE - 1) as f64 / 2.0;
        let off = |&i: &usize| ((i / HEATMAP_SIZE) as f64 - middle).abs();
        let row = now.iter().map(off).sum::<f64>() / now.len() as f64;
        if let Some((was, was_row)) = &before {
            let shared = now.iter().filter(|i| was.contains(i)).count();
            assert!(
                2 * shared <= now.len() && row < *was_row,
                "landing {k}: the hot spot stands still, {shared} of {} samples shared, {row:.2} rows off the middle after \
                 {was_row:.2}",
                now.len()
            );
        }
        let scene = heatmap(NAMES[2], &stored).unwrap_or_else(|e| panic!("{e}"));
        let image = scene
            .render(gpu.device(), gpu.queue())
            .unwrap_or_else(|e| panic!("{e}"));
        let lightness = |i: usize| {
            let (x, y) = scene.pixels(i as u32)[0];
            let p = image[(y * scene.size().0 + x) as usize];
            0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2]
        };
        let dimmest = now.iter().map(|&i| lightness(i)).fold(f32::MAX, f32::min);
        for i in (0..steps.len()).filter(|&i| steps[i] <= median) {
            assert!(
                lightness(i) < dimmest,
                "landing {k}: sample {i}, {} steps, is as bright as a hot one",
                steps[i]
            );
        }
        before = Some((now, row));
    }
    let (last, _) = before.expect("three landings");
    let later = marched(landings[2] + 8).unwrap_or_else(|e| panic!("{e}"));
    let recovered = last.iter().any(|&i| {
        let s = later.sample(i % HEATMAP_SIZE, i / HEATMAP_SIZE);
        s.dE_max > 0.0 && s.dE_max >= 100.0 * s.energy_drift.abs()
    });
    assert!(recovered, "no hot sample is a recovered close encounter");
}

#[test]
fn substep_heatmap_moves_over_playback() {
    check_moves(HEATMAP_LANDINGS);
}

negative_control!(
    substep_heatmap_moves_over_playback,
    "one landing shown three times, as a picture the playhead does not reach is",
    expected = "the hot spot stands still",
    check_moves([HEATMAP_LANDINGS[0]; 3])
);
