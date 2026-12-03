# TASK-M9-17 — Aarseth et al. 1994a: the Burrau neighbourhood on six rings per body (P-1 to P-6)

- **Milestone:** M9
- **Depends on:** TASK-M3-27, TASK-M3-34
- **Reviewers:** code, qa, physics
- **Pitfalls:** PIT-2, PIT-3
- **Size:** ~450 lines

## Goal
The replication suite's targets P-1, P-2, P-3, P-4, P-5, P-6 run as engine tests (`principia_dd_replication.md`; R-594, R-629). At displacement δ = 5×10⁻⁸ around the Burrau start, sampled as Aarseth et al. 1994a did (six circles × 100 azimuths per body), the regular ring of β must be complete around m₁ (≈ 70°) and horseshoe-shaped around m₂ and m₃ (Figs. 2 and 3; Table II) (P-1). Aarseth et al. 1994a's Table I, escape counts and mean escape time ⟨T⟩ per ring, must be reproduced as distributions over the same sampling, the counts read as the predictable fraction (P-2). Escape time against azimuth, T(α), on each ring must fall into the paper's four classes, with the regular β regions coinciding with regular T (Fig. 4) (P-3). Tables II–VII per ring (the paper's β, A, E, P, I and R) must be reproduced as distributions; Table VII is their integrator's floor and is recorded, not a target (P-4). Table VIII's escaper shares, 74.6 / 15.5 / 9.9 % over the 831 predictable escapers, must be reproduced as a distribution (P-5). The large oscillations of T at the boundaries of the three regular regions the paper scanned finely (p. 8) must appear in a zoomed polar sector (P-6). Each tolerance is a calibration, proposed here with its evidence and confirmed by the human with the M9 report.

## References
- `docs/design/principia_dd_replication.md` § "5.7 The Burrau neighbourhood: Aarseth et al. 1994a and 1994b"
- `docs/design/principia_dd_replication.md` § "8.1 Carried over from the 25 Oct instruction"
- `docs/design/principia_dd_replication.md` § "8.2 Learnt since"
- `docs/design/principia_dd_replication.md` § "8.3 How the tasks apply them"
- `docs/design/principia_dd_validation_orbits.md` § "1.5 Burrau itself"
- `docs/notes/principia_validation_ground_truth_note.md` § "Four tiers of ground truth (increasing in what they prove)"
- `docs/notes/principia_validation_ground_truth_note.md` § "Chaos forbids pointwise comparison (exact vs structural)"

## Deliverables
- `fixtures/aarseth_1994a/tables_i_viii.csv`, Tables I–VIII transcribed twice, the copies and their diff kept, each row with its page.
- The polar ring sampler (six circles × 100 azimuths per body) as a tested function; `crates/validation/src/gates/burrau_rings.rs`.
- The calibration proposals.

## Acceptance tests
- `cargo xtask gate replication --target P-1` — the polar ring sampler a tested function; the ring's extent per body within REQ-VAL-253; control: δ = 5×10⁻³ must break the ring; the outcome recorded with its tier: PASS where the comparison above holds, otherwise EXPLAINED DIVERGENCE (with the measurement showing the mechanism) or UNEXPLAINED, never a merge condition; the control still has to fire.
- `cargo xtask gate replication --target P-1 --propose` — the proposal measures what sets the tolerance and states it, with its evidence; reviewer-checked, confirmed by the human with the M9 report and recorded in `decisions.md`.
- `cargo xtask gate replication --target P-2` — Table I as transcribed in the record; per ring a χ² or KS statistic at REQ-VAL-255's level; their criterion (5R_grav for conditional escape) and ours recorded (rule 9); control: a shuffled ring assignment must fail; the outcome recorded with its tier: PASS where the comparison above holds, otherwise EXPLAINED DIVERGENCE (with the measurement showing the mechanism) or UNEXPLAINED, never a merge condition; the control still has to fire.
- `cargo xtask gate replication --target P-2 --propose` — the proposal measures what sets the tolerance and states it, with its evidence; reviewer-checked, confirmed by the human with the M9 report and recorded in `decisions.md`.
- `cargo xtask gate replication --target P-3 --render` — the figure beside the paper's; the four classes plotted per ring and reviewed against Fig. 4 by the physics reviewer; control: a ring at δ = 5×10⁻³ must not show the regular class; the physics reviewer compares them; the outcome recorded with its tier: PASS where the comparison above holds, otherwise EXPLAINED DIVERGENCE (with the measurement showing the mechanism) or UNEXPLAINED, never a merge condition; the control still has to fire.
- `cargo xtask gate replication --target P-4` — Tables II–VII as transcribed in the record; per column a statistic at REQ-VAL-258's level; control: columns swapped between rings must fail; the outcome recorded with its tier: PASS where the comparison above holds, otherwise EXPLAINED DIVERGENCE (with the measurement showing the mechanism) or UNEXPLAINED, never a merge condition; the control still has to fire.
- `cargo xtask gate replication --target P-4 --propose` — the proposal measures what sets the tolerance and states it, with its evidence; reviewer-checked, confirmed by the human with the M9 report and recorded in `decisions.md`.
- `cargo xtask gate replication --target P-5` — Table VIII as transcribed; a multinomial test at REQ-VAL-260's level; control: the shares with bodies relabelled must fail; the outcome recorded with its tier: PASS where the comparison above holds, otherwise EXPLAINED DIVERGENCE (with the measurement showing the mechanism) or UNEXPLAINED, never a merge condition; the control still has to fire.
- `cargo xtask gate replication --target P-5 --propose` — the proposal measures what sets the tolerance and states it, with its evidence; reviewer-checked, confirmed by the human with the M9 report and recorded in `decisions.md`.
- `cargo xtask gate replication --target P-6 --render` — the figure beside the paper's; the zoomed sector rendered and reviewed by the physics reviewer against the text; control: a sector away from the boundaries must not oscillate; the physics reviewer compares them; the outcome recorded with its tier: PASS where the comparison above holds, otherwise EXPLAINED DIVERGENCE (with the measurement showing the mechanism) or UNEXPLAINED, never a merge condition; the control still has to fire.
- `git diff --no-index` of each fixture table's two transcriptions — empty, or each difference settled against the page and recorded beside the fixture, before the fixture is committed (R-594 item 4).

## Notes
- Calibrations proposed here (R-71; human confirmation with the M9 report, then recorded in decisions.md): REQ-VAL-253, REQ-VAL-255, REQ-VAL-258, REQ-VAL-260.
- R-594 item 4: every published table this task commits as a fixture is transcribed twice, independently, and the two copies are diffed before the commit, each row recording its page; both copies and the diff stay beside the fixture. A table a record has already transcribed twice and diffed is copied with its sha256 and the record's diff cited. Never tune to match: a disagreement with the paper goes to `REVIEW_QUEUE.md` with both numbers, as RQ-570 did, and the fixture is not edited.
- Reference data are read from the records named in each requirement's verify; the records stay records, and the contract is `principia_dd_replication.md`.
- *30 Oct 2026:* moved to M9, external replication, and renumbered: formerly TASK-M3-57 (milestone M3). Its targets are measurements, never gates: each is scored in M9, or early as a peek (information only, `docs/verification/peek_log.md`), and its outcome is PASS, EXPLAINED DIVERGENCE (with the measurement showing the mechanism) or UNEXPLAINED, never a failure that blocks; like-for-like is checked first, and nothing is tuned, loosened or special-cased to pass (`docs/design/principia_dd_replication.md` § "12.3 Outcomes, the like-for-like check and the forbidden moves"). The tier each target binds (§ "12.2 Tiers"; a calibration takes its target's): P-1: tier (a); P-2: tier (a); P-3: tier (a); P-4: tier (a); P-5: tier (a); P-6: tier (a). *Was:* "The tier each binds is § '12.2 Tiers''s: (b); (a) statistically or qualitatively." (corrected 30 Oct 2026 to the owner's confirmation of the tier reading, R-649). Its calibrations are confirmed by the human with the M9 report, *was:* "at the M3 gate".
- *2 Nov 2026 (R-671, closing RQ-669):* this task has no GPU run, so each of its (a) targets keeps its tier and reads "not scored yet: needs a GPU run" in M9's report, and the statistic its acceptance names, computed from the task's f64 runs, is recorded beside it at (b), its outcome and instrument stated. The tier is not relabelled; BZ-1C measures whether f32's statistics agree.
