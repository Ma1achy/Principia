# TASK-M7-52 — The one projection: each target chart's projection, the leaving rule on main's clamped encode and a curve axis's nearest point, one Rust source for Chart position and the trace ⚑

- **Milestone:** M7
- **Depends on:** TASK-M2-25, TASK-M2-26, TASK-M2-99
- **Reviewers:** code, qa, physics
- **Pitfalls:** none
- **Size:** ~500 lines, the tests included

## Goal
One Rust source for SM1's `P_T`, "the target chart's projection, the one the trace uses": each target chart's projection of an encoded state, the leaving rule defined on main's clamped encode (a shown coordinate clamped by its link), and a curve axis's nearest point. Its four consumers call it: Chart position (TASK-M7-47, generated to WGSL), the hover trace's `z(t)` (TASK-M8-10), the line system's trace (TASK-M8-49) and the follow-up's leaving and curve projection (TASK-M8-58). It proposes the one calibration value it needs, the native–WGSL agreement tolerance. It reads no chart from a colour occupant. **SM2 is a hard constraint:** no change to `SimState`, the payload, the `ICDescriptor` or any layout; a need for a stored field is queued in `REVIEW_QUEUE.md`, never added.

## References
- `docs/design/principia_state_map.md` § "SM1. Definition"
- `docs/design/principia_state_map.md` § "SM5. The four results of a projection"
- `docs/design/principia_lines.md` § "8. Traces"
- `docs/contracts/principia_inverse_encode_contract.md` § "Part 3 — Block inverses (closed forms, with their forward mates)"
- `docs/design/principia_dd_encode.md` § "2. Consolidated contract"

## Deliverables
- The projection module in `crates/kernel` beside the encode (the only crate rust-gpu compiles), its leaving rule and curve nearest point; its WGSL snippet emitted to `crates/render/wgsl/` by `cargo xtask build-kernel`, as TASK-M2-25's decode and encode are; the host trace calls the kernel function.
- The leave definition, written into `docs/design/principia_state_map.md` SM5 with the porting rule's "Removed lines" note.
- Test `one_projection_agreement`.
- The proposal of the projection agreement tolerance: the native-against-WGSL agreement measured over the seeded states, the value written in the PR for the human to confirm at the M7 gate, stated in the clamped coordinate's units so that it also bounds the status margin band (or the band's measured width named beside it), and recorded as a fixed constant in the code; until then `one_projection_agreement` and the shared-projection-callers fragment arm use the measured value, as TASK-M2-25 uses its decode agreement factor.

## Acceptance tests
- `cargo test -p render one_projection_agreement` — over seeded states per target, the native build's projected point and status and the generated WGSL's, run on the GPU path, agree within the calibrated agreement tolerance, the statuses equal for every seeded state whose native distance to each active link margin, in the clamped coordinate, exceeds the agreement tolerance; within that band either status is accepted, the point still held to the tolerance, and the test reports how many states fell in it (under fast-math a threshold within an ulp of the value can flip); the seeds deliberately include states just inside and just outside the band; `cargo xtask build-kernel` fails if the emitted snippet is edited by hand; controls: a perturbed native build (one constant changed) against the generated WGSL, and a hand-edited snippet, each fail. Each consumer's call is checked in its own task.

## Notes
- **⚑ Physics review is required** (SM1, SM5): this task does not merge on the code reviewer's word alone.
- **Each link's margin:** the links clamp at different margins (`tanh_q` and `softsign_q` at `q_max(1 − ε_q)`); each link's margin is in SM5, written by TASK-M2-99.
- **Its consumers:** TASK-M7-47 (Chart position), TASK-M8-10 (the hover trace's `z(t)`), TASK-M8-49 (the line system's trace projection and breaks) and TASK-M8-58 (the follow-up's leaving and curve projection), each depending on this task.
- **The agreement entry:** this task proposes that one value and uses its measured value until the M7 gate. It does not close the calibration register (TASK-M7-48 does), so it does not wait on the tiling defaults and the other constants.
- **The margin band:** under fast-math a state within the tolerance of a link margin can change status on the GPU, as measured on Metal; `one_projection_agreement` holds the statuses equal outside that band, accepts either inside it (the point still held to the tolerance), reports the band's count, and seeds states just inside and just outside it. The host consumers stay bitwise, statuses included.
- **The measured tolerance is a fixed constant:** it is recorded in the code, never re-measured on a test run, so the test never checks a build against its own measurement.
- The shape-sphere target is from the signed n̂; main's `α_min = 0`.
- The targets are the app's own charts, through `encode_into` and `curve::nearest`; SM1's two dilation rows are the prototype's record.
- The one projection reads a state at `t > 0` signed and unfolded on every target, so Chart position and the trace are continuous through syzygies; a mirror-identified reading only as a declared optional view, labelled, off by default. How a lower-half state reads on a latent target's coordinates is a definition this task writes under physics review before building it.
- This task is the fragment's generated half of TASK-M2-99 (the one placement function): the WGSL generation and the native-against-WGSL test. Its CPU half is TASK-M2-99, which it depends on; there is never a second implementation. The deliverables above that build the CPU source read as TASK-M2-99's.
- The leave definition in SM5, each link's margin and the lower-half reading are TASK-M2-99's; this task keeps the generated WGSL and the native-against-WGSL test.
- The check that the mirror-identified view is labelled is with the tasks that draw it: TASK-M8-58 (the trace) and TASK-M7-47 (Chart position). This task generates the option's WGSL and draws no label.
