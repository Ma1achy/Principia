# TASK-M2-78 — The fixed-k chart: rigid rotation at a chosen virial coefficient over D₁₁ ∪ D₁₂, a chart and builder axes

- **Milestone:** M2
- **Depends on:** TASK-M2-58, TASK-M2-74, TASK-M2-73, TASK-M2-65
- **Reviewers:** code, qa, physics
- **Pitfalls:** none
- **Size:** ~350 lines

## Goal
The owner's reversal of R-669 (R-847, RQ-725 (b)): fixed-`k` becomes a chart and builder axes like any other. Each pixel's start is the rigid rotation `v = ωJr`, `ω² = 2k|U|/I`, over Tanikawa & Mikkola 2008's `D₁₁ ∪ D₁₂`. The rotation sense, which the source doesn't print, is defined here under physics review, never guessed. TS-2 scores on it in M9 (TASK-M9-28).

## References
- `docs/design/principia_dd_replication.md` § "5.12 Targets that wait for a chart, a diagnostic or data"
- `docs/design/principia_chart_composition.md` § "3.2 The primitives of the full order"

## Deliverables
- The fixed-`k` primitive and its chart: the axis `k`, the rigid-rotation construction, `D₁₁ ∪ D₁₂` as its domain, and the rotation sense, defined first and physics-reviewed.
- The builder's offer of `k` as an axis.

## Acceptance tests
- `cargo test -p engine fixed_k_chart` — REQ-CHART-143's arms and controls.

## Notes
- Nothing here is built until TASK-M2-58 has carried the rulings into the design (its Depends on). REQ-VAL-326's pointer to the 2008 paper is RQ-731's, the record PR's.
- *8 Nov 2026:* **Build order:** stage 3 of R-863's order, after stage 2 (TASK-M8-117, now TASK-M2-65), placed by R-873 (RQ-744 (A) (a) and (C)); TASK-M8-106 (now TASK-M2-81) and TASK-M8-108, stage 4, depend on it. The note above that no stage edge is made is overtaken. *Was:* "- **Depends on:** TASK-M4-37, TASK-M8-109, TASK-M8-102"
- *9 Nov 2026:* the line above is a record: stage 2 is TASK-M2-65 (formerly TASK-M8-117), in Depends on; TASK-M2-81 (formerly TASK-M8-106) still depends on this task, and TASK-M8-108 now only through TASK-M2-81, the edge gone from its Depends on.
- *8 Nov 2026:* RQ-731 is ruled (a): REQ-VAL-326's pointer is Tanikawa & Mikkola 2008, § 3.1 and § 4.2, its virial ratio k = T/|U|, Q = 2k.
- *9 Nov 2026:* moved from M8 to M2 and renumbered: formerly TASK-M8-122; the header follows plan/tasks.yaml. *Was:* "Milestone: M8"; "Depends on: TASK-M4-37, TASK-M8-109, TASK-M8-102, TASK-M8-117".
