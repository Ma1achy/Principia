# TASK-M8-23 — Display window: the last stages (04_windows.png)

- **Milestone:** M8
- **Depends on:** TASK-M8-05, TASK-C7-02, TASK-M6-28, TASK-M7-20
- **Reviewers:** code, gui
- **Pitfalls:** none
- **Size:** ~250 lines

## Goal
The Display window holds the fixed last stages (the Print graph in style's place; display scale, gamut clamp, colour-vision simulation) and the overlay cursor crosshair (the grid, t_end contours and class edges are Overlays ▾'s lines groups presets, TASK-M8-50). There is no global display bar on Explore or Stain: these controls are reachable only from the Display window and the Overlays menu.

## References
- `docs/gui/design/GUI_DESIGN_NOTES.md` § "04 Windows"
- `docs/gui/principia_render_gui_spec.md` § "Display — the last stages"
- `docs/gui/principia_render_gui_spec.md` § "G2. Explore — the everyday view (`01_main.png`)"
- `docs/gui/principia_render_gui_spec.md` § "1. Layout — four surfaces"
- `docs/gui/principia_render_gui_spec.md` § "15. Settled decisions (record)"

## Deliverables
- `crates/gui/src/windows/display.rs` — edits the RenderState display-chain fields and overlay set.
- Screenshot cases `04_windows/display`, `01_main/no_display_bar`, `02_stain/no_display_bar`.

## Acceptance tests
- `cargo xtask screenshot 04_windows` (Display window) — screenshot against 04_windows.png's Display window.
- `cargo xtask screenshot 01_main` and `cargo xtask screenshot 02_stain` (no display bar) — screenshots of Explore (01_main.png) and Stain (02_stain.png): no display bar; the Print graph / scale / gamut / CVD are reachable only from the Display window.
- `cargo run -p gui --features mock`, `cargo test -p engine conformance` and `cargo test -p gui conformance` — the app launches on the mock and the conformance suite passes on both engines, every contract field this task adds among its cases (closed by TASK-M6-24, re-run here).

## Notes
- TASK-M6-28 builds the Display window's frame on the mock engine; this task depends on it.
- The requirement reads "The Display window must offer the overlay cursor crosshair; the grid, the t_end contours and the class edges are Overlays ▾'s lines groups presets", so the Display window's one overlay is the cursor crosshair.
- The Print panel itself is TASK-M8-68's; the Display window's last stages read Print graph in style's place, then display scale, gamut clamp and colour-vision simulation.
- This task is built on the mock engine, on spare agent slots, never holding up the physics chain, and merges once its reviews pass and CI is green without waiting for the gates of M3 to M6. A control that needs a contract field adds it as the corpus names it, with the conformance suite re-run on both engines. TASK-M8-94 wires it to the real engine, re-running every acceptance line here on the real engine with the conformance suite on both. The PR description has a "What to try" section: the clicks and keys that show what changed, on `cargo run -p gui --features mock`.
- This task builds on the track's Display window frame (TASK-M6-28) on the mock; TASK-M8-08 moves to TASK-M8-94.
- TASK-M7-20 (merged) is named in Depends on so the requirements it closes stay reachable.
