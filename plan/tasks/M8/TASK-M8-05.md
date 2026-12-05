# TASK-M8-05 — Explore shell: top bar, footer, theme, and the figure left uncovered (01_main.png)

- **Milestone:** M8
- **Depends on:** TASK-M6-24, TASK-M6-30, TASK-M6-46, TASK-M6-47, TASK-M6-49
- **Reviewers:** code, gui
- **Pitfalls:** none
- **Size:** ~250 lines

## Goal
On the mock engine, the Explore page's frame is the shell the human runs with `cargo run -p gui --features mock`: the top bar with the File / View / Windows / Help menus, the Explore / Stain switch, the Overlays ▾ / Run… / Profiler… / Export… entry points, the keyboard breadcrumb slot, and the status line (t, fps, frame ms, quad count, undo / redo depth, "F3 hide") read from the mock's snapshot; the footer with warning and error counts, the latest message, memory and "? keys". Nothing is drawn over the figure: warnings go to the footer. It extends the track's shell (TASK-M6-24, TASK-M6-30, TASK-M6-46, TASK-M6-47, TASK-M6-49). Its wiring to the real engine (egui-wgpu on the engine's device and queue, the real status line and its `budget-bound`) is TASK-M8-88's; the figure past `[0,1]²`, the axis extension types and the area statistics are TASK-M8-87's. It is the first of M8's track tasks.

## References
- `docs/gui/design/GUI_DESIGN_NOTES.md` § "01 Explore — the everyday view"
- `docs/gui/principia_render_gui_spec.md` § "G1. Rules that hold everywhere"
- `docs/gui/design/GUI_DESIGN_NOTES.md` § "Rules that hold everywhere"
- `docs/contracts/principia_gui_state_contract.md` § "1. The one-way dependency rule"
- `docs/gui/principia_render_gui_spec.md` § "G14. Settled by the notes (record)"
- `docs/gui/principia_render_gui_spec.md` § "G2. Explore — the everyday view (`01_main.png`)"
- `docs/contracts/principia_chart_decoder_contract.md` § "Past the unit square — each axis's extension type"
- `docs/design/principia_chart_reference.md` § "5.4 Past the unit square — each axis's extension type"
- `docs/design/principia_coordinate_conventions_note.md` § "The three coordinate spaces (they nest; each is right for its job)"

## Deliverables
- Uses the track's `crates/gui/src/theme.rs` — egui dark default + Ubuntu / Ubuntu Mono (fonts under `crates/gui/assets/fonts/`) (TASK-M6-24) — on the mock engine.
- `crates/gui/src/explore/{top_bar,footer,figure}.rs`, extending the track's top bar and footer (TASK-M6-24) — the status line reads the mock's Snapshot (the frame summary, the undo depth); the figure region admits only the hover label and the lock reticle as marks. The real engine's frame record and binding axis are TASK-M8-88's.
- `crates/gui/src/windows/mod.rs` — the window registry the Windows menu lists (entries filled by later tasks).
- `xtask` screenshot cases `01_main/shell` and `01_main/warning`, on the mock (`01_main/budget_bound` is TASK-M8-88's, `01_main/f3_off` TASK-M8-87's).

## Acceptance tests
- `cargo xtask screenshot 01_main` (warning case) — trigger a warning and an error with the figure visible: screenshot against 01_main.png shows nothing new over the plot; the footer count increments.
- `cargo xtask screenshot 01_main` (footer) and `cargo test -p gui footer_opens_console` — screenshot against 01_main.png's footer; a click opens the 12_console.png layout.
- `cargo run -p gui --features mock`, `cargo test -p engine conformance` and `cargo test -p gui conformance` — the app launches on the mock and the conformance suite passes on both engines, every contract field this task adds among its cases (closed by TASK-M6-24, re-run here).

## Notes
- The footer click opens the console window; its layout (12_console.png) is TASK-M8-27's. Until then the test asserts the console window id is requested.
- TASK-M6-24 builds the shell on the mock engine; this task depends on it. The shell's wiring to the real engine (egui-wgpu on the engine's device and queue, the real status line, the real footer) and its re-run there are TASK-M8-88's. The console's layout is TASK-M6-28's on the mock and TASK-M8-27's on the real engine.
- TASK-M6-24's contract gives the snapshot an optional frame summary (`frame_ms`, `fps`, `quad_count`, `live_memory { heap_bytes, gpu_bytes }`), `None` from the real engine until TASK-M8-88 wires its frame loop to fill it; this task's status line reads the mock's frame summary. The canvas is a separate engine-side trait in `engine::contract`, outside the data contract; the real engine's implementation of it (its device and queue, and drawing the figure into the app's pass) is TASK-M8-88's. On the real engine the window title and the footer carry no "mock engine" tag.
- With F3 off the figure fills the window, each point of the field where the shown layout puts it, so "the figure is identical underneath" is checked over the shown figure's rect. TASK-M6-30 builds it on the mock.
- A control that needs a contract field adds it as the corpus names it, with the conformance suite re-run on both engines. This task is built on the mock engine, on spare agent slots, never holding up the physics chain, and merges once its reviews pass and CI is green without waiting for the gates of M3 to M6. It goes first among M8's track tasks.
- The PR description has a "What to try" section: the clicks and keys that show what changed, on `cargo run -p gui --features mock`.
- The figure past `[0,1]²`, the axis extension types, the area statistics and the Lean Gram factor are TASK-M8-87's; the real engine's egui-wgpu construction, status line, `budget-bound`, View › Debug view and View › F3 fills wiring are TASK-M8-88's; this task shows the two View entries on the mock.
