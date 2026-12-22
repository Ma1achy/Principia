# TASK-M6-07 — The linearised decoder: x₀ and J_D in f64 on the CPU, x₀ + J_D·δ expanded on the CPU in f64 and narrowed once

- **Milestone:** M6
- **Depends on:** TASK-M5-04
- **Reviewers:** code, qa, physics
- **Pitfalls:** PIT-9, PIT-10
- **Size:** ~450 lines

## Goal
Deep quads get the linearised decode (deep_zoom §2): per quad the CPU evaluates `x₀ = D(c_u, c_v)` and `J_D = ∂(physical)/∂(u,v)` in f64 over the whole chart→IC composite (Φ → decode → canonicalise), `J_D` by the chart's exact slopes (the decode at dual numbers), with no per-axis-kind special-casing; the CPU expands each patched sample's `x = x₀ + J_D·δ` in f64 and narrows it once into its record, the one-cell case of the quad's forward table, so the GPU reads finished records and runs neither the nonlinear pipeline nor the patch. A quad with no exact slope, or whose footprint meets a kink, is decoded exactly per sample. `|det J_D|` is checked against the link registry's log-det Jacobians. The task proposes decoder test 11's slope tolerance.

## References
- `docs/design/principia_dd_decoder.md` § "2. Consolidated contract (every clause that binds this component)"
- `docs/design/principia_dd_decoder.md` § "4. Seams (its side of each — the integration-test list)"
- `docs/design/principia_dd_decoder.md` § "5. Unit tests"
- `docs/design/principia_chart_reference.md` § "3.3 The chart map"
- `docs/design/principia_chart_reference.md` § "5.1 One trait, one dispatch"
- `docs/design/principia_deep_zoom.md` § "Couplings to the contract"
- `docs/design/principia_deep_zoom.md` § "The precision split (the CPU/GPU seam, decode side)"
- `docs/design/principia_deep_zoom.md` § "2. Linearised decoder — IC precision"
- `docs/design/principia_dd_encode.md` § "4. Seams (obligations → integration tests)"

## Deliverables
- `crates/engine/src/deep/linearise.rs` `x₀`, `J_D` and `|det J_D|` (the Gram area factor) computed once per quad, or why the quad has none.
- `crates/engine/src/deep/patch.rs`: the CPU expansion, each patched sample's `x₀ + J_D·δ` in f64 narrowed once and written as its record with the quad centre's descriptor, tag and branch words, the same record layout as an exact sample's.
- `crates/engine/src/deep/morph.rs`: a morph's patch, its slopes differences across the quad, checked against the exact decode at the quad's edge; `cargo xtask gate linear-decode --morphs` times and checks the routes.
- The upload measurement (written before any run): bytes uploaded per patched quad for the CPU expansion against the one `x₀` and `J_D` per quad the GPU route would have uploaded (45 floats), reported as their ratio (`N²·128 B / 180 B`, 182 at `N = 16`) and as a share of the tier's hard cap on bytes; reported, never asserted.
- `crates/validation/src/decoder_test11.rs` + `cargo xtask gate linear-decode` (test 11, O(h²) slope across depths, affine and exponential-map shape-sphere charts, distinguishability to the measured f32 GPU floor at the fixture's |x₀|) and `cargo xtask gate det-jd-links`.
- M-S: the latent chart and `(L_z, E)` at depths 21 to 25, `|x₀|` and the slopes stated per component before the run; patch records against exact records across 1,000 quad edges; the seam difference reported as a ratio to the in-quad adjacent difference, and the outcome-flip rate against the in-quad rate and the one-ulp chaos baseline; the bound derived in the PR before the run; positive control: one quad's `x₀` offset by two ulps shows as a seam, or the run is void. Reported, never asserted.

## Acceptance tests
- `cargo xtask gate linear-decode` (decoder test 11; slope tolerance calibrated) — decoder test 11: at quad centre x₀ + J_D·0 equals the full decode exactly; at half-width the error vs full decode shrinks ∝ h² across depths; identical behaviour for an affine chart and the exponential-map shape-sphere chart.
- Review checklist (physics, code) — CPU quadtree types are f64; the patch is expanded on the CPU in f64 and narrowed once; the GPU's uniforms carry c and h and no x₀ or J_D; inspector integrates in f64.
- `cargo xtask gate linear-decode --fit-slope` — the proposal fits the log-log slope across depths for an affine and a curve chart and states the tolerance about 2;; proposal with its evidence in the PR, reviewer-checked; the human confirms the value at the M6 gate.
- `cargo xtask gate det-jd-links` — compare numeric |det J_D| against the sum of registry log-det Jacobians at sampled points, per link.

## Notes
- Calibration proposed: the slope tolerance (about 2).
- Central differences are the check of `J_D`, never its source; their step is deep_zoom §2's. Test 11's `O(h²)` fit runs over depths where the linearisation error, not f64's rounding of the decode, dominates.
- Test 11's distinguishability arm asserts the depth at which neighbouring f32 records stay distinct, quoted with `|x₀|`, not depth 50; its fixtures use coordinates where the measured floor admits the depths they test. The O(h²) slope is unchanged.
- PIT-10: the O(h²) agreement holds at fixed inputs; state the domain (decode only, not trajectory outcomes).
