# TASK-M7-51 — The stain editor's Chart position: the node, the point⟨q⟩ subtype, the base-and-layers inspector, switching and restoring, Problems, the presets and saved stains unchanged (R-542 SM15)

- **Milestone:** M7
- **Depends on:** TASK-M7-48, TASK-M7-49, TASK-M7-50, TASK-M7-17, TASK-M7-22, TASK-M7-23, TASK-M7-24
- **Reviewers:** code, gui
- **Pitfalls:** none
- **Size:** ~800 lines, the tests included

> **The node SDK** (`docs/design/principia_node_sdk.md`) changes this task: gap 24: the base and layers are a list control.

## Goal
Chart position in the stain editor, as SM15 and the art boards place it: one source node beside the unchanged Shape n̂, the `point⟨q⟩` subtype, the base-and-layers inspector, switching the source or chart and back restoring every setting, the Problems warnings and counts, the seven presets, and every saved stain rendering as before.

## References
- `docs/design/principia_state_map.md` § "SM15. In the stain graph editor"
- `docs/design/principia_state_map.md` § "SM11. Colouring Chart position: a base, then layers"
- `docs/gui/principia_render_gui_spec.md` § "3. The node graph — model"
- `docs/gui/principia_render_gui_spec.md` § "3.1 Node kinds"
- `docs/gui/principia_render_gui_spec.md` § "6. Port typing & wire rules"
- `docs/gui/principia_render_gui_spec.md` § "9. Node inspector — morphing editors"
- `docs/gui/principia_render_gui_spec.md` § "11. Presets = whole graphs"
- `docs/design/principia_state_map.md` § "SM7. Colour frame and deep zoom"
- `docs/design/principia_state_map.md` § "SM8. Image mode"
- `docs/design/principia_state_map.md` § "SM10. Time, ensemble and fade"
- `docs/gui/principia_render_gui_spec.md` § "G13. Where the artboards are overridden"

## Deliverables
- The inspector's colour frame, Picture choice and upload, and fade controls (`crates/gui/`; REQ-GUI-340); test `state_map_picture_controls`, screenshot `state_map_picture`. With R-543: the Torus's Repeats, the Picture's Past its square and Dim past the square, and the node's label naming the wrap mode.
- The node, the inspector, the switch-restore, the Problems rows and the presets (`crates/gui/`), and the Replace-L combiner's keep in gamut checkbox, which Displacement and Mixing set on.
- Boards 1 and 4 of `docs/gui/reference/state_map/boards/` redrawn to match: one colour node with the base and layer stack in its inspector.
- Screenshots `state_map_editor`, `state_map_problems`, `state_map_presets`; tests `chart_position_switch`, `state_map_problems`, `state_map_presets`, `saved_stains_unchanged`.

## Acceptance tests
- `cargo xtask screenshot state_map_picture` (board 3's Picture inspector) and `cargo test -p gui state_map_picture_controls` — REQ-GUI-340's verify.
- `cargo xtask screenshot state_map_editor` (boards 1, 3 and 4 of docs/gui/reference/state_map/boards/) and `cargo test -p gui chart_position_switch` — REQ-GUI-335's verify.
- `cargo xtask screenshot state_map_problems` (board 1's Problems rows on the prototype's settings) and `cargo test -p gui state_map_problems` — REQ-GUI-336's verify.
- `cargo xtask screenshot state_map_presets` (board 5) and `cargo test -p gui state_map_presets` — REQ-GUI-337's verify.
- `cargo test -p gui saved_stains_unchanged` — REQ-GUI-338's verify.

## Notes
- **REQ-GUI-340 (gui re-review G6 of PR #270; applied per R-369):** the colour frame, Picture choice and upload, and fade controls go in this task's inspector, moved from TASK-M7-49. The upload is labelled "Your image…", distinct from File › Import picture.
- The gui reviewer reviews against `docs/gui/reference/state_map/boards/` (boards 1 to 5; the human's message: "the GUI ones go with `boards/`").
- **R-543:** REQ-GUI-340 gains the Repeats setting (shown only under the Torus), Past its square and Dim past the square (Mirror and on by default) and the node's label naming the wrap mode (RQ-506 (a), ruled by R-611: the text wins where the code is silent); REQ-GUI-337's Flow preset is the prototype's version 9 `smPreset`, the tileable checkerboard under Repeat with dimming off (R-543 §2.4), its name Flow as SM15 has it, its button label RQ-499's. REQ-GUI-336's L-spending bases gain the Torus, on the plane and the cylinder, with its arm: no warning under the Torus with a brightness node fails (R-543 §2.1). REQ-GUI-340's verify asserts the Repeats values 1, 2, 3, 4, 6 and 8 in order, with arms for a default other than 2, a value missing or extra, and a label without the wrap mode.
- **Ruled:** RQ-497 (a): Site blend ↔ Site blend the only swap, §6's morphing kept between subtypes, "Palette base" and "Picture flow" where both graphs show (S3); RQ-499, the file's preset names (Where, Basins, Flow; "Where now" the node's retired name); RQ-496 (a), Displacement and Mixing set keep in gamut on; RQ-502 (a), one colour node for the base and its layers; RQ-505 (a), "none" an ordinary setting. *Was:* "**Applied meanwhile:** RQ-497 (a): Site blend ↔ Site blend the only swap, §6's morphing kept between subtypes, the file's "Palette" unqualified until ruled; RQ-499 (a), the code's preset names (Where now, Basin tiles, Picture flow); RQ-502 (a), one colour node for the base and its layers; RQ-505 (a), "none" an ordinary setting."
- **The boards** are read per render GUI spec §G13's R-542 bullet: their new elements only, the shell following `02_stain.png`; board 1's Problems-row buttons and board 4's "Set both to this chart" are board-only, not built.
- **The Problems counts** come from the engine through the snapshot, by the legend's path, never computed in the GUI (gui_state_contract §1).
- *19 Nov 2026 (R-1034, applied by TASK-M0-76; logged in `plan/DECISIONS-LOG.md`):* qa's independent tests are asked only of physics-critical tasks, those naming physics among their reviewers, and this task's list names no physics, so qa no longer reviews it. *Was (Reviewers):* "code, qa, gui".
