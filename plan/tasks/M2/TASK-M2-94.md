# TASK-M2-94 — The lock's solver core, from TASK-M2-73 (R-926 item 4)

- **Milestone:** M2
- **Depends on:** TASK-M2-61
- **Reviewers:** code, qa, physics
- **Pitfalls:** none
- **Size:** kernel; no split named

## Goal
The solver core of TASK-M2-73 (numerical inverses and the general solve), moved before TASK-M2-65 (paths under a lock) so the lock is one constraint re-solved (R-926 item 4). The re-solve follows its local minimiser continuously and stops where that ends (R-935, under RQ-759 (a)). It is also the nearest-point route's solver in TASK-M2-99 (placement).

## References
- `docs/design/principia_chart_composition.md` § "17.8 Lock: a based homotopy"
- `docs/design/principia_chart_composition.md` § "10.6 Placement: one function for "where is this state on this chart""

## Deliverables
- The solver core: a least-squares solve over a map with a recorded branch rule, convergence reported per call, failures tagged.
- The measurement's test and report.

## Acceptance tests
- `cargo test -p engine lock_solver_core` — a least-squares solve over a map with a recorded branch rule, convergence reported per call, failures tagged. Measurement: the share of re-solves along a 64-frame morph that change basin under a four-seed restart against a continued solve; criterion: reported, and RQ-759 (a)'s continuity holds if the continued solve's largest step falls to at most 0.6 of the previous each time the frame step halves, twice (G8's criterion).

## Notes
- Entered 11 Nov 2026 as N11 of the chart re-plan (`plan/charts/m2-chart-system-replan.md`) (applied per R-369: task scoping); its acceptance is the re-plan's § B.3 item 10. The plan documents are under `plan/charts/`; the lines above carry what they say.
- **Entered, not released.** R-923 (integrator work before charts, for now) holds the chart tasks TASK-M2-57 to TASK-M2-85, TASK-M2-82 excepted, and allows no new chart task meanwhile. Entering this task in `plan/tasks.yaml` does not lift the hold: it is a chart task, entered held, and it is not dispatched until the owner lifts R-923's hold.
- *13 Nov 2026 (R-987, the owner's message of 12 Nov 2026):* R-923 is lifted when the pull request porting the owner's answers to RQ-797 to RQ-806 merges; from then this task is dispatched as its dependencies allow, integrator (M3) tasks keeping priority for agent slots, unless it is tied to a question the owner hasn't answered, when it waits for that ruling.
- *14 Nov 2026 (R-1015, the owner's direction of that day):* R-987's "integrator (M3) tasks keep priority over chart tasks for agent slots" no longer applies: M2 and M3 tasks share agent slots equally, the tasks that unblock the most others first within each milestone; the rest of the line above stands.
- The † edge to TASK-M2-61 is kept (applied per R-369: task scoping): the solve is over that object's map, and its measurement runs along a morph of it.
- TASK-M2-73 gives this core up and keeps the rest; TASK-M2-65 depends on this task.
