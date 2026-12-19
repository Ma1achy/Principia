//! The Run window's frame budget reaching the paced march, and the quad lines' label of a leaf of the adaptive tree and
//! readout of its stops, of the live tree's counts and of the persistent frontier.

use std::time::Duration;

use engine::quadtree::adaptive::live::Counts;
use engine::quadtree::adaptive::{Decision, Stop};
use engine::quadtree::planner::QuadSource;
use engine::quadtree::state::QuadState;
use engine::quadtree::QuadAddress;

use super::support::rejects_with;
use crate::explore::quad_overlay::{frontier_line, leaf_label, live_line, stops_line};
use crate::real::paced::{field_budget, frame_budget_of_ms, Paced, FRAME_BUDGET};
use crate::side::{FrontierReadout, LeafOf, OverlayQuad, QuadStatus};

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
            merged: false,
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

/// Four Floor leaves at level 2 and twelve Keep leaves at the cap, six: the floors foreclose every quad the stops do.
fn stops() -> Vec<Stop> {
    vec![
        Stop {
            decision: Decision::Floor,
            leaves: 4,
            foreclosed: 1360.0,
            area: 4.0 / 16.0,
        },
        Stop {
            decision: Decision::Keep,
            leaves: 12,
            foreclosed: 0.0,
            area: 12.0 / 4096.0,
        },
    ]
}

fn check_stops_line(line: fn(&[Stop]) -> Option<String>) {
    let text = line(&stops()).expect("a line for two stops");
    assert!(
        text.contains("floor 100% (4 leaves, 25%)"),
        "the readout does not weigh the floors by what they foreclose: {text}"
    );
    assert!(text.contains("keep 0% (12 leaves, 75%)"), "{text}");
    assert_eq!(line(&[]), None, "a readout with no stop");
}

/// Pass criteria, written before the run: four Floor leaves at level 2 of sixteen read 100% of the foreclosed weight
/// and 25% of the leaves, twelve Keep leaves at the cap 0% and 75%, and no stop no line. Control: the leaf count in the
/// weight's place.
#[test]
fn the_quad_lines_read_the_stops_by_what_each_forecloses() {
    check_stops_line(stops_line);
    rejects_with(
        "the leaf count as the weight",
        "the readout does not weigh the floors by what they foreclose",
        || {
            check_stops_line(|stops| {
                let weighed: Vec<Stop> = stops
                    .iter()
                    .map(|s| Stop {
                        foreclosed: s.leaves as f64,
                        ..*s
                    })
                    .collect();
                stops_line(&weighed)
            })
        },
    );
}

fn check_merged_label(label: fn(&OverlayQuad) -> Option<String>) {
    let leaf = |merged| {
        quad(Some(LeafOf {
            from: QuadAddress {
                level: 2,
                i: 1,
                j: 3,
            },
            depth: 1,
            decision: Decision::Floor,
            merged,
        }))
    };
    assert_eq!(
        label(&leaf(true)).as_deref(),
        Some("+1 floor · merged"),
        "a leaf a merge re-formed does not say so"
    );
    assert_eq!(label(&leaf(false)).as_deref(), Some("+1 floor"));
}

/// Pass criteria, written before the run: a Floor leaf one level below the cover that a merge re-formed reads
/// `+1 floor · merged`, one that no merge touched `+1 floor`. Control: the label that ignores the merge.
#[test]
fn a_leaf_a_merge_re_formed_is_labelled_merged() {
    check_merged_label(leaf_label);
    rejects_with(
        "the label without the merge",
        "a leaf a merge re-formed does not say so",
        || {
            check_merged_label(|q| {
                q.leaf
                    .map(|l| format!("+{} {}", l.depth, l.decision.name()))
            })
        },
    );
}

fn check_live_line(line: fn(&Counts) -> String) {
    let counts = Counts {
        resident: 37,
        computed: 181,
        merged: 144,
    };
    assert_eq!(
        line(&counts),
        "live tree: 37 resident · 181 computed · 144 merged",
        "the readout does not tell resident from computed"
    );
}

/// Pass criteria, written before the run: the live tree's readout gives resident, computed and merged apart, prin-rs's
/// pulse at its end (37 resident, 181 computed, 144 merged) reading `live tree: 37 resident · 181 computed · 144
/// merged`. Control: computed in resident's place.
#[test]
fn the_readout_gives_resident_apart_from_computed() {
    check_live_line(live_line);
    rejects_with(
        "computed read as resident",
        "the readout does not tell resident from computed",
        || {
            check_live_line(|c| {
                format!(
                    "live tree: {} resident · {} computed · {} merged",
                    c.computed, c.computed, c.merged
                )
            })
        },
    );
}

fn check_frontier_line(line: fn(&FrontierReadout) -> String) {
    let agreed = FrontierReadout {
        entries: 41,
        margin: 12,
        audits: 9,
        disagreements: 0,
        last: Some(true),
    };
    assert_eq!(
        line(&agreed),
        "frontier: 41 quads · 12 in the margin · rebuild agrees, 9 of 9 passes",
        "the readout does not give the frontier's margin apart from its size"
    );
    let stale = FrontierReadout {
        disagreements: 1,
        last: Some(true),
        ..agreed
    };
    assert_eq!(
        line(&stale),
        "frontier: 41 quads · 12 in the margin · rebuild DISAGREES on 1 of 9 passes",
        "a disagreement no longer the last is not read"
    );
    assert_eq!(
        line(&FrontierReadout::default()),
        "frontier: 0 quads · 0 in the margin · rebuild not run yet",
        "a check that did not run reads as a pass"
    );
}

/// Pass criteria, written before the run: the frontier's readout gives its quads, its margin and the check against
/// its rebuild: `frontier: 41 quads · 12 in the margin · rebuild agrees, 9 of 9 passes`; one disagreement in nine,
/// though the last check agreed, reads `rebuild DISAGREES on 1 of 9 passes`; before any check, `rebuild not run yet`.
/// Control: the agreement read from the last check alone.
#[test]
fn the_readout_gives_the_frontier_and_its_check() {
    check_frontier_line(frontier_line);
    rejects_with(
        "the agreement read from the last check alone",
        "a disagreement no longer the last is not read",
        || {
            check_frontier_line(|f| {
                let check = match f.last {
                    None => "rebuild not run yet".to_string(),
                    Some(true) => format!("rebuild agrees, {} of {} passes", f.audits, f.audits),
                    Some(false) => format!(
                        "rebuild DISAGREES on {} of {} passes",
                        f.disagreements, f.audits
                    ),
                };
                format!(
                    "frontier: {} quads · {} in the margin · {check}",
                    f.entries, f.margin
                )
            })
        },
    );
}

/// A tree of `seen` leaves the picture draws and `unseen` off-screen pending leaves, each its own level-4 quad.
fn tree_of(seen: i32, unseen: i32) -> engine::quadtree::adaptive::Tree {
    let leaf = |i: i32, seen: bool| {
        let a = QuadAddress { level: 4, i, j: 0 };
        engine::quadtree::adaptive::Leaf {
            cell: a,
            from: a,
            decision: if seen {
                Decision::Keep
            } else {
                Decision::Pending
            },
            complexity: 0.0,
            seen,
        }
    };
    engine::quadtree::adaptive::Tree {
        leaves: (0..seen)
            .map(|i| leaf(i, true))
            .chain((seen..seen + unseen).map(|i| leaf(i, false)))
            .collect(),
        ..Default::default()
    }
}

/// Pass criterion, written before the run: with 6 drawn quads and 6 off-screen ones, a cap of 8 asks for the 6 drawn
/// and 2 off screen, and a cap of 4 still asks for all 6 drawn and none off screen.
fn check_asked(asked: fn(&engine::quadtree::adaptive::Tree, usize) -> Vec<QuadAddress>) {
    let t = tree_of(6, 6);
    let drawn = t.drawn();
    for (cap, beyond) in [(8, 2), (4, 0)] {
        let got = asked(&t, cap);
        assert!(
            drawn.iter().all(|a| got.contains(a)),
            "an off-screen ask evicted the picture's quad at cap {cap}: {got:?}"
        );
        assert_eq!(got.len(), drawn.len() + beyond);
    }
}

#[test]
fn off_screen_asks_never_evict_the_picture_s_quads() {
    check_asked(crate::side::asked);
    rejects_with(
        "the off-screen quads first",
        "evicted the picture's quad",
        || {
            check_asked(|t, cap| {
                let mut v = t.beyond();
                v.extend(t.drawn());
                v.truncate(cap.max(1));
                v
            })
        },
    );
}

/// Pass criterion, written before the run: a tree whose drawn leaves have all stopped and whose only pending leaves are
/// off screen and unasked is converged: the side has nothing left to refine.
fn check_unasked_idle(converged: fn(&engine::quadtree::adaptive::Tree) -> bool) {
    let t = tree_of(4, 3);
    assert!(converged(&t), "unasked off-screen quads kept the side busy");
}

#[test]
fn unasked_off_screen_quads_never_keep_the_side_busy() {
    check_unasked_idle(engine::quadtree::adaptive::Tree::converged);
    rejects_with("every pending leaf counted", "kept the side busy", || {
        check_unasked_idle(|t| t.leaves.iter().all(|l| l.decision != Decision::Pending))
    });
}
