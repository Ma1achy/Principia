# TASK-M7-55 — Print graph determinism, units and stability: seeded streams, `ref_px` / `device_px` / `fraction`, the screen-anchored sheet and `boil`, with the §11 harnesses 3, 4 and 5

- **Milestone:** M7
- **Depends on:** TASK-M7-26
- **Reviewers:** code, gui, perf
- **Pitfalls:** none
- **Size:** ~600 lines, the tests included

## Goal
What every node is ported against: seeded random streams only (a `seed` parameter or a wired stream; never the clock, the frame counter or a platform random); lengths scaled by unit at render time (`ref_px` is base px, by `output_width / base_width` (`base_width` and the one rule are TASK-M7-70's, 1024 for a record without it), `fraction` by the figure width, `device_px` as is); the sheet anchored to the screen and marks seeded from screen-anchored coordinates and the graph's seed; `boil` a graph setting, off by default. The three harnesses (§11 tests 3, 4 and 5) run on fixture nodes here and on each category in its port task. The scale tolerance is proposed here. At render_scale ≠ 1, `device_px` and the anchoring run in the screen pass (TASK-M7-69); everything here is tested at render_scale 1.

## References
- `docs/design/principia_print_graph.md` § "6.1 Determinism"
- `docs/design/principia_print_graph.md` § "6.2 Units: a medium must look the same at every export size"
- `docs/design/principia_print_graph.md` § "6.3 Anchoring and stability under motion and playback"
- `docs/design/principia_print_graph.md` § "11. Tests (each with an arm that can fail)"
- `docs/contracts/principia_parity_contract.md` § "4. Tolerance — and the cross-backend reality"

## Deliverables
- `crates/render/src/print/units.rs`, `rng.rs` (seeded streams, screen-anchored seeding), `boil.rs`.
- `crates/render/tests/print_harness/` — the determinism, scale-invariance and stability harnesses, reusable by the port tasks.
- Tests `print_determinism`, `print_scale_invariance`, `print_stability`; golden suite `print-determinism`, its baselines in `fixtures/golden/print-determinism/`.

## Acceptance tests
- `cargo test -p render print_determinism` and `cargo xtask golden print-determinism` — the same graph rendered twice gives the same bytes; control: changing only `seed` changes the bytes, a fixture node that reads the frame counter fails a two-frame comparison of an unchanged figure, a fixture node that reads the wall clock fails a two-render comparison taken 10 ms apart, and a fixture node that draws from the platform random (the OS generator) fails a two-render comparison; across backends, the golden suite renders a heavy preset, a slot-chain graph and a fixture graph whose bytes agree on both backends, with native wgpu on Metal (the human's Mac) and on lavapipe (CI), against the baselines in `fixtures/golden/print-determinism/` under parity contract §4 (0 steps): one baseline across backends where the bytes agree, and one per backend for a case whose bytes differ near a tie (display fragment shaders may keep fast-math), the PR naming each per-backend case and its measured largest step between backends; a case that differs by more than a near-tie flip goes to REVIEW_QUEUE with print_graph §6.1 and parity contract §4 quoted, and the PR chooses no tolerance for it; control: the fixture graph, held on one baseline, with a node whose draw is seeded from the adapter's name added, exceeds 0 steps on one backend and fails.
- `cargo test -p render print_scale_invariance` — the harness renders each registered `ref_px` and `fraction` node at 512² and at 2048² downsampled and compares within the calibrated tolerance (below); the `device_px` exemption list is printed and equals the registry's; control: a fixture node deliberately left in `device_px` but not listed fails.
- Calibration: the PR proposes the metric and threshold with the measured spread over the Analyse and Generate nodes and the fixture that must fail; a reviewer checks it; the human confirms it at the M7 gate.
- `cargo test -p render print_stability` — at render_scale 1, two frames with an unchanged figure give identical output for every `temporally_stable` node, and a sheet-only graph's output is unchanged by a pan of the figure; under `boil: every N` (N = 3, a test value) the frames within one window of N frames are identical and the frames either side of a window boundary differ; a default Print graph, and a fresh `RenderState`'s, has `boil` off; a graph with `boil: every N` written to `principia.print/1` and read back keeps `boil` and its N; controls: `boil: per frame` differs between the two frames, a fixture sheet seeded from figure coordinates moves under the pan and fails, `every N` run as per frame differs within a window and fails, `every N` run as off (the window never advancing) gives identical frames either side of a boundary and fails the boundary arm, a default with `boil` on fails the default arm, and a writer that drops `boil` fails the round trip.