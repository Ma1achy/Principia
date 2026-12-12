# TASK-M8-43 — The compute math mode in the GUI: the Run window control and the Profiler's math-mode line

- **Milestone:** M8
- **Depends on:** TASK-M8-95, TASK-M8-28, TASK-M4-08, TASK-M4-48
- **Reviewers:** code, gui
- **Pitfalls:** none
- **Size:** ~150 lines

## Goal
The compute shaders' math mode is on the sim key and the cache key and shown in the Profiler and the Run window. The
shipped mode (fused and reassociated, NaN and infinity honoured) is the default; the Run window shows the mode as a
control under its `SimConfig` name, and changing it is marked as re-integrating. The Profiler shows the compute mode
from the session header, with the compute stage's mode as compiled beside it where the two differ. Neither has an
artboard, so both are checked by presence only.

## References
- `docs/gui/principia_render_gui_spec.md` § "Run — from the top bar"
- `docs/gui/principia_render_gui_spec.md` § "Profiler"
- `docs/contracts/principia_gui_state_contract.md` § "2. The editable state is the entire coupling surface"
- `docs/contracts/principia_parity_contract.md` § "Three kinds of agreement"
- `docs/design/principia_one_march.md` § "Speed first on the GPU, error measured"
- `docs/design/principia_dd_telemetry_and_tiers.md` § "5. The artefact: one file, plain text, readable by the sender"

## Deliverables
- `crates/gui/src/windows/run.rs` — the compute math-mode control and its re-integrate marking.
- `crates/gui/src/windows/profiler/` — the math-mode line (the compute mode, and the compiled compute mode where it
  differs), read from the session header.
- Tests `run_math_mode`, `run_math_mode_browser` and `profiler_math_mode`; screenshot cases `04_windows/run_math_mode`
  and `04_windows/profiler_math_mode`.
- Negative controls for this task's tests.

## Acceptance tests
- `cargo xtask screenshot 04_windows` (run_math_mode) and `cargo test -p gui run_math_mode` — the control is present in the Run window, reading the shipped mode by default (presence only, no artboard; control: a default of strict fails); changing it emits one SetField on SimConfig and is marked re-integrating.
- `cargo test -p gui run_math_mode_browser` — with the browser build's backend, the Run window shows the control disabled with the note that the browser chooses the mode, and changing it emits nothing.
- `cargo xtask screenshot 04_windows` (profiler_math_mode) and `cargo test -p gui profiler_math_mode` — the compute mode appears in the Profiler (presence only); a session-header fixture whose setting and compiled mode agree shows one mode, and one where they differ shows both.

## Notes
- In the browser build the Run window's control is shown disabled, with a note that the browser chooses the mode.
- TASK-M8-42's screen sweep, which checks every schema field is exposed, depends on this task.
