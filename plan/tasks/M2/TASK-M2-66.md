# TASK-M2-66 — The primitive registry, the refusals and the labels, on the CPU

- **Milestone:** M2
- **Depends on:** TASK-M2-58, TASK-M2-59, TASK-M2-14, TASK-M2-65
- **Reviewers:** code, qa, physics
- **Pitfalls:** none
- **Size:** ~450 lines, the tests included

## Goal
The authoring layer gains the registry on the CPU: every pair is validated against one refusal table, and every chart comes out of `resolve` with its lowering and its labels. The f32 band's label is its CPU arm. The baked entries' GPU side and the axis cap stay TASK-M4-33's.

## References
- `docs/design/principia_chart_composition.md` § "3. The primitive registry"
- `docs/design/principia_chart_composition.md` § "5.5 Every case where two axes can't be independent"
- `docs/design/principia_chart_composition.md` § "6.1 Refusals: genuine contradictions only"
- `docs/design/principia_chart_composition.md` § "6.3 The Domain preview shows why"
- `docs/design/principia_chart_composition.md` § "6.2 Labels: reduced capability, never a refusal"
- `docs/design/principia_chart_composition.md` § "7. Lowering: three ways a pair runs"
- `docs/design/principia_chart_composition.md` § "1. What exists, and is kept"
- `docs/design/principia_chart_composition.md` § "12. Tests that can fail"
- `docs/design/principia_chart_composition.md` § "3.3 Every primitive's class"
- `docs/design/principia_chart_reference.md` § "2.1 Feasibility, and the warp that makes every pixel valid"
- `docs/contracts/principia_chart_decoder_contract.md` § "Part 5 — Well-posedness and the validation contract"

## Deliverables
- `crates/engine/src/chart_authoring/registry.rs`: the rows, each with its class; `AxisSpec`, `ChartSpec`.
- The round-trip table every later row with an inverse must add to (§ 12).
- `crates/engine/src/chart_authoring/validate.rs`: the new `Refusal` variants; the pair table.
- `resolve`'s lowering and labels.
- The f32 band defined in chart_reference § 2.1, its quantity and width, under physics review.

## Acceptance tests
- `cargo test -p engine -- size_only_refused combination_class` — I, R and ℓ refused by name; every registered row sampled on decodes, one constant there and not declared size-only failing; control: a row constant on decodes declared free fails; a row with an inverse naming a binary phase, and one naming fixed k, register; a combination of closed parts with no registered inverse, as exp(K) + K, reports the general numerical solve, with the coordinates it solves for, its branch rule, its seams and its convergence per pixel, and one with a registered closed or numerical inverse reports that class; a registered none row typed as an expression takes the general solve, and the same row picked as an axis refuses with NoJointInverse; a typed combination meeting SizeOnly, NoWarpWritten, AxisAndHold or SameQuantity is refused by that name; controls: the first reported closed fails, a binary-phase row refused fails, the general solve reported as a registered numerical inverse fails, a size-only typed combination accepted fails.
- `cargo test -p engine pair_table_complete` — every registered pair's rank on a grid agrees with the table in both directions; controls: a table row removed fails, a rank-2 pair added to the table fails.
- `cargo test -p engine lowering_labels` — a latent pair lowers uniform, a baked pair to its entry, an unbaked closed pair to CPU batch with its label, a numerical pair to CPU batch with its label; control: an unbaked pair returning a refusal fails.
- `cargo test -p engine round_trip_complete` — every registered row with an inverse, closed or numerical, has a round-trip case, a read-back of its Holds column and a named mutation control that fires on that row; forward-only rows and combinations classed none need none; controls: a case removed fails, an inverse added with no case fails, a K case with its momentum direction wrong fails.
- `cargo test -p engine primitive_class` — every row has its class; a row declared conserved and exact holds along a short run within the run's drift, at ε = 0, the softened and Newtonian energies kept apart as chart_reference § 2.1 defines them; a row declared approximate shows the label; a functional is refused as an axis; controls: a state row declared conserved fails, a functional accepted fails.
- `cargo test -p kernel f32_band_label` — a pixel on the floor that the f32 decode refuses is labelled rounding, and its f64 decode is a system; no f32-accepted pixel fails its f64 check; controls: a band refusal drawn as the edge fails, an accepted non-system fails; plus review: the band's quantity and width in chart_reference § 2.1, approved by the physics reviewer, and, if a number, its proposal with evidence confirmed at the M2 gate.

## Notes
- Split from TASK-M4-33; this is the CPU arm, split from TASK-M4-06, which keeps the GPU edge walk.
- **Build order:** stage 3, after stage 2 (TASK-M2-65).
- Each map has a slope tier (TASK-M2-88 builds the slopes) and a scale; each row's edges declare the kinds allowed and a default (TASK-M2-101 to TASK-M2-105 build the kinds). The lowering label is the fragment route.
- Every chart is evaluated on the CPU, so "CPU batch" reads as the CPU evaluator and no view is labelled CPU-only; a route label is the fragment's, "closed form" or "table".
- The guard against rows naming a binary phase, eccentricity, impact parameter or fixed k goes, and `excluded_primitives` becomes `combination_class` (design § 12): a typed combination with no registered inverse takes the general numerical solve (TASK-M2-73 builds the solve; this task classes and refuses), with three points: (i) the solve distinguishable from a registered numerical inverse, stating the coordinates it solves for, its branch rule, its seams and its convergence per pixel; (ii) the `SizeOnly`, `NoWarpWritten`, `AxisAndHold` and `SameQuantity` refusals still applied to a typed combination; (iii) `NoJointInverse` raised only for a registered `none` row picked as an axis.
