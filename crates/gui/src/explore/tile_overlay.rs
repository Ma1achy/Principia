//! The tile debug overlay: each tile of the grid with its border, its address and where it is in the cache, and the
//! texel grid of each where the texels are large enough to see, drawn over the figure while the Overlays menu's "tile
//! bounds" is on. It is drawn from the tiles the engine side reports ([`crate::side::TileOverlay`]) through the same
//! view mapping the canvas places the picture with ([`crate::real::tile`]), so the lines are on the texels' edges
//! whatever the pan and zoom.

use eframe::egui::{self, Color32, FontId, Pos2, Rect, Stroke};

use crate::layout::Placement;
use crate::real::tile::view_to_pixel;
use crate::side::{TileOverlay, TileState};

/// The border's colour by the tile's state.
fn border(state: TileState) -> Color32 {
    match state {
        TileState::Computed => Color32::from_rgb(255, 200, 40),
        TileState::FromCache => Color32::from_rgb(60, 200, 255),
        TileState::Computing => Color32::from_rgb(255, 90, 60),
        TileState::Queued => Color32::from_rgb(170, 170, 170),
        TileState::Failed => Color32::from_rgb(255, 0, 160),
    }
}

/// The state's name as the label says it.
pub fn state_name(state: TileState) -> &'static str {
    match state {
        TileState::Computed => "computed",
        TileState::FromCache => "from cache",
        TileState::Computing => "computing",
        TileState::Queued => "queued",
        TileState::Failed => "failed",
    }
}
/// The texel grid's colour.
const GRID: Color32 = Color32::from_rgba_premultiplied(120, 120, 120, 120);
/// The label's backing.
const BACKING: Color32 = Color32::from_rgba_premultiplied(0, 0, 0, 170);

/// How many physical pixels a texel is at least, for the grid to be drawn: finer lines are a blur, and there would be
/// a line per texel of the tile.
pub const MIN_GRID_PIXELS: f32 = 6.0;

/// A tile's rectangle on screen, in points: `rect` is its `[s₀, t₀, s₁, t₁]` on the figure, `window` the viewport's rect
/// in points, `placement` the figure's shown rect in it.
pub fn screen_rect(rect: [f64; 4], window: Rect, placement: Placement) -> Rect {
    let viewport = [f64::from(window.width()), f64::from(window.height())];
    let [s0, t0, s1, t1] = rect;
    let at = |s: f64, t: f64| {
        let [x, y] = view_to_pixel([s, t], viewport, placement);
        Pos2::new(window.min.x + x as f32, window.min.y + y as f32)
    };
    Rect::from_two_pos(at(s0, t0), at(s1, t1))
}

/// The texel grid's lines inside `clip`, as the positions of the vertical and the horizontal ones: none where a texel
/// is under [`MIN_GRID_PIXELS`] wide.
pub fn grid_lines(rect: Rect, n: usize, clip: Rect, pixels_per_point: f32) -> (Vec<f32>, Vec<f32>) {
    let texel = rect.width() / n as f32;
    let texel_y = rect.height() / n as f32;
    if texel * pixels_per_point < MIN_GRID_PIXELS || texel_y * pixels_per_point < MIN_GRID_PIXELS {
        return (Vec::new(), Vec::new());
    }
    let lines = |lo: f32, size: f32, clip_lo: f32, clip_hi: f32| {
        let first = (((clip_lo - lo) / size).ceil().max(1.0)) as usize;
        let last = (((clip_hi - lo) / size).floor().min(n as f32 - 1.0)).max(0.0) as usize;
        (first..=last).map(|i| lo + i as f32 * size).collect()
    };
    (
        lines(rect.min.x, texel, clip.min.x, clip.max.x),
        lines(rect.min.y, texel_y, clip.min.y, clip.max.y),
    )
}

/// A tile's label: its address and where it is in the cache and the queue.
pub fn tile_label(address: engine::tile::QuadAddress, state: TileState) -> String {
    format!("{address} · {}", state_name(state))
}

/// The summary line: the texels of each tile, how large a texel is on screen (`texel` points across, at `pixels_per_point`),
/// and how full the cache is.
pub fn summary(overlay: &TileOverlay, texel: f32, pixels_per_point: f32) -> String {
    let n = overlay.n;
    let mib = |bytes: usize| bytes as f64 / (1 << 20) as f64;
    let cache = overlay.cache;
    let count = |state| overlay.tiles.iter().filter(|t| t.state == state).count();
    format!(
        "{} tiles of {n}×{n} texels · {:.1} px/texel · {} computing, {} queued · cache {} tiles {:.1} of {:.0} MiB",
        overlay.tiles.len(),
        texel * pixels_per_point,
        count(TileState::Computing),
        count(TileState::Queued),
        cache.tiles,
        mib(cache.bytes),
        mib(cache.budget),
    )
}

/// Draws the overlay with `painter`, the figure's own, so it is drawn after the figure whatever order the layers
/// without an area are drawn in; clipped to `clip`.
pub fn paint(
    painter: &egui::Painter,
    overlay: &TileOverlay,
    window: Rect,
    placement: Placement,
    clip: Rect,
) {
    let ppp = painter.ctx().pixels_per_point();
    let grid = Stroke::new(1.0, GRID);
    let mut texel = 0.0;
    for tile in &overlay.tiles {
        let rect = screen_rect(tile.rect, window, placement);
        if !rect.intersects(clip) {
            continue;
        }
        texel = rect.width() / overlay.n as f32;
        let (xs, ys) = grid_lines(rect, overlay.n, clip, ppp);
        for x in xs {
            painter.line_segment([Pos2::new(x, rect.min.y), Pos2::new(x, rect.max.y)], grid);
        }
        for y in ys {
            painter.line_segment([Pos2::new(rect.min.x, y), Pos2::new(rect.max.x, y)], grid);
        }
        painter.rect_stroke(
            rect,
            0.0,
            Stroke::new(2.0, border(tile.state)),
            egui::StrokeKind::Middle,
        );
        label_at(
            painter,
            tile_label(tile.address, tile.state),
            rect.min,
            clip,
        );
    }
    // The summary is the figure's, at its top left.
    label_at(painter, summary(overlay, texel, ppp), clip.min, clip);
}

/// `text` on a backing at `at`, kept on the figure where the tile's corner is panned off it.
fn label_at(painter: &egui::Painter, text: String, at: Pos2, clip: Rect) {
    let galley = painter.layout_no_wrap(text, FontId::monospace(12.0), Color32::WHITE);
    let size = galley.size();
    let at = Pos2::new(
        at.x.clamp(clip.min.x, (clip.max.x - size.x).max(clip.min.x)),
        at.y.clamp(clip.min.y, (clip.max.y - size.y).max(clip.min.y)),
    );
    painter.rect_filled(Rect::from_min_size(at, size).expand(2.0), 2.0, BACKING);
    painter.galley(at, galley, Color32::WHITE);
}
