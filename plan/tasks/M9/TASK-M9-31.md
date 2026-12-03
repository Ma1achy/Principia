# TASK-M9-31 — Deep zooms of the shield: Lehto's 3.125×10⁻⁶ zoom and Valtonen et al.'s three windows (L-2, V-8 (b))

- **Milestone:** M9
- **Depends on:** TASK-M9-26, TASK-M6-08
- **Reviewers:** code, qa, physics
- **Pitfalls:** PIT-3
- **Size:** ~150 lines

## Goal
The replication suite's targets L-2, V-8 (b) run as engine tests (`principia_dd_replication.md`; R-594, R-629). The three-part yellow area of Lehto et al.'s Figs. 2 and 3, and the 3.125×10⁻⁶ zoom, must appear in our deep zoom (L-2). Banded structure must persist in the three zoom windows of Valtonen et al. 2016's Figs. 4.5–4.7 (V-8 (b)).

## References
- `docs/design/principia_dd_replication.md` § "5.9 Region D: maps and statistics"
- `docs/design/principia_dd_replication.md` § "8.1 Carried over from the 25 Oct instruction"
- `docs/design/principia_dd_replication.md` § "8.2 Learnt since"
- `docs/design/principia_dd_replication.md` § "8.3 How the tasks apply them"
- `docs/notes/principia_validation_ground_truth_note.md` § "Four tiers of ground truth (increasing in what they prove)"
- `docs/notes/principia_validation_ground_truth_note.md` § "Chaos forbids pointwise comparison (exact vs structural)"

## Deliverables
- The zooms rendered and reviewed against the figures.

## Acceptance tests
- `cargo xtask gate replication --target L-2 --render` — the figure beside the paper's; the zoom rendered and reviewed by the physics reviewer against the figures; control: the zoom at a point off the area must not show it; the physics reviewer compares them; the outcome recorded with its tier: PASS where the comparison above holds, otherwise EXPLAINED DIVERGENCE (with the measurement showing the mechanism) or UNEXPLAINED, never a merge condition; the control still has to fire.
- `cargo xtask gate replication --target V-8b --render` — the figure beside the paper's; the windows rendered and reviewed by the physics reviewer; control: a window placed in the sea of tranquillity must show no bands; the physics reviewer compares them; the outcome recorded with its tier: PASS where the comparison above holds, otherwise EXPLAINED DIVERGENCE (with the measurement showing the mechanism) or UNEXPLAINED, never a merge condition; the control still has to fire.

## Notes
- Reference data are read from the records named in each requirement's verify; the records stay records, and the contract is `principia_dd_replication.md`.
- *30 Oct 2026:* moved to M9, external replication, and renumbered: formerly TASK-M6-52 (milestone M6). Its targets are measurements, never gates: each is scored in M9, or early as a peek (information only, `docs/verification/peek_log.md`), and its outcome is PASS, EXPLAINED DIVERGENCE (with the measurement showing the mechanism) or UNEXPLAINED, never a failure that blocks; like-for-like is checked first, and nothing is tuned, loosened or special-cased to pass (`docs/design/principia_dd_replication.md` § "12.3 Outcomes, the like-for-like check and the forbidden moves"). The tier each target binds (§ "12.2 Tiers"; a calibration takes its target's): L-2: tier (a); V-8 (b): tier (a). *Was:* "The tier each binds is § '12.2 Tiers''s: (b); (a) statistically or qualitatively." (corrected 30 Oct 2026 to the owner's confirmation of the tier reading, R-649).
