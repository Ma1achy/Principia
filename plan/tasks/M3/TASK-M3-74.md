# TASK-M3-74 — The regularised FTLE shadow's joint march on the one loop

- **Milestone:** M3
- **Depends on:** TASK-M4-42
- **Reviewers:** code, physics, qa
- **Pitfalls:** §1, §4
- **Size:** ~600 lines for Heggie × RK4; each further regulariser its own PR

## Goal
The FTLE shadow marches under a regulariser on the one loop: the regulariser's `advance_interval` takes the joint
step per step, `x` bit-identical to the march without the shadow, and the displacement resynchronised and renormalised
at landings. Heggie × RK4 first: its joint step and displacement exist (`kernel::regularisation::heggie_joint`); its
joint march does not, and today `Advance::advance_joint` refuses to build for every regulariser. Then one regulariser at
a time (logH, Aarseth–Zare), each with its own joint step and displacement map under physics review.

## References
- `docs/design/principia_one_march.md` § "The design" (the co-march hook)
- `docs/design/principia_dd_integrator.md` § "Heggie × RK4's joint step and its displacement"
- `docs/contracts/principia_integrator_contract.md` Part 2a (the displacement form)

## Deliverables
- Heggie's `advance_interval` with the joint step in place of the step when the shadow is on; the per-landing FTLE
  consumer calling `heggie_joint::renormalise`, so at every renormalisation the shadow's elapsed physical time is the
  sample's.
- The FTLE field under Heggie × RK4 on CPU and GPU; the with-shadow throughput target in
  `principia_one_march.md` § "Target" measured with the shadow.
- For each further regulariser: its joint step, its displacement and its return to the Cartesian `δx`, stated in
  `principia_dd_integrator.md` and physics-approved before it is built.

## Acceptance tests
- On the CPU, with the shadow on, the sample's state at every landing is bitwise the march without it; on the GPU it
  agrees structurally (design § "Speed first on the GPU, error measured"), or bitwise under the strict math mode;
  control: a joint step that perturbs `x` by one ulp fails it.
- Heggie × RK4's FTLE on a fixture against the finite-difference estimate of two separate marches, within the tolerance
  stated in the PR before the run; control: dropping the resynchronisation before renormalising fails it.
- An occupant with no joint step still refuses to build the shadow.
