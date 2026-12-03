# TASK-M6-51 — The GUI track: a latent view saved at a tilt, tilted again in the orthonormal frame of its projected targets, the stored pair kept ⚑

- **Milestone:** M6
- **Depends on:** TASK-M6-49, TASK-M2-63, TASK-M2-64
- **Reviewers:** code, qa, gui, physics
- **Pitfalls:** none
- **Size:** ~200 lines, the tests included

## Goal
On the mock engine, a latent view saved as a chart at a tilt offers as its tilt targets the named dimensions other than its first parent's axes, each projected off the saved plane and normalised, the vanishing ones dropped; both tilt maps act in the orthonormal frame `(q̂₁, q̂₂⊥, t̂)` and carry the stored pair, so it is kept and the view reopens bitwise (R-514, ruling RQ-404; R-475 L4); its Tilt section and the compass's tilt mode, guarded until now (TASK-M6-49), are enabled. *Was:* "On the mock engine, a latent view saved as a chart at a tilt offers the tilt targets, and each tilt map acts on its saved pair, as RQ-404 rules; its Tilt section, dimmed meanwhile (TASK-M6-49), is enabled."

## References
- `docs/gui/principia_render_gui_spec.md` § "G2. Explore — the everyday view (`01_main.png`)"
- `docs/design/principia_chart_reference.md` § "1.1 Affine slices — the "no tilt" case"

## Deliverables
- R-514's frame, targets and carried pair (I1 to I5) in the GUI's `View::basis` and the Tilt section's target dropdowns (`crates/gui/src/explore/manifold_view/`), and TASK-M6-49's guard lifted. *Was:* "Per RQ-404's ruling, in the GUI's `View::basis` and the Tilt section's target dropdowns (`crates/gui/src/explore/manifold_view/`)."
- Test `saved_tilted_chart_tilt`.

## Acceptance tests
- `cargo test -p gui saved_tilted_chart_tilt` — REQ-GUI-265's verify.

## Notes
- **⚑ Physics review is required**: the tilt maths on a non-orthonormal saved pair; it does not merge on the code reviewer's word alone.
- **A leaf task waiting for RQ-404** (`rq: RQ-404` on REQ-GUI-265): nothing depends on it. *Superseded by the R-514 note below as to the wait; kept as history.* Numbered past the links port's (unmerged) TASK-M6-50 (applied per R-369).
- **R-514 (20 Oct 2026) rules RQ-404:** nothing waits. Decided per R-369 under physics review: the plane's own named dimensions are its first parent's axes (I2); a dimension vanishes at `|t|² ≤ 10⁻¹²`, REQ-GUI-203's threshold (I2); the tilted pair is the stored pair carried by the map, `(M q₁, M q₂)`, which keeps a Lean-saved pair's tilt continuous at `τ = 0` (I4, flagged); C5 is checked on the frame's images (I5). The qa test of TASK-M6-49's guard (REQ-GUI-240's tilt-saved arms) changes in this task's qa commit, the guard being lifted by this ruling (applied per R-369, R-514 I6).
- *9 Nov 2026:* the chart core is M2's, so this header follows plan/tasks.yaml. *Was:* "Depends on: TASK-M6-49".
