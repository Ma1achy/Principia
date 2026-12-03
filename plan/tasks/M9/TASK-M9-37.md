# TASK-M9-37 — M9's report: every external target with its tier, outcome and like-for-like checks

- **Milestone:** M9
- **Depends on:** TASK-M9-01, TASK-M9-02, TASK-M9-03, TASK-M9-04, TASK-M9-05, TASK-M9-06, TASK-M9-07, TASK-M9-08, TASK-M9-10, TASK-M9-11, TASK-M9-12, TASK-M9-13, TASK-M9-14, TASK-M9-15, TASK-M9-16, TASK-M9-17, TASK-M9-18, TASK-M9-19, TASK-M9-20, TASK-M9-21, TASK-M9-26, TASK-M9-28, TASK-M9-30, TASK-M9-31, TASK-M9-32, TASK-M9-33, TASK-M9-34, TASK-M9-36
- **Reviewers:** code, qa, physics
- **Pitfalls:** none
- **Size:** ~200 lines

## Goal
M9 exits on this report, not a gate. It lists every M9 target with its tier, its outcome (PASS, EXPLAINED DIVERGENCE or UNEXPLAINED), its like-for-like checks and, for an explained divergence, the measurement showing the mechanism. A target not yet scored, waiting on a ruling or data, is listed "not scored" with what it waits on, never as a failure. Every M9 calibration is put to the human with it, or, where its proposal has not landed (the range of ε, TASK-M9-39's, or the calibration of a target listed "not scored"), listed with what it waits on, and the owner reviews it.

## References
- `docs/design/principia_dd_replication.md` § "12. Targets are measurements: tiers, outcomes and M9"
- `docs/design/principia_dd_replication.md` § "12.1 What stays continuous, and what moves to M9"
- `docs/design/principia_dd_replication.md` § "12.2 Tiers"
- `docs/design/principia_dd_replication.md` § "12.3 Outcomes, the like-for-like check and the forbidden moves"
- `docs/design/principia_dd_replication.md` § "12.4 The tasks in M9"
- `docs/design/principia_dd_replication.md` § "12.5 Peeks"

## Deliverables
- `docs/verification/m9_report.md` — the report, one row for each row of `principia_dd_replication.md` § 12.2's table and no others, from the scoring commands' outputs where they exist. So no row for a calibration, which is in the list below; for the three requirements of TASK-M9-39, a build task and not scored; for TASK-M9-40's chart, a build task and not scored; for TASK-M9-41's candidate original results, a build task and not scored; for the report itself; or for TASK-M9-38's definition, which follows the report and has no target. TASK-M9-30's raised-cap run is read in OC-1's, OC-3's and OC-6's rows.
- The list of M9 calibrations for the human, each with its target's tier (§ 12.2) and its proposal or, where that has not landed (the range of ε if TASK-M9-39 has not; the calibration of a target listed "not scored"), what it waits on.

## Acceptance tests
- Review (physics): the report has one row for each row of `principia_dd_replication.md` § 12.2's table and no others, so none for a calibration, TASK-M9-39's three requirements (a build task, not scored), TASK-M9-40's chart (a build task, not scored), TASK-M9-41's three requirements (a build task, not scored), the report itself or TASK-M9-38's definition (which follows the report and has no target); each scored row has its tier, its outcome, its like-for-like checks and, for an explained divergence, the measurement, with a mixed target's exact part and its statistical or qualitative part each carrying their own tier and outcome, a part not yet scored reading "not scored" with what it waits on, in a task with no GPU run its (a) part reading "not scored yet: needs a GPU run" with the f64 statistic beside it at (b), its instrument stated, and Q-4's (ii) with no tier, a task not yet run having no f64 statistic, so that its row reads its own "not scored" reason and the no-GPU-run reading applies once it has run, a definition's row reading the outcome of the target it serves, counted once in that target's row, otherwise its approval, and an information run § 12.2 names sitting beside the score; a row not yet scored reads "not scored" with what it waits on, never a failure; every M9 calibration is in the list, with its target's tier and its proposal or what it waits on; the peek log's rows are cited, never counted as scores.

## Notes
- It depends on every M9 scoring task that can run now. A task whose target cannot yet be scored is listed "not scored" with what it waits on, and the report is updated when it runs: TASK-M9-07's Yasko & Orlov half, on Yasko & Orlov 2015 being in the repo; TASK-M9-09, on TM-1's data being accepted (Tanikawa & Mikkola 2021's tables are under `docs/incoming/2026-10-29_research_batches/tanikawa_mikkola_2021/`, but their unblocking of the task is not yet accepted). Each rejoins this task's dependencies once it is unblocked; TASK-M9-07 has, its Standish half and one-orbit check running now and its Yasko & Orlov half alone listed "not scored". TASK-M9-33 and TASK-M9-34 are dependencies, and B-2 is scored within TASK-M9-16. A wait holds only the affected part or row, which reads "not scored", so the tasks it touches stay in Depends on; TASK-M9-28 is one, TS-1 running on the field and V-7 listed "not scored" inside it.
- The report's file name, `docs/verification/m9_report.md`, is chosen to sit beside the peek log.
- The rows are § 12.2's table, which is every target and only targets: 81 rows, 77 requirements with no `kind` and four definitions (the Burrau structural feature set, the syzygy-counting convention for OC-5, the syzygy-symbol field of TS-1 and V-7 in TASK-M9-28, and N_scramble in TASK-M9-24). TASK-M9-40's chart is a build task's and has no row. The 56 calibrations of those targets go in the list. A row marked "not scored" has no outcome, so the fields are required of scored rows only; a mixed target has two parts scored on two tiers (§ 12.2), so each part has its own; and 10 calibrations beyond the range of ε belong to tasks this report does not wait on (those of TASK-M9-09, TASK-M9-22 (two), TASK-M9-23 (two), TASK-M9-24, TASK-M9-25, TASK-M9-27 (two) and TASK-M9-28), so they too may have no proposal yet.
- The parts are § 12.2's: "on (b) for its exact part and on (a) for its statistical or qualitative part". HU-1 and HU-2 have a qualitative part and no statistical one. A part can wait while the other is scored, so "not scored" holds of a part as of a row.
- In a task with no GPU run (seven of the nine mixed targets and 24 rows that are (a) throughout), each statistical or qualitative (a) part reads "not scored yet: needs a GPU run", the f64 statistic beside it at (b), its instrument stated; Q-4's (ii) has no tier.
- A definition's row reads the outcome of the target it serves, counted once in that target's row, and otherwise records the approval; the syzygy-symbol field and N_scramble likewise.
- V-11 (TASK-M9-25) is parked with the hierarchical triples, so its row reads "not scored: parked" and its calibration has no proposal while it is.
- Listed "not scored", each with its reason: V-7 (until Chernin et al.'s definitions are in hand) and LLL-1 ("no continuation"); TASK-M9-27 and TASK-M9-35 wait on TASK-M9-40, the Šuvakov-plane chart, which this task does not wait on.
- A statistical target scored on tier (a) alone reads "f32; f64 agreement not yet measured" in the report until BZ-1C reports.
