# TASK-M3-27 — The Burrau anchor smoke tests: SP-1 run to its horizon, SP-2, and the f64 run against the independent reference (PL-8's first half)

- **Milestone:** M3
- **Depends on:** TASK-M3-24, TASK-M3-25
- **Reviewers:** code, qa, physics
- **Pitfalls:** PIT-3, PIT-10
- **Size:** ~550 lines

## Goal
The Burrau anchor smoke tests, continuous and blocking, catching gross breakage only and never steering design. SP-1: the classical Burrau rest start, run to the target's horizon (`t_max` between 60 and 65, a per-test parameter; the default horizon, 50, unchanged), resolves to binary plus escaper, asserted as outcome class, escaper identity (the lightest body) and a coarse `t_end` window, never pointwise; the window is calibrated. SP-2: the same start on the independent convergence reference agrees with Portegies Zwart & Boekholt 2018's Table 2 at t = 100, unperturbed and perturbed, and, after every velocity is reversed at t = 100, at t = 200 with the initial condition (a reversibility check) and with Table 2 (a trajectory check). PL-8's first half: the nominal Burrau pixel integrated at f64 under the default occupant is compared with the independent arbitrary-precision reference to t ≈ 60, and the time at which the two part recorded against f64's horizon of about 52; it needs no precision tier. Each tolerance is a calibration, proposed here with its evidence and confirmed by the human at the M3 gate.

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
- `cargo xtask gate burrau-smoke --target SP-2` — the states at t = 100 (both runs) and at t = 200 against Table 1's start (reversibility) and Table 2's t = 200 values (trajectory), within the calibrated agreement; the run is 200 time units, the horizon cap; control: the t = 200 state without the velocity reversal must fail the reversibility check.
- `cargo xtask gate burrau-smoke --target SP-2 --propose` — the digits of agreement measured where the independent reference is converged, stated per check; reviewer-checked, confirmed by the human at the M3 gate and recorded in `decisions.md`.
- `cargo test -p xtask gate_replication_command` — the three outcomes, an unknown id, `--propose` and `--render`, and a control that doesn't fire, each with its negative control.
- `cargo xtask gate burrau-smoke --target PL-8a` — the chord between the f64 run and the reference sampled through t ≈ 60; the parting time against the calibrated parting threshold; control: the f32 run must part earlier than the f64 run.
- `cargo xtask gate burrau-smoke --target PL-8a --propose` — the proposal measures what sets the tolerance and states it, with its evidence; reviewer-checked, confirmed by the human at the M3 gate and recorded in `decisions.md`.

## Notes
- SP-1 runs to its own natural horizon; that is not a default change, and the default horizon stays 50. The structural comparison with Szebehely & Peters is external and is closed by TASK-M9-36 in M9. SP-2 is an anchor smoke test; PL-8's first half is internal (our f64 against our own independent reference).
- This task builds the replication scoring command; TASK-M9-01 and every later external target call the same command.
- PL-8a lives in `burrau-smoke`: the scoring command exits 0 on every outcome, and PL-8a is internal and blocking (§ 12.1), so it can't run there; its first real user is M9's.
