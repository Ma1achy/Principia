# TASK-M6-10 — The integration floor: saturated quads stop refining, flagged floor-limited

- **Milestone:** M6
- **Depends on:** TASK-M6-01
- **Reviewers:** code, qa, physics
- **Pitfalls:** PIT-2.4, PIT-1.5
- **Size:** ~250 lines

## Goal
A quad whose samples are substep-saturated and whose `suspect_fraction` stays high stops at the integration floor: flagged floor-limited, terminal, never re-queued, while its samples keep their real low-confidence outcomes. The task proposes the `suspect_fraction` threshold and its persistence with its unit from traces on substep-saturated near-collision fixtures.

## References
- `docs/contracts/principia_scheduler_contract.md` § "Part 4 — Terminal vs refinable, tied to the two floors"
- `docs/design/principia_deep_zoom.md` § "Reserved: the integration floor"

- `docs/contracts/principia_integrator_contract.md` § "Part 6 — Three boundaries stated honestly (deferred work lands here)"

## Deliverables
- `crates/engine/src/refine/integration_floor.rs`: the floor test over `saturated_fraction` and `suspect_fraction` with the persistence counter.
- `fixtures/gates/integration_floor/`: near-collision fixtures; `cargo xtask gate integration-floor` producing the traces.

## Acceptance tests
- `cargo test -p engine integration_floor_stop` (threshold: REQ-SCHED-077 (calibrated)) — regularisation off: a fixture quad with saturated samples above the suspect threshold: assert no split, floor-limited flag set, not re-queued, and per-sample outcomes unchanged; control: the same quad below the threshold splits. Regularised: a fixture quad whose samples carry the counted signals (the separation floor, the entry-cap hits), `saturated` set, with `suspect_fraction` above the threshold stops floor-limited and is not re-queued; a quad whose footprint is undetermined by budget (`budget_exhausted`) takes `Undetermined` and is never split, never discarded and never counted resolved, and no re-run starts on its own; controls: a quad with neither signal is not floor-limited, and a budget-exhausted quad that splits, or one re-run automatically at finer steps, fails. *Was:* the regularisation-off arm alone; then "Regularised (waits on RQ-526): a fixture quad whose samples carry the counted signals (the separation floor, the entry-cap hits) stops as RQ-526 rules, its budget-exhausted copies undetermined and never discarded; control: a quad with neither signal is not floor-limited".
- `cargo xtask gate integration-floor` — decisions.md records both with their evidence: suspect_fraction traces on substep-saturated near-collision fixtures with regularisation off, and on fixtures where the separation floor fires or steps are held at the entry cap under the default occupant, Heggie × RK4, separating floor-limited quads from quads that resolve on refinement; proposal with its evidence in the PR, reviewer-checked; the human confirms the value at the M6 gate and it is recorded in `decisions.md`.

## Notes
- Calibration proposed: REQ-SCHED-077.
- R-563 (21 Oct 2026): the floor follows the occupant. R-603 (25 Oct 2026, RQ-526 (a)): a flag bit plus counters, `saturated` set when either counted signal fires, so the stop reads `saturated` and `suspect_fraction` for every occupant; a budget-exhausted footprint takes `Undetermined` and never splits, its remedy finer steps only as an explicit re-run; the flag and counters are TASK-M3-41's. *Was:* "the regularised arm of REQ-SCHED-063 waits on RQ-526 (how budget exhaustion and the two counts are stored and drive the stop); the regularisation-off arm does not."
- PIT-2.4 / PIT-1.5: the floor is a refinement stop, never a sample-terminal — the per-sample outcomes must be asserted unchanged.
