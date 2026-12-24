# TASK-M8-12 — Listen, 1: the signal, spectrum, pitch, windows, channels and loudness from the one computeIC integration, with the audio out ⚑

- **Milestone:** M8
- **Depends on:** TASK-M8-09, TASK-M8-11, TASK-M3-28
- **Reviewers:** code, qa, physics, gui, perf
- **Pitfalls:** PIT-3
- **Size:** ~1,300 lines, the tests included

## Goal
Listen is `docs/design/principia_listen.md`, transcribed from its demo's code: this task builds its analysis and its audio out, §1 to §4, §6 and §7 — the signal from the Jacobi vectors with no canonical frame (`w·e^{iθ}`, `φ`, and the rotation `e^{iψ}` under the default), the complex spectrum whose sign is the stereo side, the peaks with the 1.5-period cut and the mean-rate fallback, so every moving run sounds, the pitch `f·t_c·f_ref·2^shift`, the windows and frames following the head or the whole run as one chord, silence past the end, the three channel modes, and the loudness with its floor. TASK-M8-59 voices it (§5, §8, §9) and TASK-M8-60 extends and displays it (§10 to §12). Listen (in the Trajectory panel only, not the Inspector) sonifies the corpus's mapping — θ(t), φ(t) → spectrum → audible range — from the same computeIC result as the trace, following the cursor, cross-fading between hovered ICs and never retriggering per pixel. The audible range is set by mapping 1/t_c to a calibrated reference pitch so frequency ratios hold across ICs. The open choices (θ alone or stereo θ / φ; whole-trajectory or windowed spectrum) are defined in pointer_channels §4; the chaotic anchor IC is defined in trajectory_viewing §1; the minimum trajectory length for a usable spectrum is measured; the spectral-entropy anchors (0.076 figure-eight, 0.177 chaotic) are checked to a calibrated tolerance. The spectrum runs in the inspector worker and costs the frame loop nothing. The artboard's "separations → pitch" selector is not built.

## References
- `docs/design/principia_scratchpad_pointer_channels.md` § "4. Audio-specific constraints, which are NOT the frame budget"
- `docs/design/principia_trajectory_viewing.md` § "1. The single mechanism"
- `docs/gui/principia_render_gui_spec.md` § "G2. Explore — the everyday view (`01_main.png`)"
- `docs/gui/principia_render_gui_spec.md` § "G8. Inspector — one IC, its trajectory, one timeline (`05_inspectors.png`)"
- `docs/gui/principia_render_gui_spec.md` § "G13. Where the artboards are overridden"
- `docs/design/principia_listen.md` § "1. What is heard"
- `docs/design/principia_listen.md` § "2. The spectrum"
- `docs/design/principia_listen.md` § "3. Pitch"
- `docs/design/principia_listen.md` § "4. Follow the head, or the whole run"
- `docs/design/principia_listen.md` § "6. Channels"
- `docs/design/principia_listen.md` § "7. Loudness"
- `docs/design/principia_listen.md` § "9. Events and effects"
- `docs/design/principia_listen.md` § "13. Tests (each with the arm that fires)"
- `docs/design/principia_listen.md` § "14. What the demo is not"

## Deliverables
- `crates/engine/src/inspector/sonify.rs` — spectrum of θ(t), φ(t), 1/t_c scaling, spectral entropy; runs in the inspector worker. The signal (§1), the spectrum, peaks, fallback, entropy and interval (§2), the pitch (§3), the windows and frames (§4), the channels (§6) and the loudness (§7), as `principia_listen.md` transcribes the demo's code; and §9's four effect inputs, R/R₀, Ṙ t_c/R, H and √(L_z²|E|), computed here for the scale-invariance test, their mappings and the audio graph TASK-M8-59's.
- `crates/gui/src/listen.rs` — audio out with cross-fade: natively a `cpal` stream on its own audio thread, fed by Listen's one synthesis graph (TASK-M8-59); the browser build plays the same graph's samples in TASK-M8-38's shell.
- `crates/validation/src/sonify_anchor.rs` — the entropy gate and the minimum-t measurement.
- Doc changes: `docs/design/principia_scratchpad_pointer_channels.md` §4 (the two open choices); `docs/design/principia_trajectory_viewing.md` §1 (the chaotic IC and horizon).
- Calibration proposals: the reference pitch (pitch range for the figure-eight and a set of chaotic ICs), and the entropy tolerance (spread under windowing and length choices), and Listen's readout entropy anchors, the figure-eight against Burrau 3:4:5 measured with prin-rs's integrator.
- The measurement of `L₆₀`, Lagrange's maximum shape rms under *Angles only* over `t ≤ 60`, recorded with its method in `principia_listen.md` §7, and `RMS_FLOOR` = 10 × max(4.9e-8, `L₆₀`).

## Acceptance tests
- `cargo test -p engine sonify_pitch_ratio` — two ICs with the same dynamical frequency ratio produce the same pitch interval.
- `cargo test -p gui listen_crossfade` — the audio buffer across an IC change has no discontinuity (no click).
- `cargo test -p engine sonify_input_is_theta_phi` — the audio path's input is only the hovered IC's computeIC trajectory, its series the selected Signal's, and under Angles only it is exactly the θ(t), φ(t) series; no separations-based mapping exists; control: a ψ series leaking into the input under Angles only fails.
- Review checklist (physics reviewer) of the pitch proposal — the proposal shows the resulting pitch range for the figure-eight and a set of chaotic ICs stays within the audible range; a reviewer checks the proposal and the human confirms the value at the M8 gate.
- Doc review of `docs/design/principia_scratchpad_pointer_channels.md` § "4. Audio-specific constraints, which are NOT the frame budget" — pointer_channels §4 states both choices; the reviewer checks they keep the trace and the sound one measurement (§2); the physics reviewer approves the doc change before merge.
- `cargo xtask gate sonify-entropy` (calibrated tolerance) — spectral entropy for the figure-eight ≈ 0.076 and for the chaotic reference ≈ 0.177; periodic < chaotic.
- `cargo xtask gate sonify-min-length` — a recorded measurement of spectral line resolution vs t gives the minimum t used by listen.
- Doc review of `docs/design/principia_trajectory_viewing.md` § "1. The single mechanism" — trajectory_viewing §1 gives the chaotic IC (as z or physical state) and the horizon of the measurement; the physics reviewer approves the doc change before merge.
- `cargo xtask gate sonify-entropy` — the proposal shows the entropy's spread under the spectrum's windowing and trajectory-length choices and a tolerance that still separates the two orbits in each pair (0.076 against 0.177 for θ(t); the figure-eight against Burrau 3:4:5 for Listen's readout); a reviewer checks the proposal and the human confirms the value at the M8 gate.
- `cargo test -p engine listen_signal` — the θ series' own spectrum has lines at multiples of the winding rate that e^{iθ}'s does not, and Listen's has none of them; Lagrange rotating under the default signal, over t ≤ 60 (the default Horizon), voices one line, its level above the min clamp; controls: θ used in place of e^{iθ} and the rotation channel dropped, each fail.
- `cargo test -p engine listen_winding_sign` — under Stereo by winding the figure-eight run forwards and time-reversed swap their side levels: each line's level on L forwards equals its level on R reversed, and on R forwards its level on L reversed, to 1 %; and forwards the sides differ, the strongest line's L and R levels unequal; controls: a real FFT (|X[k]| = |X[NF−k]|, so L = R) and the sign dropped, each fail the sides-differ or the swap arm.
- `cargo test -p engine listen_spectrum` — the figure-eight from its standard ICs (§12), t ≤ 60, the defaults, gives lines in exact 2:1, 3:2 and 4:3 ratios to ±5 cents; a channel with no line stays near silent beside the other on their shared scale; controls: a windowing error, or a peak-refinement error, each fail.
- `cargo test -p engine listen_no_silent_run` — every run with t_end > 0 that moves has at least one voiced line, the fallback included, over the known orbits, the same orbits cut short at t = 0.5, 1 and 2, the figure-eight's ICs with their velocities scaled to E = −3×10⁻⁴ and −10⁻⁴ (bound runs with small |E|, which a ±8-octave fit would leave silent), a moving run of two samples and one with t_end = 10⁻⁷; controls: the fallback removed, Fit to hearing capped at ±8 octaves, and the short runs' fallback removed (or their rates dropped under the 10⁻⁶ cut), each fail.
- `cargo test -p engine listen_scale_invariance` — a system and its copy scaled by α (positions ×α, velocities ×α^{−1/2}, so times ×α^{3/2}) give the same voiced peaks in Hz to 0.1 Hz and the same four effect inputs (§9); the known answer: Lagrange rotating (§12) over t ≤ 60 at shift 0 (Fit to hearing off, or the shift asserted 0) voices its line at f·t_c = 3√3/(2π) times f_ref, 181.94 Hz at 220, within ±5 cents; a bound run at E = −10⁻⁴ (the figure-eight's ICs, velocities scaled) is shifted past −8 octaves, its strongest line in 110–880 Hz, and the readout names t_c's branch on each side of E = 0; controls: a t_c or f_ref slip (a constant factor, e.g. |E|^{−3/2} for (2|E|)^{−3/2}, failing the known-answer arm), an effect input that is not scale-free, and the fit capped at ±8 octaves, each fail.
- `cargo test -p engine listen_follow` — follow mode past t_end voices nothing; the three windows' spans at sample head times equal §4's formulas; with nothing playing or scrubbing the whole run plays as one chord; control: a chord held past the end fails.
- `cargo test -p engine listen_loudness` — L₆₀ re-measured with prin-rs's computeIC at the defaults (§12's Lagrange rotating, every follow-mode frame's window and the whole-run chord within [0, 60]) over the start and its one-unit nudges gives a range that holds §7's record, and RMS_FLOOR = 10 × max(4.9e-8, L₆₀) is above all of it and below the perturbed orbit; Lagrange rotating under Angles only over t ≤ 60 reads level 0, its shape rms below RMS_FLOOR; a perturbed Lagrange (body 1's v_x × 1.01) under Angles only over t ≤ 60 sounds, its level above 0; the level follows √min(1, rms/0.1) within the clamps; controls: the floor removed (Lagrange sounds), the floor set so high that the perturbed Lagrange is silent, a record outside the range, and a floor within it, each fail.
- `cargo xtask gate listen-entropy` — the figure-eight's and Burrau 3:4:5's readout entropies, measured with prin-rs's computeIC at the defaults, are recorded with the proposal and the figure-eight's is below Burrau's; once confirmed, each lies within the calibrated tolerance of its anchor; the demo's 0.309 and 0.352 are evidence, not the anchors; the human confirms them at the M8 gate.
- `cargo xtask bench hover-listen-frame` — frame times with continuous hover + listen equal the no-hover baseline within noise; the work runs on the inspector worker.

## Notes
- pointer_channels §3 and §4 are normative; §3's per-frame-during-motion budget is TASK-M8-09's.
- Calibrations proposed here: the reference pitch, the entropy tolerance, and Listen's readout entropy anchors (confirmed with the same tolerance). Each value is confirmed by the human at the M8 gate; an unconfirmed one blocks the gate.
- Definitions written here: the two open choices in pointer_channels §4, and the chaotic anchor IC and horizon in trajectory_viewing §1. Each doc change carries the porting rule's "Removed lines" note and the physics reviewer's approval.
- **⚑ Physics review is required** on the signal, the pitch's scale invariance and the floor; the task does not merge on the code reviewer's word alone.
- The default signal adds the rotation; the fallback's measured minimum length sets the readout's warning; the spectral-entropy check stays a check of θ(t)'s spectrum, and Listen's entropy gets its own anchors; the analysis uses the code's last-half window and channels; the selector's "separations → pitch" row is stale; the analysis runs on the CPU in the inspector worker, never the GPU integrator nor frequency diffusion's FFT. This task's doc change to pointer_channels §4 is made here, so its doc review checks the build against it.
- The measurements in the Listen demo are evidence, not values; the tests measure prin-rs.
- Paused, Follow the head plays the whole run as one chord whatever the trace's length; a `Window` or `LastDt` trace is drawn as chosen; the row reads "of the default length".
- Fit to hearing shifts by any whole number of octaves, and a moving run with t_end ≤ 10⁻⁶ or fewer than three samples plays its mean rates; the tests assert with no exceptions; the readout names t_c's branch.
