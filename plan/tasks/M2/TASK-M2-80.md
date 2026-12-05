# TASK-M2-80 — Points of interest's maths: the signed point, the nearest chart point, the off-slice distance and the near-match

- **Milestone:** M2
- **Depends on:** TASK-M2-66, TASK-M2-57, TASK-M2-65, TASK-M2-99
- **Reviewers:** code, qa, physics, gui
- **Pitfalls:** none
- **Size:** ~300 lines, the tests included

## Goal
The maths of points of interest as engine functions: the signed point, whether a chart or a path frame passes through it within the lock's tolerance, the nearest chart point and the off-slice distance, and the "similar systems" match, with their definitions and the near-match tolerance's calibration. The stars and overlays stay TASK-M8-126's, drawn from these.

## References
- `docs/design/principia_chart_composition.md` § "10.5 Points of interest"

## Deliverables
- The definitions left unstated, written into chart_composition § 10.5 under physics review.
- `crates/engine`: the point stored as a signed state, off the sim key; the pass-through test, nearest point, off-slice distance and near-match.
- The near-match tolerance's proposal, with its evidence, its criterion written first, set by measurement.

## Acceptance tests
- `cargo test -p engine points_of_interest_maths` — a point lying in the chart is found at the pixel that decodes to it, within the lock's tolerance, with its off-slice distance; a point off the chart gets the nearest chart point and its distance; a one-property match passes through the point's pixel; across a morph's frames the match is consistent, mid-morph found to pixel resolution; saving a point changes no sim key, payload or statistic; controls: a point one pixel off fails, another property's value fails to pass through it, a point in the sim key fails.
- Review: chart_composition § 10.5 states each definition: the nearest chart point, the off-slice metric, the near-match measure, marks on a frame with no inverse, the state group holding the points, and the gauge of the property values and the off-slice distance, mirror not quotiented; the physics reviewer approved.
- Review: the proposal gives the tolerance and its evidence (how many pixels match at it on a stated set of charts and points, against one tighter and one looser value).
- `cargo test -p engine points_of_interest_maths` also: the nearest chart point and the off-slice distance are `place`'s point and residual (TASK-M2-99); mid-morph the point is found to the lock's tolerance, **on the condition that physics review confirms; otherwise the test asserts "to pixel resolution"**.

## Notes
- Split from TASK-M8-126; TASK-M8-126 keeps the drawing.
- TASK-M2-57 is in Depends on because a point's signed state on the latent chart needs the full-circle `β`.
- **Build order:** stage 3.
- The nearest chart point and the off-slice distance are `place`'s (TASK-M2-99, a dependency); how marks are found on a path frame with no inverse is defined by chart_composition § 10.6. Mid-morph marks meet the lock's tolerance, conditional on physics review: not settled until the physics reviewer confirms; if they disagree it goes to the owner as a queue entry.
