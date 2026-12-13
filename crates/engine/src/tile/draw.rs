//! The draw list: what the picture is made of this frame, tile by tile, as pure data.
//!
//! For each cell the view wants, in order: the tile of that cell where the cache holds it, else the finest held
//! ancestor, drawn as the part of it the cell covers and marked stale; else nothing (the cell is blank and the planner
//! has asked for it). The ancestors are the cell's own (its address's parents, each through `key_of`, so one that is an
//! image is the canonical tile's entry): a copy past the square lies somewhere else, and the coarse tile that covers
//! it is the one over its own place. Where none of those is held, a copy that is a plain image (no pole reflects its
//! rows or columns) is drawn from the finest held ancestor of its canonical tile, the part that the canonical tile's
//! cell covers: the copy is the same system, so those texels are its own. A reflected copy is left blank: a stand-in
//! drawn unmirrored would be wrong. The picture is one lattice, so the
//! app fills a stale cell with the ancestor's texels ([`super::grid::assemble_from`]) and the fresh tile replaces them
//! the frame it arrives. Stale draws come first so a fresh tile is never under one.
//!
//! Pure: it reads the cache without touching recency and no clock, so the same inputs give the same list everywhere.

use super::cache::{TileCache, TileKey};
use super::repeat::Repeats;
use super::QuadAddress;

/// One tile drawn into one cell.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Draw {
    /// The cell it is drawn into.
    pub cell: QuadAddress,
    /// The tile whose texels are drawn: the cell's own, or an ancestor's.
    pub from: QuadAddress,
    /// The part of `from`'s tile the cell covers, `[u₀, v₀, u₁, v₁]` in the tile's own `[0, 1]²`.
    pub uv: [f64; 4],
    /// The tile is an ancestor standing in for the cell.
    pub stale: bool,
}

/// The part of the tile `from` that the cell `cell` covers: `cell`'s rectangle in `from`'s unit square.
pub fn uv_of(cell: QuadAddress, from: QuadAddress) -> [f64; 4] {
    let (c, f) = (cell.rect(), from.rect());
    let (w, h) = (f[2] - f[0], f[3] - f[1]);
    [
        (c[0] - f[0]) / w,
        (c[1] - f[1]) / h,
        (c[2] - f[0]) / w,
        (c[3] - f[1]) / h,
    ]
}

/// The finest ancestor of `cell` whose tile the cache holds, its parent first.
fn finest_held_ancestor(
    cell: QuadAddress,
    cache: &TileCache,
    key_of: &dyn Fn(QuadAddress) -> TileKey,
) -> Option<QuadAddress> {
    let mut level = cell.level;
    loop {
        level = level.checked_sub(1)?;
        let address = cell.ancestor_at(level)?;
        if cache.contains(&key_of(address)) {
            return Some(address);
        }
    }
}

/// The finest held ancestor of the canonical tile of `cell`, where `cell` is a copy of it that reads it unreflected.
fn finest_held_canonical_ancestor(
    cell: QuadAddress,
    key: &TileKey,
    cache: &TileCache,
    key_of: &dyn Fn(QuadAddress) -> TileKey,
) -> Option<(QuadAddress, QuadAddress)> {
    let image = Repeats::of_sim(&key.sim).image(cell);
    if image.canonical == cell || image.reverse != [false; 2] {
        return None;
    }
    finest_held_ancestor(image.canonical, cache, key_of).map(|from| (image.canonical, from))
}

/// The draws for `cells`, stale ones first: `key_of` names the cache key of a cell.
pub fn draw_list(
    cells: &[QuadAddress],
    cache: &TileCache,
    key_of: &dyn Fn(QuadAddress) -> TileKey,
) -> Vec<Draw> {
    let mut stale = Vec::new();
    let mut fresh = Vec::new();
    for &cell in cells {
        let key = key_of(cell);
        if cache.contains(&key) {
            fresh.push(Draw {
                cell,
                from: cell,
                uv: [0.0, 0.0, 1.0, 1.0],
                stale: false,
            });
        } else if let Some(from) = finest_held_ancestor(cell, cache, key_of) {
            stale.push(Draw {
                cell,
                from,
                uv: uv_of(cell, from),
                stale: true,
            });
        } else if let Some((canonical, from)) =
            finest_held_canonical_ancestor(cell, &key, cache, key_of)
        {
            stale.push(Draw {
                cell,
                from,
                uv: uv_of(canonical, from),
                stale: true,
            });
        }
    }
    stale.extend(fresh);
    stale
}

/// Pins every tile the draws read, after releasing the rest: the leases of this frame.
pub fn pin_draws(draws: &[Draw], cache: &mut TileCache, key_of: &dyn Fn(QuadAddress) -> TileKey) {
    cache.unpin_all();
    for draw in draws {
        cache.pin(&key_of(draw.from));
    }
}
