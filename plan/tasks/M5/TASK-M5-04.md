# TASK-M5-04 — QuadRequest: flags, per-quad uniforms and quad-local sample positions

- **Milestone:** M5
- **Depends on:** TASK-M5-03
- **Reviewers:** code, qa, physics
- **Pitfalls:** PIT-9
- **Size:** ~480 lines

## Goal
The per-quad dispatch request exists: `QuadRequest` carries the quad's centre and half-width (f64 on the CPU,
passed as f32) and the bit-packed `flags` word exactly per scheduler Part 5's table (bits 6–7 reserved, the bring-up
mode a baked variant, never a flag bit). The kernel computes sample positions as `u = centre + half·(2t − 1)`,
`t = (i + 0.5)/N`, never from min/max bounds; no `x₀` or `J_D` is uploaded for the integrator: past the switch the CPU expands each patched sample's `x₀ + J_D·δ` in f64 and narrows it once into its record. The CPU computes `x₀ = D(c_u, c_v)` and `J_D` by central differences in f64 per deep quad (deep_zoom §2), so the GPU never runs the nonlinear decode pipeline on those quads.

## References
- `docs/contracts/principia_scheduler_contract.md` § "`QuadRequest.flags`"
- `docs/design/principia_deep_zoom.md` § "1. Quad-local coordinates — UV precision"
- `docs/design/principia_deep_zoom.md` § "The precision split (the CPU/GPU seam, decode side)"
- `docs/contracts/principia_canonical_spec.md` § "6. Memory & deployment model *(authoritative: `memory_tiers`, `caching_contract`, `deep_zoom`, `systems_architecture`)*"
- `docs/design/principia_systems_architecture.md` § "3. The membrane — the deployment view (demoted, not diminished)"
- `docs/contracts/principia_render_contract.md` § "Part 8 — Errata against the older design docs"
- `docs/contracts/principia_lowering_contract.md` § "Compute side"
- `docs/design/principia_deep_zoom.md` § "2. Linearised decoder — IC precision"
- `docs/design/principia_deep_zoom.md` § "4. Sliding depth bound"
- `docs/contracts/principia_scheduler_contract.md` § "Part 4 — Terminal vs refinable, tied to the two floors"
- `docs/contracts/principia_scheduler_contract.md` § "The absolute floor is emergent"

## Deliverables
- `crates/engine/src/contract/quad_request.rs`: `QuadRequest`, `QuadFlags` constants; the WGSL constants generated from
  the same table.
- `crates/kernel/src/quad_local.rs`: sample position from (c, h, i, N).
- `crates/engine/src/dispatch/request.rs`: building requests from the quadtree (f64 → f32 at the seam).
- `crates/engine/src/deep/linearise.rs`: f64 `x₀`, `J_D` by central differences of the chart→IC composite (reusing the shared decoder's f64 instantiation), with deep_zoom §2's step rule, `h_k = ε^{1/3}·max(1, |x_k|)` along `u` and `v`, divided by the step actually taken.
- `cargo xtask gate linear-decode-depth`: linear vs full decode across a depth sweep.
- `cargo xtask gate linear-decode-floor` and its `--propose`: the f32 GPU path's distinguishable depth on the linear path, as integrated, at stated coordinate magnitudes `|x₀|`.
- `fixtures/gates/quad-local-uv/`: depth-30 quads; `cargo xtask gate quad-local-uv`.
- `fixtures/gates/quad-local-banding/`: quads at depths 21 and 30, past ℓ_switch; `cargo xtask gate quad-local-banding`.
- `crates/render/tests/uv_preset_quad_local.rs`: the UV preset's quad-local reconstruction past ℓ_switch.

## Acceptance tests
- `cargo xtask gate quad-local-uv` — at depth 30, the N samples of a quad decode to N distinct f32 positions matching the f64 reference within one f32 ulp of h; min/max bounds are not read by the kernel.
- `cargo test -p engine quad_request_flags` — CPU and WGSL flag constants match the table; bits 6–7 unused by any code path.
- `cargo test -p engine patch_expanded_on_cpu` — a patched quad's records equal, component by component, the correctly rounded f64 sum `x₀ + J_D·δ` (within half an f32 ulp); the per-quad uniforms carry c and h and no x₀ or J_D; the kernel forms no `x₀ + J_D·δ`; control: records formed by an f32 sum fail at a fixture where the two differ.
- `cargo xtask gate linear-decode-depth` — x₀ and J_D computed in f64 on the CPU by central differences; over a depth sweep, linear vs full decode agree to O(h²) (the check at the switchover depth is TASK-M6-08's); the linear path distinguishes adjacent samples to the measured floor of the narrowed records, quoted with |x₀|, at fixture coordinates where that floor admits the depths swept; the GPU runs neither the nonlinear decode nor the patch on a patched quad, the CPU expanding it in f64.
- `cargo xtask gate linear-decode-floor` — at each stated |x₀|, one of order 1 at least, a depth sweep past ℓ_switch on the patch, each sample's narrowed record, the IC its f32 integration starts from, compared bitwise with its neighbours' on the CPU, the first collapsing depth reported per |x₀| beside the exact evaluation's, and beside it the first depth at which any component, along each in-plane axis, fails the banding criterion's 1/16 step; controls: a pair of adjacent samples forced bitwise-identical at a chosen depth is reported collapsed at that depth, and a measurement that compares the f64 sums before narrowing in place of the narrowed records misses it and fails.
- `cargo xtask gate linear-decode-floor --propose` — the floor proposed per stated |x₀|, with the depth sweep as its evidence; reviewer-checked, the human confirms it at the M5 gate and it is recorded in `decisions.md` (a calibration).
- `cargo xtask gate quad-local-banding` — at depths 21 and 30, past ℓ_switch, the N samples' quad-local offsets δ (f32, from the per-quad uniforms) step by 2h/N within the banding criterion and c (f64) + δ matches the f64 reference positions; the linear-mode (DECODE_MODE = LIN) kernel path forms no absolute f32 u; a negative fixture that sums c + δ into an absolute f32 u fails the criterion. That every quad past ℓ_switch is on this path is TASK-M6-08's.
- `cargo test -p render uv_preset_quad_local_past_l_switch` — at depths 21 and 30, the UV preset's quad-local reconstruction from `ctx.quad.centre` and `δ = ctx.quad.half_width·(2·ctx.quad.uv − 1)`, fed this task's per-quad uniforms, passes the banding criterion on its δ deltas, and a negative fixture reading the absolute `ctx.chart.slice_uv` fails it.

## Notes
- The flag-constant test compares the CPU and WGSL tables bit by bit and must fail on a single swapped bit
  (pitfalls §9: a check whose output set cannot include the failure tells nothing).
- `x₀` and `J_D` (central differences, CPU f64) are computed here, so they are filled by the real computation, not fixture values. The switchover and the error-fit tests stay in M6 (TASK-M6-07, TASK-M6-08).
- At M5 the computation is verified over a depth sweep; the check at the actual switchover depth is TASK-M6-08's.
- "No banding" holds with absolute coordinates only up to ℓ_switch; past it, this task's per-quad local coordinates
  carry it, in the kernel and in the UV preset: this task builds the per-quad uniforms, the quad-local sample positions
  and the depth-30 gate. Routing every quad past ℓ_switch onto that path is TASK-M6-08's, since `DECODE_MODE`'s
  switchover is built there. The position is `u = centre + half·(2t − 1)`; past ℓ_switch it is carried as (c, δ) and
  never summed into an absolute f32 u, which bands from about ℓ = 19 near u ≈ 0.6. The depth-30 gate alone would not
  show it, since near the origin (the k = 0 quad at any N; for N = 8, any u below 2^−10) the absolute sum is exact.
  The banding criterion's bound is the one the human confirms at the M1 gate; N is a power of two.
- On the f32 GPU path `x₀ + J_D·δ` is an absolute f32 number of order `|x₀|` that the f32 integrator starts from, so the linear path's floor is the measured value, quoted with `|x₀|` (deep zoom §1, §2), not depth 50. This task measures it and proposes it as a calibration, and `linear-decode-depth` asserts it; its fixtures use coordinates where the measured floor admits the depths they test. The coordinate magnitudes are this task's choice, at least one with `|x₀|` of order 1, checked by the physics reviewer. The linear path stays, for speed and the f64-anchored decode; a floor near ~50 needs an f64 sum and integration, on the CPU or under the precision ladder after M3.
- `J_D`'s step is the encode contract's, written into deep_zoom §2; a secant at the quad's half-width is rejected.
- The quad goes with its forward table, and `DECODE_MODE` means grid or one-cell patch. `J_D` is the map's exact or implicit slopes, which TASK-M2-88 builds, central differences only the check.
- The patch is expanded on the CPU in f64 and narrowed once; the GPU reads records only, and nothing is read back to find the floor. `crates/engine/src/deep/linearise.rs` keeps `x₀` and `J_D` on the CPU; the expansion itself is TASK-M6-07's.
- The strict bitwise test stays. The gate reports, beside each first collapsing depth, the first depth at which a component steps by the banding criterion. If that gap exceeds one level at any stated `|x₀|` on the first slice's charts, those numbers go to the owner and nothing is changed meanwhile.
