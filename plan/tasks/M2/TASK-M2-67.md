# TASK-M2-67 — CPU decode and encode through the composition: every chart through resolve, every inverse through the registry

- **Milestone:** M2
- **Depends on:** TASK-M2-66, TASK-M2-65
- **Reviewers:** code, qa, physics
- **Pitfalls:** none
- **Size:** ~400 lines, the tests included

## Goal
R-916 puts CPU decode and encode through the composition in M2: every chart decodes through the registry's `resolve`, and every inverse (encode, lookup exact and partial, ingest) runs through the registry's rows, the per-chart routes deleted, every result bit for bit TASK-M2-61's baseline where no ruled change applies.

## References
- `docs/design/principia_chart_composition.md` § "3. The primitive registry"
- `docs/design/principia_chart_composition.md` § "7. Lowering: three ways a pair runs"

## Deliverables
- `crates/engine`: decode through `resolve`; encode, lookup and ingest dispatched through the registry's rows; the chart-specific routes deleted.
- The encode-eps-phys gate's interior set extended to every composed chart, at f64 and f32.

## Acceptance tests
- `cargo test -p engine composed_decode_encode` — every chart of kernel::chart::REGISTRY and the gallery decodes through resolve and encodes, looks up (exact and partial) and ingests through the registry's rows, bit for bit the baseline (fixtures/chart_composition/digest.json); the encode-eps-phys gate's interior set extended to every composed chart, T2 within ε_phys at f64 and f32; controls: a chart decoded by its old route beside resolve fails, an inverse dispatched outside the registry fails, a mantissa bit flipped in a digest fails; plus review: a word-bounded git grep finds no deleted route's name.

## Notes
- New with R-916 (9 Nov 2026); no task held it before.
- **Build order:** stage 3, after TASK-M2-66.
