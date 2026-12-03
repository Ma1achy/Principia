# TASK-M9-38 — The GPU-path tightening defined: what agreeing better means, while staying interactive

- **Milestone:** M9
- **Depends on:** TASK-M9-37
- **Reviewers:** code, qa, physics
- **Pitfalls:** none
- **Size:** ~100 lines

## Goal
Verification deepening, the GPU path agreeing better while staying interactive, is post-build work (R-649 item 6). Before any of it is built, it is defined: what the agreement is measured against, on which targets (read from M9's report), and what staying interactive means. Each change the definition proposes is a design change with its own ruling, justified on Principia's goals, never on a target alone (R-649 item 4).

## References
- `docs/design/principia_dd_replication.md` § "12.6 Verification deepening (post-build)"
- `docs/design/principia_dd_replication.md` § "12.2 Tiers"
- `docs/notes/principia_validation_ground_truth_note.md` § "The correctness factoring: validate on CPU, inherit on GPU"

## Deliverables
- Doc change: `docs/design/principia_dd_replication.md` § 12.6 — the definition.

## Acceptance tests
- The definition is in § 12.6; each change it proposes is queued for its own ruling; physics reviewer approved.

## Notes
- Added by R-650 (30 Oct 2026). Definitions written here (R-72; physics reviewer approves before merge): REQ-VAL-341.
