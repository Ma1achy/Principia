# TASK-M6-49 — The GUI track: Save view as chart on the mock — the button and View entry, the Saved group, provenance, one undo entry, the oblique latent chart reopened bitwise

- **Milestone:** M6
- **Depends on:** TASK-M6-48, TASK-M6-45, TASK-M6-46, TASK-M6-47, TASK-M2-64
- **Reviewers:** code, qa, gui
- **Pitfalls:** none
- **Size:** ~450 lines, the tests included

## Goal
Save view as chart (button after Chart builder…, View entry after Debug view): one undo entry switching to a new saved chart in the preset selector's Saved group, "Saved <n>", renamed inline, its provenance shown; the saved charts the GUI's own settings. On the mock a latent view saves as the oblique chart `(z₀, q₁, q₂)` exactly and reopens bitwise at zero tilt; it can be tilted and saved again.

## References
- `docs/gui/principia_render_gui_spec.md` § "G2. Explore — the everyday view (`01_main.png`)"
- `docs/design/principia_chart_reference.md` § "1.1 Affine slices — the "no tilt" case"
- `docs/contracts/principia_gui_state_contract.md` § "2. The editable state is the entire coupling surface"

## Deliverables
- `crates/gui/src/explore/manifold_view/chart.rs` (the button, the Saved group, rename, provenance), `top_bar.rs` (the View entry, R-475 L1), the GUI's settings store for saved charts.
- Tests `save_view_as_chart`, `saved_latent_chart`; a capture case `mock_saved_chart`.

## Acceptance tests
- `cargo test -p gui save_view_as_chart` and `cargo xtask screenshot 01_main` (`mock_saved_chart`) — REQ-GUI-239's verify.
- `cargo test -p gui saved_latent_chart` — REQ-GUI-240's verify (C8).

## Notes
- **A GUI-track task**: it merges once its reviews pass and CI is green.
- **qa's files:** `xtask/tests/qa_TASK-M6-24.rs`'s `check_01_main` (the 01_main case names, "and no other") gains `mock_saved_chart` (and TASK-M6-48's `mock_tilt_map_selector`) in the qa commit of the task that adds the case, as R-468 E9 did for `mock_f3_fit` (applied per R-369).
- **Depends on TASK-M6-46 and TASK-M6-47**: the View entries' order.
- **Review round 2 of PR #255 (gui review 5587650119, G12; applied per R-369):** on a chart saved at a tilt the compass's tilt mode is refused too while RQ-404 is open, a tilt-mode drag and the tilt arrows emitting no edit and the status line saying "Tilt waits on RQ-404 for a chart saved at a tilt"; the dimmed Tilt controls stay in the keyboard order, inert, Enter doing nothing. *Superseded by the R-514 note below as to the status line's text; kept as history (gui review 5591485827 of PR #255, G13).*
- **Review round 1 of PR #255 (applied per R-369):** deleting a saved chart is immediate and not undoable, and deleting the active one leaves the view as it is, the picker reading "unsaved chart" (gui review G10; R-475 L3, REQ-GUI-239). A latent view saved at a tilt keeps its Tilt section dimmed with a tooltip naming RQ-404, its tilt waiting (gui review G3; L4, REQ-GUI-240); TASK-M6-51, a leaf, builds it once RQ-404 is ruled. TASK-M8-05 now depends on this task (G4). *Superseded by the R-514 note below as to the tooltip's text and the wait; kept as history (gui review 5591485827 of PR #255, G13).*
- **R-514 (20 Oct 2026) rules RQ-404 (applied per R-369, I6):** the guard on a chart saved at a tilt stays, built here, since its tilt is TASK-M6-51's; its tooltip and status line read "Tilt of a chart saved at a tilt is not built yet", naming no RQ. TASK-M6-51 lifts it.
- *9 Nov 2026:* the chart core is M2's, so this header follows plan/tasks.yaml. *Was:* "Depends on: TASK-M6-48, TASK-M6-45, TASK-M6-46, TASK-M6-47".
