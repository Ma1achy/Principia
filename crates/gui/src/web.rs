//! The wasm entry of the browser build, for the loader (`web/skeleton/`). The page runs the real engine on the main
//! thread, in eframe's web runner ([`start_main`]): its field is the CPU march of `crate::real::web`, computed a share
//! a frame, drawn on the page's WebGPU device. A page with no WebGPU says only [`crate::real::web::NEEDS_WEBGPU`], and
//! never draws the mock's stand-in. The worker layout ([`WorkerApp`]) refuses to start until the plan's browser task
//! gives it the real engine.

use eframe::egui_wgpu::{WgpuSetup, WgpuSetupExisting};
use eframe::{WebOptions, WebRunner};
use js_sys::Function;
use wasm_bindgen::prelude::*;
use web_sys::HtmlCanvasElement;

use crate::app::{window_title, App};
use crate::measure::{Environment, Measured, Session};
use crate::real::web::Start;

/// The title of the page.
#[wasm_bindgen]
pub fn title() -> String {
    window_title(false).to_owned()
}

/// The page's field computed whole, blocking, as `[state, detail]` per sample row-major: what the page ends on, for the
/// browser check that it is the desktop's.
#[wasm_bindgen]
pub fn field_outcomes() -> Result<Vec<u32>, JsValue> {
    let (sim, _) = crate::real::capture_view();
    let mut progress =
        crate::real::progress::Progress::new(&sim, crate::real::FIELD_SIZE).map_err(fail)?;
    loop {
        if let Some(picture) = progress.step(std::time::Duration::MAX).map_err(fail)? {
            if picture.finished {
                return Ok(picture
                    .stored
                    .field
                    .outcomes
                    .iter()
                    .flat_map(|o| [o.state, o.detail])
                    .collect());
            }
        }
    }
}

/// A failure, as the loader reads it.
fn fail(message: impl std::fmt::Display) -> JsValue {
    JsValue::from_str(&message.to_string())
}

/// Panics reach the console, and, thrown on as a trap, the loader.
fn hook_panics() {
    std::panic::set_hook(Box::new(|info| {
        web_sys::console::error_1(&JsValue::from_str(&info.to_string()));
    }));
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

/// Starts the app on the main thread on `canvas`, in eframe's web runner.
#[wasm_bindgen]
pub async fn start_main(
    canvas: HtmlCanvasElement,
    environment: Option<String>,
    report: Function,
) -> Result<(), JsValue> {
    hook_panics();
    let session = session(environment)?;
    let context = crate::mock::canvas::open_browser().await.map_err(fail)?;
    let (side, _canvas) = Start::new().map_err(fail)?.open(context.clone());
    let mut options = WebOptions::default();
    options.wgpu_options.wgpu_setup = WgpuSetup::Existing(WgpuSetupExisting {
        instance: context.instance,
        adapter: context.adapter,
        device: context.device,
        queue: context.queue,
    });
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
                let app = App::new(side, format);
                Ok(Box::new(Measured::new(app, session, sink(report))))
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
