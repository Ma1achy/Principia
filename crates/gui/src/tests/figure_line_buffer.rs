//! The strokes over the figure drawn from a buffer on the GPU (`crate::explore::line_buffer`). Each check also runs on
//! inputs it must reject, through `rejects_with`.
//!
//! Pass criteria, written before the runs:
//! - `lines_from_the_buffer_are_eguis_pixels`: every byte of every pixel is what egui draws of the same strokes as its
//!   own meshes, between a shape under them and one over them, at 1, 1.5 and 2 pixels a point, on a target that encodes
//!   sRGB itself and on two that don't. The strokes: outlined, dashed at the style's 85 %, at 40 % opacity and crossing
//!   themselves, closed, and running out of the clip on every side. At least 2,000 pixels differ from the picture with
//!   no lines. Controls: the buffer a frame behind; the lines not clipped; the 40 % lines at 41 %.
//! - `a_new_device_gets_the_lines_again`: the strokes drawn on one device, that device destroyed, and drawn on another
//!   are sent once to each, and the second's picture is what a buffer that never saw the first draws. Control: the
//!   first device's buffer taken for the second's.
//! - `a_still_view_sends_no_lines`: the real app at rest with its opening contour sets: over ten frames the strokes are
//!   sent no more, and what a frame sends, egui's own meshes with it, is under 0.5 MB. Its picture is egui's of the same
//!   strokes, every byte. Controls: the buffer dropped each frame; the strokes handed to egui as meshes.
//! - `a_drag_sends_the_lines_at_most_once_a_frame`: over twenty frames of a pan and twenty of a wheel zoom each frame
//!   sends the strokes at most once, at least ten of each twenty send them, and the rest after sends none. Control: each
//!   frame drawn twice with the buffer dropped between.

use std::sync::Arc;

use eframe::egui::{self, epaint::ClippedShape, pos2, vec2, Color32, Event, Rect, Shape};
use eframe::egui_wgpu;
use engine::contract::canvas::{Canvas, CanvasContext};
use engine::field::Cpu;
use engine::render::lines::draw::{build, Drawing, Request};
use engine::render::lines::ink::Func;
use engine::render::lines::model::{Library, LineRef, DASHED_SECONDARY, SCREEN_CONTOUR};
use engine::render::lines::polyline::{Polyline, Pt};

use super::support::{rejects_with, settle_lines, FORMAT};
use crate::app::App;
use crate::capture::PIXELS_PER_POINT;
use crate::explore::line_buffer::{LineBuffer, LineCallback, LineMesh};
use crate::explore::lines::meshes;
use crate::headless::Headless;
use crate::layout::Layout;
use crate::real::RealCanvas;
use crate::share::{read_figure, Frame, Overlay};
use crate::side::RealSide;

/// A canvas with no figure: the lines alone are drawn.
struct Blank(CanvasContext);

impl Canvas for Blank {
    fn context(&self) -> &CanvasContext {
        &self.0
    }

    fn draw_figure(&self, _pass: &mut wgpu::RenderPass<'_>, _format: wgpu::TextureFormat) {}
}

fn blank() -> Blank {
    Blank(crate::device::open("gui line buffer test").expect("a device"))
}

/// A canvas on a device of its own: [`crate::device::open`]'s is the process's one, which other tests draw on.
fn alone() -> Blank {
    let mut context = blank().0;
    (context.device, context.queue) =
        pollster::block_on(context.adapter.request_device(&Default::default())).expect("a device");
    Blank(context)
}

const WINDOW: Rect = Rect {
    min: pos2(0.0, 0.0),
    max: pos2(320.0, 240.0),
};

/// Its edges fall between pixels at 1.5 pixels a point.
const CLIP: Rect = Rect {
    min: pos2(31.0, 21.0),
    max: pos2(285.0, 207.0),
};

fn wave(y: f64, height: f64, turns: f64) -> Vec<Pt> {
    (0..=240)
        .map(|k| {
            let f = f64::from(k) / 240.0;
            let up = libm::sin(f * turns * core::f64::consts::TAU);
            [f * 320.0, y + height * up]
        })
        .collect()
}

/// The strokes of the pixel test, moved `down` points, the faint ones at `faint` opacity.
fn drawing(down: f64, faint: f64) -> Drawing {
    let library = Library::default();
    let request = |name: &str, opacity: Option<f64>, line: Polyline| {
        let mut style = library.resolve(&LineRef::named(name)).expect("a style");
        if let Some(opacity) = opacity {
            style.stroke.opacity = opacity;
            style.stroke.width = 7.0;
        }
        Request {
            line,
            style,
            label: None,
            text: None,
        }
    };
    let eight = (0..160)
        .map(|k| {
            let a = f64::from(k) * core::f64::consts::TAU / 160.0;
            [
                160.0 + 90.0 * libm::sin(a),
                115.0 + 60.0 * libm::sin(2.0 * a),
            ]
        })
        .collect();
    let mut requests = vec![
        request(
            SCREEN_CONTOUR,
            None,
            Polyline::open(wave(100.0, 120.0, 3.0)),
        ),
        request(
            DASHED_SECONDARY,
            None,
            Polyline::open(wave(120.0, 60.0, 2.0)),
        ),
        request(
            SCREEN_CONTOUR,
            Some(faint),
            Polyline {
                points: eight,
                closed: true,
            },
        ),
        request(
            DASHED_SECONDARY,
            Some(faint),
            Polyline::open(vec![[10.0, 230.0], [160.0, 110.0], [310.0, 5.0]]),
        ),
    ];
    for r in &mut requests {
        for p in &mut r.line.points {
            p[1] += down;
        }
    }
    build(&requests, &Func(|_| [0.2, 0.3, 0.1]), &|_, _| [0.0; 2])
}

fn clipped(clip_rect: Rect, shape: Shape) -> ClippedShape {
    ClippedShape { clip_rect, shape }
}

fn from_buffer(buffer: &LineBuffer, mesh: &Arc<LineMesh>, format: wgpu::TextureFormat) -> Shape {
    let callback = LineCallback {
        mesh: Arc::clone(mesh),
        buffer: buffer.clone(),
        format,
    };
    callback.shape(WINDOW)
}

/// The pixels of `lines` between a rect under them and a text over them.
fn picture(
    canvas: &Blank,
    format: wgpu::TextureFormat,
    pixels_per_point: f32,
    lines: Vec<ClippedShape>,
) -> Vec<u8> {
    let ctx = egui::Context::default();
    let mut input = egui::RawInput {
        screen_rect: Some(WINDOW),
        ..Default::default()
    };
    input
        .viewports
        .entry(egui::ViewportId::ROOT)
        .or_default()
        .native_pixels_per_point = Some(pixels_per_point);
    let mut output = ctx.run_ui(input, |ui| {
        let painter = ui.painter();
        let half = Rect::from_min_max(pos2(0.0, 0.0), pos2(170.0, 240.0));
        painter.rect_filled(half, 0.0, Color32::from_rgb(200, 90, 40));
        painter.text(
            pos2(160.0, 115.0),
            egui::Align2::CENTER_CENTER,
            "over the lines",
            egui::FontId::proportional(24.0),
            Color32::WHITE,
        );
    });
    let mut shapes = std::mem::take(&mut output.shapes);
    let over = shapes.pop().expect("the text");
    shapes.extend(lines);
    shapes.push(over);
    let overlay = Overlay {
        primitives: ctx.tessellate(shapes, pixels_per_point),
        textures: std::mem::take(&mut output.textures_delta.set)
            .into_iter()
            .flat_map(|(id, deltas)| deltas.into_iter().map(move |d| (id, d)))
            .collect(),
        pixels_per_point,
    };
    output.textures_delta.clear();
    let frame = Frame::of(WINDOW, WINDOW, pixels_per_point);
    read_figure(canvas, format, frame, 1, [30, 34, 60, 255], &overlay)
        .expect("drawn")
        .bytes
}

fn differ(a: &[u8], b: &[u8]) -> usize {
    assert_eq!(a.len(), b.len(), "the pictures' sizes");
    a.chunks(4).zip(b.chunks(4)).filter(|(a, b)| a != b).count()
}

fn check_equal(got: &[u8], want: &[u8]) {
    assert_eq!(differ(got, want), 0, "pixels not egui's");
}

#[test]
fn lines_from_the_buffer_are_eguis_pixels() {
    use wgpu::TextureFormat::{Bgra8Unorm, Rgba8Unorm, Rgba8UnormSrgb};
    let canvas = blank();
    let strokes = drawing(0.0, 0.4);
    let mesh = Arc::new(LineMesh::of(&strokes));
    let eguis = |clip| -> Vec<ClippedShape> {
        meshes(&strokes)
            .into_iter()
            .map(|m| clipped(clip, m.into()))
            .collect()
    };
    for format in [Rgba8Unorm, Bgra8Unorm, Rgba8UnormSrgb] {
        for ppp in [1.0, 1.5, 2.0] {
            let want = picture(&canvas, format, ppp, eguis(CLIP));
            let bare = picture(&canvas, format, ppp, Vec::new());
            let lit = differ(&want, &bare);
            assert!(lit >= 2000, "only {lit} pixels of lines");
            let drawn = |buffer: &LineBuffer, mesh: &Arc<LineMesh>, clip| {
                let shape = clipped(clip, from_buffer(buffer, mesh, format));
                picture(&canvas, format, ppp, vec![shape])
            };
            let buffer = LineBuffer::default();
            let got = drawn(&buffer, &mesh, CLIP);
            eprintln!(
                "{format:?} at {ppp}: {} of {lit} pixels of lines differ from egui's",
                differ(&got, &want)
            );
            check_equal(&got, &want);

            let not_eguis = "pixels not egui's";
            rejects_with("a buffer a frame behind", not_eguis, || {
                let buffer = LineBuffer::default();
                let before = Arc::new(LineMesh::of(&drawing(3.0, 0.4)));
                let _ = drawn(&buffer, &before, CLIP);
                buffer.pretend(&canvas.0.device, &mesh);
                check_equal(&drawn(&buffer, &mesh, CLIP), &want);
            });
            rejects_with("lines past the figure", not_eguis, || {
                check_equal(&drawn(&LineBuffer::default(), &mesh, WINDOW), &want);
            });
            rejects_with("another opacity", not_eguis, || {
                let other = Arc::new(LineMesh::of(&drawing(0.0, 0.41)));
                check_equal(&drawn(&LineBuffer::default(), &other, CLIP), &want);
            });
        }
    }
}

#[test]
fn a_new_device_gets_the_lines_again() {
    let mesh = Arc::new(LineMesh::of(&drawing(0.0, 0.4)));
    let drawn = |canvas: &Blank, buffer: &LineBuffer| {
        let shape = clipped(CLIP, from_buffer(buffer, &mesh, FORMAT));
        picture(canvas, FORMAT, 1.0, vec![shape])
    };
    let check = |taken: bool| {
        let (first, second) = (alone(), alone());
        let buffer = LineBuffer::default();
        let _ = drawn(&first, &buffer);
        let _ = drawn(&first, &buffer);
        assert_eq!(buffer.sent().len(), 1, "sends to the first device");
        first.0.device.destroy();
        if taken {
            buffer.pretend(&second.0.device, &mesh);
        }
        let got = drawn(&second, &buffer);
        assert_eq!(buffer.sent().len(), 2, "sends to both devices");
        check_equal(&got, &drawn(&second, &LineBuffer::default()));
    };
    check(false);
    // wgpu refuses the first device's buffer in the second's pass.
    rejects_with("the lost device's buffer", "Validation Error", || {
        check(true)
    });
}

/// The real app over the capture's view with its opening lines, and one renderer kept over its frames, as a window's is.
struct Rig {
    app: App<RealSide>,
    h: Headless,
    canvas: Arc<RealCanvas>,
    renderer: egui_wgpu::Renderer,
    view: wgpu::TextureView,
}

const SIZE: [u32; 2] = [1200, 800];

fn rig() -> Rig {
    let (side, canvas) = crate::cli::real::open_capture(&Cpu, [8, 8], None).expect("the real side");
    let device = &canvas.context().device;
    let renderer = egui_wgpu::Renderer::new(device, FORMAT, Default::default());
    let target = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("line buffer test"),
        size: wgpu::Extent3d {
            width: SIZE[0],
            height: SIZE[1],
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let view = target.create_view(&Default::default());
    let mut r = Rig {
        app: App::new(side, FORMAT),
        h: Headless::new(SIZE, PIXELS_PER_POINT),
        canvas,
        renderer,
        view,
    };
    r.settle();
    r
}

impl Rig {
    /// Frames until the field and the lines are at rest.
    fn settle(&mut self) {
        for _ in 0..6 {
            settle_lines(&mut self.app, &mut self.h);
            self.canvas.wait();
        }
        let _ = self.frame(Vec::new());
    }

    /// Lays out a frame on `events`.
    fn lay_out(&mut self, events: Vec<Event>) -> Vec<ClippedShape> {
        let mut output = self.h.frame(&mut self.app, events);
        std::mem::take(&mut output.shapes)
    }

    /// Renders `shapes`; the bytes of egui's own meshes, 20 a vertex and 4 an index.
    fn render(&mut self, shapes: Vec<ClippedShape>) -> u64 {
        let primitives = self.h.ctx.tessellate(shapes, PIXELS_PER_POINT);
        let context = self.canvas.context();
        let (device, queue) = (&context.device, &context.queue);
        // The atlas may grow in any frame; the whole history is small here, and an old delta written again is no harm.
        for (id, deltas) in &self.h.textures.set {
            for delta in deltas {
                self.renderer.update_texture(device, queue, *id, delta);
            }
        }
        let screen = egui_wgpu::ScreenDescriptor {
            size_in_pixels: SIZE,
            pixels_per_point: PIXELS_PER_POINT,
        };
        let mut encoder = device.create_command_encoder(&Default::default());
        let mut commands =
            self.renderer
                .update_buffers(device, queue, &mut encoder, &primitives, &screen);
        {
            let pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: Default::default(),
                })],
                ..Default::default()
            });
            self.renderer
                .render(&mut pass.forget_lifetime(), &primitives, &screen);
        }
        commands.push(encoder.finish());
        queue.submit(commands);
        primitives
            .iter()
            .map(|p| match &p.primitive {
                egui::epaint::Primitive::Mesh(m) => {
                    (m.vertices.len() * 20 + m.indices.len() * 4) as u64
                }
                egui::epaint::Primitive::Callback(_) => 0,
            })
            .sum()
    }

    fn frame(&mut self, events: Vec<Event>) -> u64 {
        let shapes = self.lay_out(events);
        self.render(shapes)
    }

    fn lines(&self) -> (Arc<LineMesh>, LineBuffer) {
        let (mesh, buffer) = self.app.lines.on_gpu();
        (mesh.expect("strokes"), buffer)
    }

    /// `shapes` with the strokes' callback replaced by egui's mesh of them.
    fn through_egui(&self, mut shapes: Vec<ClippedShape>) -> Vec<ClippedShape> {
        let callbacks: Vec<usize> = (0..shapes.len())
            .filter(|&i| matches!(shapes[i].shape, Shape::Callback(_)))
            .collect();
        assert_eq!(callbacks.len(), 2, "the figure's callback and the strokes'");
        shapes[callbacks[1]].shape = self.lines().0.as_egui().into();
        shapes
    }

    fn pixels(&self, shapes: Vec<ClippedShape>) -> Vec<u8> {
        let primitives = self.h.ctx.tessellate(shapes, PIXELS_PER_POINT);
        let clear = crate::app::clear_colour(&self.h.ctx.global_style().visuals);
        crate::capture::render_at(
            self.canvas.as_ref(),
            &self.h.textures,
            &primitives,
            clear,
            SIZE,
        )
    }
}

/// The most a still frame sends, in bytes.
const STILL_BYTES: u64 = 500_000;

#[derive(Clone, Copy, PartialEq)]
enum Fault {
    None,
    Dropped,
    ThroughEgui,
}

/// Ten frames with no input: the lines are sent in none. The most bytes one of them sent.
fn check_unsent(r: &mut Rig, fault: Fault) -> u64 {
    let (_, buffer) = r.lines();
    let before = buffer.sent().len();
    let mut most = 0;
    for _ in 0..10 {
        if fault == Fault::Dropped {
            buffer.forget();
        }
        let sent = buffer.sent().len();
        let mut shapes = r.lay_out(Vec::new());
        if fault == Fault::ThroughEgui {
            shapes = r.through_egui(shapes);
        }
        let eguis = r.render(shapes);
        most = most.max(eguis + buffer.sent()[sent..].iter().sum::<u64>());
    }
    let again = buffer.sent().len() - before;
    eprintln!("a still frame sends at most {most} bytes, its lines {again} times in ten frames");
    assert_eq!(again, 0, "a still view's lines sent again");
    most
}

fn check_still(r: &mut Rig, fault: Fault) {
    let most = check_unsent(r, fault);
    assert!(most < STILL_BYTES, "a still frame sends {most} bytes");
}

#[test]
fn a_still_view_sends_no_lines() {
    let mut r = rig();
    let (mesh, buffer) = r.lines();
    assert!(!mesh.is_empty() && !buffer.sent().is_empty(), "no lines");
    check_still(&mut r, Fault::None);
    let shapes = r.lay_out(Vec::new());
    let eguis = r.pixels(r.through_egui(shapes.clone()));
    check_equal(&r.pixels(shapes), &eguis);
    rejects_with("the buffer dropped each frame", "lines sent again", || {
        check_still(&mut r, Fault::Dropped)
    });
    rejects_with(
        "the strokes as egui's meshes",
        "a still frame sends",
        || check_still(&mut r, Fault::ThroughEgui),
    );
}

/// Twenty frames of `events`: how many sent the strokes. `twice` renders each frame twice, the buffer dropped between.
fn check_moving(r: &mut Rig, events: impl Fn(usize) -> Vec<Event>, twice: bool) {
    let (_, buffer) = r.lines();
    let mut frames = 0;
    for k in 0..20 {
        let before = buffer.sent().len();
        let shapes = r.lay_out(events(k));
        if twice {
            let _ = r.render(shapes.clone());
            buffer.forget();
        }
        let _ = r.render(shapes);
        let sends = buffer.sent().len() - before;
        assert!(sends <= 1, "the lines sent {sends} times in a frame");
        frames += sends;
    }
    eprintln!("{frames} of twenty moving frames sent the lines, once each");
    assert!(frames >= 10, "only {frames} frames moved the lines");
}

#[test]
fn a_drag_sends_the_lines_at_most_once_a_frame() {
    let mut r = rig();
    let centre = Layout::new(r.h.screen(), PIXELS_PER_POINT).field.center();
    let button = |pos, pressed| Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    let pan = |k: usize| {
        vec![Event::PointerMoved(
            centre + vec2(3.0, 2.0) * (k as f32 + 1.0),
        )]
    };
    let zoom = |_| {
        vec![Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: vec2(0.0, 12.0),
            phase: egui::TouchPhase::Move,
            modifiers: egui::Modifiers::NONE,
        }]
    };
    let press = |r: &mut Rig| {
        let _ = r.frame(vec![Event::PointerMoved(centre)]);
        let _ = r.frame(vec![button(centre, true)]);
    };
    press(&mut r);
    check_moving(&mut r, pan, false);
    let end = centre + vec2(60.0, 40.0);
    let _ = r.frame(vec![button(end, false)]);
    check_moving(&mut r, zoom, false);
    // On a fresh view: past the zoom above there may be no line in view to send twice.
    let mut fresh = rig();
    press(&mut fresh);
    rejects_with("the lines sent twice", "times in a frame", || {
        check_moving(&mut fresh, pan, true)
    });
    // The wheel's glide comes to rest.
    for _ in 0..30 {
        let _ = r.frame(Vec::new());
    }
    r.settle();
    // Not the bytes: the Trajectory panel now holds the orbit under the pointer, whose paths egui sends.
    let _ = check_unsent(&mut r, Fault::None);
}
