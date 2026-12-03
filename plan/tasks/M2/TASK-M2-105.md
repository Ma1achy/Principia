# TASK-M2-105 — The edge kinds' count, navigation stop and sim key: `energy::count`, the view state's override, blank's controls

- **Milestone:** M2
- **Depends on:** TASK-M2-101, TASK-M2-102, TASK-M2-103, TASK-M2-104, TASK-M2-38
- **Reviewers:** code, qa, physics
- **Pitfalls:** none
- **Size:** engine; three parts, one commit each

## Goal
What the edge kinds change outside the evaluator's arms: the count (R-932, under RQ-773 (a): an unfold sheet is counted, a clamped pixel is not, a saturated pixel only where its system isn't shown inside the square), the navigation stop (R-942, under RQ-781 (a): the view's centre may cross onto an unfold sheet and stops at a clamped or saturated area) and the sim key (R-942, under RQ-775 (a): the per-edge choice lives in the registry row and, as an override, in the view state; a re-addressing kind is off the sim key, a kind that shows new systems on it).

## References
- `docs/design/principia_chart_reference.md` § "5.4 Past the unit square — each axis's extension type"
- `docs/contracts/principia_chart_decoder_contract.md` § "Part 3 — Charts"

## Deliverables
- `energy::count` extended to the kinds.
- The navigation stop: TASK-M2-38's fuzz extended, `validate` sheet-aware.
- The view state's override of an edge's kind, and the sim key.
- Blank as today, with its two controls; the debug view's per-pixel kind.

## Acceptance tests
- `cargo test -p engine edge_kinds_count_nav_key` — `energy::count` extended per R-932; the navigation stop (TASK-M2-38's fuzz extended: no edit leaves the centre on a clamped or saturated pixel; a pan across the fold lands on sheet 2 with `validate` passing); the view state's override, and the sim key (switching a re-addressing kind requests no new quad); blank as today, with its own two controls, each of which must fail: its arm swapped for clamp (a pixel past a blank edge drawn as a system), and a blank pixel counted by `energy::count`; layer 2 past an edge: on the δm strip with an asymmetric target an affine pixel past `θ = π/4`, and at `v = ½` a pixel past `θ = 0` (`ν > 1`), are counted systems, not forbidden, while the same states entered through lookup are refused or projected (lookup's layer 2, and encode's fold, REQ-ENC-022); control: `in_fold` (`θ ∈ (0, π/4]`) or `ν ∈ (0,1)` applied to the drawn pixel, which forbids it, must fail; the debug view's per-pixel kind; inside `[0,1]²` every chart bitwise unchanged (REQ-CHART-058's sweep still 0).

## Notes
- Entered 11 Nov 2026 as N14e of the re-plan's addendum (`plan/charts/m2-chart-addendum-extensions-axes.md`) (applied per R-369: task scoping); its acceptance is the addendum's § C item 3: "`energy::count` extended per RQ-773"; "the navigation stop per RQ-781"; "the sim key per RQ-775". The plan documents are under `plan/charts/`; the lines above carry what they say.
- **Entered, not released.** R-923 (integrator work before charts, for now) holds the chart tasks TASK-M2-57 to TASK-M2-85, TASK-M2-82 excepted, and allows no new chart task meanwhile. Entering this task in `plan/tasks.yaml` does not lift the hold: it is a chart task, entered held, and it is not dispatched until the owner lifts R-923's hold.
- *13 Nov 2026 (R-987, the owner's message of 12 Nov 2026):* R-923 is lifted when the pull request porting the owner's answers to RQ-797 to RQ-806 merges; from then this task is dispatched as its dependencies allow, integrator (M3) tasks keeping priority for agent slots, unless it is tied to a question the owner hasn't answered, when it waits for that ruling.
- *14 Nov 2026 (R-1015, the owner's direction of that day):* R-987's "integrator (M3) tasks keep priority over chart tasks for agent slots" no longer applies: M2 and M3 tasks share agent slots equally, the tasks that unblock the most others first within each milestone; the rest of the line above stands.
- Split from N14 (the addendum § C item 3, per-edge extensions in the CPU evaluator and the count) by the kinds R-932 declares, every chart's edges being built now (applied per R-369: task scoping). The per-edge declarations go with each kind's own task; the view state's override, blank's two controls and the debug view's per-pixel kind go with TASK-M2-105.
- A row whose default is still open under RQ-779 (each edge's default kind) is built to R-932's rule as R-941 says: the mass simplex saturates, and the owner confirms the rest by eye when the charts render. Which mechanism a row uses where the rule leaves a choice is physics review's call. Time before zero shows the starting state; the backward run comes later.
- TASK-M2-38 (the generic navigation stop) is built and is not rewritten: its fuzz is extended and `validate` made sheet-aware here.
- *15 Nov 2026 (TASK-M2-95; qa review 5911919550 of PR #546, F3; physics review 5911915550):* the drawn-side arm of layer 2 past an edge joins (decoder contract Part 3, step 3: the acute angle's `θ ≤ π/4` and the Burrau `ν ∈ (0,1)` read as the chart's range past an edge, binding lookup and lock).
  *Was (acceptance):* "`cargo test -p engine edge_kinds_count_nav_key` — `energy::count` extended per R-932; the navigation stop (TASK-M2-38's fuzz extended: no edit leaves the centre on a clamped or saturated pixel; a pan across the fold lands on sheet 2 with `validate` passing); the view state's override, and the sim key (switching a re-addressing kind requests no new quad); blank as today, with its own two controls, each of which must fail: its arm swapped for clamp (a pixel past a blank edge drawn as a system), and a blank pixel counted by `energy::count`; the debug view's per-pixel kind; inside `[0,1]²` every chart bitwise unchanged (REQ-CHART-058's sweep still 0)."
- *17 Nov 2026 (R-1025, RQ-828 (c)):* the sim-key and request-set arms follow the split: a clamp re-addresses off the
  sim key only where every pixel shows a system the primary range's samples compute (the Euclid plane's `m`; a time
  axis before 0), and every other clamp is on the sim key, switching it to blank dropping the clamped area's quads from
  the request set. This task writes, under physics review, each registry row's per-edge declaration of whether its clamp
  is a repeat (a definition under R-72), and its acceptance reads REQ-CHART-208's verify as R-1025 restates it. RQ-828
  no longer holds this task.
