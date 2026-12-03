# TASK-M7-70 — Base px: every mark length of the line system and the Print graph in one unit, scaled by `output_width / base_width`, labels placed at base size, `RenderState.base_width`

- **Milestone:** M7
- **Depends on:** TASK-M7-42, TASK-M7-55, TASK-M7-44
- **Reviewers:** code, gui
- **Pitfalls:** none
- **Size:** ~350 lines, the tests included

## Goal
Every mark length the line system and the Print graph draw is in base px (strokes, dashes, outlines, labels and their offsets, halos and spacing, icons, arrows, ticks, smart ink's radius, every `ref_px` parameter), rendered at `output_width / base_width`, on screen at one logical px per base px (a display scale factor `s` gives `s` physical px), with label placement run at base size and then scaled, so a 4× export is the screen's figure at four times the pixels and places the same labels. `RenderState.base_width` is kept by a headless writer, a record without it reading 1024; the GUI's save and Export & share writers, M8's, are TASK-M8-80's. `PrintPt` and `LineStyle`'s `units` are gone.

## References
- `docs/design/principia_export_details.md` § "3.3 One size rule: base px"
- `docs/design/principia_lines.md` § "3. The data model"
- `docs/design/principia_lines.md` § "5. Drawing a line"
- `docs/design/principia_lines.md` § "7. Labels"
- `docs/design/principia_print_graph.md` § "6.2 Units: a medium must look the same at every export size"
- `docs/contracts/principia_gui_state_contract.md` § "2. The editable state is the entire coupling surface"

## Deliverables
- `crates/render/src/lines/` and the Print graph's unit scaling: one `base_px → output px` factor, `output_width / base_width`, read by every mark length; label placement at base size, then scaled.
- `RenderState.base_width: u32` (its tier 2 entry in `tiers.rs`, TASK-M7-44's table), kept by a headless writer; 1024 for a record without it.
- Test `base_px_invariance`.

## Acceptance tests
- `cargo test -p render base_px_invariance` — a view with contours and their labels, a trace with icons and arrows, axes with ticks and a ref_px Print graph node, rendered at 1× and at 4× box-downsampled, agrees within the Print graph's scale-agreement tolerance (§6.2) on every mark and places the identical set of labels; resizing the figure from 1024 to 1600 logical px leaves every on-screen mark length unchanged; a record without base_width renders as at 1024; a headless export keeps the state's base_width; at a display scale factor of 2 every on-screen mark is twice its base px in physical px (controls: a mark kept at its screen size in the 4× export, label placement run at the 4× size, a headless writer that rewrites base_width, and a mark drawn at 1 physical px per base px at scale factor 2, each fail).

## Notes
- Line, label and mark sizes scale with the export by one rule ("base px"), from `export_details.md` §3.3. TASK-M7-42 keeps `LineStyle` free of a `units` field and TASK-M7-55 makes `ref_px` base px; this task makes the one rule hold across them.
- The physical size (mm and DPI) and the export block's `device_px` list are TASK-M8-80's.
