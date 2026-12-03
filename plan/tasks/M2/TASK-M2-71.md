# TASK-M2-71 — Warps as options, polar and log-polar pair maps, and a statistic's measure

- **Milestone:** M2
- **Depends on:** TASK-M2-66, TASK-M2-65
- **Reviewers:** code, qa, physics
- **Pitfalls:** none
- **Size:** ~300 lines, the tests included

## Goal
Power and log as options per axis, polar and log-polar on any pair, each a declared extension, and a statistic's measure, on the CPU.

## References
- `docs/design/principia_chart_composition.md` § "4. The axis layer: warps"
- `docs/design/principia_chart_composition.md` § "5.1 Pair maps"
- `docs/design/principia_chart_composition.md` § "6.4 Measure: a statistic says what it counts"
- `docs/design/principia_chart_composition.md` § "12. Tests that can fail"
- `docs/design/principia_chart_composition.md` § "6.5 Chaos measures live in phase space"
- `docs/contracts/principia_scheduler_contract.md` § "Part 2 — Refinement density is not probability density (enforced here, because this is where it would break)"

## Deliverables
- `crates/kernel/src/chart/paired.rs`: `Paired<C, M>`.
- The warp word on `Mixed`'s uniform.
- The statistic's weight and label: a named measure, or `per pixel of this chart`.
- The calibration proposal for the warps' and pair maps' round-trip tolerance, its criterion written first, set by measurement.

## Acceptance tests
- `cargo test -p kernel warps_and_pair_maps` — forward(inverse(x)) = x for each warp and each pair map; polar's period and its pole-crossing partner; controls: a warp not offered on an energy-type axis is refused, a named mutation per inverse fails.
- `cargo test -p engine statistic_measure` — a statistic over a warped chart is weighted into a named measure or labelled; a fixture of known fraction is recovered through a power warp; a fraction in a paper's own measure equals the flat grid in the paper's coordinates; controls: no weight and no label fails, the weight inverted fails, a count of quadtree leaves fed in fails.
- Review: the proposal gives the tolerance at f64 and f32 with its criterion, written before the run, and the measured worst over a stated sample (`cargo test -p kernel warps_and_pair_maps`); checked by the physics reviewer; confirmed at the M2 gate.

## Notes
- This is TASK-M8-100's maths; TASK-M8-100 is retired, its decode-time performance clause moving to TASK-M4-33 and the rest to TASK-M3-14.
- **Build order:** stage 3.
- A mid-morph frame admits no area statistic, its `measure` `none`, the two end charts keeping their own. The blend chart is TASK-M2-90's; this task's `statistic_measure` reads that.
