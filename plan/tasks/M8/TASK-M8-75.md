# TASK-M8-75 — Result, the GUI: the Result window, the result view and Compare

- **Milestone:** M8
- **Depends on:** TASK-M8-74, TASK-M8-17, TASK-M8-34
- **Reviewers:** code, gui, perf
- **Pitfalls:** none
- **Size:** ~500 lines, the tests included

## Goal
File › Make a result…, Measure's kept region and the Inspector open the Result window, prefilled from the view and listing every field that differs from it, with an estimate from a timed 64-pixel pilot and a warning when `T` passes the precision's predictability horizon; Start, progress, Cancel, Resume and Copy command. File › Open result… opens a result view: badged in the header strip, drawn from the payload with nothing integrated, stain edits live, sim-key edits disabled with the reason, Explore from here, the scrubber snapping to the stored times. Compare flips against the live view, labelled, and Make the f32 twin gives the per-pixel difference map.

## References
- `docs/design/principia_results.md` § "3.1 Launch: the Result window"
- `docs/design/principia_results.md` § "3.4 Reopening: the result view"
- `docs/design/principia_results.md` § "3.5 Compare"
- `docs/gui/principia_render_gui_spec.md` § "Result… — the full-precision batch run"
- `docs/contracts/principia_gui_state_contract.md` § "2. The editable state is the entire coupling surface"
- `docs/contracts/principia_caching_contract.md` § "Part 6 — The responsiveness invariant: the main thread never waits"

## Deliverables
- `crates/gui/src/windows/result.rs` — the Result window, its three launch points, the pilot and the predictability warning, progress, Cancel, Resume and Copy command.
- The result view: the open-result request through the contract (the view source `Live | Result { id, display_zoom, display_pan }` in engine state, carried by the snapshot, entering no undo history; `ViewUI` holding the window), zoom and pan as display magnification of the stored pixels by a result-display request that changes the view source's display zoom and pan and enters no history, the engine drawing from it, the Compare section in the Result window, the header-strip badge, the disabled sim-key controls with their reason, Explore from here, the snapping scrubber; Compare and the f32 twin's difference map.

## Acceptance tests
- `cargo test -p gui result_window` — opened from each of the three places it lists the design's fields (region, nx × ny, precision, T, E, r_coll, stored times, copies), each prefilled with the view's value (control: a window missing a field, or listing one the job does not use, fails); the pilot's estimate doubles when the pilot's measured time is doubled by a test clock (control: a constant estimate fails); the pilot runs as background work off the GUI thread and the window keeps drawing while it runs, and a field edit cancels it and restarts it with the new fields (controls: a pilot run on the GUI thread, and one that finishes with the old fields after an edit, fail); the predictability warning shows at T = 30 at f32 and at T = 100 at f64, not at T = 20 at f32 and not at T = 30 at f64 (controls: a warning keyed on T = 50, one that ignores the precision, and one that never shows at f64, fail); on a running job driven by a test clock the window shows rows done, failures and time left read from the job's state, each updating as the job advances, Cancel stops the job and the window reads "cancelled at <share> %", and Resume continues it from the rows finished (controls: a progress line that does not track the job, and a Cancel or Resume that does not reach the job, fail); Copy command's text names the job file the app runs.
- `cargo test -p gui result_view` — opening a result sets view_source = Result { id, .. } in the snapshot and adds nothing to the undo history (control: an open sent as a SetField enters history and fails); the result view draws the badge with its job's text ("Result · f64 · 1024² · T 50" for that job) in the header strip, its rect outside the plot's, and the frame (controls: a view that never draws the badge, or draws it over the plot, fails); a zoom by 4 shows each grid cell as a 4 × 4 square, sets the snapshot's view_source display_zoom to 4, leaves SimConfig and the sim key bitwise unchanged and the undo depth unchanged (controls: a zoom that edits z₀ fails; a GUI-side magnification of a payload copy, which leaves the snapshot's view source unchanged, fails); a zoom and a pan each run 0 integrations and dispatch no march (control: a display zoom that triggers a re-dispatch fails); a stain edit runs 0 integrations and is undoable; a horizon edit is refused with the reason; Explore from here gives view_source = Live and a SimConfig equal to the result's bitwise; the scrubber set to t = 22 snaps to the nearest stored time; a live view has no badge (controls: a badge drawn on every view, and a result view that re-integrates on a stain edit, fail).
- `cargo test -p gui result_compare` — the Compare section appears in the Result window while a result view is open and not otherwise; the toggle carries its label and flips the figure's source; the f32 twin is the same job.json but for its precision, and its difference map against a payload that differs in exactly one pixel counts 1 and shows that pixel (control: a map against itself counts 0, and a map comparing only the nominal copy's outcome misses a field difference and fails).

## Notes
- The result view's source is engine state set by an open-result request (the engine never reads `ViewUI`).
