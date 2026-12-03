# TASK-M2-101 — Unfold in the CPU evaluator: past a fold the chart shows its second sheet

- **Milestone:** M2
- **Depends on:** TASK-M2-96, TASK-M2-66, TASK-M2-67
- **Reviewers:** code, qa, physics
- **Pitfalls:** none
- **Size:** kernel; one kind

## Goal
The unfold kind of chart edge in the CPU evaluator, for every chart's edges that take it.

## References
- `docs/design/principia_chart_reference.md` § "5.4 Past the unit square — each axis's extension type"
- `docs/contracts/principia_chart_decoder_contract.md` § "Part 3 — Charts"

## Deliverables
- The per-edge declarations (each registry row and each shipped chart declares, per edge, the kinds allowed and its default) for the rows that take this kind; the kind applied before `Φ` in TASK-M2-67's evaluator.

## Acceptance tests
- `cargo test -p engine edge_unfold` — unfold: samples past each edge that declares it, `s = 1 + δ` equal to sheet 2 at `1 − δ` bitwise; control: the unfold arm swapped for blank must fail; under a tilt in linear mode, on `Φ_θ,L_z` at a tilted held `K` the cells with `|L_z|` past `√(2IK)` show the unfold's sheet 2 (control: the cell refused, blank, as TASK-M2-52 built it, must fail); the period: on the warped `(L_z, E)` chart, untilted and tilted toward a mass logit at τ₂ = 30° alone (`N_a = 0`) and under Tip as sheet at τ₁ = 108°, τ₂ = 144° (m = 180°), with dyadic `s` (so `(s + 2) − 2 == s`) the pixel at `(s + 2, t)` resolves to the canonical system of `(s, t)`, the resolved system compared bitwise, and only the one inside `s ∈ [−½, 3/2)` is counted; at τ₁ = 30° alone (`N_a ≠ 0`) both are counted, each its own system, their `d` differing; on `Φ_θ,L_z` (its tilt target the held `K`; `K₀` and the window chosen so the tested pixels keep `K > 0`, so the clamp below the floor masks no arm, and `u` inside `θ`'s span, so `θ`'s edge masks none either), at τ₁ = 0, τ₂ = 30° (`N_b ≠ 0`) the pixels at `(u, v)` and `(u, v + 2/λ_L)` are both counted, each its own system, their `d` differing, and at τ₁ = 30° alone (`N_b = 0`, `N_a ≠ 0`), with dyadic `λ_L` (1 or ½) and dyadic `v`, the pixel at `(u, v + 2/λ_L)` resolves to the canonical system of `(u, v)`, compared bitwise, and only one is counted; MixedEnergy's lone `L_z` axis (its vertical axis, the `b` position) at a held `K > 0`, tilted toward a mass logit (its held `K` is not a tilt target in M2, TASK-M8-48), both counted at τ₂ = 30° and a repeat at τ₁ = 30° alone (so a rule keyed on the chart type rather than the axis's position fails); at a tiny non-zero stored `N_⊥` whose move rounds away, a pixel whose computed `d` equals its canonical pixel's exactly is a repeat, not counted (`+0` equal to `−0`), the arm first asserting its precondition (stored `N_⊥ != 0`, and the two computed `d` bitwise equal); controls, each must fail: the unfolded axis's component tested on computed floats (it drops the repeat at m = 180°), run at a pixel where the `d` computed with the computed `N_⊥` differs bitwise between `(s, t)` and `(s + 2, t)`, asserted before the control's own assertion, so the exact-`d` tie cannot put the repeat back, the repeat kept at τ₁ = 30° (it undercounts and shows another system's results), the exact-`d` tie dropped (it counts one system twice), and, wherever the test reaches opposite-signed zero `d`, a bitwise `d` compare that tells `+0` from `−0`.

## Notes
- Acceptance follows the addendum (`plan/charts/m2-chart-addendum-extensions-axes.md`) § C item 3, the clause that names this kind, with that kind's control. The plan documents are under `plan/charts/`; the lines above carry what they say.
- Split from the addendum's per-edge extensions in the CPU evaluator and the count (§ C item 3) by the declared kinds, every chart's edges being built now. The per-edge declarations go with each kind's own task; the view state's override, blank's two controls and the debug view's per-pixel kind go with TASK-M2-105.
- Each edge's default is: the mass simplex saturates, and the owner sees each row rendered at the M2 gate (screenshots, row by row); any change they ask for comes in the gate's fix pass. Which mechanism a row uses where the rule leaves a choice is physics review's call. Time before zero shows the starting state; the backward run comes later.
- The tilted linear-mode arm is rebuilt here: a tilted linear-mode cell with `K < L_z²/2I` takes its edge's declared kind, not TASK-M2-52's refusal. This task's qa may update `crates/kernel/tests/chart_tilt.rs` and `crates/kernel/tests/qa_TASK-M2-52.rs` where they pin the refusal, and `crates/kernel/tests/qa_TASK-M2-39.rs` where it pins the refusal past a warped `L_z`'s `s` edges under Tip as sheet, an exception to the qa-file rules; the PR lists each `M` with that reason.
- The unfold's period repeat on a tilted view holds only where `N_a = 0`, otherwise each pixel is its own system, counted (chart_reference §5.4, "The unfold's period on a tilted view"); its arm is in the acceptance line. The period repeat tests the unfolded axis's component `N_⊥` (`N_a` on the invariant charts, `N_b` on `Φ_θ,L_z`, a lone `L_z` axis by position); the m = 180° control runs at a pixel where the computed `d` differs bitwise across the period, asserted first; the tie arm asserts its precondition; the `Φ_θ,L_z` arms keep `u` inside `θ`'s span.
