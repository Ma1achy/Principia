# TASK-M8-60 — Listen, 3: horizon and dwell, the spectrum, spectrogram and readout, sweep a row and the known orbits (R-540 S10 to S12)

- **Milestone:** M8
- **Depends on:** TASK-M8-12, TASK-M8-49
- **Reviewers:** code, gui
- **Pitfalls:** none
- **Size:** ~800 lines, the tests included

## Goal
R-555 rules RQ-440 and RQ-442, so this task no longer waits. Listen's horizon and dwell, display and gestures, `principia_listen.md` §10 to §12: the moving hover's run extended on dwell or pin to Listen's `Horizon`, the trace and the sound switching together; the spectrum, the spectrogram (display only, dB above its local mean), its event lane and the readout; sweep a row and the four known orbits, the tests' calibration set.

## References
- `docs/design/principia_listen.md` § "10. Horizon and dwell"
- `docs/design/principia_listen.md` § "11. Display"
- `docs/design/principia_listen.md` § "12. Sweep and known orbits"
- `docs/design/principia_listen.md` § "13. Tests (each with the arm that fires)"
- `docs/design/principia_scratchpad_pointer_channels.md` § "3. UPDATE TO THE RESPONSIVENESS MODEL — hover is affordable, and the earlier caution was wrong"

## Deliverables
- The dwell extension in the hover integration's caller, the spectrum and spectrogram painters and the readout, the sweep and the known orbits (`crates/gui/src/listen/`).
- Tests `listen_dwell`, `listen_display_only` and `listen_known_orbits`.

## Acceptance tests
- cargo test -p gui listen_dwell: a hover held 280 ms (a pin at once) on a run that reached the moving horizon without an event is integrated on to Horizon, the trace and the sound switching in the same frame (cross-fade 260 ms); a run ended by its event is not extended; a pointer that moves on cancels it; the map's quads are unchanged; controls: the sound switching without the trace, or an extension of an ended run, each fail.
- cargo test -p gui listen_display_only (R-540 S13 Spectrogram is display-only): the voiced peaks are identical with the spectrogram on and off and under any display mode; a column's values equal §11's contrast formula and bins 0 to 3 are blank; the readout names the reason for a silence; control: the contrast step leaking into the analysis fails.
- cargo test -p gui listen_known_orbits: each known orbit loads §12's masses, positions and velocities, total mass 1 and G = 1, pinned and run to the horizon at once; a sweep's pointer positions are §12's and it sends no SetField; pressing it again stops it; control: a known orbit's IC off §12's digits fails.

## Notes
- **No longer waits:** R-555 rules RQ-440 and RQ-442. *Was:* "**Waits on RQ-440 and RQ-442**. …"
- **Ruled by R-555 (was applied meanwhile, R-540 H8):** RQ-464 (a): the moving hover to the sim key's `t_max` under pointer_channels §3's step budget, S10's 20 the demo's maps' horizon, on to Listen's `Horizon` on dwell or pin, the trace and the sound together, the map unchanged. The readout names t_c's branch.
- Where the spectrum and the spectrogram sit in the GUI is TASK-M8-64's and TASK-M8-63's (R-541 G4, G7; *was:* "TASK-M8-61's and TASK-M8-63's", before PR #267's split); this task draws them.
- *19 Nov 2026 (R-1034, applied by TASK-M0-76; logged in `plan/DECISIONS-LOG.md`):* qa's independent tests are asked only of physics-critical tasks, those naming physics among their reviewers, and this task's list names no physics, so qa no longer reviews it. *Was (Reviewers):* "code, qa, gui".
