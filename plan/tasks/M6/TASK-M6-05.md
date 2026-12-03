# TASK-M6-05 — error_ratio as the trust flag, and the refinement gate / integrator tolerance pair

- **Milestone:** M6
- **Depends on:** TASK-M6-03, TASK-M6-04
- **Reviewers:** code, qa, physics
- **Pitfalls:** PIT-9, PIT-3
- **Size:** ~380 lines

## Goal
`error_ratio` becomes the estimator trust flag: its departure from 1.0 marks estimator failure and triggers acquiring a third scale; there is no `failed_fraction`. The task writes how `error_ratio` enters `ensemble_spread` and "unresolved" (dd_generation_root §3.7), proposes the departure threshold, and proposes the refinement gate threshold and the integrator tolerance as one pair from a sweep that includes the ledger's eta = 0.005 and 0.02 cases. Frame certification uses `error_ratio_max`; `alpha_E` certifies nothing.

## References
- `docs/design/principia_dd_generation_root.md` § "Refinement — the scaling exponent"
- `docs/design/principia_dd_generation_root.md` § "Ensemble spread — the two bounded contributors"
- `docs/design/principia_dd_generation_root.md` § "Open"
- `docs/design/principia_dd_predictability_horizon.md` § "7.1 `alpha_E` is structurally blind to the measurement horizon — my experiment could not work"
- `docs/design/principia_dd_predictability_horizon.md` § "7.4 The `t=40` failure is a rate, and mostly an aggregation artefact"

## Deliverables
- Doc change: `docs/design/principia_dd_generation_root.md` § "Ensemble spread — the two bounded contributors" replaces "how error_ratio enters is OPEN" with the rule.
- `crates/engine/src/refine/trust.rs`: the boolean trust flag from `error_ratio` and the calibrated threshold; third-scale acquisition hook in the refinement walk.
- `crates/validation/src/trust_bar.rs` + `cargo xtask gate error-ratio-threshold` (RC §7.19c cases, false-alarm rate) and `cargo xtask gate gate-eta-pair` (the sweep).
- A CI grep in `xtask` that no `failed_fraction` identifier and no acceptance gate on `alpha_E` exists.

## Acceptance tests
- `cargo test -p engine error_ratio_third_scale` — an ensemble whose error_ratio departs from 1.0 triggers third-scale acquisition; no failed_fraction field or reference exists.
- `cargo xtask gate error-ratio-threshold` — the threshold separates exact-dynamics footprints from integration-error footprints on the measured cases (RC §7.19c), with its false-alarm rate reported; proposal with its evidence in the PR, reviewer-checked; the human confirms the value at the M6 gate and it is recorded in `decisions.md`.
- Review checklist (physics) — the ledger replaces "how error_ratio enters is OPEN" with the rule, consistent with indeterminate being read from error_ratio; the doc change is merged with the physics reviewer's approval.
- `cargo xtask gate gate-eta-pair` — a sweep over the pair (the ledger's eta = 0.005 and 0.02 cases included) showing the chosen pair reaches the trust bar; proposal with its evidence in the PR, reviewer-checked; the human confirms the value at the M6 gate and it is recorded in `decisions.md`.
- `cargo xtask gate gate-eta-pair` (the recorded (threshold, eta) pair) — a recorded measurement fixes (threshold, eta) together.
- Review checklist (physics) — no acceptance gate uses alpha_E; frame certification uses error_ratio_max.
- Definition: the third scale (level, trigger, three-point fit) written into dd_generation_root's scaling-exponent section and approved by the physics reviewer.

## Notes
- Calibrations proposed: the error_ratio threshold; the gate threshold + integrator tolerance pair (the same recorded measurement closes the integrator-tolerance requirement).
- Definition written: how `error_ratio` enters `ensemble_spread` and "unresolved", consistent with indeterminate being read from `error_ratio`.
- "Acquire a third scale" is named but not specified (which scale, when) — see Gaps.
- Closes, for a gap the corpus leaves open: the definition of how `error_ratio` enters `ensemble_spread` and "unresolved".
