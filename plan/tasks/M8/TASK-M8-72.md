# TASK-M8-72 — Degrade while moving: per-node motion policies, settle, the playhead not motion, and the print stage in the frame record (`stage_ms.post`, `post_level`, schema v2)

- **Milestone:** M8
- **Depends on:** TASK-M7-68, TASK-M5-28, TASK-M6-18, TASK-M8-68
- **Reviewers:** code, gui, perf
- **Pitfalls:** none
- **Size:** ~600 lines, the tests included

## Goal
While the camera moves or a drag is in progress each node runs by its motion policy (`full`, `reduced` at its measured factor, `bypass`); on settle (`settle_ms`, with hysteresis, proposed here) the graph renders at full quality once and holds; the playhead advancing is not motion, and a playback the full graph cannot hold is recorded and changes nothing. The frame record gains the print stage, `post` between `colour` and `upload` and `post_level` per frame, under every tier (schema v2's print-stage part). §11 test 7. The task defines what `post_level` records when only the per-node policies act.

## References
- `docs/design/principia_print_graph.md` § "8.1 Degrade while moving"
- `docs/design/principia_print_graph.md` § "8.2 The budget"
- `docs/design/principia_print_graph.md` § "11. Tests (each with an arm that can fail)"
- `docs/design/principia_dd_telemetry_and_tiers.md` § "2. What to record — and the rule that makes it useful"
- `docs/design/principia_dd_telemetry_and_tiers.md` § "5. The artefact: one file, plain text, readable by the sender"
- `docs/gui/principia_render_gui_spec.md` § "Profiler"

## Deliverables
- `crates/render/src/print/motion.rs` — the policies and settle.
- `crates/engine/src/telemetry/` — `post` and `post_level` in the frame record; the v2 header for these keys; the v1 reader path.
- `docs/design/principia_print_graph.md` §8.2 — the `post_level` definition, with a "Removed lines" note.
- Tests `print_motion_degrade`, `frame_record_print_stage`; screenshot case and test `profiler_print_stage` (the Profiler window's print stage).
- `docs/design/principia_dd_telemetry_and_tiers.md` §5 — `playback_short_ms` in schema v2's print-stage keys, with a "Removed lines" note.

## Acceptance tests
- `cargo test -p gui print_motion_degrade` — (a scripted pan runs each node at its motion policy's level while the camera moves (`full` nodes at full, `reduced` at their factor, `bypass` as the identity), under a named tier and under Auto, and records `post_level` as §8.2's rule gives it; every node returns to full within `settle_ms` of the last camera change; a playing playhead in a still view keeps every node at full; a playback the full graph cannot hold records `playback_short_ms` > 0 with every node at full and changes no setting; a scripted drag, begun after the camera has been still for more than `settle_ms` and held for more than `settle_ms` with the camera still (`camera_delta` 0), runs each node by its motion policy as the pan does at every frame until the drag ends, and the graph returns to full within `settle_ms` of the drag's end; controls: a still view never leaves full, an executor that ignores drags keeps every node at full during the drag and fails the drag arm, an executor that counts settle from the last camera change only returns to full during the held drag and fails the drag arm, a `reduced` node run at full while moving fails, and an executor that treats the playhead as motion fails the playback arm).
- Calibration: the PR proposes both from scripted pans and stops on the reference machine (how often settle fires mid-gesture against how long the reduced look lingers); a reviewer checks them; the human confirms them at the M8 gate.
- Definition: §8.2 states the rule for every mix of per-node levels and the whole-graph level; the perf reviewer checks that §11 test 7's arms are decidable under it under every tier.
- `cargo test -p engine frame_record_print_stage` — (a frame with a Print graph records `post` between `colour` and `upload` and its `post_level`; a headless frame records both `null`; a playback the full graph cannot hold records `playback_short_ms` > 0 with `post_level` `full`, a held one 0, a paused one `null`; the file's header reads `principia-profile-v2`; a v1 file reads with the three keys not recorded, never 0 ms or `full`; controls: a frame record with `post` after `upload` fails the order check, a v1 reader that rejects the v2 keys fails, and a playback shortfall recorded as 0 fails).
- `cargo xtask screenshot profiler_print_stage` and `cargo test -p gui profiler_print_stage` — (with a Print graph active the stacked bars, the donut and the timeline each draw a sixth stage labelled "print stage" between colour and upload, and a frame's tooltip shows its `post_level`; a v1 file shows the stage as not recorded, never 0 ms; controls: a stage labelled "post", a print stage missing from the bars or the donut, and a v1 frame drawn as 0 ms, each fail).

## Notes
- Schema v2 is v1 plus the print stage, `post_level` and the benchmark's lines; this task writes the print stage's part, and the benchmark's lines are the benchmark plan's.
