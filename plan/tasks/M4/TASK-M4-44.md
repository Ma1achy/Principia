# TASK-M4-44 — Every caller on the loop

- **Milestone:** M4
- **Depends on:** TASK-M4-42, TASK-M4-43
- **Reviewers:** code, qa, physics
- **Pitfalls:** none
- **Size:** ~1200 lines

## Goal
The engine's field, inspector, hover path, `first_slice`, `precision` and trajectory interface, and the validation
sites, march through the one loop; `Journey`'s own grid and `Direct` are deleted. The FTLE (`engine::ftle`,
`measure::benettin`, the GPU FTLE entries) stays on the wrapper until its shadow is the loop's co-march (plan/KNOWN.md).

## References
- `docs/design/principia_one_march.md` § "Callers on the loop"

## Deliverables
- Every caller listed in the design on the loop; per-block observers on the per-block hook.
- `Journey::go_to`'s grid logic and `Direct` deleted; `Resume`, `advance_work` and `march_on_work` deleted, this task
  landing after TASK-M4-43. The wrapper and the `OWN_SAMPLING` switch go with the FTLE's move.

## Acceptance tests
- The existing lavapipe word check stays green until TASK-M4-47 replaces it; not a new guard.
- The CPU field's records equal the kernel loop's on the CPU for every pair; control: a record marched on the old grid
  fails.
- Figure-eight closure and Burrau anchors through the loop.
