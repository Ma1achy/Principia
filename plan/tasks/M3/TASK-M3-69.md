# TASK-M3-69 — The FTLE field's chart independence

- **Milestone:** M3
- **Depends on:** TASK-M3-14, TASK-M2-71
- **Reviewers:** code, qa, physics
- **Pitfalls:** none
- **Size:** ~150 lines, the test included

## Goal
FTLE and the Lyapunov exponent are computed in physical phase space, never in chart coordinates, so a chart's warp can't change a system's exponent: two charts that decode one state give it one `λ_T`, read on copy 0. The Benettin shadow's `δ₀` (TASK-M3-14; its direction fixed by dd_integrator § 3.8) is a function of the state, never of the chart. Split from TASK-M3-14, since the test needs TASK-M2-71's warped chart; it waits for M2's gate.

## References
- `docs/design/principia_chart_composition.md` § "6.5 Chaos measures live in phase space"
- `docs/design/principia_chart_composition.md` § "12. Tests that can fail"
- `docs/design/principia_dd_integrator.md` § "3.8 Co-computations (tier-gated, ride the forward pass)"
- `docs/design/principia_dd_simstate_payload.md` § "5. Derived — computed at read, NOT stored"

## Deliverables
- The `ftle_chart_independent` test in `crates/engine`, with its control.

## Acceptance tests
- `cargo test -p engine ftle_chart_independent` — a linear chart, a warped one at a pixel where the warp's value is exact, and a third with a different tangent through the same state, a tilted pair, decode one bit pattern and give one lambda_T bit for bit, read on copy 0; control: delta_0's direction taken from a chart tangent fails.

## Notes
- The chart-independence requirement and its acceptance arm moved here from TASK-M3-14. Waits for TASK-M2-71's warps and M2's gate.
