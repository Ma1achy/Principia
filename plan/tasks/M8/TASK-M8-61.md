# TASK-M8-61 — The trace in Explore, 1: the Trajectory panel's tabs, previews, Trace and Numbers sections, Overlays ▾ › Trace, T, ⇧T and Y, and the trace's look

- **Milestone:** M8
- **Depends on:** TASK-M8-58, TASK-M8-11, TASK-M8-91
- **Reviewers:** code, qa, gui
- **Pitfalls:** none
- **Size:** ~800 lines, the tests included (~1,000 before the split)

## Goal
The placing of the trace (Listen's half is TASK-M8-64's): everything about one trajectory in the Trajectory panel, each kept trajectory a tab with its own previews and trace; the status line, the previews and the Trace and Numbers sections with the marker chips, the collapsed Trace row's switch setting T's field or the kept trace's own visibility; Overlays ▾'s Trace group; no trace control in the left panel or in Overlays ▾'s lines groups; the Figure's T, ⇧T and Y; and the trace drawn one way, the defaults with their outline.

## References
- `docs/gui/principia_render_gui_spec.md` § "G2. Explore — the everyday view (`01_main.png`)"
- `docs/gui/principia_render_gui_spec.md` § "G3. Keyboard — a design note, not a screen (`07_keyboard.png`)"
- `docs/gui/principia_render_gui_spec.md` § "G13. Where the artboards are overridden"
- `docs/design/principia_lines.md` § "2. Where it sits"
- `docs/design/principia_lines.md` § "8. Traces"
- `docs/design/principia_listen.md` § "4. Follow the head, or the whole run"

## Deliverables
- The Trajectory panel's tabs, status line, previews and Trace and Numbers sections (the Listen section's slot left for TASK-M8-64), Overlays ▾'s Trace group and the keys T, ⇧T and Y (`crates/gui/`); the trace's default look (`crates/render/src/lines/`); hosting TASK-M8-58's ramp control in the Trace section.
- Tests `trace_one_place`, `trace_keys`, `trajectory_tabs` and `kept_trace_palette`; screenshots `01_main` (trace_overlays, trajectory_panel, trace_look).

## Acceptance tests
- cargo xtask screenshot 01_main (trace_overlays) and cargo test -p gui trace_one_place (One place): the open Overlays ▾ shows the Trace group after Chart, its outline of the chart's square ticked by default; walking the widget tree finds no trace or sound control outside the Trajectory panel, Overlays ▾ › Trace, Trace…, Listen… and the Time column; a Trace group item, its Trace… control and its chip set one field, one SetField each; the Trace group's outline item and Overlays › Chart's outline toggle set one field, on in a new view state; Tab and Enter reach the open Overlays ▾'s Trace group items in their order (trace under cursor, kept traces, syzygies, end event icon, off-screen icons pinned, repeat in wrapped copies, outline the chart's square, Trace…) in navigation mode, each toggled only on Enter or in interaction mode (§G3); controls: a stray control (e.g. a `Overlays ▾'s lines groups` that holds a trace control, a trace control in the left panel, or a listen control in the Inspector), an outline item with a state of its own, the outline off by default, and a Trace group item unreachable or out of order, each fail.
- cargo test -p gui trace_keys: with the focus in the Figure, in each mode, T, ⇧T and Y toggle their Overlays ▾ › Trace fields (one SetField each), Space keeps and K locks; each is listed on the ? sheet; none acts while a text field is typed in or with the focus outside the Figure; controls: K keeping, a key acting outside the Figure, a key missing from the ? sheet, and a key acting while a text field is typed in, each fail.
- cargo xtask screenshot 01_main (trajectory_panel: at rest, Trace expanded) and cargo test -p gui trajectory_tabs (Tabs, its trace half): the panel's order and its Trace and Numbers sections' rows are §G2's; switching tabs switches the trace and the previews together; the collapsed Trace row's switch sets T's field on the under-cursor tab and the kept trace's own visible field on a kept tab, one SetField each; Tab and Enter reach, in §G2's order, the tabs and + keep, the two views with sphere / unwrapped and turn, the sections' rows and, expanded, the Trace section's controls (show, colour and swatch, ramp, width, time ticks and labels, arrows, the marker chips, the icon set), the playhead, unpin, Open full viewer… and IC Inspector…, in navigation mode, each changed only in interaction mode (§G3); controls: the previews not following the tab, the kept tab's switch setting T's field, and a control unreachable or out of order, each fail.
- cargo xtask screenshot 01_main (trace_look): the default trace's line, outline, ticks, arrows, star, head disc and icons as stated, over a light and a dark stain; two kept traces in the palette's first two colours; controls: a trace drawn without its outline, and kept #2 drawn #5ab4ff (the boards' colour), each fail; cargo test -p render kept_trace_palette: each of the six kept-trace colours is at OKLab distance ≥ τ = 0.101 (unsimulated) from each body colour and from each class colour of the categorical palettes the corpus defines (colour_composition §1.4's outcome palette, the Chazy palettes), the test printing each colour's tightest distance; a colour that fails is replaced by the task's proposal, clearing the same check, reviewed by gui, the other five unchanged; controls: a cycle holding a body colour, and #5ab4ff in the cycle, each fail.

## Notes
- The trace's controls leave Overlays ▾'s lines groups, which keeps the rest; K stays lock and Space keep; the three places share one field, every setting set in at most two places; the outline of the chart's square is Overlays › Chart's one toggle, on by default, and this task builds the Trace group's entry to it; the panel keeps FTLE, `E₀`, the playhead and the two buttons; the kept-trace palette is checked by this task's `kept_trace_palette` test against the body colours and the stain classes, a failing colour alone replaced by this task's proposal, reviewed by gui.
- TASK-M8-58's trace settings are `Lines`' state; this task builds the everyday controls and Overlays ▾ › Trace over them, TASK-M8-62 `Trace…`.
- This task is the trace's half and does not depend on TASK-M8-12. The Listen section, L, the tab's sound and the window highlight are TASK-M8-64's.
- The Inspector holds no sound control; the One place control fails a listen control there.
- **The Inspector's listen comes out:** the merged mock draws
  it in `crates/gui/src/windows/inspector.rs` (`:68-69` the `LISTEN` scope, `:126-151` the state field, `:249` its
  registration, `:269` its toggle, `:645-666` the timeline row), which this task removes; and
  `crates/gui/tests/qa_TASK-M6-28.rs:1470`, `:1483` and `:1527` (`qa_mock_windows_inspector_frame_tabs_panes_and_one_timeline`)
  assert that the Inspector shows "listen". That qa file's only commits are qa's, so its change
  is an `M` line made by qa, listed in the PR with its reason.
- The `trace_keys` line includes the ? sheet and text-field controls; the `trajectory_tabs` line names + keep, sphere / unwrapped and turn. TASK-M8-13 does not depend on TASK-M8-12, so this task's ancestors reach none of TASK-M8-12, -59 and -60.
- This task runs on the real engine, so where it depended on a task that moves to the mock it depends on that task's real-engine side: TASK-M8-13 by TASK-M8-91.
