# TASK-M8-91 — Keyboard scopes and keys on the real engine

- **Milestone:** M8
- **Depends on:** TASK-M8-13, TASK-M8-90, TASK-M8-11, TASK-M8-03, TASK-M6-21, TASK-M6-22
- **Reviewers:** code, gui
- **Pitfalls:** none
- **Size:** ~120 lines

## Goal
TASK-M8-13 built the keyboard's scopes and keys on the mock engine. This task wires that work to the real engine, after TASK-M6-21 (the precision events) and TASK-M6-22 (the quality tier), whose stand-ins on the mock it replaces: the screen reads the real engine's snapshot and sends its edits to the real state store, every acceptance line of TASK-M8-13 passes on the real engine, and the contract conformance suite passes on both engines, covering every contract field TASK-M8-13 added. It takes the dependencies TASK-M8-13 gave up.

## References
- `docs/contracts/principia_gui_state_contract.md` § "1. The one-way dependency rule"
- `docs/contracts/principia_gui_state_contract.md` § "2. The editable state is the entire coupling surface"
- `docs/gui/design/GUI_DESIGN_NOTES.md` § "07 Keyboard — design note, not a screen"
- `docs/gui/principia_render_gui_spec.md` § "G3. Keyboard — a design note, not a screen (`07_keyboard.png`)"
- `docs/gui/principia_render_gui_spec.md` § "G14. Settled by the notes (record)"

## Deliverables
- The keyboard's scopes and keys wired to the real engine: it reads the real engine's snapshot and sends its `SetField`s and requests to `StateStore` (`crates/engine/src/contract/store.rs`), in place of the mock, when the app runs without `--features mock`.
- Each contract field TASK-M8-13 added, implemented by the real engine as far as the conformance suite reaches, with a conformance case in `crates/engine/src/contract/conformance.rs` for any field no case covers, run on both engines.
- Ctrl+Z wired to the contract's undo, the shared `SetField` history (TASK-M8-03), and the in-scope keys to the real engine's `SetField` / `ViewUI` changes (moved from TASK-M8-13).

## Acceptance tests
- `cargo test -p gui scope_tab_order` — Tab / Shift+Tab cycles the eight scopes in order, the footer last; Enter on Manifold view enters Chart. Closed by TASK-M6-25 on the mock engine; this task re-runs it on the real engine.
- `cargo xtask screenshot 07_keyboard` — screenshots before and after moving focus differ only in the ring and the breadcrumb, and before and after Enter on a value only in the ring's colour (and the breadcrumb's) (07_keyboard.png, read with the navigation mode as the orange ring and the interaction mode as the blue ring, Enter going in and Esc coming out). Closed by TASK-M6-25 on the mock engine; this task re-runs it on the real engine.
- TASK-M8-13's acceptance lines re-run on the real engine (`cargo run -p gui`, and `cargo xtask screenshot` through the headless capture on the real engine), each with its output in the PR, and `cargo test -p engine conformance` and `cargo test -p gui conformance` — the conformance suite passes on both engines, every contract field TASK-M8-13 added among its cases; control: a contract field the screen reads that no case covers fails the review.

## Notes
- A wiring task, small by design. It is not a track task: it runs on the real engine and waits for the gates as any engine-side task does.
