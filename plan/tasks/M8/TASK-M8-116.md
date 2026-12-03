# TASK-M8-116 — Time-axis mode in Sequence and export sidecars

- **Milestone:** M8
- **Depends on:** TASK-M2-58, TASK-M8-115, TASK-M8-77, TASK-M8-108
- **Reviewers:** code, gui
- **Pitfalls:** none
- **Size:** ~200 lines

## Goal
The lane, the cut and the sidecar block.

## References
- `docs/design/principia_chart_composition.md` § "19. Time-axis mode in the GUI (order part D, UI)"

## Deliverables
- `docs/design/principia_sequence.md`, `docs/design/principia_export_details.md`: the words.
- `crates/gui/src/`, `crates/engine/src/`: the lane and the block.

## Acceptance tests
- `cargo test -p gui time_sequence` and `cargo test -p engine time_sidecar` — each and its control.

## Notes
- It depends on TASK-M8-108 and merges only with its tests green.
