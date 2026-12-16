# TASK-M6-22 — Quality in the GUI: the Run window selector, the Custom fields and the arbiter overlay

- **Milestone:** M6
- **Depends on:** TASK-M6-15, TASK-M6-17, TASK-M6-18, TASK-M0-20, TASK-M6-24, TASK-M6-28
- **Reviewers:** code, gui
- **Pitfalls:** none
- **Size:** ~350 lines

## Built
The Run window's selector and Custom fields (`crates/gui/src/windows/quality.rs`), and the tier's `E` driving the
quadtree's copies: each frame the app gives the real side `E` of the quality shown, which sets
`engine::quadtree::planner::Settings::copies`.

## Goal
The quality selector and Custom fields (under "quality: Custom") edit `SimConfig.quality` in the Run window, their `N`
and `MAX_REL_DEPTH` reaching the quadtree's planner as `E` does; the arbiter writes `SimConfig.quality` engine-side during settled periods; Custom exposes render_scale (0.25–2.0), N, `MAX_REL_DEPTH`, E, FTLE, motion gating and lock-to-native with the arbiter off; `ViewUI` carries the arbiter debug overlay's visibility, and the overlay, in the Profiler window's Arbiter tab — the Profiler window that TASK-M6-28 builds on the mock engine, whose Arbiter tab this task fills, and TASK-M8-28 the rest — shows throughput, current rung, headroom and recent decisions with their reasons.

## References
- `docs/contracts/principia_gui_state_contract.md` § "6. Quality settings — preset selector over one struct (see `principia_quality_device_note.md`)"
- `docs/design/principia_memory_tiers.md` § "5. Controller levers, ranked by impact"
- `docs/design/principia_quality_device_note.md` § "The reframe: quality is a preset selector populating one settings struct"
- `docs/design/principia_quality_device_note.md` § "10. Two sanctities: the user, and observability"
- `docs/gui/principia_render_gui_spec.md` § "Run — from the top bar"
- `docs/design/principia_systems_architecture.md` § "7.1 Crate map"

## Deliverables
- The device-ceiling maxima on the Custom fields, with tooltip, in `crates/gui/src/windows/quality.rs`.
- `crates/gui/src/overlays/arbiter.rs`: the arbiter overlay, filling the Arbiter tab of the Profiler window that TASK-M6-28 builds (`crates/gui/src/windows/profiler.rs`), which TASK-M8-28 fills in; `ViewUI.arbiter_overlay: bool` in `crates/engine`.
- Uses `gui`'s headless capture mode, which TASK-M6-24 builds: the `gui` entry point the screenshot runner spawns, which renders a named window offscreen and writes the PNG and its AccessKit names (with rects, for the visibility check), and the runner's `gui` surface kind that spawns it. This task's screenshots run through it, and it re-runs that acceptance on the real engine. No crate depends on `gui`.
- Screenshots via `cargo xtask screenshot 04_windows`, presence only — no layout comparison until the M8 dev GUI.

## Acceptance tests
- `cargo test -p engine arbiter_writes_simconfig_quality` — arbiter writes arrive as SimConfig.quality changes in the snapshot; the overlay toggle is a ViewUI field.
- `cargo xtask screenshot 04_windows` — presence only: the Run window's "quality: Custom" section shows each control.
- `cargo xtask screenshot 04_windows` — presence only: the Profiler tab shows the four items.
- `cargo test -p xtask screenshot_gui_surface` — a case with surface kind `gui` spawns the capture mode for a named window and gets its PNG and names back; `cargo xtask deps` shows no edge into `gui`. Closed by TASK-M6-24 on the mock engine; this task re-runs it on the real engine.

## Notes
- The Custom quality fields live in the Run window under "quality: Custom" and the arbiter overlay in a Profiler tab; with no artboard they are checked by presence only until the M8 dev GUI.
- A minimal Profiler window holds the Arbiter tab at M6, and TASK-M8-28 fills in the rest: TASK-M6-28 builds the Profiler window's frame and tabs, and this task fills its Arbiter tab.
- The headless capture mode is closed by TASK-M6-24, whose screenshots need it first; the Run window's frame and the Profiler window with its tabs are built on the mock engine by TASK-M6-28. This task depends on both: it adds the quality selector and Custom fields to that Run window and fills the Arbiter tab, keeping the quality selector and Custom fields editing `SimConfig.quality`, Custom's controls exposed with the arbiter off, and the overlay's throughput, rung, headroom and decisions; and it re-runs the headless capture mode's acceptance.
- Custom's N control offers powers of two only, each within the device's thread ceiling.
- **The Run window's quality selector has one owner at a time.** TASK-M8-24 builds the selector UI, the named tiers with their values and the Custom fields on the mock engine's quality tier, and closes the requirement that a named tier or Auto shows the Custom fields read-only and that touching one switches to Custom. TASK-M6-22 keeps the real engine's quality tier (`SimConfig.quality`, the arbiter's writes, the overlay) and connects it to that selector. The order goes either way: if TASK-M8-24 merges first, TASK-M6-22 connects the real tier to TASK-M8-24's selector and adds nothing of its own to the UI but what Custom's exposed controls need; if TASK-M6-22 merges first, it builds the minimal selector and Custom fields its acceptance needs (`run_quality.rs`), and TASK-M8-24 extends that selector, not a second one. Whichever lands first rewrites `crates/gui/src/windows/run.rs`'s ownership comment ("quality is TASK-M6-22's") to say what it built and what the other task adds; that is the code's concern, and this note does not edit code.
