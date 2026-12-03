# TASK-M7-33 — Pipeline precompile at startup and the render-target counts

- **Milestone:** M7
- **Depends on:** TASK-M7-14, TASK-M7-17, TASK-M7-21, TASK-M5-10, TASK-M5-27, TASK-M7-69
- **Reviewers:** code, perf
- **Pitfalls:** none
- **Size:** ~250 lines

## Goal
Render presets and compositor shaders are precompiled at startup; other slot combinations, debug views and customs compile on selection, asynchronously with last-valid fallback, within a startup budget of about 10 compute pipeline objects, 6 fragment and 3 compositor pipelines. With the render graph built, the render-target counts k_d (display-res) and k_r (render-res) are measured and recorded.

## References
- `docs/contracts/principia_lowering_contract.md` § "Part 4 — The precompile rule"
- `docs/design/principia_memory_tiers.md` § "8. Caveats"
- `docs/design/principia_print_graph.md` § "6.2 Units: a medium must look the same at every export size"

## Deliverables
- `crates/engine/src/pipelines/precompile.rs` — the startup set (the render presets, the compositor set).
- `xtask` benches `pipeline-startup` and `render-targets`.
- `docs/design/principia_memory_tiers.md` §8 — the measured k_d, k_r added beside the estimates (not replacing them), with the "Removed lines" note.

## Acceptance tests
- `cargo xtask bench pipeline-startup` — counts pipeline objects created at startup (≈10 compute, 6 fragment, 3 compositor) and measures startup time; no other fragment pipeline compiles before selection.
- `cargo xtask bench render-targets` — counts display-res and render-res targets allocated by the built render graph and records k_d, k_r, once with a graph holding a `device_px` node or the sheet, the screen pass's display-res targets in k_d, and once under Plain, where the screen pass allocates none. *Was:* "… and records k_d, k_r." (perf review 5661999637 of PR #293, P2 (c), applied per R-369: counted after TASK-M7-69).

## Notes
- The corpus gives no startup-time threshold; the bench records it.
- Which render presets form the precompiled "handful" follows the preset library's production section.
- *19 Nov 2026 (R-1034, applied by TASK-M0-76; logged in `plan/DECISIONS-LOG.md`):* qa's independent tests are asked only of physics-critical tasks, those naming physics among their reviewers, and this task's list names no physics, so qa no longer reviews it. *Was (Reviewers):* "code, qa, perf".
