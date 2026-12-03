# TASK-M2-104 — Wrap in the CPU evaluator: periodic and pole-crossing edges

- **Milestone:** M2
- **Depends on:** TASK-M2-95, TASK-M2-66, TASK-M2-67
- **Reviewers:** code, qa, physics
- **Pitfalls:** none
- **Size:** kernel; small

## Goal
The wrap kind of chart edge in the CPU evaluator, for every chart's edges that take it.

## References
- `docs/design/principia_chart_reference.md` § "5.4 Past the unit square — each axis's extension type"
- `docs/contracts/principia_chart_decoder_contract.md` § "Part 3 — Charts"
- `docs/design/principia_chart_reference.md` § "3.3 The chart map"

## Deliverables
- The per-edge declarations (each registry row and each shipped chart declares, per edge, the kinds allowed and its default) for the rows that take this kind; the kind applied before `Φ` in TASK-M2-67's evaluator.

## Acceptance tests
- `cargo test -p engine edge_wrap` — periodic: `s` and `s + 1` equal bitwise; control: the periodic arm swapped for blank must fail; repeat map (the exponential map past `r = π`): untilted, a pixel at `(r, ê)` with `π < r < 2π` and the point `(2π − r, −ê)` decode to the same system bitwise and only the latter is counted; tilted, the repeat is applied at stored angles with `N_a = N_b = 0` (τ₁ = τ₂ = 0, and Tip as sheet at τ₁ = 108°, τ₂ = 144°, m = 180°) and not at τ₂ = 30° (τ₁ = 0), where both pixels are counted, each its own system; at τ₂ = 30° a pixel past `r = π` on the level line through `n₀`, whose computed `d` equals its image point's exactly, is a repeat and not counted (`+0` equal to `−0`); controls, each must fail: `N_a = N_b = 0` tested on computed floating-point values (it drops the map at m = 180°), the repeat kept at τ₂ = 30° (it undercounts), and `d` compared with a tolerance (it folds pixels off the level line).

## Notes
- Acceptance follows the addendum (`plan/charts/m2-chart-addendum-extensions-axes.md`) § C item 3, the clause that names this kind, with that kind's control. The plan documents are under `plan/charts/`; the lines above carry what they say.
- Split from the addendum's per-edge extensions in the CPU evaluator and the count (§ C item 3) by the declared kinds, every chart's edges being built now. The per-edge declarations go with each kind's own task; the view state's override, blank's two controls and the debug view's per-pixel kind go with TASK-M2-105.
- Each edge's default is: the mass simplex saturates, and the owner sees each row rendered at the M2 gate (screenshots, row by row); any change they ask for comes in the gate's fix pass. Which mechanism a row uses where the rule leaves a choice is physics review's call. Time before zero shows the starting state; the backward run comes later.
- This task depends on TASK-M2-95 (the extension kinds in the contracts). It builds the per-edge declarations for the rows that take its kind; which edges take a kind, its band and its place in the order are TASK-M2-95's per-edge table, physics-reviewed; the addendum orders N12, then N13, then N14. Unfold and clamp reach TASK-M2-95 through TASK-M2-96; this kind does not.
- The exponential map's repeat past `r = π`, untilted and tilted, is built and tested here (chart_reference §5.4, "The repeat past `r = π` on a tilted view"). This task's qa may update `crates/kernel/tests/exp_map_system_image.rs` and `crates/kernel/tests/qa_TASK-M2-28.rs` where they pin the "domain's end" rule past `r = π`, an exception to the qa-file rules; the PR lists each `M` with that reason.
