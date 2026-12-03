# TASK-M3-23 — The occupant-comparison harness

- **Milestone:** M3
- **Depends on:** TASK-M3-08, TASK-M3-75, TASK-M3-19
- **Reviewers:** code, qa, physics
- **Pitfalls:** PIT-3, PIT-4.4, PIT-5
- **Size:** ~400 lines

## Goal
`crates/validation` gets the occupant-comparison harness that integrator contract Part 2b makes part of the seam: it refuses arms that differ in stepper or step control, shares fixed colour-ramp constants across arms, prints each arm's full provenance (occupant and profile), and refuses to re-run trajectories with a discretisation different from the run under test. Occupants are never switched automatically; Part 2b defines how the report of which regularisation would have been better is judged, when it runs and where it is reported.

## References
- `docs/contracts/principia_integrator_contract.md` § "The comparison discipline is part of the seam, NOT a convention"
- `docs/read_first/principia_01_pitfalls.md` § "3. Standing rules earned in this sequence"
- `docs/read_first/principia_01_pitfalls.md` § "4.4 The remedy, and its own falsification test"
- `docs/read_first/principia_00_philosophy.md` § "7.5 Regularisation-method comparison as a scientific result"
- `docs/contracts/principia_integrator_contract.md` § "One thing deliberately NOT decided"

- `docs/contracts/principia_integrator_contract.md` § "The sync grid is a fixed quantum of physical time"
## Deliverables
- `crates/validation/src/compare/mod.rs` — `Arm { stepper, regularisation, step_control, discretisation }`, `compare(arms, ics)` returning a typed refusal on mismatch.
- Provenance block per arm; a shared `RampConstants` passed to every panel.
- Doc change: `docs/contracts/principia_integrator_contract.md` § "One thing deliberately NOT decided" — the judging criterion, trigger and report location of the 'which would have been better' report, with no automatic switching (definition, REQ-INT-074).

## Acceptance tests
- `cargo test -p validation compare_refuses_stepper_mismatch` — two arms with different steppers (e.g. GBS logH vs RK4 Heggie) → the harness returns an error, not a result.
- Review (physics): comparison output ramp constants identical across panels; each arm's provenance block names stepper, regularisation and full profile.
- `cargo test -p validation diagnostic_same_discretisation` — the diagnostic asserts its Δ_sync, horizon and step parameters equal the run under test's and refuses otherwise; a persistence check with a per-window rescaled sync grid or step parameter is rejected. *Was:* "its n_sync, t_max and step parameters … per-window rescaled n_sync".
- `cargo test -p validation logh_heggie_same_arms` — the logH-vs-Heggie harness asserts both arms share the RK4 stepper and step control; a run with a different stepper or step control on one arm is refused.
- Review (code): no code path selects an occupant from trajectory state; the occupant is a user/sim-key choice.
- Part 2b states the judging criterion, the trigger and the report location, without any automatic switching; physics reviewer approved.

## Notes
- Definitions written here (R-72; physics reviewer approves before merge): REQ-INT-074.
- *13 Nov 2026, applied per R-369:* TASK-M3-08 is re-scoped to Heggie, registered once at `t = 0`, and the radial collision gate; logH, the seam wiring into `integrate_with` and the visible re-registration count are TASK-M3-75's, which waits on RQ-808 to RQ-810. What this task read from TASK-M3-08 is now in the two, so it depends on both. *Was:* "Depends on: TASK-M3-08, TASK-M3-19".
