# TASK-M8-19 — Stain mode layout: library drawer, canvas with Graph | Code, preview, Problems pane (02_stain.png)

- **Milestone:** M8
- **Depends on:** TASK-M8-05, TASK-M6-29
- **Reviewers:** code, qa, physics, gui
- **Pitfalls:** none
- **Size:** ~500 lines

## Goal
Stain mode is the plain node-graph editor over one object — the RenderState stain graph plus display settings — with no separate render-mode, colour-map or debug GUI and no object-based desk. The layout is §1's four surfaces: the collapsible library drawer left (the catalogue, production groups above the debug groups, mapping glyphs, a filter box, and "Your stains" with New, Rename, Import, Export), the canvas centre with its Graph | Code toggle, the live preview (shape sphere or illustrative slice; the default defined in §1) and the node inspector right, and the assembled code and Problems pane below. Debug-tagged registry entries show in the dev GUI and are hidden by `ViewUI.debugVisible = false`. Every slice preview, here and in the Chart builder, keeps the viewport's aspect.

## References
- `docs/gui/design/GUI_DESIGN_NOTES.md` § "02 Stain — the plain node-graph editor"
- `docs/gui/principia_render_gui_spec.md` § "0. The core claim"
- `docs/gui/principia_render_gui_spec.md` § "Part II — The stain editor"
- `docs/gui/principia_render_gui_spec.md` § "1. Layout — four surfaces"
- `docs/gui/principia_render_gui_spec.md` § "16. Open / next"
- `docs/gui/principia_render_gui_spec.md` § "11. Presets = whole graphs"
- `docs/gui/principia_render_gui_spec.md` § "G14. Settled by the notes (record)"
- `docs/gui/principia_render_gui_spec.md` § "G1. Rules that hold everywhere"
- `docs/gui/design/GUI_DESIGN_NOTES.md` § "Rules that hold everywhere"
- `docs/gui/principia_render_gui_spec.md` § "G7. Chart builder (`03_chartbuilder.png`)"
- `docs/gui/design/GUI_DESIGN_NOTES.md` § "03 Chart builder"
- `docs/contracts/principia_gui_state_contract.md` § "3. The registry is the scanned filesystem — for the *fragment* side; compute occupants are Rust build variants"
- `docs/contracts/principia_gui_state_contract.md` § "5. The stain editor — a free, typed node graph"
- `docs/contracts/principia_gui_state_contract.md` § "7. What a replacement GUI must honour (the teardown contract)"

## Deliverables
- `crates/gui/src/stain/{mode,library,preview,problems}.rs`, extending the track's Stain layout (TASK-M6-29) on the mock engine's stain graph, the contract's `RenderState` graph as the mock carries it.
- `crates/gui/src/stain/your_stains.rs` — user stains as serialised graphs (import / export files).
- Tests: `your_stains_roundtrip`; screenshot cases `02_stain/layout`, `02_stain/preview_{sphere,slice}`, `02_stain/library_filter`, `02_stain/aspect_{square,wide}`, `03_chartbuilder/aspect_{square,wide}`.

## Acceptance tests
- Review checklist (gui reviewer) — every stain surface edits the same RenderState graph; no parallel colour or debug editor exists.
- `cargo xtask screenshot 02_stain` (both preview modes; an edit updates the preview) — screenshot in both preview modes against 02_stain.png; an edit updates the preview.
- `cargo xtask screenshot 02_stain` (library; filter narrows rows) — screenshot against 02_stain.png's library; typing in the filter narrows rows.
- `cargo test -p gui your_stains_roundtrip` — create, rename, export and re-import a stain; it round-trips.
- Review checklist (gui reviewer) — no Chazy subtitle or stain-desk code path exists; Stain mode opens the Part II graph editor.
- `cargo xtask screenshot 02_stain` and `cargo xtask screenshot 03_chartbuilder` (aspect cases) — screenshots of 03_chartbuilder and 02_stain layouts: both chart-builder previews and the stain preview are square for a square viewport and match the viewport aspect otherwise.
- `cargo run -p gui --features mock`, `cargo test -p engine conformance` and `cargo test -p gui conformance` — the app launches on the mock and the conformance suite passes on both engines, every contract field this task adds among its cases (closed by TASK-M6-24, re-run here).

## Notes
- The preview default is TASK-M7-22's; this task lays out the preview §1 now names.
- TASK-M6-29 builds Stain mode's layout on the mock engine; this task depends on it and builds the layout on the mock; re-running its acceptance on the real engine is TASK-M8-92's.
- This task is built on the mock engine, on spare agent slots, never holding up the physics chain, and merges once its reviews pass and CI is green without waiting for the gates of M3 to M6. A control that needs a contract field adds it as the corpus names it, with the conformance suite re-run on both engines. TASK-M8-92 wires it to the real engine, re-running every acceptance line here on the real engine with the conformance suite on both. The PR description has a "What to try" section: the clicks and keys that show what changed, on `cargo run -p gui --features mock`.
- This task builds on the contract's stain graph (`engine::stain`) and the track's Stain editor (TASK-M6-29) on the mock. The registry's `debugVisible` filter (`filter.rs`), its test `debug_visible_filter` and the `Category` doc comment are TASK-M8-92's, which reads the real registry's debug tags (TASK-M7-13). The Code view and the Problems pane show the mock's text until TASK-M8-92 wires them.
