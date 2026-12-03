# TASK-M8-55 — Past the square with the controls shown: pan and zoom past [0,1]², drawn with no gaps, every interaction working there, a repeat resolving to its canonical system, the ✕ and the round trip (R-537 EX1 to EX5, EX9)

- **Milestone:** M8
- **Depends on:** TASK-M8-56, TASK-M8-87, TASK-M8-08, TASK-M8-09, TASK-M8-32, TASK-M8-44, TASK-M8-48, TASK-M2-64
- **Reviewers:** code, gui
- **Pitfalls:** none
- **Size:** ~700 lines, the tests included

## Goal
On the real engine the chart's extension is reached by pan and zoom with the controls shown, not only under F3: the view is a window onto the chart's extended parameter plane, the only stop R-469's on the folded centre; wherever it lands it renders the axes' types with no gaps; every interaction works at every visible pixel, a pixel in a repeat resolving to its canonical system, a click on a pixel that is not a system drawing the red ✕ and integrating nothing; and an export reproduces the window, the centre unwrapped on a periodic axis.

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
- The Overlays › Chart outline of the chart's primary square: one toggle, one state, on by default, drawn whatever its state while a debug view is the figure (RQ-461's reconciliation, R-556); the Trace group's and `Trace…`'s routes to it are TASK-M8-61's and TASK-M8-62's.
- Tests `extension_navigation`, `extension_no_gaps`, `extension_pick`, `extension_round_trip` and `extension_outline`, and the `extension_pick_x` screenshot target.
- R-570: no limit on pan or zoom-out on a latent or flat chart from any control, Navigate's zoom row included (its slider's span never a clamp), and the test `latent_unbounded_navigation`.

## Acceptance tests
- `cargo test -p gui extension_navigation` — REQ-GUI-267's verify (R-537 T1, T12).
- `cargo test -p gui extension_no_gaps` — REQ-GUI-268's verify (R-537 T3, T4).
- `cargo test -p gui extension_pick` and `cargo xtask screenshot 01_main` (real engine, `extension_pick_x`) — REQ-GUI-269's verify (R-537 T5, T6; the hover arm, the ✕'s screenshot).
- `cargo test -p gui extension_round_trip` — REQ-GUI-270's verify (R-537 EX9).
- `cargo test -p gui shape_sphere_no_equator_repeat` — REQ-GUI-342's verify (R-544 item 4): picks at `(θ, φ)` and `(θ, π − φ)` integrate two different ICs, each the pixel's own decode bitwise; picks one period along θ and past a pole resolve to their canonical systems; control: a pick resolving the lower pixel to its twin's canonical system fails.
- `cargo test -p gui extension_outline` — REQ-GUI-348's verify.
- `cargo test -p gui latent_unbounded_navigation` — REQ-GUI-357's verify: on the latent chart at the default links with `E* = None`, zoomed out to 10⁶ × the home view by the wheel and by + / − on the Figure, the centre taken to `|z| = 10⁴` by each of the drag, the arrows in interaction mode, a typed centre `(u, v)`, a typed `z₀` and a typed Slice centre slider, each recorded unclamped; every pixel a valid system, none not a system; the far pixel's readout the decode's own system and `z`; Enter on the zoom row then ↑ steps from 10⁶ ×; controls: the mass simplex under the same navigation is told apart, a clamp to its span on any one control fails that control's arm, and a readout showing "not a system" or a clamped `z` fails; (6) under the edge-reaching simplex link a far pixel with `M₀₁ < 10⁻⁵`, and with `E* = Some(E)` a pixel at an energy it cannot reach, each has a hover readout saying not a system with its tag's reason (M01_TINY's; ENERGY_INFEASIBLE's or ENERGY_UNSCALABLE's), controls: a not-a-system readout with no reason, and an unnormalised system shown at the energy-infeasible pixel, each fail (qa review 5644656634 of PR #293, Q2, applied per R-369; *was:* the line ending at "fails." before (6)).

## Notes
- **Ruled (R-552, 21 Oct 2026):** RQ-416 (a), Fit the view's own square; RQ-419 (a), the frames before the first baseline cover excepted; RQ-406 (a), RQ-407 (a), RQ-409 (a), as applied; RQ-408 (a), the outline built here, on by default; RQ-420 (b), comments and the console's pick are the human's to define, and EX5 applies to each once defined, a comment in a repeat attaching to the canonical point (RQ-411 (a)); nothing is built for them. RQ-417 (b), the readout's label only in a debug view, as applied meanwhile, ruled by R-553. *Was:* "**Applied meanwhile (R-537 U4, U6, U7, U9, U14):** RQ-416 (a) …; RQ-406 (a), RQ-407 (a), RQ-409 (a); RQ-408's outline is not built; comments and the console's pick wait on RQ-420. A ruling other than these is a follow-up change."
- **The mock** needs nothing: its stand-in is affine everywhere and already pans past the preset's window with the controls shown.
- **The trace's repeats** (EX6) are TASK-M8-58's, with R-538's markers.
- *Was:* the acceptance line "`cargo test -p gui extension_pick` — REQ-GUI-269's verify (R-537 T5, T6)." (gui review 5594407176 of PR #263, G1, G3; applied per R-369).
- **R-544 (21 Oct 2026):** the shape sphere chart is the whole sphere; its repeats are θ's period and the pole crossings only, a pixel past the equator its own system with its own pick, readout, trajectory, outcome and inspector; REQ-GUI-268's "hemisphere's fold" goes. It reaches TASK-M2-43's signed decode through TASK-M8-44 and TASK-M2-28.
- **R-570 (21 Oct 2026):** a latent or flat chart has no limit on pan or zoom-out. The code site R-570's port found: `crates/gui/src/explore/manifold_view/mod.rs:56`, `ZOOM_RANGE` (four octaves out), read by Navigate's zoom row at `crates/gui/src/explore/manifold_view/navigate.rs:88` under egui's default `SliderClamping::Always`; a slider's span is the range its handle covers, never a clamp (applied per R-369). The wheel, the keys, the centre and `z₀` fields and the Slice centre sliders already send the value asked for. The reference demos' 3× cap and `clampView` exist only because their maps are precomputed images; they are never ported. The test runs at the decoder's default links. R-597 (25 Oct 2026, RQ-536 (a)) caps `μ_max` at 10 and has the edge-reaching simplex link's `M₀₁ < 10⁻⁵` pixels draw as not a system with the reason; those arms are REQ-CHART-087's (TASK-M8-57). *Was:* "; a non-default mass link or `μ_max` in the far field waits on RQ-536."
- **Fix round 1 of PR #279** (gui review 5624653641, G1 to G3; physics review 5624655553, P1; applied per R-369): the test drives each control REQ-GUI-357 names with its own clamp control, checks the far pixel's readout, steps the zoom row by Enter then ↑ (§G3, R-409; + / − are the Figure's) and pins `E* = None`; η_E on the latent chart is R-598's (RQ-552 (a): an unreachable energy draws as not a system with the reason; REQ-CHART-087's arm; *was:* "RQ-552, open"). *Was:* "`cargo test -p gui latent_unbounded_navigation` — REQ-GUI-357's verify: on the latent chart, zoomed out to 10⁶ × the home view with the centre at `|z| = 10⁴`, every pixel a valid system, none not a system, the view state unclamped; controls: the mass simplex under the same navigation is told apart, and a zoom row writing back its slider's clamped value fails."
- R-627 (27 Oct 2026): this task runs on the real engine, so where it depended on a task R-627 moves to the mock it depends on that task's real-engine side, which depends on it: TASK-M8-05 by TASK-M8-87 (applied per R-369). *Was:* "- **Depends on:** TASK-M8-56, TASK-M8-05, TASK-M8-08, TASK-M8-09, TASK-M8-32, TASK-M8-44, TASK-M8-48".
- *9 Nov 2026:* the chart core is M2's, so this header follows plan/tasks.yaml. *Was:* "Depends on: TASK-M8-56, TASK-M8-87, TASK-M8-08, TASK-M8-09, TASK-M8-32, TASK-M8-44, TASK-M8-48".
- *11 Nov 2026 (the addendum's § A.3, CHANGE; entered by the re-plan's addition, `plan/charts/m2-chart-replan-addition.md` § F.4):* past the square a pixel is blank only where its edge declares blank or its state is invalid; the kinds are TASK-M2-101 to TASK-M2-105's. The lines above stand as written until this task's file is rewritten under those rulings; where they differ, the rulings bind.
- *19 Nov 2026 (R-1034, applied by TASK-M0-76; logged in `plan/DECISIONS-LOG.md`):* qa's independent tests are asked only of physics-critical tasks, those naming physics among their reviewers, and this task's list names no physics, so qa no longer reviews it. *Was (Reviewers):* "code, qa, gui".
