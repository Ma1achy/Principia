# TASK-M5-24 — Loop hygiene: never wait, per-frame scheduler budget, background priority, backgrounding, queue depth

- **Milestone:** M5
- **Depends on:** TASK-M5-14, TASK-M5-21, TASK-M5-04
- **Reviewers:** code, perf
- **Pitfalls:** none
- **Size:** ~420 lines

## Goal
The loop never waits: it runs on a dedicated render thread, off the input/GUI thread, never awaits GPU work, and the input → view-state →
uniform write → draw path is the only synchronous one. Scheduler work per frame is time-budgeted (N quads, remainder
deferred) with the budget proposed as a calibration; background work (prebake, export job, catch-up march) runs at lower
priority, pre-emptible and yielding; focus loss or a hidden window stops GPU work and the telemetry records it; the GPU
in-flight queue depth is kept shallow, its value proposed as a calibration.

## References
- `docs/contracts/principia_caching_contract.md` § "Part 6 — The responsiveness invariant: the main thread never waits"
- `docs/contracts/principia_caching_contract.md` § "Part 8 — The composed guarantee"
- `docs/contracts/principia_scheduler_contract.md` § "Part 7 — The frame loop (lockstep presentation)"
- `docs/contracts/principia_caching_contract.md` § "Part 6a — The threading model: the render loop lives in a worker (and that worker is the wasm engine)"
- `docs/design/principia_dd_telemetry_and_tiers.md` § "CPU"
- `docs/design/principia_dd_telemetry_and_tiers.md` § "GPU"
- `docs/design/principia_dd_telemetry_and_tiers.md` § "Collect everything relevant, in one file"

## Deliverables
- `crates/engine/src/frame/{budget.rs, background.rs, focus.rs}`; queue-depth control in the dispatch submitter.
- Benchmarks: `cargo xtask bench main-thread-latency`, `cargo xtask bench deep-zoom-landing`,
  `cargo xtask bench input-to-photon`.
- Tests `crates/engine/tests/loop_hygiene.rs`.
- Calibration proposals for the per-frame budget and the queue depth, with their benchmark evidence.

## Acceptance tests
- `cargo xtask bench main-thread-latency` — under heavy scheduler load, main-thread frame/input latency shows no hitch (record max frame time).
- Review checklist (code) — the loop has no blocking await on GPU completion; it is hosted on a dedicated render thread, not the input/GUI thread.
- `cargo xtask bench deep-zoom-landing` — deep-zoom gesture landing with dozens of Jacobian quads: frame time stays within budget.
- Review checklist (perf) — decisions.md records the budget with its evidence: frame-time percentiles on the deep-zoom landing benchmark with dozens of Jacobian quads; the proposed value is marked pending and the human confirms it at the M5 gate, then it is recorded in `decisions.md`.
- `cargo xtask bench deep-zoom-landing` — produces the evidence for the proposal: decisions.md records the budget with its evidence: frame-time percentiles on the deep-zoom landing benchmark with dozens of Jacobian quads.
- `cargo test -p engine background_priority` — under a running export the frame loop keeps its budget.
- `cargo test -p engine backgrounding_stops_gpu` — hiding the tab halts dispatches; the record logs it.
- `cargo xtask bench input-to-photon` — measured input-to-photon latency with in-flight depth recorded in telemetry.
- Review checklist (perf) — decisions.md records the depth with its evidence: measured input-to-photon latency and throughput at each candidate depth; the proposed value is marked pending and the human confirms it at the M5 gate, then it is recorded in `decisions.md`.
- `cargo xtask bench input-to-photon` — produces the evidence for the proposal: decisions.md records the depth with its evidence: measured input-to-photon latency and throughput at each candidate depth.

## Notes
- Calibrations this task proposes: REQ-SCHED-076, REQ-PERF-082.
- REQ-SCHED-076 and REQ-PERF-082 are R-71 calibrations: proposed values with evidence in the PR; the human
  confirms them at the M5 gate.
- RQ-99 ruled: R-113 — the native frame loop runs on a dedicated render thread (REQ-SYS-034's M5 half); the wasm-engine worker is REQ-SYS-039/049 (M8, TASK-M8-37). REQ-DEC-036 moved to M5 (TASK-M5-04), so the deep-zoom-landing benchmark's Jacobian quads carry real x₀/J_D; the switchover (REQ-DEC-033/037) is still M6's.
- *19 Nov 2026 (R-1034, applied by TASK-M0-76; logged in `plan/DECISIONS-LOG.md`):* qa's independent tests are asked only of physics-critical tasks, those naming physics among their reviewers, and this task's list names no physics, so qa no longer reviews it. *Was (Reviewers):* "code, qa, perf".
