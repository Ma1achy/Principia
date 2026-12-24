# TASK-M6-08 — The decoder switchover and AT_F32_FLOOR: which starts come from a patch, and where f32 runs out

- **Milestone:** M6
- **Depends on:** TASK-M6-01, TASK-M6-02, TASK-M6-07, TASK-M5-27
- **Reviewers:** code, qa, physics, perf
- **Pitfalls:** PIT-9

## Goal
From level 20 a quad's starts come from its one-cell patch wherever that is the exact decode's start bit for bit, and from the decode elsewhere, so the switch is a matter of speed alone. A quad whose samples f32 no longer tells apart stops (`Decision::F32Floor`).

## References
- `docs/design/principia_deep_zoom.md` § "2. Linearised decoder — IC precision"
- `docs/design/principia_deep_zoom.md` § "4. Sliding depth bound"

## Deliverables
- `crates/engine/src/deep/switchover.rs`: `is_deep`, and `Patched`, the patch with a bound on each stored number it places.
- `crates/engine/src/field.rs`: `Marcher::start`, the one place a sample's start is chosen; the CPU's march, the GPU's slots, a kept march and a hovered trace read it.
- `crates/engine/src/deep/floor.rs`: the share of equal neighbours along each axis, `reached`, and `Floors`, which measures a quad once and gives the level a view under the floor is drawn at.
- `Decision::F32Floor` and `Held::F32Floor` in the adaptive tree.
- The switch's constants in the constants register and in the build's half of the quad key.
- The gate `patch-admission`.

No GPU uniform, `DECODE_MODE` branch or occupancy benchmark: the GPU reads finished records and runs neither decoder. No collapse trigger: the decode is f64 before and after the switch, so switching early changes no start.

## Acceptance tests
- `cargo test -p engine --lib deep::` — `past_switch_routing`, `a_patched_start_is_the_decodes_bits`, `a_wrong_patch_places_nothing_wrong`, `the_survey_marches_the_cpus_patched_starts`, `a_hovered_pixel_is_traced_from_its_own_start`, `an_inspected_pixel_starts_where_it_was_marched_from`, `a_quad_with_the_far_field_in_it_is_not_at_the_floor`, `the_f32_floor_is_every_axis_out_of_starts`, `at_f32_floor_terminal`.
- `cargo test -p gui a_zoom_past_the_f32_floor_asks_for_no_quads_under_it`.
- `cargo xtask gate patch-admission` — no start placed by a patch differs from its decode's on, beside or away from the `(L_z, E)` chart's edges and the shape sphere's centre, and away from them at most 1 sample in 20 is decoded.
- `cargo run --release -p engine --example deep_zoom` — the starts, the distinct ones, the share patched and the time, level by level; a measurement.

## Notes
- A repeat's far cells take the f32 centre from the root cell's own origin: TASK-M8-57 builds that on this path, and the readout that names a saturated axis.
- The precision warning's events are TASK-M6-21's.
- Left for the owner's PC: one zoom through the switch on `PRIN_GPU_BACKEND=vulkan` on the RTX, and on DX12.
