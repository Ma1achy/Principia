# TASK-M8-70 — The instrument stays honest in the GUI: the "Print: …" badge in the header strip, Styled / Plain export defaulting to Plain, and every readout blind to the print

- **Milestone:** M8
- **Depends on:** TASK-M8-68, TASK-M8-32, TASK-M8-22, TASK-M8-34, TASK-M8-14, TASK-M8-87
- **Reviewers:** code, gui, perf
- **Pitfalls:** none
- **Size:** ~400 lines, the tests included

## Goal
While a Print graph other than Plain is active the figure's header strip names it ("Print: Linocut"), never over the figure, and hides it while a debug view bypasses the print; the export dialog offers Styled and Plain and defaults to Plain for figure export, the graph travelling in the record either way; and the Inspector, Measure, the legend, the colour readout under the cursor and area statistics read the pre-print colours (the GUI's half of §11 test 2).

## References
- `docs/design/principia_print_graph.md` § "3. What never changes because of it"
- `docs/design/principia_print_graph.md` § "11. Tests (each with an arm that can fail)"
- `docs/gui/principia_render_gui_spec.md` § "Display — the last stages"
- `docs/gui/principia_render_gui_spec.md` § "Export & share"

## Deliverables
- The badge in the header strip; the Styled / Plain choice in the Export & share window; the readouts' sources asserted pre-print.
- Screenshot case `print_badge`; tests `print_badge`, `print_export_choice`, `print_readouts_blind`.

## Acceptance tests
- `cargo xtask screenshot print_badge` and `cargo test -p gui print_badge` — under Linocut the header strip reads "Print: Linocut" and the badge's rect is disjoint from the plot's; under Plain no badge; with Linocut set and View › Debug view on, no badge, and turning the debug view off brings it back; controls: a badge drawn in the canvas corner fails the disjointness check, and a badge that ignores the debug view fails the debug arm.
- `cargo test -p gui print_export_choice` — with Linocut active the dialog opens on Plain and the exported pixels equal the Plain render; Styled exports the printed pixels; both records carry the graph; control: a dialog that defaults to Styled fails.
- `cargo test -p gui print_readouts_blind` — with a heavy preset active every listed readout reads bitwise what it reads under Plain; mutation arm: a colour readout wired after the print stage fails.

## Notes
- Reviewers: the gui and perf reviewers for the Print graph; the physics reviewer for the field inputs only.
- The header claims only what is drawn, so the badge is hidden while a debug view bypasses the print and returns when it closes.
- This task runs on the real engine, so where it depended on a task that moves to the mock it depends on that task's real-engine side: TASK-M8-05 by TASK-M8-87.
