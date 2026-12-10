# TASK-M6-08 — The decoder switchover and AT_F32_FLOOR: DECODE_MODE, collapse detection, the linear-path uniform

- **Milestone:** M6
- **Depends on:** TASK-M6-01, TASK-M6-02, TASK-M6-07, TASK-M5-27
- **Reviewers:** code, qa, physics, perf
- **Pitfalls:** PIT-9
- **Size:** ~430 lines

## Goal
The scheduler switches a quad to the linearised decoder (`QuadRequest` `DECODE_MODE`) once `quad.collapsed` is set — the full decoder's adjacent samples give bitwise-identical ICs — or at depth `ℓ_switch = 20` (lowering's `SWITCH`), whichever comes first; refinement continues. The same symptom on the linear path fires `AT_F32_FLOOR`, a terminal stop cached as a quad fact. No `x₀` or `J_D` reaches the integrator: the CPU expands the patch and the GPU reads records. Past `ℓ_switch` a quad takes the patch only where the admission check admits it, and is exact per sample elsewhere. Decode mode is a per-quad workgroup-uniform flag, not a baked variant, unless the occupancy benchmark says otherwise.

## References
- `docs/contracts/principia_scheduler_contract.md` § "Part 4 — Terminal vs refinable, tied to the two floors"
- `docs/design/principia_deep_zoom.md` § "2. Linearised decoder — IC precision"
- `docs/design/principia_deep_zoom.md` § "4. Sliding depth bound"
- `docs/contracts/principia_lowering_contract.md` § "Part 5 — The resolution function (the "switch", concretely)"
- `docs/contracts/principia_scheduler_contract.md` § "`QuadRequest.flags`"
- `docs/contracts/principia_lowering_contract.md` § "Compute side"

## Deliverables
- `crates/engine/src/deep/switchover.rs`: bitwise IC comparison of adjacent samples (not the energy-drift diagnostic), `quad.collapsed`, the `ℓ_switch = 20` bound shared with lowering's `SWITCH` constant, the switch/stop response keyed off `DECODE_MODE`.
- `crates/engine/src/dispatch/linear_uniform.rs`: the linear-path bind group with the `x₀`/`J_D` uniform; `QuadRequest` unchanged (no `x₀`/`J_D` fields).
- `crates/kernel`: a workgroup-uniform branch on `DECODE_MODE` between full and linear decode.
- Events `DECODE_SWITCHOVER` and `AT_F32_FLOOR` emitted to the scheduler's event stream (consumed by TASK-M6-21).
- `cargo xtask bench decode-mode-occupancy` (two-path branch vs baked linear variant).
- `collapse_flags_dump` (`#[ignore]`, `crates/engine`): `quad.collapsed` over the same quads of one real zoom through the switchover, written per backend, for the NVIDIA run in Notes.

## Acceptance tests
- `cargo test -p engine collapse_triggers_switchover` — force bitwise-identical adjacent ICs on the full decoder (depth ~22, and at shallow depth with tiny q₁,q₂); assert DECODE_MODE flips to the linearised path and the quad keeps splitting.
- `cargo test -p engine switchover_trigger` — quads at depth 20/21 with distinct adjacent ICs carry FULL/LIN; a shallow tiny-q quad whose adjacent ICs are bitwise identical switches early; collapse is detected by bitwise IC comparison, not by the energy-drift diagnostic; lowering's SWITCH constant equals ℓ_switch.
- `cargo test -p engine at_f32_floor_terminal` — force collapse with DECODE_MODE = 1: the quad is marked terminal (AT_F32_FLOOR) and never re-queued; the same symptom with DECODE_MODE = 0 switches instead; a non-collapsed quad at depth 21 decodes linearised and at depth 15 decodes full; a band quad at `10⁴·ê_k` on the latent chart switches and keeps refining along its unsaturated axis to the screen floor, never stopped at `AT_F32_FLOOR` above it (control: a collapse judged over both axes together stops it and fails), and a quad saturated along both in-plane axes stops (control: a rule that never stops it fails).
- `cargo test -p engine no_patch_uniform` — the QuadRequest struct and every bind group of the integrator's entry carry no x₀ or J_D; a patched quad's records are the CPU's narrowed f64 expansion; control: a bind group that binds x₀ or J_D fails.
- `cargo xtask gate patch-admission` — M-K: on the `(L_z, E)` chart at depths 21 to 30, `N = 16`, the straddling, away and indefinite sets of 512 quads each, under the fixture rule; PASS: on every admitted quad, in-binade, crossing and binade-drop alike, no sample differs in tag, branch or sheet; on every admitted quad on which, for each component, every sample and every checked point lie in one binade, no component differs by more than one f32 ulp of its own value; admitted quads on which a component crosses zero, or drops a binade without crossing zero, or whose checked points span two binades, judged per sample, each in its own f32 ulp, under this task's definition of the zero-crossing value; the share sent to exact reported; positive controls (i) to (iii), control (i) planted in an in-binade quad and in a crossing quad, (iv), a planted zero-crossing quad that passes at the checked points' own ulp but exceeds the smallest sample's ulp rejected, and (v), a planted binade-drop quad that passes at the checked points' own ulp but exceeds the smallest sample's ulp rejected, any failing voiding the run. Reported apart, a measurement and never a gate: the admitted binade-drop quads, each with its worst difference in each sample's own f32 ulp, and the extra share of quads sent to exact by comparing at the smallest sample's ulp rather than the checked points' own, with its cost in exact evaluations.
- Review checklist (physics) — deep zoom §2 defines the value at which a zero-crossing component is compared and the crossing test, and how the quad's smallest sample magnitude is found for a component whose samples drop a binade below the checked points' without crossing zero, or whose checked points span two binades, with the argument that every sample of an admitted crossing or binade-drop quad is within one f32 ulp of its own exact value (by the 5/4 bound on the square, x₀ the exact centre value); M-K's zero-crossing control (iv) and binade-drop control (v) pass under it; a reading of the crossing value as the continuum zero goes to REVIEW_QUEUE instead.
- `cargo xtask bench decode-mode-occupancy` — measure deep-quad occupancy/register pressure with the two-path branch vs a baked linearised variant; record the result.
- `cargo xtask gate linear-decode-switchover` — at the switchover depth, linear vs full decode agree to O(h²) (the check at the actual switchover depth; M5 verified it over a depth sweep).
- `cargo test -p engine past_switch_routing` — routing: quads at depths 21 and 30 with distinct adjacent ICs (no collapse) are dispatched with DECODE_MODE = LIN and their sample positions come from c and δ only; a quad forced onto the full path at depth 21 fails the check; a quad at depth 20 or shallower may take the full path.

## Notes
- Which `Decision` variant records `AT_F32_FLOOR` (and which the integration floor) is not stated by refinement_policy §6 — `Collapsed` reads as the candidate but is not named for it; see Gaps.
- If the benchmark shows the dead full-decode path hurts deep-quad occupancy, decode mode becomes a baked variant; that is recorded in the PR, not decided by the implementer.
- `x₀` and `J_D` are built at M5 (TASK-M5-04); the switchover stays here.
- The check of linear against full decode at the actual switchover depth is this task's; M5 verified it over a depth sweep (TASK-M5-04).
- Beyond ℓ_switch "no banding" holds through the per-quad local coordinates. TASK-M5-04 builds that path; this task, which builds `DECODE_MODE`'s switchover, checks that every quad past ℓ_switch is routed onto it.
- In a repeat the zoom is on the canonical quad, and far from the root the f32 centre is taken relative to the root cell's own origin; TASK-M8-57 builds that on this task's path.
- collapse is judged per in-plane axis: a saturated axis, its samples identical, is genuinely flat and does not count, so a band quad keeps refining along its unsaturated axis to the screen floor, and a quad stops at `AT_F32_FLOOR` only when every axis along which the field varies has collapsed; the switchover is unchanged; the readout's naming of the saturated axis is TASK-M8-57's.
- On the f32 GPU path the linear path's collapse, where `AT_F32_FLOOR` fires, is at the measured floor (TASK-M5-04), quoted with `|x₀|`, not ~depth 50. `past_switch_routing`'s quads at depths 21 and 30 with distinct adjacent ICs, and every fixture here that needs distinct ICs past the switchover, use coordinates where the measured floor admits them.
- the bitwise agreement `DECODE_SWITCHOVER` reads must be tested on NVIDIA specifically (`docs/contracts/principia_scheduler_contract.md` Part 4). The run: `collapse_flags_dump` (`#[ignore]`, this task's), `quad.collapsed` over the same quads of one real zoom through the switchover, on `PRIN_GPU_BACKEND=vulkan` on the RTX, compared with Metal and lavapipe; the forced-collapse tests above can't show it, since they force the bits. It is a named measurement and blocks nothing; bitwise switchover on CI backends stays blocking, and the acceptance tests above are that. It is a Note, not an acceptance line, because a PR shows every acceptance command before it merges.
- The switch is the CPU's choice, per quad, of exact evaluation or the one-cell patch expanded on the CPU in f64 and narrowed once; collapse and `AT_F32_FLOOR` are read on the CPU from the narrowed records, with nothing read back. This task builds the admission check that decides which quads past `ℓ_switch` take the patch, and runs M-K.
- Per-axis "saturated" is the slope condition on the dual or implicit slope, with pairs about a flagged fold excluded.
- The zero-crossing value and its test are a definition this task writes.
- "Within one f32 step" holds for every admitted pixel, so a component whose samples drop a binade below the checked points' without crossing zero, or whose checked points span two binades, is compared at the f32 ulp of the quad's smallest sample magnitude; how that magnitude is found joins the zero-crossing definition above. M-K judges those quads per sample with control (v), and reports them apart with the extra share sent to exact and its cost, a measurement, not a gate. More quads go exact, and the CPU's bits change on them.
- On a tier-3 map an equal pair is the f64 floor, never saturation, so the per-axis stop reads it as the floor there.
