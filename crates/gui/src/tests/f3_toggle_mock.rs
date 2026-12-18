//! `f3_toggle_mock` (REQ-GUI-168; RQ-248, revised by R-406): F3 hides and shows the egui layer over the stand-in
//! figure, which stays identical underneath: the captures with F3 on and off are pixel-identical over the shown
//! figure's rect. With F3 off the figure fills the rest of the window (`f3_fills_window_mock`). A raised warning and error change the footer's counts and nothing over
//! the figure; a footer click opens the console window frame. These run on the GPU, on `PRIN_GPU_BACKEND`'s backend
//! (R-206), which the mock's canvas logs.

use std::sync::Arc;

use eframe::egui;

use super::support::{rejects, texts};
use crate::app::clear_colour;
use crate::capture::{shoot, Shot, Step, PIXELS_PER_POINT, SIZE};
use crate::explore::footer::MOCK_TAG;
use crate::headless::Headless;
use crate::layout::Layout;
use crate::mock::canvas::MockCanvas;
use crate::mock::{MOCK_ERROR, MOCK_WARNING};

fn canvas() -> Arc<MockCanvas> {
    Arc::new(MockCanvas::new().expect("a GPU adapter for the mock's canvas"))
}

/// The figure's rect in the capture, in whole pixels: `[x0, y0, x1, y1)`.
fn figure_px() -> [usize; 4] {
    let screen = Headless::new(SIZE, PIXELS_PER_POINT).screen();
    let f = Layout::new(screen, PIXELS_PER_POINT).figure;
    [f.min.x, f.min.y, f.max.x, f.max.y].map(|v| (v * PIXELS_PER_POINT).round() as usize)
}

fn pixel(shot: &Shot, x: usize, y: usize) -> [u8; 4] {
    let i = (y * shot.size[0] as usize + x) * 4;
    shot.rgba[i..i + 4].try_into().unwrap()
}

/// The two captures are identical over `rect`, but on the Home button (R-466 K7).
fn check_same_figure(a: &Shot, b: &Shot, rect: [usize; 4]) {
    super::f3_fills_window_mock::check_same_over(&a.rgba, &b.rgba, rect, "the figure");
}

#[test]
fn f3_toggle_mock_figure_identical_underneath() {
    let canvas = canvas();
    let on = shoot(canvas.clone(), &[]);
    let off = shoot(canvas.clone(), &[Step::F3]);
    let back = shoot(canvas, &[Step::F3, Step::F3]);
    assert_eq!(
        figure_px(),
        [621, 73, 1596, 951],
        "the figure's rect is 01_main.png's figure box, less its vertical axis strip (54 points), horizontal one (46) and its header strip (20 \
         points), at 1.5 pixels a point"
    );
    let rect = super::f3_fills_window_mock::untouched_px();
    check_same_figure(&on, &off, rect);
    let clear = clear_colour(&egui::Visuals::dark()).to_array();
    assert_eq!(on.rgba, back.rgba, "F3 twice is not the shell again");
    // The figure is drawn: it is not the clear colour, and not uniform.
    let centre = pixel(&on, (rect[0] + rect[2]) / 2, (rect[1] + rect[3]) / 2);
    let corner = pixel(&on, rect[0] + 10, rect[1] + 10);
    assert!(centre != clear || corner != clear, "no figure drawn");
    assert!(
        (rect[0]..rect[2]).any(|x| pixel(&on, x, 500) != centre),
        "a uniform figure"
    );
    // With F3 off the layer's names are gone; with it on the shell's are there.
    assert!(
        texts(&off.names).is_empty(),
        "names with F3 off: {:?}",
        texts(&off.names)
    );
    assert!(texts(&on.names).iter().any(|t| t == MOCK_TAG));
    rejects("a figure rect grown by a pixel", || {
        check_same_figure(&on, &off, [rect[0] - 1, rect[1], rect[2], rect[3]]);
    });
}

#[test]
fn f3_toggle_mock_warning_and_error_reach_the_footer_only() {
    let canvas = canvas();
    let shell = shoot(canvas.clone(), &[]);
    let raised = shoot(canvas.clone(), &[Step::RaiseWarning, Step::RaiseError]);
    let rect = figure_px();
    check_same_figure(&shell, &raised, rect);
    let raised_texts = texts(&raised.names);
    assert!(
        // The error opened the console by itself (render_gui_spec §G12): its arrow reads open.
        raised_texts.iter().any(|t| t == "⚠ 1 · × 1 · console ▾"),
        "{raised_texts:?}"
    );
    assert!(
        raised_texts.iter().any(|t| t == MOCK_ERROR),
        "the latest message"
    );
    assert!(texts(&shell.names)
        .iter()
        .any(|t| t == "⚠ 0 · × 0 · console ▴"));
    // A footer click opens the console window frame, its rows the entries; it covers no part of the figure.
    let console = shoot(
        canvas,
        &[Step::RaiseWarning, Step::RaiseError, Step::ClickFooter],
    );
    let console_texts = texts(&console.names);
    for name in [
        "Console",
        "warn",
        "error",
        "stain",
        "integrator",
        MOCK_WARNING,
        "12:03:59.410",
    ] {
        assert!(
            console_texts.iter().any(|t| t == name),
            "no `{name}` in {console_texts:?}"
        );
    }
    assert!(console_texts.iter().any(|t| t == "⚠ 1 · × 1 · console ▾"));
    check_same_figure(&shell, &console, rect);
    rejects("the shell's names, with no console", || {
        assert!(
            texts(&shell.names).iter().any(|t| t == "Console"),
            "no console"
        );
    });
}

/// The canvas draws on targets of either format, its pipeline built for each.
#[test]
fn f3_toggle_mock_canvas_draws_on_each_format() {
    use engine::contract::canvas::Canvas;
    let canvas = canvas();
    let device = &canvas.context().device;
    for format in [
        wgpu::TextureFormat::Rgba8Unorm,
        wgpu::TextureFormat::Bgra8Unorm,
        wgpu::TextureFormat::Rgba8Unorm,
    ] {
        let target = device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d {
                width: 8,
                height: 8,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let view = target.create_view(&Default::default());
        let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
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
            canvas.draw_figure(&mut pass, format);
        }
        canvas.context().queue.submit([encoder.finish()]);
        let error = pollster::block_on(scope.pop());
        assert!(error.is_none(), "drawing on {format:?}: {error:?}");
    }
}

/// The regions tile the window at any size and scale, each edge on a whole pixel, so the figure keeps one pixel rect
/// whether the layer is shown or not.
#[test]
fn f3_toggle_mock_layout_tiles_the_window() {
    for (size, ppp) in [
        ([2160.0, 1350.0], 1.5),
        ([1440.0, 900.0], 2.0),
        ([1000.0, 700.0], 1.0),
    ] {
        let screen = egui::Rect::from_min_size(
            egui::pos2(0.0, 0.0),
            egui::vec2(size[0] / ppp, size[1] / ppp),
        );
        let l = Layout::new(screen, ppp);
        let area = |r: egui::Rect| r.area();
        let parts = [
            l.top_bar,
            l.manifold_view,
            l.header,
            l.figure,
            l.axis_x,
            l.axis_y,
            l.trajectory,
            l.compass,
            l.time,
            l.legend,
            l.footer,
        ];
        let total: f32 = parts.iter().map(|r| area(*r)).sum();
        assert!(
            (total - area(screen)).abs() < 1.0,
            "the regions do not tile {size:?}"
        );
        assert_eq!(l.bottom_row.min, l.compass.min);
        assert_eq!(l.bottom_row.max, l.legend.max);
        assert_eq!(
            (l.page.min.y, l.page.max.y),
            (l.top_bar.max.y, l.footer.min.y)
        );
        for r in parts {
            for v in [r.min.x, r.min.y, r.max.x, r.max.y] {
                let px = v * ppp;
                assert!(
                    (px - px.round()).abs() < 1e-3,
                    "an edge off the pixel grid: {px}"
                );
            }
        }
        // 01_main.png's proportions: the figure's box, its axis strips with it, starts a quarter of the way across.
        assert!((l.axis_y.min.x / screen.width() - 0.25).abs() < 0.01);
        assert_eq!(
            (l.axis_y.max.x, l.axis_x.min.y),
            (l.figure.min.x, l.figure.max.y)
        );
    }
}

#[test]
fn f3_toggle_mock_backend_from_the_variable() {
    use crate::mock::canvas::backend;
    assert_eq!(backend(Some("metal")), Ok(wgpu::Backends::METAL));
    assert_eq!(backend(Some("vulkan")), Ok(wgpu::Backends::VULKAN));
    let platform = if cfg!(target_os = "macos") {
        wgpu::Backends::METAL
    } else {
        wgpu::Backends::VULKAN
    };
    assert_eq!(backend(None), Ok(platform), "R-206's platform default");
    if !crate::mock::canvas::DX12_FEATURE {
        let err = backend(Some("dx12")).expect_err("dx12 is not a backend here");
        assert!(err.contains("PRIN_GPU_BACKEND=\"dx12\""), "{err}");
    }
    rejects("every backend for metal", || {
        assert_eq!(backend(Some("metal")), Ok(wgpu::Backends::all()))
    });
}

/// R-862's `dx12`, as `choice` maps it in a build with the `dx12` feature (`feature`) or without it: with it, DX12;
/// without it, an error naming the variable and the feature. Unset is the platform's backend, never DX12, and `metal`,
/// `vulkan` and every other value are as before, either way.
fn check_dx12(choice: &dyn Fn(Option<&str>) -> Result<wgpu::Backends, String>, feature: bool) {
    if feature {
        assert_eq!(
            choice(Some("dx12")),
            Ok(wgpu::Backends::DX12),
            "dx12 did not select DX12 with the feature"
        );
    } else {
        let err = choice(Some("dx12")).expect_err("dx12 was accepted without the feature");
        for name in ["PRIN_GPU_BACKEND=\"dx12\"", "cargo feature `dx12`"] {
            assert!(
                err.contains(name),
                "the refusal of dx12 does not name {name}: {err}"
            );
        }
    }
    let platform = if cfg!(target_os = "macos") {
        wgpu::Backends::METAL
    } else {
        wgpu::Backends::VULKAN
    };
    assert_eq!(
        choice(None),
        Ok(platform),
        "unset did not select the platform's backend"
    );
    assert_eq!(choice(Some("metal")), Ok(wgpu::Backends::METAL));
    assert_eq!(choice(Some("vulkan")), Ok(wgpu::Backends::VULKAN));
    for value in ["gl", "DX12", ""] {
        let err = choice(Some(value)).expect_err("an unknown backend was accepted");
        assert!(err.contains("PRIN_GPU_BACKEND="), "{err}");
    }
}

#[test]
fn f3_toggle_mock_backend_dx12_by_the_feature() {
    use crate::mock::canvas::{backend, backend_in, DX12_FEATURE};
    for feature in [false, true] {
        check_dx12(&|v| backend_in(v, feature), feature);
    }
    check_dx12(&backend, DX12_FEATURE);
    rejects("the feature's selection removed", || {
        check_dx12(&|v| backend_in(v, false), true)
    });
    rejects("dx12 accepted without the feature", || {
        check_dx12(&|v| backend_in(v, true), false)
    });
    rejects("dx12 read as Vulkan with the feature", || {
        check_dx12(
            &|v| backend_in(v.map(|v| if v == "dx12" { "vulkan" } else { v }), true),
            true,
        )
    });
    rejects("unset selecting DX12", || {
        check_dx12(
            &|v| v.map_or(Ok(wgpu::Backends::DX12), |v| backend_in(Some(v), true)),
            true,
        )
    });
    rejects("a refusal that names no feature", || {
        check_dx12(
            &|v| match v {
                Some("dx12") => Err("PRIN_GPU_BACKEND=\"dx12\" is not a backend".to_owned()),
                v => backend_in(v, false),
            },
            false,
        )
    });
    rejects("this build read as the other one", || {
        check_dx12(&backend, !DX12_FEATURE)
    });
}
