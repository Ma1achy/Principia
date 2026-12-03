# TASK-M8-108 — The Sequence's morph segment

- **Milestone:** M8
- **Depends on:** TASK-M2-81, TASK-M8-31, TASK-M8-77, TASK-M8-78, TASK-M8-102, TASK-M8-103, TASK-M8-104, TASK-M8-118, TASK-M8-126, TASK-M7-72
- **Reviewers:** code, qa, gui, physics, perf
- **Pitfalls:** none
- **Size:** ~250 lines

## Goal
A chart-change segment offers morph beside cut and dissolve, with a band on the Chart lane where a cut mark stood. The spec's segment gains its `path` field, `segments: [(easing, transition, path)]` (chart_composition § 17.9), read and written by TASK-M8-31's spec object.

## References
- `docs/design/principia_chart_composition.md` § "17.13 The Sequence"
- `docs/design/principia_sequence.md` § "3.4 Segments: easing per segment, and transitions"
- `docs/design/principia_chart_composition.md` § "17.9 Path shape and timing"

## Deliverables
- `crates/gui/src/`: the segment's control, the band, the planner row.
- Export through CPU batch working from day one for any ends, reading TASK-M2-81's path record.
- The spec's segment's `path` field (§ 17.9), in TASK-M8-31's spec object: serialised, URL-encoded and read back with the spec; a segment with no path reads as before, so an existing spec reopens bitwise.

## Acceptance tests
- `cargo test -p gui morph_segment` — the band, the row, an old spec bitwise, a link-id change still a cut; controls: a mark on a morph, no flag.
- `cargo test -p engine spec_segment_path` — a spec whose segment carries a `path` round-trips through the spec's serialisation and its URL encoding bitwise, the path TASK-M2-81's record by value; a spec written before the field reopens bitwise with no path; controls: a path dropped on the round trip fails, an old spec gaining a field on reopen fails (chart_composition § 17.9; no requirement names the field).

## Notes
- This task reaches M2's stage-3 tasks through TASK-M2-81, and TASK-M4-33 and TASK-M4-34 through TASK-M8-102, and merges only with their tests green.
- What to try: on `cargo run -p gui --features mock`, set a chart-change segment to morph, open the planner and read its row. The default for a new chart-change segment is morph where the ends allow.
- The export arm is this task's, not TASK-M2-81's, which keeps the path maths in M2; this task has the perf reviewer for it.
- The spec's segment's `path` field is this task's: it took TASK-M2-81's export arm and depends on TASK-M8-31.
- A changed link id may morph; the cut mark is drawn only on what is a cut. Where the `morph_segment` line above has "a link-id change still a cut", read it as that.
- Every chart is evaluated on the CPU, so "CPU batch" reads as the CPU evaluator and no view is labelled CPU-only; a route label is the fragment's, "closed form" or "table". The Deliverables' "Export through CPU batch" stands as written.
- Physics reviews: the call among options (i) to (iii), the morph segment's time blend against the keyframe's playhead policy, is made before its build.
