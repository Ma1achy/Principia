# TASK-M9-15 — The prototype's integrator and classifier numbers, reproduced or explained (tier D: D-1, D-2, D-4, D-5)

- **Milestone:** M9
- **Depends on:** TASK-M3-28, TASK-M3-32, TASK-M3-34, TASK-M3-01
- **Reviewers:** code, qa, physics
- **Pitfalls:** PIT-2, PIT-3
- **Size:** ~350 lines

## Goal
The replication suite's targets D-1, D-2, D-4, D-5 run as engine tests (`principia_dd_replication.md`). The figure-eight's fitted closure order under the default occupant must be reported beside the prototype's 2.40 with the landing clamp and 1.03 without, and under Aarseth–Zare beside 2.08 and 1.06; a difference must be explained by a measurement, the prototype's number never taken as ground truth (D-1). The default occupant's drift-field change under doubled re-registration on `config_stability` at 256² must be reported beside the prototype's chord, 4.832e-2 under Heggie against 5.162e-1 under Aarseth–Zare, the difference explained by a measurement where they differ (D-2). f32 against f64 outcome labels on near-field, 32 × 32, t = 13, under Heggie × RK4 on the CPU, must be measured and reported beside the prototype's Aarseth–Zare figures: 1022 of 1024 agreeing, 2 pixels with |dE/E| > 1, and 152 of 1024 flipping on the unconditioned branch (D-4). No escape must fire on the near-field chart by t = 13, as the prototype found (D-5). Each tolerance is a calibration, proposed here with its evidence and confirmed by the human with the M9 report.

## References
- `docs/design/principia_dd_replication.md` § "5.11 The prototype's results (tier D)"
- `docs/design/principia_dd_replication.md` § "8.1 Carried over from the 25 Oct instruction"
- `docs/design/principia_dd_replication.md` § "8.2 Learnt since"
- `docs/design/principia_dd_replication.md` § "8.3 How the tasks apply them"
- `docs/design/principia_dd_validation_orbits.md` § "1.2 Figure-eight — the canonical closure test"
- `docs/notes/principia_validation_ground_truth_note.md` § "Four tiers of ground truth (increasing in what they prove)"
- `docs/notes/principia_validation_ground_truth_note.md` § "Chaos forbids pointwise comparison (exact vs structural)"

## Deliverables
- `crates/validation/src/gates/prototype.rs`: each prototype number beside ours, under the default occupant and, where the prototype measured it there, Aarseth–Zare.
- A report naming each difference and the measurement that explains it; the calibration proposals.

## Acceptance tests
- `cargo xtask gate replication --target D-1` — the figure-eight closure ladder (one period, `|dr|` across an `eta`/step ladder with the fitted order), re-read; each order beside the prototype's; agreement within the calibrated tolerance, or the measurement that explains the difference recorded; control: the run with the landing clamp disabled must read the lower order; the outcome recorded with its tier: PASS where the comparison above holds, otherwise EXPLAINED DIVERGENCE (with the measurement showing the mechanism) or UNEXPLAINED, never a merge condition; the control still has to fire.
- `cargo xtask gate replication --target D-1 --propose` — the proposal measures what sets the tolerance and states it, with its evidence; reviewer-checked, confirmed by the human with the M9 report and recorded in `decisions.md`.
- `cargo xtask gate replication --target D-2` — the re-registration regression protocol (the drift field's sensitivity to doubling the sync-boundary re-registration count at fixed step size), re-read; within the calibrated tolerance or explained; control: the Aarseth–Zare run must read the larger chord; the outcome recorded with its tier: PASS where the comparison above holds, otherwise EXPLAINED DIVERGENCE (with the measurement showing the mechanism) or UNEXPLAINED, never a merge condition; the control still has to fire.
- `cargo xtask gate replication --target D-2 --propose` — the proposal measures what sets the tolerance and states it, with its evidence; reviewer-checked, confirmed by the human with the M9 report and recorded in `decisions.md`.
- `cargo xtask gate replication --target D-4` — the kernel at f32 and f64 on the CPU; label agreement within the calibrated tolerance, or the difference explained; control: an f32 run with the conditioning disabled must flip more labels; the outcome recorded with its tier: PASS where the comparison above holds, otherwise EXPLAINED DIVERGENCE (with the measurement showing the mechanism) or UNEXPLAINED, never a merge condition; the control still has to fire.
- `cargo xtask gate replication --target D-4 --propose` — the proposal measures what sets the tolerance and states it, with its evidence; reviewer-checked, confirmed by the human with the M9 report and recorded in `decisions.md`.
- `cargo xtask gate replication --target D-5` — the escape count over the near-field grid at t = 13 is 0; control: the same grid run to the default horizon must show escapes; the outcome recorded with its tier: PASS where the comparison above holds, otherwise EXPLAINED DIVERGENCE (with the measurement showing the mechanism) or UNEXPLAINED, never a merge condition; the control still has to fire.

## Notes
- Calibrations proposed here, each confirmed by the human with the M9 report and then recorded in decisions.md.
- Reference data are read from the records named in each requirement's verify; the records stay records, and the contract is `principia_dd_replication.md`.
- Its targets are measurements, never gates: each is scored in M9, or early as a peek (information only, `docs/verification/peek_log.md`), and its outcome is PASS, EXPLAINED DIVERGENCE (with the measurement showing the mechanism) or UNEXPLAINED, never a failure that blocks; like-for-like is checked first, and nothing is tuned, loosened or special-cased to pass (`docs/design/principia_dd_replication.md` § "12.3 Outcomes, the like-for-like check and the forbidden moves"). The tier each binds is § "12.2 Tiers"'s: (b). Its calibrations are confirmed by the human with the M9 report.
