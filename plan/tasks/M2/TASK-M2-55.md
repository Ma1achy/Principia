# TASK-M2-55 — Saved curved charts, the rest: compositions onto three or four hidden coordinates, a saved chart saved again, and the composed chart's area weight and repeat counting ⚑

- **Milestone:** M2
- **Depends on:** TASK-M2-40, TASK-M2-65
- **Reviewers:** code, qa, physics
- **Pitfalls:** none
- **Size:** ~500 lines, the tests included

## Goal
TASK-M2-40 builds the saved chart and its composition up to two hidden offsets and one saved level, and refuses what lies past them. This task builds the rest that R-475 and R-513 rule: (a) a composition whose offsets land on three or four hidden coordinates, each on its own target (R-513 Q1, "one rule for every new target"; R-475 S5, planes in which an axis mixes several hidden coordinates); (b) a saved curved chart saved again, its definition the chain of saved tilts, `R·R′·R″`; and (c) the composed chart's area weight and `ray-degenerate` flag and, on the shape sphere, its `system_image`, `pixel` and `counted_total` repeat counting, as a single tilted chart has them.

## References
- `docs/contracts/principia_chart_decoder_contract.md` § "Tilt (basis edit)"

## Deliverables
- `crates/kernel/src/chart/saved.rs` and `crates/kernel/src/chart/tilt.rs`: a shift carrying up to four hidden offsets (or another carrier the four fit), `Composed::new` admitting every such route; the saved definition of a saved chart, its serialisation and reopening; `weight` and the shape sphere's repeat counting on `Tilted<C, P, Composed<P>>`.
- Test `saved_chart_wide`.

## Acceptance tests
- `cargo test -p kernel saved_chart_wide` — REQ-CHART-148's verify.

## Notes
- **⚑ Physics review is required:** it builds the composition of tilts.
- Split from TASK-M2-40 by the orchestrator (code review 5816802860 of PR #447, C1; physics review 5816819537, F3), applied per R-369 (task scoping, open to veto): TASK-M2-40 refuses (a) (`Composed::new` returns `None`) and (b) (`Saved::curved` takes no tilted chart), and gives the composed chart no weight or repeat counting, meanwhile. Nothing ruled is dropped.
- Widening `Shift` changes the qa files of earlier tasks that build one by its fields; such an `M` on a qa file is an exception the ruling forces, named in the PR.
- The case RQ-746 asks about (a saved Lean each axis tilt with one target and both angles set, tilted again into its target) is TASK-M2-56's, not this task's.
- *9 Nov 2026:* the chart core is M2's, so this header follows plan/tasks.yaml. *Was:* "Depends on: TASK-M2-40".
