# TASK-M7-43 — Contours: the expression's variables and totality, evaluation on the decode, levels, marching squares, and energy contours that follow the active mapping ⚑

- **Milestone:** M7
- **Depends on:** TASK-M7-42, TASK-M2-37, TASK-M2-67, TASK-M2-90
- **Reviewers:** code, qa, physics, perf
- **Pitfalls:** none
- **Size:** ~900 lines, the tests included

## Goal
Contours of any expression over §4.1's variables, total; starting-state contours evaluated on the decode at screen resolution (GPU pass, CPU fallback), playhead contours on the quads' payload; levels by count, step or list; marching squares, no segment over a non-finite or not-a-system cell; energy contours through the decode with the per-pixel warp, true level sets on a tilted plane (L4).

## References
- `docs/design/principia_lines.md` § "4.1 The expression"
- `docs/design/principia_lines.md` § "4.2 Evaluation"
- `docs/design/principia_lines.md` § "4.3 Levels"
- `docs/design/principia_lines.md` § "4.4 Extraction"
- `docs/design/principia_lines.md` § "10. How it fits today's other decisions"

## Deliverables
- `crates/render/src/lines/contours/` (the expression tree, evaluation, levels, extraction).
- Tests `contour_expr`, `contour_eval`, `contour_levels`, `contour_extract`, `energy_contours`.

## Acceptance tests
- `cargo test -p render contour_expr` — each §4.1 example (E; m1/m2; Lz^2/(2*I*K); min(r12,r13,r23)/max(r12,r13,r23); h) evaluates to the decode's value at sampled pixels; log of a negative and a not-a-system pixel give no value; control: an expression evaluated on a not-a-system pixel's decode fails totality.
- `cargo test -p render contour_eval` — a starting-state contour is the CPU's evaluation of the chart on the screen grid by the route the picture's forward table takes, unchanged by a refinement of the quadtree.
- `cargo test -p render contour_levels` — count, step and list give the stated values, log spacing geometric; a pan leaves levels unchanged with follow off and recomputes them with it on; control: follow on by default fails.
- `cargo test -p render contour_extract` — a contour of h lies exactly on the axis ticks (control: h + 0.001 does not); no segment in a cell with a non-finite corner (control: a field with an injected NaN cell shows a gap there); no segment over a blank pixel under F3 Extend; saddles resolved by the centre; polylines continuous.
- `cargo test -p render energy_contours` — on (L_z, E) tilted 30° into a mass logit, the decoded E at points sampled on a contour E = c equals c to 1e-9 relative, under the warp and under the linear option (L4); control: a contour of the axis fraction t (not E) departs from E = c under the tilt.
- `cargo test -p render contour_blend_ends` — on a blend, a Chart variable (`h`, `v`, `s`, `t`) or a Latent variable is evaluated per end chart, at that end's share of opacity (`1 − s` and `s`); an expression that names neither is drawn once on the blend's own state; at `s = 0.0` and `1.0` every contour set's polylines equal the end chart's bitwise; at `s = 0.5` a contour of `h` drawn for end A lies on A's ruler ticks and for end B on B's; controls: `h + 0.001` per end misses the ticks; an `h` evaluated as the summed axis value misses both ends' ticks. `contour_eval` runs on the CPU's f64 screen grid, the check at a depth where f64 itself rounds reported and never asserted against a fixed depth, the control (a contour read from the quads' payload moves with refinement) kept.
- `cargo xtask bench contour_pass` — on the Mac, all cores, the slowest of five warm runs, on the latent chart, the shape sphere's exponential map and a blend of the two at `s = 0.5`: PASS if the half-resolution grid, 960 × 540, takes at most 8.3 ms, half a 60 Hz frame, in motion; the criterion is kept as written and not adjusted after the run; if it misses, the in-motion grid steps down to quarter resolution (lines § 4.2's degrade-in-motion rule), recorded with the numbers; at rest the full grid is reported, not judged; the report says for each chart what the owner will see while moving, half or quarter resolution. **Owed, the owner's:** if a quarter-resolution grid also misses 8.3 ms, the report says so with the numbers and the owner decides, nothing stepped down further meanwhile; benchmark: waits for the human's Mac.
- `cargo test -p render contour_eval` (decode route) — the contour's decode is the route the picture's forward table takes; at depth 30 on the latent chart it matches the CPU f64 decode's level set to one grid cell; past the linearised-decoder switch it is checked against the level set of the one-cell patch the picture itself uses, the depth reached reported; control: a contour from the plain f64 map alone, which stops resolving where f64 rounds while the picture goes on (that arm can fail only at a depth where f64 rounds, so it runs past that depth or is reported void, never passed).

## Notes
- **⚑ Physics review is required** (the instruction's "How to work this", 4): this task does not merge on the code reviewer's word alone; its reviewer list includes physics. It covers L4, the energy contours on a tilted plane.
- Contours reuse the stain's expression syntax, and the playhead reads any field the ledger declares (TASK-M8-51).
- Chart composition: §4.1's variables grow by TASK-M7-72, after this task.
- Starting-state contours are evaluated on the CPU's f64 screen grid for every chart, a blend included; no GPU contour pass is planned (the GPU decode entries stay test entries only). It depends on TASK-M2-67 (the CPU evaluator) and TASK-M2-90 (the blend chart), and it has a benchmark, so `perf` reviews it. Playhead contours, read from the resident quads' payload, are unchanged.
- Contours move to the CPU and keep the decode's precision path. Lines § 4.2's "It uses the same precision path as the decode (the linearised decoder at depth)" stands: the contour's decode is the route the picture's forward table takes, the one-cell patch included where the linearised-decoder switch fires, so "exact at any zoom and any depth of refinement" stays true.
