# TASK-M2-83 — Time-axis chart mode's maths, through the trajectory interface

- **Milestone:** M2
- **Depends on:** TASK-M2-81, TASK-M2-82, TASK-M2-66, TASK-M2-91
- **Reviewers:** code, qa, physics
- **Pitfalls:** none
- **Size:** ~400 lines, the tests included

## Goal
Time-axis chart mode's maths, read through the trajectory interface on its exact fixtures: the mode, rows on boundaries, the zoom floor, terminals, jitter, the window, morph rules and the anchor, and what a tilt and a slice mean on a time-axis chart. The column march on the real integrator stays TASK-M8-113's.

## References
- `docs/design/principia_chart_composition.md` § "18.1 Verdict: a chart mode, no fifth axis kind"
- `docs/design/principia_chart_composition.md` § "18.2 Against the core"
- `docs/design/principia_chart_composition.md` § "18.4 Interactions"
- `docs/design/principia_chart_composition.md` § "18.6 Tests"
- `docs/design/principia_chart_composition.md` § "18.3 Stored rows and dense output: the conflict, plainly"
- `docs/design/principia_chart_composition.md` § "18.7 The trajectory interface"

## Deliverables
- `crates/engine/src/time_coordinate.rs`, `crates/engine/src/time_path.rs`: a time-axis chart is a `TimedPlane` with one screen axis at 90° toward time, its rows read through the trajectory interface; the morph's time and the lock's `(IC, t)`.
- The tilt and slice on a time-axis chart written into chart_composition § 18.4 under physics review.

## Acceptance tests
- `cargo test -p engine -- time_rows_on_boundaries time_zoom_floor time_terminal_holds time_jitter_ic_only time_two_axes_refused time_window_frozen time_morph_rules time_anchor` — each with its control, on § 18.7's exact fixtures.
- `cargo test -p engine -- path_lock_round_trip` on a time-axis pair — TASK-M2-65's gate test, lock → morph A → B → tilt → slice → morph back, its time-axis arm: the decode at the pin within the lock's tolerance on every frame of the pinned state where the target holds it, and on a sliding pair of the anchor the slide prescribes at that frame (the stored state at s = 0, B's endpoint being B's nearest point at s = 1 where no cut locus lies on the path, otherwise the followed minimiser, labelled "not nearest" while another point is nearer, and where it ends the last frame where it exists in place of s = 1); the return to `s = 0` bitwise equal to the same tilt and slice applied directly to A about the pin (gating); a time-axis chart to an IC-only chart sliding with no jump, its control the jump; controls as TASK-M2-65's, the lock dropped on a blend segment, a hidden coordinate invented for the blend, a morph restarted from `s = 0`, each failing.
- Review: DEFINITION: § 18.4's tilt and slice on a time-axis chart and the time arm of the path-lock gate written there, approved by the physics reviewer; backed by cargo test -p engine time_anchor and the time-axis pair of the path-lock gate test.
- `cargo test -p engine time_morph_rules` — as chart_composition § 18.6 has it: a time-to-time morph with different windows runs, its ends exact; time to IC-only morphs, and under a lock no jump stays; control: a cut.
- `cargo test -p engine path_lock_centre` on a time-axis chart to an IC-only chart — the time-axis arm of TASK-M2-65's `path_lock_centre`, which TASK-M2-65 can't run before this task builds the time-axis mode: under a lock the anchor slides with no jump, read at the pin, as the sliding anchor prescribes; control: a jump on that pair fails.

## Notes
- Split from TASK-M8-113; TASK-M8-113 keeps `time_column_matches_playhead` and `time_extend_continues`, which read the real march.
- **Build order:** stage 5.
- This task gains the time-axis arm of TASK-M2-65's gate test (`path_lock_round_trip`), which TASK-M2-65, stage 2, can't run before this task, stage 5, builds the time-axis mode; TASK-M2-65's line reads "a time-axis pair once TASK-M2-83 lands". Every pair is still required at the gate.
- Time is a coordinate, a tilt toward time is allowed, and the cut to an IC-only chart is gone; it lands with TASK-M2-91 (time as the last coordinate). `time_morph_rules` is as its line under Acceptance tests has it.
