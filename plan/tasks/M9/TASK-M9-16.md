# TASK-M9-16 — Burrau and the Pythagorean family: Chitan et al.'s sixteen triangles, Boekholt et al.'s lifetime and τ_L and Mikkola's bounce orbit (CH-1, B-1, B-2, V-6)

- **Milestone:** M9
- **Depends on:** TASK-M3-27, TASK-M3-25, TASK-M3-14, TASK-M3-34, TASK-M2-13, TASK-M4-13
- **Reviewers:** code, qa, physics
- **Pitfalls:** PIT-2, PIT-3
- **Size:** ~430 lines

## Goal
The replication suite's targets CH-1, B-1, B-2, V-6 run as engine tests (`principia_dd_replication.md`). For each of the 16 Pythagorean triangles with hypotenuse below 100, the Newtonian lifetime and the two-body encounter count must be computed and compared with Chitan, Mylläri & Haque's per-triangle values structurally (rule 8: theirs is not a converged code), with both escape criteria recorded (rule 7) (CH-1). Burrau's problem's Newtonian lifetime must be measured and compared with Boekholt, Moerman & Portegies Zwart 2021's plotted plateau, log₁₀ T_l ≈ 1.8 (56 to 71), to the figure's resolution, with their escape criterion (conditions held for 100 time units, from the centre of mass) recorded beside ours (rule 9) (B-1). The Lyapunov exponent of Burrau's problem, measured with the GPU explorer's FTLE on tier (a), the CPU FTLE run beside it and recorded as information, must be compared loosely with λ₁₀ = 0.101 ± 0.005 (τ_L = 4.3 ± 0.2), recorded as a fit over every ζ, relativistic runs included, and not a Newtonian-only number (B-2). Mikkola's near-Pythagorean bounce orbit must be shot from the digitised starts of Valtonen et al. 2016's Fig. 3.16 and compared with the figure's tracks (V-6). Each tolerance is a calibration, proposed here with its evidence and confirmed by the human with the M9 report.

## References
- `docs/design/principia_dd_replication.md` § "5.6 Burrau and the Pythagorean family"
- `docs/design/principia_dd_replication.md` § "8.1 Carried over from the 25 Oct instruction"
- `docs/design/principia_dd_replication.md` § "8.2 Learnt since"
- `docs/design/principia_dd_replication.md` § "8.3 How the tasks apply them"
- `docs/design/principia_dd_validation_orbits.md` § "1.5 Burrau itself"
- `docs/notes/principia_validation_ground_truth_note.md` § "Four tiers of ground truth (increasing in what they prove)"
- `docs/notes/principia_validation_ground_truth_note.md` § "Chaos forbids pointwise comparison (exact vs structural)"

## Deliverables
- `fixtures/chitan_2022/newtonian.csv`, transcribed twice, the copies and their diff kept, each row with its page.
- `crates/validation/src/gates/pythagorean.rs`; the book's ×2 remap as a tested function.
- B-2's two runs at the Burrau pixel over the one stated window: the GPU explorer's FTLE (TASK-M4-13's f32 shadow, in TASK-M4-06's baked FTLE variants), which scores, and the CPU FTLE (TASK-M3-14), recorded beside it as information.
- The calibration proposals.

## Acceptance tests
- `cargo xtask gate replication --target CH-1` — the Newtonian table transcribed twice (rule 2); per triangle outcome, escaper, lifetime and encounter count beside theirs; agreement counted within the calibrated tolerance, every disagreement listed and queued with both numbers (rule 4); lifetimes past 200 compared only over the systems that end before it (rule 18); control: the triangles' masses permuted must change the escaper; the outcome recorded with its tier: PASS where the comparison above holds, otherwise EXPLAINED DIVERGENCE (with the measurement showing the mechanism) or UNEXPLAINED, never a merge condition; the control still has to fire.
- `cargo xtask gate replication --target CH-1 --propose` — the proposal measures what sets the tolerance and states it, with its evidence; reviewer-checked, confirmed by the human with the M9 report and recorded in `decisions.md`.
- `cargo xtask gate replication --target B-1` — the lifetime under both criteria; within the calibrated tolerance; the figure reading is the record's (TARGETS B-1), not re-read; control: a run with a 1e-3 perturbation of one position must be reported separately, not averaged in; the outcome recorded with its tier: PASS where the comparison above holds, otherwise EXPLAINED DIVERGENCE (with the measurement showing the mechanism) or UNEXPLAINED, never a merge condition; the control still has to fire.
- `cargo xtask gate replication --target B-1 --propose` — the proposal measures what sets the tolerance and states it, with its evidence; reviewer-checked, confirmed by the human with the M9 report and recorded in `decisions.md`.
- `cargo xtask gate replication --target B-2` — scored on tier (a): the GPU explorer's FTLE over a window stated with it, beside theirs; within the calibrated tolerance; the CPU FTLE over the same window run beside it and recorded as information, an explained divergence between the two a precision-tier finding; control: an FTLE on the stable figure-eight must read near zero; the outcome recorded with its tier: PASS where the comparison above holds, otherwise EXPLAINED DIVERGENCE (with the measurement showing the mechanism) or UNEXPLAINED, never a merge condition; the control still has to fire.
- `cargo xtask gate replication --target B-2 --propose` — the proposal measures what sets the tolerance and states it, with its evidence; reviewer-checked, confirmed by the human with the M9 report and recorded in `decisions.md`.
- `cargo xtask gate replication --target V-6` — the digitised markers and tracks (docs/incoming/2026-10-27_papers/valtonen2016/data/) remapped by a tested function (the book's ×2 scale, rule 11); the shot orbit's bounce against the tracks within the calibrated tolerance; the comparison with the figure reviewed by physics; control: the Pythagorean start itself must not bounce; the outcome recorded with its tier: PASS where the comparison above holds, otherwise EXPLAINED DIVERGENCE (with the measurement showing the mechanism) or UNEXPLAINED, never a merge condition; the control still has to fire.
- `cargo xtask gate replication --target V-6 --propose` — the proposal measures what sets the tolerance and states it, with its evidence; reviewer-checked, confirmed by the human with the M9 report and recorded in `decisions.md`.
- `git diff --no-index` of each fixture table's two transcriptions — empty, or each difference settled against the page and recorded beside the fixture, before the fixture is committed.

## Notes
- Calibrations proposed here, each confirmed by the human with the M9 report and then recorded in decisions.md.
- Every published table this task commits as a fixture is transcribed twice, independently, and the two copies are diffed before the commit, each row recording its page; both copies and the diff stay beside the fixture. A table a record has already transcribed twice and diffed is copied with its sha256 and the record's diff cited. Never tune to match: a disagreement with the paper goes to `REVIEW_QUEUE.md` with both numbers, and the fixture is not edited.
- Reference data are read from the records named in each requirement's verify; the records stay records, and the contract is `principia_dd_replication.md`.
- Its targets are measurements, never gates: each is scored in M9, or early as a peek (information only, `docs/verification/peek_log.md`), and its outcome is PASS, EXPLAINED DIVERGENCE (with the measurement showing the mechanism) or UNEXPLAINED, never a failure that blocks; like-for-like is checked first, and nothing is tuned, loosened or special-cased to pass (`docs/design/principia_dd_replication.md` § "12.3 Outcomes, the like-for-like check and the forbidden moves"). The tier each target binds (§ "12.2 Tiers"; a calibration takes its target's): CH-1: tier (a); B-1: tier (b); B-2: tier (a), by the GPU explorer's FTLE, the CPU FTLE beside it as information (§ 12.2's single-trajectory clause does not reach it); V-6: tier (b). Its calibrations are confirmed by the human with the M9 report.
