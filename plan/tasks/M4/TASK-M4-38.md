# TASK-M4-38 — Per-backend accuracy of cos near π/2 against f64

- **Milestone:** M4
- **Depends on:** TASK-M4-27
- **Reviewers:** code, qa, physics
- **Pitfalls:** none
- **Size:** ~150 lines

## Goal
WGSL and Vulkan bound `sin` and `cos` only by an absolute error, where the
decode's `cos α` near `π/2` needs a relative one. The GPU suite checks each backend's `cos` near `π/2` against f64,
relative to its value, so a backend whose `cos α` there is worse than the decode's `ε_phys` allows is caught before
ROUNDTRIP's acceptance.

## Deliverables
- A per-backend check of `cos` near `π/2` against f64, relative to its value, in the GPU suite.
- Negative controls for this task's tests.

## Acceptance tests
- `cargo test -p engine gpu_cos_near_half_pi` — the `cos`-near-`π/2` arm on each backend in the suite, with its control.
- `python3 plan/check_plan.py`.

## Notes
- The alternative of the kernel's own `sin` and `cos` is decided on TASK-M4-27's and TASK-M4-28's cross-backend
  numbers, not here.
- The check: on each backend in the suite, `cos` at f32 arguments approaching `π/2` is within the stated
  relative bound of f64 `cos` at the same arguments, the bound read from `ε_phys`'s budget; the control, a stand-in `cos`
  with only the 2⁻¹¹ absolute bound, fails.
