# TASK-M7-69 — `device_px` and the screen-anchored sheet in a second pass at screen resolution, at every render_scale and at export

- **Milestone:** M7
- **Depends on:** TASK-M7-55, TASK-M7-60
- **Reviewers:** code, gui, perf
- **Pitfalls:** none
- **Size:** ~250 lines, the tests included

## Goal
A Print graph's `device_px` nodes and the screen-anchored sheet run in a second print pass at screen resolution, after the display scale, so a scanline is exactly one screen pixel at every render_scale, the anchoring coordinate is the pixel's screen position, and at export a display pixel is an export pixel; the rest of the graph runs before the display scale at render resolution. This task defines the split into the two passes in print_graph §6.2 and builds it: the CRT, LCD and LED matrix nodes and a sheet-only graph keep their pitch and anchoring at render_scale 0.5, 1 and 2, and at export, and a graph with neither stays bitwise, with no screen pass dispatched and no target allocated; the pass's frame cost is recorded on the Mac, and TASK-M7-33 counts k_d after it.

## References
- `docs/design/principia_print_graph.md` § "6.2 Units: a medium must look the same at every export size"
- `docs/design/principia_print_graph.md` § "6.3 Anchoring and stability under motion and playback"
- `docs/contracts/principia_render_contract.md` § "Part 4 — Semantic rules"
- `docs/design/principia_quality_device_note.md` § "5. Timescale cascade (each layer absorbs what's too fast for the one above)"
- `docs/gui/principia_render_gui_spec.md` § "12.1 Structural overlays and tile debug shaders"
- `docs/design/principia_benchmark.md` § "3. The suite"
- `docs/design/principia_dd_telemetry_and_tiers.md` § "1.1 The fixed suite — comparability across devices"

## Deliverables
- `crates/render/src/print/units.rs` and the display stage — the screen pass after the display scale, running the `device_px` nodes and the sheet at screen resolution.
- Doc change: print_graph §6.2 — how a graph splits into the two passes.
- Test `print_device_px_scale`.
- `xtask` bench `print-screen-pass` — the screen pass's frame cost, a record.

## Acceptance tests
- `cargo test -p render print_device_px_scale` — the CRT, LCD and LED matrix nodes and a sheet-only graph rendered at render_scale 0.5, 1 and 2, displayed, agree in pitch, one scanline per screen pixel, and in anchoring at each pixel's screen position; at export a display pixel is an export pixel; Plain renders bitwise as before, its counted passes and allocated targets equal to the no-Print baseline's, the screen pass neither dispatched nor allocated; controls: a node counting `device_px` in render pixels, run before the display scale, fails the pitch arm at render_scale 0.5, a sheet anchored in render pixels fails the anchoring arm, and a pass-through copy at display resolution under Plain, bitwise equal, fails the count arm.
- `cargo xtask bench print-screen-pass` — Verify: the fixed suite's scenarios (principia_benchmark.md §3) on a 3840 × 2160 display at render_scale 0.5 and 1, each under a CRT graph, a sheet-only graph and Plain; frame time p50/p95/p99/max and the screen pass's own GPU time per frame recorded against Plain's (a record, no new threshold); fails if the screen pass was not dispatched under the CRT and sheet-only graphs, or was under Plain; run on the human's Mac, its own process, its `prin profile` output in the PR, and the PR waits for that run.
- Review checklist (the reviewers) — print_graph §6.2 states the split into the two passes, a node between two `device_px` nodes and where the sheet runs, and that with neither the screen pass is the identity, not dispatched and allocating no target.

## Notes
- Definition written here (the reviewers approve before merge): how a Print graph splits into the render-resolution pass and the screen pass, and where a `device_px` node or the sheet sits among other nodes.
- The screen pass's "identity" is no pass and no target, asserted by count; its frame cost is a Mac record; TASK-M7-33 counts k_d after this task, so its count includes the screen pass's targets (TASK-M7-33 depends on it).
- The gui and perf reviewers review the Print graph; the physics reviewer reviews the field inputs only.
