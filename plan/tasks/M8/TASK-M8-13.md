# TASK-M8-13 — Keyboard scopes, global and in-scope keys, focus ring and breadcrumb (07_keyboard.png)

- **Milestone:** M8
- **Depends on:** TASK-M8-07, TASK-M6-25, TASK-M6-28, TASK-M2-22
- **Reviewers:** code, gui
- **Pitfalls:** none
- **Size:** ~450 lines

## Goal
The GUI is a tree of keyboard scopes with Tab order 1 top bar · 2 Manifold view · 3 Figure · 4 Trajectory · 5 Compass · 6 Time · 7 Legend · 8 footer, and Manifold view's sub-scopes reached with Enter. The global keys follow §G3's table in its two modes, navigation and interaction (Tab / Shift+Tab, Enter, Esc, arrows, Shift ×10 / Alt ×0.1, held-key delay-then-repeat with calibrated DAS / ARR, Ctrl+Z from the contract's history, ? over everything). The in-scope keys are Figure (arrows pan, + / − zoom, Space keeps, K locks; L is TASK-M8-64's), Trajectory, Compass (in interaction mode, arrows tilt or move the slice by its mode, Shift ×10 and Alt ×0.1 as everywhere, with no orbit; its Tilt and Slice buttons reached in navigation mode), Time (Space plays; ← → step on the scrubber); Legend is read-only. A scope's arrow actions act in interaction mode only and its letter and Space shortcuts in either mode, and a Tab lands on the big scope itself. Focus shows only as a ring, orange in navigation mode and blue in interaction mode, and the top-bar breadcrumb; the scope and its mode live in ViewUI.

## References
- `docs/gui/design/GUI_DESIGN_NOTES.md` § "07 Keyboard — design note, not a screen"
- `docs/gui/principia_render_gui_spec.md` § "G3. Keyboard — a design note, not a screen (`07_keyboard.png`)"
- `docs/gui/principia_render_gui_spec.md` § "G14. Settled by the notes (record)"

## Deliverables
- `crates/gui/src/keyboard/{scopes,keymap,repeat}.rs` — uses and extends the track's scope tree, key tables and DAS / ARR repeat (TASK-M6-25): binds Ctrl+Z to an undo request and the in-scope keys to SetField / ViewUI changes, through the contract surface the mock engine implements; TASK-M8-91 wires them to the real engine and to the contract's undo (TASK-M8-03).
- `crates/gui/src/explore/breadcrumb.rs` — filled from ViewUI's focus scope.
- Tests: `global_keys`, `in_scope_keys`.
- Uses the track's calibration proposal for the repeat delay and rate, with the reference they follow (TASK-M6-25); the human confirms it at the M8 gate.

## Acceptance tests
- `cargo test -p gui global_keys` — synthetic key events for each row in each mode: a Tab landing is on the big scope itself, not its first element, in navigation mode, and Enter into a scope lands in navigation mode on its first element; on a big scope itself the arrows move to the next and previous big scope in Tab order; in navigation mode the arrows move between siblings and adjust nothing; Enter on the Figure starts interaction mode, and Enter on the Legend changes nothing; Enter on a value starts interaction mode and the arrows then adjust it, ×10 with Shift and ×0.1 with Alt; Esc, and in a second run Enter, returns to navigation mode on the same value, and a second Esc goes up one scope; Tab from interaction mode lands in navigation mode on the next big scope; a scope's letter shortcut, Ctrl+Z and ? act in both modes; a held arrow repeats only after the delay; Ctrl+Z calls the contract's undo; controls: Enter on the Figure landing in navigation mode, Enter in interaction mode that does not leave it, and a Tab in interaction mode that stays in interaction mode each fail.
- `cargo test -p gui in_scope_keys` — synthetic key events per scope produce the stated SetField / ViewUI change, in each mode: in navigation mode the arrows move between siblings and no arrow pans the Figure, steps Time or tilts or moves the compass, while + / −, Space and K on the Figure and Space on Time act; in interaction mode the arrows pan, step (on Time's scrubber) and tilt or move the slice; on the compass, in each of its modes, the arrows in interaction mode ×10 with Shift and ×0.1 with Alt, and Enter on Tilt and on Slice in navigation mode; no key orbits the compass; keys in Legend change nothing.
- Review checklist (gui reviewer) of the DAS / ARR proposal — the proposal gives the delay and rate with the reference they follow (e.g. platform defaults); a reviewer checks the proposal and the human confirms the value at the M8 gate, then it is recorded in `decisions.md`. Proposed by TASK-M6-25, the first task to need the value; this task uses it.
- Proposal: the base step per adjustable field kind and per in-scope arrow action; the human confirms it at the M8 gate. Proposed by TASK-M6-25, the first task to need the value; this task uses it.
- `cargo run -p gui --features mock`, `cargo test -p engine conformance` and `cargo test -p gui conformance` — the app launches on the mock and the conformance suite passes on both engines, every contract field this task adds among its cases (closed by TASK-M6-24, re-run here).

## Notes
- The base step each arrow applies per field (before Shift ×10 / Alt ×0.1) is not given; the values are those TASK-M6-25 proposed.
- The repeat delay (500 ms) and interval (40 ms) and the base steps are confirmed as TASK-M6-25 proposed them, ahead of the M8 gate. This task uses the confirmed values; its two proposal lines have nothing left to put to the gate, and the gate lists both as confirmed.
- TASK-M6-25 builds the scope tree, the global keys, the focus ring, the breadcrumb and `?` on the mock engine, and proposes the repeat values and base steps; this task depends on it, uses the proposed values on the mock, and keeps the in-scope keys and the compass's keys. Re-running the scope and focus acceptance on the real engine is TASK-M8-91's.
- The footer is big scope 8, after Legend, and the console a window opened from it (built by TASK-M6-28 on the mock, which this task depends on); there are eight scopes, and TASK-M8-91 re-runs the eight on the real engine.
- The keyboard has a navigation mode (orange ring) and an interaction mode (blue ring), every landing in navigation mode, Enter starting interaction and Esc returning to navigation and then going up a scope; the compass has no orbit, and the `Orbit` step is retired. The arrows need Enter, letter and Space shortcuts act in either mode, Shift ×10 and Alt ×0.1 hold on the compass too (no separate fine step), and a Tab lands on the big scope itself. TASK-M6-31 builds them on the mock, and this task reaches it through TASK-M6-28. The base step of the compass's slice-mode arrows is proposed by TASK-M6-31 and confirmed at the M8 gate.
- The Figure's T, ⇧T and Y are TASK-M8-61's, and L is TASK-M8-64's, on this task's scopes, so this task does not depend on TASK-M8-12; nothing else here needs Listen. K stays lock and Space keeps the current trajectory.
- This task is built on the mock engine, on spare agent slots, never holding up the physics chain, and merges once its reviews pass and CI is green without waiting for the gates of M3 to M6. A control that needs a contract field adds it as the corpus names it, with the conformance suite re-run on both engines. TASK-M8-91 wires it to the real engine, re-running every acceptance line here on the real engine with the conformance suite on both. The PR description has a "What to try" section: the clicks and keys that show what changed, on `cargo run -p gui --features mock`.
- The Trajectory scope is the track's panel frame (TASK-M6-27) on the mock. Ctrl+Z reads the contract's history, which the mock keeps.
- TASK-M2-22 (merged) is named in Depends on so the requirements it closes stay reachable.
- The keys are built on the mock engine; the real engine, the contract's undo, `scope_tab_order` and the `07_keyboard` before and after cases are TASK-M8-91's, whose acceptance re-runs them.
