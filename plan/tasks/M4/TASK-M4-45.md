# TASK-M4-45 — Δ_sync as a setting, with the schema bump

- **Milestone:** M4
- **Depends on:** TASK-M4-43, TASK-M4-44
- **Reviewers:** code, qa, gui
- **Pitfalls:** §1
- **Size:** ~600 lines

## Goal
`Δ_sync` is a runtime setting with default 1/8, from the GUI to the kernel, keyed in the sim key and the cache key.

## References
- `docs/design/principia_one_march.md` § "One clock", § "What changes in stored results"

## Deliverables
- `Δ_sync` in `SurveyUniforms`, the sim key, the cache key, the ledger rows and codegen, and the GUI; under none, a
  `Δ_sync` that isn't a whole multiple of `dt_step` refused. The 16-bit tick adds no refusal; `T`'s own range is
  unchanged.
- `Δ_sync` a runtime uniform in place of the compiled-in `DELTA_SYNC` that TASK-M4-42's ticks and read-side forms
  use. Raising `T` past 65.535 rescales the stored ticks to the stretched tick, with no restart, once from the
  unstretched tick; a raise from an already stretched tick is a new run.

## Acceptance tests
- A change of `Δ_sync` changes the sim key and the cache key; control: a key that ignores it fails.
- `Δ_sync = 1/8` gives the pinned words.
- `T = 200` runs, its stored ticks stretched and `⌊t_end_step·τ/Δ_sync⌋` = 1600; control: a refusal fails.
- Raising `T` from 50 to 100 continues the march and rescales the ticks: the states and counts equal a run to 100
  from the start; the rescaled event ticks (`t_dmin_step`, `closure_step`, a terminal `t_end_step`) are within one tick
  of it, and `n_land` is equal; control: a raise that keeps the old tick fails.
