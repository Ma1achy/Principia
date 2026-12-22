# TASK-M4-47 — GPU against CPU structurally: the three-arm agreement test

- **Milestone:** M4
- **Depends on:** TASK-M4-43, TASK-M4-44
- **Reviewers:** code, qa, physics
- **Pitfalls:** §1, §10
- **Size:** ~700 lines

## Goal
GPU and CPU agree on the picture, not on the bits. One grid is marched three ways, GPU f32, CPU f32 and CPU f64; the CPU
pair is the chaos floor the GPU is judged against. This test replaces every bitwise CPU/GPU word check.

## References
- `docs/design/principia_one_march.md` § "Guards", § "Speed first on the GPU, error measured"
- `docs/contracts/principia_parity_contract.md` § "Three kinds of agreement"

## Deliverables
- The grid: the zero view at 256², `T = 10` and `T = 50`, under the default pair and none × KDK.
- The three-arm test: on the regular mask (label and detail equal between the CPU f32 and f64 arms) label, detail,
  the `t_end` window and `total_substeps` within 1% agree; pixels whose interval hit the step cap excluded from the
  mask and counted; the class histogram within k× the CPU f32/f64 gap; boundary placement within d pixels; k and d
  written before the first run. The flip rate inside the chaotic mask reported.
- Its controls, each red, each control's expected margin written before the run: a force summed over one pair; inertia without the third body;
  the landing off, its clamp and its retakes; a sign swapped in the start. A 1-ulp IC perturbation stays green.
- The bitwise CPU/GPU word checks it replaces removed; Tier N (one decode, one step) stays blocking.

## Acceptance tests
- The three-arm test on lavapipe and Metal, with every control arm red.
