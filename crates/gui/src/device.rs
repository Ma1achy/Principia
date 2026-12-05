//! The `wgpu` device the app draws on, opened by `engine::gpu` like every other device in the workspace: on
//! `PRIN_GPU_BACKEND`'s backend, or the platform's when it is unset. The app needs nothing of the backend beyond
//! drawing, so it asks for no features.

use engine::contract::canvas::CanvasContext;

pub use engine::gpu::{BACKEND_VAR, DX12_FEATURE};

/// The backend `value` (of [`BACKEND_VAR`]) selects ([`engine::gpu::backend_from`]).
pub fn backend(value: Option<&str>) -> Result<wgpu::Backends, String> {
    engine::gpu::backend_from(value)
}

/// [`backend`] in a build with the `dx12` feature (`dx12` true) or without it, so that both are tested in every build.
pub fn backend_in(value: Option<&str>, dx12: bool) -> Result<wgpu::Backends, String> {
    engine::gpu::backend_choice_in(value, dx12).map(|(backends, _)| backends)
}

/// Opens a device on [`BACKEND_VAR`]'s backend, `who` naming the canvas: the context a canvas hands the app.
pub fn open(who: &str) -> Result<CanvasContext, String> {
    let engine::gpu::Opened {
        instance,
        adapter,
        device,
        queue,
    } = engine::gpu::open(who, engine::gpu::no_features)?;
    Ok(CanvasContext {
        instance,
        adapter,
        device,
        queue,
    })
}

/// Opens a device on the browser's WebGPU, which can only be awaited. The error is [`crate::real::web::NEEDS_WEBGPU`]
/// where there is no adapter or device, so the page says only that.
#[cfg(target_arch = "wasm32")]
pub async fn open_browser() -> Result<CanvasContext, String> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends: wgpu::Backends::BROWSER_WEBGPU,
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });
    let adapter = instance
        .request_adapter(&Default::default())
        .await
        .map_err(|_| crate::real::web::NEEDS_WEBGPU.to_owned())?;
    let (device, queue) = adapter
        .request_device(&Default::default())
        .await
        .map_err(|_| crate::real::web::NEEDS_WEBGPU.to_owned())?;
    Ok(CanvasContext {
        instance,
        adapter,
        device,
        queue,
    })
}

/// The canvas background until the app sets it ([`MockCanvas::set_background`]): the colour the window is cleared to,
/// egui's dark theme's darkest background (`crate::app::clear_colour`).
pub fn default_background() -> [u8; 3] {
    let [r, g, b, _] = crate::app::clear_colour(&eframe::egui::Visuals::dark()).to_array();
    [r, g, b]
}
