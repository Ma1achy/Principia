# TASK-M3-40 — The fixed sync quantum: one grid of physical time, the march stopping only on it, live, catch-up and re-boot bitwise

- **Milestone:** M3
- **Depends on:** TASK-M3-08, TASK-M3-75
- **Reviewers:** code, qa, physics
- **Pitfalls:** PIT-4
- **Size:** ~250 lines, the tests included

## Goal
Every pair's sync grid is a fixed quantum of physical time (`none` marching it as `M = Δ_sync/dt_step` blocks), `Δ_sync`, the same for every run and independent of the horizon and of frame timing. Steps are sized from `Δ_ref`, never from the target a call asks for or from `Δ_sync`; the march stops only on a boundary `t = k·Δ_sync`, each chunk of the one loop ending at the latest landing at or before its target; so live march, catch-up and re-boot reach the same state bitwise. `Δ_sync` is a runtime setting with default 1/8 (TASK-M4-45).

## References
- `docs/contracts/principia_integrator_contract.md` § "The sync grid is a fixed quantum of physical time"
- `docs/contracts/principia_integrator_contract.md` § "Part 2a — Widening the slot: `owns_time_mapping`, and the `advance` signature"
- `docs/contracts/principia_integrator_contract.md` § "What this preserves, and what it costs"
- `docs/contracts/principia_integrator_contract.md` § "Part 3 — Parameter ownership (who owns what)"
- `docs/contracts/principia_integrator_contract.md` § "Part 2b — Regularisation is a SECOND swappable axis, not a property of the stepper"
- `docs/read_first/principia_01_pitfalls.md` § "3. Standing rules earned in this sequence"

## Deliverables
- `crates/kernel/src/regularisation/sync.rs` — the grid: boundaries at `k·Δ_sync` from the constants register, `ADVANCE`'s target snapped to the latest boundary at or before it, each interval's step control sized from `Δ_sync` (Aarseth–Zare's `dt_left` is `Δ_sync`).
- `Δ_sync` in the constants register beside `r_pole`, on the sim key's config so a change re-integrates.

## Acceptance tests
- `cargo test -p kernel sync_quantum_bitwise` — for Heggie, Aarseth–Zare and logH on a close-encounter fixture, the state at a grid time reached in one `ADVANCE`, in `ADVANCE` calls each advancing its target by a fixed increment of physical time that is not a multiple of `Δ_sync` (at the proposed `Δ_sync` and at the second value run), so the targets lie off the grid, and by re-boot from `t = 0` after a pause, is bitwise identical, at `T = 50` and `T = 200` with the same boundaries; an off-grid target returns the boundary before it; controls: a march that resizes its step to land on the off-grid frame targets differs and fails, a grid of `t_max / n_sync` differs between the two horizons and fails; a copy that collides between boundaries latches at the firing step, `t_end` that step's time and `ADVANCE` returning there, live, catch-up and re-boot agreeing bitwise; control: a march that carries the collided copy on to the next boundary, or holds `t_end` back to the previous one, fails.

## Notes
- The cost and label-flip evidence for `Δ_sync` is prin-rs's `sync_grid_probe` (`docs/incoming/2026-10-21_gap_sweep_integrator/`, a record). The value is proposed by TASK-M3-68 and confirmed at the M3 gate; until then the tests run at the proposal's value and at a second one.
- The frame loop's side, the live set advancing by whole quanta, is TASK-M5-21's.
- TASK-M3-08 is scoped to Heggie, registered once at `t = 0`, and the radial collision gate; logH, the seam wiring into `integrate_with` and the visible re-registration count are TASK-M3-75's. This task depends on both.
- `none` marches the same grid, as blocks of `dt_step` (TASK-M4-42); there is no separate macro-step grid.
