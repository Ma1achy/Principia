
- The cost and label-flip evidence for `Δ_sync` is prin-rs's `sync_grid_probe` (`docs/incoming/2026-10-21_gap_sweep_integrator/`, a record). The value is proposed by TASK-M3-68 and confirmed at the M3 gate; until then the tests run at the proposal's value and at a second one.
- The unregularised macro-step grid is unchanged: `dt_macro`.
- The frame loop's side, the live set advancing by whole quanta, is TASK-M5-21's.
- TASK-M3-08 is scoped to Heggie, registered once at `t = 0`, and the radial collision gate; logH, the seam wiring into `integrate_with` and the visible re-registration count are TASK-M3-75's. This task depends on both.
