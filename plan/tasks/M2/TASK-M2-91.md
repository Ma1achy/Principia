# TASK-M2-91 — Time as the last coordinate: the map's time coordinate, the playhead the window's centre, a target time to an integer index

- **Milestone:** M2
- **Depends on:** TASK-M2-82, TASK-M2-61
- **Reviewers:** code, qa, physics
- **Pitfalls:** none
- **Size:** kernel and engine; no split named

## Goal
Time is the map's last coordinate: the playhead is the window's centre along it, and a target time maps to an integer index on the integrator's grid (a per-sample stop index, the label "reached its time", the zoom along time floored at one boundary). It lands with TASK-M2-83 (time-axis chart mode's maths), which depends on it.

## References
- `docs/design/principia_chart_composition.md` § "18.4 Interactions"
- `docs/design/principia_chart_composition.md` § "18.5 Cost per column"
- `docs/design/principia_chart_composition.md` § "18.6 Tests"
- `docs/design/principia_chart_composition.md` § "18.7 The trajectory interface"

## Deliverables
- The map's time coordinate and the playhead as the window's centre, in `crates/kernel` and `crates/engine`, read through TASK-M2-82's trajectory interface.
- A target time mapped to the latest boundary at or before it, in integers.

## Acceptance tests
- `cargo test -p engine time_coordinate` — G11 (`plan/MILESTONES.md`); a tilt toward time at 90° equals the time axis at its home extent (the check); a target time maps to the latest boundary at or before it in integers. Measurement: composition § 18.5's C1 with per-sample stops, criterion as C1 wrote it: every row bitwise against a run with that row as horizon, `bounded` excepted.

## Notes
- Acceptance follows the chart re-plan (`plan/charts/m2-chart-system-replan.md`). The plan documents are under `plan/charts/`; the lines above carry what they say.
- The † edge to TASK-M2-61 is kept: the playhead is the centre of that object's window `(c, Q)`, and the 90° check reads its per-coordinate scale.
- "With TASK-M2-83": TASK-M2-83 depends on this task.
