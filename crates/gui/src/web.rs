//! The wasm entry of the browser build, for the loader (`web/skeleton/`). The page runs the real engine on the main
//! thread, in eframe's web runner ([`start_main`]): its field is the CPU march of `crate::real::web`, computed a share
//! a frame, drawn on the page's WebGPU device. A page with no WebGPU says only [`crate::real::web::NEEDS_WEBGPU`], and
//! never draws the mock's stand-in. The worker layout ([`WorkerApp`]) refuses to start until the plan's browser task
//! gives it the real engine.

use eframe::egui;
use eframe::egui_wgpu::{WgpuSetup, WgpuSetupExisting};
use eframe::{WebOptions, WebRunner};
use engine::quadtree::planner::MarchCount;
use js_sys::Function;
use wasm_bindgen::prelude::*;
use web_sys::HtmlCanvasElement;

use crate::app::{window_title, App};
use crate::measure::{Environment, Measured, Session};
use crate::pace::Pace;
use crate::real::web::Start;
use crate::side::{EngineSide, RealSide};

mod contexts;

/// The title of the page.
#[wasm_bindgen]
pub fn title() -> String {
    window_title(false).to_owned()
}

/// A failure, as the loader reads it.
fn fail(message: impl std::fmt::Display) -> JsValue {
    JsValue::from_str(&message.to_string())
}

/// Panics reach the console and the loader's `__principiaPanic`, which says so on the page: a panic after the first
/// frame leaves no error to await, and a canvas that silently stops looks like a black one.
fn hook_panics() {
    std::panic::set_hook(Box::new(|info| {
        let text = info.to_string();
        web_sys::console::error_1(&JsValue::from_str(&text));
        let handler =
            js_sys::Reflect::get(&js_sys::global(), &JsValue::from_str("__principiaPanic"))
                .ok()
                .and_then(|f| f.dyn_into::<Function>().ok());
        if let Some(handler) = handler {
            let _ = handler.call1(&JsValue::NULL, &JsValue::from_str(&text));
        }
    }));
}

/// An app that tells the loader when its first frame has run, which is when the loading screen goes, and draws no faster
/// than the GPU ([`Pace`]).
struct Announced {
    app: Measured<RealSide>,
    ready: Option<Function>,
    pace: Pace,
    queue: wgpu::Queue,
    /// The last frame's cursor and text field, which a frame held back keeps: eframe would show the arrow and take the
    /// focus from the text.
    kept: (egui::CursorIcon, Option<egui::output::IMEOutput>),
    held: bool,
    /// What the field's jobs have marched since the page opened.
    marched: MarchCount,
}

impl eframe::App for Announced {
    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        if self.held {
            ctx.output_mut(|o| (o.cursor_icon, o.ime) = self.kept);
        }
        eframe::App::logic(&mut self.app, ctx, frame);
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        // Before this frame's own submit, so the frame is finished once all before it are.
        self.queue.on_submitted_work_done(self.pace.begin(ui.ctx()));
        publish_field(ui);
        eframe::App::ui(&mut self.app, ui, frame);
        // Here, not in `logic`: a frame held back marches nothing, and would add the last one's counts again.
        self.publish_march();
        self.kept = ui.ctx().output(|o| (o.cursor_icon, o.ime));
        if let Some(ime) = &mut self.kept.1 {
            ime.should_interrupt_composition = false;
        }
        if let Some(ready) = self.ready.take() {
            if let Err(e) = ready.call0(&JsValue::NULL) {
                web_sys::console::error_1(&e);
            }
        }
    }

    fn raw_input_hook(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        self.held = self.pace.hold(raw_input);
        if !self.held {
            eframe::App::raw_input_hook(&mut self.app, ctx, raw_input);
        }
    }

    fn clear_color(&self, visuals: &egui::Visuals) -> [f32; 4] {
        eframe::App::clear_color(&self.app, visuals)
    }
}

impl Announced {
    /// The march behind the figure as `window.__principiaMarch`, which the runner's play measurement reads: the landing
    /// drawn (-1 before the first picture, the horizon's own as 65536), the jobs gone on and begun from 0, the landings
    /// marched and the marches dropped for memory since the page opened, and the marches kept now with their bytes.
    fn publish_march(&mut self) {
        let side = self.app.app.side();
        let m = side.marched().unwrap_or_default();
        self.marched.continued += m.continued;
        self.marched.from_zero += m.from_zero;
        self.marched.landings += m.landings;
        self.marched.over_budget += m.over_budget;
        let landing = side
            .drawn_landing()
            .map_or(-1.0, |k| k.map_or(65_536.0, f64::from));
        let values: js_sys::Array = [
            landing,
            self.marched.continued as f64,
            self.marched.from_zero as f64,
            self.marched.landings as f64,
            self.marched.over_budget as f64,
            m.kept as f64,
            m.kept_bytes as f64,
        ]
        .into_iter()
        .map(JsValue::from_f64)
        .collect();
        let _ = js_sys::Reflect::set(
            &js_sys::global(),
            &JsValue::from_str("__principiaMarch"),
            &values,
        );
    }
}

/// The field's rectangle, `[x, y, width, height]` in the canvas's physical pixels, as `window.__principiaField`: where
/// the page's browser check measures that the field keeps its aspect in every window shape. It is the field of the
/// layout's default splits, which is the one a fresh page draws; a saved split would move it.
fn publish_field(ui: &egui::Ui) {
    let ppp = ui.ctx().pixels_per_point();
    let field = crate::layout::Layout::new(ui.max_rect(), ppp).field;
    let values = js_sys::Array::of4(
        &JsValue::from_f64(f64::from(field.min.x * ppp)),
        &JsValue::from_f64(f64::from(field.min.y * ppp)),
        &JsValue::from_f64(f64::from(field.width() * ppp)),
        &JsValue::from_f64(f64::from(field.height() * ppp)),
    );
    let _ = js_sys::Reflect::set(
        &js_sys::global(),
        &JsValue::from_str("__principiaField"),
        &values,
    );
}

/// Tells the loader's `step` that the start-up has reached `name`.
fn reached(step: &Function, name: &str) {
    if let Err(e) = step.call1(&JsValue::NULL, &JsValue::from_str(name)) {
        web_sys::console::error_1(&e);
    }
}

/// The session `environment` asks for: the loader's JSON, or none without `?measure`.
fn session(environment: Option<String>) -> Result<Option<Session>, JsValue> {
    environment
        .map(|text| Environment::browser(&text).map(Session::new).map_err(fail))
        .transpose()
}

/// The sink of a session's reports: the loader's function, called with the JSON.
fn sink(report: Function) -> Box<dyn FnMut(String)> {
    Box::new(move |json| {
        if let Err(e) = report.call1(&JsValue::NULL, &JsValue::from_str(&json)) {
            web_sys::console::error_1(&e);
        }
    })
}

/// Starts the app on the main thread on `canvas`, in eframe's web runner. `step` is told `"device"`, `"field"` and
/// `"window"` as the start-up reaches each (the WebGPU device, the field's first pass, the app's window), and `ready`
/// once the first frame has run.
#[wasm_bindgen]
pub async fn start_main(
    canvas: HtmlCanvasElement,
    environment: Option<String>,
    report: Function,
    step: Function,
    ready: Function,
) -> Result<(), JsValue> {
    hook_panics();
    let session = session(environment)?;
    let context = crate::mock::canvas::open_browser().await.map_err(fail)?;
    reached(&step, "device");
    let check = crate::device::check(Some(&crate::device::AdapterFacts::of(&context.adapter)));
    let (side, _canvas) = Start::opening().open(context.clone());
    reached(&step, "field");
    let mut options = WebOptions::default();
    options.wgpu_options.wgpu_setup = WgpuSetup::Existing(WgpuSetupExisting {
        instance: context.instance,
        adapter: context.adapter,
        device: context.device,
        queue: context.queue.clone(),
    });
    let queue = context.queue;
    let runner = WebRunner::new();
    runner
        .start(
            canvas,
            options,
            Box::new(move |cc| {
                crate::theme::install(&cc.egui_ctx);
                let format = cc
                    .wgpu_render_state
                    .as_ref()
                    .ok_or("eframe opened no wgpu renderer")?
                    .target_format;
                let app = App::new(side, format).with_device_check(&check);
                reached(&step, "window");
                Ok(Box::new(Announced {
                    app: Measured::new(app, session, sink(report)),
                    ready: Some(ready),
                    pace: Pace::default(),
                    queue,
                    kept: Default::default(),
                    held: false,
                    marched: MarchCount::default(),
                }))
            }),
        )
        .await?;
    // The page lives as long as the runner.
    std::mem::forget(runner);
    Ok(())
}

/// The worker layout's entry, which refuses: that layout's app holds the mock engine, which the page never draws. The
/// loader reads the refusal as a worker that failed to start and runs the main thread's app.
#[wasm_bindgen]
pub struct WorkerApp;

#[wasm_bindgen]
impl WorkerApp {
    /// Rejects with the reason the worker layout cannot run.
    pub async fn start() -> Result<WorkerApp, JsValue> {
        Err(fail("the worker layout has no real engine yet"))
    }
}
