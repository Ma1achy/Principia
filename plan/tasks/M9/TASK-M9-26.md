# TASK-M9-26 — Lehto's lifetime map at full resolution, and the shield's mirror symmetry (L-1, V-8 (a))

- **Milestone:** M9
- **Depends on:** TASK-M9-20, TASK-M4-17
- **Reviewers:** code, qa, physics
- **Pitfalls:** PIT-3
- **Size:** ~250 lines

## Goal
The replication suite's targets L-1, V-2/V-8 (a) run as engine tests (`principia_dd_replication.md`; R-594, R-629). Lehto et al.'s lifetime map's morphology — the 1:1 band, the odd resonances, the sea of tranquillity, the trenches and the symmetry — must appear in our lifetime map through the tested lens remap at full resolution, with L-3's statistic and L-5's controls re-measured there (L-1). A full-lens render of the lifetime map must be mirror-symmetric about both axes to rounding (V-2, V-8 (a)). Each tolerance is a calibration, proposed here with its evidence and confirmed by the human with the M9 report.

## References
- `docs/design/principia_dd_replication.md` § "5.9 Region D: maps and statistics"
- `docs/design/principia_dd_replication.md` § "8.1 Carried over from the 25 Oct instruction"
- `docs/design/principia_dd_replication.md` § "8.2 Learnt since"
- `docs/design/principia_dd_replication.md` § "8.3 How the tasks apply them"
- `docs/notes/principia_validation_ground_truth_note.md` § "Four tiers of ground truth (increasing in what they prove)"
- `docs/notes/principia_validation_ground_truth_note.md` § "Chaos forbids pointwise comparison (exact vs structural)"

## Deliverables
- The full-resolution lifetime map from the uniform-grid survey, through the lens remap; the mirror-symmetry check; the calibration proposal.

## Acceptance tests
- `cargo xtask gate replication --target L-1 --render` — the figure beside the paper's; the full-resolution map from the uniform-grid survey, reviewed against Fig. 1 by the physics reviewer; L-3's statistic at its calibrated level; control: the map without the lens remap must misplace the band; the physics reviewer compares them; the outcome recorded with its tier: PASS where the comparison above holds, otherwise EXPLAINED DIVERGENCE (with the measurement showing the mechanism) or UNEXPLAINED, never a merge condition; the control still has to fire.
- `cargo xtask gate replication --target V-8a` — the render against its two mirror images, pixel by pixel, within REQ-VAL-292; control: a render with one body's mass changed must break the symmetry; the outcome recorded with its tier: PASS where the comparison above holds, otherwise EXPLAINED DIVERGENCE (with the measurement showing the mechanism) or UNEXPLAINED, never a merge condition; the control still has to fire.
- `cargo xtask gate replication --target V-8a --propose` — the proposal measures what sets the tolerance and states it, with its evidence; reviewer-checked, confirmed by the human with the M9 report and recorded in `decisions.md`.

## Notes
- Calibrations proposed here (R-71; human confirmation with the M9 report, then recorded in decisions.md): REQ-VAL-292.
- Reference data are read from the records named in each requirement's verify; the records stay records, and the contract is `principia_dd_replication.md`.
- *30 Oct 2026:* moved to M9, external replication, and renumbered: formerly TASK-M4-22 (milestone M4). Its targets are measurements, never gates: each is scored in M9, or early as a peek (information only, `docs/verification/peek_log.md`), and its outcome is PASS, EXPLAINED DIVERGENCE (with the measurement showing the mechanism) or UNEXPLAINED, never a failure that blocks; like-for-like is checked first, and nothing is tuned, loosened or special-cased to pass (`docs/design/principia_dd_replication.md` § "12.3 Outcomes, the like-for-like check and the forbidden moves"). The tier each target binds (§ "12.2 Tiers"; a calibration takes its target's): L-1: tier (a); V-2 / V-8 (a): tier (b). *Was:* "The tier each binds is § '12.2 Tiers''s: (b); (b); (a) statistically or qualitatively." (corrected 30 Oct 2026 to the owner's confirmation of the tier reading, R-649). Its calibrations are confirmed by the human with the M9 report, *was:* "at the M4 gate".
