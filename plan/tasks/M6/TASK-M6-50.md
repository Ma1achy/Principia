# TASK-M6-50 — The GUI track: the Decoder window on the mock, its rows, staged Apply, live previews through the engine's link evaluator, the Chart section's Links row, and the decoder badge

- **Milestone:** M6
- **Depends on:** TASK-M2-41, TASK-M2-21, TASK-M6-45, TASK-M6-42, TASK-M6-49
- **Reviewers:** code, qa, gui
- **Pitfalls:** none
- **Size:** ~900 lines, the tests included

## Goal
On the mock engine: the Decoder window (Windows › Decoder…, a window under the GUI's window rules) with one row per block, a compatible-only dropdown, the parameters with their ranges, a live preview and a reset; its staged edits applied as one `SetField(SimField::Links)` and one undo entry; the Chart section's Links row, amber off the default; the optional link pin of a preset or saved chart, applied on load with a notice in one undo entry; the decoder badge in the figure's header strip; and `engine::contract::links`, the pure catalogue and f64 evaluator the previews call, so a preview is the kernel's own function.

## References
- `docs/gui/principia_render_gui_spec.md` § "G7a. Decoder (no artboard; R-478 to R-482)"
- `docs/gui/principia_render_gui_spec.md` § "G1. Rules that hold everywhere"
- `docs/gui/principia_render_gui_spec.md` § "G7. Chart builder (`03_chartbuilder.png`)"
- `docs/gui/principia_render_gui_spec.md` § "G2. Explore — the everyday view (`01_main.png`)"
- `docs/contracts/principia_gui_state_contract.md` § "1. The one-way dependency rule"
- `docs/contracts/principia_gui_state_contract.md` § "2. The editable state is the entire coupling surface"

## Deliverables
- `engine::contract::links`: the catalogue (entries per codomain, display names, tunable parameters with defaults and ranges) and the f64 evaluator.
- `SimField::Links` and its log line; `ViewUI`'s `Decoder` window.
- The Decoder window, its rows, footer and previews; the Chart section's Links row; the decoder badge in the figure's header strip.
- The link pin: "Pin the active links" on a preset or saved chart in the picker, its pin icon, and the load that applies it with its console notice.
- Tests `mock_links_not_chart`, `mock_links_row`, `mock_preset_pin`, `mock_decoder_rows`, `mock_decoder_apply`, `mock_home_leaves_links`, `mock_decoder_badge`, `mock_preview_1d`, `mock_preview_simplex`, `mock_preview_is_kernel`; a capture case for the window in `xtask`.

## Acceptance tests
- `cargo test -p gui mock_links_not_chart` — after a non-default link is applied, switching preset, applying a Chart builder edit and saving the view as a chart leave Links bitwise unchanged; control: Apply in the Decoder window changes it.
- `cargo test -p gui mock_links_row` — at the defaults the row reads `Links: softmax·tanh (μ_max 5) · sigmoid · sigmoid (q_max 2)` untinted; with stick-breaking masses or μ_max 4 it is amber and the tooltip names the block; α and β on different families show `α tanh / β sigmoid`; the button opens the Decoder window; control: a row left untinted off the default fails.
- `cargo test -p gui mock_preset_pin` — an unpinned preset's serialised form holds no link id or parameter and selecting it leaves Links bitwise unchanged; a preset pinned under stick-breaking masses, loaded with the defaults active, sets the chart and Links to the pin in one history entry, one Ctrl+Z restoring both bitwise, and posts exactly one console notice, naming the masses and no other block; a saved chart pinned the same way does the same; loading a pin equal to the active links adds no history entry and no notice; a snapshot exported after the load holds the active links and no pin; a fresh preset and a fresh saved chart are unpinned; toggling Pin the active links adds no history entry and the pin survives a relaunch (the settings reread); a pinned entry shows the pin icon and its tooltip names the pinned links in the Links row's words; the toggle is reached by Tab and toggled by Enter as the entry's last control; controls: a pin on by default, a toggle that adds an undo entry, a pin lost on relaunch, a pinned entry without the icon or with a tooltip naming other links, a load that applies the pin with no notice, one that takes two undo entries, and one that switches the links for an unpinned preset each fail.
- `cargo test -p gui mock_decoder_rows` — four rows; each dropdown equals the registry's entries onto its codomain in registry order, the default first with "(default)"; switching link keeps a same-named parameter and defaults the rest; a value outside the range is refused; stick_breaking's fields are greyed "no parameters"; reset dims at the default; control: an entry onto another codomain appears in no row.
- `cargo test -p gui mock_decoder_apply` — dragging a parameter sends no SetField; Apply sends exactly one `SetField(SimField::Links)`, raising the undo depth by 1, one Ctrl+Z restoring the prior Links bitwise; Revert restores the staged state to the applied one; Apply and Revert dimmed with nothing staged; close and reopen keeps the staged edit; control: a slider that sends on drag fails.
- `cargo test -p gui mock_home_leaves_links` — with a non-default applied link and a staged parameter edit, Home and each of the three resets leave Links and the staged state bitwise unchanged; control: Reset all to defaults in the Decoder window does change them.
- `cargo test -p gui mock_decoder_badge` — at the defaults the badge reads the chart's axes alone; with stick-breaking masses "z_α × z_β · stick-breaking masses"; with μ_max 4 "z_α × z_β · μ_max 4 masses"; the badge's rect lies in the header strip, above the shown rect and disjoint from it; the strip's height is taken from the top of Layout's figure region, and Layout's shown figure rect equals the figure region minus the strip, at the region's own aspect; after a window resize and after a splitter drag the shown rect is again the region minus the strip and the field's scale (pixels per field unit, equal in both directions) is unchanged, more or less of the field showing; the Home button's rect is inset 8 points from the shown rect's top-right corner, below the strip; at launch and after Home (by its button), in a window wider than tall and in one taller than wide, the chart's unit square [0,1]² spans the shown rect's shorter side within one pixel, centred in the shown rect within one pixel, its horizontal and vertical scales equal, and the extended field is drawn around it, no pixel of the shown rect outside [0,1]² the clear colour; hidden with F3 off; controls: a strip that overlaps the shown rect fails, a field rescaled on a resize fails, and a field letterboxed in the region (a centred square with margins) fails, a home view whose unit square spans the shown rect's longer side fails, and one off centre fails, a non-default decoder with no block named in the badge fails, and a badge whose rect meets the shown rect fails.
- `cargo test -p gui mock_preview_1d` — for the α row and the Momenta row at q_max 2 and 1.5, the bounds lines sit at the active bounds, the shaded span equals the view's z range, the dot is at the centre's value, the resolution curve is the exp of the log-det, and the ghost shows only off the default; dragging a parameter updates the preview with no SetField sent; control: a preview drawn at the default while q_max is 1.5 fails.
- `cargo test -p gui mock_preview_simplex` — softmax_tanh's grid image stays inside the triangle short of its edges and stick_breaking's reaches them; the footprint and centre match the view; corners read m₁ m₂ m₃; control: a grid image computed with the default link while stick_breaking is staged fails.
- `cargo test -p gui mock_preview_is_kernel` — each preview's samples equal the generated link evaluated directly at the same z and parameters, bit for bit at f64; grep: no tanh, sigmoid or softmax formula in crates/gui; control: a preview fed a perturbed parameter differs.

## Notes
- Badges go in the chrome or the status line, never over the figure; the decoder badge sits in the figure's header strip, above the plot and outside it (the header strip over the top bar).
- A preset or saved chart may pin links, applied on load with a notice, one undo entry; this task builds it on the mock, so it depends on TASK-M6-49 (saved charts). The pin is the GUI's own settings, never `SimConfig`'s.
- A new capture case changes `xtask/tests/qa_TASK-M6-24.rs`'s `check_01_main` only if the qa reviewer adds it there, in this task's qa commit; the PR lists it.
- The previews do not wait on the line engine (TASK-M7-42): they read the same style presets.
