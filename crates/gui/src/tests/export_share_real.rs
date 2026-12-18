//! Export & share on the real engine: the image is the screen's figure, the sidecar travels in every carrier, and
//! loading any of them gives the view back. Each check also runs on an input it must reject, through `rejects_with`,
//! which also checks the failure is the one the check exists for.
//!
//! Pass criteria, written before the runs (the real side over the capture view's 8 × 8 CPU records, drawn at the
//! capture's 2160 × 1350 pixels, 1.5 pixels a point; lines hidden, no window open, so nothing egui paints is over the
//! figure):
//! - `export_equals_screen`: a 1× export, pxpack off, is the screen's figure clip rect pixel for pixel, all four
//!   bytes of every pixel. Controls: the export's clip shifted one pixel right; the export drawn into a viewport of its
//!   own size (the placement recomputed for it) instead of the window's, shifted.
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
//! - `state_canonical_text`: `SimConfig`'s and `RenderState`'s text in the snapshot JSON, the decoded share link and the
//!   pxpack's inflated record is byte-equal to `canonical::to_string`'s. Control: serde_json's struct-order text is not
//!   in the snapshot.
//! - `export_pair_warning`: under Heggie × KDK the snapshot, the link and the PNG carry the occupant and the measured
//!   warning, and loading each says it; under Heggie × RK4 they carry the occupant and `"warning":null`. Control: a
//!   sidecar whose warning was dropped.
//! - `export_f3_fill`: an export in Fit holds `"f3_fill":"fit"`, in Extend `"extend"`, `RenderState`'s text the same in
//!   both, and loading restores the mode. Control: a snapshot without the field is refused.
//! - `export_tilt_map`: a view under Lean at τ = (30°, 20°) holds `"tilt_map":"lean"` in each carrier and reopens with
//!   the basis bit for bit. Control: the frame reopened under the default map differs.
//! - `present_real`: present mode's capture equals F3-hidden's, in Extend and in Fit. Control: present in Fit against
//!   F3 hidden in Extend.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use eframe::egui::{vec2, Key, Rect};
use engine::contract::canonical;
use engine::contract::render_state::Overlays;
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

struct Rig {
    app: App<RealSide>,
    h: Headless,
    canvas: Arc<RealCanvas>,
}

fn rig() -> Rig {
    let (side, canvas) = open_capture(&Cpu, FIELD, None).expect("the real side");
    let mut app = App::new(side, FORMAT);
    app.lines.visible = false;
    let mut h = Headless::new(SIZE, PIXELS_PER_POINT);
    for _ in 0..3 {
        let _ = render_frame_on(canvas.as_ref(), &mut app, &mut h);
        canvas.wait();
    }
    Rig { app, h, canvas }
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
    let shot = render_frame_on(r.canvas.as_ref(), &mut r.app, &mut r.h);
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
    shot.rgba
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

/// The pixels of `rgba`, a `SIZE` capture, inside `clip`.
fn crop(rgba: &[u8], clip: [u32; 4]) -> Vec<u8> {
    let [x0, y0, x1, y1] = clip.map(|v| v as usize);
    let row = SIZE[0] as usize * 4;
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

/// `rgba`, a capture of `clip`, with the axes' strips beside the view square blanked. The figure's layer paints the
/// axes' titles and labels there with egui, over the canvas; the export is the figure alone, so it has none of them.
fn without_strips(rgba: &[u8], r: &Rig, clip: [u32; 4]) -> Vec<u8> {
    let (layout, _) = drawn(r);
    let (square, _) = crate::explore::axis_labels::figure_in(layout.figure, layout.field);
    let (strip_x, strip_y) = crate::explore::axis_labels::strips(square);
    let width = (clip[2] - clip[0]) as usize;
    let mut out = rgba.to_vec();
    for (i, px) in out.chunks_mut(4).enumerate() {
        let at = eframe::egui::pos2(
            (clip[0] as usize + i % width) as f32 + 0.5,
            (clip[1] as usize + i / width) as f32 + 0.5,
        ) / PIXELS_PER_POINT;
        if strip_x.contains(at) || strip_y.contains(at) {
            px.fill(0);
        }
    }
    out
}

#[test]
fn export_equals_screen() {
    let mut r = rig();
    let d = dir("equal");
    let path = d.join("one.png");
    let screen = export(&mut r, &path, 1, false);
    let f = frame(&r);
    let (png, size) = decode(&path);
    assert_eq!(size, f.size(1));
    let screen = crop(&screen, f.clip);
    // The control's bug: the screen with the axes' egui labels left in, which the figure-only export doesn't draw.
    rejects_with("the axes' labels compared", "not the screen's", || {
        check_equal(&png, &screen)
    });
    let png = without_strips(&png, &r, f.clip);
    let screen = without_strips(&screen, &r, f.clip);
    let blank = png.chunks(4).filter(|p| *p == [0; 4]).count();
    eprintln!("export_equals_screen: {blank} pixels in the axes' strips left out");
    check_equal(&png, &screen);
    eprintln!(
        "export_equals_screen: {} × {} pixels compared, clip {:?}",
        size[0], size[1], f.clip
    );
    let (layout, shown) = drawn(&r);
    let canvas = r.app.side().figure(shown.placement).expect("the canvas");
    let clear = crate::app::clear_colour(&r.h.ctx.global_style().visuals).to_array();
    // The control's bug: the clip one pixel to the right.
    let shifted = Frame {
        clip: [f.clip[0] + 1, f.clip[1], f.clip[2] + 1, f.clip[3]],
        ..f
    };
    let moved = share::read_figure(canvas.as_ref(), FORMAT, shifted, 1, clear).expect("drawn");
    rejects_with("an export shifted a pixel", "not the screen's", || {
        check_equal(&without_strips(&moved.bytes, &r, f.clip), &screen)
    });
    // The control's bug: the export's own viewport, the placement recomputed for the clip rect.
    let own = Frame {
        window: f.size(1),
        clip: [0, 0, f.size(1)[0], f.size(1)[1]],
    };
    let placement = within(shown.placement, layout.window, shown.clip);
    let canvas = r.app.side().figure(placement).expect("the canvas");
    let replaced = share::read_figure(canvas.as_ref(), FORMAT, own, 1, clear).expect("drawn");
    rejects_with(
        "an export in a viewport of its own",
        "not the screen's",
        || check_equal(&without_strips(&replaced.bytes, &r, f.clip), &screen),
    );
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
    for text in [&json, &linked, &packed] {
        check_holds(text, "sim", &sim);
        check_holds(text, "render", &render);
    }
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
