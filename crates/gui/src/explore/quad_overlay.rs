//! The quad debug overlay: lines of the line engine's overlay pass, one Debug-group toggle of the Overlays menu for each
//! kind, drawn from the quads the engine side reports ([`crate::side::QuadOverlay`], [`crate::side::QuadQueue`]) through
//! the view mapping the canvas places the picture with ([`crate::real::quadtree`]), so the lines are on the texels' edges
//! whatever the pan and zoom:
//!
//! - **quad lines** ([`bounds`]): each leaf of the adaptive tree's border, coloured by where its quad is and labelled with
//!   its depth below the view's cover and its decision ([`engine::quadtree::adaptive::Decision`]), and "merged" where a
//!   merge of the live tree re-formed it. A quad whose job runs is the Computing colour, so "in flight" is this
//!   toggle's, not one of its own;
//! - **texel grid** ([`texel_grid`]): the lines between texels, where a texel is at least [`MIN_GRID_PIXELS`] wide;
//! - **quad labels** ([`labels`]): each quad's level and address;
//! - **queue ranks** ([`ranks`]): a mark at the centre of each quad still to compute, labelled with its rank;
//! - **cancelled quads** ([`cancelled`]): the border of each quad whose job the last plan cancelled;
//! - **cache state** ([`cache_state`]): each quad's [`QuadState`](engine::quadtree::state::QuadState), held (computed or
//!   from the cache), in flight, queued or failed, and where the picture draws it stale from an ancestor;
//! - **unresolved** ([`unresolved`]): the outline of each resolved quad's unresolved footprints
//!   ([`engine::quadtree::resolve`]), those a finer step resolves (undetermined or exhausted) in their own ink, and
//!   seam-flagged ones in a third. A quad is resolved only once all its `E + 1` copies are held; with the toggle on,
//!   the readout ([`resolve_readout`]) gives the counts and the ensemble spread of the footprint under the pointer.
//!
//! Each is its own lines, so a toggle off leaves none of them. They are styled, dashed, inked and labelled like every
//! other line and the engine places the labels clear of one another. Only the summary is text ([`paint_summary`]): it is
//! a readout, not a line, and shows with quad lines, with the live tree's resident, computed and merged quads
//! ([`live_line`]), the persistent frontier's size, margin and check against its rebuild ([`frontier_line`]) and the
//! tree's stops weighed by what each forecloses ([`stops_line`]) under it.
//!
//! The stain graph's `s_state`, `s_depth`, `s_cache_age`, `s_priority` and `s_ancestor_gap` views stay stain data views
//! (the shaders `frag/debug/s_*.wgsl`): each fills a quad's pixels with a colour from the quad's metadata, which a line
//! engine cannot do. The same facts are in the overlay as labels (state, level, queue rank, cache state): the overlays
//! are the way to read them per quad, the shaders the way to see them as a field.

use eframe::egui::{self, Color32, FontId, Pos2, Rect};
use engine::contract::render_state::Overlays;
use engine::quadtree::adaptive::live::Counts;
use engine::quadtree::adaptive::Decision;
use engine::quadtree::state::QuadState;
use engine::quadtree::QuadAddress;
use engine::render::lines::draw::Request;
use engine::render::lines::model::{Ink, Library, LineRef, LineStyle, SCREEN_CONTOUR};
use engine::render::lines::polyline::Polyline;

use crate::layout::Placement;
use crate::real::quadtree::view_to_pixel;
use crate::side::{FrontierReadout, OverlayQuad, QuadOverlay, QuadQueue, QuadStatus};

/// The border's colour by the quad's state, 8-bit sRGB.
fn border(state: QuadStatus) -> [u8; 3] {
    match state {
        QuadStatus::Computed => [255, 200, 40],
        QuadStatus::FromCache => [60, 200, 255],
        QuadStatus::Computing => [255, 90, 60],
        QuadStatus::Queued => [170, 170, 170],
        QuadStatus::Failed => [255, 0, 160],
    }
}

/// The border of a quad whose job was cancelled, 8-bit sRGB.
const CANCELLED: [u8; 3] = [230, 70, 230];
/// The texel grid's ink, 8-bit sRGB, and its opacity and width in base px.
const TEXEL_INK: [u8; 3] = [150, 150, 150];
const TEXEL_OPACITY: f64 = 0.5;
const TEXEL_WIDTH: f64 = 0.6;
/// The border's width in base px, and its label's size.
const BORDER_WIDTH: f64 = 2.0;
const LABEL_SIZE: f64 = 11.0;
/// The half length in px of the short mark a label hangs from, and the label spacing that puts its one label at the
/// mark's middle: the engine places a label every spacing along the line from half a spacing in, and not past the end.
const MARK_HALF: f64 = 6.0;
const MARK_SPACING: f64 = 2.0 * MARK_HALF;
/// Where in a quad's height, from its top, the marks of the labels sit: the address and level, the rank, the cache state.
const LABEL_AT: f64 = 0.25;
const RANK_AT: f64 = 0.5;
const CACHE_AT: f64 = 0.75;
/// The unresolved overlay's inks, 8-bit sRGB: the footprints a split clause flags (over `tau`, or the copies disagree on
/// event class), the undetermined ones, the seam's.
pub const UNRESOLVED_INK: [u8; 3] = [255, 170, 0];
pub const UNDETERMINED_INK: [u8; 3] = [255, 40, 200];
pub const SEAM_INK: [u8; 3] = [0, 220, 255];
/// The unresolved outline's width in base px.
const MASK_WIDTH: f64 = 1.5;
/// The label's backing.
const BACKING: Color32 = Color32::from_rgba_premultiplied(0, 0, 0, 170);

/// How many physical pixels a texel is at least, for the grid to be drawn: finer lines are a blur, and there would be
/// a line per texel of the quad.
pub const MIN_GRID_PIXELS: f32 = 6.0;

/// A quad's rectangle on screen, in points: `rect` is its `[s₀, t₀, s₁, t₁]` on the figure, `window` the viewport's rect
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

/// The summary line: the texels of each quad and the level they are at, how large a texel is on screen (`texel` points
/// across, at `pixels_per_point`), how full the cache is and the device its quads are keyed on.
pub fn summary(overlay: &QuadOverlay, texel: f32, pixels_per_point: f32) -> String {
    let n = overlay.n;
    let mib = |bytes: usize| bytes as f64 / (1 << 20) as f64;
    let cache = overlay.cache;
    let count = |state| overlay.quads.iter().filter(|t| t.state == state).count();
    format!(
        "{} quads of {n}×{n} texels · level {} · {:.1} px/texel · {} computing, {} queued · cache {} quads {:.1} of {:.0} MiB · keyed on {}",
        overlay.quads.len(),
        overlay.level,
        texel * pixels_per_point,
        count(QuadStatus::Computing),
        count(QuadStatus::Queued),
        cache.quads,
        mib(cache.bytes),
        mib(cache.budget),
        overlay.device,
    )
}

/// The stop breakdown's line: each stop's share of the subtrees the stops foreclose, then its share of the stopped
/// leaves, the most foreclosing first; `None` with no stop. A share of the leaves alone would read a decisive stop near
/// the root as a rounding error.
pub fn stops_line(stops: &[engine::quadtree::adaptive::Stop]) -> Option<String> {
    let leaves: usize = stops.iter().map(|s| s.leaves).sum();
    if leaves == 0 {
        return None;
    }
    let foreclosed: f64 = stops.iter().map(|s| s.foreclosed).sum();
    let parts: Vec<String> = stops
        .iter()
        .map(|s| {
            let weight = if foreclosed > 0.0 {
                100.0 * s.foreclosed / foreclosed
            } else {
                0.0
            };
            let share = 100.0 * s.leaves as f64 / leaves as f64;
            format!(
                "{} {weight:.0}% ({} leaves, {share:.0}%)",
                s.decision.name(),
                s.leaves
            )
        })
        .collect();
    Some(format!(
        "stops by the subtree each forecloses: {}",
        parts.join(" · ")
    ))
}

/// What the lines are drawn against: the styles, and where the figure is in the window.
pub struct Frame<'a> {
    /// The line engine's styles.
    pub library: &'a Library,
    /// The viewport's rect in points.
    pub window: Rect,
    /// The figure's shown rect in it.
    pub placement: Placement,
    /// The figure's rect: lines outside it are not drawn.
    pub clip: Rect,
    /// Physical pixels to a point.
    pub pixels_per_point: f32,
}

impl Frame<'_> {
    /// A quad's rectangle on screen, `None` where it is off the figure.
    fn on_screen(&self, rect: [f64; 4]) -> Option<Rect> {
        let rect = screen_rect(rect, self.window, self.placement);
        rect.intersects(self.clip).then_some(rect)
    }

    /// The screen contour's style as a labelled overlay line: fixed ink, `colour`, a label the line carries once.
    fn labelled(&self, colour: [u8; 3], spacing: f64) -> Option<LineStyle> {
        let mut style = self.library.resolve(&LineRef::named(SCREEN_CONTOUR))?;
        style.ink = Ink::Fixed;
        style.stroke.colour = colour;
        style.stroke.width = BORDER_WIDTH;
        style.label.show = true;
        style.label.prefix.clear();
        style.label.size = LABEL_SIZE;
        style.label.position = engine::render::lines::model::Position::Below;
        style.label.offset_px = 3.0;
        style.label.gap_under_label = false;
        style.label.spacing = spacing.max(1.0);
        Some(style)
    }
}

/// A closed rectangle starting at the bottom edge's middle and going right, so half the perimeter on is the top edge's
/// middle: one label a perimeter apart sits there, inside the quad.
fn loop_of(rect: Rect) -> Polyline {
    let (x0, x1, y0, y1) = (
        f64::from(rect.min.x),
        f64::from(rect.max.x),
        f64::from(rect.min.y),
        f64::from(rect.max.y),
    );
    Polyline {
        points: vec![
            [(x0 + x1) / 2.0, y1],
            [x1, y1],
            [x1, y0],
            [x0, y0],
            [x0, y1],
        ],
        closed: true,
    }
}

/// The rectangle's perimeter.
fn perimeter(rect: Rect) -> f64 {
    2.0 * f64::from(rect.width() + rect.height())
}

/// The short mark a label hangs from, `at` of the way down the quad, centred.
fn mark(rect: Rect, at: f64) -> Polyline {
    let (x, y) = (
        f64::from(rect.center().x),
        f64::from(rect.min.y) + at * f64::from(rect.height()),
    );
    Polyline::open(vec![[x - MARK_HALF, y], [x + MARK_HALF, y]])
}

/// A label on a mark: the line carries `text` once.
fn labelled(line: Polyline, style: LineStyle, text: String) -> Request {
    Request {
        line,
        style,
        // Any finite value: the label shows `text`.
        label: Some(0.0),
        text: Some(text),
    }
}

/// A quad's level and address as its label says them.
pub fn address_label(address: QuadAddress) -> String {
    format!("L{} · {}/{}", address.level, address.i, address.j)
}

/// A quad's rank in the queue as its label says it (1 is next).
pub fn rank_label(rank: usize) -> String {
    format!("#{}", rank + 1)
}

/// A quad's cache state as its label says it: its [`QuadState`] (a held quad as computed in this view or from the
/// cache), and where the picture draws it from an ancestor's texels, which ancestor.
pub fn cache_label(quad: &OverlayQuad) -> String {
    let mut label = match (quad.quad_state, quad.state) {
        (QuadState::Held, QuadStatus::FromCache) => "held · from cache".to_owned(),
        (QuadState::Held, _) => "held · computed".to_owned(),
        (state, _) => state.name().to_owned(),
    };
    if let Some(from) = quad.stale_from {
        label.push_str(&format!(" · stale draw from L{}", from.level));
    }
    label
}

/// A leaf of the adaptive tree as quad lines label it: its depth below the view's cover and why it stopped.
pub fn leaf_label(quad: &OverlayQuad) -> Option<String> {
    quad.leaf.map(|l| {
        let merged = if l.merged {
            format!(" · {}", Decision::Merged.name())
        } else {
            String::new()
        };
        format!("+{} {}{merged}", l.depth, l.decision.name())
    })
}

/// The live tree's line: the quads it holds against those computed for it, and those merges released.
pub fn live_line(counts: &Counts) -> String {
    format!(
        "live tree: {} resident · {} computed · {} merged",
        counts.resident, counts.computed, counts.merged
    )
}

/// The persistent frontier's line: the quads it holds, those in the margin (the view does not see them), and how its
/// order stood against the planner's from-scratch rank after each update.
pub fn frontier_line(f: &FrontierReadout) -> String {
    let check = match f.last {
        None => "rebuild not run yet".to_string(),
        Some(_) if f.disagreements == 0 => {
            format!("rebuild agrees, {} of {} passes", f.audits, f.audits)
        }
        Some(_) => format!(
            "rebuild DISAGREES on {} of {} passes",
            f.disagreements, f.audits
        ),
    };
    format!(
        "frontier: {} quads · {} in the margin · {check}",
        f.entries, f.margin
    )
}

/// Quad lines: each leaf's border, coloured by its quad's state (Computing is the quad in flight), labelled once with
/// its depth and decision ([`leaf_label`]); a cell that is no leaf of a tree unlabelled.
pub fn bounds(frame: &Frame, overlay: &QuadOverlay) -> Vec<Request> {
    let mut out = Vec::new();
    for quad in &overlay.quads {
        let Some(rect) = frame.on_screen(quad.rect) else {
            continue;
        };
        let Some(mut style) = frame.labelled(border(quad.state), perimeter(rect)) else {
            return Vec::new();
        };
        let text = leaf_label(quad);
        style.label.show = text.is_some();
        out.push(Request {
            line: loop_of(rect),
            style,
            label: text.as_ref().map(|_| 0.0),
            text,
        });
    }
    out
}

/// The texel grid: the lines between texels of each quad inside the figure.
pub fn texel_grid(frame: &Frame, overlay: &QuadOverlay) -> Vec<Request> {
    let Some(mut texel) = frame
        .library
        .resolve(&LineRef::named(engine::render::lines::model::GRID))
    else {
        return Vec::new();
    };
    texel.ink = Ink::Fixed;
    texel.stroke.colour = TEXEL_INK;
    texel.stroke.opacity = TEXEL_OPACITY;
    texel.stroke.width = TEXEL_WIDTH;
    texel.outline = None;
    texel.label.show = false;
    let mut out = Vec::new();
    for quad in &overlay.quads {
        let Some(rect) = frame.on_screen(quad.rect) else {
            continue;
        };
        let (xs, ys) = grid_lines(rect, overlay.n, frame.clip, frame.pixels_per_point);
        let line = |points: [Pos2; 2]| Request {
            line: Polyline::open(points.map(|p| [f64::from(p.x), f64::from(p.y)]).to_vec()),
            style: texel.clone(),
            label: None,
            text: None,
        };
        for x in xs {
            out.push(line([Pos2::new(x, rect.min.y), Pos2::new(x, rect.max.y)]));
        }
        for y in ys {
            out.push(line([Pos2::new(rect.min.x, y), Pos2::new(rect.max.x, y)]));
        }
    }
    out
}

/// A label of each quad on a mark `at` of the way down it, `text` of the quad its words.
fn marked(
    frame: &Frame,
    overlay: &QuadOverlay,
    at: f64,
    text: &dyn Fn(&OverlayQuad) -> String,
) -> Vec<Request> {
    let mut out = Vec::new();
    for quad in &overlay.quads {
        let Some(rect) = frame.on_screen(quad.rect) else {
            continue;
        };
        let Some(style) = frame.labelled(border(quad.state), MARK_SPACING) else {
            return Vec::new();
        };
        out.push(labelled(mark(rect, at), style, text(quad)));
    }
    out
}

/// Quad labels: each quad's level and address.
pub fn labels(frame: &Frame, overlay: &QuadOverlay) -> Vec<Request> {
    marked(frame, overlay, LABEL_AT, &|t| address_label(t.address))
}

/// Cache state: each quad's state in the cache and the queue.
pub fn cache_state(frame: &Frame, overlay: &QuadOverlay) -> Vec<Request> {
    marked(frame, overlay, CACHE_AT, &cache_label)
}

/// Queue ranks: a mark at the centre of each quad still to compute, labelled with its rank (1 is next).
pub fn ranks(frame: &Frame, queue: &QuadQueue) -> Vec<Request> {
    let Some(style) = frame.labelled(border(QuadStatus::Queued), MARK_SPACING) else {
        return Vec::new();
    };
    queue
        .ranked
        .iter()
        .enumerate()
        .filter_map(|(rank, (_, rect))| {
            let rect = frame.on_screen(*rect)?;
            Some(labelled(
                mark(rect, RANK_AT),
                style.clone(),
                rank_label(rank),
            ))
        })
        .collect()
}

/// Cancelled quads: the border of each quad whose job the last plan cancelled, labelled so.
pub fn cancelled(frame: &Frame, queue: &QuadQueue) -> Vec<Request> {
    queue
        .cancelled
        .iter()
        .filter_map(|(address, rect)| {
            let rect = frame.on_screen(*rect)?;
            let style = frame.labelled(CANCELLED, perimeter(rect))?;
            Some(labelled(
                loop_of(rect),
                style,
                format!("{address} · cancelled"),
            ))
        })
        .collect()
}

/// The overlay as lines for the line engine, over the figure `clip`: the texel grids first (under), then the borders,
/// the cancelled borders and the labels, each kind only while its toggle of `overlays` is on and its data is there. The
/// styles come from `library` (the borders from the screen contour, the grid from the grid) with the state's colour and
/// a fixed ink; none where the library has neither style.
///
/// Don't draw these with egui: a line the engine does not draw has no style, dash, smart ink, label collision or
/// colour-vision handling.
pub fn requests(
    overlays: &Overlays,
    overlay: Option<&QuadOverlay>,
    queue: Option<&QuadQueue>,
    frame: &Frame,
) -> Vec<Request> {
    let mut out = Vec::new();
    if let Some(overlay) = overlay {
        if overlays.texel_grid {
            out.extend(texel_grid(frame, overlay));
        }
        if overlays.quad_lines {
            out.extend(bounds(frame, overlay));
        }
    }
    if let (Some(queue), true) = (queue, overlays.cancelled_quads) {
        out.extend(cancelled(frame, queue));
    }
    if let (Some(queue), true) = (queue, overlays.queue_ranks) {
        out.extend(ranks(frame, queue));
    }
    if let Some(overlay) = overlay {
        if overlays.quad_labels {
            out.extend(labels(frame, overlay));
        }
        if overlays.cache_state {
            out.extend(cache_state(frame, overlay));
        }
        if overlays.unresolved {
            out.extend(unresolved(frame, overlay));
        }
    }
    out
}

/// The summary readout at the figure's top left, on a backing: the one part of the overlay that is text, not a line.
pub fn paint_summary(
    painter: &egui::Painter,
    overlay: &QuadOverlay,
    window: Rect,
    placement: Placement,
    clip: Rect,
) {
    let ppp = painter.ctx().pixels_per_point();
    let texel = overlay
        .quads
        .iter()
        .map(|t| screen_rect(t.rect, window, placement))
        .find(|r| r.intersects(clip))
        .map_or(0.0, |r| r.width() / overlay.n as f32);
    let mut text = summary(overlay, texel, ppp);
    text.push('\n');
    text.push_str(&live_line(&overlay.live));
    text.push('\n');
    text.push_str(&frontier_line(&overlay.frontier));
    if let Some(stops) = stops_line(&overlay.stops) {
        text.push('\n');
        text.push_str(&stops);
    }
    let galley = painter.layout_no_wrap(text, FontId::monospace(12.0), Color32::WHITE);
    let at = clip.min;
    painter.rect_filled(
        Rect::from_min_size(at, galley.size()).expand(2.0),
        2.0,
        BACKING,
    );
    painter.galley(at, galley, Color32::WHITE);
}

/// The edges between the footprints `mask` holds and those it doesn't, the quad's outside not held, as runs merged
/// along each row and column boundary: `[[x₀, y₀], [x₁, y₁]]` in texel corners, `y` up from the bottom row. `mask` is
/// `n × n`, row by row from the bottom.
pub fn mask_edges(mask: &[bool], n: usize) -> Vec<[[usize; 2]; 2]> {
    let at = |x: usize, y: usize| mask[y * n + x];
    let mut out = Vec::new();
    // The boundary below row `j` (row `j − 1` under it), then the one left of column `i`.
    for j in 0..=n {
        let mut run: Option<usize> = None;
        for x in 0..=n {
            let edge = x < n && (j > 0 && at(x, j - 1)) != (j < n && at(x, j));
            match (edge, run) {
                (true, None) => run = Some(x),
                (false, Some(x0)) => {
                    out.push([[x0, j], [x, j]]);
                    run = None;
                }
                _ => {}
            }
        }
    }
    for i in 0..=n {
        let mut run: Option<usize> = None;
        for y in 0..=n {
            let edge = y < n && (i > 0 && at(i - 1, y)) != (i < n && at(i, y));
            match (edge, run) {
                (true, None) => run = Some(y),
                (false, Some(y0)) => {
                    out.push([[i, y0], [i, y]]);
                    run = None;
                }
                _ => {}
            }
        }
    }
    out
}

/// Unresolved: for each quad with a resolve, the outline of its footprints over `tau` or whose copies disagree on event
/// class, of those undetermined (exhausted among them), and of the seam-flagged, each in its ink.
pub fn unresolved(frame: &Frame, overlay: &QuadOverlay) -> Vec<Request> {
    let mut out = Vec::new();
    let n = overlay.n;
    for quad in &overlay.quads {
        let (Some(rect), Some(resolve)) = (
            frame.on_screen(quad.rect),
            overlay.resolves.get(&quad.address),
        ) else {
            continue;
        };
        if resolve.n != n {
            continue;
        }
        let corner = |[x, y]: [usize; 2]| {
            [
                f64::from(rect.min.x) + x as f64 / n as f64 * f64::from(rect.width()),
                f64::from(rect.max.y) - y as f64 / n as f64 * f64::from(rect.height()),
            ]
        };
        type Pick = fn(&engine::quadtree::resolve::Footprint) -> bool;
        let masks: [(Pick, [u8; 3]); 3] = [
            (|f| f.over_tau || f.disagree, UNRESOLVED_INK),
            (|f| f.undetermined, UNDETERMINED_INK),
            (|f| f.seam, SEAM_INK),
        ];
        for (pick, ink) in masks {
            let mask: Vec<bool> = resolve.footprints.iter().map(pick).collect();
            if !mask.contains(&true) {
                continue;
            }
            let Some(mut style) = frame.labelled(ink, 1.0) else {
                return Vec::new();
            };
            style.label.show = false;
            style.stroke.width = MASK_WIDTH;
            for [a, b] in mask_edges(&mask, n) {
                out.push(Request {
                    line: Polyline::open(vec![corner(a), corner(b)]),
                    style: style.clone(),
                    label: None,
                    text: None,
                });
            }
        }
    }
    out
}

/// The footprint under `pointer`, a screen position in points: its quad's address, its texel and its resolve.
pub fn footprint_at(
    overlay: &QuadOverlay,
    pointer: Pos2,
    window: Rect,
    placement: Placement,
) -> Option<(
    QuadAddress,
    [usize; 2],
    engine::quadtree::resolve::Footprint,
)> {
    overlay.quads.iter().find_map(|quad| {
        let rect = screen_rect(quad.rect, window, placement);
        if !rect.contains(pointer) {
            return None;
        }
        let resolve = overlay.resolves.get(&quad.address)?;
        let n = resolve.n;
        let along = |d: f32, size: f32| ((d / size * n as f32) as usize).min(n - 1);
        let x = along(pointer.x - rect.min.x, rect.width());
        let y = along(rect.max.y - pointer.y, rect.height());
        Some((quad.address, [x, y], *resolve.at(x, y)?))
    })
}

/// A value of the readout: `NaN` where it is one.
fn value(x: f64) -> String {
    if x.is_nan() {
        "NaN".to_owned()
    } else {
        format!("{x:.4}")
    }
}

/// The unresolved readout: the counts over the view's resolved quads, and the ensemble spread of the footprint under the
/// pointer, `at`, with its parts and its verdict.
pub fn resolve_readout(
    overlay: &QuadOverlay,
    at: Option<(
        QuadAddress,
        [usize; 2],
        engine::quadtree::resolve::Footprint,
    )>,
) -> String {
    let shown: Vec<_> = overlay
        .quads
        .iter()
        .filter_map(|q| overlay.resolves.get(&q.address))
        .collect();
    let sum = |f: fn(&engine::quadtree::resolve::Counts) -> u32| -> u32 {
        shown.iter().map(|r| f(&r.counts)).sum()
    };
    let waiting = overlay.quads.len() - shown.len();
    let copies = shown.first().map_or(0, |r| r.copies);
    let mut text = format!(
        "unresolved {} of {} footprints · over τ {} · classes disagree {} · undetermined {} · exhausted {} · no spread {} \
         · seam {} · untrusted {} · at the separation floor {} · drift-suspect {} · τ {} · E+1 = {}",
        sum(|c| c.unresolved),
        sum(|c| c.footprints),
        sum(|c| c.over_tau),
        sum(|c| c.disagree),
        sum(|c| c.undetermined),
        sum(|c| c.exhausted),
        sum(|c| c.unread),
        sum(|c| c.seam),
        sum(|c| c.untrusted),
        sum(|c| c.limited),
        sum(|c| c.suspect),
        overlay.tau,
        copies,
    );
    if !shown.is_empty() {
        // Read over the footprints shown, at whatever depth each is: the full fraction reads the deepest level. Don't
        // name a regime from it: a coarser level overstates the sea, so the word could be wrong on a shallow view.
        let sea = engine::quadtree::sea::sea_fraction(
            shown
                .iter()
                .flat_map(|r| r.footprints.iter().map(|p| p.ensemble_spread)),
            overlay.tau,
        );
        text.push_str(&format!(
            "\nsea_fraction(τ) of the footprints shown {} · Floor refused by trust in {} quads · balance-forced {} quads",
            value(sea),
            overlay.refused_by_trust,
            overlay.balance_forced,
        ));
    }
    if waiting > 0 {
        text.push_str(&format!(" · {waiting} quads not yet resolved"));
    }
    if let Some((address, [x, y], f)) = at {
        let winner = match f.winner {
            engine::quadtree::resolve::Winner::Shape => "shape",
            engine::quadtree::resolve::Winner::Event => "event",
        };
        let verdict = if f.seam {
            "seam"
        } else if f.exhausted {
            "exhausted: a finer step, never finer cells"
        } else if f.undetermined {
            "undetermined"
        } else if f.unresolved {
            "unresolved"
        } else {
            "resolved"
        };
        text.push_str(&format!(
            "\n{} texel ({x}, {y}): ensemble spread {} = max(shape {}, event {}), {winner} wins · error_ratio {}{}{}{} · {verdict}",
            address_label(address),
            value(f.ensemble_spread),
            value(f.spread_shape),
            value(f.spread_event),
            value(f.error_ratio),
            if f.untrusted { " untrusted" } else { "" },
            if f.limited { " · at the separation floor" } else { "" },
            if f.suspect { " · drift-suspect" } else { "" },
        ));
    }
    text
}

/// The readout's text laid out to wrap within `width`, its backing's margin kept inside: a counts line longer than the
/// figure is wide would run past its right edge, cut off.
pub fn readout_job(text: String, width: f32) -> egui::text::LayoutJob {
    egui::text::LayoutJob::simple(
        text,
        FontId::monospace(12.0),
        Color32::WHITE,
        (width - 4.0).max(1.0),
    )
}

/// The unresolved readout at the figure's bottom left, on a backing.
pub fn paint_resolve_readout(
    painter: &egui::Painter,
    overlay: &QuadOverlay,
    pointer: Option<Pos2>,
    window: Rect,
    placement: Placement,
    clip: Rect,
) {
    let at = pointer
        .filter(|p| clip.contains(*p))
        .and_then(|p| footprint_at(overlay, p, window, placement));
    let galley = painter.layout_job(readout_job(resolve_readout(overlay, at), clip.width()));
    let at = Pos2::new(clip.min.x, clip.max.y - galley.size().y);
    painter.rect_filled(
        Rect::from_min_size(at, galley.size()).expand(2.0),
        2.0,
        BACKING,
    );
    painter.galley(at, galley, Color32::WHITE);
}
