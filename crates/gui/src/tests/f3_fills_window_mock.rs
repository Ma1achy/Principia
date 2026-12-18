//! `f3_fills_window_mock` (REQ-GUI-179; R-406; render_gui_spec §G1): with F3 hiding the egui layer the figure fills
//! the window. No pixel of the window is the clear colour; over the shown figure's rect the capture is pixel-identical
//! to the shown one; everywhere it equals the stand-in drawn at the shown layout's placement over the whole window,
//! more of the field at the same scale, never the shown view stretched. With quad lines on, the fake quads' bounds
//! cover the window too, the extra quads at the shown quads' size. F3 again restores the shown capture pixel for
//! pixel. Neither toggle sends a `SetField` or adds an undo entry: the state is `ViewUI`'s (gui_state_contract §2).
//! Each check also runs on an input it must reject (R-176, through `rejects`; gui takes no dependency on validation,
//! R-187). These run on the GPU, on `PRIN_GPU_BACKEND`'s backend (R-206).

use std::sync::Arc;

use eframe::egui::{self, Key, Modifiers};
use eframe::egui_wgpu;
use engine::contract::interface::EngineInterface;
use engine::contract::render_state::Overlays;
use engine::contract::set_field::{Edit, RenderField, SetField};

use super::support::{headless, mock_app, press, rejects};
use crate::app::{clear_colour, App, FigureCallback};
use crate::capture::{self, shoot, Shot, Step, FORMAT, PIXELS_PER_POINT, SIZE};
use crate::explore::axis_labels::{figure_in, strips};
use crate::headless::Headless;
use crate::layout::{Layout, Placement};
use crate::mock::canvas::{FigureCanvas, MockCanvas};
use crate::mock::quads::{self, UNIT};
use crate::mock::MockEngine;
use crate::side::MockSide;

pub(super) fn canvas() -> Arc<MockCanvas> {
    Arc::new(MockCanvas::new().expect("a GPU adapter for the mock's canvas"))
}

/// The capture's layout.
pub(super) fn layout() -> Layout {
    Layout::new(
        Headless::new(SIZE, PIXELS_PER_POINT).screen(),
        PIXELS_PER_POINT,
    )
}

/// `r` in the capture's whole pixels: `[x0, y0, x1, y1)`.
pub(super) fn px(r: egui::Rect) -> [usize; 4] {
    [r.min.x, r.min.y, r.max.x, r.max.y].map(|v| (v * PIXELS_PER_POINT).round() as usize)
}

/// The shown rect, the field `[0, 1]²`, in the capture's pixels.
pub(super) fn shown_px() -> [usize; 4] {
    px(layout().field)
}

/// The canvas less the vertical ruler's strip, in the capture's pixels: where the egui layer draws nothing over the
/// figure. The rulers stand against the field's square, so in a canvas wider than the square the vertical one lies in
/// the canvas's left margin.
pub(super) fn untouched_px() -> [usize; 4] {
    let l = layout();
    let (_, strip_y) = strips(figure_in(l.figure, l.field).0);
    px(egui::Rect::from_min_max(
        egui::pos2(strip_y.max.x, l.figure.min.y),
        l.figure.max,
    ))
}

pub(super) fn pixel(rgba: &[u8], x: usize, y: usize) -> [u8; 4] {
    let i = (y * SIZE[0] as usize + x) * 4;
    rgba[i..i + 4].try_into().unwrap()
}

/// The clear colour, as the capture writes it.
pub(super) fn clear() -> [u8; 4] {
    clear_colour(&egui::Visuals::dark()).to_array()
}

/// `a` and `b` are identical over `rect`.
pub(super) fn check_same_over(a: &[u8], b: &[u8], rect: [usize; 4], what: &str) {
    for y in rect[1]..rect[3] {
        for x in rect[0]..rect[2] {
            assert_eq!(
                pixel(a, x, y),
                pixel(b, x, y),
                "{what}: differs at ({x}, {y})"
            );
        }
    }
}

/// No pixel of `rgba` is the clear colour: the figure covers the window.
pub(super) fn check_covers(rgba: &[u8], what: &str) {
    let clear = clear();
    for y in 0..SIZE[1] as usize {
        for x in 0..SIZE[0] as usize {
            assert_ne!(
                pixel(rgba, x, y),
                clear,
                "{what}: the clear colour at ({x}, {y})"
            );
        }
    }
}

/// `rgba` with everything outside `rect` the clear colour: a figure left in its rect.
pub(super) fn left_in(rgba: &[u8], rect: [usize; 4]) -> Vec<u8> {
    let mut out = rgba.to_vec();
    let clear = clear();
    for y in 0..SIZE[1] as usize {
        for x in 0..SIZE[0] as usize {
            if !((rect[0]..rect[2]).contains(&x) && (rect[1]..rect[3]).contains(&y)) {
                let i = (y * SIZE[0] as usize + x) * 4;
                out[i..i + 4].copy_from_slice(&clear);
            }
        }
    }
    out
}

/// The stand-in of `mock`'s chart drawn by the figure canvas over the whole window at `placement`, with the marks over
/// the window's span, offscreen, alone: what the figure with the layer hidden must be.
pub(super) fn stand_in(
    canvas: &Arc<MockCanvas>,
    mock: &MockEngine,
    placement: Placement,
) -> Vec<u8> {
    canvas.set_chart(mock.plane());
    canvas.set_placement(placement, mock.marks_over(placement.span()));
    let window = layout().window;
    let callback = egui_wgpu::Callback::new_paint_callback(
        window,
        FigureCallback {
            canvas: Arc::new(FigureCanvas(canvas.clone())),
            format: FORMAT,
            export: Default::default(),
        },
    );
    let primitive = egui::ClippedPrimitive {
        clip_rect: window,
        primitive: egui::epaint::Primitive::Callback(callback),
    };
    let clear = clear_colour(&egui::Visuals::dark());
    capture::render(&**canvas, &Default::default(), &[primitive], clear)
}

/// A mock with quad lines on.
pub(super) fn quad_lines_on(mock: &mut MockEngine) {
    mock.set_field(SetField {
        edit: Edit::Render(RenderField::Overlays(Overlays {
            quad_lines: true,
            ..Default::default()
        })),
        no_history: false,
    });
}

#[test]
fn f3_fills_window_mock_covers_the_window_at_the_shown_placement() {
    let canvas = canvas();
    let on = shoot(canvas.clone(), &[]);
    let off = shoot(canvas.clone(), &[Step::F3]);
    let back = shoot(canvas.clone(), &[Step::F3, Step::F3]);
    let rect = shown_px();
    check_covers(&off.rgba, "F3 off");
    check_same_over(&on.rgba, &off.rgba, rect, "the shown rect, F3 on and off");
    let placed = stand_in(&canvas, &MockEngine::frozen(), layout().placement());
    check_same_over(
        &off.rgba,
        &placed,
        [0, 0, 2160, 1350],
        "F3 off and the stand-in placed",
    );
    assert_eq!(
        on.rgba, back.rgba,
        "F3 twice is not the shown capture again"
    );
    // The shown view stretched to the window is not the shown view over its rect.
    let stretched = stand_in(&canvas, &MockEngine::frozen(), Placement::IDENTITY);
    rejects("the shown view stretched to the window", || {
        check_same_over(&on.rgba, &stretched, rect, "the shown rect, stretched")
    });
    // A figure left in its rect does not cover the window; nor does the shown capture, its chrome aside.
    rejects("a figure left in its rect", || {
        check_covers(&left_in(&off.rgba, rect), "left in its rect")
    });
    rejects("F3 off against F3 on outside the shown rect", || {
        check_same_over(&on.rgba, &off.rgba, [0, 0, 2160, 1350], "the window")
    });
}

/// The placement is the shown figure's rect in the window, and its span the window's share of the field: the shown
/// rect is `[0, 1]²`, the window more of it each side, at the same scale.
#[test]
fn f3_fills_window_mock_placement_and_span() {
    let l = layout();
    let p = l.placement();
    let (w, f) = (l.window, l.field);
    let near = |a: f64, b: f64| (a - b).abs() < 1e-5;
    assert!(near(f64::from(p.half[0]), f64::from(f.width() / w.width())));
    assert!(near(
        f64::from(p.half[1]),
        f64::from(f.height() / w.height())
    ));
    let span = p.span();
    // s at the window's left edge: the figure's left edge is (figure.min.x − 0) / figure.width to its left.
    let want = [
        -f64::from(f.min.x - w.min.x) / f64::from(f.width()),
        -f64::from(w.max.y - f.max.y) / f64::from(f.height()),
        1.0 + f64::from(w.max.x - f.max.x) / f64::from(f.width()),
        1.0 + f64::from(f.min.y - w.min.y) / f64::from(f.height()),
    ];
    for (got, want) in span.iter().zip(want) {
        assert!(near(*got, want), "span {span:?}, want {want}");
    }
    assert!(span[0] < 0.0 && span[1] < 0.0 && span[2] > 1.0 && span[3] > 1.0);
    // The identity spans the unit square exactly, and a rect placed in itself is the identity.
    assert_eq!(Placement::IDENTITY.span(), UNIT);
    let own = Placement::of(f, f);
    assert!(own.centre.iter().all(|c| c.abs() < 1e-6) && own.half == [1.0, 1.0]);
    assert_eq!(l.figure_rect(true), l.figure);
    assert_eq!(l.figure_rect(false), w);
    rejects("the window's span taken as the unit square", || {
        assert_eq!(l.placement().span(), UNIT)
    });
    // A rect placed off-centre, in the right half of the viewport and its top half: centre (0.5, 0.5), half 0.5.
    let viewport = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(4.0, 4.0));
    let quarter = egui::Rect::from_min_max(egui::pos2(2.0, 0.0), egui::pos2(4.0, 2.0));
    let q = Placement::of(quarter, viewport);
    assert_eq!((q.centre, q.half), ([0.5, 0.5], [0.5, 0.5]));
    assert_eq!(q.span(), [-1.0, -1.0, 1.0, 1.0]);
}

#[test]
fn f3_fills_window_mock_quad_lines_cover_the_window() {
    let canvas = canvas();
    let on = shoot(canvas.clone(), &[Step::Alt1]);
    let off = shoot(canvas.clone(), &[Step::Alt1, Step::F3]);
    let rect = shown_px();
    check_covers(&off.rgba, "F3 off, quad lines on");
    check_same_over(&on.rgba, &off.rgba, rect, "the shown rect with quad lines");
    let mut mock = MockEngine::frozen();
    quad_lines_on(&mut mock);
    let placed = stand_in(&canvas, &mock, layout().placement());
    check_same_over(
        &off.rgba,
        &placed,
        [0, 0, 2160, 1350],
        "F3 off with quad lines",
    );
    // The bounds are drawn past the shown rect: left of it, the capture is not the bare stand-in.
    let bare = stand_in(&canvas, &MockEngine::frozen(), layout().placement());
    let left = [0, 0, rect[0], 1350];
    rejects("the extra quads' bounds left out", || {
        check_same_over(&off.rgba, &bare, left, "left of the shown rect")
    });
    // The extra quads are the shown quads' tree, sized against the shown figure: the shown quads are among them,
    // and away from the frontier the extra ones are as wide as the shown ones.
    let plane = mock.plane().clone();
    let shown = quads::quads(&plane);
    let all = quads::quads_over(&plane, layout().placement().span());
    assert!(
        all.len() > shown.len(),
        "{} quads over the window, {} shown",
        all.len(),
        shown.len()
    );
    for q in &shown {
        assert!(all.contains(q), "the shown quad {q:?} is gone");
    }
    let width = |q: &[f64; 4]| q[2] - q[0];
    let widest = |qs: &[[f64; 4]]| qs.iter().map(width).fold(0.0, f64::max);
    let extra: Vec<_> = all.iter().filter(|q| !shown.contains(q)).copied().collect();
    assert_eq!(widest(&extra), widest(&shown), "the extra quads' size");
    // Control: quads sized against the window, the plane's span stretched to it, are wider.
    let mut stretched = plane.clone();
    let span = layout().placement().span();
    let k = (span[2] - span[0]).max(span[3] - span[1]);
    stretched.q1 = stretched.q1.map(|v| v * k);
    stretched.q2 = stretched.q2.map(|v| v * k);
    rejects("quads sized against the window", || {
        assert_eq!(widest(&quads::quads(&stretched)), widest(&shown))
    });
}

/// Past the root the plane is covered by copies of the root, so the window's quads cover the whole window at the shown
/// quads' size; a copy's quads stay clear of the shown view, which keeps exactly [`quads::quads`]'s; and the copies
/// stop [`quads::MAX_ROOT_COPIES`] roots out.
#[test]
fn f3_fills_window_mock_quads_copied_past_the_root() {
    use crate::mock::quads::{touches, MAX_ROOT_COPIES, ROOT};
    let plane = MockEngine::frozen().plane().clone();
    let span = layout().placement().span();
    let shown = quads::quads(&plane);
    let all = quads::quads_over(&plane, span);
    // The window in the plane's (u, v): the mock's unit basis, centred on z₀'s (0.18, 0.31757693755701344).
    let (cu, cv) = (plane.z0[0], plane.z0[1]);
    let window = [
        cu + 2.0 * span[0] - 1.0,
        cv + 2.0 * span[1] - 1.0,
        cu + 2.0 * span[2] - 1.0,
        cv + 2.0 * span[3] - 1.0,
    ];
    assert!(
        window[2] > ROOT,
        "the default window reaches past the root: {window:?}"
    );
    // Every point of the window, on a fine grid, lies in a quad.
    let covered = |qs: &[[f64; 4]], u: f64, v: f64| {
        qs.iter()
            .any(|q| q[0] <= u && u <= q[2] && q[1] <= v && v <= q[3])
    };
    for i in 0..=100 {
        for j in 0..=100 {
            let u = window[0] + (window[2] - window[0]) * f64::from(i) / 100.0;
            let v = window[1] + (window[3] - window[1]) * f64::from(j) / 100.0;
            assert!(covered(&all, u, v), "({u}, {v}) in no quad");
        }
    }
    rejects("the root alone", || {
        let central: Vec<_> = all.iter().filter(|q| q[2] <= ROOT).copied().collect();
        assert!(covered(&central, window[2] - 1e-3, cv), "past the root")
    });
    // Past the root the quads are the shown ones' size: the widest copy quad is as wide as the widest shown quad.
    let width = |q: &[f64; 4]| q[2] - q[0];
    let copies: Vec<_> = all.iter().filter(|q| q[2] > ROOT).copied().collect();
    assert!(!copies.is_empty());
    let widest = |qs: &[[f64; 4]]| qs.iter().map(width).fold(0.0, f64::max);
    assert_eq!(widest(&copies), widest(&shown));
    // The shown view's quads are the root's alone: every quad touching the shown view is a shown quad.
    let shown_view = [cu - 1.0, cv - 1.0, cu + 1.0, cv + 1.0];
    for q in all.iter().filter(|q| touches(q, &shown_view)) {
        assert!(shown.contains(q), "{q:?} touches the shown view");
    }
    // Over a span far wider than any window, the copies stop MAX_ROOT_COPIES roots out each way.
    let far_quads = quads::quads_over(&plane, [-20.0, -20.0, 21.0, 21.0]);
    let reach = (2.0 * f64::from(MAX_ROOT_COPIES) + 1.0) * ROOT;
    let max_u = far_quads
        .iter()
        .map(|q| q[2])
        .fold(f64::NEG_INFINITY, f64::max);
    let min_v = far_quads.iter().map(|q| q[1]).fold(f64::INFINITY, f64::min);
    let min_u = far_quads.iter().map(|q| q[0]).fold(f64::INFINITY, f64::min);
    let max_v = far_quads
        .iter()
        .map(|q| q[3])
        .fold(f64::NEG_INFINITY, f64::max);
    assert_eq!((min_u, min_v, max_u, max_v), (-reach, -reach, reach, reach));
    // The copies cover the plane: no two quads overlap, and every quad is the shown quads' size or finer.
    for (k, a) in far_quads.iter().enumerate() {
        assert!(width(a) > 0.0 && width(a) <= widest(&shown), "{a:?}");
        for b in &far_quads[k + 1..] {
            assert!(!quads::overlaps(a, b), "{a:?} and {b:?} overlap");
        }
    }
    // Zoomed far out, the shown view covers copies, and keeps the root's quads only, as before.
    let mut far = plane.clone();
    far.q1 = far.q1.map(|v| v * 100.0);
    far.q2 = far.q2.map(|v| v * 100.0);
    assert_eq!(quads::quads(&far), quads::quads_over(&far, UNIT));
    assert!(quads::quads(&far)
        .iter()
        .all(|q| q[2] <= ROOT && q[0] >= -ROOT));
    // `touches` at its edges: touching on each side counts, a hair apart does not.
    let a = [0.0, 0.0, 1.0, 1.0];
    for b in [
        [1.0, 0.0, 2.0, 1.0],
        [-1.0, 0.0, 0.0, 1.0],
        [0.0, 1.0, 1.0, 2.0],
        [0.0, -1.0, 1.0, 0.0],
    ] {
        assert!(touches(&a, &b), "{b:?} touches");
    }
    let e = 1e-9;
    for b in [
        [1.0 + e, 0.0, 2.0, 1.0],
        [-1.0, 0.0, -e, 1.0],
        [0.0, 1.0 + e, 1.0, 2.0],
        [0.0, -1.0, 1.0, -e],
    ] {
        assert!(!touches(&a, &b), "{b:?} is apart");
    }
}

/// The span reaches as far as it says each way, no farther: a quad past the window's span is not in view, one just
/// inside it is; and over [`UNIT`] the span changes nothing (`quads` is `quads_over` the unit square).
#[test]
fn f3_fills_window_mock_quads_over_a_span() {
    let plane = MockEngine::frozen().plane().clone();
    assert_eq!(quads::quads(&plane), quads::quads_over(&plane, UNIT));
    let over = quads::bounds_over(&plane, UNIT);
    assert!(
        over.iter().all(|(_, outside)| !outside),
        "the shown quads drawn whole"
    );
    assert_eq!(quads::bounds(&plane), edges(&over));
    // Widening the span leftward only adds quads left of the shown ones, and each side's edge moves its own side.
    let shown = quads::quads(&plane);
    let min_u = |qs: &[[f64; 4]]| qs.iter().map(|q| q[0]).fold(f64::INFINITY, f64::min);
    let max_u = |qs: &[[f64; 4]]| qs.iter().map(|q| q[2]).fold(f64::NEG_INFINITY, f64::max);
    let min_v = |qs: &[[f64; 4]]| qs.iter().map(|q| q[1]).fold(f64::INFINITY, f64::min);
    let max_v = |qs: &[[f64; 4]]| qs.iter().map(|q| q[3]).fold(f64::NEG_INFINITY, f64::max);
    let left = quads::quads_over(&plane, [-0.5, 0.0, 1.0, 1.0]);
    assert!(min_u(&left) < min_u(&shown) && max_u(&left) == max_u(&shown));
    let right = quads::quads_over(&plane, [0.0, 0.0, 1.5, 1.0]);
    assert!(max_u(&right) > max_u(&shown) && min_u(&right) == min_u(&shown));
    let down = quads::quads_over(&plane, [0.0, -0.5, 1.0, 1.0]);
    assert!(min_v(&down) < min_v(&shown) && max_v(&down) == max_v(&shown));
    let up = quads::quads_over(&plane, [0.0, 0.0, 1.0, 1.5]);
    assert!(max_v(&up) > max_v(&shown) && min_v(&up) == min_v(&shown));
    rejects("a leftward span taken as the shown one", || {
        assert_eq!(left, shown)
    });
    // The marks follow: over the window's span, more bounds; quad lines off, none.
    let mut mock = MockEngine::frozen();
    assert!(mock.marks_over(layout().placement().span()).is_empty());
    quad_lines_on(&mut mock);
    assert_eq!(mock.marks(), mock.marks_over(UNIT));
    assert!(mock.marks_over(layout().placement().span()).len() > mock.marks().len());
}

/// The undo depth and the `SetField`s the mock logged, and the chart, after `app`'s frames so far.
fn state(app: &App<MockSide>) -> (u32, usize, engine::contract::sim_config::Plane) {
    let set_fields = app
        .console()
        .iter()
        .filter(|e| e.message.starts_with("SetField"))
        .count();
    (
        app.snapshot().history.undo_depth,
        set_fields,
        app.snapshot().sim.plane.clone(),
    )
}

/// Frames enough for a snapshot to be read after an edit.
fn settle(h: &mut Headless, app: &mut App<MockSide>) {
    for _ in 0..3 {
        let _ = h.frame(app, Vec::new());
    }
}

#[test]
fn f3_fills_window_mock_toggle_sends_no_set_field() {
    let mut app = mock_app();
    let mut h = headless();
    settle(&mut h, &mut app);
    let before = state(&app);
    press(&mut h, &mut app, Key::F3, Modifiers::NONE);
    settle(&mut h, &mut app);
    assert!(!app.shown, "F3 hid the layer");
    assert_eq!(
        state(&app),
        before,
        "F3 off: the undo depth, the SetFields and the chart"
    );
    press(&mut h, &mut app, Key::F3, Modifiers::NONE);
    settle(&mut h, &mut app);
    assert!(app.shown, "F3 again showed it");
    assert_eq!(state(&app), before, "F3 on again");
    // Control: an edit is seen by the same check.
    let mut z0 = app.snapshot().sim.plane.z0;
    z0[0] += 0.25;
    app.set_field(SetField {
        edit: Edit::Sim(engine::contract::set_field::SimField::Z0(z0)),
        no_history: false,
    });
    settle(&mut h, &mut app);
    rejects("a pan, which is an edit", || {
        assert_eq!(state(&app), before)
    });
}

/// `draws` rendered offscreen in one pass and one submission on `canvas`'s device, each canvas into its viewport
/// `[x, y, w, h]` of a 64 × 32 target: the pixels, RGBA8 row-major.
fn offscreen(
    canvas: &MockCanvas,
    draws: &[(&dyn engine::contract::canvas::Canvas, [f32; 4])],
) -> Vec<u8> {
    use engine::contract::canvas::Canvas;
    let context = canvas.context();
    let (device, queue) = (&context.device, &context.queue);
    let extent = wgpu::Extent3d {
        width: 64,
        height: 32,
        depth_or_array_layers: 1,
    };
    let target = device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: extent,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT.union(wgpu::TextureUsages::COPY_SRC),
        view_formats: &[],
    });
    let view = target.create_view(&Default::default());
    // 64 pixels of 4 bytes: one row is 256 bytes, the copy's alignment.
    let readback = device.create_buffer(&wgpu::BufferDescriptor {
        label: None,
        size: 256 * 32,
        usage: wgpu::BufferUsages::MAP_READ.union(wgpu::BufferUsages::COPY_DST),
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&Default::default());
    {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations::default(),
            })],
            ..Default::default()
        });
        for (c, [x, y, w, h]) in draws {
            pass.set_viewport(*x, *y, *w, *h, 0.0, 1.0);
            c.draw_figure(&mut pass, FORMAT);
        }
    }
    encoder.copy_texture_to_buffer(
        target.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &readback,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(256),
                rows_per_image: Some(32),
            },
        },
        extent,
    );
    queue.submit([encoder.finish()]);
    let slice = readback.slice(..);
    slice.map_async(wgpu::MapMode::Read, |r| r.expect("readback map failed"));
    device
        .poll(wgpu::PollType::wait_indefinitely())
        .expect("device poll failed");
    let bytes = slice.get_mapped_range().expect("readback range").to_vec();
    readback.unmap();
    bytes
}

/// The right half, `x` in `[32, 64)`, of an [`offscreen`] render.
fn right_half(rgba: &[u8]) -> Vec<u8> {
    rgba.chunks(256)
        .flat_map(|row| row[128..].to_vec())
        .collect()
}

/// The figure's placement never reaches the Chart builder's quick render or the Stain editor's preview: drawn beside
/// a placed figure in the same pass, flagged region and all, each is what it is alone, the field over its whole
/// viewport; the placed figure is not.
#[test]
fn f3_fills_window_mock_placement_does_not_leak() {
    use crate::mock::canvas::PreviewCanvas;
    let canvas = canvas();
    let mock = MockEngine::frozen();
    canvas.set_chart(mock.plane());
    canvas.set_marks(Vec::new());
    let left = [0.0, 0.0, 32.0, 32.0];
    let right = [32.0, 0.0, 32.0, 32.0];
    let figure = FigureCanvas(canvas.clone());
    let preview = PreviewCanvas(canvas.clone());
    let quick_alone = right_half(&offscreen(&canvas, &[(&*canvas, right)]));
    let preview_alone = right_half(&offscreen(&canvas, &[(&preview, right)]));
    // The quick render is the stand-in over its whole viewport: the figure placed at the identity, drawn.
    canvas.set_placement(Placement::IDENTITY, Vec::new());
    let identity = right_half(&offscreen(&canvas, &[(&figure, right)]));
    assert!(
        quick_alone == identity,
        "the quick render is not the field over its viewport"
    );
    assert!(
        identity.chunks(4).any(|p| p[..3] != [0, 0, 0]),
        "nothing drawn"
    );
    // The figure placed off-centre, half the viewport, its left past the shown rect flagged invalid.
    let shown = egui::Rect::from_min_max(egui::pos2(8.0, 8.0), egui::pos2(24.0, 24.0));
    let viewport = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(32.0, 32.0));
    canvas.set_placement(Placement::of(shown, viewport), Vec::new());
    canvas.flag_invalid([-1.0, -1.0, 0.0, 2.0]);
    let quick = right_half(&offscreen(&canvas, &[(&figure, left), (&*canvas, right)]));
    let previewed = right_half(&offscreen(&canvas, &[(&figure, left), (&preview, right)]));
    assert!(
        quick == quick_alone,
        "the quick render took the figure's placement"
    );
    assert!(
        previewed == preview_alone,
        "the preview took the figure's placement"
    );
    // Control: the placed figure in the same place is another picture.
    let placed = right_half(&offscreen(&canvas, &[(&figure, right)]));
    rejects("the placed figure as the quick render", || {
        assert!(placed == quick_alone, "placed")
    });
    assert_eq!(canvas.placement(), Placement::of(shown, viewport));
}

/// Segments of the figure, `[(s, t), (s, t)]`.
type Segments = Vec<[[f64; 2]; 2]>;

/// Segments of the figure, each with whether it is drawn only outside the shown figure, as [`quads::bounds_over`]
/// gives them.
type Flagged = Vec<([[f64; 2]; 2], bool)>;

/// The segments of `lines`, without their flags.
fn edges(lines: &Flagged) -> Segments {
    lines.iter().map(|(e, _)| *e).collect()
}

/// `lines`, every one drawn whole.
fn whole(lines: &Segments) -> Flagged {
    lines.iter().map(|e| (*e, false)).collect()
}

/// The bounds the old rule drew: every kept quad's edges whole, a copy's quads dropped where they touch the shown view.
fn dropped_on_touch(plane: &engine::contract::sim_config::Plane, span: [f64; 4]) -> Segments {
    let mut lines = Vec::new();
    for q in quads::quads_over(plane, span) {
        let c = [(q[0], q[1]), (q[2], q[1]), (q[2], q[3]), (q[0], q[3])];
        let p: Vec<[f64; 2]> = c
            .iter()
            .map(|c| quads::on_figure(plane, *c).expect("a figure point"))
            .collect();
        for i in 0..4 {
            lines.push([p[i], p[(i + 1) % 4]]);
        }
    }
    lines
}

/// Every column of the strips left and right of the shown figure, and every row of the strips under and over it,
/// crosses a bound beside the shown figure: a column `s` at some `t` in `[0, 1]`, a row `t` at some `s` in `[0, 1]`.
fn check_strips_bounded(lines: &Segments, span: [f64; 4], what: &str) {
    let edge = 2.0 * quads::ON_SHOWN_SLACK;
    let crosses = |axis: usize, c: f64| {
        lines.iter().any(|[a, b]| {
            let (lo, hi) = (a[axis].min(b[axis]), a[axis].max(b[axis]));
            if !(lo <= c && c <= hi) || lo == hi {
                return false;
            }
            let f = (c - a[axis]) / (b[axis] - a[axis]);
            let other = a[1 - axis] + (b[1 - axis] - a[1 - axis]) * f;
            (0.0..=1.0).contains(&other)
        })
    };
    let steps = |from: f64, to: f64| {
        let n = ((to - from) / 0.004).floor() as usize;
        (0..=n).map(move |i| from + 0.004 * i as f64)
    };
    for (axis, from, to) in [
        (0, span[0], -edge),
        (0, 1.0 + edge, span[2]),
        (1, span[1], -edge),
        (1, 1.0 + edge, span[3]),
    ] {
        for c in steps(from, to) {
            assert!(
                crosses(axis, c),
                "{what}: {} {c} crosses no bound beside the figure",
                ["column", "row"][axis]
            );
        }
    }
}

/// The views the clipping is checked on: grid-aligned, `z₀` at (0, 0), where root quads touch the shown view without
/// overlapping it (the code review's repro); and past the root, `u` 1.5, and 8.18 (the gui review's repro).
const VIEWS: [(f64, f64); 3] = [(0.0, 0.0), (1.5, 0.41), (8.18, 0.41)];

/// The mock's plane with `z₀`'s first two coordinates `(u, v)`.
fn plane_at((u, v): (f64, f64)) -> engine::contract::sim_config::Plane {
    let mut plane = MockEngine::frozen().plane().clone();
    plane.z0[0] = u;
    plane.z0[1] = v;
    plane
}

/// No bound is drawn on the shown figure but the shown quads' own: every segment drawn whole is one of
/// [`quads::bounds`], and every other is drawn only outside the shown figure.
fn check_only_shown_inside(lines: &Flagged, shown: &Segments, what: &str) {
    for (l, outside) in lines {
        assert!(
            *outside || shown.contains(l),
            "{what}: {l:?} drawn whole on the shown figure"
        );
    }
}

/// Grid-aligned and past the root, the bounds cover the strips of the window beside the shown figure (a quad
/// straddling its edge is bounded outside it), and none reaches into the shown figure but the shown quads' own (a
/// quad touching its edge is never drawn along it a second time). Controls: the rule that dropped a touching copy
/// leaves the strips bare past the root; the rule that drew every kept quad whole draws a touching root quad's edge
/// along the grid-aligned figure's edge.
#[test]
fn f3_fills_window_mock_bounds_beside_the_figure_past_the_root() {
    let span = layout().placement().span();
    for view in VIEWS {
        let plane = plane_at(view);
        let lines = quads::bounds_over(&plane, span);
        check_strips_bounded(&edges(&lines), span, &format!("{view:?}"));
        check_only_shown_inside(&lines, &quads::bounds(&plane), &format!("{view:?}"));
    }
    let past = plane_at(VIEWS[2]);
    let old = dropped_on_touch(&past, span);
    rejects(
        "the bounds dropped where a copy touches the shown view",
        || check_strips_bounded(&old, span, "dropped"),
    );
    let grid = plane_at(VIEWS[0]);
    let old = dropped_on_touch(&grid, span);
    rejects("a touching root quad drawn whole", || {
        check_only_shown_inside(&whole(&old), &quads::bounds(&grid), "whole")
    });
}

/// `on_shown` at its edges: `[0, 1]²` and [`quads::ON_SHOWN_SLACK`] past it each way is on the shown figure, farther
/// is not; and an edge drawn only outside the shown figure lying wholly on it is left out, one with an end past it kept
/// whole.
#[test]
fn f3_fills_window_mock_on_shown_at_its_edges() {
    use crate::mock::quads::{on_shown, ON_SHOWN_SLACK as e};
    for p in [
        [0.0, 0.0],
        [1.0, 1.0],
        [0.5, 0.5],
        [-e, 1.0 + e],
        [1.0 + e, -e],
    ] {
        assert!(on_shown(p), "{p:?} on the shown figure");
    }
    for p in [
        [-2.0 * e, 0.5],
        [0.5, -2.0 * e],
        [1.0 + 2.0 * e, 0.5],
        [0.5, 1.0 + 2.0 * e],
    ] {
        assert!(!on_shown(p), "{p:?} past the shown figure");
    }
    // Grid-aligned, a root quad touching the shown figure's edge: its edge along that edge left out, the rest flagged.
    let grid = plane_at(VIEWS[0]);
    let span = layout().placement().span();
    let lines = quads::bounds_over(&grid, span);
    assert!(lines.iter().any(|(_, outside)| *outside));
    for (l, outside) in &lines {
        assert!(
            !*outside || !l.iter().all(|p| on_shown(*p)),
            "{l:?} kept on the shown figure"
        );
    }
    rejects("an edge on the shown figure counted past it", || {
        assert!(!on_shown([1.0 + e, 0.5]))
    });
}

/// A line drawn only outside the shown figure, across the window through the middle of the shown figure, each way:
/// its pixels reach the shown rect's edge on every side, the pixel beside each edge lit, and none is inside the rect.
/// Control: the same lines drawn whole light pixels inside the rect.
#[test]
fn f3_fills_window_mock_outside_lines_meet_the_rect_edge() {
    let canvas = canvas();
    let rect = shown_px();
    let view = VIEWS[0];
    let across = |outside| {
        vec![
            ([[-3.0, 0.5], [4.0, 0.5]], outside),
            ([[0.5, -3.0], [0.5, 4.0]], outside),
        ]
    };
    let bare = stand_in_with(&canvas, view, &Vec::new());
    let lit = |rgba: &[u8]| -> Vec<(usize, usize)> {
        let mut at = Vec::new();
        for y in 0..SIZE[1] as usize {
            for x in 0..SIZE[0] as usize {
                if pixel(rgba, x, y) != pixel(&bare, x, y) {
                    at.push((x, y));
                }
            }
        }
        at
    };
    let inside =
        |(x, y): (usize, usize)| (rect[0]..rect[2]).contains(&x) && (rect[1]..rect[3]).contains(&y);
    let outside = lit(&stand_in_with(&canvas, view, &across(true)));
    assert!(!outside.is_empty(), "the lines lit pixels");
    assert!(
        outside.iter().all(|p| !inside(*p)),
        "a line drawn only outside lit the shown rect"
    );
    let row = |x: usize| {
        outside
            .iter()
            .any(|&(px, py)| px == x && (rect[1]..rect[3]).contains(&py))
    };
    let col = |y: usize| {
        outside
            .iter()
            .any(|&(px, py)| py == y && (rect[0]..rect[2]).contains(&px))
    };
    for (side, met) in [
        ("left", row(rect[0] - 1)),
        ("right", row(rect[2])),
        ("top", col(rect[1] - 1)),
        ("bottom", col(rect[3])),
    ] {
        assert!(met, "the line stops short of the shown rect's {side} edge");
    }
    let drawn = lit(&stand_in_with(&canvas, view, &across(false)));
    rejects("the lines drawn whole", || {
        assert!(drawn.iter().all(|p| !inside(*p)))
    });
}

/// The app on the mock at the view `(u, v)` with quad lines on, captured with the layer shown and then hidden.
fn shown_and_hidden(canvas: &Arc<MockCanvas>, view: (f64, f64)) -> (Shot, Shot) {
    let mut mock = MockEngine::frozen();
    let mut z0 = mock.plane().z0;
    (z0[0], z0[1]) = view;
    mock.set_field(SetField {
        edit: Edit::Sim(engine::contract::set_field::SimField::Z0(z0)),
        no_history: false,
    });
    quad_lines_on(&mut mock);
    let mut app = App::new(MockSide::new(mock, Some(canvas.clone())), FORMAT);
    let mut h = Headless::new(SIZE, PIXELS_PER_POINT);
    for _ in 0..3 {
        let _ = h.frame(&mut app, Vec::new());
    }
    let on = capture::render_frame(canvas, &mut app, &mut h);
    press(&mut h, &mut app, Key::F3, Modifiers::NONE);
    let _ = h.frame(&mut app, Vec::new());
    let off = capture::render_frame(canvas, &mut app, &mut h);
    (on, off)
}

/// The stand-in at `view` drawn alone over the window with `marks` as its quad lines.
fn stand_in_with(canvas: &Arc<MockCanvas>, view: (f64, f64), lines: &Flagged) -> Vec<u8> {
    let mut mock = MockEngine::frozen();
    let mut z0 = mock.plane().z0;
    (z0[0], z0[1]) = view;
    mock.set_field(SetField {
        edit: Edit::Sim(engine::contract::set_field::SimField::Z0(z0)),
        no_history: false,
    });
    let marks = lines
        .iter()
        .map(|([a, b], outside)| crate::mock::canvas::Line {
            ends: [a.map(|v| v as f32), b.map(|v| v as f32)],
            rgba: crate::mock::QUAD_LINES_RGBA,
            outside: *outside,
        })
        .collect();
    canvas.set_chart(mock.plane());
    canvas.set_placement(layout().placement(), marks);
    let window = layout().window;
    let callback = egui_wgpu::Callback::new_paint_callback(
        window,
        FigureCallback {
            canvas: Arc::new(FigureCanvas(canvas.clone())),
            format: FORMAT,
            export: Default::default(),
        },
    );
    let primitive = egui::ClippedPrimitive {
        clip_rect: window,
        primitive: egui::epaint::Primitive::Callback(callback),
    };
    capture::render(
        &**canvas,
        &Default::default(),
        &[primitive],
        clear_colour(&egui::Visuals::dark()),
    )
}

/// Grid-aligned and past the root, with quad lines on, the two F3 states draw the shown figure identically, and as
/// the shown quads' bounds alone draw it (no edge drawn twice there); and F3 off bounds the strips beside it.
/// Controls: a rect grown by a pixel differs; the old whole-quad rule draws the grid-aligned figure's edge twice.
#[test]
fn f3_fills_window_mock_views_identical_over_the_rect() {
    let canvas = canvas();
    let rect = untouched_px();
    let span = layout().placement().span();
    for view in VIEWS {
        let (on, off) = shown_and_hidden(&canvas, view);
        check_same_over(
            &on.rgba,
            &off.rgba,
            rect,
            &format!("{view:?}, quad lines on"),
        );
        // The bounds over the window's span, as the app draws them: a quad ending on the figure's edge is bounded there.
        let alone = stand_in_with(&canvas, view, &quads::bounds_over(&plane_at(view), span));
        check_same_over(
            &on.rgba,
            &alone,
            rect,
            &format!("{view:?}, the shown quads alone"),
        );
        rejects("a rect grown by a pixel", || {
            check_same_over(
                &on.rgba,
                &off.rgba,
                [rect[0] - 1, rect[1], rect[2], rect[3]],
                "grown",
            )
        });
        // Beside the figure, left of it, every column crosses a bound with F3 off.
        let bare = stand_in_with(&canvas, view, &Vec::new());
        for x in 0..rect[0] - 4 {
            assert!(
                (rect[1]..rect[3]).any(|y| pixel(&off.rgba, x, y) != pixel(&bare, x, y)),
                "{view:?}: column {x} beside the figure has no bound"
            );
        }
    }
    let old = stand_in_with(
        &canvas,
        VIEWS[0],
        &whole(&dropped_on_touch(&plane_at(VIEWS[0]), span)),
    );
    let (on, _) = shown_and_hidden(&canvas, VIEWS[0]);
    rejects("the touching root quads' edges drawn whole", || {
        check_same_over(&on.rgba, &old, rect, "whole")
    });
}

mod f3_placement {
    use std::sync::Arc;

    use crate::app::{clear_colour, App};
    use crate::capture::{self, render_frame, Shot, Step, FORMAT, PIXELS_PER_POINT, SIZE};
    use crate::headless::Headless;
    use crate::layout::Layout;
    use crate::mock::canvas::MockCanvas;
    use crate::mock::MockEngine;
    use crate::side::{EngineSide, MockSide};
    use eframe::egui::{self, Event, Key, Modifiers};
    use engine::contract::canvas::hatch::{hatch, hatch_stripe};
    use engine::contract::canvas::Canvas;
    use engine::contract::render_state::Overlays;
    use engine::contract::set_field::{Edit, RenderField, SetField, SimField};
    use engine::contract::sim_config::Plane;
    use engine::contract::view_ui::{Mode, Window};

    const W: usize = SIZE[0] as usize;
    const H: usize = SIZE[1] as usize;

    /// Asserts that `check` panics: the check can fail.
    fn rejects(what: &str, check: impl FnOnce()) {
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(check));
        assert!(
            outcome.is_err(),
            "the check passed on {what}, which it must reject"
        );
    }

    fn canvas() -> Arc<MockCanvas> {
        Arc::new(MockCanvas::new().expect("a GPU adapter for the mock's canvas"))
    }

    fn headless() -> Headless {
        Headless::new(SIZE, PIXELS_PER_POINT)
    }

    fn layout() -> Layout {
        Layout::new(headless().screen(), PIXELS_PER_POINT)
    }

    /// The shown figure's rect in the capture's whole pixels, `[x0, y0, x1, y1)`.
    fn shown_px() -> [usize; 4] {
        let r = layout().field;
        [r.min.x, r.min.y, r.max.x, r.max.y].map(|v| (v * PIXELS_PER_POINT).round() as usize)
    }

    /// The figure canvas's rect in whole pixels, where the layer shown draws the figure.
    fn figure_px() -> [usize; 4] {
        let r = layout().figure;
        [r.min.x, r.min.y, r.max.x, r.max.y].map(|v| (v * PIXELS_PER_POINT).round() as usize)
    }

    fn inside(r: [usize; 4], x: usize, y: usize) -> bool {
        (r[0]..r[2]).contains(&x) && (r[1]..r[3]).contains(&y)
    }

    fn px(rgba: &[u8], x: usize, y: usize) -> [u8; 4] {
        let i = (y * W + x) * 4;
        rgba[i..i + 4].try_into().unwrap()
    }

    fn clear() -> [u8; 4] {
        clear_colour(&egui::Visuals::dark()).to_array()
    }

    /// An app on the frozen mock, drawing through `canvas` (`None`: no figure), and its headless context, settled.
    fn app_on(canvas: Option<Arc<MockCanvas>>) -> (App<MockSide>, Headless) {
        let mut app = App::new(MockSide::new(MockEngine::frozen(), canvas), FORMAT);
        let mut h = headless();
        settle(&mut h, &mut app);
        (app, h)
    }

    /// Frames enough for an edit to reach the snapshot.
    fn settle(h: &mut Headless, app: &mut App<MockSide>) {
        for _ in 0..4 {
            let _ = h.frame(app, Vec::new());
        }
    }

    fn press(h: &mut Headless, app: &mut App<MockSide>, key: Key) {
        for events in capture::key(key, Modifiers::NONE) {
            let _ = h.frame(app, events);
        }
        settle(h, app);
    }

    fn edit(h: &mut Headless, app: &mut App<MockSide>, field: SimField) {
        app.set_field(SetField {
            edit: Edit::Sim(field),
            no_history: false,
        });
        settle(h, app);
    }

    fn quad_lines_on(h: &mut Headless, app: &mut App<MockSide>) {
        app.set_field(SetField {
            edit: Edit::Render(RenderField::Overlays(Overlays {
                quad_lines: true,
                ..Default::default()
            })),
            no_history: false,
        });
        settle(h, app);
    }

    fn add(a: &[f64; 8], k: f64, b: &[f64; 8]) -> [f64; 8] {
        std::array::from_fn(|i| a[i] + k * b[i])
    }

    /// The undo depth, the `SetField`s the contract's log holds and the chart: what a view-only toggle must leave alone.
    fn state(app: &App<MockSide>) -> (u32, usize, Plane) {
        let set_fields = app
            .console()
            .iter()
            .filter(|e| e.message.starts_with("SetField"))
            .count();
        (
            app.snapshot().history.undo_depth,
            set_fields,
            app.snapshot().sim.plane.clone(),
        )
    }

    /// `draws`, each canvas into its viewport `[x, y, w, h]` (whole pixels), on a `size` target first cleared to black,
    /// in one pass on `device`'s canvas: the pixels, RGBA8 row-major, unpadded.
    fn offscreen(on: &MockCanvas, size: [u32; 2], draws: &[(&dyn Canvas, [u32; 4])]) -> Vec<u8> {
        let context = on.context();
        let (device, queue) = (&context.device, &context.queue);
        let extent = wgpu::Extent3d {
            width: size[0],
            height: size[1],
            depth_or_array_layers: 1,
        };
        let target = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("qa offscreen"),
            size: extent,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT.union(wgpu::TextureUsages::COPY_SRC),
            view_formats: &[],
        });
        let view = target.create_view(&Default::default());
        let row = size[0] * 4;
        let padded = row.div_ceil(256) * 256;
        let readback = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("qa readback"),
            size: u64::from(padded * size[1]),
            usage: wgpu::BufferUsages::MAP_READ.union(wgpu::BufferUsages::COPY_DST),
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            for (c, [x, y, w, h]) in draws {
                pass.set_viewport(*x as f32, *y as f32, *w as f32, *h as f32, 0.0, 1.0);
                c.draw_figure(&mut pass, FORMAT);
            }
        }
        encoder.copy_texture_to_buffer(
            target.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded),
                    rows_per_image: Some(size[1]),
                },
            },
            extent,
        );
        queue.submit([encoder.finish()]);
        let slice = readback.slice(..);
        slice.map_async(wgpu::MapMode::Read, |r| r.expect("readback map failed"));
        device
            .poll(wgpu::PollType::wait_indefinitely())
            .expect("device poll failed");
        let bytes = slice.get_mapped_range().expect("readback range").to_vec();
        readback.unmap();
        bytes
            .chunks(padded as usize)
            .flat_map(|r| r[..row as usize].to_vec())
            .collect()
    }

    // --- Affine past the shown rect, at the same scale, in every direction ----------------------------------------------

    /// Over `rect`, `shown` at `(x, y)` against `off` at
    /// `(x − dx, y − dy)`: how many pixels differ by more than `TOL` in a channel, how many were compared, and how many of
    /// those lie outside the shown rect in `off`.
    fn shifted_gap(
        shown: &[u8],
        off: &[u8],
        rect: [usize; 4],
        d: [i64; 2],
    ) -> (usize, usize, usize) {
        let figure = shown_px();
        let (mut bad, mut compared, mut past) = (0, 0, 0);
        for y in rect[1]..rect[3] {
            for x in rect[0]..rect[2] {
                let (ox, oy) = (x as i64 - d[0], y as i64 - d[1]);
                if ox < 0 || oy < 0 || ox >= W as i64 || oy >= H as i64 {
                    continue;
                }
                let (ox, oy) = (ox as usize, oy as usize);
                compared += 1;
                if !inside(figure, ox, oy) {
                    past += 1;
                }
                let (a, b) = (px(shown, x, y), px(off, ox, oy));
                if (0..3).any(|c| a[c].abs_diff(b[c]) > TOL) {
                    bad += 1;
                }
            }
        }
        (bad, compared, past)
    }

    /// The per-channel allowance for f32 rounding of a different `z₀` in the stand-in's smooth noise.
    const TOL: u8 = 2;

    /// At most one compared pixel in this many may differ by more than [`TOL`]: the stand-in's bands are `fract(4n)`, so
    /// a pixel on a band's edge flips colour under f32 rounding (measured: 1 pixel in about 540 000). A pan a pixel short
    /// moves every band edge, some percent of the pixels.
    const FLIPS: usize = 10_000;

    fn check_shifted(shown: &[u8], off: &[u8], rect: [usize; 4], d: [i64; 2], what: &str) -> usize {
        let (bad, compared, past) = shifted_gap(shown, off, rect, d);
        assert!(
            bad * FLIPS <= compared,
            "{what}: the field past the shown rect is not the field panned into it ({bad} of {compared} pixels differ)"
        );
        past
    }

    /// The F3-off capture past the shown rect is the field the shown layout draws inside it once panned there: for each
    /// of the four sides, a pan of `z₀` by the strip's width in pixels (`2 d / width · q₁`, or `q₂` for height, `t` Y-up)
    /// brings the strip into the shown rect, and the shown capture there equals the F3-off capture `d` pixels away. So
    /// the extra field is the same chart, affine, at the same scale, each point where the shown layout puts it; at the
    /// default basis and zoomed in ×2. The allowance ([`TOL`], [`FLIPS`]) is f32 rounding of a different `z₀`, not a
    /// scale or an offset: a pan one pixel short, or the shown view stretched to the window, fails.
    #[test]
    fn f3_off_past_the_rect_is_the_field_panned_into_it() {
        let canvas = canvas();
        let f = shown_px();
        let (fw, fh) = ((f[2] - f[0]) as f64, (f[3] - f[1]) as f64);
        // Each strip fits in the shown rect, so one pan brings all of it in.
        assert!(
            f[0] as f64 <= fw
                && (W - f[2]) as f64 <= fw
                && f[1] as f64 <= fh
                && (H - f[3]) as f64 <= fh
        );
        for zoom in [1.0, 0.5] {
            let (mut app, mut h) = app_on(Some(canvas.clone()));
            let plane = app.snapshot().sim.plane.clone();
            let (q1, q2) = (plane.q1.map(|v| v * zoom), plane.q2.map(|v| v * zoom));
            if zoom != 1.0 {
                edit(&mut h, &mut app, SimField::Basis { q1, q2 });
            }
            let z0 = app.snapshot().sim.plane.z0;
            press(&mut h, &mut app, Key::F3);
            assert!(!app.shown);
            let off = render_frame(&canvas, &mut app, &mut h);
            // The strips: left, right, top, bottom; `d` the shift in pixels from the F3-off capture to the panned shown
            // one, and the strip's area.
            let sides: [(&str, [i64; 2], [f64; 8], usize); 4] = [
                (
                    "left",
                    [f[0] as i64, 0],
                    add(&z0, -2.0 * f[0] as f64 / fw, &q1),
                    f[0] * (f[3] - f[1]),
                ),
                (
                    "right",
                    [-((W - f[2]) as i64), 0],
                    add(&z0, 2.0 * (W - f[2]) as f64 / fw, &q1),
                    (W - f[2]) * (f[3] - f[1]),
                ),
                (
                    "top",
                    [0, f[1] as i64],
                    add(&z0, 2.0 * f[1] as f64 / fh, &q2),
                    f[1] * (f[2] - f[0]),
                ),
                (
                    "bottom",
                    [0, -((H - f[3]) as i64)],
                    add(&z0, -2.0 * (H - f[3]) as f64 / fh, &q2),
                    (H - f[3]) * (f[2] - f[0]),
                ),
            ];
            for (side, d, panned, strip) in sides {
                let (mut shown_app, mut sh) = app_on(Some(canvas.clone()));
                if zoom != 1.0 {
                    edit(&mut sh, &mut shown_app, SimField::Basis { q1, q2 });
                }
                edit(&mut sh, &mut shown_app, SimField::Z0(panned));
                assert!(shown_app.shown);
                let shown = render_frame(&canvas, &mut shown_app, &mut sh);
                let what = format!("zoom {zoom}, {side}");
                let past = check_shifted(&shown.rgba, &off.rgba, f, d, &what);
                assert_eq!(past, strip, "{what}: the whole strip compared");
                // Control: a pan one pixel short is another picture.
                let short = [d[0] - d[0].signum(), d[1] - d[1].signum()];
                rejects(&format!("{what}, a pixel short"), || {
                    check_shifted(&shown.rgba, &off.rgba, f, short, "short");
                });
            }
            // Control: the shown view stretched to the window (the field's [0, 1]² over the whole window) is not the F3-off
            // capture past the rect.
            let stretched = {
                let c: &MockCanvas = &canvas;
                c.set_chart(&app.snapshot().sim.plane);
                c.set_marks(Vec::new());
                offscreen(&canvas, SIZE, &[(c, [0, 0, SIZE[0], SIZE[1]])])
            };
            rejects(&format!("zoom {zoom}, the shown view stretched"), || {
                check_shifted(&stretched, &off.rgba, [0, 0, f[0], H], [0, 0], "stretched");
            });
        }
    }

    // --- The placement stays the figure's ---------------------------------------------------------------------------------

    /// `rect` (whole pixels) of the capture, shrunk by `inset` (left, top, right, bottom), against `reference`, a
    /// `rect`-sized render drawn at the origin, within the f32 rounding [`TOL`] and [`FLIPS`] allow for a viewport placed
    /// elsewhere on the target.
    fn check_region(
        rgba: &[u8],
        rect: [usize; 4],
        reference: &[u8],
        inset: [usize; 4],
        what: &str,
    ) {
        let rw = rect[2] - rect[0];
        let (mut bad, mut compared) = (0, 0);
        for y in rect[1] + inset[1]..rect[3] - inset[3] {
            for x in rect[0] + inset[0]..rect[2] - inset[2] {
                let i = ((y - rect[1]) * rw + (x - rect[0])) * 4;
                let (a, b) = (px(rgba, x, y), &reference[i..i + 4]);
                compared += 1;
                if (0..3).any(|c| a[c].abs_diff(b[c]) > TOL) {
                    bad += 1;
                }
            }
        }
        assert!(
            compared > 0 && bad * FLIPS <= compared,
            "{what}: {bad} of {compared} pixels differ from the reference"
        );
    }

    /// The quick render's inset: two pixels each side, and on the right the width of egui's floating scroll bar, which
    /// the Chart builder's scroll area draws over its content's right edge.
    const QUICK_INSET: [usize; 4] = [2, 2, 24, 2];

    /// The depth, in pixels, of the shading egui's scroll area draws over its content at the bottom edge of its view.
    const SCROLL_FADE: usize = 64;

    fn whole(r: egui::Rect) -> [usize; 4] {
        [r.min.x, r.min.y, r.max.x, r.max.y].map(|v| (v * PIXELS_PER_POINT).round() as usize)
    }

    /// The horizon the Chart builder's quick render marches to.
    const QUICK_HORIZON: f64 = crate::windows::chart_builder::quick_render::HORIZON;

    /// The quick render's rect `corners` (fractional pixels, min and max) of the capture, shrunk by `inset`, against
    /// `cells` (`grid` wide and high, `y` up) as the render draws them: nearest-sampled, a cell's colour its outcome's
    /// palette entry. A blank cell shows the background and is not compared, nor is a pixel near a cell's edge, where
    /// the rect's rounding to whole pixels decides the cell. Held to the same [`TOL`] and [`FLIPS`].
    fn check_cells(
        rgba: &[u8],
        corners: [(f64, f64); 2],
        inset: [usize; 4],
        grid: [usize; 2],
        cells: &[Option<engine::first_slice::Outcome>],
        what: &str,
    ) {
        use crate::windows::chart_builder::quick_render::colour;
        let ([x0, y0], [x1, y1]) = ([corners[0].0, corners[0].1], [corners[1].0, corners[1].1]);
        let (lo, hi) = (
            [x0.round() as usize, y0.round() as usize],
            [x1.round() as usize, y1.round() as usize],
        );
        let (mut bad, mut compared) = (0, 0);
        for y in lo[1] + inset[1]..hi[1] - inset[3] {
            for x in lo[0] + inset[0]..hi[0] - inset[2] {
                let u = (x as f64 + 0.5 - x0) / (x1 - x0) * grid[0] as f64;
                let v = (y as f64 + 0.5 - y0) / (y1 - y0) * grid[1] as f64;
                let edge = |t: f64| (t - t.round()).abs() < 0.2;
                if edge(u) || edge(v) {
                    continue;
                }
                let (col, row) = (u as usize, grid[1] - 1 - v as usize);
                let Some(cell) = cells.get(row * grid[0] + col) else {
                    continue;
                };
                if cell.is_none() {
                    continue;
                }
                let want = colour(cell);
                let a = px(rgba, x, y);
                compared += 1;
                if [want.r(), want.g(), want.b()]
                    .iter()
                    .enumerate()
                    .any(|(c, w)| a[c].abs_diff(*w) > TOL)
                {
                    bad += 1;
                }
            }
        }
        assert!(
            compared > 0 && bad * FLIPS <= compared,
            "{what}: {bad} of {compared} pixels differ from the reference"
        );
    }

    /// The figure's placement, and a region flagged invalid past it, never reach the Chart builder's quick render or the
    /// Stain editor's preview, drawn in the same session after the figure: each is the field over its own viewport, as the
    /// canvas draws it alone (render_gui_spec §G7: "square, as the view"; Part II §1's preview of the figure).
    #[test]
    fn placement_never_reaches_the_quick_render_or_the_preview() {
        let canvas = canvas();
        let (mut app, mut h) = app_on(Some(canvas.clone()));
        // The figure drawn hidden and shown, a region left of it flagged invalid: the placed draw's state is all set.
        canvas.flag_invalid([-10.0, -10.0, 0.0, 10.0]);
        press(&mut h, &mut app, Key::F3);
        let _ = render_frame(&canvas, &mut app, &mut h);
        press(&mut h, &mut app, Key::F3);
        app.view.windows.open.push(Window::ChartBuilder);
        settle(&mut h, &mut app);
        // The builder's content is taller than its window: scroll until the quick render is in view.
        let frame = layout().manifold_view;
        let in_view = |app: &App<MockSide>| {
            app.windows
                .chart
                .previews
                .is_some_and(|p| frame.shrink(4.0).contains_rect(p[1]))
        };
        let _ = h.frame(&mut app, vec![Event::PointerMoved(frame.center())]);
        for _ in 0..40 {
            if in_view(&app) {
                break;
            }
            let _ = h.frame(
                &mut app,
                vec![Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Line,
                    delta: egui::vec2(0.0, -2.0),
                    phase: egui::TouchPhase::Move,
                    modifiers: Modifiers::NONE,
                }],
            );
            settle(&mut h, &mut app);
        }
        assert!(in_view(&app), "the quick render never scrolled into view");
        // The render is a CPU job off the UI thread: wait for it, then take the frame it is drawn in.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(240);
        while std::time::Instant::now() < deadline {
            if app.windows.chart.quick.texture().is_some() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
            let _ = h.frame(&mut app, Vec::new());
        }
        let texture = app
            .windows
            .chart
            .quick
            .texture()
            .expect("the quick render finished")
            .size();
        let shot = render_frame(&canvas, &mut app, &mut h);
        let quick = app
            .windows
            .chart
            .previews
            .expect("the Chart builder drew its previews")[1];
        let q = whole(quick);
        let size = [(q[2] - q[0]) as u32, (q[3] - q[1]) as u32];
        assert!(
            size[0] >= 32 && size[1] >= 32,
            "the quick render is {size:?}"
        );
        // The reference: the same draft rendered alone on the engine, with no figure and no placement in the session.
        let draft = &app.windows.chart;
        let chart = engine::chart_preview::build(&draft.engine(), draft.around())
            .expect("the draft builds");
        let cells = engine::chart_preview::quick_render(&chart, texture, QUICK_HORIZON, &|| true)
            .expect("the engine renders the draft");
        // Only the rows clear of the scroll area's bottom edge.
        let bottom = whole(frame)[3] - SCROLL_FADE;
        let mut inset = QUICK_INSET;
        inset[3] = inset[3].max(q[3].saturating_sub(bottom));
        assert!(
            q[3] - inset[3] >= q[1] + 64,
            "fewer than 64 rows of the quick render in view"
        );
        let at = |x: f32, y: f32| ((x * PIXELS_PER_POINT) as f64, (y * PIXELS_PER_POINT) as f64);
        let (min, max) = (at(quick.min.x, quick.min.y), at(quick.max.x, quick.max.y));
        check_cells(
            &shot.rgba,
            [min, max],
            inset,
            texture,
            &cells,
            "the quick render",
        );
        // Control: the same cells with their rows reversed are another picture.
        let mut flipped = Vec::new();
        for row in cells.chunks(texture[0]).rev() {
            flipped.extend_from_slice(row);
        }
        assert_ne!(cells, flipped, "the draft's picture is not row-symmetric");
        rejects("the quick render's rows reversed", || {
            check_cells(&shot.rgba, [min, max], inset, texture, &flipped, "reversed")
        });
        // The Stain editor's preview, after the placed figure was drawn hidden and shown.
        app.view.windows.open.clear();
        press(&mut h, &mut app, Key::F3);
        let _ = render_frame(&canvas, &mut app, &mut h);
        press(&mut h, &mut app, Key::F3);
        let _ = render_frame(&canvas, &mut app, &mut h);
        app.view.mode = Mode::Stain;
        settle(&mut h, &mut app);
        let stain = render_frame(&canvas, &mut app, &mut h);
        let p = whole(app.stain.preview.expect("the Stain page drew its preview"));
        let psize = [(p[2] - p[0]) as u32, (p[3] - p[1]) as u32];
        assert!(psize[0] >= 32 && psize[1] >= 32, "the preview is {psize:?}");
        let preview = app.side().preview().expect("the mock's preview");
        let reference = offscreen(&canvas, psize, &[(&*preview, [0, 0, psize[0], psize[1]])]);
        check_region(&stain.rgba, p, &reference, [2; 4], "the Stain preview");
        // Control: the preview with the field at a placement, its [0, 1]² the middle half of its viewport (drawn over a
        // viewport twice its size, cut to its middle), is another picture.
        let big = [2 * psize[0], 2 * psize[1]];
        let wide = offscreen(&canvas, big, &[(&*preview, [0, 0, big[0], big[1]])]);
        let (bw, (ox, oy)) = (
            big[0] as usize,
            ((psize[0] / 2) as usize, (psize[1] / 2) as usize),
        );
        let middle: Vec<u8> = (0..psize[1] as usize)
            .flat_map(|y| (0..psize[0] as usize * 4).map(move |i| (y, i)))
            .map(|(y, i)| wide[((y + oy) * bw + ox) * 4 + i])
            .collect();
        rejects("the preview at a placement", || {
            check_region(&stain.rgba, p, &middle, [2; 4], "placed preview")
        });
    }

    // --- The quad lines cover the window --------------------------------------------------------------------------------

    /// Pixels that differ between two captures.
    fn diff(a: &[u8], b: &[u8]) -> Vec<bool> {
        a.chunks(4)
            .zip(b.chunks(4))
            .map(|(p, q)| p[..3] != q[..3])
            .collect()
    }

    /// For each column of `d` (a `W × H` mask) inside `cols`, whether it crosses a horizontal line of the mask (a run of at
    /// least `RUN` set pixels along the row through it), and for each row inside `rows`, whether it crosses a vertical one.
    const RUN: usize = 6;

    fn crossings(d: &[bool], cols: [usize; 2], rows: [usize; 2]) -> (Vec<usize>, Vec<usize>) {
        let at = |x: usize, y: usize| d[y * W + x];
        let run_x = |x: usize, y: usize| {
            let (mut a, mut b) = (x, x);
            while a > 0 && at(a - 1, y) {
                a -= 1;
            }
            while b + 1 < W && at(b + 1, y) {
                b += 1;
            }
            b - a + 1
        };
        let run_y = |x: usize, y: usize| {
            let (mut a, mut b) = (y, y);
            while a > 0 && at(x, a - 1) {
                a -= 1;
            }
            while b + 1 < H && at(x, b + 1) {
                b += 1;
            }
            b - a + 1
        };
        let bare_cols = (cols[0]..cols[1])
            .filter(|&x| !(rows[0]..rows[1]).any(|y| at(x, y) && run_x(x, y) >= RUN))
            .collect();
        let bare_rows = (rows[0]..rows[1])
            .filter(|&y| !(cols[0]..cols[1]).any(|x| at(x, y) && run_y(x, y) >= RUN))
            .collect();
        (bare_cols, bare_rows)
    }

    /// With quad lines on and F3 off, the fake quads' bounds cover the window, the extra quads at the shown quads' size
    ///: every column of the window crosses a quad's
    /// top or bottom edge and every row a quad's side, as every column and row of the shown rect does with the layer
    /// shown, the window being larger than the largest shown quad. A figure whose bounds stop short of the window's edge
    /// leaves columns or rows crossing none.
    #[test]
    fn f3_off_quad_lines_cover_the_window() {
        let canvas = canvas();
        let f = shown_px();
        let shot = |hide: bool, bounds: bool| {
            let (mut app, mut h) = app_on(Some(canvas.clone()));
            if bounds {
                quad_lines_on(&mut h, &mut app);
            }
            if hide {
                press(&mut h, &mut app, Key::F3);
            }
            render_frame(&canvas, &mut app, &mut h)
        };
        // The shown layout: inside the shown rect every column and row crosses a bound.
        let shown = diff(&shot(false, true).rgba, &shot(false, false).rgba);
        let (cols, rows) = crossings(&shown, [f[0], f[2]], [f[1], f[3]]);
        assert!(
            cols.is_empty() && rows.is_empty(),
            "the shown quads leave columns {} and rows {} bare",
            cols.len(),
            rows.len()
        );
        // F3 off: over the whole window.
        let off_on = shot(true, true);
        let off = diff(&off_on.rgba, &shot(true, false).rgba);
        let (cols, rows) = crossings(&off, [0, W], [0, H]);
        let span = |v: &[usize]| v.first().zip(v.last()).map(|(a, b)| [*a, *b + 1]);
        assert!(
            cols.is_empty() && rows.is_empty(),
            "with F3 off the quad lines leave {} columns bare ({:?}) and {} rows bare ({:?}), of a {W} × {H} window",
            cols.len(),
            span(&cols),
            rows.len(),
            span(&rows)
        );
        // Control: the bounds left in the shown rect leave the window's columns bare.
        let left: Vec<bool> = (0..W * H)
            .map(|i| off[i] && inside(f, i % W, i / W))
            .collect();
        rejects("the bounds left in the shown rect", || {
            let (cols, rows) = crossings(&left, [0, W], [0, H]);
            assert!(cols.is_empty() && rows.is_empty());
        });
    }

    // --- fallback -----------------------------------------------------------------------------------------------

    /// The hatch's colour at the capture's pixel `(x, y)`: `debug_invalid` at the pixel's centre.
    fn hatch_at(x: usize, y: usize) -> [u8; 4] {
        let [r, g, b] = hatch().colours[hatch_stripe([x as f64 + 0.5, y as f64 + 0.5])];
        [r, g, b, 255]
    }

    /// Every pixel outside `rect` is the hatch.
    fn check_hatched_outside(rgba: &[u8], rect: [usize; 4]) {
        for y in 0..H {
            for x in 0..W {
                if !inside(rect, x, y) {
                    assert_eq!(px(rgba, x, y), hatch_at(x, y), "not hatched at ({x}, {y})");
                }
            }
        }
    }

    /// View › Debug view on: one `SetField` of `RenderState`'s `debug_view`.
    fn debug_view_on(h: &mut Headless, app: &mut App<MockSide>) {
        app.set_field(SetField {
            edit: Edit::Render(RenderField::DebugView(true)),
            no_history: false,
        });
        settle(h, app);
    }

    /// With the mock's test hook flagging a region, F3 off draws its pixels, which are not part of the chart, as the
    /// canvas background, the clear colour, with no hatch, in the presentation view, and with the hatch in the debug view
    ///. Flagging the whole plane, the debug view hatches every pixel
    /// of the window, the shown rect included (D8: "a region reaching inside `[0,1]²` is drawn there too"), and the
    /// presentation view draws none but the clear colour. A flag on one side, past the shown rect, changes that side
    /// only, and leaves the shown rect as the shown layout draws it, so the two states stay pixel-identical over it.
    ///
    /// Before the debug view the flagged pixels past the rect were hatched in
    /// the one view there was, never the clear colour, and the shown rect was never flagged.
    #[test]
    fn f3_off_flagged_pixels_are_hatched_past_the_rect_only() {
        let canvas = canvas();
        let f = shown_px();
        let take = |hide: bool, debug: bool| {
            let (mut app, mut h) = app_on(Some(canvas.clone()));
            if debug {
                debug_view_on(&mut h, &mut app);
            }
            if hide {
                press(&mut h, &mut app, Key::F3);
            }
            render_frame(&canvas, &mut app, &mut h)
        };
        let (plain_on, plain_off) = (take(false, false), take(true, false));
        let plain_debug_off = take(true, true);
        assert_eq!(
            plain_debug_off.rgba, plain_off.rgba,
            "with nothing flagged the debug view changed the figure"
        );
        canvas.flag_invalid([-100.0, -100.0, 100.0, 100.0]);
        let (off, debug_off) = (take(true, false), take(true, true));
        // The debug view: the hatch at every pixel of the window, both stripes drawn, so not a flat colour.
        check_hatched_outside(&debug_off.rgba, [0, 0, 0, 0]);
        let colours = hatch().colours;
        for c in colours {
            assert!(
                debug_off.rgba.chunks(4).any(|p| p[..3] == c),
                "no {c:?} stripe"
            );
        }
        // The presentation view: the clear colour everywhere, no hatch.
        let clear = clear();
        assert!(
            off.rgba.chunks(4).all(|p| p == clear),
            "a pixel other than the clear colour with the plane flagged in the presentation view"
        );
        rejects("the stand-in past the rect", || {
            check_hatched_outside(&plain_off.rgba, f)
        });
        rejects("the presentation view hatched", || {
            check_hatched_outside(&off.rgba, f)
        });
        // A flag right of the shown rect only, past the window's right edge: the left strip and the shown rect stay the
        // stand-in; the right strip is the clear colour in the presentation view and the hatch in the debug view.
        canvas.flag_invalid([1.0, -100.0, 100.0, 100.0]);
        let (right, right_debug) = (take(true, false), take(true, true));
        for y in 0..H {
            for x in 0..f[2] {
                for (shot, what) in [(&right, "presentation"), (&right_debug, "debug")] {
                    assert_eq!(
                        px(&shot.rgba, x, y),
                        px(&plain_off.rgba, x, y),
                        "the {what} view's left of the right strip at ({x}, {y})"
                    );
                }
            }
            for x in f[2] + 1..W {
                assert_eq!(
                    px(&right.rgba, x, y),
                    clear,
                    "the presentation view's right strip at ({x}, {y})"
                );
                assert_eq!(
                    px(&right_debug.rgba, x, y),
                    hatch_at(x, y),
                    "the debug view's right strip at ({x}, {y})"
                );
            }
        }
        for y in f[1]..f[3] {
            for x in f[0]..f[2] {
                assert_eq!(
                    px(&right.rgba, x, y),
                    px(&plain_on.rgba, x, y),
                    "the shown rect at ({x}, {y})"
                );
            }
        }
        rejects("the left strip hatched", || {
            for y in 0..H {
                for x in 0..f[0] {
                    assert_eq!(px(&debug_off.rgba, x, y), px(&plain_off.rgba, x, y));
                }
            }
        });
        rejects("the right strip hatched in the presentation view", || {
            for y in 0..H {
                for x in f[2] + 1..W {
                    assert_eq!(px(&right_debug.rgba, x, y), clear);
                }
            }
        });
        canvas.flag_invalid([0.0; 4]);
    }

    // --- Present mode, and the layer shown again --------------------------------------------------------------------------

    /// The steps of the screenshot case `01_main/mock_present`, as checked in.
    fn present_steps() -> Vec<Step> {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/screenshot/01_main/cases.json"
        );
        let cases: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(path).expect("01_main's cases"))
                .expect("JSON");
        let case = cases["cases"]
            .as_array()
            .expect("a list")
            .iter()
            .find(|c| c["name"] == "mock_present")
            .expect("a mock_present case");
        case["surface"]["steps"]
            .as_array()
            .expect("steps")
            .iter()
            .map(|s| Step::parse(s.as_str().expect("a name")).expect("a step"))
            .collect()
    }

    /// The checked-in `mock_present` case enters present mode, whose capture is the F3-off one: the figure fills the
    /// window, no pixel the clear colour, no chrome named. Esc returns the capture before present mode pixel for pixel.
    #[test]
    fn present_case_fills_the_window_as_f3_off() {
        let canvas = canvas();
        let steps = present_steps();
        let present = capture::shoot(canvas.clone(), &steps);
        let f3_off = capture::shoot(canvas.clone(), &[Step::F3]);
        let clear = clear();
        assert!(
            present.rgba.chunks(4).all(|p| p != clear),
            "the clear colour in present mode"
        );
        assert!(
            present.rgba == f3_off.rgba,
            "present mode is not the F3-off capture"
        );
        assert!(present.names.is_empty(), "chrome named in present mode");
        let before = capture::shoot(canvas.clone(), &steps[..steps.len() - 1]);
        let back = capture::shoot(
            canvas.clone(),
            &[steps.as_slice(), &[Step::Escape]].concat(),
        );
        assert!(
            back.rgba == before.rgba,
            "Esc did not restore the capture before present mode"
        );
        rejects("the capture before present mode as present mode", || {
            assert!(before.rgba == present.rgba)
        });
    }

    /// With the layer shown, the figure is in its rect and nowhere else: outside the shown rect the capture is the capture
    /// of the same app drawing no figure, before F3 and after F3 twice. With it hidden, it fills the window. Neither
    /// toggle, nor present mode in and out, sends a SetField, adds an undo entry or moves the chart.
    #[test]
    fn layer_shown_returns_the_figure_to_its_rect_and_edits_nothing() {
        let canvas = canvas();
        let f = figure_px();
        let (mut bare_app, mut bh) = app_on(None);
        let bare = render_frame(&canvas, &mut bare_app, &mut bh);
        let (mut app, mut h) = app_on(Some(canvas.clone()));
        let before = state(&app);
        let check_outside = |a: &Shot, b: &Shot, what: &str| {
            for y in 0..H {
                for x in 0..W {
                    if !inside(f, x, y) {
                        assert_eq!(px(&a.rgba, x, y), px(&b.rgba, x, y), "{what} at ({x}, {y})");
                    }
                }
            }
        };
        let first = render_frame(&canvas, &mut app, &mut h);
        check_outside(&first, &bare, "shown, before F3");
        press(&mut h, &mut app, Key::F3);
        let hidden = render_frame(&canvas, &mut app, &mut h);
        assert_eq!(state(&app), before, "F3 off edited");
        press(&mut h, &mut app, Key::F3);
        let again = render_frame(&canvas, &mut app, &mut h);
        assert_eq!(state(&app), before, "F3 on again edited");
        check_outside(&again, &bare, "shown, after F3 twice");
        assert!(
            again.rgba == first.rgba,
            "F3 twice is not the first capture"
        );
        // Control: the hidden layer against the same app drawing no figure, its layer hidden too, differs outside the rect.
        press(&mut bh, &mut bare_app, Key::F3);
        let bare_hidden = render_frame(&canvas, &mut bare_app, &mut bh);
        rejects("the hidden layer's figure kept to its rect", || {
            check_outside(&hidden, &bare_hidden, "hidden")
        });
        // Present mode, in and out, by its own flag's keys: Enter on Present, Esc.
        for step in present_steps() {
            let key = match step {
                Step::Tab => Key::Tab,
                Step::Enter => Key::Enter,
                Step::ArrowRight => Key::ArrowRight,
                other => panic!("an unexpected step {other:?}"),
            };
            press(&mut h, &mut app, key);
        }
        assert!(
            app.present,
            "the mock_present case's keys entered present mode"
        );
        assert_eq!(state(&app), before, "present mode edited");
        press(&mut h, &mut app, Key::Escape);
        assert!(!app.present, "Esc left present mode");
        assert_eq!(state(&app), before, "Esc from present mode edited");
        // Control: a pan, an edit, is seen by the same check.
        let z0 = app.snapshot().sim.plane.z0;
        let q1 = app.snapshot().sim.plane.q1;
        edit(&mut h, &mut app, SimField::Z0(add(&z0, 0.1, &q1)));
        rejects("a pan", || assert_eq!(state(&app), before));
    }

    // --- Panned and grid-aligned views -----------------------------------------------------------------------------------

    /// The views the fill is checked at, besides the mock's initial one: `(u, v)`, `z₀`'s first two coordinates (the
    /// chart's `q₁`, `q₂` being the mock's unit `z_α`, `z_β`), and the zoom, a factor on the basis. Grid-aligned, the
    /// quads' edges on the shown rect's edges: `z₀` at the origin; and zoomed in ×2 with the view `[0, 1]²` in `(u, v)`.
    /// Panned: across the root's edge, and past it.
    const VIEWS: [(&str, (f64, f64), f64); 4] = [
        ("grid-aligned", (0.0, 0.0), 1.0),
        ("grid-aligned, zoomed in", (0.5, 0.5), 0.5),
        ("panned", (1.5, 0.41), 1.0),
        ("panned past the root", (-5.3, 3.7), 1.0),
    ];

    /// The app at `view`, with the quad lines on or off, the layer shown or hidden.
    fn at_view(
        canvas: &Arc<MockCanvas>,
        (_, (u, v), zoom): (&str, (f64, f64), f64),
        bounds: bool,
    ) -> (App<MockSide>, Headless) {
        let (mut app, mut h) = app_on(Some(canvas.clone()));
        let plane = app.snapshot().sim.plane.clone();
        if zoom != 1.0 {
            let (q1, q2) = (plane.q1.map(|x| x * zoom), plane.q2.map(|x| x * zoom));
            edit(&mut h, &mut app, SimField::Basis { q1, q2 });
        }
        let mut z0 = plane.z0;
        (z0[0], z0[1]) = (u, v);
        edit(&mut h, &mut app, SimField::Z0(z0));
        if bounds {
            quad_lines_on(&mut h, &mut app);
        }
        (app, h)
    }

    /// The capture at `view`: the layer shown, or hidden by F3.
    fn shot_at(
        canvas: &Arc<MockCanvas>,
        view: (&str, (f64, f64), f64),
        bounds: bool,
        hide: bool,
    ) -> Shot {
        let (mut app, mut h) = at_view(canvas, view, bounds);
        if hide {
            press(&mut h, &mut app, Key::F3);
        }
        render_frame(canvas, &mut app, &mut h)
    }

    /// `a` and `b` are the same pixel for pixel over `rect`.
    fn check_same_over(a: &[u8], b: &[u8], rect: [usize; 4], what: &str) {
        for y in rect[1]..rect[3] {
            for x in rect[0]..rect[2] {
                assert_eq!(px(a, x, y), px(b, x, y), "{what} at ({x}, {y})");
            }
        }
    }

    /// At grid-aligned and panned views, with the quad lines on (the overlay "covers the extra quads
    /// too"): over the shown rect the F3-off capture is pixel-identical to the F3-on one; F3 again restores the shown
    /// capture pixel for pixel; and with F3 off the bounds cover the window, every column crossing a quad's top or bottom
    /// edge and every row a quad's side. Controls: the shown capture without the bounds fails the check over the rect
    /// (where the shown figure has bounds), and the bounds left in the shown rect fail the coverage check.
    #[test]
    fn f3_off_bounds_at_panned_and_grid_aligned_views() {
        let canvas = canvas();
        let f = shown_px();
        for view in VIEWS {
            let name = view.0;
            let (mut app, mut h) = at_view(&canvas, view, true);
            let on = render_frame(&canvas, &mut app, &mut h);
            press(&mut h, &mut app, Key::F3);
            assert!(!app.shown);
            let off = render_frame(&canvas, &mut app, &mut h);
            press(&mut h, &mut app, Key::F3);
            let back = render_frame(&canvas, &mut app, &mut h);
            assert!(
                on.rgba == back.rgba,
                "{name}: F3 twice is not the shown capture"
            );
            check_same_over(
                &on.rgba,
                &off.rgba,
                f,
                &format!("{name}, F3 off against on"),
            );
            let bare_on = shot_at(&canvas, view, false, false);
            let inside_bounds = diff(&on.rgba, &bare_on.rgba);
            if (0..W * H).any(|i| inside_bounds[i] && inside(f, i % W, i / W)) {
                rejects(
                    &format!("{name}, the shown capture without its bounds"),
                    || check_same_over(&bare_on.rgba, &off.rgba, f, "bare"),
                );
            }
            let bounds = diff(&off.rgba, &shot_at(&canvas, view, false, true).rgba);
            let (cols, rows) = crossings(&bounds, [0, W], [0, H]);
            assert!(
                cols.is_empty() && rows.is_empty(),
                "{name}: with F3 off the quad lines leave {} columns and {} rows bare",
                cols.len(),
                rows.len()
            );
            let left: Vec<bool> = (0..W * H)
                .map(|i| bounds[i] && inside(f, i % W, i / W))
                .collect();
            rejects(
                &format!("{name}, the bounds left in the shown rect"),
                || {
                    let (cols, rows) = crossings(&left, [0, W], [0, H]);
                    assert!(cols.is_empty() && rows.is_empty());
                },
            );
        }
    }

    /// How far, in pixels, either side of the shown rect's edge a bound line is checked unbroken.
    const SEAM: usize = 4;

    /// Of the bound lines (a mask, as [`diff`] gives) crossing the shown rect's edge `rect` (a line [`RUN`] pixels long on
    /// each side of the edge, [`SEAM`] pixels clear of it outside): how many there are, and the ones broken in the `SEAM`
    /// pixels outside the edge, each as `(side, x, y)` of its first unset pixel.
    fn seams(d: &[bool], rect: [usize; 4]) -> (usize, Vec<(&'static str, usize, usize)>) {
        let at = |x: usize, y: usize| d[y * W + x];
        let (mut lines, mut broken) = (0, Vec::new());
        let mut check = |side: &'static str, inner: bool, outer: bool, gap: Vec<(usize, usize)>| {
            if inner && outer {
                lines += 1;
                if let Some(&(x, y)) = gap.iter().find(|&&(x, y)| !at(x, y)) {
                    broken.push((side, x, y));
                }
            }
        };
        let [x0, y0, x1, y1] = rect;
        for y in y0..y1 {
            check(
                "left",
                (x0..x0 + RUN).all(|x| at(x, y)),
                (x0 - SEAM - RUN..x0 - SEAM).all(|x| at(x, y)),
                (x0 - SEAM..x0).map(|x| (x, y)).collect(),
            );
            check(
                "right",
                (x1 - RUN..x1).all(|x| at(x, y)),
                (x1 + SEAM..x1 + SEAM + RUN).all(|x| at(x, y)),
                (x1..x1 + SEAM).map(|x| (x, y)).collect(),
            );
        }
        for x in x0..x1 {
            check(
                "top",
                (y0..y0 + RUN).all(|y| at(x, y)),
                (y0 - SEAM - RUN..y0 - SEAM).all(|y| at(x, y)),
                (y0 - SEAM..y0).map(|y| (x, y)).collect(),
            );
            check(
                "bottom",
                (y1 - RUN..y1).all(|y| at(x, y)),
                (y1 + SEAM..y1 + SEAM + RUN).all(|y| at(x, y)),
                (y1..y1 + SEAM).map(|y| (x, y)).collect(),
            );
        }
        (lines, broken)
    }

    /// With F3 off the figure fills the window, the shown rect no longer an edge of it ("the rest of the viewport just
    /// becomes the entire window"; the overlay "covers the extra quads too"): a quad line running across where the shown
    /// rect's edge was, inside it and past it, is drawn unbroken across that edge, so the hidden layout's rect leaves no
    /// seam in the bounds. Checked at the grid-aligned and panned views, where such lines cross each side. Controls: a
    /// mask with one pixel cleared beside the edge on a crossing line fails; the same mask with each crossing line filled
    /// across the edge passes, so the check can pass.
    #[test]
    fn f3_off_bounds_unbroken_across_the_shown_rect_edge() {
        let canvas = canvas();
        let f = shown_px();
        let mut seen = 0;
        let mut failures = Vec::new();
        for view in VIEWS {
            let bounds = diff(
                &shot_at(&canvas, view, true, true).rgba,
                &shot_at(&canvas, view, false, true).rgba,
            );
            let (lines, broken) = seams(&bounds, f);
            seen += lines;
            if !broken.is_empty() {
                failures.push(format!(
                    "{}: {} of {lines} lines broken, e.g. {:?}",
                    view.0,
                    broken.len(),
                    &broken[..broken.len().min(4)]
                ));
            }
            if lines > 0 {
                // Controls on this view's mask: every crossing line filled across the edge passes; one pixel cleared fails.
                let mut filled = bounds.clone();
                let mut fill = |xs: std::ops::Range<usize>, ys: std::ops::Range<usize>| {
                    for y in ys {
                        for x in xs.clone() {
                            filled[y * W + x] = true;
                        }
                    }
                };
                for (side, x, y) in &broken {
                    match *side {
                        "left" => fill(f[0] - SEAM..f[0], *y..*y + 1),
                        "right" => fill(f[2]..f[2] + SEAM, *y..*y + 1),
                        "top" => fill(*x..*x + 1, f[1] - SEAM..f[1]),
                        _ => fill(*x..*x + 1, f[3]..f[3] + SEAM),
                    }
                }
                let (n, still) = seams(&filled, f);
                assert!(
                    n == lines && still.is_empty(),
                    "{}: the filled control",
                    view.0
                );
                let y = (f[1]..f[3])
                    .find(|&y| (f[0] - SEAM - RUN..f[0] + RUN).all(|x| filled[y * W + x]));
                if let Some(y) = y {
                    filled[y * W + f[0] - 1] = false;
                    rejects(
                        &format!("{}, a pixel cleared beside the edge", view.0),
                        || assert!(seams(&filled, f).1.is_empty()),
                    );
                }
            }
        }
        assert!(
            seen > 0,
            "no bound line crosses the shown rect's edge at any view"
        );
        assert!(
            failures.is_empty(),
            "with F3 off the quad lines break where the shown rect's edge was:\n{}",
            failures.join("\n")
        );
    }
}
