# TASK-M8-51 — The line system's open questions as R-509 rules them: the stain's expression syntax and the ledger's fields, the trace fade's proxy, trace labels winning, Screen contour the default

- **Milestone:** M8
- **Depends on:** TASK-M7-43, TASK-M8-49, TASK-M8-50
- **Reviewers:** code, qa, gui, physics
- **Pitfalls:** none
- **Size:** ~400 lines, the tests included

## Goal
Apply R-509's answers to RQ-377: (1) contour expressions typed in the stain's expression syntax and (2) any ledger-declared payload field at the playhead; (3) the trace fade by the proxy where the chart defines it, no fade elsewhere, said so; (4) trace labels win; (6) Screen contour the default, smart ink opt-in. Part (5), class edges, is TASK-M8-50's; part (3)'s general distance is TASK-M8-54's. *Was:* "Apply RQ-377's rulings: … Part (5), class edges, has no requirement (nothing waits)."

## References
- `docs/design/principia_lines.md` § "11. Open questions"
- `docs/design/principia_lines.md` § "4.1 The expression"
- `docs/design/principia_lines.md` § "7. Labels"
- `docs/design/principia_lines.md` § "8. Traces"
- `docs/design/principia_lines.md` § "6. Smart ink"

## Deliverables
- Per RQ-377's ruling, in `crates/render/src/lines/` and the contour-set editor.
- Tests `contour_syntax`, `label_collisions_traces`, `trace_fade`, `contour_default_style`.

## Acceptance tests
- `cargo test -p render contour_syntax` — REQ-RENDER-097's verify.
- `cargo test -p render label_collisions_traces` — REQ-RENDER-098's verify.
- `cargo test -p render trace_fade` — REQ-GUI-249's verify.
- `cargo test -p gui contour_default_style` — REQ-GUI-250's verify.

## Notes
- **Physics reviews** part (3): where the proxy is defined; the general distance, which needs the encode and a metric, is TASK-M8-54's.
- **No longer waiting (R-509 rules RQ-377).** Nothing depends on it but TASK-M8-54. *Was:* "A leaf task waiting for RQ-377".
