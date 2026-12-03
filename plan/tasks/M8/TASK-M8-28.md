# TASK-M8-28 — Profiler window, leak detector, precomputed summaries and `prin profile query --live` (04_windows.png)

- **Milestone:** M8
- **Depends on:** TASK-M8-26, TASK-M8-27, TASK-M6-28
- **Reviewers:** code, qa, physics, gui, perf
- **Pitfalls:** PIT-3
- **Size:** ~580 lines (~500 before R-207's Chrome Trace export; over budget, to be ruled at M8, R-204)

## Goal
The Profiler window has Timeline, Flame, GPU, Memory and Counters tabs with live / pause / Capture, and shows §G5's views (frame-time trace with p50 / p95 / p99 / worst, the donut, stacked bars for 60 frames, the substeps-per-pixel histogram with the cap marked at N_max, the main-thread flame chart, GPU timestamps per pass, memory over time, live allocations with their 60 s change) and the Export trace, Open in Tracy and Headless render… buttons. The leak detector flags steady memory growth while idle, with "idle" and the hot-path summary defined in §G5 and the threshold and window calibrated. The exported JSON carries precomputed leak flags and hot-path summaries within schema v1. `prin profile query "…" --live` queries a running app and answers in the same schema.

## References
- `docs/gui/design/GUI_DESIGN_NOTES.md` § "04 Windows"
- `docs/gui/principia_render_gui_spec.md` § "Profiler"
- `docs/design/principia_dd_telemetry_and_tiers.md` § "5. The artefact: one file, plain text, readable by the sender"

## Deliverables
- `crates/gui/src/windows/profiler/{timeline,flame,gpu,memory,counters}.rs`.
- `crates/engine/src/telemetry/{leak,hot_path}.rs` — the detector and summaries written into the v1 export.
- `crates/prin/src/cmd/profile_query.rs` + an engine-side query endpoint.
- `crates/engine/src/telemetry/chrome_trace.rs` — Export trace also writes the Chrome Trace Event format alongside schema v1: CPU scopes as complete events, GPU passes on their own track, counters as counter events.
- Doc change: `docs/gui/principia_render_gui_spec.md` § "Profiler" (idle; the hot-path summary's fields within schema v1).
- Calibration proposal: idle traces with and without an injected leak; the threshold and window.

## Acceptance tests
- `cargo xtask screenshot 04_windows` (Profiler; histogram cap marker at N_max) — screenshot against 04_windows.png's profiler; the histogram's cap marker sits at N_max, its seventeen bars the frame record's sixteen equal bins and the cap bin (R-614; the merged mock's placeholder bins in `crates/gui/src/mock/profile.rs` change here); `cargo test -p gui profiler_reads_prin_file` — the window reads the profiler file `prin profile` writes, and that file's header config is REQ-GUI-039's provenance object.
- `cargo test -p engine leak_detector` (threshold and window: REQ-TOOL-115, calibrated) — synthetic idle trace with steady heap growth is flagged; a flat idle trace and growth during activity are not.
- `cargo test -p engine profile_summaries` — an exported trace contains leak-flag and hot-path summary sections consistent with its raw scopes.
- `cargo test -p prin profile_query_live` — 'top 10 scopes by p95' against a running app returns ten v1-schema scope records.
- Doc review of `docs/gui/principia_render_gui_spec.md` § "Profiler" — the Profiler section defines idle and lists the hot-path summary's fields within profiler schema v1; the physics reviewer approves the doc change before merge.
- `cargo xtask gate leak-detector` — the proposal shows idle memory traces with and without an injected leak and a threshold and window that flag the leak and not the clean trace; a reviewer checks the proposal and the human confirms the value at the M8 gate, then it is recorded in `decisions.md`.
- `cargo test -p engine chrome_trace_export` — a captured trace exported in the Chrome Trace Event format loads as valid trace JSON and round-trips its span count; CPU scopes are complete (`ph: X`) events, GPU passes sit on their own track, counters are counter (`ph: C`) events.
- Definition: the `--live` transport and discovery written into render_gui_spec's Profiler section and approved by the physics reviewer.

## Notes
- How `--live` reaches a running app (the transport) is not given.
- Calibrations proposed here: REQ-TOOL-115. Each value is confirmed by the human at the M8 gate; an unconfirmed one blocks the gate.
- Definitions written here: REQ-TOOL-114. Each doc change carries the porting rule's "Removed lines" note and the physics reviewer's approval.
- RQ-93 ruled: R-113 — REQ-TOOL-002's dev-GUI half (the profiler reading the same file, its header config REQ-GUI-039's provenance object) is verified here by REQ-TOOL-098.
- Closes, for gaps the corpus leaves open: REQ-TOOL-128 (R-72 definition) (classification accepted by R-132).
- R-152, amended in part by R-390: TASK-M6-28 builds the Profiler window's frame and tabs, TASK-M6-22 fills its Arbiter tab, and this task fills in the rest (the Timeline, Flame, GPU, Memory and Counters tabs and the views above).
- R-390: TASK-M6-28 builds the Profiler window's frame and tabs on the mock engine; this task depends on it and fills them from the real profiler stream, keeping every requirement it closes.
- R-484 RT1 (20 Oct 2026): the profiler header's `config` is an export path; its round trip is TASK-M8-53's T1.
