# TASK-M9-22 — Converged-code references: Boekholt et al. 2020's lifetime grid and Breen et al. 2020's Brutus runs (GG-1, BR-1)

- **Milestone:** M9
- **Depends on:** TASK-M3-25, TASK-M3-34, TASK-M2-77
- **Reviewers:** code, qa, physics
- **Pitfalls:** PIT-2, PIT-3
- **Size:** ~300 lines

## Goal
The replication suite's targets GG-1, BR-1 run as engine tests (`principia_dd_replication.md`). Boekholt, Portegies Zwart & Valtonen 2020's converged region-D lifetimes must be compared with ours, to the last close approach, per point where our run is reliable and by a KS test otherwise, over the systems that end before 200 (rule 18) (GG-1). Our trajectories must agree per trajectory with Breen et al. 2020's converged Brutus runs to t = 10, in their frame remapped by a tested function (BR-1). Each tolerance is a calibration, proposed here with its evidence and confirmed by the human with the M9 report.

## References
- `docs/design/principia_dd_replication.md` § "5.10 Converged-code references"
- `docs/design/principia_dd_replication.md` § "8.1 Carried over from the 25 Oct instruction"
- `docs/design/principia_dd_replication.md` § "8.2 Learnt since"
- `docs/design/principia_dd_replication.md` § "8.3 How the tasks apply them"
- `docs/notes/principia_validation_ground_truth_note.md` § "Four tiers of ground truth (increasing in what they prove)"
- `docs/notes/principia_validation_ground_truth_note.md` § "Chaos forbids pointwise comparison (exact vs structural)"

## Deliverables
- The two data sets, once obtained, committed only under stated terms (rule 17), else fetched and hash-checked.
- `crates/validation/src/gates/converged.rs`; the calibration proposals.

## Acceptance tests
- `cargo xtask gate replication --target GG-1` — per-point lifetimes as they publish them, if obtained; the reliability of our run read from the convergence reference; agreement scored against the calibrated tolerance; control: lifetimes to the criterion firing rather than to the last close approach must disagree; each part's outcome recorded with its own tier, by § 12.2 ((b) per point; (a) for the KS part): PASS where that part's comparison above holds, otherwise EXPLAINED DIVERGENCE (with the measurement showing the mechanism) or UNEXPLAINED, never a merge condition, a part not yet scored reading "not scored" with what it waits on; this task has no GPU run, so the (a) part reads "not scored yet: needs a GPU run", and the same statistic from its f64 runs is recorded beside it at (b), its outcome and instrument stated; the control still has to fire.
- `cargo xtask gate replication --target GG-1 --propose` — the proposal measures what sets the tolerance and states it, with its evidence; reviewer-checked, confirmed by the human with the M9 report and recorded in `decisions.md`.
- `cargo xtask gate replication --target BR-1` — the data, if obtained; per trajectory chord against theirs within the calibrated tolerance; control: a run with one coordinate perturbed by 1e-8 must part from theirs before t = 10; the outcome recorded with its tier: PASS where the comparison above holds, otherwise EXPLAINED DIVERGENCE (with the measurement showing the mechanism) or UNEXPLAINED, never a merge condition; the control still has to fire.
- `cargo xtask gate replication --target BR-1 --propose` — the proposal measures what sets the tolerance and states it, with its evidence; reviewer-checked, confirmed by the human with the M9 report and recorded in `decisions.md`.
- `git diff --no-index` of each fixture table's two transcriptions — empty, or each difference settled against the page and recorded beside the fixture, before the fixture is committed.

## Notes
- Calibrations proposed here (human confirmation with the M9 report, then recorded in decisions.md): the tolerances for GG-1 and BR-1.
- Every published table this task commits as a fixture is transcribed twice, independently, and the two copies are diffed before the commit, each row recording its page; both copies and the diff stay beside the fixture. A table a record has already transcribed twice and diffed is copied with its sha256 and the record's diff cited. Never tune to match: a disagreement with the paper goes to `REVIEW_QUEUE.md` with both numbers, and the fixture is not edited.
- Reference data are read from the records named in each requirement's verify; the records stay records, and the contract is `principia_dd_replication.md`.
- GG-1 compares only the systems that end before 200 (rule 18), the rest recorded as "not evaluated within cap", never as failures.
- How GG-1 and BR-1 score:
  - **The authors' own data scores directly, not provisionally:** BR-1 against the 180 trajectories of `github.com/pgbreen/NVM` at `a35c378` (180 of the paper's ~10⁴), read from a local copy and never committed (no licence), each file checked against `docs/incoming/2026-10-28_rq598_data/nvm_a35c378_sha256.txt`; GG-1 against the Fig. 1 extraction (`docs/incoming/2026-10-28_rq598_data/transcriptions/gg1_fig1/`), all 1212 points per panel at one LUT step (≈ 0.0117 dex), the three-entry bin (LUT 29–31) at its wider precision, black meaning censored above 1000.
  - **A step before BR-1 is scored:** check why 44 of the 180 trajectories end early (the shortest has 5 rows), and record the reason beside the result. This is a step, not a result.
  - **Reproductions score provisionally:** labelled "vs <source>" ("vs Brutus, run here" for ours), never "replicates the paper", and only if they match the paper's set-up (the same initial-condition distribution, at rest, the same frame) and use a converged arbitrary-precision integrator. Our Brutus is built from `github.com/pgbreen/NvMgeneration` at `98906f4` (GPL-3.0, the paper's own), not AMUSE's copy. `dosier/TBP-Group-39-TrainData` and `stipefrkovic/three-body-problem` are rejected.
  - **Re-score:** when the authors' full data arrives, every result scored against a reproduction is re-scored against it; where ours and theirs disagree, theirs governs and the disagreement is queued.
  - **Cost first:** the measured cost per point is reported before any Brutus run is scaled or goes below ε = 10⁻⁶; the ensembles to score against don't exist yet, and scaling waits for the owner.
  - Ours is labelled ours meanwhile; `p_max` = 4 with `L_w` set explicitly; no 10⁻⁷⁰ cost is quoted; the NVM files stay local; both BR-1 readings are reported; the rest goes to the authors. Still open: the seeded draw.
- Its targets are measurements, never gates: each is scored in M9, or early as a peek (information only, `docs/verification/peek_log.md`), and its outcome is PASS, EXPLAINED DIVERGENCE (with the measurement showing the mechanism) or UNEXPLAINED, never a failure that blocks; like-for-like is checked first, and nothing is tuned, loosened or special-cased to pass (`docs/design/principia_dd_replication.md` § "12.3 Outcomes, the like-for-like check and the forbidden moves"). The tier each target binds (§ "12.2 Tiers"; a calibration takes its target's): GG-1: tier (b) per point, tier (a) for the KS part; BR-1: tier (b). Its calibrations are confirmed by the human with the M9 report.
- GG-1 is a mixed target, scored on two tiers (`principia_dd_replication.md` § 12.2), so each part records its own outcome and TASK-M9-37 reads them part by part; a GPU miss on the (b) part is expected, not a defect, and a single outcome would hide which instrument agreed.
- GG-1's per-point panel: a reproduction per point against the Fig. 1 panel at its own ε (ε = 10⁻⁶ the left, ε = 10⁻⁷⁰ the right); our lifetimes per point against the ε = 10⁻⁷⁰ panel, and by KS against the ε = 10⁻⁶ panel; the reliability mask (the points where the two panels agree within one LUT step) reported beside them.
- The (a) part of this mixed target reads "not scored yet: needs a GPU run", with the f64 statistic recorded beside it at (b), its instrument stated; the (b) part is unaffected.
- BR-1 runs both arms, each labelled: the authors' own starts, for the 180 they cover, kept local, and the seeded draw, committed. Outcome fractions are reported side by side.
