# TASK-M8-54 — The trace fade's general off-plane distance in the pulled-back mass metric ⚑

- **Milestone:** M8
- **Depends on:** TASK-M8-51
- **Reviewers:** code, qa, gui, physics
- **Pitfalls:** none
- **Size:** ~250 lines, the tests included

## Goal
On a chart with no proxy, a trace fades off the plane by the general distance, the distance in `z` from the trajectory's encoded point to the slice plane, encoded per step, in the metric `g = Jᵀ W J` on `z`: `J` the decoder's own Jacobian `∂(r, p)/∂z` of its particle-frame output (after canonicalisation, the scale gauge and `η_E`), eight columns, computed by the decoder's Jacobian method (f64, central difference, `J_D`'s step rule as deep_zoom §2 writes it) at the slice centre, not the compass-view Jacobian; `W` the mass-weighted (kinetic) metric on positions and its dual on momenta, in canonical units, its masses those decoded at the slice centre; the distance is the `g`-length of the part of `z − z₀` `g`-orthogonal to the slice plane. Where `g` is singular along a direction of `z`, this task defines the reading in lines §8, the physics reviewer approving it, and the `trace_fade_distance` test checks it. TASK-M8-51 draws no fade there meanwhile.

## References
- `docs/design/principia_lines.md` § "8. Traces"
- `docs/design/principia_lines.md` § "11. Open questions"
- `docs/design/principia_trajectory_viewing.md` § "3. Hover trace — projection onto the current (tilted, sliced) plane"
- `docs/design/principia_deep_zoom.md` § "2. Linearised decoder — IC precision"

## Deliverables
- The per-step encode and the distance in the trace renderer (`crates/render/src/lines/`), in that metric.
- Test `trace_fade_distance`.
- Doc change: lines §8 — how the distance is read where `g` is singular along a direction of `z`.

## Acceptance tests
- `cargo test -p render trace_fade_distance` — on a chart with no proxy a trace in the slice is at full opacity and one leaving it fades to the floor by the `g`-distance, which equals a reference computed from the same decoder's particle-frame Jacobian at the slice centre and the same masses within a rounding bound (the residual `r = (z − z₀) − Q·G⁻¹·Qᵀ g (z − z₀)` formed explicitly, `d = √(rᵀ g r)`); the settings line "fade: no off-plane distance on this chart" is gone there; controls: a fade by the proxy on a chart that does not define it, a plain Euclidean metric on `z` or `W` the identity (on a fixture with unequal masses), a `J` taken in the compass view's coordinates, and masses read at each trace step rather than at the slice centre each fail.
- Review checklist (physics) — lines §8 states, for a direction of `z` along which `g` is singular at the slice centre,
  how the `g`-orthogonal part of `z − z₀` and its `g`-length are taken, and `trace_fade_distance` checks it.

## Notes
- **⚑ Physics review is required**: the distance and its metric; it does not merge on the code reviewer's word alone.
- The singular-`g` reading is a definition written in this task; the physics reviewer approves it before merge.
- A leaf task: nothing depends on it.
- **It supersedes the no-fade arm** of TASK-M8-51's `trace_fade` on the charts the general distance covers, and its settings line "fade: no off-plane distance on this chart" there. **qa's file:** TASK-M8-51's qa test of the latent-chart arm (`crates/render/tests/qa_TASK-M8-51.rs`, `trace_fade`'s "every vertex at full opacity and the settings line names the missing distance" on the latent chart) changes in this task's qa commit and only there, the PR listing its `M` line with the reason, the code reviewer confirming no other assertion is weakened.
