# TASK-M7-65 — R-130's eight styles as the Print graph's Poster family: their definitions in the design doc, any node they need, and their goldens

- **Milestone:** M7
- **Depends on:** TASK-M7-58, TASK-M7-59
- **Reviewers:** code, gui, perf
- **Pitfalls:** none
- **Size:** ~700 lines, the tests and the definitions included

## Goal
Watercolour & pencil and the seven print presets (Default, Drops, Newspaper, Vintage, Poster78, Riso, Duotone) as Print graph presets beside the lab's 103, 111 in all, in a twelfth family labelled "Poster", R-130's Default always "Poster › Default". Each is first defined in the design doc, a graph of registry nodes whose look is R-130's, transcribed from R-130's sources as render_gui_spec's *Was* note cites them; a look the lab's nodes cannot make (the halftone's per-plate misregistration and cell ceiling) is a node added to the registry with its licence. Their fidelity reference is that definition, not a lab image.

## References
- `docs/design/principia_print_graph.md` § "7.1 The Print panel (replaces Display › Style)"
- `docs/design/principia_print_graph.md` § "10. Porting from the lab"
- `docs/gui/principia_render_gui_spec.md` § "Display — the last stages"

## Deliverables
- `docs/design/principia_print_graph.md` — a subsection defining the eight, with a "Removed lines" note.
- `crates/render/print_presets/poster/` — the eight preset files; any added node in `crates/render/src/print/nodes/` with its licence.
- Golden suite `print-poster`, its baselines in `fixtures/golden/print-poster/`.

## Acceptance tests
- `cargo xtask golden print-poster` — REQ-COL-044's verify (against the baselines in `fixtures/golden/print-poster/` (R-146, R-110; the M8 browser suite checks the same baselines) (each definition's reference render, pinned there), the eight presets are registered in the family "Poster" and each renders within REQ-COL-142's tolerance of its definition's reference render; controls: a Poster preset whose graph drops its halftone's per-plate slip fails its golden, and a preset labelled bare "Default" fails the label check).
- Definition: the design doc holds the eight definitions, each a `principia.print/1` graph with its settings, and each added node's registry entry and licence; `workbench/` is not cited as normative; the gui reviewer checks each look against R-130's description.

## Notes
- `workbench/` is never cited as normative: the definition in the design doc is.
- The definition is reviewed by the gui reviewer, not the physics reviewer: R-485 (the human's point 5) names physics review for the field inputs only (applied per R-369).
- Reviewers (R-485, the human's point 5): the gui and perf reviewers for the Print graph, with code and qa as always; the physics reviewer for the field inputs only.
- **Fix round 8 of PR #281 (qa review 5608745757, finding 1, applied per R-369):** the acceptance lines follow REQ-COL-044's new verify; a golden-image verify runs under `cargo xtask golden <suite>` with its baselines in `fixtures/golden/print/`. *Was:* "Test `print_port_poster`."; "`cargo test -p render print_port_poster` — REQ-COL-044's verify (the eight presets are registered in the family "Poster" and each renders within REQ-COL-142's tolerance of its definition's reference render; controls: a Poster preset whose graph drops its halftone's per-plate slip fails its golden, and a preset labelled bare "Default" fails the label check).".
- **Fix round 9 of PR #281 (qa re-check 5624154623, A, applied per R-369):** the acceptance lines follow REQ-COL-044's new verify; each golden suite's baselines are named in its own directory, `fixtures/golden/<suite>/`, where the runner reads them; round 8's `fixtures/golden/print/` is superseded. *Was:* "Golden suite `print-poster`."; "`cargo xtask golden print-poster` — REQ-COL-044's verify (against the baselines in `fixtures/golden/print/` (R-146, R-110; the M8 browser suite checks the same baselines) (each definition's reference render, pinned there), the eight presets are registered in the family "Poster" and each renders within REQ-COL-142's tolerance of its definition's reference render; controls: a Poster preset whose graph drops its halftone's per-plate slip fails its golden, and a preset labelled bare "Default" fails the label check).".
- *19 Nov 2026 (R-1034, applied by TASK-M0-76; logged in `plan/DECISIONS-LOG.md`):* qa's independent tests are asked only of physics-critical tasks, those naming physics among their reviewers, and this task's list names no physics, so qa no longer reviews it. The R-485 note above, "with code and qa as always", restated the every-task rule R-1034 replaced; R-485 names QA only for the benchmark. *Was (Reviewers):* "code, qa, gui, perf".
