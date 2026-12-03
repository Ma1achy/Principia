# TASK-M9-35 — The Šuvakov plane rendered, at equal masses and at the eight values of m₃, and OC-4 there (AT-D1, AT-D3, OC-4 on the Šuvakov plane)

- **Milestone:** M9
- **Depends on:** TASK-M9-33, TASK-M9-40
- **Reviewers:** code, qa, physics
- **Pitfalls:** PIT-3
- **Size:** ~250 lines

## Goal
The replication suite's targets OC-4 on the Šuvakov plane, AT-D1, AT-D3 run as engine tests (`principia_dd_replication.md`). OC-4's comparison must be made for the atlas orbits on the Šuvakov plane, at equal masses (1,759 rows) and at the eight values of m₃ (1,350 rows), on a chart over that plane (OC-4 on the Šuvakov plane). The Šuvakov plane must be rendered at equal masses with all 1,759 atlas orbits on it marked and the stable ones highlighted, on the papers' axes (AT-D1). The Šuvakov plane must be rendered at each of the eight values of m₃ the atlas holds (0.5, 0.75, 2, 4, 5, 8, 10, 1.001), each with its orbits marked (AT-D3).

## References
- `docs/design/principia_dd_replication.md` § "5.12 Targets that wait for a chart, a diagnostic or data"
- `docs/design/principia_dd_replication.md` § "4.3 The atlas's slice families"
- `docs/design/principia_dd_replication.md` § "8.1 Carried over from the 25 Oct instruction"
- `docs/design/principia_dd_replication.md` § "8.2 Learnt since"
- `docs/design/principia_dd_replication.md` § "8.3 How the tasks apply them"
- `docs/notes/principia_validation_ground_truth_note.md` § "Four tiers of ground truth (increasing in what they prove)"
- `docs/notes/principia_validation_ground_truth_note.md` § "Chaos forbids pointwise comparison (exact vs structural)"

## Deliverables
- Result runs, at f32 (what scores: the GPU explorer's f32 output) and at f64 (beside it, as information), on the Šuvakov-plane chart TASK-M9-40 builds, in Hudomal eq. (18)'s labelling; no chart is built here.

## Acceptance tests
- `cargo xtask gate replication --target OC-4s` — as OC-4 (tier (a), the f64 Result beside it as information), on the Šuvakov-plane chart; agreement at OC-4's calibrated level; control as OC-4's; the outcome recorded with its tier: PASS where the comparison above holds, otherwise EXPLAINED DIVERGENCE (with the measurement showing the mechanism) or UNEXPLAINED, never a merge condition; the control still has to fire.
- `cargo xtask gate replication --target AT-D1 --render` — the figure beside the paper's; scored on tier (a): the GPU explorer's f32 output; reviewed by the physics reviewer; the f64 Result run beside it and recorded as information, an explained divergence between the two a precision-tier finding; the atlas's credit line on the figure; control: each marker's IC re-encoded must land on its marker; the physics reviewer compares them; the outcome recorded with its tier: PASS where the comparison above holds, otherwise EXPLAINED DIVERGENCE (with the measurement showing the mechanism) or UNEXPLAINED, never a merge condition; the control still has to fire.
- `cargo xtask gate replication --target AT-D3 --render` — the figure beside the paper's; as AT-D1 (tier (a), the f64 Result beside it as information), per value of m₃; the physics reviewer compares them; the outcome recorded with its tier: PASS where the comparison above holds, otherwise EXPLAINED DIVERGENCE (with the measurement showing the mechanism) or UNEXPLAINED, never a merge condition.
- `scripts/check_no_atlas_params.sh` — prints `ok`: `atlas-params.json` is not committed, and nothing in this task reads it.

## Notes
- The middle body is body 1, at β = 0, Hudomal eq. (18)'s labelling.
- The atlas data are used under CC BY 4.0, credited to https://www.threebodyorbits.com with `docs/incoming/2026-10-26_orbit_catalogues/CITATIONS.md`'s per-family credits, on every fixture, export and figure. `atlas-params.json` never enters the repo (`scripts/check_no_atlas_params.sh`); no task may commit it.
- Reference data are read from the records named in each requirement's verify; the records stay records, and the contract is `principia_dd_replication.md`.
- Its targets are measurements, never gates: each is scored in M9, or early as a peek (information only, `docs/verification/peek_log.md`), and its outcome is PASS, EXPLAINED DIVERGENCE (with the measurement showing the mechanism) or UNEXPLAINED, never a failure that blocks; like-for-like is checked first, and nothing is tuned, loosened or special-cased to pass (`docs/design/principia_dd_replication.md` § "12.3 Outcomes, the like-for-like check and the forbidden moves"). The tier each target binds (§ "12.2 Tiers"; a calibration takes its target's): OC-4 on the Šuvakov plane: tier (a); AT-D1: tier (a); AT-D3: tier (a), the f64 Result beside it as information.
- The GPU explorer's f32 output this task scores is a Result at f32: the survey kernel on the GPU, TASK-M4-17's uniform path, as TASK-M8-74 builds it. TASK-M8-74 therefore needs no explorer dependency beside it. The f64 Result is the same job at f64.
- The Šuvakov-plane chart is one M9 task, TASK-M9-40, and this task depends on it; its three targets run whole on it, with no closure part.
