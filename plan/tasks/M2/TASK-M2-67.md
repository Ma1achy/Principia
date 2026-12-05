# TASK-M2-67 — CPU decode and encode through the composition: every chart through resolve, every inverse through the registry

- **Milestone:** M2
- **Depends on:** TASK-M2-66, TASK-M2-65
- **Reviewers:** code, qa, physics
- **Pitfalls:** none
- **Size:** ~400 lines, the tests included

## Goal
CPU decode and encode go through the composition in M2: every chart decodes through the registry's `resolve`, and every inverse (encode, lookup exact and partial, ingest) runs through the registry's rows.

## References
- `docs/design/principia_chart_composition.md` § "3. The primitive registry"
- `docs/design/principia_chart_composition.md` § "7. Lowering: three ways a pair runs"

## Deliverables
- `crates/engine`: decode through `resolve`; encode, lookup and ingest dispatched through the registry's rows.
- The encode-eps-phys gate's interior set extended to every composed chart, at f64 and f32.

## Acceptance tests
- `cargo test -p engine composed_decode_encode` — every chart of kernel::chart::REGISTRY and the gallery decodes through resolve and encodes, looks up (exact and partial) and ingests through the registry's rows; the encode-eps-phys gate's interior set extended to every composed chart, T2 within ε_phys at f64 and f32; controls: an inverse dispatched outside the registry fails.

## Notes
- **Build order:** stage 3, after TASK-M2-66.
