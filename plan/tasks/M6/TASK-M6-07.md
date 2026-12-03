# TASK-M6-07 — The linearised decoder: x₀ and J_D in f64 on the CPU, x₀ + J_D·δ expanded on the CPU in f64 and narrowed once

- **Milestone:** M6
- **Depends on:** TASK-M5-04
- **Reviewers:** code, qa, physics
- **Pitfalls:** PIT-9, PIT-10
- **Size:** ~450 lines

## Goal
Deep quads get the linearised decode (deep_zoom §2), on the x₀ and J_D TASK-M5-04 computes: per quad the CPU evaluates `x₀ = D(c_u, c_v)` and `J_D = ∂(physical)/∂(u,v)` by central differences in f64 over the whole chart→IC composite (Φ → decode → canonicalise), chart-agnostic with no per-axis-kind special-casing; the CPU expands each patched sample's `x = x₀ + J_D·δ` in f64 and narrows it once into its record, so the GPU reads finished records and runs neither the nonlinear pipeline nor the patch. *Was:* "the GPU evaluates `x = x₀ + J_D·δ` in f32 and never runs the nonlinear pipeline." Global precision stays in f64 on the CPU, the GPU does local f32 arithmetic, and the inspector stays an f64 witness. `|det J_D|` is checked against the link registry's log-det Jacobians. The task proposes decoder test 11's slope tolerance.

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
- `crates/engine/src/deep/linearise.rs` (built in TASK-M5-04, REQ-DEC-036): `|det J_D|` computed once per quad.
- `crates/engine/src/deep/patch.rs`: the CPU expansion, each patched sample's `x₀ + J_D·δ` in f64 narrowed once and written as its record with the quad centre's descriptor, tag and branch words, the same record layout as an exact sample's. *Was:* "`crates/kernel/src/decode/linear.rs`: the f32 linear path `x₀ + J_D·δ` in the shared source, producing the same `(m, r, p)` input type as the full decode."
- The upload measurement (RQ-797's, written before any run): bytes uploaded per patched quad under R-989 against the one `x₀` and `J_D` per quad the GPU route would have uploaded (about 45 floats, scheduler Part 5), reported as their ratio (expected about `N²·136 B / 180 B`, about 190 at `N = 16`, *inferred*) and as a share of the tier's hard cap on bytes; reported, never asserted.
- `crates/validation/src/decoder_test11.rs` + `cargo xtask gate linear-decode` (test 11, O(h²) slope across depths, affine and exponential-map shape-sphere charts, distinguishability to the measured f32 GPU floor at the fixture's |x₀|, R-632; *was:* "depth ≥ 50 distinguishability") and `cargo xtask gate det-jd-links`.
- *12 Nov 2026 (the chart audit's F10):* M-S (the chart audit's F10, the re-plan's open item O8's home): the latent chart and `(L_z, E)` at depths 21 to 25, `|x₀|` and the slopes stated per component before the run; patch records against exact records across 1,000 quad edges; the seam difference reported as a ratio to the in-quad adjacent difference, and the outcome-flip rate against the in-quad rate and the one-ulp chaos baseline; the bound derived in the PR before the run; positive control: one quad's `x₀` offset by two ulps shows as a seam, or the run is void. Reported, never asserted.

## Acceptance tests
- `cargo xtask gate linear-decode` (decoder test 11; slope tolerance: REQ-DEC-042 (calibrated)) — decoder test 11: at quad centre x₀ + J_D·0 equals the full decode exactly; at half-width the error vs full decode shrinks ∝ h² across depths; identical behaviour for an affine chart and the exponential-map shape-sphere chart.
- Review checklist (physics, code) — CPU quadtree types are f64; the patch is expanded on the CPU in f64 and narrowed once; the GPU's uniforms carry c and h and no x₀ or J_D; inspector integrates in f64. *Was:* "CPU quadtree types are f64; GPU uniforms are f32 c, h, x₀, J_D; inspector integrates in f64."
- `cargo xtask gate linear-decode --fit-slope` — the proposal fits the log-log slope across depths for an affine and a curve chart and states the tolerance about 2; recorded in decisions.md; proposal with its evidence in the PR, reviewer-checked; the human confirms the value at the M6 gate and it is recorded in `decisions.md`.
- `cargo xtask gate det-jd-links` — compare numeric |det J_D| against the sum of registry log-det Jacobians at sampled points, per link.

## Notes
- Calibration proposed: REQ-DEC-042 (slope tolerance about 2).
- PIT-10: the O(h²) agreement holds at fixed inputs; state the domain (decode only, not trajectory outcomes).
- RQ-99 ruled: R-113, option (a) — REQ-DEC-036 (x₀ and J_D by central differences) moved to M5 (TASK-M5-04); this task keeps the error-fit tests and the |det J_D| check.
- **The central-difference step** (physics review 5624781454 of PR #279, an observation): the corpus states none (REQ-DEC-049 refers to REQ-DEC-034's step rule, which gives no value). RQ-553's per-direction saturation test (REQ-GUI-012, TASK-M6-21) reads exact zeros of `J_D` and assumes the step is at least the quad's sample spacing; this task's physics review confirms the step it chooses meets that. *13 Nov 2026:* that test is replaced by the owner's slope condition on the dual or implicit slope, with no central difference, so this note no longer binds the step.
- **R-632 (27 Oct 2026, RQ-578):** test 11's distinguishability arm asserts the measured f32 GPU floor (REQ-DEC-051, TASK-M5-04), quoted with `|x₀|`, not depth 50; its fixtures use coordinates where the measured floor admits the depths they test. The O(h²) slope is unchanged. RQ-578 put no hold on this task.
- **R-633 (28 Oct 2026, RQ-600 (a)):** the step is written: deep_zoom §2's `J_D` step rule, `h_k = ε^{1/3}·max(1, |x_k|)` in f64, divided by the step actually taken. It answers the physics review's observation above: this task's physics review confirms that RQ-553's per-direction saturation test holds with that step, and that test 11's `O(h²)` fit runs over depths where the linearisation error, not `J_D`'s own truncation error (of order `ε^{2/3}` relative), dominates (applied per R-369).
- *11 Nov 2026 (the re-plan's § A.1, CHANGE, and § B.6 item 21; R-926, R-935):* it is the one-cell forward table (R-926 item 11); REQ-DEC-034 is brought into line with R-935 (under RQ-758 (a)): `J_D` is the map's exact or implicit slopes, which TASK-M2-88 builds, central differences only the check. Where a line above has `J_D` by central differences, read the requirement as it now is.
- *12 Nov 2026 (R-926 item 5; the chart audit's F9):* the lines that have the GPU form `x₀ + J_D·δ` (the title's "x₀ + J_D·δ on the GPU", the Goal's "the GPU evaluates `x = x₀ + J_D·δ` in f32", Deliverables' `crates/kernel/src/decode/linear.rs` and the Acceptance's review line (:35)) are *Was*; where the expansion runs is RQ-797's, and this file is rewritten from its answer.
- *12 Nov 2026 (the chart audit's F10; R-649):* a measurement note: M-S, entered in Deliverables, is O8's home. The arm under the option of RQ-797 that the owner chooses runs; the note goes in now, and moves with RQ-797's answer if the expansion leaves this task.
- *13 Nov 2026 (R-989, RQ-797 Q1 (a)):* the 12 Nov note's lines are rewritten from the answer, each with its *Was*: the title, the Goal, the Deliverables' expansion (now on the CPU) and the Acceptance's review line. The expansion stays in this task, so M-S stays here and runs its (a) arm, the CPU expansion, as the 12 Nov note has it; the upload measurement is added beside it. `plan/tasks.yaml` carries the new title. *Was (title):* "The linearised decoder: x₀ and J_D in f64 on the CPU, x₀ + J_D·δ on the GPU".
