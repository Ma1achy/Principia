# TASK-M4-03 — Tier L: branch decisions on identical inputs, at the enumerated branch inputs, compared across backends and reported

- **Milestone:** M4
- **Depends on:** TASK-M4-02, TASK-M4-29
- **Reviewers:** code, qa, physics
- **Pitfalls:** PIT-9, PIT-10
- **Size:** ~450 lines

## Goal
The determinism pin, held and tested. Every branch input of the kernel is enumerated in the source: `d²` for the substep bucket and collision, the windowed `|Δn̂|` and `E_rel` for escape, the cap and horizon decisions, and the rest. Each multi-op branch input is built only from operations every IEEE backend rounds alike, with no intermediate that can be subnormal, in a fixed written form this task writes and proves, and `d²` is position-quantised. The stateless suite then feeds identical inputs to CPU-f64, CPU-f32 and the native GPU and reports every Tier L decision that differs, against a control that must fork; GPU against CPU is structural (TASK-M4-47), so the cross-backend fork count is a report, and on one device the decisions are exact. Descriptor determinism is audited at the inputs that feed it, not at the packing expression.

## References
- `docs/contracts/principia_canonical_spec.md` § "2. The determinism law (the other defining decision)"
- `docs/contracts/principia_canonical_spec.md` § "9. The load-bearing invariants (the walls — the primary comparison checklist)"
- `docs/design/principia_systems_architecture.md` § "1. The rings — cross-cutting services"
- `docs/design/principia_systems_architecture.md` § "2. Component inventory, by rung"
- `docs/design/principia_systems_architecture.md` § "5. The seam catalogue"
- `docs/design/principia_systems_architecture.md` § "6. Cross-cutting invariants (the load-bearing walls)"
- `docs/design/principia_core_design.md` § "Principle: divergence is the observable"
- `docs/contracts/principia_integrator_contract.md` § "Part 4 — Determinism, and the substep as the subtle seam"
- `docs/contracts/principia_integrator_contract.md` § "Part 2 — Occupants and the capability profile"
- `docs/design/principia_dd_integrator.md` § "2. Consolidated contract"
- `docs/notes/principia_gpu_determinism_note.md` § "Why branches are special (continuous divergence is fine; branch divergence is not)"
- `docs/contracts/principia_parity_contract.md` § "Tier L — exact on one device and on the CPU, reported across backends (the bulk of the suite)"
- `docs/contracts/principia_integrator_contract.md` § "Rules the new kernel must hold by construction"
- `docs/design/principia_dd_integrator.md` § "3.3 Substep law — and the determinism pin, made concrete"
- `docs/notes/principia_gpu_determinism_note.md` § "The one-line law"
- `docs/notes/principia_gpu_determinism_note.md` § "The discipline (each rule = one measured failure)"
- `docs/contracts/principia_parity_contract.md` § "Tier B — integer-exact *given the same branch decisions* (integer & packed fields)"
- `docs/contracts/principia_integrator_contract.md` § "And FMA contraction is a live question"
- `docs/read_first/principia_INDEX.md` § "Known open items"
- `docs/read_first/principia_01_pitfalls.md` § "9. A PARITY CHECK THAT MASKS THE BITS THE FORK LANDS IN"
- `docs/contracts/principia_parity_contract.md` § "2. The three tiers"

## Deliverables
- `crates/kernel/src/branch_inputs.rs`: the enumerated list of branch inputs (name, formula, the written form built to that rule, the decisions it feeds, the descriptor fields downstream of it), referenced from each use site.
- The ionisation gate's stored `E_0` sign in `branch_inputs.rs` as the one enumerated exception, with the decision it feeds and its ulp width.
- Kernel edits: `d²` as f32 positions → one subtraction per axis → each square by the `IeeeBits::product` split form with its floor → one addition; collision as `d² < r_coll²`; `|Δn̂|` and `E_rel` in fixed written forms built to that rule; no runtime `pow`/`sqrt`/`div` feeding a decision (the spike control `ceil((r_sub/√d²)^1.5)` absent from the kernel).
- `crates/validation/tests/tier_l.rs`: property tests over fuzzed and synthetic boundary states; the boundary-state fixture set (`fixtures/gates/tier_l_boundary_states`); a control kernel variant built only in the test with the runtime-transcendental `N_sub`, which must fork.
- `crates/validation/tests/descriptor_inputs.rs`: for each descriptor field, fork-tests at its branch inputs (per the enumerated list), plus a packing-level control that must read 0 forks where the input-level test finds them (pitfalls §9's 0 vs 83).

## Acceptance tests
- `cargo test -p validation tier_l_d2` — `d²` computed on every backend is compared for fuzzed position pairs and the differences reported (bit-identical under the strict forms; TASK-M4-48 replaces them with the plain form), separations whose squares fall below f32's smallest normal included; control: the superseded lone-multiply-and-fma form, evaluated on the CPU under an unfused or flush-to-zero emulation, gives a different `d²` or bucket on at least one pair.
- `cargo test -p validation tier_l_collision` — fuzzed pairs near `r_coll` on CPU and GPU: the collision decisions compared, the differing ones reported; control: the superseded explicit-fma `d²` under an unfused or flush-to-zero CPU emulation decides at least one pair differently.
- `cargo test -p validation tier_l_branches` — identical per-step inputs (fuzzed states) dispatched on GPU-f32 and CPU-f64: `N_sub`, cap, collision, escape, horizon, `SIM_FAILED` and terminal decisions compared, the differing ones reported; no code adjusts continuous values toward agreement; no test asserts label equality along a chaotic trajectory.
- `cargo test -p validation tier_l_boundary_states` — stateless test over boundary states: `N_sub`, terminal label and precedence, `state`, escaper identity, collision pair, feasibility and degenerate branch + reason, mirror-tie choice, coincident-pair rejection, decode-mode selection and loop iteration structure compared, the ionisation gate's `E_0` sign by `tier_l_e0_sign`, across CPU-f64, CPU-f32 and native GPU (GitHub-hosted `macos-15` for Metal, and lavapipe as the second native backend), the fork count reported (spike baseline 705 states); the runtime-`pow` control forks on the same inputs.
- `cargo test -p validation tier_l_e0_sign` — boundary states either side of `E_0 = 0` on CPU-f64, CPU-f32, gpu-metal and gpu-lavapipe: a differing ionisation decision is reported with its distance from 0 in ulps of the larger of `|K_0|` and `|V_0|`, and no code reconciles it; the proposal for the width of the ionisation gate's `E_0` sign comes from this measurement; control: a stored `E_0` perturbed past the width on one backend is reported as past it.
- Physics reviewer, against `branch_inputs.rs`: an enumerated list of branch inputs exists; each multi-op input's form is built to that rule, written and proved by this task, `E_rel`'s and `|Δn̂|`'s by TASK-M4-29; nothing relies on per-backend FP-contraction settings or on `fma` being fused; every branch input is enumerated and none is fed by runtime `pow`/`sqrt`/`div`, the spike control absent, `E_0`'s sign the only exception, so marked.
- `cargo test -p validation descriptor_input_forks` — the parity audit enumerates the branch inputs feeding each descriptor field (per the enumerated list) and fork-tests those; the packing-level control reads 0 forks against the input-level 83.

## Notes
- Domain statement required in the test output: fixed inputs, per step (pitfalls §10).
- This task is the native half of GPU parity (Metal and lavapipe); its browser-GPU leg is closed at M8 (TASK-M8-40). It also carries the native-GPU legs dropped from M3: `N_sub` and the capped step.
- Across backends the decisions are reported, not asserted: GPU against CPU is structural (TASK-M4-47), and the shipped math mode is the default (TASK-M4-48). TASK-M4-20 measures the math mode's error against CPU f64.
- `|Δn̂|`'s and `E_rel`'s fixed forms are TASK-M4-29's, so this task depends on it. TASK-M4-48 replaces the written forms (`IeeeBits::product`, the `Wide` escape tests, `branch_inputs.rs`) with the plain ones; clamp before cast, the loop shape, the NaN → `sim_failed` control, the `−0` tests and integer arithmetic stay pinned.
- The width of the ionisation gate's `E_0` sign is proposed here, for the human to confirm.
