# TASK-M9-24 — Parischewsky et al.'s equilateral-triangle experiment around Lagrange (PA-1)

- **Milestone:** M9
- **Depends on:** TASK-M3-34, TASK-M9-45
- **Reviewers:** code, qa, physics
- **Pitfalls:** PIT-2, PIT-3
- **Size:** ~250 lines

## Goal
The replication suite's targets PA-1 run as engine tests (`principia_dd_replication.md`). Escaper-identity maps in side-ratio space around the Lagrange point must reproduce Parischewsky, Trani & Leigh 2023's, and their split, 82.1 % chaotic against 17.9 % regular (N_scramble ≥ 4), must be compared as a distribution (PA-1). Each tolerance is a calibration, proposed here with its evidence and confirmed by the human with the M9 report.

## References
- `docs/design/principia_dd_replication.md` § "5.12 Targets that wait for a chart, a diagnostic or data"
- `docs/design/principia_dd_replication.md` § "8.1 Carried over from the 25 Oct instruction"
- `docs/design/principia_dd_replication.md` § "8.2 Learnt since"
- `docs/design/principia_dd_replication.md` § "8.3 How the tasks apply them"
- `docs/notes/principia_validation_ground_truth_note.md` § "Four tiers of ground truth (increasing in what they prove)"
- `docs/notes/principia_validation_ground_truth_note.md` § "Chaos forbids pointwise comparison (exact vs structural)"

## Deliverables
- The work on ShapeSphere at rest through the tested remap; N_scramble, defined first beside PA-1's row of `principia_dd_replication.md` § 5.12, both papers' words quoted, approved by the physics reviewer, then built.
- `crates/validation/src/gates/side_ratio.rs`, reading TASK-M9-45's remap, `crates/kernel/src/chart/side_ratio.rs` (no new chart type); the calibration proposal.

## Acceptance tests
- `cargo xtask gate replication --target PA-1` — on ShapeSphere at rest through the remap, the split by N_scramble as this task defines it; the maps reviewed by the physics reviewer; the split at the calibrated level; control: a map at the wrong side ratio range must misplace the regular region; the outcome recorded with its tier: PASS where the comparison above holds, otherwise EXPLAINED DIVERGENCE (with the measurement showing the mechanism) or UNEXPLAINED, never a merge condition; the control still has to fire.
- `cargo xtask gate replication --target PA-1 --propose` — the proposal measures what sets the tolerance and states it, with its evidence; reviewer-checked, confirmed by the human with the M9 report and recorded in `decisions.md`.
- Review checklist (physics reviewer) — N_scramble's definition written beside PA-1's row of `principia_dd_replication.md` § 5.12, Parischewsky, Trani & Leigh 2023's and Stone & Leigh 2019's words quoted, approved; where the two papers differ, the difference stated and queued, never chosen.

## Notes
- Calibrations proposed here (human confirmation with the M9 report, then recorded in decisions.md): the tolerance for PA-1.
- Reference data are read from the records named in each requirement's verify; the records stay records, and the contract is `principia_dd_replication.md`.
- Its targets are measurements, never gates: each is scored in M9, or early as a peek (information only, `docs/verification/peek_log.md`), and its outcome is PASS, EXPLAINED DIVERGENCE (with the measurement showing the mechanism) or UNEXPLAINED, never a failure that blocks; like-for-like is checked first, and nothing is tuned, loosened or special-cased to pass (`docs/design/principia_dd_replication.md` § "12.3 Outcomes, the like-for-like check and the forbidden moves"). The tier each target binds (§ "12.2 Tiers"; a calibration takes its target's): PA-1: tier (a). Its calibrations are confirmed by the human with the M9 report.
- This task has no GPU run, so each of its (a) targets keeps its tier and reads "not scored yet: needs a GPU run" in M9's report, and the statistic its acceptance names, computed from the task's f64 runs, is recorded beside it at (b), its outcome and instrument stated. The tier is not relabelled; BZ-1C measures whether f32's statistics agree.
- N_scramble only, defined and built here, PA-1 being the target that runs on a chart; SL-1 (TASK-M9-23) reads it once a binary-plus-single chart exists. f_col is not built.
- The remap, the preset and the Inspector's side ratios are TASK-M9-45's, a build task, not scored.
