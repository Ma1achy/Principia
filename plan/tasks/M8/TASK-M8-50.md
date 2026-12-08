# TASK-M8-50 — Overlays ▾'s lines groups, its editors, the axes and presets, Grid, t_end and class edges out of Overlays, and lines in the exported view state (§8b, §9)

- **Milestone:** M8
- **Depends on:** TASK-M7-42, TASK-M7-43, TASK-M8-87, TASK-M8-08, TASK-M8-94, TASK-M8-03, TASK-M2-98
- **Reviewers:** code, qa, gui
- **Pitfalls:** none
- **Size:** ~900 lines, the tests included

## Goal
the lines groups in Overlays ▾ (its all-lines row carries the count); the contour-set editor and the style library; the figure's axes as lines (Screen the default, Print, Ends only); the Grid and t_end presets, which leave Overlays ▾ and the Display window on the mock and the real engine; `RenderState` gains `Lines`, its `Overlays` losing `grid` and `t_end_contours`; lines saved with the view, undoable, never re-integrating.

## References
- `docs/design/principia_lines.md` § "2. Where it sits"
- `docs/design/principia_lines.md` § "3. The data model"
- `docs/design/principia_lines.md` § "8b. Axes"
- `docs/design/principia_lines.md` § "9. Persistence, undo, provenance"
- `docs/gui/principia_render_gui_spec.md` § "G2. Explore — the everyday view (`01_main.png`)"
- `docs/gui/principia_render_gui_spec.md` § "Export & share"
- `docs/contracts/principia_gui_state_contract.md` § "2. The editable state is the entire coupling surface"

## Deliverables
- `crates/gui/src/explore/` (Overlays ▾'s lines groups, its editors), `axis_labels.rs` (the axes), `overlays_menu.rs` and `crates/gui/src/windows/display.rs` (the toggles removed), `crates/engine/src/contract/render_state.rs` (`Lines`; `Overlays` without `grid`, `t_end_contours`), `store.rs` and its canonical tests.
- Tests `line_axes`, `lines_menu`, `lines_provenance`; capture cases `mock_lines_dimmed` (the mock's top bar with Overlays ▾'s lines groups dimmed, and its Overlays and Display window without the three toggles) and `lines_menu` (real engine: the menu, its count, `Alt+L`, the presets drawing).

## Acceptance tests
- `cargo test -p gui line_axes` and `cargo xtask screenshot 01_main` — the figure's axes are lines and labels of the line system (§8b): sides off, the primary computed axis (in a blend the dual ruler, with its seam, fold, clamp and saturate marks), or a secondary monotonic quantity; the presets Screen (the default), Print and Ends only; hidden with the chrome under F3 and present mode, kept in exports as an option.
- `cargo test -p gui lines_menu`, `cargo xtask screenshot 01_main` (`mock_lines_dimmed`) and the real-engine capture `lines_menu` — Overlays ▾ holds the lines groups, and its all-lines row carries the count and shows or hides all lines; the menu opens the contour-set editor and the style library as windows and holds the Grid, t_end and Class edges presets.
- `cargo test -p gui lines_provenance` — lines are part of the exported view state: a print re-opened reproduces its contour sets and styles; every Lines edit is one undoable `SetField` that leaves the sim key unchanged and re-integrates nothing (§12 provenance, no re-integration).

## Notes
- **qa's files.** These must change in this task's qa commit and only there, each `M` line listed with its reason: `crates/engine/src/contract/tests/canonical.rs` (`RENDER_TEXT` in `canonical_spec_vectors`), `crates/prin/tests/qa_TASK-M0-18.rs` (`expected_config_text` :165-171) and `crates/gui/tests/qa_TASK-M6-27.rs` (:951-952, :1016-1021, :1058-1062); and `xtask/tests/qa_TASK-M6-24.rs`'s `check_01_main` gains `mock_lines_dimmed` (named for what it shows). The implementer's own files follow.
- **The mock gains no line system**: it drops the three toggles and shows the lines entries of Overlays ▾ dimmed, with a tooltip.
- **Class edges:** the preset Class edges, contours of the stain's categorical field; `Overlays` loses `class_edges` too, so the canonical text holds eleven toggles. The qa files above change in the same lines for it, `qa_TASK-M6-27.rs`'s Stain group (:952) going; the code reviewer confirms no other assertion is weakened.
- **Keyboard and captures:** there is no Alt+L, and the lines entries sit in Overlays ▾'s scope; the editors are windows. The Overlays ▾'s lines groups test takes the mock capture `mock_lines_dimmed` and a real-engine capture `lines_menu`; `check_01_main` gains `mock_lines_dimmed`.
- Overlays ▾'s lines groups lists no trace: the traces' controls are Overlays ▾ › Trace's, the Trajectory panel's and `Trace…`'s (TASK-M8-61, TASK-M8-62). Overlays ▾'s lines groups stays for the rest of the line system: contours, axes, grids, the presets and class edges.
- The line system is tier 2 of the embedding.
- This task runs on the real engine, so where it depended on a task that moves to the mock it depends on that task's real-engine side: TASK-M8-05 by TASK-M8-87; TASK-M8-23 by TASK-M8-94.
- The primary scale is TASK-M2-98's computed axis, with its seam, fold, clamp and saturate marks; secondary scales, presets and styles are kept. The Grid preset on a blend draws both ends' grids, reading TASK-M2-98's dual ruler, so one source gives the ruler's ticks and the grid's (`plan/charts/m2-chart-replan-addition.md` § A.2). It depends on TASK-M2-98 (computed axes, the maths); TASK-M8-130 then draws the computed axes on the figure.
