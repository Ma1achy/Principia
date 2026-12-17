//! The adaptive tree on hand-built resolves. Each criterion is written before its run; each property's control is the
//! obvious-but-wrong rule, and fails.

use kernel::payload::STATE_BOUNDED;

use super::*;
use crate::quadtree::resolve::{of_reads, CopyIn};

const TAU: f64 = 1e-2;
const N: usize = 8;

/// A bounded copy at `n`, of event class `class`.
fn copy(n: [f32; 3], class: u32) -> CopyIn {
    CopyIn {
        n,
        class,
        state: STATE_BOUNDED,
        unusable_from: None,
        branch: None,
        energy: [-1.0, -1.0],
    }
}

/// The resolve of a quad of `n × n` footprints of `e1` copies each, footprint `(x, y)`'s copies `f(x, y)`.
fn resolve_of(n: usize, e1: usize, f: &dyn Fn(usize, usize) -> Vec<CopyIn>) -> QuadResolve {
    let mut reads = Vec::with_capacity(n * n * e1);
    for y in 0..n {
        for x in 0..n {
            let c = f(x, y);
            assert_eq!(c.len(), e1);
            reads.extend(c);
        }
    }
    of_reads(&reads, n, e1, 0, 0, TAU)
}

/// Four identical copies at every footprint: a resolved quad.
fn calm(n: usize) -> QuadResolve {
    resolve_of(n, 4, &|_, _| vec![copy([0.0, 0.0, 1.0], 0); 4])
}

/// Four copies of which one is in another class at footprint `at`, identical elsewhere.
fn one_unresolved(n: usize, at: (usize, usize)) -> QuadResolve {
    resolve_of(n, 4, &|x, y| {
        let mut c = vec![copy([0.0, 0.0, 1.0], 0); 4];
        if (x, y) == at {
            c[3] = copy([0.0, 0.0, 1.0], 1);
        }
        c
    })
}

/// A camera on the root square, `px` physical pixels across.
fn on_root(px: f64) -> Camera {
    Camera {
        view: [0.0, 0.0, 1.0, 1.0],
        root_px: px,
    }
}

fn policy(floor: Floor) -> Policy {
    Policy {
        grain: N,
        max_rel_depth: 30,
        floor,
        budget_level: None,
    }
}

// ---- The screen floor: a veto under prin-rs's order, a trigger otherwise. ------------------------------------------

fn check_keep_above_floor(floor: Floor) {
    let r = calm(N);
    // 1024 px across at N = 8: texels of 128 px, far above the floor.
    let t = tree(
        &[QuadAddress::root()],
        N,
        &|_| Held::Resolved(&r),
        &on_root(1024.0),
        &policy(floor),
    );
    assert_eq!(
        t.leaves.len(),
        1,
        "a resolved quad above the floor was not kept: {:?}",
        t.stops()
    );
    assert_eq!(t.leaves[0].decision, Decision::Keep);
}

#[test]
fn under_the_veto_a_resolved_quad_is_kept_above_the_floor() {
    check_keep_above_floor(Floor::Veto);
}

validation::negative_control!(
    under_the_veto_a_resolved_quad_is_kept_above_the_floor,
    "the floor as a trigger",
    expected = "a resolved quad above the floor was not kept",
    check_keep_above_floor(Floor::Trigger)
);

fn check_converged_at_floor(floor: Floor) {
    let r = calm(N);
    let camera = on_root(512.0);
    let t = tree(
        &[QuadAddress::root()],
        N,
        &|_| Held::Resolved(&r),
        &camera,
        &policy(floor),
    );
    assert!(t.converged());
    for l in &t.leaves {
        let px = camera.texel_px(l.from.level, N);
        assert!(px <= 1.0, "a texel larger than a pixel: {px} px at {l:?}");
        assert_eq!(l.decision, Decision::ScreenFloor);
    }
    // 512 px over 8 texels is 64 px a texel at the root: six levels down to one pixel, every one of 4⁶ cells a leaf.
    assert_eq!(t.leaves.len(), 1 << 12);
}

#[test]
fn under_the_trigger_the_converged_tree_has_every_texel_at_most_a_pixel() {
    check_converged_at_floor(Floor::Trigger);
}

validation::negative_control!(
    under_the_trigger_the_converged_tree_has_every_texel_at_most_a_pixel,
    "the camera rule off: the veto keeps resolved quads above the floor",
    expected = "a texel larger than a pixel",
    check_converged_at_floor(Floor::Veto)
);

// ---- No copies: the camera decides. --------------------------------------------------------------------------------

fn check_no_copies(as_resolved: bool) {
    // E = 0: one copy a footprint, which never reads unresolved.
    let one = resolve_of(N, 1, &|_, _| vec![copy([0.0, 0.0, 1.0], 0)]);
    let camera = on_root(256.0);
    let held = |_| {
        if as_resolved {
            Held::Resolved(&one)
        } else {
            Held::Unresolvable
        }
    };
    let t = tree(
        &[QuadAddress::root()],
        N,
        &held,
        &camera,
        &policy(Floor::Veto),
    );
    for l in &t.leaves {
        assert!(
            camera.texel_px(l.from.level, N) <= 1.0,
            "with no copies the view stopped above the floor: {l:?}"
        );
    }
}

#[test]
fn with_no_copies_to_resolve_the_camera_decides_depth() {
    check_no_copies(false);
}

validation::negative_control!(
    with_no_copies_to_resolve_the_camera_decides_depth,
    "a quad of one copy resolved as if its spreads were read",
    expected = "with no copies the view stopped above the floor",
    check_no_copies(true)
);

// ---- Undetermined and Seam. ----------------------------------------------------------------------------------------

fn check_exhausted(decide: &dyn Fn(&Counts) -> Decision) {
    // Every unresolved footprint has a copy whose budget ran out before landing 0.
    let r = resolve_of(N, 4, &|x, _| {
        let mut c = vec![copy([0.0, 0.0, 1.0], 0); 4];
        if x == 0 {
            c[1].unusable_from = Some(0);
        }
        c
    });
    assert!(r.counts.exhausted > 0 && r.counts.unresolved == r.counts.exhausted);
    assert_eq!(
        decide(&r.counts),
        Decision::Undetermined,
        "an exhausted quad was not Undetermined"
    );
}

fn veto_decide(c: &Counts) -> Decision {
    decide(c, 0, N, &on_root(1024.0), &policy(Floor::Veto))
}

#[test]
fn a_budget_exhausted_quad_is_undetermined_not_split() {
    check_exhausted(&veto_decide);
}

validation::negative_control!(
    a_budget_exhausted_quad_is_undetermined_not_split,
    "exhaustion ignored: the quad splits on its undetermined footprints",
    expected = "an exhausted quad was not Undetermined",
    check_exhausted(&|c| veto_decide(&Counts { exhausted: 0, ..*c }))
);

fn trigger_decide(c: &Counts) -> Decision {
    decide(c, 0, N, &on_root(1024.0), &policy(Floor::Trigger))
}

/// The tree on a root and children held resolved with every block's unresolved footprints exhausted, under `floor`.
fn check_exhausted_tree_at_floor(floor: Floor) {
    let r = resolve_of(N, 4, &|_, _| {
        let mut c = vec![copy([0.0, 0.0, 1.0], 0); 4];
        c[1].unusable_from = Some(0);
        c
    });
    assert!(r.counts.exhausted > 0 && r.counts.unresolved == r.counts.exhausted);
    let camera = on_root(256.0);
    let t = tree(
        &[QuadAddress::root()],
        N,
        &|_| Held::Resolved(&r),
        &camera,
        &policy(floor),
    );
    assert!(!t.leaves.is_empty(), "the tree has no leaves");
    for l in &t.leaves {
        let px = camera.texel_px(l.from.level, N);
        assert!(
            px <= 1.0,
            "an exhausted quad stopped above the floor: {px} px at {l:?}"
        );
    }
}

/// Pass criterion, written before the run: under the trigger, a view whose every footprint is exhausted converges with
/// every leaf's texel at most a pixel, as one whose copies are still to come does. Control: Undetermined read above the
/// floor, the veto's order.
#[test]
fn under_the_trigger_an_exhausted_quad_in_view_reaches_the_floor() {
    check_exhausted_tree_at_floor(Floor::Trigger);
}

validation::negative_control!(
    under_the_trigger_an_exhausted_quad_in_view_reaches_the_floor,
    "Undetermined read above the floor",
    expected = "an exhausted quad stopped above the floor",
    check_exhausted_tree_at_floor(Floor::Veto)
);

/// A block with exhausted footprints and one whose copies disagree in class: its structure splits it.
fn check_mixed(decide: &dyn Fn(&Counts) -> Decision) {
    let r = resolve_of(N, 4, &|x, y| {
        let mut c = vec![copy([0.0, 0.0, 1.0], 0); 4];
        if x == 0 {
            c[1].unusable_from = Some(0);
        }
        if (x, y) == (5, 5) {
            c[3] = copy([0.0, 0.0, 1.0], 1);
        }
        c
    });
    assert!(r.counts.exhausted > 0 && r.counts.unresolved > r.counts.exhausted);
    assert_eq!(
        decide(&r.counts),
        Decision::Split,
        "a block with structure past its exhausted footprints did not split"
    );
}

#[test]
fn a_block_with_exhausted_and_spread_unresolved_footprints_splits() {
    check_mixed(&veto_decide);
    check_mixed(&trigger_decide);
}

validation::negative_control!(
    a_block_with_exhausted_and_spread_unresolved_footprints_splits,
    "every unresolved footprint read as exhausted",
    expected = "a block with structure past its exhausted footprints did not split",
    check_mixed(&|c| veto_decide(&Counts {
        exhausted: c.unresolved,
        ..*c
    }))
);

fn check_seam(decide: &dyn Fn(&Counts) -> Decision) {
    // Copies on two branches at every footprint of one column: a seam, no split from its spreads.
    let r = resolve_of(N, 4, &|x, _| {
        let mut c = vec![copy([0.0, 0.0, 1.0], 0); 4];
        if x == 3 {
            for (k, c) in c.iter_mut().enumerate() {
                c.branch = Some(u32::from(k >= 2));
            }
            c[2] = CopyIn {
                n: [0.0, 0.0, -1.0],
                ..c[2]
            };
        }
        c
    });
    assert!(r.counts.seam > 0 && r.counts.unresolved == 0);
    assert_eq!(
        decide(&r.counts),
        Decision::Seam,
        "a seam quad was not Seam"
    );
}

#[test]
fn a_resolved_quad_with_a_seam_is_seam() {
    check_seam(&veto_decide);
}

validation::negative_control!(
    a_resolved_quad_with_a_seam_is_seam,
    "the seam count ignored",
    expected = "a seam quad was not Seam",
    check_seam(&|c| veto_decide(&Counts { seam: 0, ..*c }))
);

// ---- The decision grain. -------------------------------------------------------------------------------------------

fn check_grain(grain: usize) {
    // N = 16, one unresolved footprint in the bottom-left quadrant.
    let n = 16;
    let r = one_unresolved(n, (2, 3));
    let held = |a: QuadAddress| {
        if a == QuadAddress::root() {
            Held::Resolved(&r)
        } else {
            Held::Not
        }
    };
    let p = Policy {
        grain,
        ..policy(Floor::Veto)
    };
    let t = tree(&[QuadAddress::root()], n, &held, &on_root(4096.0), &p);
    let pending = t.pending();
    assert_eq!(
        pending.len(),
        1,
        "the grain split a quadrant with no structure: {pending:?}"
    );
    assert_eq!(pending[0].0, QuadAddress::root().children().unwrap()[0]);
    // The other three quadrants are leaves drawn from the root, kept.
    let kept: Vec<&Leaf> = t
        .leaves
        .iter()
        .filter(|l| l.from == QuadAddress::root())
        .collect();
    assert_eq!(kept.len(), 3);
    assert!(kept.iter().all(|l| l.decision == Decision::Keep));
}

#[test]
fn blocks_split_only_the_quadrant_with_structure() {
    check_grain(4);
}

validation::negative_control!(
    blocks_split_only_the_quadrant_with_structure,
    "the whole quad as the decision grain",
    expected = "the grain split a quadrant with no structure",
    check_grain(16)
);

#[test]
fn a_grain_that_does_not_divide_n_is_the_whole_quad() {
    check_effective_grain(effective_grain);
}

fn check_effective_grain(grain: fn(usize, usize) -> usize) {
    assert_eq!(grain(8, 64), 8);
    assert_eq!(grain(64, 64), 64);
    assert_eq!(grain(3, 64), 64, "a grain that does not divide N is used");
    assert_eq!(grain(0, 64), 64, "a grain that does not divide N is used");
    assert_eq!(grain(128, 64), 64, "a grain that does not divide N is used");
    assert_eq!(grain(8, 24), 24, "an odd number of blocks a side is used");
    assert_eq!(grain(8, 16), 8);
}

validation::negative_control!(
    a_grain_that_does_not_divide_n_is_the_whole_quad,
    "the grain taken as given",
    expected = "a grain that does not divide N is used",
    check_effective_grain(|g, _| g)
);

validation::negative_control!(
    an_odd_number_of_blocks_a_side_is_the_whole_quad,
    "an odd block count taken",
    expected = "an odd number of blocks a side is used",
    check_effective_grain(|g, n| if g >= 1 && g <= n && n.is_multiple_of(g) {
        g
    } else {
        n
    })
);

// ---- The caps and the view. ----------------------------------------------------------------------------------------

fn check_max_rel_depth(max_rel_depth: u32) {
    let r = calm(N);
    let p = Policy {
        max_rel_depth,
        ..policy(Floor::Trigger)
    };
    let t = tree(
        &[QuadAddress::root()],
        N,
        &|_| Held::Resolved(&r),
        &on_root(1e6),
        &p,
    );
    assert!(
        t.leaves.iter().all(|l| l.from.level <= 2),
        "a leaf past MAX_REL_DEPTH: {:?}",
        t.finest()
    );
    assert!(t.leaves.iter().all(|l| l.decision == Decision::MaxRelDepth));
}

#[test]
fn max_rel_depth_caps_the_tree_past_the_camera_s_level() {
    check_max_rel_depth(2);
}

validation::negative_control!(
    max_rel_depth_caps_the_tree_past_the_camera_s_level,
    "the cap one level deeper",
    expected = "a leaf past MAX_REL_DEPTH",
    check_max_rel_depth(3)
);

fn check_view(view: [f64; 4]) {
    let r = calm(N);
    let camera = Camera {
        view,
        root_px: 64.0,
    };
    let t = tree(
        &[QuadAddress::root()],
        N,
        &|_| Held::Resolved(&r),
        &camera,
        &policy(Floor::Trigger),
    );
    // The view is the left half of the root: no leaf right of u = ½.
    assert!(
        t.leaves.iter().all(|l| l.cell.rect()[0] < 0.5),
        "a leaf the view does not see"
    );
}

#[test]
fn a_child_the_view_does_not_see_is_not_descended_into() {
    check_view([0.0, 0.0, 0.5, 1.0]);
}

validation::negative_control!(
    a_child_the_view_does_not_see_is_not_descended_into,
    "the camera's view not consulted",
    expected = "a leaf the view does not see",
    check_view([0.0, 0.0, 1.0, 1.0])
);

#[test]
fn the_camera_s_level_is_the_finest_whose_cell_holds_the_view() {
    check_camera_levels(1.0);
}

/// The camera's level for square views of each side, the view a rectangle `aspect` as tall as it is wide (the larger
/// side is the one that must fit a cell).
fn check_camera_levels(aspect: f64) {
    let level = |side: f64| {
        Camera {
            view: [0.0, 0.0, side, side * aspect],
            root_px: 1.0,
        }
        .level()
    };
    for (side, want) in [
        (1.0, 0),
        (0.5, 1),
        (0.3, 1),
        (0.25, 2),
        (2.0, -1),
        (3.0, -2),
    ] {
        assert_eq!(
            level(side),
            want,
            "the camera's level for a view {side} across"
        );
    }
}

validation::negative_control!(
    the_camera_s_level_is_the_finest_whose_cell_holds_the_view,
    "a view twice as tall as it is wide read by its width",
    expected = "the camera's level for a view",
    check_camera_levels(2.0)
);

// ---- The order: complexity. ----------------------------------------------------------------------------------------

fn check_complexity(complexity: fn(&Leaf) -> f64) {
    // Three unresolved footprints in the top-right quadrant, one in the bottom-left.
    let n = 16;
    let r = resolve_of(n, 4, &|x, y| {
        let mut c = vec![copy([0.0, 0.0, 1.0], 0); 4];
        if [(1, 1), (12, 12), (13, 12), (12, 13)].contains(&(x, y)) {
            c[3] = copy([0.0, 0.0, 1.0], 1);
        }
        c
    });
    let held = |a: QuadAddress| {
        if a == QuadAddress::root() {
            Held::Resolved(&r)
        } else {
            Held::Not
        }
    };
    let p = Policy {
        grain: 8,
        ..policy(Floor::Veto)
    };
    let t = tree(&[QuadAddress::root()], n, &held, &on_root(4096.0), &p);
    let mut pending: Vec<(QuadAddress, f64)> = t
        .leaves
        .iter()
        .filter(|l| l.decision == Decision::Pending)
        .map(|l| (l.from, complexity(l)))
        .collect();
    pending.sort_by(|a, b| b.1.total_cmp(&a.1));
    let kids = QuadAddress::root().children().unwrap();
    assert_eq!(
        pending.first().map(|p| p.0),
        Some(kids[3]),
        "the quadrant with more unresolved footprints is not asked for first"
    );
    assert_eq!(t.pending()[0].0, kids[3]);
    assert!((t.pending()[0].1 - 3.0 / 64.0).abs() < 1e-12);
}

#[test]
fn a_child_s_complexity_is_its_quadrant_s_unresolved_share() {
    check_complexity(|l| l.complexity);
}

validation::negative_control!(
    a_child_s_complexity_is_its_quadrant_s_unresolved_share,
    "complexity 0, as before",
    expected = "the quadrant with more unresolved footprints is not asked for first",
    check_complexity(|_| 0.0)
);

// ---- The picture's budget: a split it does not hold leaves the quad one leaf. -----------------------------------

/// A root that wants to split under the trigger, its children past the budget at `budget_level`: one leaf.
fn check_budget_leaves_one_leaf(budget_level: i32) {
    let r = calm(N);
    let mut p = policy(Floor::Trigger);
    p.budget_level = Some(budget_level);
    let t = tree(
        &[QuadAddress::root()],
        N,
        &|a| {
            if a == QuadAddress::root() {
                Held::Resolved(&r)
            } else {
                Held::Not
            }
        },
        &on_root(1024.0),
        &p,
    );
    assert_eq!(
        t.leaves.len(),
        1,
        "a quad the budget stops is not one leaf: {:?}",
        t.leaves
    );
    assert_eq!(t.leaves[0].decision, Decision::BudgetExhausted);
    assert_eq!(t.leaves[0].cell, QuadAddress::root());
}

#[test]
fn a_split_past_the_budget_leaves_the_quad_one_leaf() {
    check_budget_leaves_one_leaf(0);
}

validation::negative_control!(
    a_split_past_the_budget_leaves_the_quad_one_leaf,
    "a budget that holds the split",
    expected = "a quad the budget stops is not one leaf",
    check_budget_leaves_one_leaf(1)
);
