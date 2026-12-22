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
        saturated: false,
        suspect: false,
        steps: Default::default(),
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
        alpha_lo: Policy::alpha_lo(),
        third_scale: true,
        integration_floor: true,
        balance: false,
        grows: true,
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
        // At the floor the criterion decides: a resolved quad keeps.
        assert_eq!(l.decision, Decision::Keep);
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

/// Pass criterion, written before the run: with the view the root's left half at 8 px a texel, the resolved right half
/// is one unseen leaf kept at level 1, drawn nowhere, while the left half splits to the floor.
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
    let right: Vec<&Leaf> = t
        .leaves
        .iter()
        .filter(|l| l.cell.rect()[0] >= 0.5)
        .collect();
    assert!(
        right.iter().all(|l| !l.seen && l.cell.level <= 1),
        "the camera split a region the view does not see: {right:?}"
    );
    assert!(t.drawn().iter().all(|a| a.rect()[0] < 0.5 || a.level == 0));
    assert!(
        t.finest() == Some(3),
        "the seen half did not reach the floor"
    );
}

#[test]
fn off_screen_the_camera_does_not_split() {
    check_view([0.0, 0.0, 0.5, 1.0]);
}

validation::negative_control!(
    off_screen_the_camera_does_not_split,
    "the camera's view not consulted",
    expected = "the camera split a region the view does not see",
    check_view([0.0, 0.0, 1.0, 1.0])
);

// ---- Depth past the floor and off screen: the criterion's. ---------------------------------------------------------

/// Every footprint unresolved (one copy of four in another class) on a coherent field: structure everywhere.
fn coherent_unresolved(n: usize) -> QuadResolve {
    resolve_of(n, 4, &|_, _| {
        let mut c = vec![copy([0.0, 0.0, 1.0], 0); 4];
        c[3] = copy([0.0, 0.0, 1.0], 1);
        c
    })
}

/// A unit vector for index `k`, spread over the sphere (a Fibonacci lattice): a sea's independent shapes.
fn scattered(k: usize) -> [f32; 3] {
    let golden = 2.399_963_229_728_653;
    let z = 1.0 - 2.0 * ((k * 7919) % 4096) as f64 / 4096.0;
    let r = (1.0 - z * z).max(0.0).sqrt();
    let a = golden * k as f64;
    [(r * a.cos()) as f32, (r * a.sin()) as f32, z as f32]
}

/// A sea: every footprint unresolved by one copy of four in another class, so its spread is the same everywhere, and
/// copy 0's shape and class scattered footprint to footprint.
fn sea(n: usize) -> QuadResolve {
    resolve_of(n, 4, &|x, y| {
        let k = y * n + x;
        let class = (k * 2_654_435_761 % 3) as u32;
        (0..4)
            .map(|c| copy(scattered(k), if c == 3 { class + 1 } else { class }))
            .collect()
    })
}

fn no_stop() -> Policy {
    Policy {
        alpha_lo: 0.0,
        ..policy(Floor::Trigger)
    }
}

/// Pass criterion, written before the run: on a structured unresolved field with 8 px texels at the root (the floor at
/// level 3) and `MAX_REL_DEPTH` 5, the criterion splits past the floor: the deepest leaf is at level 5, a quarter
/// pixel a texel, stopped by the cap.
fn check_past_floor(r: &QuadResolve) {
    let camera = on_root(64.0);
    let p = Policy {
        max_rel_depth: 5,
        ..no_stop()
    };
    let t = tree(
        &[QuadAddress::root()],
        N,
        &|_| Held::Resolved(r),
        &camera,
        &p,
    );
    assert_eq!(
        t.finest(),
        Some(5),
        "the criterion did not go past the floor: {:?}",
        t.stops()
    );
    assert!(t.leaves.iter().all(|l| l.decision == Decision::MaxRelDepth));
}

#[test]
fn past_the_floor_an_unresolved_quad_splits_to_max_rel_depth() {
    check_past_floor(&coherent_unresolved(N));
}

validation::negative_control!(
    past_the_floor_an_unresolved_quad_splits_to_max_rel_depth,
    "a resolved field: nothing past the floor",
    expected = "the criterion did not go past the floor",
    check_past_floor(&calm(N))
);

/// Pass criterion, written before the run: with the view the root's left half, an unresolved field is followed off
/// screen by the criterion: the right half has unseen leaves at the cap, level 4, and none of them is drawn.
fn check_off_screen_depth(r: &QuadResolve) {
    let camera = Camera {
        view: [0.0, 0.0, 0.5, 1.0],
        root_px: 64.0,
    };
    let p = Policy {
        max_rel_depth: 4,
        ..no_stop()
    };
    let t = tree(
        &[QuadAddress::root()],
        N,
        &|_| Held::Resolved(r),
        &camera,
        &p,
    );
    let unseen: Vec<&Leaf> = t.leaves.iter().filter(|l| !l.seen).collect();
    assert!(
        unseen.iter().any(|l| l.cell.level == 4),
        "the criterion did not follow the field off screen: {unseen:?}"
    );
    let beyond = t.beyond();
    assert!(beyond.iter().all(|a| a.rect()[0] >= 0.5));
    assert!(t.drawn().iter().all(|a| !beyond.contains(a)));
}

#[test]
fn off_screen_the_criterion_decides_depth() {
    check_off_screen_depth(&coherent_unresolved(N));
}

validation::negative_control!(
    off_screen_the_criterion_decides_depth,
    "a resolved field: nothing to follow",
    expected = "the criterion did not follow the field off screen",
    check_off_screen_depth(&calm(N))
);

/// Pass criterion, written before the run: a quad at the floor whose copies are still to come is pending, so the tree
/// is not converged before the criterion has read it.
fn check_waiting_at_floor(held: Held<'static>) {
    let t = tree(
        &[QuadAddress::root()],
        N,
        &|_| held,
        &on_root(8.0),
        &policy(Floor::Trigger),
    );
    assert!(
        !t.converged(),
        "converged before the copies landed: {:?}",
        t.stops()
    );
}

#[test]
fn at_the_floor_a_quad_waits_for_its_copies() {
    check_waiting_at_floor(Held::Waiting);
}

validation::negative_control!(
    at_the_floor_a_quad_waits_for_its_copies,
    "the camera alone decides it, as with no copies to come",
    expected = "converged before the copies landed",
    check_waiting_at_floor(Held::Unresolvable)
);

/// Pass criterion, written before the run: under the trigger an exhausted quad at the floor is Undetermined, never
/// split past it.
fn check_undetermined_at_floor(exhausted: bool) {
    let r = resolve_of(N, 4, &|_, _| {
        let mut c = vec![copy([0.0, 0.0, 1.0], 0); 4];
        if exhausted {
            c[1].unusable_from = Some(0);
        } else {
            c[1] = copy([0.0, 0.0, 1.0], 1);
        }
        c
    });
    let p = Policy {
        max_rel_depth: 3,
        ..no_stop()
    };
    let t = tree(
        &[QuadAddress::root()],
        N,
        &|_| Held::Resolved(&r),
        &on_root(8.0),
        &p,
    );
    assert!(
        t.leaves
            .iter()
            .all(|l| l.decision == Decision::Undetermined),
        "an exhausted quad at the floor was not Undetermined: {:?}",
        t.stops()
    );
}

#[test]
fn at_the_floor_an_exhausted_quad_is_undetermined_under_the_trigger() {
    check_undetermined_at_floor(true);
}

validation::negative_control!(
    at_the_floor_an_exhausted_quad_is_undetermined_under_the_trigger,
    "a class disagreement in place of the exhausted copy: the quad splits past the floor",
    expected = "an exhausted quad at the floor was not Undetermined",
    check_undetermined_at_floor(false)
);

// ---- The stop: the area exponent, its two fixes, the structure test. ----------------------------------------------

/// A field `n` across whose footprints are unresolved on column `col` (copy 0 the same everywhere, so the column's
/// footprints agree with their neighbours: structure) and calm elsewhere.
fn line(n: usize, col: usize) -> QuadResolve {
    resolve_of(n, 4, &|x, _| {
        let mut c = vec![copy([0.0, 0.0, 1.0], 0); 4];
        if x == col {
            c[3] = copy([0.0, 0.0, 1.0], 1);
        }
        c
    })
}

/// Pass criterion, written before the run: a line reads `alpha_area` 1 and a sea 0, both over two levels from the
/// grandparent's box (refinement policy § 2). At N = 64 the grandparent's box of the child (0, 0) at level 2 is its
/// texels 0..16, the line column 5 there and column 20 in the child (texel 5.5 of 16 is 22 of 64; the line is one
/// texel wide at every level). The sea's spread does not fall.
fn check_masks(area: fn(&Gain) -> Option<f64>) {
    let n = 64;
    let at = QuadAddress {
        level: 2,
        i: 0,
        j: 0,
    };
    let line_gain = Gain::of(&line(n, 20), at, &line(n, 5), QuadAddress::root()).unwrap();
    let a = area(&line_gain).unwrap();
    assert!((a - 1.0).abs() < 1e-12, "a line read alpha_area {a}, not 1");
    let sea_gain = Gain::of(&sea(n), at, &sea(n), QuadAddress::root()).unwrap();
    let a = area(&sea_gain).unwrap();
    assert!(a.abs() < 1e-12, "a sea read alpha_area {a}, not 0");
    assert!(
        sea_gain.none(Policy::alpha_lo()),
        "a sea showed a gain: {sea_gain:?}"
    );
    assert!(!line_gain.none(Policy::alpha_lo()));
}

#[test]
fn alpha_area_reads_a_line_as_one_and_a_sea_as_zero() {
    check_masks(|g| g.area);
}

validation::negative_control!(
    alpha_area_reads_a_line_as_one_and_a_sea_as_zero,
    "the exponent not divided by its two levels",
    expected = "a line read alpha_area 2",
    check_masks(|g| g.area.map(|a| 2.0 * a))
);

/// Pass criterion, written before the run: an empty coarse box (nothing unresolved) and a full one (all unresolved, no
/// structure) give different exponents and different no-gain verdicts: the empty one is not judged.
fn check_empty_full(area: fn(usize, f64, f64, i32) -> Option<f64>) {
    let empty = area(0, 0.0, 0.0, 2);
    let full = area(256, 0.0, 0.0, 2);
    let lo = Policy::alpha_lo();
    assert_ne!(empty, full, "an empty mask reads as a full one");
    assert_ne!(no_gain(empty, None, lo), no_gain(full, None, lo));
}

#[test]
fn an_empty_mask_is_told_from_a_full_one() {
    check_empty_full(area_exponent);
}

validation::negative_control!(
    an_empty_mask_is_told_from_a_full_one,
    "the unfixed exponent: no structure reads 0 whatever was unresolved",
    expected = "an empty mask reads as a full one",
    check_empty_full(|u, c, f, k| if c <= 0.0 {
        Some(0.0)
    } else {
        area_exponent(u, c, f, k)
    })
);

/// Pass criterion, written before the run: a negative area exponent never floors, whatever its spread arm.
fn check_negative(no_gain: fn(Option<f64>, Option<f64>, f64) -> bool) {
    let lo = Policy::alpha_lo();
    for a in [-0.076, -0.02, -1e-9] {
        assert!(
            !no_gain(Some(a), None, lo),
            "a negative exponent {a} floored"
        );
        assert!(
            !no_gain(Some(a), Some(-0.5), lo),
            "a negative exponent {a} floored"
        );
    }
    assert!(no_gain(Some(0.0), None, lo));
}

#[test]
fn a_negative_exponent_never_floors() {
    check_negative(no_gain);
}

validation::negative_control!(
    a_negative_exponent_never_floors,
    "the unfixed rule: anything under alpha_lo floors",
    expected = "a negative exponent -0.076 floored",
    check_negative(|a, s, lo| lo > 0.0 && a.is_some_and(|a| a < lo) && s.is_none_or(|s| s < lo))
);

/// Pass criterion, written before the run: at N = 64, a level-2 quad holding structure everywhere under a grandparent
/// box that was a sea (unresolved, no structure above chance) reads no area exponent and is not floored below the
/// floor (64 px root: level 2 has quarter-pixel texels).
fn check_discovered(area: fn(usize, f64, f64, i32) -> Option<f64>) {
    let n = 64;
    let at = QuadAddress {
        level: 2,
        i: 1,
        j: 2,
    };
    let fine = coherent_unresolved(n);
    let gain = Gain::of_by(&fine, at, &sea(n), QuadAddress::root(), area).unwrap();
    let d = decide_in(
        &fine.counts,
        at.level,
        n,
        &on_root(64.0),
        &shipped_at_64(),
        &Read {
            seen: true,
            gain: Some(gain),
            third: None,
            persists: false,
        },
    );
    assert_ne!(
        d,
        Decision::Floor,
        "structure refinement discovered was floored: {gain:?}"
    );
    assert_eq!(gain.area, None);
}

/// The shipped policy at N = 64's grain.
fn shipped_at_64() -> Policy {
    Policy {
        grain: 64,
        ..policy(Floor::Trigger)
    }
}

#[test]
fn structure_refinement_discovers_is_never_floored() {
    check_discovered(area_exponent);
}

validation::negative_control!(
    structure_refinement_discovers_is_never_floored,
    "the unfixed exponent: a box with no structure reads 0",
    expected = "structure refinement discovered was floored",
    check_discovered(|u, c, f, k| if c <= 0.0 {
        (u > 0).then_some(0.0)
    } else {
        area_exponent(u, c, f, k)
    })
);

/// A smooth field: copy 0 on the pole everywhere, copy 2 and 3 tilted by `d` radians; one class. Every footprint's
/// spread is the same, about `d / 4`, so over `tau` it is unresolved, and copy 0's neighbours agree: structure.
fn smooth(n: usize, d: f64) -> QuadResolve {
    let tilted = [d.sin() as f32, 0.0, d.cos() as f32];
    resolve_of(n, 4, &|_, _| {
        vec![
            copy([0.0, 0.0, 1.0], 0),
            copy([0.0, 0.0, 1.0], 0),
            copy(tilted, 0),
            copy(tilted, 0),
        ]
    })
}

/// Pass criterion, written before the run: at N = 64, a smooth field unresolved over its whole area at both ends of a
/// two-level split (area exponent 0) whose spread falls by 4 (spread exponent near 1) is not floored below the floor.
fn check_spread_pays(fine_tilt: f64) {
    let n = 64;
    let at = QuadAddress {
        level: 2,
        i: 3,
        j: 0,
    };
    let (coarse, fine) = (smooth(n, 0.4), smooth(n, fine_tilt));
    assert_eq!(fine.counts.unresolved as usize, n * n);
    let gain = Gain::of(&fine, at, &coarse, QuadAddress::root()).unwrap();
    assert!(gain.area.is_some_and(|a| a.abs() < 1e-12), "{gain:?}");
    let d = decide_in(
        &fine.counts,
        at.level,
        n,
        &on_root(64.0),
        &shipped_at_64(),
        &Read {
            seen: true,
            gain: Some(gain),
            third: None,
            persists: false,
        },
    );
    assert_ne!(
        d,
        Decision::Floor,
        "a smooth field whose spread fell was floored: {gain:?}"
    );
}

#[test]
fn a_spread_that_falls_is_not_floored() {
    check_spread_pays(0.1);
}

validation::negative_control!(
    a_spread_that_falls_is_not_floored,
    "the spread held fixed",
    expected = "a smooth field whose spread fell was floored",
    check_spread_pays(0.4)
);

/// Pass criterion, written before the run: below the floor, an island of one unresolved footprint with no agreeing
/// neighbours, appearing in a block whose box in the parent held nothing unresolved, is not floored as noise: an empty
/// box is never judged.
fn check_island(coarse: &QuadResolve) {
    let at = QuadAddress {
        level: 1,
        i: 1,
        j: 1,
    };
    let fine = one_unresolved(N, (3, 4));
    let gain = Gain::of(&fine, at, coarse, QuadAddress::root()).unwrap();
    let d = decide_in(
        &fine.counts,
        at.level,
        N,
        &on_root(8.0),
        &policy(Floor::Trigger),
        &Read {
            seen: true,
            gain: Some(gain),
            third: None,
            persists: false,
        },
    );
    assert_ne!(
        d,
        Decision::Floor,
        "an island in an empty box was floored as noise: {gain:?}"
    );
}

#[test]
fn an_island_in_an_empty_box_is_not_noise() {
    check_island(&calm(N));
}

validation::negative_control!(
    an_island_in_an_empty_box_is_not_noise,
    "a box that was a sea: judged, and noise",
    expected = "an island in an empty box was floored as noise",
    check_island(&sea(N))
);

/// Pass criterion, written before the run: a sea at the floor (8 px root, N = 8: the root is at the floor) stops as
/// Floor at level 1, the first level with a resolved ancestor; the root, with none, splits. A line under the same
/// camera is never floored. `line` is the line's field, at N = 64.
fn check_sea_floors(alpha_lo: f64, line: &QuadResolve) {
    let p = Policy {
        alpha_lo,
        max_rel_depth: 4,
        ..policy(Floor::Trigger)
    };
    let r = sea(N);
    // Nothing above the root is held: the root has no exponent.
    let held = |a: QuadAddress| {
        if a.level >= 0 {
            Held::Resolved(&r)
        } else {
            Held::Not
        }
    };
    let t = tree(&[QuadAddress::root()], N, &held, &on_root(8.0), &p);
    assert!(
        t.leaves
            .iter()
            .all(|l| l.decision == Decision::Floor && l.cell.level == 1),
        "the sea was not floored at level 1: {:?}",
        t.stops()
    );
    // At N = 64 the grandparent's box of a level-2 quad is 16 texels across, so the line's 16 footprints there are
    // above chance.
    let held = |a: QuadAddress| {
        if a.level >= 0 {
            Held::Resolved(line)
        } else {
            Held::Not
        }
    };
    let t = tree(&[QuadAddress::root()], 64, &held, &on_root(64.0), &p);
    assert!(
        !t.stops().contains_key(&Decision::Floor),
        "a line was floored: {:?}",
        t.stops()
    );
}

#[test]
fn a_sea_past_the_floor_stops_as_floor() {
    check_sea_floors(Policy::alpha_lo(), &line(64, 21));
}

#[test]
fn a_line_past_the_floor_is_not_floored() {
    check_sea_floors(Policy::alpha_lo(), &line(64, 21));
}

validation::negative_control!(
    a_line_past_the_floor_is_not_floored,
    "a sea in the line's place",
    expected = "a line was floored",
    check_sea_floors(Policy::alpha_lo(), &sea(64))
);

validation::negative_control!(
    a_sea_past_the_floor_stops_as_floor,
    "the stop off (alpha_lo 0)",
    expected = "the sea was not floored at level 1",
    check_sea_floors(0.0, &line(64, 21))
);

/// Pass criterion, written before the run: unresolved footprints with no agreeing neighbours (a sea) are not structure
/// and, at a block's scale, read as none; a coherent unresolved field is structure everywhere.
fn check_structure(noise: &QuadResolve) {
    let n = noise.n;
    assert!(
        above_chance(noise.counts.structured) == 0.0,
        "noise read as structure: {} of {}",
        noise.counts.structured,
        n * n
    );
    let c = coherent_unresolved(n);
    assert_eq!(c.counts.structured as usize, n * n);
}

#[test]
fn neighbour_agreement_tells_structure_from_noise() {
    check_structure(&sea(N));
}

validation::negative_control!(
    neighbour_agreement_tells_structure_from_noise,
    "a coherent field in the noise arm",
    expected = "noise read as structure",
    check_structure(&coherent_unresolved(N))
);

// ---- Collapsed. ----------------------------------------------------------------------------------------------------

/// Pass criterion, written before the run: a calm quad at the floor whose decode repeated stops as Collapsed, never
/// Keep; with distinct initial conditions the same quad keeps.
fn check_collapsed(repeat: bool) {
    let mut r = calm(N);
    r.mark_repeats(&[repeat; N * N]);
    let t = tree(
        &[QuadAddress::root()],
        N,
        &|_| Held::Resolved(&r),
        &on_root(8.0),
        &policy(Floor::Trigger),
    );
    assert!(
        t.leaves.iter().all(|l| l.decision == Decision::Collapsed),
        "a repeated decode was not Collapsed: {:?}",
        t.stops()
    );
}

#[test]
fn a_repeated_decode_is_collapsed_not_kept() {
    check_collapsed(true);
}

validation::negative_control!(
    a_repeated_decode_is_collapsed_not_kept,
    "distinct initial conditions",
    expected = "a repeated decode was not Collapsed",
    check_collapsed(false)
);

// ---- The stop breakdown, weighted by what each stop forecloses. ----------------------------------------------------

/// Four Floor leaves at level 2 and twelve Keep leaves at the cap, level 6.
fn floors_at_two() -> Tree {
    let leaf = |level, i, decision| Leaf {
        cell: QuadAddress { level, i, j: 0 },
        from: QuadAddress { level, i, j: 0 },
        decision,
        complexity: 0.0,
        seen: true,
    };
    let mut t = Tree::default();
    t.leaves.extend((0..4).map(|i| leaf(2, i, Decision::Floor)));
    t.leaves.extend((0..12).map(|i| leaf(6, i, Decision::Keep)));
    t
}

/// Pass criterion, written before the run: four Floor leaves at level 2 of sixteen, the rest at the cap, are a quarter
/// of the leaves and all the foreclosed weight (refinement policy § 6).
fn check_weighted(weigh: fn(&Tree, i32) -> Vec<(Decision, f64)>) {
    let t = floors_at_two();
    let w = weigh(&t, 6);
    let total: f64 = w.iter().map(|x| x.1).sum();
    let floor = w
        .iter()
        .find(|x| x.0 == Decision::Floor)
        .map_or(0.0, |x| x.1);
    assert!(
        floor / total > 0.99,
        "the Floor's foreclosed share is {}",
        floor / total
    );
    let b = t.breakdown(6);
    let f = b.iter().find(|s| s.decision == Decision::Floor).unwrap();
    assert_eq!(f.leaves, 4);
    // Σ_{k=1}^{4} 4^k quads below each of the four.
    assert_eq!(f.foreclosed, 4.0 * 340.0);
}

#[test]
fn the_stop_breakdown_weighs_each_stop_by_what_it_forecloses() {
    check_weighted(|t, d| {
        t.breakdown(d)
            .iter()
            .map(|s| (s.decision, s.foreclosed))
            .collect()
    });
}

validation::negative_control!(
    the_stop_breakdown_weighs_each_stop_by_what_it_forecloses,
    "the bare leaf count",
    expected = "the Floor's foreclosed share is 0.25",
    check_weighted(|t, d| t
        .breakdown(d)
        .iter()
        .map(|s| (s.decision, s.leaves as f64))
        .collect())
);

/// Pass criterion, written before the run: the breakdown counts only the leaves the view sees; an off-screen Floor leaf
/// beside the four seen ones adds nothing.
fn check_seen_only(stops: fn(&Tree) -> usize) {
    let mut t = floors_at_two();
    t.leaves.push(Leaf {
        cell: QuadAddress {
            level: 2,
            i: 9,
            j: 0,
        },
        from: QuadAddress {
            level: 2,
            i: 9,
            j: 0,
        },
        decision: Decision::Floor,
        complexity: 0.0,
        seen: false,
    });
    assert_eq!(stops(&t), 16, "an off-screen leaf was counted");
}

#[test]
fn the_breakdown_counts_only_what_the_view_sees() {
    check_seen_only(|t| t.breakdown(6).iter().map(|s| s.leaves).sum());
}

validation::negative_control!(
    the_breakdown_counts_only_what_the_view_sees,
    "every stop leaf, seen or not",
    expected = "an off-screen leaf was counted",
    check_seen_only(|t| t.leaves.iter().filter(|l| l.decision.is_stop()).count())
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

// ---- The live tree under a moving playhead (refinement policy § 3). -----------------------------------------------

mod live_tree {
    use std::collections::{HashMap, HashSet};

    use super::*;
    use crate::quadtree::adaptive::live::{Live, Pass, Rules};

    /// The moving pulse (`fixtures/moving_pulse.toml`): a step at `x0` with an unresolved band around it whose
    /// half-width is `w_max·sin(π t_j / t_max)` at boundary `j` of `n_b`, on the window `[−1, 1]` the root square maps
    /// onto. A hot footprint has one copy of the other side's class and shape.
    const X0: f64 = 0.123;
    const W_MAX: f64 = 0.35;
    const N_B: usize = 8;
    /// The pulse's deepest level: prin-rs's `max_level` 4, here `MAX_REL_DEPTH` from the view's level 0.
    const DEPTH: u32 = 4;

    fn pulse_quad(a: QuadAddress, j: usize) -> QuadResolve {
        let cell = libm::ldexp(1.0, -a.level);
        let hx = 2.0 * cell / N as f64;
        let w = W_MAX * libm::sin(core::f64::consts::PI * (j + 1) as f64 / N_B as f64).max(0.0);
        let mut reads = Vec::with_capacity(N * N * 4);
        for _y in 0..N {
            for x in 0..N {
                let u = (f64::from(a.i) + (x as f64 + 0.5) / N as f64) * cell;
                let xx = 2.0 * u - 1.0;
                let straddles = xx - 0.5 * hx < X0 && X0 <= xx + 0.5 * hx;
                let hot = straddles || (xx - X0).abs() <= w + 0.5 * hx;
                let side = |left: bool| {
                    if left {
                        copy([1.0, 0.0, 0.0], 0)
                    } else {
                        copy([-1.0, 0.0, 0.0], 1)
                    }
                };
                let own = xx < X0;
                let mut c = vec![side(own); 4];
                if hot {
                    c[3] = side(!own);
                }
                reads.extend(c);
            }
        }
        of_reads(&reads, N, 4, a.level, j as u32, TAU)
    }

    /// Every quad down to `DEPTH` at boundary `j`.
    fn pulse_at(j: usize) -> HashMap<QuadAddress, QuadResolve> {
        let mut out = HashMap::new();
        let mut level = vec![QuadAddress::root()];
        for _ in 0..=DEPTH {
            let mut next = Vec::new();
            for a in level {
                out.insert(a, pulse_quad(a, j));
                next.extend(a.children().into_iter().flatten());
            }
            level = next;
        }
        out
    }

    /// A camera at the floor over the root (one pixel a root texel): the criterion decides depth everywhere.
    fn at_floor() -> Camera {
        on_root(N as f64)
    }

    fn pulse_policy() -> Policy {
        Policy {
            grain: N,
            max_rel_depth: DEPTH,
            floor: Floor::Trigger,
            budget_level: None,
            alpha_lo: Policy::alpha_lo(),
            third_scale: true,
            integration_floor: true,
            balance: false,
            grows: true,
        }
    }

    struct Pulse {
        /// Resident after each boundary.
        resident: Vec<usize>,
        computed: usize,
        merged: usize,
        /// The tree's quads at the horizon.
        last: HashSet<QuadAddress>,
    }

    /// The pulse marched boundary by boundary, each boundary passed until it stands still.
    fn run_pulse(rules: Rules) -> Pulse {
        let mut live = Live::with_rules(rules);
        let mut resident = Vec::new();
        let mut last = HashSet::new();
        for j in 0..N_B {
            let held = pulse_at(j);
            let look = |a: QuadAddress| held.get(&a).map_or(Held::Not, Held::Resolved);
            for pass in 0.. {
                let p = live.pass(
                    &[QuadAddress::root()],
                    N,
                    &look,
                    &at_floor(),
                    &pulse_policy(),
                );
                assert!(
                    pass < 32,
                    "boundary {j} never stood still: taken {:?}, released {:?}",
                    p.taken,
                    p.released
                );
                last = p.tree.nodes.iter().map(|n| n.address).collect();
                if p.still() {
                    break;
                }
            }
            resident.push(live.counts().resident);
        }
        let c = live.counts();
        Pulse {
            resident,
            computed: c.computed,
            merged: c.merged,
            last,
        }
    }

    /// The static tree at the horizon: the pure tree on the last boundary's quads.
    fn static_at_horizon() -> HashSet<QuadAddress> {
        let held = pulse_at(N_B - 1);
        let look = |a: QuadAddress| held.get(&a).map_or(Held::Not, Held::Resolved);
        tree(
            &[QuadAddress::root()],
            N,
            &look,
            &at_floor(),
            &pulse_policy(),
        )
        .nodes
        .iter()
        .map(|n| n.address)
        .collect()
    }

    /// Criterion, restated after its first run: the resident count falls at some boundary from the one before (the tree
    /// coarsens), merges release quads, resident < computed at the horizon, and the live tree at the horizon is the
    /// static tree there, quad for quad. The numbers are printed, not asserted.
    fn check_pulse_coarsens(rules: Rules) {
        let p = run_pulse(rules);
        println!(
            "pulse: resident by boundary {:?}, computed {}, merged {}",
            p.resident, p.computed, p.merged
        );
        assert!(
            p.resident.windows(2).any(|w| w[1] < w[0]),
            "the live tree never coarsened: resident {:?}",
            p.resident
        );
        let last = *p.resident.last().expect("boundaries");
        assert!(p.merged > 0 && last < p.computed);
        let stat = static_at_horizon();
        assert_eq!(
            p.last, stat,
            "the live tree at the horizon is not the static tree"
        );
    }

    #[test]
    fn resident_vs_computed_the_pulse_coarsens() {
        check_pulse_coarsens(Rules::default());
    }

    validation::negative_control!(
        resident_vs_computed_the_pulse_coarsens,
        "no merging: the running union, the tree only grows",
        expected = "the live tree never coarsened",
        check_pulse_coarsens(Rules {
            merge: false,
            ..Rules::default()
        })
    );

    /// Criterion, written before the run: at the horizon the live tree holds exactly the static tree's quads, so a
    /// parent that resolved while its children were stopped by `MAX_REL_DEPTH` let them go.
    fn check_capped_redecided(rules: Rules) {
        let p = run_pulse(rules);
        let stat = static_at_horizon();
        let last = *p.resident.last().expect("boundaries");
        assert_eq!(
            last,
            stat.len(),
            "the live tree holds {last} quads at the horizon, the static tree {}",
            stat.len()
        );
    }

    #[test]
    fn capped_leaf_redecidable_the_pulse_coarsens_to_the_static_tree() {
        check_capped_redecided(Rules::default());
    }

    validation::negative_control!(
        capped_leaf_redecidable_the_pulse_coarsens_to_the_static_tree,
        "a leaf a cap stopped never decided again",
        expected = "the live tree holds",
        check_capped_redecided(Rules {
            caps_retested: false,
            ..Rules::default()
        })
    );

    /// Unresolved noise at every footprint: copy 0's class is `(x + 3y) mod 5`, so no neighbour of a footprint shares
    /// its class and none is structure, and one copy disagrees. Every level the same: a split shows no gain.
    fn noise_quad(line: bool) -> QuadResolve {
        resolve_of(N, 4, &|x, y| {
            let class = if line && y == 3 {
                7
            } else {
                ((x + 3 * y) % 5) as u32
            };
            let mut c = vec![copy([0.0, 0.0, 1.0], class); 4];
            c[3] = copy([0.0, 1.0, 0.0], 9);
            c
        })
    }

    fn noise_policy() -> Policy {
        Policy {
            grain: N,
            max_rel_depth: 3,
            floor: Floor::Trigger,
            budget_level: None,
            alpha_lo: Policy::alpha_lo(),
            third_scale: true,
            integration_floor: true,
            balance: false,
            grows: true,
        }
    }

    /// Passes `live` over a root held as `root`, its descendants as `below`, until it stands still; `None` where it
    /// never does.
    fn settle(live: &mut Live, root: Option<&QuadResolve>, below: &QuadResolve) -> Option<Tree> {
        // Nothing coarser than the root is held: a level above it would be an ancestor to judge the root's gain from.
        let look = |a: QuadAddress| {
            if a == QuadAddress::root() {
                root.map_or(Held::Not, Held::Resolved)
            } else if a.level > 0 {
                Held::Resolved(below)
            } else {
                Held::Not
            }
        };
        for _ in 0..16 {
            let p = live.pass(
                &[QuadAddress::root()],
                N,
                &look,
                &at_floor(),
                &noise_policy(),
            );
            if p.still() {
                return Some(p.tree);
            }
        }
        None
    }

    fn root_leaf(t: &Tree) -> Option<Decision> {
        (t.leaves.len() == 1 && t.leaves[0].cell == QuadAddress::root())
            .then(|| t.leaves[0].decision)
    }

    /// Criterion, written before the run: on noise the root splits, its children stop as Floor, and the root is merged
    /// back for no gain and stays the one Floor leaf over two more boundaries of the same field: 4 quads merged, 5
    /// computed, nothing taken in again.
    fn check_memory_holds(rules: Rules) {
        let noise = noise_quad(false);
        let mut live = Live::with_rules(rules);
        for boundary in 0..3 {
            let t = settle(&mut live, Some(&noise), &noise);
            assert_eq!(
                t.as_ref().and_then(root_leaf),
                Some(Decision::Floor),
                "boundary {boundary}: the root was not merged back for no gain: {:?}",
                t.as_ref().map(Tree::stops)
            );
        }
        let c = live.counts();
        assert_eq!((c.merged, c.computed, c.resident), (4, 5, 1));
        assert_eq!(live.memory(QuadAddress::root()), Some(0.0));
    }

    #[test]
    fn merge_memory_holds_a_parent_merged_for_no_gain() {
        check_memory_holds(Rules::default());
    }

    validation::negative_control!(
        merge_memory_holds_a_parent_merged_for_no_gain,
        "no merge memory: forgotten at the end of each pass",
        expected = "the root was not merged back for no gain",
        check_memory_holds(Rules {
            memory: false,
            ..Rules::default()
        })
    );

    /// Criterion, restated after its first run: the memory is keyed on the structured weight. A line of agreeing footprints
    /// appearing in the root's noise (8 structured, judged at 0) lapses it, though every footprint is unresolved before
    /// and after, and the merged root is split again: its four children taken in again (computed 5 → 9). They are still
    /// noise, so it is merged back again, remembering the new weight.
    fn check_memory_lapses(rules: Rules) {
        let (noise, line) = (noise_quad(false), noise_quad(true));
        let mut live = Live::with_rules(rules);
        settle(&mut live, Some(&noise), &noise);
        let t = settle(&mut live, Some(&line), &noise).expect("the live tree stands still");
        assert_eq!(live.counts().computed, 9, "the root was not split again");
        assert_eq!(root_leaf(&t), Some(Decision::Floor));
        assert_eq!(
            live.memory(QuadAddress::root()),
            Some(structured_weight(&line))
        );
    }

    #[test]
    fn merge_memory_lapses_when_structure_appears() {
        check_memory_lapses(Rules::default());
    }

    validation::negative_control!(
        merge_memory_lapses_when_structure_appears,
        "the memory keyed on the unresolved count, which a sea never moves",
        expected = "the root was not split again",
        check_memory_lapses(Rules {
            structured_key: false,
            ..Rules::default()
        })
    );

    /// Criterion, written before the run: a memory is not absent because its parent was not decided. The root merged
    /// back for no gain, then a boundary at which it is not held yet (the playhead moved), then held again: it is the
    /// Floor leaf again and nothing below it is taken in again (computed stays 5).
    fn check_memory_survives_a_hidden_pass(rules: Rules) {
        let noise = noise_quad(false);
        let mut live = Live::with_rules(rules);
        settle(&mut live, Some(&noise), &noise);
        let hidden = settle(&mut live, None, &noise);
        assert_eq!(hidden.as_ref().and_then(root_leaf), Some(Decision::Pending));
        let t = settle(&mut live, Some(&noise), &noise);
        assert_eq!(
            (t.as_ref().and_then(root_leaf), live.counts().computed),
            (Some(Decision::Floor), 5),
            "the memory did not survive a pass its parent was not held at"
        );
    }

    #[test]
    fn merge_memory_survives_a_pass_its_parent_is_not_held() {
        check_memory_survives_a_hidden_pass(Rules::default());
    }

    validation::negative_control!(
        merge_memory_survives_a_pass_its_parent_is_not_held,
        "a memory dropped where its parent is not decided: expiry by deletion",
        expected = "the memory did not survive a pass its parent was not held at",
        check_memory_survives_a_hidden_pass(Rules {
            hidden_memory: false,
            ..Rules::default()
        })
    );
    /// Criterion, written before the run: a merge does not climb the tree. The root held as noise, every level-1 quad
    /// half noise and half resolved (its split halved the root's unresolved share: gain), every level-2 quad noise.
    /// The level-1 quads are merged back for no gain; their Floor is their memory's, not their own, so the root is not.
    /// At rest the root is Split over four Floor leaves and holds no memory.
    fn check_merge_stays_put(rules: Rules) {
        let noise = noise_quad(false);
        let half = resolve_of(N, 4, &|x, y| {
            if x < N / 2 {
                let mut c = vec![copy([0.0, 0.0, 1.0], ((x + 3 * y) % 5) as u32); 4];
                c[3] = copy([0.0, 1.0, 0.0], 9);
                c
            } else {
                vec![copy([0.0, 0.0, 1.0], 0); 4]
            }
        });
        let look = |a: QuadAddress| match a.level {
            0 | 2.. => Held::Resolved(&noise),
            1 => Held::Resolved(&half),
            _ => Held::Not,
        };
        let mut live = Live::with_rules(rules);
        let mut rest = None;
        for _ in 0..16 {
            let p = live.pass(
                &[QuadAddress::root()],
                N,
                &look,
                &at_floor(),
                &noise_policy(),
            );
            if p.still() {
                rest = Some(p.tree);
                break;
            }
        }
        let t = rest.expect("the live tree stands still");
        let level1: Vec<Decision> = t
            .leaves
            .iter()
            .filter(|l| l.cell.level == 1 && l.cell == l.from)
            .map(|l| l.decision)
            .collect();
        assert!(
            root_leaf(&t).is_none() && level1 == vec![Decision::Floor; 4],
            "the merge climbed to the root: leaves {:?}",
            t.leaves
        );
        assert_eq!(live.memory(QuadAddress::root()), None);
    }

    #[test]
    fn a_merge_does_not_climb_the_tree() {
        check_merge_stays_put(Rules::default());
    }

    validation::negative_control!(
        a_merge_does_not_climb_the_tree,
        "a Floor the child's own memory made counts as its parent's no gain",
        expected = "the merge climbed to the root",
        check_merge_stays_put(Rules {
            own_floor_only: false,
            ..Rules::default()
        })
    );

    /// Criterion, written before the run: a pass that only remembers a merge is not still. The root's children are
    /// resident and resolved (Keep), then at the next landing the same children read noise (Floor): no quad is taken
    /// in or let go, only the merge remembered. Settling there merges the root back: it ends the one Floor leaf with
    /// the 4 children merged, computed 5.
    fn check_remembering_moves(rules: Rules) {
        let (noise, calm) = (noise_quad(false), calm(N));
        let mut live = Live::with_rules(rules);
        let t = settle(&mut live, Some(&noise), &calm).expect("the live tree stands still");
        assert_eq!(
            t.nodes.len(),
            5,
            "the root did not split into resolved children"
        );
        let t = settle(&mut live, Some(&noise), &noise).expect("the live tree stands still");
        let c = live.counts();
        assert_eq!(
            (root_leaf(&t), c.merged, c.computed),
            (Some(Decision::Floor), 4, 5),
            "the live tree stood still with a merge remembered and not made"
        );
    }

    #[test]
    fn a_pass_that_only_remembers_a_merge_is_not_still() {
        check_remembering_moves(Rules::default());
    }

    validation::negative_control!(
        a_pass_that_only_remembers_a_merge_is_not_still,
        "a pass that only remembers a merge reads still",
        expected = "the live tree stood still with a merge remembered and not made",
        check_remembering_moves(Rules {
            remembering_moves: false,
            ..Rules::default()
        })
    );

    /// Pass criterion, written before the run: on an untrusted sea at the floor (8 px root, N = 8, `max_rel_depth` 4)
    /// the live tree stands still within 6 passes and no quadrant is floored by a memory. A parent the trust rule
    /// refused split to acquire the third scale, not for no gain, so it is not remembered as a merge.
    fn check_untrusted_sea_rests(rules: Rules) {
        let r = untrusted_sea(N);
        let p = Policy {
            max_rel_depth: 4,
            ..policy(Floor::Trigger)
        };
        let held = |a: QuadAddress| {
            if a.level >= 0 {
                Held::Resolved(&r)
            } else {
                Held::Not
            }
        };
        let mut live = Live::with_rules(rules);
        let mut still = None;
        for pass in 0..6 {
            let t = live.pass(&[QuadAddress::root()], N, &held, &on_root(8.0), &p);
            assert!(
                t.tree.floored_by_memory.is_empty(),
                "a memory floored a quadrant the trust rule refused"
            );
            if t.still() {
                still = Some(pass);
                break;
            }
        }
        assert!(
            still.is_some(),
            "the live tree never rested on an untrusted sea"
        );
    }

    /// Pass criterion, written before the run: two roots side by side, the left noise (its children floor, so it is
    /// merged back for no gain), the right refining to level 2 along their shared edge (the camera's level is -1). The balance splits the merged
    /// left root again, its node `BalanceForced`; its memory stands through that, so the live tree stands still from the
    /// 13th pass to the 16th with no gap of more than a level between leaves.
    fn check_balance_rests(rules: Rules, grain: usize) {
        // A line along each quad's left edge: halving the cell halves the box's line, a gain of 1, so it splits on.
        let deep = resolve_of(N, 4, &|x, _| {
            let mut c = vec![copy([0.0, 0.0, 1.0], 0); 4];
            if x == 0 {
                c[3] = copy([0.0, 0.0, 1.0], 1);
            }
            c
        });
        let (noise, calm) = (noise_quad(false), calm(N));
        let look = |a: QuadAddress| {
            let r = a.rect();
            if a.level < 0 {
                Held::Not
            } else if r[2] <= 1.0 {
                Held::Resolved(&noise)
            } else if r[0] <= 1.0 {
                Held::Resolved(&deep)
            } else {
                Held::Resolved(&calm)
            }
        };
        let roots = [
            QuadAddress::root(),
            QuadAddress {
                level: 0,
                i: 1,
                j: 0,
            },
        ];
        let camera = Camera {
            view: [0.0, 0.0, 2.0, 1.0],
            root_px: 8.0,
        };
        let policy = Policy {
            max_rel_depth: 3,
            balance: true,
            grows: true,
            grain,
            ..noise_policy()
        };
        let mut live = Live::with_rules(rules);
        // Every pass to the 16th, not the first still one: a memory dropped in a still pass splits the parent at the next.
        let passes: Vec<Pass> = (0..16)
            .map(|_| live.pass(&roots, N, &look, &camera, &policy))
            .collect();
        assert!(
            passes[12..].iter().all(Pass::still),
            "the live tree never rested beside a balanced region"
        );
        let t = &passes[15].tree;
        assert_eq!(level_gaps(t), 0, "{:?}", levels(t));
        assert!(t
            .nodes
            .iter()
            .any(|n| n.address == QuadAddress::root() && n.decision == Decision::BalanceForced));
    }

    #[test]
    fn a_merge_the_balance_splits_again_comes_to_rest() {
        check_balance_rests(Rules::default(), N);
        check_balance_rests(Rules::default(), N / 2);
    }

    validation::negative_control!(
        a_merge_the_balance_splits_again_comes_to_rest,
        "the memory dropped when its parent is not Floor",
        expected = "the live tree never rested beside a balanced region",
        check_balance_rests(
            Rules {
                memory_past_floor: false,
                ..Rules::default()
            },
            N
        )
    );

    #[test]
    fn an_untrusted_sea_comes_to_rest() {
        check_untrusted_sea_rests(Rules::default());
    }

    validation::negative_control!(
        an_untrusted_sea_comes_to_rest,
        "a parent the trust rule refused is remembered as a merge",
        expected = "the live tree never rested on an untrusted sea",
        check_untrusted_sea_rests(Rules {
            refusals_unremembered: false,
            ..Rules::default()
        })
    );

    /// Criterion, restated after its first run (merged 1 added): under the grain of half a quad the root's four quadrants are decided apart:
    /// one noise (split), one whose every footprint ran out of steps (Undetermined), two resolved (Keep). Its one child
    /// quad stops as Floor, so the root is merged back for no gain; with the memory its quadrants are Floor,
    /// Undetermined, Keep, Keep and it stops whole as Undetermined, which outranks Floor. The memory stands through
    /// that stop: the live tree stands still within 16 passes, the root one Undetermined leaf, 2 quads computed and the
    /// child counted merged.
    fn check_memory_past_floor(rules: Rules) {
        let root = resolve_of(N, 4, &|x, y| {
            let mut c = vec![copy([0.0, 0.0, 1.0], 0); 4];
            match (x < N / 2, y < N / 2) {
                (true, true) => {
                    c = vec![copy([0.0, 0.0, 1.0], ((x + 3 * y) % 5) as u32); 4];
                    c[3] = copy([0.0, 1.0, 0.0], 9);
                }
                (false, true) => c[3].unusable_from = Some(0),
                _ => {}
            }
            c
        });
        let noise = noise_quad(false);
        let look = |a: QuadAddress| {
            if a == QuadAddress::root() {
                Held::Resolved(&root)
            } else if a.level > 0 {
                Held::Resolved(&noise)
            } else {
                Held::Not
            }
        };
        let policy = Policy {
            grain: N / 2,
            ..noise_policy()
        };
        let mut live = Live::with_rules(rules);
        let mut split_once = false;
        let mut still = None;
        for _ in 0..16 {
            let p = live.pass(&[QuadAddress::root()], N, &look, &at_floor(), &policy);
            split_once |= !p.tree.nodes.is_empty() && p.tree.nodes[0].decision == Decision::Split;
            if p.still() {
                still = Some(p.tree);
                break;
            }
        }
        assert!(split_once, "the root never split");
        let t = still.expect("the live tree splits and merges the root in turn for ever");
        let c = live.counts();
        assert_eq!(
            (root_leaf(&t), c.computed, c.merged),
            (Some(Decision::Undetermined), 2, 1)
        );
    }

    #[test]
    fn merge_memory_stands_under_a_stop_that_outranks_floor() {
        check_memory_past_floor(Rules::default());
    }

    validation::negative_control!(
        merge_memory_stands_under_a_stop_that_outranks_floor,
        "a memory kept only while its parent reads Floor",
        expected = "the live tree splits and merges the root in turn for ever",
        check_memory_past_floor(Rules {
            memory_past_floor: false,
            ..Rules::default()
        })
    );

    /// What the side asks the planner for from `t`: the quads its leaves show, each with its leaf's `P_complexity`.
    fn wanted_from(t: &Tree) -> Vec<crate::quadtree::planner::Wanted> {
        let complexity: HashMap<QuadAddress, f64> =
            t.leaves.iter().map(|l| (l.from, l.complexity)).collect();
        let mut asked = t.drawn();
        asked.extend(t.beyond());
        asked
            .into_iter()
            .map(|address| crate::quadtree::planner::Wanted {
                address,
                complexity: complexity.get(&address).copied().unwrap_or(0.0),
            })
            .collect()
    }

    /// Criterion, written before the run: along the moving pulse, every boundary passed until it stands still and the
    /// planner's camera panned a quarter of the root at each boundary, the persistent frontier brought up to date after
    /// every pass orders its quads exactly as the planner's from-scratch rank of that pass's tree does, on every pass.
    /// More than one pass changes the wanted quads (asserted, so the control can bite). Control: the update after the
    /// first pass that changed them missed.
    fn check_frontier_follows(miss: bool) {
        use crate::quadtree::frontier::Frontier;
        use crate::quadtree::planner::{self, Settings};
        let settings = Settings::default();
        let mut live = Live::new();
        let mut fr = Frontier::new();
        let mut last: Vec<planner::Wanted> = Vec::new();
        let (mut passes, mut changed) = (0, 0);
        let mut missed = false;
        for j in 0..N_B {
            let held = pulse_at(j);
            let look = |a: QuadAddress| held.get(&a).map_or(Held::Not, Held::Resolved);
            let x = 0.25 * (j % 4) as f64;
            let camera = planner::Camera {
                view: [x, 0.0, x + 0.75, 0.75],
                pointer: None,
                rested: true,
            };
            loop {
                let p = live.pass(
                    &[QuadAddress::root()],
                    N,
                    &look,
                    &at_floor(),
                    &pulse_policy(),
                );
                let wanted = wanted_from(&p.tree);
                let differs = wanted != last;
                changed += usize::from(differs);
                if miss && differs && changed == 2 && !missed {
                    missed = true;
                } else {
                    fr.follow(&wanted);
                }
                assert!(
                    fr.agrees(&camera, &settings, &wanted),
                    "the frontier disagrees with its rebuild after pass {passes} at boundary {j}"
                );
                last = wanted;
                passes += 1;
                if p.still() {
                    break;
                }
            }
        }
        assert!(
            changed > 2,
            "the wanted quads changed on {changed} passes only"
        );
        println!(
            "frontier along the pulse: {passes} passes, the wanted quads changed on {changed}"
        );
    }

    #[test]
    fn the_frontier_equals_its_rebuild_after_every_pass() {
        check_frontier_follows(false);
    }

    validation::negative_control!(
        the_frontier_equals_its_rebuild_after_every_pass,
        "one pass's update missed",
        expected = "the frontier disagrees with its rebuild",
        check_frontier_follows(true)
    );
}

// ---- The stop's guards, and the trust flag. ------------------------------------------------------------------------

/// A sea's gain: no area gained, no spread fall.
const SEA_GAIN: Gain = Gain {
    area: Some(0.0),
    spread: Some(0.0),
};

/// A whole block of `N²` footprints, every one unresolved, with no structure; `f` sets its other counts.
fn unresolved_block(f: fn(&mut Counts)) -> Counts {
    let all = (N * N) as u32;
    let mut c = Counts {
        unresolved: all,
        over_tau: all,
        footprints: all,
        ..Counts::default()
    };
    f(&mut c);
    c
}

/// The decision of `counts` at level 2 under an 8 px root, N = 8: quarter-pixel texels, below the floor, so the
/// criterion decides.
fn below_floor(counts: &Counts, gain: Gain, third: Option<Gain>) -> Decision {
    decide_in(
        counts,
        2,
        N,
        &on_root(8.0),
        &policy(Floor::Trigger),
        &Read {
            seen: true,
            gain: Some(gain),
            third,
            persists: false,
        },
    )
}

/// Pass criterion, written before the run: below the floor, a block whose every unresolved footprint ran out of steps
/// is Undetermined under a sea's gain, never Floor.
fn check_exhausted_not_floored(counts: Counts) {
    let d = below_floor(&counts, SEA_GAIN, None);
    assert_eq!(
        d,
        Decision::Undetermined,
        "an exhausted block was floored: {d:?}"
    );
}

#[test]
fn an_exhausted_block_is_never_floored() {
    check_exhausted_not_floored(unresolved_block(|c| c.exhausted = c.unresolved));
}

validation::negative_control!(
    an_exhausted_block_is_never_floored,
    "the exhaustion unseen by the Floor read",
    expected = "an exhausted block was floored",
    check_exhausted_not_floored(unresolved_block(|_| {}))
);

/// Pass criterion, written before the run: below the floor, a block whose unresolved footprints are half exhausted and
/// half with no finite spread is Undetermined under a sea's gain, never Floor.
fn check_blind_not_floored(counts: Counts) {
    let d = below_floor(&counts, SEA_GAIN, None);
    assert_eq!(
        d,
        Decision::Undetermined,
        "a block of exhausted and unread footprints was floored: {d:?}"
    );
}

#[test]
fn a_block_of_exhausted_and_unread_footprints_is_never_floored() {
    check_blind_not_floored(unresolved_block(|c| {
        c.exhausted = c.unresolved / 2;
        c.unread = c.unresolved - c.exhausted;
    }));
}

validation::negative_control!(
    a_block_of_exhausted_and_unread_footprints_is_never_floored,
    "the unread half unseen: the median stands for the exhausted half alone",
    expected = "a block of exhausted and unread footprints was floored",
    check_blind_not_floored(unresolved_block(|c| c.exhausted = c.unresolved / 2))
);

/// Pass criterion, written before the run: below the floor, a block whose decode repeated is Collapsed under a sea's
/// gain, never Floor.
fn check_collapsed_not_floored(counts: Counts) {
    let d = below_floor(&counts, SEA_GAIN, None);
    assert_eq!(
        d,
        Decision::Collapsed,
        "a collapsed block was floored: {d:?}"
    );
}

#[test]
fn a_collapsed_block_is_never_floored() {
    check_collapsed_not_floored(unresolved_block(|c| c.repeat = c.footprints));
}

validation::negative_control!(
    a_collapsed_block_is_never_floored,
    "the repeats unseen by the Floor read",
    expected = "a collapsed block was floored",
    check_collapsed_not_floored(unresolved_block(|_| {}))
);

/// Pass criterion, written before the run: below the floor, an unresolved block with no structure whose box gained
/// area (`alpha_area` 0.5, so no-gain is out) and whose spread fell by 2 a level is not floored as noise.
fn check_noise_spread_guard(spread: f64) {
    let gain = Gain {
        area: Some(0.5),
        spread: Some(spread),
    };
    let d = below_floor(&unresolved_block(|_| {}), gain, None);
    assert_ne!(
        d,
        Decision::Floor,
        "noise whose spread fell was floored: {gain:?}"
    );
}

#[test]
fn noise_whose_spread_falls_is_not_floored() {
    check_noise_spread_guard(1.0);
}

validation::negative_control!(
    noise_whose_spread_falls_is_not_floored,
    "the spread held fixed",
    expected = "noise whose spread fell was floored",
    check_noise_spread_guard(0.0)
);

/// Pass criterion, written before the run: at N = 8, the level-1 child (1, 1) reads its box in the root at texels
/// 4..8 both ways. A line at column 5 of the root puts 4 structured footprints there; the child's own line, 8 tall,
/// has 8. So `alpha_area = log₂(4 · 4 / 8) = 1`.
fn check_box_offset(coarse: &QuadResolve) {
    let at = QuadAddress {
        level: 1,
        i: 1,
        j: 1,
    };
    let gain = Gain::of(&line(N, 2), at, coarse, QuadAddress::root()).unwrap();
    assert!(
        gain.area.is_some_and(|a| (a - 1.0).abs() < 1e-12),
        "the box was read at the wrong texels: {gain:?}"
    );
}

#[test]
fn the_box_is_the_child_s_own_quadrant() {
    check_box_offset(&line(N, 5));
}

validation::negative_control!(
    the_box_is_the_child_s_own_quadrant,
    "the line in the quadrant a (0, 0) offset reads",
    expected = "the box was read at the wrong texels",
    check_box_offset(&line(N, 1))
);

/// Pass criterion, written before the run: below the floor, a block every unresolved footprint of which has no finite
/// spread (all masked) is Undetermined under a gain the noise stop would floor (area gained, no spread to fall), never
/// Floor.
fn check_unread_not_floored(counts: Counts) {
    let gain = Gain {
        area: Some(0.5),
        spread: None,
    };
    let d = below_floor(&counts, gain, None);
    assert_eq!(
        d,
        Decision::Undetermined,
        "a block with no spread to read was floored: {d:?}"
    );
}

#[test]
fn a_block_with_no_spread_to_read_is_undetermined() {
    check_unread_not_floored(unresolved_block(|c| c.unread = c.unresolved));
}

validation::negative_control!(
    a_block_with_no_spread_to_read_is_undetermined,
    "the unread count dropped, as the median drops the spreads",
    expected = "a block with no spread to read was floored",
    check_unread_not_floored(unresolved_block(|_| {}))
);

/// Every footprint masked: copy 3 failed to decode, its shape NaN.
fn masked(n: usize) -> QuadResolve {
    resolve_of(n, 4, &|_, _| {
        let mut c = vec![copy([0.0, 0.0, 1.0], 0); 4];
        c[3] = CopyIn {
            n: [f32::NAN; 3],
            state: kernel::payload::STATE_DECODE_FAILED,
            ..c[3]
        };
        c
    })
}

/// Pass criterion, written before the run: a wholly masked field at the floor (8 px root, N = 8) stops at the root as
/// Undetermined: neither split to the cap nor floored.
fn check_masked_field(r: &QuadResolve) {
    let p = Policy {
        max_rel_depth: 4,
        ..policy(Floor::Trigger)
    };
    let t = tree(
        &[QuadAddress::root()],
        N,
        &|_| Held::Resolved(r),
        &on_root(8.0),
        &p,
    );
    assert!(
        t.leaves.len() == 1 && t.leaves[0].decision == Decision::Undetermined,
        "a masked field did not stop at the root as undetermined: {:?}",
        t.stops()
    );
}

#[test]
fn a_masked_field_stops_as_undetermined() {
    check_masked_field(&masked(N));
}

validation::negative_control!(
    a_masked_field_stops_as_undetermined,
    "a sea in the mask's place",
    expected = "a masked field did not stop at the root as undetermined",
    check_masked_field(&sea(N))
);

/// A sea whose copies' energies spread 20 times their spread at `t = 0`: every footprint untrusted.
fn untrusted_sea(n: usize) -> QuadResolve {
    let sea = sea(n);
    resolve_of(n, 4, &|x, y| {
        let p = sea.at(x, y).unwrap();
        (0..4)
            .map(|c| CopyIn {
                energy: [[-1.0, -1.1, -1.0, -1.0][c], [-1.0, -3.0, -1.0, -1.0][c]],
                ..copy(p.nominal, if c == 3 { p.class + 1 } else { p.class })
            })
            .collect()
    })
}

/// Pass criterion, written before the run: an untrusted sea at the floor (8 px root, N = 8) is refused the Floor at
/// level 1, where the gain is read over one span with no third scale, and stops as Floor at level 2, where both spans
/// agree; the four level-1 quads are listed as refused. A trusted sea floors at level 1 (`a_sea_past_the_floor_...`).
fn check_trust_tree(third_scale: bool) {
    let r = untrusted_sea(N);
    assert_eq!(r.counts.untrusted as usize, N * N);
    let p = Policy {
        max_rel_depth: 4,
        third_scale,
        ..policy(Floor::Trigger)
    };
    let held = |a: QuadAddress| {
        if a.level >= 0 {
            Held::Resolved(&r)
        } else {
            Held::Not
        }
    };
    let t = tree(&[QuadAddress::root()], N, &held, &on_root(8.0), &p);
    assert!(
        t.leaves
            .iter()
            .all(|l| l.decision == Decision::Floor && l.cell.level == 2),
        "an untrusted sea floored on two scales: {:?}",
        t.leaves
            .iter()
            .map(|l| (l.cell.level, l.decision))
            .collect::<Vec<_>>()
    );
    assert_eq!(t.refused_by_trust.len(), 4);
    assert!(t.refused_by_trust.iter().all(|a| a.level == 1));
}

#[test]
fn an_untrusted_block_floors_only_on_a_third_scale() {
    check_trust_tree(true);
}

validation::negative_control!(
    an_untrusted_block_floors_only_on_a_third_scale,
    "the trust rule off",
    expected = "an untrusted sea floored on two scales",
    check_trust_tree(false)
);

/// Pass criterion, written before the run: below the floor, an untrusted block whose two-level gain is a sea's but
/// whose one-level gain shows area and spread falling is not floored.
fn check_third_disagrees(third: Gain) {
    let counts = unresolved_block(|c| c.untrusted = c.footprints);
    let d = below_floor(&counts, SEA_GAIN, Some(third));
    assert_ne!(
        d,
        Decision::Floor,
        "a third scale that disagreed was overruled: {third:?}"
    );
}

#[test]
fn a_third_scale_that_disagrees_refuses_the_floor() {
    check_third_disagrees(Gain {
        area: Some(1.0),
        spread: Some(1.0),
    });
}

validation::negative_control!(
    a_third_scale_that_disagrees_refuses_the_floor,
    "a third scale that agrees",
    expected = "a third scale that disagreed was overruled",
    check_third_disagrees(SEA_GAIN)
);

/// A mask's edge: the left half's footprints masked (copy 3 failed to decode, its shape `shape`), the right half calm.
fn mask_edge(n: usize, shape: [f32; 3]) -> QuadResolve {
    resolve_of(n, 4, &|x, _| {
        let mut c = vec![copy([0.0, 0.0, 1.0], 0); 4];
        if x < n / 2 {
            c[3] = CopyIn {
                n: shape,
                state: kernel::payload::STATE_DECODE_FAILED,
                ..c[3]
            };
        }
        c
    })
}

/// Pass criterion, written before the run: a mask's edge at the floor (8 px root, N = 8), its unresolved footprints all
/// masked and the rest resolved, stops at the root as Undetermined: a block whose only unresolved footprints have no
/// spread is neither split nor floored.
fn check_mask_edge(r: &QuadResolve) {
    let p = Policy {
        max_rel_depth: 4,
        ..policy(Floor::Trigger)
    };
    let t = tree(
        &[QuadAddress::root()],
        N,
        &|_| Held::Resolved(r),
        &on_root(8.0),
        &p,
    );
    assert!(
        t.leaves.len() == 1 && t.leaves[0].decision == Decision::Undetermined,
        "a mask's edge did not stop at the root as undetermined: {:?}",
        t.stops()
    );
}

#[test]
fn a_mask_s_edge_stops_as_undetermined() {
    check_mask_edge(&mask_edge(N, [f32::NAN; 3]));
}

validation::negative_control!(
    a_mask_s_edge_stops_as_undetermined,
    "the masked copies given a finite shape, so their spread is read",
    expected = "a mask's edge did not stop at the root as undetermined",
    check_mask_edge(&mask_edge(N, [0.0, 0.0, 1.0]))
);

/// Pass criterion, written before the run: an untrusted sea at the floor (8 px root, N = 8) whose level-1 quads hold a
/// standing merge memory (their structured weight unchanged, as when a landing's `error_ratio` crosses the threshold)
/// is still refused the Floor at level 1 and floors at level 2: the memory never overrules a trust refusal.
fn check_memory_honours_trust(third_scale: bool) {
    let r = untrusted_sea(N);
    let p = Policy {
        max_rel_depth: 4,
        third_scale,
        ..policy(Floor::Trigger)
    };
    let held = |a: QuadAddress| {
        if a.level >= 0 {
            Held::Resolved(&r)
        } else {
            Held::Not
        }
    };
    let t = remembering(
        &[QuadAddress::root()],
        N,
        &held,
        &on_root(8.0),
        &p,
        &|a, _| a.level == 1,
        &|_| false,
    );
    assert!(
        t.floored_by_memory.is_empty()
            && t.leaves
                .iter()
                .all(|l| l.decision == Decision::Floor && l.cell.level == 2),
        "a merge memory overruled a trust refusal: floored by memory {:?}, leaves {:?}",
        t.floored_by_memory,
        t.leaves
            .iter()
            .map(|l| (l.cell.level, l.decision))
            .collect::<Vec<_>>()
    );
    assert_eq!(t.refused_by_trust.len(), 4);
}

#[test]
fn a_merge_memory_never_overrules_a_trust_refusal() {
    check_memory_honours_trust(true);
}

validation::negative_control!(
    a_merge_memory_never_overrules_a_trust_refusal,
    "the trust rule off: nothing refused, so level 1 floors",
    expected = "a merge memory overruled a trust refusal",
    check_memory_honours_trust(false)
);

// ---- The integration floor. ----------------------------------------------------------------------------------------

/// `r`'s copies, each with its separation at the regularised floor (`limited`) and drift-suspect (`suspect`) as asked.
fn marked(r: &QuadResolve, limited: bool, suspect: bool) -> QuadResolve {
    let n = r.n;
    resolve_of(n, 4, &|x, y| {
        let p = r.at(x, y).unwrap();
        (0..4)
            .map(|c| CopyIn {
                energy: [[-1.0, -1.1, -1.0, -1.0][c], [-1.0, -3.0, -1.0, -1.0][c]],
                suspect,
                steps: crate::quadtree::resolve::Steps {
                    floor_hits: u32::from(limited),
                    taken: 100,
                    ..Default::default()
                },
                ..copy(p.nominal, if c == 3 { p.class + 1 } else { p.class })
            })
            .collect()
    })
}

/// The tree of `r` held at every level from the root, at the floor (8 px root, N = 8), `MAX_REL_DEPTH` 4.
fn tree_of(r: &QuadResolve, p: &Policy) -> Tree {
    let held = |a: QuadAddress| {
        if a.level >= 0 {
            Held::Resolved(r)
        } else {
            Held::Not
        }
    };
    let p = Policy {
        max_rel_depth: 4,
        ..*p
    };
    tree(&[QuadAddress::root()], N, &held, &on_root(8.0), &p)
}

fn levels(t: &Tree) -> Vec<(i32, Decision)> {
    t.leaves
        .iter()
        .map(|l| (l.cell.level, l.decision))
        .collect()
}

/// Pass criterion, written before the run: an untrusted sea every copy of which hit the separation floor and drifts
/// suspect stops at level 1 as the integration floor, whose parent box agrees: read before the trust rule, which would
/// refuse level 1's Floor and stop it at level 2 (`an_untrusted_block_floors_only_on_a_third_scale`).
fn check_integration_floor(on: bool) {
    let r = marked(&sea(N), true, true);
    assert_eq!(r.counts.limited, r.counts.unresolved);
    let t = tree_of(
        &r,
        &Policy {
            integration_floor: on,
            ..policy(Floor::Trigger)
        },
    );
    assert!(
        t.leaves
            .iter()
            .all(|l| l.decision == Decision::IntegrationFloor && l.cell.level == 1),
        "an integration-limited sea did not stop at level 1 as the integration floor: {:?}",
        levels(&t)
    );
}

#[test]
fn an_integration_limited_block_stops_at_the_integration_floor() {
    check_integration_floor(true);
}

validation::negative_control!(
    an_integration_limited_block_stops_at_the_integration_floor,
    "the integration floor off",
    expected = "an integration-limited sea did not stop at level 1 as the integration floor",
    check_integration_floor(false)
);

/// Pass criterion, written before the run: a sea whose copies hit the separation floor but none of which drifts
/// suspect, or the reverse, is never at the integration floor: each share alone does not floor.
fn check_neither_alone(limited: bool, suspect: bool) {
    let t = tree_of(&marked(&sea(N), limited, suspect), &policy(Floor::Trigger));
    assert!(
        !t.leaves
            .iter()
            .any(|l| l.decision == Decision::IntegrationFloor),
        "a sea with one of the two signals stopped at the integration floor: {:?}",
        levels(&t)
    );
}

#[test]
fn one_signal_alone_is_not_the_integration_floor() {
    check_neither_alone(true, false);
    check_neither_alone(false, true);
}

validation::negative_control!(
    one_signal_alone_is_not_the_integration_floor,
    "both signals",
    expected = "a sea with one of the two signals stopped at the integration floor",
    check_neither_alone(true, true)
);

/// The decision of an integration-limited block at level 2, below the floor, its gain a sea's, `persists` as given.
fn limited_block(counts: &Counts, persists: bool, camera: &Camera) -> Decision {
    decide_in(
        counts,
        2,
        N,
        camera,
        &policy(Floor::Trigger),
        &Read {
            seen: true,
            gain: Some(SEA_GAIN),
            third: Some(SEA_GAIN),
            persists,
        },
    )
}

fn limited_counts(c: &mut Counts) {
    c.limited = c.unresolved;
    c.suspect = c.unresolved;
}

/// Pass criterion, written before the run: an integration-limited block whose box in its parent is not limited is not at
/// the integration floor (it floors on its sea's gain instead): the floor waits for the signal to persist a level.
fn check_persistence(persists: bool) {
    let d = limited_block(&unresolved_block(limited_counts), persists, &on_root(8.0));
    assert_ne!(
        d,
        Decision::IntegrationFloor,
        "a block whose parent box is not limited stopped at the integration floor"
    );
}

#[test]
fn the_integration_floor_waits_a_level() {
    check_persistence(false);
}

validation::negative_control!(
    the_integration_floor_waits_a_level,
    "the parent's box agreeing",
    expected = "a block whose parent box is not limited stopped at the integration floor",
    check_persistence(true)
);

/// Pass criterion, written before the run: a limited block every unresolved footprint of which ran out of steps is
/// Undetermined, never the integration floor: its remedy is a finer step.
fn check_exhausted_not_floor(exhausted: bool) {
    let c = unresolved_block(if exhausted {
        |c| {
            limited_counts(c);
            c.exhausted = c.unresolved;
        }
    } else {
        limited_counts
    });
    let d = limited_block(&c, true, &on_root(8.0));
    assert_eq!(
        d,
        Decision::Undetermined,
        "a block out of steps was not undetermined"
    );
}

#[test]
fn an_exhausted_block_is_undetermined_not_at_the_integration_floor() {
    check_exhausted_not_floor(true);
}

validation::negative_control!(
    an_exhausted_block_is_undetermined_not_at_the_integration_floor,
    "no copy out of steps",
    expected = "a block out of steps was not undetermined",
    check_exhausted_not_floor(false)
);

/// Pass criterion, written before the run: in view above the screen floor under the trigger the camera splits an
/// integration-limited block; under the veto the floor stops it there.
fn check_camera_first(floor: Floor) {
    let c = unresolved_block(limited_counts);
    let d = decide_in(
        &c,
        2,
        N,
        &on_root(4096.0),
        &policy(floor),
        &Read {
            seen: true,
            gain: Some(SEA_GAIN),
            third: Some(SEA_GAIN),
            persists: true,
        },
    );
    assert_eq!(
        d,
        Decision::Split,
        "the camera did not split a block above the floor"
    );
}

#[test]
fn above_the_screen_floor_the_camera_splits_first() {
    check_camera_first(Floor::Trigger);
}

validation::negative_control!(
    above_the_screen_floor_the_camera_splits_first,
    "the veto",
    expected = "the camera did not split a block above the floor",
    check_camera_first(Floor::Veto)
);

// ---- The 2:1 balance. ----------------------------------------------------------------------------------------------

/// The point the balance field refines toward: just below and left of the root's centre.
const DEEP: [f64; 2] = [0.5 - 1e-9, 0.5 - 1e-9];

/// The balance field: one unresolved footprint over [`DEEP`] in each quad holding it (`root` at the root, where it is
/// the footprint below and left of the centre, `deep` below it, where it is the top right one), `away` everywhere else.
fn balance_field<'a>(
    root: &'a QuadResolve,
    deep: &'a QuadResolve,
    away: &'a QuadResolve,
) -> impl Fn(QuadAddress) -> Held<'a> {
    move |a: QuadAddress| {
        let r = a.rect();
        if a.level < 0 {
            Held::Not
        } else if a.level == 0 {
            Held::Resolved(root)
        } else if r[0] <= DEEP[0] && DEEP[0] < r[2] && r[1] <= DEEP[1] && DEEP[1] < r[3] {
            Held::Resolved(deep)
        } else {
            Held::Resolved(away)
        }
    }
}

/// The edge-adjacent pairs of `t`'s seen leaves more than one level apart, by every pair's rectangles. Don't walk the
/// address lattice here: the balance does, and a check sharing its walk would share its faults.
fn level_gaps(t: &Tree) -> usize {
    let cells: Vec<QuadAddress> = t.leaves.iter().filter(|l| l.seen).map(|l| l.cell).collect();
    let mut gaps = 0;
    for (k, a) in cells.iter().enumerate() {
        for b in &cells[k + 1..] {
            let (ra, rb) = (a.rect(), b.rect());
            let overlap = |lo0: f64, hi0: f64, lo1: f64, hi1: f64| hi0.min(hi1) > lo0.max(lo1);
            let beside = ((ra[2] == rb[0] || rb[2] == ra[0])
                && overlap(ra[1], ra[3], rb[1], rb[3]))
                || ((ra[3] == rb[1] || rb[3] == ra[1]) && overlap(ra[0], ra[2], rb[0], rb[2]));
            gaps += usize::from(beside && (a.level - b.level).abs() > 1);
        }
    }
    gaps
}

fn balance_policy(balance: bool, grain: usize) -> Policy {
    Policy {
        max_rel_depth: 4,
        balance,
        grain,
        ..no_stop()
    }
}

/// Pass criterion, written before the run: the field refines to level 4 at the root's centre beside level-1 leaves; with
/// the balance on, no two edge-adjacent leaves are more than one level apart, and the balance made quads, each a child of
/// a `BalanceForced` or criterion-split node. At half a quad's grain (the shipped quad's case) the same holds, and some
/// leaf is a quadrant drawn from its quad, so the arm reads quadrant leaves.
fn check_balanced(balance: bool, grain: usize) {
    let (root, deep, calm) = (
        one_unresolved(N, (N / 2 - 1, N / 2 - 1)),
        one_unresolved(N, (N - 1, N - 1)),
        calm(N),
    );
    let t = tree(
        &[QuadAddress::root()],
        N,
        &balance_field(&root, &deep, &calm),
        &on_root(8.0),
        &balance_policy(balance, grain),
    );
    assert_eq!(t.finest(), Some(4));
    if grain < N {
        assert!(t.leaves.iter().any(|l| l.cell != l.from));
    }
    assert_eq!(
        level_gaps(&t),
        0,
        "two leaves more than a level apart: {:?}",
        levels(&t)
    );
    assert!(!t.balance_forced.is_empty());
    assert!(t
        .nodes
        .iter()
        .any(|n| n.decision == Decision::BalanceForced));
    for a in &t.balance_forced {
        let p = a.parent().unwrap();
        assert!(t
            .nodes
            .iter()
            .any(|n| n.address == p && n.decision.splits()));
    }
}

#[test]
fn the_balance_leaves_no_leaf_two_levels_from_a_neighbour() {
    check_balanced(true, N);
    check_balanced(true, N / 2);
}

validation::negative_control!(
    the_balance_leaves_no_leaf_two_levels_from_a_neighbour,
    "the balance off",
    expected = "two leaves more than a level apart",
    check_balanced(false, N)
);

#[test]
fn the_balance_holds_on_quadrant_leaves() {
    check_balanced(true, N / 2);
}

validation::negative_control!(
    the_balance_holds_on_quadrant_leaves,
    "the balance off",
    expected = "two leaves more than a level apart",
    check_balanced(false, N / 2)
);

/// Pass criterion, written before the run: where the coarse neighbours are masked (Undetermined, a terminal stop) the
/// balance does not split them: the three level-1 quads off the deep point stay Undetermined leaves and the level gaps
/// stay. A calm neighbour in their place is split.
fn check_terminal_kept(away: &QuadResolve) {
    let (root, deep) = (
        one_unresolved(N, (N / 2 - 1, N / 2 - 1)),
        one_unresolved(N, (N - 1, N - 1)),
    );
    let t = tree(
        &[QuadAddress::root()],
        N,
        &balance_field(&root, &deep, away),
        &on_root(8.0),
        &balance_policy(true, N),
    );
    let whole_level_1 = t
        .leaves
        .iter()
        .filter(|l| l.cell.level == 1 && l.decision == Decision::Undetermined)
        .count();
    assert!(
        whole_level_1 == 3 && level_gaps(&t) > 0,
        "the balance split a terminal stop: {:?}",
        levels(&t)
    );
}

#[test]
fn the_balance_never_splits_a_terminal_stop() {
    check_terminal_kept(&masked(N));
}

validation::negative_control!(
    the_balance_never_splits_a_terminal_stop,
    "a calm neighbour in the masked one's place",
    expected = "the balance split a terminal stop",
    check_terminal_kept(&calm(N))
);
