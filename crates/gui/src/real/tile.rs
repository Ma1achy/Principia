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
/// shown rect is at `figure`: the figure's placement composed with the view's map of the plane. A tile the view has
/// panned off the figure is placed off it, and a zoom scales it about the view's centre.
pub fn tile_placement(figure: Placement, map: &ViewMap, tile: &Tile) -> Placement {
    let [s0, t0, s1, t1] = map.rect_in_view(tile.rect());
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
