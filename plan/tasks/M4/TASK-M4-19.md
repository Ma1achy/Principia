# TASK-M4-19 — First kernel benchmarks: the march's bottleneck, N = 8 vs 16, and one quad thread-count constant

- **Milestone:** M4
- **Depends on:** TASK-M4-06, TASK-M4-09
- **Reviewers:** code, perf
- **Pitfalls:** none
- **Size:** ~300 lines

## Goal
The first measurements of the kernel the corpus leaves to the build. The march kernel is profiled at production dispatch granularity to confirm whether it is bandwidth- or arithmetic/occupancy/register-bound and whether it spills. N = 8 vs N = 16 is measured on a WebGPU target and recorded, with workgroup limits measured from the adapter rather than quoted; a validation check asserts N² ≤ `maxComputeInvocationsPerWorkgroup` for every N the tiers can select. One constant for the quad thread count lives in the shared source, and the docs that state it agree. The bottleneck and spill measurement is folded into the one march's register and spill work (`docs/design/principia_one_march.md` § "Register and spill work"): it profiles each per-pair module after TASK-M4-43, not the survey's one module.

## References
- `docs/design/principia_dd_simstate_payload.md` § "3. The word buffer — `free_group_word`"
- `docs/design/principia_dd_simstate_payload.md` § "8. Build-time settles (measure / specify once running)"
- `docs/design/principia_dd_generation_root.md` § "3.3 `free_group_word` (uint4) — mixed-radix packing, **in a separate buffer**"
- `docs/design/principia_memory_tiers.md` § "4. The six quality tiers"
- `docs/contracts/principia_scheduler_contract.md` § "Part 6 — The settled policy"
- `docs/design/principia_systems_architecture.md` § "Still to check"
- `docs/read_first/principia_INDEX.md` § "Known open items"
- `docs/contracts/principia_lowering_contract.md` § "Part 5 — The resolution function (the "switch", concretely)"

## Deliverables
- `xtask` benches `march-bottleneck` and `quad-n` (writing profiler schema v1 records).
- `crates/engine`: adapter-limit query and the N² check applied to every tier and Custom value.
- `crates/kernel`: the single quad-thread-count constant; doc edits conforming systems_architecture §5.5, memory_tiers §4, the scheduler and lowering contracts and the quality device note, with the "Removed lines" note.

## Acceptance tests
- `cargo xtask bench march-bottleneck` — each per-pair march module profiled at production dispatch granularity; bound type, spill counts and loop-header phi counts recorded.
- `cargo xtask bench quad-n` — N = 8 vs N = 16 profiled on a WebGPU target and the result recorded; `cargo test -p engine workgroup_limits` asserts N² ≤ `maxComputeInvocationsPerWorkgroup` (measured) for every tier and Custom value.
- `cargo test -p kernel quad_thread_constant` plus perf review — one constant for the quad thread count in the shared source; all docs/config reference it.
- `cargo test -p engine tier_n_cap` — Ultra and Extreme have N = 16 (N² = 256); proposal: their E and render scale with evidence (the N = 8 vs 16 benchmark, the memory estimator), reviewer-checked, confirmed by the human at the M4 gate.

## Notes
- Ultra and Extreme cap N at 16 and scale through E and render scale, whose values stay calibrated here.
