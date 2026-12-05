# TASK-M2-105 — The edge kinds' count, navigation stop and sim key: `energy::count`, the view state's override, blank's controls

- **Milestone:** M2
- **Depends on:** TASK-M2-101, TASK-M2-102, TASK-M2-103, TASK-M2-104, TASK-M2-38
- **Reviewers:** code, qa, physics
- **Pitfalls:** none
- **Size:** engine; three parts, one commit each

## Goal
What the edge kinds change outside the evaluator's arms: the count (an unfold sheet is counted, a clamped pixel is not, a saturated pixel only where its system isn't shown inside the square), the navigation stop (the view's centre may cross onto an unfold sheet and stops at a clamped or saturated area) and the sim key (the per-edge choice lives in the registry row and, as an override, in the view state; a re-addressing kind is off the sim key, a kind that shows new systems on it).

## References
- `docs/design/principia_chart_reference.md` § "5.4 Past the unit square — each axis's extension type"
- `docs/contracts/principia_chart_decoder_contract.md` § "Part 3 — Charts"

## Deliverables
- `energy::count` extended to the kinds.
- The navigation stop: TASK-M2-38's fuzz extended, `validate` sheet-aware.
- The view state's override of an edge's kind, and the sim key.
- Blank, with its two controls; the debug view's per-pixel kind.

## Acceptance tests
- `cargo test -p engine edge_kinds_count_nav_key` — `energy::count` extended to the kinds (an unfold sheet is counted, a clamped pixel is not, a saturated pixel only where its system isn't shown inside the square); the navigation stop (TASK-M2-38's fuzz extended: no edit leaves the centre on a clamped or saturated pixel; a pan across the fold lands on sheet 2 with `validate` passing); the view state's override, and the sim key (switching a re-addressing kind requests no new quad); blank, with its own two controls, each of which must fail: its arm swapped for clamp (a pixel past a blank edge drawn as a system), and a blank pixel counted by `energy::count`; layer 2 past an edge: on the δm strip with an asymmetric target an affine pixel past `θ = π/4`, and at `v = ½` a pixel past `θ = 0` (`ν > 1`), are counted systems, not forbidden, while the same states entered through lookup are refused or projected (lookup's layer 2, and encode's fold); control: `in_fold` (`θ ∈ (0, π/4]`) or `ν ∈ (0,1)` applied to the drawn pixel, which forbids it, must fail; the debug view's per-pixel kind.

## Notes
- Acceptance follows the addendum (`plan/charts/m2-chart-addendum-extensions-axes.md`) § C item 3: `energy::count` extended to the kinds, the navigation stop, the sim key. The plan documents are under `plan/charts/`; the lines above carry what they say.
- Split from the addendum's per-edge extensions in the CPU evaluator and the count (§ C item 3) by the declared kinds, every chart's edges being built now. The per-edge declarations go with each kind's own task; the view state's override, blank's two controls and the debug view's per-pixel kind go with TASK-M2-105.
- Each edge's default is: the mass simplex saturates, and the owner sees each row rendered at the M2 gate (screenshots, row by row); any change they ask for comes in the gate's fix pass. Which mechanism a row uses where the rule leaves a choice is physics review's call. Time before zero shows the starting state; the backward run comes later.
- TASK-M2-38 (the generic navigation stop) is built and is not rewritten: its fuzz is extended and `validate` made sheet-aware here.
- The drawn-side arm of layer 2 past an edge is in the acceptance line (decoder contract Part 3, step 3: the acute angle's `θ ≤ π/4` and the Burrau `ν ∈ (0,1)` read as the chart's range past an edge, binding lookup and lock).
- The sim-key and request-set arms: a clamp re-addresses off the sim key only where every pixel shows a system the primary range's samples compute (the Euclid plane's `m`; a time axis before 0), and every other clamp is on the sim key, switching it to blank dropping the clamped area's quads from the request set. This task writes, under physics review, each registry row's per-edge declaration of whether its clamp is a repeat (a definition).
