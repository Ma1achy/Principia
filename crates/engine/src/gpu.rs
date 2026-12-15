//! The one way the workspace opens a `wgpu` device: on the backend `PRIN_GPU_BACKEND` names, or the platform's when
//! it is unset. The GUI, the validation harness and the xtask renderers all open theirs here, and share it: a process
//! has one device ([`open`]).
//!
//! The variable's values are `metal`, `vulkan`, and `dx12` in a build with the engine's `dx12` cargo feature only, off
//! by default: DX12 is local testing only, untested in CI. Without the feature, `dx12` is refused, naming the
//! variable and the feature. Unset never selects DX12.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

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

/// An open device with the instance and adapter it came from. Each field is a handle: a clone is the same device.
#[derive(Clone)]
pub struct Opened {
    pub instance: wgpu::Instance,
    pub adapter: wgpu::Adapter,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
}

/// The process's one device, with the backends it was opened on: [`open`] opens it once and hands out clones.
static OPENED: Mutex<Option<(wgpu::Backends, Opened)>> = Mutex::new(None);

/// The devices this process has requested of an adapter, from none.
static REQUESTED: AtomicU64 = AtomicU64::new(u64::MIN);

/// The devices this process has requested of an adapter: one however often [`open`] is called, one more for each
/// [`reopen`] or [`open_beside`].
pub fn devices_requested() -> u64 {
    REQUESTED.load(Ordering::SeqCst)
}

/// The process's device, headless, on `PRIN_GPU_BACKEND`'s backend, `label` naming the caller, logging the choice and
/// the adapter to stderr. The first call opens it and every later one returns it: a process has one device. Don't
/// open a second one beside it: D3D12 keeps one device per adapter per process, and a second `request_device` on
/// it fails ("Parent device is lost"). The device has the compute entry point's features
/// ([`crate::compute::required_features`]) on its backend, those the adapter has, whoever opens it first, so that a
/// later caller that runs compute finds them; `required` names what this caller needs, and the call fails if the
/// device lacks it. A call that
/// names another backend than the open device's fails too: it would need a second device.
pub fn open(label: &str, required: fn(wgpu::Backend) -> wgpu::Features) -> Result<Opened, String> {
    let (backends, log) = backend_choice(std::env::var(BACKEND_VAR).ok().as_deref())?;
    eprintln!("{log}");
    let mut held = OPENED
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let opened = match held.as_ref() {
        Some((open_on, opened)) if *open_on == backends => opened.clone(),
        Some((open_on, _)) => {
            return Err(format!(
                "{label} asks for {backends:?}, and this process's device is on {open_on:?}: a process opens one \
                 device"
            ))
        }
        None => {
            let opened = request(label, backends)?;
            *held = Some((backends, opened.clone()));
            opened
        }
    };
    drop(held);
    checked(label, opened, required)
}

/// [`open`] after the process's device was lost: the lost one is let go and a new one opened in its place, which every
/// later [`open`] returns. Only after a loss: while the old device lives, D3D12 refuses the new one.
pub fn reopen(
    label: &str,
    required: fn(wgpu::Backend) -> wgpu::Features,
) -> Result<Opened, String> {
    let (backends, log) = backend_choice(std::env::var(BACKEND_VAR).ok().as_deref())?;
    eprintln!("{log}");
    let mut held = OPENED
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    *held = None;
    let opened = request(label, backends)?;
    *held = Some((backends, opened.clone()));
    drop(held);
    checked(label, opened, required)
}

/// A device of its own beside the process's, which it leaves as it is: what a caller that skips [`open`] would do. Only
/// for showing that [`devices_requested`] counts such a request; on D3D12 the request fails while the process's device
/// lives.
pub fn open_beside(
    label: &str,
    required: fn(wgpu::Backend) -> wgpu::Features,
) -> Result<Opened, String> {
    let (backends, _) = backend_choice(std::env::var(BACKEND_VAR).ok().as_deref())?;
    checked(label, request(label, backends)?, required)
}

/// `opened`, logged for `label`, if its device has the features `required` names for its backend.
fn checked(
    label: &str,
    opened: Opened,
    required: fn(wgpu::Backend) -> wgpu::Features,
) -> Result<Opened, String> {
    let info = opened.adapter.get_info();
    eprintln!("{label}: adapter {} ({:?})", info.name, info.backend);
    let required = required(info.backend);
    if !opened.device.features().contains(required) {
        return Err(format!(
            "the adapter lacks {required:?}, which {label} needs"
        ));
    }
    Ok(opened)
}

/// A new device on `backends`, with the compute entry point's features on the adapter's backend that the adapter has:
/// the one `request_device` of the process, but for [`reopen`]'s and [`open_beside`]'s.
fn request(label: &str, backends: wgpu::Backends) -> Result<Opened, String> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
        backends,
        ..wgpu::InstanceDescriptor::new_without_display_handle()
    });
    let adapter =
        pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default()))
            .map_err(|e| format!("no {backends:?} adapter ({BACKEND_VAR}): {e}"))?;
    // Those the adapter has: a caller that needs one it lacks is refused by `checked`, not every caller.
    let features =
        crate::compute::required_features(adapter.get_info().backend) & adapter.features();
    REQUESTED.fetch_add(1, Ordering::SeqCst);
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        label: Some(label),
        required_features: features,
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
}
