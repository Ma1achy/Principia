# TASK-M8-113 — Time-axis column on the real integrator: the column march

- **Milestone:** M8
- **Depends on:** TASK-M2-83, TASK-M3-40, TASK-M3-67, TASK-M8-108
- **Reviewers:** code, qa, physics
- **Pitfalls:** none
- **Size:** ~500 lines

## Goal
Time-axis column on the real integrator: the column march, its column equal to a normal render at the playhead and its extension continuing bitwise, after TASK-M2-83's maths and TASK-M3-67's provider.

## References
- `docs/design/principia_chart_composition.md` § "18.1 Verdict: a chart mode, no fifth axis kind"
- `docs/design/principia_chart_composition.md` § "18.2 Against the core"
- `docs/design/principia_chart_composition.md` § "18.3 Stored rows and dense output: the conflict, plainly"
- `docs/design/principia_chart_composition.md` § "18.4 Interactions"
- `docs/design/principia_chart_composition.md` § "18.6 Tests"

## Deliverables
- `crates/engine/src/field/record.rs`, `dispatch.rs`: the column march, a slot the one shared march drives (`Slot::want`, `Slot::raise_top`), so CPU and GPU dispatches run the same slots. The kernel step is unchanged.
- The decoder contract takes no mode: a time-axis chart is a view with an axis tilted toward time (`TimedPlane`), not a chart arm.

## Acceptance tests
- `cargo test -p engine -- time_column_matches_playhead time_extend_continues` — each with its control, the first with unregularised and regularised arms and a column whose later crossing cancels symbols, control: a row reading a prefix of the final word.

## Notes
- It depends on TASK-M8-108 and merges only with its tests green.
- The mode amends the caching contract's T row and the temporal note.
- The mode's maths through the trajectory interface is TASK-M2-83's; this task keeps the two tests that read the real march.
