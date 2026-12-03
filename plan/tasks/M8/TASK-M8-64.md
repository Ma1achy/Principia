# TASK-M8-64 — Listen in Explore, 1: the Trajectory panel's Listen section, the Figure's L and the window highlight (R-541 G2, G4)

- **Milestone:** M8
- **Depends on:** TASK-M8-61, TASK-M8-12, TASK-M8-59, TASK-M8-60
- **Reviewers:** code, gui
- **Pitfalls:** none
- **Size:** ~400 lines, the tests included

## Goal
Listen's half of R-541 G2 and G4, split from TASK-M8-61 so that the trace's GUI does not wait on Listen's RQs: the Trajectory panel's Listen section between Trace and Numbers, collapsed until first used and then remembered per user; each kept tab's own sound, switching with the tab; the Figure's L; and the shape-sphere preview's window highlight while Listen is on. It waited on RQ-440 and RQ-442 through TASK-M8-12; R-555 rules both.

## References
- `docs/gui/principia_render_gui_spec.md` § "G2. Explore — the everyday view (`01_main.png`)"
- `docs/gui/principia_render_gui_spec.md` § "G3. Keyboard — a design note, not a screen (`07_keyboard.png`)"
- `docs/design/principia_listen.md` § "4. Follow the head, or the whole run"

## Deliverables
- The Listen section in TASK-M8-61's panel, the tab's sound, the Figure's L and the window highlight (`crates/gui/`).
- Tests `listen_section` and `listen_window_highlight`; screenshot `01_main` (trajectory_panel_listen).

## Acceptance tests
- cargo xtask screenshot 01_main (trajectory_panel_listen: Listen collapsed, Listen expanded) and cargo test -p gui listen_section (R-541 G10 Tabs, its sound half): the section's rows and controls are §G2's; switching tabs switches the sound with the trace and the previews; Listen's collapsed state survives a restart and is not in the contract's state; with the focus in the Figure, in each mode, L toggles the sound and is on the ? sheet, and acts neither with the focus outside the Figure nor while a text field is typed in; Tab and Enter reach the section's controls in §G2's order (♪, the instrument, ⋯; expanded, volume, listen mode, loudness, the event and effect chips) in navigation mode, each changed only in interaction mode (§G3, R-409); controls: the sound following the cursor while a kept tab is selected, the state reset on restart or kept in the contract's state, L acting outside the Figure, L missing from the ? sheet, L acting while a text field is typed in, and a control unreachable, out of order or changed in navigation mode, each fail.
- cargo test -p gui listen_window_highlight (R-541 G10 Window highlight): the bright arc covers exactly the samples in windowAt(t) at every head time, under each Window mode; nothing is highlighted with Listen off; control: an off-by-window highlight fails.

## Notes
- **Split (code review 5595371779 of PR #267, F2; the orchestrator's decision, applied per R-369):** REQ-GUI-334 is new, from REQ-GUI-325's L and REQ-GUI-326's Listen section, tab sound and remembered state; REQ-GUI-327 moves here from TASK-M8-61.
- **Ruled by R-556 (21 Oct 2026):** RQ-445 (a), Listen's section remembered per user in the GUI's own settings, never the contract; RQ-449 (a), K stays lock. *Was:* "**Applied meanwhile:** … A ruling other than these is a follow-up change."
- **gui review 5595467390 of PR #267, H3: the ? sheet and text-field controls** (applied per R-369). *Was:* "cargo xtask screenshot 01_main (trajectory_panel_listen: Listen collapsed, Listen expanded) and cargo test -p gui listen_section (R-541 G10 Tabs, its sound half): the section's rows and controls are §G2's; switching tabs switches the sound with the trace and the previews; Listen's collapsed state survives a restart and is not in the contract's state; with the focus in the Figure, in each mode, L toggles the sound and is on the ? sheet, and acts neither with the focus outside the Figure nor while a text field is typed in; Tab and Enter reach the section's controls in §G2's order (♪, the instrument, ⋯; expanded, volume, listen mode, loudness, the event and effect chips) in navigation mode, each changed only in interaction mode (§G3, R-409); controls: the sound following the cursor while a kept tab is selected, the state reset on restart or kept in the contract's state, L acting outside the Figure, and a control unreachable, out of order or changed in navigation mode, each fail."
- *19 Nov 2026 (R-1034, applied by TASK-M0-76; logged in `plan/DECISIONS-LOG.md`):* qa's independent tests are asked only of physics-critical tasks, those naming physics among their reviewers, and this task's list names no physics, so qa no longer reviews it. *Was (Reviewers):* "code, qa, gui".
