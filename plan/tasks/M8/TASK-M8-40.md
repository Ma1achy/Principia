# TASK-M8-40 — Browser gates: Tier-N on real browsers, and the Playwright fragment goldens

- **Milestone:** M8
- **Depends on:** TASK-M8-38, TASK-M7-18, TASK-M4-47
- **Reviewers:** code, qa, physics
- **Pitfalls:** PIT-9, PIT-10
- **Size:** ~350 lines

## Goal
The browser build is checked against the native wgpu Tier-N tolerances: the Tier-N suite runs on Chrome stable and Safari, every quantity within tolerance, out-of-tolerance quantities recorded. Colour output is verified nightly, on GUI and colour PRs and at each gate by Playwright golden-image diffs on Chromium and WebKit (Playwright's Safari engine) of the fragment output against the same baselines native wgpu offscreen has set since M1, outside the parity suite, to the M7 golden tolerance. Browser against CPU is structural: TASK-M4-47's three-arm report runs through the browser's WGSL path, dispatched in whole landings. The wasm host's `N_sub` threshold generator reproduces the native fixture's bits.

## References
- `docs/contracts/principia_parity_contract.md` § "4. Tolerance — and the cross-backend reality"
- `docs/contracts/principia_parity_contract.md` § "6. The harness"
- `docs/contracts/principia_parity_contract.md` § "7. What this contract does *not* cover"
- `docs/design/principia_dd_integrator.md` § "3.3 Substep law — and the determinism pin, made concrete"

## Deliverables
- `web/tests/tier_n.spec.ts` — the Tier-N suite driven in Chrome stable and Safari, reporting per-quantity spread.
- `web/tests/three_arm.spec.ts` — the three-arm report (browser f32 against CPU f32 and CPU f64) over a grid marched in whole landings through the browser build's WGSL path, in Chrome stable and Safari.
- `web/tests/fragment_golden.spec.ts` (Playwright) + `xtask` `cargo xtask golden browser-fragment` (nightly, on GUI and colour PRs and at each gate; not per-commit), diffing against the same baselines the native wgpu offscreen renderer has set since M1.
- `web/tests/nsub_table.spec.ts` — the wasm build's host threshold generator run over TASK-M3-03's `fixtures/gates/nsub-table/`, in Chrome stable and Safari.

## Acceptance tests
- `cargo xtask gate browser-tier-n` — the browser build runs the Tier-N suite on Chrome stable and on Safari; every quantity falls within the native-wgpu tolerance; out-of-tolerance quantities are recorded.
- `cargo xtask golden browser-fragment` (tolerance calibrated at M7) — the Playwright job (nightly, GUI and colour PRs, gates) renders the fragment goldens in the browser build and diffs them against the native-wgpu baselines within tolerance; no baseline file changes without a recorded gate decision.
- `cargo xtask gate browser-three-arm` — in Chrome stable and Safari the three-arm report: on the regular mask label, detail, the `t_end` window and `total_substeps` within 1% agree with the CPU arms; the flip rate inside the chaotic mask is reported; control: a decode sign swap in the browser arm fails. The browser also runs the pinned control "NaN mid-march → `sim_failed`": a NaN injected mid-march reads `sim_failed`.
- `cargo xtask gate browser-nsub-table` — in Chrome stable and Safari the wasm host generator's tables for every configuration of `fixtures/gates/nsub-table/` equal the fixture's bits; a difference names the configuration and entry and fails; control: the fixture with one entry one ulp off fails the gate.

## Notes
- The wasm leg of the host threshold generator is checked here, where the browser build exists.
- The colour suite runs on Playwright's Chromium and WebKit.
- The browsers are Chrome stable and Safari; goldens render with native wgpu offscreen from M1 and the M8 Playwright suite checks against the same baselines, with no re-baselining without a gate decision.
- The browser legs of the cross-backend parity and `N_sub` checks are closed here.
