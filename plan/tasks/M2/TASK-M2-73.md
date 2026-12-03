# TASK-M2-73 — Numerical inverses and the general numerical solve, on the CPU

- **Milestone:** M2
- **Depends on:** TASK-M2-66, TASK-M2-67, TASK-M2-68, TASK-M2-71, TASK-M2-65
- **Reviewers:** code, qa, physics
- **Pitfalls:** none
- **Size:** ~350 lines, the tests included

## Goal
Numerical inverses on the CPU: a pair with a numerical inverse runs in f64, its branch rule a pure function of the pixel, its branch recorded and its seam reported; and the general numerical solve for a typed expression with no registered inverse. The seam's jitter and refinement, the payload's slots and the browser build stay TASK-M8-102's.

## References
- `docs/design/principia_chart_composition.md` § "7.2 CPU batch"
- `docs/design/principia_chart_composition.md` § "7.3 A numerical inverse: branch and seam"
- `docs/design/principia_chart_composition.md` § "12. Tests that can fail"

## Deliverables
- `crates/engine/src/chart_batch.rs`: the solver, its rule and seam; the branch in the IC record.
- A general numerical solve: its branch rule recorded, seams marked, labelled CPU-only, convergence reported per pixel, failures tagged and never dropped.
- The calibration proposal for a numerical inverse's round-trip tolerance, its criterion written first, set by measurement (R-649/650).

## Acceptance tests
- `cargo test -p engine numerical_branch_seam` — the (area, perimeter) pair reports its rule, per-pixel branch and seam; the same pixels in two orders give one bit pattern; forward(inverse(x)) = x on every written sample; a fixture of known solvable samples solves, with no failures; controls: a rule reading a neighbour fails, the pair with no rule is refused by the registry, the solve's target mutated to F(z) + x writes a wrong root and fails.
- `cargo test -p engine general_numerical_solve` — a typed expression with two solutions takes the recorded branch at every pixel and marks the seam where the rule flips; each pixel carries its convergence; a non-converging pixel is tagged and present in the payload; the view is labelled CPU-only; controls: a failure dropped fails; a seam left unmarked fails.
- Review: the proposal gives the tolerance at f64 and f32 with its criterion, written before the run, and the measured worst over a stated sample (`cargo test -p engine numerical_branch_seam`); checked by the physics reviewer; confirmed at the M2 gate and recorded in decisions.md.

## Notes
- Split from TASK-M8-102 by R-916 (9 Nov 2026); TASK-M8-102 keeps REQ-CHART-129, REQ-CHART-130 and REQ-CHART-155.
- **Build order:** stage 3.
- *11 Nov 2026 (the re-plan's § A.1, CHANGE; the re-plan's addition (`plan/charts/m2-chart-replan-addition.md`) § F.4):* split: its solver core is TASK-M2-94's, built before TASK-M2-65 for the lock's re-solve; this task keeps the rest. "CPU batch" and "CPU-only" lose their meaning: every chart is CPU-evaluated, and the fragment reaches it by table.
- *12 Nov 2026 (R-926 item 5, superseding R-839; R-935 under RQ-765; the chart audit's F7):* every chart is evaluated on the CPU, so "CPU batch" reads as the CPU evaluator and no view is labelled CPU-only; a route label is the fragment's, "closed form" or "table" (REQ-CHART-098's, per R-935). *Was:* "labelled CPU-only" (Deliverables) and "the view is labelled CPU-only" (Acceptance, `general_numerical_solve`), which stands as written.
