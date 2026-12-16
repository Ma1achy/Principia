# TASK-M6-01 — The refinement decision and the quad lifecycle: terminal vs refinable

- **Milestone:** M6
- **Depends on:** TASK-M5-17, TASK-M5-30
- **Reviewers:** code, qa, physics
- **Pitfalls:** PIT-9
- **Size:** ~300 lines

## Goal
The engine's quadtree gets the `Decision` enum with exactly the eight variants of refinement_policy §6 and the lifecycle mapping from each stop reason to `ReadyRefinable` or terminal. Only the true floors (`AT_F32_FLOOR`, the integration floor) and `Decision::Undetermined` make a quad terminal and cached as a quad fact; everything kept by the policy or screen-floored at this zoom stays refinable and is revisited when budget frees or on zoom-in. `Undetermined` is reported, terminal and flagged, with no second refinement axis. The scheduler never dequeues a terminal quad. This is the frame every later M6 task decides inside.

## References
- `docs/design/principia_dd_refinement_policy.md` § "6. Decision variants, and the second budget line"
- `docs/read_first/principia_INDEX.md` § "Known open items"
- `docs/contracts/principia_scheduler_contract.md` § "Part 4 — Terminal vs refinable, tied to the two floors"
- `docs/contracts/principia_canonical_spec.md` § "6. Memory & deployment model *(authoritative: `memory_tiers`, `caching_contract`, `deep_zoom`, `systems_architecture`)*"
- `docs/design/principia_debug_tooling_plan.md` § "F. Structural views — `RenderQuad` / quadtree (read quad metadata, not payload)"

## Deliverables
- A new submodule of `engine::quadtree`: `enum Decision { Keep, Split, Floor, ScreenFloor, Undetermined, Collapsed, Merged, BalanceForced }`, and the stop-reason record carried as CPU quad metadata in `QuadMeta` (`engine::quadtree::meta`), not in `QuadReduction`.
- `engine::quadtree::state` (the quad states and their move table) and `QuadMeta.lifecycle` (`engine::quadtree::meta`): the terminal/refinable mapping (`is_terminal` true iff `AT_F32_FLOOR`, integration floor or `Undetermined`); the planner's queue (`engine::quadtree::planner`) never admits a terminal quad; a terminal flag carried for the stop breakdown.
- Screen-floored quads re-enter the refinable set when the zoom changes (the floor is not a stored fact); zoom-out un-stops them.
- Tests in `engine::quadtree`'s tests (`quadtree/tests.rs`): exhaustive `match` over the enum; the state-machine table test; an undetermined-footprint fixture.

## Acceptance tests
- `cargo test -p engine decision_variants` — exhaustive match over the enum compiles against this list.
- `cargo test -p engine undetermined_terminal` — an undetermined footprint yields a terminal flagged quad and appears in the stop breakdown.
- `cargo test -p engine lifecycle_state_machine` — lifecycle state machine test: each stop reason maps to terminal/refinable as stated; scheduler never dequeues a terminal quad.
- `cargo test -p engine terminal_iff_true_floor` — quad-state is terminal iff AT_F32_FLOOR or the integration floor is hit; zooming out un-stops screen-floored quads.
- Definition: each Decision variant's producing stop (AT_F32_FLOOR, the integration floor, BalanceForced) written into refinement_policy §6 and approved by the physics reviewer.

## Notes
- The legal state-transition table is defined in M5 (debug_tooling_plan §F, TASK-M5-29); this task's lifecycle must follow it, not redefine it.
- `Merged` is produced by TASK-M6-06. Which variants record `AT_F32_FLOOR` and the integration floor, and what produces `BalanceForced`, are not stated (see Gaps).
