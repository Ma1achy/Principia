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

/// The texel size on screen, in physical pixels, at which the view at rest stops refining.
pub const TARGET_TEXEL_PX: f64 = 1.0;

/// The most samples a view at rest is refined to cover: the CPU marches a few hundred samples a second, so the finest
/// level is where the budget ends and not where a texel reaches [`TARGET_TEXEL_PX`]. Don't raise it without the GPU
/// backend: a refinement to one texel a pixel is an hour of marching.
pub const REFINE_SAMPLES: usize = 256 * 256;

/// The level of the grid's cells before the view has chosen one: the root's own, so the start view is one tile.
pub const START_LEVEL: i32 = 0;

/// The on-screen size a tile is kept between, as multiples of the figure's larger side: finer than `TILE_FIGURES_HI`
/// figures across the level goes one finer, under `TILE_FIGURES_LO` one coarser. The start view, one tile the size of
/// the figure, is in the band at any figure size, and a tile is the size the screen wants, never a fixed texel size, so
/// the Run window's resolution control still sets the texels in it.
pub const TILE_FIGURES_LO: f64 = 0.5;
pub const TILE_FIGURES_HI: f64 = 2.5;

/// The level the view `rect` is drawn at: the band's `level`, or the finest coarser one at which the cells covering
/// `rect` are at most `max`. A view that needs more cells than the grid may hold would show the block around its
/// centre and leave the rest of the figure blank, so it is drawn at a coarser level instead. Hold the band's level, not
/// this one, as the next frame's previous level: the band chooses it again.
///
/// A view straddling a cell edge on both axes needs at least 2×2 cells at every level, so a `max` under 4 fits none:
/// the walk stops once a coarser level no longer lowers the count and the band's level is returned. Don't walk on to
/// the coarsest level: a tile `2^30` roots wide is no cover of anything.
pub fn level_within(rect: [f64; 4], level: i32, max: usize) -> i32 {
    let deepest = engine::tile::QuadAddress::deepest();
    let count = |level: i32| engine::tile::grid::Grid::covering(rect, level, usize::MAX).len();
    let mut coarser = level;
    let mut cells = count(coarser);
    while cells > max && coarser > -deepest {
        let next = count(coarser - 1);
        if next >= cells {
            return level;
        }
        coarser -= 1;
        cells = next;
    }
    if cells > max {
        level
    } else {
        coarser
    }
}

/// The band the level is chosen in for a figure `figure_px` physical pixels across and up; a figure with no size is a
/// 1000 px one.
pub fn tile_band(figure_px: [f64; 2]) -> engine::tile::TileBand {
    let side = figure_px[0].max(figure_px[1]);
    let side = if side.is_finite() && side > 0.0 {
        side
    } else {
        1000.0
    };
    engine::tile::TileBand::new(TILE_FIGURES_LO * side, TILE_FIGURES_HI * side)
        .expect("the band is over an octave wide")
}

/// How many physical pixels the root square would be across if the view shows `rect` (the plane's `[x₀, y₀, x₁, y₁]`)
/// over a figure `figure_px` across and up: the larger of the two axes' scales, so the tile is sized by the axis that
/// shows it larger. A view with no extent or a figure with no size gives 0, which keeps the level.
pub fn root_px(rect: [f64; 4], figure_px: [f64; 2]) -> f64 {
    let across = |lo: f64, hi: f64, px: f64| {
        let extent = hi - lo;
        if extent > 0.0 && extent.is_finite() && px > 0.0 {
            px / extent
        } else {
            0.0
        }
    };
    across(rect[0], rect[2], figure_px[0]).max(across(rect[1], rect[3], figure_px[1]))
}

/// The rectangle of the anchor's plane the tiles must cover, `[u₀, v₀, u₁, v₁]`: the figure's `span` of the view
/// (`[s₀, t₀, s₁, t₁]`, `[0, 0, 1, 1]` for the shown figure) read through `map`. With the egui layer hidden the span
/// is the window's, so the grid is the same cells at the same level, more of them: the fill is more of the plane at
/// the same scale, never a stretch of the shown tile. Past the chart's `[0,1]²` those cells are the latent plane's
/// own continuation.
pub fn span_rect(map: &engine::tile::ViewMap, span: [f64; 4]) -> [f64; 4] {
    let corners = [[span[0], span[1]], [span[2], span[3]]].map(|st| map.view_to_plane(st));
    [
        corners[0][0].min(corners[1][0]),
        corners[0][1].min(corners[1][1]),
        corners[0][0].max(corners[1][0]),
        corners[0][1].max(corners[1][1]),
    ]
}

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
