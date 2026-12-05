# TASK-M8-52 — On the real engine: the Decoder window's Apply re-integrating, the Chart builder's read-only links, and the warp previews

- **Milestone:** M8
- **Depends on:** TASK-M6-50, TASK-M8-18, TASK-M8-89, TASK-M8-03, TASK-M4-21
- **Reviewers:** code, qa, gui, physics
- **Pitfalls:** none
- **Size:** ~400 lines, the tests included

## Goal
On the real engine: the Decoder window's Apply sends the staged `Links` as one re-integrating, undoable edit, its previews following the live view; the Chart builder shows the active links read-only beside the Domain preview with a link to the Decoder window, and each warped axis has the same preview widget, an energy axis's curve drawn at the centre.

## References
- `docs/gui/principia_render_gui_spec.md` § "G7a. Decoder (no artboard; R-478 to R-482)"
- `docs/gui/principia_render_gui_spec.md` § "G7. Chart builder (`03_chartbuilder.png`)"

## Deliverables
- The Decoder window wired to the engine.
- The Chart builder's links and warp previews.
- Tests `chartbuilder_links_readonly`, `chartbuilder_warp_preview`, `decoder_real_engine`.

## Acceptance tests
- `cargo test -p gui chartbuilder_links_readonly` — the Chart builder shows the active links read-only beside its Domain preview, with a link that opens the Decoder window, and offers no control that edits them.
- `cargo test -p gui chartbuilder_warp_preview` — each warped axis has the same preview widget (chart coordinate t ∈ [0, 1] against the quantity, with its density and, off its default, the default's ghost); an energy-type axis's curve is drawn at the slice centre's U, I and masses and labelled "at the centre".
- `cargo test -p gui decoder_real_engine` — on the real engine, the Decoder window's Apply sends the staged `Links` as one `SetField` that re-integrates every pixel as one undo entry, and its previews read the live view's range and centre.

## Notes
- Physics reviews the energy axes' warp preview against the per-pixel warp; this task does not merge on the code reviewer's word alone.
- This task runs on the real engine, so where it depended on a task that moves to the mock it depends on that task's real-engine side: TASK-M8-06 by TASK-M8-89.
