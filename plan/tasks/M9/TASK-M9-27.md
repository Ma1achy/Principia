# TASK-M9-27 — Hudomal's return-proximity map over the Šuvakov plane and the butterfly III zoom (HU-1, HU-2)

- **Milestone:** M9
- **Depends on:** TASK-M9-13, TASK-M4-17, TASK-M3-11, TASK-M9-40
- **Reviewers:** code, qa, physics
- **Pitfalls:** PIT-3
- **Size:** ~250 lines

## Goal
The replication suite's targets HU-1, HU-2 run as engine tests (`principia_dd_replication.md`). The return-proximity map over (p₁, p₂) ∈ [0.3, 0.5] × [0.1, 0.5] must show Hudomal's bright candidate spots and dark collision lines (Fig. 8), with its minima at Table 23's points (HU-1). The butterfly III zoom must show three candidates, the middle one at (0.405916, 0.230163) with T = 13.866 (HU-2). Each tolerance is a calibration, proposed here with its evidence and confirmed by the human with the M9 report.

## References
- `docs/design/principia_dd_replication.md` § "5.12 Targets that wait for a chart, a diagnostic or data"
- `docs/design/principia_dd_replication.md` § "8.1 Carried over from the 25 Oct instruction"
- `docs/design/principia_dd_replication.md` § "8.2 Learnt since"
- `docs/design/principia_dd_replication.md` § "8.3 How the tasks apply them"
- `docs/notes/principia_validation_ground_truth_note.md` § "Four tiers of ground truth (increasing in what they prove)"
- `docs/notes/principia_validation_ground_truth_note.md` § "Chaos forbids pointwise comparison (exact vs structural)"

## Deliverables
- The maps on the Šuvakov-plane chart TASK-M9-40 builds, in Hudomal eq. (18)'s labelling; no chart is built here.
- The calibration proposals.

## Acceptance tests
- `cargo xtask gate replication --target HU-1` — the closure field on the Šuvakov-plane chart; each Table 23 minimum within the calibrated tolerance; the map reviewed by the physics reviewer; control: a map at m₃ = 2 must not show the equal-mass minima; each part's outcome recorded with its own tier, by § 12.2 ((b) at Table 23's minima; (a) for the map): PASS where that part's comparison above holds, otherwise EXPLAINED DIVERGENCE (with the measurement showing the mechanism) or UNEXPLAINED, never a merge condition, a part not yet scored reading "not scored" with what it waits on; the control still has to fire.
- `cargo xtask gate replication --target HU-1 --propose` — the proposal measures what sets the tolerance and states it, with its evidence; reviewer-checked, confirmed by the human with the M9 report and recorded in `decisions.md`.
- `cargo xtask gate replication --target HU-2` — as HU-1, zoomed; the middle candidate's position and period within the calibrated tolerance; each part's outcome recorded with its own tier, by § 12.2 ((b) at the exact point; (a) for the map): PASS where that part's comparison above holds, otherwise EXPLAINED DIVERGENCE (with the measurement showing the mechanism) or UNEXPLAINED, never a merge condition, a part not yet scored reading "not scored" with what it waits on.
- `cargo xtask gate replication --target HU-2 --propose` — the proposal measures what sets the tolerance and states it, with its evidence; reviewer-checked, confirmed by the human with the M9 report and recorded in `decisions.md`.

## Notes
- Calibrations proposed here (human confirmation with the M9 report, then recorded in decisions.md): the tolerances for HU-1 and HU-2.
- The middle body is body 1, at β = 0, Hudomal eq. (18)'s labelling.
- Reference data are read from the records named in each requirement's verify; the records stay records, and the contract is `principia_dd_replication.md`.
- Its targets are measurements, never gates: each is scored in M9, or early as a peek (information only, `docs/verification/peek_log.md`), and its outcome is PASS, EXPLAINED DIVERGENCE (with the measurement showing the mechanism) or UNEXPLAINED, never a failure that blocks; like-for-like is checked first, and nothing is tuned, loosened or special-cased to pass (`docs/design/principia_dd_replication.md` § "12.3 Outcomes, the like-for-like check and the forbidden moves"). The tier each target binds (§ "12.2 Tiers"; a calibration takes its target's): HU-1: tier (b) at Table 23's minima, tier (a) for the map; HU-2: tier (b) at the exact point, tier (a) for the map. Its calibrations are confirmed by the human with the M9 report.
- HU-1 and HU-2 are mixed targets, scored on two tiers (`principia_dd_replication.md` § 12.2), so each part records its own outcome and TASK-M9-37 reads them part by part; a GPU miss on the (b) part is expected, not a defect, and a single outcome would hide which instrument agreed.
- The Šuvakov-plane chart is one M9 task, TASK-M9-40, and this task depends on it; HU-1 and HU-2 run whole on it, with no closure part (HU-3 tests it).
