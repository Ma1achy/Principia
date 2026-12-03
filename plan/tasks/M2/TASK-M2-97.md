# TASK-M2-97 — The backwards table on an extended chart: sheet 1 only, a state looked up as itself and as its time reverse

- **Milestone:** M2
- **Depends on:** TASK-M2-92, TASK-M2-96, TASK-M2-101
- **Reviewers:** code, qa, physics
- **Pitfalls:** none
- **Size:** kernel; no split named

## Goal
TASK-M2-92's backwards table on `InvariantLE` with the spin edges unfolded: the table holds sheet 1 only, and a state is looked up as itself and as its time reverse.

## References
- `docs/design/principia_chart_reference.md` § "2.2 Deterministic momentum construction"

## Deliverables
- TASK-M2-92's construction on `InvariantLE` with the spin edges unfolded, the sheet carried as the goal says.
- The measurement's test and report.

## Acceptance tests
- `cargo test -p engine backwards_table_extended` — on `InvariantLE` with the spin edges unfolded, every forward node of both sheets returns to its own cell or, where cells decode to equal states, to a cell whose state equals its own by M-C's match rule (positions bitwise equal, `==` per component; `‖Δp‖₂ ≤ 10⁻¹²·‖p‖₂`); criterion written before any run: the equal-state cells are the untilted `t = 0` row (every cell the rest start), the fold columns (sheet 2 at `s = 2` equal to sheet 1 at `s = 0`, `s = −1` to `s = 1`) and the period-equivalent cells (the unfold's declared period, 2 in `s` on the warped mapping and the same period in `L_z/L_max(E)` under the linear option, so over `s ∈ [−1, 2]` a cell whose `s` differs from the sampled cell's by a whole number of that period is the same system on the same sheet); a return is correct if it is the sampled cell or a period-equivalent cell; an equal-state return outside the fold cells, the rest row and the period-equivalent cells fails; a mapping whose spin edges declare no unfold has no period, and the rule there is the sampled cell, the rest row and the fold cells alone. Measurement, criterion written before any run: TASK-M2-92's set-up (256 × 256 samples, table 64, scan 16) over `s ∈ [−1, 2]`, at `t = 0` of the run and after it: the wrong share (a worse match than an exhaustive search of the same table) and the round-trip error in cells, measured to the nearest representative, reported separately for pixels within 2 pixels of a fold and for the rest; PASS if the rest's wrong share is at most the same run's figure over the square alone; EXPLAINED DIVERGENCE if worse with a named cause; else UNEXPLAINED. The near-fold share is reported, not judged.

## Notes
- Acceptance follows the addendum (`plan/charts/m2-chart-addendum-extensions-axes.md`) § C item 4. The plan documents are under `plan/charts/`; the lines above carry what they say.
- The table route's accuracy outside a morph is as in TASK-M2-92.
