# TASK-M7-92 — One description per readable field, read by the shaders, the node system and the window alike

- **Milestone:** M7
- **Depends on:** TASK-M7-85, TASK-M7-87

## Goal
Every readable field (stored, derived at read, and the initial conditions `ctx.ic.*`) gets one description in
`ledger::display::fields`, keyed by read path: a plain-English label, symbol with ASCII fallback, unit, group, about
line, search words and a kind (categorical with named classes, flag, number with scale, range, unit and sentinel,
vector, or point), the kind built from the ledger's own scale, range and sentinel. Labels only: ids, saved stains,
exports and the schema version do not move. The palette, the field source's title, the picker, legend and inspector
read it; a custom node declares the same for its out-port (`@symbol`, `@unit`, `@class`, grammar version 3).

## References
- `docs/design/principia_node_sdk.md`

## Acceptance tests
- `cargo test -p ledger`: every readable field has exactly one description and kind, control: a field without one and
  a description of a field that does not exist; labels unique, no underscore, no internal id; the schema version is
  unchanged, control: a label written into an entry.
- `cargo test -p render`: the palette comes from the kind, control: a resolver by a list of names; new declarations
  keep the key, control: a key that hashes them.
- `cargo test -p gui`: the picker shows labels grouped by the table, the tooltip the real path `ctx.sample.<id>`.
