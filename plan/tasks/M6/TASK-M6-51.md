# TASK-M6-51 — The GUI track: a latent view saved at a tilt, tilted again in the orthonormal frame of its projected targets, the stored pair kept ⚑

- **Milestone:** M6
- **Depends on:** TASK-M6-49, TASK-M2-63, TASK-M2-64
- **Reviewers:** code, qa, gui, physics
- **Pitfalls:** none
- **Size:** ~200 lines, the tests included

## Goal
On the mock engine, a latent view saved as a chart at a tilt offers as its tilt targets the named dimensions other than its first parent's axes, each projected off the saved plane and normalised, the vanishing ones dropped; both tilt maps act in the orthonormal frame `(q̂₁, q̂₂⊥, t̂)` and carry the stored pair, so it is kept and the view reopens bitwise; its Tilt section and the compass's tilt mode, guarded until now (TASK-M6-49), are enabled.

## References
- `docs/gui/principia_render_gui_spec.md` § "G2. Explore — the everyday view (`01_main.png`)"
- `docs/design/principia_chart_reference.md` § "1.1 Affine slices — the "no tilt" case"

## Deliverables
- The frame, targets and carried pair in the GUI's `View::basis` and the Tilt section's target dropdowns (`crates/gui/src/explore/manifold_view/`), and TASK-M6-49's guard lifted.
- Test `saved_tilted_chart_tilt`.

## Acceptance tests
- `cargo test -p gui saved_tilted_chart_tilt` — a view at τ = (30°, 20°) into one target under Sheet and under Lean, saved, then tilted again: the dropdowns list the six named dimensions other than the first parent's axes, the earlier target listed as "<name> ⊥ (projected)"; under Sheet the frame's images are orthonormal to 1e-12 across a grid of angles including m > 90° and the carried pair keeps its Gram matrix; a plane saved with a named dimension in it drops that one; at zero tilt (z₀, q₁, q₂) are bit-identical to the saved ones; controls: a target not projected (Sheet's images then not orthonormal), a pair renormalised to q̂₂⊥ (the Lean-saved tilt then jumps at τ → 0), and Lean's images (not orthogonal off the axes), each fail; review (physics).

## Notes
- **⚑ Physics review is required**: the tilt maths on a non-orthonormal saved pair; it does not merge on the code reviewer's word alone.
- **A leaf task**: nothing depends on it. Numbered past the links port's TASK-M6-50.
- The plane's own named dimensions are its first parent's axes; a dimension vanishes at `|t|² ≤ 10⁻¹²`; the tilted pair is the stored pair carried by the map, `(M q₁, M q₂)`, which keeps a Lean-saved pair's tilt continuous at `τ = 0`; orthonormality is checked on the frame's images. The qa test of TASK-M6-49's guard (the tilt-saved arms of `saved_latent_chart`) changes in this task's qa commit, the guard being lifted here.
