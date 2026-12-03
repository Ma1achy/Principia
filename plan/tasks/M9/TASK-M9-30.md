# TASK-M9-30 — The raised-cap run: the targets recorded as "not evaluated within cap", evaluated at a calibrated raised horizon

- **Milestone:** M9
- **Depends on:** TASK-M9-02, TASK-M9-03, TASK-M9-05
- **Reviewers:** code, qa, physics
- **Pitfalls:** PIT-3
- **Size:** ~200 lines

## Goal
Every target past the horizon cap is recorded as "not evaluated within cap", never as a failure; this task is the separate raised-cap run. The 667 atlas rows with T > 200 that OC-1, OC-3 and OC-6 record that way are run on the validation harness at a raised cap, a calibration proposed here with its evidence and confirmed by the human with the M9 report. The view cap is unchanged.

## References
- `docs/design/principia_dd_replication.md` § "5.2 The orbit atlas"
- `docs/design/principia_dd_replication.md` § "8.2 Learnt since"

## Deliverables
- The raised-cap run on the validation harness: every atlas row recorded as "not evaluated within cap" by OC-1, OC-3 and OC-6, evaluated with their measures at the raised cap; a row still past it stays "not evaluated within cap".
- The calibration proposal for the raised cap, with its evidence: the recorded rows' periods (the longest is T = 886.09) and the run's measured cost.

## Acceptance tests
- `cargo xtask gate replication --target raised-cap --propose` — CALIBRATION: the cap proposed from the recorded rows' periods and the measured cost of the run; the run's report lists every row it evaluates with OC-1's, OC-3's and OC-6's measures, and every row still past the raised cap as "not evaluated within cap", never as a failure; control: a row past the raised cap must read "not evaluated within cap", not pass or fail; reviewer-checked, confirmed by the human with the M9 report and recorded in `decisions.md`.
- `scripts/check_no_atlas_params.sh` — prints `ok`: `atlas-params.json` is not committed, and nothing in this task reads it.

## Notes
- Calibrations proposed here (human confirmation with the M9 report, then recorded in decisions.md): the raised cap.
- The atlas data are used under CC BY 4.0, credited to https://www.threebodyorbits.com with `docs/incoming/2026-10-26_orbit_catalogues/CITATIONS.md`'s per-family credits, on every fixture, export and figure. `atlas-params.json` never enters the repo (`scripts/check_no_atlas_params.sh`).
- Reference data are read from the records named in each requirement's verify; the records stay records, and the contract is `principia_dd_replication.md`.
- Its targets are measurements, never gates: each is scored in M9, or early as a peek (information only, `docs/verification/peek_log.md`), and its outcome is PASS, EXPLAINED DIVERGENCE (with the measurement showing the mechanism) or UNEXPLAINED, never a failure that blocks; like-for-like is checked first, and nothing is tuned, loosened or special-cased to pass (`docs/design/principia_dd_replication.md` § "12.3 Outcomes, the like-for-like check and the forbidden moves"). The tier each target binds (§ "12.2 Tiers"): (b). Its calibrations are confirmed by the human with the M9 report.
- The collinear targets (proposed OR02-1, OR03-1, MH89-1) are compared only where the cap reaches and the source states; their past-cap parts join this run only if the cost measurement allows, by a criterion written before the run, and only once those rows are targets with requirements.
