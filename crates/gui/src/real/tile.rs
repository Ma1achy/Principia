//! The tile on the screen: where the figure's view puts the tile's rectangle, and the screen's pixel ↔ view pair that
//! completes the chain `engine::tile` starts.
//!
//! The chain, each link an invertible pair with its own function: screen pixel ↔ figure/view `(s, t) ∈ [0, 1]²`
//! ([`pixel_to_view`], [`view_to_pixel`]), view ↔ the anchor plane's `(u, v)` (`engine::tile::ViewMap`), plane ↔ quad
//! UV and UV ↔ texel (`engine::tile::Tile`). [`pixel_to_texel`] and [`texel_to_pixel`] compose them. Pixels are rows
//! from the top, as the window's are; views, planes, UVs and texels are `y` up. Units are the viewport's own: points or
//! physical pixels, whichever `viewport` is in.

use engine::tile::{Tile, ViewMap};

use crate::layout::Placement;

/// The figure/view point of the screen position `pixel` in a viewport `viewport` wide and high, the figure's shown rect
/// at `figure`: `(0, 0)` its lower left, `(1, 1)` its upper right, past that outside the shown rect.
pub fn pixel_to_view(pixel: [f64; 2], viewport: [f64; 2], figure: Placement) -> [f64; 2] {
    let ndc = [
        2.0 * pixel[0] / viewport[0] - 1.0,
        1.0 - 2.0 * pixel[1] / viewport[1],
    ];
    [0, 1].map(|k| ((ndc[k] - f64::from(figure.centre[k])) / f64::from(figure.half[k]) + 1.0) / 2.0)
}

/// The screen position of the figure/view point `view`: [`pixel_to_view`]'s inverse.
pub fn view_to_pixel(view: [f64; 2], viewport: [f64; 2], figure: Placement) -> [f64; 2] {
    let ndc = [0, 1]
        .map(|k| f64::from(figure.centre[k]) + (2.0 * view[k] - 1.0) * f64::from(figure.half[k]));
    [
        (ndc[0] + 1.0) / 2.0 * viewport[0],
        (1.0 - ndc[1]) / 2.0 * viewport[1],
    ]
}

/// The texel under the screen position `pixel`, `None` past the tile.
pub fn pixel_to_texel(
    pixel: [f64; 2],
    viewport: [f64; 2],
    figure: Placement,
    map: &ViewMap,
    tile: &Tile,
) -> Option<[usize; 2]> {
    let plane = map.view_to_plane(pixel_to_view(pixel, viewport, figure));
    tile.texel_at(plane)
}

/// The screen position of the centre of texel `(x, y)`.
pub fn texel_to_pixel(
    texel: [usize; 2],
    viewport: [f64; 2],
    figure: Placement,
    map: &ViewMap,
    tile: &Tile,
) -> [f64; 2] {
    let plane = tile.sample(texel[0], texel[1]);
    view_to_pixel(map.plane_to_view(plane), viewport, figure)
}

/// The placement that draws the tile's field (its `[0, 1]²` of texels) into the tile's rectangle of the figure whose
/// shown rect is at `figure`: [`rect_placement`] of the tile's rectangle.
pub fn tile_placement(figure: Placement, map: &ViewMap, tile: &Tile) -> Placement {
    rect_placement(figure, map, tile.rect())
}

/// The placement that draws a field that covers the plane rectangle `rect` (`[u₀, v₀, u₁, v₁]`) into its place on the
/// figure whose shown rect is at `figure`: the figure's placement composed with the view's map of the plane. A field
/// the view has panned off the figure is placed off it, and a zoom scales it about the view's centre.
pub fn rect_placement(figure: Placement, map: &ViewMap, rect: [f64; 4]) -> Placement {
    let [s0, t0, s1, t1] = map.rect_in_view(rect);
    let place = |lo: f64, hi: f64, k: usize| {
        let (centre, half) = (f64::from(figure.centre[k]), f64::from(figure.half[k]));
        (
            (centre + (lo + hi - 1.0) * half) as f32,
            ((hi - lo) * half) as f32,
        )
    };
    let (cx, hx) = place(s0, s1, 0);
    let (cy, hy) = place(t0, t1, 1);
    Placement {
        centre: [cx, cy],
        half: [hx, hy],
    }
}

/// How many tiles the grid holds at most: five across a square view. Each is a pass of its own, so a view zoomed out past
/// it shows the block of tiles around its centre and leaves the rest of the figure blank, and the cache's budget and
/// the canvas's buffers bound it further ([`max_tiles`]).
pub const MAX_TILES: usize = 25;

/// The level of the grid's cells: the root's own, so the start view is one tile.
pub const GRID_LEVEL: u32 = 0;

/// How many tiles the grid of `n × n` texel tiles may hold: [`MAX_TILES`], or fewer where the cache's byte budget (a tile
/// the view shows must not be evicted by another it shows, or each frame computes again) or the canvas's `max_samples`
/// (one picture of all of them) would be passed. At least one.
pub fn max_tiles(n: usize, budget: usize, max_samples: usize) -> usize {
    let per = engine::tile::cache::tile_bytes(n).max(1);
    MAX_TILES
        .min(budget / per)
        .min(max_samples / n.saturating_mul(n).max(1))
        .max(1)
}
