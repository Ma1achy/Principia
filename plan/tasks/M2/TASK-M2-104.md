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
- The per-edge declarations (each registry row and each shipped chart declares, per edge, the kinds allowed and its default) for the rows that take this kind; the kind applied before `Φ` in TASK-M2-67's evaluator, in R-407's order.

## Acceptance tests
- `cargo test -p engine edge_wrap` — periodic: `s` and `s + 1` equal bitwise; pole-crossing as today; control: the periodic arm swapped for blank must fail; repeat map (the exponential map past `r = π`): untilted, a pixel at `(r, ê)` with `π < r < 2π` and the point `(2π − r, −ê)` decode to the same system bitwise and only the latter is counted; tilted, the repeat is applied at stored angles with `N_a = N_b = 0` (τ₁ = τ₂ = 0, and Tip as sheet at τ₁ = 108°, τ₂ = 144°, m = 180°) and not at τ₂ = 30° (τ₁ = 0), where both pixels are counted, each its own system; at τ₂ = 30° a pixel past `r = π` on the level line through `n₀`, whose computed `d` equals its image point's exactly, is a repeat and not counted (`+0` equal to `−0`); controls, each must fail: `N_a = N_b = 0` tested on computed floating-point values (it drops the map at m = 180°), the repeat kept at τ₂ = 30° (it undercounts), and `d` compared with a tolerance (it folds pixels off the level line); inside `[0,1]²` every chart bitwise unchanged (REQ-CHART-058's sweep still 0).

## Notes
- Entered 11 Nov 2026 as N14d of the re-plan's addendum (`plan/charts/m2-chart-addendum-extensions-axes.md`) (applied per R-369: task scoping); its acceptance is the clause of the addendum's § C item 3 that names its kind, with that kind's control and "inside `[0,1]²` every chart bitwise unchanged". The plan documents are under `plan/charts/`; the lines above carry what they say.
- **Entered, not released.** R-923 (integrator work before charts, for now) holds the chart tasks TASK-M2-57 to TASK-M2-85, TASK-M2-82 excepted, and allows no new chart task meanwhile. Entering this task in `plan/tasks.yaml` does not lift the hold: it is a chart task, entered held, and it is not dispatched until the owner lifts R-923's hold.
- *13 Nov 2026 (R-987, the owner's message of 12 Nov 2026):* R-923 is lifted when the pull request porting the owner's answers to RQ-797 to RQ-806 merges; from then this task is dispatched as its dependencies allow, integrator (M3) tasks keeping priority for agent slots, unless it is tied to a question the owner hasn't answered, when it waits for that ruling.
- *14 Nov 2026 (R-1015, the owner's direction of that day):* R-987's "integrator (M3) tasks keep priority over chart tasks for agent slots" no longer applies: M2 and M3 tasks share agent slots equally, the tasks that unblock the most others first within each milestone; the rest of the line above stands.
- Split from N14 (the addendum § C item 3, per-edge extensions in the CPU evaluator and the count) by the kinds R-932 declares, every chart's edges being built now (applied per R-369: task scoping). The per-edge declarations go with each kind's own task; the view state's override, blank's two controls and the debug view's per-pixel kind go with TASK-M2-105.
- A row whose default is still open under RQ-779 (each edge's default kind) is built to R-932's rule as R-941 says: the mass simplex saturates, and the owner confirms the rest by eye when the charts render. Which mechanism a row uses where the rule leaves a choice is physics review's call. Time before zero shows the starting state; the backward run comes later.
- *11 Nov 2026 (the physics review of PR #482, review 5852979675, P3):* gains TASK-M2-95 (the extension kinds in the contracts) in Depends on. This task builds the per-edge declarations for the rows that take its kind, and which edges take a kind, its band and its place in R-408's order are TASK-M2-95's per-edge table, physics-reviewed under R-407's clause 3; the addendum orders N12, then N13, then N14. Unfold and clamp reach TASK-M2-95 through TASK-M2-96; this kind did not. *Was (Depends on):* "TASK-M2-66, TASK-M2-67".
- *15 Nov 2026 (TASK-M2-95; qa review 5911919550 of PR #546, F2):* the exponential map's repeat past `r = π`, untilted and tilted, is built and tested here (REQ-CHART-207; chart_reference §5.4, "The repeat past `r = π` on a tilted view"). This task's qa may update `crates/kernel/tests/exp_map_system_image.rs` and `crates/kernel/tests/qa_TASK-M2-28.rs` where they pin R-503's "domain's end" past `r = π`, an exception to the qa-file rules forced by R-932 (applied per R-369: task scoping); the PR lists each `M` with that reason.
  *Was (acceptance):* "`cargo test -p engine edge_wrap` — periodic: `s` and `s + 1` equal bitwise; pole-crossing as today; control: the periodic arm swapped for blank must fail; inside `[0,1]²` every chart bitwise unchanged (REQ-CHART-058's sweep still 0)."
- *17 Nov 2026 (R-1033, the review queue decided and closed; logged in `plan/DECISIONS-LOG.md`):* RQ-779 decided by its recommendation, option (a), as R-941 constrains it: each edge's default is R-932's rule 2, the mass simplex saturating; the owner sees each row rendered at the M2 gate (N14's screenshots, row by row), and any change they ask for comes in the gate's fix pass. *Was:* "the owner confirms the rest by eye when the charts render", the entry open.
