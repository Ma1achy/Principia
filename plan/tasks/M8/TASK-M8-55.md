# TASK-M8-55 — Past the square with the controls shown: pan and zoom past [0,1]², drawn with no gaps, every interaction working there, a repeat resolving to its canonical system, the ✕ and the round trip

- **Milestone:** M8
- **Depends on:** TASK-M8-56, TASK-M8-87, TASK-M8-08, TASK-M8-09, TASK-M8-32, TASK-M8-44, TASK-M8-48, TASK-M2-64
- **Reviewers:** code, gui
- **Pitfalls:** none
- **Size:** ~700 lines, the tests included

## Goal
On the real engine the chart's extension is reached by pan and zoom with the controls shown, not only under F3: the view is a window onto the chart's extended parameter plane, the only stop on the folded centre; wherever it lands it renders the axes' types with no gaps; every interaction works at every visible pixel, a pixel in a repeat resolving to its canonical system, a click on a pixel that is not a system drawing the red ✕ and integrating nothing; and an export reproduces the window, the centre unwrapped on a periodic axis.

## References
- `docs/contracts/principia_chart_decoder_contract.md` § "Past the unit square — each axis's extension type"
- `docs/contracts/principia_chart_decoder_contract.md` § "The operation table"
- `docs/contracts/principia_caching_contract.md` § "Part 4 — Baseline-first: an absolute tier, not a priority weight"
- `docs/design/principia_coordinate_conventions_note.md` § "The three coordinate spaces (they nest; each is right for its job)"
- `docs/gui/principia_render_gui_spec.md` § "G1. Rules that hold everywhere"
- `docs/gui/principia_render_gui_spec.md` § "G2. Explore — the everyday view (`01_main.png`)"
- `docs/gui/principia_render_gui_spec.md` § "G3. Keyboard — a design note, not a screen (`07_keyboard.png`)"
- `docs/design/principia_dd_decoder.md` § "3.7 Energy normalisation (optional; keep-or-drop is decision B9)"

## Deliverables
- Navigation past the square with the layer shown, the readout's repeat label and canonical coordinates, the ✕ and its readout, and the view state's unwrapped centre, in `crates/gui/` on the real engine, reading TASK-M8-56's canonical addresses.
- The Overlays › Chart outline of the chart's primary square: one toggle, one state, on by default, drawn whatever its state while a debug view is the figure; the Trace group's and `Trace…`'s routes to it are TASK-M8-61's and TASK-M8-62's.
- Tests `extension_navigation`, `extension_no_gaps`, `extension_pick`, `extension_round_trip` and `extension_outline`, and the `extension_pick_x` screenshot target.
- No limit on pan or zoom-out on a latent or flat chart from any control, Navigate's zoom row included (its slider's span never a clamp), and the test `latent_unbounded_navigation`.

## Acceptance tests
- `cargo test -p gui extension_navigation` — with the controls shown or hidden, pan moves the view's window and zoom scales it past the chart's [0,1]² in any direction (F3's Extend only adding window area at the same scale, Fit scaling the view's own square wherever it sits); periodic charts have no zoom-out limit beyond the frame budget and the baseline cover; the only navigation limit is the stop on the centre, validate evaluated on the centre after the axes' types have folded it (a pan across a periodic seam or over a pole never stops; on the mass simplex the centre stops at the last valid value, the window showing blank past it).
- `cargo test -p gui extension_no_gaps` — wherever the view reaches past the chart's [0,1]² the figure draws the axes' types (an affine plane continuing, a periodic axis repeating, a pole-crossing axis continuing over the pole, the shape sphere's lower hemisphere as its own systems, the field's repeats at full strength, a blank pixel past a bounded edge or a validity failure, the hatch only through Overlays › Chart › forbidden region) and never has gaps: every visible point drawn at the resolution available, the only blank pixels those that are not a system, the canvas background shown only until the first baseline cover lands.
- `cargo test -p gui extension_pick` and `cargo xtask screenshot 01_main` (real engine, `extension_pick_x`) — every interaction works at every visible pixel past the chart's [0,1]² as inside it; a pixel in a repeat resolves to its canonical chart point, its readout showing the canonical coordinates and labelling it a repeat; a click on a pixel that is not a system integrates nothing and draws a red ✕ where it was clicked, its readout (and the hover's) saying "not a system" and naming the failed check (the hover arm, the ✕'s screenshot).
- `cargo test -p gui extension_round_trip` — the view state records the centre and zoom as they are, on a periodic axis the unwrapped centre, keys and quad addresses taking the canonical value; an image export, its JSON state and its embedded payload, reopened, reproduce the same window, repeats included.
- `cargo test -p gui shape_sphere_no_equator_repeat` — picks at `(θ, φ)` and `(θ, π − φ)` integrate two different ICs, each the pixel's own decode bitwise; picks one period along θ and past a pole resolve to their canonical systems; control: a pick resolving the lower pixel to its twin's canonical system fails.
- `cargo test -p gui extension_outline` — the Overlays › Chart "outline the chart's primary square" toggle is on at launch and draws the edge of [0,1]² of the chart's own parameters wherever that edge is in view, the view panned or zoomed past the square included, and nothing where it is not; drawn whatever its state while a debug view is the figure, restored on leaving it; undoable and saved by "save as default"; controls: an outline drawn on the view's own square, a default of off, and a debug view that does not draw it each fail.
- `cargo test -p gui latent_unbounded_navigation` — on the latent chart at the default links with `E* = None`, zoomed out to 10⁶ × the home view by the wheel and by + / − on the Figure, the centre taken to `|z| = 10⁴` by each of the drag, the arrows in interaction mode, a typed centre `(u, v)`, a typed `z₀` and a typed Slice centre slider, each recorded unclamped; every pixel a valid system, none not a system; the far pixel's readout the decode's own system and `z`; Enter on the zoom row then ↑ steps from 10⁶ ×; controls: the mass simplex under the same navigation is told apart, a clamp to its span on any one control fails that control's arm, and a readout showing "not a system" or a clamped `z` fails; (6) under the edge-reaching simplex link a far pixel with `M₀₁ < 10⁻⁵`, and with `E* = Some(E)` a pixel at an energy it cannot reach, each has a hover readout saying not a system with its tag's reason (M01_TINY's; ENERGY_INFEASIBLE's or ENERGY_UNSCALABLE's), controls: a not-a-system readout with no reason, and an unnormalised system shown at the energy-infeasible pixel, each fail.

## Notes
- Fit scales the view's own square; the frames before the first baseline cover are excepted from the no-gaps rule; the outline is built here, on by default; comments and the console's pick are the human's to define, and the same every-pixel rule applies to each once defined, a comment in a repeat attaching to the canonical point; nothing is built for them. The readout's repeat label shows only in a debug view.
- **The mock** needs nothing: its stand-in is affine everywhere and already pans past the preset's window with the controls shown.
- **The trace's repeats** are TASK-M8-58's, with the markers.
- The shape sphere chart is the whole sphere; its repeats are θ's period and the pole crossings only, a pixel past the equator its own system with its own pick, readout, trajectory, outcome and inspector. It reaches TASK-M2-43's signed decode through TASK-M8-44 and TASK-M2-28.
- A latent or flat chart has no limit on pan or zoom-out. The code site: `ZOOM_RANGE` (four octaves out) in `crates/gui/src/explore/manifold_view/mod.rs` is the zoom row slider's span only; `navigate::zoom_widgets` sets `SliderClamping::Never` on it and gives the magnification box no range, so the row reaches any zoom. A slider's span is the range its handle covers, never a clamp. The wheel, the keys, the centre and `z₀` fields and the Slice centre sliders already send the value asked for. The reference demos' 3× cap and `clampView` exist only because their maps are precomputed images; they are never ported. The test runs at the decoder's default links. `μ_max` is capped at 10, and the edge-reaching simplex link's `M₀₁ < 10⁻⁵` pixels draw as not a system with the reason; those arms are TASK-M8-57's.
- The test drives each control the latent-navigation line names with its own clamp control, checks the far pixel's readout, steps the zoom row by Enter then ↑ (§G3; + / − are the Figure's) and pins `E* = None`; `η_E` on the latent chart: an unreachable energy draws as not a system with the reason (TASK-M8-57's arm).
- This task runs on the real engine, so where it depended on a task that moves to the mock it depends on that task's real-engine side: TASK-M8-05 by TASK-M8-87.
- The chart core is M2's.
- Past the square a pixel is blank only where its edge declares blank or its state is invalid; the kinds are TASK-M2-101 to TASK-M2-105's (`plan/charts/m2-chart-replan-addition.md` § F.4).
