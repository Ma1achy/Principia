//! The Run window's frame budget reaching the paced march, and the quad lines' label of a leaf of the adaptive tree.

use std::time::Duration;

use engine::quadtree::adaptive::Decision;
use engine::quadtree::planner::QuadSource;
use engine::quadtree::state::QuadState;
use engine::quadtree::QuadAddress;

use super::support::rejects_with;
use crate::explore::quad_overlay::leaf_label;
use crate::real::paced::{field_budget, frame_budget_of_ms, Paced, FRAME_BUDGET};
use crate::side::{LeafOf, OverlayQuad, QuadStatus};

/// The paced march's budget after the Run window sets the frame's `frame`, read as `budget` reads it.
fn check_frame_budget(budget: fn(Option<Duration>) -> Duration) {
    let ms = |m: f64| Duration::from_secs_f64(m / 1e3);
    // High's 16.7 ms frame less the page's 6.7 ms is the 10 ms the march spent before the window set it.
    let high = budget(Some(ms(16.7)));
    assert!(
        (high.as_secs_f64() - 0.010).abs() < 1e-9,
        "the field's share of a 16.7 ms frame is {high:?}, not 10 ms"
    );
    assert_eq!(
        budget(None),
        FRAME_BUDGET,
        "best effort is not the march's own budget"
    );
    assert_eq!(
        budget(Some(ms(5.0))),
        Duration::from_millis(1),
        "a frame shorter than the page's time leaves the field under a millisecond"
    );
}

/// Pass criteria, written before the run: High's 16.7 ms frame gives the paced march 10 ms, best effort its own 10 ms,
/// and a 5 ms frame (under the page's 6.7 ms) 1 ms; the paced source keeps what the Run window sets. Control: the whole
/// frame taken as the field's.
#[test]
fn the_run_windows_frame_budget_paces_the_march() {
    check_frame_budget(field_budget);
    let mut paced = Paced::new();
    paced.set_frame_budget(Some(Duration::from_secs_f64(0.0167)));
    assert_eq!(
        paced.budget(),
        field_budget(Some(Duration::from_secs_f64(0.0167)))
    );
    rejects_with(
        "the whole frame taken as the field's",
        "the field's share of a 16.7 ms frame",
        || check_frame_budget(|f| f.unwrap_or(FRAME_BUDGET)),
    );
}

fn check_typed_budget(of_ms: fn(Option<f64>) -> Option<Duration>) {
    for typed in [1e23, 1e30, f64::MAX] {
        let got = std::panic::catch_unwind(|| of_ms(Some(typed)));
        assert!(got.is_ok(), "a typed budget of {typed} ms panics");
        assert_eq!(
            got.unwrap(),
            None,
            "a typed budget of {typed} ms is not best effort"
        );
    }
    assert_eq!(of_ms(Some(16.7)), Some(Duration::from_secs_f64(0.0167)));
    assert_eq!(of_ms(None), None);
}

/// Pass criteria, written before the run: a frame budget past what a duration holds (1e23 ms, 1e30 ms, the largest
/// float) is best effort and doesn't panic; 16.7 ms is 16.7 ms. Control: the unclamped conversion.
#[test]
fn a_huge_typed_frame_budget_is_best_effort() {
    check_typed_budget(frame_budget_of_ms);
    rejects_with("the unclamped conversion", "panics", || {
        check_typed_budget(|ms| ms.map(|ms| Duration::from_secs_f64(ms.max(0.0) / 1e3)))
    });
}

fn quad(leaf: Option<LeafOf>) -> OverlayQuad {
    OverlayQuad {
        rect: [0.0, 0.0, 1.0, 1.0],
        address: QuadAddress {
            level: 2,
            i: 1,
            j: 3,
        },
        state: QuadStatus::Computed,
        quad_state: QuadState::Held,
        stale_from: None,
        leaf,
    }
}

fn check_leaf_label(label: fn(&OverlayQuad) -> Option<String>) {
    let leaf = |depth, decision| {
        quad(Some(LeafOf {
            from: QuadAddress {
                level: 2,
                i: 1,
                j: 3,
            },
            depth,
            decision,
        }))
    };
    assert_eq!(label(&leaf(2, Decision::Keep)).as_deref(), Some("+2 keep"));
    assert_eq!(
        label(&leaf(3, Decision::ScreenFloor)).as_deref(),
        Some("+3 screen floor"),
        "a leaf's label is not its depth and decision"
    );
    assert_eq!(
        label(&quad(None)),
        None,
        "a cell that is no leaf is labelled"
    );
}

/// Pass criteria, written before the run: a leaf two levels below the cover kept reads `+2 keep`, three below at the
/// floor `+3 screen floor`, and a cell that is no leaf has no label. Control: the quad's level in the depth's place.
#[test]
fn a_leaf_is_labelled_with_its_depth_and_decision() {
    check_leaf_label(leaf_label);
    rejects_with(
        "the quad's level as the depth",
        "a leaf's label is not its depth and decision",
        || {
            check_leaf_label(|q| {
                q.leaf
                    .map(|l| format!("+{} {}", q.address.level, l.decision.name()))
            })
        },
    );
}
