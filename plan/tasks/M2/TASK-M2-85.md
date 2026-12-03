# TASK-M2-85 — The acute-angle Burrau charts over the full acute range, both labellings, the leg swap through the symmetry filter

- **Milestone:** M2
- **Depends on:** TASK-M2-84
- **Reviewers:** code, qa, physics
- **Pitfalls:** none
- **Size:** ~250 lines, the tests included

## Goal
The three acute-angle Burrau charts run over the full acute range, `θ ∈ (0, π/2)`, both labellings
of each shape shown, and the leg swap (`θ` and `π/2 − θ`) shown once only when the symmetry filter is on, declared as
that chart's symmetry. The "shape only" fold gives way for these charts.

## References
- `docs/design/principia_chart_reference.md` § "4.5 The Burrau-family chart maps"
- `docs/design/principia_chart_composition.md` § "10.4 The symmetry filter"

## Deliverables
- The full-range `θ_min`, `θ_max` proposed with their evidence.
- The three charts' decode over `θ ∈ (0, π/2)` in `crates/kernel`, the leg swap declared as each chart's symmetry for the
  filter (TASK-M8-120), the fold removed.
- The two charts' requirements restated to the built charts through `plan/tools/reqio.py`; the fold-era range requirement is not restated: it stays the M2 value for the fold-era charts, superseded for the full range by this task's proposal.

## Acceptance tests
- `cargo test -p kernel burrau_acute_full_range` — each of the three charts decodes `θ` and `π/2 − θ` to the same
  triangle with its legs swapped, both drawn; with the filter on the leg swap is shown once; controls: the fold left in, the swap undeclared, each failing.
- Proposal: the full-range `θ_min` and `θ_max` within `(0, π/2)` with their evidence, checked by the physics reviewer,
  confirmed by the owner at the M2 gate, its criterion written first, set by measurement, and recorded in decisions.md; never a value chosen in the PR. The proposal says whether the range is symmetric about `π/4` and how it relates to the M2 value.

## Notes
- This task rebuilds three gallery charts and depends on TASK-M2-84, the filter's maths in M2 (not on TASK-M8-120), and reaches TASK-M2-58 through it.
- The M2 gate confirms the fold-era range within `(0, π/4]` for the charts as built; the full range within `(0, π/2)` is this task's proposal, confirmed at the M2 gate.
