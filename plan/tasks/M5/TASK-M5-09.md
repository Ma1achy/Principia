# TASK-M5-09 — Eviction: cost-weighted LRU with t_cached, and the pinned classes

- **Milestone:** M5
- **Depends on:** TASK-M5-08
- **Reviewers:** code, qa, physics, perf
- **Pitfalls:** PIT-9
- **Size:** ~330 lines

## Goal
The cache evicts by cost-weighted LRU whose cost combines `computeCostMs` and `t_cached` by a formula written
into caching_contract Part 7. The baseline cover, its visible ancestor chain and the backdrop identity's
leaf cover are pinned as frozen states and never evicted; the coarse ancestors the fill draws during motion always
survive.

## References
- `docs/contracts/principia_caching_contract.md` § "Part 4 — Baseline-first: an absolute tier, not a priority weight"
- `docs/contracts/principia_caching_contract.md` § "Part 5 — The stale backdrop: blur means loading"
- `docs/contracts/principia_caching_contract.md` § "Part 7 — The current-state cache (resume points, hard-capped)"
- `docs/contracts/principia_scheduler_contract.md` § "Part 6 — The settled policy"
- `docs/design/principia_dd_telemetry_and_tiers.md` § "Eviction order, and the trap in it"
- `docs/design/principia_dd_telemetry_and_tiers.md` § "6.2a Budgeting before allocating"
- `docs/design/principia_debug_tooling_plan.md` § "F. Structural views — `RenderQuad` / quadtree (read quad metadata, not payload)"

## Deliverables
- `docs/contracts/principia_caching_contract.md` Part 7: the eviction cost formula, with the
  "Removed lines" note.
- `crates/engine/src/cache/evict.rs`: the cost, the pinned classes, the victim order.
- Unit and property tests `crates/engine/tests/evict.rs`.

## Acceptance tests
- `cargo test -p engine evict_pinned_survive` — under memory pressure pinned entries survive; deeper-t entries outlive shallower ones.
- `cargo test -p engine evict_cheaper_first` — with two equally-old quads of different computeCostMs under cache pressure, the cheaper is evicted first.
- Review checklist (physics) — the doc states the cost formula; the eviction unit tests (cheaper-first, deeper-t outlives shallower) follow from it; the doc change is in this PR and the physics reviewer approves it before merge.
- `cargo test -p engine evict_keeps_ancestors` — under eviction, every visible region keeps an ancestor; the pinned chain survives; of two unpinned quads the one with lower cost-weighted resistance goes first, whatever their depths.

## Notes
- Definitions this task writes: REQ-SCHED-079.
- RQ-88 ruled: R-120 — eviction takes the lowest cost-weighted resistance first (scheduler Part 6, caching Part 7); the pinned classes are unchanged; telemetry's "deepest first" passages were conformed in step 7. The cost formula this task writes follows that order.
