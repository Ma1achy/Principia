# TASK-M4-48 — The GPU math mode: fused, NaN and infinity honoured, no cross-backend bit-identical branch inputs

- **Milestone:** M4
- **Depends on:** TASK-M4-42, TASK-M4-43, TASK-M4-47
- **Reviewers:** code, qa, physics, perf
- **Pitfalls:** §9, §10, §11, §12
- **Size:** ~600 lines

## Goal
The GPU compiles for speed: it fuses and reassociates but honours NaN and infinity. Branch inputs are no longer built
bit-identically across backends, and every division is the backend's own. Built after the one loop, the GPU entries and
guard 2, so each step keeps a standing same-device exact test.

## References
- `docs/design/principia_one_march.md` § "Speed first on the GPU, error measured"
- `docs/notes/principia_gpu_determinism_note.md` § "Scope: three kinds of agreement"

## Deliverables
- The math mode (MSL `relaxed`, verified on the device; the equivalent on Vulkan and DX12) as the default.
- The Vulkan division rewrite (`engine::compute::division`) off the default path.
- `IeeeBits::product` in `d2_quantised`, the `Wide` escape tests and `branch_inputs.rs` replaced by the plain forms;
  the Tier L tests and cross-backend levels 2–3 rewritten as reports.
- Kept pinned in every mode, with their tests: clamp before cast, the loop shape, the NaN-mid-march → `sim_failed`
  control, the `−0` tests, integer and word arithmetic.
- TASK-M4-20's bench and gate renamed `math-mode` and `math-mode-error`, with a CPU f64 arm and the error against it
  recorded in the run header.
- The MSL continuing-block fix's exact-substep assertion at 1%; `contract(off)` removed once guard 2 passes on Metal
  without it.

## Acceptance tests
- Guard 2 (whole equals chunked, compacted equals uncompacted) exact on Metal under the shipped mode.
- TASK-M4-47's three-arm test green; the speed change reported with the frames harness.
- `cargo xtask gate math-mode-error` — the shipped mode's error against CPU f64 (branch-word forks, the largest
  difference per continuous word, the outcome-class fractions), each against a line written in the PR before the run;
  control: one mode against itself on one device reports zero.
- `cargo test -p engine --test goldens march_pins` unchanged: the CPU march is untouched by the GPU math mode.
