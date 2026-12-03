# TASK-M7-51 — The stain editor's Chart position: the node, the point⟨q⟩ subtype, the base-and-layers inspector, switching and restoring, Problems, the presets and saved stains unchanged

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
- The inspector's colour frame, Picture choice and upload, and fade controls (`crates/gui/`); test `state_map_picture_controls`, screenshot `state_map_picture`. Also the Torus's Repeats, the Picture's Past its square and Dim past the square, and the node's label naming the wrap mode.
- The node, the inspector, the switch-restore, the Problems rows and the presets (`crates/gui/`), and the Replace-L combiner's keep in gamut checkbox, which Displacement and Mixing set on.
- Boards 1 and 4 of `docs/gui/reference/state_map/boards/` redrawn to match: one colour node with the base and layer stack in its inspector.
- Screenshots `state_map_editor`, `state_map_problems`, `state_map_presets`; tests `chart_position_switch`, `state_map_problems`, `state_map_presets`, `saved_stains_unchanged`.

## Acceptance tests
- `cargo xtask screenshot state_map_picture` (board 3's Picture inspector) and `cargo test -p gui state_map_picture_controls` — the colour frame's view option, and the fade, are offered on the view's own chart only; the built-ins and an upload set the Picture field (RenderState); each control is reached and changed from the keyboard (§G3); each edit is one SetField and one undo entry; Repeats is offered only under the Torus, its values 1, 2, 3, 4, 6 and 8 in that order (labelled as SM11 transcribes them), with 2 selected by default; Past its square and Dim past the square default to Mirror and on and set the Picture's RenderState fields; the node's label names the wrap mode; controls: Repeats shown under another gradient, a Repeats default other than 2, a Repeats value missing or one extra, a Picture node's label that leaves out the wrap mode, a wrap or dim default other than Mirror and on, a view frame or fade offered on another target, a fade on by default, and an edit making two undo entries, each fail.
- `cargo xtask screenshot state_map_editor` (boards 1, 3 and 4 of docs/gui/reference/state_map/boards/) and `cargo test -p gui chart_position_switch` — switching the source between Shape n̂ and Chart position and back, and the chart from latent to shape sphere and back, restores each base's and layer's settings exactly; every control (the source's params, the base picker, the layer stack's add, reorder and remove) is reachable and changed from the keyboard in §G3's order, changed only in interaction mode; each edit and each switch is one SetField and one undo entry; one colour node holds the base and layers; in a window, panel or menu listing both graphs' nodes, the Palette base reads "Palette base", and "Palette" in the stain editor alone; controls: an unqualified "Palette" beside the Print graph's Palette, a setting lost on a round trip, a layer dropped (not hidden) under Shape n̂, a control reachable only by drag, and an edit making two SetFields or two undo entries, each fail.
- `cargo xtask screenshot state_map_problems` (board 1's Problems rows on the prototype's settings) and `cargo test -p gui state_map_problems` — each L-spending warning raised exactly for its bases (a 1D gradient, the sphere's 3D and the cylinder's 2D gradient, and the Torus on the plane and on the cylinder; Shape n̂'s position map and Bands where they exist), none for the L-fixed bases; the lightness-layers warning raised under Replace-L with a lightness layer and a brightness node, and not under Multiply; the four counts equal the frame's statuses, read from the engine through the snapshot; controls: a warning missing on an L-spending base, no warning under the Torus with a brightness node (on the plane or the cylinder), one raised on an L-fixed base, a lightness-layers warning missing under Replace-L, one raised under Multiply, and counts computed in the GUI, each fail.
- `cargo xtask screenshot state_map_presets` (board 5) and `cargo test -p gui state_map_presets` — each preset's graph equals the prototype's smPreset (source, base, layers, brightness), editable on load, version 9's: Flow (Picture flow) is Picture over the tileable checkerboard, Past its square Repeat, Dim past the square off, no brightness; labelled with the file's names; Displacement and Mixing set keep in gamut on and the others leave it off; the Replace-L combiner's inspector shows the checkbox, reachable from the keyboard, each change one SetField and one undo entry; controls: a preset whose graph differs from smPreset, a preset labelled with the prototype's "Where now", "Basin tiles" or "Picture flow" in the stain editor alone, Mixing with keep in gamut off, Displacement with it off, and another preset (Classic shape colour) with it on, each fail.
- `cargo test -p gui saved_stains_unchanged` — every saved stain of the library and the golden suite loads and renders bitwise the same in a build with the state map; control: removing Shape n̂'s registration changes the render and fails.

## Notes
- The colour frame, Picture choice and upload, and fade controls go in this task's inspector. The upload is labelled "Your image…", distinct from File › Import picture.
- The gui reviewer reviews against `docs/gui/reference/state_map/boards/` (boards 1 to 5).
- **The Torus and wrap mode:** the Repeats setting (shown only under the Torus), Past its square and Dim past the square (Mirror and on by default) and the node's label naming the wrap mode; the text wins where the code is silent. The Flow preset is the prototype's version 9 `smPreset`, the tileable checkerboard under Repeat with dimming off, its name Flow as SM15 has it. The L-spending bases gain the Torus, on the plane and the cylinder, with its arm: no warning under the Torus with a brightness node fails. The Picture controls test asserts the Repeats values 1, 2, 3, 4, 6 and 8 in order, with arms for a default other than 2, a value missing or extra, and a label without the wrap mode.
- Site blend ↔ Site blend is the only swap, §6's morphing kept between subtypes, "Palette base" and "Picture flow" where both graphs show; the file's preset names (Where, Basins, Flow; "Where now" the node's retired name); Displacement and Mixing set keep in gamut on; one colour node for the base and its layers; "none" an ordinary setting.
- **The boards** are read per render GUI spec §G13: their new elements only, the shell following `02_stain.png`; board 1's Problems-row buttons and board 4's "Set both to this chart" are board-only, not built.
- **The Problems counts** come from the engine through the snapshot, by the legend's path, never computed in the GUI (gui_state_contract §1).
