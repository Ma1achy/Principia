# TASK-M8-103 — The Chart builder's composition panels

- **Milestone:** M8
- **Depends on:** TASK-M2-58, TASK-M8-18, TASK-M2-68, TASK-M2-69, TASK-M2-71, TASK-M2-73, TASK-M2-65
- **Reviewers:** code, qa, physics, gui
- **Pitfalls:** none
- **Size:** ~500 lines

## Goal
§ G7's axes become primitive, warp, extension and what is held; a chart gains its pair map and constraints; the Domain preview shows why.

## References
- `docs/design/principia_chart_composition.md` § "2. The two layers"
- `docs/design/principia_chart_composition.md` § "6.3 The Domain preview shows why"
- `docs/gui/principia_render_gui_spec.md` § "G7. Chart builder (`03_chartbuilder.png`)"

## Deliverables
- `crates/gui/src/windows/chart_builder/`: the panels; the mock's first.

## Acceptance tests
- `cargo xtask screenshot 03_chartbuilder` and `cargo test -p gui composition_panels` — a refused pair shows its reason, a labelled pair runs, a saved composed chart reopens bitwise; control: a refused pair offered as Apply.

## Notes
- What to try: on `cargo run -p gui --features mock`, build a pair the table refuses, and read the Domain preview.
- Built: each axis's warp and extension, the pair map, hold `E` and hold `L_z`; a saved preset keeps them bit for bit;
  the Domain preview's line reads the validator's refusal (name and text) or its labels.
- Not built: the exponential pair map (the engine has none), a per-axis held quantity, a numerical axis's seam drawn, a
  quick render or Apply for a pair that lowers to the CPU batch (the builder draws registered charts and latent planes
  only).
