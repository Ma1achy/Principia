# TASK-M2-102 — Clamp in the CPU evaluator, the clamp below the floor included

- **Milestone:** M2
- **Depends on:** TASK-M2-96, TASK-M2-66, TASK-M2-67
- **Reviewers:** code, qa, physics
- **Pitfalls:** none
- **Size:** kernel; the largest of the five; splits at the clamp below the floor if over the limit

## Goal
The clamp kind of chart edge in the CPU evaluator, for every chart's edges that take it.

## References
- `docs/design/principia_chart_reference.md` § "5.4 Past the unit square — each axis's extension type"
- `docs/contracts/principia_chart_decoder_contract.md` § "Part 3 — Charts"

## Deliverables
- The per-edge declarations (each registry row and each shipped chart declares, per edge, the kinds allowed and its default) for the rows that take this kind; the kind applied before `Φ` in TASK-M2-67's evaluator.

## Acceptance tests
- `cargo test -p engine edge_clamp` — clamp: equal bitwise to the inverse-encode contract's nearest-valid-point projection where it projects (every pixel of the warped energy charts; under the linear option and on `Φ_θ,L_z`, the pixels with `K* > 0`, or `K* < 0` with `L_z = 0`), to the clamp rule on the rest (`K* ≤ 0` with `L_z ≠ 0`: the rigid rotation at the pixel's own spin), and to the clamped chart point elsewhere; control: the clamp arm swapped for blank must fail. The physics reviewer's conditions: (1) the clamp arm selects `a = 0` directly, takes no sheet input, and its momenta are bitwise the existing infeasible arm's at f32 and f64 (controls that must fail: a rest-start clamp, and a fixed-`E` horizontal clamp); (2) chart_reference § 2.2's three checks to machine precision on clamped pixels; (3) the `L_z = 0` column decodes to `p = 0`, equal to the contract's apex projection, and the decoded `sign(L_z)` matches the pixel's own through lookup's zero band; (4) membership decided on the computed `K*`'s sign together with the existing exact test, one branch per input at each precision and on each backend; (5) under a tilt that moves the shape a clamped pixel equals the construction at its own configuration (control: the window centre's configuration fails); (6) the Inspector and hover show the drawn system's own `E' = U + L_z²/2I` and its class with a "clamped to the floor" flag, the debug view shows the clamp kind, clamped pixels stay out of `energy::count`, and the test output reports the share of clamped pixels with `E' ≥ 0`; (7) a click or re-centre on a clamped pixel never locks the drawn `E ≥ 0` system while showing the row's `E < 0`, and the lock is refused there. The seam along `E = U` is shown in the debug kind map; no pixel is averaged across sheets; a pixel whose `L_z²` has no finite float at the chart's precision stays not a system; under a tilt in linear mode, on `(ν, K)` and `Φ_θ,K` at a tilted held `L_z` the cells with `K < L_z²/2I` take the clamp below the floor at the pixel's own `L_z`, and on `Φ_θ,L_z` the cells at a tilted held `K ≤ 0` the clamp below the floor, each a system, integrated, out of the count (control: the cell refused, blank, as TASK-M2-52 built it, must fail).

## Notes
- Acceptance follows the addendum (`plan/charts/m2-chart-addendum-extensions-axes.md`) § C item 3, the clause that names this kind, with that kind's control. The plan documents are under `plan/charts/`; the lines above carry what they say.
- Split from the addendum's per-edge extensions in the CPU evaluator and the count (§ C item 3) by the declared kinds, every chart's edges being built now. The per-edge declarations go with each kind's own task; the view state's override, blank's two controls and the debug view's per-pixel kind go with TASK-M2-105.
- Each edge's default is: the mass simplex saturates, and the owner sees each row rendered at the M2 gate (screenshots, row by row); any change they ask for comes in the gate's fix pass. Which mechanism a row uses where the rule leaves a choice is physics review's call. Time before zero shows the starting state; the backward run comes later.
- Condition (6)'s Inspector and hover display, and condition (7)'s click, are checked here as engine functions; where a condition needs the real GUI it is confirmed again by the GUI task that shows it, and the condition is not met until then.
- The tilted linear-mode arm is rebuilt here: a tilted linear-mode cell with `K < L_z²/2I` takes its edge's declared kind, not TASK-M2-52's refusal. This task's qa may update `crates/kernel/tests/chart_tilt.rs` and `crates/kernel/tests/qa_TASK-M2-52.rs` where they pin the refusal, an exception to the qa-file rules; the PR lists each `M` with that reason.
- Condition (5) and the clamp definitions stand; a clamp whose pixels show systems the primary range doesn't compute (condition (5)'s per-pixel tilt among them) is its own system, on the sim key.
