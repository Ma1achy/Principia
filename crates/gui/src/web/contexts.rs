//! The exports of the page's two worker contexts, each this same module instantiated again: the engine's
//! (`web/skeleton/engine-worker.js`) and the inspector's (`inspector-worker.js`). They take and return text and cells
//! only, and the engine's state stays in the context that made it: don't export a struct that holds it, which would hand
//! JavaScript a live handle (`cargo xtask lint membrane` refuses one).

use std::cell::RefCell;

use engine::contract::store::StateStore;
use engine::wasm::input::{Cell, Cells, Post, Posted, Shared};
use engine::wasm::inspector_entry;
use engine::wasm::membrane::Host;
use js_sys::{Atomics, Int32Array};
use wasm_bindgen::prelude::*;

use super::{fail, hook_panics};

/// The worker's engine, and the end its posted input is written to.
struct Engine {
    host: Host<StateStore>,
    post: Post,
}

thread_local! {
    static ENGINE: RefCell<Option<Engine>> = const { RefCell::new(None) };
}

fn with<T>(f: impl FnOnce(&mut Engine) -> Result<T, JsValue>) -> Result<T, JsValue> {
    ENGINE.with_borrow_mut(|e| match e {
        Some(engine) => f(engine),
        None => Err(fail("the engine is not open")),
    })
}

fn cells(from: &[i32]) -> Result<Cells, JsValue> {
    from.try_into()
        .map_err(|_| fail(format!("{} input cells, not {}", from.len(), Cell::COUNT)))
}

/// Opens this context's engine on the page's opening view, its input posted.
#[wasm_bindgen]
pub fn engine_open() {
    hook_panics();
    let posted = Posted::default();
    let post = posted.post();
    let (sim, render) = crate::real::capture_view();
    let host = Host::new(StateStore::new(sim, render), posted);
    ENGINE.with_borrow_mut(|e| *e = Some(Engine { host, post }));
}

/// Reads the input from `shared` from now on. The page sends it before any edit, but it can arrive after the first
/// frames: don't open a new engine for it, which would forget when the last snapshot was posted.
#[wasm_bindgen]
pub fn engine_shared_input(shared: Int32Array) -> Result<(), JsValue> {
    let load = move |i: usize| Atomics::load(&shared, i as u32).unwrap_or(0);
    with(|e| {
        e.host.read_from(Shared::new(load));
        Ok(())
    })
}

/// The input's newest posted state.
#[wasm_bindgen]
pub fn engine_input(input: Vec<i32>) -> Result<(), JsValue> {
    let input = cells(&input)?;
    with(|e| {
        e.post.put(input);
        Ok(())
    })
}

/// Applies one call of the GUI's, sent with the input at `input`.
#[wasm_bindgen]
pub fn engine_set_field(input: Vec<i32>, call: &str) -> Result<(), JsValue> {
    let input = cells(&input)?;
    // No frame loop in this worker yet turns the motion into a view.
    with(|e| e.host.receive(input, call, |_, _| {}).map_err(fail))
}

/// One frame at `now` milliseconds: the snapshot's text, where one is due.
#[wasm_bindgen]
pub fn engine_frame(now: f64) -> Result<Option<String>, JsValue> {
    with(|e| {
        e.host.motion();
        e.host.post(now).map_err(fail)
    })
}

/// The snapshot [`engine_frame`] gave was posted at `now` milliseconds: the next is due a period after.
#[wasm_bindgen]
pub fn engine_posted(now: f64) -> Result<(), JsValue> {
    with(|e| {
        e.host.posted(now);
        Ok(())
    })
}

/// The answer to the inspector's request `request`, marched while word 0 of `wanted` is its number, or to the end
/// without `wanted`.
#[wasm_bindgen]
pub fn inspect(request: &str, wanted: Option<Int32Array>) -> Result<String, JsValue> {
    hook_panics();
    let wanted = || Some(Atomics::load(wanted.as_ref()?, 0).ok()? as u32);
    inspector_entry::answer(request, &wanted).map_err(fail)
}
