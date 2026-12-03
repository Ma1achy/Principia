# TASK-M8-126 — Points of interest: saved signed states, their stars on every chart and path frame, and similar-systems overlays

- **Milestone:** M8
- **Depends on:** TASK-M2-80, TASK-M7-43, TASK-M7-72
- **Reviewers:** code, qa, physics, gui
- **Pitfalls:** none
- **Size:** ~500 lines, the tests included

## Goal
Any pixel's starting state saved as a named point, stored as the signed
state; on every chart and every frame of every path, a filled star where the chart passes through the point exactly,
otherwise a hollow star at the nearest chart point labelled with its off-slice distance; optional "similar systems"
overlays from the primitive registry, by the Tier 1 contour machinery and forward formulas only. Display only, never
scored, distinct from the lock.

## References
- `docs/design/principia_chart_composition.md` § "10.5 Points of interest"
- `docs/design/principia_chart_composition.md` § "10.2 Tier 1 overlays"
- `docs/design/principia_chart_composition.md` § "3. The primitive registry"

## Deliverables
- Points saved from the GUI, named; their marks drawn on every chart and every frame of a path from TASK-M2-80's maths; the similar-systems overlays through TASK-M7-43's and TASK-M7-72's contours.

## Acceptance tests
- `cargo test -p gui points_of_interest` — a point lying in the chart draws a filled star at the pixel that decodes to it, within the lock's tolerance, its off-slice distance shown on it; on a mid-morph frame the marks are labelled "to pixel resolution" and the filter is off; a one-property overlay passes through the star; overlays redraw consistently across a morph's frames (the owner's three tests); a point off the chart draws a hollow star at the nearest chart point labelled with its distance; saving or showing a point changes no sim key, payload or statistic; controls: a star drawn one pixel off fails, an overlay of another property's value fails to pass through the star, a point in the sim key fails.

## Notes
- A point's signed state on the latent chart needs the full-circle `β` (TASK-M2-57).
- **Build order:** stage 3, after stage 2 (TASK-M2-65); its across-a-morph test runs on stage 2's line on blocks. "Exactly" is within the lock's tolerance, the off-slice distance shown; mid-morph marks are to pixel resolution, the filter off, labelled.
- The maths, its definitions and the near-match tolerance are TASK-M2-80's; this task keeps the drawing.
- The marks are `place`'s point and residual (TASK-M2-80, TASK-M2-99); mid-morph they meet the lock's tolerance, with the filter on, conditional on physics review; until it confirms, mid-morph marks are to pixel resolution with the filter off, labelled.
