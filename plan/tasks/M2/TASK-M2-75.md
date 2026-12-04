# TASK-M2-75 — Region D's exact map and every target's native coordinates

- **Milestone:** M2
- **Depends on:** TASK-M2-58, TASK-M2-68, TASK-M2-65
- **Reviewers:** code, qa, physics
- **Pitfalls:** none
- **Size:** ~200 lines

## Goal
The read-back map at any masses, and a test per region-D target.

## References
- `docs/design/principia_chart_composition.md` § "8.8 Region D must match the papers (order item A5)"

## Deliverables
- `crates/engine/src/chart_authoring/`: the read-back.
- `crates/engine/tests/region_d_native.rs`.

## Acceptance tests
- `cargo test -p engine region_d_native` — `forward(inverse(x)) = x` on each row, and each row and its control, mutation: a sign flipped in the inverse on one side only.

## Notes
- **Build order:** stage 3, the primitive registry and composed axes, each primitive with its round-trip test. It depends on stage 2's task, TASK-M2-65, and merges only with its tests green.
