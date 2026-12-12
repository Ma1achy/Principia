# TASK-M8-11 — The Trajectory panel: summary, real space, the turning shape sphere, kept orbits

- **Milestone:** M8
- **Depends on:** TASK-M8-09, TASK-M8-87, TASK-M6-27, TASK-M2-33, TASK-M3-73
- **Reviewers:** code, qa, physics, gui
- **Pitfalls:** none
- **Size:** ~450 lines

## Goal
The right-hand Trajectory panel shows, for the IC under the cursor or a kept orbit (tabs "under cursor", #1, #2, +), the summary line, real space (CoM frame) beside the shape sphere, the F₂ word, substeps, minimum separation and |ΔE/E|, a playhead, a listen button, Open full viewer… and IC Inspector…, and the kept orbits. The shape-sphere widget draws n(t) as a polyline on S² with the landmarks from the actual masses, turns slowly with visible axes, stops when "turn" is cleared, and toggles to the equirect unwrap; the 3D and unwrapped views share the config-space frame and the orbit control rotates the view, not the data. The widget is shared with the Inspector's pane 2.

## References
- `docs/gui/design/GUI_DESIGN_NOTES.md` § "01 Explore — the everyday view"
- `docs/gui/principia_render_gui_spec.md` § "G2. Explore — the everyday view (`01_main.png`)"
- `docs/design/principia_trajectory_viewing.md` § "4. Click inspector — the three-panel absolute surface"
- `docs/gui/principia_render_gui_spec.md` § "G8. Inspector — one IC, its trajectory, one timeline (`05_inspectors.png`)"
- `docs/gui/design/GUI_DESIGN_NOTES.md` § "05 Inspector — one IC, its trajectory, one timeline"

## Deliverables
- `crates/gui/src/widgets/shape_sphere.rs` — sphere / unwrapped toggle, landmarks, turn checkbox, view-only rotation.
- `crates/gui/src/widgets/real_space.rs` — CoM-frame body paths.
- `crates/gui/src/explore/trajectory.rs` — tabs, summary, readouts, kept orbits (ViewUI), both Inspector buttons.
- Tests: `sphere_unwrap_agree`; screenshot cases `01_main/trajectory_panel`, `01_main/sphere_unwrapped`, `01_main/turn_off`.

## Acceptance tests
- `cargo xtask screenshot 01_main` (right panel) and `cargo test -p gui trajectory_buttons_open_inspector` — screenshot against 01_main.png's right panel; both buttons open the Inspector window.
- `cargo xtask screenshot 01_main` and `cargo xtask screenshot 05_inspectors` (sphere and unwrapped; turn cleared) — screenshots against 01_main.png and 05_inspectors.png in sphere and unwrapped modes; with 'turn' cleared two frames are identical.
- `cargo test -p gui sphere_unwrap_agree` — points picked in the 3D view and the unwrap map to the same n; orbiting leaves the stored n(t) unchanged; the figure-eight run through a collinear configuration draws n(t) across φ = π/2 at the signed n̂ in both views, with the canonical bodies shown and hidden; control: a path drawn from the canonical representative's n (|n₂|), which bounces at the equator, fails.
- Proposal: the shape sphere's rotation rate in degrees per second, frame-rate independent; the human confirms it at the M8 gate. Proposed by TASK-M6-27, the first task to need the value; this task uses it.
- `cargo test -p gui trajectory_summary_ftle_provisional` — the summary line's FTLE states the calibration (‖δ₀‖ 3e-3, `n_renorm` in landings as re-measured under the one march, dd test 10's tolerance 0.2) as provisional and unsupported on close-encounter chaotic orbits while the Benettin shadow's calibration is unconfirmed at the M4 gate; controls: the surface without the statement, and the statement still shown once the confirmed values are recorded, each fail.

## Notes
- The turning rate ("slowly") is not given. The listen button's sound is TASK-M8-12.
- TASK-M6-27 builds the Trajectory panel's frame on the mock engine and proposes the rotation rate, the first task to need it; this task depends on it, uses that value, and fills the panel from the real engine.
- The Trajectory panel's file is `crates/gui/src/explore/trajectory.rs`, the one TASK-M6-27 creates for the panel's frame (its Deliverables name `crates/gui/src/explore/{time,legend,trajectory}.rs`); this task fills it.
- The shape sphere's landmark labels, the kept orbits' rows and the summary name the bodies 1-based through TASK-M2-33's conversion function: `BC₀₁`, `BC₁₂`, `BC₂₀` are shown `BC₁₂`, `BC₂₃`, `BC₁₃` (dd_integrator §3.7). The Euler landmarks: `E_j` is the collinear configuration with body `j` in the middle, shown `E_{j+1}` through the same function, its antipodality to the other two bodies' collision stated for equal masses only.
- The kept orbits become the header's tabs, each with its own previews, trace and sound; this task builds the tabs and the panel's items, and TASK-M8-61 the order, the status line and the Trace and Numbers sections over them, TASK-M8-64 the Listen section. What the tabs design leaves out (FTLE, `E₀`, the playhead, the two buttons) is kept.
- "Show the canonical bodies" may stay as a view of the bodies, but must not fold the path; the shape-sphere check gains the syzygy arm.
- The Trajectory panel's summary line where it shows the FTLE reads the one FTLE source TASK-M3-73 builds, so TASK-M3-73 is in Depends on.
