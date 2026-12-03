# TASK-M2-63 — Save view as chart on curved views, the pivot record at a centred pin, and tilts into the held ν₀, L_z and K, in the engine

- **Milestone:** M2
- **Depends on:** TASK-M2-61, TASK-M2-36, TASK-M2-37, TASK-M2-38, TASK-M2-40, TASK-M2-52
- **Reviewers:** code, qa, physics
- **Pitfalls:** none
- **Size:** ~350 lines, the tests included

## Goal
Save view as chart on a curved view, and the pivot record at a centred pin, built in the engine through the chart-path object's Save view family, so the path object no longer waits on the GUI tasks R-873 (E) (i) named. With them, the tilt into the held `ν₀`, `L_z` and `K`, in M2 by R-919: its slider span is R-920's (RQ-679, the physics reviewer's proposal, confirmed by the owner), and the `K_max` and `γ_K` of `Φ_θ,L_z`'s held-`K` warp are this task's calibration.

## References
- `docs/gui/principia_render_gui_spec.md` § "G2. Explore — the everyday view (`01_main.png`)"
- `docs/contracts/principia_chart_decoder_contract.md` § "Tilt (basis edit)"
- `docs/design/principia_chart_reference.md` § "4.5 The Burrau-family chart maps"
- `docs/design/principia_chart_reference.md` § "2.1 Feasibility, and the warp that makes every pixel valid"

## Deliverables
- `crates/engine`: Save view as chart for curved views (parent chart, slice centre, tilt with angles, targets and map), reopening bitwise, a tilt into the saved target composing `R·R′`.
- The pivot record in a curved chart's view, stored as the pinned state and the pin's screen position, the kernel tilt gaining the pivot's origin and offset.
- The tilt into the held `ν₀`, `L_z` and `K`, its span as R-920 rules it and render_gui_spec § G2 and chart_reference § 4.5 define it.
- The calibration proposal for `Φ_θ,L_z`'s held-`K` `K_max` and `γ_K`, its criterion written first, set by measurement (R-649/650).

## Acceptance tests
- `cargo test -p engine saved_curved_view` — a shape-sphere view tilted into a mass logit saved and reopened at zero tilt: the sim key equal and every pixel's decode bit for bit; a 20° tilt into its saved target decodes as R·R′ applied to (u, v, 0), to 1 ulp; controls: a saved curved chart that drops the slice centre differs, a tilt into the saved target decoded as the offsets added fails.
- `cargo test -p engine curved_pivot` — on a tilted and zoomed curved chart locked at its centre, the pinned pixel decodes the pinned state after each tilt and zoom about it; the record holds the pinned state and the pin's screen position, d0 equal to zero by value on this never-pinned-off-centre view; never-pinned views bitwise today's; controls: the pivot stored as chart coordinates fails.
- Review: the proposal states K_max and γ_K for Φ_θ,L_z's held K, with t₀ at the calibrated K and the share of a default tilted view's pixels each value moves; physics review; recorded in decisions.md.
- Review: DEFINITION, R-920: the spans written into § G2 and § 4.5 as R-920 rules them, approved by the physics reviewer; backed by cargo test -p engine held_span_tilt, R-920's predicates (the physics reviewer's proposal, § 4, written before any run): at a single 90° tilt in the zoom-1 window the tilted axis's hidden values equal the sibling axis's at the same u, to rounding (ν₀ the Euclid plane's ν(v); the held L_z ±√(2K_max)·(2s − 1); the held K K_max·t^γ_K over t₀ ± ½), control: a span of 2 or a span read at the view's centre fails; a pan at fixed τ leaves each span bitwise unchanged, control: a centre-read span moves; a saved tilted chart reopens bitwise with its stored span, with its control.

## Notes
- Split from TASK-M8-48 by R-916 (9 Nov 2026): the engine half of REQ-GUI-244 is REQ-CHART-167; REQ-CHART-157 and REQ-CHART-141 move here. TASK-M8-48 keeps REQ-GUI-241 to REQ-GUI-244, the GUI's side, and depends on this task.
- *R-919 (F14):* RQ-679's spans are proposed by physics; the owner confirms on the rulings pull request. Until then REQ-CHART-188 reads "per RQ-679, awaiting the owner's confirmation", and this task doesn't merge a span the owner hasn't confirmed.
- *9 Nov 2026:* the owner confirmed RQ-679's spans as the physics reviewer proposed them, and RQ-679 is closed; REQ-CHART-188 states them, defined in chart_reference § 4.5 and render_gui_spec § G2 (a latent slider's span 2). *Was (Goal):* "its slider span is RQ-679's, proposed by the physics reviewer and awaiting the owner's confirmation on the rulings pull request"; *was (Deliverables):* "its span per RQ-679, awaiting the owner's confirmation, written into render_gui_spec § G2 and chart_reference § 2.1 once ruled"; *was (Acceptance):* "DEFINITION, per RQ-679, awaiting the owner's confirmation: the spans as the owner rules them written into § G2 and § 2.1, approved by the physics reviewer; backed by cargo test -p engine held_span_tilt, the predicates RQ-679's answer sets (the physics reviewer's proposal, § 4: at a single 90° tilt the tilted axis's hidden values equal the sibling axis's at the same u; a pan at fixed τ leaves each span bitwise unchanged; a saved tilted chart reopens bitwise with its stored span), each with its control".
- The MixedEnergy virial-axis held `L_z` has no chart-constant `K_max`; that is RQ-701's, deferred to TASK-M8-48, not this task's. R-920 leaves it there.
- **Build order:** stage 1, after TASK-M2-61; TASK-M2-64 and TASK-M2-65 depend on it.
