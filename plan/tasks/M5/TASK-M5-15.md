# TASK-M5-15 — Baseline-first tier and display-only ancestor fallback

- **Milestone:** M5
- **Depends on:** TASK-M5-09, TASK-M5-14
- **Reviewers:** code, gui, perf
- **Pitfalls:** none
- **Size:** ~450 lines

## Goal
deep_zoom layer 1 works: panning never blanks. The baseline cover (viewport-covering quads a few levels above
camera depth) is a hard tier dispatched before any refinement job; a current-identity picture appears within a dispatch
or two of any navigation, starting from one root-quad dispatch. A cached ancestor always shows where a child is not
ready and zoom shows blurry ancestors that sharpen as children finish; the fallback is display-only and never writes a
child's payload. The baseline cover's depth is proposed as a calibration. Two sessions with different
camera paths produce byte-identical payloads for every common quad.

## References
- `docs/contracts/principia_caching_contract.md` § "Part 4 — Baseline-first: an absolute tier, not a priority weight"
- `docs/contracts/principia_caching_contract.md` § "Part 8 — The composed guarantee"
- `docs/contracts/principia_caching_contract.md` § "Principia — caching & display continuity contract"
- `docs/design/principia_dd_refinement_policy.md` § "0. What the mechanism is actually for"
- `docs/contracts/principia_scheduler_contract.md` § "Part 1 — The firewall: the scheduler is arbitrary about *what* it looks at, never about *what* it sees"
- `docs/design/principia_deep_zoom.md` § "3. Three-layer quadtree"

## Deliverables
- `engine::quadtree::planner`: the baseline tier above the priority queue.
- Tests `crates/engine/tests/baseline.rs`; the firewall property test `crates/engine/tests/firewall.rs`.
- `cargo xtask bench first-cover` (dispatches to first current cover; slice change to first frame).
- `crates/engine/tests/never_blank.rs`: a property test capturing frames of a scripted fast pan and zoom.
- The calibration proposal for the baseline depth: scripted deep-zoom navigations, completion latency and coverage.

## Acceptance tests
- Review checklist (perf) — the PR records the level count with its evidence: baseline-completion latency and viewport coverage measured on scripted deep-zoom navigations; the proposed value is marked pending and the human confirms it at the M5 gate.
- `cargo xtask bench first-cover` — navigation fixture: count dispatches until first current cover; assert no blank frame.
- `cargo xtask bench first-cover` — time from slice change to first presented frame is one root-quad dispatch; frames keep presenting while refinement is incomplete.
- `cargo test -p engine fallback_display_only` — with ancestor fallback active, assert the child's payload buffer is untouched until the child's own dispatch writes it.
- `cargo test -p engine never_blank_pan` — property test: capture frames during a fast pan and zoom; no blank pixels.
- `cargo test -p engine firewall_two_sessions` — run two sessions with different camera paths/budgets over the same region; payloads of every common quad and their compatibility signatures are byte-identical.

## Notes
- The baseline cover's level count is a calibration: the PR carries the proposed level count and its evidence; the human confirms
  it at the M5 gate.
- The never-blank check compares no layout, so no artboard is needed; it is a property test.
- Past the chart's `[0,1]²` the baseline cover is the coarsest cover of the whole viewport, extension included, its ancestor chain evict-exempt there too (caching contract Part 4); this task's tier is unchanged, and TASK-M8-56 and TASK-M8-55 extend it past the root.

## Checked against the quadtree
There is no baseline tier in the planner and no `xtask bench first-cover`.
- `fallback_display_only`: partly. The draw list reads the cache only; `a_cell_shown_from_an_ancestor_repeats_its_texels`, `the_draw_list_draws_ancestors_stale_where_cells_are_missing` and the GUI's `real_planner::zooming_in_draws_the_held_quad_before_the_finer_ones_arrive`. No test asserts the child's entry stays absent until its own delivery.
- `never_blank_pan`: partly, the GUI's `state_map_never_a_gap_the_grid_holds_the_view` and `state_map_never_a_gap_a_cell_is_drawn_from_the_cover` over a sweep of views with the cover held, not frames of a scripted pan.
- `firewall_two_sessions`: partly. `state_map_firewall` (stain edits leave the plan unchanged), `a_child_quad_is_a_block_of_the_root_at_twice_the_resolution` and `a_pan_by_a_quad_reuses_the_overlapping_quads`; two sessions with different camera paths compared byte for byte are not built.
