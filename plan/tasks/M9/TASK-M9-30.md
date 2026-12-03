# TASK-M9-30 — The raised-cap run: the targets recorded as "not evaluated within cap", evaluated at a calibrated raised horizon

- **Milestone:** M9
- **Depends on:** TASK-M9-02, TASK-M9-03, TASK-M9-05
- **Reviewers:** code, qa, physics
- **Pitfalls:** PIT-3
- **Size:** ~200 lines

## Goal
R-636 records every target past R-610's horizon cap as "not evaluated within cap", never as a failure, and queues a separate raised-cap run as a later task: this task. The 667 atlas rows with T > 200 that OC-1, OC-3 and OC-6 record that way are run on the validation harness at a raised cap, a calibration proposed here with its evidence and confirmed by the human with the M9 report. R-610's view cap is unchanged.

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
- Calibrations proposed here (R-71; human confirmation with the M9 report, then recorded in decisions.md): REQ-VAL-332.
- Added by R-636 (28 Oct 2026), the owner: "667 orbits past the T cap: record as "not evaluated within cap", never as failures; queue a separate raised-cap run as a later task." Applied per R-369: M4, after M3's runs that record the rows; one requirement, since a task must close one (`plan/check_plan.py`).
- The atlas data are used under CC BY 4.0, credited to https://www.threebodyorbits.com with `docs/incoming/2026-10-26_orbit_catalogues/CITATIONS.md`'s per-family credits, on every fixture, export and figure. `atlas-params.json` never enters the repo (`scripts/check_no_atlas_params.sh`).
- Reference data are read from the records named in each requirement's verify; the records stay records, and the contract is `principia_dd_replication.md`.
- *30 Oct 2026:* moved to M9, external replication, and renumbered: formerly TASK-M4-26 (milestone M4). Its targets are measurements, never gates: each is scored in M9, or early as a peek (information only, `docs/verification/peek_log.md`), and its outcome is PASS, EXPLAINED DIVERGENCE (with the measurement showing the mechanism) or UNEXPLAINED, never a failure that blocks; like-for-like is checked first, and nothing is tuned, loosened or special-cased to pass (`docs/design/principia_dd_replication.md` § "12.3 Outcomes, the like-for-like check and the forbidden moves"). The tier each binds is § "12.2 Tiers"'s: (b). Its calibrations are confirmed by the human with the M9 report, *was:* "at the M4 gate". Its Needs, REQ-VAL-201, REQ-VAL-218 and REQ-VAL-222, are M9's now too, kept as they were, their closers reachable through Depends on.
- *17 Nov 2026 (R-1033, the review queue decided and closed; logged in `plan/DECISIONS-LOG.md`):* RQ-643 decided: option (b) stands as R-800 applied it, the collinear targets (proposed OR02-1, OR03-1, MH89-1) compared only where the cap reaches and the source states; option (a), their past-cap parts run at a raised cap, joins this run only if R-610's cost measurement allows, by a criterion written before the run, and only once those rows are targets with requirements.
