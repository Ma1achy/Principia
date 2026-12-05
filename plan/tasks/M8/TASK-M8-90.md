# TASK-M8-90 — Lock, compass and time controls on the real engine, and the scrub that re-integrates

- **Milestone:** M8
- **Depends on:** TASK-M8-07, TASK-M8-89, TASK-M6-21, TASK-M6-22, TASK-M2-64
- **Reviewers:** code, qa, physics, gui
- **Pitfalls:** none
- **Size:** ~200 lines

## Goal
TASK-M8-07 built the lock, compass and time controls on the mock engine. This task wires that work to the real engine, after TASK-M6-21 (the precision events) and TASK-M6-22 (the quality tier), whose stand-ins on the mock it replaces: the screen reads the real engine's snapshot and sends its edits to the real state store, every acceptance line of TASK-M8-07 passes on the real engine, and the contract conformance suite passes on both engines, covering every contract field TASK-M8-07 added. It takes the dependencies TASK-M8-07 gave up.

## References
- `docs/contracts/principia_gui_state_contract.md` § "1. The one-way dependency rule"
- `docs/contracts/principia_gui_state_contract.md` § "2. The editable state is the entire coupling surface"
- `docs/gui/design/GUI_DESIGN_NOTES.md` § "08 Lock — the reticle and the pin"
- `docs/gui/principia_render_gui_spec.md` § "G2. Explore — the everyday view (`01_main.png`)"
- `docs/gui/design/GUI_DESIGN_NOTES.md` § "01 Explore — the everyday view"
- `docs/gui/principia_render_gui_spec.md` § "G14. Settled by the notes (record)"
- `docs/gui/principia_render_gui_spec.md` § "G4. Lock — the reticle and the pin (`08_lock.png`)"
- `docs/contracts/principia_export_animation_contract.md` § "Part 1 — Playback is the temporal mechanism"

## Deliverables
- The lock, compass and time controls wired to the real engine: it reads the real engine's snapshot and sends its `SetField`s and requests to `StateStore` (`crates/engine/src/contract/store.rs`), in place of the mock, when the app runs without `--features mock`.
- Each contract field TASK-M8-07 added, implemented by the real engine as far as the conformance suite reaches, with a conformance case in `crates/engine/src/contract/conformance.rs` for any field no case covers, run on both engines.
- The scrub on the real engine: the playhead `SetField` re-integrating from 0 with the progress indicator TASK-M8-07 shows on the mock.
- The scrubber's progress percentage defined in render_gui_spec §G2 from engine state the snapshot carries, and `scrub_progress_real`.

## Acceptance tests
- `cargo xtask screenshot 01_main` (slice and tilt cases) and `cargo xtask screenshot 08_lock` — screenshots against 01_main.png after touching a slice slider, after touching a tilt and after clicking each of the Tilt and Slice buttons, and against 08_lock.png when locked, the buttons and the fixed view read as the compass having no orbit and two modes, Tilt and Slice, set by its buttons and by the slider touched. Closed by TASK-M6-26 on the mock engine; this task re-runs it on the real engine.
- `cargo test -p gui scrub_reintegrates` — scrub from t=40 to t=10: the playhead SetField triggers re-integration from 0 with a progress indicator; no frame store is read.
- Definition: the scrubber's progress percentage written into render_gui_spec §G2 and approved by the physics reviewer.
- `cargo test -p gui scrub_progress_real` — on the real engine, a scrub from t=40 to t=10 with the progress percentage sampled from the snapshot every frame: it never falls during the re-integration, and it reads 100% on the first frame the in-view figure has reached the playhead and on no frame before; controls: a recorded sequence with one fall, and one reading 100% a frame before the figure reaches the playhead, each fail.
- TASK-M8-07's acceptance lines re-run on the real engine (`cargo run -p gui`, and `cargo xtask screenshot` through the headless capture on the real engine), each with its output in the PR, and `cargo test -p engine conformance` and `cargo test -p gui conformance` — the conformance suite passes on both engines, every contract field TASK-M8-07 added among its cases; control: a contract field the screen reads that no case covers fails the review.

## Notes
- A wiring task, small by design. It is not a track task: it runs on the real engine and waits for the gates as any engine-side task does.
- The scrubber's "refining · N%" needs a progress fraction in the snapshot; what it is a fraction of is not stated.
- The definition of the scrub's progress percentage lives here, since it is the real engine's re-integration; `scrub_progress_real` checks it on the real engine.
