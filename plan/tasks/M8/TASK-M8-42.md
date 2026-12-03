# TASK-M8-42 — Screen sweep: every artboard screen present, every schema field exposed

- **Milestone:** M8
- **Depends on:** TASK-M8-87, TASK-M8-89, TASK-M8-90, TASK-M8-08, TASK-M8-10, TASK-M8-11, TASK-M8-91, TASK-M8-14, TASK-M8-15, TASK-M8-16, TASK-M8-17, TASK-M8-18, TASK-M8-92, TASK-M8-93, TASK-M8-21, TASK-M8-22, TASK-M8-94, TASK-M8-95, TASK-M8-25, TASK-M8-27, TASK-M8-28, TASK-M8-32, TASK-M8-33, TASK-M8-34, TASK-M8-35, TASK-M8-36, TASK-M8-43
- **Reviewers:** code, gui
- **Pitfalls:** none
- **Size:** ~250 lines

## Goal
The dev GUI provides every screen in the spec's artboard table, with Explore and Stain the only two modes and everything else a window or a tool, each compared for layout against its artboard (values illustrative). A field-coverage test lists every SimConfig and RenderState field and the control that edits it, and the GUI adds no state of its own to them.

## References
- `docs/gui/design/GUI_DESIGN_NOTES.md` § "Dev GUI (egui) — design notes for the artboards"
- `docs/gui/principia_render_gui_spec.md` § "Principia — Dev GUI (egui / F3)"
- `docs/gui/principia_render_gui_spec.md` § "G14. Settled by the notes (record)"
- `docs/contracts/principia_gui_state_contract.md` § "2. The editable state is the entire coupling surface"

## Deliverables
- `xtask` screenshot suite `all` running every case of `01_main` … `12_console` added by the earlier tasks.
- `crates/gui/tests/field_coverage.rs` — schema paths from TASK-M8-01 ↔ controls registered by the window tasks.

## Acceptance tests
- `cargo xtask screenshot all` (01_main.png … 12_console.png) and `cargo test -p gui mode_switch_two_modes` — one screenshot per screen compared for layout with 01_main.png … 12_console.png (values are illustrative); the mode switch offers exactly Explore / Stain.
- Review checklist (gui reviewer), with `cargo test -p gui field_coverage` — a field-coverage test lists every schema field and the control that edits it.

## Notes
- none
