# TASK-M4-21 — Link parameters on the GPU: the uniform, bitwise today's at the defaults, and a parameter change that moves only the masses it should

- **Milestone:** M4
- **Depends on:** TASK-M4-06, TASK-M2-41, TASK-M2-21
- **Reviewers:** code, qa, physics, perf
- **Pitfalls:** none
- **Size:** ~300 lines, the tests included

## Goal
The baked kernels read the tunable link parameters from the chart params' uniform block, set from `SimConfig`'s `Links`, so a parameter change is a uniform edit and not a variant; at the defaults every payload and golden is bitwise today's; `μ_max = 4` against 5 moves the payloads of a latent view at the fixed non-zero mass logit `z_μ = (0.5, −0.3)` and not those of a latent view with both mass logits at 0 (the mass simplex chart sets its masses directly, so `μ_max` cannot move them).

## References
- `docs/design/principia_dd_generation_root.md` § "3.9 The link registry (consolidated from chart contract Part 2.5)"
- `docs/contracts/principia_chart_decoder_contract.md` § "Links carry a measure"

## Deliverables
- The parameters in the uniform block and their upload from `Links`.
- Tests `link_params_uniform`, `link_param_moves`.

## Acceptance tests
- `cargo test -p engine link_params_uniform` — at the default links and parameters every render and payload is bitwise today's and every existing golden is unchanged; a parameter change changes only the uniform buffer and selects no other compiled variant; control: a uniform left unset (zero) changes the payload.
- `cargo test -p engine link_param_moves` — `μ_max = 4` against 5 gives different payloads on the latent view at `z_μ = (0.5, −0.3)` and identical payloads on a latent view with both mass logits at 0 (the control).

## Notes
- **⚑ Physics review is required**: this task does not merge on the code reviewer's word alone; its reviewer list includes physics. It covers the payloads of the parameter-change test.
- Perf: the uniform adds a few loads per sample, at the march's start and at a lock, never per integrator step; the perf reviewer confirms no per-step load.
- The mass-varying chart of the parameter-change test is not the mass simplex chart, which sets its masses directly and reads no mass link (`crates/kernel/src/chart/mass_simplex.rs`), so `μ_max` cannot reach its payloads; the first arm runs on a latent view at a fixed non-zero mass logit.
- No golden is re-baselined: a moved fixture or golden at the defaults is a failure.
