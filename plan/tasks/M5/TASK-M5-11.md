# TASK-M5-11 — Memory budgets, the hard cap and continuous pressure

- **Milestone:** M5
- **Depends on:** TASK-M5-09, TASK-M5-10
- **Reviewers:** code, perf
- **Pitfalls:** PIT-3, PIT-9
- **Size:** ~450 lines

## Goal
Memory is budgeted before it is allocated and watched continuously. The cache's hard cap is a fraction of the
budget device characterisation detects (never a constant); the requirement `quads × (N² × (E+1) × sizeof(SimState) +
sizeof(QuadReduction))`, the per-quad reduction counted at every `N`, is
checked against adapter limits and a misfit reduces the tier and reports it; a forced setting that fails to allocate
drops to a working tier with a message. Pressure is three states re-evaluated through the session — comfortable,
pressured (stop growing the tree, keep serving, report cap-bound), reclaiming (evict). The low-cap path is exercised
deliberately. The full process footprint is measured, not inferred.

## References
- `docs/design/principia_dd_simstate_payload.md` § "7. Memory"
- `docs/design/principia_dd_telemetry_and_tiers.md` § "6.2 Memory pressure — CONTINUOUS, not an error condition"
- `docs/design/principia_dd_telemetry_and_tiers.md` § "Three states, not two"
- `docs/design/principia_dd_telemetry_and_tiers.md` § "6.2a Budgeting before allocating"
- `docs/design/principia_memory_tiers.md` § "4.1 The same six tiers on the three axes"
- `docs/design/principia_memory_tiers.md` § "7. The "are you sure?" safety system (three severities, none blocking)"
- `docs/design/principia_temporal_architecture_note.md` § "The one accepted cost (stated plainly)"
- `docs/design/principia_temporal_architecture_note.md` § "Decisions — DECIDED (ratified in conversation; recorded here so they don't evaporate)"
- `docs/design/principia_temporal_architecture_note.md` § "Footguns (all re-applications of disciplines already established)"
- `docs/contracts/principia_caching_contract.md` § "Part 7 — The current-state cache (resume points, hard-capped)"
- `docs/design/principia_quality_device_note.md` § "What this subsystem resolves (two previously-open questions)"
- `docs/design/principia_dd_telemetry_and_tiers.md` § "And test it deliberately"

## Deliverables
- `crates/engine/src/memory/{budget.rs, pressure.rs}`: cap from the detected budget, pre-allocation fit, tier
  fallback with its message, the three-state machine.
- `crates/engine/tests/memory_pressure.rs`: scripted budget drop; injected allocation failure at Extreme; low-cap run.
- `cargo xtask bench process-memory`: peak process memory per tier config.

## Acceptance tests
- `cargo xtask bench process-memory` — record peak process memory for the tier configs on a 16 GB unified-memory machine.
- `cargo test -p engine pressure_states` — a scripted budget drop mid-session moves the state through pressured to reclaiming.
- `cargo test -p engine budget_before_allocate` — an adapter with small limits causes a reported tier reduction, never a failed allocation; the requirement includes `sizeof(QuadReduction)` per quad at every `N`, and a control omitting it admits a configuration the full requirement refuses.
- `cargo test -p engine hard_cap_fraction` — hard cap scales with the reported available memory for each tier.
- `cargo test -p engine forced_tier_fallback` — inject allocation failure at Extreme; app falls back to a lower tier and shows the fallback message.
- `cargo test -p engine cache_cap_bytes` — cache bytes never exceed the cap; entries hold no past-t state; cap scales with the detected budget.
- `cargo test -p engine low_cap_never_blanks` — low-cap run: no blank frame, frame time within budget, cap-bound reported.
- Proposal: the pressured-onset threshold (fraction of the hard cap) with evidence from the scripted budget-drop run; the human confirms it at the M5 gate.

## Notes
- "An OOM path that has never executed is an OOM path that does not work": the low-cap test must drive the system
  through pressured and reclaiming, and the blank-frame assertion must be able to fire (pitfalls §3, §9).
- The cap fraction and the pressured/reclaiming thresholds are not given by the corpus (see Gaps).
- RQ-88 ruled: R-120 — pressure eviction takes the lowest cost-weighted resistance first (TASK-M5-09).
- RQ-100 ruled: R-113 — the memory-fit margin is REQ-PERF-093, calibrated in TASK-M5-10 (a dependency of this task).
- Closes, for gaps the corpus leaves open: REQ-PERF-087 (R-71 calibration) (classification accepted by R-132).
- *19 Nov 2026 (R-1034, applied by TASK-M0-76; logged in `plan/DECISIONS-LOG.md`):* qa's independent tests are asked only of physics-critical tasks, those naming physics among their reviewers, and this task's list names no physics, so qa no longer reviews it. *Was (Reviewers):* "code, qa, perf".
