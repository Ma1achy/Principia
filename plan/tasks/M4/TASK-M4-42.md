# TASK-M4-42 — The regulariser skeleton and the one loop in the kernel

- **Milestone:** M4
- **Depends on:** TASK-M4-41
- **Reviewers:** code, qa, physics
- **Pitfalls:** §1, §4
- **Size:** ~1500 lines

## Goal
One loop in the kernel for every pair, added beside the wrapper: the regulariser box's `advance_interval` around the
stepper box's `step`, landings at `Δ_sync`, per-step watchers and per-landing consumers.

## References
- `docs/design/principia_one_march.md` § "The design", § "Register and spill work"

## Deliverables
- The skeleton written once; `advance_interval` for Heggie, logH, Aarseth–Zare and none (M blocks of `dt_step`, `N_sub`
  per block); `Landing { landed, end }`; one step call site in the landing.
- The consumers per landing (Welford, `θ̃`, the escape window, FTLE renormalisation); closure per step (per block under
  none); event times written in ticks `τ` in the kernel by the one rule (design § "Event times keep 0.001
  resolution": landing `k` at `⌈kΔ_sync/τ⌉`, an unlanded stop clamped into `[⌈kΔ_sync/τ⌉, ⌈(k+1)Δ_sync/τ⌉ − 1]`),
  with the payload schema and sim-key version bumped; the read-side forms with them, on the compiled-in `DELTA_SYNC`:
  `n_land = ⌊t_end_step·τ/Δ_sync⌋`, Welford's `h = Δ_sync` and the FTLE's `completed_renorms`.
- The interval cap, `DISPATCH_CHUNK_SUBSTEPS` = 16384 steps, with its forced landing and bit 31 of `budget_bits`;
  under none the config refuses `M × N_max` above it and a `Δ_sync` that isn't a whole multiple of `dt_step`, so none
  never force-lands. The co-march hook.
- `Resume`, `advance_work` and `march_on_work` stay until the wrapper's callers have moved; TASK-M4-44 deletes them.

## Acceptance tests
- `cargo test -p engine --test goldens march_pins` — the boundary states hold for every pair; the fields that move by
  design (design § "Guards", guard 3) are named and re-blessed alone. The count of pinned runs that hit the interval
  cap is written in the PR before the run; a cap-hit pin is re-blessed with bit 31 named.
- The tick of an unlanded stop stays in its interval: `⌊t_end_step·τ/Δ_sync⌋` equals the landings completed, at the
  default `Δ_sync = 1/8` and at `Δ_sync = T/n` (where `Δ_sync/τ` is not an integer); control: an unclamped tick at the
  end of an interval reads one landing too many.
- The swap test: every pair runs through the one loop; control: a pair with its own path fails.
- Figure-eight closure and Burrau anchors.
