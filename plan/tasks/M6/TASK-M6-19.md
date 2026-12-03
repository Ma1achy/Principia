# TASK-M6-19 — The sea_fraction(eps) estimator

- **Milestone:** M6
- **Depends on:** TASK-M6-03, TASK-M6-17
- **Reviewers:** code, qa, physics
- **Pitfalls:** PIT-3
- **Size:** ~300 lines

## Goal
A cheap `sea_fraction(eps)` estimator, computable before any descent, built after the tier controller, that feeds the tier inversion. It is checked against the full-cache footprint-spread CDF on the tolerance-study fixtures; the task proposes its accuracy target with the tier-derivation error that error costs.

## References
- `docs/design/principia_dd_refinement_policy.md` § "5.1 `sea_fraction` is the regime test, and it is computable before any descent"
- `docs/design/principia_dd_refinement_policy.md` § "7. Open"
- `docs/design/principia_dd_telemetry_and_tiers.md` § "v0.5 means the NUMBERS are guesses; the SHAPE is not"
- `docs/design/principia_dd_telemetry_and_tiers.md` § "4. Deriving the tier instead of choosing it"
- `docs/read_first/principia_INDEX.md` § "Known open items"

## Deliverables
- `crates/engine/src/refine/sea_fraction.rs`: the estimator, implementing the trait TASK-M6-16's inversion reads.
- `crates/validation/src/sea_fraction.rs` + `cargo xtask gate sea-fraction` (estimator vs full-cache CDF; tier-derivation error).

## Acceptance tests
- `cargo test -p engine sea_fraction_estimator` (tolerance: REQ-REF-044 (calibrated)) — estimator's sea_fraction matches the full-cache footprint-spread CDF on the tolerance-study fixtures within a recorded tolerance.
- `cargo xtask gate sea-fraction` — decisions.md records the target with its evidence: estimator sea_fraction against the full-cache footprint-spread CDF on the tolerance-study fixtures, and the tier-derivation error that error costs; proposal with its evidence in the PR, reviewer-checked; the human confirms the value at the M6 gate and it is recorded in `decisions.md`.
- Definition: the sea_fraction estimator's method written into refinement_policy §5.1 and approved by the physics reviewer.

## Notes
- Calibration proposed: REQ-REF-044. The estimator's method is not given by the corpus ("the concrete unbuilt next step") — see Gaps.
- Closes, for gaps the corpus leaves open: REQ-REF-049 (R-72 definition) (classification accepted by R-132).
