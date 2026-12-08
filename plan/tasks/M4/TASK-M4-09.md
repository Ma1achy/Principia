# TASK-M4-09 — Bounded dispatch: chunked marches that return before a watchdog

- **Milestone:** M4
- **Depends on:** TASK-M4-05, TASK-M4-02, TASK-M3-20, TASK-M3-41
- **Reviewers:** code, qa, physics, perf
- **Pitfalls:** none
- **Size:** ~350 lines

## Goal
"Bound the dispatch, not the work." A long march is split into dispatch chunks small enough to return before a driver watchdog, carrying state between them, with results identical to one long dispatch; the same chunking mechanism drives CPU-side yielding. The integration loops exit through the `done` flag set by `detect_terminal` on collision or escape, with zero `break` — proven by a 100-macro-step single dispatch matching the CPU's branch words. The chunk bound itself is a calibration.

## References
- `docs/design/principia_dd_telemetry_and_tiers.md` § "6.3 Device loss, timeouts, driver resets"
- `docs/design/principia_dd_telemetry_and_tiers.md` § "GPU"
- `docs/design/principia_dd_telemetry_and_tiers.md` § "CPU"
- `docs/contracts/principia_integrator_contract.md` § "Part 1 — The shape: a swappable `step()` slot inside a fixed wrapper"
- `docs/notes/principia_gpu_determinism_note.md` § "The discipline (each rule = one measured failure)"

## Deliverables
- `crates/kernel/src/driver/wrapper.rs`: the body of `integrate_with`'s loop as one function on one carried-state type, owned here and called by that loop, by every chunk and by TASK-M4-28's pass entry, with no change of behaviour. The type holds `(m, r, p)`, the macro index and every register the loop reads between macro-steps: `Geom`, `SubstepState`, the Welford state, `completed`, `n_0`, the cadence's and detectors' registers, the lagged `n̂` wherever it is placed, and a regularised occupant's `budget_word`.
- `crates/engine/src/field/dispatch.rs`: `Dispatch` advances a batch of slots by a count of steps per call; `Lanes` is the host's. The count is the unit of work (`CHUNK_SUBSTEPS` for a device that must return before its watchdog), the same for every lane, never "to the next sync boundary": a lane that would cross a boundary lands on it and goes on inside its count. The GPU's device joins it behind the same trait.
- `crates/kernel`: `Advance::advance_work`, the occupants' resumable step; a paused regularised interval keeps its loop locals in `Resume`.
- `crates/validation/tests/loop_shape.rs`: the 100-macro-step single-dispatch parity test.
- `xtask` bench `dispatch-chunk`: per-chunk duration measurements on the human's own Mac (Metal) via `prin profile`, never on a hosted runner; the proposed bound with its evidence in the PR.

## Acceptance tests
- `cargo test -p engine --test cpu marcher` — for every pair, rule and word, the field is bit-identical to the CPU path before the march was resumable, whole, by a prime count and one step a call, on one thread and many, and after a cancel and a resume.
- `cargo test -p kernel discipline_lint` (no `break` in march loops, no `for s in 0..N_sub`) plus `cargo test -p validation hundred_steps_one_dispatch` — a GPU dispatch of 100 macro-steps in one dispatch through SPIR-V → MSL (native `wgpu`) and the same dispatch on lavapipe match the CPU branch words.
- `cargo xtask bench dispatch-chunk` — the PR records the bound with its evidence: measured per-chunk durations against the target backends' watchdog limits; checked by the perf reviewer and confirmed by the human at the M4 gate.

## Notes
- The chunk bound is a calibration: the PR carries the proposed value, its evidence and the reviewer's check, marked pending; the human confirms it at the M4 gate.
- This task is the native half (Metal and lavapipe); the SPIR-V → WGSL → browser-compiler leg is closed at M8 (TASK-M8-40).
