# TASK-M8-44 — The shape sphere past [0,1]² as the whole sphere: no hemisphere mode, and the area statistics over the whole sphere ⚑

- **Milestone:** M8
- **Depends on:** TASK-M8-87, TASK-M2-28
- **Reviewers:** code, qa, physics
- **Pitfalls:** none
- **Size:** ~150 lines

## Goal
The shape sphere chart is the whole sphere, so past `[0,1]²` it has no hemisphere mode: φ's span is `φ = π(1 − t)`, pole to pole, in every view; φ is pole-crossing at both edges and nothing is folded at the equator, a pixel below it its own system; there is no remap and no toggle. TASK-M8-05 builds the extension types and the counting on the whole sphere; this task makes sure no shape-sphere descriptor, extension type or classifier carries a hemisphere mode, a remap or an equator fold, and adds the whole-sphere area statistics: each pixel its own system, counted once, no statistic folding the lower hemisphere onto the upper, and where the mirror symmetry holds every fate of a mirror-invariant class counted twice, equally, so those fractions are equal on a fixture whose pairs stay close over the horizon, and elsewhere differ only by the pairs whose fate a rounding-level difference in the decode flips, a signed class mapping to its mirror class.

## References
- `docs/contracts/principia_chart_decoder_contract.md` § "Past the unit square — each axis's extension type"
- `docs/design/principia_chart_reference.md` § "3.3 The chart map"
- `docs/design/principia_chart_reference.md` § "5.4 Past the unit square — each axis's extension type"
- `docs/gui/principia_render_gui_spec.md` § "G2. Explore — the everyday view (`01_main.png`)"

## Deliverables
- In `crates/kernel/src/chart/`, the shape sphere's φ axis pole-crossing at both edges with no hemisphere mode, read by
  TASK-M8-05's extension types and classifier.
- Cases added to the tests `chart_extension` and `area_stats_primary_range` for the whole sphere, and the test
  `area_stats_whole_sphere`.

## Acceptance tests
- `cargo test -p kernel chart_extension` and `cargo test -p kernel area_stats_primary_range` and Review checklist
  (physics reviewer) — `t = 1` and `t = 0` are the poles and `t = ½` the equator; past either
  pole φ is pole-crossing (θ + π); a pixel at `(θ, φ)` and its mirror `(θ, π − φ)` decode to two different systems and
  both are counted inside `[0,1]²`; no shape-sphere descriptor, extension type or classifier carries a hemisphere mode,
  a remap or an equator fold; controls: the hemisphere remap `φ = (π/2)(1 − t)`, a φ axis folded at the equator, and a
  classifier counting only `w ≥ 0`, each fail; the physics reviewer checks it against the whole-sphere rule.
- `cargo test -p kernel area_stats_whole_sphere` and Review checklist (physics reviewer) —
  released from rest over a grid symmetric about the equator, every pixel integrated once and counted once; on a named
  fixture whose pair runs the test shows non-chaotic over its horizon, a mirror-invariant class's count (outcome,
  escaper, collision pair) over the whole sphere twice its count over the upper half and its fraction equal, and a
  signed class's count over the lower half its mirror class's over the upper; with a held momentum that is
  not mirror-equivariant the counts are taken as they come, no symmetry assumed; controls: a count folded to `w ≥ 0`
  over the whole sphere's total, and a fold left in that copies the lower half from its twins, each fail.

## Notes
- **⚑ Physics review is required**; it does not merge on the code reviewer's word alone.
- This task depends on TASK-M2-28 for the whole-sphere render, and through it on TASK-M2-43's signed decode.
- Split from TASK-M8-05. TASK-M8-55 and TASK-M8-56 depend on it.
- A statistic measured under one hemisphere says so.
- Built on the engine as it stands: the extension types and classifier (`chart::extension`), the signed decode and the
  pixel-pair fixtures (`shape_sphere_mirror_runs_pairs`) exist; the tests are `chart_extension_whole_sphere` and
  `area_stats_primary_range_whole_sphere` (`tests/energy_axes.rs`) and `area_stats_whole_sphere` (`tests/shape_sphere.rs`,
  on the rest and held fixtures of the pair arm, the pairs `(s, t)`, `(s, 1 − t)` as the equator-symmetric grid).
  The held `p_λ,y ≠ 0` arm counts as it comes, asserting no symmetry.
