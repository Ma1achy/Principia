# TASK-M7-26 — The print stage: the Print graph's executor in style's place, Plain the bitwise identity, measurement blind to it, debug views bypassing it, goldens under Plain

- **Milestone:** M7
- **Depends on:** TASK-M7-25, TASK-M7-21, TASK-M7-54
- **Reviewers:** code, gui, perf
- **Pitfalls:** none
- **Size:** ~700 lines, the tests included

## Goal
The graph executor, in the display chain: SimState → stain → [the line sets drawn through] → Print graph → display scale → gamut clamp → [the line sets drawn over] → colour-vision simulation → screen. Plain, the default, is the bitwise identity (§11 test 1); a Print graph edit is render-only, touching no sim key, quad cache or quad request. Measurement never reads the print (the engine's half of §11 test 2); debug views bypass it; every stain golden and scientific check sets Plain explicitly. The task writes the definition of how a graph edited past the slot template marks its sheet nodes, which TASK-M7-64's not-a-system rule uses.

## References
- `docs/design/principia_print_graph.md` § "2. Where it sits"
- `docs/design/principia_print_graph.md` § "3. What never changes because of it"
- `docs/design/principia_print_graph.md` § "5. The slot chain: palette and medium compose"
- `docs/design/principia_print_graph.md` § "11. Tests (each with an arm that can fail)"
- `docs/contracts/principia_render_contract.md` § "Part 4 — Semantic rules"
- `docs/design/principia_colour_composition.md` § "4.3 Display stage (terminal, outside the pipeline)"
- `docs/design/principia_colour_composition.md` § "7. Preset table & golden-image obligation"
- `docs/gui/principia_render_gui_spec.md` § "Display — the last stages"

## Deliverables
- `crates/render/src/print/exec.rs` — runs a graph's generated passes on the stain's output at render resolution, scheduling sub-graphs and typed intermediates; Plain short-circuits to the identity.
- `crates/render/src/display/chain.rs` — the print stage, and the debug-view bypass.
- `xtask golden` and the validation harness setting Plain explicitly.
- `docs/design/principia_print_graph.md` §3 — the sheet-node definition, with the gui reviewer's approval.
- Tests `print_stage`, `print_measurement_blind`, `print_debug_bypass`, `goldens_force_plain`, `print_figure_only`.

## Acceptance tests
- `cargo test -p render print_stage` — under Plain the stage's output bytes equal its input bytes on every frame of the stain golden suite (§11 test 1); the pass order is asserted stain → print → display scale → gamut clamp → CVD; changing the graph leaves the sim key, the quad cache and the quad requests unchanged; controls: any non-Plain preset fixture differs from its input, and a Plain that resamples its input fails the identity.
- `cargo test -p render print_measurement_blind` — with a heavy preset fixture active, the colour readout's buffer, the area statistics' input and a stain golden read bitwise what they read under Plain; mutation arm: a readout wired after the print stage fails.
- `cargo test -p render print_debug_bypass` — with a non-Plain graph set, View › Debug view and a stain whose colour occupant is `debug/` render bitwise as under Plain; control: a presentation stain under the same graph differs from Plain.
- Definition: §3 says, for a graph built in the editor, how a node is known to be sheet or mark (for example a registry flag or the slot the node descends from), and what a node fed by both is; the gui reviewer checks that the slot template's own split (Ground, Age, Viewing the sheet) falls out of it unchanged.
- `cargo test -p render goldens_force_plain` — the golden-image and validation harnesses set Plain explicitly; control: a harness run with a user RenderState holding a non-Plain graph still renders Plain, and one that inherits it fails a stain golden.
- `cargo test -p gui print_figure_only` — figure-only arm: under a non-Plain graph the chrome's and the legend's pixels equal Plain's and only the figure's differ; control: a print stage applied to the whole swap chain changes the chrome and fails.

## Notes
- The print stage's frame-record keys (`stage_ms.post`, `post_level`) are TASK-M8-72's.
