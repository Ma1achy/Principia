# TASK-M4-31 — Near-tie golden cases held only on CI's backends, elsewhere reported

- **Milestone:** M4
- **Depends on:** TASK-M4-30
- **Reviewers:** code
- **Pitfalls:** none
- **Size:** ~150 lines

## Goal
The runner keys a near-tie reference by API, so the `vulkan` references, made on lavapipe, are compared on every Vulkan driver. It stops doing that on a driver CI does not render on, and reports instead.

## References
- `docs/contracts/principia_parity_contract.md` § "4. Tolerance — and the cross-backend reality"
- `docs/contracts/principia_parity_contract.md` § "6. The harness"

## Deliverables
- `xtask/src/golden.rs`: the runner knows the render's driver; a case with one reference per backend is compared on Metal and on lavapipe, and elsewhere its max step and pixel count are reported with the driver's name, with no pass or fail; its module doc says so.
- No reference, baseline row or tolerance changes.

## Acceptance tests
- `cargo test -p xtask golden_near_tie` — with the render's driver identity injected, a per-backend case compares at 0 steps on Metal and on lavapipe and fails there when one byte differs; on another Vulkan driver it reports the driver and the max step and exits clean; a one-reference case still fails on that driver when a byte differs; control: a runner that compares the per-backend case on the other driver fails it.
- `cargo xtask golden --all` in `gpu-metal` and `gpu-lavapipe` — every case as before, 0 steps.

## Notes
- It depends on TASK-M4-30 for the adapter's identity.
- Today's per-backend cases are `quantise/halfway` and `quantise/halfway_automatic` (`fixtures/golden/BASELINES.md`).
- The Windows runner's `win-vulkan` reports, and does not assert, the `golden_halfway` reference tests and the golden suite `quantise`, through the `win-reported` and `win-asserted` profiles of `.config/nextest.toml` and the reporting steps of `.github/workflows/win-gpu.yml`. When this task lands, each test its scoping makes pass on that card goes back to an ordinary asserting step: it leaves both profiles' lists, and `xtask/tests/ci_self_hosted.rs`'s `REPORTED` list, in this task's pull request.
