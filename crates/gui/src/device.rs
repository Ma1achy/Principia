//! The `wgpu` device the app draws on: opened on `PRIN_GPU_BACKEND`'s backend, or the platform's when it is unset, and
//! the adapter and backend chosen are logged. Its values are `metal`, `vulkan`, and `dx12` in a build with gui's `dx12`
//! cargo feature only, off by default: DX12 is local testing only, untested in CI, and without the feature `dx12` is
//! refused, naming the variable and the feature.

use engine::contract::canvas::CanvasContext;

/// The environment variable naming the backend.
pub const BACKEND_VAR: &str = "PRIN_GPU_BACKEND";

/// Whether this build has gui's `dx12` cargo feature, the opt-in: local testing only, untested in CI.
pub const DX12_FEATURE: bool = cfg!(feature = "dx12");

/// The backend `value` (of [`BACKEND_VAR`]) selects: metal or vulkan, and dx12 in a build with the `dx12` feature;
/// unset selects the platform's, metal on macOS and vulkan elsewhere, never DX12; any other value is an error.
pub fn backend(value: Option<&str>) -> Result<wgpu::Backends, String> {
    backend_in(value, DX12_FEATURE)
}

/// [`backend`] in a build with the `dx12` feature (`dx12` true) or without it, so that both are tested in every
/// build. Without the feature, `dx12` is an error naming the variable and the feature, never another backend.
pub fn backend_in(value: Option<&str>, dx12: bool) -> Result<wgpu::Backends, String> {
    let name = value.unwrap_or(if cfg!(target_os = "macos") {
        "metal"
    } else {
        "vulkan"
    });
    match name {
        "metal" => Ok(wgpu::Backends::METAL),
        "vulkan" => Ok(wgpu::Backends::VULKAN),
        "dx12" if dx12 => Ok(wgpu::Backends::DX12),
        "dx12" => Err(format!(
            "{BACKEND_VAR}=\"dx12\" is not a backend in this build: DX12 needs gui's cargo feature `dx12` (local \
             testing only, untested in CI); set it to metal or vulkan"
        )),
        other => Err(format!(
            "{BACKEND_VAR}={other:?} is not a backend; set it to metal or vulkan"
        )),
    }
}

/// Opens a device on [`BACKEND_VAR`]'s backend, and logs the adapter and backend chosen, `who` naming the canvas: the
/// context a canvas hands the app.
pub fn open(who: &str) -> Result<CanvasContext, String> {
    let backends = backend(std::env::var(BACKEND_VAR).ok().as_deref())?;
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends,
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });
    let adapter = pollster::block_on(instance.request_adapter(&Default::default()))
        .map_err(|e| format!("no {backends:?} adapter ({BACKEND_VAR}): {e}"))?;
    let info = adapter.get_info();
    eprintln!("{who}: adapter {} ({:?})", info.name, info.backend);
    let (device, queue) = pollster::block_on(adapter.request_device(&Default::default()))
        .map_err(|e| format!("request_device failed: {e}"))?;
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
