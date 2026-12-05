# TASK-M2-94 — The lock's solver core, from TASK-M2-73

- **Milestone:** M2
- **Depends on:** TASK-M2-61
- **Reviewers:** code, qa, physics
- **Pitfalls:** none
- **Size:** kernel; no split named

## Goal
The solver core of TASK-M2-73 (numerical inverses and the general solve), moved before TASK-M2-65 (paths under a lock) so the lock is one constraint re-solved. The re-solve follows its local minimiser continuously and stops where that ends. It is also the nearest-point route's solver in TASK-M2-99 (placement).

## References
- `docs/design/principia_chart_composition.md` § "17.8 Lock: a based homotopy"
- `docs/design/principia_chart_composition.md` § "10.6 Placement: one function for "where is this state on this chart""

## Deliverables
- The solver core: a least-squares solve over a map with a recorded branch rule, convergence reported per call, failures tagged.
- The measurement's test and report.

## Acceptance tests
- `cargo test -p engine lock_solver_core` — a least-squares solve over a map with a recorded branch rule, convergence reported per call, failures tagged. Measurement: the share of re-solves along a 64-frame morph that change basin under a four-seed restart against a continued solve; criterion: reported, and the continuity of the continued solve holds if the continued solve's largest step falls to at most 0.6 of the previous each time the frame step halves, twice (G8's criterion).

## Notes
- Acceptance follows the chart re-plan (`plan/charts/m2-chart-system-replan.md`). The plan documents are under `plan/charts/`; the lines above carry what they say.
- The † edge to TASK-M2-61 is kept: the solve is over that object's map, and its measurement runs along a morph of it.
- TASK-M2-73 gives this core up and keeps the rest; TASK-M2-65 depends on this task.
