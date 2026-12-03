# TASK-M2-81 — Path re-timing, alignment and flags

- **Milestone:** M2
- **Depends on:** TASK-M2-58, TASK-M2-60, TASK-M2-55, TASK-M2-57, TASK-M2-66, TASK-M2-67, TASK-M2-68, TASK-M2-69, TASK-M2-70, TASK-M2-71, TASK-M2-72, TASK-M2-73, TASK-M2-74, TASK-M2-75, TASK-M2-76, TASK-M2-77, TASK-M2-78, TASK-M2-79, TASK-M2-80
- **Reviewers:** code, qa, physics
- **Pitfalls:** none
- **Size:** ~700 lines

## Goal
Every arm of the path type (the type is TASK-M2-61's, the line on blocks TASK-M2-65's, export TASK-M8-108's), with tilt and zoom calling their own code, a frame recorded by value: re-timing, alignment and the flags, on the CPU. Export through CPU batch is TASK-M8-108's.

## References
- `docs/design/principia_chart_composition.md` § "17.2 The mechanism"
- `docs/design/principia_chart_composition.md` § "17.3 The constraint: bitwise through the mechanism"
- `docs/design/principia_chart_composition.md` § "17.4 `s = 0` and `s = 1`"
- `docs/design/principia_chart_composition.md` § "17.5 A frame: valid, reproducible, recorded"
- `docs/design/principia_chart_composition.md` § "17.6 Per-axis and pair-map morphs"
- `docs/design/principia_chart_composition.md` § "17.7 Plane to plane"
- `docs/design/principia_chart_composition.md` § "17.9 Path shape and timing"
- `docs/design/principia_chart_composition.md` § "17.10 Without a lock: alignment"
- `docs/design/principia_chart_composition.md` § "17.11 Honesty"
- `docs/design/principia_chart_composition.md` § "17.14 Tests"

## Deliverables
- `crates/engine/src/`: the path type, its arms, the record and the sim key's morph arm.
- CPU batch's path lowering: blocks, the great circle, alignment, re-timing, control charts.
- The planner's row and flag.

## Acceptance tests
- Physics reviewer: the metric on the blended state in the chart reference.
- `cargo test -p engine -- path_gram_flags path_blank_ends path_hold_table path_small_step path_links_morph` — each row and its control, path_small_step's fixture of planes δ = 10⁻¹⁰ apart with `arccos` as its control; across a changed link id the ends are exact and `path_small_step` holds, control: a frame that interpolates the link function itself; no "no tilt or slice" flag.
- `cargo test -p engine path_lower_half_stays` — two views wholly in the open lower hemisphere, whose ends differ at the chart layer, so the arm function returns `Path::Line`, asserted first, keep `n₂ < 0` at every pixel of every frame, ends included; the other arms assert only signed, no mirror taken; mutation: `canon::canonicalise` for the signed form; control: a literal `z` blend.
- `cargo test -p engine path_retime` — spread at most 1.25, pinned ends; control: the table off.
- `cargo test -p engine path_blank_ends`: a pixel blank or tagged at either end is blank for `0 < s < 1`, except per tag, as composition § 17.11's table has it: an end tagged `ENERGY_UNSCALABLE`, `ENERGY_INFEASIBLE` or `INVARIANT_INFEASIBLE` on the arm `K* < L_z²/(2I)` blends, the state blended equal to the one the end chart draws at that pixel, so the frame at `s → 0` converges on the frame at `s = 0`; an end tagged on the arm with no finite `2K*`, `NO_QUALIFYING_SEED` or `M01_TINY`, and a no-state end, stays blank; control: the tagged decode's raw output blended where the end chart draws another state.
- `cargo test -p engine -- path_blank_ends path_small_step` also: `path_small_step` has a fixture across an end's feasibility boundary, where the jump is a declared seam, drawn; undeclared, it fails. A blend's interior pixel whose blended masses dip below `ε_M01` between two valid ends is not blank: it shows the saturated system (TASK-M2-90 builds the hold).

## Notes
- **Build order:** stage 4: its re-timing and alignment; the path type is TASK-M2-61's and its line on blocks TASK-M2-65's. It depends on every stage-3 task.
- This task keeps the non-visual path maths, reviewed by code, qa and physics; the export arm is TASK-M8-108's.
- Its arms are the system blend and window edits. A chart change that changes a link id morphs like any chart change; the rule for link parameters inside one chart stands. A frame carries no "no tilt or slice" flag.
- The tag-by-tag blend in `path_blank_ends` is conditional on physics review: not settled until the physics reviewer confirms; until it does, a pixel blank or tagged at either end is blank for `0 < s < 1`, and a disagreement goes to the owner as a queue entry. The state blended is the one the end chart itself draws, never the tagged decode's raw output where they differ; the spatial jump across an end's feasibility boundary survives at weight `(1 − s)` as a declared, drawn seam with a `path_small_step` fixture.
- Every chart is evaluated on the CPU, so "CPU batch" reads as the CPU evaluator and no view is labelled CPU-only; a route label is the fragment's, "closed form" or "table". The "Export through CPU batch" in the Goal and "CPU batch's path lowering" in the Deliverables stand as written.
