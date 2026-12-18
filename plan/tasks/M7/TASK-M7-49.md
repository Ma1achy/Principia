# TASK-M7-49 — Chart position's Picture base, the fade off the slice and the ensemble's nominal copy

- **Milestone:** M7
- **Depends on:** TASK-M7-48, TASK-M7-44
- **Reviewers:** code, gui
- **Pitfalls:** none
- **Size:** ~650 lines, the tests included

## Goal
Image mode: a picture laid on the target's square pulled back through the flow, mirror-repeated and dimmed past it by default, the built-ins and an uploaded picture as a render-side texture; the wrap mode past the square (Repeat, Mirror or Clamp) and separate dim setting, Mirror and dim on by default so every saved stain renders as before, and the tileable checkerboard; the opt-in fade off the slice; the ensemble's nominal copy. **SM2 is a hard constraint:** no change to `SimState`, the payload, the `ICDescriptor` or any layout. The field is derived at read in the fragment stage from data it already has (`r, p` at the playhead, the masses, the `state` lane, the WGSL encode). If anything turns out to need a stored field, stop and queue it in `REVIEW_QUEUE.md`; do not add one.

## References
- `docs/design/principia_state_map.md` § "SM8. Image mode"
- `docs/design/principia_state_map.md` § "SM10. Time, ensemble and fade"
- `docs/design/principia_colour_composition.md` § "3. The `ctx` contract"
- `docs/design/principia_state_map.md` § "SM12. Tests (each with the arm that fires)"

## Deliverables
- The Picture base and its bind group, the built-in pictures, the upload path (a `RenderState` field, its tier in the tier table), the fade (`crates/render/`).
- Tests `chart_position_picture`, `chart_position_fade`.
- The wrap mode and the dim setting (`RenderState` fields beside the picture) and the "Checkerboard, tileable" built-in, transcribed from SM8's *Transcribed from the prototype* paragraph; tests `chart_position_picture_wrap`, `chart_position_tileable_checker`.
- The wrap mode named in the hovered pixel's readout, under the legend's Chart position block (`crates/gui/src/explore/legend.rs`, `readout`).

## Acceptance tests
- `cargo test -p render chart_position_picture` — at t = 0 on the view's own chart the picture is reproduced at the square's texels; past the square, at the defaults (Mirror, dim on), it is the mirror image at 0.62; the grid's red and blue bars sit on the top and left edges; with Displacement in the brightness slot, Replace-L sets the Picture's L as over a Gradient base; controls: the brightness skipped under a Picture, a wrapped (not mirrored) extension at the defaults, an undimmed outside, and a picture stored in a sim struct, each fail.
- `cargo test -p render chart_position_fade` — off by default; on, the opacity is the trace's max(0.18, e^{−d/1.2}), the same function the trace's fade evaluates, a non-finite d at the floor; not offered on another target; the colour reads copy 0 only; controls: a fade on by default, a fade on another target, the prototype's max(0.18, 1/(1 + (d/0.35)²)) in place of the trace's, and a mean over the copies, each fail.
- `cargo test -p render chart_position_picture_wrap` — Wrap arm: the same Picture under Repeat and under Mirror is identical on [0, 1)², s = 0 included, and differs past the square; at the square's closed far edge s = 1, which is inside it (SM8), Repeat reads texel 0 and Mirror texel N − 1, asserted on a sweep that reaches s = 1 on each axis; Repeat is s − ⌊s⌋, Mirror the triangle wave, Clamp the edge texel (max(0, min(1 − 10⁻⁹, s))); dimming (×0.62) applies past the square only, with the tickbox on, whatever the wrap mode; Wrap defaults bitwise: a stain saved without the wrap and dim fields loads at Mirror with dimming on and renders bitwise as the earlier look-up (mirrored, always dimmed past the square), and a Gradient 2D and a Palette hex stain render bitwise with the fields present and absent; controls: a wrap setting that is not wired through (Repeat rendering as Mirror), the edge rule moved (s = 1 read as texel N − 1 under Repeat), the default wrap flipped to Repeat, the default dim flipped off, an old Gradient 2D stain loading as the Torus (or any Gradient other than 2D), and a Palette hex stain whose tiling or count changes when the Torus's Repeats field is present, each fail.
- `cargo test -p render chart_position_tileable_checker` — "Checkerboard, tileable" is 8 × 8 cells, cell (i, j) the Torus at its centre (θ = 2π(i + ½)/8, φ = 2π(j + ½)/8), chroma × 0.8, r_L × 0.8 about L₀, ± 0.07 in L by parity, 0 of 64 cells at a channel limit; Tileable checker seam: under Repeat the cell across each seam has opposite parity and the colour difference across the seam equals that between neighbouring cells inside (along x every neighbouring step in the row; along y the picture's own step from cell 7 to cell 8, which wraps to cell 0); the existing Checkerboard is unchanged; control: the old checkerboard silently substituted (its parity holds under Repeat, its colour ramp jumps at the seam) fails.

## Notes
- The Picture inspector's controls (the image picker) are TASK-C7-02's, which builds the inspector they sit in; this task keeps the render side. It keeps the gui reviewer because the picture's look on the figure (mirror-repeated, dimmed past the square) and the fade are GUI-facing.
- TASK-M7-44 builds the tier table, where the picture takes its tier.
- **The wrap mode and the tileable checkerboard:** Wrap defaults bitwise needs the app, so it is this task's; on the prototype's transcription (`docs/incoming/2026-10-21_state_map_tiling/checks/r543_tiling_check.py`) version 9's look-up at its defaults equals version 8's on every texel. The inspector's controls are TASK-C7-01's. The tileable checkerboard's 0.8, 0.8 and 0.07 are calibration-register entries, proposed here.
- One fade everywhere, the trace's `max(0.18, e^{−d/1.2})`, and the brightness slot applying under a Picture as under every base.
