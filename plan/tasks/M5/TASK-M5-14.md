# TASK-M5-14 — Dispatch queue: epochs, in-flight limit, positional readback and the measurement path

- **Milestone:** M5
- **Depends on:** TASK-M5-04, TASK-M5-09
- **Reviewers:** code, perf
- **Pitfalls:** none
- **Size:** ~400 lines

## Goal
The engine dispatches quads through a queue that keeps 2 to 4 of them on the GPU at once, the number a register constant
chosen by measurement. A job is submitted, polled and cancelled without waiting for the device, and its results are read
back by position without holding the frame's thread. Which jobs the view has left behind is the planner's to say: a quad
of a plane the view has left is never painted, and is kept as the first eviction victim. The measurement path marches a
uniform grid, no adaptive subdivision, and returns every per-sample result.

## References
- `docs/contracts/principia_scheduler_contract.md` § "Part 6 — The settled policy"
- `docs/contracts/principia_caching_contract.md` § "Part 5 — The stale backdrop: blur means loading"
- `docs/contracts/principia_caching_contract.md` § "Part 6 — The responsiveness invariant: the main thread never waits"
- `docs/design/principia_dd_generation_root.md` § "Identity"
- `docs/contracts/principia_scheduler_contract.md` § "Part 2 — Refinement density is not probability density (enforced here, because this is where it would break)"
- `docs/gui/principia_render_gui_spec.md` § "G10. Measure — a tool on the figure (`10_measure.png`)"
- `docs/gui/design/GUI_DESIGN_NOTES.md` § "10 Measure — a tool on the figure"
- `docs/gui/principia_render_gui_spec.md` § "G14. Settled by the notes (record)"

## Deliverables
- `crates/engine/src/dispatch/{readback.rs, measure.rs}`; the queue is the march's own (`quadtree/march.rs`'s `Threaded`)
  over the GPU's survey (`quadtree/gpu.rs`), and the planner's word is `planner::superseded`.
- The outcome shares of a region in the Measure window.

## Acceptance tests
- `cargo nextest run -p engine queue_tests` — no more quads at once than the register's number, in [2, 4]; quads that finish out of order are each their own; a job cancelled on the device is never delivered; a quad of a plane left is never drawn and is the first let go.
- `cargo nextest run -p engine dispatch::readback` — buffers and ranges come back by position; a waiting readback holds up no other thread; no source of the march or the frame waits in the driver.
- `cargo nextest run -p engine dispatch::measure` — a grid is the region in one piece, sample for sample; it asks for the quadtree's own quads; it never holds its caller.
- `cargo nextest run -p engine two_quads_at_once_on_the_gpu_are_each_as_marched_alone`, after `cargo xtask build-kernel`.
- `cargo run --release -p engine --example gpu_in_flight` on a GPU: throughput and pan latency at 1 to 4; the owner confirms the number at the M5 gate.

## Notes
- The in-flight limit is a range (2–4) in scheduler Part 6; the value within it is not given (see Gaps).
