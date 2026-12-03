# TASK-M2-98 — Computed axes, the maths: terms, name, ticks and marks from the window; the dual ruler in a blend

- **Milestone:** M2
- **Depends on:** TASK-M2-61, TASK-M2-90, TASK-M2-101, TASK-M2-102, TASK-M2-103, TASK-M2-104
- **Reviewers:** code, qa, physics
- **Pitfalls:** none
- **Size:** engine; splits by its seven tests if over the limit

## Goal
The axes computed from the window, non-visual, in the engine, on the CPU: in a blend a dual ruler, one axis line with the starting chart's real ticks on one side and the target chart's on the other, each fading with its share; on a tilt or rotation within one chart, one number in window units; never a summed number, every true value on hover. No small term is dropped from a name, and the computed axis is the primary scale on every chart and frame. It sits beside TASK-M2-81 (path re-timing and alignment); TASK-M8-130 draws it.

## References
- `docs/design/principia_lines.md` § "8b. Axes"
- `docs/design/principia_lines.md` § "12. Tests (each with an arm that can fail)"
- `docs/design/principia_chart_composition.md` § "17.5 A frame: valid, reproducible, recorded"

## Deliverables
- In `crates/engine`: a function from the window `(c, Q)`, the chart or blend and its share, each coordinate's scale (R-935, under RQ-762 (a)) and the edges' kinds, to, per screen edge: the terms (coordinate, coefficient, sign), the name, the value along the edge, the tick positions and values, and the marks (a wrap's seam, an unfold's fold, a clamp's constant run, a saturated stretch).
- The proposal for REQ-CHART-198, with its evidence; never a value chosen in the PR.
- The measurement's report.

## Acceptance tests
- `cargo test -p engine computed_axes` — seven tests, each with a control: (1) ends exact: at a morph's `s = 0` and `1`, selected by REQ-CHART-113's exact comparison, the name and every tick value bitwise the unblended chart's (control: the arithmetic blend at `s = 1`, which differs on some pairs); (2) linear coordinates: the chart's own coordinate, evaluated by the CPU evaluator at each tick's screen position, equals the tick's round value within 4 ulps of `max(1, |v|)` (control: ticks offset by one pixel); (3) warped and per-pixel quantities (`E` on `InvariantLE` under a tilt, R-471 E3): ticks placed by lines § 8b's solve, the residual within REQ-CHART-198's tolerance, and this test waits for that value (control: placement linear in `t`); (4) navigation: a pan moves each linear coordinate's tick values by the pan's component along it, a zoom by 2 halves the spacing, a rotation and a tilt under either R-474 map give the terms of `Q`'s columns; (5) marks: a seam where the value crosses a period, a fold at `L_z = ±L_max`, a clamp run of constant values, a saturated stretch only where REQ-CHART-088's tolerance or R-599's judgement puts it, never a hand-picked point (control: each mark suppressed is detected); (6) exactness on a mixed axis: a contour of the axis's own expression lies on its major ticks (lines § 12; control `h + 0.001`); (7) terms: with no drop, the named shares sum to 1. Measurement, criterion written before any run: over a 64-frame morph from the shape sphere's exponential map to `InvariantLE` and a tilt swept 0° to 90° in 1° steps under each R-474 map, the terms per edge and the longest name in characters, reported only (it informs TASK-M8-130's layout).
- Proposal: the proposal gives the tick-placement solve's tolerance and its evidence; checked by the physics reviewer; confirmed by the owner; recorded in decisions.md; never a value chosen in the PR.

## Notes
- Entered 11 Nov 2026 as N16 of the re-plan's addendum (`plan/charts/m2-chart-addendum-extensions-axes.md`) (applied per R-369: task scoping); its acceptance is the addendum's § C item 5 and its answers section's N16 bullet; its tick tolerance a calibration. The plan documents are under `plan/charts/`; the lines above carry what they say.
- **Entered, not released.** R-923 (integrator work before charts, for now) holds the chart tasks TASK-M2-57 to TASK-M2-85, TASK-M2-82 excepted, and allows no new chart task meanwhile. Entering this task in `plan/tasks.yaml` does not lift the hold: it is a chart task, entered held, and it is not dispatched until the owner lifts R-923's hold.
- *13 Nov 2026 (R-987, the owner's message of 12 Nov 2026):* R-923 is lifted when the pull request porting the owner's answers to RQ-797 to RQ-806 merges; from then this task is dispatched as its dependencies allow, integrator (M3) tasks keeping priority for agent slots, unless it is tied to a question the owner hasn't answered, when it waits for that ruling.
- *14 Nov 2026 (R-1015, the owner's direction of that day):* R-987's "integrator (M3) tasks keep priority over chart tasks for agent slots" no longer applies: M2 and M3 tasks share agent slots equally, the tasks that unblock the most others first within each milestone; the rest of the line above stands.
- Test (3) waits for REQ-CHART-198; the other six do not.
