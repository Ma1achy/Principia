# TASK-M7-67 — `through_medium` in the line renderer: two passes with complementary filters, the sets drawn through before the Print graph, smart ink reading each pass's figure

- **Milestone:** M7
- **Depends on:** TASK-M7-42, TASK-M7-26
- **Reviewers:** code, gui, perf
- **Pitfalls:** none
- **Size:** ~350 lines, the tests included

## Goal
`LineStyle.through_medium` (default false, a `LineRef` override allowed): the one line renderer called twice with complementary filters, the sets marked through composited onto the stain's output before the Print graph, every other set after the gamut clamp and before the colour-vision simulation. Axes are a line set, so the switch applies. Smart ink reads the printed figure to the clamp for a set drawn over and the stain's output for a set drawn through. §11 test 6.

## References
- `docs/design/principia_print_graph.md` § "2. Where it sits"
- `docs/design/principia_print_graph.md` § "7.3 Lines"
- `docs/design/principia_print_graph.md` § "11. Tests (each with an arm that can fail)"
- `docs/design/principia_lines.md` § "2. Where it sits"
- `docs/design/principia_lines.md` § "3. The data model"
- `docs/design/principia_lines.md` § "6. Smart ink"
- `docs/design/principia_colour_composition.md` § "4.3 Display stage (terminal, outside the pipeline)"

## Deliverables
- `crates/render/src/lines/` — the `through_medium` field and the second call before the print stage.
- Test `lines_through_medium`.

## Acceptance tests
- `cargo test -p render lines_through_medium` — a contour set drawn over renders identically with and without a Print graph; marked through, it differs; axes follow the same switch; smart ink over a printed figure takes its luminance from the printed picture, and through from the stain's output; a set whose `LineRef` overrides `through_medium` to true while its `LineStyle` says false draws through, identical to a set whose style says true, and the reverse override draws over; controls: a single pass that draws every set after the Print graph fails the through arm, an engine that ignores the `LineRef` override fails the override arm, and a set drawn over placed before the gamut clamp fails the over arm.

## Notes
- The line set's "Through the medium" box is TASK-M8-68's.
- The gui and perf reviewers review the Print graph; the physics reviewer reviews the field inputs only.
