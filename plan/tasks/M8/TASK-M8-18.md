# TASK-M8-18 — Chart builder window: axis kinds, presets, domain preview, quick render, Apply (03_chartbuilder.png)

- **Milestone:** M8
- **Depends on:** TASK-M8-89, TASK-M4-17, TASK-M5-05, TASK-M6-28, TASK-M6-45, TASK-M2-37, TASK-M8-87
- **Reviewers:** code, qa, physics, gui
- **Pitfalls:** none
- **Size:** ~500 lines

## Goal
The Chart builder window builds a chart from two axes, each of a kind: a latent direction (a normalised mix of the eight z components, normalise showing |q|), a physical quantity (with a range and what is held fixed per the kind-2 residual convention), or a Burrau dimension (Euclid (m, n) → the primitive triple, with the neighbourhood swept). Presets are saved pairs of axes (Save, Duplicate, Delete). The Domain preview shows the admissible region from the chart's `validate(u, v)`, the forbidden region hatched, the view rectangle, the boundary formula and "forbidden in view: N%". A quick render (e.g. 64 × 64 at a short horizon) runs at the view's aspect. The footer checks q₁ · q₂ = 0, lists the hidden directions and the residual, and offers Revert / Apply (Apply emits the chart SetFields).

## References
- `docs/gui/design/GUI_DESIGN_NOTES.md` § "03 Chart builder"
- `docs/gui/principia_render_gui_spec.md` § "G7. Chart builder (`03_chartbuilder.png`)"
- `docs/gui/principia_render_gui_spec.md` § "11. Presets = whole graphs"
- `docs/design/principia_memory_tiers.md` § "7. The "are you sure?" safety system (three severities, none blocking)"

## Deliverables
- `crates/gui/src/windows/chart_builder/{axes,presets,domain_preview,quick_render,footer}.rs`.
- `crates/engine/src/chart_preview.rs` — forbidden fraction over a uniform grid via `validate`; the quick render as a prebake-style uniform job.
- Presets stored in ViewUI-side user storage (not engine state).
- Tests: `preset_crud`, `forbidden_fraction`, `footer_orthogonality`, `normalise_unit_q`; screenshot cases `03_chartbuilder/{latent,physical,burrau}`, `03_chartbuilder/previews`.

## Acceptance tests
- `cargo xtask screenshot 03_chartbuilder` (each axis kind) and `cargo test -p gui normalise_unit_q` — screenshot of each axis kind against 03_chartbuilder.png; normalise sets |q| = 1.
- `cargo test -p gui preset_crud` — save, duplicate, edit and delete a preset; the list reflects each; a saved preset stores its base point, centre and window, which a duplicate keeps and the section resets and Home of the saved preset read back exactly; control: a saved preset whose resets fall back to another preset's values fails.
- `cargo test -p engine forbidden_fraction` and `cargo xtask screenshot 03_chartbuilder` — N% equals the fraction of a uniform grid over the view that validate rejects; screenshot against 03_chartbuilder.png.
- `cargo xtask screenshot 03_chartbuilder` (quick render) — screenshot against 03_chartbuilder.png.
- `cargo test -p gui footer_orthogonality` — non-orthogonal q₁, q₂ shows the check failing; Revert restores the prior chart; Apply emits the chart SetFields.
- Definition: the chart-preset, Your-stains and warning-suppression stores written into render_gui_spec §G7 ("Where the builder's stores live") and §11, for the physics reviewer to approve.

## Notes
- A saved preset stores its home values: with its axes, it stores its base point, centre and window, which the section resets and Home read. TASK-M6-45 defines the three in render_gui_spec §G2 and §G7 and builds them on the mock; this task stores them with each saved, duplicated or edited preset.
- TASK-M6-28 builds the Chart builder's frame on the mock engine, its previews square; this task depends on it and wires it to the real chart system, keeping every requirement it closes.
- "forbidden in view" counts a visible pixel only if every axis is inside its primary range, a domain-hatched pixel leaves both the count and the total, and only validity failures are forbidden. `forbidden_fraction` counts, over `[0,1]²`, the cells `Chart::validate` does not pass (`Project`, `Clamp` and `Reject` all fail); counting past `[0,1]²` by each axis's extension type is the extension-type classifier's, which joins it when that lands. With the egui layer shown the view is `[0,1]²`, where nothing changes. A physical-quantity axis is affine past `[0,1]²`.
- The Chart builder's Domain preview (§G7) is a builder tool, not a presentation view, and keeps its hatch and its "forbidden in view" count. Whether a Chart-builder chart can fail inside its own square, and so whether it gets the debug view's in-square warning, is carried by TASK-M8-47, which depends on this task.
- Every physical-quantity axis, the energy, `L_z`, the virial ratio and the mass ratio included, is warped to its feasible range by default (the mass ratio through the mass link), its linear mapping an option (TASK-M2-37, a dependency); the warps not written are TASK-M2-37's; the Domain preview's N% is 0 inside the square under the warp. Saved charts share the presets' store.
- The read-only links and the warp previews are TASK-M8-52's, after this task.
- TASK-M8-103 extends these panels; nothing here changes.
- A saved preset whose chart isn't two latent axes at one scale stores its whole saved triple `(z₀, q₁, q₂)` as its home view. On a saved non-latent or unequal-scale preset the zoom row reads 1× at the saved view, zoom relative to what was saved (render_gui_spec § G2).
