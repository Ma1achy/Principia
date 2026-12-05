# TASK-M2-63 — Save view as chart on curved views, the pivot record at a centred pin, and tilts into the held ν₀, L_z and K, in the engine

- **Milestone:** M2
- **Depends on:** TASK-M2-61, TASK-M2-36, TASK-M2-37, TASK-M2-38, TASK-M2-40, TASK-M2-52
- **Reviewers:** code, qa, physics
- **Pitfalls:** none
- **Size:** ~350 lines, the tests included

## Goal
Save view as chart on a curved view, and the pivot record at a centred pin, built in the engine through the chart-path object's Save view family, so the path object does not wait on the GUI tasks. With them, the tilt into the held `ν₀`, `L_z` and `K`: its slider span is set in render_gui_spec § G2 and chart_reference § 4.5, and the `K_max` and `γ_K` of `Φ_θ,L_z`'s held-`K` warp are this task's calibration.

## References
- `docs/gui/principia_render_gui_spec.md` § "G2. Explore — the everyday view (`01_main.png`)"
- `docs/contracts/principia_chart_decoder_contract.md` § "Tilt (basis edit)"
- `docs/design/principia_chart_reference.md` § "4.5 The Burrau-family chart maps"
- `docs/design/principia_chart_reference.md` § "2.1 Feasibility, and the warp that makes every pixel valid"

## Deliverables
- `crates/engine`: Save view as chart for curved views (parent chart, slice centre, tilt with angles, targets and map), reopening bitwise, a tilt into the saved target composing `R·R′`.
- The pivot record in a curved chart's view, stored as the pinned state and the pin's screen position, the kernel tilt gaining the pivot's origin and offset.
- The tilt into the held `ν₀`, `L_z` and `K`, its span as render_gui_spec § G2 and chart_reference § 4.5 define it.
- The calibration proposal for `Φ_θ,L_z`'s held-`K` `K_max` and `γ_K`, its criterion written first, set by measurement.

## Acceptance tests
- `cargo test -p engine saved_curved_view` — a shape-sphere view tilted into a mass logit saved and reopened at zero tilt: the sim key equal and every pixel's decode bit for bit; a 20° tilt into its saved target decodes as R·R′ applied to (u, v, 0), to 1 ulp; controls: a saved curved chart that drops the slice centre differs, a tilt into the saved target decoded as the offsets added fails.
- `cargo test -p engine curved_pivot` — on a tilted and zoomed curved chart locked at its centre, the pinned pixel decodes the pinned state after each tilt and zoom about it; the record holds the pinned state and the pin's screen position, d0 equal to zero by value on this never-pinned-off-centre view; controls: the pivot stored as chart coordinates fails.
- Review: the proposal states K_max and γ_K for Φ_θ,L_z's held K, with t₀ at the calibrated K and the share of a default tilted view's pixels each value moves; physics review.
- Review: DEFINITION: the spans written into § G2 and § 4.5, approved by the physics reviewer; backed by cargo test -p engine held_span_tilt, its predicates written before any run: at a single 90° tilt in the zoom-1 window the tilted axis's hidden values equal the sibling axis's at the same u, to rounding (ν₀ the Euclid plane's ν(v); the held L_z ±√(2K_max)·(2s − 1); the held K K_max·t^γ_K over t₀ ± ½), control: a span of 2 or a span read at the view's centre fails; a pan at fixed τ leaves each span bitwise unchanged, control: a centre-read span moves; a saved tilted chart reopens bitwise with its stored span, with its control.

## Notes
- This is the engine half of TASK-M8-48's Save view work. TASK-M8-48 keeps the GUI's side and depends on this task.
- A latent slider's span is 2; the spans are defined in chart_reference § 4.5 and render_gui_spec § G2.
- The MixedEnergy virial-axis held `L_z` has no chart-constant `K_max`; that is deferred to TASK-M8-48, not this task's.
- **Build order:** stage 1, after TASK-M2-61; TASK-M2-64 and TASK-M2-65 depend on it.
