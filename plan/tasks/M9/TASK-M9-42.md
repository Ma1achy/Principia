# TASK-M9-42 — GG-1: the eight neighbours of (3, 43), a peek

- **Milestone:** M9
- **Depends on:** none
- **Reviewers:** code, qa, physics
- **Pitfalls:** none
- **Size:** ~120 lines, a script and its output

## Goal
Before any definition of GG-1's lifetime is fixed, run all eight neighbours of (3, 43), to tell a shifted short cell from a long-lived cell one step over. An offset and a definition difference may both be present; one does not rule out the other.

## References
- `docs/design/principia_dd_replication.md` § "5.10 Converged-code references"
- `docs/design/principia_dd_replication.md` § "12.5 Peeks"
- `docs/design/principia_dd_replication.md` § "12.3 Outcomes, the like-for-like check and the forbidden moves"

## Deliverables
- A driver beside `docs/incoming/2026-10-28_rq598_data/brutus_run_here/hm_units.py`, running (2, 42), (2, 43), (2, 44), (3, 42), (3, 44), (4, 42), (4, 43) and (4, 44) at ε = 10⁻⁶, `L_w` set, `p_max` = 4, with the escape radius and cap converted to HM units point by point; its output committed beside the pilot's.
- Eight rows in `docs/verification/peek_log.md`, each stating that the run is Brutus, not Principia, and labelled ours.
- No Brutus source is committed beyond what the directory already holds.

## Acceptance tests
- Review checklist (physics reviewer) — the eight rows of `docs/verification/peek_log.md`, tier (b), each with its point, its log₁₀ T against Fig. 1, its outcome and its like-for-like checks (`docs/design/principia_dd_replication.md` § 12.3), and the HM conversion per point; the four short neighbours read against ours at (3, 43), to test a shifted short cell, and the four others against it, to test a long-lived cell one step over; the run's output committed beside the pilot's.

## Notes
- A peek, run when idle and after the backlog (§ 12.5), so it blocks nothing and TASK-M9-37 does not wait on it.
- The measured cost per point is reported first, and ε stays at 10⁻⁶.
- A build task in `plan/tools/milestones.py`, not a target: it is a like-for-like check of GG-1, whose outcome stays GG-1's.
