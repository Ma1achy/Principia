# TASK-M7-64 — Print graph port, Slots: the six slot nodes and the slot chain template; Palette on the finished colour; screen media and Viewing; the sheet, never the marks, on a pixel that is not a system

- **Milestone:** M7
- **Depends on:** TASK-M7-56, TASK-M7-58, TASK-M7-60
- **Reviewers:** code, gui, perf
- **Pitfalls:** none
- **Size:** ~1000 lines, the tests included

## Goal
The Slots category (palslot, ground, onground, unfinished, age, view), each against its lab reference, and the slot chain as a graph: render → Palette → Medium → On the ground ◄ Ground → Unfinished → Age → Viewing → output, each slot a `preset:` sub-graph, an empty slot the identity, the template the Print panel edits. Palette acts on the finished colour. The `screen_medium` flag is set on the display-modelling nodes from the catalogue and listed; choosing a screen medium empties Viewing in the same edit. Under a non-Plain graph a not-a-system pixel shows the bare sheet (Ground, Age, Viewing), never a mark, with TASK-M7-26's sheet-node definition (§11 test 11).

## References
- `docs/design/principia_print_graph.md` § "3. What never changes because of it"
- `docs/design/principia_print_graph.md` § "5. The slot chain: palette and medium compose"
- `docs/design/principia_print_graph.md` § "10. Porting from the lab"
- `docs/design/principia_print_graph.md` § "11. Tests (each with an arm that can fail)"
- `docs/design/principia_print_graph.md` § "4.3 Node types are a registry"
- `docs/design/principia_print_graph.md` § "6.2 Units: a medium must look the same at every export size"
- `docs/contracts/principia_render_contract.md` § "Part 4 — Semantic rules"
- `docs/design/principia_colour_composition.md` § "4.3 Display stage (terminal, outside the pipeline)"
- `docs/gui/principia_render_gui_spec.md` § "Display — the last stages"

## Deliverables
- `crates/render/src/print/nodes/` — the six slot nodes; `crates/render/src/print/slots.rs` — the template, slot sub-graphs and the screen-medium rule.
- `crates/render/src/print/exec.rs` — the sheet / marks split at not-a-system pixels, read from the classification the stain reads.
- Golden suite `print-slots`, its baselines in `fixtures/golden/print-slots/`; tests `print_screen_medium`, `print_sheet_not_a_system`; the PR lists the nodes flagged `screen_medium`.

## Acceptance tests
- `cargo xtask golden print-slots` — against the baselines in `fixtures/golden/print-slots/` (the lab's references, pinned there per colour_composition §7 "The Print graph's goldens"; the M8 browser suite checks the same baselines), every node of the category, and every preset listed, renders within the median and p99 ΔE tolerance of its reference or is listed in its registry entry with the deviation's reason (§11 test 9); the category's `ref_px` and `fraction` nodes pass §11 test 4 and its `temporally_stable` nodes test 5; controls: one node rendered with a default parameter doubled exceeds the tolerance and fails, a node compared to another node's reference fails, and a registry entry whose listed deviation is removed while the port still deviates fails; the slot chain with Palette "limited", Medium Watercolour pencil, Ground cold-press and Age 40 years equals the same four sub-graphs wired as nodes, bitwise, and with every slot empty equals Plain; control: a Palette slot spliced before the stain's lightness composition changes the stain's lightness channel and fails.
- `cargo test -p render print_screen_medium` — the flagged list holds `crt`, `lcd` and `ledmatrix` (the CRT scanlines, LCD subpixels and LED pitch) and not `linocut`, and equals the list the PR gives; choosing "CRT television" with Viewing set empties Viewing in one RenderField::Print edit; setting Viewing again keeps it; choosing Linocut after it leaves Viewing as it is; controls: a registry with `ledmatrix` unflagged fails, a registry with `linocut` flagged fails, and a medium whose sub-graph holds `crt` only inside a `preset:` node is still a screen medium, a check that looks only at top-level nodes failing it.
- `cargo test -p render print_sheet_not_a_system` — under a slot-chain graph every not-a-system pixel equals the graph's bare sheet there (Ground, then Age and Viewing), no palette colour appears on one, with Ground empty it equals the background through Age and Viewing, and under Plain it is the view's blank background; with Overlays › Chart › forbidden region on, every not-a-system pixel equals the bare sheet with the forbidden-region hatch composited over it, and with it off the bare sheet alone; controls: an executor that runs the marks on every pixel fails, and one that draws the sheet over the hatch, hiding it, fails the hatch arm.

## Notes
- The Viewing reason the panel shows is TASK-M8-68's.
- The example "limited palette + watercolour pencil + cold-press + 40 years" (§5) is the slot chain's acceptance graph, so the task waits on the Paint port; the screen-medium arm on the Screen port.
- The gui and perf reviewers review the Print graph; the physics reviewer reviews the field inputs only.
