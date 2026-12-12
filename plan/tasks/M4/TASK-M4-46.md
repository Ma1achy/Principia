# TASK-M4-46 — The regularisation matrix of per-pair defaults

- **Milestone:** M4
- **Depends on:** TASK-M4-45
- **Reviewers:** code, qa, physics
- **Pitfalls:** §4, §6
- **Size:** ~500 lines

## Goal
Every regulariser × stepper pair measured across its controls (`Δ_sync`, `η`, `dt_step`, `N_max`) on the one march, and
each pair's defaults for the speed/accuracy balance set from the results.

## References
- `docs/design/principia_one_march.md` § "Accuracy and speed controls"
- `docs/design/principia_results.md` § "4. Fit with rulings"

## Deliverables
- The balance criterion (how accuracy is traded against cost to pick a default) written in the PR before the sweep,
  marked as a call for the owner at the next checkpoint.
- The sweep, its accuracy and cost per pair, Aarseth–Zare's re-registration cost recorded.
- Each pair's defaults in the config, with the measurement they come from.

## Acceptance tests
- A measurement, reported against lines written before the run; the defaults' test holds each pair's default to its
  measured row.
