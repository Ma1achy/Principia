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
- `cargo test -p render base_px_invariance` — a view with contours and their labels, a trace with icons and arrows, axes with ticks and a ref_px Print graph node, rendered at 1× and at 4× box-downsampled, agrees within REQ-RENDER-112's tolerance on every mark and places the identical set of labels; resizing the figure from 1024 to 1600 logical px leaves every on-screen mark length unchanged; a record without base_width renders as at 1024; a headless export keeps the state's base_width; at a display scale factor of 2 every on-screen mark is twice its base px in physical px (controls: a mark kept at its screen size in the 4× export, label placement run at the 4× size, a headless writer that rewrites base_width, and a mark drawn at 1 physical px per base px at scale factor 2, each fail).

## Notes
- R-583 (21 Oct 2026, gap sweep PR 2c), from `export_details.md` §3 (c); the human's "line, label and mark sizes scale with the export by one rule ("base px")". TASK-M7-42 keeps REQ-RENDER-088 (no `units` field) and TASK-M7-55 REQ-RENDER-111 (`ref_px` is base px), both amended; this task makes the one rule hold across them.
- **RQ-562 is ruled** by R-588 (24 Oct 2026), option (a): R-484's identity holds on the record written, `base_width` included; a headless writer keeps the state's. *Was:* "**RQ-562 is open** (the writer's `base_width` in the exported `RenderState` against R-484's identity): meanwhile its option (a), the identity on the record written; nothing waits."
- The physical size (mm and DPI) and the export block's `device_px` list are TASK-M8-80's.
- **Fix round 1 of PR #287 (gui review 5638052211, G5, applied per R-369):** on screen 1 base px is one logical px; the acceptance line follows REQ-RENDER-118's new verify. *Was (goal):* "rendered at `output_width / base_width`, at a scale of 1 on screen," *Was:* "`cargo test -p render base_px_invariance` — a view with contours and their labels, a trace with icons and arrows, axes with ticks and a ref_px Print graph node, rendered at 1× and at 4× box-downsampled, agrees within REQ-RENDER-112's tolerance on every mark and places the identical set of labels; resizing the figure from 1024 to 1600 logical px leaves every on-screen mark length unchanged; a record without base_width renders as at 1024; a headless export keeps the state's base_width and a GUI save writes the figure's (controls: a mark kept at its screen size in the 4× export, label placement run at the 4× size, and a writer that keeps a stale base_width on a GUI save, each fail)."
- **Fix round 3 of PR #287 (code review 5638122561, C3, applied per R-369):** this task depends on TASK-M7-44 (the tier table; it brings TASK-M7-32's export) and is kept to the destinations M7 builds, as TASK-M7-45's F1 of PR #265: the GUI's save and Export & share writers are TASK-M8-80's. *Was (goal):* ", Export & share's multiples of the view counting logical px,"; "`RenderState.base_width` is written by the writer when a view is saved or exported, a headless writer keeping the state's, a record without it reading 1024." *Was:* "`RenderState.base_width: u32` (its tier 2 entry in `tiers.rs`), written by the GUI's save and export writers and kept by a headless writer; 1024 for a record without it."; "`cargo test -p render base_px_invariance` — a view with contours and their labels, a trace with icons and arrows, axes with ticks and a ref_px Print graph node, rendered at 1× and at 4× box-downsampled, agrees within REQ-RENDER-112's tolerance on every mark and places the identical set of labels; resizing the figure from 1024 to 1600 logical px leaves every on-screen mark length unchanged; a record without base_width renders as at 1024; a headless export keeps the state's base_width and a GUI save writes the figure's; at a display scale factor of 2 every on-screen mark is twice its base px in physical px, and a 1× export of a view 800 logical px wide is 800 px wide (controls: a mark kept at its screen size in the 4× export, label placement run at the 4× size, a writer that keeps a stale base_width on a GUI save, and a mark drawn at 1 physical px per base px at scale factor 2, each fail)."; "- **Depends on:** TASK-M7-42, TASK-M7-55".
- *19 Nov 2026 (R-1034, applied by TASK-M0-76; logged in `plan/DECISIONS-LOG.md`):* qa's independent tests are asked only of physics-critical tasks, those naming physics among their reviewers, and this task's list names no physics, so qa no longer reviews it. *Was (Reviewers):* "code, qa, gui".
