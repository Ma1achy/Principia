# TASK-M2-80 — Points of interest's maths: the signed point, the nearest chart point, the off-slice distance and the near-match

- **Milestone:** M2
- **Depends on:** TASK-M2-66, TASK-M2-57, TASK-M2-65, TASK-M2-99
- **Reviewers:** code, qa, physics, gui
- **Pitfalls:** none
- **Size:** ~300 lines, the tests included

## Goal
The maths of R-870's points of interest as engine functions: the signed point, whether a chart or a path frame passes through it within the lock's tolerance, the nearest chart point and the off-slice distance, and the "similar systems" match, with their definitions and the near-match tolerance's calibration. The stars and overlays stay TASK-M8-126's, drawn from these.

## References
- `docs/design/principia_chart_composition.md` § "10.5 Points of interest"

## Deliverables
- The definitions R-870 leaves unstated, written into chart_composition § 10.5 under physics review.
- `crates/engine`: the point stored as a signed state, off the sim key; the pass-through test, nearest point, off-slice distance and near-match.
- The near-match tolerance's proposal, with its evidence, its criterion written first, set by measurement (R-649/650).

## Acceptance tests
- `cargo test -p engine points_of_interest_maths` — a point lying in the chart is found at the pixel that decodes to it, within the lock's tolerance, with its off-slice distance; a point off the chart gets the nearest chart point and its distance; a one-property match passes through the point's pixel; across a morph's frames the match is consistent, mid-morph found to pixel resolution; saving a point changes no sim key, payload or statistic; controls: a point one pixel off fails, another property's value fails to pass through it, a point in the sim key fails.
- Review: chart_composition § 10.5 states each definition: the nearest chart point, the off-slice metric, the near-match measure, marks on a frame with no inverse, the state group holding the points, and the gauge of the property values and the off-slice distance, mirror not quotiented; the physics reviewer approved.
- Review: the proposal gives the tolerance and its evidence (how many pixels match at it on a stated set of charts and points, against one tighter and one looser value); recorded in decisions.md.
- *11 Nov 2026:* `cargo test -p engine points_of_interest_maths` — REQ-CHART-172's verify as it now reads: the nearest chart point and the off-slice distance are `place`'s point and residual (TASK-M2-99); mid-morph the point is found to the lock's tolerance under (D), **the condition written in: physics review confirms, else R-899's Q8 (a), "to pixel resolution", is what the test asserts**. The definitions' review reads REQ-GUI-427 as it now reads.

## Notes
- Split from TASK-M8-126 by R-916 (9 Nov 2026); TASK-M8-126 keeps REQ-GUI-426, the drawing.
- TASK-M2-57 is in Depends on because a point's signed state on the latent chart needs the full-circle `β`.
- **Build order:** stage 3.
- *11 Nov 2026 (the re-plan's addition (`plan/charts/m2-chart-replan-addition.md`) § F.4; R-947):* the nearest chart point and the off-slice distance are `place`'s (TASK-M2-99, a new dependency); REQ-GUI-427's "how marks are found on a path frame with no inverse" is defined by chart_composition § 10.6. Mid-morph marks meet the lock's tolerance under (D), applied per R-369 and conditional on physics review: not settled until the physics reviewer confirms; if they disagree it goes to the owner as a queue entry. Where a dated line under Acceptance tests differs from an earlier line for the same requirement, the dated line binds and the earlier one is kept as its *Was*. *Was (Depends on):* "TASK-M2-66, TASK-M2-57, TASK-M2-65".
