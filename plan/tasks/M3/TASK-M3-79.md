# TASK-M3-79 — Heggie's landing-order check: the figure-eight convergence order under its criterion

- **Milestone:** M3
- **Gate condition:** must pass before the M3 gate
- **Depends on:** TASK-M3-77
- **Reviewers:** code, physics, qa
- **Pitfalls:** PIT-4
- **Size:** ~200 lines, the test and its control (taken up from `task/TASK-M3-79`), the criterion's record and the PR's
  run

Split from TASK-M3-77: its convergence-order check, run once under its approved criterion, read FAIL (round-off), and a
second criterion is a one-way question. The failing test does not land on `main` until the check passes, and this task
must pass before the M3 gate. Heggie's part of the step-control check is made here; the check itself is closed by
TASK-M3-75 once logH's part is in and this task has passed. The landing the check measures is Part 2b's Heggie step 8.

## Goal
The check of Heggie's landing is made: Heggie × RK4's figure-eight closure and its convergence order across η,
under the criterion (the same η ladder on `T/8` sync intervals, the predictive step limit set not to bind, the floor
rule), written and physics-approved before its one run, with the clock-only landing as its control, re-run under
the same interval and step-limit setting.

## References
- `docs/contracts/principia_integrator_contract.md` § "The equations and the step control"
- `docs/contracts/principia_integrator_contract.md` § "Heggie: the equations, the time transformations, the maps and the step control (transcribed)"

## Deliverables
- `crates/kernel/tests/heggie.rs` — `heggie_landing_order` and its clock-only control (the clamp on, the secant's and
  the bisection's caps 0), under the criterion: the fixture on `T/8` sync intervals in place of `T/32`, the
  predictive step limit set not to bind, the η ladder, the floor rule and the bands unchanged, and the control run under
  the same interval and setting. The test, taken up from the one built and run on #530 in the archive repo under TASK-M3-77's first
  criterion and changed only as the criterion says, is commit 473388fe1 on `task/TASK-M3-79` in this repo.
- The criterion in the pull request, written before any run and approved by physics before it runs, and the
  run's output.

## Acceptance tests
- `cargo test -p kernel heggie_landing_order` — Heggie × RK4's figure-eight closure and its convergence order under
  the criterion: one period on 8 sync intervals of `T/8`, the predictive step limit set not to bind, the η ladder
  {0.02, …, 0.001} against its reference; the round-off floor stated before the run, the order fitted only above it
  (the floor rule), at least 3 rungs, else FAIL (round-off); PASS within 0.5 of 4, below 3.0 a landing defect,
  [3.0, 3.5) or above 4.5 unexplained; control: the clock-only landing, re-run under the same `T/8` interval and
  step-limit setting, must still read as broken, a landing defect, a control that does not fail voiding the result.
  It runs once; nothing is tuned or re-laddered after it.

## Notes
- The first criterion's run (job 5918, on #530): measured floor 8.882e-13, `F = 1e-12`, fitted above 1e-11; the landing
  1 rung of 3 above it (η = 0.02 at 4.022e-11), FAIL (round-off); the clock-only control order 2.209, a landing defect.
  The alternatives considered were `T/32` with η in [0.2, 0.02], and accepting the run; the chosen criterion is `T/8` with
  the predictive limit set not to bind.
- The criterion is written into the PR and approved by physics before its one run. The closure gate stays on `T/32`.
