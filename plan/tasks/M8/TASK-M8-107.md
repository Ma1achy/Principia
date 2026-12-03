# TASK-M8-107 — Live paths: the blend entry and the coarse cover

- **Milestone:** M8
- **Depends on:** TASK-M2-81, TASK-M4-33, TASK-M2-89, TASK-M2-90
- **Reviewers:** code, qa, physics, perf
- **Pitfalls:** none
- **Size:** ~400 lines

## Goal
A path between two baked ends runs live like a tilt: coarse in motion, refining at rest, by one generic entry and no baked pair of charts.

## References
- `docs/design/principia_chart_composition.md` § "17.12 Performance"

## Deliverables
- `crates/kernel/src/stage/`: `stage_blend`.
- The dispatch of three stages per quad; the label for a CPU-only end.

## Acceptance tests
- `cargo xtask bench path_cover` — one coarse cover against the design's target; benchmark: waits for the human's Mac, which closes it; the Windows runner's arm is a separate labelled measurement that closes nothing, a named measurement and never a required check.
- `cargo xtask bench path_cover` on a blend — the coarse cover's timing for a blend, the CPU's evaluation sent as forward tables; benchmark: waits for the human's Mac.

## Notes
- The whole frame, integration included, is measured here for the first time: the design measured only a stand-in for the chart side.
- A faster CPU-only live path is a recorded goal, with no task.
- The `stage_blend` entry and `blend_entry_counted` are moot; what stays is the coarse cover's timing for a blend. Both dependency edges are kept: the cover is TASK-M2-89's builder run on TASK-M2-90's blend chart.
- Every chart is evaluated on the CPU, so "CPU batch" reads as the CPU evaluator and no view is labelled CPU-only; a route label is the fragment's, "closed form" or "table". The Deliverables' "label for a CPU-only end" stands as written.
