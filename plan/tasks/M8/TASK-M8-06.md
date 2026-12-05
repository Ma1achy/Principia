# TASK-M8-06 — Manifold view panel: Chart, Navigate, depth readout, Slice centre, Tilt, and the figure's axis labels

- **Milestone:** M8
- **Depends on:** TASK-M8-05, TASK-M6-26, TASK-M6-38, TASK-M2-22, TASK-M2-23, TASK-M2-17, TASK-M2-14, TASK-M2-28, TASK-M2-64, TASK-M2-98
- **Reviewers:** code, qa, physics, gui
- **Pitfalls:** none
- **Size:** ~450 lines

## Goal
The left panel is one "Manifold view" group in the order §G2 gives: Chart (preset named by its axes, q₁ / q₂ with edit buttons, Chart builder…, kind), Navigate (centre (u, v) and zoom as log₂, by drag and typing), the depth readout with the event-driven precision warning, Lock, Slice centre (eight named sliders, each with its number box), and Tilt (τ₁ and τ₂ with their target dropdowns, and γ). Direction labels say whether a line is a raw-control line or a physical one-quantity direction, evaluated as tangent vectors at the chart centre with the axis's residual convention. The figure's axis labels carry the short axis name and the end values.

## References
- `docs/gui/design/GUI_DESIGN_NOTES.md` § "01 Explore — the everyday view"
- `docs/gui/principia_render_gui_spec.md` § "G2. Explore — the everyday view (`01_main.png`)"
- `docs/gui/principia_render_gui_spec.md` § "G14. Settled by the notes (record)"
- `docs/contracts/principia_chart_decoder_contract.md` § "Directions are axis kinds — the unifying rule"

## Deliverables
- `crates/gui/src/explore/manifold_view/{chart,navigate,depth,centre,slice_tilt}.rs`, extending the track's Manifold view group (TASK-M6-26) — each control emits SetField on the mock engine's SimConfig paths, named as the corpus names them, and has the slot for its per-field warning, filled from mock per-field metadata; TASK-M8-89 moves them to TASK-M8-01's paths and TASK-M8-03's metadata on the real engine.
- `crates/gui/src/explore/direction_label.rs` — raw-control vs physical labelling from the chart axis metadata.
- `crates/gui/src/explore/axis_labels.rs`, the track's axis labels (TASK-M6-26), from the mock engine's chart axis metadata — short axis name and range at each end, recomputed after pan.
- `crates/gui/src/explore/manifold_view/chart.rs` also carries the shape-sphere control: the projection selector (equirectangular / the equal-area alternative), shown only when the chart is the shape sphere, and no hemisphere toggle.
- Screenshot cases `01_main/shape_sphere_controls`, `01_main/left_panel`, `01_main/axis_labels`, `01_main/direction_labels`.

## Acceptance tests
- `cargo xtask screenshot 01_main` and `cargo test -p gui preset_display_names` — screenshot against 01_main.png; every shipped preset's display name is built from its axis names.
- `cargo test -p gui invariant_chart_params` — entering (L_z, E) with no lock sets the four frozen controls to z₀'s z_α, z_β, z_μ₁, z_μ₂ bit for bit, with a lock set to the lock's; editing one is one undoable SetField that moves only that parameter; control: a chart entered with its previous parameters kept fails.
- `cargo test -p gui navigate_z0_fields` — drag and typed entry on centre u, v, the zoom and each of the eight Slice centre sliders' number boxes emit the same SetField as the slider and round-trip through the snapshot; Navigate has no single-coordinate z₀ box (centre u, v pan within the plane, which edits z₀).
- `cargo xtask screenshot 01_main` (axis labels, before and after a pan) — screenshot against 01_main.png; after a pan the end values update.
- `cargo xtask screenshot 01_main` (direction labels) — slider/direction labels distinguish 'one mass logit' from 'only m₀'.
- `cargo xtask screenshot 01_main` (shape-sphere controls) — with the shape-sphere chart the Chart section shows the projection selector, which changes the figure, and no hemisphere toggle; with any other chart the selector is not shown.
- `cargo run -p gui --features mock`, `cargo test -p engine conformance` and `cargo test -p gui conformance` — the app launches on the mock and the conformance suite passes on both engines, every contract field this task adds among its cases (closed by TASK-M6-24, re-run here).

## Notes
- The shape-sphere projection selector lives in the Manifold view's Chart section, shown when the chart is the shape sphere; the M2 goldens (TASK-M2-28) verify the render side. The shape sphere chart is the whole sphere, so there is no hemisphere toggle.
- The Lock sub-group's badge and the compass are TASK-M8-07; this task leaves the Lock slot wired to the lock SetFields.
- TASK-M6-26 builds the Manifold view group on the mock engine, and TASK-M6-38 builds its Navigate, Slice centre and Tilt: Navigate has no z₀ values, Centre z₀ and Slice & tilt are Slice centre and Tilt, each tilt angle has its target dropdown, and there is no slice step. This task depends on them and extends the group on the mock; the group's wiring to the real engine, the Links row and decoder badge on the real engine, and the re-run of the left-panel acceptance there are TASK-M8-89's.
- TASK-M6-26 also builds the figure's axis labels on mock data; this task builds them from the mock's chart axis metadata, and their wiring to the real chart's ranges is TASK-M8-89's.
- Tilt and slice on every chart on the real engine are TASK-M8-48's; the figure's axis labels become the line system's axes (TASK-M8-50), this task's being the Ends only preset meanwhile.
- The Chart section's Links row and the decoder badge are TASK-M6-50's on the mock.
- This task is built on the mock engine, on spare agent slots, never holding up the physics chain, and merges once its reviews pass and CI is green without waiting for the gates of M3 to M6. A control that needs a contract field adds it as the corpus names it, with the conformance suite re-run on both engines. TASK-M8-89 wires it to the real engine, re-running every acceptance line here on the real engine with the conformance suite on both. The PR description has a "What to try" section: the clicks and keys that show what changed, on `cargo run -p gui --features mock`.
- TASK-M2-22, TASK-M2-23, TASK-M2-17, TASK-M2-14 and TASK-M2-28 (merged) are named in Depends on so the requirements they close stay reachable.
- The figure's axis labels come from TASK-M2-98's computed axis: name and range computed from the window, mixed names included. It depends on TASK-M2-98 (computed axes, the maths); TASK-M8-130 then draws the computed axes on the figure.
