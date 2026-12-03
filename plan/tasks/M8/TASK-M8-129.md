# TASK-M8-129 — The same-frame slips D19 and D23, fixed in the GUI's adapters onto the chart-path leaves

- **Milestone:** M8
- **Depends on:** TASK-M2-64
- **Reviewers:** code, qa, physics, gui
- **Pitfalls:** none
- **Size:** ~600 lines, the tests included

## Goal
The same-frame slips D19 and D23, fixed in the GUI's adapters onto TASK-M2-64's leaves: a frame's keyboard tilt and wheel zoom both land, and a drag folds on the current state.

## References
- `docs/design/principia_chart_composition.md` § "15. Plan"
- `docs/design/principia_chart_space_model.md` § "3. The existing operations are paths of named families"

## Deliverables
- D19 (a frame's keyboard tilt and wheel zoom both land) and D23 (a drag folds on the current state) fixed in `crates/gui`'s adapters, holding no formula.

## Acceptance tests
- `cargo test -p gui --test chart_path_consolidate -- path_frame_batch_running path_drag_running` — a frame's keyboard tilt and wheel zoom both land; a drag's fold on the current state; controls: the second edit of a frame dropped fails, a drag folded on the press state fails.

## Notes
- A difference that isn't rounding is not merged and not patched around: stop and bring it back.
- A rounding difference near a landmark is not brought back as a real one.
- The consolidation, one leaf per operation, and the GUI routes as thin adapters are TASK-M2-64's; this task keeps D19 and D23.
