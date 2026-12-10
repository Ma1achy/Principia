# TASK-M8-08 — Overlays ▾: the grouped toggles, their tiers, the Tier-3 buffer and quad drill-down

- **Milestone:** M8
- **Depends on:** TASK-M8-87, TASK-M4-14, TASK-M5-05, TASK-M6-27
- **Reviewers:** code, qa, physics, gui, perf
- **Pitfalls:** none
- **Size:** ~500 lines

## Goal
Overlays ▾ holds §G2's grouped toggles (Quadtree, Debug, Chart, Trace) with Alt+digit shortcuts, all off and save as default, editing RenderState's overlay set. Every overlay is implemented in the tier §12.1's rule assigns it: the overlay pass (Tier 1), a sim shader (Tier 2), or a tile debug shader fed by the per-visible-quad Tier-3 buffer. The Tier-3 record is defined in §12.1 and the buffer fits the ~16 KB budget for the calibrated typical viewport; finer detail goes to the quad drill-down (click a quad → its metadata as text). Where the overlay default set and the saved views are stored is defined in §G2 and §G9.

## References
- `docs/gui/principia_render_gui_spec.md` § "G2. Explore — the everyday view (`01_main.png`)"
- `docs/gui/principia_render_gui_spec.md` § "12.1 Structural overlays and tile debug shaders"
- `docs/gui/principia_render_gui_spec.md` § "G9. Import picture · saved views · record a sweep (`09_importrecord.png`)"

## Deliverables
- `crates/gui/src/explore/overlays_menu.rs` — the menu, counts, Alt+digit bindings.
- `crates/render/src/overlays/tiers.rs` — the overlay → tier table; Tier-3 tile debug shaders under `crates/render/wgsl/frag/debug/tile/`.
- `crates/engine/src/overlay_buffer.rs` — the per-visible-quad Tier-3 record, packed CPU-side from scheduler verdicts, uploaded only while a Tier-3 overlay is on.
- `crates/gui/src/explore/quad_drilldown.rs` — click a quad: depth, generation, refine decision, residency.
- Doc changes: `docs/gui/principia_render_gui_spec.md` §12.1 (the Tier-3 record's fields and size), §G2 and §G9 (the two stores).
- Calibration proposal (PR description): visible-quad counts over the deep-zoom scenarios and the resulting buffer size.

## Acceptance tests
- `cargo xtask screenshot 01_main` (open menu) and `cargo test -p gui overlay_alt_digits` — screenshot of the open menu against 01_main.png; each Alt+digit toggles its overlay; 'all off' clears the overlay set.
- Review checklist (gui reviewer) — a table of every Overlays-menu and Display-window overlay with its tier and the §12.1 question that placed it; leaf/internal is not offered.
- `cargo test -p engine tier3_buffer_budget` (≤ 16 KB on the calibrated typical-viewport fixture) — buffer size for the typical-viewport fixture ≤ 16 KB.
- Doc review of `docs/gui/principia_render_gui_spec.md` § "12.1 Structural overlays and tile debug shaders" — §12.1 gives the record's fields and size; the reviewer checks it holds the scheduler verdicts the Tier-3 overlays read; the physics reviewer approves the doc change before merge.
- `cargo xtask bench tier3-visible-quads` — the proposal shows visible-quad counts measured over the deep-zoom scenarios and the resulting buffer size with the defined per-quad record; a reviewer checks the proposal and the human confirms the value at the M8 gate.
- `cargo test -p gui quad_drilldown` — click a quad: depth, generation, refine decision and residency are listed.
- Doc review of `docs/gui/principia_render_gui_spec.md` § "G2. Explore — the everyday view (`01_main.png`)" and § "G9. Import picture · saved views · record a sweep (`09_importrecord.png`)" — §G2 and §G9 name each store; the reviewer checks neither is engine state the engine reads; the physics reviewer approves the doc change before merge.
- `cargo test -p render forbidden_overlay` — with Overlays › Chart › forbidden region on, the hatch's pixels equal the lane's not-a-system set together with the `decode_failed` samples exactly over a window reaching past `[0,1]²` on the invariant chart, and every other pixel is bit-identical to the toggle off; NaN / invalid pixels draws nothing in the outcome view and draws in the debug view; controls: an overlay that skips a `decode_failed` pixel the chart does not classify, one that hatches a `sim_failed` pixel, and a NaN toggle that draws over a presentation view, each fail.

## Notes
- Quad lines, boundaries, contours and pins are drawn here, by the overlay pass above the stain's image, and are never nodes of the stain graph; the diagnostics sit under the menu's Debug group. The stain editor has no overlay panel. The boundary lines are the Debug group's tile bounds, lines of the line engine; the shipped post-node shaders `fallback_tint` and `pending_hatch` move to the overlay pass.
- The debug view is not an overlay. It is the View menu's check entry "Debug view" (`RenderState.debug_view`), not an entry in the Stain group's or the Display window's overlay set, and this task adds no toggle for it; it is built by TASK-M2-34, TASK-M6-46 and TASK-M8-46.
- Calibration proposed here: the typical-viewport visible-quad count behind the Tier-3 buffer's ~16 KB budget. The human confirms the value at the M8 gate; an unconfirmed one blocks the gate.
- Definitions written here: the Tier-3 record in §12.1, and the stores of the overlay default set and the saved views in §G2 and §G9. Each doc change carries the porting rule's "Removed lines" note and the physics reviewer's approval.
- TASK-M6-27 builds Overlays ▾ on the mock engine, with the tile-bounds overlay on the mock's fake quads; this task depends on it and wires every overlay to its tier on the real engine, keeping every requirement it closes.
- Forbidden region stays, off by default, hatching exactly the not-a-system pixels and the `decode_failed` samples; NaN / invalid pixels draws only while a debug view is the figure, dimmed otherwise.
- The Chart group has no grid and the Stain group no t_end contours or class edges: these are Overlays ▾'s lines groups presets (TASK-M8-50).
