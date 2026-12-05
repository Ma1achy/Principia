# TASK-M8-65 — Listen in Explore, 2: the Listen… window

- **Milestone:** M8
- **Depends on:** TASK-M8-64, TASK-M8-12, TASK-M8-59, TASK-M8-60
- **Reviewers:** code, gui
- **Pitfalls:** none
- **Size:** ~500 lines, the tests included

## Goal
The `Listen…` window, split from TASK-M8-62: every sound setting of `principia_listen.md` in two columns with the readout row, the instrument menu grouped by family, the defaults (the code's, sound off at launch and Sine (pure), but reverb, Doppler and width on), nothing on the sim key.

## References
- `docs/gui/principia_render_gui_spec.md` § "Listen… — every sound setting"
- `docs/gui/principia_render_gui_spec.md` § "G5. Windows (`04_windows.png`)"
- `docs/gui/principia_render_gui_spec.md` § "G3. Keyboard — a design note, not a screen (`07_keyboard.png`)"
- `docs/design/principia_listen.md` § "8. Instruments"

## Deliverables
- The `Listen…` window (`crates/gui/`), moving and resizing as every window does.
- The instrument menu's family assignment, written here (the 39 instruments, the counts met, reviewed by gui), into `docs/design/principia_listen.md` §8 with the porting rule's "Removed lines" note.
- Test `listen_window`; screenshot `listen_window`.

## Acceptance tests
- cargo xtask screenshot listen_window (instrument menu open): every control of §G5's Listen… table with its default (§G5's table: the code's, but reverb, Doppler and width on), the two columns, the readout row and the grouped menu, each family holding its count; cargo test -p gui listen_window: each control sets its Listen field and none touches the sim key, Horizon included; only Horizon starts an integration, of the shown trajectory through computeIC; Tab and Enter reach the controls column by column (Sound, Loudness, Listen; then Pitch & analysis, Events, Effects), group by group in §G5's order, in navigation mode, each changed only in interaction mode (§G3); controls: a sound setting of principia_listen.md missing, a Listen edit that changes the sim key or the quad requests, a non-Horizon Listen edit that calls computeIC (the call counter, as the pick test reads it), and a control out of that order or changed in navigation mode, each fail.

## Notes
- The defaults are Sine (pure) and sound off at launch, with reverb, Doppler and stereo width on at ×1.40, ×1.50 and ×1.50 and bit-crush off (overriding the code's unchecked three); this task writes the families.
- The gui reviewer checks the family assignment against the counts (pure 5, keys 3, struck 10, bowed and blown 7, voices 4, synths 8, textures 2).
- Listen never touches the sim key, Horizon included; a non-Horizon Listen edit that calls computeIC fails.
- This task was split from TASK-M8-62, which keeps `Trace…`.
