# TASK-M8-132 — Marks in `Lines` and the trajectory CSV: a marked IC travelling with the view, and Export trajectory… with its bodies labelled 1-based

- **Milestone:** M8
- **Depends on:** TASK-M8-84, TASK-M8-58, TASK-M8-53
- **Reviewers:** code, qa, gui, physics
- **Pitfalls:** none
- **Size:** ~450 lines, the tests included

## Goal
A marked IC is a `Trace` of kind `Marked` whose `ic` is an `IcRef`, travelling with the view; Mark and Mark all kept
are each one `SetField` on `Lines` and one undo entry; Export trajectory… writes the CSV, one row per step, its body
columns `body1_x` …. The `principia.ic/1` record these carry is TASK-M8-84's.

## References
- `docs/design/principia_ic_save.md` § "3.5 In views: marks"
- `docs/design/principia_ic_save.md` § "3.6 Trajectory export"
- `docs/design/principia_lines.md` § "3. The data model"
- `docs/contracts/principia_gui_state_contract.md` § "2. The editable state is the entire coupling surface"
- `docs/design/principia_dd_image_embedding.md` § "6. What travels"

## Deliverables
- `IcRef` in `Trace.ic` and the `Marked(id)` kind (`crates/render/src/lines/`), Mark and Mark all kept (Mark all kept
  after Copy as text in Create & locate); the record's measured size written into `principia_ic_save.md` §3.5.
- Export trajectory… and the CSV writer; the columns after `Lz` defined in `principia_ic_save.md` §3.6.
- Tests: `ic_marks_travel`, `ic_mark_undo`, `ic_kept_only`, `traj_csv`, `traj_csv_columns`.

## Acceptance tests
- `cargo test -p render ic_marks_travel` — a view with one OnChart and one Built mark (an off-slice IC) round-trips bitwise through snapshot JSON, a saved view, a share link, the animation spec, the pxpack at 1024² and the tEXt chunk; at 64² tier 2 drops whole and the tEXt chunk still carries both marks; Mark all kept with three kept orbits turns their three Kept traces into three Marked traces with the same ic and style, no Kept trace left and no fourth trace added (controls: marks held in ViewUI, Mark all kept adding marks beside the Kept traces, a conversion that changes a trace's ic or style, and a Built mark that round-trips only its z, each fail).
- `cargo test -p gui ic_kept_only` — a view with one marked IC and one kept-only IC built in the constructor off the slice, its ic Built, exported through snapshot JSON, a saved view, a share link, the animation spec, the pxpack at 1024² and the tEXt chunk carries the mark and the kept orbit's Trace, its ic Built with the whole IcRecord, bitwise; the Trajectory panel's kept-orbit tabs (ViewUI) do not travel (controls: the kept-orbit tabs in an export, an export that drops the kept orbit's Trace, and a Built IC that round-trips only its z, each fail).
- `cargo test -p gui traj_csv` — the CSV's rows equal the Inspector's steps one for one, bitwise at f64; a run cut by the step budget carries "incomplete: step budget"; for one collision of bodies 1 and 2 the preamble's detail is 2 (0-based) with the gloss collision 1–2, as the GUI labels it; the header row's body columns are body1_x to body3_vy in that order, and the preamble says they are 1-based; the preamble states the frame (C(as_built), step 3 not taken), the canonical units and the rescale λ, equal to lookup_rescaled's for that IC, and the centre-of-mass offset and velocity and θ, equal to those recomputed from the as_built it holds, and the rows' first state equals that frame's initial state bitwise; a stride of 3 keeps every third step and carries its label (controls: a preamble without the frame and rescale, one without θ, rows in the as-built frame, resampled rows, a silent cut, a skipped or doubled conversion, and a body column labelled body0_x, each fail).
- Definition: §3.6 names the frame and unit of every column, and each column after Lz with its quantity, frame, unit and name and the rule each name follows; physics reviewer approved; cargo test -p gui traj_csv_columns: the header row after Lz equals the defined names in order (control: a column named with a 0-based body or pair index fails).
- `cargo test -p gui ic_mark_undo` — Mark on a built IC that is not kept sends one SetField on Lines and adds one undo entry and one Marked trace, and undo removes the mark; Mark on a kept orbit turns its Kept trace into a Marked trace with the same ic and style, Lines holding one trace for that IC; Mark all kept with three kept orbits sends one SetField and adds one undo entry, after which Lines holds three Marked traces and no Kept trace, each IC drawn once (one crosshair and one path per IC in the frame), and the kept-orbit list and its three tabs are unchanged; one undo restores the three Kept traces bitwise and leaves no Marked trace; Mark (mark it in the figure) and Mark all kept, the latter after Copy as text, reached from the keyboard, Enter acting as each one's click, do the same (controls: a mark that enters no history, Mark all kept making three entries, a Mark or Mark all kept that adds a Marked trace beside the Kept one, drawing an IC twice, one that removes the kept-orbit tabs, a conversion that changes a trace's ic or style, an undo that leaves a mark or loses a Kept trace, an undo that restores a Kept trace with a different ic or style, a Mark or Mark all kept the keyboard cannot reach, and a Mark all kept out of that order, each fail).

## Notes
- A kept orbit's `Trace` round-trips in `Lines`, its `ic` an `IcRef`; the Trajectory panel's kept-orbit tabs (`ViewUI`) do not travel.
- The constructor integrates `C(as_built)`, no mirror step (TASK-M8-83); the trajectory CSV stays in that frame and its preamble names it.
- The record's fields and the outcome's `detail` are 0-based and say so, as in every other export; only the CSV's body column labels are 1-based.
- Mark and Mark all kept are each one `SetField` on `RenderField::Lines` and one undo entry.
- The preamble states the centre-of-mass offset and velocity and θ.
