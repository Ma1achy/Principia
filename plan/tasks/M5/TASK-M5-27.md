# TASK-M5-27 — No compile on the gesture path

- **Milestone:** M5
- **Depends on:** TASK-M5-21
- **Reviewers:** code
- **Pitfalls:** none
- **Size:** ~400 lines

## Goal
A gesture never reaches the compiler. The compute side has no runtime source compiler: one SPIR-V module per integrator
variant, loaded on first use and never keyed by chart, the set bounded by the rule in lowering Part 4. The fragment side
creates pipelines on the compile worker, last-valid kept. A lint fails if a gesture handler's call graph reaches
pipeline or shader-module creation.

## References
- `docs/contracts/principia_lowering_contract.md` § "Part 4 — The precompile rule"
- `docs/contracts/principia_caching_contract.md` § "Part 6 — The responsiveness invariant: the main thread never waits"

## Deliverables
- `docs/contracts/principia_lowering_contract.md` Part 4: the variant set as built and the rule that bounds it.
- `xtask/src/lint_gesture_compile.rs` (`cargo xtask lint gesture-compile`): the gesture roots, the hand-offs, the chain
  printed on a finding.

## Acceptance tests
- A seeded chain from a gesture to a pipeline creation fails the lint; a hand-off stops it; a stale root fails.
- `build_kernel_builds_one_module_per_integrator_variant`: the modules are the integrator variants and no more.

## Notes
- Built already: `engine::variants` (the table, `VariantTable`, `module_builds`), `render::pipeline_cache` (async
  compile, last valid), `compute::pipelines_created`.
