//! The draw list: what the picture is made of this frame, quad by quad, as pure data.
//!
//! For each cell the view wants, in order: the quad of that cell where the cache holds it, else the finest held
//! ancestor, drawn as the part of it the cell covers and marked stale; else nothing (the cell is blank and the planner
//! has asked for it). The ancestors are the cell's own (its address's parents, each through `key_of`, so one that is an
//! image is the canonical quad's entry), never the ancestors of its canonical quad: a copy past the square lies
//! somewhere else, and the coarse quad that covers it is the one over its own place. The picture is one lattice, so the
//! app fills a stale cell with the ancestor's texels ([`super::grid::assemble_from`]) and the fresh quad replaces them
//! the frame it arrives. Stale draws come first so a fresh quad is never under one.
//!
//! Pure: it reads the cache without touching recency and no clock, so the same inputs give the same list everywhere.

use std::borrow::Cow;

use super::cache::{QuadCache, QuadKey};
use super::repeat::Repeats;
use super::QuadAddress;
use crate::field_service::Body;

/// One quad drawn into one cell.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Draw {
    /// The cell it is drawn into.
    pub cell: QuadAddress,
    /// The quad whose texels are drawn: the cell's own, or an ancestor's.
    pub from: QuadAddress,
    /// The part of `from`'s quad the cell covers, `[u₀, v₀, u₁, v₁]` in the quad's own `[0, 1]²`.
    pub uv: [f64; 4],
    /// The quad is an ancestor standing in for the cell.
    pub stale: bool,
}

/// The part of the quad `from` that the cell `cell` covers: `cell`'s rectangle in `from`'s unit square.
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

/// The finest ancestor of `cell` whose quad the cache holds, its parent first.
fn finest_held_ancestor(
    cell: QuadAddress,
    cache: &QuadCache,
    key_of: &dyn Fn(QuadAddress) -> QuadKey,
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

/// The draws for `cells`, stale ones first: `key_of` names the cache key of a cell.
pub fn draw_list(
    cells: &[QuadAddress],
    cache: &QuadCache,
    key_of: &dyn Fn(QuadAddress) -> QuadKey,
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
        }
    }
    stale.extend(fresh);
    stale
}

/// Pins every quad the draws read, after releasing the rest: the leases of this frame.
pub fn pin_draws(draws: &[Draw], cache: &mut QuadCache, key_of: &dyn Fn(QuadAddress) -> QuadKey) {
    cache.unpin_all();
    for draw in draws {
        cache.pin(&key_of(draw.from));
    }
}

/// Whether the copies of `0..copies` of a quad held (copy `k`'s key from `key_of`) are all of one flavour
/// ([`QuadKey::checkered`]): what a resolve averages. A bundle part checkered and part whole holds two landings in one
/// pixel; it waits for the planner to ask the odd copies again. Whether every copy is held is the caller's to ask.
pub fn one_flavour(cache: &QuadCache, key_of: &dyn Fn(u32) -> QuadKey, copies: u32) -> bool {
    flavours_held(cache, key_of, copies, true)
}

/// [`one_flavour`], the flavours compared or not: a control's.
pub(crate) fn flavours_held(
    cache: &QuadCache,
    key_of: &dyn Fn(u32) -> QuadKey,
    copies: u32,
    compared: bool,
) -> bool {
    let held: Vec<bool> = (0..copies)
        .filter_map(|k| cache.held_key(&key_of(k)).map(|key| key.checkered))
        .collect();
    !compared || held.windows(2).all(|pair| pair[0] == pair[1])
}

/// The body copy `copy` of the quad `from` is drawn with: copy `copy`'s own entry where it is copy 0's flavour
/// ([`QuadKey::checkered`]), else copy 0's (a copy still to come is drawn as the quad's centres: a blank there would
/// darken the edges until it arrives; a copy of the other flavour would put two landings in one pixel), `None` where
/// neither is held.
/// `key_of` gives copy `k`'s key; an entry kept under another address is the canonical quad's, so it is drawn through
/// `from`'s image under `repeats`. Don't draw it as it is: past copy 0 a reflected image keeps its own copies, so its
/// copy 0 unreflected would be averaged with copies the other way up.
pub fn copy_body<'a>(
    cache: &'a QuadCache,
    repeats: &Repeats,
    from: QuadAddress,
    n: usize,
    key_of: &dyn Fn(u32) -> QuadKey,
    copy: u32,
) -> Option<Cow<'a, Body>> {
    held_copy(cache, repeats, from, n, key_of, copy, (true, true))
}

/// [`copy_body`], with the image applied or not and the flavours compared or not: a control's.
pub(crate) fn held_copy<'a>(
    cache: &'a QuadCache,
    repeats: &Repeats,
    from: QuadAddress,
    n: usize,
    key_of: &dyn Fn(u32) -> QuadKey,
    copy: u32,
    (through_image, compared): (bool, bool),
) -> Option<Cow<'a, Body>> {
    let zero = cache.held_key(&key_of(0)).map(|key| key.checkered);
    let (key, body) = [copy, 0].into_iter().find_map(|k| {
        let key = key_of(k);
        let held = cache.held_key(&key)?.checkered;
        if compared && k != 0 && zero.is_some_and(|z| z != held) {
            return None;
        }
        cache.peek(&key).map(|body| (key, body))
    })?;
    let image = repeats.image(from);
    // A translation reads the canonical quad as it is: only a reflection's image is built.
    Some(
        if through_image && key.address != from && image.reverse != [false; 2] {
            Cow::Owned(image.apply(body, n))
        } else {
            Cow::Borrowed(body)
        },
    )
}
