# TASK-M5-23 — Checkerboard in the frame loop: live set only, render resolution, three-state control, landings-per-frame ceiling

- **Milestone:** M5
- **Depends on:** TASK-M5-02, TASK-M5-20, TASK-M5-21
- **Reviewers:** code, qa, physics, gui, perf
- **Pitfalls:** PIT-3
- **Size:** ~380 lines

## Goal
M4's checkerboard joins the M5 loop: it applies to the live-set march only (catch-up marches advance every
sample every step), runs at render resolution before the render → display upscale and composes with render_scale, and is a
three-state user setting (On-permanent by default, On-motion-only, Off). The per-frame playhead-advance ceiling, in landings per frame, gates
it: its units are defined in checkerboard_contract §7 and the ceiling is measured on the M5 render (real integrator, the M1 debug/ramp colour views) at
E + 1 = 8 where the mean reconstruction error crosses ~2 8-bit levels. The checkerboard's skew is one landing, `Δ_sync`, so the evidence is re-measured at that skew. Above the ceiling both forms — the hard gate and the ramp of the stale fraction — are captured for the human's choice at the M5 gate.

## References
- `docs/contracts/principia_checkerboard_contract.md` § "3. The three-state control"
- `docs/contracts/principia_checkerboard_contract.md` § "4. Composition with render-scale (they stack; upscale helps)"
- `docs/design/principia_quality_device_note.md` § "The reframe: quality is a preset selector populating one settings struct"
- `docs/contracts/principia_checkerboard_contract.md` § "7. Measured imperceptibility (the evidence for the default)"
- `docs/contracts/principia_checkerboard_contract.md` § "8. Build-time settles (measure on the real system)"

## Deliverables
- `docs/contracts/principia_checkerboard_contract.md` §7: the ceiling's units, with the "Removed lines"
  note.
- `crates/engine/src/frame/checkerboard.rs`: live-set-only mask, the three-state setting in `QualitySettings`, the ceiling
  gate.
- `cargo xtask gate checkerboard-ceiling`: mean reconstruction error vs landings per frame at E + 1 = 8, and captures of both forms at the ceiling — the hard gate and the ramp — for the M5 gate.
- Tests `crates/engine/tests/checkerboard_loop.rs`.

## Acceptance tests
- `cargo test -p engine checkerboard_live_only` — catching-up quads advance every sample every step with checkerboard on.
- `cargo test -p engine checkerboard_render_scale` — with render_scale 0.5 the mask is over render pixels; both levers on at once work.
- `cargo test -p engine checkerboard_three_state` — default is permanent; motion-only renders static playback full; off never masks.
- `cargo xtask gate checkerboard-ceiling` — on the M5 render (real integrator, M1 debug/ramp colour views) at E + 1 = 8, measure mean reconstruction error vs landings per frame, at a one-`Δ_sync` skew; ceiling set where it crosses ~2 levels; both forms above it — the hard gate and the ramp — are captured at the ceiling for the human's choice at the M5 gate.
- Review checklist (physics) — the doc states the ceiling's units (landings per frame) so the §8 measurement records a value in them; the doc change is in this PR and the physics reviewer approves it before merge.

## Notes
- The corpus gives the ceiling's existence and proxy (~0.05), not its value on the real system: the gate measures
  it.
- The ceiling is measured here on the M5 render; the re-confirmation on the real VMF/OKLab mapping is M7's (TASK-M7-06).
- The task captures both the hard gate and the ramp at the ceiling; the human chooses at the M5 gate.
