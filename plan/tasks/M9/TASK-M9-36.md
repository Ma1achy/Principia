# TASK-M9-36 — The ruled external targets scored: FF-H, the figure-eight's published shape-sphere curve and SP-1 against Szebehely & Peters

- **Milestone:** M9
- **Depends on:** TASK-M3-25, TASK-M3-27, TASK-M3-28, TASK-M3-29
- **Reviewers:** code, qa, physics
- **Pitfalls:** PIT-3
- **Size:** ~300 lines

## Goal
The three external targets that came from the ruled ground-truth suite are scored as measurements, each with its tier, its outcome (PASS, EXPLAINED DIVERGENCE or UNEXPLAINED) and its like-for-like checks. FF-H: two or three free-fall (brake) periodic orbits from Hristov et al.'s database (the fixtures TASK-M3-29 commits) return to rest in the same configuration, with the order reported. The figure-eight, integrated at f64, traces its published shape-sphere curve, its tolerance a calibration. SP-1's structural comparison: the classical Burrau rest start, run to its horizon as TASK-M3-27 runs it, is compared with Szebehely & Peters (1967) on a structural feature set this task defines, never pointwise. Each binds tier (b), the CPU IC inspector.

## References
- `docs/design/principia_dd_validation_orbits.md` § "1.1 Free-fall periodic orbits — the best fit for this project"
- `docs/design/principia_dd_validation_orbits.md` § "1.2 Figure-eight — the canonical closure test"
- `docs/design/principia_dd_validation_orbits.md` § "1.5 Burrau itself"
- `docs/design/principia_dd_validation_orbits.md` § "3. Proposed suite"
- `docs/notes/principia_validation_ground_truth_note.md` § "Four tiers of ground truth (increasing in what they prove)"
- `docs/notes/principia_validation_ground_truth_note.md` § "Chaos forbids pointwise comparison (exact vs structural)"
- `docs/notes/principia_validation_ground_truth_note.md` § "Open sub-questions (settle at implementation)"
- `docs/design/principia_dd_replication.md` § "12.1 What stays continuous, and what moves to M9"
- `docs/design/principia_dd_replication.md` § "12.2 Tiers"
- `docs/design/principia_dd_replication.md` § "12.3 Outcomes, the like-for-like check and the forbidden moves"

## Deliverables
- Doc change: `docs/notes/principia_validation_ground_truth_note.md` — the Burrau feature set and how each is compared structurally.
- `fixtures/ground_truth/figure_eight/` (the published shape-sphere curve).
- `crates/validation/src/gates/{free_fall,figure_eight_curve,burrau_structure}.rs`; the calibration proposal for REQ-VAL-334.

## Acceptance tests
- `cargo xtask gate replication --target FF-H` — each orbit returns to rest in the same configuration after one period (tolerance: REQ-VAL-130, calibrated); order reported; the outcome recorded with its tier: PASS where the comparison above holds, otherwise EXPLAINED DIVERGENCE (with the measurement showing the mechanism) or UNEXPLAINED, never a merge condition.
- `cargo xtask gate replication --target figure-eight-curve` — the figure-eight shape-sphere curve against the published one, within REQ-VAL-334; the outcome recorded with its tier: PASS where the comparison above holds, otherwise EXPLAINED DIVERGENCE (with the measurement showing the mechanism) or UNEXPLAINED, never a merge condition; control: a Lagrange-triangle run's curve must not match; the control still has to fire.
- `cargo xtask gate replication --target figure-eight-curve --propose` — the proposal measures the curve's deviation at f64 across the eta ladder and states the tolerance, with its evidence; reviewer-checked, confirmed by the human with the M9 report and recorded in `decisions.md`.
- `cargo xtask gate replication --target SP-1-structure` — each feature of REQ-VAL-127 beside Szebehely & Peters's; the outcome recorded with its tier: PASS where the comparison above holds, otherwise EXPLAINED DIVERGENCE (with the measurement showing the mechanism) or UNEXPLAINED, never a merge condition; control: a run from a start perturbed until its escaper changes must disagree; the control still has to fire.
- The note lists each feature and how it is compared structurally; physics reviewer approved.

## Notes
- Added by R-650 (30 Oct 2026): FF-H from TASK-M3-29; the figure-eight's published curve from TASK-M3-28 (REQ-VAL-047's, split out as REQ-VAL-333 and REQ-VAL-334); SP-1's structural comparison and its feature set from TASK-M3-27 (REQ-VAL-034's, split out as REQ-VAL-335; REQ-VAL-127). The command and file names are this port's, applied per R-369.
- Calibrations proposed here (R-71; human confirmation with the M9 report, then recorded in decisions.md): REQ-VAL-334.
- Definitions written here (R-72; physics reviewer approves before merge): REQ-VAL-127.
- Targets are measurements, never gates: an outcome other than PASS blocks nothing; like-for-like is checked first, and nothing is tuned, loosened or special-cased to pass.
