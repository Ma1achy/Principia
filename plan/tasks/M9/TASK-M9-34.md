# TASK-M9-34 — The atlas's free-fall orbits marked on the closure field, one plane per mass set (AT-D2)

- **Milestone:** M9
- **Depends on:** TASK-M9-06, TASK-M8-74, TASK-M4-15
- **Reviewers:** code, qa, physics
- **Pitfalls:** PIT-3
- **Size:** ~200 lines

## Goal
The replication suite's targets AT-D2 run as engine tests (`principia_dd_replication.md`; R-594, R-629). A Result of the closure field on the latent chart's `z_q = 0` plane must mark the atlas's 311 free-fall orbits on the nine planes of their nine mass sets, and each must sit at low closure by REQ-VAL-137's threshold (AT-D2).

## References
- `docs/design/principia_dd_replication.md` § "5.2 The orbit atlas"
- `docs/design/principia_dd_replication.md` § "8.1 Carried over from the 25 Oct instruction"
- `docs/design/principia_dd_replication.md` § "8.2 Learnt since"
- `docs/design/principia_dd_replication.md` § "8.3 How the tasks apply them"
- `docs/design/principia_dd_validation_orbits.md` § "6.1 Why rendering beats searching"
- `docs/notes/principia_validation_ground_truth_note.md` § "Four tiers of ground truth (increasing in what they prove)"
- `docs/notes/principia_validation_ground_truth_note.md` § "Chaos forbids pointwise comparison (exact vs structural)"

## Deliverables
- One Result per mass set on the latent `z_q = 0` plane, at f32 (what scores: the GPU explorer's f32 output) and at f64 (beside it, as information), with the 311 orbits marked, the atlas's credit line on each figure.

## Acceptance tests
- `cargo xtask gate replication --target AT-D2` — scored on tier (a): the GPU explorer's f32 output per mass set, uniform; each orbit's pixel against REQ-VAL-137's threshold; the f64 Result run beside it and recorded as information, an explained divergence between the two a precision-tier finding; the figure carries the atlas's credit line; control: the markers moved by a pixel row must miss the low closure; the outcome recorded with its tier: PASS where the comparison above holds, otherwise EXPLAINED DIVERGENCE (with the measurement showing the mechanism) or UNEXPLAINED, never a merge condition; the control still has to fire.
- `scripts/check_no_atlas_params.sh` — prints `ok`: `atlas-params.json` is not committed, and nothing in this task reads it.

## Notes
- The atlas data are used under CC BY 4.0, credited to https://www.threebodyorbits.com with `docs/incoming/2026-10-26_orbit_catalogues/CITATIONS.md`'s per-family credits, on every fixture, export and figure. `atlas-params.json` never enters the repo (`scripts/check_no_atlas_params.sh`); no task may commit it.
- Reference data are read from the records named in each requirement's verify; the records stay records, and the contract is `principia_dd_replication.md`.
- *30 Oct 2026:* moved to M9, external replication, and renumbered: formerly TASK-M8-98 (milestone M8). Its targets are measurements, never gates: each is scored in M9, or early as a peek (information only, `docs/verification/peek_log.md`), and its outcome is PASS, EXPLAINED DIVERGENCE (with the measurement showing the mechanism) or UNEXPLAINED, never a failure that blocks; like-for-like is checked first, and nothing is tuned, loosened or special-cased to pass (`docs/design/principia_dd_replication.md` § "12.3 Outcomes, the like-for-like check and the forbidden moves"). The tier each target binds (§ "12.2 Tiers"; a calibration takes its target's): AT-D2: tier (a) (R-653, RQ-622 (c): scored on tier (a), the f64 Result beside it as information; *was:* "its scoring on an f64 Result waits on RQ-622"). *Was:* "The tier each binds is § '12.2 Tiers''s: (b); (a) statistically or qualitatively." (corrected 30 Oct 2026 to the owner's confirmation of the tier reading, R-649).
- *1 Nov 2026 (R-653; code review 5730587922 of PR #375, C3; applied per R-369):* the GPU explorer's f32 output this task scores is a Result at f32: the survey kernel on the GPU, TASK-M4-17's uniform path, as TASK-M8-74 builds it. TASK-M8-74 therefore needs no explorer dependency beside it. The f64 Result is the same job at f64.
