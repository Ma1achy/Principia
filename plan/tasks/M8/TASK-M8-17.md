# TASK-M8-17 — Inspector: Create & locate, degeneracy routing, and the honest CPU / GPU comparison

- **Milestone:** M8
- **Depends on:** TASK-M8-14, TASK-M8-16, TASK-M8-90, TASK-M4-13
- **Reviewers:** code, qa, physics, gui, perf
- **Pitfalls:** PIT-10, PIT-1.7
- **Size:** ~500 lines

## Goal
The Create & locate tab builds an IC, shows where it lands in z and its distance from the slice, and offers lock the view on it, centre a slice through it, mark it in the figure, and keep it. Past a calibrated conditioning threshold the Inspector switches from chart-encode to direct-physical-inject and flags it; for non-degenerate configs it runs both paths and reports their difference. The shape-divergence comparison, on by default in the Inspector (in the Trajectory panel for a pinned or kept trajectory, not while following the cursor), dispatches a one-pixel f32 GPU trace of the clicked IC through the survey kernel, in bounded chunks, and one for the nudged f32 run, and draws its dense n(t) over the CPU curve; CPU and GPU outcome class, escaper and t_end are shown side by side, and disagreement in a regular region is a pipeline bug. The footnote uses trajectory_viewing §5's honest wording.

## References
- `docs/design/principia_honesty_precision.md` § "3.4 Where it lives"
- `docs/gui/principia_render_gui_spec.md` § "G8. Inspector — one IC, its trajectory, one timeline (`05_inspectors.png`)"
- `docs/gui/design/GUI_DESIGN_NOTES.md` § "05 Inspector — one IC, its trajectory, one timeline"
- `docs/notes/ic_inspector_scratchpad.md` § "Bridges to the main view"
- `docs/notes/ic_inspector_scratchpad.md` § "Degeneracy routing"
- `docs/design/principia_trajectory_viewing.md` § "5. What is honestly comparable (click inspector)"

## Deliverables
- `crates/gui/src/windows/inspector/create_locate.rs` — the four actions as SetFields (lock fields, z₀) and ViewUI edits (mark, keep).
- `crates/engine/src/inspector/routing.rs` — conditioning threshold, direct-inject path, two-path diff.
- `crates/engine/src/inspector/gpu_trace.rs` — the on-demand one-pixel f32 trace job writing n(t) (a sanctioned pull, one in flight).
- `crates/gui/src/windows/inspector/comparison.rs` — side-by-side classification and the footnote text.
- Calibration proposal: κ over near-degenerate and random ICs, the threshold and the two-path agreement tolerance.

## Acceptance tests
- `cargo test -p gui create_locate_actions` — build an IC: 'mark' draws a crosshair at z's projection on the current slice; 'lock' sets the lock fields to that z; 'centre' sets z₀; 'keep' adds a kept orbit.
- `cargo test -p engine degeneracy_routing` (calibrated threshold and tolerance) — a near-degenerate IC flips to direct inject with a flag; random non-degenerate ICs show agreeing paths.
- `cargo xtask gate inspector-routing` — the proposal measures κ and the chart-encode vs direct-inject difference over near-degenerate and random ICs and states both values; recorded in decisions.md; a reviewer checks the proposal and the human confirms the value at the M8 gate, then it is recorded in `decisions.md`.
- `cargo test -p engine shape_divergence_overlay` — on by default in the Inspector, opening it dispatches one f32 job (and one for the nudged f32 run); in the Trajectory panel the comparison runs for a pinned trajectory and not while following the cursor (control: a panel that runs it on hover fails); for a periodic IC the two curves coincide to f32 tolerance on the sphere and in real space.
- `cargo xtask gate inspector-classification-regular` — on a regular-region fixture of ICs, CPU and GPU classification agree for every IC.
- Review checklist (physics reviewer) — the shipped footnote text matches trajectory_viewing §5's wording.

## Notes
- The on-demand GPU trace needs a dense n(t) output buffer outside the generation-root ledger; its shape is for the implementer to propose within trajectory_viewing §5 ("one trajectory's history is trivial memory") and the physics reviewer to check.
- Calibrations proposed here: the conditioning threshold and the two-path agreement tolerance. Each value is confirmed by the human at the M8 gate; an unconfirmed one blocks the gate.
