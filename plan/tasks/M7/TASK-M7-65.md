# TASK-M7-65 — The poster's eight styles as the Print graph's Poster family: their definitions in the design doc, any node they need, and their goldens

- **Milestone:** M7
- **Depends on:** TASK-M7-58, TASK-M7-59
- **Reviewers:** code, gui, perf
- **Pitfalls:** none
- **Size:** ~700 lines, the tests and the definitions included

## Goal
Watercolour & pencil and the seven print presets (Default, Drops, Newspaper, Vintage, Poster78, Riso, Duotone) as Print graph presets beside the lab's 103, 111 in all, in a twelfth family labelled "Poster", the poster's Default always "Poster › Default". Each is first defined in the design doc, a graph of registry nodes whose look is the poster's, transcribed from the poster's sources (`workbench/principia_poster_both_sides.html` and its press module); a look the lab's nodes cannot make (the halftone's per-plate misregistration and cell ceiling) is a node added to the registry with its licence. Their fidelity reference is that definition, not a lab image.

## References
- `docs/design/principia_print_graph.md` § "7.1 The Print panel (replaces Display › Style)"
- `docs/design/principia_print_graph.md` § "10. Porting from the lab"
- `docs/gui/principia_render_gui_spec.md` § "Display — the last stages"

## Deliverables
- `docs/design/principia_print_graph.md` — a subsection defining the eight, with a "Removed lines" note.
- `crates/render/print_presets/poster/` — the eight preset files; any added node in `crates/render/src/print/nodes/` with its licence.
- Golden suite `print-poster`, its baselines in `fixtures/golden/print-poster/`.

## Acceptance tests
- `cargo xtask golden print-poster` — against the baselines in `fixtures/golden/print-poster/` (each definition's reference render, pinned there; the M8 browser suite checks the same baselines), the eight presets are registered in the family "Poster" and each renders within the fidelity tolerance of its definition's reference render; controls: a Poster preset whose graph drops its halftone's per-plate slip fails its golden, and a preset labelled bare "Default" fails the label check.
- Definition: the design doc holds the eight definitions, each a `principia.print/1` graph with its settings, and each added node's registry entry and licence; `workbench/` is not cited as normative; the gui reviewer checks each look against the poster's description.

## Notes
- `workbench/` is never cited as normative: the definition in the design doc is.
- The definition is reviewed by the gui reviewer, not the physics reviewer: physics review is for the field inputs only.
