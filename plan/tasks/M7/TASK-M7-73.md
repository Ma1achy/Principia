# TASK-M7-73 — The five table debug views (R-925 item 6, R-926 item 10)

- **Milestone:** M7
- **Depends on:** TASK-M2-89, TASK-M2-92, TASK-M7-74
- **Reviewers:** code, qa, physics
- **Pitfalls:** none
- **Size:** render; one view per commit

## Goal
Five debug views of the chart tables (R-925 item 6; R-926 item 10): the forward table by block, the forward-table check, the backwards table over its key, the route, and the distance off the chart.

## References
- `docs/design/principia_chart_composition.md` § "10.6 Placement: one function for "where is this state on this chart""

## Deliverables
- The five views in `crates/render`, each with its test.

## Acceptance tests
- `cargo test -p render table_debug_views` — for each of the five views (the forward table by block, the forward-table check, the backwards table over its key, the route, the distance off the chart), a test that renders a known table and reads back its colours, with a control (a table off by one node) that fails.

## Notes
- Entered 11 Nov 2026 as N8 of the chart re-plan (`plan/charts/m2-chart-system-replan.md`) (applied per R-369: task scoping); its acceptance is the re-plan's § B.6 item 22, "Acceptance for each view". The plan documents are under `plan/charts/`; the lines above carry what they say.
- **Entered, not released.** R-923 (integrator work before charts, for now) holds the chart tasks TASK-M2-57 to TASK-M2-85, TASK-M2-82 excepted, and allows no new chart task meanwhile. Entering this task in `plan/tasks.yaml` does not lift the hold: it is a chart task, entered held, and it is not dispatched until the owner lifts R-923's hold, and it is visual work, which waits for M2's gate as well.
- *13 Nov 2026 (R-987, the owner's message of 12 Nov 2026):* R-923 is lifted when the pull request porting the owner's answers to RQ-797 to RQ-806 merges; from then this task is dispatched as its dependencies allow, integrator (M3) tasks keeping priority for agent slots, unless it is tied to a question the owner hasn't answered, when it waits for that ruling.
- *14 Nov 2026 (R-1015, the owner's direction of that day):* R-987's "integrator (M3) tasks keep priority over chart tasks for agent slots" no longer applies: M2 and M3 tasks share agent slots equally, the tasks that unblock the most others first within each milestone; the rest of the line above stands.
- The three † edges are kept (applied per R-369: task scoping): the views draw TASK-M2-89's forward table, TASK-M2-92's backwards table and its key, and the route and the distance off the chart of TASK-M7-74's fragment table route. The plans name no milestone for it beyond "after M2's gate": it is entered in M7 (applied per R-369: task scoping, listed for veto).
- Reviewers: its verify is a readback test and no screenshot, so `gui` is not named (the addition's § F.1: "gui if its verify is a screenshot").
