//! The `wgpu` device the app draws on, opened by `engine::gpu` like every other device in the workspace: on
//! `PRIN_GPU_BACKEND`'s backend, or the platform's when it is unset. The app needs nothing of the backend beyond
//! drawing, so it asks for no features.

use engine::contract::canvas::CanvasContext;

pub use engine::gpu::{Draw, BACKEND_VAR, DX12_FEATURE, NO_DRAWING};

/// The backend `value` (of [`BACKEND_VAR`]) selects ([`engine::gpu::backend_from`]).
pub fn backend(value: Option<&str>) -> Result<wgpu::Backends, String> {
    engine::gpu::backend_from(value)
}

/// [`backend`] in a build with the `dx12` feature (`dx12` true) or without it, so that both are tested in every build.
pub fn backend_in(value: Option<&str>, dx12: bool) -> Result<wgpu::Backends, String> {
    engine::gpu::backend_choice_in(value, dx12).map(|(backends, _)| backends)
}

/// Opens a device on [`BACKEND_VAR`]'s backend, `who` naming the canvas: the context a canvas hands the app. A machine
/// with no hardware adapter draws on a software one ([`open_drawing`]).
pub fn open(who: &str) -> Result<CanvasContext, String> {
    open_drawing(who).map(|(context, _)| context)
}

/// [`open`] and what it draws on: the hardware adapter if there is one, else a software renderer. Only a machine with
/// neither is refused, with [`NO_DRAWING`]. Don't tie this to the compute tier: that is the check's other answer.
pub fn open_drawing(who: &str) -> Result<(CanvasContext, Draw), String> {
    let (
        engine::gpu::Opened {
            instance,
            adapter,
            device,
            queue,
        },
        draw,
    ) = engine::gpu::open_drawing(who, engine::gpu::no_features)?;
    Ok((
        CanvasContext {
            instance,
            adapter,
            device,
            queue,
        },
        draw,
    ))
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

/// What the device check reads of an adapter: the facts, so the check is a function of them and runs without a device.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AdapterFacts {
    /// The adapter's name as the driver gives it.
    pub name: String,
    /// What kind of adapter it is: a software renderer is [`wgpu::DeviceType::Cpu`].
    pub kind: wgpu::DeviceType,
    /// The adapter's `max_storage_buffer_binding_size`, in bytes.
    pub storage_binding: u64,
}

impl AdapterFacts {
    /// The facts of `adapter`: on the web, what WebGPU reports of it, which is what the page's check uses.
    pub fn of(adapter: &wgpu::Adapter) -> Self {
        let info = adapter.get_info();
        Self {
            name: info.name,
            kind: info.device_type,
            storage_binding: adapter.limits().max_storage_buffer_binding_size,
        }
    }
}

/// Why an adapter is weak.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Weakness {
    /// A software renderer: it runs on the CPU whatever the app asks of it.
    Software,
    /// Its storage binding cannot hold the largest tile the app offers; it holds `held` samples.
    SmallBuffers { held: usize },
}

/// What the check found.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Found {
    /// No adapter.
    NoGpu,
    /// An adapter the app should not compute on.
    Weak(Weakness),
    /// An adapter fit for the compute path.
    Capable,
}

/// The device check's answer: what was found and the tier it puts the app on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Check {
    pub found: Found,
    /// What the window draws on, chosen apart from the compute tier: a machine with no GPU still has a canvas on a
    /// software renderer. `None` only where there is no adapter at all, which the window refuses ([`NO_DRAWING`]).
    pub draw: Option<Draw>,
    /// The adapter's name, where there is one.
    pub adapter: Option<String>,
    pub settings: engine::contract::quality::QualitySettings,
}

/// The device check, one function of the compute adapter's facts (none: no GPU) and of what the window draws on. The two
/// are chosen apart: no GPU and a software renderer is the CPU tier drawing on the software renderer, never no canvas. No adapter and a weak one are the CPU
/// tier, a capable one the GPU tier. An adapter is weak if it is a software renderer, or if its storage binding cannot
/// hold the largest tile the app offers (`crate::real::TILE_RESOLUTIONS`' last, squared): the tile would be computed
/// and not drawn. Don't add a speed measure here: a number from a device probe is not a fact of the adapter, and the
/// check must not vary between runs.
pub fn check(facts: Option<&AdapterFacts>, draw: Option<Draw>) -> Check {
    use engine::contract::quality::{DeviceTier, QualitySettings};
    let found = match facts {
        None => Found::NoGpu,
        Some(f) if f.kind == wgpu::DeviceType::Cpu => Found::Weak(Weakness::Software),
        Some(f) => {
            let held = crate::real::samples_held(f.storage_binding);
            let largest = crate::real::TILE_RESOLUTIONS.last().copied().unwrap_or(1);
            if held < largest * largest {
                Found::Weak(Weakness::SmallBuffers { held })
            } else {
                Found::Capable
            }
        }
    };
    let tier = match found {
        Found::Capable => DeviceTier::Gpu,
        Found::NoGpu | Found::Weak(_) => DeviceTier::Cpu,
    };
    Check {
        found,
        draw,
        adapter: facts.map(|f| f.name.clone()),
        settings: QualitySettings { tier },
    }
}

/// [`check`] of the one adapter the window draws on: it draws on it, and computes on it where it is capable.
pub fn check_of(facts: Option<&AdapterFacts>) -> Check {
    check(facts, facts.map(|f| Draw::of(f.kind)))
}

impl Check {
    /// Whether the app asks before it computes: on the CPU tier, which is no GPU and a weak one.
    pub fn prompts(&self) -> bool {
        self.settings.tier == engine::contract::quality::DeviceTier::Cpu
    }

    /// The prompt's labels and values.
    pub fn rows(&self) -> Vec<(&'static str, String)> {
        let found = self.adapter.clone().unwrap_or_else(|| "No GPU".to_owned());
        let mut rows = vec![("Found", found)];
        match self.found {
            Found::Weak(Weakness::Software) => rows.push(("Type", "Software renderer".to_owned())),
            Found::Weak(Weakness::SmallBuffers { held }) => {
                rows.push(("Largest field", format!("{held} samples")))
            }
            Found::NoGpu | Found::Capable => {}
        }
        rows.push(("Computes on", "CPU".to_owned()));
        rows
    }
}

/// The prompt's one note.
pub const PROMPT_NOTE: &str = "Computing on the CPU can be slow.";

/// The environment variable that replaces the adapter's facts at the window's start, for tests and screenshots only:
/// `none`, `weak` or `capable`.
pub const CHECK_VAR: &str = "PRIN_DEVICE_CHECK";

/// The facts the check reads at start: `value` (of [`CHECK_VAR`]) replaces the adapter's `real` facts, unset keeps them.
pub fn facts_for(value: Option<&str>, real: AdapterFacts) -> Result<Option<AdapterFacts>, String> {
    let named = |kind, storage_binding| AdapterFacts {
        name: "Test adapter".to_owned(),
        kind,
        storage_binding,
    };
    match value {
        None => Ok(Some(real)),
        Some("none") => Ok(None),
        Some("weak") => Ok(Some(named(wgpu::DeviceType::Cpu, real.storage_binding))),
        Some("capable") => Ok(Some(named(wgpu::DeviceType::DiscreteGpu, u64::MAX))),
        Some(other) => Err(format!(
            "{CHECK_VAR}={other:?} is not a device check; set it to none, weak or capable"
        )),
    }
}
