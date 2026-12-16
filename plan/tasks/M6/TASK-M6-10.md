# TASK-M6-10 — The integration floor: saturated quads stop refining, flagged floor-limited

- **Milestone:** M6
- **Depends on:** TASK-M6-01, TASK-M3-41
- **Reviewers:** code, qa, physics
- **Pitfalls:** PIT-2.4, PIT-1.5
- **Size:** ~250 lines

## Goal
A quad whose samples are substep-saturated and whose `suspect_fraction` stays high stops at the integration floor: flagged floor-limited, terminal, never re-queued, while its samples keep their real low-confidence outcomes. It waits for the `saturated` fix (TASK-M3-41): under the current substep law a stop reading `saturated` would floor quads that are not integration-limited. The task proposes the `suspect_fraction` threshold and its persistence with its unit from traces on substep-saturated near-collision fixtures.

## References
- `docs/contracts/principia_scheduler_contract.md` § "Part 4 — Terminal vs refinable, tied to the two floors"
- `docs/design/principia_deep_zoom.md` § "Reserved: the integration floor"

- `docs/contracts/principia_integrator_contract.md` § "Part 6 — Three boundaries stated honestly (deferred work lands here)"

## Deliverables
- In `engine::quadtree` (a new submodule): the floor test over `saturated_fraction` and `suspect_fraction` with the persistence counter.
- `fixtures/gates/integration_floor/`: near-collision fixtures; `cargo xtask gate integration-floor` producing the traces.

## Acceptance tests
- `cargo test -p engine integration_floor_stop` (threshold calibrated) — regularisation off: a fixture quad with saturated samples above the suspect threshold: assert no split, floor-limited flag set, not re-queued, and per-sample outcomes unchanged; control: the same quad below the threshold splits. Regularised: a fixture quad whose samples carry the counted signals (the separation floor, the entry-cap hits), `saturated` set, with `suspect_fraction` above the threshold stops floor-limited and is not re-queued; a quad whose footprint is undetermined by budget (`budget_exhausted`) takes `Undetermined` and is never split, never discarded and never counted resolved, and no re-run starts on its own; controls: a quad with neither signal is not floor-limited, and a budget-exhausted quad that splits, or one re-run automatically at finer steps, fails.
- `cargo xtask gate integration-floor` — the PR records both with their evidence: suspect_fraction traces on substep-saturated near-collision fixtures with regularisation off, and on fixtures where the separation floor fires or steps are held at the entry cap under the default occupant, Heggie × RK4, separating floor-limited quads from quads that resolve on refinement; proposal with its evidence in the PR, reviewer-checked; the human confirms the value at the M6 gate.

## Notes
- Calibration proposed: the `suspect_fraction` threshold and its persistence.
- The floor follows the occupant: a flag bit plus counters, `saturated` set when either counted signal fires, so the stop reads `saturated` and `suspect_fraction` for every occupant; a budget-exhausted footprint takes `Undetermined` and never splits, its remedy finer steps only as an explicit re-run; the flag and counters are TASK-M3-41's.
- PIT-2.4 / PIT-1.5: the floor is a refinement stop, never a sample-terminal — the per-sample outcomes must be asserted unchanged.
