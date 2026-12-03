# TASK-M8-95 — The Run window on the real engine, and the stepper pairs' warnings

- **Milestone:** M8
- **Depends on:** TASK-M8-24, TASK-M8-88, TASK-M3-39, TASK-M6-21, TASK-M6-22
- **Reviewers:** code, qa, physics, gui
- **Pitfalls:** none
- **Size:** ~200 lines

## Goal
TASK-M8-24 built the Run window on the mock engine. This task wires that work to the real engine, after TASK-M6-21 (the precision events) and TASK-M6-22 (the quality tier), whose stand-ins on the mock it replaces: the screen reads the real engine's snapshot and sends its edits to the real state store, every acceptance line of TASK-M8-24 passes on the real engine, and the contract conformance suite passes on both engines, covering every contract field TASK-M8-24 added. It takes the dependencies TASK-M8-24 gave up.

## References
- `docs/contracts/principia_gui_state_contract.md` § "1. The one-way dependency rule"
- `docs/contracts/principia_gui_state_contract.md` § "2. The editable state is the entire coupling surface"
- `docs/gui/design/GUI_DESIGN_NOTES.md` § "04 Windows"
- `docs/gui/principia_render_gui_spec.md` § "G2. Explore — the everyday view (`01_main.png`)"
- `docs/gui/design/GUI_DESIGN_NOTES.md` § "01 Explore — the everyday view"
- `docs/gui/principia_render_gui_spec.md` § "G14. Settled by the notes (record)"
- `docs/gui/principia_render_gui_spec.md` § "Run — from the top bar"
- `docs/gui/principia_render_gui_spec.md` § "G13. Where the artboards are overridden"
- `docs/contracts/principia_gui_state_contract.md` § "6. Quality settings — preset selector over one struct (see `principia_quality_device_note.md`)"
- `docs/design/principia_quality_device_note.md` § "The auto → custom "show your work" flow"
- `docs/contracts/principia_integrator_contract.md` § "Every stepper × regularisation pair runs; the pairs measured not to work carry a warning"
- `docs/gui/principia_render_gui_spec.md` § "G1. Rules that hold everywhere"

## Deliverables
- The Run window wired to the real engine: it reads the real engine's snapshot and sends its `SetField`s and requests to `StateStore` (`crates/engine/src/contract/store.rs`), in place of the mock, when the app runs without `--features mock`.
- Each contract field TASK-M8-24 added, implemented by the real engine as far as the conformance suite reaches, with a conformance case in `crates/engine/src/contract/conformance.rs` for any field no case covers, run on both engines.
- The stepper pair's warning beside the selectors and in the status line (the "Problems panel" is the status line and the Run window), from TASK-M3-39's measured pair table.

## Acceptance tests
- `cargo test -p gui occupant_pair_warning` — selecting Heggie × KDK shows the integrator contract's Part 2b warning text beside the selectors and the run proceeds; selecting Heggie × RK4 shows none; every pair of the production steppers is reachable, and the Euler pairs only in the debug selection; controls: a selector that disables a measured-bad pair fails, a warning shown for a not-measured pair fails, and a production selector offering an Euler pair fails.
- `cargo test -p gui status_pair_warning` — with Heggie × KDK bound the status line shows the pair's warning, and with Heggie × RK4 it shows none; controls: a binding change that leaves the old warning shown fails, and the warning added to the stain editor's Problems pane fails.
- TASK-M8-24's acceptance lines re-run on the real engine (`cargo run -p gui`, and `cargo xtask screenshot` through the headless capture on the real engine), each with its output in the PR, and `cargo test -p engine conformance` and `cargo test -p gui conformance` — the conformance suite passes on both engines, every contract field TASK-M8-24 added among its cases; control: a contract field the screen reads that no case covers fails the review.

## Notes
- A wiring task, small by design. It is not a track task: it runs on the real engine and waits for the gates as any engine-side task does.
