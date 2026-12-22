# TASK-M8-38 — v1 web's membranes: set_field and SAB input in, the ~10 Hz snapshot out, the inspector worker

- **Milestone:** M8
- **Depends on:** TASK-M8-37, TASK-M8-09
- **Reviewers:** code, perf
- **Pitfalls:** none
- **Size:** ~500 lines

## Goal
The engine↔GUI membrane has exactly three crossings for engine state, in v1 web messages between the GUI's wasm context on the main thread and the engine's worker: `set_field(path, value)` of plain serialised data as the GUI's only write, a GUI-sized snapshot throttled to ~10 Hz, and the OffscreenCanvas transferred once. Input deltas reach the engine through a SharedArrayBuffer written with Atomics and read at the top of every frame (pointer events coalesced) when cross-origin isolated, otherwise one coalesced postMessage per main-thread rAF tick — chosen once at boot behind one engine interface. No wasm-bindgen object handle reaches JS. Click-to-inspect sends cursor coordinates; the f64 re-integration runs fire-and-forget in the inspector worker (a second wasm context) and posts back. The GUI redraws at frame rate from the last snapshot. v1 web's other crossings are a second, enumerated platform list (systems_architecture §3's table), plain data and never engine-sized, and both lists are checked in CI; this task defines the browser transport of `prin profile query --live`, the list's row 14.

## References
- `docs/contracts/principia_caching_contract.md` § "Part 6a — The threading model: the render loop lives in a worker (and that worker is the wasm engine)"
- `docs/design/principia_systems_architecture.md` § "3. The membrane — the deployment view (demoted, not diminished)"
- `docs/contracts/principia_canonical_spec.md` § "6. Memory & deployment model *(authoritative: `memory_tiers`, `caching_contract`, `deep_zoom`, `systems_architecture`)*"
- `docs/design/principia_systems_architecture.md` § "5. The seam catalogue"
- `docs/contracts/principia_canonical_spec.md` § "9. The load-bearing invariants (the walls — the primary comparison checklist)"
- `docs/design/principia_systems_architecture.md` § "6. Cross-cutting invariants (the load-bearing walls)"
- `docs/contracts/principia_gui_state_contract.md` § "1. The one-way dependency rule"

## Deliverables
- `crates/engine/src/wasm/{membrane,input,inspector_entry}.rs` — the engine's end, without browser types so its tests run natively: the host that takes edits and gives the throttled snapshot, the GUI's remote, the input cells and the inspector's answer; `crates/gui/src/web/contexts.rs` — the exports that carry them, in the app's one wasm module, which each worker instantiates for itself.
- `web/skeleton/{input,membrane,inspector}.js` — the page's end: the two input transports and the boot's choice, the engine worker's messages, the inspector's latest-wins; `web/skeleton/{engine-worker,inspector-worker}.js` — the two workers.
- Tests: `sab_coalesce`, `boot_selects_backend`, `snapshot_rate`, `transports_equal`, and the `membrane` check of `web/skeleton/runner/smoke.mjs`.
- `cargo xtask lint membrane` (`xtask/src/lint_membrane.rs`, the CI check of both lists; the browser functions allowed are `xtask/src/membrane_imports.txt`), its control fixtures in `cargo test -p xtask lint_membrane`.

## Acceptance tests
- `cargo test -p xtask sab_coalesce` — a burst of pointer moves leaves one shared state and queues no message.
- `cargo test -p xtask boot_selects_backend` — a page that is not cross-origin isolated selects postMessage.
- `cargo test -p engine --test cpu snapshot_rate` — snapshots at least 100 ms apart; the GUI reads the last one every frame between them.
- `cargo test -p engine --test cpu transports_equal` and `cargo test -p xtask transports_equal` — both transports deliver the same edits and the same motion, on the engine's end and on the page's.
- `node web/skeleton/runner/smoke.mjs <site>`, the `membrane` check, in Chromium and WebKit — in the built page, over each transport: edits in, throttled snapshots out, and the inspector's answer from its own worker while the page keeps its frames.
- Review checklist (code reviewer) — no wasm-bindgen object handle is exported to JS; snapshot payload size is GUI-sized.
- Review checklist (code reviewer) of the wasm-bindgen layer — review the wasm-bindgen layer: exported functions take/return serialised data only; no exported struct with callable methods reaches the scheduler or other internals.
- `cargo xtask lint membrane [--site <built site>]` and `cargo test -p xtask lint_membrane` — each wasm module's imports and exports, and the messages between the two contexts, checked against the three crossings and the platform list, the lint passing on the build; controls, as xtask fixtures: an extra export or message carrying engine state, a platform crossing missing from the list, and an engine-sized message, each fail the lint, naming the crossing.
- Review checklist (the reviewers) — systems_architecture §3's row 14 states how `prin profile query --live` reaches the page's profiler in v1 web, as plain data.
- Review checklist (perf reviewer) — inspector runs in a separate worker; main thread never blocks.

## Notes
- The browser build is v1 web, the whole native app in the browser, which needs more crossings than the three (downloads, file drops, the clipboard, audio and more; measured in `docs/design/principia_systems_architecture.md` § "3. The membrane — the deployment view (demoted, not diminished)", "v1 web, and what it crosses"). The three crossings stay for engine state, and the platform list is the second list, both enforced in CI; egui runs in its own wasm context on the main thread, the engine in its worker.
- The browser transport of `prin profile query --live` is defined in systems_architecture §3's row 14; the Profiler (TASK-M8-28) builds it.
- The page starts neither worker until the engine's frame loop runs in one (TASK-M8-37).
