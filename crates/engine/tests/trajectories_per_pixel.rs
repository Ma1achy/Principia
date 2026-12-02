//! Trajectories per render pixel (`engine::variants::trajectories_per_pixel`, `engine::flat_grid::plan`).
//!
//! **The criteria, fixed before the first run.** For E in 0, 1, 3, 7, 15 and the shadow off or on, the trajectories a
//! pixel integrates are `E + 1` off and `2(E + 1)` on, and the frame's dispatched samples agree: the survey steps the
//! plan holds, each over `samples` records, with one shadow per marched sample where the variant carries one, count
//! `samples · (E + 1)` samples and `samples · (E + 1) · (1 + [shadow])` trajectories.
//!
//! **Controls.** A count that ignores the shadow; a count that ignores E.

use engine::flat_grid::{plan, Step};
use engine::variants::{trajectories_per_pixel as count_of, SurveyOccupant, SurveyVariant};
use validation::negative_control;

const SAMPLES: u32 = 64;

fn dispatched(steps: &[Step], variant: SurveyVariant) -> u32 {
    let surveys = steps
        .iter()
        .filter(|s| matches!(s, Step::Survey { .. }))
        .count() as u32;
    surveys * SAMPLES * if variant.ftle { 2 } else { 1 }
}

fn check(count: impl Fn(u32, bool) -> u32) {
    let off = SurveyVariant::new(SurveyOccupant::Rk4, false).expect("compiled");
    let on = SurveyVariant::new(SurveyOccupant::Rk4, true).expect("compiled");
    for e in [0, 1, 3, 7, 15] {
        assert_eq!(count(e, false), e + 1, "E = {e}, shadow off");
        assert_eq!(count(e, true), 2 * (e + 1), "E = {e}, shadow on");
        assert_eq!(
            dispatched(&plan(1, e), off),
            count(e, false) * SAMPLES,
            "E = {e}: dispatched, off"
        );
        assert_eq!(
            dispatched(&plan(1, e), on),
            count(e, true) * SAMPLES,
            "E = {e}: dispatched, on"
        );
    }
}

#[test]
fn trajectories_per_pixel() {
    check(count_of);
}

negative_control!(
    trajectories_per_pixel,
    "a count that ignores the shadow",
    expected = "shadow on",
    check(|e, _| e + 1)
);

negative_control!(
    trajectories_per_pixel_e,
    "a count that ignores E",
    expected = "E = 1, shadow off",
    check(|_, ftle| if ftle { 2 } else { 1 })
);
