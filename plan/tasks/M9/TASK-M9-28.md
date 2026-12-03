# TASK-M9-28 — Symbol-sequence maps: Tanikawa & Mikkola's free-fall and non-zero-L maps, and Valtonen et al.'s L/M/A/H partition (TS-1, TS-2, V-1/V-3/V-7)

- **Milestone:** M9
- **Depends on:** TASK-M4-17, TASK-M3-16, TASK-M2-78, TASK-M2-77
- **Reviewers:** code, qa, physics
- **Pitfalls:** PIT-3
- **Size:** ~350 lines

## Goal
The replication suite's targets TS-1, TS-2, V-1/V-3/V-7 run as engine tests (`principia_dd_replication.md`; R-594, R-629). Maps of the first two to four syzygy symbols over the free-fall plane must reproduce Tanikawa & Mikkola's 2008 and 2015 maps in their convention and labelling; no remap for 2015's maps; for 2008's the figures decide, read beside the unremapped map (R-702; *was:* "after the D11 mirror remap") (TS-1). First-symbol maps at non-zero angular momentum, virial ratio 0 to 0.7 (Tanikawa & Mikkola 2008, Fig. 7), must be reproduced, the fixed-k velocity prescription read from the 2015 PASJ paper (TS-2). The L/M/A/H partition of the Agekyan–Anosova map as Valtonen et al. 2016 draw it, and a transition-entropy map, must be reproduced, with the high-entropy share (0.66–0.83 measured from the figure, against the text's 'roughly one half') compared as a distribution (V-1, V-3, V-7). Each tolerance is a calibration, proposed here with its evidence and confirmed by the human with the M9 report.

## References
- `docs/design/principia_dd_replication.md` § "5.12 Targets that wait for a chart, a diagnostic or data"
- `docs/design/principia_dd_replication.md` § "8.1 Carried over from the 25 Oct instruction"
- `docs/design/principia_dd_replication.md` § "8.2 Learnt since"
- `docs/design/principia_dd_replication.md` § "8.3 How the tasks apply them"
- `docs/notes/principia_validation_ground_truth_note.md` § "Four tiers of ground truth (increasing in what they prove)"
- `docs/notes/principia_validation_ground_truth_note.md` § "Chaos forbids pointwise comparison (exact vs structural)"

## Deliverables
- The per-pixel syzygy-symbol field, defined first beside TS-1's row of `principia_dd_replication.md` § 5.12, in Anosova's physical frame (R-702; *was:* "in the frame RQ-650 rules"), approved by the physics reviewer, then built; the maps on it (R-669, RQ-595 (b)); no fixed-k velocity chart. The frame conversion and the book's ×2 scale as tested functions: no remap for 2015's maps; for 2008's, whose (x − 0.5)² is recorded as printed, a mirror remap only if the figures show one (R-702; *was:* "The D11 mirror remap and the book's ×2 scale as tested functions."). *Was:* "The maps on the field and chart RQ-595 rules; …"
- The calibration proposal.

## Acceptance tests
- `cargo xtask gate replication --target TS-1 --render` — the figure beside the paper's; the syzygy-symbol field once RQ-595 is ruled; reviewed by the physics reviewer; control: the map without the mirror remap must be mirrored, which applies only to a map that takes the remap; for a map in Anosova's region, the control is our map with bodies 2 and 3 exchanged, each pixel started at (−x, y), its symbols not swapped back, and drawn at the pixel's own (x, y): regions 2 and 3 trade places, and it must fail to match (R-702; *was:* "control: the map without the mirror remap must be mirrored"; physics review 5802604301 of PR #425, T1; *was:* "a mirrored map that must fail to match"); the physics reviewer compares them; the outcome recorded with its tier: PASS where the comparison above holds, otherwise EXPLAINED DIVERGENCE (with the measurement showing the mechanism) or UNEXPLAINED, never a merge condition; the control still has to fire.
- `cargo xtask gate replication --target TS-2 --render` — the figure beside the paper's; as TS-1, on the chart RQ-595 rules; control: the k = 0 map must equal TS-1's first-symbol map; the physics reviewer compares them; the outcome recorded with its tier: PASS where the comparison above holds, otherwise EXPLAINED DIVERGENCE (with the measurement showing the mechanism) or UNEXPLAINED, never a merge condition; the control still has to fire.
- `cargo xtask gate replication --target V-7` — the symbol-sequence field and Chernin et al.'s definitions once RQ-595 is ruled; the share at REQ-VAL-328's level; control: a partition at the wrong scale must misplace the boundaries; the outcome recorded with its tier: PASS where the comparison above holds, otherwise EXPLAINED DIVERGENCE (with the measurement showing the mechanism) or UNEXPLAINED, never a merge condition; the control still has to fire.
- `cargo xtask gate replication --target V-7 --propose` — the proposal measures what sets the tolerance and states it, with its evidence; reviewer-checked, confirmed by the human with the M9 report and recorded in `decisions.md`.
- Review checklist (physics reviewer) — the field's definition written beside TS-1's row of `principia_dd_replication.md` § 5.12 and approved, how it relates to the symbolic-dynamics contract's crossing classifier stated, checked against a sample of Tanikawa & Mikkola's printed symbol sequences before the maps are drawn.

## Notes
- Calibrations proposed here (R-71; human confirmation with the M9 report, then recorded in decisions.md): REQ-VAL-328.
- Waits on RQ-595: the task starts only once it is ruled, and builds no chart or diagnostic ahead of the ruling (R-594 item 5).
- Reference data are read from the records named in each requirement's verify; the records stay records, and the contract is `principia_dd_replication.md`.
- *30 Oct 2026:* moved to M9, external replication, and renumbered: formerly TASK-M4-24 (milestone M4). Its targets are measurements, never gates: each is scored in M9, or early as a peek (information only, `docs/verification/peek_log.md`), and its outcome is PASS, EXPLAINED DIVERGENCE (with the measurement showing the mechanism) or UNEXPLAINED, never a failure that blocks; like-for-like is checked first, and nothing is tuned, loosened or special-cased to pass (`docs/design/principia_dd_replication.md` § "12.3 Outcomes, the like-for-like check and the forbidden moves"). The tier each target binds (§ "12.2 Tiers"; a calibration takes its target's): TS-1: tier (a); TS-2: tier (a); V-1 / V-3 / V-7: tier (a). *Was:* "The tier each binds is § '12.2 Tiers''s: (b); (a) statistically or qualitatively." (corrected 30 Oct 2026 to the owner's confirmation of the tier reading, R-649). Its calibrations are confirmed by the human with the M9 report, *was:* "at the M4 gate". A wait on a ruling or data below holds this task's scoring, never a milestone.
- *1 Nov 2026 (R-669, RQ-595 (b)):* the symbol field only. TS-1 runs on it; V-7 runs once Chernin et al.'s definitions are in hand, and reads "not scored" with that reason until then; TS-2 reads "not scored: no fixed-k velocity chart". The wait on RQ-595 ends; "once RQ-595 is ruled" in the acceptance reads as the field, and TS-2's "on the chart RQ-595 rules" as no chart. The B list's note stands: RQ-632's crossing classifier may reduce the work.
- *4 Nov 2026 (R-702, RQ-650 (a)):* this task's control "the map without the mirror remap must be mirrored" applies only to a map that takes the remap; for a map in Anosova's region, the control is our map with bodies 2 and 3 exchanged, each pixel started at (−x, y), its symbols not swapped back, and drawn at the pixel's own (x, y): regions 2 and 3 trade places, and it must fail to match (physics review 5802604301 of PR #425, T1; *was:* "a mirrored map that must fail to match").
- *7 Nov 2026:* R-669 is reversed: TS-2 scores on TASK-M2-78's fixed-`k` chart, no longer "not scored: no fixed-k velocity chart".
- *9 Nov 2026:* the chart core is M2's, so this header follows plan/tasks.yaml. *Was:* "Depends on: TASK-M4-17, TASK-M3-16, TASK-M8-122".
