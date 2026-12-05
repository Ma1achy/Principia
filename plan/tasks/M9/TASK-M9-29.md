# TASK-M9-29 — Li, Li & Liao's mass-plane contours for one periodic family (LLL-1)

- **Milestone:** M9
- **Depends on:** TASK-M4-17, TASK-M2-13
- **Reviewers:** code, qa, physics
- **Pitfalls:** PIT-3
- **Size:** ~300 lines

## Goal
The replication suite's targets LLL-1 run as engine tests (`principia_dd_replication.md`). Period, angular momentum and stability contours over (m₁, m₂) for one periodic family must reproduce Li, Li & Liao 2020's on the mass simplex (LLL-1).

## References
- `docs/design/principia_dd_replication.md` § "5.12 Targets that wait for a chart, a diagnostic or data"
- `docs/design/principia_dd_replication.md` § "8.1 Carried over from the 25 Oct instruction"
- `docs/design/principia_dd_replication.md` § "8.2 Learnt since"
- `docs/design/principia_dd_replication.md` § "8.3 How the tasks apply them"
- `docs/notes/principia_validation_ground_truth_note.md` § "Four tiers of ground truth (increasing in what they prove)"
- `docs/notes/principia_validation_ground_truth_note.md` § "Chaos forbids pointwise comparison (exact vs structural)"

## Deliverables
- The contours on the mass simplex, once a periodic-orbit continuation exists; none is built, so nothing is delivered while none exists.

## Acceptance tests
- `cargo xtask gate replication --target LLL-1 --render` — the figure beside the paper's; periodic-orbit continuation, once one exists; reviewed by the physics reviewer; the atlas's 7 `li2021` rows are OC-1's; control: a family continued from a wrong seed must not match; the physics reviewer compares them; the outcome recorded with its tier: PASS where the comparison above holds, otherwise EXPLAINED DIVERGENCE (with the measurement showing the mechanism) or UNEXPLAINED, never a merge condition; the control still has to fire.

## Notes
- No continuation is built, so this task does not start while none exists; LLL-1 reads "not scored: no continuation". It builds no chart or diagnostic ahead of one.
- Reference data are read from the records named in each requirement's verify; the records stay records, and the contract is `principia_dd_replication.md`.
- Its targets are measurements, never gates: each is scored in M9, or early as a peek (information only, `docs/verification/peek_log.md`), and its outcome is PASS, EXPLAINED DIVERGENCE (with the measurement showing the mechanism) or UNEXPLAINED, never a failure that blocks; like-for-like is checked first, and nothing is tuned, loosened or special-cased to pass (`docs/design/principia_dd_replication.md` § "12.3 Outcomes, the like-for-like check and the forbidden moves"). The tier each target binds (§ "12.2 Tiers"; a calibration takes its target's): LLL-1: tier (a).
- LLL-1 reads "not scored: no continuation" in TASK-M9-37; the atlas's `li2021` rows stay OC-1's closures. The SJTU tables' values are checked first for a partial comparison, as a peek, information only.
