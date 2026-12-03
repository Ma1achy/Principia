# TASK-M9-39 — The softened force law: Plummer softening, built after the core build, and the refusal of ε ≠ 0 lifted

- **Milestone:** M9
- **Depends on:** TASK-M3-01, TASK-M3-05, TASK-M3-06, TASK-M4-03, TASK-M4-06, TASK-M4-04, TASK-M4-13, TASK-M2-12, TASK-M2-25, TASK-M3-12, TASK-M3-22, TASK-M7-35, TASK-M7-39, TASK-M2-17, TASK-M8-16
- **Reviewers:** code, qa, physics, perf, gui
- **Pitfalls:** PIT-9
- **Size:** ~950 lines

## Goal
`epsilon` is carried, tagged and refused (TASK-M3-06); this task gives it its force law: `V = −Σ mᵢmⱼ/√(r² + ε²)`, the force its negative gradient, with `ε` canonical, a fraction of the initial hyperradius `R` fixed at `t = 0` and never co-moving, recorded in every output header like `r_coll`, and energy and drift defined under the softened potential. Scheduled late, after the core build. What the softened potential reaches: the collision test stays geometric, the regularised occupants refuse `ε ≠ 0`, Chazy's `E`, the escape test's and the ionisation gate's pair energies and the decode's `V₀` are softened, a view refuses `ε ≠ 0` with any `Some(E*)`, and the substep law stays geometric.

## References
- `docs/contracts/principia_integrator_contract.md` § "Part 7 — Detectors as the `SimState` producer"
- `docs/contracts/principia_integrator_contract.md` § "Part 3 — Parameter ownership (who owns what)"
- `docs/design/principia_dd_generation_root.md` § "Open"
- `docs/design/principia_dd_decoder.md` § "3.6 ICDescriptor derived quantities (decode-time, pre-integration)"
- `docs/design/principia_dd_decoder.md` § "3.7 Energy normalisation (optional; keep-or-drop is decision B9)"
- `docs/design/principia_chart_reference.md` § "0.6 Energy normalisation — optional, and forbidden on some charts"
- `docs/contracts/principia_parity_contract.md` § "Tier L — exact, no tolerance (the bulk of the suite)"
- `docs/contracts/principia_parity_contract.md` § "Tier N — tight numerical (checkable because nothing amplifies)"
- `docs/contracts/principia_parity_contract.md` § "Tier B — integer-exact *given the same branch decisions* (integer & packed fields)"
- `docs/contracts/principia_integrator_contract.md` § "Part 4 — Determinism, and the substep as the subtle seam"
- `docs/design/principia_dd_chazy_final_motion.md` § "3.1 Inputs and definitions"
- `docs/design/principia_dd_integrator.md` § "3.6 Detectors (per `STEP`, on the projected state)"
- `docs/design/principia_chart_reference.md` § "2.1 Feasibility, and the warp that makes every pixel valid"
- `docs/design/principia_dd_encode.md` § "3.1 Forward ↔ inverse pairing table — closures verified"
- `docs/contracts/principia_inverse_encode_contract.md` § "Chart-aware validation"
- `docs/contracts/principia_render_contract.md` § "Cross-check views (the seams)"
- `docs/design/principia_debug_tooling_plan.md` § "G. Cross-check views (certify a *seam*, not a field — integration tests with a display)"

## Deliverables
- `crates/kernel/src/physics/pairs.rs`, `force.rs` and `energy.rs` — the softened force and potential, one `r² + ε²` shared by both, for `f32` and `f64`.
- The canonical `ε`, the sim-key value, read as given: `R₀ = √(I₀/M) = 1` in the gauge, so it is the fraction and the length, and it is never recomputed from the state; no co-moving option exists.
- `crates/engine/src/dispatch/validate.rs` — the refusal of `ε ≠ 0` lifted for finite `ε` in the range this task calibrates; NaN, ±∞ and negative `ε` stay refused.
- The softened kernel on the GPU, f32, through the baked variants (TASK-M4-06), `ε` in `SimUniforms`, the FTLE shadow included, with its per-step and per-decode comparison against the f64 CPU in `crates/validation`.
- `ε` in every output header beside `r_coll`.
- The range of `ε`'s calibration proposal, its ends with their evidence.
- The `(L_z, E)` chart at `ε ≠ 0`: axis, feasible set, warp and `K*` read the Newtonian `U`, so a pixel's start doesn't depend on `ε`; the axis labelled as Newtonian energy whenever softening is on, and the softened energy beside it in the Inspector.
- The Newtonian `U` separated from `V₀` where they are one call today: `potential` in `crates/kernel/src/chart/energy.rs` ("the descriptor's `V_0`"), and the encode's reads in `crates/kernel/src/encode/by_kind.rs`, `Invariants` and the `descriptor::potential` passed to `C::kinetic`, so the chart's encode is the inverse of its decode at `ε ≠ 0`.
- The invariant-chart gradient's Newtonian read at `ε ≠ 0`. The payload has no such field and the stored `E_0` is softened, so the read comes from the decode; the gate's `ε ≠ 0` arm runs under the warp on a chart tilted into a shape or mass control, its check per pixel.
- Chazy's `pair_kup` and `out_kup` at `ε ≠ 0`, on the CPU and the GPU: both potentials soften, the separations, `v_r` and the kinetic terms geometric.
- What the softened potential reaches: the collision test unchanged on geometric `r`; dispatch refusing `ε ≠ 0` on a regularised occupant, with a typed reason; the Chazy classifier's `E` the softened `E_0`; `E_rel` and the ionisation gate's pairwise energies with `√(d² + ε²)` in the potential term; the decode stage's and the fragment decode's `V₀` softened, `ε` their input, `virial_ratio` following, with no `−∞` select at `ε ≠ 0` ; the view-level refusal of `ε ≠ 0` with any `Some(E*)`; the substep law unchanged on geometric `d²` and `r_min`.
- The softened branch inputs in `crates/kernel/src/branch_inputs.rs`, TASK-M4-03's list: `E_rel > 0` and each ionisation-gate pair's energy `> 0` at `ε ≠ 0`, each entered with its written form and decided comparison-only, with no `sqrt` or `div` at the decision. Both sides are positive, so `E_rel > 0` is `|Δv|⁴·(d² + ε²) > 4·(M_pair + m_b)²`, and a gate pair's the same with `m_i + m_j`; each is built only from operations every IEEE backend rounds alike, with no intermediate that can be subnormal. The gate's third input, total `E > 0`, which is softened, reads the stored softened `E_0`, its sign decided once per trajectory at `t = 0`, TASK-M4-03's enumerated exception.

## Acceptance tests
- `cargo test -p kernel softened_force` — the force equals the central difference of V at f64, for ε = 0, a small ε and an ε above the pair distance; ε = 0 is bit-identical to the Newtonian force and energy; ε is bitwise the sim-key value at every step and on every sample, along a run in which R changes; a softened leapfrog's drift under the softened V converges with step size; at ε ≠ 0 the decode stage's E₀ agrees with the kernel's E₀ under the softened V, the descriptor's V₀ softened; controls: E read with the Newtonian V at ε ≠ 0 fails that drift bound, an E₀ read with the Newtonian V at ε ≠ 0 fails that agreement, and an ε recomputed from the state or from R(t) fails the bitwise check.
- `cargo test -p validation softened_gpu_parity` — on gpu-metal and on gpu-lavapipe, each its own run, per step and per decode, both pipelines fed the same input: with ε ≠ 0 each comparison, the FTLE shadow's included, is within its Tier-N tolerance of the f64 CPU; at ε = 0 the GPU output is the same bits as the Newtonian kernel's; control: a GPU build whose force drops ε fails.
- `cargo test -p engine softened_dispatch` — every output header of a run carries ε beside r_coll, equal to the dispatched value's bits; an ε > 0 run is tagged and refused pooling with ε = 0; finite ε at each end of the range dispatches, and just outside it, negative ε, NaN and ±∞ are refused with the typed reason; ε = 0 dispatches untagged at any calibrated range; control: a header writer dropping ε fails.
- `cargo test -p kernel softened_reach` — at ε ≠ 0: a pair closing below r_coll collides at the geometric distance; E_rel and the ionisation gate's pair energies use √(d² + ε²) in the potential term and equal the written formulas bit for bit at ε = 0; the Chazy classifier reads the softened E_0; the substep bucket of a state is the same at ε = 0 and ε ≠ 0; controls: a collision test on √(r² + ε²) misses a geometric collision, and an E_rel left Newtonian at ε ≠ 0 differs from the softened one on a close pair.
- `cargo test -p kernel softened_decode` — at ε ≠ 0 the decode stage's V₀ equals −Σ mᵢmⱼ/√(r² + ε²), finite at a zero pair separation, virial_ratio and E₀ = K₀ + V₀ following; at ε = 0 the −∞ select unchanged; control: a decode stage dropping ε fails.
- `cargo xtask gate decode-agreement` — its ε ≠ 0 arm, on gpu-metal, gpu-lavapipe and the CPU twin, each its own run: the generated fragment decode takes ε and forms V₀ = −Σ mᵢmⱼ/√(r² + ε²), finite at a zero pair separation, and the agreement preset compares there like any pixel, the zero-separation pixel included; at ε = 0 the gate and every check that colours a non-finite input as invalid unchanged; controls: a zero separation at ε ≠ 0 drawn invalid fails, and an ε dropped from the fragment decode fails the agreement.
- `cargo xtask gate e0-agreement` — its ε ≠ 0 arm, on the CPU, gpu-metal and gpu-lavapipe, each its own run: the energy-agreement view compares E_0 with the softened K_0 + V_0 within the calibrated E₀ agreement tolerance, the zero-separation pixel included, finite and not drawn invalid; at ε = 0 the gate and every check that colours a non-finite input as invalid unchanged; control: V_0 read Newtonian at ε ≠ 0 fails.
- `cargo test -p validation softened_tier_l` — stateless, on boundary states at ε ≠ 0 either side of E_rel = 0 and of each gate pair's energy = 0, identical inputs to CPU-f64, CPU-f32, gpu-metal and gpu-lavapipe, each backend its own run: the escape decision and the gate's pair decisions are identical; control: a form that takes √(d² + ε²) at the decision forks on the same inputs; either side of `E_0` = 0, the gate's decision may differ only within the calibrated width (a number of ulps of the larger of |K_0| and |V_0|), reported with its distance from 0.
- Physics reviewer, against `branch_inputs.rs`: E_rel and the gate's pair energies at ε ≠ 0 are enumerated, each in its written form, neither fed by a runtime `sqrt` or `div`; the list marks the gate's `E_0` sign as the exception.
- `cargo test -p engine softened_refusals` — dispatch refuses ε ≠ 0 on a regularised occupant, and a view with ε ≠ 0 and any Some(E*), Some(0) included, each with its typed reason; controls: an unregularised occupant at ε ≠ 0, and ε ≠ 0 with E* None, dispatch; a view on an (L_z, E) chart isn't refused at ε ≠ 0.
- `cargo test -p kernel softened_lz_e_chart` — at ε ≠ 0 each pixel of an (L_z, E) chart decodes to its ε = 0 bits, the axis reads the Newtonian energy, and entering a pixel's (L_z, E) returns that pixel's z; controls: U read as the softened V₀ fails, and an encode reading the softened V₀ misses the pixel.
- `cargo xtask gate invariant-gradient` — its ε ≠ 0 arm, under the warp on a chart tilted into a shape or mass control: the view reads the Newtonian energy from the decode, and at each pixel that energy minus the pixel's Newtonian U equals K(t) to f32 rounding; controls: a view reading the softened E_0 must fail, V_ε − U staying in that residual; a view subtracting the slice centre's U₀ in place of the pixel's U must fail, which only such a tilt can show.
- `cargo test -p kernel softened_chazy` — the two-body potentials soften at ε ≠ 0, and ε = 0 is bit-identical; control: a Newtonian U commits a different label.
- `cargo xtask gate chazy-parity` — its ε ≠ 0 arm: the f32 label against the f64 one, a differing sample within the band of a sign change of a two-body energy or a K/U band edge or failing, as at ε = 0.
- `cargo test -p gui softened_energy_axis` — the axis label and the Inspector's two energies, each with its control.
- Review checklist (physics reviewer) — the range of `ε`: the proposal measures what sets each end and states it, with its evidence; reviewer-checked, confirmed by the human and recorded in `decisions.md`.

## Notes
- Under the warp a tilt into a shape or mass control moves the axis with `U`, so the tilted arm is per pixel. *Was:* "on a tilted chart: the view reads the Newtonian energy from the decode, constant along L_z and monotone along E"; "the gate's `ε ≠ 0` arm runs tilted". The second control: physics review 5806035329, N4. *Was:* "control: a view reading the softened E_0 fails, V_ε − U staying in that residual, as it can't on an untilted chart, where V_ε − U is a constant offset, or on a momentum tilt, which moves neither U nor the offset".

- Lifting the refusal admits `ε ≠ 0` on the f32 GPU kernel, the tier the explorer runs on, and shared source does not certify a backend, so the GPU evidence and TASK-M4-06 are this task's.
- `softened_gpu_parity` holds each comparison to its Tier-N tolerance of the f64 CPU, the FTLE shadow's included, so TASK-M4-04 (the Tier-N comparison and its measured tolerances, on TASK-M4-02's shared-state harness) and TASK-M4-13 (the f32 FTLE shadow on the GPU) are dependencies; through them `softened_dispatch`'s `r_coll` record, TASK-M3-09's, is reached too.
- The escape test (TASK-M3-12), the energy-agreement view (TASK-M3-22), the fragment decode (TASK-M2-25), the chart-aware validation that refuses an energy target (TASK-M2-12) and the Chazy classifier (TASK-M7-35) are this task's to change, so they are dependencies. The classifier's pair and outer two-body energies soften at ε ≠ 0, and § 3.2's committed labels read them.
- `E_rel` and the gate's pair energies are branch inputs (integrator contract Part 4), so softening them adds to that enumeration, and `softened_reach` and `softened_gpu_parity` hold neither the branch's parity nor its form: the deliverable, `softened_tier_l` and TASK-M4-03 as a dependency follow.
- The fragment decode's and the energy-agreement view's `ε ≠ 0` sentences are held where those checks run, on both GPU backends, not by `cargo test -p kernel` and not by `softened_gpu_parity`, whose per-decode comparison is the compute decode.
- A build task, not a target: it is not scored, its tests block its own merge, and TASK-M9-37, the report, does not wait on it. It sits in M9 because `plan/MILESTONES.md` calls M0 to M8 the core build and no other milestone follows it.
- Calibrations proposed here (human confirmation with the M9 report if this task has landed by then, otherwise in the next batch after it lands, then recorded in decisions.md): the range of `ε`.
- Scheduled late; the early-merge test does not bring it forward.
- The Newtonian `U` reaches every axis that reads `U`: the lone, mixed and Chart-builder `E` axes and the virial ratio, each labelled, the softened value beside it in the Inspector, and on the virial ratio the Inspector shows the axis's disagreement with the stored `virial_ratio`.
