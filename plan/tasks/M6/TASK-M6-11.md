# TASK-M6-11 — Tile priority: P_tile, the pointer-centred P_focus, quad-relative relevance and baseline-first

- **Milestone:** M6
- **Depends on:** TASK-M6-02, TASK-M5-13, TASK-M5-24
- **Reviewers:** code, qa, physics, perf
- **Pitfalls:** none
- **Size:** ~470 lines

## Goal
The camera is wired into scheduler priority: `P_tile = w_v·P_visible + w_z·P_zoom + w_c·P_complexity + w_f·P_focus` at defaults 10/2/3/1, weights exposed in research mode; `P_focus` is centred on the pointer while it is in view and on the viewport centre otherwise; relevance terms are computed relative to the camera or quad centre with centre-plus-half-width, not global UV. No refinement job dispatches while the baseline cover is missing. The task writes the reconciled priority rule (Part 6 vs policy §0.1) and `P_focus`'s decay law into scheduler_contract Part 6.

## References
- `docs/contracts/principia_caching_contract.md` § "Part 4 — Baseline-first: an absolute tier, not a priority weight"
- `docs/contracts/principia_caching_contract.md` § "Part 8 — The composed guarantee"
- `docs/contracts/principia_scheduler_contract.md` § "Part 6 — The settled policy"
- `docs/design/principia_debug_tooling_plan.md` § "F. Structural views — `RenderQuad` / quadtree (read quad metadata, not payload)"
- `docs/design/principia_deep_zoom.md` § "1. Quad-local coordinates — UV precision"
- `docs/read_first/principia_INDEX.md` § "Known open items"
- `docs/design/principia_dd_refinement_policy.md` § "0.1 In view, the camera decides depth and the criterion decides ORDER"

## Deliverables
- Doc change: `docs/contracts/principia_scheduler_contract.md` § "Part 6 — The settled policy" — the reconciled off-screen rule and how order in view enters `P_tile`; `P_focus`'s decay law, any constant it introduces raised as a calibration.
- `crates/engine/src/sched/priority.rs`: `P_tile`, the four terms, weights in a research-mode settings struct.
- Baseline-first gate in the dispatcher: refinement jobs held until the baseline cover is complete.
- `cargo xtask gate relevance-deep` (depth ≥ 40, f64 reference ordering).
- Doc change: `docs/contracts/principia_scheduler_contract.md` § "Part 6 — The settled policy" — `P_visible`'s formula over a quad's visible part.
- `crates/engine/src/sched/frontier_order.rs`: the persistent frontier, maintained incrementally, with the from-scratch rebuild kept as the reference and run every N frames as a cross-check. Its priority queue reprioritises an entry already queued, by an indexed heap (a `quad_id → heap_position` map) or by priority bucketing; this task chooses which.

## Acceptance tests
- `cargo test -p engine baseline_first_nav` (proptest) — random navigations: assert no refinement dispatch precedes baseline completion.
- `cargo test -p engine p_tile_defaults` — priority of fixture quads matches the formula at default weights; the research-mode settings expose all four weights.
- `cargo test -p engine p_focus_pointer` — with pointer in view, the quad under the pointer gets maximal P_focus; with pointer out of view, the centre quad does.
- `cargo xtask gate relevance-deep` — at depth ≥ 40 (where the global-UV defect shows), P_visible and P_focus match an f64 reference ordering of quads exactly.
- `cargo test -p engine pan_changes_priority` — Pan sequence regression: the quadtree/priority order changes with the camera (a byte-identical tree at every pan step fails, cf. philosophy §4.4).
- Review checklist (physics) — Part 6 and policy §0.1 no longer disagree about off-screen quads; the doc says how order in view enters P_tile; the doc change is merged with the physics reviewer's approval.
- Review checklist (physics) — the doc states the decay law; any constant it introduces is recorded as a calibration; the doc change is merged with the physics reviewer's approval.
- Proposal: the P_focus decay constants with scripted-hover evidence; the human confirms them at the M6 gate.
- `cargo test -p engine frontier_cross_check` — on a scripted camera path the incremental frontier matches the from-scratch rebuild at every cross-check; a stale priority injected into the incremental frontier makes the cross-check fail; the from-scratch path is kept and callable.
- `cargo test -p engine frontier_reprioritise` — a quad already queued has its priority changed, and the queue pops it in its new order relative to the other queued quads.
- Proposal: N, the frames between cross-checks, with the from-scratch rebuild's cost per cross-check on scripted camera paths; the human confirms it at the M6 gate and it is recorded in decisions.md.
- Review checklist (physics) — Part 6 gives `P_visible`'s formula over the quad's visible part, so a quad half off-screen ranks on its on-screen part; the doc change is merged with the physics reviewer's approval.

## Notes
- Definitions written: REQ-SCHED-080, REQ-SCHED-081. A decay constant introduced by REQ-SCHED-081 is REQ-SCHED-090, not chosen here.
- Closes, for gaps the corpus leaves open: REQ-SCHED-090 (R-71 calibration) (classification accepted by R-132).
- R-257 (closes RQ-157) ported the persistent frontier and ranking on a quad's visible part into Part 6: REQ-SCHED-091, REQ-SCHED-092 (R-71 calibration), REQ-SCHED-093 (R-72 definition).
- TASK-M0-02 ported, under R-112, the structure-criterion brief's point that a plain binary heap can't reprioritise a queued entry into Part 6: REQ-SCHED-096. The indexed heap or priority bucketing is this task's choice.
