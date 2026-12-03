# TASK-M3-79 — Heggie's landing-order check: the figure-eight convergence order under R-1021's criterion

- **Milestone:** M3
- **Gate condition:** must pass before the M3 gate (R-1013, the owner's condition, 14 Nov 2026)
- **Depends on:** TASK-M3-77
- **Waits on:** nothing: RQ-823 (the criterion for Heggie's landing-order check) is ruled by R-1021, 17 Nov 2026 (*was:* "RQ-823 (the criterion for Heggie's landing-order check)")
- **Reviewers:** code, physics, qa
- **Pitfalls:** PIT-4
- **Size:** ~200 lines, the test and its control (taken up from `task/TASK-M3-79`), the criterion's record and the PR's
  run

Split from TASK-M3-77, 14 Nov 2026, applied per R-369 (task scoping, the orchestrator's call; physics review 5904361846
of #530 left it to the orchestrator): TASK-M3-77's convergence-order check, run once under its approved criterion,
read FAIL (round-off), and a second criterion is RQ-823's, a one-way question. Physics: neither REQ-INT-122 nor
REQ-INT-084's Heggie part closes, and the failing test does not land on `main`, until the check passes.

The owner ruled the split, 14 Nov 2026 (R-1013, verbatim): "TASK-M3-77 split: yes. TASK-M3-77 merges closing
REQ-INT-123; the order check moves to TASK-M3-79 closing REQ-INT-122. Condition: TASK-M3-79 must pass before the M3
gate." This task closes REQ-INT-122, in place of TASK-M3-77. REQ-INT-084's Heggie part is checked here, but REQ-INT-084 itself is closed by
TASK-M3-75 once logH's part is in and this task has passed. RQ-823 is the source of the criterion until it is ruled;
then its ruling in `decisions.md` is. The landing the check measures is Part 2b's Heggie step 8.

## Goal
R-1007's check of Heggie's landing is made: Heggie × RK4's figure-eight closure and its convergence order across η,
under R-1021's criterion (the same η ladder on `T/8` sync intervals, the predictive step limit set not to bind, R-1008's
floor rule), written and physics-approved before its one run, with the clock-only landing as its control, re-run under
the same interval and step-limit setting (REQ-INT-122; REQ-INT-084's Heggie part). *Was (17 Nov 2026, R-1021):*
"under the criterion RQ-823's ruling names, written and physics-approved before its one run, with the clock-only landing
as its control".

## References
- `docs/contracts/principia_integrator_contract.md` § "The equations and the step control"
- `docs/contracts/principia_integrator_contract.md` § "Heggie: the equations, the time transformations, the maps and the step control (transcribed)"

## Deliverables
- `crates/kernel/tests/heggie.rs` — `heggie_landing_order` and its clock-only control (the clamp on, the secant's and
  the bisection's caps 0), under R-1021's criterion: the fixture on `T/8` sync intervals in place of `T/32`, the
  predictive step limit set not to bind, the η ladder, the floor rule and the bands unchanged, and the control run under
  the same interval and setting. The test, taken up from the one built and run on #530 in the archive repo under TASK-M3-77's first
  criterion and changed only as R-1021 says, is commit 473388fe1 on `task/TASK-M3-79` in this repo. *Was (17 Nov 2026,
  R-1021):* "under the criterion RQ-823's ruling names." and "it is taken up and changed only as the ruling's
  criterion says."
- The criterion in the pull request, written before any run and approved by physics before it runs, and the
  run's output.

## Acceptance tests
- `cargo test -p kernel heggie_landing_order` — Heggie × RK4's figure-eight closure and its convergence order under
  R-1021's criterion: one period on 8 sync intervals of `T/8`, the predictive step limit set not to bind, the η ladder
  {0.02, …, 0.001} against its reference; the round-off floor stated before the run, the order fitted only above it
  (R-1008's floor rule), at least 3 rungs, else FAIL (round-off); PASS within 0.5 of 4, below 3.0 a landing defect,
  [3.0, 3.5) or above 4.5 unexplained; control: the clock-only landing, re-run under the same `T/8` interval and
  step-limit setting, must still read as broken, a landing defect (the owner's rider), a control that does not fail voiding the result as
  R-176 has it (REQ-INT-122; REQ-INT-084's
  Heggie part). *Was (17 Nov 2026, R-1021):* "under RQ-823's criterion: the round-off floor stated before the run, the
  order fitted only above it, at least 3 rungs, PASS within 0.5 of 4, below 3.0 a landing defect, otherwise unexplained
  (the bands of the first criterion, kept by every option RQ-823 lists); control: the clock-only landing reads a landing
  defect".
  It runs once; nothing is tuned or re-laddered after it.

## Notes
- The first criterion's run (job 5918, on #530): measured floor 8.882e-13, `F = 1e-12`, fitted above 1e-11; the landing
  1 rung of 3 above it (η = 0.02 at 4.022e-11), FAIL (round-off); the clock-only control order 2.209, a landing defect.
  RQ-823 quotes it in full, with physics' options (A) `T/8` with the predictive limit set not to bind (recommended),
  (B) `T/32` with η in [0.2, 0.02], (C) accept the run.
- *17 Nov 2026 (R-1021, RQ-823 (A) with the owner's rider):* the owner ruled the criterion, verbatim: "RQ-823: option
  A. Rider: the broken-landing control is re-run under the new interval and step-limit setting and must still read as
  broken; R-1008's floor rule applies as before." This task is no longer waiting; it is dispatched under that criterion,
  written into the PR and approved by physics before its one run. The closure gate stays on `T/32`.
