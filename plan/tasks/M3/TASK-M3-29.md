# TASK-M3-29 — Free-fall brake orbits and the reversibility diagnostic

- **Milestone:** M3
- **Depends on:** TASK-M3-24, TASK-M3-28, TASK-M3-08, TASK-M3-75
- **Reviewers:** code, qa, physics
- **Pitfalls:** PIT-3
- **Size:** ~400 lines

## Goal
Two or three free-fall (brake) periodic orbits from Hristov et al. 2023 or the Three-body Gallery are chosen and committed as fixtures for the reversibility test. The reversibility diagnostic exists — replaying the recorded macro-step + substep schedule in reverse, or binding a fixed-step reversible occupant with COM projection disabled — and refuses occupants whose profile has `reversible: false`. The reversibility measure `xi` is defined in dd_validation_orbits and the brake-orbit reversibility test runs on the reversible occupant, logH's TTL time mode.

## References
- `docs/design/principia_dd_validation_orbits.md` § "3. Proposed suite"
- `docs/design/principia_dd_validation_orbits.md` § "5. Immediate action"
- `docs/design/principia_dd_validation_orbits.md` § "1.1 Free-fall periodic orbits — the best fit for this project"
- `docs/contracts/principia_integrator_contract.md` § "Part 6 — Three boundaries stated honestly (deferred work lands here)"
- `docs/contracts/principia_integrator_contract.md` § "Part 2 — Occupants and the capability profile"
- `docs/contracts/principia_integrator_contract.md` § "Part 2a — Widening the slot: `owns_time_mapping`, and the `advance` signature"

## Deliverables
- `fixtures/ground_truth/free_fall/` — the chosen orbits with their published ICs and periods.
- `crates/validation/src/reversibility.rs` — the diagnostic (one of the two routes), guarded by the profile flag.
- Doc change: `docs/design/principia_dd_validation_orbits.md` §1.1 — `xi`'s formula and what a reversible occupant should read.
- `xtask gate reversibility-xi` over the brake orbits.

## Acceptance tests
- `cargo xtask gate reversibility-xi` — time symmetry via `xi` on the brake orbits, run on logH-TTL, bound through `run_reversible`.
- The doc gives xi's formula and what a reversible occupant should read; physics reviewer approved.
- Review (physics): the reversibility diagnostic refuses an occupant with step_reversible = false on either route; the implementation uses one of the two named routes.

## Notes
- A reversible occupant exists: logH's TTL time mode, built in TASK-M3-75; Aarseth–Zare with Mikkola–Tanikawa isn't required.
- FF-H, the free-fall closure against Hristov et al.'s orbits, is external and is closed by TASK-M9-36 in M9; the brake orbits stay here as fixtures for the reversibility diagnostic.
- TASK-M3-08 is scoped to Heggie, registered once at `t = 0`, and the radial collision gate; logH, the seam wiring into `integrate_with` and the visible re-registration count are TASK-M3-75's. This task depends on both.
