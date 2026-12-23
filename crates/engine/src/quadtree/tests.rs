//! The quad's mappings and its samples. Pass criteria, written before the runs:
//!
//! - Texel centres: at `N = 16` texel `(0, 0)` is at quad UV `(1/32, 1/32)` and `(15, 15)` at `(31/32, 31/32)`, `y` up,
//!   exactly; the plane point of every texel is `first_slice::Quad::at`'s, bit for bit. Control: corners in place of centres.
//! - Texel ↔ UV: `uv_to_texel(texel_uv(x, y)) = (x, y)` for every texel at `N ∈ {1, 16, 17, 256}`, and a UV outside
//!   `[0, 1)` is no texel. Control: a texel lookup that rounds in place of flooring.
//! - Plane ↔ UV: `uv_to_plane` and `plane_to_uv` invert each other to within 1e-12 on a grid of UVs at levels 0, 1, 3
//!   and 20; the level-1 cell `(1, 0)` has the rectangle `[½, 0, 1, ½]`. Control: a UV that forgets the cell's size.
//! - `N` does not move the quad: the rectangle is equal, bit for bit, at `N ∈ {16, 32, 64, 128, 256}`, and the first
//!   and last texels' cells reach its corners to within 1e-15. Control: a quad whose rectangle follows `N`.
//! - View ↔ plane: the view of the anchor itself is the identity; a pan by a quarter of the anchor's side moves the
//!   origin by a quarter; a zoom to half the side shows the plane's `[¼, ¾]` in each axis; a tilt, a rotation, a slice
//!   moved off the plane and a flip are no view; `view_to_plane` and `plane_to_view` invert each other to within
//!   1e-12. Control: a zoom that scales about the corner in place of the centre.
//! - A pan or a zoom of the view moves the quad on the figure and leaves its samples' latent points unchanged. Control:
//!   a quad re-anchored on the view, whose samples follow it.
//! - A child quad's field is the matching block of the root's at twice the resolution, bit for bit (outcomes): the
//!   quad's samples are the engine's. Control: the neighbouring block.
//!
//! The grid (`grid`), criteria fixed before the runs:
//!
//! - The grid tiles the view: for views at levels 0 to 3 (an exact one, one a rounding past a seam, one a hair
//!   past, one off the root into negative cells, a wide one) the cells' rectangles are pairwise disjoint (each shared
//!   edge equal bit for bit, the areas sum to the union's exactly), the union holds the view to within `1e-9` of a cell,
//!   and every cell overlaps the view by more than `1e-9` of a cell: no gap, no overlap, no quad nothing shows. An edge
//!   `1e-12` past a seam adds no cell and one `1e-6` past adds one. Controls: a cover that drops its last column (a
//!   gap), a list with one cell twice (an overlap), a cover that rounds up a view's edge on a seam (a quad nothing
//!   shows).
//! - A view wider than the cap is the block of at most `max` cells around its centre: at most `max` cells, the centre's
//!   cell among them, the block's rectangle inside the view's cells. Control: a cover that ignores the cap.
//! - Texel centres of neighbouring quads are one lattice: for a 3 × 2 block at level 1 from a negative column, with `N` of
//!   4 and 5, quad texel `(x, y)` of cell `(cx, cy)` is the point `origin + (cx·N + x + ½)·side/N`, within 1e-12, so the
//!   step across a seam is the step inside a quad; and the picture of the quads' real fields is, outcome for outcome,
//!   the one field of the grid's rectangle at `nx·N × ny·N` samples. Controls: texels at the quad's corners; a
//!   picture with its rows of quads swapped.
//! - A pan by one quad width of a 3 × 3 view reuses the six overlapping quads: the backend is entered for the three new
//!   ones alone and the six held bodies are the ones first computed, bit for bit. Control: a lister that ignores
//!   the cache.
//! - Quads are listed nearest the view's centre first: each quad's centre is no nearer the view's than the one before,
//!   the first is the cell holding the centre, and what is computed after a pan is in that order. Control: row-major
//!   order.
//! - The picture of a block with quads missing has each present quad's block in place and a blank (the default
//!   outcome, the masses of a present record) elsewhere, none where nothing is present. Control: blank records with
//!   no masses.
//!
//! The quadtree and the level choice, criteria fixed before the runs:
//!
//! - Parent and children: for cells at levels -4 to 24 (columns and rows negative, zero, large), `parent` of each of
//!   `children` is the cell, the four rectangles are pairwise disjoint and their union is the cell's rectangle bit for
//!   bit, and `ancestor_at` over k levels is `parent` k times. At the finest level there are no children and at the
//!   coarsest no parent. Control: a list whose second child is the first again.
//! - The frame at signed levels: level -2's cell (0, 0) is `[0, 0, 4, 4]` and holds the root; level -1's cell (-1, 0) is
//!   `[-2, 0, 0, 2]`; at levels -30 and 30 every window is finite and `plane_to_uv` and `uv_to_plane` invert each other
//!   to within 1e-12. Control: a window that treats a negative level as its magnitude.
//! - The level from the screen, band `[512, 1280)` points: a zoom of 16 octaves in steps of 1/16 octave, each from the
//!   level before, keeps the quad's size in the band at every step, never lowers the level, and changes it between 15
//!   and 17 times; a root of 1000 points with no level before it is level 0, 400 points is level -1, 5000 is level 2; a
//!   root with no size keeps the level. A zoom jittering by ±10 % about a quad of 1280 points (the band's top edge) changes
//!   the level 0 times, over 2000 steps of a fixed pseudo-random sequence. Controls: a band of exactly one octave changes the level under that jitter; a rule that
//!   re-derives the level from scratch each step does too; a band narrower than an octave is refused.
//!
//! The quad cache (`cache`):
//!
//! - A hit returns the stored body it was given, bit for bit (outcomes, records, and the three payload buffers' bytes),
//!   and the pass that made it is not run again: a lookup computes nothing. Control: a lookup that flips one bit of one
//!   word.
//! - A key differing in any one field misses and leaves the entry it differs from held: each sim-key field that can
//!   differ (chart mapping, plane, slice, lock, links, integrator, kernel variant, horizon, escape), the address and
//!   `N`; two anchors differing only in their window share one entry (the window is the address's). Controls: a cache
//!   that ignores the sim key, the address or `N`.
//! - Eviction under a budget of exactly three quads: after a, b, c are held and a is looked up, inserting d evicts b
//!   (then c), the bytes held never pass the budget, a quad larger than the budget is not kept. Controls: a lookup that
//!   does not renew a quad; an eviction that takes the newest.
//! - A body that is not `N × N` samples is never kept, and a pass cancelled before it finished delivers no body, so
//!   it leaves no entry. Control: a cache that keeps a partial body.
//!
//! The planner and the stand-in (`planner`), criteria fixed before the runs:
//!
//! - Priority: over a view `[0, 0, 1, 1]` with wanted level-1 cells (0,0), (1,0) carrying complexity 1, (0,1), (1,1) and
//!   (2,0) (a margin cell, none of it visible), `P_quad = 10·visible + 2 + 3·complexity + w_f/(1 + (d/r_f)²)` ranks
//!   them (1,0), (0,0), (0,1), (1,1), (2,0): the three equal ones by row then column. With `w_f = 0` the pointer moves
//!   nothing. Controls: the weights ignored (by index); a pointer that moves the order at `w_f = 0`.
//! - Foveation on, the pointer at a corner of a 4 × 4 view: the first 4 submissions cover the four cells nearest it, the
//!   first being the finest quad under it; the camera moving, the finest request is at the screen's level `L` and none
//!   is below `L − 2`, those far from the pointer below `L`; at rest every request is at `L`. Off, the first 4 are the four central cells. Controls: priority
//!   by index; the pointer used with foveation off; the drop kept at rest.
//! - No pointer: the rank equals `Grid::centre_first` of the view's centre, for aligned and unaligned views. A pointer
//!   that has left (`None`) is the centre within the one plan. Controls: a pointer kept from the plan before.
//! - Stale jobs: a jump leaves jobs whose quad nothing wants; exactly those are cancelled, the rest kept and not
//!   submitted again. Control: a plan with its cancels dropped.
//! - Limits: over 1000 seeded random cameras, wanted sets and jobs in flight, jobs kept plus submitted is at most `K`
//!   and the submissions of a plan at most the budget. Control: a plan whose limit is ignored.
//! - The stand-in: a job of address `a` is delivered at exactly the `base + hash(a) % spread`-th poll after it was
//!   submitted, never before; two runs of one request log give one delivery log; a cancelled job is never delivered; a
//!   body is `n × n` with a class from the address and a checker over the texels; its cache key is never a real quad's.
//!   Controls: a source with no delay; a stand-in key built as a real one.
//!
//! The cache's pins and ancestors, and the draw list (`draw`), criteria fixed before the runs:
//!
//! - Pins: on a budget of three quads, a pinned quad and its pinned ancestor are still held after 1000 inserts of
//!   other quads; the unpinned ones are not. Control: a cache that evicts pinned quads as the rest.
//! - Cost: with costs equal the victim is the least recently used; a quad of cost 10 inserted first outlives, on a
//!   budget of three quads, three cost-1 quads inserted after it. Control: a cache that ignores cost evicts it.
//! - Nearest ancestor: of a cell with its parent and its root held, the parent; with only the root held, the root; with
//!   none held, none; the finer cell itself is never its own ancestor. Control: the coarsest held ancestor.
//! - Draw list: a held cell is drawn whole and fresh; a missing cell with a held ancestor two levels up is drawn from
//!   that ancestor with the `uv` of its place in it (the quarter of a quarter) and marked stale, before the fresh draws;
//!   a missing cell with no ancestor is not drawn; the cells' uv rectangles of one ancestor tile it exactly. Controls:
//!   an ancestor drawn whole into the cell; stale draws after the fresh ones.
//! - The filled picture: a cell shown from an ancestor is a block of that ancestor's texels repeated: on a 2 × 1 grid
//!   with the left cell held and the right shown from the quarter of an ancestor at its texel (1, 2), the right block is
//!   all that texel's outcome and the left is its own quad. Control: the part's rectangle ignored (the ancestor copied
//!   whole), which makes the block the ancestor's own texels.
//!
//! The quad states (`state`), criteria fixed before the runs:
//!
//! - The planner, a source and the cache, driven through scripted camera paths (a fill, a zoom in past a budget of six
//!   quads, a jump away, a return, a pan), move a quad only along the table: every `(state, event, state)` observed is
//!   in [`MOVES`], and every move of [`MOVES`] is observed in some path, so the table is equal to what the planner and
//!   the cache do. Over every `(state, event)` pair, `after` gives exactly the table's targets. Controls: the table
//!   missing any one of its moves is rejected, and so is the table with a move added that nothing does.

use super::cache::{Cost, QuadCache, QuadKey};
use crate::contract::keys::SimKey;
use crate::contract::sim_config::{ChartId, KernelVariant, Mapping, Stepper};
use crate::field::{Cancel, FieldError, NO_STEPS};
use crate::field_service::Body;

use super::{Quad, QuadAddress, ViewMap};
use crate::contract::sim_config::{Horizon, Plane, SimConfig, Window};
use crate::field::{Cpu, Field, FieldBackend, Outcome, Stored};
use crate::first_slice::Quad as SliceQuad;
use kernel::chart::Latent;

const RESOLUTIONS: [usize; 5] = [16, 32, 64, 128, 256];

fn same(a: [f64; 2], b: [f64; 2], tol: f64, what: &str) {
    for k in 0..2 {
        assert!(
            (a[k] - b[k]).abs() <= tol,
            "{what}: {a:?} is not {b:?} (axis {k})"
        );
    }
}

fn anchor_plane() -> Plane {
    let e = |k: usize| core::array::from_fn(|i| if i == k { 1.0 } else { 0.0 });
    Plane {
        z0: [0.0; 8],
        q1: e(0),
        q2: e(1),
    }
}

fn sim(horizon: f64) -> SimConfig {
    let e = |k: usize| core::array::from_fn(|i| if i == k { 1.0f32 } else { 0.0 });
    let quad = SliceQuad {
        chart: Latent {
            z0: [0.0; 8],
            q1: e(0),
            q2: e(1),
        },
        window: Window::SQUARE,
        size: [1, 1],
    };
    SimConfig {
        horizon: Horizon::at(horizon),
        ..quad.sim_key()
    }
}

/// The latent point of the plane point `p` of `plane`.
fn latent(plane: &Plane, p: [f64; 2]) -> [f64; 8] {
    core::array::from_fn(|k| {
        plane.z0[k] + (2.0 * p[0] - 1.0) * plane.q1[k] + (2.0 * p[1] - 1.0) * plane.q2[k]
    })
}

// ---- Texel centres. ------------------------------------------------------------------------------------------------

fn check_centres(centre: &dyn Fn(&Quad, usize, usize) -> [f64; 2]) {
    let quad = Quad::root(16);
    same(
        centre(&quad, 0, 0),
        [1.0 / 32.0, 1.0 / 32.0],
        0.0,
        "texel (0, 0)",
    );
    same(
        centre(&quad, 15, 15),
        [31.0 / 32.0, 31.0 / 32.0],
        0.0,
        "texel (15, 15)",
    );
    same(
        centre(&quad, 3, 12),
        [7.0 / 32.0, 25.0 / 32.0],
        0.0,
        "texel (3, 12), y up",
    );
    let slice = SliceQuad {
        chart: Latent {
            z0: [0.0f32; 8],
            q1: [0.0; 8],
            q2: [0.0; 8],
        },
        window: quad.address.window(),
        size: quad.size(),
    };
    for (x, y) in [(0, 0), (5, 9), (15, 15)] {
        let want = slice.at(x as i64, y as i64);
        assert_eq!(
            quad.uv_to_plane(centre(&quad, x, y)),
            want,
            "texel ({x}, {y}) is not the engine's sample"
        );
    }
}

#[test]
fn texels_are_simulated_at_their_centres() {
    check_centres(&|t, x, y| t.texel_uv(x, y));
}

#[cfg(feature = "controls")]
validation::negative_control!(
    texels_are_simulated_at_their_centres,
    "a texel at its corner is not the engine's sample",
    expected = "texel (0, 0)",
    check_centres(&|t, x, y| [x, y].map(|k| k as f64 / t.n as f64))
);

// ---- Texel ↔ UV. ---------------------------------------------------------------------------------------------------

type TexelOf = dyn Fn(&Quad, [f64; 2]) -> Option<[usize; 2]>;

fn check_texel_round_trip(texel_of: &TexelOf) {
    for n in [1, 16, 17, 256] {
        let quad = Quad::root(n);
        for y in 0..n {
            for x in 0..n {
                assert_eq!(
                    texel_of(&quad, quad.texel_uv(x, y)),
                    Some([x, y]),
                    "texel ({x}, {y}) of {n} does not round trip"
                );
            }
        }
        for outside in [[-0.001, 0.5], [0.5, 1.0], [1.5, 0.5], [0.5, -1e-12]] {
            assert_eq!(
                texel_of(&quad, outside),
                None,
                "{outside:?} is no texel of {n}"
            );
        }
    }
}

#[test]
fn texel_and_uv_round_trip() {
    check_texel_round_trip(&|t, uv| t.uv_to_texel(uv));
}

#[cfg(feature = "controls")]
validation::negative_control!(
    texel_and_uv_round_trip,
    "a texel lookup that rounds finds the next texel",
    expected = "does not round trip",
    check_texel_round_trip(&|t, uv| {
        let n = t.n as f64;
        let [x, y] = uv.map(|c| (c * n).round());
        Some([x as usize, y as usize])
    })
);

// ---- Plane ↔ UV. ---------------------------------------------------------------------------------------------------

fn check_plane_uv(plane_to_uv: &dyn Fn(&Quad, [f64; 2]) -> [f64; 2]) {
    for address in [
        QuadAddress::root(),
        QuadAddress {
            level: 1,
            i: 1,
            j: 0,
        },
        QuadAddress {
            level: 3,
            i: 5,
            j: 2,
        },
        QuadAddress {
            level: 20,
            i: 600_000,
            j: 12_345,
        },
    ] {
        let quad = Quad { address, n: 8 };
        for a in 0..=4 {
            for b in 0..=4 {
                let uv = [f64::from(a) / 4.0, f64::from(b) / 4.0];
                let back = plane_to_uv(&quad, quad.uv_to_plane(uv));
                same(back, uv, 1e-12, &format!("{address} uv {uv:?}"));
            }
        }
    }
    let cell = QuadAddress {
        level: 1,
        i: 1,
        j: 0,
    };
    assert_eq!(
        cell.rect(),
        [0.5, 0.0, 1.0, 0.5],
        "the cell 1/1/0's rectangle"
    );
    assert!(
        cell.is_valid()
            && !QuadAddress {
                level: 1,
                i: 2,
                j: 0
            }
            .is_valid()
    );
}

#[test]
fn plane_and_uv_round_trip() {
    check_plane_uv(&|t, p| t.plane_to_uv(p));
}

#[cfg(feature = "controls")]
validation::negative_control!(
    plane_and_uv_round_trip,
    "a UV that forgets the cell's size does not invert the plane point",
    expected = "uv",
    check_plane_uv(&|t, p| {
        let w = t.address.window();
        [0, 1].map(|k| (p[k] - w.centre[k]) / w.half[k] / 2.0 + 0.5 * w.half[k])
    })
);

// ---- N does not move the quad. -------------------------------------------------------------------------------------

fn check_extent(
    rect_of: &dyn Fn(usize) -> [f64; 4],
    sample_of: &dyn Fn(usize, usize, usize) -> [f64; 2],
) {
    let want = rect_of(RESOLUTIONS[0]);
    for n in RESOLUTIONS {
        assert_eq!(rect_of(n), want, "the rectangle at N = {n}");
    }
    for n in RESOLUTIONS {
        let size = [want[2] - want[0], want[3] - want[1]];
        let half_texel = [size[0] / (2 * n) as f64, size[1] / (2 * n) as f64];
        let first = sample_of(n, 0, 0);
        let last = sample_of(n, n - 1, n - 1);
        same(
            [first[0] - half_texel[0], first[1] - half_texel[1]],
            [want[0], want[1]],
            1e-15,
            &format!("the first texel's corner at N = {n}"),
        );
        same(
            [last[0] + half_texel[0], last[1] + half_texel[1]],
            [want[2], want[3]],
            1e-15,
            &format!("the last texel's corner at N = {n}"),
        );
    }
}

#[test]
fn changing_n_keeps_the_rectangle() {
    for address in [
        QuadAddress::root(),
        QuadAddress {
            level: 2,
            i: 3,
            j: 1,
        },
    ] {
        check_extent(&|n| Quad { address, n }.rect(), &|n, x, y| {
            Quad { address, n }.sample(x, y)
        });
    }
}

#[cfg(feature = "controls")]
validation::negative_control!(
    changing_n_keeps_the_rectangle,
    "a quad whose rectangle follows N moves with it",
    expected = "the rectangle at N",
    check_extent(
        &|n| {
            let side = n as f64 / 16.0;
            [0.0, 0.0, side, side]
        },
        &|_, _, _| [0.0, 0.0]
    )
);

// ---- The view. -----------------------------------------------------------------------------------------------------

fn panned(by: [f64; 2]) -> Plane {
    let mut p = anchor_plane();
    // A quarter of the side is half a quarter of `2·q`: `z₀` moves by `2·by·q`.
    p.z0[0] += 2.0 * by[0];
    p.z0[1] += 2.0 * by[1];
    p
}

fn zoomed(k: f64) -> Plane {
    let mut p = anchor_plane();
    for i in 0..8 {
        p.q1[i] *= k;
        p.q2[i] *= k;
    }
    p
}

fn check_view(view_of: &dyn Fn(&Plane, &Plane) -> Option<ViewMap>) {
    let a = anchor_plane();
    let id = view_of(&a, &a).expect("the anchor's own view");
    same(id.origin, [0.0, 0.0], 1e-15, "the identity's origin");
    same(id.scale, [1.0, 1.0], 1e-15, "the identity's scale");

    let pan = view_of(&a, &panned([0.25, -0.125])).expect("a pan");
    same(pan.origin, [0.25, -0.125], 1e-12, "a pan's origin");
    same(pan.scale, [1.0, 1.0], 1e-12, "a pan's scale");

    let zoom = view_of(&a, &zoomed(0.5)).expect("a zoom");
    same(
        zoom.view_to_plane([0.0, 0.0]),
        [0.25, 0.25],
        1e-12,
        "a zoom's lower corner",
    );
    same(
        zoom.view_to_plane([1.0, 1.0]),
        [0.75, 0.75],
        1e-12,
        "a zoom's upper corner",
    );

    for map in [id, pan, zoom] {
        for st in [[0.0, 0.0], [0.3, 0.9], [1.0, 1.0]] {
            same(
                map.plane_to_view(map.view_to_plane(st)),
                st,
                1e-12,
                "view to plane and back",
            );
        }
    }

    let mut tilt = anchor_plane();
    tilt.q1[2] = 0.3;
    let mut rotated = anchor_plane();
    (rotated.q1[0], rotated.q1[1]) = (0.0, 1.0);
    (rotated.q2[0], rotated.q2[1]) = (-1.0, 0.0);
    let mut off = anchor_plane();
    off.z0[2] = 0.1;
    let mut flipped = anchor_plane();
    flipped.q1[0] = -1.0;
    for (name, plane) in [
        ("a tilt", tilt),
        ("a rotation", rotated),
        ("a moved slice", off),
        ("a flip", flipped),
    ] {
        assert!(
            view_of(&a, &plane).is_none(),
            "{name} is no view of the anchor"
        );
    }
}

#[test]
fn the_view_is_an_affine_map_of_the_plane() {
    check_view(&|a, v| ViewMap::between(a, v));
}

#[cfg(feature = "controls")]
validation::negative_control!(
    the_view_is_an_affine_map_of_the_plane,
    "a zoom about the corner in place of the centre shows the wrong part of the plane",
    expected = "a zoom's lower corner",
    check_view(&|a, v| {
        ViewMap::between(a, v).map(|m| ViewMap {
            origin: if m.scale == [1.0, 1.0] {
                m.origin
            } else {
                [0.0, 0.0]
            },
            scale: m.scale,
        })
    })
);

// ---- The view moves the quad and not its samples. -------------------------------------------------------------------

fn check_samples_stay(quad_of: &dyn Fn(&Plane, &Plane) -> (Plane, Quad)) {
    let anchor = anchor_plane();
    let base = quad_of(&anchor, &anchor);
    let samples = |(plane, quad): &(Plane, Quad)| {
        [(0, 0), (7, 3), (15, 15)].map(|(x, y)| latent(plane, quad.sample(x, y)))
    };
    let on_screen = |view: &Plane, quad: &Quad| {
        ViewMap::between(&anchor, view)
            .expect("a pan and zoom")
            .rect_in_view(quad.rect())
    };
    for view in [panned([0.25, 0.125]), zoomed(0.5), zoomed(2.0)] {
        let moved = quad_of(&anchor, &view);
        assert_eq!(
            samples(&moved),
            samples(&base),
            "the view changed the quad's samples"
        );
        assert_ne!(
            on_screen(&view, &moved.1),
            on_screen(&anchor, &base.1),
            "the view did not move the quad on the figure"
        );
    }
}

#[test]
fn a_pan_or_zoom_moves_the_quad_and_not_its_samples() {
    check_samples_stay(&|anchor, _view| (anchor.clone(), Quad::root(16)));
}

#[cfg(feature = "controls")]
validation::negative_control!(
    a_pan_or_zoom_moves_the_quad_and_not_its_samples,
    "a quad anchored on the view has its samples follow the view",
    expected = "the view changed the quad's samples",
    check_samples_stay(&|_anchor, view| (view.clone(), Quad::root(16)))
);

// ---- The quad's samples are the engine's. --------------------------------------------------------------------------

fn block(field: &Field, at: [usize; 2], n: usize) -> Vec<Outcome> {
    (0..n)
        .flat_map(|y| (0..n).map(move |x| field.at(at[0] + x, at[1] + y)))
        .collect()
}

fn check_child_is_a_block(child: QuadAddress) {
    let n = 4;
    let anchor = sim(4.0);
    let root = Cpu
        .field(&Quad::root(2 * n).sim(&anchor), [2 * n; 2])
        .expect("the root");
    let quad = Quad { address: child, n };
    let field = Cpu
        .field(&quad.sim(&anchor), quad.size())
        .expect("the child");
    let at = [n, 0];
    assert_eq!(
        field.outcomes,
        block(&root, at, n),
        "the child quad 1/1/0 is not the root's block at twice the resolution"
    );
}

#[test]
fn a_child_quad_is_a_block_of_the_root_at_twice_the_resolution() {
    check_child_is_a_block(QuadAddress {
        level: 1,
        i: 1,
        j: 0,
    });
}

#[cfg(feature = "controls")]
validation::negative_control!(
    a_child_quad_is_a_block_of_the_root_at_twice_the_resolution,
    "the neighbouring cell is not the root's block",
    expected = "is not the root's block",
    check_child_is_a_block(QuadAddress {
        level: 1,
        i: 0,
        j: 0
    })
);

// ---- The cache. ----------------------------------------------------------------------------------------------------

/// A whole quad of `n × n` outcomes, no records: the cheapest body the cache holds, `n² · 8` bytes.
fn outcomes_body(n: usize) -> Body {
    Body::Outcomes {
        field: Field {
            size: [n; 2],
            outcomes: vec![Outcome::default(); n * n],
        },
        why: FieldError::NoRecords,
    }
}

/// The key of `quad` under `anchor`, computed on the CPU.
fn cpu_key(anchor: &SimConfig, quad: &Quad) -> QuadKey {
    QuadKey::from(anchor, quad, Source::cpu())
}

fn key_of(address: QuadAddress, n: usize) -> QuadKey {
    cpu_key(&sim(2.0), &Quad { address, n })
}

fn cell(i: i32) -> QuadAddress {
    QuadAddress { level: 2, i, j: 0 }
}

/// The body as the payload's buffers hold it, bit for bit.
fn words(body: &Body) -> Vec<u8> {
    match body {
        Body::Stored(s) => {
            let b = s.bytes();
            [b.simstate, b.word, b.ic].concat()
        }
        Body::Outcomes { .. } => Vec::new(),
    }
}

/// A counting backend: `computes` is how many passes it was entered for.
struct Counting(std::sync::atomic::AtomicUsize);

impl FieldBackend for Counting {
    fn field(&self, sim: &SimConfig, size: [usize; 2]) -> Result<Field, crate::field::FieldError> {
        Cpu.field(sim, size)
    }

    fn stored(
        &self,
        sim: &SimConfig,
        size: [usize; 2],
    ) -> Result<crate::field::Stored, crate::field::FieldError> {
        self.0.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        Cpu.stored(sim, size)
    }
}

/// Keeps a quad the counting backend computed, then looks it up through `fetch` three times: each gives the body kept,
/// and the backend is not entered again.
fn check_hit(fetch: &dyn Fn(&mut QuadCache, &QuadKey) -> Option<Body>) {
    let n = 4;
    let backend = Counting(Default::default());
    let quad = Quad::root(n);
    let anchor = sim(2.0);
    let key = cpu_key(&anchor, &quad);
    let mut cache = QuadCache::default();
    let computes = || backend.0.load(std::sync::atomic::Ordering::SeqCst);
    assert!(fetch(&mut cache, &key).is_none(), "an empty cache hit");
    let stored = backend
        .stored(&quad.sim(&anchor), quad.size())
        .expect("the quad's pass");
    let made = Body::Stored(stored);
    assert!(cache.insert(key.clone(), made.clone()), "a whole quad kept");
    let before = computes();
    for _ in 0..3 {
        let hit = fetch(&mut cache, &key).expect("a hit on the quad just kept");
        assert_eq!(
            words(&hit),
            words(&made),
            "the stored words of a hit are not the ones kept"
        );
        assert_eq!(
            format!("{hit:?}"),
            format!("{made:?}"),
            "the outcomes and records of a hit are not the ones kept"
        );
    }
    assert_eq!(computes(), before, "a hit computed");
    assert_eq!(before, 1, "the one pass that made the quad");
}

#[test]
fn a_hit_returns_the_stored_words_and_computes_nothing() {
    check_hit(&|cache, key| cache.get(key).cloned());
}

#[cfg(feature = "controls")]
validation::negative_control!(
    a_hit_returns_the_stored_words_and_computes_nothing,
    "a lookup that flips one bit of one stored word",
    expected = "the stored words of a hit are not the ones kept",
    check_hit(&|cache, key| {
        let mut body = cache.get(key).cloned()?;
        if let Body::Stored(s) = &mut body {
            s.records[0].word[0] ^= 1;
        }
        Some(body)
    })
);

/// The sim key with each field that can differ changed in turn, and the field's name.
fn sim_variants() -> Vec<(&'static str, SimConfig)> {
    let base = sim(2.0);
    let mut out = Vec::new();
    let mut with = |name, edit: &dyn Fn(&mut SimConfig)| {
        let mut s = base.clone();
        edit(&mut s);
        assert_ne!(s, base, "the edit of {name} changed nothing");
        out.push((name, s));
    };
    with("chart.mapping", &|s| s.chart.mapping[0] = Mapping::Linear);
    with("chart.id", &|s| {
        s.chart.id = ChartId::third_body([1.0; 3]).expect("positive masses")
    });
    with("chart.id's masses", &|s| {
        s.chart.id = ChartId::third_body([3.0, 4.0, 5.0]).expect("positive masses")
    });
    with("plane", &|s| s.plane.z0[2] += 0.25);
    with("links", &|s| {
        s.links.mass.params.insert("probe".into(), 3.0);
    });
    with("integrator", &|s| s.integrator.stepper = Stepper::Yoshida4);
    with("kernel_variant", &|s| {
        s.kernel_variant = KernelVariant::BringUp
    });
    with("fast_math", &|s| s.fast_math = FastMath::On);
    with("horizon", &|s| s.horizon.t += 1.0);
    with("horizon's Δ_sync", &|s| s.horizon.delta_sync = 0.25);
    with("escape", &|s| {
        s.escape.stop_on_escape = !s.escape.stop_on_escape
    });
    out
}

fn check_key_fields(make: &dyn Fn() -> QuadCache) {
    let quad = Quad {
        address: cell(1),
        n: 8,
    };
    let held = cpu_key(&sim(2.0), &quad);
    let mut cache = make();
    assert!(cache.insert(held.clone(), outcomes_body(8)), "kept");
    assert!(cache.get(&held).is_some(), "the key it was kept under");
    let mut others: Vec<(String, QuadKey)> = sim_variants()
        .into_iter()
        .map(|(name, s)| (format!("the sim key's {name}"), cpu_key(&s, &quad)))
        .collect();
    others.push(("the address".into(), key_of(cell(2), 8)));
    others.push((
        "the address's level".into(),
        key_of(
            QuadAddress {
                level: 3,
                i: 1,
                j: 0,
            },
            8,
        ),
    ));
    others.push(("N".into(), cpu_key(&sim(2.0), &Quad { n: 16, ..quad })));
    for (what, other) in &others {
        assert!(cache.get(other).is_none(), "a key differing in {what} hits");
        assert!(cache.contains(&held), "the entry went when {what} missed");
    }
    // The window is the address's, so an anchor's own window is no part of the key.
    let mut moved = sim(2.0);
    moved.chart.window = Window {
        centre: [0.3, 0.6],
        half: [0.1, 0.2],
    };
    assert!(
        cache.get(&cpu_key(&moved, &quad)).is_some(),
        "an anchor differing only in its window misses"
    );
}

/// Criterion: a quad kept under an anchor is found under the anchor with its slice frame or its lock changed.
fn check_frame_and_lock_keep_the_quad(key: &dyn Fn(&SimConfig, &Quad) -> QuadKey) {
    let quad = Quad {
        address: cell(1),
        n: 8,
    };
    let mut cache = QuadCache::default();
    assert!(
        cache.insert(key(&sim(2.0), &quad), outcomes_body(8)),
        "kept"
    );
    let (mut turned, mut locked) = (sim(2.0), sim(2.0));
    turned.slice.frame.tau1 += 0.5;
    locked.lock.locked = !locked.lock.locked;
    for (what, s) in [("slice frame", turned), ("lock", locked)] {
        assert!(
            cache.get(&key(&s, &quad)).is_some(),
            "a {what} edit loses the quads held"
        );
    }
}

#[test]
fn the_slice_frame_and_the_lock_keep_the_quads_held() {
    check_frame_and_lock_keep_the_quad(&cpu_key);
}

validation::negative_control!(
    the_slice_frame_and_the_lock_keep_the_quads_held,
    "a key that keeps the slice frame and the lock",
    expected = "a slice frame edit loses the quads held",
    check_frame_and_lock_keep_the_quad(&|anchor, quad| QuadKey {
        sim: SimKey::raw(anchor.clone()),
        ..cpu_key(anchor, quad)
    })
);

#[test]
fn a_key_differing_in_any_one_field_misses() {
    check_key_fields(&QuadCache::default);
}

#[cfg(feature = "controls")]
validation::negative_control!(
    a_key_differing_in_any_one_field_misses,
    "a cache that ignores the sim key",
    expected = "a key differing in the sim key's",
    check_key_fields(&|| QuadCache::faulty(1 << 20, crate::quadtree::cache::Fault::IgnoreSim))
);

#[cfg(feature = "controls")]
mod key_controls {
    use super::super::cache::Fault;
    use super::*;

    validation::negative_control!(
        a_key_differing_in_any_one_field_misses_address,
        "a cache that ignores the address",
        expected = "a key differing in the address",
        check_key_fields(&|| QuadCache::faulty(1 << 20, Fault::IgnoreAddress))
    );

    validation::negative_control!(
        a_key_differing_in_any_one_field_misses_n,
        "a cache that ignores N",
        expected = "a key differing in N hits",
        check_key_fields(&|| QuadCache::faulty(1 << 20, Fault::IgnoreN))
    );
}

/// Three quads of 4 × 4 outcomes fill the budget exactly.
fn check_eviction(make: &dyn Fn(usize) -> QuadCache) {
    let n = 4;
    let quad_bytes = n * n * size_of::<Outcome>();
    let mut cache = make(3 * quad_bytes);
    let key = |i| key_of(cell(i), n);
    let held =
        |cache: &QuadCache| -> Vec<QuadAddress> { cache.keys().map(|k| k.address).collect() };
    for i in 0..3 {
        assert!(cache.insert(key(i), outcomes_body(n)), "quad {i} kept");
    }
    assert_eq!(cache.bytes(), 3 * quad_bytes, "three quads fill the budget");
    assert!(cache.get(&key(0)).is_some(), "quad 0 held");
    assert!(cache.insert(key(3), outcomes_body(n)), "quad 3 kept");
    assert_eq!(
        held(&cache),
        [cell(2), cell(0), cell(3)],
        "the least recently used quad (1) goes first, the one looked up stays"
    );
    assert!(cache.get(&key(1)).is_none(), "the evicted quad hit");
    assert!(cache.insert(key(4), outcomes_body(n)), "quad 4 kept");
    assert_eq!(
        held(&cache),
        [cell(0), cell(3), cell(4)],
        "the least recently used quad (2) goes next"
    );
    assert!(
        cache.bytes() <= cache.budget(),
        "the bytes held are past the budget"
    );
    let mut small = make(quad_bytes - 1);
    assert!(
        !small.insert(key(0), outcomes_body(n)) && small.is_empty(),
        "a quad larger than the budget is kept"
    );
}

#[test]
fn eviction_takes_the_least_recently_used_under_the_budget() {
    check_eviction(&QuadCache::with_budget);
}

#[cfg(feature = "controls")]
validation::negative_control!(
    eviction_takes_the_least_recently_used_under_the_budget,
    "a lookup that does not renew the quad",
    expected = "the least recently used quad (1) goes first",
    check_eviction(&|b| QuadCache::faulty(b, crate::quadtree::cache::Fault::NoTouch))
);

#[cfg(feature = "controls")]
mod eviction_controls {
    use super::super::cache::Fault;
    use super::*;

    validation::negative_control!(
        eviction_takes_the_least_recently_used_under_the_budget_newest,
        "an eviction that takes the newest quad",
        expected = "the least recently used quad (1) goes first",
        check_eviction(&|b| QuadCache::faulty(b, Fault::EvictNewest))
    );
}

/// A pass cut short, and one cancelled, never become a quad a lookup draws.
fn check_partial(make: &dyn Fn() -> QuadCache) {
    let n = 4;
    let quad = Quad::root(n);
    let anchor = sim(2.0);
    let key = cpu_key(&anchor, &quad);
    let mut cache = make();
    // Samples of a pass that stopped part way.
    let short = Body::Outcomes {
        field: Field {
            size: [n; 2],
            outcomes: vec![Outcome::default(); n * n - 3],
        },
        why: FieldError::NoRecords,
    };
    assert!(!cache.insert(key.clone(), short), "a partial body was kept");
    assert!(cache.get(&key).is_none(), "a partial body was served");
    // A pass cancelled before it began finishes with no body: nothing to keep.
    let cancel = Cancel::new();
    cancel.set();
    let cancelled = Cpu
        .stored_until(&quad.sim(&anchor), quad.size(), &cancel)
        .expect("a cancelled pass is no error");
    assert!(cancelled.is_none(), "a cancelled pass delivered a body");
    if let Some(stored) = cancelled {
        cache.insert(key.clone(), Body::Stored(stored));
    }
    assert!(cache.is_empty(), "a cancelled pass left an entry");
    // The same key, passed to the end, is kept and served.
    let stored = Cpu
        .stored_until(&quad.sim(&anchor), quad.size(), &Cancel::new())
        .expect("the pass")
        .expect("a pass not cancelled finishes");
    assert!(cache.insert(key.clone(), Body::Stored(stored)), "kept");
    assert!(cache.get(&key).is_some(), "the finished quad is served");
}

#[test]
fn a_cancelled_or_partial_pass_is_never_served_as_complete() {
    check_partial(&QuadCache::default);
}

#[cfg(feature = "controls")]
validation::negative_control!(
    a_cancelled_or_partial_pass_is_never_served_as_complete,
    "a cache that keeps a partial body",
    expected = "a partial body was kept",
    check_partial(&|| QuadCache::faulty(1 << 20, crate::quadtree::cache::Fault::StorePartial))
);

// ---- The grid. -----------------------------------------------------------------------------------------------------

use super::grid::{assemble, assemble_from, missing, Grid};

/// The rectangle of the cells' union and the cells' own, as a list of addresses gives them.
fn check_tiles_the_view(cells_of: &dyn Fn([f64; 4], i32) -> Vec<QuadAddress>) {
    let tol = 1e-9;
    let views: [[f64; 4]; 7] = [
        [0.0, 0.0, 1.0, 1.0],
        [-1e-12, 0.0, 1.0 + 1e-12, 1.0],
        [-1e-6, 0.0, 1.0, 1.0],
        [-2.3, 0.4, -0.2, 1.9],
        [0.25, 0.25, 0.75, 0.75],
        [-0.5, 0.0, 3.5, 0.5],
        [0.1, -3.2, 1.0, 2.0],
    ];
    for level in -3..=3 {
        let side = super::pow2(-level);
        for view in views {
            let cells = cells_of(view, level);
            let rects: Vec<[f64; 4]> = cells.iter().map(QuadAddress::rect).collect();
            // Pairwise disjoint: no two cells share an address.
            for (a, ra) in rects.iter().enumerate() {
                for (b, rb) in rects.iter().enumerate().skip(a + 1) {
                    let overlap = (ra[2].min(rb[2]) - ra[0].max(rb[0])).max(0.0)
                        * (ra[3].min(rb[3]) - ra[1].max(rb[1])).max(0.0);
                    assert!(
                        overlap == 0.0,
                        "overlap: cells {} and {} share area {overlap} at level {level} for {view:?}",
                        cells[a],
                        cells[b]
                    );
                }
            }
            // The union is a rectangle: the areas sum to the bounding box's, exactly.
            let lo = rects
                .iter()
                .fold([f64::MAX; 2], |m, r| [m[0].min(r[0]), m[1].min(r[1])]);
            let hi = rects
                .iter()
                .fold([f64::MIN; 2], |m, r| [m[0].max(r[2]), m[1].max(r[3])]);
            let area: f64 = rects.iter().map(|r| (r[2] - r[0]) * (r[3] - r[1])).sum();
            assert_eq!(
                area,
                (hi[0] - lo[0]) * (hi[1] - lo[1]),
                "gap: the cells' areas are not their bounding box's at level {level} for {view:?}"
            );
            // The union holds the view, to a thousand-millionth of a cell.
            for k in 0..2 {
                assert!(
                    lo[k] <= view[k] + tol * side && hi[k] >= view[k + 2] - tol * side,
                    "gap: the cells {lo:?}..{hi:?} do not hold the view {view:?} at level {level}"
                );
            }
            // Every cell shows some of the view.
            for (cell, r) in cells.iter().zip(&rects) {
                let shown =
                    (0..2).all(|k| r[k + 2].min(view[k + 2]) - r[k].max(view[k]) > tol * side);
                assert!(shown, "extra: the cell {cell} shows nothing of {view:?}");
            }
        }
    }
    let count = |view| cells_of(view, 0).len();
    assert_eq!(
        count([-1e-12, 0.0, 1.0 + 1e-12, 1.0]),
        1,
        "a rounding past a seam"
    );
    assert_eq!(count([-1e-6, 0.0, 1.0, 1.0]), 2, "a hair past a seam");
}

/// Asserts that `check` panics: the check is shown to reject `what`.
fn rejects(what: &str, check: impl FnOnce()) {
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(check));
    assert!(outcome.is_err(), "the check passed on {what}");
}

#[test]
fn the_grid_tiles_the_view_with_no_gap_or_overlap() {
    check_tiles_the_view(&|view, level| Grid::covering(view, level, usize::MAX).cells());
    rejects("a cell twice", || {
        check_tiles_the_view(&|view, level| {
            let mut cells = Grid::covering(view, level, usize::MAX).cells();
            cells.push(cells[0]);
            cells
        })
    });
    rejects("a quad nothing shows", || {
        check_tiles_the_view(&|view, level| {
            let wide = [view[0] - 1e-6, view[1], view[2] + 1e-6, view[3]];
            Grid::covering(wide, level, usize::MAX).cells()
        })
    });
}

#[cfg(feature = "controls")]
validation::negative_control!(
    the_grid_tiles_the_view_with_no_gap_or_overlap,
    "a cover that drops its last column leaves a gap",
    expected = "gap",
    check_tiles_the_view(&|view, level| {
        let g = Grid::covering(view, level, usize::MAX);
        let last = g.first[0] + g.across[0] as i32 - 1;
        g.cells()
            .into_iter()
            .filter(|c| g.across[0] < 2 || c.i != last)
            .collect()
    })
);

// ---- The cap. ------------------------------------------------------------------------------------------------------

fn check_cap(cover: &dyn Fn([f64; 4], i32, usize) -> Grid) {
    let view = [-3.2, -4.9, 6.7, 5.1];
    let centre = [0.5 * (view[0] + view[2]), 0.5 * (view[1] + view[3])];
    for max in [1, 4, 9, 25] {
        let grid = cover(view, 0, max);
        assert!(
            grid.len() <= max,
            "more than the cap: {} cells over {max}",
            grid.len()
        );
        assert!(!grid.is_empty(), "a grid with no cell");
        let held = grid.position(QuadAddress {
            level: 0,
            i: centre[0].floor() as i32,
            j: centre[1].floor() as i32,
        });
        assert!(
            held.is_some(),
            "the centre's cell is not in the grid of {max}"
        );
        let r = grid.rect();
        assert!(
            r[0] >= view[0].floor()
                && r[1] >= view[1].floor()
                && r[2] <= view[2].ceil()
                && r[3] <= view[3].ceil(),
            "the block {r:?} is not inside the view's cells"
        );
    }
    // Under the cap the view is covered whole.
    assert_eq!(
        cover([0.2, 0.2, 2.8, 1.8], 0, 25).len(),
        6,
        "a view under the cap"
    );
}

#[test]
fn a_view_past_the_cap_is_the_block_around_its_centre() {
    check_cap(&Grid::covering);
}

#[cfg(feature = "controls")]
validation::negative_control!(
    a_view_past_the_cap_is_the_block_around_its_centre,
    "a cover that ignores the cap",
    expected = "more than the cap",
    check_cap(&|view, level, _| Grid::covering(view, level, usize::MAX))
);

// ---- One lattice across the seams. ---------------------------------------------------------------------------------

type SampleOf = dyn Fn(&Quad, usize, usize) -> [f64; 2];

fn check_one_lattice(sample_of: &SampleOf) {
    let grid = Grid {
        level: 1,
        first: [-2, 0],
        across: [3, 2],
    };
    let side = 0.5;
    let origin = [grid.rect()[0], grid.rect()[1]];
    for n in [4, 5] {
        let pitch = side / n as f64;
        for (c, address) in grid.cells().into_iter().enumerate() {
            let quad = Quad { address, n };
            let (cx, cy) = (c % 3, c / 3);
            for y in 0..n {
                for x in 0..n {
                    let at = sample_of(&quad, x, y);
                    let want = [
                        origin[0] + ((cx * n + x) as f64 + 0.5) * pitch,
                        origin[1] + ((cy * n + y) as f64 + 0.5) * pitch,
                    ];
                    same(
                        at,
                        want,
                        1e-12,
                        &format!("lattice: quad {address} texel ({x}, {y}) at N {n}"),
                    );
                }
            }
        }
    }
}

/// The picture of the grid's quads' real fields, against the one field of the grid's rectangle.
fn check_picture_is_one_field(swap_rows: bool) {
    let n = 4;
    let anchor = sim(2.0);
    let grid = Grid {
        level: 1,
        first: [0, 0],
        across: [2, 2],
    };
    let bodies: Vec<Body> = grid
        .cells()
        .into_iter()
        .map(|address| {
            let quad = Quad { address, n };
            Body::Stored(Cpu.stored(&quad.sim(&anchor), quad.size()).expect("a quad"))
        })
        .collect();
    let mut held: Vec<Option<&Body>> = bodies.iter().map(Some).collect();
    if swap_rows {
        held.swap(0, 2);
        held.swap(1, 3);
    }
    let Some(Body::Stored(picture)) = assemble(&grid, n, &held) else {
        panic!("no picture of four quads");
    };
    let r = grid.rect();
    let mut one = anchor.clone();
    one.chart.window = Window {
        centre: [0.5 * (r[0] + r[2]), 0.5 * (r[1] + r[3])],
        half: [0.5 * (r[2] - r[0]), 0.5 * (r[3] - r[1])],
    };
    let want = Cpu
        .field(&one, [2 * n; 2])
        .expect("the grid's rectangle as one field");
    assert_eq!(picture.field.size, [2 * n; 2], "the picture's size");
    assert_eq!(
        picture.field.outcomes, want.outcomes,
        "picture: the quads' fields are not the grid's one field"
    );
    assert_eq!(picture.records.len(), 4 * n * n, "a record for each texel");
}

#[test]
fn neighbouring_quads_texel_centres_are_one_lattice() {
    check_one_lattice(&|t, x, y| t.sample(x, y));
    check_picture_is_one_field(false);
    rejects("rows of quads swapped", || check_picture_is_one_field(true));
}

#[cfg(feature = "controls")]
validation::negative_control!(
    neighbouring_quads_texel_centres_are_one_lattice,
    "texels at the quad's corners step differently across a seam",
    expected = "lattice",
    check_one_lattice(&|t, x, y| t.uv_to_plane([x, y].map(|k| k as f64 / t.n as f64)))
);

// ---- A pan reuses the quads it still shows; centre first. ----------------------------------------------------------

type Lister = dyn Fn(&[QuadAddress], &SimConfig, usize, &QuadCache) -> Vec<(Quad, QuadKey)>;

fn centre_distance(a: QuadAddress, centre: [f64; 2]) -> f64 {
    let r = a.rect();
    (0..2)
        .map(|k| (0.5 * (r[k] + r[k + 2]) - centre[k]).powi(2))
        .sum()
}

/// Computes what `lister` says is missing for `view`, into `cache`: the addresses computed, in order.
fn fill(
    lister: &Lister,
    order_of: &dyn Fn(&Grid, [f64; 2]) -> Vec<QuadAddress>,
    backend: &Counting,
    cache: &mut QuadCache,
    view: [f64; 4],
) -> (Vec<QuadAddress>, [f64; 2]) {
    let (n, anchor) = (4, sim(2.0));
    let grid = Grid::covering(view, 0, usize::MAX);
    let centre = [0.5 * (view[0] + view[2]), 0.5 * (view[1] + view[3])];
    let order = order_of(&grid, centre);
    let mut computed = Vec::new();
    for (quad, key) in lister(&order, &anchor, n, cache) {
        let stored = backend
            .stored(&quad.sim(&anchor), quad.size())
            .expect("a pass");
        cache.insert(key, Body::Stored(stored));
        computed.push(quad.address);
    }
    (computed, centre)
}

fn check_pan_reuses(lister: &Lister) {
    let backend = Counting(Default::default());
    let mut cache = QuadCache::default();
    let order = |g: &Grid, c| g.centre_first(c);
    let entered = || backend.0.load(std::sync::atomic::Ordering::SeqCst);
    let first = fill(lister, &order, &backend, &mut cache, [0.0, 0.0, 3.0, 3.0]).0;
    assert_eq!(first.len(), 9, "the 3 × 3 view's quads");
    assert_eq!(entered(), 9, "a pass for each of nine quads");
    let before = cache.keys().cloned().collect::<Vec<_>>();
    let held = |cache: &mut QuadCache| -> Vec<(QuadAddress, Vec<u8>)> {
        before
            .iter()
            .filter(|k| k.address.i >= 1)
            .map(|k| (k.address, words(cache.get(k).expect("held"))))
            .collect()
    };
    let words_before = held(&mut cache);
    // Panned by one quad width along the columns: six quads overlap, three are new.
    let (second, _) = fill(lister, &order, &backend, &mut cache, [1.0, 0.0, 4.0, 3.0]);
    assert_eq!(
        entered(),
        9 + 3,
        "recompute: the backend was entered for {} quads after a pan, not the three new ones",
        entered() - 9
    );
    assert!(
        second.iter().all(|a| a.i == 3),
        "the new quads are the new column: {second:?}"
    );
    assert_eq!(
        held(&mut cache),
        words_before,
        "a reused quad is not the one first computed"
    );
}

#[test]
fn a_pan_by_a_quad_reuses_the_overlapping_quads() {
    check_pan_reuses(&|order, anchor, n, cache| missing(order, anchor, n, &Source::cpu(), cache));
    rejects("a lister that ignores the cache", || {
        check_pan_reuses(&|order, anchor, n, _| {
            missing(order, anchor, n, &Source::cpu(), &QuadCache::default())
        })
    });
}

#[cfg(feature = "controls")]
validation::negative_control!(
    a_pan_by_a_quad_reuses_the_overlapping_quads,
    "a lister that ignores the cache computes the overlapping quads again",
    expected = "recompute",
    check_pan_reuses(&|order, anchor, n, _| missing(
        order,
        anchor,
        n,
        &Source::cpu(),
        &QuadCache::default()
    ))
);

fn check_centre_first(order_of: &dyn Fn(&Grid, [f64; 2]) -> Vec<QuadAddress>) {
    let backend = Counting(Default::default());
    for (view, held) in [
        (
            [0.0, 0.0, 3.0, 3.0],
            QuadAddress {
                level: 0,
                i: 1,
                j: 1,
            },
        ),
        (
            [0.2, 0.1, 3.4, 2.6],
            QuadAddress {
                level: 0,
                i: 1,
                j: 1,
            },
        ),
        (
            [-2.7, 1.2, 0.3, 4.4],
            QuadAddress {
                level: 0,
                i: -2,
                j: 2,
            },
        ),
    ] {
        let mut cache = QuadCache::default();
        let (computed, centre) = fill(
            &|order, anchor, n, cache| missing(order, anchor, n, &Source::cpu(), cache),
            order_of,
            &backend,
            &mut cache,
            view,
        );
        assert_eq!(
            computed[0], held,
            "nearest: the first quad computed is not the one holding the centre"
        );
        for pair in computed.windows(2) {
            assert!(
                centre_distance(pair[0], centre) <= centre_distance(pair[1], centre),
                "nearest: {} was computed before {}, which is nearer the centre {centre:?}",
                pair[0],
                pair[1]
            );
        }
    }
}

#[test]
fn quads_compute_nearest_the_view_centre_first() {
    check_centre_first(&|g, c| g.centre_first(c));
}

#[cfg(feature = "controls")]
validation::negative_control!(
    quads_compute_nearest_the_view_centre_first,
    "row-major order computes a corner before the centre",
    expected = "nearest",
    check_centre_first(&|g, _| g.cells())
);

// ---- The picture of a block with quads missing. --------------------------------------------------------------------

fn check_blank_where_missing(blank_masses: bool) {
    let (n, anchor) = (4, sim(2.0));
    let grid = Grid {
        level: 0,
        first: [0, 0],
        across: [2, 2],
    };
    let body = |address| {
        let quad = Quad { address, n };
        Body::Stored(Cpu.stored(&quad.sim(&anchor), quad.size()).expect("a quad"))
    };
    let (a, b) = (body(grid.cell(1, 0)), body(grid.cell(0, 1)));
    let held = [None, Some(&a), Some(&b), None];
    let Some(Body::Stored(picture)) = assemble(&grid, n, &held) else {
        panic!("no picture of two quads");
    };
    let Body::Stored(sa) = &a else { unreachable!() };
    let width = 2 * n;
    let masses = [
        sa.records[0].ic.m0,
        sa.records[0].ic.m1,
        sa.records[0].ic.m2,
    ];
    for y in 0..2 * n {
        for x in 0..width {
            let (cx, cy) = (x / n, y / n);
            let at = y * width + x;
            let from = match (cx, cy) {
                (1, 0) => Some((&sa.field, &sa.records, (y % n) * n + x % n)),
                (0, 1) => match &b {
                    Body::Stored(sb) => Some((&sb.field, &sb.records, (y % n) * n + x % n)),
                    Body::Outcomes { .. } => None,
                },
                _ => None,
            };
            match from {
                Some((field, records, i)) => {
                    assert_eq!(
                        picture.field.outcomes[at], field.outcomes[i],
                        "place: texel ({x}, {y})"
                    );
                    assert_eq!(picture.records[at], records[i], "place: record ({x}, {y})");
                }
                None => {
                    assert_eq!(
                        picture.field.outcomes[at],
                        Outcome::default(),
                        "blank: texel ({x}, {y})"
                    );
                    let ic = if blank_masses {
                        Default::default()
                    } else {
                        picture.records[at].ic
                    };
                    let got = if blank_masses {
                        [0.0; 3]
                    } else {
                        [ic.m0, ic.m1, ic.m2]
                    };
                    assert_eq!(got, masses, "masses: the blank record ({x}, {y}) has other masses than the present ones");
                }
            }
        }
    }
    assert!(
        assemble(&grid, n, &[None; 4]).is_none(),
        "a picture of no quad"
    );
}

#[test]
fn a_picture_with_quads_missing_is_blank_there_and_in_place_elsewhere() {
    check_blank_where_missing(false);
}

#[cfg(feature = "controls")]
validation::negative_control!(
    a_picture_with_quads_missing_is_blank_there_and_in_place_elsewhere,
    "blank records with no masses",
    expected = "masses",
    check_blank_where_missing(true)
);

// ---- Parents, children and signed levels. --------------------------------------------------------------------------

use super::{level_for, pow2, QuadBand};

const BAND: QuadBand = QuadBand {
    lo: 512.0,
    hi: 1280.0,
};

fn check_children(children_of: &dyn Fn(&QuadAddress) -> [QuadAddress; 4]) {
    for level in -4..=24 {
        for i in [-5, -1, 0, 1, 3, 1000] {
            for j in [-2, 0, 1, 7] {
                let cell = QuadAddress { level, i, j };
                let kids = children_of(&cell);
                for kid in kids {
                    assert_eq!(
                        kid.parent(),
                        Some(cell),
                        "the parent of {kid} is not {cell}"
                    );
                    assert_eq!(
                        kid.ancestor_at(level),
                        Some(cell),
                        "{kid}'s ancestor at {level}"
                    );
                }
                let r = cell.rect();
                let rects = kids.map(|k| k.rect());
                for (a, ra) in rects.iter().enumerate() {
                    for rb in rects.iter().skip(a + 1) {
                        let overlap = (ra[2].min(rb[2]) - ra[0].max(rb[0])).max(0.0)
                            * (ra[3].min(rb[3]) - ra[1].max(rb[1])).max(0.0);
                        assert_eq!(overlap, 0.0, "the children of {cell} overlap");
                    }
                }
                let union = [
                    rects.iter().map(|k| k[0]).fold(f64::INFINITY, f64::min),
                    rects.iter().map(|k| k[1]).fold(f64::INFINITY, f64::min),
                    rects.iter().map(|k| k[2]).fold(f64::NEG_INFINITY, f64::max),
                    rects.iter().map(|k| k[3]).fold(f64::NEG_INFINITY, f64::max),
                ];
                assert_eq!(union, r, "the children of {cell} do not tile it");
                let area: f64 = rects.iter().map(|k| (k[2] - k[0]) * (k[3] - k[1])).sum();
                assert_eq!(
                    area,
                    (r[2] - r[0]) * (r[3] - r[1]),
                    "the children of {cell} do not tile it"
                );
            }
        }
    }
}

#[test]
fn children_tile_their_parent_and_name_it() {
    check_children(&|c| c.children().expect("a cell with children"));
    let deepest = QuadAddress::deepest();
    let finest = QuadAddress {
        level: deepest,
        i: 3,
        j: 3,
    };
    let coarsest = QuadAddress {
        level: -deepest,
        i: 0,
        j: 0,
    };
    assert_eq!(finest.children(), None, "the finest level has no children");
    assert_eq!(coarsest.parent(), None, "the coarsest level has no parent");
    let wide = QuadAddress {
        level: 5,
        i: i32::MAX / 2 + 1,
        j: 0,
    };
    assert_eq!(wide.children(), None, "a column past i32 has no children");
    let cell = QuadAddress {
        level: 3,
        i: -3,
        j: 5,
    };
    let twice = cell.parent().and_then(|p| p.parent());
    assert_eq!(
        cell.ancestor_at(1),
        twice,
        "ancestor_at is parent, repeated"
    );
    assert_eq!(cell.ancestor_at(4), None, "no ancestor finer than the cell");
}

#[cfg(feature = "controls")]
validation::negative_control!(
    children_tile_their_parent_and_name_it,
    "a list whose second child is the first again overlaps",
    expected = "overlap",
    check_children(&|c| {
        let mut kids = c.children().expect("a cell with children");
        kids[1] = kids[0];
        kids
    })
);

fn check_signed_frame(window_of: &dyn Fn(&QuadAddress) -> [f64; 4]) {
    let at = |level, i, j| QuadAddress { level, i, j };
    assert_eq!(
        window_of(&at(-2, 0, 0)),
        [0.0, 0.0, 4.0, 4.0],
        "level -2's cell (0, 0)"
    );
    assert_eq!(
        window_of(&at(-1, -1, 0)),
        [-2.0, 0.0, 0.0, 2.0],
        "level -1's cell (-1, 0)"
    );
    let root = at(0, 0, 0).rect();
    let held = window_of(&at(-2, 0, 0));
    assert!(
        held[0] <= root[0] && held[1] <= root[1] && held[2] >= root[2] && held[3] >= root[3],
        "level -2's cell (0, 0) holds the root"
    );
    for level in [-30, -3, 3, 30] {
        let address = at(level, 1, 1);
        let quad = Quad { address, n: 8 };
        assert!(
            window_of(&address).iter().all(|c| c.is_finite()),
            "{address}'s window is not finite"
        );
        for uv in [[0.0, 0.0], [0.25, 0.75], [1.0, 1.0]] {
            let back = quad.plane_to_uv(quad.uv_to_plane(uv));
            same(back, uv, 1e-12, &format!("{address} uv {uv:?}"));
        }
    }
    assert!(
        !at(-1, 0, 0).is_valid(),
        "a coarse cell is not inside the root"
    );
}

#[test]
fn signed_levels_are_coarser_cells_of_the_same_frame() {
    check_signed_frame(&|a| a.rect());
}

#[cfg(feature = "controls")]
validation::negative_control!(
    signed_levels_are_coarser_cells_of_the_same_frame,
    "a window that reads a negative level as its magnitude is a finer cell",
    expected = "level -2's cell (0, 0)",
    check_signed_frame(&|a| {
        let mirrored = QuadAddress {
            level: a.level.abs(),
            ..*a
        };
        mirrored.rect()
    })
);

/// The level after each zoom step of `roots`, each from the one before; `rule` takes the root's size and the previous
/// level.
fn levels_through(roots: &[f64], rule: &dyn Fn(f64, Option<i32>) -> i32) -> Vec<i32> {
    let mut levels = Vec::new();
    let mut previous = None;
    for &root in roots {
        let level = rule(root, previous);
        levels.push(level);
        previous = Some(level);
    }
    levels
}

fn check_zoom_sweep(rule: &dyn Fn(f64, Option<i32>) -> i32) {
    // 16 octaves in 256 steps of 1/16 octave: each step is the sixteenth root of two, 2^(1/16) = 1.0442737824274138
    // (a literal: no power function).
    let step = 1.044_273_782_427_413_8_f64;
    let mut roots = vec![100.0];
    for _ in 0..256 {
        roots.push(roots.last().copied().unwrap() * step);
    }
    let levels = levels_through(&roots, rule);
    for (k, (&root, &level)) in roots.iter().zip(&levels).enumerate() {
        let quad = root * pow2(-level);
        assert!(
            (BAND.lo..BAND.hi).contains(&quad),
            "step {k}: a quad of {quad} points at level {level} is outside the band"
        );
    }
    assert!(
        levels.windows(2).all(|w| w[0] <= w[1]),
        "the level fell while zooming in"
    );
    let changes = levels.windows(2).filter(|w| w[0] != w[1]).count();
    assert!(
        (15..=17).contains(&changes),
        "{changes} level changes over 16 octaves"
    );
}

#[test]
fn the_level_follows_the_zoom_with_the_quad_in_the_band() {
    check_zoom_sweep(&|root, previous| level_for(root, BAND, previous));
    assert_eq!(level_for(1000.0, BAND, None), 0);
    assert_eq!(level_for(400.0, BAND, None), -1);
    assert_eq!(level_for(5000.0, BAND, None), 2);
    for none in [0.0, -3.0, f64::NAN, f64::INFINITY] {
        assert_eq!(
            level_for(none, BAND, Some(4)),
            4,
            "a root of {none} keeps the level"
        );
    }
    assert_eq!(QuadBand::new(512.0, 1000.0), None, "a band under an octave");
    assert_eq!(QuadBand::new(0.0, 1000.0), None, "a band from nothing");
    assert_eq!(QuadBand::new(512.0, 1280.0), Some(BAND));
}

#[cfg(feature = "controls")]
validation::negative_control!(
    the_level_follows_the_zoom_with_the_quad_in_the_band,
    "a level that never goes finer leaves the quad out of the band",
    expected = "outside the band",
    check_zoom_sweep(&|root, previous| level_for(root, BAND, previous).min(previous.unwrap_or(0)))
);

fn check_no_flap(rule: &dyn Fn(f64, Option<i32>) -> i32) {
    // A fixed pseudo-random zoom jitter of ±10 %: the factor is 1 + d/20 for d in -2..=2.
    let mut state = 0x9E37_79B9_u32;
    let roots: Vec<f64> = (0..2000)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 17;
            state ^= state << 5;
            1280.0 * (1.0 + f64::from((state % 5) as i32 - 2) / 20.0)
        })
        .collect();
    let levels = levels_through(&roots, rule);
    let changes = levels.windows(2).filter(|w| w[0] != w[1]).count();
    assert_eq!(
        changes, 0,
        "the level changed {changes} times under a jittering zoom"
    );
}

#[test]
fn the_level_does_not_flap_under_a_jittering_zoom() {
    check_no_flap(&|root, previous| level_for(root, BAND, previous));
    rejects("a level with no memory", || {
        check_no_flap(&|root, _| level_for(root, BAND, None))
    });
}

#[cfg(feature = "controls")]
validation::negative_control!(
    the_level_does_not_flap_under_a_jittering_zoom,
    "a band of exactly one octave flaps at its edge",
    expected = "level changed",
    check_no_flap(&|root, previous| {
        let one_octave = QuadBand {
            lo: 640.0,
            hi: 1280.0,
        };
        level_for(root, one_octave, previous)
    })
);

// --- The planner and the stand-in ---------------------------------------------------------------------------------

use super::cache::Source;
use super::planner::{
    plan, Camera, Foveation, JobId, Now, Plan, QuadSource, Request, Settings, StandIn, Wanted,
};

fn lvl(level: i32, i: i32, j: i32) -> QuadAddress {
    QuadAddress { level, i, j }
}

fn wanted_cells(cells: &[QuadAddress]) -> Vec<Wanted> {
    cells
        .iter()
        .map(|&address| Wanted {
            address,
            complexity: 0.0,
        })
        .collect()
}

fn unit_camera(pointer: Option<[f64; 2]>) -> Camera {
    Camera {
        view: [0.0, 0.0, 1.0, 1.0],
        pointer,
        rested: false,
    }
}

/// The plan over an empty cache with nothing in flight and nothing failed.
fn plan_of(camera: &Camera, settings: &Settings, wanted: &[Wanted]) -> Plan {
    plan_with(camera, settings, wanted, &[])
}

fn plan_with(
    camera: &Camera,
    settings: &Settings,
    wanted: &[Wanted],
    in_flight: &[(JobId, QuadKey)],
) -> Plan {
    let cache = QuadCache::default();
    plan(
        settings,
        &sim(2.0),
        16,
        &Now {
            camera,
            wanted,
            cache: &cache,
            in_flight,
            failed: &|_| false,
        },
    )
}

/// What a way of ranking the wanted cells gives.
type Ranker<'a> = dyn Fn(&Camera, &Settings, &[Wanted]) -> Vec<QuadAddress> + 'a;

fn rank_by_plan(camera: &Camera, settings: &Settings, wanted: &[Wanted]) -> Vec<QuadAddress> {
    plan_of(camera, settings, wanted).rank
}

fn check_priority(rank: &Ranker<'_>) {
    let mut cells = wanted_cells(&[
        lvl(1, 0, 0),
        lvl(1, 1, 0),
        lvl(1, 0, 1),
        lvl(1, 1, 1),
        lvl(1, 2, 0),
    ]);
    cells[1].complexity = 1.0;
    let settings = Settings::default();
    let want = [
        lvl(1, 1, 0),
        lvl(1, 0, 0),
        lvl(1, 0, 1),
        lvl(1, 1, 1),
        lvl(1, 2, 0),
    ];
    assert_eq!(
        rank(&unit_camera(None), &settings, &cells),
        want,
        "the cells are not in the order of P_quad"
    );
}

#[test]
fn the_planner_ranks_by_the_priority_formula() {
    check_priority(&rank_by_plan);
    rejects("the weights ignored", || {
        check_priority(&|_, _, w| w.iter().map(|w| w.address).collect())
    });
}

fn check_no_focus_at_zero_weight(rank: &Ranker<'_>) {
    let cells = wanted_cells(&Grid::covering([0.0, 0.0, 1.0, 1.0], 2, 99).cells());
    let off = Settings {
        foveation: Foveation {
            on: true,
            weight: 0.0,
        },
        ..Settings::default()
    };
    let at = |p: [f64; 2]| rank(&unit_camera(Some(p)), &off, &cells);
    assert_eq!(
        at([0.95, 0.95]),
        at([0.05, 0.05]),
        "the pointer moves the order at w_f = 0"
    );
}

#[test]
fn a_zero_focus_weight_removes_the_pointer() {
    check_no_focus_at_zero_weight(&rank_by_plan);
    rejects("a pointer that moves the order at zero weight", || {
        check_no_focus_at_zero_weight(&|c, s, w| {
            let on = Settings {
                foveation: Foveation {
                    on: true,
                    weight: 1.0,
                },
                ..s.clone()
            };
            rank_by_plan(c, &on, w)
        })
    });
}

fn submitted(plan: &Plan) -> Vec<QuadAddress> {
    plan.submit.iter().map(|r| r.quad.address).collect()
}

fn check_foveation(on: bool, submit_order: &Ranker<'_>) {
    let cells = wanted_cells(&Grid::covering([0.0, 0.0, 1.0, 1.0], 2, 99).cells());
    let settings = Settings {
        foveation: Foveation { on, weight: 1.0 },
        ..Settings::default()
    };
    let order = submit_order(&unit_camera(Some([0.95, 0.95])), &settings, &cells);
    let first4 = &order[..4.min(order.len())];
    let nearest: [QuadAddress; 4] = if on {
        [lvl(2, 3, 3), lvl(2, 2, 3), lvl(2, 3, 2), lvl(2, 2, 2)]
    } else {
        [lvl(2, 1, 1), lvl(2, 2, 1), lvl(2, 1, 2), lvl(2, 2, 2)]
    };
    // Each of the four nearest cells is asked for, itself or as the coarser ancestor standing in for it.
    for c in nearest {
        assert!(
            first4.iter().any(|s| c.ancestor_at(s.level) == Some(*s)),
            "foveation {on}: {c:?} is not among the first 4 submissions {first4:?}"
        );
    }
    if on {
        assert_eq!(
            order[0],
            lvl(2, 3, 3),
            "the finest quad under the pointer is not first"
        );
    } else {
        assert!(
            first4.iter().all(|s| s.level == 2),
            "foveation off still drops the periphery"
        );
    }
}

fn by_plan(camera: &Camera, settings: &Settings, wanted: &[Wanted]) -> Vec<QuadAddress> {
    submitted(&plan_of(camera, settings, wanted))
}

#[test]
fn foveation_puts_the_pointers_quads_first_and_off_the_centres() {
    check_foveation(true, &by_plan);
    check_foveation(false, &by_plan);
    rejects("priority by index with foveation on", || {
        check_foveation(true, &|_, _, w| w.iter().map(|w| w.address).collect())
    });
    rejects("the pointer used with foveation off", || {
        check_foveation(false, &|c, s, w| {
            let on = Settings {
                foveation: Foveation {
                    on: true,
                    ..s.foveation
                },
                ..s.clone()
            };
            by_plan(c, &on, w)
        })
    });
}

fn check_periphery(rest_camera: &dyn Fn(Camera) -> Camera) {
    let cells = wanted_cells(&Grid::covering([0.0, 0.0, 1.0, 1.0], 2, 99).cells());
    let settings = Settings {
        in_flight: 99,
        budget: 99,
        ..Settings::default()
    };
    let moving = unit_camera(Some([0.95, 0.95]));
    let levels = |camera: &Camera| -> Vec<i32> {
        plan_of(camera, &settings, &cells)
            .submit
            .iter()
            .map(|r| r.quad.address.level)
            .collect()
    };
    let l = levels(&moving);
    assert_eq!(
        l.iter().max(),
        Some(&2),
        "the finest request is not at the screen's level"
    );
    assert!(
        l.iter().all(|&k| k >= 0),
        "a request is more than two levels below the screen's"
    );
    assert!(l.iter().any(|&k| k < 2), "the periphery was not dropped");
    let rested = rest_camera(Camera {
        rested: true,
        ..moving
    });
    assert!(
        levels(&rested).iter().all(|&k| k == 2),
        "at rest the cover does not reach the screen's level"
    );
}

#[test]
fn the_periphery_drops_while_moving_and_completes_at_rest() {
    check_periphery(&|c| c);
    rejects("the drop kept at rest", || {
        check_periphery(&|c| Camera { rested: false, ..c })
    });
}

fn check_planner_centre_first(rank: &Ranker<'_>) {
    for view in [
        [0.0, 0.0, 1.0, 1.0],
        [-0.3, 0.1, 1.9, 1.6],
        [0.13, 0.27, 0.71, 0.55],
    ] {
        let grid = Grid::covering(view, 3, 99);
        let centre = [0.5 * (view[0] + view[2]), 0.5 * (view[1] + view[3])];
        let camera = Camera {
            view,
            pointer: None,
            rested: false,
        };
        assert_eq!(
            rank(&camera, &Settings::default(), &wanted_cells(&grid.cells())),
            grid.centre_first(centre),
            "the planner's order is not the centre first, view {view:?}"
        );
    }
}

#[test]
fn with_no_pointer_the_order_is_centre_first() {
    check_planner_centre_first(&rank_by_plan);
    rejects("row-major order", || {
        check_planner_centre_first(&|_, _, w| w.iter().map(|w| w.address).collect())
    });
}

fn check_pointer_leaves(rank: &Ranker<'_>) {
    let cells = wanted_cells(&Grid::covering([0.0, 0.0, 1.0, 1.0], 2, 99).cells());
    let settings = Settings::default();
    let _with = rank(&unit_camera(Some([0.95, 0.95])), &settings, &cells);
    let after = rank(&unit_camera(None), &settings, &cells);
    let centre = Grid::covering([0.0, 0.0, 1.0, 1.0], 2, 99).centre_first([0.5, 0.5]);
    assert_eq!(
        after, centre,
        "the pointer left and the order is not the centre's"
    );
}

#[test]
fn a_pointer_that_leaves_is_the_centre_within_one_plan() {
    check_pointer_leaves(&rank_by_plan);
    rejects("a pointer kept from the plan before", || {
        let last = std::cell::Cell::new(None);
        check_pointer_leaves(&|c, s, w| {
            let kept = Camera {
                pointer: c.pointer.or(last.get()),
                ..*c
            };
            last.set(kept.pointer);
            rank_by_plan(&kept, s, w)
        })
    });
}

fn check_stale_cancel(cancel: &dyn Fn(Plan) -> Plan) {
    let cells = wanted_cells(&Grid::covering([0.0, 0.0, 1.0, 1.0], 1, 99).cells());
    let key = |a: QuadAddress| QuadKey::from(&sim(2.0), &Quad { address: a, n: 16 }, Source::cpu());
    let flight = [
        (JobId(1), key(lvl(1, 0, 0))),
        (JobId(2), key(lvl(1, 5, 5))),
        (JobId(3), key(lvl(1, 1, 1))),
        (JobId(4), key(lvl(1, -3, 2))),
    ];
    let p = cancel(plan_with(
        &unit_camera(None),
        &Settings::default(),
        &cells,
        &flight,
    ));
    assert_eq!(
        p.cancel,
        vec![JobId(2), JobId(4)],
        "the stale jobs are not the ones cancelled"
    );
    for r in &p.submit {
        assert!(
            r.quad.address != lvl(1, 0, 0) && r.quad.address != lvl(1, 1, 1),
            "a quad in flight is asked for again"
        );
    }
}

#[test]
fn a_jump_cancels_exactly_the_stale_jobs() {
    check_stale_cancel(&|p| p);
    rejects("a plan with its cancels dropped", || {
        check_stale_cancel(&|p| Plan {
            cancel: Vec::new(),
            ..p
        })
    });
}

type Planner = dyn Fn(&Camera, &Settings, &[Wanted], &[(JobId, QuadKey)]) -> Plan;

fn check_limits(plan_of_it: &Planner) {
    let settings = Settings {
        in_flight: 3,
        budget: 2,
        ..Settings::default()
    };
    let mut state = 0x2545_F491_u32;
    let mut next = move |m: u32| {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        state % m
    };
    for _ in 0..1000 {
        let level = next(4) as i32;
        let side = 1.0 / f64::from(1u32 << level);
        let x = f64::from(next(40)) * 0.1 - 2.0;
        let view = [
            x,
            x,
            x + side * f64::from(1 + next(4)),
            x + side * f64::from(1 + next(4)),
        ];
        let grid = Grid::covering(view, level, 25);
        let cells = grid.cells();
        let camera = Camera {
            view,
            pointer: (next(2) == 0).then(|| [view[0] + 0.3 * (view[2] - view[0]), view[1]]),
            rested: next(2) == 0,
        };
        let flight: Vec<(JobId, QuadKey)> = (0..next(settings.in_flight as u32 + 1))
            .map(|k| {
                let a = if next(2) == 0 {
                    cells[next(cells.len() as u32) as usize]
                } else {
                    lvl(level, 100 + k as i32, 0)
                };
                (
                    JobId(u64::from(k)),
                    QuadKey::from(&sim(2.0), &Quad { address: a, n: 16 }, Source::cpu()),
                )
            })
            .collect();
        let p = plan_of_it(&camera, &settings, &wanted_cells(&cells), &flight);
        let kept = flight.len() - p.cancel.len();
        assert!(
            p.submit.len() <= settings.budget,
            "{} submitted over the budget",
            p.submit.len()
        );
        assert!(
            kept + p.submit.len() <= settings.in_flight,
            "{} in flight over the limit",
            kept + p.submit.len()
        );
    }
}

#[test]
fn the_planner_keeps_to_its_limits() {
    check_limits(&plan_with);
    rejects("a plan whose limit is ignored", || {
        check_limits(&|c, s, w, f| {
            plan_with(
                c,
                &Settings {
                    in_flight: 99,
                    budget: 99,
                    ..s.clone()
                },
                w,
                f,
            )
        })
    });
}

fn request_of(address: QuadAddress, n: usize) -> Request {
    let quad = Quad { address, n };
    Request {
        quad,
        sim: quad.sim(&sim(2.0)),
        key: QuadKey::from(&sim(2.0), &quad, Source::StandIn),
        checker: None,
    }
}

fn check_stand_in(base: u32) {
    let mut source = StandIn::new(base, 5);
    let cells = [lvl(2, 0, 0), lvl(2, 1, 0), lvl(2, -3, 7), lvl(0, 0, 0)];
    let jobs: Vec<(JobId, QuadAddress)> = cells
        .iter()
        .map(|&a| (source.submit(&request_of(a, 4)), a))
        .collect();
    let mut seen: Vec<(u32, JobId)> = Vec::new();
    for poll in 1..=12 {
        for d in source.poll(99) {
            seen.push((poll, d.job));
            let body = d.result.expect("a quad");
            let field = body.field();
            assert_eq!(field.size, [4, 4]);
            assert_eq!(field.outcomes.len(), 16);
        }
    }
    for (job, address) in &jobs {
        let at = seen.iter().find(|(_, j)| j == job).map(|(p, _)| *p);
        assert_eq!(
            at,
            Some(3 + (StandIn::new(3, 5).delay(*address) - 3)),
            "a job is delivered before its delay"
        );
    }
}

#[test]
fn the_stand_in_delivers_after_its_counted_delay() {
    check_stand_in(3);
    rejects("a source with no delay", || check_stand_in(0));
}

fn check_stand_in_log(cancel_it: bool) {
    let run = || {
        let mut s = StandIn::new(2, 4);
        let a = s.submit(&request_of(lvl(1, 0, 0), 2));
        let b = s.submit(&request_of(lvl(1, 1, 0), 2));
        if cancel_it {
            s.cancel(a);
        }
        let mut log = Vec::new();
        for _ in 0..10 {
            for d in s.poll(99) {
                log.push((d.job, d.result.expect("a quad").field().clone()));
            }
        }
        assert!(
            log.iter().all(|(j, _)| *j == b),
            "a cancelled job was delivered"
        );
        log
    };
    assert_eq!(run(), run(), "two runs of one request log differ");
}

#[test]
fn the_stand_in_is_deterministic_and_drops_what_is_cancelled() {
    check_stand_in_log(true);
    rejects("a cancelled job left in", || check_stand_in_log(false));
}

fn check_keys_apart(stand_in_key: Source) {
    let quad = Quad {
        address: lvl(0, 0, 0),
        n: 4,
    };
    let mut cache = QuadCache::default();
    cache.insert(
        QuadKey::from(&sim(2.0), &quad, stand_in_key),
        Body::Outcomes {
            field: StandIn::field(quad.address, 4),
            why: FieldError::NoRecords,
        },
    );
    assert!(
        !cache.contains(&cpu_key(&sim(2.0), &quad)),
        "a real quad is found under a stand-in's key"
    );
}

#[test]
fn a_stand_in_quad_is_never_a_real_one() {
    check_keys_apart(Source::StandIn);
    rejects("a stand-in key built as a real one", || {
        check_keys_apart(Source::cpu())
    });
}

#[cfg(feature = "controls")]
validation::negative_control!(
    the_planner_ranks_by_the_priority_formula,
    "cells ranked by index, not by P_quad",
    expected = "not in the order of P_quad",
    check_priority(&|_, _, w| w.iter().map(|w| w.address).collect())
);

#[cfg(feature = "controls")]
validation::negative_control!(
    a_zero_focus_weight_removes_the_pointer,
    "a pointer that still moves the order at zero weight",
    expected = "the pointer moves the order at w_f = 0",
    check_no_focus_at_zero_weight(&|c, s, w| {
        let on = Settings {
            foveation: Foveation {
                on: true,
                weight: 1.0,
            },
            ..s.clone()
        };
        rank_by_plan(c, &on, w)
    })
);

#[cfg(feature = "controls")]
validation::negative_control!(
    foveation_puts_the_pointers_quads_first_and_off_the_centres,
    "priority by index with foveation on",
    expected = "is not among the first 4 submissions",
    check_foveation(true, &|_, _, w| w.iter().map(|w| w.address).collect())
);

#[cfg(feature = "controls")]
validation::negative_control!(
    the_periphery_drops_while_moving_and_completes_at_rest,
    "the drop kept at rest",
    expected = "at rest the cover does not reach the screen's level",
    check_periphery(&|c| Camera { rested: false, ..c })
);

#[cfg(feature = "controls")]
validation::negative_control!(
    with_no_pointer_the_order_is_centre_first,
    "row-major order",
    expected = "the planner's order is not the centre first",
    check_planner_centre_first(&|_, _, w| w.iter().map(|w| w.address).collect())
);

#[cfg(feature = "controls")]
validation::negative_control!(
    a_pointer_that_leaves_is_the_centre_within_one_plan,
    "a pointer kept from the plan before",
    expected = "the pointer left and the order is not the centre's",
    {
        let last = std::cell::Cell::new(None);
        check_pointer_leaves(&|c, s, w| {
            let kept = Camera {
                pointer: c.pointer.or(last.get()),
                ..*c
            };
            last.set(kept.pointer);
            rank_by_plan(&kept, s, w)
        })
    }
);

#[cfg(feature = "controls")]
validation::negative_control!(
    a_jump_cancels_exactly_the_stale_jobs,
    "a plan with its cancels dropped",
    expected = "the stale jobs are not the ones cancelled",
    check_stale_cancel(&|p| Plan {
        cancel: Vec::new(),
        ..p
    })
);

#[cfg(feature = "controls")]
validation::negative_control!(
    the_planner_keeps_to_its_limits,
    "a plan whose limits are ignored",
    expected = "over the",
    check_limits(&|c, s, w, f| {
        plan_with(
            c,
            &Settings {
                in_flight: 99,
                budget: 99,
                ..s.clone()
            },
            w,
            f,
        )
    })
);

#[cfg(feature = "controls")]
validation::negative_control!(
    the_stand_in_delivers_after_its_counted_delay,
    "a source with no delay",
    expected = "a job is delivered before its delay",
    check_stand_in(0)
);

#[cfg(feature = "controls")]
validation::negative_control!(
    the_stand_in_is_deterministic_and_drops_what_is_cancelled,
    "a cancelled job left in",
    expected = "a cancelled job was delivered",
    check_stand_in_log(false)
);

#[cfg(feature = "controls")]
validation::negative_control!(
    a_stand_in_quad_is_never_a_real_one,
    "a stand-in key built as a real one",
    expected = "a real quad is found under a stand-in's key",
    check_keys_apart(Source::cpu())
);

fn check_default_weights(settings: Settings) {
    assert_eq!(
        [
            settings.w_visible,
            settings.w_zoom,
            settings.w_complexity,
            settings.foveation.weight
        ],
        [10.0, 2.0, 3.0, 1.0],
        "the weights are not the contract's 10, 2, 3, 1"
    );
    assert_eq!(
        settings.focus_radius, 0.25,
        "r_f is not a quarter of a view"
    );
    assert_eq!(
        settings.max_drop, 2,
        "the periphery drops at most two levels"
    );
}

#[test]
fn the_default_weights_are_the_contracts() {
    check_default_weights(Settings::default());
}

#[cfg(feature = "controls")]
validation::negative_control!(
    the_default_weights_are_the_contracts,
    "a weight changed from the contract's",
    expected = "the weights are not the contract's",
    check_default_weights(Settings {
        w_complexity: 4.0,
        ..Settings::default()
    })
);

// --- Pins, cost, ancestors and the draw list -----------------------------------------------------------------------

#[cfg(feature = "controls")]
use super::cache::Fault;
use super::draw::{draw_list, pin_draws, uv_of};

fn quad_budget(n: usize, quads: usize) -> usize {
    quads * n * n * size_of::<Outcome>()
}

fn check_pins(make: &dyn Fn(usize) -> QuadCache) {
    let n = 4;
    let mut cache = make(quad_budget(n, 3));
    let (baseline, ancestor) = (key_of(lvl(0, 0, 0), n), key_of(lvl(1, 0, 0), n));
    assert!(cache.insert(baseline.clone(), outcomes_body(n)));
    assert!(cache.insert(ancestor.clone(), outcomes_body(n)));
    assert!(cache.pin(&baseline) && cache.pin(&ancestor));
    for i in 0..1000 {
        cache.insert(key_of(lvl(5, i, 0), n), outcomes_body(n));
    }
    assert!(
        cache.contains(&baseline) && cache.contains(&ancestor),
        "a pinned quad was evicted"
    );
    assert!(cache.bytes() <= quad_budget(n, 3), "the budget is past");
    cache.unpin_all();
    for i in 0..10 {
        cache.insert(key_of(lvl(6, i, 0), n), outcomes_body(n));
    }
    assert!(
        !cache.contains(&baseline),
        "an unpinned quad outlived the inserts"
    );
}

#[test]
fn pinned_quads_survive_the_inserts_that_evict_the_rest() {
    check_pins(&QuadCache::with_budget);
}

#[cfg(feature = "controls")]
validation::negative_control!(
    pinned_quads_survive_the_inserts_that_evict_the_rest,
    "a cache that evicts pinned quads",
    expected = "a pinned quad was evicted",
    check_pins(&|b| QuadCache::faulty(b, Fault::IgnorePins))
);

fn check_cost(make: &dyn Fn(usize) -> QuadCache) {
    let n = 4;
    let mut cache = make(quad_budget(n, 3));
    let dear = key_of(lvl(3, 0, 0), n);
    assert!(cache.insert_costed(dear.clone(), outcomes_body(n), Cost::from_zero(10.0)));
    for i in 1..=3 {
        assert!(cache.insert_costed(
            key_of(lvl(3, i, 0), n),
            outcomes_body(n),
            Cost::from_zero(1.0)
        ));
    }
    assert!(
        cache.contains(&dear),
        "the dear quad was evicted before cheap, newer ones"
    );
    // With equal costs it is the least recently used.
    let mut plain = make(quad_budget(n, 3));
    for i in 0..4 {
        assert!(plain.insert(key_of(lvl(3, i, 0), n), outcomes_body(n)));
    }
    assert!(
        !plain.contains(&key_of(lvl(3, 0, 0), n)),
        "equal costs did not evict the least recently used"
    );
}

#[test]
fn a_dear_quad_outlives_cheaper_newer_ones() {
    check_cost(&QuadCache::with_budget);
}

#[cfg(feature = "controls")]
validation::negative_control!(
    a_dear_quad_outlives_cheaper_newer_ones,
    "a cache that ignores cost",
    expected = "the dear quad was evicted",
    check_cost(&|b| QuadCache::faulty(b, Fault::IgnoreCost))
);

type Nearest = dyn Fn(&QuadCache, &QuadKey) -> Option<QuadAddress>;

fn check_nearest(nearest: &Nearest) {
    let n = 4;
    let mut cache = QuadCache::default();
    let cell = lvl(3, 5, 6);
    let key = key_of(cell, n);
    assert_eq!(nearest(&cache, &key), None, "an ancestor of nothing");
    assert!(cache.insert(key_of(lvl(0, 0, 0), n), outcomes_body(n)));
    assert_eq!(nearest(&cache, &key), Some(lvl(0, 0, 0)), "the root only");
    assert!(cache.insert(key_of(lvl(2, 2, 3), n), outcomes_body(n)));
    assert_eq!(
        nearest(&cache, &key),
        Some(lvl(2, 2, 3)),
        "the parent is not the nearest"
    );
    assert!(cache.insert(key.clone(), outcomes_body(n)));
    assert_eq!(
        nearest(&cache, &key),
        Some(lvl(2, 2, 3)),
        "a cell is its own ancestor"
    );
}

#[test]
fn the_nearest_ancestor_is_the_finest_held_above_the_cell() {
    check_nearest(&|c, k| c.nearest_ancestor(k).map(|(a, _)| a));
}

#[cfg(feature = "controls")]
validation::negative_control!(
    the_nearest_ancestor_is_the_finest_held_above_the_cell,
    "the coarsest held ancestor",
    expected = "the parent is not the nearest",
    check_nearest(&|c, k| {
        (0..=k.address.level - 1).find_map(|level| {
            let a = k.address.ancestor_at(level)?;
            c.contains(&QuadKey {
                address: a,
                ..k.clone()
            })
            .then_some(a)
        })
    })
);

fn check_draw_list(order_stale_last: bool, whole_uv: bool) {
    let n = 4;
    let mut cache = QuadCache::default();
    let ancestor = lvl(1, 0, 0);
    assert!(cache.insert(key_of(ancestor, n), outcomes_body(n)));
    let held = lvl(3, 7, 7);
    assert!(cache.insert(key_of(held, n), outcomes_body(n)));
    let cells: Vec<QuadAddress> = ancestor
        .children()
        .expect("children")
        .iter()
        .flat_map(|c| c.children().expect("children"))
        .collect();
    let mut wanted = cells.clone();
    wanted.push(held);
    wanted.push(lvl(3, -9, -9));
    let key = |a| key_of(a, n);
    let mut draws = draw_list(&wanted, &cache, &key);
    if order_stale_last {
        draws.reverse();
    }
    assert_eq!(draws.len(), 17, "sixteen stale cells and the held one");
    let first_fresh = draws.iter().position(|d| !d.stale).expect("a fresh draw");
    assert!(
        draws[first_fresh..].iter().all(|d| !d.stale) && first_fresh == 16,
        "a stale draw is after a fresh one"
    );
    let fresh = draws[first_fresh];
    assert_eq!(fresh.from, held);
    assert_eq!(fresh.uv, [0.0, 0.0, 1.0, 1.0], "a held cell is drawn whole");
    let mut area = 0.0;
    for d in draws.iter().filter(|d| d.stale) {
        let uv = if whole_uv { [0.0, 0.0, 1.0, 1.0] } else { d.uv };
        assert_eq!(d.from, ancestor);
        assert_eq!(
            uv,
            uv_of(d.cell, ancestor),
            "a stale cell is not drawn from its place in the ancestor"
        );
        area += (uv[2] - uv[0]) * (uv[3] - uv[1]);
    }
    assert!(
        (area - 1.0).abs() < 1e-12,
        "the ancestor's parts do not tile it: {area}"
    );
}

#[test]
fn the_draw_list_draws_ancestors_stale_where_cells_are_missing() {
    check_draw_list(false, false);
}

#[cfg(feature = "controls")]
validation::negative_control!(
    the_draw_list_draws_ancestors_stale_where_cells_are_missing,
    "an ancestor drawn whole into every cell",
    expected = "a stale cell is not drawn from its place",
    check_draw_list(false, true)
);

#[test]
fn stale_draws_go_before_fresh_ones() {
    check_draw_list(false, false);
    rejects("stale draws after the fresh ones", || {
        check_draw_list(true, false)
    });
}

#[cfg(feature = "controls")]
validation::negative_control!(
    stale_draws_go_before_fresh_ones,
    "stale draws after the fresh ones",
    expected = "a stale draw is after a fresh one",
    check_draw_list(true, false)
);

type KeyOf<'a> = dyn Fn(QuadAddress) -> QuadKey + 'a;
type Pinner = dyn Fn(&[super::draw::Draw], &mut QuadCache, &KeyOf<'_>);

fn check_frame_pins(pin: &Pinner) {
    let n = 4;
    let mut cache = QuadCache::default();
    let (ancestor, held) = (lvl(1, 0, 0), lvl(3, 7, 7));
    cache.insert(key_of(ancestor, n), outcomes_body(n));
    cache.insert(key_of(held, n), outcomes_body(n));
    cache.insert(key_of(lvl(4, 0, 0), n), outcomes_body(n));
    let key = |a| key_of(a, n);
    let draws = draw_list(&[lvl(3, 0, 0), held], &cache, &key);
    pin(&draws, &mut cache, &key);
    assert!(
        cache.is_pinned(&key(ancestor)) && cache.is_pinned(&key(held)),
        "a drawn quad is not pinned"
    );
    assert!(
        !cache.is_pinned(&key(lvl(4, 0, 0))),
        "an undrawn quad is pinned"
    );
}

#[test]
fn the_pins_of_a_frame_are_the_quads_it_draws() {
    check_frame_pins(&|d, c, k| pin_draws(d, c, k));
}

#[cfg(feature = "controls")]
validation::negative_control!(
    the_pins_of_a_frame_are_the_quads_it_draws,
    "a frame that pins nothing",
    expected = "a drawn quad is not pinned",
    check_frame_pins(&|_, cache, _| cache.unpin_all())
);

fn patterned(n: usize, base: u32) -> Body {
    let outcomes = (0..n * n)
        .map(|k| Outcome {
            state: base + (k % n + n * (k / n)) as u32,
            detail: 0,
        })
        .collect();
    Body::Outcomes {
        field: Field {
            size: [n; 2],
            outcomes,
        },
        why: FieldError::NoRecords,
    }
}

fn check_fill(ignore_uv: bool) {
    let n = 4;
    let grid = Grid::covering([0.0, 0.0, 2.0, 1.0], 0, 99);
    assert_eq!(grid.len(), 2, "two cells");
    let (own, ancestor) = (patterned(n, 100), patterned(n, 200));
    let quarter = [0.25, 0.5, 0.5, 0.75];
    let uv = if ignore_uv {
        [0.0, 0.0, 1.0, 1.0]
    } else {
        quarter
    };
    let picture = assemble_from(
        &grid,
        n,
        &[Some((&own, [0.0, 0.0, 1.0, 1.0])), Some((&ancestor, uv))],
    )
    .expect("a picture");
    let field = picture.field();
    assert_eq!(field.size, [8, 4]);
    for y in 0..n {
        for x in 0..n {
            assert_eq!(
                field.outcomes[y * 8 + x].state,
                100 + (x + n * y) as u32,
                "the held cell is not its own quad at ({x}, {y})"
            );
            assert_eq!(
                field.outcomes[y * 8 + n + x].state,
                200 + (1 + n * 2) as u32,
                "the filled cell is not the ancestor's texel (1, 2) at ({x}, {y})"
            );
        }
    }
}

#[test]
fn a_cell_shown_from_an_ancestor_repeats_its_texels() {
    check_fill(false);
}

#[cfg(feature = "controls")]
validation::negative_control!(
    a_cell_shown_from_an_ancestor_repeats_its_texels,
    "the part's rectangle ignored",
    expected = "the filled cell is not the ancestor's texel",
    check_fill(true)
);

/// Three cells in a row, two counted with counts of their own and one whose steps are not known between them, joined:
/// every texel's steps are its own cell's, and the uncounted cell's are [`NO_STEPS`]. `swapped` exchanges the counted
/// cells' steps.
fn check_joined_steps(swapped: bool) {
    let n = 4;
    let grid = Grid::covering([0.0, 0.0, 3.0, 1.0], 0, 99);
    assert_eq!(grid.len(), 3, "three cells");
    let sim = sim(2.0);
    let march = Cpu
        .stored_at(&sim, [n; 2], 0, Some(0), &Cancel::new())
        .expect("the march")
        .expect("nothing cancels it");
    let counts = |base: u32| (0..(n * n) as u32).map(|i| base + i).collect::<Vec<_>>();
    let with = |steps: Option<Vec<u32>>| {
        Body::Stored(Stored {
            steps,
            ..march.clone()
        })
    };
    let (a, b) = if swapped { (200, 100) } else { (100, 200) };
    let bodies = [with(Some(counts(a))), with(None), with(Some(counts(b)))];
    let parts = bodies.each_ref().map(|b| Some((b, [0.0, 0.0, 1.0, 1.0])));
    let Some(Body::Stored(joined)) = assemble_from(&grid, n, &parts) else {
        panic!("a picture of records");
    };
    let steps = joined.steps.expect("the counted cells' steps");
    assert_eq!(steps.len(), 3 * n * n);
    for y in 0..n {
        for x in 0..n {
            let i = (x + n * y) as u32;
            let got = [0, 1, 2].map(|c| steps[y * 3 * n + c * n + x]);
            assert_eq!(
                got,
                [100 + i, NO_STEPS, 200 + i],
                "the joined steps are not each cell's own at ({x}, {y})"
            );
        }
    }
}

#[test]
fn joined_quads_keep_their_own_interval_steps() {
    check_joined_steps(false);
}

#[cfg(feature = "controls")]
validation::negative_control!(
    joined_quads_keep_their_own_interval_steps,
    "two cells' steps exchanged",
    expected = "the joined steps are not each cell's own",
    check_joined_steps(true)
);

// ---- Reuse from the axes' repetition. ------------------------------------------------------------------------------
//
// Criteria, written before the first run:
//
// - The canonical address is read off the plane's axes. On the plane `z_α × z_β` with `q₂ = π·ê_β` the period of `v` is
//   exactly one cell at level 0, so the cells `(0, 0, j)` for every `j` have the canonical address `(0, 0, 0)`, and at
//   level 1 the cell `(i, j)` has `(i, j mod 2)`; a cell inside the first period is its own. On the plane with
//   `q₂ = ê_β` the period `π` is no whole number of cells at any level 0..=30, and no cell has an image. Control: a
//   period read as the next whole number of cells puts the cells of the second period in the first.
// - A period copy equals the quad computed directly at the image address, on the latent plane at `N = 6`, levels 0 and
//   1, images one and two periods on each side. The engine holds the plane at f32 (`field::latent`), so `q₂ = π` is
//   `π(1 + ρ)` with `|ρ| ≤ 2⁻²⁴`, and the image's `z_β` is the canonical texel's plus `2kπ(1 + ρ)`, not `2kπ`: the copy
//   is off by `δ = 2kπ·2⁻²⁴·2` (twice the half-ulp bound, `k` the periods between the two quads) in `z_β`. The criteria: every
//   one of the twelve f32 words of the `ICDescriptor` differs by at most `4δ·max(1, |word|)` plus 2 ulps; the outcome
//   `(state, detail)` of a copy differs from the direct quad's on at most 5% of the texels. The bit-identical count, the
//   largest difference against its bound and the outcome mismatches are printed. Control: a copy offset by one texel row.
// - A pole crossing on the spherical shape sphere's real decode and march: the quad at the image address of level 1
//   and 2 (rows past `t = 1` and below `t = 0`, columns inside and past the root) has each texel's decoded state, in
//   f64, within 1e-9 of the canonical quad's texel the image names (rows reversed, columns half a period on), and each
//   outcome equal where the narrowed records are bit-identical (at least 90% are). Controls: a straight copy of the
//   canonical quad's rows, and the canonical quad without the half shift.
// - At level 0 a pole crossing is no image (half a period is half a cell): the cell is its own canonical quad.
// - The cache keys on the canonical address: the three cells `(0, 0, −1..=1)` of the latent plane ask for one quad, and
//   the picture of the three held cells, the one quad stored, has the quad's block in each. Control: a key on the raw
//   address asks for three.
// - Copied pixels are repeats: a cell that is an image counts as `Count::Repeat`, which the area statistics do not
//   count, and its own cell as a system; of the three cells, two are repeats. Control: every cell counted a system.

use super::grid::{cell_bodies, count_of, is_reused, reused_cells};
use super::repeat::{Image, Repeats};
use crate::chart_authoring::Repetition;
use crate::edge::area;
use crate::edge::{Count, Resolved};
use crate::field::{Marcher, Record};
use crate::first_slice::{narrow, outcome as march_outcome, records, uniforms};
use crate::first_slice::{HeggieRk4, Outcome as Fate};
use kernel::chart::{ShapeMap, ShapeSphere};

const PI: f64 = core::f64::consts::PI;
const REUSE_HORIZON: f64 = 2.0;

fn e_vec(k: usize, c: f64) -> [f64; 8] {
    core::array::from_fn(|i| if i == k { c } else { 0.0 })
}

/// The plane `z_α × z_β` with `z_β = (2v − 1)·scale`: a period of `π/scale` in `v`.
fn beta_plane(scale: f64) -> Plane {
    Plane {
        z0: [0.0; 8],
        q1: e_vec(0, 1.0),
        q2: e_vec(1, scale),
    }
}

fn beta_anchor(scale: f64) -> SimConfig {
    SimConfig {
        plane: beta_plane(scale),
        ..sim(REUSE_HORIZON)
    }
}

fn at(level: i32, i: i32, j: i32) -> QuadAddress {
    QuadAddress { level, i, j }
}

fn check_aligned(repeats: &Repeats) {
    for j in -3..=4 {
        assert_eq!(
            repeats.image(at(0, 0, j)).canonical,
            at(0, 0, 0),
            "canonical: level 0, row {j}"
        );
    }
    for (j, want) in [(-2, 0), (-1, 1), (0, 0), (1, 1), (2, 0), (3, 1), (4, 0)] {
        assert_eq!(
            repeats.image(at(1, 1, j)).canonical,
            at(1, 1, want),
            "canonical: level 1, row {j}"
        );
    }
}

#[test]
fn reuse_canonical_address_from_the_axes() {
    check_aligned(&Repeats::of_plane(&beta_plane(PI)));
}

validation::negative_control!(
    reuse_canonical_address_from_the_axes,
    "a plane whose axes do not repeat",
    expected = "canonical: level 0",
    check_aligned(&Repeats::none())
);

/// A third-body sim whose plane would repeat if it were the latent chart's.
fn third_body_anchor() -> SimConfig {
    let latent = beta_anchor(PI);
    SimConfig {
        chart: crate::contract::sim_config::Chart {
            id: ChartId::third_body([1.0, 1.0, 1.0]).expect("positive masses"),
            ..latent.chart
        },
        ..latent
    }
}

fn check_no_repeats_off_the_latent_chart(repeats: &dyn Fn(&SimConfig) -> Repeats) {
    let anchor = third_body_anchor();
    let repeats = repeats(&anchor);
    assert!(repeats.is_none(), "a third-body chart has latent repeats");
    for address in [at(0, 0, 1), at(0, 0, -2), at(1, 1, 3), at(1, 0, -2)] {
        assert_eq!(
            repeats.image(address).canonical,
            address,
            "a third-body cell {address} has a canonical quad"
        );
    }
}

#[test]
fn reuse_reads_the_chart_that_declares_it() {
    // Criterion, written before the run: a third-body sim has no repetition and no reuse, at every call site; the
    // same plane under the latent chart repeats.
    check_no_repeats_off_the_latent_chart(&|s| Repeats::of_sim(s));
    let anchor = third_body_anchor();
    for address in [at(0, 0, 1), at(1, 1, 3)] {
        assert!(!is_reused(&anchor, address), "reused: {address}");
        let key = |a: QuadAddress| cpu_key(&anchor, &Quad { address: a, n: 4 });
        assert_ne!(key(address), key(at(0, 0, 0)), "keyed as another quad");
    }
    let grid = Grid::covering([0.0, -4.0, 1.0, 4.0], 0, 64);
    assert_eq!(reused_cells(&grid, &anchor)[0], 0, "reused cells");
    // The latent chart over the same plane does repeat: the property is not vacuous.
    assert!(!Repeats::of_sim(&beta_anchor(PI)).is_none());
    assert!(
        reused_cells(&grid, &beta_anchor(PI))[0] > 0,
        "no latent reuse"
    );
}

validation::negative_control!(
    reuse_reads_the_chart_that_declares_it,
    "the chart check removed: the plane read as the latent chart's",
    expected = "has latent repeats",
    check_no_repeats_off_the_latent_chart(&|s| Repeats::of_plane(&s.plane))
);

fn check_misaligned(repeats: &dyn Fn(i32) -> Repeats) {
    for level in 0..=30 {
        for j in [-2, -1, 1, 2, 5] {
            let a = at(level, 0, j);
            assert_eq!(
                repeats(level).image(a).canonical,
                a,
                "misaligned: the cell {a} of a period that is no whole number of cells has an image"
            );
        }
    }
}

#[test]
fn reuse_refuses_a_period_off_the_lattice() {
    let plane = beta_plane(1.0);
    check_misaligned(&|_| Repeats::of_plane(&plane));
}

validation::negative_control!(
    reuse_refuses_a_period_off_the_lattice,
    "the period rounded up to a whole number of cells",
    expected = "misaligned:",
    check_misaligned(&|level| {
        let cells = (PI * (1u64 << level) as f64).ceil();
        Repeats::new([
            Repetition::none(),
            Repetition::periodic(cells / (1u64 << level) as f64),
        ])
    })
);

/// The index of `rho_angle` among [`ic_of`]'s words.
const RHO_ANGLE: usize = 7;

/// The twelve f32 words of a record's `ICDescriptor`.
fn ic_of(r: &Record) -> [f32; 12] {
    let i = &r.ic;
    [
        i.m0,
        i.m1,
        i.m2,
        i.q_mass,
        i.rho_mag,
        i.lambda_mag,
        i.rho_ratio,
        i.rho_angle,
        i.K_0,
        i.V_0,
        i.virial_ratio,
        i.r_min_pair_0,
    ]
}

fn stored_quad(anchor: &SimConfig, address: QuadAddress, n: usize) -> Stored {
    let quad = Quad { address, n };
    Cpu.stored(&quad.sim(anchor), quad.size()).expect("a quad")
}

/// What a period copy is compared on, over every image quad.
#[derive(Debug, Default)]
struct Measured {
    texels: usize,
    identical: usize,
    /// The largest difference over its bound.
    worst_ratio: f64,
    fate_mismatches: usize,
}

fn compare_period(image_of: &dyn Fn(&Repeats, QuadAddress) -> Image, shift_rows: bool) -> Measured {
    let (n, anchor) = (6, beta_anchor(PI));
    let repeats = Repeats::of_plane(&anchor.plane);
    let mut m = Measured::default();
    for address in [
        at(0, 0, -2),
        at(0, 0, -1),
        at(0, 0, 1),
        at(0, 0, 2),
        at(1, 0, 2),
        at(1, 1, 3),
        at(1, 1, -1),
        at(1, 0, -2),
    ] {
        let image = image_of(&repeats, address);
        let direct = stored_quad(&anchor, address, n);
        let source = stored_quad(&anchor, image.canonical, n);
        let Body::Stored(copy) = image.apply(&Body::Stored(source), n) else {
            panic!("a stored quad copies to a stored quad");
        };
        // The periods between the two quads, in cells over the period's.
        let side = f64::from(address.level);
        let periods = ((address.j - image.canonical.j) as f64 / 2f64.powf(side))
            .abs()
            .max(1.0);
        let delta = 2.0 * periods * PI * 2f64.powi(-24) * 2.0;
        for k in 0..n * n {
            // A copy offset by one texel row, for the control.
            let k_copy = if shift_rows { (k + n) % (n * n) } else { k };
            let (a, b) = (ic_of(&direct.records[k]), ic_of(&copy.records[k_copy]));
            let mut identical = true;
            for (w, (x, y)) in a.iter().zip(&b).enumerate() {
                let mut gap = f64::from((x - y).abs());
                // `ρ`'s angle is read modulo 2π: a direction on the cut is `0` in one quad and `2π − ε` in the other.
                if w == RHO_ANGLE {
                    gap = gap.min((2.0 * PI - gap).abs());
                }
                let size = f64::from(x.abs()).max(1.0);
                let bound = (4.0 * delta + 2.0 * f64::from(f32::EPSILON)) * size;
                identical &= x == y;
                m.worst_ratio = m.worst_ratio.max(gap / bound);
                assert!(
                    gap <= bound,
                    "period: texel {k} of {address} (copy of {}) differs by {gap:e} in word {w}, bound {bound:e}",
                    image.canonical
                );
            }
            m.texels += 1;
            m.identical += usize::from(identical);
            m.fate_mismatches +=
                usize::from(direct.field.outcomes[k] != copy.field.outcomes[k_copy]);
        }
    }
    assert!(
        m.fate_mismatches * 20 <= m.texels,
        "period: {} of {} outcomes differ",
        m.fate_mismatches,
        m.texels
    );
    m
}

#[test]
fn reuse_period_copy_equals_the_direct_quad() {
    let m = compare_period(&|r, a| r.image(a), false);
    println!("period copy: {m:?}");
}

validation::negative_control!(
    reuse_period_copy_equals_the_direct_quad,
    "a copy offset by one texel row",
    expected = "period:",
    {
        compare_period(&|r, a| r.image(a), true);
    }
);

/// The repeat quads compared with their sources on whole records, and the counts of what differs.
#[derive(Debug, Default)]
struct Equal {
    samples: usize,
    unequal: usize,
    /// The largest difference over the word's own size, over every word of every unequal record.
    worst: f64,
    /// Where the first one is.
    first: Option<String>,
}

/// Every sample of each repeat quad decoded and marched on its own, against the same sample of its canonical quad:
/// each record equal bit for bit (`Record`'s own `==`: `SimState`, word and `ICDescriptor`), the outcomes equal.
/// `marcher` is the march a quad's samples take.
fn compare_repeat_quads(
    marcher: &dyn Fn(&SimConfig, [usize; 2]) -> Marcher,
    scales: &[f64],
) -> Equal {
    let n = 4;
    let mut e = Equal::default();
    for &scale in scales {
        let anchor = beta_anchor(scale);
        let repeats = Repeats::of_plane(&anchor.plane);
        // Rows past the first period, below and above, at levels 2 and 3, across the whole of two periods.
        for level in [2, 3] {
            for j in -9..=9 {
                let address = at(level, 1, j);
                let image = repeats.image(address);
                if image.canonical == address {
                    continue;
                }
                let quad = |a: QuadAddress| {
                    let t = Quad { address: a, n };
                    let sim = t.sim(&anchor);
                    let m = marcher(&sim, t.size());
                    (0..n * n)
                        .map(|i| m.sample(i).expect("a sample"))
                        .collect::<Vec<_>>()
                };
                let (own, source) = (quad(address), quad(image.canonical));
                for (i, (a, b)) in own.iter().zip(&source).enumerate() {
                    e.samples += 1;
                    if a != b {
                        e.unequal += 1;
                        let (x, y) = (ic_of(&a.1), ic_of(&b.1));
                        for (p, q) in x.iter().zip(&y) {
                            e.worst = e
                                .worst
                                .max(f64::from((p - q).abs()) / f64::from(p.abs()).max(1.0));
                        }
                        e.first.get_or_insert_with(|| {
                            format!(
                                "scale {scale:.4}, {address} sample {i} against {}",
                                image.canonical
                            )
                        });
                    }
                }
            }
        }
    }
    e
}

fn reduced_march(sim: &SimConfig, size: [usize; 2]) -> Marcher {
    Marcher::new(sim, size, false).expect("a march")
}

const PERIOD_SCALES: [f64; 3] = [PI, 2.0 * PI, 4.0 * PI];

#[test]
fn reuse_reduction_makes_a_repeat_decode_bit_equal() {
    let e = compare_repeat_quads(&reduced_march, &PERIOD_SCALES);
    assert!(e.samples > 0, "no repeat quad was compared");
    assert_eq!(
        e.unequal, 0,
        "reduced: {} of {} samples differ from their source, first {:?}",
        e.unequal, e.samples, e.first
    );
}

validation::negative_control!(
    reuse_reduction_makes_a_repeat_decode_bit_equal,
    "a decode at the sample's own coordinate, with no reduction",
    expected = "reduced:",
    {
        let e = compare_repeat_quads(&|s, n| reduced_march(s, n).unreduced(), &PERIOD_SCALES);
        println!(
            "unreduced: {} of {} samples differ, worst relative word difference {:e}, first {:?}",
            e.unequal, e.samples, e.worst, e.first
        );
        assert_eq!(
            e.unequal, 0,
            "reduced: {} of {} samples differ from their source",
            e.unequal, e.samples
        );
    }
);

/// The shape sphere under the spherical map at f64: the identity at a pole holds to the rounding of `π`, so the chart
/// is held at the width the comparison is made at (at f32 the copy is off by the f32 `π`'s own error, 5e-8).
fn sphere_f64() -> ShapeSphere<f64> {
    ShapeSphere {
        map: ShapeMap::Spherical,
        n0: [0.0, 0.6, 0.8],
        e1: [1.0, 0.0, 0.0],
        e2: [0.0, -0.8, 0.6],
        scale: 1.0,
        inertia: 1.0,
        phase: 0.3,
        z_mass: [0.2, -0.4],
        z_mom: [0.1, -0.2, 0.3, 0.4],
    }
}

/// The spherical shape sphere's samples of the quad `address`: each texel's decoded state at f64, its narrowed record
/// words and its outcome.
fn sphere_quad(address: QuadAddress, n: usize) -> Vec<(Vec<f64>, Vec<u32>, Fate)> {
    let quad = Quad { address, n };
    let chart = sphere_f64();
    let key = uniforms(REUSE_HORIZON).expect("a horizon");
    (0..n * n)
        .map(|k| {
            let [u, v] = quad.sample(k % n, k / n);
            let ic = kernel::chart::Chart::decode::<kernel::generated::links::Defaults, f64>(
                &chart, u, v,
            )
            .ic;
            let words = records(core::slice::from_ref(&ic));
            let state =
                ic.m.iter()
                    .copied()
                    .chain(ic.r.iter().flatten().copied())
                    .chain(ic.p.iter().flatten().copied())
                    .collect();
            (state, words, march_outcome::<HeggieRk4>(&narrow(&ic), &key))
        })
        .collect()
}

/// The pole-crossing image `modify` makes of the cell `address` against the quad computed directly there.
fn compare_pole(modify: &dyn Fn(QuadAddress, Image) -> Image) -> (usize, usize) {
    let n = 5;
    let poles = Repeats::new(Repetition::shape_sphere(ShapeMap::Spherical));
    let (mut texels, mut identical) = (0, 0);
    for address in [
        at(1, 0, 2),
        at(1, 1, 2),
        at(1, 0, 3),
        at(1, 1, -1),
        at(2, 3, 5),
        at(2, 1, -2),
        at(2, 0, 7),
    ] {
        let image = modify(address, poles.image(address));
        let direct = sphere_quad(address, n);
        let source = sphere_quad(image.canonical, n);
        for (k, own) in direct.iter().enumerate() {
            let (x, y) = image.source(k % n, k / n, n);
            let from = &source[y * n + x];
            let gap = own
                .0
                .iter()
                .zip(&from.0)
                .map(|(a, b)| (a - b).abs())
                .fold(0.0, f64::max);
            assert!(
                gap <= 1e-9,
                "pole: texel {k} of {address} differs from {}'s ({x}, {y}) by {gap:e}",
                image.canonical
            );
            texels += 1;
            if own.1 == from.1 {
                identical += 1;
                assert_eq!(
                    own.2, from.2,
                    "pole: texel {k} of {address}: the outcomes differ where the records are bit-identical"
                );
            }
        }
    }
    (texels, identical)
}

#[test]
fn reuse_pole_crossing_reverses_rows_and_shifts_half_a_period() {
    let (texels, identical) = compare_pole(&|_, i| i);
    println!("pole crossing: {identical} of {texels} texels bit-identical");
    assert!(
        identical * 10 >= texels * 9,
        "pole: only {identical} of {texels} texels bit-identical"
    );
}

validation::negative_control!(
    reuse_pole_crossing_reverses_rows_and_shifts_half_a_period,
    "a straight copy of the rows",
    expected = "pole:",
    {
        compare_pole(&|_, i| Image {
            reverse: [false; 2],
            ..i
        });
    }
);

#[test]
fn reuse_pole_crossing_shifts_half_a_period() {
    compare_pole(&|_, i| i);
}

validation::negative_control!(
    reuse_pole_crossing_shifts_half_a_period,
    "the half shift dropped",
    expected = "pole:",
    {
        compare_pole(&|a, i| Image {
            canonical: QuadAddress {
                i: a.i,
                ..i.canonical
            },
            ..i
        });
    }
);

#[test]
fn reuse_pole_crossing_needs_whole_cells() {
    let poles = Repeats::new(Repetition::shape_sphere(ShapeMap::Spherical));
    // Level 0: half a period of θ is half a cell, so a cell across a pole is its own quad.
    for j in [-2, -1, 1, 2] {
        let a = at(0, 0, j);
        assert_eq!(poles.image(a).canonical, a, "half shift: {a} has an image");
    }
    // Level 1: the cell `(i, 2)` past `t = 1` is `(i + 1, 1)` read backwards.
    let image = poles.image(at(1, 0, 2));
    assert_eq!(image.canonical, at(1, 1, 1), "half shift: level 1");
    assert_eq!(image.reverse, [false, true]);
}

validation::negative_control!(
    reuse_pole_crossing_needs_whole_cells,
    "a repeat with no partner period",
    expected = "half shift:",
    {
        let no_partner = Repeats::new([Repetition::none(), Repetition::pole_crossing(0.0, 1.0)]);
        let image = no_partner.image(at(1, 0, 2));
        assert_eq!(image.canonical, at(1, 1, 1), "half shift: level 1");
    }
);

#[test]
fn reuse_cache_key_is_the_canonical_address() {
    let (n, anchor) = (4, beta_anchor(PI));
    let order = [at(0, 0, 0), at(0, 0, 1), at(0, 0, -1)];
    let mut cache = QuadCache::default();
    let todo = missing(&order, &anchor, n, &Source::cpu(), &cache);
    assert_eq!(
        todo.len(),
        1,
        "reuse: the three cells ask for {} quads",
        todo.len()
    );
    assert_eq!(todo[0].0.address, at(0, 0, 0));
    let body = Body::Stored(stored_quad(&anchor, at(0, 0, 0), n));
    assert!(cache.insert(todo[0].1.clone(), body.clone()));
    assert!(missing(&order, &anchor, n, &Source::cpu(), &cache).is_empty());
    let grid = Grid {
        level: 0,
        first: [0, -1],
        across: [1, 3],
    };
    let held = cell_bodies(&grid, &anchor, n, &Source::cpu(), &cache);
    assert!(held.iter().all(Option::is_some), "reuse: a cell is blank");
    let refs: Vec<Option<&Body>> = held.iter().map(|b| b.as_deref()).collect();
    let Some(Body::Stored(picture)) = assemble(&grid, n, &refs) else {
        panic!("no picture")
    };
    let Body::Stored(quad) = body else {
        panic!("stored")
    };
    for block in 0..3 {
        assert_eq!(
            picture.field.outcomes[block * n * n..(block + 1) * n * n],
            quad.field.outcomes[..],
            "reuse: block {block} is not the quad's"
        );
    }
}

validation::negative_control!(
    reuse_cache_key_is_the_canonical_address,
    "keys on the raw address",
    expected = "reuse: the three cells ask for 3 quads",
    {
        let (n, anchor) = (4, beta_anchor(PI));
        let order = [at(0, 0, 0), at(0, 0, 1), at(0, 0, -1)];
        let cache = QuadCache::default();
        let todo: Vec<_> = order
            .iter()
            .map(|&address| QuadKey {
                sim: SimKey::of(&anchor),
                address,
                n,
                source: Source::cpu(),
                copy: 0,
                landing: None,
                checkered: false,
            })
            .filter(|key| !cache.contains(key))
            .collect();
        assert_eq!(
            todo.len(),
            1,
            "reuse: the three cells ask for {} quads",
            todo.len()
        );
    }
);

fn check_counts(count: &dyn Fn(&SimConfig, QuadAddress) -> Count) {
    let anchor = beta_anchor(PI);
    let grid = Grid {
        level: 0,
        first: [0, -1],
        across: [1, 3],
    };
    let systems = grid
        .cells()
        .into_iter()
        .filter(|&a| {
            let r = Resolved {
                count: count(&anchor, a),
                ..Resolved::own([0.5, 0.5])
            };
            area::count(&r, false, true) == kernel::chart::energy::Count::System
        })
        .count();
    assert_eq!(systems, 1, "counts: {systems} of 3 cells count as systems");
    assert_eq!(
        reused_cells(&grid, &anchor),
        [2, 1],
        "counts: the reused cells"
    );
}

#[test]
fn reuse_copied_pixels_are_repeats() {
    check_counts(&count_of);
}

validation::negative_control!(
    reuse_copied_pixels_are_repeats,
    "every cell counted a system",
    expected = "counts:",
    check_counts(&|_, _| Count::System)
);

// --- Motion --------------------------------------------------------------------------------------------------------

use super::motion::{coarse_cover, prefetch_rect, Motion, MotionSettings};

fn check_gesture(settings: MotionSettings) {
    let mut motion = Motion::new(settings);
    let view = [0.0, 0.0, 1.0, 1.0];
    assert!(
        !motion.observe(0.0, view).moving,
        "a camera not yet seen is at rest"
    );
    let g = motion.observe(0.1, [0.1, 0.0, 1.1, 1.0]);
    assert!(g.moving, "a view that changed is not in a gesture");
    assert!(
        (g.velocity[0] - 1.0).abs() < 1e-9 && g.velocity[1] == 0.0,
        "the velocity is a tenth of a view in a tenth of a second"
    );
    let held = [0.1, 0.0, 1.1, 1.0];
    assert!(
        motion.observe(0.1 + settings.debounce * 0.5, held).moving,
        "the gesture ended before the debounce"
    );
    let rested = motion.observe(0.1 + settings.debounce * 1.5, held);
    assert!(!rested.moving, "the gesture never ended");
    assert_eq!(rested.velocity, [0.0; 2], "a rested view has a velocity");
}

#[test]
fn a_gesture_lasts_until_the_view_holds_still_for_the_debounce() {
    check_gesture(MotionSettings::default());
}

#[cfg(feature = "controls")]
validation::negative_control!(
    a_gesture_lasts_until_the_view_holds_still_for_the_debounce,
    "no debounce",
    expected = "a view that changed is not in a gesture",
    check_gesture(MotionSettings {
        debounce: 0.0,
        ..MotionSettings::default()
    })
);

fn check_cover(offset: i32) {
    let cells: Vec<QuadAddress> = (0..4)
        .flat_map(|j| (0..4).map(move |i| lvl(2, i, j)))
        .collect();
    let cover = coarse_cover(&cells, offset);
    assert_eq!(
        cover,
        vec![lvl(0, 0, 0)],
        "sixteen level-2 cells are one root's cover two levels up"
    );
    let finer = coarse_cover(&cells, 1);
    assert_eq!(finer.len(), 4, "one level up is a quarter of the cells");
    assert!(
        finer.iter().all(|c| c.level == 1),
        "the cover is of the level asked for"
    );
}

#[test]
fn the_cover_in_motion_is_the_cells_ancestors_each_once() {
    check_cover(2);
}

#[cfg(feature = "controls")]
validation::negative_control!(
    the_cover_in_motion_is_the_cells_ancestors_each_once,
    "no levels up",
    expected = "sixteen level-2 cells are one root's cover two levels up",
    check_cover(0)
);

fn check_prefetch(lookahead: f64) {
    let view = [0.0, 0.0, 1.0, 1.0];
    let ahead = prefetch_rect(view, [2.0, -1.0], lookahead, 2.0);
    assert_eq!(
        ahead,
        [0.0, -0.5, 1.0 + 1.0, 1.0],
        "the view reaches along its velocity and no further behind"
    );
    assert_eq!(
        prefetch_rect(view, [0.0; 2], lookahead, 2.0),
        view,
        "a view at rest is its own prefetch"
    );
}

#[test]
fn the_prefetch_reaches_along_the_velocity() {
    check_prefetch(0.5);
}

#[cfg(feature = "controls")]
validation::negative_control!(
    the_prefetch_reaches_along_the_velocity,
    "no look ahead",
    expected = "the view reaches along its velocity and no further behind",
    check_prefetch(0.0)
);

fn check_instant_pair(min_interval: f64) {
    let mut motion = Motion::new(MotionSettings {
        min_interval,
        ..MotionSettings::default()
    });
    motion.observe(0.0, [0.0, 0.0, 1.0, 1.0]);
    let first = motion.observe(0.1, [0.1, 0.0, 1.1, 1.0]);
    assert!(
        (first.velocity[0] - 1.0).abs() < 1e-12,
        "a tenth of a unit in a tenth of a second is one unit a second"
    );
    // The view changes again at the same instant: that is no velocity, and the last one stands.
    let again = motion.observe(0.1, [0.2, 0.0, 1.2, 1.0]);
    assert!(again.moving, "the change is still a gesture");
    assert_eq!(
        again.velocity, first.velocity,
        "two views at one instant give no runaway velocity"
    );
}

#[test]
fn two_views_at_one_instant_give_no_velocity() {
    check_instant_pair(MotionSettings::default().min_interval);
}

#[cfg(feature = "controls")]
validation::negative_control!(
    two_views_at_one_instant_give_no_velocity,
    "every interval gives a velocity",
    expected = "two views at one instant give no runaway velocity",
    check_instant_pair(0.0)
);

fn check_reach(reach: f64) {
    let view = [0.0, 0.0, 1.0, 1.0];
    let ahead = prefetch_rect(view, [1e6, -1e6], 0.5, reach);
    assert_eq!(
        ahead,
        [0.0, -2.0, 3.0, 1.0],
        "the prefetch reaches two view widths at most"
    );
}

#[test]
fn the_prefetch_stays_within_a_few_view_widths() {
    check_reach(MotionSettings::default().reach);
}

#[cfg(feature = "controls")]
validation::negative_control!(
    the_prefetch_stays_within_a_few_view_widths,
    "no reach limit",
    expected = "the prefetch reaches two view widths at most",
    check_reach(f64::INFINITY)
);

// ── the quad states ──────────────────────────────────────────────────────────────

mod quad_states {
    use std::collections::{BTreeSet, HashMap, HashSet};

    use super::super::draw::{draw_list, pin_draws};
    use super::super::planner::{plan, Delivery};
    use super::super::state::{Event, Facts, QuadState, MOVES};
    use super::*;

    type Move = (QuadState, Event, QuadState);

    /// A source that delivers an error for the addresses in `bad`, the stand-in's quads for the rest.
    struct Flaky {
        inner: StandIn,
        bad: Vec<QuadAddress>,
        jobs: HashMap<JobId, QuadAddress>,
    }

    impl QuadSource for Flaky {
        fn submit(&mut self, request: &Request) -> JobId {
            let job = self.inner.submit(request);
            self.jobs.insert(job, request.quad.address);
            job
        }
        fn poll(&mut self, budget: usize) -> Vec<Delivery> {
            let mut out = self.inner.poll(budget);
            for d in &mut out {
                if self.bad.contains(&self.jobs[&d.job]) {
                    d.result = Err("a pass that failed".to_owned());
                }
            }
            out
        }
        fn cancel(&mut self, job: JobId) {
            self.inner.cancel(job);
        }
        fn busy(&self) -> bool {
            self.inner.busy()
        }
        fn device(&self) -> crate::quadtree::device::Device {
            self.inner.device()
        }
    }

    const N: usize = 2;

    /// The planner, the source and the cache as the app runs them, with every quad's facts watched.
    struct Run {
        cache: QuadCache,
        source: Flaky,
        flight: Vec<(JobId, QuadKey)>,
        failed: Vec<QuadKey>,
        ranked: Vec<QuadAddress>,
        cells: Vec<QuadAddress>,
        seen: Vec<QuadAddress>,
        before: HashMap<QuadAddress, Facts>,
        observed: BTreeSet<Move>,
        settings: Settings,
    }

    fn key(a: QuadAddress) -> QuadKey {
        QuadKey::from(&sim(2.0), &Quad { address: a, n: N }, Source::StandIn)
    }

    impl Run {
        fn new(quads_held: usize, bad: Vec<QuadAddress>) -> Self {
            let mut probe = QuadCache::default();
            assert!(probe.insert(
                key(lvl(0, 0, 0)),
                Body::Outcomes {
                    field: StandIn::field(lvl(0, 0, 0), N),
                    why: FieldError::NoRecords,
                }
            ));
            Self {
                cache: QuadCache::with_budget(probe.bytes() * quads_held),
                source: Flaky {
                    inner: StandIn::new(1, 3),
                    bad,
                    jobs: HashMap::new(),
                },
                flight: Vec::new(),
                failed: Vec::new(),
                ranked: Vec::new(),
                cells: Vec::new(),
                seen: Vec::new(),
                before: HashMap::new(),
                observed: BTreeSet::new(),
                // Foveation off: a cell is asked for as itself, so the ranked cells are the keys asked for.
                settings: Settings {
                    source: Source::StandIn,
                    foveation: Foveation {
                        on: false,
                        weight: 0.0,
                    },
                    ..Settings::default()
                },
            }
        }

        fn facts(&self, a: QuadAddress, standing: &HashSet<QuadAddress>) -> Facts {
            let k = key(a);
            Facts {
                held: self.cache.contains(&k),
                in_flight: self.flight.iter().any(|(_, f)| *f == k),
                failed: self.failed.contains(&k),
                ranked: self.ranked.contains(&a),
                standing_in: standing.contains(&a),
            }
        }

        /// Reads every quad's facts and records the move of each whose state changed since the last read, as the one
        /// event whose fact flipped that the state's move is explained by.
        fn observe(&mut self) {
            let draws = draw_list(&self.cells, &self.cache, &key);
            let standing: HashSet<QuadAddress> =
                draws.iter().filter(|d| d.stale).map(|d| d.from).collect();
            for a in self.cells.iter().chain(standing.iter()) {
                if !self.seen.contains(a) {
                    self.seen.push(*a);
                }
            }
            for a in self.seen.clone() {
                let now = self.facts(a, &standing);
                let was = self.before.insert(a, now).unwrap_or_default();
                let (from, to) = (QuadState::of(was), QuadState::of(now));
                if from == to {
                    continue;
                }
                let flips = [
                    (was.held && !now.held, Event::Evict),
                    (!was.held && now.held, Event::Deliver),
                    (!was.failed && now.failed, Event::Fail),
                    (was.failed && !now.failed, Event::Forget),
                    (!was.in_flight && now.in_flight, Event::Submit),
                    (was.in_flight && !now.in_flight, Event::Cancel),
                    (!was.ranked && now.ranked, Event::Rank),
                    (was.ranked && !now.ranked, Event::Unrank),
                    (!was.standing_in && now.standing_in, Event::Cover),
                    (was.standing_in && !now.standing_in, Event::Uncover),
                ];
                // Of the facts that flipped, the event the planner and the cache would call it: the last listed that
                // the table could not tell apart is not guessed, the first that explains `from → to` is taken.
                let event = flips
                    .iter()
                    .filter(|(flipped, _)| *flipped)
                    .map(|(_, e)| *e)
                    .find(|e| MOVES.contains(&(from, *e, to)))
                    .or_else(|| flips.iter().find(|(f, _)| *f).map(|(_, e)| *e))
                    .expect("a state changed with no fact");
                self.observed.insert((from, event, to));
            }
        }

        /// One frame: the plan for `view` at `level`, its cancels, its submits, a poll, and the frame's draws pinned,
        /// each step read.
        fn frame(&mut self, view: [f64; 4], level: i32) {
            self.cells = Grid::covering(view, level, 64).cells();
            let wanted = wanted_cells(&self.cells);
            let camera = Camera {
                view,
                pointer: None,
                rested: true,
            };
            let failed = self.failed.clone();
            let p = plan(
                &self.settings,
                &sim(2.0),
                N,
                &Now {
                    camera: &camera,
                    wanted: &wanted,
                    cache: &self.cache,
                    in_flight: &self.flight,
                    failed: &|k| failed.contains(k),
                },
            );
            self.ranked = p.rank.clone();
            self.observe();
            for job in p.cancel {
                self.source.cancel(job);
                self.flight.retain(|(j, _)| *j != job);
                self.observe();
            }
            for r in &p.submit {
                let job = self.source.submit(r);
                self.flight.push((job, r.key.clone()));
                self.observe();
            }
            for d in self.source.poll(99) {
                let at = self.flight.iter().position(|(j, _)| *j == d.job).unwrap();
                let (_, k) = self.flight.remove(at);
                match d.result {
                    Ok(body) => {
                        self.cache.insert(k, body);
                    }
                    Err(_) => self.failed.push(k),
                }
                self.observe();
            }
            let draws = draw_list(&self.cells, &self.cache, &key);
            pin_draws(&draws, &mut self.cache, &key);
            self.observe();
        }

        fn frames(&mut self, count: usize, view: [f64; 4], level: i32) {
            for _ in 0..count {
                self.frame(view, level);
            }
        }

        /// A recompute's forgetting of failures.
        fn forget(&mut self) {
            self.failed.clear();
            self.observe();
        }
    }

    /// The scripted camera paths, and what they observed.
    fn scripts() -> BTreeSet<Move> {
        let home = [0.0, 0.0, 1.0, 1.0];
        let mut observed = BTreeSet::new();
        // Six quads held: the sixteen cells of level 2 thrash it, so ranked quads are evicted and re-queued, and the
        // level-1 quads drawn in place of their cells are stood in for. A quad fails and is forgotten at the end.
        let mut run = Run::new(6, vec![lvl(1, 1, 0), lvl(2, 1, 2)]);
        run.frames(4, home, 1);
        run.frames(6, [4.0, 4.0, 5.0, 5.0], 1);
        run.frames(10, home, 2);
        run.forget();
        run.frames(6, home, 2);
        // A jump away cancels what is in flight and leaves the held quads unranked; the return finds some evicted.
        run.frames(1, [8.0, 8.0, 9.0, 9.0], 2);
        run.frames(6, [8.0, 8.0, 9.0, 9.0], 2);
        run.frames(6, home, 1);
        run.frames(6, [0.5, 0.0, 1.5, 1.0], 1);
        observed.extend(run.observed);
        // Room for every quad: nothing is evicted, a zoom in stands the level-1 quads in until the finer arrive.
        let mut run = Run::new(100, Vec::new());
        run.frames(4, home, 1);
        run.frames(1, home, 2);
        run.frames(6, home, 2);
        run.frames(2, [0.25, 0.25, 1.25, 1.25], 2);
        run.frames(5, [3.0, 3.0, 4.0, 4.0], 1);
        run.frames(1, home, 2);
        observed.extend(run.observed);
        observed
    }

    fn check_table(table: &[Move]) {
        let observed = scripts();
        for m in &observed {
            assert!(
                table.contains(m),
                "a move the planner or the cache made is not in the table: {m:?}"
            );
        }
        for m in table {
            assert!(
                observed.contains(m),
                "a move of the table nothing in the scripts does: {m:?}"
            );
        }
    }

    fn check_pairs(table: &[Move]) {
        for from in QuadState::ALL {
            for event in Event::ALL {
                let listed: BTreeSet<QuadState> = table
                    .iter()
                    .filter(|(f, e, _)| *f == from && *e == event)
                    .map(|(_, _, t)| *t)
                    .collect();
                let got: BTreeSet<QuadState> = from.after(event).collect();
                assert_eq!(got, listed, "({from:?}, {event:?}) is not the table's");
            }
        }
    }

    #[test]
    fn quad_state_transitions() {
        check_table(MOVES);
        check_pairs(MOVES);
        // The table must reject: missing a move, or listing one nothing does.
        for k in 0..MOVES.len() {
            let mut missing = MOVES.to_vec();
            missing.remove(k);
            rejects("a table missing a move", || check_table(&missing));
        }
        let mut extra = MOVES.to_vec();
        extra.push((QuadState::Held, Event::Deliver, QuadState::Held));
        rejects("a table with a move nothing makes", || check_table(&extra));
        let mut other = MOVES.to_vec();
        other.pop();
        rejects("a table that `after` does not read", || check_pairs(&other));
    }

    fn check_classes(of: &dyn Fn(Facts) -> QuadState) {
        let on = |held, in_flight, failed, ranked, standing_in| {
            of(Facts {
                held,
                in_flight,
                failed,
                ranked,
                standing_in,
            })
        };
        assert_eq!(on(false, false, false, false, false), QuadState::NotHeld);
        assert_eq!(on(false, false, false, true, false), QuadState::Queued);
        assert_eq!(on(false, true, false, true, false), QuadState::InFlight);
        assert_eq!(on(true, false, false, true, false), QuadState::Held);
        assert_eq!(on(true, false, false, false, true), QuadState::Stale);
        assert_eq!(on(false, false, true, true, false), QuadState::Failed);
        // A quad held is held whatever else is said of it.
        assert_eq!(
            on(true, true, true, true, false),
            QuadState::Held,
            "a quad held is held whatever else is said of it"
        );
    }

    #[test]
    fn the_classifier_names_each_state() {
        check_classes(&QuadState::of);
        // A classifier that reads a job before the cache calls a held quad in flight.
        rejects("a classifier that ranks a job above the cache", || {
            check_classes(&|f| {
                if f.in_flight {
                    QuadState::InFlight
                } else {
                    QuadState::of(f)
                }
            })
        });
        rejects("a classifier that forgets stale", || {
            check_classes(&|f| {
                QuadState::of(Facts {
                    standing_in: false,
                    ..f
                })
            })
        });
    }

    #[cfg(feature = "controls")]
    validation::negative_control!(
        the_classifier_names_each_state,
        "a classifier that reads a job before the cache",
        expected = "a quad held is held whatever else is said of it",
        check_classes(&|f| if f.in_flight {
            QuadState::InFlight
        } else {
            QuadState::of(f)
        })
    );

    #[cfg(feature = "controls")]
    validation::negative_control!(
        quad_state_transitions,
        "a table missing the eviction of a held quad",
        expected = "a move the planner or the cache made is not in the table",
        check_table(
            &MOVES
                .iter()
                .copied()
                .filter(|m| *m != (QuadState::Held, Event::Evict, QuadState::NotHeld))
                .collect::<Vec<_>>()
        )
    );
}

// ---- The free-fall plane's quads. ----------------------------------------------------------------------------------
//
// Pass criteria, written before the run. The anchor is the free-fall preset at masses 3:4:5, its window the preset's
// ±1.5 about the origin.
// - **The quad is a cell of the anchor's window.** For every texel of the root and of two finer cells, the (ξ, η) the
//   quad's window gives at the texel's quad UV equals the anchor window's point at the texel's plane point, within
//   1e-12; the root quad's window is the anchor's bit for bit. Control: the quad's window is the cell's own
//   rectangle on the unit square (the window every other chart's quad takes), which samples (ξ, η) ∈ [0, 1]².
// - **Two windows are two keys.** Anchors that differ only in their window have different quad keys on this chart.
//   Control: a key that resets the window to the unit square gives the two anchors one key.
// - **The key keeps the user's masses bit for bit.** The quad's sim key and the cache key carry the anchor's
//   `ChartId` exactly. Control: the id rebuilt from the held f32 chart, which normalises the widened f32 masses again
//   and drifts from the f64 key at 3:4:5.

fn free_fall_anchor() -> SimConfig {
    use crate::outcome_presets::{masses_edit, Preset};
    let base = Preset::FreeFall.sim();
    let Some(crate::contract::set_field::SimField::Chart(chart)) =
        masses_edit(&base, [3.0, 4.0, 5.0])
    else {
        panic!("3:4:5 is a valid ratio");
    };
    SimConfig { chart, ..base }
}

fn free_fall_cells() -> [QuadAddress; 3] {
    [
        QuadAddress::root(),
        QuadAddress {
            level: 1,
            i: 0,
            j: 1,
        },
        QuadAddress {
            level: 3,
            i: 5,
            j: 2,
        },
    ]
}

fn check_quad_is_a_cell(cell_alone: bool) {
    let anchor = free_fall_anchor();
    assert_eq!(
        anchor.chart.window,
        Window {
            centre: [0.0; 2],
            half: [1.5; 2]
        },
        "the preset's window moved"
    );
    for address in free_fall_cells() {
        let quad = Quad { address, n: 4 };
        let window = if cell_alone {
            address.window()
        } else {
            quad.sim(&anchor).chart.window
        };
        if address == QuadAddress::root() && !cell_alone {
            assert_eq!(
                window, anchor.chart.window,
                "the root quad is not the anchor's window"
            );
        }
        for (x, y) in [(0, 0), (1, 2), (3, 3)] {
            let uv = quad.texel_uv(x, y);
            let got = window.at(uv[0], uv[1]);
            let want = anchor
                .chart
                .window
                .at(quad.sample(x, y)[0], quad.sample(x, y)[1]);
            assert!(
                (got[0] - want[0]).abs() < 1e-12 && (got[1] - want[1]).abs() < 1e-12,
                "the quad {address:?} samples {got:?} at texel ({x}, {y}), not the anchor window's {want:?}"
            );
        }
    }
}

#[test]
fn a_free_fall_quad_is_a_cell_of_the_anchors_window() {
    check_quad_is_a_cell(false);
}

validation::negative_control!(
    a_free_fall_quad_is_a_cell_of_the_anchors_window,
    "the quad's window is the cell's own rectangle on the unit square",
    expected = "not the anchor window's",
    check_quad_is_a_cell(true)
);

fn check_window_in_key(reset: bool) {
    let a = free_fall_anchor();
    let mut b = a.clone();
    b.chart.window.half = [0.75; 2];
    let quad = Quad::root(4);
    let key = |s: &SimConfig| {
        let mut k = cpu_key(s, &quad);
        if reset {
            let mut config = k.sim.config().clone();
            config.chart.window = Window::SQUARE;
            k.sim = SimKey::raw(config);
        }
        k
    };
    assert_ne!(key(&a), key(&b), "two free-fall windows share one quad key");
}

#[test]
fn free_fall_windows_are_separate_quad_keys() {
    check_window_in_key(false);
}

validation::negative_control!(
    free_fall_windows_are_separate_quad_keys,
    "a key that resets the window",
    expected = "share one quad key",
    check_window_in_key(true)
);

fn check_masses_kept(rebuild_from_f32: bool) {
    use crate::first_slice::SliceChart;
    let anchor = free_fall_anchor();
    let ChartId::ThirdBody { masses } = anchor.chart.id else {
        panic!("the anchor is not on the free-fall plane");
    };
    for address in free_fall_cells() {
        let quad = Quad { address, n: 4 };
        let mut sim = quad.sim(&anchor);
        if rebuild_from_f32 {
            sim.chart.id = crate::field::chart::third_body(masses).id();
        }
        let key = cpu_key(&anchor, &quad);
        for id in [sim.chart.id, key.sim.config().chart.id] {
            let ChartId::ThirdBody { masses: got } = id else {
                panic!("the quad left the free-fall plane");
            };
            assert_eq!(
                got.map(f64::to_bits),
                masses.map(f64::to_bits),
                "the quad's masses are not the user's"
            );
        }
    }
}

#[test]
fn a_free_fall_quad_keeps_the_users_masses_bit_for_bit() {
    check_masses_kept(false);
}

validation::negative_control!(
    a_free_fall_quad_keeps_the_users_masses_bit_for_bit,
    "the id rebuilt from the held f32 chart",
    expected = "the quad's masses are not the user's",
    check_masses_kept(true)
);

// --- The state map's source side: copies and the scheduler's firewall ------------------------------------------------
//
// Chart position colours a pixel by its system alone, so a copy in the extension is coloured as its canonical sample
// only if it is that sample. There is no Chart position colour on the CPU (it is derived in the fragment stage from the
// record's state, masses and playhead), so the colour's inputs stand in for it: the whole `Record` (`SimState`, word
// and `ICDescriptor`), compared bit for bit.
//
// - `chart_position_copies`: on the latent chart's lattice images (a period that is a whole number of cells, the
//   dyadic scales `π`, `2π`, `4π` of this plane), every texel of a cell past the first period, decoded on its own and
//   marched, equals bit for bit the texel `Image::source` names of the canonical quad read through `cell_bodies`, and
//   the cache keys the cell on the canonical address. Control: the same decode with no reduction (each copy decoded
//   from its own coordinate) differs. A plane whose period is off the lattice has no image: its cells are their own
//   quads, never a copy that is not bitwise.
// - `state_map_firewall`: the scheduler's decisions (rank, the keys submitted in order, the jobs cancelled) are
//   identical whatever stain graph the render state holds, because a stain edit writes no sim field and the plan reads
//   the sim key alone. Control: a scheduler that lets the stain choose the kernel variant (the one colour-side sim-key
//   field) decides differently.

use super::cache::QuadKey as Key;
use crate::contract::render_state::{Hover, Overlays, Palette, Playhead, RenderState, StainGraph};
use crate::contract::set_field::{Edit, RenderField};
use crate::contract::store::write;

/// The march a stored quad's samples take: the words marched too, as the field's own are.
fn worded_march(sim: &SimConfig, size: [usize; 2]) -> Marcher {
    Marcher::new(sim, size, true).expect("a march")
}

/// The copies of one scale's cells past the first period against the canonical quads through the production route:
/// `(texels compared, texels unequal, cells keyed off their canonical address)`.
fn copies_are_canonical(
    marcher: &dyn Fn(&SimConfig, [usize; 2]) -> Marcher,
    scale: f64,
) -> (usize, usize, usize) {
    let n = 4;
    let anchor = beta_anchor(scale);
    let repeats = Repeats::of_sim(&anchor);
    let (mut texels, mut unequal, mut mis_keyed) = (0, 0, 0);
    for level in [2, 3] {
        for j in -9..=9 {
            let cell = at(level, 1, j);
            let image = repeats.image(cell);
            if image.canonical == cell {
                continue;
            }
            mis_keyed += usize::from(
                cpu_key(&anchor, &Quad { address: cell, n }).address != image.canonical,
            );
            // The canonical quad held, as the cache holds it, and the cell read through its image.
            let mut cache = QuadCache::default();
            let canonical = Quad {
                address: image.canonical,
                n,
            };
            let body = Body::Stored(stored_quad(&anchor, image.canonical, n));
            assert!(cache.insert(cpu_key(&anchor, &canonical), body));
            let grid = Grid::covering(cell.rect(), level, 1);
            assert_eq!(grid.cells(), vec![cell], "the grid of one cell");
            let bodies = cell_bodies(&grid, &anchor, n, &Source::cpu(), &cache);
            let Some(Some(Body::Stored(copy))) = bodies.first().map(|b| b.as_deref()) else {
                panic!("copies: the cell {cell} is not filled from its canonical quad");
            };
            let quad = Quad { address: cell, n };
            let direct = marcher(&quad.sim(&anchor), quad.size());
            for (k, record) in copy.records.iter().enumerate() {
                let (_, own) = direct.sample(k).expect("a sample");
                texels += 1;
                unequal += usize::from(own != *record);
            }
        }
    }
    (texels, unequal, mis_keyed)
}

#[test]
fn chart_position_copies() {
    for scale in PERIOD_SCALES {
        let (texels, unequal, mis_keyed) = copies_are_canonical(&worded_march, scale);
        assert!(texels > 0, "copies: no copy was compared at scale {scale}");
        assert_eq!(
            (unequal, mis_keyed),
            (0, 0),
            "copies: of {texels} texels at scale {scale}, {unequal} differ from their canonical sample, {mis_keyed} cells are keyed off it"
        );
    }
    // Off the lattice a cell is its own quad.
    let off = Repeats::of_sim(&beta_anchor(1.0));
    for j in -9..=9 {
        assert_eq!(
            off.image(at(3, 1, j)).canonical,
            at(3, 1, j),
            "copies: a period off the lattice has no image"
        );
    }
}

validation::negative_control!(
    chart_position_copies,
    "each copy decoded from its own coordinate",
    expected = "copies:",
    {
        let (texels, unequal, mis_keyed) =
            copies_are_canonical(&|s, n| worded_march(s, n).unreduced(), 2.0 * PI);
        assert_eq!(
            (unequal, mis_keyed),
            (0, 0),
            "copies: of {texels} texels, {unequal} differ from their canonical sample"
        );
    }
);

/// The render state holding `stain`.
fn render_with(stain: StainGraph) -> RenderState {
    RenderState {
        stain_graph: stain,
        overlays: Overlays::default(),
        palette: Palette {},
        playhead: Playhead { t: 0.0 },
        hover: Hover::default(),
        debug_view: false,
        time_axis: None,
    }
}

/// What the scheduler decided: the rank, the submitted quads with their keys in order, the cancelled jobs.
type Decisions = (Vec<QuadAddress>, Vec<(QuadAddress, Key)>, Vec<JobId>);

/// The decisions for a view over the extension, with a quad held and a job in flight, under the state `sim` and
/// `render` are. `leak` is the control: a scheduler that reads the stain.
fn decisions(sim: &SimConfig, render: &RenderState, leak: bool) -> Decisions {
    let mut anchor = sim.clone();
    if leak && render.stain_graph != StainGraph::new() {
        anchor.kernel_variant = KernelVariant::BringUp;
    }
    let n = 8;
    let grid = Grid::covering([-2.5, -1.5, 3.5, 2.5], 1, 64);
    let cells = grid.cells();
    let wanted = wanted_cells(&cells);
    let camera = Camera {
        view: [-2.5, -1.5, 3.5, 2.5],
        pointer: Some([0.4, 0.3]),
        rested: false,
    };
    let mut cache = QuadCache::default();
    let held = Quad {
        address: cells[3],
        n,
    };
    assert!(cache.insert(cpu_key(&anchor, &held), outcomes_body(n)));
    let flying = Quad {
        address: cells[5],
        n,
    };
    let in_flight = [(JobId(7), cpu_key(&anchor, &flying))];
    let plan = plan(
        &Settings::default(),
        &anchor,
        n,
        &Now {
            camera: &camera,
            wanted: &wanted,
            cache: &cache,
            in_flight: &in_flight,
            failed: &|_| false,
        },
    );
    (
        plan.rank,
        plan.submit
            .into_iter()
            .map(|r| (r.quad.address, r.key))
            .collect(),
        plan.cancel,
    )
}

/// The decisions under each of `stains`, each written into the render state as a stain edit is, against the
/// first's; the number of stains that decide otherwise.
fn firewall_breaks(leak: bool) -> usize {
    let stains = [
        StainGraph::new(),
        crate::presets::outcome().expect("the outcome stain"),
        crate::presets::uv_quad().expect("the quad stain"),
    ];
    let (sim, mut render) = (beta_anchor(PI), render_with(StainGraph::new()));
    let base = decisions(&sim, &render, leak);
    assert!(
        !base.1.is_empty() && base.1.len() < base.0.len(),
        "firewall: the view submits some quads and not all"
    );
    let mut differ = 0;
    for stain in stains {
        let mut s = sim.clone();
        write(
            &mut s,
            &mut render,
            Edit::Render(RenderField::StainGraph(stain)),
        );
        assert_eq!(s, sim, "firewall: a stain edit wrote a sim field");
        differ += usize::from(decisions(&s, &render, leak) != base);
    }
    differ
}

#[test]
fn state_map_firewall() {
    assert_eq!(
        firewall_breaks(false),
        0,
        "firewall: the stain changed the scheduler's decisions"
    );
}

validation::negative_control!(
    state_map_firewall,
    "a scheduler that reads the stain",
    expected = "firewall:",
    {
        let differ = firewall_breaks(true);
        assert_eq!(
            differ, 0,
            "firewall: {differ} stains changed the scheduler's decisions"
        );
    }
);

// A cell past the square whose own coarse quad is the held one is drawn from it: the draw list walks the cell's own
// ancestors through the key, not its canonical quad's. At levels 0 and 1 the plane's period is not a whole number of
// the coarser cells, so the cover (levels -2 and -1) is held under raw addresses and no ancestor of the canonical quad
// is held. Control: the canonical quad's ancestors, which hold nothing here.
fn check_image_cell_fill(canonical_lineage: bool) {
    let (n, anchor) = (4, beta_anchor(PI));
    let key = |a: QuadAddress| cpu_key(&anchor, &Quad { address: a, n });
    let cell = at(1, 3, 6);
    let image = Repeats::of_sim(&anchor).image(cell);
    assert_ne!(image.canonical, cell, "fill: the cell is an image");
    let held = cell.ancestor_at(-1).expect("an ancestor");
    assert_ne!(
        key(held).address,
        image.canonical.ancestor_at(-1).expect("an ancestor")
    );
    let mut cache = QuadCache::default();
    assert!(cache.insert(key(held), outcomes_body(n)));
    let draws = if canonical_lineage {
        cache
            .nearest_ancestor(&key(cell))
            .map(|(from, _)| super::draw::Draw {
                cell,
                from,
                uv: super::draw::uv_of(cell, from),
                stale: true,
            })
            .into_iter()
            .collect()
    } else {
        draw_list(&[cell], &cache, &key)
    };
    let [d] = draws[..] else {
        panic!("fill: the image cell {cell} has no draw");
    };
    assert_eq!(
        (d.from, d.stale),
        (held, true),
        "fill: drawn from its own ancestor"
    );
    assert_eq!(d.uv, super::draw::uv_of(cell, held));
}

#[test]
fn a_cell_past_the_square_is_drawn_from_its_own_coarse_ancestor() {
    check_image_cell_fill(false);
}

validation::negative_control!(
    a_cell_past_the_square_is_drawn_from_its_own_coarse_ancestor,
    "the ancestors of the canonical quad",
    expected = "fill:",
    check_image_cell_fill(true)
);

// ---- The device in the key. ----------------------------------------------------------------------------------------

use super::device::{reported_driver, Device, Driver, Gpu, ModuleHash};
use crate::contract::fast_math::FastMath;

/// The WGSL the device tests hash: any text will do, two that differ by a character.
const MODULE_A: &str = "@compute @workgroup_size(1) fn main() {}";
const MODULE_B: &str = "@compute @workgroup_size(2) fn main() {}";

/// A native adapter's report: `name` on `backend`, from `vendor`.
fn adapter(backend: wgpu::Backend, name: &str, vendor: u32) -> wgpu::AdapterInfo {
    let mut info = wgpu::AdapterInfo::new(wgpu::DeviceType::IntegratedGpu, backend);
    info.name = name.to_owned();
    info.vendor = vendor;
    info
}

/// A Vulkan software adapter under `driver` running `module`.
fn lavapipe(driver: &str, module: ModuleHash) -> Device {
    Gpu::native(
        &adapter(wgpu::Backend::Vulkan, "llvmpipe", 0x10005),
        driver,
        module,
    )
    .expect("a native adapter with a driver")
}

fn check_device_in_key(make: &dyn Fn() -> QuadCache) {
    let quad = Quad {
        address: cell(1),
        n: 8,
    };
    let module = ModuleHash::of(MODULE_A);
    let gpu = lavapipe("Mesa 24.0.5", module);
    let on = |device: Device| QuadKey::from(&sim(2.0), &quad, Source::Real(device));
    let native = |backend, name: &str, vendor, driver: &str, module| {
        Source::Real(
            Gpu::native(&adapter(backend, name, vendor), driver, module).expect("a native adapter"),
        )
    };
    let key = |source: Source| QuadKey::from(&sim(2.0), &quad, source);
    // Each differs from the held GPU's identity in one part alone.
    let others: Vec<(&str, QuadKey)> = vec![
        ("the CPU", on(Device::Cpu)),
        (
            "the backend",
            key(native(
                wgpu::Backend::Metal,
                "llvmpipe",
                0x10005,
                "Mesa 24.0.5",
                module,
            )),
        ),
        (
            "the adapter's name",
            key(native(
                wgpu::Backend::Vulkan,
                "lavapipe",
                0x10005,
                "Mesa 24.0.5",
                module,
            )),
        ),
        (
            "the adapter's vendor",
            key(native(
                wgpu::Backend::Vulkan,
                "llvmpipe",
                0x1002,
                "Mesa 24.0.5",
                module,
            )),
        ),
        ("the driver", on(lavapipe("Mesa 24.1.0", module))),
        (
            "the module",
            on(lavapipe("Mesa 24.0.5", ModuleHash::of(MODULE_B))),
        ),
    ];
    let mut cache = make();
    assert!(cache.insert(on(gpu.clone()), outcomes_body(8)), "kept");
    assert!(
        cache.get(&on(gpu.clone())).is_some(),
        "the device it was kept under"
    );
    for (what, other) in &others {
        assert!(cache.get(other).is_none(), "a key differing in {what} hits");
    }
    // And the reverse: a CPU quad never serves a GPU view.
    let mut cache = make();
    assert!(cache.insert(on(Device::Cpu), outcomes_body(8)), "kept");
    assert!(cache.get(&on(Device::Cpu)).is_some(), "the CPU's own key");
    assert!(
        cache.get(&on(gpu)).is_none(),
        "a CPU quad serves a GPU view"
    );
}

#[test]
fn a_key_differs_when_any_part_of_the_device_does() {
    check_device_in_key(&QuadCache::default);
}

validation::negative_control!(
    a_key_differs_when_any_part_of_the_device_does,
    "a key without the driver's version reuses a quad across a driver update",
    expected = "a key differing in the driver hits",
    check_device_in_key(&|| QuadCache::faulty(1 << 20, Fault::IgnoreDriver))
);

type Native = dyn Fn(&wgpu::AdapterInfo, &str, ModuleHash) -> Result<Device, String>;

fn check_native(native: &Native) {
    let module = ModuleHash::of(MODULE_A);
    let vulkan = adapter(wgpu::Backend::Vulkan, "llvmpipe", 0x10005);
    // Metal reports no driver, so its reported driver is empty and its caller must give the system's version.
    let metal = adapter(wgpu::Backend::Metal, "Apple M2", 0);
    assert_eq!(reported_driver(&metal), "", "Metal reports no driver");
    assert!(
        native(&metal, &reported_driver(&metal), module).is_err(),
        "a native adapter with no driver version is keyed"
    );
    assert!(
        native(&vulkan, "  ", module).is_err(),
        "a native adapter with no driver version is keyed"
    );
    let gl = adapter(wgpu::Backend::Gl, "llvmpipe", 0x10005);
    assert!(
        native(&gl, "Mesa", module).is_err(),
        "a GL adapter is keyed"
    );
    let mut reported = vulkan.clone();
    reported.driver = "llvmpipe".to_owned();
    reported.driver_info = "Mesa 24.0.5".to_owned();
    assert_eq!(reported_driver(&reported), "llvmpipe Mesa 24.0.5");
    let Ok(Device::Gpu(g)) = native(&vulkan, &reported_driver(&reported), module) else {
        panic!("a Vulkan adapter with a driver is refused");
    };
    assert_eq!(g.driver, Driver::Version("llvmpipe Mesa 24.0.5".into()));
}

#[test]
fn a_native_device_without_a_driver_is_refused() {
    check_native(&Gpu::native);
}

validation::negative_control!(
    a_native_device_without_a_driver_is_refused,
    "a native adapter keyed with an unknown driver when it reports none",
    expected = "a native adapter with no driver version is keyed",
    check_native(&|info, driver, module| {
        Gpu::native(info, driver, module).or_else(|_| {
            Ok(Device::Gpu(std::sync::Arc::new(Gpu {
                api: crate::contract::profile::Api::Metal,
                adapter: info.name.clone(),
                vendor: String::new(),
                driver: Driver::Unknown,
                module,
            })))
        })
    })
);

fn check_web(web: &dyn Fn(&str, &str, ModuleHash) -> Device) {
    let module = ModuleHash::of(MODULE_A);
    let held = web("apple", "metal-3", module);
    let Device::Gpu(g) = &held else {
        panic!("the browser's device is the CPU");
    };
    assert_eq!(g.driver, Driver::Unknown, "the browser's driver");
    assert_eq!(
        held,
        web("apple", "metal-3", module),
        "the same browser adapter"
    );
    assert_ne!(held, web("nvidia", "metal-3", module), "the vendor");
    assert_ne!(held, web("apple", "common-3", module), "the architecture");
    let rebuilt = ModuleHash::of(MODULE_B);
    assert_ne!(held, web("apple", "metal-3", rebuilt), "the module");
    let native = lavapipe("Mesa 24.0.5", module);
    assert_ne!(held, native, "a native adapter");
    assert_ne!(held, Device::Cpu, "the CPU");
}

#[test]
fn the_browser_keys_on_vendor_architecture_and_module() {
    check_web(&Gpu::web);
}

validation::negative_control!(
    the_browser_keys_on_vendor_architecture_and_module,
    "a browser key without the architecture",
    expected = "the architecture",
    check_web(&|vendor, _, module| Gpu::web(vendor, "", module))
);

// ---- Supersampling copies through the planner and the cache. --------------------------------------------------------
//
// Pass criteria, written before the runs:
// - At rest with `E = 3` and room for every job, the plan asks for each wanted cell's copies 0 to 3, each once, under
//   distinct keys whose copy is the request's: every cell's copy 0 in rank order, then every cell's copy 1 in the same
//   order, and so on. In a gesture it asks for copy 0 alone. Control: a planner that ignores `E`.
// - The cache tells copies apart: copy 0 of a quad held, copy 1 of it is not, and each copy is found under its own key.
//   Control: a cache whose lookup ignores the copy.
// - A copy past 0 is keyed on the canonical quad where the image is a translation (a period) and on its own address
//   where the image crosses a pole (reflected); copy 0 is the canonical quad's either way. Control: the reflection
//   ignored.
// - The body drawn for a reflected cell's copy 0, and for a copy not yet held, is the canonical quad's read through the
//   cell's image, texel for texel; its copy 1, held under its own address, is drawn as held. Control: the image not
//   applied.

/// The plan at rest (`rested`) or not, `E = copies`, over `cells`, with room for every job.
fn copies_plan(cells: &[QuadAddress], copies: u32, rested: bool) -> Plan {
    let settings = Settings {
        in_flight: usize::MAX,
        budget: usize::MAX,
        copies,
        ..Settings::default()
    };
    let camera = Camera {
        rested,
        ..unit_camera(None)
    };
    plan_of(&camera, &settings, &wanted_cells(cells))
}

/// The plan's requests are `cells`' copies `0..=copies`, copy by copy in rank order, at rest; copy 0 alone in a gesture.
fn check_copies_planned(plan_copies: u32, copies: u32) {
    let cells = [lvl(1, 0, 0), lvl(1, 1, 0), lvl(1, 1, 1)];
    let at_rest = copies_plan(&cells, plan_copies, true);
    let rank = at_rest.rank.clone();
    let got: Vec<(QuadAddress, u32)> = at_rest
        .submit
        .iter()
        .map(|r| {
            assert_eq!(r.copy(), r.key.copy, "a request's copy is not its key's");
            (r.quad.address, r.copy())
        })
        .collect();
    let want: Vec<(QuadAddress, u32)> = (0..=copies)
        .flat_map(|k| rank.iter().map(move |&a| (a, k)))
        .collect();
    assert_eq!(
        got, want,
        "the plan's copies are not each cell's 0 to E, copy by copy"
    );
    let keys: Vec<&QuadKey> = at_rest.submit.iter().map(|r| &r.key).collect();
    for (k, key) in keys.iter().enumerate() {
        assert!(
            !keys[..k].contains(key),
            "two requests share a key: {:?}/{}",
            key.address,
            key.copy
        );
    }
    let moving = copies_plan(&cells, plan_copies, false);
    assert!(
        moving.submit.iter().all(|r| r.copy() == 0),
        "a gesture asked for a copy past 0"
    );
    assert_eq!(
        moving.submit.len(),
        cells.len(),
        "a gesture's plan lost a cell"
    );
}

#[test]
fn copies_the_plan_asks_for_every_copy_centre_first() {
    check_copies_planned(3, 3);
}

validation::negative_control!(
    copies_the_plan_asks_for_every_copy_centre_first,
    "a planner that ignores E",
    expected = "the plan's copies are not each cell's 0 to E",
    check_copies_planned(0, 3)
);

/// Copy 0 of a quad is put in `cache`; copy 1 is then missed, and found once put.
fn check_copies_cached(mut cache: QuadCache) {
    let (anchor, n) = (sim(2.0), 4);
    let quad = Quad::root(n);
    let key = |copy| QuadKey::of_copy(&anchor, &quad, Source::cpu(), copy);
    let body = |class: u32| Body::Outcomes {
        field: Field {
            size: [n; 2],
            outcomes: vec![
                Outcome {
                    state: class,
                    detail: 0
                };
                n * n
            ],
        },
        why: FieldError::NoRecords,
    };
    assert!(cache.insert(key(0), body(1)), "copy 0 was not kept");
    assert!(!cache.contains(&key(1)), "copy 1 is served copy 0's quad");
    assert!(cache.insert(key(1), body(2)), "copy 1 was not kept");
    let class = |c: &mut QuadCache, k| c.get(&key(k)).map(|b| b.field().outcomes[0].state);
    assert_eq!(class(&mut cache, 0), Some(1), "copy 0's entry");
    assert_eq!(class(&mut cache, 1), Some(2), "copy 1's entry");
}

#[test]
fn copies_the_cache_keeps_each_copy_apart() {
    check_copies_cached(QuadCache::default());
}

validation::negative_control!(
    copies_the_cache_keeps_each_copy_apart,
    "a cache whose lookup ignores the copy",
    expected = "copy 1 is served copy 0's quad",
    check_copies_cached(QuadCache::faulty(
        crate::quadtree::cache::BUDGET,
        Fault::IgnoreCopy
    ))
);

/// The address copies 0 and 1 of `own` are keyed on, under `repeats`, read through `keyed`.
fn copy_addresses(
    repeats: &Repeats,
    own: QuadAddress,
    keyed: &dyn Fn(Image, QuadAddress, u32) -> QuadAddress,
) -> [QuadAddress; 2] {
    [0, 1].map(|k| keyed(repeats.image(own), own, k))
}

fn check_copy_images(keyed: &dyn Fn(Image, QuadAddress, u32) -> QuadAddress) {
    // A period: the image is a translation, so every copy shares the canonical quad.
    let periodic = Repeats::of_sim(&beta_anchor(PI));
    let own = at(0, 0, 1);
    let canonical = periodic.image(own).canonical;
    assert_ne!(canonical, own, "the fixture's cell is its own quad");
    assert_eq!(
        copy_addresses(&periodic, own, keyed),
        [canonical; 2],
        "a translated image's copy is not the canonical quad's"
    );
    // A pole: the image is reflected, so past copy 0 the cell is its own quad.
    let poles = Repeats::new(Repetition::shape_sphere(ShapeMap::Spherical));
    let own = at(1, 0, 2);
    let image = poles.image(own);
    assert_eq!(
        image.reverse,
        [false, true],
        "the fixture's cell is not reflected"
    );
    assert_eq!(
        copy_addresses(&poles, own, keyed),
        [image.canonical, own],
        "a reflected image's copy 1 is keyed on the canonical quad"
    );
}

#[test]
fn copies_a_reflected_image_keeps_its_own_copies() {
    check_copy_images(&super::cache::keyed_address);
}

validation::negative_control!(
    copies_a_reflected_image_keeps_its_own_copies,
    "the reflection ignored",
    expected = "a reflected image's copy 1 is keyed on the canonical quad",
    check_copy_images(&|image, _, _| image.canonical)
);

/// Copies 0, 1 and 2 of a reflected cell drawn, through its image or not, with copy 0 held under the canonical quad and copy 1
/// under the cell's own address.
fn check_copy_bodies(through_image: bool) {
    let n = 4;
    let poles = Repeats::new(Repetition::shape_sphere(ShapeMap::Spherical));
    let own = at(1, 0, 2);
    let image = poles.image(own);
    let anchor = sim(2.0);
    let key_of = |k: u32| QuadKey {
        sim: SimKey::raw(anchor.clone()),
        address: super::cache::keyed_address(image, own, k),
        n,
        source: Source::cpu(),
        copy: k,
        landing: None,
        checkered: false,
    };
    let (centres, copy1) = (patterned(n, 100), patterned(n, 500));
    let mut cache = QuadCache::default();
    assert!(
        cache.insert(key_of(0), centres.clone()),
        "copy 0 was not kept"
    );
    assert!(
        cache.insert(key_of(1), copy1.clone()),
        "copy 1 was not kept"
    );
    let reflected = image.apply(&centres, n);
    assert_ne!(
        reflected.field(),
        centres.field(),
        "the fixture's image leaves the quad as it is"
    );
    let drawn = |k| {
        super::draw::held_copy(&cache, &poles, own, n, &key_of, k, (through_image, true))
            .expect("a body for the copy")
            .into_owned()
    };
    assert_eq!(
        drawn(0).field(),
        reflected.field(),
        "copy 0 is not drawn through its image"
    );
    assert_eq!(
        drawn(1).field(),
        copy1.field(),
        "copy 1 is not drawn as held"
    );
    assert_eq!(
        drawn(2).field(),
        reflected.field(),
        "a copy to come is not copy 0's picture"
    );
}

/// A quad at landing 3 with copy 0 held whole, copy 1 held checkered and copy 2 held whole (`compared` false: the
/// control's flavours not compared): the bundle is not of one flavour, and copy 1 is drawn as copy 0's picture, not its
/// own; with copy 1 held whole too, the bundle is of one flavour and copy 1 is drawn as held.
fn check_flavours(compared: bool) {
    let n = 4;
    let repeats = Repeats::none();
    let own = at(1, 0, 0);
    let anchor = sim(2.0);
    let key_of = |k: u32| {
        QuadKey::of_copy(&anchor, &Quad { address: own, n }, Source::cpu(), k).at_landing(Some(3))
    };
    let bodies = [patterned(n, 100), patterned(n, 500), patterned(n, 900)];
    let mut cache = QuadCache::default();
    for (k, checkered) in [(0, false), (1, true), (2, false)] {
        assert!(
            cache.insert(
                key_of(k).checkered_if(checkered),
                bodies[k as usize].clone()
            ),
            "copy {k} was not kept"
        );
    }
    let drawn = |cache: &QuadCache, k| {
        super::draw::held_copy(cache, &repeats, own, n, &key_of, k, (true, compared))
            .expect("a body for the copy")
            .into_owned()
    };
    assert!(
        !super::draw::flavours_held(&cache, &key_of, 3, compared),
        "a bundle part checkered and part whole reads as one flavour"
    );
    assert_eq!(
        drawn(&cache, 1).field(),
        bodies[0].field(),
        "copy 1, checkered beside a whole copy 0, is drawn as its own"
    );
    assert_eq!(
        drawn(&cache, 2).field(),
        bodies[2].field(),
        "copy 2 is not drawn as held"
    );
    cache.insert(key_of(1), bodies[1].clone());
    assert!(
        super::draw::one_flavour(&cache, &key_of, 3),
        "a bundle held whole reads as two flavours"
    );
    assert_eq!(
        drawn(&cache, 1).field(),
        bodies[1].field(),
        "copy 1 is not drawn as held"
    );
}

#[test]
fn checkerboard_bundle_a_draw_and_a_resolve_take_one_flavour() {
    check_flavours(true);
}

validation::negative_control!(
    checkerboard_bundle_a_draw_and_a_resolve_take_one_flavour,
    "the flavours not compared",
    expected = "reads as one flavour",
    check_flavours(false)
);

#[test]
fn copies_a_reflected_cell_draws_its_centres_through_the_image() {
    check_copy_bodies(true);
}

validation::negative_control!(
    copies_a_reflected_cell_draws_its_centres_through_the_image,
    "the image not applied",
    expected = "copy 0 is not drawn through its image",
    check_copy_bodies(false)
);

/// Whether a quad keyed under one `tau` is found under another, keys built by `key`.
fn check_tau_keeps_the_key(key: &dyn Fn(&SimConfig, &Quad) -> QuadKey) {
    let quad = Quad::root(4);
    let mut tight = sim(2.0);
    tight.quality.tau = 0.001;
    let mut loose = sim(2.0);
    loose.quality.tau = 0.1;
    assert_eq!(
        key(&tight, &quad),
        key(&loose, &quad),
        "a tau change re-keys the quad"
    );
}

#[test]
fn a_tau_change_keeps_the_quads_key() {
    check_tau_keeps_the_key(&|anchor, quad| QuadKey::from(anchor, quad, Source::cpu()));
}

validation::negative_control!(
    a_tau_change_keeps_the_quads_key,
    "a key that keeps the anchor's quality",
    expected = "a tau change re-keys the quad",
    check_tau_keeps_the_key(&|anchor, quad| QuadKey {
        sim: SimKey::raw(anchor.clone()),
        ..QuadKey::from(anchor, quad, Source::cpu())
    })
);

// --- The persistent frontier ---------------------------------------------------------------------------------------
//
// Criteria fixed before the runs:
//
// - Cross-check (`frontier_cross_check`): on a scripted path of eight steps, each moving the camera (pans, a zoom, the
//   pointer in and out) and changing the wanted quads (some leave, some enter, some change complexity, some cross a
//   band), the frontier brought up to date by `follow` orders the quads exactly as the planner's from-scratch rank does
//   on the same step's wanted quads, at every step; a step that only moves the camera touches no entry. Control: one
//   step's update missed.
// - Reprioritise (`frontier_reprioritise`): of three queued quads, raising the last one's complexity past the others'
//   pops it first, and the frontier still agrees with the rebuild. Control: a reprioritise that re-bands but keeps the
//   old stored term.
// - Ties across bands: two cells mirrored about the view's centre with `w_c = 0`, complexities 0.25 and 0.5 (two
//   bands), tie exactly on priority and on the distance from the centre (asserted, so the fixture cannot go vacuous),
//   and the frontier orders them as the rebuild does, lower row first. Control: the order without the address
//   tie-break, which leaves them in band order.
// - The bounded walk: on a frontier of 64 quads over four bands, in and out of view, the walk's top `k` is the whole
//   order's first `k` for every `k`, and for some `k` it scores fewer than all (the early stop engages). Control: a
//   band bound without the camera's terms, as a product with a factor in `[0, 1]` would have it.

use super::frontier::{band_of, Frontier};
use super::planner::{rank, Ranked};

fn wanted_of(cells: &[(QuadAddress, f64)]) -> Vec<Wanted> {
    cells
        .iter()
        .map(|&(address, complexity)| Wanted {
            address,
            complexity,
        })
        .collect()
}

fn addresses(order: &[Ranked]) -> Vec<QuadAddress> {
    order.iter().map(|r| r.wanted.address).collect()
}

/// The scripted path: each step's camera and wanted quads.
fn frontier_path() -> Vec<(Camera, Vec<Wanted>)> {
    let cam = |view: [f64; 4], pointer: Option<[f64; 2]>| Camera {
        view,
        pointer,
        rested: true,
    };
    let base: Vec<(QuadAddress, f64)> = Grid::covering([0.0, 0.0, 1.0, 1.0], 2, 99)
        .cells()
        .into_iter()
        .enumerate()
        .map(|(k, a)| (a, [0.0, 0.03, 0.2, 0.7][k % 4]))
        .collect();
    let mut steps = Vec::new();
    let mut cells = base.clone();
    steps.push((cam([0.0, 0.0, 1.0, 1.0], None), wanted_of(&cells)));
    // A pan alone: the same quads.
    steps.push((cam([0.1, 0.0, 1.1, 1.0], None), wanted_of(&cells)));
    // Two quads leave, three children enter.
    cells.retain(|(a, _)| *a != lvl(2, 0, 0) && *a != lvl(2, 3, 3));
    cells.extend([
        (lvl(3, 0, 0), 0.5),
        (lvl(3, 1, 0), 0.125),
        (lvl(3, 6, 7), 1.0),
    ]);
    steps.push((
        cam([0.1, 0.0, 1.1, 1.0], Some([0.3, 0.6])),
        wanted_of(&cells),
    ));
    // Complexities change: one within its band, one across bands, one to zero.
    for (a, c) in cells.iter_mut() {
        if *a == lvl(2, 1, 0) {
            *c = 0.02;
        } else if *a == lvl(2, 2, 0) {
            *c = 0.9;
        } else if *a == lvl(2, 3, 0) {
            *c = 0.0;
        }
    }
    assert_eq!(
        band_of(0.03),
        band_of(0.02),
        "the change within a band crosses one"
    );
    assert_ne!(band_of(0.2), band_of(0.9));
    steps.push((
        cam([0.1, 0.0, 1.1, 1.0], Some([0.3, 0.6])),
        wanted_of(&cells),
    ));
    // A zoom alone.
    steps.push((cam([0.3, 0.2, 0.8, 0.7], None), wanted_of(&cells)));
    // Off-screen quads enter (the margin), one changes.
    cells.extend([(lvl(2, 4, 1), 0.6), (lvl(2, -1, 2), 0.01)]);
    for (a, c) in cells.iter_mut() {
        if *a == lvl(3, 0, 0) {
            *c = 0.0625;
        }
    }
    steps.push((
        cam([0.3, 0.2, 0.8, 0.7], Some([0.7, 0.3])),
        wanted_of(&cells),
    ));
    // Every quad of a row leaves.
    cells.retain(|(a, _)| a.j != 1);
    steps.push((cam([0.2, 0.2, 0.7, 0.7], None), wanted_of(&cells)));
    // Back to the start.
    steps.push((cam([0.0, 0.0, 1.0, 1.0], None), wanted_of(&base)));
    steps
}

/// The frontier followed along the path, `missed` the step whose update is skipped.
fn check_cross_check(missed: Option<usize>) {
    let settings = Settings::default();
    let mut fr = Frontier::new();
    let mut last: Option<Vec<Wanted>> = None;
    for (step, (camera, wanted)) in frontier_path().into_iter().enumerate() {
        if missed != Some(step) {
            let changes = fr.follow(&wanted);
            if last.as_ref() == Some(&wanted) {
                assert!(
                    changes.none(),
                    "a camera move touched the frontier at step {step}: {changes:?}"
                );
            }
        }
        let truth = rank(&camera, &settings, &wanted);
        assert_eq!(
            addresses(&fr.order(&camera, &settings)),
            addresses(&truth),
            "the frontier disagrees with its rebuild at step {step}"
        );
        assert!(
            fr.agrees(&camera, &settings, &wanted),
            "the frontier disagrees with its rebuild at step {step}"
        );
        last = Some(wanted);
    }
}

#[test]
fn frontier_cross_check() {
    check_cross_check(None);
}

validation::negative_control!(
    frontier_cross_check,
    "one step's update missed",
    expected = "the frontier disagrees with its rebuild",
    check_cross_check(Some(3))
);

/// Three queued quads; the last's complexity raised past the others' with `set`.
fn check_reprioritise(set: &dyn Fn(&mut Frontier, Wanted)) {
    let settings = Settings::default();
    let camera = unit_camera(None);
    let cells = [
        (lvl(1, 0, 0), 0.3),
        (lvl(1, 1, 0), 0.2),
        (lvl(1, 1, 1), 0.05),
    ];
    let mut fr = Frontier::new();
    for w in wanted_of(&cells) {
        fr.insert(w);
    }
    assert_eq!(
        addresses(&fr.order(&camera, &settings)),
        [lvl(1, 0, 0), lvl(1, 1, 0), lvl(1, 1, 1)]
    );
    let raised = Wanted {
        address: lvl(1, 1, 1),
        complexity: 0.9,
    };
    set(&mut fr, raised);
    let mut now = wanted_of(&cells);
    now[2] = raised;
    assert_eq!(
        addresses(&fr.order(&camera, &settings))[0],
        lvl(1, 1, 1),
        "the reprioritised quad does not pop first"
    );
    assert!(fr.agrees(&camera, &settings, &now));
    assert_eq!(fr.len(), 3);
}

#[test]
fn frontier_reprioritise() {
    check_reprioritise(&|fr, w| {
        assert!(fr.reprioritise(w), "a move across bands is not a re-band");
    });
}

validation::negative_control!(
    frontier_reprioritise,
    "a re-band that keeps the old stored term",
    expected = "the reprioritised quad does not pop first",
    check_reprioritise(&|fr, w| {
        let old = fr.complexity(w.address).expect("held");
        fr.remove(w.address);
        fr.insert(Wanted {
            complexity: old,
            ..w
        });
    })
);

/// Two cells mirrored about the view's centre, in two bands, ordered by `cmp`.
fn check_tie_across_bands(cmp: &dyn Fn(&Ranked, &Ranked) -> std::cmp::Ordering) {
    let settings = Settings {
        w_complexity: 0.0,
        ..Settings::default()
    };
    let camera = unit_camera(None);
    let cells = wanted_of(&[(lvl(1, 0, 0), 0.25), (lvl(1, 1, 1), 0.5)]);
    assert_ne!(band_of(0.25), band_of(0.5), "the fixture is one band");
    let truth = rank(&camera, &settings, &cells);
    assert_eq!(
        truth[0].priority.to_bits(),
        truth[1].priority.to_bits(),
        "the fixture is not an exact tie"
    );
    assert_eq!(truth[0].d2_centre.to_bits(), truth[1].d2_centre.to_bits());
    let mut fr = Frontier::new();
    for w in cells.iter().rev() {
        fr.insert(*w);
    }
    assert_eq!(
        addresses(&fr.order_by(&camera, &settings, cmp)),
        addresses(&truth),
        "the frontier breaks an exact tie unlike its rebuild"
    );
    assert_eq!(addresses(&truth), [lvl(1, 0, 0), lvl(1, 1, 1)]);
}

#[test]
fn the_frontier_breaks_an_exact_tie_across_bands_as_its_rebuild() {
    check_tie_across_bands(&super::planner::by_rank);
}

validation::negative_control!(
    the_frontier_breaks_an_exact_tie_across_bands_as_its_rebuild,
    "the order without the address tie-break",
    expected = "the frontier breaks an exact tie unlike its rebuild",
    check_tie_across_bands(&|a, b| b
        .priority
        .total_cmp(&a.priority)
        .then(a.d2_centre.total_cmp(&b.d2_centre)))
);

/// Two quads at different levels on the same cell index, tied on priority and on distance from the view's centre:
/// the frontier ordered by `cmp` against its rebuild.
fn check_tie_across_levels(cmp: &dyn Fn(&Ranked, &Ranked) -> std::cmp::Ordering) {
    let settings = Settings {
        w_complexity: 0.0,
        ..Settings::default()
    };
    // The view's centre, (3/16, 3/16), is as far from (1/4, 1/4) as from (1/8, 1/8).
    let camera = Camera {
        view: [0.0, 0.0, 0.375, 0.375],
        pointer: None,
        rested: true,
    };
    let cells = wanted_of(&[(lvl(2, 0, 0), 0.5), (lvl(1, 0, 0), 0.5)]);
    let truth = rank(&camera, &settings, &cells);
    assert_eq!(truth[0].priority.to_bits(), truth[1].priority.to_bits());
    assert_eq!(truth[0].d2_centre.to_bits(), truth[1].d2_centre.to_bits());
    let mut fr = Frontier::new();
    for w in &cells {
        fr.insert(*w);
    }
    assert_eq!(
        addresses(&fr.order_by(&camera, &settings, cmp)),
        addresses(&truth),
        "the frontier breaks a tie across levels unlike its rebuild"
    );
    assert_eq!(addresses(&truth), [lvl(1, 0, 0), lvl(2, 0, 0)]);
}

#[test]
fn the_frontier_breaks_a_tie_across_levels_as_its_rebuild() {
    check_tie_across_levels(&super::planner::by_rank);
}

validation::negative_control!(
    the_frontier_breaks_a_tie_across_levels_as_its_rebuild,
    "the order without the level tie-break",
    expected = "the frontier breaks a tie across levels unlike its rebuild",
    check_tie_across_levels(&|a, b| b
        .priority
        .total_cmp(&a.priority)
        .then(a.d2_centre.total_cmp(&b.d2_centre))
        .then(a.wanted.address.j.cmp(&b.wanted.address.j))
        .then(a.wanted.address.i.cmp(&b.wanted.address.i)))
);

/// The bounded walk with band bound `bound` against the whole order, for every `k`.
fn check_bounded_walk(bound: &dyn Fn(&Settings, f64) -> Option<f64>) {
    let settings = Settings::default();
    let camera = Camera {
        view: [0.0, 0.0, 0.5, 0.5],
        pointer: Some([0.1, 0.4]),
        rested: true,
    };
    // Level-3 cells over the root: a quarter in view; complexities over four bands.
    let cells: Vec<(QuadAddress, f64)> = Grid::covering([0.0, 0.0, 1.0, 1.0], 3, 99)
        .cells()
        .into_iter()
        .enumerate()
        .map(|(k, a)| (a, [1.0, 0.4, 0.1, 0.0][(k * 7) % 4]))
        .collect();
    let mut fr = Frontier::new();
    fr.follow(&wanted_of(&cells));
    assert_eq!(fr.len(), 64);
    assert!(
        fr.histogram().len() >= 4,
        "the fixture spans fewer than four bands"
    );
    let whole = fr.order(&camera, &settings);
    let mut engaged = false;
    for k in 1..=whole.len() {
        let (top, scanned) = fr.top_k_walk(k, &camera, &settings, &|c| bound(&settings, c));
        assert_eq!(
            addresses(&top),
            addresses(&whole[..k]),
            "the bounded walk's top {k} is not the order's"
        );
        engaged |= scanned < whole.len();
    }
    assert!(
        engaged,
        "the walk never stopped early: the early stop is not exercised"
    );
}

#[test]
fn the_bounded_walk_is_the_orders_top() {
    check_bounded_walk(&super::planner::priority_bound);
}

validation::negative_control!(
    the_bounded_walk_is_the_orders_top,
    "a band bound without the camera's terms",
    expected = "the bounded walk's top",
    check_bounded_walk(&|s, c| Some(s.w_zoom + s.w_complexity * c))
);

/// 256 quads in one band followed again unchanged by `fr`: the entries its lookups examined.
fn check_same_band_follow(fr: Frontier) {
    let cells: Vec<(QuadAddress, f64)> = Grid::covering([0.0, 0.0, 1.0, 1.0], 4, 256)
        .cells()
        .into_iter()
        .enumerate()
        .map(|(k, a)| (a, 0.5 + k as f64 / 1024.0))
        .collect();
    let n = cells.len();
    assert_eq!(n, 256);
    let mut fr = fr;
    fr.follow(&wanted_of(&cells));
    assert_eq!(fr.histogram(), [(0, n)], "the fixture is not one band");
    fr.take_probes();
    let changes = fr.follow(&wanted_of(&cells));
    assert!(
        changes.none(),
        "an unchanged list touched the frontier: {changes:?}"
    );
    let probes = fr.take_probes();
    assert!(
        probes <= n as u64,
        "an unchanged update examined {probes} entries for {n} quads"
    );
    // Removals and a change after it, so the slots a removal moves are kept right.
    let settings = Settings::default();
    let camera = unit_camera(None);
    let mut now: Vec<(QuadAddress, f64)> = cells.iter().copied().step_by(3).collect();
    now[5].1 = 0.1;
    fr.follow(&wanted_of(&now));
    assert!(fr.agrees(&camera, &settings, &wanted_of(&now)));
}

#[test]
fn an_unchanged_update_examines_each_entry_once() {
    check_same_band_follow(Frontier::new());
}

validation::negative_control!(
    an_unchanged_update_examines_each_entry_once,
    "lookups that search the band",
    expected = "an unchanged update examined",
    check_same_band_follow(Frontier::new().scanning())
);

mod sea_fraction_estimator {
    //! `sea_fraction` and its sparse estimator on hand-built fields.

    use crate::quadtree::sea::{estimate, points, sea_fraction, Regime};

    /// Pass criterion, written before the run: of the spreads `0`, NaN, `0.5` and `0.001` at `eps = 0.01`, half are
    /// sea: the NaN counts as sea.
    fn check_nan_is_sea(fraction: fn(&[f64], f64) -> f64) {
        let f = fraction(&[0.0, f64::NAN, 0.5, 0.001], 1e-2);
        assert_eq!(f, 0.5, "a NaN spread read resolved: {f}");
    }

    #[test]
    fn a_nan_spread_is_sea() {
        check_nan_is_sea(|s, eps| sea_fraction(s.iter().copied(), eps));
    }

    validation::negative_control!(
        a_nan_spread_is_sea,
        "`spread > eps`, which reads a NaN resolved",
        expected = "a NaN spread read resolved",
        check_nan_is_sea(|s, eps| s.iter().filter(|&&x| x > eps).count() as f64 / s.len() as f64)
    );

    /// A field of spread 1 inside the disk of radius `r` about `(0.62, 0.71)` and 0 outside, on a `side²` lattice: the
    /// spread of the texel holding `(u, v)`.
    fn disk(r: f64, side: usize) -> impl Fn([f64; 2]) -> f64 {
        move |[u, v]| {
            let at =
                |x: f64| ((x * side as f64).floor().min(side as f64 - 1.0) + 0.5) / side as f64;
            let (x, y) = (at(u) - 0.62, at(v) - 0.71);
            if x * x + y * y < r * r {
                1.0
            } else {
                0.0
            }
        }
    }

    /// Pass criterion, written before the run: on 256² lattices holding a disk of sea (radius 0.3, then 0.08), each
    /// of 16 estimates from `k = 256` Halton points is within `3·√(p(1 − p)/k) + 1/k` of the full fraction `p`, and
    /// names the full fraction's regime where that is not within the bound of an edge. `read` maps a Halton point to
    /// the point the estimator reads.
    fn check_estimator(read: fn([f64; 2]) -> [f64; 2]) {
        let side = 256;
        for r in [0.3, 0.08] {
            let field = disk(r, side);
            let full = sea_fraction(
                (0..side * side).map(|i| {
                    let c = |j: usize| (j as f64 + 0.5) / side as f64;
                    field([c(i % side), c(i / side)])
                }),
                1e-2,
            );
            for b in 0..16 {
                let e = estimate(256, b, 1e-2, |p| field(read(p)));
                let bound = 3.0 * e.sigma(full) + 1.0 / 256.0;
                assert!(
                    (e.fraction - full).abs() <= bound,
                    "the estimate missed the full fraction: block {b}, {} against {full} (bound {bound})",
                    e.fraction
                );
                if [0.005, 0.05].iter().all(|edge| (full - edge).abs() > bound) {
                    assert_eq!(e.regime(), Regime::of(full));
                }
            }
        }
        assert_eq!(points(4, 1).len(), 4);
    }

    #[test]
    fn the_sparse_estimate_tracks_the_full_fraction() {
        check_estimator(|p| p);
    }

    validation::negative_control!(
        the_sparse_estimate_tracks_the_full_fraction,
        "points read from the bottom-left quarter only",
        expected = "the estimate missed the full fraction",
        check_estimator(|p| p.map(|c| 0.5 * c))
    );
}
