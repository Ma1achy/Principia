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

/// What a window draws on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Draw {
    /// A hardware adapter.
    Hardware,
    /// A software renderer (WARP, lavapipe, SwiftShader): the same shaders on the CPU, slower.
    Software,
}

impl Draw {
    /// What an adapter of `kind` draws as.
    pub fn of(kind: wgpu::DeviceType) -> Self {
        if kind == wgpu::DeviceType::Cpu {
            Draw::Software
        } else {
            Draw::Hardware
        }
    }
}

/// Which adapter draws, of the kinds the platform offers: a hardware adapter if any, else a software one, else none.
/// Don't make "no hardware" mean "no canvas": colouring has one implementation, the stain's shaders, and runs on
/// whatever device opens.
pub fn choose_draw(kinds: &[wgpu::DeviceType]) -> Option<Draw> {
    if kinds.iter().any(|&k| Draw::of(k) == Draw::Hardware) {
        Some(Draw::Hardware)
    } else if kinds.is_empty() {
        None
    } else {
        Some(Draw::Software)
    }
}

/// The refusal where there is no adapter of either kind.
pub const NO_DRAWING: &str = "no graphics adapter, hardware or software, is available to draw on";

/// [`open`] that falls back to a software renderer where no hardware adapter is offered: the hardware adapter if the
/// backend has one, else the software one the backend offers (`force_fallback_adapter`), else every backend's software
/// one (WARP is DX12's). The refusal is [`NO_DRAWING`]. The choice is logged.
pub fn open_drawing(
    label: &str,
    required: fn(wgpu::Backend) -> wgpu::Features,
) -> Result<(Opened, Draw), String> {
    let (backends, log) = backend_choice(std::env::var(BACKEND_VAR).ok().as_deref())?;
    eprintln!("{log}");
    let request = |instance: &wgpu::Instance, fallback: bool| {
        pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            force_fallback_adapter: fallback,
            ..Default::default()
        }))
        .ok()
    };
    let new = |backends| {
        wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends,
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        })
    };
    let instance = new(backends);
    let found = request(&instance, false)
        .map(|a| (instance.clone(), a))
        .or_else(|| request(&instance, true).map(|a| (instance.clone(), a)))
        .or_else(|| {
            let all = new(wgpu::Backends::all());
            request(&all, true).map(|a| (all, a))
        });
    let (instance, adapter) = found.ok_or_else(|| NO_DRAWING.to_owned())?;
    let info = adapter.get_info();
    let draw = Draw::of(info.device_type);
    eprintln!(
        "{label}: adapter {} ({:?}), {draw:?}",
        info.name, info.backend
    );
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
    Ok((
        Opened {
            instance,
            adapter,
            device,
            queue,
        },
        draw,
    ))
}

/// No optional feature: what a caller that draws or renders, and needs nothing of the backend, asks of [`open`].
pub fn no_features(_: wgpu::Backend) -> wgpu::Features {
    wgpu::Features::empty()
}

/// The one rule that maps `PRIN_GPU_BACKEND` to a backend: `metal` and `vulkan` select theirs, unset the platform's,
/// `dx12` only in a build with the feature, anything else is refused naming the variable.
#[cfg(test)]
mod tests {
    use super::*;

    /// What `value` selects with the `dx12` feature `dx12`, or `None` where it is refused.
    fn selects(value: Option<&str>, dx12: bool) -> Option<wgpu::Backends> {
        backend_choice_in(value, dx12).ok().map(|(b, _)| b)
    }

    /// The rule's answers, each for the values that matter: unset, each backend, the refused ones.
    fn check_rule(rule: impl Fn(Option<&str>, bool) -> Option<wgpu::Backends>) {
        let platform = if default_backend() == "metal" {
            wgpu::Backends::METAL
        } else {
            wgpu::Backends::VULKAN
        };
        for dx12 in [false, true] {
            assert_eq!(rule(Some("metal"), dx12), Some(wgpu::Backends::METAL));
            assert_eq!(rule(Some("vulkan"), dx12), Some(wgpu::Backends::VULKAN));
            assert_eq!(rule(None, dx12), Some(platform), "unset is the platform's");
            assert_eq!(rule(Some(""), dx12), None);
            assert_eq!(rule(Some("METAL"), dx12), None);
        }
        assert_eq!(rule(Some("dx12"), true), Some(wgpu::Backends::DX12));
        assert_eq!(rule(Some("dx12"), false), None, "dx12 needs the feature");
    }

    #[test]
    fn gpu_backend_rule_selects_each_backend_and_refuses_the_rest() {
        check_rule(selects);
    }

    validation::negative_control!(
        gpu_backend_rule_selects_each_backend_and_refuses_the_rest,
        "a rule that swaps metal and vulkan",
        expected = "left == right",
        check_rule(|value, dx12| {
            let swapped = match value {
                Some("metal") => Some("vulkan"),
                Some("vulkan") => Some("metal"),
                other => other,
            };
            selects(swapped, dx12)
        })
    );

    #[test]
    fn gpu_backend_refusals_name_the_variable() {
        for (value, dx12) in [(Some("opengl"), true), (Some("dx12"), false)] {
            let err = backend_choice_in(value, dx12).expect_err("refused");
            assert!(err.contains(BACKEND_VAR), "{err}");
        }
        assert!(backend_choice_in(Some("dx12"), false)
            .unwrap_err()
            .contains("dx12"));
    }

    validation::negative_control!(
        gpu_backend_refusals_name_the_variable,
        "the refusal of a value that is a backend, which has none to name",
        expected = "refused",
        {
            backend_choice_in(Some("vulkan"), false).expect_err("refused");
        }
    );

    use wgpu::DeviceType::{Cpu, DiscreteGpu, IntegratedGpu, Other};

    /// The rule's answers over the adapters a platform offers.
    fn check_choice(choose: impl Fn(&[wgpu::DeviceType]) -> Option<Draw>) {
        assert_eq!(choose(&[]), None, "no adapter of either kind refuses");
        assert_eq!(choose(&[Cpu]), Some(Draw::Software), "only a software one");
        assert_eq!(choose(&[DiscreteGpu]), Some(Draw::Hardware));
        assert_eq!(choose(&[Cpu, IntegratedGpu]), Some(Draw::Hardware));
        assert_eq!(choose(&[Other, Cpu]), Some(Draw::Hardware));
    }

    #[test]
    fn no_hardware_adapter_draws_on_a_software_one() {
        check_choice(choose_draw);
    }

    validation::negative_control!(
        no_hardware_adapter_draws_on_a_software_one,
        "the old rule, which draws on hardware only",
        expected = "left == right",
        check_choice(|kinds| {
            kinds
                .iter()
                .any(|&k| Draw::of(k) == Draw::Hardware)
                .then_some(Draw::Hardware)
        })
    );
}
