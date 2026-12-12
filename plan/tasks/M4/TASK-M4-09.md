# TASK-M4-09 — Bounded dispatch: marches chunked at landings that return before a watchdog

- **Milestone:** M4
- **Depends on:** TASK-M4-05, TASK-M4-02, TASK-M3-20, TASK-M3-41
- **Reviewers:** code, qa, physics, perf
- **Pitfalls:** none
- **Size:** ~350 lines

## Goal
"Bound the dispatch, not the work." A long march is split into dispatch chunks small enough to return before a driver watchdog, carrying state between them, with results identical to one long dispatch; the same chunking mechanism drives CPU-side yielding. A chunk is whole sync intervals of the one march (`docs/design/principia_one_march.md`): it ends at a landing, never inside an interval, and each interval's step cap keeps it under the watchdog. The integration loops exit through the `done` flag set by `detect_terminal` on collision or escape, with zero `break` — proven by a 100-landing single dispatch that equals the same march chunked, bit for bit on one device, and agrees with the CPU structurally (TASK-M4-47). The chunk bound itself is a calibration.

## References
- `docs/design/principia_dd_telemetry_and_tiers.md` § "6.3 Device loss, timeouts, driver resets"
- `docs/design/principia_dd_telemetry_and_tiers.md` § "GPU"
- `docs/design/principia_dd_telemetry_and_tiers.md` § "CPU"
- `docs/contracts/principia_integrator_contract.md` § "Part 1 — The shape: a swappable `step()` slot inside a fixed wrapper"
- `docs/notes/principia_gpu_determinism_note.md` § "The discipline (each rule = one measured failure)"

## Deliverables
- The one loop's body (TASK-M4-42) is the one function every chunk, the whole march and TASK-M4-28's pass entry call, on one carried-state type held by slot between chunks.
- `crates/engine/src/field/dispatch.rs`: `Dispatch` advances a batch of slots by a work bound per call, tested at landings only; `Lanes` is the host's. A lane stops at the first landing after its bound (`CHUNK_SUBSTEPS` for a device that must return before its watchdog). The GPU's device joins it behind the same trait.
- No mid-interval pause: `Resume`, `advance_work` and `march_on_work` are deleted by TASK-M4-44; the interval step cap bounds an interval's work.
- `crates/validation/tests/loop_shape.rs`: the 100-landing single-dispatch test.
- `xtask` bench `dispatch-chunk`: per-chunk duration measurements on the human's own Mac (Metal) via `prin profile`, never on a hosted runner; the proposed bound with its evidence in the PR.

## Acceptance tests
- `cargo test -p engine --test cpu marcher` — for every pair, rule and word, the field is bit-identical whole, by a prime count of intervals and one interval a call, on one thread and many, and after a result job's cancel and resume (chunks end at landings, so each call starts at a landing).
- `cargo test -p kernel discipline_lint` (no `break` in march loops, no `for s in 0..N_sub`) plus `cargo test -p validation hundred_steps_one_dispatch` — a GPU march of 100 sync intervals in one dispatch through SPIR-V → MSL (native `wgpu`), and on lavapipe, equals the same march chunked at landings, bit for bit on each device, and agrees with the CPU structurally; control: a chunk that ends mid-interval differs and fails.
- `cargo xtask bench dispatch-chunk` — the PR records the bound with its evidence: measured per-chunk durations against the target backends' watchdog limits; checked by the perf reviewer and confirmed by the human at the M4 gate.

## Notes
- The chunk bound is a calibration: the PR carries the proposed value, its evidence and the reviewer's check, marked pending; the human confirms it at the M4 gate.
- This task is the native half (Metal and lavapipe); the SPIR-V → WGSL → browser-compiler leg is closed at M8 (TASK-M8-40).
