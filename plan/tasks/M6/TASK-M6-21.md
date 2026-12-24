# TASK-M6-21 — The event-driven precision warning: DECODE_SWITCHOVER and AT_F32_FLOOR in the snapshot

- **Milestone:** M6
- **Depends on:** TASK-M6-08, TASK-M6-26

## Goal
The snapshot carries whether a quad in view takes its starts from a patch (`DECODE_SWITCHOVER`) and whether one has run out
of f32 starts (`AT_F32_FLOOR`), and the Navigate panel's precision row shows it in one short label. The events come from
the quads, never from fixed depths.

## References
- `docs/design/principia_deep_zoom.md` § "4. Sliding depth bound"
- `docs/gui/principia_render_gui_spec.md` § "G2. Explore — the everyday view (`01_main.png`)"

## Deliverables
- `crates/engine/src/deep/events.rs`: which quads a view is drawn from at rest, and the two events, each once a crossing.
- `crates/engine/src/deep/floor.rs`: `flat`, a field with no slope, whose equal starts are no floor.
- `StateStore::set_precision`, which `RealSide` calls when an event begins or ends.

## Acceptance tests
- `cargo test -p engine --lib deep::tests::events` — the events come where the quads cross on every chart, a jump meets
  them, no flicker in a zoom or a pan, one measurement a view, a flat field raises no floor.
- `cargo test -p gui --lib real_precision` — the snapshot against the settled tree, and the label in the app.
