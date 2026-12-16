# TASK-M6-03 — Policy::Tolerance's split rule: tau on ensemble_spread, no latch in the first build

- **Milestone:** M6
- **Depends on:** TASK-M6-01, TASK-M5-19
- **Reviewers:** code, qa, physics
- **Pitfalls:** PIT-5, PIT-9
- **Size:** ~300 lines

## Goal
`Policy::Tolerance` decides splits: a quad splits iff any footprint is unresolved, where `unresolved(f) ⟺ ensemble_spread(f) > tau ∨ the copies disagree on event class (incl. RUNNING vs terminal) ∨ the footprint is undetermined`, evaluated live at the playhead, with no exponent in the split test and `S_word` never read. `tau` is the split threshold, in `ensemble_spread`'s own units; `eps` is only the scoring tolerance a refined picture is measured against, never the split test, and `tau` is not `eps` times a constant. At `E = 0` nothing splits on spread: one copy has no spread. There is no latch in the first build: each boundary reads that boundary's spread alone, and a footprint that once exceeded `tau` and has since settled is resolved. A footprint is undetermined when a copy's step budget ran out (`Record::first_unusable`), never on the cap-hit bit (bit 31). `running_mean_divergence` and `first_divergence_t` are diagnostics. Everything is scored in payload space.

## References
- `docs/design/principia_dd_refinement_policy.md` § "1. The split rule — no exponent in the split test"
- `docs/contracts/principia_scheduler_contract.md` § "Part 6 — The settled policy"
- `docs/contracts/principia_scheduler_contract.md` § "Part 8 — Continuous refinement & the live-to-live handoff"
- `docs/design/principia_dd_generation_root.md` § "Temporal accumulators (scheduler Part 8)"
- `docs/design/principia_dd_refinement_policy.md` § "4. THE METRIC MUST BE PAYLOAD-SPACE. THIS IS NOT OPTIONAL."
- `docs/read_first/principia_01_pitfalls.md` § "5. MEASURING IN THE WRONG SPACE — `error(B)` in OKLab"

## Deliverables
- Doc change: `docs/design/principia_dd_generation_root.md` § "Temporal accumulators (scheduler Part 8)" — where the two diagnostics are held and updated before the reduction, consistent with their §3.7 `QuadReduction` member rows.
- A new submodule of `engine::quadtree`: `Policy::Tolerance { tau }`, `unresolved(footprint)`, `policy_splits(quad)` plugged into the split gate, reading the copies the quad job already computes (`QuadKey::copy`).
- Tests in `engine::quadtree`'s tests (`quadtree/tests.rs`): the disjunct table, the diverge-then-reconverge fixture, S_word invariance, and a proptest that recolouring leaves the tree bit-identical.

## Acceptance tests
- `cargo test -p engine unresolved_disjuncts` — table test over footprints hitting each disjunct individually and none; a footprint whose spread fell back below `tau` after exceeding it is resolved; at `E = 0` no footprint is unresolved on spread; a footprint with a cap hit but no exhausted budget is not undetermined.
- `cargo test -p engine live_split_at_playhead` — a quad whose samples diverge mid-flight splits at the divergence time; changing S_word alone never changes the split decision.
- `cargo test -p engine metric_payload_space` (proptest) — changing the palette/colouring leaves the refined tree and its error score bit-identical.
- Review checklist (physics, code) — the scheduler calls the refinement policy for splits; `eps` appears in no split test; no latch, trend accumulator or θ threshold exists in code or config.
- Review checklist (physics) — the doc states where both diagnostics are held and updated before the reduction, consistent with their §3.7 `QuadReduction` member rows.

## Notes
- The latch is later work, measured in step 6 (merging under a live playhead, TASK-M6-06): resident quads with and without it over a live playhead.
- Pitfall regression: PIT-5 (a render-space metric). The recolouring proptest is the guard.
