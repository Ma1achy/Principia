# TASK-M5-05 — Chart-domain quad skip and the label of skipped pixels

- **Milestone:** M5
- **Depends on:** TASK-M5-03
- **Reviewers:** code, qa, physics
- **Pitfalls:** none
- **Size:** ~260 lines

## Goal
The scheduler asks each chart's `validate(u, v)` (the same function lookup/lock and the legend call) whether a
quad lies in the chart's feasible region, and skips quads by a rule written into scheduler_contract (wholly outside,
wholly inside, partly inside — REQ-SCHED-083). What a skipped quad's pixels carry is defined in inverse_encode_contract's
chart-aware validation so that no pixel is unlabelled. The GPU never sees an invalid IC.

## References
- `docs/contracts/principia_inverse_encode_contract.md` § "Chart-aware validation"
- `docs/design/principia_chart_reference.md` § "5.1 One trait, one dispatch"
- `docs/design/principia_chart_reference.md` § "0.7 Degeneracy — every pixel gets a label"
- `docs/contracts/principia_scheduler_contract.md` § "Part 6 — The settled policy"

## Deliverables
- `docs/contracts/principia_scheduler_contract.md` Part 6: the quad-skip rule.
- `docs/contracts/principia_inverse_encode_contract.md` "Chart-aware validation": the label a skipped quad's pixels carry. Both with the "Removed lines" note.
- `crates/engine/src/quadtree/domain.rs`: quad classification against `validate`.
- Tests `crates/engine/tests/domain_skip.rs` on the (L_z, E) chart.

## Acceptance tests
- `cargo test -p engine domain_skip` — quads above the (L_z, E) parabola are skipped by the scheduler; lookup and legend call validate.
- Review checklist (physics) — the doc states the label a skipped quad's pixels carry, so that no pixel is unlabelled (chart_reference §0.7); physics reviewer approved; the doc change is in this PR and the physics reviewer approves it before merge.
- Review checklist (physics) — the doc states the rule for quads wholly outside, wholly inside and partly inside the chart's domain; the doc change is in this PR and the physics reviewer approves it before merge.

## Notes
- Definitions this task writes: REQ-CHART-041, REQ-SCHED-083.
- Both definitions are R-72 doc changes; the physics reviewer approves them before merge.
