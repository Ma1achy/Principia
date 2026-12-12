# TASK-M4-50 — The precision ladder over Real

- **Milestone:** M4
- **Depends on:** TASK-M4-48
- **Reviewers:** code, qa, physics, perf
- **Pitfalls:** §3, §10
- **Size:** ~1200 lines

## Goal
A placeholder, to be split into three tasks (the GPU emulated double, CPU arbitrary precision, the cluster rung)
before it is built. The arbitrary-precision library is a licence question for the owner.

The kernel's `Real` spans a ladder: GPU f32 (fast), GPU emulated double, CPU f64, and CPU arbitrary precision for long
horizons and cluster runs through `prin batch`. The GPU atlas's error is measured against the rung above it.

## References
- `docs/design/principia_one_march.md` § "Speed first on the GPU, error measured"
- `docs/design/principia_results.md` § "4. Fit with rulings"

## Deliverables
- `Real` instantiated at an emulated double on the GPU and at arbitrary precision on the CPU; `real.rs`'s two-width
  rule loosened.
- `prin batch` runs a cluster job at a chosen rung.

## Acceptance tests
- Each rung's figure-eight closure and Burrau anchors; the emulated double within its stated error of CPU f64; control:
  the emulated double at f32 fails its bound.
