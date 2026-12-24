# TASK-M7-72 — Contours of any registered primitive

- **Milestone:** M7
- **Depends on:** TASK-M2-66, TASK-M7-43
- **Reviewers:** code, qa, physics
- **Pitfalls:** none
- **Size:** ~200 lines

## Goal
The figure's Tier 1: a contour of any registered primitive's forward, display-only and never scored.

## References
- `docs/design/principia_chart_composition.md` § "10.2 Tier 1 overlays"
- `docs/design/principia_lines.md` § "4.1 The expression"

## Deliverables
- `crates/engine/src/contours.rs`: the registered primitives as variables; `crates/render/src/lines/`: the levels and the solve
  they need.

## Acceptance tests
- `cargo test -p engine contour_primitives` — each forward on the decode; the figure's two families at exact angles; no scored field reached; control: an angle off by 1°.

## Notes
- Each registered forward is evaluated on the CPU's decoded state: where the `contour_primitives` line above has "each forward on the decode", read the CPU's decoded state.