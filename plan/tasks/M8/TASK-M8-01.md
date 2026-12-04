# TASK-M8-01 — The state contract: SimConfig / RenderState / ViewUI, provenance serialisation and the GUI-sized snapshot

- **Milestone:** M8
- **Depends on:** TASK-M6-21, TASK-M6-22, TASK-M7-11
- **Reviewers:** code, gui, perf
- **Pitfalls:** none
- **Size:** ~450 lines

## Goal
The GUI-facing surface already exists in `crates/engine/src/contract`, built by the track's tasks and the tasks that added its fields as they needed them: the interface the GUI calls (`interface.rs`, `EngineInterface`: `set_field`, `snapshot`, `undo`, `redo`), the typed edit (`set_field.rs`, `SetField { edit, no_history }`), the snapshot (`snapshot.rs`), the three structs (`sim_config.rs`, `render_state.rs`, `view_ui.rs`), the one canonical serialisation, JCS (`canonical.rs`), the real engine's state store (`store.rs`) and the conformance suite both engines pass (`conformance.rs`). This task completes that surface and redefines none of it: every field gui_state_contract §2 lists lives in the struct §2 names, the groups still empty filled from the contracts that own them (SimConfig on the sim key, RenderState on the render key, ViewUI pure UI); SimConfig + RenderState, in the canonical serialisation, are the provenance object, so two clients edit one schema; ViewUI is defined but the engine never reads it; and the snapshot carries only GUI-sized state (view state, tier, a few scalars, the reported events), its serialised size bounded. This is the surface every later M8 task writes through.

## References
- `docs/contracts/principia_gui_state_contract.md` § "2. The editable state is the entire coupling surface"
- `docs/contracts/principia_gui_state_contract.md` § "7. What a replacement GUI must honour (the teardown contract)"
- `docs/design/principia_trajectory_viewing.md` § "6. Placement"
- `docs/contracts/principia_gui_state_contract.md` § "1. The one-way dependency rule"

## Deliverables
- `crates/engine/src/contract/{sim_config,render_state,view_ui}.rs` — the existing structs, their §2 field lists completed: the groups still empty (`Chart`, `Slice`, `Links`, `Integrator`, `Collision`, `Quality`, `Palette`) and `Horizon`'s `dt`, thresholds and `eps` filled from the contracts that own them, each field taking its owning task's type where that task has merged (the quality settings TASK-M6-22's, the integrator's parameters TASK-M3-06's); the link ids are the chart registry's link-function ids; playback transport (play / pause / speed / loop), the linked views, the kept orbits and `t_cursor` are ViewUI fields. A field already there (the plane, the lock, the horizon `T`, the overlays, the playhead, the hover, the stain graph; the transport, the focus, the windows, the kept orbits, the mode) is kept as it is.
- `crates/engine/src/contract/set_field.rs` — the existing `SetField { edit, no_history }` over plain data: a `SimField` or `RenderField` path for each field added here; `no_history` is the history mark TASK-M8-03 uses.
- `crates/engine/src/contract/snapshot.rs` — the existing `Snapshot`: its `Tier` given its fields as gui_state_contract §1 and §6 name them, unless TASK-M6-22 has given them first; the DECODE_SWITCHOVER / AT_F32_FLOOR events (`Precision`) as TASK-M6-21 feeds them. No payload, quadtree or reduction type is reachable from it.
- The provenance object in `crates/engine/src/contract/canonical.rs`: SimConfig + RenderState written and read back in the one canonical serialisation (JCS), no second serialisation beside it.
- `crates/engine/src/contract/store.rs` and `conformance.rs` — each new path written by `store::write`, which the mock shares, and covered by a conformance case, so both engines run it.
- `crates/engine/src/state_surface.rs` — the engine's `pub` re-export of this surface; the engine applies SetFields to SimConfig / RenderState and has no ViewUI parameter anywhere.
- Tests: `schema_fields`, `provenance_roundtrip`, `two_clients`, `snapshot_bound`.
- `crates/engine/src/contract/view_ui.rs:2`, the module doc comment: "a polished GUI may define its own" reworded to "a replacement GUI, if there ever is one (v2 web's), may define its own",, following gui_state_contract §2.

## Acceptance tests
- `cargo test -p engine schema_fields` — schema test: each listed field lives in the named struct; playback transport and the linked views are ViewUI fields and are absent from SimConfig; SimConfig's link ids are the chart registry's link-function ids.
- Review checklist (code reviewer), with `cargo test -p engine no_viewui_reads` (a grep test over `crates/engine/src`) — no engine-crate code references ViewUI fields.
- `cargo test -p engine provenance_roundtrip` and `cargo test -p engine two_clients` — serialise SimConfig + RenderState in the canonical serialisation, deserialise, compare; two clients on one `StateStore`: a second client's edit is visible in the first's snapshot.
- `cargo test -p engine viewstate_roundtrip` — extended with arms for the exported view's chart id and parameters, the tilt map and the axis warps, for the fields this task puts in `SimConfig`'s `Chart` (gui_state_contract §2, "chart id + params"): a view on a non-default chart id, and a view with a non-default axis warp (`K = K_max t^γ_K` and the like, per-axis chart properties), each exported and reloaded, asserting bitwise-identical z per pixel; control: the same export with the chart id or the warp stripped fails to reproduce.
- `cargo test -p engine snapshot_bound` — the snapshot type contains no payload / quadtree / reduction types, and its serialised size stays below a fixed small bound at any zoom depth.
- Proposal: the snapshot's serialised-size bound, with sizes measured on the real engine's `StateStore` and on the mock across zoom depths (navigation `SetField`s) and every tier; the human confirms it at the M8 gate.

## Notes
- The corpus puts the surface "in the engine crate" (gui_state_contract §1); here it lives in `crates/engine` and the engine re-exports it as its only `pub` surface. TASK-M8-04 adds the compile-fail tests.
- The fixed small bound on the serialised snapshot size is not given by the corpus.
- The profiler file's header config is this task's provenance object; the Profiler window's trace export (TASK-M8-28) is where it is verified.
- Filling the state contract's groups clears the empty structs (Slice, Integrator, Collision, Quality, Palette); each new field gets its tier in `crates/engine/src/contract/tiers.rs` once TASK-M7-44 has merged.
