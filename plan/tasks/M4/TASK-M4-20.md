# TASK-M4-20 — Compute fast-math on against off: the march's speed, and the differences measured and reported

- **Milestone:** M4
- **Depends on:** TASK-M4-19, TASK-M4-08, TASK-M0-44
- **Reviewers:** code, qa, physics, perf
- **Pitfalls:** PIT-3, PIT-10
- **Size:** ~300 lines

## Goal
Compute fast-math is off by default and on only as an opt-in optimisation for speed; with it on, parity is measured,
not exact, and the differences between on and off are measured and reported. This task gives both halves of
that choice their numbers. The benchmark times the march with the setting off and on, on the human's Mac, so
turning it on is an informed choice. The difference report runs the same fixture survey both ways and reports what
changes: branch-word forks per step, the largest continuous-word differences and the outcome-class fractions. Its
control, off against off, reports exactly zero.

## References
- `docs/contracts/principia_parity_contract.md` § "4. Tolerance — and the cross-backend reality"
- `docs/contracts/principia_parity_contract.md` § "Tier B — integer-exact *given the same branch decisions* (integer & packed fields)"
- `docs/contracts/principia_parity_contract.md` § "5. The aggregate-survey agreement test (what certifies "the picture is the same")"
- `docs/design/principia_dd_telemetry_and_tiers.md` § "1.1 The fixed suite — comparability across devices"
- `docs/notes/principia_gpu_determinism_note.md` § "Why branches are special (continuous divergence is fine; branch divergence is not)"

## Deliverables
- `xtask` bench `fast-math`: the march kernel at production dispatch granularity on one fixture survey, with the
  setting off and on, each writing a profiler schema v1 file whose header records the compute mode.
- `cargo xtask gate fast-math-diff`, in the `gpu-metal` job: the same fixture survey marched with the setting off and
  on, and a report, written into the gate report, of the branch-word forks per step (`N_sub`, `state`, terminals), the
  largest difference per continuous word and the outcome-class fractions; the off-against-off control.
- Negative controls for this task's tests.

## Acceptance tests
- `cargo xtask bench fast-math`, run on the human's Mac — frame time and march throughput with the setting off and on, and their ratio, compared through `prin profile diff` and recorded in the PR; the PR waits for that run.
- `cargo xtask gate fast-math-diff` in the `gpu-metal` job — the report lists, on against off, the branch-word forks per step, the largest difference per continuous word and the outcome-class fractions, and is written into the gate report; off against off reports zero forks and zero differences (the control).

## Notes
- The report states differences; it doesn't assert them to be zero, since with fast-math on parity is measured, not
  exact. Only its control asserts: off against off is exactly zero.
- PIT-10: a per-step fork count is not a trajectory result; the outcome-class fractions are the survey-level view
  (parity contract §5).
- TASK-M4-48 renames the bench and gate to `math-mode` and `math-mode-error`, adds the CPU f64 arm and records the
  error in the run header, as the shipped math mode becomes the default.
