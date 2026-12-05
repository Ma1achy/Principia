# TASK-M8-83 — The Precision ring's state-in entry, `computeICState(state, simKey)`, beside `computeIC`, and the frame the constructor integrates

- **Milestone:** M8
- **Depends on:** TASK-M3-19, TASK-M2-43
- **Reviewers:** code, qa, physics
- **Pitfalls:** none
- **Size:** ~200 lines, the tests included

## Goal
The Precision ring gains `computeICState(state, simKey) → SimState`, the integration `computeIC` runs after its decode, from a full state given, on the CPU in f64 under RK45, so a built, off-slice IC can be integrated bitwise; the constructor integrates `C(as_built)` with `C`'s mirror step not taken, never the mirror twin. A picked IC still enters through `computeIC`.

## References
- `docs/design/principia_ic_save.md` § "3.4 Integration"
- `docs/contracts/principia_parity_contract.md` § "1. The principle"
- `docs/gui/principia_render_gui_spec.md` § "G8. Inspector — one IC, its trajectory, one timeline (`05_inspectors.png`)"

## Deliverables
- `crates/engine/src/` (beside `computeIC`): `computeICState`, sharing `computeIC`'s integration after the decode; the constructor's canonicalisation with step 3 not taken.
- Test `compute_ic_state`.

## Acceptance tests
- `cargo test -p engine compute_ic_state` — the test first asserts that its built fixture's state is changed by decode(encode(state)), so the re-decode control can fail; for a picked IC, computeICState on computeIC's decoded state gives a SimState bitwise equal to computeIC's; for a built IC in the lower hemisphere the integrated initial state is bitwise the shared C's step-3-not-taken result on as_built: the centre of mass at the origin and at rest, I = 1, ρ̃ on +x, its λ̃_y sign and its L_z sign kept; the entry runs RK45 in f64 (controls: an entry that folds the mirror, giving the twin's trajectory, one that re-decodes z, which is not bitwise, one that skips the rescale, and one that skips the boost, each fail); review (physics).

## Notes
- The constructor integrates `C(as_built)` with steps 1a, 0, 1b and 2 taken and the mirror step not taken, the hemisphere kept, never the twin.
- TASK-M8-16 depends on this task: its Inspector reaches the engine through `computeIC` and `computeICState`.
- This task depends on TASK-M2-43, whose `canon.rs` gives the shared `C` its step-3-not-taken entry.
