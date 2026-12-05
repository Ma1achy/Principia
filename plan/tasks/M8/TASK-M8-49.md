# TASK-M8-49 — Traces on the line system: the hover, pinned and kept traces drawn by §8, shared with the orbit viewer

- **Milestone:** M8
- **Depends on:** TASK-M7-42, TASK-M8-09, TASK-M8-10, TASK-M8-11, TASK-M7-52, TASK-M2-99, TASK-M2-100
- **Reviewers:** code, qa, gui, physics
- **Pitfalls:** none
- **Size:** ~600 lines, the tests included

## Goal
The traces are drawn by the line system: projection through the chart's forward map, breaks where the path leaves the chart, markers, ticks, colour, arrows, animation, length, the incomplete-run mark; the same `Trace` and renderer serve the Inspector window and the Trajectory panel.

## References
- `docs/design/principia_lines.md` § "8. Traces"
- `docs/design/principia_trajectory_viewing.md` § "3. Hover trace — projection onto the current (tilted, sliced) plane"
- `docs/contracts/principia_render_contract.md` § "Part 7 — The hover trace (per-IC trajectory overlay)"
- `docs/gui/principia_render_gui_spec.md` § "G2. Explore — the everyday view (`01_main.png`)"

## Deliverables
- The trace's projection through the chart's forward map and its breaks where the path leaves call TASK-M7-52's shared projection (`crates/kernel`), never their own.
- The `Trace` drawing in `crates/render/src/lines/`, the figure's hover trace (TASK-M8-10's) moved onto it, the orbit viewer's views reusing it.
- Test `line_traces`.

## Acceptance tests
- `cargo test -p render line_traces` — on the shape chart a trace's first vertex lands on the hovered pixel exactly (§12 trace projection); a path leaving the chart breaks and resumes; dashes run continuously along the trace; the Inspector's trace and the figure's share one Trace value; controls: a trace projected onto the axis's dominant named coordinate freezes on a tilted chart, and a trace joined across the outside, each fail.
- `cargo test -p render shared_projection_callers` (the line-trace arm) — this consumer calls the kernel function on the CPU, its projected points and statuses bitwise equal to the shared source's; controls: a copied projection with one constant changed fails, and a hand-written projection defined outside `crates/kernel` fails the symbol check, the snippet `cargo xtask build-kernel` emits to `crates/render/wgsl/` exempt.
- `cargo test -p render line_traces_blend` — on the two blend pairs, the latent chart to the shape sphere's exponential map, and the `(L_z, E)` chart to the shape sphere's exponential map, at `s = 0.25`, `0.5` and `0.75`: a hover trace's first vertex is the hovered pixel exactly; every vertex whose state is a pixel's own state (the `t = 0` state of a pinned trace) is placed at that pixel with its residual within the lock's tolerance; at `s = 0.0` and `1.0` every vertex equals the end chart's own trace bitwise. Controls, each of which must fail: a trace placed by chart A's encode reading at `s = 0.5` misses the first-vertex check; a trace at `s = 0.0` read by the arithmetic blend of the ends at `s = 10⁻⁶` fails the bitwise check. This test checks only points on the surface; what a trace does off it is measured by TASK-M2-100's report, not asserted.

## Notes
- **Physics reviews** the projection onto the chart's own coordinates.
- The fade uses the proxy where the chart defines it, else no fade and the settings say so (TASK-M8-51); the general distance waits on TASK-M8-54.
- §8's markers become the icon sets, built by TASK-M8-58; this task draws the trace without markers for TASK-M8-58 to add.
- **The one projection:** this task depends on TASK-M7-52 and calls its shared projection.
- Every trace is placed through `place` (TASK-M2-99) on every chart. On a blend that is its nearest-point route, seeded by the previous sample's place, or by the backwards table where there is no previous one or the solve fails from it; the first vertex of a hover trace is the hovered pixel itself; a sample leaves where the solve reports failure, with the rings; where the frame folds the trace takes the point nearest its previous sample. **Not built until the owner has seen TASK-M2-100's report** (a dependency): no threshold and no fallback is picked meanwhile.
- **A blend's trace is drawn unfaded.** Fading a trace by its residual is not built: a blend has no hidden coordinates, the off-slice distance has no value there, and lines § 8's rule applies, no fade, and the GUI says so, until the owner has seen TASK-M2-100's report and decided. No opacity scale for a residual is proposed or chosen. "A failed solve" means the solve did not converge: off the chart's image a large residual is the projection distance, never a failure.
