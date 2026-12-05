# TASK-M2-68 — Region D on the CPU: the third-body pair, its preset, its velocities and the closed round trips

- **Milestone:** M2
- **Depends on:** TASK-M2-66, TASK-M2-67, TASK-M2-20, TASK-M2-65
- **Reviewers:** code, qa, physics
- **Pitfalls:** none
- **Size:** ~350 lines, the tests included

## Goal
The first registered closed-form pair on the CPU: `(ξ, η)` through the explicit-configuration path at any masses, region D as a preset of it (the full disc, unmasked), exact rest and, at equal masses, eq. 3's velocities, the closed rows' round trips, and stage 2's region-D slide arm. Its baked entry, GPU reference and fragment route stay TASK-M4-34's.

## References
- `docs/design/principia_chart_composition.md` § "8.3 The pairs it carries"
- `docs/design/principia_chart_composition.md` § "12. Tests that can fail"
- `docs/design/principia_chart_composition.md` § "8.6 The momentum, and the rescale per pixel"
- `docs/design/principia_dd_replication.md` § "5.8 Region D: Agekyan & Anosova, and Anosova 1969"
- `docs/design/principia_chart_composition.md` § "8.2 The closed form"
- `docs/design/principia_chart_composition.md` § "8.4 What the chart is: the domain"
- `docs/contracts/principia_lowering_contract.md` § "Appendix — worked enumeration of the current chart set"
- `docs/design/principia_dd_validation_orbits.md` § "1.6 Agekyan–Anosova region D — the near-rest starts"

## Deliverables
- `crates/kernel/src/chart/third_body.rs`: the pair, `Chart`, `ChartDecode`, `Tiltable`, ending in the signed canonicalisation.
- The registry's rows and the preset; region D's velocity presets.
- Whether the angle and side-ratio axes have their own entries or a warp word on the third-body entry decided, with its evidence in the PR.
- The calibration proposal for the closed rows' round-trip tolerance, its criterion written first, set by measurement.

## Acceptance tests
- `cargo test -p kernel closed_inverse_round_trip` — every closed row of the registry, the virial row by its mapping's forward at a held L_z ≠ 0; each case reads back the row's Holds; control: a named mutation per row that fires there (design § 12: a factor or exponent on a scale solve) fails.
- `cargo test -p engine region_d_velocity_presets` — the preset opens at exact rest, q = 0 bitwise; the eq. 3 preset's velocities in Agekyan & Anosova's units equal eq. 3's printed values before canonicalising, and after C the speed ratio across D's equal-mass corners is √(ℓ_max/ℓ_min) to f64 rounding; the preset's statement names the spread; controls: eq. 3 applied after canonicalising fails the units arm; the statement dropped fails.
- `cargo test -p kernel region_d_plane` — every Table 1 row's pixel decodes to the import's canonical state within the tolerance dd_validation_orbits § 1.6 states; eq. 8's edges; eq. 3's momenta at √ℓ; I = 1; the stereographic identity at random masses; the signed half: on both presets, every pixel with η < 0 decodes to Π of the (ξ, −η) pixel's state to the decode's rounding, λ̃_y < 0 kept, and at eq. 3 with L_z opposite; and stage 2's region-D slide arm; controls: bodies 0 and 1 swapped misses the rows, q not scaled by √ℓ fails, μ_ρ/μ_λ inverted fails, d dropped at unequal masses fails, a test-side fold of every η < 0 pixel onto its (ξ, −η) partner fails.
- Review: the proposal gives the tolerance at f64 and f32 with its criterion, written before the run, and the measured worst over a stated sample (`cargo test -p kernel closed_inverse_round_trip`); checked by the physics reviewer; confirmed at the M2 gate.

## Notes
- Split from TASK-M4-34: this is the CPU half of the region-D chart. Stage 2's region-D slide arm moves here from TASK-M2-65, since region D lands in stage 3.
- **Build order:** stage 3.
