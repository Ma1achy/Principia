# TASK-M9-32 — The prototype's Chazy-classifier numbers against Fewbody, reproduced or explained (D-3)

- **Milestone:** M9
- **Depends on:** TASK-M7-35, TASK-M7-36
- **Reviewers:** code, qa, physics
- **Pitfalls:** PIT-3
- **Size:** ~200 lines

## Goal
The replication suite's targets D-3 run as engine tests (`principia_dd_replication.md`). The Chazy classifier must make no wrong commit on E < 0 at any playhead, and its median first correct label must be reported beside the prototype's 51.6 / 40.8 against Fewbody's 69.6 / 69.6 (δ = 1e-5), on the drill-down's § 4.1 fixtures, the difference explained by a measurement where they differ (D-3). Each tolerance is a calibration, proposed here with its evidence and confirmed by the human with the M9 report.

## References
- `docs/design/principia_dd_replication.md` § "5.11 The prototype's results (tier D)"
- `docs/design/principia_dd_replication.md` § "8.1 Carried over from the 25 Oct instruction"
- `docs/design/principia_dd_replication.md` § "8.2 Learnt since"
- `docs/design/principia_dd_replication.md` § "8.3 How the tasks apply them"
- `docs/notes/principia_validation_ground_truth_note.md` § "Four tiers of ground truth (increasing in what they prove)"
- `docs/notes/principia_validation_ground_truth_note.md` § "Chaos forbids pointwise comparison (exact vs structural)"

## Deliverables
- `crates/validation/src/gates/chazy_prototype.rs`: the wrong-commit count and the medians beside the prototype's; the calibration proposal.

## Acceptance tests
- `cargo xtask gate replication --target D-3` — the § 4.1 table's fixtures; the wrong-commit count is 0; the medians within the calibrated band or explained; control: a classifier variant that commits at the first B-so-far must make a wrong commit; each part's outcome recorded with its own tier, by § 12.2 ((b) on the fixtures; (a) for the medians): PASS where that part's comparison above holds, otherwise EXPLAINED DIVERGENCE (with the measurement showing the mechanism) or UNEXPLAINED, never a merge condition, a part not yet scored reading "not scored" with what it waits on; this task has no GPU run, so the (a) part reads "not scored yet: needs a GPU run", and the same statistic from its f64 runs is recorded beside it at (b), its outcome and instrument stated; the control still has to fire.
- `cargo xtask gate replication --target D-3 --propose` — the proposal measures what sets the tolerance and states it, with its evidence; reviewer-checked, confirmed by the human with the M9 report and recorded in `decisions.md`.

## Notes
- Calibrations proposed here (human confirmation with the M9 report, then recorded in decisions.md): the band for D-3's medians.
- Reference data are read from the records named in each requirement's verify; the records stay records, and the contract is `principia_dd_replication.md`.
- Its targets are measurements, never gates: each is scored in M9, or early as a peek (information only, `docs/verification/peek_log.md`), and its outcome is PASS, EXPLAINED DIVERGENCE (with the measurement showing the mechanism) or UNEXPLAINED, never a failure that blocks; like-for-like is checked first, and nothing is tuned, loosened or special-cased to pass (`docs/design/principia_dd_replication.md` § "12.3 Outcomes, the like-for-like check and the forbidden moves"). The tier each target binds (§ "12.2 Tiers"; a calibration takes its target's): D-3: tier (b) on the fixtures, tier (a) for the medians. Its calibrations are confirmed by the human with the M9 report.
- D-3 is a mixed target, scored on two tiers (`principia_dd_replication.md` § 12.2), so each part records its own outcome and TASK-M9-37 reads them part by part; a GPU miss on the (b) part is expected, not a defect, and a single outcome would hide which instrument agreed.
- The (a) part of this mixed target reads "not scored yet: needs a GPU run", with the f64 statistic recorded beside it at (b), its instrument stated; the (b) part is unaffected.
