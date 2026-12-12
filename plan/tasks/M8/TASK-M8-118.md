# TASK-M8-118 — Hold L_z on the GPU: the outcome tags across backends and the calibration of τ

- **Milestone:** M8
- **Depends on:** TASK-M2-69, TASK-M4-06
- **Reviewers:** code, qa, physics, perf
- **Pitfalls:** none
- **Size:** ~300 lines

## Goal
Hold `L_z`'s GPU side: the outcome tags, integers decided from floats in a one-shot decode (not the march), exact run to run on one device, and across Metal, lavapipe and TASK-M2-69's CPU agreeing outside a band of `τ` about each threshold, the flips inside it reported, and the calibration of `τ`, provisional at M2.

## References
- `docs/design/principia_chart_composition.md` § "5.3 Constraints: hold `E`, and new: hold `L_z`"
- `docs/design/principia_chart_composition.md` § "5.4 What the constraints do to a momentum axis"
- `docs/design/principia_chart_composition.md` § "6.1 Refusals: genuine contradictions only"
- `docs/design/principia_chart_composition.md` § "12. Tests that can fail"
- `docs/design/principia_chart_reference.md` § "0.6 Energy normalisation — optional, and forbidden on some charts"
- `docs/contracts/principia_inverse_encode_contract.md` § "Part 6 — The canonical inverse policy, completed"

## Deliverables
- `kernel::decode::invariant::rigid`, the bench `hold-rigid-tau`, and the calibration proposal for `τ`.
- `crates/engine/tests/hold_cross_backend.rs`, package `engine`, with the tests `hold_outcomes_cross_backend`, `hold_outcomes`' GPU arm, and `hold_rigid_tau_tags`, the bench's lavapipe leg; a step running that binary in both the `gpu-metal suites` and `gpu-lavapipe suites` jobs of `.github/workflows/ci.yml`, since those jobs run only the selectors named in their steps; and its entries in `.config/nextest.toml`, as `engine::decode_cross_backend` has.

## Acceptance tests
- `cargo nextest run -p engine --test hold_cross_backend hold_outcomes_cross_backend` and hold_rigid_tau_tags, in CI's gpu-metal suites and gpu-lavapipe suites jobs — the tags agree across backends outside the band about each threshold and the flips inside it are reported; on one device two runs are bit-identical; control: a tag from s = 0 and K̂ = 0 differs on the rigid draws.
- `cargo xtask bench hold-rigid-tau` — against a criterion written before measuring, the proposal shows τ at masses log-uniform to 10⁻³, on the two GPU backends, and the kernel routine's cost. The Metal leg and the cost run on the human's Mac and wait for that run; the lavapipe leg is a tag measurement, no timing, and runs as `hold_rigid_tau_tags` in that same step of CI's `gpu-lavapipe suites` job (`PRIN_GPU_BACKEND=vulkan`), where the plan sets lavapipe up. A reviewer checks it, the human confirms it at the M8 gate.

## Notes
- Free charts take no tilt target on L*; a chart holding L_z by construction moves by value.
- Hold `L_z` on the CPU is TASK-M2-69's; this task keeps `τ` and the GPU tags. `τ` is read provisionally at M2 and confirmed here.
