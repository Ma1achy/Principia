//! The tile's mappings and its samples. Pass criteria, written before the runs:
//!
//! - Texel centres: at `N = 16` texel `(0, 0)` is at quad UV `(1/32, 1/32)` and `(15, 15)` at `(31/32, 31/32)`, `y` up,
//!   exactly; the plane point of every texel is `Quad::at`'s, bit for bit. Control: corners in place of centres.
//! - Texel ↔ UV: `uv_to_texel(texel_uv(x, y)) = (x, y)` for every texel at `N ∈ {1, 16, 17, 256}`, and a UV outside
//!   `[0, 1)` is no texel. Control: a texel lookup that rounds in place of flooring.
//! - Plane ↔ UV: `uv_to_plane` and `plane_to_uv` invert each other to within 1e-12 on a grid of UVs at levels 0, 1, 3
//!   and 20; the level-1 cell `(1, 0)` has the rectangle `[½, 0, 1, ½]`. Control: a UV that forgets the cell's size.
//! - `N` does not move the tile: the rectangle is equal, bit for bit, at `N ∈ {16, 32, 64, 128, 256}`, and the first
//!   and last texels' cells reach its corners to within 1e-15. Control: a tile whose rectangle follows `N`.
//! - View ↔ plane: the view of the anchor itself is the identity; a pan by a quarter of the anchor's side moves the
//!   origin by a quarter; a zoom to half the side shows the plane's `[¼, ¾]` in each axis; a tilt, a rotation, a slice
//!   moved off the plane and a flip are no view; `view_to_plane` and `plane_to_view` invert each other to within
//!   1e-12. Control: a zoom that scales about the corner in place of the centre.
//! - A pan or a zoom of the view moves the tile on the figure and leaves its samples' latent points unchanged. Control:
//!   a tile re-anchored on the view, whose samples follow it.
//! - A child tile's field is the matching block of the root's at twice the resolution, bit for bit (outcomes): the
//!   tile's samples are the engine's. Control: the neighbouring block.
//!
//! The grid (`grid`), criteria fixed before the runs:
//!
//! - The grid tiles the view: for views at levels 0 to 3 (an exact one, one a rounding past a seam, one a hair
//!   past, one off the root into negative cells, a wide one) the cells' rectangles are pairwise disjoint (each shared
//!   edge equal bit for bit, the areas sum to the union's exactly), the union holds the view to within `1e-9` of a cell,
//!   and every cell overlaps the view by more than `1e-9` of a cell: no gap, no overlap, no tile nothing shows. An edge
//!   `1e-12` past a seam adds no cell and one `1e-6` past adds one. Controls: a cover that drops its last column (a
//!   gap), a list with one cell twice (an overlap), a cover that rounds up a view's edge on a seam (a tile nothing
//!   shows).
//! - A view wider than the cap is the block of at most `max` cells around its centre: at most `max` cells, the centre's
//!   cell among them, the block's rectangle inside the view's cells. Control: a cover that ignores the cap.
//! - Texel centres of neighbouring tiles are one lattice: for a 3 × 2 block at level 1 from a negative column, with `N` of
//!   4 and 5, tile texel `(x, y)` of cell `(cx, cy)` is the point `origin + (cx·N + x + ½)·side/N`, within 1e-12, so the
//!   step across a seam is the step inside a tile; and the picture of the tiles' real fields is, outcome for outcome,
//!   the one field of the grid's rectangle at `nx·N × ny·N` samples. Controls: texels at the tile's corners; a
//!   picture with its rows of tiles swapped.
//! - A pan by one tile width of a 3 × 3 view reuses the six overlapping tiles: the backend is entered for the three new
//!   ones alone and the six held bodies are the ones first computed, bit for bit. Control: a lister that ignores
//!   the cache.
//! - Tiles are listed nearest the view's centre first: each tile's centre is no nearer the view's than the one before,
//!   the first is the cell holding the centre, and what is computed after a pan is in that order. Control: row-major
//!   order.
//! - The picture of a block with tiles missing has each present tile's block in place and a blank (the default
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
//!   level before, keeps the tile's size in the band at every step, never lowers the level, and changes it between 15
//!   and 17 times; a root of 1000 points with no level before it is level 0, 400 points is level -1, 5000 is level 2; a
//!   root with no size keeps the level. A zoom jittering by ±10 % about a tile of 1280 points (the band's top edge) changes
//!   the level 0 times, over 2000 steps of a fixed pseudo-random sequence. Controls: a band of exactly one octave changes the level under that jitter; a rule that
//!   re-derives the level from scratch each step does too; a band narrower than an octave is refused.
//!
//! The tile cache (`cache`):
//!
//! - A hit returns the stored body it was given, bit for bit (outcomes, records, and the three payload buffers' bytes),
//!   and the pass that made it is not run again: a lookup computes nothing. Control: a lookup that flips one bit of one
//!   word.
//! - A key differing in any one field misses and leaves the entry it differs from held: each sim-key field that can
//!   differ (chart mapping, plane, slice, lock, links, integrator, kernel variant, horizon, escape), the address and
//!   `N`; two anchors differing only in their window share one entry (the window is the address's). Controls: a cache
//!   that ignores the sim key, the address or `N`.
//! - Eviction under a budget of exactly three tiles: after a, b, c are held and a is looked up, inserting d evicts b
//!   (then c), the bytes held never pass the budget, a tile larger than the budget is not kept. Controls: a lookup that
//!   does not renew a tile; an eviction that takes the newest.
//! - A body that is not `N × N` samples is never kept, and a pass cancelled before it finished delivers no body, so
//!   it leaves no entry. Control: a cache that keeps a partial body.

use super::cache::{TileCache, TileKey};
use crate::contract::sim_config::{KernelVariant, Mapping, Stepper};
use crate::field::{Cancel, FieldError};
use crate::field_service::Body;

use super::{QuadAddress, Tile, ViewMap};
use crate::contract::sim_config::{Horizon, Plane, SimConfig, Window};
use crate::field::{Cpu, Field, FieldBackend, Outcome};
use crate::first_slice::Quad;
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
    let quad = Quad {
        chart: Latent {
            z0: [0.0; 8],
            q1: e(0),
            q2: e(1),
        },
        window: Window::SQUARE,
        size: [1, 1],
    };
    SimConfig {
        horizon: Horizon { t: horizon },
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

fn check_centres(centre: &dyn Fn(&Tile, usize, usize) -> [f64; 2]) {
    let tile = Tile::root(16);
    same(
        centre(&tile, 0, 0),
        [1.0 / 32.0, 1.0 / 32.0],
        0.0,
        "texel (0, 0)",
    );
    same(
        centre(&tile, 15, 15),
        [31.0 / 32.0, 31.0 / 32.0],
        0.0,
        "texel (15, 15)",
    );
    same(
        centre(&tile, 3, 12),
        [7.0 / 32.0, 25.0 / 32.0],
        0.0,
        "texel (3, 12), y up",
    );
    let quad = Quad {
        chart: Latent {
            z0: [0.0f32; 8],
            q1: [0.0; 8],
            q2: [0.0; 8],
        },
        window: tile.address.window(),
        size: tile.size(),
    };
    for (x, y) in [(0, 0), (5, 9), (15, 15)] {
        let want = quad.at(x as i64, y as i64);
        assert_eq!(
            tile.uv_to_plane(centre(&tile, x, y)),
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

type TexelOf = dyn Fn(&Tile, [f64; 2]) -> Option<[usize; 2]>;

fn check_texel_round_trip(texel_of: &TexelOf) {
    for n in [1, 16, 17, 256] {
        let tile = Tile::root(n);
        for y in 0..n {
            for x in 0..n {
                assert_eq!(
                    texel_of(&tile, tile.texel_uv(x, y)),
                    Some([x, y]),
                    "texel ({x}, {y}) of {n} does not round trip"
                );
            }
        }
        for outside in [[-0.001, 0.5], [0.5, 1.0], [1.5, 0.5], [0.5, -1e-12]] {
            assert_eq!(
                texel_of(&tile, outside),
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

fn check_plane_uv(plane_to_uv: &dyn Fn(&Tile, [f64; 2]) -> [f64; 2]) {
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
        let tile = Tile { address, n: 8 };
        for a in 0..=4 {
            for b in 0..=4 {
                let uv = [f64::from(a) / 4.0, f64::from(b) / 4.0];
                let back = plane_to_uv(&tile, tile.uv_to_plane(uv));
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

// ---- N does not move the tile. -------------------------------------------------------------------------------------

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
        check_extent(&|n| Tile { address, n }.rect(), &|n, x, y| {
            Tile { address, n }.sample(x, y)
        });
    }
}

#[cfg(feature = "controls")]
validation::negative_control!(
    changing_n_keeps_the_rectangle,
    "a tile whose rectangle follows N moves with it",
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

// ---- The view moves the tile and not its samples. -------------------------------------------------------------------

fn check_samples_stay(tile_of: &dyn Fn(&Plane, &Plane) -> (Plane, Tile)) {
    let anchor = anchor_plane();
    let base = tile_of(&anchor, &anchor);
    let samples = |(plane, tile): &(Plane, Tile)| {
        [(0, 0), (7, 3), (15, 15)].map(|(x, y)| latent(plane, tile.sample(x, y)))
    };
    let on_screen = |view: &Plane, tile: &Tile| {
        ViewMap::between(&anchor, view)
            .expect("a pan and zoom")
            .rect_in_view(tile.rect())
    };
    for view in [panned([0.25, 0.125]), zoomed(0.5), zoomed(2.0)] {
        let moved = tile_of(&anchor, &view);
        assert_eq!(
            samples(&moved),
            samples(&base),
            "the view changed the tile's samples"
        );
        assert_ne!(
            on_screen(&view, &moved.1),
            on_screen(&anchor, &base.1),
            "the view did not move the tile on the figure"
        );
    }
}

#[test]
fn a_pan_or_zoom_moves_the_tile_and_not_its_samples() {
    check_samples_stay(&|anchor, _view| (anchor.clone(), Tile::root(16)));
}

#[cfg(feature = "controls")]
validation::negative_control!(
    a_pan_or_zoom_moves_the_tile_and_not_its_samples,
    "a tile anchored on the view has its samples follow the view",
    expected = "the view changed the tile's samples",
    check_samples_stay(&|_anchor, view| (view.clone(), Tile::root(16)))
);

// ---- The tile's samples are the engine's. --------------------------------------------------------------------------

fn block(field: &Field, at: [usize; 2], n: usize) -> Vec<Outcome> {
    (0..n)
        .flat_map(|y| (0..n).map(move |x| field.at(at[0] + x, at[1] + y)))
        .collect()
}

fn check_child_is_a_block(child: QuadAddress) {
    let n = 4;
    let anchor = sim(4.0);
    let root = Cpu
        .field(&Tile::root(2 * n).sim(&anchor), [2 * n; 2])
        .expect("the root");
    let tile = Tile { address: child, n };
    let field = Cpu
        .field(&tile.sim(&anchor), tile.size())
        .expect("the child");
    let at = [n, 0];
    assert_eq!(
        field.outcomes,
        block(&root, at, n),
        "the child tile 1/1/0 is not the root's block at twice the resolution"
    );
}

#[test]
fn a_child_tile_is_a_block_of_the_root_at_twice_the_resolution() {
    check_child_is_a_block(QuadAddress {
        level: 1,
        i: 1,
        j: 0,
    });
}

#[cfg(feature = "controls")]
validation::negative_control!(
    a_child_tile_is_a_block_of_the_root_at_twice_the_resolution,
    "the neighbouring cell is not the root's block",
    expected = "is not the root's block",
    check_child_is_a_block(QuadAddress {
        level: 1,
        i: 0,
        j: 0
    })
);

// ---- The cache. ----------------------------------------------------------------------------------------------------

/// A whole tile of `n × n` outcomes, no records: the cheapest body the cache holds, `n² · 8` bytes.
fn outcomes_body(n: usize) -> Body {
    Body::Outcomes {
        field: Field {
            size: [n; 2],
            outcomes: vec![Outcome::default(); n * n],
        },
        why: FieldError::NoRecords,
    }
}

fn key_of(address: QuadAddress, n: usize) -> TileKey {
    TileKey::new(&sim(2.0), &Tile { address, n })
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

/// Keeps a tile the counting backend computed, then looks it up through `fetch` three times: each gives the body kept,
/// and the backend is not entered again.
fn check_hit(fetch: &dyn Fn(&mut TileCache, &TileKey) -> Option<Body>) {
    let n = 4;
    let backend = Counting(Default::default());
    let tile = Tile::root(n);
    let anchor = sim(2.0);
    let key = TileKey::new(&anchor, &tile);
    let mut cache = TileCache::default();
    let computes = || backend.0.load(std::sync::atomic::Ordering::SeqCst);
    assert!(fetch(&mut cache, &key).is_none(), "an empty cache hit");
    let stored = backend
        .stored(&tile.sim(&anchor), tile.size())
        .expect("the tile's pass");
    let made = Body::Stored(stored);
    assert!(cache.insert(key.clone(), made.clone()), "a whole tile kept");
    let before = computes();
    for _ in 0..3 {
        let hit = fetch(&mut cache, &key).expect("a hit on the tile just kept");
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
    assert_eq!(before, 1, "the one pass that made the tile");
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
    with("plane", &|s| s.plane.z0[2] += 0.25);
    with("slice", &|s| s.slice.frame.tau1 += 0.5);
    with("lock", &|s| s.lock.locked = !s.lock.locked);
    with("links", &|s| {
        s.links.mass.params.insert("probe".into(), 3.0);
    });
    with("integrator", &|s| s.integrator.stepper = Stepper::Yoshida4);
    with("kernel_variant", &|s| {
        s.kernel_variant = KernelVariant::BringUp
    });
    with("horizon", &|s| s.horizon.t += 1.0);
    with("escape", &|s| {
        s.escape.stop_on_escape = !s.escape.stop_on_escape
    });
    out
}

fn check_key_fields(make: &dyn Fn() -> TileCache) {
    let tile = Tile {
        address: cell(1),
        n: 8,
    };
    let held = TileKey::new(&sim(2.0), &tile);
    let mut cache = make();
    assert!(cache.insert(held.clone(), outcomes_body(8)), "kept");
    assert!(cache.get(&held).is_some(), "the key it was kept under");
    let mut others: Vec<(String, TileKey)> = sim_variants()
        .into_iter()
        .map(|(name, s)| (format!("the sim key's {name}"), TileKey::new(&s, &tile)))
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
    others.push(("N".into(), TileKey::new(&sim(2.0), &Tile { n: 16, ..tile })));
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
        cache.get(&TileKey::new(&moved, &tile)).is_some(),
        "an anchor differing only in its window misses"
    );
}

#[test]
fn a_key_differing_in_any_one_field_misses() {
    check_key_fields(&TileCache::default);
}

#[cfg(feature = "controls")]
validation::negative_control!(
    a_key_differing_in_any_one_field_misses,
    "a cache that ignores the sim key",
    expected = "a key differing in the sim key's",
    check_key_fields(&|| TileCache::faulty(1 << 20, crate::tile::cache::Fault::IgnoreSim))
);

#[cfg(feature = "controls")]
mod key_controls {
    use super::super::cache::Fault;
    use super::*;

    validation::negative_control!(
        a_key_differing_in_any_one_field_misses_address,
        "a cache that ignores the address",
        expected = "a key differing in the address",
        check_key_fields(&|| TileCache::faulty(1 << 20, Fault::IgnoreAddress))
    );

    validation::negative_control!(
        a_key_differing_in_any_one_field_misses_n,
        "a cache that ignores N",
        expected = "a key differing in N hits",
        check_key_fields(&|| TileCache::faulty(1 << 20, Fault::IgnoreN))
    );
}

/// Three tiles of 4 × 4 outcomes fill the budget exactly.
fn check_eviction(make: &dyn Fn(usize) -> TileCache) {
    let n = 4;
    let tile_bytes = n * n * size_of::<Outcome>();
    let mut cache = make(3 * tile_bytes);
    let key = |i| key_of(cell(i), n);
    let held =
        |cache: &TileCache| -> Vec<QuadAddress> { cache.keys().map(|k| k.address).collect() };
    for i in 0..3 {
        assert!(cache.insert(key(i), outcomes_body(n)), "tile {i} kept");
    }
    assert_eq!(cache.bytes(), 3 * tile_bytes, "three tiles fill the budget");
    assert!(cache.get(&key(0)).is_some(), "tile 0 held");
    assert!(cache.insert(key(3), outcomes_body(n)), "tile 3 kept");
    assert_eq!(
        held(&cache),
        [cell(2), cell(0), cell(3)],
        "the least recently used tile (1) goes first, the one looked up stays"
    );
    assert!(cache.get(&key(1)).is_none(), "the evicted tile hit");
    assert!(cache.insert(key(4), outcomes_body(n)), "tile 4 kept");
    assert_eq!(
        held(&cache),
        [cell(0), cell(3), cell(4)],
        "the least recently used tile (2) goes next"
    );
    assert!(
        cache.bytes() <= cache.budget(),
        "the bytes held are past the budget"
    );
    let mut small = make(tile_bytes - 1);
    assert!(
        !small.insert(key(0), outcomes_body(n)) && small.is_empty(),
        "a tile larger than the budget is kept"
    );
}

#[test]
fn eviction_takes_the_least_recently_used_under_the_budget() {
    check_eviction(&TileCache::with_budget);
}

#[cfg(feature = "controls")]
validation::negative_control!(
    eviction_takes_the_least_recently_used_under_the_budget,
    "a lookup that does not renew the tile",
    expected = "the least recently used tile (1) goes first",
    check_eviction(&|b| TileCache::faulty(b, crate::tile::cache::Fault::NoTouch))
);

#[cfg(feature = "controls")]
mod eviction_controls {
    use super::super::cache::Fault;
    use super::*;

    validation::negative_control!(
        eviction_takes_the_least_recently_used_under_the_budget_newest,
        "an eviction that takes the newest tile",
        expected = "the least recently used tile (1) goes first",
        check_eviction(&|b| TileCache::faulty(b, Fault::EvictNewest))
    );
}

/// A pass cut short, and one cancelled, never become a tile a lookup draws.
fn check_partial(make: &dyn Fn() -> TileCache) {
    let n = 4;
    let tile = Tile::root(n);
    let anchor = sim(2.0);
    let key = TileKey::new(&anchor, &tile);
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
        .stored_until(&tile.sim(&anchor), tile.size(), &cancel)
        .expect("a cancelled pass is no error");
    assert!(cancelled.is_none(), "a cancelled pass delivered a body");
    if let Some(stored) = cancelled {
        cache.insert(key.clone(), Body::Stored(stored));
    }
    assert!(cache.is_empty(), "a cancelled pass left an entry");
    // The same key, passed to the end, is kept and served.
    let stored = Cpu
        .stored_until(&tile.sim(&anchor), tile.size(), &Cancel::new())
        .expect("the pass")
        .expect("a pass not cancelled finishes");
    assert!(cache.insert(key.clone(), Body::Stored(stored)), "kept");
    assert!(cache.get(&key).is_some(), "the finished tile is served");
}

#[test]
fn a_cancelled_or_partial_pass_is_never_served_as_complete() {
    check_partial(&TileCache::default);
}

#[cfg(feature = "controls")]
validation::negative_control!(
    a_cancelled_or_partial_pass_is_never_served_as_complete,
    "a cache that keeps a partial body",
    expected = "a partial body was kept",
    check_partial(&|| TileCache::faulty(1 << 20, crate::tile::cache::Fault::StorePartial))
);

// ---- The grid. -----------------------------------------------------------------------------------------------------

use super::grid::{assemble, missing, Grid};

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
    rejects("a tile nothing shows", || {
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

type SampleOf = dyn Fn(&Tile, usize, usize) -> [f64; 2];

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
            let tile = Tile { address, n };
            let (cx, cy) = (c % 3, c / 3);
            for y in 0..n {
                for x in 0..n {
                    let at = sample_of(&tile, x, y);
                    let want = [
                        origin[0] + ((cx * n + x) as f64 + 0.5) * pitch,
                        origin[1] + ((cy * n + y) as f64 + 0.5) * pitch,
                    ];
                    same(
                        at,
                        want,
                        1e-12,
                        &format!("lattice: tile {address} texel ({x}, {y}) at N {n}"),
                    );
                }
            }
        }
    }
}

/// The picture of the grid's tiles' real fields, against the one field of the grid's rectangle.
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
            let tile = Tile { address, n };
            Body::Stored(Cpu.stored(&tile.sim(&anchor), tile.size()).expect("a tile"))
        })
        .collect();
    let mut held: Vec<Option<&Body>> = bodies.iter().map(Some).collect();
    if swap_rows {
        held.swap(0, 2);
        held.swap(1, 3);
    }
    let Some(Body::Stored(picture)) = assemble(&grid, n, &held) else {
        panic!("no picture of four tiles");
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
        "picture: the tiles' fields are not the grid's one field"
    );
    assert_eq!(picture.records.len(), 4 * n * n, "a record for each texel");
}

#[test]
fn neighbouring_tiles_texel_centres_are_one_lattice() {
    check_one_lattice(&|t, x, y| t.sample(x, y));
    check_picture_is_one_field(false);
    rejects("rows of tiles swapped", || check_picture_is_one_field(true));
}

#[cfg(feature = "controls")]
validation::negative_control!(
    neighbouring_tiles_texel_centres_are_one_lattice,
    "texels at the tile's corners step differently across a seam",
    expected = "lattice",
    check_one_lattice(&|t, x, y| t.uv_to_plane([x, y].map(|k| k as f64 / t.n as f64)))
);

// ---- A pan reuses the tiles it still shows; centre first. ----------------------------------------------------------

type Lister = dyn Fn(&[QuadAddress], &SimConfig, usize, &TileCache) -> Vec<(Tile, TileKey)>;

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
    cache: &mut TileCache,
    view: [f64; 4],
) -> (Vec<QuadAddress>, [f64; 2]) {
    let (n, anchor) = (4, sim(2.0));
    let grid = Grid::covering(view, 0, usize::MAX);
    let centre = [0.5 * (view[0] + view[2]), 0.5 * (view[1] + view[3])];
    let order = order_of(&grid, centre);
    let mut computed = Vec::new();
    for (tile, key) in lister(&order, &anchor, n, cache) {
        let stored = backend
            .stored(&tile.sim(&anchor), tile.size())
            .expect("a pass");
        cache.insert(key, Body::Stored(stored));
        computed.push(tile.address);
    }
    (computed, centre)
}

fn check_pan_reuses(lister: &Lister) {
    let backend = Counting(Default::default());
    let mut cache = TileCache::default();
    let order = |g: &Grid, c| g.centre_first(c);
    let entered = || backend.0.load(std::sync::atomic::Ordering::SeqCst);
    let first = fill(lister, &order, &backend, &mut cache, [0.0, 0.0, 3.0, 3.0]).0;
    assert_eq!(first.len(), 9, "the 3 × 3 view's tiles");
    assert_eq!(entered(), 9, "a pass for each of nine tiles");
    let before = cache.keys().cloned().collect::<Vec<_>>();
    let held = |cache: &mut TileCache| -> Vec<(QuadAddress, Vec<u8>)> {
        before
            .iter()
            .filter(|k| k.address.i >= 1)
            .map(|k| (k.address, words(cache.get(k).expect("held"))))
            .collect()
    };
    let words_before = held(&mut cache);
    // Panned by one tile width along the columns: six tiles overlap, three are new.
    let (second, _) = fill(lister, &order, &backend, &mut cache, [1.0, 0.0, 4.0, 3.0]);
    assert_eq!(
        entered(),
        9 + 3,
        "recompute: the backend was entered for {} tiles after a pan, not the three new ones",
        entered() - 9
    );
    assert!(
        second.iter().all(|a| a.i == 3),
        "the new tiles are the new column: {second:?}"
    );
    assert_eq!(
        held(&mut cache),
        words_before,
        "a reused tile is not the one first computed"
    );
}

#[test]
fn a_pan_by_a_tile_reuses_the_overlapping_tiles() {
    check_pan_reuses(&missing);
    rejects("a lister that ignores the cache", || {
        check_pan_reuses(&|order, anchor, n, _| missing(order, anchor, n, &TileCache::default()))
    });
}

#[cfg(feature = "controls")]
validation::negative_control!(
    a_pan_by_a_tile_reuses_the_overlapping_tiles,
    "a lister that ignores the cache computes the overlapping tiles again",
    expected = "recompute",
    check_pan_reuses(&|order, anchor, n, _| missing(order, anchor, n, &TileCache::default()))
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
        let mut cache = TileCache::default();
        let (computed, centre) = fill(&missing, order_of, &backend, &mut cache, view);
        assert_eq!(
            computed[0], held,
            "nearest: the first tile computed is not the one holding the centre"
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
fn tiles_compute_nearest_the_view_centre_first() {
    check_centre_first(&|g, c| g.centre_first(c));
}

#[cfg(feature = "controls")]
validation::negative_control!(
    tiles_compute_nearest_the_view_centre_first,
    "row-major order computes a corner before the centre",
    expected = "nearest",
    check_centre_first(&|g, _| g.cells())
);

// ---- The picture of a block with tiles missing. --------------------------------------------------------------------

fn check_blank_where_missing(blank_masses: bool) {
    let (n, anchor) = (4, sim(2.0));
    let grid = Grid {
        level: 0,
        first: [0, 0],
        across: [2, 2],
    };
    let body = |address| {
        let tile = Tile { address, n };
        Body::Stored(Cpu.stored(&tile.sim(&anchor), tile.size()).expect("a tile"))
    };
    let (a, b) = (body(grid.cell(1, 0)), body(grid.cell(0, 1)));
    let held = [None, Some(&a), Some(&b), None];
    let Some(Body::Stored(picture)) = assemble(&grid, n, &held) else {
        panic!("no picture of two tiles");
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
        "a picture of no tile"
    );
}

#[test]
fn a_picture_with_tiles_missing_is_blank_there_and_in_place_elsewhere() {
    check_blank_where_missing(false);
}

#[cfg(feature = "controls")]
validation::negative_control!(
    a_picture_with_tiles_missing_is_blank_there_and_in_place_elsewhere,
    "blank records with no masses",
    expected = "masses",
    check_blank_where_missing(true)
);

// ---- Parents, children and signed levels. --------------------------------------------------------------------------

use super::{level_for, pow2, TileBand};

const BAND: TileBand = TileBand {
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
        let tile = Tile { address, n: 8 };
        assert!(
            window_of(&address).iter().all(|c| c.is_finite()),
            "{address}'s window is not finite"
        );
        for uv in [[0.0, 0.0], [0.25, 0.75], [1.0, 1.0]] {
            let back = tile.plane_to_uv(tile.uv_to_plane(uv));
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
        let tile = root * pow2(-level);
        assert!(
            (BAND.lo..BAND.hi).contains(&tile),
            "step {k}: a tile of {tile} points at level {level} is outside the band"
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
fn the_level_follows_the_zoom_with_the_tile_in_the_band() {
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
    assert_eq!(TileBand::new(512.0, 1000.0), None, "a band under an octave");
    assert_eq!(TileBand::new(0.0, 1000.0), None, "a band from nothing");
    assert_eq!(TileBand::new(512.0, 1280.0), Some(BAND));
}

#[cfg(feature = "controls")]
validation::negative_control!(
    the_level_follows_the_zoom_with_the_tile_in_the_band,
    "a level that never goes finer leaves the tile out of the band",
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
        let one_octave = TileBand {
            lo: 640.0,
            hi: 1280.0,
        };
        level_for(root, one_octave, previous)
    })
);
