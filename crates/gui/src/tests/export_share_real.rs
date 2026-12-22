//! Export & share on the real engine: the image is the screen's figure, the sidecar travels in every carrier, and
//! loading any of them gives the view back. Each check also runs on an input it must reject, through `rejects_with`,
//! which also checks the failure is the one the check exists for.
//!
//! Pass criteria, written before the runs (the real side over the capture view's 8 × 8 CPU records, drawn at the
//! capture's 2160 × 1350 pixels, 1.5 pixels a point; lines hidden, no window open, so what egui paints over the figure is
//! the axes' labels alone):
//! - `export_equals_screen`: a 1× export, pxpack off, is the screen's figure clip rect pixel for pixel, all four
//!   bytes of every pixel, the axes' labels in the canvas beside the square included. On the capture's window the
//!   vertical strip is in the clip; on [`PORTRAIT`], where the square fills the canvas's width, the horizontal one, so
//!   both the turned and the level text are compared. Controls: the file without the labels; the file with the strip in
//!   the clip blanked; the export's clip shifted one pixel right; the export drawn into a viewport of its own size (the
//!   placement recomputed for it) instead of the window's, shifted.
//! - `export_ticks_and_titles`: the same, every byte, with the lines on (the ticks, their labels and the centred
//!   titles) and the lines the export leaves out off (contour sets, landmarks, equator, points, chart outline), on both
//!   windows. Control: the ends-only labels drawn instead.
//! - `export_text_sharp`: on both windows, at 2× and 4× the labels are laid out again at the export's scale, not the 1× text magnified.
//!   Over the clip outside the view square (grown by a point), a label pixel is one where the file differs from the same
//!   export without labels, a partial one a
//!   label pixel not the text's full colour (the label pixels' most common colour). With `I` and `P` their counts at
//!   1× and `I_k`, `P_k` at k×: `I_k ≥ k² I / 2` (the labels are there, at about k² their 1× area) and
//!   `P_k ≤ (k + k²) P / 2`, halfway between an edge one pixel wide at every scale (partials grow as the outline, k)
//!   and an edge k pixels wide (as the area, k²), an upscale's. Reported: `I_k / I`, `P_k / P`, and the labels' summed coverage at k× over 1× (k² for glyphs drawn whole). Controls at 2×: the
//!   file without labels; the 1× layout drawn at 2× (its glyphs magnified); the 1× file and its bare export upscaled
//!   nearest. The landscape window is 2000 × 1250 pixels, so its 4× fits the 8192 pixels a device draws by default.
//! - `export_waits_for_a_rendered_frame`: an export asked for before two frames that are laid out and never rendered
//!   (a headless step, a pass egui discards) is written by the next rendered frame, at the figure's size. Control: the
//!   job dropped with the unrendered frames, as a callback that took it would drop it, writes no file.
//! - `export_size`: a 2× export is exactly twice the clip rect's pixels each way. Reported, not gated: the share of
//!   its pixels `(2x, 2y)` equal to the 1× export's `(x, y)`.
//! - `png_pxpack_roundtrip`: a 1× export with pxpack on keeps every byte's upper seven bits of the pxpack-off export,
//!   reads back from its pixels, and the sidecar read equals the exported one field for field. Controls: the low bits
//!   zeroed, the chunk kept, reads from the chunk (not the pixels); the low bits zeroed and the chunk dropped reads "no
//!   embedded state".
//! - `state_share_roundtrip`: a view off every default it can be moved from (z₀, Fit, the debug view, an overlay, the
//!   playhead), saved as a snapshot file, as a share link and as a PNG, loads into a fresh app with its `SimConfig` and
//!   `RenderState` equal to the saved ones and F3's fill restored; the load is one undo entry, and one undo gives back
//!   the state before it. Control: a link with one digit of z₀ changed loads another state.
//! - `load_fill_undo`: a view saved in Fit and loaded into an app in Extend, and one saved in Extend loaded into Fit,
//!   take the saved fill; Undo gives back the app's own fill with its state, Redo the loaded one. Control: the fill a
//!   load leaves after Undo when it is set outside the load's entry (the loaded one) is not the app's own.
//! - `state_canonical_text`: `SimConfig`'s and `RenderState`'s text in the snapshot JSON and the decoded share link is
//!   byte-equal to `canonical::to_string`'s, and in the pxpack's inflated record `SimConfig`'s is, and `RenderState`'s
//!   to that text without the shipped nodes' sources. Control: serde_json's struct-order text is not
//!   in the snapshot.
//! - `export_pair_warning`: under Heggie × KDK the snapshot, the link and the PNG carry the occupant and the measured
//!   warning, and loading each says it; under Heggie × RK4 they carry the occupant and `"warning":null`. Control: a
//!   sidecar whose warning was dropped.
//! - `export_f3_fill`: an export in Fit holds `"f3_fill":"fit"`, in Extend `"extend"`, `RenderState`'s text the same in
//!   both, and loading restores the mode. Control: a snapshot without the field is refused.
//! - `export_tilt_map`: a view under Lean at τ = (30°, 20°) holds `"tilt_map":"lean"` in each carrier and reopens with
//!   the basis bit for bit. Control: the frame reopened under the default map differs.
//! - `png_partial_record`: a view with a custom node, exported at 48², 64² and 128²: the pixels hold the tiers the
//!   writer says, short of the custom source at each and of the view at 48²; the file reads whole from its chunk; the
//!   pixels alone read the same `SimConfig` and say what is missing, the playhead at the picture's horizon where the
//!   view is; a chunk of another `SimConfig` is not read for them. Control: the pixels alone checked as whole.
//! - `load_refuses_another_math_mode`: a link to the view as it stands but with fast math on is refused naming the math
//!   mode, so a view is never shown in a mode it was not made in. Control: the link in the figure's own mode loads.
//! - `load_refuses_an_older_view_by_name`: a view as the format before the collision radius held it, its collision group
//!   empty, is refused naming that format and this one, as a snapshot, in a PNG's pixels and in its chunk alone. Control:
//!   the same view under this format's name is refused for the missing field instead.
//! - `load_says_other_march_constants`: a record written under other march constants loads and says so; this build's says
//!   nothing. Control: the changed record checked as saying nothing.
//! - `png_other_march`: a PNG whose pixels and chunk hold one `SimConfig` under different march constants reads from its
//!   pixels, whole or partial, and says so where they are not this build's; partial pixels read from a chunk of their
//!   own constants. Control: the chunk alone, which says nothing of the constants the picture was drawn under.
//! - `present_real`: present mode's capture equals F3-hidden's, in Extend and in Fit. Control: present in Fit against
//!   F3 hidden in Extend.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use eframe::egui::{vec2, Key, Rect};
use engine::contract::canonical;
use engine::contract::render_state::{NodeId, NodeKind, Occupant, Overlays, RenderState};
use engine::contract::set_field::{Edit, RenderField, SetField, SimField};
use engine::contract::sim_config::{Integrator, Regularisation, Stepper, TiltMap};
use engine::contract::view_ui::F3Fill;
use engine::field::Cpu;

use super::support::{rejects_with, FORMAT};
use crate::app::App;
use crate::capture::{render_frame_on, PIXELS_PER_POINT, SIZE};
use crate::cli::real::open_capture;
use crate::headless::Headless;
use crate::layout::{Drawn, Layout, Placement};
use crate::real::RealCanvas;
use crate::share::{self, Carrier, Frame, Sidecar};
use crate::side::{EngineSide, RealSide};
use crate::windows::export::Act;

/// The field's samples each way: few, so every texel edge is a place a misaligned export would show.
const FIELD: [usize; 2] = [8, 8];

/// A window taller than wide, in pixels: the square fills the canvas's width, and the horizontal axis's strip lies in
/// the canvas under it.
const PORTRAIT: [u32; 2] = [1300, 2000];

struct Rig {
    app: App<RealSide>,
    h: Headless,
    canvas: Arc<RealCanvas>,
    /// The window, in pixels.
    size: [u32; 2],
}

fn rig() -> Rig {
    rig_at(SIZE)
}

/// The rig on a window `size` pixels in size.
fn rig_at(size: [u32; 2]) -> Rig {
    let (side, canvas) = open_capture(&Cpu, FIELD, None).expect("the real side");
    let mut app = App::new(side, FORMAT);
    app.lines.visible = false;
    let h = Headless::new(size, PIXELS_PER_POINT);
    let mut r = Rig {
        app,
        h,
        canvas,
        size,
    };
    settle(&mut r);
    r
}

/// Draws frames, each waiting for the field, until two in a row are the same picture: the planner refines over
/// several frames, and a check that draws the figure again must find the canvas the export drew.
fn settle(r: &mut Rig) {
    let mut last = Vec::new();
    for _ in 0..SETTLE_FRAMES {
        let shot = shoot(r);
        r.canvas.wait();
        if shot == last {
            return;
        }
        last = shot;
    }
    panic!("the picture still changes after {SETTLE_FRAMES} frames");
}

/// The most frames [`settle`] draws.
const SETTLE_FRAMES: usize = 24;

/// Runs and renders one frame of the rig at its window's size: the screen's pixels.
fn shoot(r: &mut Rig) -> Vec<u8> {
    let output = r.h.frame(&mut r.app, Vec::new());
    let primitives = r.h.ctx.tessellate(output.shapes, PIXELS_PER_POINT);
    let clear = crate::app::clear_colour(&r.h.ctx.global_style().visuals);
    crate::capture::render_at(r.canvas.as_ref(), &r.h.textures, &primitives, clear, r.size)
}

fn dir(name: &str) -> PathBuf {
    let d = crate::tests::scratch_path::unique(None, format!("principia-export-{name}"));
    std::fs::create_dir_all(&d).expect("a temp dir");
    d
}

/// The figure as the rig draws it, the layer shown: the layout and what is drawn of it.
fn drawn(r: &Rig) -> (Layout, Drawn) {
    let layout = Layout::with_splits(r.h.screen(), PIXELS_PER_POINT, &r.app.splits);
    let drawn = layout.drawn(true, r.app.view.f3_fill, PIXELS_PER_POINT);
    (layout, drawn)
}

/// The figure's frame on the window as the rig draws it, the layer shown.
fn frame(r: &Rig) -> Frame {
    let (layout, drawn) = drawn(r);
    Frame::of(layout.window, drawn.clip, PIXELS_PER_POINT)
}

/// `p`, a placement in a viewport over `window`, as one in a viewport over `clip`.
fn within(p: Placement, window: Rect, clip: Rect) -> Placement {
    let centre =
        window.center() + vec2(p.centre[0] * window.width(), -p.centre[1] * window.height()) / 2.0;
    let size = vec2(p.half[0] * window.width(), p.half[1] * window.height());
    Placement::of(Rect::from_center_size(centre, size), clip)
}

/// Asks for a PNG export and runs the frame that draws it; the screen's capture of that frame and the file written.
fn export(r: &mut Rig, path: &Path, multiple: u32, pxpack: bool) -> Vec<u8> {
    r.app.pending_png = Some(Act::SavePng {
        path: path.to_owned(),
        multiple,
        pxpack,
        wgsl: false,
    });
    let shot = shoot(r);
    r.app.collect_png_note();
    assert!(
        r.app
            .windows
            .export
            .note
            .as_deref()
            .is_some_and(|n| n.starts_with("wrote")),
        "the export's note: {:?}",
        r.app.windows.export.note
    );
    shot
}

/// A PNG's RGBA pixels and size.
fn decode(path: &Path) -> (Vec<u8>, [u32; 2]) {
    let file = std::fs::File::open(path).expect("the PNG");
    let mut reader = png::Decoder::new(std::io::BufReader::new(file))
        .read_info()
        .expect("a PNG");
    let mut data = vec![0; reader.output_buffer_size().expect("a size")];
    let info = reader.next_frame(&mut data).expect("a frame");
    assert_eq!(
        (info.color_type, info.bit_depth),
        (png::ColorType::Rgba, png::BitDepth::Eight)
    );
    data.truncate(info.buffer_size());
    (data, [info.width, info.height])
}

/// The pixels of `rgba`, a capture of the rig's window, inside `clip`.
fn crop(r: &Rig, rgba: &[u8], clip: [u32; 4]) -> Vec<u8> {
    let [x0, y0, x1, y1] = clip.map(|v| v as usize);
    let row = r.size[0] as usize * 4;
    (y0..y1)
        .flat_map(|y| rgba[y * row + x0 * 4..y * row + x1 * 4].iter().copied())
        .collect()
}

fn check_equal(export: &[u8], screen: &[u8]) {
    assert_eq!(export.len(), screen.len(), "the export's size");
    let differ = export
        .chunks(4)
        .zip(screen.chunks(4))
        .filter(|(a, b)| a != b)
        .count();
    assert_eq!(differ, 0, "pixels of the export not the screen's");
}

/// The axes' overlay of an export at `multiple`, as the app lays it out for the rig's frame.
fn overlay(r: &Rig, multiple: u32) -> share::Overlay {
    let (layout, shown) = drawn(r);
    r.app
        .export_overlay(&r.h.ctx, &layout, shown.clip, multiple)
}

/// The figure drawn as the export draws it, at `multiple`, with `overlay` over it.
fn figure(r: &mut Rig, f: Frame, multiple: u32, overlay: &share::Overlay) -> Vec<u8> {
    let (_, shown) = drawn(r);
    let canvas = r.app.side().figure(shown.placement).expect("the canvas");
    let clear = crate::app::clear_colour(&r.h.ctx.global_style().visuals).to_array();
    share::read_figure(canvas.as_ref(), FORMAT, f, multiple, clear, overlay)
        .expect("drawn")
        .bytes
}

/// `rgba`, a 1× capture of `clip`, with the pixels inside `rect` (points) blanked.
fn blanked(rgba: &[u8], clip: [u32; 4], rect: Rect) -> Vec<u8> {
    let width = (clip[2] - clip[0]) as usize;
    let mut out = rgba.to_vec();
    for (i, px) in out.chunks_mut(4).enumerate() {
        let at = eframe::egui::pos2(
            (clip[0] as usize + i % width) as f32 + 0.5,
            (clip[1] as usize + i / width) as f32 + 0.5,
        ) / PIXELS_PER_POINT;
        if rect.contains(at) {
            px.fill(0);
        }
    }
    out
}

/// The strip of the axes that lies in the canvas on the rig's window: the vertical one where the canvas is wider than
/// the square, the horizontal one where it is taller.
fn strip_in_clip(r: &Rig) -> Rect {
    let (layout, shown) = drawn(r);
    let (square, _) = crate::explore::axis_labels::figure_in(layout.figure, layout.field);
    let (strip_x, strip_y) = crate::explore::axis_labels::strips(square);
    if shown.clip.contains_rect(strip_x) {
        strip_x
    } else {
        strip_y
    }
}

/// Exports the rig's figure at 1× and checks it against the screen, every byte, with the controls: `what` names the
/// window, `ticks` whether the lines (ticks and titles) are on.
fn check_against_screen(r: &mut Rig, what: &str, ticks: bool) {
    let d = dir("equal");
    let path = d.join("one.png");
    let screen = export(r, &path, 1, false);
    let f = frame(r);
    let (png, size) = decode(&path);
    assert_eq!(size, f.size(1));
    let screen = crop(r, &screen, f.clip);
    check_equal(&png, &screen);
    let bare = figure(r, f, 1, &share::Overlay::default());
    let (ink, partial) = ink(&beside(r, &png, f, 1), &beside(r, &bare, f, 1));
    eprintln!(
        "{what}: {} × {} pixels compared, clip {:?}; {ink} of them the axes' labels ({partial} partial)",
        size[0], size[1], f.clip
    );
    // The control's bug: the figure alone, the labels missing from the file.
    rejects_with("an export without the labels", "not the screen's", || {
        check_equal(&bare, &screen)
    });
    if ticks {
        // The control's bug: the ends-only labels, the layout with the lines off, drawn instead of the ticks and titles.
        r.app.lines.axes.ends_only = true;
        let ends = overlay(r, 1);
        r.app.lines.axes.ends_only = false;
        let wrong = figure(r, f, 1, &ends);
        rejects_with("the ends-only labels", "not the screen's", || {
            check_equal(&wrong, &screen)
        });
        return;
    }
    // The control's bug: the strip in the clip, where the labels stand, left out of the file.
    let strip = strip_in_clip(r);
    rejects_with("an export without its strip", "not the screen's", || {
        check_equal(&blanked(&png, f.clip, strip), &screen)
    });
    let labels = overlay(r, 1);
    // The control's bug: the clip one pixel to the right.
    let shifted = Frame {
        clip: [f.clip[0] + 1, f.clip[1], f.clip[2] + 1, f.clip[3]],
        ..f
    };
    let moved = figure(r, shifted, 1, &labels);
    rejects_with("an export shifted a pixel", "not the screen's", || {
        check_equal(&moved, &screen)
    });
    // The control's bug: the export's own viewport, the placement recomputed for the clip rect.
    let (layout, shown) = drawn(r);
    let own = Frame {
        window: f.size(1),
        clip: [0, 0, f.size(1)[0], f.size(1)[1]],
    };
    let placement = within(shown.placement, layout.window, shown.clip);
    let canvas = r.app.side().figure(placement).expect("the canvas");
    let clear = crate::app::clear_colour(&r.h.ctx.global_style().visuals).to_array();
    let replaced =
        share::read_figure(canvas.as_ref(), FORMAT, own, 1, clear, &labels).expect("drawn");
    rejects_with(
        "an export in a viewport of its own",
        "not the screen's",
        || check_equal(&replaced.bytes, &screen),
    );
}

#[test]
fn export_equals_screen() {
    check_against_screen(&mut rig(), "export_equals_screen, landscape", false);
    check_against_screen(
        &mut rig_at(PORTRAIT),
        "export_equals_screen, portrait",
        false,
    );
}

/// The rig with the ticks and titles on and the lines the export leaves out off.
fn with_ticks(r: &mut Rig) {
    r.app.lines.visible = true;
    r.app.lines.axes.ends_only = false;
    r.app.lines.sets.clear();
    r.app.lines.landmarks = false;
    r.app.lines.equator = false;
    r.app.lines.points.show = false;
    let overlays = Overlays {
        chart_outline: false,
        ..r.app.snapshot().render.overlays.clone()
    };
    r.app.set_field(SetField {
        edit: Edit::Render(RenderField::Overlays(overlays)),
        no_history: false,
    });
    settle(r);
}

#[test]
fn export_ticks_and_titles() {
    for (what, size) in [("landscape", SIZE), ("portrait", PORTRAIT)] {
        let mut r = rig_at(size);
        with_ticks(&mut r);
        check_against_screen(&mut r, &format!("export_ticks_and_titles, {what}"), true);
    }
}

/// The label pixels of `file` against `bare`, the same export without labels, and the partial ones among them: label
/// pixels not the most common label colour, the text's full one.
fn ink(file: &[u8], bare: &[u8]) -> (usize, usize) {
    assert_eq!(file.len(), bare.len(), "the bare export's size");
    let mut colours = std::collections::HashMap::<&[u8], usize>::new();
    let labels: Vec<&[u8]> = file
        .chunks(4)
        .zip(bare.chunks(4))
        .filter(|(a, b)| a != b)
        .map(|(a, _)| a)
        .collect();
    for px in &labels {
        *colours.entry(px).or_default() += 1;
    }
    let full = colours.iter().max_by_key(|(_, n)| **n).map(|(c, _)| *c);
    let partial = labels.iter().filter(|px| Some(**px) != full).count();
    (labels.len(), partial)
}

/// `(I_k, P_k)` of a k× file against `(I, P)` of the 1× one, as `export_text_sharp` reads them.
fn check_sharp(k: u32, one: (usize, usize), at_k: (usize, usize)) {
    let (k2, (i, p), (ik, pk)) = (k as usize * k as usize, one, at_k);
    assert!(i > 0 && p > 0, "no labels in the 1× file: {one:?}");
    assert!(
        2 * ik >= k2 * i,
        "the labels at {k}×: {ik} pixels against {i} at 1×"
    );
    assert!(
        2 * pk <= (k as usize + k2) * p,
        "the labels' edges at {k}×: {pk} partial pixels against {p} at 1×"
    );
}

/// `rgba`, an export of frame `f` at `multiple`, with the view square, grown by a point, blanked: what is left is the
/// labels' room. Don't measure the labels against a bare export over the square: the test's own draw of the canvas
/// there can differ from the app's (on the portrait window, measured, by one row of texels).
fn beside(r: &Rig, rgba: &[u8], f: Frame, multiple: u32) -> Vec<u8> {
    let (layout, _) = drawn(r);
    let (square, _) = crate::explore::axis_labels::figure_in(layout.figure, layout.field);
    let square = square.expand(1.0);
    let width = (f.size(multiple)[0]) as usize;
    let scale = PIXELS_PER_POINT * multiple as f32;
    let mut out = rgba.to_vec();
    for (i, px) in out.chunks_mut(4).enumerate() {
        let at = eframe::egui::pos2(
            (f.clip[0] * multiple) as f32 + (i % width) as f32 + 0.5,
            (f.clip[1] * multiple) as f32 + (i / width) as f32 + 0.5,
        ) / scale;
        if square.contains(at) {
            px.fill(0);
        }
    }
    out
}

/// The labels' coverage summed over `file` against `bare`: each pixel's largest channel step from the bare export, as a
/// share of the largest over all pixels.
fn mass(file: &[u8], bare: &[u8]) -> f64 {
    let steps: Vec<f64> = file
        .chunks(4)
        .zip(bare.chunks(4))
        .map(|(a, b)| {
            (0..3)
                .map(|c| (f64::from(a[c]) - f64::from(b[c])).abs())
                .fold(0.0, f64::max)
        })
        .collect();
    let full = steps.iter().copied().fold(0.0, f64::max);
    steps.iter().sum::<f64>() / full
}

/// `rgba`, an image `w` pixels wide, upscaled `k` times by repeating each pixel.
fn nearest(rgba: &[u8], w: usize, k: usize) -> Vec<u8> {
    let rows: Vec<&[u8]> = rgba.chunks(w * 4).collect();
    rows.iter()
        .flat_map(|row| {
            let wide: Vec<u8> = row
                .chunks(4)
                .flat_map(|px| std::iter::repeat_n(px, k).flatten().copied())
                .collect();
            std::iter::repeat_n(wide, k).flatten()
        })
        .collect()
}

/// `export_text_sharp`'s window, in pixels: its 4× fits the 8192 pixels a device draws by default.
const SHARP_WINDOW: [u32; 2] = [2000, 1250];

/// `export_text_sharp` on `r`'s window, `what` naming it.
fn check_text_sharp(r: &mut Rig, what: &str) {
    let r = &mut *r;
    let d = dir("sharp");
    let path = d.join("one.png");
    let _ = export(r, &path, 1, false);
    let f = frame(r);
    let (png, _) = decode(&path);
    let again = figure(r, f, 1, &overlay(r, 1));
    eprintln!(
        "{what}: the test's redraw of the 1× file differs from the app's at {} pixels",
        png.chunks(4)
            .zip(again.chunks(4))
            .filter(|(a, b)| a != b)
            .count()
    );
    let png = beside(r, &png, f, 1);
    let bare1 = figure(r, f, 1, &share::Overlay::default());
    let bare1 = beside(r, &bare1, f, 1);
    let one = ink(&png, &bare1);
    for k in [2, 4] {
        let path = d.join(format!("x{k}.png"));
        let _ = export(r, &path, k, false);
        let (file, size) = decode(&path);
        assert_eq!(size, f.size(k));
        let file = beside(r, &file, f, k);
        let bare = figure(r, f, k, &share::Overlay::default());
        let bare = beside(r, &bare, f, k);
        let at_k = ink(&file, &bare);
        eprintln!(
            "{what}: {k}×: {} label pixels, {} partial; 1×: {} and {}; I_k / I = {:.3} (≥ {:.1}), P_k / P = {:.3} (≤ {:.1})",
            at_k.0,
            at_k.1,
            one.0,
            one.1,
            at_k.0 as f64 / one.0 as f64,
            f64::from(k * k) / 2.0,
            at_k.1 as f64 / one.1 as f64,
            f64::from(k + k * k) / 2.0
        );
        eprintln!(
            "{what}: {k}×: ink mass {:.1} against {:.1} at 1×, ratio {:.3}",
            mass(&file, &bare),
            mass(&png, &bare1),
            mass(&file, &bare) / mass(&png, &bare1)
        );
        check_sharp(k, one, at_k);
        if k != 2 {
            continue;
        }
        // The control's bug: the labels missing from the file.
        rejects_with("a 2× file without labels", "the labels at 2×", || {
            check_sharp(k, one, ink(&bare, &bare))
        });
        // The control's bug: the 1× layout drawn at 2×, its glyphs magnified.
        let magnified = share::Overlay {
            pixels_per_point: PIXELS_PER_POINT * k as f32,
            ..overlay(r, 1)
        };
        let up = figure(r, f, k, &magnified);
        let up = ink(&beside(r, &up, f, k), &bare);
        eprintln!("{what}: control, the 1× layout at 2×: {up:?}");
        rejects_with(
            "the 1× layout magnified",
            "the labels' edges at 2×",
            || check_sharp(k, one, up),
        );
        // The control's bug: the 1× file upscaled.
        let w = f.size(1)[0] as usize;
        let upscaled = ink(&nearest(&png, w, 2), &nearest(&bare1, w, 2));
        eprintln!("{what}: control, the 1× file upscaled: {upscaled:?}");
        rejects_with("the 1× file upscaled", "the labels' edges at 2×", || {
            check_sharp(k, one, upscaled)
        });
    }
}

#[test]
fn export_text_sharp() {
    // The capture's window at 4× is wider than the 8192 pixels a device draws by default.
    check_text_sharp(&mut rig_at(SHARP_WINDOW), "export_text_sharp, landscape");
    check_text_sharp(&mut rig_at(PORTRAIT), "export_text_sharp, portrait");
}

/// Asks for a 1× export to `path`, lays out two frames that are never rendered, `lost` dropping the job as their
/// callbacks would, then renders one; the file's size, or why there is none.
fn export_after_unrendered(r: &mut Rig, path: &Path, lost: bool) -> Result<[u32; 2], String> {
    r.app.windows.export.note = None;
    r.app.pending_png = Some(Act::SavePng {
        path: path.to_owned(),
        multiple: 1,
        pxpack: false,
        wgsl: false,
    });
    for _ in 0..2 {
        let _ = r.h.frame(&mut r.app, Vec::new());
    }
    if path.exists() {
        return Err("written before a frame was rendered".to_owned());
    }
    if lost {
        r.app.png.lock().expect("the slot").job = None;
    }
    let _ = render_frame_on(r.canvas.as_ref(), &mut r.app, &mut r.h);
    r.app.collect_png_note();
    if !path.exists() {
        return Err(format!(
            "no file; the note: {:?}",
            r.app.windows.export.note
        ));
    }
    Ok(decode(path).1)
}

#[test]
fn export_waits_for_a_rendered_frame() {
    let mut r = rig();
    let d = dir("waits");
    let check = |r: &mut Rig, path: &Path, lost: bool| {
        let size = export_after_unrendered(r, path, lost).expect("the export written");
        assert_eq!(size, frame(r).size(1), "the export's size");
    };
    check(&mut r, &d.join("kept.png"), false);
    rejects_with(
        "a job dropped with the frames that were not rendered",
        "the export written",
        || check(&mut r, &d.join("lost.png"), true),
    );
}

#[test]
fn export_size() {
    let mut r = rig();
    let d = dir("size");
    let (one, two) = (d.join("one.png"), d.join("two.png"));
    let _ = export(&mut r, &one, 1, false);
    let _ = export(&mut r, &two, 2, false);
    let f = frame(&r);
    let check = |path: &Path, multiple: u32| {
        assert_eq!(
            decode(path).1,
            f.size(multiple),
            "the file's size against {multiple}× the window's"
        )
    };
    check(&one, 1);
    check(&two, 2);
    rejects_with(
        "a 2× export read as 1×",
        "the file's size against 1×",
        || check(&two, 1),
    );
    let ((a, [w, _]), (b, [w2, h2])) = (decode(&one), decode(&two));
    let same = (0..h2 / 2)
        .flat_map(|y| (0..w2 / 2).map(move |x| (x, y)))
        .filter(|&(x, y)| {
            let at = |v: &[u8], w: u32, x: u32, y: u32| {
                let i = ((y * w + x) * 4) as usize;
                v[i..i + 4].to_vec()
            };
            at(&a, w, x, y) == at(&b, w2, 2 * x, 2 * y)
        })
        .count();
    eprintln!(
        "export_size: 2× is {w2} × {h2}; {same} of {} pixels (2x, 2y) equal the 1× pixel (x, y)",
        (w2 / 2) * (h2 / 2)
    );
}

/// The PNG of `rgba` at `size` with no chunk: the pixels alone.
fn bare_png(rgba: &[u8], [w, h]: [u32; 2]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, w, h);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder
        .write_header()
        .and_then(|mut w| w.write_image_data(rgba))
        .expect("a PNG");
    out
}

#[test]
fn png_pxpack_roundtrip() {
    let mut r = rig();
    let d = dir("pxpack");
    let (off, on) = (d.join("off.png"), d.join("on.png"));
    let _ = export(&mut r, &off, 1, false);
    let _ = export(&mut r, &on, 1, true);
    let note = r.app.windows.export.note.clone().unwrap_or_default();
    eprintln!("png_pxpack_roundtrip: {note}");
    let ((plain, size), (packed, _)) = (decode(&off), decode(&on));
    let high = |v: &[u8]| v.iter().map(|b| b >> 1).collect::<Vec<_>>();
    let only_low =
        |a: &[u8], b: &[u8]| assert!(high(a) == high(b), "pxpack changed more than the low bits");
    only_low(&plain, &packed);
    // The control's bug: a carrier that also touched bit 1 of one byte.
    let mut wider = packed.clone();
    wider[0] ^= 2;
    rejects_with("bit 1 changed too", "more than the low bits", || {
        only_low(&plain, &wider)
    });
    let lows = plain.iter().zip(&packed).filter(|(a, b)| a != b).count();
    eprintln!(
        "png_pxpack_roundtrip: {lows} of {} bytes differ, each in its low bit",
        plain.len()
    );
    let want = Sidecar::of(
        &r.app.snapshot().sim,
        &r.app.snapshot().render,
        r.app.view.f3_fill,
    );
    let check = |bytes: &[u8], carrier: Carrier| {
        let (got, from) = share::read_png(bytes).expect("a sidecar");
        assert_eq!(from, carrier, "the carrier read");
        assert!(got == want, "the sidecar read is not the one exported");
    };
    check(&std::fs::read(&on).expect("the PNG"), Carrier::Pixels);
    // The controls' bug: the low bits lost, as a resampling or a lossy re-encode loses them.
    let zeroed: Vec<u8> = packed.iter().map(|b| b & !1).collect();
    let image = engine::render::headless::Image {
        width: size[0],
        height: size[1],
        format: wgpu::TextureFormat::Rgba8Unorm,
        bytes: zeroed.clone(),
    };
    let mut chunk_only = Vec::new();
    share::write_png(&image, &want, false, None, &mut chunk_only).expect("written");
    rejects_with(
        "the low bits lost, the chunk kept",
        "the carrier read",
        || check(&chunk_only, Carrier::Pixels),
    );
    check(&chunk_only, Carrier::Chunk);
    let bare = bare_png(&zeroed, size);
    rejects_with(
        "the low bits lost, the chunk dropped",
        "no embedded state",
        || check(&bare, Carrier::Pixels),
    );
}

/// A grey `side`² image's PNG with `sidecar` in its pixels and its chunk; what the pixels got.
fn small_png(sidecar: &Sidecar, side: u32) -> (Vec<u8>, engine::render::embed::tiers::Embedded) {
    let image = engine::render::headless::Image {
        width: side,
        height: side,
        format: wgpu::TextureFormat::Rgba8Unorm,
        bytes: vec![128; (side * side * 4) as usize],
    };
    let mut png = Vec::new();
    let wrote = share::write_png(&image, sidecar, true, None, &mut png).expect("written");
    let engine::render::embed::png::PixelEmbed::Embedded(e) = wrote else {
        panic!("{side}²: {wrote:?}");
    };
    (png, e)
}

/// Adds a custom node too long for a small image's pixels: a comment of noise, so it does not deflate to nothing.
fn add_noisy_node(render: &mut RenderState) -> NodeId {
    let noise: String = (0..12_000)
        .map(|i| char::from(b'a' + (crate::defaults::hash(f64::from(i)) * 26.0) as u8))
        .collect();
    let source = format!("// {noise}\nfn value(ctx: Ctx) -> f32 {{ return 1.0; }}\n");
    render
        .stain_graph
        .add(NodeKind::Map, Occupant::Custom(source))
        .expect("a node")
}

#[test]
fn png_partial_record() {
    use engine::render::embed::tiers::Tier;
    let r = rig();
    let (mut sim, mut render) = (
        r.app.snapshot().sim.clone(),
        r.app.snapshot().render.clone(),
    );
    sim.horizon.t = 12.5;
    let id = add_noisy_node(&mut render);
    let want = Sidecar::of(&sim, &render, F3Fill::Fit);
    let mut partial_views = 0;
    // 48² is too small for the view (864 B), so its record holds less.
    for side in [48, 64, 128] {
        let (png, wrote) = small_png(&want, side);
        println!("png_partial_record: {side}²: {wrote}");
        assert_eq!(wrote.had, Tier::Source);
        assert!(wrote.held < Tier::Source, "{side}² holds {wrote}");
        let (whole, from) = share::read_png(&png).expect("a sidecar");
        assert_eq!(from, Carrier::Chunk);
        assert!(whole == want, "the chunk's view is not the one exported");

        let mut reader = png::Decoder::new(std::io::Cursor::new(&png))
            .read_info()
            .unwrap();
        let mut rgba = vec![0; reader.output_buffer_size().unwrap()];
        reader.next_frame(&mut rgba).unwrap();
        let (alone, from) = share::read_png(&bare_png(&rgba, [side, side])).expect("a sidecar");
        assert_eq!(from, Carrier::Pixels);
        assert_eq!(alone.sim, want.sim, "the physics from the pixels");
        let whole = |s: &Sidecar| assert!(s.notes.is_empty(), "{side}² says {:?}", s.notes);
        rejects_with("the pixels alone read as whole", "² says", || {
            whole(&alone)
        });
        let at_horizon = |t: f64| assert_eq!(t, 12.5, "{side}²'s playhead without a view");
        if wrote.held < Tier::View {
            partial_views += 1;
            at_horizon(alone.render.playhead.t);
            rejects_with(
                "the start view's playhead",
                "playhead without a view",
                || at_horizon(crate::real::start().1.playhead.t),
            );
        }
        if wrote.held >= Tier::Colour {
            let node = alone.render.stain_graph.nodes().find(|n| n.id == id);
            assert_eq!(node.unwrap().occupant, Occupant::None, "the custom node");
            assert_eq!(
                alone.render.stain_graph.nodes().count(),
                render.stain_graph.nodes().count()
            );
        }

        // The pixels of this view beside the chunk of another.
        let mut other = want.clone();
        other.sim.plane.z0[0] += 0.125;
        let mut mixed = Vec::new();
        let image = engine::render::headless::Image {
            width: side,
            height: side,
            format: wgpu::TextureFormat::Rgba8Unorm,
            bytes: rgba,
        };
        share::write_png(&image, &other, false, None, &mut mixed).expect("written");
        let (got, from) = share::read_png(&mixed).expect("a sidecar");
        assert_eq!(from, Carrier::Pixels, "another picture's chunk is read");
        assert_eq!(got.sim, want.sim);
    }
    assert!(partial_views > 0, "no size left the view out");
}

/// Moves the rig's view off every default the test can reach: z₀, the debug view, an overlay, the playhead and Fit.
fn moved(r: &mut Rig) {
    let mut z0 = r.app.snapshot().sim.plane.z0;
    z0[0] += 0.125;
    for edit in [
        Edit::Sim(SimField::Z0(z0)),
        Edit::Render(RenderField::DebugView(true)),
        Edit::Render(RenderField::Overlays(Overlays {
            chart_outline: true,
            ..Overlays::default()
        })),
        Edit::Render(RenderField::Playhead(
            engine::contract::render_state::Playhead { t: 3.5 },
        )),
    ] {
        r.app.set_field(SetField {
            edit,
            no_history: false,
        });
    }
    r.app.view.f3_fill = F3Fill::Fit;
    let _ = r.h.frame(&mut r.app, Vec::new());
}

/// Loads `from` into `r` and runs the frames that read it: the load's note.
fn load(r: &mut Rig, from: &str) -> String {
    let note = r.app.load(from).expect("loaded");
    let _ = r.h.frame(&mut r.app, Vec::new());
    let _ = r.h.frame(&mut r.app, Vec::new());
    note
}

fn state_of(r: &Rig) -> (String, String, F3Fill) {
    let s = r.app.snapshot();
    (
        canonical::to_string(&s.sim).expect("canonical"),
        canonical::to_string(&s.render).expect("canonical"),
        r.app.view.f3_fill,
    )
}

#[test]
fn state_share_roundtrip() {
    let mut from = rig();
    moved(&mut from);
    let saved = state_of(&from);
    let d = dir("state");
    let file = d.join("view.json");
    from.app.act_export(Act::SaveSnapshot(file.clone()));
    let png = d.join("view.png");
    let _ = export(&mut from, &png, 1, true);
    let link = Sidecar::of(
        &from.app.snapshot().sim,
        &from.app.snapshot().render,
        from.app.view.f3_fill,
    )
    .link()
    .expect("a link");
    for source in [
        file.display().to_string(),
        link.clone(),
        png.display().to_string(),
    ] {
        let mut to = rig();
        let before = state_of(&to);
        let depth = to.app.snapshot().history.undo_depth;
        let note = load(&mut to, &source);
        eprintln!("state_share_roundtrip: {note}");
        assert!(state_of(&to) == saved, "{source}: not the state saved");
        assert_eq!(
            to.app.snapshot().history.undo_depth,
            depth + 1,
            "one undo entry"
        );
        to.app.undo();
        let _ = to.h.frame(&mut to.app, Vec::new());
        assert!(state_of(&to) == before, "undo restores");
    }
    // The control's bug: one digit of z₀ changed on the way.
    let z0 = canonical::to_string(&from.app.snapshot().sim.plane.z0).expect("canonical");
    let bent = Sidecar::from_link(&link)
        .expect("a link")
        .to_json()
        .expect("json")
        .replacen(&z0, &z0.replacen("0.125", "0.25", 1), 1);
    assert_ne!(
        bent,
        Sidecar::from_link(&link).unwrap().to_json().unwrap(),
        "the control changes the link"
    );
    let bent = format!("{}{}", share::LINK_PREFIX, share::percent_encode(&bent));
    rejects_with(
        "a link with one digit changed",
        "not the state saved",
        || {
            let mut to = rig();
            let _ = load(&mut to, &bent);
            assert!(state_of(&to) == saved, "not the state saved");
        },
    );
}

/// `json`'s `key`'s value is exactly `text`.
fn check_holds(json: &str, key: &str, text: &str) {
    assert!(
        json.contains(&format!("\"{key}\":{text}")),
        "the {key} text is not the canonical serialisation"
    );
}

/// The fill after a load, after its undo and after the redo, in an app at `start` loading a view saved at `saved`.
fn fills_through_undo(saved: F3Fill, start: F3Fill) -> [(String, String, F3Fill); 4] {
    let mut from = rig();
    moved(&mut from);
    from.app.view.f3_fill = saved;
    let link = Sidecar::of(&from.app.snapshot().sim, &from.app.snapshot().render, saved)
        .link()
        .expect("a link");
    let mut to = rig();
    to.app.view.f3_fill = start;
    let before = state_of(&to);
    let _ = load(&mut to, &link);
    let loaded = state_of(&to);
    to.app.undo();
    let _ = to.h.frame(&mut to.app, Vec::new());
    let undone = state_of(&to);
    to.app.redo();
    let _ = to.h.frame(&mut to.app, Vec::new());
    [before, loaded, undone, state_of(&to)]
}

/// The fills through a load, its undo and redo are the saved, the app's own and the saved again.
fn check_fills(states: &[(String, String, F3Fill); 4], saved: F3Fill) {
    let [before, loaded, undone, redone] = states;
    assert_eq!(loaded.2, saved, "the loaded fill");
    assert!(undone == before, "undo restores the fill with the state");
    assert!(
        redone == loaded,
        "redo restores the loaded fill with the state"
    );
}

#[test]
fn load_fill_undo() {
    for (saved, start) in [(F3Fill::Fit, F3Fill::Extend), (F3Fill::Extend, F3Fill::Fit)] {
        let states = fills_through_undo(saved, start);
        check_fills(&states, saved);
        // The control's bug: the fill set outside the load's entry stays loaded after Undo.
        let [before, loaded, undone, redone] = states.clone();
        let kept = (undone.0, undone.1, loaded.2);
        rejects_with(
            "a fill the load set outside its history entry",
            "undo restores the fill with the state",
            || {
                check_fills(
                    &[before.clone(), loaded.clone(), kept.clone(), redone.clone()],
                    saved,
                )
            },
        );
    }
}

#[test]
fn state_canonical_text() {
    let mut r = rig();
    moved(&mut r);
    let s = r.app.snapshot().clone();
    let (sim, render) = (
        canonical::to_string(&s.sim).unwrap(),
        canonical::to_string(&s.render).unwrap(),
    );
    let sidecar = Sidecar::of(&s.sim, &s.render, r.app.view.f3_fill);
    let json = sidecar.to_json().unwrap();
    let linked = share::link_snapshot(&sidecar.link().unwrap()).unwrap();
    let d = dir("canonical");
    let path = d.join("view.png");
    let _ = export(&mut r, &path, 1, true);
    let found = engine::render::embed::png::read_png(&std::fs::read(&path).unwrap()).unwrap();
    let engine::render::embed::reader::Outcome::Recovered(rec) = found.pixels else {
        panic!("no record in the pixels");
    };
    let packed =
        String::from_utf8(engine::render::embed::png::inflate(&rec.record).unwrap()).unwrap();
    for text in [&json, &linked] {
        check_holds(text, "sim", &sim);
        check_holds(text, "render", &render);
    }
    let mut by_hash: serde_json::Value = serde_json::from_str(&render).unwrap();
    for node in by_hash["stain_graph"]["nodes"].as_array_mut().unwrap() {
        if let Some(shader) = node.pointer_mut("/occupant/shader") {
            shader.as_object_mut().unwrap().remove("source");
        }
    }
    check_holds(&packed, "sim", &sim);
    check_holds(
        &packed,
        "render",
        &canonical::json_to_string(&by_hash).unwrap(),
    );
    // The control's bug: the text serde_json writes in the structs' field order.
    let plain = serde_json::to_string(&s.sim).unwrap();
    assert_ne!(plain, sim, "the control differs from the canonical text");
    rejects_with(
        "the struct-order text",
        "not the canonical serialisation",
        || check_holds(&json, "sim", &plain),
    );
}

/// Checks `json` carries `integrator`'s occupant and `warning`, as JSON.
fn check_carries(json: &str, integrator: Integrator, warning: Option<&str>) {
    check_holds(json, "warning", &canonical::to_string(&warning).unwrap());
    assert!(
        json.contains(&format!(
            "\"integrator\":{}",
            canonical::to_string(&integrator).unwrap()
        )),
        "no occupant"
    );
}

#[test]
fn export_pair_warning() {
    let kdk = Integrator {
        regularisation: Regularisation::Heggie,
        stepper: Stepper::Kdk,
    };
    let rk4 = Integrator {
        stepper: Stepper::Rk4,
        ..kdk
    };
    let measured =
        engine::field::occupant::warning(kdk).expect("Heggie × KDK is measured not to work");
    assert_eq!(engine::field::occupant::warning(rk4), None);
    let d = dir("warning");
    for (integrator, warning) in [(kdk, Some(measured)), (rk4, None)] {
        let mut r = rig();
        r.app.set_field(SetField {
            edit: Edit::Sim(SimField::Integrator(integrator)),
            no_history: false,
        });
        let _ = r.h.frame(&mut r.app, Vec::new());
        let s = r.app.snapshot().clone();
        let sidecar = Sidecar::of(&s.sim, &s.render, r.app.view.f3_fill);
        let png = d.join(format!("{:?}.png", integrator.stepper));
        let _ = export(&mut r, &png, 1, true);
        let found = engine::render::embed::png::read_png(&std::fs::read(&png).unwrap()).unwrap();
        let Some(Ok((_, chunk))) = found.text else {
            panic!("no chunk");
        };
        let link = sidecar.link().unwrap();
        for json in [
            sidecar.to_json().unwrap(),
            share::link_snapshot(&link).unwrap(),
            String::from_utf8(chunk).unwrap(),
        ] {
            check_carries(&json, integrator, warning);
        }
        let mut to = rig();
        for from in [link, png.display().to_string()] {
            let note = load(&mut to, &from);
            assert_eq!(
                note.contains(measured),
                warning.is_some(),
                "the load's note: {note}"
            );
        }
        if warning.is_some() {
            // The control's bug: a sidecar that drops the warning.
            let dropped = Sidecar {
                warning: None,
                ..sidecar.clone()
            };
            rejects_with("a sidecar without its warning", "the warning text", || {
                check_carries(&dropped.to_json().unwrap(), integrator, warning)
            });
        }
    }
}

#[test]
fn export_f3_fill() {
    let mut r = rig();
    let s = r.app.snapshot().clone();
    let json = |fill| Sidecar::of(&s.sim, &s.render, fill).to_json().unwrap();
    let (fit, extend) = (json(F3Fill::Fit), json(F3Fill::Extend));
    assert!(fit.contains("\"f3_fill\":\"fit\"") && extend.contains("\"f3_fill\":\"extend\""));
    let render = canonical::to_string(&s.render).unwrap();
    check_holds(&fit, "render", &render);
    check_holds(&extend, "render", &render);
    for (text, fill) in [(&fit, F3Fill::Fit), (&extend, F3Fill::Extend)] {
        let d = dir("fill");
        let path = d.join("view.json");
        std::fs::write(&path, text).unwrap();
        r.app.view.f3_fill = if fill == F3Fill::Fit {
            F3Fill::Extend
        } else {
            F3Fill::Fit
        };
        let _ = load(&mut r, &path.display().to_string());
        assert_eq!(r.app.view.f3_fill, fill, "the mode restored");
    }
    // The control's bug: an export without the field.
    let without = fit.replace("\"f3_fill\":\"fit\",", "");
    rejects_with("a snapshot without f3_fill", "f3_fill", || {
        Sidecar::from_json(&without).expect("f3_fill");
    });
}

#[test]
fn export_tilt_map() {
    let r = rig();
    let mut s = r.app.snapshot().clone();
    s.sim.slice.frame.tilt_map = TiltMap::Lean;
    s.sim.slice.frame.tau1 = 30.0;
    s.sim.slice.frame.tau2 = 20.0;
    s.sim.plane.q1[0] = 0.1 + 0.2;
    s.sim.plane.q2[1] = 1.0 / 3.0;
    let sidecar = Sidecar::of(&s.sim, &s.render, F3Fill::Extend);
    let json = sidecar.to_json().unwrap();
    let link = sidecar.link().unwrap();
    let image = engine::render::headless::Image {
        width: 256,
        height: 256,
        format: wgpu::TextureFormat::Rgba8Unorm,
        bytes: vec![128; 256 * 256 * 4],
    };
    let mut png = Vec::new();
    share::write_png(&image, &sidecar, true, None, &mut png).unwrap();
    let bits = |q: &[f64; 8]| q.map(f64::to_bits);
    let check = |got: &Sidecar| {
        assert_eq!(
            got.sim.slice.frame.tilt_map,
            TiltMap::Lean,
            "the map reopened"
        );
        assert_eq!(bits(&got.sim.plane.q1), bits(&s.sim.plane.q1), "q1");
        assert_eq!(bits(&got.sim.plane.q2), bits(&s.sim.plane.q2), "q2");
    };
    assert!(json.contains("\"tilt_map\":\"lean\""), "{json}");
    check(&Sidecar::from_json(&json).unwrap());
    check(&Sidecar::from_link(&link).unwrap());
    let (from_png, carrier) = share::read_png(&png).unwrap();
    assert_eq!(carrier, Carrier::Pixels);
    check(&from_png);
    // The control's bug: the frame reopened under the default map.
    let default = json.replace("\"tilt_map\":\"lean\"", "\"tilt_map\":\"sheet\"");
    rejects_with("a reopen under the default map", "the map reopened", || {
        check(&Sidecar::from_json(&default).unwrap())
    });
}

/// The capture of `r` with the layer hidden, by F3 or by present mode, in `fill`.
fn hidden(fill: F3Fill, present: bool) -> Vec<u8> {
    let mut r = rig();
    r.app.view.f3_fill = fill;
    if present {
        r.app.present = true;
    } else {
        for events in crate::capture::key(Key::F3, eframe::egui::Modifiers::NONE) {
            let _ = r.h.frame(&mut r.app, events);
        }
    }
    for _ in 0..3 {
        let _ = render_frame_on(r.canvas.as_ref(), &mut r.app, &mut r.h);
    }
    assert_eq!(r.app.present, present);
    render_frame_on(r.canvas.as_ref(), &mut r.app, &mut r.h).rgba
}

#[test]
fn present_real() {
    let (present_fit, present_extend) = (hidden(F3Fill::Fit, true), hidden(F3Fill::Extend, true));
    let (f3_fit, f3_extend) = (hidden(F3Fill::Fit, false), hidden(F3Fill::Extend, false));
    let check = |a: &[u8], b: &[u8]| assert!(a == b, "present mode is not F3 hidden");
    check(&present_fit, &f3_fit);
    check(&present_extend, &f3_extend);
    rejects_with(
        "present in Fit against F3 in Extend",
        "not F3 hidden",
        || check(&present_fit, &f3_extend),
    );
}

/// `from_json` on `want`'s record with `edit` applied to its JSON.
fn read_edited(
    want: &Sidecar,
    edit: impl FnOnce(&mut serde_json::Value),
) -> Result<Sidecar, String> {
    let mut value: serde_json::Value = serde_json::from_str(&want.to_json().unwrap()).unwrap();
    edit(&mut value);
    Sidecar::from_json(&value.to_string())
}

#[test]
fn load_refuses_a_bad_record() {
    let r = rig();
    let s = r.app.snapshot();
    let want = Sidecar::of(&s.sim, &s.render, r.app.view.f3_fill);
    let accepts = |got: Result<Sidecar, String>| {
        assert!(
            got.expect("the record read") == want,
            "not the record written"
        )
    };
    accepts(read_edited(&want, |_| {}));
    let refused = |got: Result<Sidecar, String>, cause: &str| {
        let Err(e) = got else {
            panic!("the record read, not refused")
        };
        assert!(e.contains(cause), "refused for {e:?}, not {cause:?}");
    };
    refused(
        read_edited(&want, |v| v["build"]["schema"] = "0000000000000000".into()),
        "schema changed",
    );
    for name in ["normal", "tilt_x", "tilt_y"] {
        refused(
            read_edited(&want, |v| v["sim"]["slice"]["frame"][name] = 8.into()),
            &format!("{name} 8"),
        );
    }
    let block = want.sim.links.blocks()[0].0;
    refused(
        read_edited(&want, |v| {
            v["sim"]["links"][block]["params"]["not_a_parameter"] = 1.0.into()
        }),
        &format!("links.{block}"),
    );
    // The control: the same record with its own schema reads, so the refusal above is the schema's.
    rejects_with("the schema as written", "not refused", || {
        refused(
            read_edited(&want, |v| v["build"]["schema"] = want_schema(v).into()),
            "schema changed",
        )
    });
    rejects_with(
        "a refusal naming the wrong cause",
        "not \"tilt_x 8\"",
        || {
            refused(
                read_edited(&want, |v| v["sim"]["slice"]["frame"]["normal"] = 8.into()),
                "tilt_x 8",
            )
        },
    );
}

#[test]
fn load_refuses_another_math_mode() {
    use engine::contract::fast_math::FastMath;
    let refused = |mode: FastMath| {
        let mut r = rig();
        let s = r.app.snapshot();
        let sim = engine::contract::sim_config::SimConfig {
            fast_math: mode,
            ..s.sim.clone()
        };
        let link = Sidecar::of(&sim, &s.render, r.app.view.f3_fill)
            .link()
            .expect("a link");
        let got = r.app.load(&link);
        assert!(
            got.as_ref().is_err_and(|e| e.contains("math mode")),
            "the math mode is not refused: {got:?}"
        );
    };
    refused(FastMath::On);
    rejects_with("the figure's own mode", "not refused", || {
        refused(FastMath::Off)
    });
}

/// `json`, a view's record, as the format before the collision radius held it, under the name `format`.
fn before_r_coll(json: &str, format: &str) -> String {
    let old = json
        .replace(share::FORMAT, format)
        .replace("\"collision\":{\"r_coll\":0.001}", "\"collision\":{}");
    assert!(old.contains("\"collision\":{}"), "no radius to strip");
    old
}

/// `view` in a grey 128² PNG as [`before_r_coll`] writes it, in the pixels where `in_pixels`, else in the chunk alone.
fn png_before_r_coll(view: &Sidecar, in_pixels: bool, format: &str) -> Vec<u8> {
    use engine::render::embed::png::{export_png_json, ExportOptions, PixelEmbed};
    let image = engine::render::headless::Image {
        width: 128,
        height: 128,
        format: wgpu::TextureFormat::Rgba8Unorm,
        bytes: vec![128; 128 * 128 * 4],
    };
    let old =
        |tier: Vec<u8>| before_r_coll(std::str::from_utf8(&tier).unwrap(), format).into_bytes();
    let mut tiers = view.tiered().unwrap();
    tiers.physics = old(tiers.physics);
    tiers.colour = old(tiers.colour);
    tiers.view = old(tiers.view);
    tiers.source = tiers.source.map(old);
    let json = before_r_coll(&view.to_json().unwrap(), format);
    let options = ExportOptions {
        pixels: in_pixels,
        text: true,
    };
    let mut png = Vec::new();
    let wrote = export_png_json(&image, json.as_bytes(), &tiers, options, &[], &mut png)
        .expect("written")
        .pixels;
    assert_eq!(
        matches!(wrote, PixelEmbed::Embedded(_)),
        in_pixels,
        "what the pixels hold"
    );
    png
}

#[test]
fn load_refuses_an_older_view_by_name() {
    let r = rig();
    let s = r.app.snapshot();
    let view = Sidecar::of(&s.sim, &s.render, r.app.view.f3_fill);
    let check = |format: &str| {
        let refusals = [
            Sidecar::from_json(&before_r_coll(&view.to_json().unwrap(), format)).err(),
            share::read_png(&png_before_r_coll(&view, true, format)).err(),
            share::read_png(&png_before_r_coll(&view, false, format)).err(),
        ];
        for why in refusals {
            let why = why.expect("the older view read, not refused");
            assert!(
                why.contains("principia-view-v2") && why.contains(share::FORMAT),
                "the older view is not refused by name: {why}"
            );
        }
    };
    check("principia-view-v2");
    rejects_with(
        "a format that did not move with the field",
        "not refused by name: sim: missing field `r_coll`",
        || check(share::FORMAT),
    );
}

#[test]
fn load_says_other_march_constants() {
    let mut r = rig();
    let s = r.app.snapshot();
    let want = Sidecar::of(&s.sim, &s.render, r.app.view.f3_fill);
    let changed = read_edited(&want, |v| v["march"] = "0000000000000000".into())
        .expect("the view is the same");
    let silent = |s: &Sidecar| assert!(s.notes.is_empty(), "it says {:?}", s.notes);
    silent(&read_edited(&want, |_| {}).expect("the record read"));
    rejects_with("other march constants", "other constants than this", || {
        silent(&changed)
    });
    let text = want
        .to_json()
        .unwrap()
        .replace(&engine::embed_payload::march_identity(), "0000000000000000");
    let path = dir("march").join("view.json");
    std::fs::write(&path, text).unwrap();
    let note = load(&mut r, &path.display().to_string());
    assert!(note.contains("other constants"), "the load's note: {note}");
}

/// A grey 128² PNG of `view`, its pixels' record under the march constants `pixels` and its chunk's under `chunk`;
/// whether the pixels hold the whole view.
fn png_under(view: &Sidecar, in_pixels: bool, pixels: &str, chunk: &str) -> (Vec<u8>, bool) {
    use engine::render::embed::png::{export_png_json, ExportOptions, PixelEmbed};
    let image = engine::render::headless::Image {
        width: 128,
        height: 128,
        format: wgpu::TextureFormat::Rgba8Unorm,
        bytes: vec![128; 128 * 128 * 4],
    };
    let json = view
        .to_json()
        .unwrap()
        .replace(&engine::embed_payload::march_identity(), chunk);
    let options = ExportOptions {
        pixels: in_pixels,
        text: true,
    };
    let tiers = view.tiered_under(pixels).unwrap();
    let mut png = Vec::new();
    let wrote = export_png_json(&image, json.as_bytes(), &tiers, options, &[], &mut png)
        .expect("written")
        .pixels;
    let whole = matches!(wrote, PixelEmbed::Embedded(e) if e.held == e.had);
    (png, whole)
}

#[test]
fn png_other_march() {
    let r = rig();
    let s = r.app.snapshot();
    let whole = Sidecar::of(&s.sim, &s.render, r.app.view.f3_fill);
    let mut partial = whole.clone();
    add_noisy_node(&mut partial.render);
    let ours = engine::embed_payload::march_identity();
    let other = "0000000000000000";
    let check = |png: &[u8], from: Carrier, says_other: bool| {
        let (got, carrier) = share::read_png(png).expect("a sidecar");
        assert_eq!(carrier, from, "read from the wrong carrier");
        let said = got.notes.iter().any(|n| n.contains("other constants"));
        assert_eq!(said, says_other, "the notes are {:?}", got.notes);
    };
    for (view, is_whole) in [(&whole, true), (&partial, false)] {
        for (pixels, chunk) in [(other, ours.as_str()), (ours.as_str(), other)] {
            let (png, held) = png_under(view, true, pixels, chunk);
            assert_eq!(held, is_whole, "what the pixels hold");
            check(&png, Carrier::Pixels, pixels == other);
        }
    }
    let (png, _) = png_under(&partial, true, other, other);
    check(&png, Carrier::Chunk, true);
    let (png, _) = png_under(&whole, true, other, other);
    check(&png, Carrier::Pixels, true);

    rejects_with("the chunk alone", "the notes are []", || {
        let (png, _) = png_under(&whole, false, other, &ours);
        check(&png, Carrier::Chunk, true)
    });
}

/// The schema `v` already names.
fn want_schema(v: &serde_json::Value) -> String {
    v["build"]["schema"].as_str().unwrap().to_owned()
}

#[test]
fn wgsl_chunk_text() {
    let source = "fn a() {\n\tlet s = \"\\u{e9}\"; // é\n}";
    let text = share::latin1(source);
    assert!(
        text.chars()
            .all(|c| c == '\n' || c == '\t' || (' '..='~').contains(&c)),
        "{text:?} is not tEXt"
    );
    let back = |text: &str| {
        let mut out = String::new();
        let mut rest = text;
        while let Some(at) = rest.find("\\u{") {
            out.push_str(&rest[..at]);
            let end = rest[at..].find('}').unwrap() + at;
            out.push(char::from_u32(u32::from_str_radix(&rest[at + 3..end], 16).unwrap()).unwrap());
            rest = &rest[end + 1..];
        }
        out + rest
    };
    let roundtrip = |text: &str| {
        assert_eq!(
            back(text),
            source,
            "the chunk doesn't read back as the source"
        )
    };
    roundtrip(&text);
    // The control's bug: a backslash left as it is, so the source's own `\u{e9}` reads back as `é`.
    rejects_with("an unescaped backslash", "doesn't read back", || {
        roundtrip(&text.replace("\\u{5c}", "\\"))
    });
}

#[test]
fn load_finds_what_save_wrote() {
    let d = dir("load_default");
    let stem = d.join("principia-view");
    let stem = stem.to_str().unwrap();
    let read_saved = |p: &str| crate::windows::export::read_saved(p);
    let found = |read: &dyn Fn(&str) -> Result<Vec<u8>, String>, path: &str, want: &[u8]| {
        assert_eq!(read(path).as_deref(), Ok(want), "Load read {path}")
    };
    std::fs::write(format!("{stem}.json"), b"json").unwrap();
    found(&read_saved, stem, b"json");
    std::fs::write(format!("{stem}.png"), b"png").unwrap();
    found(&read_saved, stem, b"png");
    found(&read_saved, &format!("{stem}.json"), b"json");
    // The control's bug: the field read only as typed, as a Load without the fallback reads it.
    let typed_only = |p: &str| std::fs::read(p).map_err(|e| e.to_string());
    rejects_with("the path read as typed only", "Load read", || {
        found(&typed_only, stem, b"png")
    });
    std::fs::write(stem, b"typed").unwrap();
    found(&read_saved, stem, b"typed");
    let none = d.join("nothing");
    assert!(
        read_saved(none.to_str().unwrap()).is_err(),
        "a missing file read"
    );
}
