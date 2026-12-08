# TASK-M7-14 — Custom per-node WGSL: async compile, last-valid fallback, the Problems surface and eject

- **Milestone:** M7
- **Depends on:** TASK-M7-12, TASK-M7-13
- **Reviewers:** code
- **Pitfalls:** none
- **Size:** ~350 lines

> **The node SDK** (`docs/design/principia_node_sdk.md`) changes this task: gaps 11 to 14: controls stay live after an edit, values follow a changed declaration, last valid description, new from template and duplicate to custom. It replaces the greying-out of controls below.

## Goal
A node's occupant can become `custom`: a WGSL source for that node, with schema-driven uniforms, asynchronous compilation, fallback to the last valid pipeline on error with per-node failure isolation, and a compile-status indicator and error surface (the Problems model the stain editor shows). Per-node eject turns a generated node function into editable text among generated peers (stable function boundaries, dependency tracking), its controls staying live, with revert-to-generated as the way back; whole-slot eject is the same mechanism for a whole occupant.

## References
- `docs/contracts/principia_gui_state_contract.md` § "5. The stain editor — a free, typed node graph"
- `docs/design/principia_colour_composition.md` § "5. Codegen & eject"
- `docs/gui/principia_render_gui_spec.md` § "10. `Graph | Code` — a view toggle, not an eject"
- `docs/contracts/principia_lowering_contract.md` § "Part 4 — The precompile rule"

## Deliverables
- `crates/render/src/custom.rs` — custom-node compile jobs, last-valid bookkeeping per node, the compile-status and diagnostics model (`Problems`).
- `crates/render/src/codegen/eject.rs` — per-node and whole-slot eject, splice-back among generated peers, revert-to-generated.
- Tests.

## Acceptance tests
- `cargo test -p render custom_node_fallback` — invalid WGSL in one node: the previous pipeline keeps rendering, the error appears in Problems against that node, other nodes are unaffected; eject then revert restores the generated function byte-identically.

## Notes
- Errors reach the console and the node that has them (TASK-C7-02). There is no badge.
