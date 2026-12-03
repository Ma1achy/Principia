# TASK-M7-42 — The line engine: its overlay pass, data model and styles, polylines with dashes by arc length, smart ink and labels

- **Milestone:** M7
- **Depends on:** TASK-M7-21, TASK-M7-02
- **Reviewers:** code, gui
- **Pitfalls:** none
- **Size:** ~1200 lines, the tests included

## Goal
The line system's engine, outside the node graph: its overlay pass after the gamut clamp and before the colour-vision simulation; `LineStyle`, `LabelStyle`, `LineRef`, `ContourSet`, `Trace`, `Axes`, `Lines`; polylines with dashes by arc length, outline then stroke; smart ink (LightDark, KeepHue); labels along lines. No line setting touches the sim key.

## References
- `docs/design/principia_lines.md` § "1. What it is"
- `docs/design/principia_lines.md` § "2. Where it sits"
- `docs/design/principia_lines.md` § "3. The data model"
- `docs/design/principia_lines.md` § "5. Drawing a line"
- `docs/design/principia_lines.md` § "6. Smart ink"
- `docs/design/principia_lines.md` § "7. Labels"
- `docs/contracts/principia_render_contract.md` § "Part 4 — Semantic rules"
- `docs/design/principia_colour_composition.md` § "4.3 Display stage (terminal, outside the pipeline)"

## Deliverables
- `crates/render/src/lines/` (the pass, the model, the drawing, smart ink, labels), wired into the display stage after `gamut_clamp`.
- Tests `lines_pass`, `line_model`, `dash_continuity`, `smart_ink`, `line_labels`.

## Acceptance tests
- `cargo test -p render lines_pass` — with a contour set on, the stain's output buffer before the pass is bit-identical to the same frame with lines off; under a CVD mode the lines are simulated too; every line setting changed in turn leaves the sim key and quad requests unchanged (no re-integration); controls: a pass placed before the gamut clamp clips a line's colour, and a line edit that bumps the sim key, each fail.
- `cargo test -p render line_model` — a LineRef override changes only its field; editing the library's style updates every line naming it; a Lines value round-trips through its canonical serialisation bitwise; LineStyle has no units field (every length is base px); control: an override that forks the style stops following it.
- `cargo test -p render dash_continuity` — measured dash lengths along a long dashed contour are constant to 0.5 px; outline and stroke dashes align; control: the per-segment renderer, which restarts the pattern, fails.
- `cargo test -p render smart_ink` — over a split background the ink differs on the two sides and stays put within the hysteresis band; KeepHue keeps the hue within 1° in OKLCH; control: hysteresis 0 flickers on a mottled strip (the ink changes more than once along it).
- `cargo test -p render line_labels` — labels every spacing px along a contour, upright, none overlapping; the top set's labels kept where two collide; "−" (U+2212) in negatives; control: placement in reverse list order keeps the lower set's label.

## Notes
- **Where the pass sits:** after the gamut clamp, before CVD simulation.
- **The mock gains no line system**.
- **Lengths:** `LineStyle` has no `units` field and `PrintPt` is retired; every length is base px, scaled by TASK-M7-70. The `line_model` test includes the no-`units` arm.
