# TASK-M8-130 — The figure draws the computed axes: the dual ruler, the edge marks, mixed names

- **Milestone:** M8
- **Depends on:** TASK-M2-98, TASK-M8-06, TASK-M8-50
- **Reviewers:** code, qa, gui, physics
- **Pitfalls:** none
- **Size:** gui; screenshots

## Goal
The figure's axes are TASK-M2-98's computed axes, drawn by the line system: it changes TASK-M8-06 (the figure's axis labels) and TASK-M8-50 (Lines ▾, the axes and presets) rather than adding a parallel axis path. In a blend a dual ruler, one axis line with the starting chart's real ticks on one side and the target chart's on the other, each fading with its share; on a tilt or rotation within one chart, one number in window units; never a summed number, every true value on hover. The computed axis is the primary scale on every chart and frame, and the no-ticks rule mid-morph is withdrawn.

## References
- `docs/design/principia_lines.md` § "8b. Axes"
- `docs/design/principia_chart_composition.md` § "17.5 A frame: valid, reproducible, recorded"
- `docs/design/principia_chart_composition.md` § "17.11 Honesty"

## Deliverables
- In `crates/gui`: the line system's primary scale on each side reads TASK-M2-98's axis; the Ends only preset reads it.
- The marks: a taller tick at a seam and at a fold, constant numbers on a clamp run, a thicker axis line on a saturated stretch, each term's marks fainter by its coefficient, every length in base px.
- A `gauge` axis's paper scale on its own end's side, fading with its share (the addition's § B, B4).

## Acceptance tests
- `cargo test -p gui computed_axes_drawn` — the line system's primary scale on each side is the computed axis; a mixed name drawn as it gives it; a taller tick at a seam and at a fold, constant numbers on a clamp run, a thicker axis line on a saturated stretch, each term's marks fainter by its coefficient, every length in base px; the Ends only preset reads the computed axis; no domain words on any axis; in a blend the dual ruler, a `gauge` end's paper scale on its own side fading with its share. Screenshot tests, each with a control: the latent chart at home, at ×1000, at a 30° rotation, at a 40° tilt with a rotation; `InvariantLE` with its spin edges unfolded; a morph paused part-way; a long mixed name never overlaps the Home button's rect (R-466; control: the name drawn untruncated does). No measurement.

## Notes
- Entered 11 Nov 2026 as N17 of the re-plan's addendum (`plan/charts/m2-chart-addendum-extensions-axes.md`) (applied per R-369: task scoping); its acceptance is the addendum's § C item 6; the addition's § B, B4 and B5. The plan documents are under `plan/charts/`; the lines above carry what they say.
- **Entered, not released.** R-923 (integrator work before charts, for now) holds the chart tasks TASK-M2-57 to TASK-M2-85, TASK-M2-82 excepted, and allows no new chart task meanwhile. Entering this task in `plan/tasks.yaml` does not lift the hold: it is a chart task, entered held, and it is not dispatched until the owner lifts R-923's hold, and it is visual work, which waits for M2's gate as well.
- *13 Nov 2026 (R-987, the owner's message of 12 Nov 2026):* R-923 is lifted when the pull request porting the owner's answers to RQ-797 to RQ-806 merges; from then this task is dispatched as its dependencies allow, integrator (M3) tasks keeping priority for agent slots, unless it is tied to a question the owner hasn't answered, when it waits for that ruling.
- *14 Nov 2026 (R-1015, the owner's direction of that day):* R-987's "integrator (M3) tasks keep priority over chart tasks for agent slots" no longer applies: M2 and M3 tasks share agent slots equally, the tasks that unblock the most others first within each milestone; the rest of the line above stands.
- Both † edges are kept (applied per R-369: task scoping): the acceptance draws on TASK-M8-06's axis labels and Home button and on TASK-M8-50's line-system axes and Ends only preset. The plans name no milestone for it beyond "after M2's gate": it is entered in M8 (applied per R-369: task scoping, listed for veto).
- REQ-GUI-084 (axis labels) and REQ-GUI-246 (the figure's axes) are brought into line with R-940 and R-942 and stay with TASK-M8-06 and TASK-M8-50.
