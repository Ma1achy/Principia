# TASK-M3-27 — The Burrau anchor smoke tests: SP-1 run to its horizon, SP-2, and the f64 run against R-33's reference (PL-8's first half)

- **Milestone:** M3
- **Depends on:** TASK-M3-24, TASK-M3-25
- **Reviewers:** code, qa, physics
- **Pitfalls:** PIT-3, PIT-10
- **Size:** ~550 lines

## Goal
The Burrau anchor smoke tests, continuous and blocking, catching gross breakage only and never steering design. SP-1: the classical Burrau rest start, run to the target's horizon (`t_max` between 60 and 65, a per-test parameter; the default horizon, 50, unchanged), resolves to binary plus escaper, asserted as outcome class, escaper identity (the lightest body) and a coarse `t_end` window, never pointwise; the window is calibrated. SP-2: the same start on R-33's convergence reference agrees with Portegies Zwart & Boekholt 2018's Table 2 at t = 100, unperturbed and perturbed, and, after every velocity is reversed at t = 100, at t = 200 with the initial condition (a reversibility check) and with Table 2 (a trajectory check). PL-8's first half: the nominal Burrau pixel integrated at f64 under the default occupant is compared with R-33's independent arbitrary-precision reference to t ≈ 60, and the time at which the two part recorded against f64's horizon of about 52; it needs no precision tier. Each tolerance is a calibration, proposed here with its evidence and confirmed by the human at the M3 gate.

## References
- `docs/design/principia_dd_integrator.md` § "5. Unit tests"
- `docs/design/principia_dd_validation_orbits.md` § "1.5 Burrau itself"
- `docs/notes/principia_validation_ground_truth_note.md` § "Chaos forbids pointwise comparison (exact vs structural)"
- `docs/notes/principia_validation_ground_truth_note.md` § "Four tiers of ground truth (increasing in what they prove)"
- `docs/notes/principia_validation_ground_truth_note.md` § "Open sub-questions (settle at implementation)"
- `docs/design/principia_dd_replication.md` § "5.6 Burrau and the Pythagorean family"
- `docs/design/principia_dd_replication.md` § "12.1 What stays continuous, and what moves to M9"

## Deliverables
- `crates/validation/src/gates/burrau.rs` — Path A run of the Burrau IC to the target's horizon, compared with the independent reference's run (SP-1, PL-8's first half), and SP-2's checks against `docs/incoming/2026-10-29_burrau_pzb2018/table2/table2_reconciled.csv`.
- `xtask/src/gate.rs` and `xtask/src/main.rs` — the scoring command, `cargo xtask gate replication --target <id>`, with `--propose`, `--render` and the three outcomes; a target reports its outcome and blocks nothing, and a control that doesn't fire fails it.
- Calibration proposals: the t_end window, SP-2's agreement and PL-8a's parting threshold.

## Acceptance tests
- `cargo xtask gate burrau-smoke` — dd test 12, run to `t_max` between 60 and 65 (a per-test parameter; the default horizon unchanged): outcome class and escaper (lightest body) match; t_end within the calibrated window.
- The proposal states the window against Szebehely & Peters (1967) and validation_orbits §1.5, and the `t_max` the test runs to; the human confirms it at the M3 gate and it is recorded in decisions.md.
- `cargo xtask gate burrau-smoke --target SP-2` — the states at t = 100 (both runs) and at t = 200 against Table 1's start (reversibility) and Table 2's t = 200 values (trajectory), within REQ-VAL-337; the run is 200 time units, at R-610's cap; control: the t = 200 state without the velocity reversal must fail the reversibility check.
- `cargo xtask gate burrau-smoke --target SP-2 --propose` — the digits of agreement measured where R-33's reference is converged, stated per check; reviewer-checked, confirmed by the human at the M3 gate and recorded in `decisions.md`.
- `cargo test -p xtask gate_replication_command` — the three outcomes, an unknown id, `--propose` and `--render`, and a control that doesn't fire, each with its negative control.
- `cargo xtask gate burrau-smoke --target PL-8a` — the chord between the f64 run and the reference sampled through t ≈ 60; the parting time against REQ-VAL-251; control: the f32 run must part earlier than the f64 run.
- `cargo xtask gate burrau-smoke --target PL-8a --propose` — the proposal measures what sets the tolerance and states it, with its evidence; reviewer-checked, confirmed by the human at the M3 gate and recorded in `decisions.md`.

## Notes
- Calibrations proposed here (R-71; human confirmation at the M3 gate, then recorded in decisions.md): REQ-VAL-132, REQ-VAL-251, REQ-VAL-337.
- *30 Oct 2026 (R-649's clarification 1, R-650):* rewritten as "run to the target's horizon", not "calibrate the horizon": running SP-1 at its own natural horizon is not a default change, and the default horizon stays 50. The structural comparison with Szebehely & Peters (REQ-VAL-034's old verify) is external, now REQ-VAL-335, and the feature set REQ-VAL-127 with it, both closed by TASK-M9-36 in M9. SP-2 is new, an anchor smoke test; PL-8's first half moved here from TASK-M3-56 (now TASK-M9-16), internal (our f64 against our own R-33 reference), with its acceptance lines unchanged. *Was:* the title "The Burrau smoke test and its structural features"; Closes "REQ-VAL-034, REQ-VAL-127, REQ-VAL-132"; the goal "The classical Burrau rest start resolves to binary plus escaper within the default horizon, asserted as outcome class, escaper identity (the lightest body) and a coarse `t_end` window qualitatively matching Szebehely & Peters (1967), never pointwise. The structural feature set is defined in the validation note, and the window — given the classical result sits past the default horizon — is calibrated."; the deliverables "Doc change: `docs/notes/principia_validation_ground_truth_note.md` — the Burrau feature set and how each is compared structurally" and "Calibration proposal for the t_end window and horizon"; the acceptance tests "- `cargo xtask gate burrau-smoke` — dd test 12: outcome class and escaper (lightest body) match; t_end within the calibrated window; close-encounter sequence and interaction topology compared structurally. / - The note lists each feature and how it is compared structurally; physics reviewer approved. / - The proposal states the window and horizon against Szebehely & Peters (1967) and validation_orbits §1.5; the human confirms it at the M3 gate and it is recorded in decisions.md."; the note "Definitions written here (R-72; physics reviewer approves before merge): REQ-VAL-127."
- *30 Oct 2026 (code review of PR #342, F3):* Size re-estimated, ~400 lines, *was:* "~300 lines": SP-1's structural comparison and REQ-VAL-127's feature set left for TASK-M9-36 (about 100 lines out); SP-2's fixture reader, velocity reversal, two checks, control and proposal (about 120 in) and PL-8a's chord, parting time, control and proposal (about 80 in, sharing the Burrau run); applied per R-369.
- *5 Nov 2026 (R-794, on RQ-681 (a)):* this task builds the replication scoring command, as the earlier task that calls it. TASK-M9-01 and every later external target call the same command. *Was:* no task built it.
- *6 Nov 2026 (R-794, applied per R-369; physics review 5805354224 of PR #430, F4):* PL-8a moves to `burrau-smoke`. The scoring command exits 0 on every outcome, and PL-8a is internal and blocking (§ 12.1), so it can't run there; its first real user is now M9's. *Was:* "`cargo xtask gate replication --target PL-8a`", with and without `--propose`.
