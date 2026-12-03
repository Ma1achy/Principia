# TASK-M2-78 — The fixed-k chart: rigid rotation at a chosen virial coefficient over D₁₁ ∪ D₁₂, a chart and builder axes

- **Milestone:** M2
- **Depends on:** TASK-M2-58, TASK-M2-74, TASK-M2-73, TASK-M2-65
- **Reviewers:** code, qa, physics
- **Pitfalls:** none
- **Size:** ~350 lines

## Goal
Fixed-`k` becomes a chart and builder axes like any other. Each pixel's start is the rigid rotation `v = ωJr`, `ω² = 2k|U|/I`, over Tanikawa & Mikkola 2008's `D₁₁ ∪ D₁₂`. The rotation sense, which the source doesn't print, is defined here under physics review, never guessed. TS-2 scores on it in M9 (TASK-M9-28).

## References
- `docs/design/principia_dd_replication.md` § "5.12 Targets that wait for a chart, a diagnostic or data"
- `docs/design/principia_chart_composition.md` § "3.2 The primitives of the full order"

## Deliverables
- The fixed-`k` primitive and its chart: the axis `k`, the rigid-rotation construction, `D₁₁ ∪ D₁₂` as its domain, and the rotation sense, defined first and physics-reviewed.
- The builder's offer of `k` as an axis.

## Acceptance tests
- `cargo test -p engine fixed_k_chart` — every pixel's decoded start is a rigid rotation, its K/|U| equal to the pixel's k to f64 rounding, its sense the defined one; the chart round-trips through its registered inverse; controls: a non-rigid velocity fails the rigid arm; the sense flipped fails.

## Notes
- **Build order:** stage 3, after stage 2 (TASK-M2-65); TASK-M2-81, stage 4, depends on it, and TASK-M8-108 through it.
- The pointer for the fixed-`k` prescription is Tanikawa & Mikkola 2008, § 3.1 and § 4.2, its virial ratio `k = T/|U|`, `Q = 2k`.
