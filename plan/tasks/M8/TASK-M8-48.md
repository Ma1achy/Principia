# TASK-M8-48 — On the real engine: tilt and slice on every chart, the energy axes' mapping control, the navigation stop in the edit path, and Save view as chart on curved views ⚑

- **Milestone:** M8
- **Depends on:** TASK-M8-89, TASK-M8-03, TASK-M6-48, TASK-M6-49, TASK-M2-36, TASK-M2-37, TASK-M2-38, TASK-M2-40, TASK-M8-18, TASK-M2-52, TASK-M2-63, TASK-M2-64
- **Reviewers:** code, qa, gui, physics
- **Pitfalls:** none
- **Size:** ~700 lines, the tests included

## Goal
The real engine's Manifold view tilts and slices every chart (targets the chart's hidden coordinates, the rotation on its own parameters, mass readouts), offers each energy-type axis's mapping, passes every navigation `SetField` through the kernel's stop before recording it (the clamped value in the history, the slider stopped, the readout's "stopped at the edge" line), and saves a curved view as a chart that reopens bitwise.

## References
- `docs/gui/principia_render_gui_spec.md` § "G2. Explore — the everyday view (`01_main.png`)"
- `docs/gui/principia_render_gui_spec.md` § "The compass: look and views"
- `docs/contracts/principia_gui_state_contract.md` § "2. The editable state is the entire coupling surface"
- `docs/contracts/principia_chart_decoder_contract.md` § "The operation table"

## Deliverables
- The edit path's stop in the real engine's contract (`crates/engine/src/contract/`), the Manifold view's sections on every chart, the mapping control, the readout line, Save view as chart for curved views.
- Tests `real_tilt_every_chart`, `energy_axis_mapping_control`, `nav_stop_edit_path`, `saved_curved_chart`.
- If TASK-M2-52 confirms that the clamp arises: the Inspector's "held at floor" label.

## Acceptance tests
- `cargo test -p gui real_tilt_every_chart` and `cargo xtask screenshot 01_main` — on the shape sphere the targets list its four momentum controls and two mass logits; a tilt into a mass logit re-integrates and the figure changes; the mass readouts beside the sliders sum to 1.000; on the latent chart the targets are the six off the plane, as on the mock; control: a curved chart with the Tilt section disabled fails; on the shape sphere z_α and z_β read the centre's values, dimmed, and a drag or Enter on them changes nothing; control: an editable z_α slider on the shape sphere fails; if the clamp arises, a clamped pixel's Inspector reads "held at floor" and an unclamped one does not (control: the label on every pixel fails).
- `cargo test -p gui energy_axis_mapping_control` and `cargo xtask screenshot 01_main` (real engine) — on (L_z, E), switching to linear shows blank corners and no console warning; Ctrl+Z returns the warp; the sim key changes with the mapping; Tab reaches the mapping rows after Save view as chart and the arrows change one in interaction mode; on (L_z, K) the K row is offered; on a Chart-builder chart with an energy axis and a mass-ratio axis, two mapping rows in that order in the Chart sub-scope, and switching the energy row to linear blanks its infeasible pixels and silences the decoder-bug warning; controls: a builder chart offering no row for its physical-quantity axis, a switch that does not re-integrate, and rows outside the scope tree, each fail.
- `cargo test -p gui nav_stop_edit_path` — on (L_z, E) under linear, a pan drag past the feasible edge: the slider handle stops, the history entry's after equals the clamped z₀ bit for bit, the readout line names layer 2 and the constraint, the next edit clears it; a drag back inside sends the value; controls: the requested value recorded in the history, and a stop applied after the edit is sent, each fail.
- `cargo test -p gui saved_curved_chart` and `cargo xtask screenshot 01_main` (real engine) — a shape-sphere view tilted into a mass logit saved and reopened at zero tilt: the figure pixel-identical and the sim key equal; its target dropdowns list its saved target, and a 20° tilt into it decodes as R·R′ applied to (u, v, 0), to 1 ulp; controls: a saved curved chart that drops the slice centre differs, and dropdowns without the saved target, and a tilt into it decoded as the offsets added, each fail.
- `cargo test -p engine viewstate_roundtrip` — extended with arms for the chart params this task holds in `SimConfig` on the real engine: a tilted shape-sphere view under Tip as sheet with one target and both angles set (where the two tilt maps differ), a view with an energy-type axis set linear, and a view on a saved curved chart, each exported and reloaded, asserting bitwise-identical z per pixel; control: the same export with the field stripped (the tilt, `tilt_map`, read as Lean when absent, the axis's mapping, the saved chart's definition) fails to reproduce.

## Notes
- **⚑ Physics review is required** (the instruction's "How to work this", 4): this task does not merge on the code reviewer's word alone; its reviewer list includes physics.
- A flattened oblique-latent save of a curved chart is not offered.
- On a curved chart the Slice centre sliders its axes set are read-only and dimmed; the mapping rows follow Save view as chart in the keyboard order and offer `KE`; a saved curved chart's target dropdowns offer its saved target too, a new tilt into it composing the rotations in the kernel (TASK-M2-40, which this task depends on).
- One case waits: a saved curved chart whose saved tilt is Lean each axis with one target and both angles set. Its target dropdowns don't offer the saved target there until TASK-M2-56 builds the composition; the kernel refuses it meanwhile (`Composed::new` returns `None`). Every other saved curved chart offers its saved target. A new tilt onto three or four hidden coordinates, and saving a saved chart again, are TASK-M2-55's; the kernel refuses them meanwhile.
- The stop is judged on the centre after the axes' types fold it, so a pan across a seam or a pole never stops; with the controls shown the view may sit past the chart's square (TASK-M8-55). The stop itself is unchanged.
- Filling the chart params clears T2's `Chart {}`; T2 is TASK-M8-53's.
- TASK-M2-36 is split, and TASK-M2-52 builds tilt and slice on the six construction charts, which this task needs; so this task, which tilts and slices every chart on the real engine, depends on it.
- The Burrau charts' tilt targets follow the energy axes' two mappings (warped, linear). The Inspector's label is conditional.
- A default view of `Φ_θ,L_z` must wrap the chart in `kernel::chart::HeldK`. The bare `BurrauThetaLz` holds no warp, so `Tilted::new` on it gives the linear arm, the non-default mode. `HeldK` needs the warp's `K_max` and `γ_K`, calibrated in TASK-M2-63.
- On a `MixedEnergy` chart the held `L_z` tilts and slices by value on the floor, and the held `K` on a lone `L_z` axis takes the warp line, slicing by value, its `K_max` a calibration of the chart's own. A `MixedEnergy` chart's held `L_z` on a lone virial axis has no chart-constant `K_max`, so its slider span is written when this task starts, with the other lone axes, under physics review.
- Save view as chart's engine half, the pivot record (a curved chart's view holds the pinned state and the pin's screen position, and the kernel tilt gains the pivot's origin and offset) and the held-`K` warp's calibration are TASK-M2-63's; the stop's engine half is TASK-M2-64's. This task is the GUI's side of the tilt, slice, mapping, stop and saved-chart controls, through those leaves.
- This task's views are never pinned off-centre, so a centred pin leaves `d0` zero, checked by value, not as the `−0` bit pattern; at a centred pin the record's hidden offset `d0` is zero, so the untilt has nothing to act on here and its test is TASK-M8-125's. `d0` first becomes nonzero through TASK-M8-125's off-centre pin and persists through unlock; the chart-switch survival of the pivot record is TASK-M2-65's.
- The tilt and slice controls are live on a reopened saved blend, not greyed with a label; the maths is TASK-M2-65's (`saved_blend_tilt_slice`). No change of scope.
