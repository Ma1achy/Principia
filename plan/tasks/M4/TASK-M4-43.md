# TASK-M4-43 — One GPU entry per pair module on the loop, compaction and the settled check on the GPU

- **Milestone:** M4
- **Depends on:** TASK-M4-42
- **Reviewers:** code, qa, perf
- **Pitfalls:** none
- **Size:** ~900 lines

## Goal
Each pair module has one entry on the loop, chunked at landings; finished lanes are compacted through an index buffer;
the host reads a count, not every slot; and the hot/cold split is decided by measurement.

## References
- `docs/design/principia_one_march.md` § "Compiled per pair, minimal branching", § "Register and spill work"

## Deliverables
- One entry per pair module (a whole march is rounds of the register's chunk, never one unbounded dispatch); the
  separate `survey`, `survey_word` and `survey_chunk` entries gone.
- The live-slot index buffer and the settled count on the GPU.
- Dispatch size by tile, the fastest the default (TASK-M4-40 measured sixteen 64² dispatches at 0.60–0.65× one 256²).
- The stripped test-only Heggie × RK4 entry at 64² and 256², its line written first (at least 10× the CPU step rate:
  build the hot/cold split; under 2×: the cost is in the step or the device), and the split built or not by it.

## Acceptance tests
- Chunked equals whole: 1, 2, 3 and 7 intervals per chunk give the same words for every pair; control: a chunk that
  re-registers fails.
- Compacted equals uncompacted, bitwise; control: a slot index permuted fails.
- The existing lavapipe word check stays green until TASK-M4-47 replaces it; not a new guard.
- The frames harness at 64², 128², 256² and 1024², reported against the interim line and the goal as the design
  writes them (`docs/design/principia_one_march.md` § "Target").
- Dispatch size measured at 64², 128² and 256² tiles on the same lanes; the fastest becomes the default.
