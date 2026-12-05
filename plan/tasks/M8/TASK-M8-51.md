# TASK-M8-51 — The line system's open questions: the stain's expression syntax and the ledger's fields, the trace fade's proxy, trace labels winning, Screen contour the default

- **Milestone:** M8
- **Depends on:** TASK-M7-43, TASK-M8-49, TASK-M8-50
- **Reviewers:** code, qa, gui, physics
- **Pitfalls:** none
- **Size:** ~400 lines, the tests included

## Goal
Settle the line system's open questions: (1) contour expressions typed in the stain's expression syntax and (2) any ledger-declared payload field at the playhead; (3) the trace fade by the proxy where the chart defines it, no fade elsewhere, said so; (4) trace labels win; (6) Screen contour the default, smart ink opt-in. Part (5), class edges, is TASK-M8-50's; part (3)'s general distance is TASK-M8-54's.

## References
- `docs/design/principia_lines.md` § "11. Open questions"
- `docs/design/principia_lines.md` § "4.1 The expression"
- `docs/design/principia_lines.md` § "7. Labels"
- `docs/design/principia_lines.md` § "8. Traces"
- `docs/design/principia_lines.md` § "6. Smart ink"

## Deliverables
- The above, in `crates/render/src/lines/` and the contour-set editor.
- Tests `contour_syntax`, `label_collisions_traces`, `trace_fade`, `contour_default_style`.

## Acceptance tests
- `cargo test -p render contour_syntax` — a contour expression is typed in the stain's expression syntax and parses to §4.1's tree, errors reported at their position; every payload field the generation root's ledger declares is accepted as a playhead variable, an undeclared name refused.
- `cargo test -p render label_collisions_traces` — where a contour label and a trace's tick label overlap, the trace's tick label is kept and the contour label skipped; among contour sets §7's list order stands.
- `cargo test -p render trace_fade` — a trace's fade off the plane uses the proxy where the chart defines it (opacity falls with the scale-normalised Jacobi momentum magnitude down to a floor); on every other chart there is no fade and the trace's settings say so.
- `cargo test -p gui contour_default_style` — a new contour set takes the Screen contour style with smart ink off; smart ink is a per-set option the user turns on.

## Notes
- **Physics reviews** part (3): where the proxy is defined; the general distance, which needs the encode and a metric, is TASK-M8-54's.
- Nothing depends on this task but TASK-M8-54.
