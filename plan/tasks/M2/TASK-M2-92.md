# TASK-M2-92 — The backwards table on the CPU: bake, key, fold flag, search

- **Milestone:** M2
- **Depends on:** TASK-M2-86, TASK-M2-89, TASK-M2-101, TASK-M2-102, TASK-M2-103, TASK-M2-104
- **Reviewers:** code, qa, physics
- **Pitfalls:** none
- **Size:** one task: the plans give no natural split; size is judged by the reviewers alone, with no split for a mutant count.

## Goal
The backwards table and its search, built and measured on the CPU before any shader (never a refusal). It serves anything that places a running or saved state on a chart, not the fragment's list alone: TASK-M2-99 (placement) is seeded by it.

## References
- `docs/design/principia_chart_composition.md` § "10.6 Placement: one function for "where is this state on this chart""

## Deliverables
- In `crates/engine`: the bake of a chart's backwards table, its key, its fold flag and the search, on the CPU.
- The measurement's test and report.

## Acceptance tests
- `cargo test -p engine backwards_table_cpu` — for each kernel chart of the first slice, a baked backwards table and search on the CPU return every forward node to its own cell. Measurement: at `t = 0` and after a run, 256 × 256 samples, table 64, scan 16 (the prototype's sensible point, re-measured, not adopted): the wrong share (a worse match than an exhaustive search of the same table) and the round-trip error in cells; criterion written before any run: PASS if the wrong share at `t = 0` is at most the prototype's figure for the same kind of chart (0.00% on the plain sphere and latent charts, 0.12% on `(L_z, E)`); EXPLAINED DIVERGENCE if worse with a named cause; else UNEXPLAINED. Outside a morph the table seeds a refinement on the chart's forward code.
- `cargo test -p engine backwards_table_blend` — the re-plan's open item O4 (criterion written before any run): at `t = 0`, 256 × 256 samples, table 64 and 128, scan 16, the latent chart to the exponential-map sphere at `s = 0.25`, 0.5 and 0.75: the wrong share by route (baked, scan), and the folded share by TASK-M2-90's signed fold indicator. PASS if the wrong share outside folded cells is at most this task's figure for plain charts of the same kind (0.00% on the plain sphere and latent charts); EXPLAINED DIVERGENCE if the excess lies in folded cells (where a blend folds there is no true copy, the nearest answers, labelled) or has another cause the physics reviewer names; else UNEXPLAINED. Positive control: a table off by one node raises the wrong share, or the run is void.
- `cargo test -p engine backwards_table_size_gauge` — the re-plan's open item O9 : the kernel's encode (step 0, `canon.rs`) reused, never a new map; a backwards round trip on states on the chart's own image, each also taken at a size `I ≠ 1`; two checks: the chart point found for the state at `I ≠ 1` equals the one found for the same state rescaled to `I = 1`, within the stated tolerance, and the decode equals the state's canonical form (the size gauge); control: an unrescaled lookup lands on a different chart point and fails the first check.

## Notes
- Acceptance follows the chart re-plan (`plan/charts/m2-chart-system-replan.md`); its scope is every consumer. The plan documents are under `plan/charts/`; the lines above carry what they say.
- The † edge to TASK-M2-89 (the forward-table builder) is kept: the forward nodes the search must return are that builder's. TASK-M2-86 is the plan's own edge (open item O1), and TASK-M2-101 to TASK-M2-104 the addendum's (§ C item 3 slots the kinds before this task).
- The re-plan's open items O4 and O9 are this task's implementer's. O4: the blend from the kernel's latent chart (periodic `β`, TASK-M2-57) to the exponential-map sphere, the wrong share by route against the folded share by the signed fold indicator TASK-M2-90 defines, at table 64 and 128; the cause is the physics reviewer's. O9: the kernel's encode (step 0, `canon.rs`) is reused, never a new map; measured by a backwards round trip on states on the chart's own image, each also taken at a size `I ≠ 1`; criterion, two checks: the chart point found for the state at `I ≠ 1` equals the one found for the same state rescaled to `I = 1`, within the stated tolerance, and the decode equals the state's canonical form (the size gauge); an unrescaled lookup, the control, lands on a different chart point and fails the first check. Both are acceptance lines (`backwards_table_blend`, `backwards_table_size_gauge`).
- The backwards table belongs to the chart: one table per chart plane at home scale, independent of the quadtree and of the per-quad forward tables, since the question is where a state is on the chart, not in the view. "Every forward node" in the acceptance is the table's own forward nodes; the † edge to TASK-M2-89 is for its evaluator. The table is rebuilt on a new plane, an axis or map change and each morph frame, never on in-plane pan, zoom or a playhead move; whether a rotation reuses it is reported by TASK-M2-99's measurement M-D.
- The acceptance lines that read `place` live in TASK-M2-99, which builds `place` and depends on this task, so this task could not run them and the reverse edge would close a cycle: all of `backwards_table_depth` (measurement M-D) and the share still wrong after `place` refines it, from `backwards_table_blend` (now `backwards_table_blend_place`). The blend's wrong share by route and its folded share stay here, their criterion and control unchanged.
