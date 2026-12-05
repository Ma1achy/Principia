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
- `crates/gui/src/explore/manifold_view/chart.rs` (the button, the Saved group, rename, provenance), `top_bar.rs` (the View entry), the GUI's settings store for saved charts.
- Tests `save_view_as_chart`, `saved_latent_chart`; a capture case `mock_saved_chart`.

## Acceptance tests
- `cargo test -p gui save_view_as_chart` and `cargo xtask screenshot 01_main` (`mock_saved_chart`) — one click adds "Saved 1" to the Saved group and makes it active; the undo depth rises by one and one Ctrl+Z returns the previous chart, the Saved entry kept; a rename sticks across a relaunch; the provenance lines show the parent, map, angles, targets and q₁, q₂; the button and the View entry are reached by the keyboard; controls: a save that adds two history entries, and one whose undo removes the picker entry, each fail; deleting an inactive saved chart removes it from the Saved group with no history entry; deleting the active one leaves the figure and the sim key unchanged and the picker reading "unsaved chart"; controls: a delete that adds a history entry, and one that switches the active chart, each fail.
- `cargo test -p gui saved_latent_chart` — a view at τ = (30°, 20°) under Lean and under Sheet, saved and reopened at zero tilt: the mock's figure pixel-identical and (z₀, q₁, q₂) bit-identical, its Tilt section dimmed with the not-built-yet tooltip; a view saved untilted, then tilted, then saved again, reopens bitwise; Home on the saved chart returns its saved centre; on the tilt-saved chart a compass tilt-mode drag and the tilt arrows emit no SetField and show the status-line message, and Tab reaches the dimmed Tilt controls, Enter on each doing nothing; controls: a saved chart that re-orthonormalises the pair differs under Lean, a tilt-saved chart whose Tilt section is enabled, a compass tilt-mode drag on a tilt-saved chart that sends a basis SetField, and a dimmed Tilt control dropped from the keyboard order, each fail.

## Notes
- **A GUI-track task**: it merges once its reviews pass and CI is green.
- **qa's files:** `xtask/tests/qa_TASK-M6-24.rs`'s `check_01_main` (the 01_main case names, "and no other") gains `mock_saved_chart` (and TASK-M6-48's `mock_tilt_map_selector`) in the qa commit of the task that adds the case.
- **Depends on TASK-M6-46 and TASK-M6-47**: the View entries' order.
- Deleting a saved chart is immediate and not undoable, and deleting the active one leaves the view as it is, the picker reading "unsaved chart". TASK-M8-05 depends on this task.
- A chart saved at a tilt keeps its Tilt section dimmed and the compass's tilt mode refused: a tilt-mode drag and the tilt arrows emit no edit, the dimmed Tilt controls stay in the keyboard order, inert, Enter doing nothing; its tooltip and status line read "Tilt of a chart saved at a tilt is not built yet". The guard is built here; the tilt itself is TASK-M6-51's, a leaf, which lifts it.
