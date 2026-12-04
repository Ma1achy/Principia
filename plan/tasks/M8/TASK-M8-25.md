# TASK-M8-25 — Quality warnings (Green / Yellow / Red), per-choice suppression, and the target-utilisation ceiling

- **Milestone:** M8
- **Depends on:** TASK-M8-95
- **Reviewers:** code, gui, perf
- **Pitfalls:** none
- **Size:** ~400 lines

## Goal
An attempted quality setting change is checked and answered with one of three non-blocking severities: Green applies silently; Yellow shows an fps estimate and "use recommended instead"; Red shows needed vs estimated GB and still lets the user proceed. Nothing warns on the current state. Each dialog offers "don't warn me again for this specific choice", which silences only that choice. The yellow / red fps thresholds are set by measurement at build time (the memory-fit margin is calibrated at M5). A user-visible target utilisation in the Run window ("use up to N cores", "cap at 30 fps") defaults to leaving headroom, full utilisation opt-in, and telemetry records which was in force.

## References
- `docs/design/principia_memory_tiers.md` § "7. The "are you sure?" safety system (three severities, none blocking)"
- `docs/design/principia_dd_telemetry_and_tiers.md` § "A deliberate ceiling, user-visible"

## Deliverables
- `crates/engine/src/quality/precheck.rs` — severity from the memory estimate and the fps model.
- `crates/gui/src/dialogs/quality_warning.rs` — the dialogs and per-choice suppression (ViewUI-side store).
- The target-utilisation control in the Run window (`crates/gui/src/windows/run_quality.rs`) + SimConfig / session field for the ceiling; the telemetry session block records it.
- `cargo xtask bench quality-warn-thresholds` — the measurement that sets the thresholds.
- Tests: `warning_suppression`; screenshot cases `04_windows/warn_yellow`, `04_windows/warn_red`, `04_windows/run_utilisation` (presence only).

## Acceptance tests
- `cargo xtask screenshot 04_windows` (Yellow and Red dialogs) — attempt a Yellow and a Red change; dialogs show the stated content and allow proceeding; no warning appears on current state.
- `cargo test -p gui warning_suppression` — suppress for E = 15; a later render_scale 2.0 change still warns.
- `cargo xtask bench quality-warn-thresholds` — record the measured yellow/red fps thresholds with their method (the memory-fit margin is calibrated at M5).
- `cargo xtask screenshot 04_windows` (utilisation control; presence) and `cargo test -p engine utilisation_recorded` — the utilisation control is in the Run window; default leaves headroom; the record names the ceiling.
- Proposal: the default target-utilisation ceiling, with measured cost against full utilisation; the human confirms it at the M8 gate.

## Notes
- The default headroom is not given (this task proposes it).
- The memory-fit margin half of the thresholds is M5's (TASK-M5-10); this task keeps the fps thresholds.
- The target-utilisation ceiling lives in the Run window; with no artboard it is checked by presence, not layout.
- Closes, for gaps the corpus leaves open: the target-utilisation default and its calibration.
