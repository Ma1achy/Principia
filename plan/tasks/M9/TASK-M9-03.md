# TASK-M9-03 — Published against refined: each atlas source's published initial conditions measured (OC-3)

- **Milestone:** M9
- **Depends on:** TASK-M9-02
- **Reviewers:** code, qa, physics
- **Pitfalls:** PIT-3
- **Size:** ~200 lines

## Goal
The replication suite's targets OC-3 run as engine tests (`principia_dd_replication.md`). For every atlas row it runs, our closure after one period integrated from the published initial conditions (`pub_*`) must be measured and recorded beside the row's `closure_published`, as a measurement of each source's published initial conditions; for the five Li & Liao 2017 rows whose high-precision values are Hristov et al.'s, the closure from the 10-digit published values must be recorded beside the high-precision record's agreement figures (OC-3). Each tolerance is a calibration, proposed here with its evidence and confirmed by the human with the M9 report.

## References
- `docs/design/principia_dd_replication.md` § "5.2 The orbit atlas"
- `docs/design/principia_dd_replication.md` § "8.1 Carried over from the 25 Oct instruction"
- `docs/design/principia_dd_replication.md` § "8.2 Learnt since"
- `docs/design/principia_dd_replication.md` § "8.3 How the tasks apply them"
- `docs/notes/principia_validation_ground_truth_note.md` § "Four tiers of ground truth (increasing in what they prove)"
- `docs/notes/principia_validation_ground_truth_note.md` § "Chaos forbids pointwise comparison (exact vs structural)"

## Deliverables
- `crates/validation/src/gates/atlas_published.rs`: our closure from `pub_*` beside `closure_published`, every row outside the band listed with both numbers; Li & Liao 2017's five rows beside `docs/incoming/2026-10-27_hp_ics/agreement.txt`'s figures.
- The calibration proposal for the agreement band.

## Acceptance tests
- `cargo xtask gate replication --target OC-3` — per row our closure from pub_* under the default occupant at f64 beside closure_published; rows within the calibrated band counted, every row outside it listed with both numbers, never failed (the orbit-catalogue instruction's item 3); rows with T > 200 recorded as "not evaluated within cap", never failed; control: on a row whose catalogued published closure exceeds 1e-6, the run from ref_* must close better than the run from pub_*; the outcome recorded with its tier: PASS where the comparison above holds, otherwise EXPLAINED DIVERGENCE (with the measurement showing the mechanism) or UNEXPLAINED, never a merge condition; the control still has to fire.
- `cargo xtask gate replication --target OC-3 --propose` — the proposal measures what sets the tolerance and states it, with its evidence; reviewer-checked, confirmed by the human with the M9 report and recorded in `decisions.md`.
- `scripts/check_no_atlas_params.sh` — prints `ok`: `atlas-params.json` is not committed, and nothing in this task reads it.

## Notes
- Calibrations proposed here, each confirmed by the human with the M9 report and then recorded in decisions.md.
- The atlas data are used under CC BY 4.0, credited to https://www.threebodyorbits.com with `docs/incoming/2026-10-26_orbit_catalogues/CITATIONS.md`'s per-family credits, on every fixture, export and figure. `atlas-params.json` never enters the repo (`scripts/check_no_atlas_params.sh`); no task may commit it.
- 667 atlas rows have T > 200, past the cap; they are recorded as "not evaluated within cap", counted and named, never as failures; TASK-M9-30 runs them at a raised cap.
- One of the orbit catalogue's six tests (`docs/incoming/2026-10-26_orbit_catalogues/INSTRUCTION_orbit_catalogues_2026-10-26.md` § "What to do with it (an addition to tier A)").
- Reference data are read from the records named in each requirement's verify; the records stay records, and the contract is `principia_dd_replication.md`.
- Its targets are measurements, never gates: each is scored in M9, or early as a peek (information only, `docs/verification/peek_log.md`), and its outcome is PASS, EXPLAINED DIVERGENCE (with the measurement showing the mechanism) or UNEXPLAINED, never a failure that blocks; like-for-like is checked first, and nothing is tuned, loosened or special-cased to pass (`docs/design/principia_dd_replication.md` § "12.3 Outcomes, the like-for-like check and the forbidden moves"). The tier each binds is § "12.2 Tiers"'s: (b). Its calibrations are confirmed by the human with the M9 report.
