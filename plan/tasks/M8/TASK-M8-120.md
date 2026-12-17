# TASK-M8-120 — The symmetry filter: a display option after rendering, GUI and export

- **Milestone:** M8
- **Depends on:** TASK-M2-84, TASK-M2-85
- **Reviewers:** code, qa, physics, gui
- **Pitfalls:** none
- **Size:** ~400 lines

## Goal
An optional toggle that draws as transparent every pixel whose starting state is the symmetry image of another start present in the same chart, keeping one canonical representative of each pair. A display option applied after rendering, never a change to what's computed.

## References
- `docs/design/principia_chart_composition.md` § "6.6 The symmetry rule"
- `docs/design/principia_chart_composition.md` § "10.4 The symmetry filter"
- `docs/design/principia_chart_composition.md` § "8.8 Region D must match the papers (order item A5)"
- `docs/design/principia_chart_composition.md` § "6.2 Labels: reduced capability, never a refusal"
- `docs/design/principia_chart_composition.md` § "12. Tests that can fail"

## Deliverables
- `crates/engine/src/chart_authoring/symmetry.rs`: the per-chart declaration, extensible; the partner check through signed `C` and the chart's own axis inverses, never the contract's `C` or `Enc`; under a swap, body-indexed outcome fields permuted; the CPU mask, off the sim key.
- The display pass's read of that mask: `gui::explore::symmetry_overlay`, drawn on every chart with a declaration (the free-fall plane, the acute Burrau charts).
- Overlays ▾ › SYMMETRY: the toggle, and "no duplicates in this chart" where no pixel in view has a partner. Overlays ▾, not the Chart builder, because the builder applies latent planes only.
- The canonical choice's statement (`symmetry::canonical_statement`), shown as the entry's tooltip, and `symmetry_overlay::Cache::legend_line` for the legend to draw. Nothing draws that line yet: the real-engine legend's work calls it.
- Each paper-frame preset's default on (none of today's presets is one, so every preset opens off).
- The export dialog's toggle, the export writer's read of the mask and the sidecar's line are TASK-M8-32's.

## Acceptance tests
- `cargo test -p engine symmetry_filter_rest_reconstructs` — the owner's test: on a rest chart declaring the mirror only, one copy, filtered + its mirror reproduces the full chart bitwise, outcome fields equal, signed fields flipped; mutations: a signed field not flipped, the canonical side off by one row.
- `cargo test -p engine symmetry_filter_statement` — the legend's line states the choice; a paper-frame preset opens on, any other chart off; controls: the statement dropped, the default on for every chart. A target's score with the filter on or off is not a separate test: the filter is display-only, and `symmetry_filter_display_only` (TASK-M2-84) checks that the key, the payload and a statistic are the same bit for bit.
- `cargo test -p gui symmetry_filter_toggle` — the toggle in Overlays ▾, its no-partners state, one click to the full disc with no new run; control: the toggle left live with no partners.

## Notes
- **Build order:** stage 5, time-axis charts and the symmetry filter. It merges only with its tests green.
- The optional later "skip computing duplicates" export setting, off by default and labelled, is not built here, and no task owes it yet.
- The test names are this design's; the two the order asks for are the owner's.
- The mirror-step proposal (design § 6.6) isn't applied: the filter reads the signed map and doesn't assume it.
- The mirror step is removed, conditional on the bitwise check, and TASK-M2-57 builds it. The filter still reads the signed map, so nothing here depends on it.
- Region D's preset is the full disc, unmasked, the filter giving exactly D; the 0.307 check is added. The full count stays the default, "mirror pairs counted once" an optional statistic built here, off by default.
- The mask, the partner check, the statistics and the 0.307 area on a synthetic payload are TASK-M2-84's; this task keeps the rest test on real runs, the statement and the toggle.
- The partner is found by `place` (TASK-M2-84, TASK-M2-99); the canonical representative on a blend is a definition owed by TASK-M2-84. Until physics review confirms the filter on a blend, the filter is off mid-morph.
