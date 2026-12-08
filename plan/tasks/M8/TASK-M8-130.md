# TASK-M8-130 — The figure draws the computed axes: the dual ruler, the edge marks, mixed names

- **Milestone:** M8
- **Depends on:** TASK-M2-98, TASK-M8-06, TASK-M8-50
- **Reviewers:** code, qa, gui, physics
- **Pitfalls:** none
- **Size:** gui; screenshots

## Goal
The figure's axes are TASK-M2-98's computed axes, drawn by the line system: it changes TASK-M8-06 (the figure's axis labels) and TASK-M8-50 (Overlays ▾'s lines groups, the axes and presets) rather than adding a parallel axis path. In a blend a dual ruler, one axis line with the starting chart's real ticks on one side and the target chart's on the other, each fading with its share; on a tilt or rotation within one chart, one number in window units; never a summed number, every true value on hover. The computed axis is the primary scale on every chart and frame, and the no-ticks rule mid-morph is withdrawn.

## References
- `docs/design/principia_lines.md` § "8b. Axes"
- `docs/design/principia_chart_composition.md` § "17.5 A frame: valid, reproducible, recorded"
- `docs/design/principia_chart_composition.md` § "17.11 Honesty"

## Deliverables
- In `crates/gui`: the line system's primary scale on each side reads TASK-M2-98's axis; the Ends only preset reads it.
- The marks: a taller tick at a seam and at a fold, constant numbers on a clamp run, a thicker axis line on a saturated stretch, each term's marks fainter by its coefficient, every length in base px.
- A `gauge` axis's paper scale on its own end's side, fading with its share.

## Acceptance tests
- `cargo test -p gui computed_axes_drawn` — the line system's primary scale on each side is the computed axis; a mixed name drawn as it gives it; a taller tick at a seam and at a fold, constant numbers on a clamp run, a thicker axis line on a saturated stretch, each term's marks fainter by its coefficient, every length in base px; the Ends only preset reads the computed axis; no domain words on any axis; in a blend the dual ruler, a `gauge` end's paper scale on its own side fading with its share. Screenshot tests, each with a control: the latent chart at home, at ×1000, at a 30° rotation, at a 40° tilt with a rotation; `InvariantLE` with its spin edges unfolded; a morph paused part-way; a long mixed name never overlaps the Home button's rect (control: the name drawn untruncated does). No measurement.

## Notes
- Its acceptance follows the re-plan's addendum (`plan/charts/m2-chart-addendum-extensions-axes.md`) § C item 6. The plan documents are under `plan/charts/`; the lines above carry what they say.
- It is visual work, which waits for M2's gate.
- Both edges are kept: the acceptance draws on TASK-M8-06's axis labels and Home button and on TASK-M8-50's line-system axes and Ends only preset. The plans name no milestone for it beyond "after M2's gate": it is entered in M8 (listed for veto).
- The axis labels and the figure's axes stay with TASK-M8-06 and TASK-M8-50, in line with the computed axes.
