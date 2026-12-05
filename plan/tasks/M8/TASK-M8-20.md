# TASK-M8-20 — Stain canvas: selection, wiring gestures, the node palette, node visuals

- **Milestone:** M8
- **Depends on:** TASK-M8-19, TASK-M6-29
- **Reviewers:** code, gui
- **Pitfalls:** none
- **Size:** ~500 lines

> **The node SDK** (`docs/design/principia_node_sdk.md`) changes this task: gaps 6 and 18: a node's accepted subtypes, and the palette listing ours and yours.

## Goal
The canvas supports §7's gestures: click-select opening the inspector, click-empty deselect, marquee multi-select, node drag with wires following and multi-selected nodes moving together, space- / middle-drag pan and scroll zoom. While a wire is dragged, compatible in-ports highlight and incompatible ones dim; release on empty canvas opens a node-create menu filtered to what accepts the dragged type. A wire is removed by dragging it off near its head or selecting it and pressing Delete. Right-click opens the categorised node palette (sources by ctx group; colour / brightness / post), whose contents are defined in §7; the library is not a source of single nodes. Field subtype never gates a wire: a categorical field dropped on a gradient colour node is accepted and the inspector morphs to the palette editor, flagging unmappable params. Each node box carries §8's title bar, state glyph, typed colour-coded ports, the { } badge and the selection outline.

## References
- `docs/gui/principia_render_gui_spec.md` § "6. Port typing & wire rules"
- `docs/gui/principia_render_gui_spec.md` § "7. Canvas interactions"
- `docs/gui/principia_render_gui_spec.md` § "15. Settled decisions (record)"
- `docs/gui/principia_render_gui_spec.md` § "8. Node visuals — glyph-forward"
- `docs/gui/principia_render_gui_spec.md` § "16. Open / next"

## Deliverables
- `crates/gui/src/stain/canvas/{select,drag,wire,palette}.rs`, extending the track's canvas and its gestures (TASK-M6-29), and `crates/gui/src/stain/node_box.rs`.
- Tests: `canvas_gestures`, `wire_drag_filter`, `wire_remove`, `node_palette`, `subtype_morph`; screenshot case `02_stain/nodes`.

## Acceptance tests
- `cargo test -p gui subtype_morph` — rewire a gradient colour node from scalar to categorical: the editor is the palette editor and unmappable params are flagged.
- `cargo test -p gui wire_drag_filter` — drag from a vec3 out-port to empty canvas: the menu lists only post nodes and OUT-compatible inputs; f32 in-ports are dimmed.
- `cargo test -p gui wire_remove` — both gestures remove the wire and the in-port reverts to None.
- `cargo test -p gui node_palette` — the palette's source group lists ctx fields by group; the library only loads whole graphs.
- `cargo xtask screenshot 02_stain` (one hand-edited and one selected node) — screenshot against 02_stain.png with one hand-edited and one selected node.
- `cargo run -p gui --features mock`, `cargo test -p engine conformance` and `cargo test -p gui conformance` — the app launches on the mock and the conformance suite passes on both engines, every contract field this task adds among its cases (closed by TASK-M6-24, re-run here).

## Notes
- The { } badge's hand-edited state comes from TASK-M8-21; this task's screenshot case sets it through the graph model directly.
- The palette contents are TASK-M7-22's; this task implements the palette §7 now defines.
- TASK-M6-29 builds the canvas gestures on the mock engine; this task depends on it and builds the gestures on the mock; re-running the gesture acceptance on the real stain graph is TASK-M8-93's.
- This task is built on the mock engine, on spare agent slots, never holding up the physics chain, and merges once its reviews pass and CI is green without waiting for the gates of M3 to M6. A control that needs a contract field adds it as the corpus names it, with the conformance suite re-run on both engines. TASK-M8-93 wires it to the real engine, re-running every acceptance line here on the real engine with the conformance suite on both. The PR description has a "What to try" section: the clicks and keys that show what changed, on `cargo run -p gui --features mock`.
- This task builds on the contract's stain graph (`engine::stain`), its kinds, ports and wire rules, on the mock.
