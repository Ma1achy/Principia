//! The one way the workspace opens a `wgpu` device: on the backend `PRIN_GPU_BACKEND` names, or the platform's when
//! it is unset. The GUI, the validation harness and the xtask renderers all open theirs here.
//!
//! The variable's values are `metal`, `vulkan`, and `dx12` in a build with the engine's `dx12` cargo feature only, off
//! by default: DX12 is local testing only, untested in CI. Without the feature, `dx12` is refused, naming the
//! variable and the feature. Unset never selects DX12.

/// The environment variable naming the backend.
pub const BACKEND_VAR: &str = "PRIN_GPU_BACKEND";

/// Whether this build has the `dx12` cargo feature.
pub const DX12_FEATURE: bool = cfg!(feature = "dx12");

/// The backend an unset `PRIN_GPU_BACKEND` selects, as the variable names it: metal on macOS, vulkan elsewhere.
pub fn default_backend() -> &'static str {
    if cfg!(target_os = "macos") {
        "metal"
    } else {
        "vulkan"
    }
}

/// The refusal of `PRIN_GPU_BACKEND=dx12` in a build without the `dx12` feature: it names the variable and the feature.
pub fn dx12_refused() -> String {
    format!(
        "{BACKEND_VAR}=\"dx12\" is not a backend in this build: DX12 needs the cargo feature `dx12` (local testing \
         only, untested in CI); set it to metal or vulkan"
    )
}

/// Maps a value of `PRIN_GPU_BACKEND` to the one backend it selects, and the line [`open`] logs for it, which says
/// whether the backend came from the variable or the platform default. Unset selects [`default_backend`]; `dx12`
/// selects DX12 in a build with the `dx12` feature ([`DX12_FEATURE`]) and is refused in one without it; any other value
/// is an error naming the variable.
pub fn backend_choice(value: Option<&str>) -> Result<(wgpu::Backends, String), String> {
    backend_choice_in(value, DX12_FEATURE)
}

/// [`backend_choice`] in a build with the `dx12` feature (`dx12` true) or without it, so that both are tested in every
/// build. Without the feature, `dx12` is an error naming the variable and the feature, never another backend.
pub fn backend_choice_in(
    value: Option<&str>,
    dx12: bool,
) -> Result<(wgpu::Backends, String), String> {
    let (name, source) = match value {
        Some(name) => (name, format!("from {BACKEND_VAR}")),
        None => (
            default_backend(),
            format!("platform default, {BACKEND_VAR} unset"),
        ),
    };
    let backends = match name {
        "metal" => wgpu::Backends::METAL,
        "vulkan" => wgpu::Backends::VULKAN,
        "dx12" if dx12 => wgpu::Backends::DX12,
        "dx12" => return Err(dx12_refused()),
        other => {
            return Err(format!(
                "{BACKEND_VAR}={other:?} is not a backend; set it to metal or vulkan"
            ))
        }
    };
    Ok((backends, format!("gpu backend: {name} ({source})")))
}

/// The backend [`backend_choice`] selects for `value`.
pub fn backend_from(value: Option<&str>) -> Result<wgpu::Backends, String> {
    backend_choice(value).map(|(backends, _)| backends)
}

/// An open device with the instance and adapter it came from.
pub struct Opened {
    pub instance: wgpu::Instance,
    pub adapter: wgpu::Adapter,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
}

/// Opens a device, headless, on `PRIN_GPU_BACKEND`'s backend, `label` naming it, and logs the choice to stderr. It
/// asks for the features `required` names for the adapter's backend, and fails if the adapter lacks them. Don't ask
/// for more than a caller needs: a device with fewer features runs on more adapters.
pub fn open(label: &str, required: fn(wgpu::Backend) -> wgpu::Features) -> Result<Opened, String> {
    let (backends, log) = backend_choice(std::env::var(BACKEND_VAR).ok().as_deref())?;
    eprintln!("{log}");
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends,
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });
    let adapter =
        pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
            .map_err(|e| format!("no {backends:?} adapter ({BACKEND_VAR}): {e}"))?;
    let info = adapter.get_info();
    eprintln!("{label}: adapter {} ({:?})", info.name, info.backend);
    let required = required(info.backend);
    if !adapter.features().contains(required) {
        return Err(format!(
            "the adapter lacks {required:?}, which {label} needs"
        ));
    }
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some(label),
        required_features: required,
        ..Default::default()
    }))
    .map_err(|e| format!("request_device failed: {e}"))?;
    Ok(Opened {
        instance,
        adapter,
        device,
        queue,
    })
}

/// No optional feature: what a caller that draws or renders, and needs nothing of the backend, asks of [`open`].
pub fn no_features(_: wgpu::Backend) -> wgpu::Features {
    wgpu::Features::empty()
}
