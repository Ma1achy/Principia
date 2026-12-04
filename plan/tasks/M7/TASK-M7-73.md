# TASK-M7-73 — The five table debug views

- **Milestone:** M7
- **Depends on:** TASK-M2-89, TASK-M2-92, TASK-M7-74
- **Reviewers:** code, qa, physics
- **Pitfalls:** none
- **Size:** render; one view per commit

## Goal
Five debug views of the chart tables: the forward table by block, the forward-table check, the backwards table over its key, the route, and the distance off the chart.

## References
- `docs/design/principia_chart_composition.md` § "10.6 Placement: one function for "where is this state on this chart""

## Deliverables
- The five views in `crates/render`, each with its test.

## Acceptance tests
- `cargo test -p render table_debug_views` — for each of the five views (the forward table by block, the forward-table check, the backwards table over its key, the route, the distance off the chart), a test that renders a known table and reads back its colours, with a control (a table off by one node) that fails.

## Notes
- It is visual work, and waits for M2's gate.
- The Depends-on edges: the views draw TASK-M2-89's forward table, TASK-M2-92's backwards table and its key, and the route and the distance off the chart of TASK-M7-74's fragment table route. The plans name no milestone for it beyond "after M2's gate"; it is placed in M7.
- Its verify is a readback test and no screenshot, so `gui` is not named a reviewer.