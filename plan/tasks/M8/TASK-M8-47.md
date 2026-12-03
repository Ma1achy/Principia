# TASK-M8-47 — A Chart-builder chart that fails validity inside [0,1]²: its drawing, and its console warning only for warped axes

- **Milestone:** M8
- **Depends on:** TASK-M8-18, TASK-M8-46
- **Reviewers:** code, qa, gui, physics
- **Pitfalls:** none
- **Size:** ~120 lines, the test included

## Goal
A Chart-builder chart whose physical-quantity axis's range leaves the slice's reach inside `[0,1]²` is drawn as every chart is (the canvas background in a presentation view, the hatch in the debug view), and its console warning, or the builder's feasibility guarantee that removes the case, is built as RQ-372 rules.

## References
- `docs/gui/principia_render_gui_spec.md` § "G7. Chart builder (`03_chartbuilder.png`)"
- `docs/gui/principia_render_gui_spec.md` § "G12. Console (`12_console.png`)"
- `docs/contracts/principia_chart_decoder_contract.md` § "Past the unit square — each axis's extension type"

## Deliverables
- What RQ-372's ruling asks for, in the Chart builder's Apply path or the console warning.
- Test `builder_chart_in_square`.

## Acceptance tests
- `cargo test -p gui builder_chart_in_square` — as REQ-GUI-228's verify.

## Notes
- **Waits for RQ-372** (`rq: RQ-372` on REQ-GUI-228). A leaf task: nothing depends on it.
- **R-471 H5 (20 Oct 2026):** RQ-372 is answered for energy-type axes and stays open, narrowed to the virial ratio and the mass ratio; this task waits for those alone.
- **R-506 (20 Oct 2026) rules RQ-372:** every physical-quantity axis is warped by default, linear an option; the warning is logged only when the chart's physical-quantity axes are all warped (W1). This task no longer waits; REQ-GUI-228 is restated. The two notes above are kept as history.
