# TASK-M9-23 — Binary-plus-single targets: Trani et al.'s planar row, Manwadkar et al.'s escape probabilities, Stone & Leigh's closed forms (TR-1, MK-1, SL-1)

- **Milestone:** M9
- **Depends on:** TASK-M3-34, TASK-M2-79
- **Reviewers:** code, qa, physics
- **Pitfalls:** PIT-2, PIT-3
- **Size:** ~350 lines

## Goal
The replication suite's targets TR-1, MK-1, SL-1 run as engine tests (`principia_dd_replication.md`). The inclination-0 row of Trani et al. 2024's map, as a one-dimensional scan in binary phase, must reproduce the escaper sequence and the regularity statistic f_col (TR-1). Per-body escape probabilities over Manwadkar et al. 2021's eight mass sets must be measured in a planar re-run and compared as distributions with their Table 2, Table 1 for the mass sets (MK-1). Binned binary energy and eccentricity distributions must be compared with Stone & Leigh 2019's planar closed forms, with the cut N_scramble ≥ 2 (SL-1). Each tolerance is a calibration, proposed here with its evidence and confirmed by the human with the M9 report.

## References
- `docs/design/principia_dd_replication.md` § "5.12 Targets that wait for a chart, a diagnostic or data"
- `docs/design/principia_dd_replication.md` § "8.1 Carried over from the 25 Oct instruction"
- `docs/design/principia_dd_replication.md` § "8.2 Learnt since"
- `docs/design/principia_dd_replication.md` § "8.3 How the tasks apply them"
- `docs/notes/principia_validation_ground_truth_note.md` § "Four tiers of ground truth (increasing in what they prove)"
- `docs/notes/principia_validation_ground_truth_note.md` § "Chaos forbids pointwise comparison (exact vs structural)"

## Deliverables
- No binary-plus-single chart is built, nor f_col; the transcriptions and `crates/validation/src/gates/binary_single.rs` wait for a chart.
- `crates/validation/src/gates/binary_single.rs`; the calibration proposals.

## Acceptance tests
- `cargo xtask gate replication --target TR-1 --render` — the figure beside the paper's; the scan on a binary-plus-single chart, f_col for its colouring; reviewed by the physics reviewer against the figure; control: a scan at a different binary eccentricity must differ; the physics reviewer compares them; the outcome recorded with its tier: PASS where the comparison above holds, otherwise EXPLAINED DIVERGENCE (with the measurement showing the mechanism) or UNEXPLAINED, never a merge condition; the control still has to fire.
- `cargo xtask gate replication --target MK-1` — Table 2, and Table 1's mass sets, transcribed twice (rule 2); a statistic at the calibrated level; their runs are 3D, so the comparison is of a different experiment, which the report states; control: masses relabelled must move the probabilities; the outcome recorded with its tier: PASS where the comparison above holds, otherwise EXPLAINED DIVERGENCE (with the measurement showing the mechanism) or UNEXPLAINED, never a merge condition; the control still has to fire.
- `cargo xtask gate replication --target MK-1 --propose` — the proposal measures what sets the tolerance and states it, with its evidence; reviewer-checked, confirmed by the human with the M9 report and recorded in `decisions.md`.
- `cargo xtask gate replication --target SL-1` — the closed forms transcribed (rule 2); N_scramble as TASK-M9-24 defines it; a statistic at the calibrated level; control: the 3D forms must fail; the outcome recorded with its tier: PASS where the comparison above holds, otherwise EXPLAINED DIVERGENCE (with the measurement showing the mechanism) or UNEXPLAINED, never a merge condition; the control still has to fire.
- `cargo xtask gate replication --target SL-1 --propose` — the proposal measures what sets the tolerance and states it, with its evidence; reviewer-checked, confirmed by the human with the M9 report and recorded in `decisions.md`.
- `git diff --no-index` of each fixture table's two transcriptions — empty, or each difference settled against the page and recorded beside the fixture, before the fixture is committed.

## Notes
- Calibrations proposed here (human confirmation with the M9 report, then recorded in decisions.md): the tolerances for MK-1 and SL-1.
- Every published table this task commits as a fixture is transcribed twice, independently, and the two copies are diffed before the commit, each row recording its page; both copies and the diff stay beside the fixture. A table a record has already transcribed twice and diffed is copied with its sha256 and the record's diff cited. Never tune to match: a disagreement with the paper goes to `REVIEW_QUEUE.md` with both numbers, and the fixture is not edited.
- Reference data are read from the records named in each requirement's verify; the records stay records, and the contract is `principia_dd_replication.md`.
- Its targets are measurements, never gates: each is scored in M9, or early as a peek (information only, `docs/verification/peek_log.md`), and its outcome is PASS, EXPLAINED DIVERGENCE (with the measurement showing the mechanism) or UNEXPLAINED, never a failure that blocks; like-for-like is checked first, and nothing is tuned, loosened or special-cased to pass (`docs/design/principia_dd_replication.md` § "12.3 Outcomes, the like-for-like check and the forbidden moves"). The tier each target binds (§ "12.2 Tiers"; a calibration takes its target's): TR-1: tier (a); MK-1: tier (a); SL-1: tier (a). Its calibrations are confirmed by the human with the M9 report.
- TR-1, MK-1 and SL-1 are binary-plus-single scatterings, not hierarchical triples, so the parking of hierarchical triples does not reach them. Heggie & Sweatman 1991 (question 15) is treated the same, with no requirement. SL-1's N_scramble is TASK-M9-24's.
- This task has no GPU run, so each of its (a) targets keeps its tier and reads "not scored yet: needs a GPU run" in M9's report, and the statistic its acceptance names, computed from the task's f64 runs, is recorded beside it at (b), its outcome and instrument stated. The tier is not relabelled; BZ-1C measures whether f32's statistics agree.
- TR-1, MK-1 and SL-1 score on TASK-M2-79's binary-plus-single chart, TR-1's colouring with its f_col, and MK-1 is labelled a planar re-run of a 3D experiment, not a direct replication.
