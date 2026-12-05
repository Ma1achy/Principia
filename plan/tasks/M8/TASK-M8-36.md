# TASK-M8-36 — Research (v2): continuation, Poincaré return map, side by side with linked views (11_research.png)

- **Milestone:** M8
- **Depends on:** TASK-M8-35, TASK-M8-11, TASK-M8-52
- **Reviewers:** code, qa, physics, gui
- **Pitfalls:** none
- **Size:** ~500 lines

## Goal
The Research window adds continuation along a parameter (e.g. a mass ratio) with a step, with periodic-orbit stability read from the monodromy matrix's Floquet multipliers — a fold where a multiplier crosses +1, a period-doubling where one crosses −1; a Poincaré return map for a kept orbit on one of three sections: syzygy crossings (w = 0), a chosen shape-sphere great circle, or a Jacobi-coordinate hyperplane; and a side-by-side view with a linked cursor, linked navigation and a difference view, which offers compare links, the current view under the default links and under the active ones. The linked views are a ViewUI item distinct from the chart's link ids in SimConfig, defined in §G11 and gui_state_contract §2, none of it on the sim key.

## References
- `docs/gui/design/GUI_DESIGN_NOTES.md` § "11 Research — first pass (v2)"
- `docs/gui/principia_render_gui_spec.md` § "G11. Research — first pass (v2) (`11_research.png`)"
- `docs/contracts/principia_gui_state_contract.md` § "2. The editable state is the entire coupling surface"

## Deliverables
- `crates/validation/src/research/{continuation,poincare}.rs` — the monodromy matrix and its Floquet multipliers in f64; the three sections.
- Doc change: `docs/gui/principia_render_gui_spec.md` §G11 — the monodromy/Floquet stability measure and the three section definitions transcribed with citations, physics-reviewed, confirmed at the M8 gate, with the "Removed lines" note.
- `crates/gui/src/windows/research/{continuation,poincare,side_by_side}.rs`; linked-view state in ViewUI.
- Doc changes: `docs/gui/principia_render_gui_spec.md` §G11 and `docs/contracts/principia_gui_state_contract.md` §2 (what a linked view holds; how cursor and navigation are shared).
- Compare links in `side_by_side.rs`.
- Screenshot cases `11_research/continuation`, `11_research/poincare`, `11_research/side_by_side`; tests `linked_pan` and `compare_links`.

## Acceptance tests
- `cargo xtask screenshot 11_research` (continuation) — screenshot against 11_research.png; `cargo test -p validation continuation_floquet` — on a continuation fixture the fold and period-doubling markers sit where a Floquet multiplier crosses +1 / −1.
- `cargo xtask screenshot 11_research` (Poincaré map) — screenshot against 11_research.png; the section picker offers exactly the three sections.
- Review (physics): §G11's stability measure and section definitions carry their citations; confirmed by the human at the M8 gate.
- `cargo xtask screenshot 11_research` (side by side) and `cargo test -p gui linked_pan` — screenshot against 11_research.png; a pan in one side pans the other.
- Doc review of `docs/gui/principia_render_gui_spec.md` § "G11. Research — first pass (v2) (`11_research.png`)" and `docs/contracts/principia_gui_state_contract.md` § "2. The editable state is the entire coupling surface" — §G11 and gui_state §2 define the linked views as ViewUI state, none of it on the sim key; the chart's link ids are unchanged; the physics reviewer approves the doc change before merge.
- Definition: the difference view written into render_gui_spec §G11 and approved by the physics reviewer.
- `cargo test -p gui compare_links` — with stick-breaking masses and q_max 1.5 active, compare links gives a left side whose SimConfig's Links equals the defaults bitwise and a right side whose Links equals the active ones, every other SimConfig field equal between them; a pan on one side pans the other; each header strip names its side's links; the estimate is posted before either side integrates; the Decoder window holds no compare control; control: a compare whose two sides share the active links fails.

## Notes
- What the difference view differences is not given (this task defines it).
- Definitions written here: the linked views and the difference view.
- Stability by the monodromy matrix's Floquet multipliers; the three Poincaré sections; transcribed with citations, physics-reviewed, confirmed at the gate (render_gui_spec §G11 conformed in step 7; the citations are this task's).
- Closes, for gaps the corpus leaves open: the definition of the difference view.
- The robustness comparison is this side-by-side view's compare links, not a Decoder-window button; it needs the real engine's links, so this task depends on TASK-M8-52.
