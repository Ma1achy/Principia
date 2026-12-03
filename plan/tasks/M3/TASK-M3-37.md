# TASK-M3-37 — Cross-chart consistency: the same state through the shape sphere and the latent chart gives the same z, payload and outcome ⚑

- **Milestone:** M3
- **Depends on:** TASK-M3-19, TASK-M3-22, TASK-M2-15
- **Reviewers:** code, qa, physics
- **Pitfalls:** none
- **Size:** ~200 lines, the tests included

## Goal
C1: reach one state through two charts, a shape-sphere pixel and the latent pixel its decoded state encodes to, and check the same `z` (to ε_phys) and then the same payload and outcome bit for bit; a mismatched pair differs.

## References
- `docs/design/principia_chart_reference.md` § "1.1 Affine slices — the "no tilt" case"

## Deliverables
- Test `cross_chart_consistency`.

## Acceptance tests
- `cargo test -p kernel cross_chart_consistency` — for 64 shape-sphere pixels, encode the decoded state, place the latent chart's centre there and integrate both: `z` agrees within ε_phys and, from the same `z`, the payload and outcome are bit-identical; control: a partner pixel one step off in the latent chart gives a different payload.

## Notes
- **⚑ Physics review is required** (the instruction's "How to work this", 4): this task does not merge on the code reviewer's word alone; its reviewer list includes physics.
- **M3**: the outcome needs the integrator (TASK-M3-19, TASK-M3-22).
