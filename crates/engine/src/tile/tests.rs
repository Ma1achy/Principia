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

fn cell(i: u32) -> QuadAddress {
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
    others.push((
        "the backend".into(),
        held.clone().on(crate::contract::quality::DeviceTier::Gpu),
    ));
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

    validation::negative_control!(
        a_key_differing_in_any_one_field_misses_backend,
        "a cache that ignores the backend",
        expected = "a key differing in the backend hits",
        check_key_fields(&|| TileCache::faulty(1 << 20, Fault::IgnoreBackend))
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
