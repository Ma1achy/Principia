# TASK-M8-47 — A Chart-builder chart that fails validity inside [0,1]²: its drawing, and its console warning only for warped axes

- **Milestone:** M8
- **Depends on:** TASK-M8-18, TASK-M8-46
- **Reviewers:** code, qa, gui, physics
- **Pitfalls:** none
- **Size:** ~120 lines, the test included

## Goal
A Chart-builder chart whose physical-quantity axis's range leaves the slice's reach inside `[0,1]²` is drawn as every chart is (the canvas background in a presentation view, the hatch in the debug view), and its console warning (logged only when every physical-quantity axis of the chart is warped; a chart with any such axis linear logs none), or the builder's feasibility guarantee that removes the case, is built.

## References
- `docs/gui/principia_render_gui_spec.md` § "G7. Chart builder (`03_chartbuilder.png`)"
- `docs/gui/principia_render_gui_spec.md` § "G12. Console (`12_console.png`)"
- `docs/contracts/principia_chart_decoder_contract.md` § "Past the unit square — each axis's extension type"

## Deliverables
- The console warning for a warped chart, or the builder's feasibility guarantee that removes the case, in the Chart builder's Apply path or the console warning.
- Test `builder_chart_in_square`.

## Acceptance tests
- `cargo test -p gui builder_chart_in_square` — a builder chart whose energy and virial-ratio axes are warped draws no in-square non-system pixel and, with one forced by the test hook, warns once naming the chart and pixel; the same chart with its energy axis linear, its range reaching below the slice's potential, draws those pixels background (presentation) and hatched (debug view) and logs no warning; a mass-ratio axis warped through the mass link has positive masses summing to 1 at every pixel; controls: a linear-axis chart that warns, and a warped chart's forced failure left unwarned, each fail.

## Notes
- A leaf task: nothing depends on it.
- Every physical-quantity axis is warped by default, linear an option; the warning is logged only when the chart's physical-quantity axes are all warped.
- Built: a warped physical-quantity axis keeps its typed range to where its quantity exists (the registered `(z_μ1, α)`
  chart's feasibility), so the square has no failing pixel; the linear option keeps the typed range and its infeasible
  pixels by design. The Domain preview counts the failing cells of `[0,1]²`, and the app logs the decoder-bug warning
  once per chart when every physical-quantity axis is warped and a cell fails; a test hook forces one.
- Not built (needs the real-engine debug view): the canvas's background and hatch for a builder chart, since a builder
  chart with a physical axis cannot be applied yet, and a builder chart's warning from the engine's own classification of
  the view. The Domain preview's hatch is the only drawing of the linear chart's infeasible pixels.

