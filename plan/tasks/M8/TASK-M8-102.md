# TASK-M8-102 — CPU batch: numerical inverses, their branch rule and seam

- **Milestone:** M8
- **Depends on:** TASK-M2-73, TASK-M4-06, TASK-M6-03, TASK-M4-34, TASK-M8-96
- **Reviewers:** code, qa, physics, perf
- **Pitfalls:** none
- **Size:** ~450 lines

## Goal
The CPU evaluation is every view's route: this task keeps the seam's jitter and refinement, the payload's slots and the browser build, where a numerical chart runs as natively, a coarse cover in motion and the exact view at rest, with no route label of its own.

## References
- `docs/design/principia_chart_composition.md` § "7.2 CPU batch"
- `docs/design/principia_chart_composition.md` § "7.3 A numerical inverse: branch and seam"
- `docs/design/principia_chart_composition.md` § "7.4 Seams: jitter, spread and refinement"
- `docs/design/principia_dd_refinement_policy.md` § "1. The split rule — no exponent in the split test"
- `docs/design/principia_core_design.md` § "3. Kernel eats chart params, decodes in-kernel"
- `docs/design/principia_dd_refinement_policy.md` § "0.1 In view, the camera decides depth and the criterion decides ORDER"
- `docs/design/principia_dd_refinement_policy.md` § "6. Decision variants, and the second budget line"
- `docs/design/principia_dd_generation_root.md` § "3.7 `QuadReduction` — completed ledger"
- `docs/contracts/principia_scheduler_contract.md` § "Part 6 — The settled policy"
- `docs/design/principia_chart_composition.md` § "7.5 The browser build: what it gets"

## Deliverables
- `crates/engine/src/chart_batch.rs`.
- The solver, its rule and seam; the branch in the IC record: one word per sample, on CPU batch only, for every CPU batch chart, closed-form or numerical, beside `write_ic`'s words, whose `decode_failed` also carries a chart mask.
- The `seam_straddled` flag in the resolve pass, for baked charts and from `branch` in the IC record for CPU batch ones; `seam-contaminated`; the mask on `Policy::Tolerance`'s `unresolved`; the decision `Seam` and `n_seam`, a slot added to `QuadReduction`'s 44. Both layouts are a schema change: the payload schema version bumps.

## Acceptance tests
- `cargo test -p engine seam_jitter_flagged` — copies at the sampling note's offsets in `(u, v)`; a footprint across a numerical seam, a closed-form CPU batch row's two-root branch or mask, polar's branch line or a baked chart's mask, flagged, all `E + 1` copies kept, spread and `error_ratio` labelled `seam-contaminated`; controls: a copy dropped at the seam, the flag read from a neighbour.
- `cargo test -p engine seam_refinement_masked` — a flagged footprint leaves `n_unresolved`, a mask-blanked copy included; a quad with any flagged footprint and none unresolved takes `Seam`, a mixed quad included, `n_seam` counted, no priority from `coherence`; a non-finite copy still fires; an unflagged neighbour still splits; today's registry bitwise; controls: the mask removed, the mask on an unflagged footprint, `Keep` for `Seam`, `Seam` only when every footprint is flagged.
- The chart route built for `wasm32` and its tests run under the wasm target in CI; a numerical chart's solve run native and wasm on one fixture, compared bit for bit, the result reported in the PR; controls: a numerical chart refused in the browser fails, a browser view carrying a route label of its own ("not live", "CPU batch" or the like) fails.
- Benchmark (perf reviewer), in Chrome stable and Safari on the human's Mac: a frame budget for one frame at 60 Hz, written and committed before the run; then, on the thread count TASK-M8-96 measured, per browser, each of design § 3.1's charts' wasm CPU evaluation time for a coarse cover, beside the budget, and the share of them that fits it, reported in the PR. A measurement, never a gate: it labels no chart; controls: a budget committed after the run, a figure without its browser, version, thread count or cover size, or a chart labelled by the result, each fail the review. The PR says this line waits for the run on the human's Mac.

## Notes
- Shares the Path B batch where that exists.
- In the browser build, numerical axes, closed forms past the cap or unbaked and morphs with a CPU-only end are evaluated on the CPU in the engine's worker, Rust compiled to WebAssembly. TASK-M8-108 depends on this task.
- The numerical inverse's rule, branch and seam and the general numerical solve are TASK-M2-73's, `crates/engine/src/chart_batch.rs`'s solver among them; this task keeps the seam's jitter and refinement, the payload's slots and the browser build.
- CPU evaluation is every view's route; its branch rule and seam masking stay, as part of the evaluator.
- This task makes the browser measurement (the benchmark above) and builds the browser's chart route; TASK-M8-96 builds no route and changes no code.
