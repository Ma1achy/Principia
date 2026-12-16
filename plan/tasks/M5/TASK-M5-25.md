# TASK-M5-25 — The two-regime scheduler: in-motion coarse cover, debounce and the backdrop reference

- **Milestone:** M5
- **Depends on:** TASK-M5-15, TASK-M5-21
- **Reviewers:** code, perf
- **Pitfalls:** none
- **Size:** ~300 lines

## Goal
While a gesture is active the scheduler dispatches only the full-canvas coarse cover of the current identity in
`PREVIEW_MODE`, complexity scoring suspended, the frame budget governing and ancestors showing; the full machinery
(including must-split above the screen floor) resumes when the debounce fires, the debounce proposed as a calibration.
The backdrop reference updates only on an at-rest, refined, non-preview baseline, with exactly two identities pinned
(current + backdrop) and swapped atomically.

## References
- `docs/contracts/principia_caching_contract.md` § "Part 5 — The stale backdrop: blur means loading"
- `docs/contracts/principia_scheduler_contract.md` § "Part 7 — The frame loop (lockstep presentation)"
- `docs/contracts/principia_caching_contract.md` § "Part 4 — Baseline-first: an absolute tier, not a priority weight"

## Deliverables
- `engine::quadtree` (a new submodule if needed): the backdrop-reference update.
- Property tests `crates/engine/tests/regime.rs`: a synthetic drag's coarse-cover jobs are preview jobs; a long drag
  never promotes a coarse cover to backdrop.
- The debounce calibration proposal: scripted drag sequences, no premature at-rest dispatch, resume latency.

## Acceptance tests
- `cargo test -p engine in_motion_coarse_only` — during a synthetic drag, only preview (`PREVIEW_MODE`) coarse-cover jobs are dispatched.
- Review checklist (perf) — the PR records the interval with its evidence: scripted drag sequences showing no premature at-rest dispatch and the at-rest resume latency; the proposed value is marked pending and the human confirms it at the M5 gate.
- `cargo test -p engine backdrop_reference_at_rest` — a long drag never promotes a coarse cover to backdrop.
- Proposal: the in-motion coarse cover's level offset (and whether it is the baseline cover's) with evidence from scripted tilt/slice drags; the human confirms it at the M5 gate.

## Notes
- The debounce interval and the coarse cover's depth are calibrations; the human confirms them at the M5 gate.
- The coarse cover's depth ("a few levels above camera depth", caching Part 5) is not stated to be the baseline cover's
  depth of the baseline cover (see Gaps).

## Checked against the quadtree
- `in_motion_coarse_only`: partly. The GUI's `real_planner::a_gesture_asks_only_for_the_coarse_cover_and_the_full_plan_resumes_after_it` (controls: motion off, the rested view), with `the_cover_in_motion_is_the_cells_ancestors_each_once`, `a_gesture_lasts_until_the_view_holds_still_for_the_debounce` and `the_periphery_drops_while_moving_and_completes_at_rest` in `engine::quadtree`'s tests (`quadtree/tests.rs`). The cover jobs use the full sim key (no preview mode) and cover the prefetch rectangle, not the whole canvas.
- `backdrop_reference_at_rest`: not built; there is no backdrop identity.
- The debounce (0.15 s) and the cover's level offset (2) are defaults with no calibration recorded.
