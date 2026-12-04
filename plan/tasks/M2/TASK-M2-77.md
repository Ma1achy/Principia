# TASK-M2-77 — Paper frames as presets

- **Milestone:** M2
- **Depends on:** TASK-M2-58, TASK-M2-75, TASK-M2-65
- **Reviewers:** code, qa, physics
- **Pitfalls:** none
- **Size:** ~250 lines

## Goal
Each paper's frame as a preset over the registry, tested against its coordinates.

## References
- `docs/design/principia_chart_composition.md` § "20. Paper frames as presets (order part E)"

## Deliverables
- `crates/engine/src/chart_authoring/presets.rs`: the frames.
- `crates/engine/tests/preset_paper_coords.rs`.

## Acceptance tests
- `cargo test -p engine preset_paper_coords` — `forward(inverse(x)) = x` on each row, and each row and its control, mutation: a sign flipped in the inverse on one side only.
- Review: the proposal gives the tolerance at f64 and f32 with its criterion, written before the run, and the measured worst over a stated sample (`cargo test -p engine preset_paper_coords`); checked by the physics reviewer; confirmed at the M2 gate.

## Notes
- **Build order:** stage 3, after stage 2 (TASK-M2-65); TASK-M2-81, stage 4, depends on it, and TASK-M8-108 through it.
- Each preset's base point, centre and window are undefined on these pairs, which aren't two latent coordinate axes: a task that defines them, as TASK-M9-45 does (design § 20), supplies them. Only those home values wait: the pairs, the masks and `preset_paper_coords` do not.
- Each paper-frame preset declares the filter on, as TASK-M8-120 reads it (design § 10.4).
- Presets where the papers are read, each tested against its paper; each remaining gap stays unbuilt, its target "not scored" with the gap named. TASK-M9-20, -22 and -28 depend on this task. A saved non-latent preset's zoom row reads 1× at its saved view.
- The round-trip tolerance § 12 gives only as measured worsts is this task's calibration, its criterion written first, set by measurement, confirmed at the M2 gate.
