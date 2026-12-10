# TASK-M8-128 — Final-condition charts: a CPU batch chart of state functions at time T, the round-trip miss measured, large misses masked

- **Milestone:** M8
- **Depends on:** TASK-M2-58, TASK-M8-102, TASK-M8-108, TASK-M8-118, TASK-M2-78, TASK-M2-79, TASK-M2-69, TASK-M2-73
- **Reviewers:** code, qa, physics
- **Pitfalls:** none
- **Size:** ~500 lines, the tests included

## Goal
Final-condition charts, built after the M8 charts, as a CPU batch chart whose axes are state functions at
time `T` (the model's Theorem 11: flip the momenta, integrate forward `T`, flip back), on the default integrator as an
approximate inverse. The round-trip miss is measured and reported per pixel, a pixel past the calibrated threshold
masked; the standard size `I = 1` kept at the chosen state with a per-pixel horizon as a labelled exception for these
charts only; a start found kept in the signed state; conserved axes shown `T`-independent.

## References
- `docs/design/principia_chart_composition.md` § "10.3 Final-condition charts"
- `docs/contracts/principia_integrator_contract.md` § "Part 5 — Units and the horizon (inherited scale gauge)"

## Deliverables
- The final-condition chart as a CPU batch chart in `crates/engine`, its per-pixel round-trip miss computed, reported
  and, past the threshold, masked and labelled; the per-pixel horizon labelled as this chart's exception.
- The threshold proposed with its evidence.

## Acceptance tests
- `cargo test -p engine final_condition_chart` — on a small grid each pixel's round trip measured and reported, pixels
  past the threshold masked and labelled; a conserved axis (`L_z²E`, the sign of `E`) reads the same at two `T`; the
  per-pixel horizon labelled; controls: a pixel past the threshold drawn unmasked, a single global horizon where the
  rescale differs per pixel, an unsigned (mirrored) start, each failing.
- Proposal: the round-trip miss threshold with its evidence (the per-pixel miss distribution on a stated grid and `T`, and
  the share masked), checked by the physics reviewer, confirmed by the owner at the M8 gate;
  never a value chosen in the PR.

## Notes
- Its Depends on are the M8 charts and TASK-M8-102's CPU batch route.
- The horizon's exception is written into the integrator contract's Part 5; nothing else changes the standard
  size.
- This chart may use a per-pixel horizon; the control that a single global horizon fails where the rescale differs per pixel applies, `I = 1` being kept at the chosen state.
- A final-condition chart is a tier-3 map like any other (no slope of its own), evaluated on the CPU as every chart is; "CPU batch chart" in the title, Goal and Deliverables reads as that evaluation. It takes the coarse cover in motion and is exact at rest, and carries no label of its own as a route ("not live", "CPU batch" or the like). The per-pixel horizon is labelled as the final-condition charts' exception, and the round-trip miss is measured and large misses masked.
- The final-condition charts, a tier-3 map, weight their statistics per sample by a central difference at the deep-zoom step rule, labelled "measure by central difference", only where the Richardson check written before any run admits the map; a map it refuses gives unweighted chart-area fractions on the uniform grid, labelled.
- Built: `engine::final_condition` (the chart, its two misses, the masks) and its tests in `numerical_branch_seam.rs`. Not built: the field drawing this chart. The march takes one horizon as a uniform and its stored record's read side takes one too, so the per-pixel horizon needs a horizon per sample in both, on the CPU and the GPU alike, and the last step shortened to land off the sync grid.
- The threshold is proposed as `Rule::Pitch` (a pixel is masked when its miss is past the distance to its nearest neighbour's target); the owner confirms a value at the gate. The measurement prints the miss distribution and the share masked.
