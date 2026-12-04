# TASK-M8-69 — The Print graph editor: the Stain's node editor reused on the slots' graph, typed wire refusal, positions in `ViewUI`, unstable nodes marked, and custom WGSL nodes

- **Milestone:** M8
- **Depends on:** TASK-M8-68, TASK-M8-93, TASK-M8-21
- **Reviewers:** code, gui, perf
- **Pitfalls:** none
- **Size:** ~600 lines, the tests included

> **The node SDK** (`docs/design/principia_node_sdk.md`) changes this task: gap 23: the Print graph's nodes use the same declarations.

## Goal
Edit graph… opens the Stain's node editor component on the Print graph: the same wiring, typed ports, undo and keyboard scopes, on the same graph the slots show; a mismatched wire refused with its reason; node positions, pan, zoom and selection in `ViewUI`, so a move is no undo entry; nodes that are not `temporally_stable` marked; custom nodes (user WGSL) through the Stain's occupant mechanism, tier 3.

## References
- `docs/design/principia_print_graph.md` § "7.2 The graph editor"
- `docs/design/principia_print_graph.md` § "4.2 Port types"
- `docs/design/principia_print_graph.md` § "6.3 Anchoring and stability under motion and playback"
- `docs/design/principia_print_graph.md` § "9. Provenance"
- `docs/contracts/principia_gui_state_contract.md` § "2. The editable state is the entire coupling surface"

## Deliverables
- `crates/gui/src/print_editor/` — the editor's Print graph adapter over the stain editor's canvas.
- Screenshot case `print_graph_editor`; tests `print_editor`, `print_custom_node`.

## Acceptance tests
- `cargo xtask screenshot print_graph_editor` and `cargo test -p gui print_editor` — an edit in the editor shows in the slots and the reverse; an `image` → `direction` drag is refused with the reason; moving a node adds no undo entry and leaves the serialised graph unchanged; a pan of the canvas, a zoom of the canvas and a change of selection each add no undo entry, leave the serialised graph unchanged and are held in `ViewUI`; Kuwahara and stained glass are marked unstable; controls: an editor that accepts the mismatched wire, a node move recorded as an undo entry, and a pan, a zoom or a selection recorded as an undo entry or written into the serialised graph, each fail.
- `cargo test -p gui print_custom_node` — a custom WGSL node compiles into the Print graph through the occupant path, shows its source in the editor and is recorded in tier 3; control: a custom node recorded in tier 2 fails the tier check.
- Definition, and `cargo test -p gui print_custom_node` — §7.2 states the rule; a custom WGSL node registers with the class and policy it gives, and the arbiter's modelled print cost includes it; control: a custom node registered with no class or policy fails the registration check, and a modelled cost that omits the custom node fails.

## Notes
- Reviewers: the gui and perf reviewers for the Print graph; the physics reviewer for the field inputs only.
- A custom WGSL node's cost class and motion policy are a definition (perf-reviewed), written into print_graph §7.2 by this task.
- This task runs on the real engine, so where it depended on a task that moves to the mock it depends on that task's real-engine side: TASK-M8-20 by TASK-M8-93.
