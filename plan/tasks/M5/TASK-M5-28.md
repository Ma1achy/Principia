# TASK-M5-28 — The frame record, percentiles and the bounded telemetry file

- **Milestone:** M5
- **Depends on:** TASK-M5-21
- **Reviewers:** code, qa, perf, physics
- **Pitfalls:** none
- **Size:** ~520 lines

## Goal
Every frame the loop emits a record with frame_ms, quads_computed, quads_reused, samples, substeps_total,
playhead_dt, camera_delta, tree_depth_max (and leaf count) and stage_ms over integrate / reduce / colour / upload / present,
measured in every build and never compiled out. Reports give p50 / p95 / p99 / max, split moving from still frames by
camera_delta > 0 and headline frac_frames_over_41.7ms during motion. The file size is bounded by downsampling or idle
roll-up, the scheme and its N proposed as a calibration. `prin` batch renders emit the same record (camera_delta = 0, no
present stage) and one parser reads both. The frame record also carries the two `d_min` counters: on the GPU an
atomic u32 buffer bound to each frame's dispatch and reset each frame, read back asynchronously with the telemetry
readback.

## References
- `docs/design/principia_dd_telemetry_and_tiers.md` § "2. What to record — and the rule that makes it useful"
- `docs/design/principia_dd_telemetry_and_tiers.md` § "5.5 Profiling is FIRST-CLASS, not a debug mode"
- `docs/design/principia_dd_telemetry_and_tiers.md` § "3. Percentiles, not means — and the specific thresholds"
- `docs/design/principia_dd_telemetry_and_tiers.md` § "5. The artefact: one file, plain text, readable by the sender"
- `docs/design/principia_systems_architecture.md` § "1. The rings — cross-cutting services"
- `docs/gui/principia_render_gui_spec.md` § "Profiler"
- `docs/contracts/principia_integrator_contract.md` § "Rules the new kernel must hold by construction"

## Deliverables
- Doc change: `docs/gui/principia_render_gui_spec.md` § "Profiler" — the `deep_zoom_03` scenario (chart, camera path, depth and frame count), with the "Removed lines" note; the scenario registered with `prin profile`.
- `crates/engine/src/telemetry/{record.rs, writer.rs}`; `crates/prin/src/profile/report.rs` (percentiles).
- Tests `crates/engine/tests/telemetry.rs`, `crates/prin/tests/report.rs`.
- `cargo xtask bench telemetry-overhead` (release build).
- The size-bound calibration proposal: file sizes of a long 60 fps session with idle stretches.
- The per-frame `d_min` counter buffer: an atomic u32 storage buffer holding `dmin_nan_unset` and
  `dmin_negative_floored`, bound to each frame's dispatch and reset each frame; its asynchronous readback with the
  telemetry readback, never stalling the frame; the counters' values in that frame's record. Test
  `crates/engine/tests/dmin_counters.rs`.
- `crates/kernel`: the survey entry point binds the per-frame `d_min` counter buffer, and the
  `d_min` packer increments it atomically on the GPU; one packer path for the f32 and f64 instantiations, no `#[cfg]`
  or type-dependent branch in its logic (code checklist § 1), and no mutable static.
- The frame record's `substep_histogram: [u32; 17]`: per-pixel substep counts
  binned on the GPU into an atomic u32 buffer beside the `d_min` counters, sixteen equal half-open bins of width
  `N_max/16` over `[0, N_max)` and the cap hits in a seventeenth, reset each frame and read back with them on the
  existing readback, written into that frame's record after `substeps_total`.

## Acceptance tests
- `cargo test -p engine frame_substep_histogram` — a synthetic frame whose pixels take known substep counts, cap hits
  among them, records `substep_histogram` with each pixel in its bin, a count of `k·N_max/16` in bin k and `N_max − 1` in bin 15 (at an `N_max` that is a multiple of 16), and at `N_max = 50` each count n in bin `⌊16·n/50⌋` (24 in bin 7, 25 in bin 8, 46 in bin 14, 47 and 49 in bin 15, 50 in the seventeenth; control: an integer bin width `⌊50/16⌋ = 3` fails),
  and the cap hits in the seventeenth, 17 entries summing to the pixel count; the next frame's histogram is reset; it comes back on the telemetry readback without stalling the
  frame; the JSON Schema and the reader accept a v1 frame without the key and reject one with it `null` or with a
  length other than 17, 16 among them; controls: a histogram not reset between frames fails, a cap hit counted in
  bin 15, or a count at a bin's lower edge counted in the bin below, fails, and a schema that requires the key, or
  accepts it `null`, fails.
- `cargo test -p engine frame_record_fields` — a recorded frame deserialises with every field present.
- `cargo test -p prin report_percentiles` — synthetic frame log: percentiles and the motion-only headline match hand-computed values.
- `cargo test -p engine telemetry_bounded` — a simulated long 60 fps session with idle stretches produces a file below a bound and keeps every motion frame.
- `cargo xtask bench telemetry-overhead` — release build emits stage timings; measured instrumentation overhead is negligible against 16.7 ms.
- `cargo test -p prin profile_deep_zoom_03` — the Profiler section defines `deep_zoom_03`; `prin profile --scenario deep_zoom_03 --frames 600` run twice gives the same frame count and the same scope / event sequence; physics reviewer approved the definition.
- `cargo test -p prin batch_parses_interactive` — a prin batch output parses with the interactive parser.
- `cargo test -p engine frame_dmin_counters` — a frame whose march packs one NaN and one negative `d_min` records `dmin_nan_unset = 1` and `dmin_negative_floored = 1` in that frame's record; the next frame, with neither, records 0 and 0; the frame loop never waits on the readback.
- Review checklist (perf) — file sizes of a long 60 fps session with idle stretches under the chosen scheme and N, with every motion frame kept; the proposed value is marked pending and the human confirms it at the M5 gate.

## Notes
- `substep_histogram` is this task's: it is the frame record's task and shares the `d_min` counters' readback.
- A frame without `substep_histogram` is telemetry §5's stated exception, so qa's hand-written v1 frames stay valid and no qa file changes:
  `crates/engine/src/contract/tests/profile_v1.rs` (`check_bases_accepted`, in its `profile_spec_traces` and `profile_cut_off_tail` modules),
  its `profile_stream` module, `crates/prin/tests/qa_TASK-M0-18.rs:578`, `crates/prin/tests/qa_TASK-M0-51.rs:86`.
- The deep_zoom_03 scenario and its 600-frame run are closed here; M0 runs a synthetic scenario (TASK-M0-18).
- The size-bound scheme and its N are a calibration; the human confirms it at the M5 gate.
- The GPU binding and readback of the `d_min` counters are this task's. The march that packs `d_min` is TASK-M4-05's, reached through TASK-M5-21. On the CPU, the packer's caller
  passes in a per-frame counters struct (TASK-M0-10); the kernel holds no mutable static.
- Size: the scope includes the counter buffer and its bind group, the per-frame reset, the non-stalling
  readback, the record fields, the kernel binding and `dmin_counters.rs`.
  The task stays one task: its complexity is one frame record and its readback, and nothing moves elsewhere.
