# TASK-M8-131 — Marking clamped and saturated areas: a toggle, off by default

- **Milestone:** M8
- **Depends on:** TASK-M2-102, TASK-M2-103, TASK-M2-105
- **Reviewers:** code, qa, gui, physics
- **Pitfalls:** none
- **Size:** gui; small

## Goal
An Overlays › Chart toggle that marks the pixels the edge kinds class clamped or saturated, off by default.

## References
- `docs/design/principia_chart_reference.md` § "5.4 Past the unit square — each axis's extension type"

## Deliverables
- The toggle in `crates/gui`, off by default, drawn over the field as the forbidden-region overlay is.
- **A screenshot pair for the owner, dim and hatch:** which of the two marks the area isn't set; the task shows the owner both and they choose. Neither is chosen in the PR.

## Acceptance tests
- `cargo test -p gui mark_clamped_saturated` — an Overlays › Chart toggle, off by default, dimming or hatching exactly the pixels TASK-M2-102, TASK-M2-103 and TASK-M2-105 class clamped or saturated, drawn over the field as the forbidden-region overlay is; control: a toggle that also dims a system pixel inside the square fails; the dim and the hatch shown to the owner as a screenshot pair, their choice recorded. No measurement.

## Notes
- Its acceptance follows the re-plan's addendum (`plan/charts/m2-chart-addendum-extensions-axes.md`) § C item 7 and its answers section's N18 bullet: dim or hatch shown to the owner as a pair. The plan documents are under `plan/charts/`; the lines above carry what they say.
- It is visual work, which waits for M2's gate.
- The plan names no milestone for it beyond "after N14 and M2's gate": it is entered in M8 (listed for veto).
