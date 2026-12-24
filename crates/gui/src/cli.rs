//! The `gui` binary's commands (REQ-GUI-165; R-274, RQ-253). With no argument it opens the app's window, in an
//! `eframe` 0.36 window on its wgpu renderer, built from the device and queue the engine side provides (RQ-247,
//! RQ-251): on the real engine by default, its field computed on the CPU before the window opens ([`real`]); on the
//! mock with the `mock` feature ([`mock`]). `capture --screen <screen> --steps <steps> --out <dir>` is the headless
//! capture mode the screenshot runner spawns, on either; the real side takes no steps yet, and shoots the capture's
//! view (`crate::real::capture_view`), the origin slice of z_α × z_β, not the start state the window opens on, and
//! reads your shaders only from the folder `--shaders <dir>` names. `--bench console-open-close` measures the
//! console's frames on the mock (`crate::bench`). The mock's commands read `PRIN_MOCK_INVALID`, the mock's
//! invalid-pixel test hook's launch switch, and refuse a malformed value, naming it. `PRIN_MEASURE=1` opens the
//! mock's window with the v1 web skeleton's measurement panel beside the figure (`crate::measure`), which reads the
//! refresh rate of the monitor the window is on; its run's report is printed to stdout.

use eframe::egui_wgpu::{WgpuSetup, WgpuSetupExisting};
use engine::contract::canvas::Canvas;

/// Runs the command `args` names, the window through `eframe::run_native`: on the mock with the `mock` feature, on the
/// real engine without it.
pub fn run(args: &[String]) -> Result<(), String> {
    #[cfg(feature = "mock")]
    return mock::dispatch(args, eframe::run_native);
    #[cfg(not(feature = "mock"))]
    real::dispatch(args, eframe::run_native)
}

/// The window's size when it opens, in points: 01_main.png's 2160 × 1350 pixels at the capture's 1.5 pixels per
/// point.
pub const WINDOW_SIZE: [f32; 2] = [1440.0, 900.0];

/// The window's options: its title, its size, the least size it may be resized to, and egui-wgpu built from
/// `canvas`'s device and queue.
pub fn options(
    canvas: &dyn Canvas,
    title: &str,
    size: [f32; 2],
    least: [f32; 2],
) -> eframe::NativeOptions {
    let context = canvas.context().clone();
    let mut options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_title(title)
            .with_inner_size(size)
            .with_min_inner_size(least),
        ..Default::default()
    };
    options.wgpu_options.wgpu_setup = WgpuSetup::Existing(WgpuSetupExisting {
        instance: context.instance,
        adapter: context.adapter,
        device: context.device,
        queue: context.queue,
    });
    options
}

/// The commands on the real engine, always compiled; without the `mock` feature `run` dispatches to them.
pub mod real {
    use std::sync::Arc;

    use engine::contract::canvas::CanvasContext;
    use engine::contract::render_state::RenderState;
    use engine::contract::sim_config::SimConfig;
    use engine::field::{Cpu, FieldBackend};

    use crate::app::{window_title, App};
    use crate::capture;
    use crate::device::{AdapterFacts, Check};
    use crate::layout::LEAST_WINDOW;
    use crate::real::{capture_view, payload, start, RealCanvas, FIELD_SIZE};
    use crate::settings::Store;
    use crate::shaders::Shaders;
    use crate::side::{EngineSide, RealSide};
    use engine::quadtree::march::Threaded;

    /// What the binary says of a command the real engine does not run.
    pub fn unknown(command: &str) -> String {
        format!(
            "gui: unknown command `{command}`; run with no argument, `--stand-in`, or `capture --screen … --out …`; the mock's \
             commands need `--features mock`"
        )
    }

    /// Runs the command `args` names; the window through `runner`, which `eframe::run_native` is outside tests. An
    /// unknown command is refused before any field is computed.
    pub fn dispatch(
        args: &[String],
        runner: impl FnOnce(&str, eframe::NativeOptions, eframe::AppCreator<'static>) -> eframe::Result,
    ) -> Result<(), String> {
        match args.first().map(String::as_str) {
            None => window(runner, false),
            Some("--stand-in") => window(runner, true),
            Some("capture") => {
                let args = capture::Args::parse(&args[1..])?;
                let size = args.quad.map_or(FIELD_SIZE, |n| [n; 2]);
                // With the device check's override set the shot is of the window's own start: the blank canvas
                // under the prompt the check asks for.
                let forced = std::env::var(crate::device::CHECK_VAR).ok();
                let (side, canvas, check) = match forced.as_deref() {
                    Some(value) => {
                        let (side, canvas, check) = open_with(chart_backend()?, Some(value))?;
                        (side, canvas, Some(check))
                    }
                    None => {
                        let (side, canvas) = open_capture_following(
                            chart_backend()?,
                            args.preset,
                            &args.edits,
                            args.stain.as_deref(),
                            args.horizon.as_deref(),
                            (args.plane, args.masses),
                            &args.set,
                        )?;
                        (side, canvas, None)
                    }
                };
                let shaders = args.shaders.as_deref().map(Shaders::at);
                let shaders = shaders.unwrap_or_default();
                let overlay = args.quad.is_some();
                let shot = capture::shoot_real(
                    side,
                    canvas.as_ref(),
                    &args.screen,
                    shaders,
                    (overlay, args.grid, {
                        let mut lines = crate::explore::lines::LinesState::from_flags(
                            args.lines.0.as_deref(),
                            args.lines.1.as_deref(),
                        )?;
                        if let Some(on) = args.symmetry {
                            lines.symmetry = on;
                            lines.symmetry_chart = crate::explore::lines::Following::Held;
                        }
                        lines
                    }),
                    check.as_ref(),
                    args.light,
                    size[0],
                    &args.steps,
                )?;
                capture::write(&shot, &args.out)
            }
            Some(other) => Err(unknown(other)),
        }
    }

    /// The real side at its start state ([`start`]) over a blank canvas, following the quads through the threaded march
    /// on the CPU backend, and the device check's answer: what the app's window opens on. Nothing is computed here;
    /// the app's first frames compute the quad at the chosen resolution, after the device prompt's OK where there is
    /// one. [`crate::device::CHECK_VAR`] replaces the adapter's facts, for tests and screenshots.
    pub fn open() -> Result<(RealSide, Arc<RealCanvas>, Check), String> {
        let value = std::env::var(crate::device::CHECK_VAR).ok();
        let (mut side, canvas, check) = open_with(chart_backend()?, value.as_deref())?;
        // A chart computed as a batch is the CPU's alone.
        let batch = std::env::var(CHART_VAR).is_ok_and(|c| !matches!(c.as_str(), "" | "latent"));
        if std::env::var_os(COMPUTE_VAR).is_none() && !batch {
            by_default(&mut side, &check);
        }
        Ok((side, canvas, check))
    }

    /// Puts the field on the device the check chose: the GPU where it is capable, the CPU only where there is no other.
    pub fn by_default(side: &mut RealSide, check: &Check) {
        side.set_gpu(check.settings.tier == engine::contract::quality::DeviceTier::Gpu);
    }

    /// The environment variable that names the chart the field is computed for: unset or `latent`, the plane's own
    /// chart; `area_perimeter`, the CPU batch chart of a triangle's area and perimeter.
    pub const CHART_VAR: &str = "PRIN_CHART";

    /// The field backend `CHART_VAR` names.
    pub fn chart_backend() -> Result<Arc<dyn FieldBackend>, String> {
        backend_named(std::env::var(CHART_VAR).as_deref().unwrap_or(""))
    }

    /// The field backend for the chart `name`.
    pub fn backend_named(name: &str) -> Result<Arc<dyn FieldBackend>, String> {
        match name {
            "" | "latent" => Ok(Arc::new(Cpu)),
            "area_perimeter" => Ok(Arc::new(engine::chart_batch::Backend::area_perimeter())),
            other => Err(format!(
                "gui: no chart `{other}` in {CHART_VAR}; the charts are latent, area_perimeter"
            )),
        }
    }

    /// [`open`] with the field computed on `backend` and the facts' override `value`.
    pub fn open_with(
        backend: Arc<dyn FieldBackend>,
        value: Option<&str>,
    ) -> Result<(RealSide, Arc<RealCanvas>, Check), String> {
        let context = crate::device::open("gui real canvas")?;
        let real = AdapterFacts::of(&context.adapter);
        let check = crate::device::check(crate::device::facts_for(value, real)?.as_ref());
        let (sim, render) = start();
        let gpu = gpu_source(&context);
        let rounds = trace_rounds(&context);
        let canvas = Arc::new(RealCanvas::on(context, crate::real::blank()));
        let side = RealSide::with_canvas(sim, render, canvas.clone())
            .following(Threaded::new(backend))
            .with_gpu(gpu)
            .with_rounds(rounds);
        Ok((computing_on(side)?, canvas, check))
    }

    /// The environment variable that starts the field's quads on the GPU (`gpu`) or the CPU (`cpu`), as the Run window's
    /// switch would. Unset, the window takes the device check's choice and a capture the CPU, so that it is the same
    /// picture on every machine.
    pub const COMPUTE_VAR: &str = "PRIN_COMPUTE";

    /// `side` with its switch where [`COMPUTE_VAR`] puts it; an error where it asks for a GPU the side has not.
    fn computing_on(mut side: RealSide) -> Result<RealSide, String> {
        match std::env::var(COMPUTE_VAR).as_deref() {
            Err(_) | Ok("cpu") => Ok(side),
            Ok("gpu") => {
                if let Some(why) = side.gpu_refused() {
                    return Err(format!("gui: {COMPUTE_VAR}=gpu, but {why}"));
                }
                side.set_gpu(true);
                Ok(side)
            }
            Ok(other) => Err(format!(
                "gui: {COMPUTE_VAR}=\"{other}\" is not a device; it is cpu or gpu"
            )),
        }
    }

    /// The GPU's quad source on the canvas's device, its survey modules where `cargo xtask build-kernel` wrote them,
    /// or why there is none.
    fn gpu_source(context: &CanvasContext) -> Result<Threaded, String> {
        engine::quadtree::gpu::open_source(
            &context.adapter.get_info(),
            &context.device,
            &context.queue,
            &engine::quadtree::gpu::module_dir(),
            system_build().as_deref(),
        )
    }

    /// What marches the Inspector's comparison's f32 runs: the survey on the canvas's device where its modules are
    /// built, else the survey's lanes on the host, which the comparison names.
    fn trace_rounds(context: &CanvasContext) -> Arc<dyn engine::inspector::gpu_trace::Rounds> {
        match engine::inspector::gpu_trace::OnDevice::open(
            &context.device,
            &context.queue,
            &engine::quadtree::gpu::module_dir(),
        ) {
            Ok(device) => Arc::new(device),
            Err(_) => Arc::new(engine::inspector::gpu_trace::OnHost),
        }
    }

    /// The system's version and build where the adapter reports no driver, as Metal does not: its driver ships with
    /// the system. `None` off macOS, or where `sw_vers` answers nothing.
    fn system_build() -> Option<String> {
        if !cfg!(target_os = "macos") {
            return None;
        }
        let read = |flag: &str| {
            let out = std::process::Command::new("sw_vers")
                .arg(flag)
                .output()
                .ok()?;
            let text = String::from_utf8_lossy(&out.stdout).trim().to_owned();
            (out.status.success() && !text.is_empty()).then_some(text)
        };
        Some(format!(
            "macOS {} ({})",
            read("-productVersion")?,
            read("-buildVersion")?
        ))
    }

    /// The stain `id` names: a preset by its file's name, or a debug view by its source's id (`debug/checks/word`).
    fn named_stain(id: &str) -> Result<engine::contract::stain::graph::StainGraph, String> {
        let presets = engine::contract::stain::preset::library().map_err(|e| e.to_string())?;
        if let Some(p) = presets.into_iter().find(|p| p.id == id) {
            return Ok(p.graph);
        }
        engine::contract::stain::assembled::library()
            .map_err(|e| e.to_string())?
            .into_iter()
            .find(|e| e.id == id)
            .and_then(|e| e.graph)
            .ok_or(format!("capture: --stain names no stain `{id}`"))
    }

    /// The real side the capture shoots: at the capture's view ([`capture_view`]), not the start state, following the
    /// quads through the threaded march like the window does, over a blank canvas. Nothing is computed here: the
    /// capture's first frames ask for the quads and wait until the view is finished ([`capture::finished`]).
    pub fn open_capture_following(
        backend: Arc<dyn FieldBackend>,
        preset: Option<engine::outcome_presets::Preset>,
        edits: &[engine::contract::set_field::SimField],
        stain: Option<&str>,
        horizon: Option<&str>,
        (plane, masses): (Option<engine::chart_presets::ChartPreset>, Option<[u32; 3]>),
        set: &[(String, String)],
    ) -> Result<(RealSide, Arc<RealCanvas>), String> {
        let (mut sim, mut render) = capture_view();
        if let Some(plane) = plane {
            for field in plane.edits(&sim) {
                engine::contract::store::write_sim(&mut sim, field);
            }
        }
        if let Some(preset) = preset {
            for field in preset.edits(&sim) {
                engine::contract::store::write_sim(&mut sim, field);
            }
            render.stain_graph = engine::presets::outcome_t_end().map_err(|e| e.to_string())?;
        }
        for field in edits {
            engine::contract::store::write_sim(&mut sim, field.clone());
        }
        if let Some(masses) = masses {
            sim.chart.id = engine::contract::sim_config::ChartId::third_body(masses.map(f64::from))
                .ok_or("capture: --masses are not positive")?;
        }
        if let Some(id) = stain {
            render.stain_graph = named_stain(id)?;
        }
        if let Some(t) = horizon {
            sim.horizon.t = t.parse().map_err(|_| format!("capture: --horizon `{t}`"))?;
        }
        // The picture at its own horizon, whatever set it: the capture view's time may lie past or short of it.
        render.playhead.t = sim.horizon.t;
        for (name, value) in set {
            let g = &mut render.stain_graph;
            let ids: Vec<_> = g
                .nodes()
                .map(|n| n.id)
                .filter(|&id| {
                    g.uniforms(id)
                        .is_ok_and(|u| u.iter().any(|u| &u.name == name))
                })
                .collect();
            if ids.is_empty() {
                return Err(format!(
                    "capture: --set {name}: no node of the stain declares it"
                ));
            }
            let value = capture::set_values(name, value)?;
            for id in ids {
                g.set_param(id, name, value.clone())
                    .map_err(|e| format!("capture: --set {name}: {e:?}"))?;
            }
        }
        let context = crate::device::open("gui real canvas")?;
        let gpu = gpu_source(&context);
        let rounds = trace_rounds(&context);
        let canvas = Arc::new(RealCanvas::on(context, crate::real::blank()));
        let side = RealSide::with_canvas(sim, render, canvas.clone())
            .following(Threaded::new(backend))
            .with_gpu(gpu)
            .with_rounds(rounds);
        Ok((computing_on(side)?, canvas))
    }

    /// A real side at the capture's view ([`capture_view`]), not the start state, its field of `size` samples computed
    /// first through `backend`, blocking, so the figure and the panels show the one slice at once: for tests that need a
    /// drawn picture. The capture itself uses [`open_capture_following`].
    pub fn open_capture(
        backend: &dyn FieldBackend,
        size: [usize; 2],
        preset: Option<engine::outcome_presets::Preset>,
    ) -> Result<(RealSide, Arc<RealCanvas>), String> {
        let (mut sim, mut render) = capture_view();
        if let Some(preset) = preset {
            for field in preset.edits(&sim) {
                engine::contract::store::write_sim(&mut sim, field);
            }
            render.stain_graph = engine::presets::outcome_t_end().map_err(|e| e.to_string())?;
        }
        open_at((sim, render), backend, size)
    }

    /// The real side at the state `(sim, render)`, the field of `sim` at `size` samples computed through `backend`,
    /// blocking, and its canvas open on its records.
    fn open_at(
        (sim, render): (SimConfig, RenderState),
        backend: &dyn FieldBackend,
        size: [usize; 2],
    ) -> Result<(RealSide, Arc<RealCanvas>), String> {
        let [w, h] = size;
        eprintln!("gui: computing the {w}×{h} field");
        let begun = std::time::Instant::now();
        let payload = payload(backend, &sim, size)?;
        eprintln!(
            "gui: the field took {:.1} s: {:?}",
            begun.elapsed().as_secs_f64(),
            payload.field.histogram()
        );
        let field = payload.field.clone();
        let canvas = Arc::new(RealCanvas::of(payload)?);
        let quad = engine::quadtree::Quad::root(size[0]).sim(&sim);
        let side = RealSide::with_canvas(sim, render, canvas.clone()).drawing(quad, field);
        Ok((side, canvas))
    }

    /// Opens the app's window on the real engine through `runner`.
    fn window(
        runner: impl FnOnce(&str, eframe::NativeOptions, eframe::AppCreator<'static>) -> eframe::Result,
        stand_in: bool,
    ) -> Result<(), String> {
        let (side, canvas, check) = open()?;
        let side = if stand_in { side.standing_in() } else { side };
        let title = window_title(side.is_mock());
        runner(
            title,
            super::options(canvas.as_ref(), title, super::WINDOW_SIZE, LEAST_WINDOW),
            Box::new(move |cc| {
                crate::theme::install(&cc.egui_ctx);
                let format = cc
                    .wgpu_render_state
                    .as_ref()
                    .ok_or("eframe opened no wgpu renderer")?
                    .target_format;
                let app =
                    App::with_settings(side, format, Store::platform()).with_device_check(&check);
                Ok(Box::new(
                    app.with_shaders(Shaders::platform())
                        .with_stains(crate::stain::your_stains::Stains::platform()),
                ))
            }),
        )
        .map_err(|e| format!("gui: {e}"))
    }
}

/// The commands on the mock, always compiled; the `mock` feature only chooses whether `run` dispatches to them (RQ-252).
pub mod mock {
    use std::sync::Arc;

    use crate::app::{window_title, App};
    use crate::capture;
    use crate::layout::LEAST_WINDOW;
    use crate::measure;
    use crate::mock::{canvas::MockCanvas, MockEngine};
    use crate::settings::Store;
    use crate::shaders::Shaders;
    use crate::side::{EngineSide, MockSide};

    pub use super::{options, WINDOW_SIZE};

    /// The environment variable that turns the mock's invalid-pixel test hook on at launch (R-467 D8; REQ-GUI-226):
    /// `s₀,t₀,s₁,t₁`, the region `[s₀, t₀, s₁, t₁)` of the field the hook flags ([`MockCanvas::flag_invalid`]).
    pub const INVALID_VAR: &str = "PRIN_MOCK_INVALID";

    /// The region `value` (of [`INVALID_VAR`]) names: four finite numbers `s₀,t₀,s₁,t₁`, separated by commas, with
    /// `s₀ < s₁` and `t₀ < t₁`; unset flags none. Any other value is refused with a message naming it.
    pub fn invalid_region(value: Option<&str>) -> Result<Option<[f32; 4]>, String> {
        let Some(value) = value else {
            return Ok(None);
        };
        let refuse = |why: &str| {
            format!(
                "{INVALID_VAR}={value:?} is not a region: {why}; give it as s₀,t₀,s₁,t₁, four numbers with s₀ < s₁ \
                 and t₀ < t₁, e.g. {INVALID_VAR}=-0.5,-0.5,0,1.5"
            )
        };
        let numbers: Vec<f32> = value
            .split(',')
            .map(|part| part.trim().parse::<f32>())
            .collect::<Result<_, _>>()
            .map_err(|_| refuse("each of its parts must be a number"))?;
        let region: [f32; 4] = numbers
            .try_into()
            .map_err(|_| refuse("it must have four parts"))?;
        if !region.iter().all(|v| v.is_finite()) {
            return Err(refuse("each of its numbers must be finite"));
        }
        if region[0] >= region[2] || region[1] >= region[3] {
            return Err(refuse("it must not be empty"));
        }
        Ok(Some(region))
    }

    /// The mock's canvas, its test hook flagging [`INVALID_VAR`]'s region if it is set.
    fn canvas() -> Result<Arc<MockCanvas>, String> {
        canvas_flagging(std::env::var(INVALID_VAR).ok().as_deref())
    }

    /// The mock's canvas, its test hook flagging the region `value` names ([`invalid_region`]), a malformed value
    /// refused before any device is opened.
    pub fn canvas_flagging(value: Option<&str>) -> Result<Arc<MockCanvas>, String> {
        let region = invalid_region(value)?;
        let canvas = Arc::new(MockCanvas::new()?);
        if let Some(region) = region {
            canvas.flag_invalid(region);
        }
        Ok(canvas)
    }

    /// The measured window's size when it opens, its inner size: wider by the panel's strip, so the app keeps
    /// [`WINDOW_SIZE`] where the display has room. The browser runners (`web/skeleton/runner/chrome.mjs`, `safari.mjs`) ask
    /// for the same numbers, but those set the browser's outer window, so there the app's height is less by the toolbars.
    /// The sizes need not match: each run's report gives the size it got, `app_width` and `app_height`.
    pub const MEASURED_WINDOW_SIZE: [f32; 2] =
        [WINDOW_SIZE[0] + measure::PANEL_WIDTH, WINDOW_SIZE[1]];

    /// The measured window's least inner size: the app keeps [`LEAST_WINDOW`] beside the panel's strip.
    pub const MEASURED_LEAST_WINDOW: [f32; 2] =
        [LEAST_WINDOW[0] + measure::PANEL_WIDTH, LEAST_WINDOW[1]];

    /// Runs the command `args` names; the window through `runner`, which `eframe::run_native` is outside tests.
    pub fn dispatch(
        args: &[String],
        runner: impl FnOnce(&str, eframe::NativeOptions, eframe::AppCreator<'static>) -> eframe::Result,
    ) -> Result<(), String> {
        match args.first().map(String::as_str) {
            None => window(runner),
            Some("capture") => {
                let args = capture::Args::parse(&args[1..])?;
                if args.shaders.is_some() {
                    return Err("capture: the mock takes no --shaders".to_owned());
                }
                if args.quad.is_some() {
                    return Err("capture: the mock takes no --quad".to_owned());
                }
                if !args.edits.is_empty() {
                    return Err("capture: the mock takes no --chart or --links".to_owned());
                }
                let canvas = canvas()?;
                let (shot, compass) = capture::shoot_case(canvas, &args.screen, &args.steps);
                capture::write(&shot, &args.out)?;
                compass.map_or(Ok(()), |compass| capture::write_compass(&compass, &args.out))
            }
            Some("--bench") => {
                let name = args.get(1).map(String::as_str);
                print!("{}", crate::bench::run(name, canvas)?);
                Ok(())
            }
            Some(other) => Err(format!(
                "gui: unknown command `{other}`; run with no argument, `capture --screen … --steps … --out …`, or \
                 `--bench {}`",
                crate::bench::NAME
            )),
        }
    }

    /// Opens the app's window on the mock through `runner`; with [`measure::MEASURE_VAR`] set, with the measurement
    /// panel.
    fn window(
        runner: impl FnOnce(&str, eframe::NativeOptions, eframe::AppCreator<'static>) -> eframe::Result,
    ) -> Result<(), String> {
        let canvas = canvas()?;
        let side = MockSide::new(MockEngine::new(), Some(canvas.clone()));
        let title = window_title(side.is_mock());
        if std::env::var(measure::MEASURE_VAR).as_deref() == Ok("1") {
            return measured_window(title, &canvas, side);
        }
        runner(
            title,
            options(canvas.as_ref(), title, WINDOW_SIZE, LEAST_WINDOW),
            Box::new(move |cc| {
                crate::theme::install(&cc.egui_ctx);
                let format = cc
                    .wgpu_render_state
                    .as_ref()
                    .ok_or("eframe opened no wgpu renderer")?
                    .target_format;
                let app = App::with_settings(side, format, Store::platform());
                Ok(Box::new(
                    app.with_shaders(Shaders::platform())
                        .with_stains(crate::stain::your_stains::Stains::platform()),
                ))
            }),
        )
        .map_err(|e| format!("gui: {e}"))
    }

    /// No window in a test: the measured window takes a real display and a real event loop, as `eframe::run_native` does.
    #[cfg(test)]
    fn measured_window(_title: &str, _canvas: &MockCanvas, _side: MockSide) -> Result<(), String> {
        Err("no measured window in a test".to_owned())
    }

    #[cfg(not(test))]
    use self::measured::measured_window;

    /// What only runs on a real display, so no test builds it, and cargo-mutants skips it (applied per R-369, as
    /// `.cargo/mutants.toml`'s note has it for code a test cannot build); the skeleton's gui review runs it.
    #[cfg(not(test))]
    #[cfg_attr(test, mutants::skip)]
    mod measured {
        use super::{
            measure, options, App, MockCanvas, MockSide, Store, MEASURED_LEAST_WINDOW,
            MEASURED_WINDOW_SIZE,
        };
        use crate::measure::{Environment, Measured, Session};

        /// The window with the measurement panel.
        pub(super) fn measured_window(
            title: &str,
            canvas: &MockCanvas,
            side: MockSide,
        ) -> Result<(), String> {
            let var = |name: &str| std::env::var(name).ok();
            let (delay, run) = (var(measure::DELAY_VAR), var(measure::RUN_VAR));
            // A malformed flag is refused before the window opens.
            let env = Environment::native(Some("1"), delay.as_deref(), run.as_deref(), None)?;
            eframe::run_native(
                title,
                options(canvas, title, MEASURED_WINDOW_SIZE, MEASURED_LEAST_WINDOW),
                Box::new(move |cc| {
                    crate::theme::install(&cc.egui_ctx);
                    let format = cc
                        .wgpu_render_state
                        .as_ref()
                        .ok_or("eframe opened no wgpu renderer")?
                        .target_format;
                    let app = App::with_settings(side, format, Store::platform());
                    Ok(Box::new(
                        Measured::new(
                            app,
                            env.map(Session::new),
                            Box::new(|report| println!("{report}")),
                        )
                        .reading_rate(Box::new(monitor_rate)),
                    ))
                }),
            )
            .map_err(|e| format!("gui: {e}"))
        }

        /// The rate of the monitor the window is on, as winit reports it, which the app's work does not change.
        fn monitor_rate(frame: &eframe::Frame) -> Option<f64> {
            let monitor = frame.winit_window()?.current_monitor()?;
            let millihertz = monitor.refresh_rate_millihertz()?;
            Some(f64::from(millihertz) / 1000.0)
        }
    }
}
