# TASK-M8-37 — Browser build (v1 web): the wasm engine in a Web Worker on an OffscreenCanvas, the main-thread shell, coi-serviceworker

- **Milestone:** M8
- **Depends on:** TASK-M8-02, TASK-M8-04, TASK-M7-16, TASK-M8-86
- **Reviewers:** code, perf
- **Pitfalls:** none
- **Size:** ~530 lines

## Goal
v1 web's build exists (the whole native app, compiled to run in the browser, its GUI the native app's): the whole frame loop (WebGPU device, scheduler, cache, quadtree, compute and render, playhead and barrier) runs in the wasm engine inside a Web Worker on an OffscreenCanvas transferred once at startup; the main thread holds the GUI's own wasm context (egui), a loader and the input pump, owns no simulation state and hosts no DOM GUI; the figure is drawn on the worker's `OffscreenCanvas` and the GUI on a main-thread canvas above it, two surfaces with no compositing step. Resize is observed on the main thread and sent as one message that reconfigures the swapchain in the worker. Cross-origin isolation on GitHub Pages comes from a self-hosted `coi-serviceworker` beside `index.html`. The equirect bake is debounced (120 ms) via `copyExternalImageToTexture` and never lands inside the frame callback.

## References
- `docs/design/principia_memory_tiers.md` § "3. Memory model — payload + render targets"
- `docs/contracts/principia_caching_contract.md` § "Part 6a — The threading model: the render loop lives in a worker (and that worker is the wasm engine)"
- `docs/contracts/principia_canonical_spec.md` § "1. The substrate (the defining decision)"
- `docs/design/principia_systems_architecture.md` § "3. The membrane — the deployment view (demoted, not diminished)"
- `docs/contracts/principia_canonical_spec.md` § "6. Memory & deployment model *(authoritative: `memory_tiers`, `caching_contract`, `deep_zoom`, `systems_architecture`)*"
- `docs/design/principia_systems_architecture.md` § "5. The seam catalogue"
- `docs/design/principia_systems_architecture.md` § "6. Cross-cutting invariants (the load-bearing walls)"
- `docs/design/principia_temporal_architecture_note.md` § "The frame loop — the one genuinely new object (and what makes lockstep clean)"
- `docs/contracts/principia_gui_state_contract.md` § "1. The one-way dependency rule"
- `docs/contracts/principia_caching_contract.md` § "Part 6 — The responsiveness invariant: the main thread never waits"
- `docs/design/principia_dd_telemetry_and_tiers.md` § "5. The artefact: one file, plain text, readable by the sender"

## Deliverables
- `web/` — `package.json`, `index.html`, `coi-serviceworker.js` (vendored), `src/main.ts` (shell), `src/engine.worker.ts` (loads the wasm engine), `src/resize.ts`.
- `crates/engine/src/wasm/entry.rs` — the worker entry, surface from the transferred OffscreenCanvas.
- `crates/engine/src/wasm/bake.rs` — the debounced bake upload.
- The session header's browser rule: the header writer takes the running backend's fast-math capability, and the browser build (`crates/engine/src/wasm/entry.rs`) passes one that exposes no control, so each stage's compiled mode is written as "unknown".
- Tests: `resize_one_message`, `bake_outside_raf`, `session_header_browser_fast_math`.
- The memory estimator's v1-web term: the GUI's main-thread canvas counted as one more display-res surface, `k_d + 1` (memory_tiers §3), and the startup's record of the canvas's allocation.

## Acceptance tests
- Review checklist (code reviewer) — the build produces the engine's worker module and the GUI's main-thread wasm context; the main-thread bundle contains no engine state.
- Review checklist (code reviewer) — the engine crate builds to wasm and contains all CPU-side state; the browser build's GUI is the gui crate's, and web/ holds no GUI and no scheduler/cache/physics state (code review of the web package); the GUI's wasm context runs on the main thread and the engine's in its worker.
- Review checklist (code reviewer) — the main-thread bundle contains no engine state; two worker wasm instances exist (engine, inspector); the GUI's wasm context runs on the main thread.
- Review checklist (code reviewer) — review the v1 web startup path: one transferControlToOffscreen / postMessage transfer of the figure's canvas, no later canvas messages carrying state, the GUI on its own main-thread canvas.
- `cargo test -p engine memory_estimate_web_canvas` — the memory arm: under v1 web the estimate's display-res term is (k_d + 1) × display_px × 4, natively k_d × display_px × 4 (control: a v1-web estimate without the GUI canvas fails); the v1-web startup records the GUI canvas's allocation (width, height, format, buffer count and bytes) in the PR beside the estimate's term.
- `npm --prefix web test -- resize_one_message` — resize event yields one message and one reconfigure.
- Review checklist (code reviewer) — deployment contains the script; no CDN.
- `npm --prefix web test -- bake_outside_raf` — bake upload scheduled outside the rAF callback.
- `cargo test -p engine session_header_browser_fast_math` — a header written for a backend with no fast-math control, as the browser build's WebGPU is, records the compute setting as asked for, off and on, and the compute, vertex and fragment modes as "unknown"; a native header never records "unknown".
- Review checklist (code reviewer) — the browser entry (`crates/engine/src/wasm/entry.rs`) passes the no-control fast-math capability that the header writer and the Run window read.

## Notes
- In the browser build each shader stage's compiled fast-math mode is recorded as "unknown", since WebGPU offers no fast-math control.
- `web/` unit tests run under Vitest (`npm --prefix web test` runs `vitest run`); the browser suites run under Playwright.
- The second (inspector) wasm instance is started here and wired in TASK-M8-38.
- The M5 native loop runs on a dedicated render thread; the wasm-engine worker clause is closed here.
- The browser build is v1 web, the whole native app compiled to run in the browser, with the same interface, features and stains; its GUI is the native app's egui, and a TS DOM GUI is v2 web's. egui runs in its own wasm context on the main thread, the engine in its worker; nothing waits.
- The main-thread GUI canvas is a display-res surface the memory estimate did not count; `k_d + 1` in v1 web's estimate carries it, and this task records its allocation. TASK-M5-10's native estimator is unchanged and the v1-web term lands with the v1-web build.
- The v1 web skeleton, TASK-M8-86, comes first: the egui app and the mock engine in wasm on WebGPU, deployed to GitHub Pages by hand only (`workflow_dispatch` from `main` through the `github-pages` environment), with its `web/` and its deploy workflow; the measurements of where egui runs and of the membrane are TASK-M8-96's, which this task does not wait for. This task builds v1 web proper on the skeleton's `web/` and workflow, and keeps every requirement it closes; the deploy stays manual until the human says v1 is ready to be found.
