# TASK-M4-16 — The pixel inspector's engine side: f64 trace, f32 GPU trace and the divergence overlay

- **Milestone:** M4
- **Depends on:** TASK-M4-04, TASK-M4-06, TASK-M3-27, TASK-M3-36, TASK-M4-09
- **Reviewers:** code, qa, physics, perf
- **Pitfalls:** PIT-3, PIT-10
- **Size:** ~450 lines

## Goal
Divergence is the observable. Click a pixel → its trajectories in shape and real space: the shared kernel on the CPU at f64 or higher with adaptive stepping, the on-demand single-IC f32 GPU trace of the same kernel, and an overlay/diff exposing divergence time and separation growth without reconciling them. A match-integrator mode binds the active GPU occupant, coefficients and step size on the f64 build; adaptive RK45 is reserved for near-collision chasing. The CPU↔GPU continuous cross-check runs only for t < t_max(f32) and says "not applicable" beyond; t_max(f32) is measured against the GPU kernel directly. The atlas, the inspector and the prebake run one kernel and one chart set.

## References
- `docs/design/principia_honesty_precision.md` § "3.1 Four runs of one IC"
- `docs/design/principia_dd_telemetry_and_tiers.md` § "6.3 Device loss, timeouts, driver resets"
- `docs/design/principia_dd_telemetry_and_tiers.md` § "GPU"
- `docs/contracts/principia_canonical_spec.md` § "7. Precision & validation model *(authoritative: `parity_contract`, `validation_ground_truth_note`, `core_design`)*"
- `docs/design/principia_core_design.md` § "Principle: divergence is the observable"
- `docs/design/principia_core_design.md` § "4. Integrate and colour are separate passes — and now separate *mechanisms*"
- `docs/contracts/principia_integrator_contract.md` § "Part 6 — Three boundaries stated honestly (deferred work lands here)"
- `docs/design/principia_dd_integrator.md` § "2. Consolidated contract"
- `docs/design/principia_systems_architecture.md` § "1. The rings — cross-cutting services"
- `docs/design/principia_dd_predictability_horizon.md` § "4.1 The two kernels have different horizons"
- `docs/design/principia_dd_generation_root.md` § "Refinement — the scaling exponent"
- `docs/design/principia_dd_predictability_horizon.md` § "6. Open"
- `docs/design/principia_dd_predictability_horizon.md` § "7.2 `lambda` is 0.6–0.8, not 1 — and `t` is not e-foldings"
- `docs/read_first/principia_00_philosophy.md` § "Why using the same kernel is load-bearing"
- `docs/read_first/principia_00_philosophy.md` § "Three rungs, one kernel, and the standard of truth rises with the cost"
- `docs/read_first/principia_00_philosophy.md` § "1. The one-sentence version"
- `docs/design/principia_dd_predictability_horizon.md` § "4.3 It bounds what the renderer may claim"
- `docs/design/principia_trajectory_viewing.md` § "5. What is honestly comparable (click inspector)"
- `docs/contracts/principia_render_contract.md` § "Part 1 — The payload (render input)"

## Deliverables
- `crates/engine/src/inspector.rs`: `inspect(chart, uv, sim_key, mode)` → f64 trace, f32 GPU trace, divergence time and separation growth; modes: match-integrator, adaptive RK45.
- `crates/validation`: the cross-check gate on `t < t_max(f32)`, reading the recorded value.
- `xtask` gate `f32-horizon`: GPU-kernel runs measuring the f32 predictability horizon; the value recorded in `fixtures/gates/`.

## Acceptance tests
- `cargo test -p engine inspector_traces` — on a Burrau IC the inspector returns both traces, which collide before they part and so have no divergence time, and on another start of its chart that parts, a divergence time; no path nudges one trace toward the other.
- `cargo test -p engine inspector_match_integrator` — match-integrator mode binds the active GPU occupant/params on the f64 CPU build; RK45 is not a wrapper occupant.
- Code reviewer — debug views are fragment occupants; the diff calls the shared kernel twice, at two precisions.
- `cargo test -p validation crosscheck_horizon_gate` — the gate reads the recorded GPU measurement of t_max(f32); the inspector/cross-check past it reports "not applicable" rather than a divergence.
- `cargo xtask gate f32-horizon` — the measured f32 horizon, recorded from GPU-kernel runs.
- `cargo test -p validation atlas_vs_inspector` plus code review — one shared kernel crate serves atlas, inspector and prebake; one IC through the atlas path (f32) and the inspector path (f64) agrees inside the f32 horizon, within the measured Tier N tolerances.
- Definition: the single-IC f32 GPU trace (dispatch form, n(t) and r_i(t) buffer layout, sampling at the sync boundaries, shared times, and how the dispatch takes the one-ulp nudge after its own decode, a zero component under flushed subnormals included, and the dispatch's bound: chunks of whole landings that return, interleaved with frames, never one dispatch to the horizon and nothing resumed mid-interval, by TASK-M4-09's mechanism) written into trajectory_viewing §5, citing the "faithful until" mark (shape-sphere chord 10⁻³) and the "parted at" mark (0.1) as the divergence criterion, and approved by the physics reviewer.
- `cargo test -p engine trace_chunked` — at T = 200 every dispatch ends at a landing, its steps tested against the per-dispatch bound only at landings, as TASK-M4-09's chunk planner gives (the calibrated chunk bound; the test sets a bound under T/2), and the dispatch count is the planner's, and the trace's n(t) and r_i(t) series are bitwise the same at two bounds (controls: a trace issued as one dispatch to T, and one split in a fixed two ways, fail).

## Notes
- The GUI window hosting the inspector is M8; this task delivers the engine surface and its tests.
- Gaps: how the on-demand f32 GPU trace is produced without a stored history, and the definition of "divergence time" (both are defined by the Definition line above).
- The cross-check gate reads the GPU measurement made by the `f32-horizon` gate here; the f64 horizon re-run (TASK-M3-36) supplies the f64 figure and the method.
- The trace is on by default, so its dispatch is bounded; this task defines the dispatch, so perf reviews it, and it depends on TASK-M4-09 for the chunked-dispatch mechanism.
