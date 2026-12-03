# TASK-M2-74 — The primitives of 6 Nov: axes and overlays

- **Milestone:** M2
- **Depends on:** TASK-M2-58, TASK-M2-66, TASK-M2-71, TASK-M2-65
- **Reviewers:** code, qa, physics
- **Pitfalls:** none
- **Size:** ~400 lines

## Goal
Every row of the registry's 6 Nov table, each as a map coordinate in the registry, an alias or a forward-only overlay, as its verdict says; evaluated like every chart, through its map and the window, in f64 on the CPU, with no route of its own.

## References
- `docs/design/principia_chart_composition.md` § "3.1 The primitives of 6 Nov"
- `docs/design/principia_chart_composition.md` § "5.5 Every case where two axes can't be independent"
- `docs/design/principia_chart_composition.md` § "6.1 Refusals: genuine contradictions only"

## Deliverables
- `docs/design/principia_chart_reference.md`: the rows.
- `crates/engine/src/chart_authoring/registry.rs`: the rows and aliases.
- The pair table's rows 17 to 22.

## Acceptance tests
- `python3 plan/check_plan.py` — the definitions cited.
- `cargo test -p engine prim_round_trip` and `cargo test -p engine prim_rejected` — `forward(inverse(x)) = x` on each row with an inverse, at f64 and f32, each row reading back its `Holds`, each with its control, mutation: named per row, firing there (§ 12), the tolerances set here with a stated margin over § 12's measured worsts.
- Review: the proposal gives the tolerance at f64 and f32 with its criterion, written before the run, and the measured worst over a stated sample (`cargo test -p engine prim_round_trip`); checked by the physics reviewer; confirmed at the M2 gate.

## Notes
- **Build order:** stage 3, the primitive registry and composed axes, each primitive with its round-trip test. It depends on stage 2's task, TASK-M2-65, and merges only with its tests green.
- No row is baked. Nothing here scores a target.
- Inner and outer orbital elements are axes at a labelled pair, plus the overlays; `h` is a builder axis, its range under physics review; Hill's threshold takes the labelled pair.
- The round-trip tolerance § 12 gives only as measured worsts is this task's calibration, its criterion written first, set by measurement, confirmed at the M2 gate.
