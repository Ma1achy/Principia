# TASK-M0-58 — The Windows runner's DX12 run, Phase 2: the GPU suites on DX12 as a named measurement

- **Milestone:** M0
- **Depends on:** TASK-M0-55, TASK-M0-57, TASK-M0-83
- **Reviewers:** code
- **Pitfalls:** none
- **Size:** ~150 lines

## Goal
R-859 lets R-711's runner run "the GPU suites (Vulkan now, DX12 from Phase 2), nightly and on pushes to main", as named
measurements and never as required checks; R-711 item 2 lets DX12 run there "as a measurement job" once its opt-in lands
(TASK-M0-57). This task is Phase 2: the GPU suites on DX12 on the runner, beside the Vulkan run, under a name of its own.

## References

## Deliverables
- A DX12 job in `win-gpu.yml`: the GPU suites built with the `dx12` feature and run with `PRIN_GPU_BACKEND=dx12`,
  nightly and on pushes to `main`, keeping every rule the guard test holds for the runner's jobs (the triggers, the
  repository and actor guard, no credential, pinned actions, the self-check first through the PC's hook), on an idle
  runner with nothing alongside it.
- `xtask/tests/ci_self_hosted.rs`: the DX12 job joins `self_hosted_jobs_are_named_measurements`' list by name, and
  `dx12_in_no_required_or_hosted_job` admits it as the runner's named measurement and nothing else.
- `win-gpu.yml`'s header comment names the DX12 run, citing R-862 and R-859.

## Acceptance tests
- `cargo test -p xtask --test ci_self_hosted` — every check passes with the DX12 job in the list.
- `cargo test -p xtask --features controls --test ci_self_hosted` — the negative controls: the DX12 job moved to a
  hosted workflow fails, and the DX12 job without the feature fails.
- After the merge: one nightly DX12 run on `main`, linked in a comment on the PR, reporting under its own name and in
  no required check.

## Notes
- Never a required check: no job here enters `ci-gate`'s `needs`, branch protection or any gate's reading (R-711
  item 1, R-859). A red DX12 run is not main red; a Windows-only failure is handled as R-719 says.
- Starts after the anchor move, as TASK-M0-55 does.
- *19 Nov 2026 (R-1034, applied by TASK-M0-76; logged in `plan/DECISIONS-LOG.md`):* qa's independent tests are asked only of physics-critical tasks, those naming physics among their reviewers, and this task's list names no physics, so qa no longer reviews it. *Was (Reviewers):* "code, qa".
