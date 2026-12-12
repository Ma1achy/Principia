# TASK-M4-06 — The baked compute variants: chart × link × occupant × FTLE, with copy_index a uniform

- **Milestone:** M4
- **Depends on:** TASK-M4-05, TASK-M2-25, TASK-M2-28, TASK-M3-14, TASK-M0-44, TASK-M2-66
- **Reviewers:** code, qa, physics, perf
- **Pitfalls:** none
- **Size:** ~480 lines

## Goal
Compute-side lowering, per lowering Part 3 and its appendix: chart type, link selection, integrator occupant and the FTLE shadow co-computation are monomorphised variants; wrapper config goes in `SimUniforms`, chart params in uniforms, and the ensemble's `copy_index` is a uniform — each copy is the same kernel dispatched again, and at E = 0 no copy is dispatched. Every chart of the appendix but the Anosova physical-frame row lowers to its stated Φ map, extra uniforms and flags and ends in canonicalise → (m, r, p) → wrapper(occupant), the shape sphere's lowered decode running canonicalise with step 3, the mirror, not taken, as its CPU decode does. Each render pixel integrates E+1 samples — copy 0 the un-jittered centre, copies 1..E at centred, footprint-scaled Halton (2,3) points — plus each sample's Benettin shadow when the FTLE variant is bound. Of the two appendix charts M2 didn't build, the Burrau int lattice decodes through the DECODE fragment preset here; the Anosova physical-frame row is region D's third-body pair, TASK-M4-34's, which lowers it through `region_d_variant` and renders its golden, region D's GPU reference.

## References
- `docs/contracts/principia_lowering_contract.md` § "Appendix — worked enumeration of the current chart set"
- `docs/contracts/principia_lowering_contract.md` § "Compute side"
- `docs/contracts/principia_lowering_contract.md` § "Part 5 — The resolution function (the "switch", concretely)"
- `docs/contracts/principia_integrator_contract.md` § "Part 3 — Parameter ownership (who owns what)"
- `docs/contracts/principia_render_contract.md` § "Part 8 — Errata against the older design docs"
- `docs/contracts/principia_lowering_contract.md` § "Part 3a — The uniform read-side interface (tier features degrade by NaN, not by struct shape)"
- `docs/design/principia_dd_integrator.md` § "2. Consolidated contract"
- `docs/contracts/principia_canonical_spec.md` § "5. Temporal & rendering model *(authoritative: `temporal_architecture_note`, `render_contract`, `scheduler_contract`, `checkerboard_contract`)*"
- `docs/design/principia_core_design.md` § "4. Integrate and colour are separate passes — and now separate *mechanisms*"
- `docs/contracts/principia_lowering_contract.md` § "Part 2 — Two assembly mechanisms (the substrate split; the old "one mechanism" claim retires)"

## Deliverables
- `crates/kernel`: the variant axes as type parameters (chart Φ, link set, occupant, FTLE on/off); the appendix's rows lowered but the Anosova physical-frame row, TASK-M4-34's; the invariant charts write tagged payloads for infeasible pixels in-kernel; the Burrau integer lattice's per-cell dispatch.
- `crates/engine/src/variants.rs`: the variant key and pipeline table, each pipeline created through TASK-M0-44's compute-pipeline entry point with the compute fast-math setting; the copy dispatch loop (copy_index 0..E as a uniform, same pipeline) and the per-copy offsets (copy 0 at the centre, copies 1..E at Halton (2,3) points 1..E minus ½, scaled to the footprint).
- The DECODE-preset golden for the Burrau int lattice in `fixtures/golden/decode_preset/`, rendered with native wgpu offscreen.
- A per-chart checklist table in the PR mapping each appendix row but the Anosova physical-frame row (TASK-M4-34's) to its registry entry and kernel variant.

## Acceptance tests
- Physics + code reviewers: one row per chart of the lowering appendix checked against the chart registry and the kernel variants (latent slice with its scale in q; shape sphere lowering (s, t) → (θ, φ) → n → (ρ̃, λ̃) by the shape-sphere map with `system_image: bijective` over the whole sphere and canonicalise's step 3 not taken; (L_z,E)/(L_z,K) writing tagged payloads in-kernel; ternary mass; Euclid ν plane annotation axis; θ×K strip requiring lock for tilt; Burrau lattice per-cell dispatch, its `system_image` bijective; the Anosova row is TASK-M4-34's); backed by `cargo test -p kernel chart_lowering_rows`.
- `cargo test -p engine variant_selection` — a navigation edit changes only uniform buffers; a tier change of N or FTLE selects a different pre-built variant; a change of E selects none.
- `cargo test -p engine occupant_ftle_baked` — no runtime uniform branches on occupant or FTLE; each (occupant, FTLE) combination is a distinct compiled variant; E = 0 and E = 3 use the same pipeline, the copies differing only in the `copy_index` uniform.
- `cargo test -p engine ftle_off_no_shadow` — the FTLE-off variant contains no shadow state; no ensemble kernel variant exists; E = 0 dispatches no copies.
- `cargo test -p engine trajectories_per_pixel` — trajectory count per pixel = (E+1) with the FTLE-off variant and 2(E+1) with the FTLE-on variant (the tier names "below Medium" / "from Medium up" arrive with the tier table in M5).
- `cargo test -p engine copy_offsets` — copy 0's offset is exactly zero; copy k's offset equals (Halton_k − ½) scaled to the footprint for k = 1..E.
- `cargo xtask golden decode-preset` — the DECODE preset for the Burrau int lattice matches a CPU-decoded reference image, without special-casing.
- `cargo test -p engine gpu_f32_band_edge_walk` — the GPU edge walk over HeldLz, HeldK and the Burrau charts, run in the GPU job with its criterion written first, its result in the PR: band refusals labelled rounding, no GPU-accepted non-system; controls: a band refusal drawn as the edge fails, an accepted non-system fails.

## Notes
- The shape sphere's row is bijective over the whole sphere, and its baked decode skips canonicalise's mirror step; `DoubleCover` stays only for the full-range Burrau chart.
- H and σ²_T stay in TASK-M5-18; the trajectories-per-pixel check is parameterised by (E, FTLE on/off), the tier names being checked in M5.
- Every compute pipeline is created through TASK-M0-44's entry point, which takes the math mode (the shipped mode by default, TASK-M4-48); the mode joins the sim key in TASK-M4-08.
- Link parameters are a uniform, not a variant axis; the link ids stay baked. The uniform is TASK-M4-21's.
- On the f32 charts, a refusal inside the band one float wide at the warp's floor is labelled rounding, never drawn as the edge, and the edge walk is repeated on the GPU when the shader decodes these charts. This task's golden reads `in_region_d` with region D drawn as a contour until TASK-M8-120 lands.
- The GPU reference that reads region D, the Anosova physical-frame chart's DECODE-preset golden, is TASK-M4-34's; this task keeps the Burrau int lattice's golden. The Anosova physical-frame row is region D's third-body pair (chart_composition § 8.2), so TASK-M4-34 lowers it through `region_d_variant`, unmasked and never folded to `(ξ, −η)`. This task waits on no task of the chart composition design.
- The CPU arm of the f32 band check, `cargo test -p kernel f32_band_label`, and the band's definition in chart_reference § 2.1 are TASK-M2-66's; this task keeps the GPU edge walk.
- The integrator entry holds no chart code, so chart type and link selection are no longer compute variants: the set is occupant × FTLE shadow, `copy_index` a uniform. The Goal's chart and link clauses ("chart type, link selection, integrator occupant and the FTLE shadow co-computation are monomorphised variants") and the per-chart Φ lowering are superseded by this until this file is rewritten.
