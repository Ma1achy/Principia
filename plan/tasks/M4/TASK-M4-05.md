# TASK-M4-05 — Flat-grid compute: in-kernel decode from chart uniforms, one workgroup per quad, an in-place march

- **Milestone:** M4
- **Depends on:** TASK-M4-01, TASK-M3-06, TASK-M3-15, TASK-M2-66, TASK-M2-87
- **Reviewers:** code, qa, physics, perf
- **Pitfalls:** none
- **Size:** ~480 lines

## Goal
deep_zoom layer 0's compute side: a flat grid of equal quads covering the view, each dispatched as one workgroup of N² threads (64 at N = 8), one thread per texel. The kernel takes the chart description (z₀, basis vectors, chart id + params) and `SimUniforms` as uniforms and, per sample, maps → z → decode → (m, r, p) → integrate in-kernel; there is no IC buffer and per-frame CPU work is a uniform write and a dispatch. The march updates each `SimState` in place, re-dispatch is gated on `is_finished`, the word buffer is a separable allocation, and dispatch hard-asserts the `total_substeps` bound.

## References
- `docs/design/principia_core_design.md` § "3. Kernel eats chart params, decodes in-kernel"
- `docs/design/principia_systems_architecture.md` § "5.5 THE DISPATCH SHAPE — one thread per texel, one dispatch per ensemble copy"
- `docs/design/principia_systems_architecture.md` § "The shape"
- `docs/design/principia_systems_architecture.md` § "Not doing: worker tiles"
- `docs/design/principia_dd_simstate_payload.md` § "7. Memory"
- `docs/contracts/principia_lowering_contract.md` § "Part 1 — What lowering is"
- `docs/contracts/principia_lowering_contract.md` § "Appendix — worked enumeration of the current chart set"
- `docs/design/principia_dd_simstate_payload.md` § "`sample_descriptor` (low 16 bits of `packed_a`) — 10 used, rest reserved"
- `docs/design/principia_dd_simstate_payload.md` § "8. Build-time settles (measure / specify once running)"
- `docs/design/principia_dd_simstate_payload.md` § "6. Accessors (illustrative of generated output; source is the Rust layout definition — emitted as Rust for the kernel/host and WGSL for the fragment side)"
- `docs/contracts/principia_render_contract.md` § "Unpack layer (generated, one accessor per named field)"
- `docs/design/principia_dd_generation_root.md` § "3.3a The word buffer — a parallel cold buffer"
- `docs/design/principia_deep_zoom.md` § "3. Three-layer quadtree"

## Deliverables
- `crates/engine/src/flat_grid.rs`: the layer-0 grid (quad list at one depth, per-quad uniforms `c, h`), `SimState` / word buffer allocation, dispatch of one workgroup per quad.
- `crates/kernel`: the survey entry point — workgroup size N², per-thread map → z → decode → wrapper; workgroup shared memory holds reduction accumulators only.
- Dispatch guards: `horizon_steps × N_max ≤ 2³²−1` hard assert; re-dispatch gated on `sd_is_finished`.
- Word buffer as its own allocation, bound only when symbolic features are on.
- When this march writes the references `E_0` and `Lz_0` (GPU-computed), the drift views' and field ramps' neutral band switches to the GPU-reference `k'`, 22 for the energy and 6 for `L_z` (`drift.wgsl`'s `DBG_DRIFT_BAND_E` and `DBG_DRIFT_BAND_LZ`, `render::present::{DRIFT_BAND_E, DRIFT_BAND_LZ}`; render contract Part 5, "The neutral band"), with a test that a fresh sample on a GPU-written reference reads exactly neutral in the three drift views and through a field ramp on each drift. TASK-M3-70 built the CPU reference's `k'`, 15 and 5.

## Acceptance tests
- `cargo test -p engine dispatch_shape` — shader reflection: workgroup size N²; shared-memory size independent of E; the kernel has no loop over ensemble copies — each copy is the same kernel dispatched again with `copy_index` a uniform; the resolve pass is dispatched after the E+1 copy dispatches and is the only writer of the footprint resolve and QuadReduction.
- Perf reviewer: no `k` (texels-per-thread) parameter exists in the dispatch configuration.
- `cargo test -p engine per_frame_uniform_write` plus code review — per-frame CPU work is a uniform write and dispatch, independent of grid size.
- `cargo test -p kernel discipline_lint` (extended) plus code review — the integrator entry's source, and everything it calls, contains no chart map, no link and no decode call, and its starting states are read from the record buffer of the record contract; control: an integrator entry that calls the decode fails the lint.
- Code reviewer: no ping-pong `SimState` copy exists; the march writes each sample's own slot in place.
- `cargo test -p kernel discipline_lint` (extended) plus physics review — kernel source has no runtime switch on axis-kind / link / occupant enums, except the workgroup-uniform decode-mode branch.
- `cargo test -p engine horizon_substep_bound` — a config violating `horizon_steps × N_max ≤ 2³²−1` fails the assertion at dispatch.
- `cargo test -p engine finished_gate` — a `sim_failed` sample is not re-dispatched; the predicate truth table for codes 0–7 (`is_resolved_outcome` ≤ 2, `is_running` = 3, `is_failed` ≥ 4 incl. reserved 6–7).
- `cargo test -p engine word_buffer_separable` — symbolic features disabled: word buffer freed, `SimState` allocation and contents unchanged.

## Notes
- With the word buffer bound, the survey entry runs the wrapper through `integrate_word` (TASK-M3-16), so detection runs at every accepted substep; with symbolic features off, through `integrate`.
- Each ensemble copy is the same kernel dispatched again with `copy_index` a uniform. This task builds the per-copy dispatch shape; the copy offsets and the (E+1) dispatches are TASK-M4-06's.
- The across-copy reduction lives in its own resolve pass, dispatched after all E+1 copy dispatches for a quad complete, reading their SimState slices and writing the footprint resolve and the QuadReduction fields. This task dispatches that pass; the reductions it computes are M5's (TASK-M5-17, TASK-M5-18).
- **The fresh-sample check on a GPU-computed reference (render contract Part 5, "The neutral band"):** `drift_view_neutral_fresh_sample_renders_exactly_neutral` takes its references from the CPU read side, as no GPU kernel writes real samples before this task. This task's PR repeats the check on samples this march wrote, with the band's GPU-reference domain: `k_E = 34·K/|E_0| + 22` and `k_L = 6·S/|Lz_0|` at most 128, so `K/|E_0|` up to 3.1 and `S/|Lz_0|` up to 21.3.
- The integrator entry reads records and never decodes, and this task reads TASK-M2-87's records and depends on it. Where the title, the Goal, the Deliverables and the decode-mode acceptance line above still speak of an in-kernel decode, the record reading supersedes them until this file is rewritten from TASK-M2-87's contract.
- The `discipline_lint` acceptance line above is the check that the entry this task builds holds no chart code and never decodes; no interpreter runs on the GPU.
- The CPU expands the one-cell patch, each sample's `x₀ + J_D·δ` formed in f64 and narrowed once into its record; the GPU reads only records, and no `x₀` or `J_D` is uploaded for the integrator.
- Exception: recreating a record written before the switch decodes through today's f32 decode, on the CPU, so the switch to records keeps that decode as product code for recreation (TASK-M7-45); the GPU still only integrates records.
