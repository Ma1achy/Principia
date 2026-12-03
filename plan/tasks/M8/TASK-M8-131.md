# TASK-M8-131 — Marking clamped and saturated areas: a toggle, off by default

- **Milestone:** M8
- **Depends on:** TASK-M2-102, TASK-M2-103, TASK-M2-105
- **Reviewers:** code, qa, gui, physics
- **Pitfalls:** none
- **Size:** gui; small

## Goal
An Overlays › Chart toggle that marks the pixels the edge kinds class clamped or saturated, off by default (R-939, RQ-774 (b)).

## References
- `docs/design/principia_chart_reference.md` § "5.4 Past the unit square — each axis's extension type"

## Deliverables
- The toggle in `crates/gui`, off by default, drawn over the field as R-470's forbidden-region overlay is.
- **A screenshot pair for the owner, dim and hatch:** which of the two marks the area isn't ruled; the task shows the owner both and they choose. Neither is chosen in the PR.

## Acceptance tests
- `cargo test -p gui mark_clamped_saturated` — an Overlays › Chart toggle, off by default, dimming or hatching exactly the pixels TASK-M2-102, TASK-M2-103 and TASK-M2-105 class clamped or saturated, drawn over the field as R-470's forbidden-region overlay is; control: a toggle that also dims a system pixel inside the square fails; the dim and the hatch shown to the owner as a screenshot pair, their choice recorded. No measurement.

## Notes
- Entered 11 Nov 2026 as N18 of the re-plan's addendum (`plan/charts/m2-chart-addendum-extensions-axes.md`) (applied per R-369: task scoping); its acceptance is the addendum's § C item 7 and its answers section's N18 bullet (R-939: dim or hatch shown to the owner as a pair). The plan documents are under `plan/charts/`; the lines above carry what they say.
- **Entered, not released.** R-923 (integrator work before charts, for now) holds the chart tasks TASK-M2-57 to TASK-M2-85, TASK-M2-82 excepted, and allows no new chart task meanwhile. Entering this task in `plan/tasks.yaml` does not lift the hold: it is a chart task, entered held, and it is not dispatched until the owner lifts R-923's hold, and it is visual work, which waits for M2's gate as well.
- *13 Nov 2026 (R-987, the owner's message of 12 Nov 2026):* R-923 is lifted when the pull request porting the owner's answers to RQ-797 to RQ-806 merges; from then this task is dispatched as its dependencies allow, integrator (M3) tasks keeping priority for agent slots, unless it is tied to a question the owner hasn't answered, when it waits for that ruling.
- *14 Nov 2026 (R-1015, the owner's direction of that day):* R-987's "integrator (M3) tasks keep priority over chart tasks for agent slots" no longer applies: M2 and M3 tasks share agent slots equally, the tasks that unblock the most others first within each milestone; the rest of the line above stands.
- The plan names no milestone for it beyond "after N14 and M2's gate": it is entered in M8 (applied per R-369: task scoping, listed for veto).
