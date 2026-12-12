# TASK-M8-24 — Run window: integration, escape and refinement settings under their contract names (04_windows.png)

- **Milestone:** M8
- **Depends on:** TASK-M8-05, TASK-M6-28, TASK-M3-02
- **Reviewers:** code, qa, physics, gui
- **Pitfalls:** PIT-2.2
- **Size:** ~450 lines

## Goal
Run settings are off the Explore page and in the Run window, every field a SimConfig field under its contract name: integrator_contract Part 3's parameters (T_horizon default 50, raised or lowered, in [0.4, 200], the window saying beside it that below one closure window (0.4) the escape arm cannot fire, Δ_sync (default 1/8), none's dt_step (default 0.001) and the regularisers' η, editable runtime settings, N_max default 64, r_sub / gamma_sub, r_coll, r_close, eps_E / eps_L) and the occupant (stepper × regularisation, Heggie × RK4 by default, Aarseth–Zare available), with no "tolerance" field; escape as tau and the escape window, with no persistence count; refinement as the quality preset selector, frame budget, MAX_REL_DEPTH and E, with Recompute and Cancel with progress. Selecting a named tier or Auto shows the Custom fields read-only; touching one switches to Custom with those values. Corpus values win over the artboard's (palette hex codes, N_max 64).

## References
- `docs/gui/design/GUI_DESIGN_NOTES.md` § "04 Windows"
- `docs/gui/principia_render_gui_spec.md` § "G2. Explore — the everyday view (`01_main.png`)"
- `docs/gui/design/GUI_DESIGN_NOTES.md` § "01 Explore — the everyday view"
- `docs/gui/principia_render_gui_spec.md` § "G14. Settled by the notes (record)"
- `docs/gui/principia_render_gui_spec.md` § "Run — from the top bar"
- `docs/gui/principia_render_gui_spec.md` § "G13. Where the artboards are overridden"
- `docs/contracts/principia_gui_state_contract.md` § "6. Quality settings — preset selector over one struct (see `principia_quality_device_note.md`)"
- `docs/design/principia_quality_device_note.md` § "The auto → custom "show your work" flow"

- `docs/contracts/principia_integrator_contract.md` § "Every stepper × regularisation pair runs; the pairs measured not to work carry a warning"

## Deliverables
- `crates/gui/src/windows/run.rs` — the field list generated from the SimConfig schema paths.
- `crates/gui/src/windows/quality.rs` — the show-your-work flow.
- Tests: `run_fields`; screenshot cases `04_windows/run`, `04_windows/run_high_tier`, `04_windows/run_custom_edit`, `01_main/no_run_fields`.

## Acceptance tests
- `cargo xtask screenshot 01_main` and `cargo xtask screenshot 04_windows` (Run window) — screenshot against 01_main.png shows none of these fields; all are in the Run window (04_windows.png).
- `cargo test -p gui run_fields` — the Run window's field list equals the contract parameter names; defaults N_max = 64 and occupant = Heggie×RK4 (control: a default of Heggie×KDK fails); T_horizon defaults to 50, takes 10, 0.4 and 200, clamps 201 to 200 and refuses 0.39 and 0 with the reason "below one closure window (0.4) the escape arm cannot fire", the line beside the field saying so, and a press of ↓ (with or without Shift or Alt) or a drag that would take T below 0.4 sets T to 0.4 if T is above it and otherwise leaves T unchanged: Shift+↓ at T = 10 gives 0.4 (control: 20, 0.2 or a refusal fails), ↓ at T = 0.4 leaves 0.4 (control: a press that raises T fails), and no press goes below 0.4 (control: a step that reaches the Alt step, 0.2, fails); control: a clamp to [50, 200] turns 10 into 50 and fails; no field named tolerance; Δ_sync, dt_step and η are editable, and under none a Δ_sync that is not a whole multiple of dt_step is refused with its reason (control: Δ_sync = 0.1255 at dt_step 0.001 accepted under none fails).
- `cargo xtask screenshot 04_windows` (escape section) — screenshot against 04_windows.png's Run window shows tau and window, no 'persistence' field.
- `cargo xtask screenshot 04_windows` and `cargo test -p gui recompute_cancel` — screenshot against 04_windows.png; Cancel during a recompute stops it and the progress resets.
- `cargo xtask screenshot 04_windows` (contract names; N_max reads 64; palette hex equals colour_composition §1.4) — Run window screenshot lists contract parameter names; substep cap default reads 64; palette colours equal corpus hex codes.
- `cargo xtask screenshot 04_windows` (High tier; edit E → Custom) — select High: fields show 16² samples, depth 6, E = 3, FTLE on greyed; edit E → mode shows Custom with the other values kept.
- `cargo run -p gui --features mock`, `cargo test -p engine conformance` and `cargo test -p gui conformance` — the app launches on the mock and the conformance suite passes on both engines, every contract field this task adds among its cases (closed by TASK-M6-24, re-run here).

## Notes
- The escape window's 0.4 is marked provisional in §G5; the field exposes whatever SimConfig holds.
- TASK-M6-28 builds the Run window's frame on the mock engine; this task depends on it and binds every field to its `SimConfig` field on the mock, the fields named as the contract names them, and keeps every requirement it closes. Binding every field on the real engine is TASK-M8-95's.
- The horizon is not floored at 50. The mock's `T_RANGE` (`crates/gui/src/windows/run.rs`, TASK-M6-28, merged with `(50.0, 200.0)`) changes here with the field: [0.4, 200], a typed value below 0.4 refused with the reason "below one closure window (0.4) the escape arm cannot fire".
- The floor is one escape window (0.4 provisional; the floor follows the window's value); ↓ and the drag stop at 0.4. The Problems panel is the status line and the Run window, so a measured-bad pair's warning shows in the status line too.
- Above 200 the field clamps to 200; ↓ never raises T. The mock's clamp (`crates/gui/src/windows/run.rs:315`, `.clamp(lo, hi)` with `lo = T_RANGE.0`) and its test `mock_windows_open_run_t_horizon_steps_in_its_range` ("At the bottom of the range ↓ stays" at `lo`) change here.
- **The GUI track in M8:** this task is built on the mock engine: on spare agent slots, never holding up the physics chain, and merging once its reviews pass and CI is green without waiting for the gates of M3 to M6 (the gates of M2 and M7 by the test recorded in the PR). Its dependence on TASK-M6-21 and TASK-M6-22 is satisfied by the mock's precision events and quality tier. A control that needs a contract field adds it as the corpus names it, with the conformance suite re-run on both engines. TASK-M8-95 wires it to the real engine after TASK-M6-21 and TASK-M6-22, re-running every acceptance line here on the real engine with the conformance suite on both, and takes the dependencies this task gave up. **What to try.** The PR description has a "What to try" section: the clicks and keys that show what changed, on `cargo run -p gui --features mock`. Its fields are added to `SimConfig` as their contracts name them, the quality settings and tier among them, which the mock serves. The pair warnings (`occupant_pair_warning`, `status_pair_warning`), which come from TASK-M3-39's measured pair table, move to TASK-M8-95 with TASK-M3-39, as do the earlier-milestone needs closed by M3 and M6 tasks.
- TASK-M3-02 (merged) is named in Depends on so the requirements it closes stay reachable.
- **The Run window's quality selector has one owner at a time.** TASK-M8-24 builds the selector UI, the named tiers with their values and the Custom fields on the mock engine's quality tier. TASK-M6-22 keeps the real engine's quality tier (`SimConfig.quality`, the arbiter's writes, the overlay) and connects it to that selector. The order goes either way: if TASK-M8-24 merges first, TASK-M6-22 connects the real tier to TASK-M8-24's selector and adds nothing of its own to the UI but what the precision overlay needs; if TASK-M6-22 merges first, it builds the minimal selector and Custom fields its acceptance needs (`run_quality.rs`), and TASK-M8-24 extends that selector, not a second one. Whichever lands first rewrites `crates/gui/src/windows/run.rs`'s ownership comment ("quality is TASK-M6-22's") to say what it built and what the other task adds; that is the code's concern, and this note does not edit code.
