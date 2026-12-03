# TASK-M2-91 — Time as the last coordinate: the map's time coordinate, the playhead the window's centre, a target time to an integer index (R-926 item 2)

- **Milestone:** M2
- **Depends on:** TASK-M2-82, TASK-M2-61
- **Reviewers:** code, qa, physics
- **Pitfalls:** none
- **Size:** kernel and engine; no split named

## Goal
Time is the map's last coordinate (R-926 item 2): the playhead is the window's centre along it, and a target time maps to an integer index on the integrator's grid (R-935, under RQ-761 (a) and (a-i): a per-sample stop index, the label "reached its time", the zoom along time floored at one boundary). It lands with TASK-M2-83 (time-axis chart mode's maths), which depends on it.

## References
- `docs/design/principia_chart_composition.md` § "18.4 Interactions"
- `docs/design/principia_chart_composition.md` § "18.5 Cost per column"
- `docs/design/principia_chart_composition.md` § "18.6 Tests"
- `docs/design/principia_chart_composition.md` § "18.7 The trajectory interface"

## Deliverables
- The map's time coordinate and the playhead as the window's centre, in `crates/kernel` and `crates/engine`, read through TASK-M2-82's trajectory interface.
- A target time mapped to the latest boundary at or before it, in integers.

## Acceptance tests
- `cargo test -p engine time_coordinate` — G11 (`plan/MILESTONES.md`); a tilt toward time at 90° equals the time axis at its home extent (RQ-762's check); a target time maps to the latest boundary at or before it in integers. Measurement: composition § 18.5's C1 with per-sample stops, criterion as C1 wrote it: every row bitwise against a run with that row as horizon, `bounded` excepted.

## Notes
- Entered 11 Nov 2026 as N6 of the chart re-plan (`plan/charts/m2-chart-system-replan.md`) (applied per R-369: task scoping); its acceptance is the re-plan's § B.5 item 19. The plan documents are under `plan/charts/`; the lines above carry what they say.
- **Entered, not released.** R-923 (integrator work before charts, for now) holds the chart tasks TASK-M2-57 to TASK-M2-85, TASK-M2-82 excepted, and allows no new chart task meanwhile. Entering this task in `plan/tasks.yaml` does not lift the hold: it is a chart task, entered held, and it is not dispatched until the owner lifts R-923's hold.
- *13 Nov 2026 (R-987, the owner's message of 12 Nov 2026):* R-923 is lifted when the pull request porting the owner's answers to RQ-797 to RQ-806 merges; from then this task is dispatched as its dependencies allow, integrator (M3) tasks keeping priority for agent slots, unless it is tied to a question the owner hasn't answered, when it waits for that ruling.
- *14 Nov 2026 (R-1015, the owner's direction of that day):* R-987's "integrator (M3) tasks keep priority over chart tasks for agent slots" no longer applies: M2 and M3 tasks share agent slots equally, the tasks that unblock the most others first within each milestone; the rest of the line above stands.
- The † edge to TASK-M2-61 is kept (applied per R-369: task scoping): the playhead is the centre of that object's window `(c, Q)`, and the 90° check reads its per-coordinate scale.
- "With TASK-M2-83": TASK-M2-83 depends on this task.
