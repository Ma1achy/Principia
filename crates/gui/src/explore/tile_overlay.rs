//! The tile debug overlay: each tile of the grid with its border, its address and where it is in the cache, and the
//! texel grid of each where the texels are large enough to see, while the Overlays menu's Debug group has "tile
//! bounds" on. The borders, the texel grid and the address labels are lines of the line engine ([`requests`]):
//! they are styled, dashed, inked and labelled like every other line, and the engine places the labels clear of one
//! another. Only the summary is text ([`paint_summary`]): it is a readout, not a line. They are drawn from the tiles
//! the engine side reports ([`crate::side::TileOverlay`]) through the same view mapping the canvas places the picture
//! with ([`crate::real::tile`]), so the lines are on the texels' edges whatever the pan and zoom.

use eframe::egui::{self, Color32, FontId, Pos2, Rect};
use engine::render::lines::draw::Request;
use engine::render::lines::model::{Ink, Library, LineRef, SCREEN_CONTOUR};
use engine::render::lines::polyline::Polyline;

use crate::layout::Placement;
use crate::real::tile::view_to_pixel;
use crate::side::{TileOverlay, TileQueue, TileState};

/// The border's colour by the tile's state, 8-bit sRGB.
fn border(state: TileState) -> [u8; 3] {
    match state {
        TileState::Computed => [255, 200, 40],
        TileState::FromCache => [60, 200, 255],
        TileState::Computing => [255, 90, 60],
        TileState::Queued => [170, 170, 170],
        TileState::Failed => [255, 0, 160],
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
/// The border of a tile whose job was cancelled, 8-bit sRGB.
const CANCELLED: [u8; 3] = [230, 70, 230];
/// The texel grid's ink, 8-bit sRGB, and its opacity and width in base px.
const TEXEL_INK: [u8; 3] = [150, 150, 150];
const TEXEL_OPACITY: f64 = 0.5;
const TEXEL_WIDTH: f64 = 0.6;
/// The border's width in base px, and its label's size.
const BORDER_WIDTH: f64 = 2.0;
const LABEL_SIZE: f64 = 11.0;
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

/// The summary line: the texels of each tile and the level they are at, how large a texel is on screen (`texel` points
/// across, at `pixels_per_point`), and how full the cache is.
pub fn summary(overlay: &TileOverlay, texel: f32, pixels_per_point: f32) -> String {
    let n = overlay.n;
    let mib = |bytes: usize| bytes as f64 / (1 << 20) as f64;
    let cache = overlay.cache;
    let count = |state| overlay.tiles.iter().filter(|t| t.state == state).count();
    format!(
        "{} tiles of {n}×{n} texels · level {} · {:.1} px/texel · {} computing, {} queued · cache {} tiles {:.1} of {:.0} MiB",
        overlay.tiles.len(),
        overlay.level,
        texel * pixels_per_point,
        count(TileState::Computing),
        count(TileState::Queued),
        cache.tiles,
        mib(cache.bytes),
        mib(cache.budget),
    )
}

/// The overlay as lines for the line engine, over the figure `clip`: the texel grids first (under), then each tile's
/// border with its address and state as the label, in the tiles' order so the nearest the centre keep their labels
/// where two collide. The styles come from `library` (the borders from the screen contour, the grid from the grid) with
/// the state's colour and a fixed ink; empty where the library has neither style.
///
/// `on` is the Debug group's "tile bounds" toggle; off, or with no overlay to show, there are none.
///
/// Don't draw these with egui: a line the engine does not draw has no style, dash, smart ink, label collision or
/// colour-vision handling.
pub fn requests(
    on: bool,
    library: &Library,
    overlay: Option<&TileOverlay>,
    window: Rect,
    placement: Placement,
    clip: Rect,
    pixels_per_point: f32,
) -> Vec<Request> {
    let Some(overlay) = overlay.filter(|_| on) else {
        return Vec::new();
    };
    let (Some(frame), Some(texel)) = (
        library.resolve(&LineRef::named(SCREEN_CONTOUR)),
        library.resolve(&LineRef::named(engine::render::lines::model::GRID)),
    ) else {
        return Vec::new();
    };
    let mut texel = texel;
    texel.ink = Ink::Fixed;
    texel.stroke.colour = TEXEL_INK;
    texel.stroke.opacity = TEXEL_OPACITY;
    texel.stroke.width = TEXEL_WIDTH;
    texel.outline = None;
    texel.label.show = false;
    let mut grid = Vec::new();
    let mut borders = Vec::new();
    for tile in &overlay.tiles {
        let rect = screen_rect(tile.rect, window, placement);
        if !rect.intersects(clip) {
            continue;
        }
        let (xs, ys) = grid_lines(rect, overlay.n, clip, pixels_per_point);
        let line = |points: [Pos2; 2]| Request {
            line: Polyline::open(points.map(|p| [f64::from(p.x), f64::from(p.y)]).to_vec()),
            style: texel.clone(),
            label: None,
            text: None,
        };
        for x in xs {
            grid.push(line([Pos2::new(x, rect.min.y), Pos2::new(x, rect.max.y)]));
        }
        for y in ys {
            grid.push(line([Pos2::new(rect.min.x, y), Pos2::new(rect.max.x, y)]));
        }
        // The loop starts at the bottom edge's middle and goes right, so half its length on is the top edge's middle;
        // one label a perimeter apart sits there, inside the tile.
        let (x0, x1, y0, y1) = (
            f64::from(rect.min.x),
            f64::from(rect.max.x),
            f64::from(rect.min.y),
            f64::from(rect.max.y),
        );
        let perimeter = 2.0 * ((x1 - x0) + (y1 - y0));
        let mut style = frame.clone();
        style.ink = Ink::Fixed;
        style.stroke.colour = border(tile.state);
        style.stroke.width = BORDER_WIDTH;
        style.label.show = true;
        style.label.prefix.clear();
        style.label.size = LABEL_SIZE;
        style.label.position = engine::render::lines::model::Position::Below;
        style.label.offset_px = 3.0;
        style.label.gap_under_label = false;
        style.label.spacing = perimeter.max(1.0);
        borders.push(Request {
            line: Polyline {
                points: vec![
                    [(x0 + x1) / 2.0, y1],
                    [x1, y1],
                    [x1, y0],
                    [x0, y0],
                    [x0, y1],
                ],
                closed: true,
            },
            style,
            // Any finite value: the label shows `text`.
            label: Some(0.0),
            text: Some(tile_label(tile.address, tile.state)),
        });
    }
    grid.extend(borders);
    grid
}

/// The summary readout at the figure's top left, on a backing: the one part of the overlay that is text, not a line.
pub fn paint_summary(
    painter: &egui::Painter,
    overlay: &TileOverlay,
    window: Rect,
    placement: Placement,
    clip: Rect,
) {
    let ppp = painter.ctx().pixels_per_point();
    let texel = overlay
        .tiles
        .iter()
        .map(|t| screen_rect(t.rect, window, placement))
        .find(|r| r.intersects(clip))
        .map_or(0.0, |r| r.width() / overlay.n as f32);
    let galley = painter.layout_no_wrap(
        summary(overlay, texel, ppp),
        FontId::monospace(12.0),
        Color32::WHITE,
    );
    let at = clip.min;
    painter.rect_filled(
        Rect::from_min_size(at, galley.size()).expand(2.0),
        2.0,
        BACKING,
    );
    painter.galley(at, galley, Color32::WHITE);
}

/// The planner's queue as lines for the line engine: a short mark at the centre of each tile still to compute, labelled
/// with its rank (1 is next), and the border of each tile whose job the last plan cancelled, labelled so. `on` is the
/// same "tile bounds" toggle as [`requests`]; off, or with no queue, there are none.
pub fn queue_requests(
    on: bool,
    library: &Library,
    queue: Option<&TileQueue>,
    window: Rect,
    placement: Placement,
    clip: Rect,
) -> Vec<Request> {
    let Some(queue) = queue.filter(|_| on) else {
        return Vec::new();
    };
    let Some(frame) = library.resolve(&LineRef::named(SCREEN_CONTOUR)) else {
        return Vec::new();
    };
    let mut style = frame.clone();
    style.ink = Ink::Fixed;
    style.stroke.width = BORDER_WIDTH;
    style.label.show = true;
    style.label.prefix.clear();
    style.label.size = LABEL_SIZE;
    style.label.position = engine::render::lines::model::Position::Below;
    style.label.offset_px = 3.0;
    style.label.gap_under_label = false;
    let mut out = Vec::new();
    for (rank, (_, rect)) in queue.ranked.iter().enumerate() {
        let rect = screen_rect(*rect, window, placement);
        if !rect.intersects(clip) {
            continue;
        }
        let c = rect.center();
        let mark = Polyline::open(vec![
            [f64::from(c.x) - 6.0, f64::from(c.y)],
            [f64::from(c.x) + 6.0, f64::from(c.y)],
        ]);
        let mut style = style.clone();
        style.stroke.colour = border(TileState::Queued);
        style.label.spacing = 100.0;
        out.push(Request {
            line: mark,
            style,
            label: Some(0.0),
            text: Some(format!("#{}", rank + 1)),
        });
    }
    for (address, rect) in &queue.cancelled {
        let rect = screen_rect(*rect, window, placement);
        if !rect.intersects(clip) {
            continue;
        }
        let (x0, x1, y0, y1) = (
            f64::from(rect.min.x),
            f64::from(rect.max.x),
            f64::from(rect.min.y),
            f64::from(rect.max.y),
        );
        let mut style = style.clone();
        style.stroke.colour = CANCELLED;
        style.label.spacing = (2.0 * ((x1 - x0) + (y1 - y0))).max(1.0);
        out.push(Request {
            line: Polyline {
                points: vec![[x0, y1], [x1, y1], [x1, y0], [x0, y0]],
                closed: true,
            },
            style,
            label: Some(0.0),
            text: Some(format!("{address} · cancelled")),
        });
    }
    out
}
