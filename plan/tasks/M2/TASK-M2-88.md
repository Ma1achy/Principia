# TASK-M2-88 — Slopes in three tiers: exact (dual numbers), implicit or none, a flag at each kink site

- **Milestone:** M2
- **Depends on:** TASK-M2-66, TASK-M2-67
- **Reviewers:** code, qa, physics
- **Pitfalls:** none
- **Size:** kernel; splits by tier if over the limit

## Goal
Each map declares its slope tier: exact, by a dual-number type over the four bit-level traits; implicit; or none, a map with no exact slopes being still a valid chart. Exact or implicit slopes are the linearised decoder's `J_D`, central differences only the check.

## References
- `docs/design/principia_chart_composition.md` § "3. The primitive registry"

## Deliverables
- The dual-number type over the four bit-level traits, and each map's declared tier in its registry row (TASK-M2-66's rows).
- The flag a tier-1 or tier-2 map sets at each kink site.
- Measurement M-B's test and its report.
- The registry-wide test that every registered map declares its tier, and its control.

## Acceptance tests
- `cargo test -p kernel slope_tiers` — each map declares its tier; a tier-1 or tier-2 map sets the flag at each listed kink site; a tier-3 map is accepted with no slope, each sample evaluated on the CPU. Measurement M-B, for each tier-1 or tier-2 map: the dual slope against a central difference at the step `h_k = ε^{1/3}·max(1, |x_k|)` in f64, at points away from the flagged sites by more than that step; criterion, written before the run: per column, agreement within the central difference's error at that step, its truncation `h_k²·|f'''|/6` plus its rounding `ε·|f|/h_k`, each of order `ε^{2/3}`, with `|f'''|` bounded from the map's own closed form and stated before the run; the control flips the sign of a column whose norm is at least 100 times that bound, and must fail.
- `cargo test -p engine slope_tier_declared` — registry-wide, it enumerates every map registered in the primitive registry (TASK-M2-66's rows, `crates/engine/src/chart_authoring/registry.rs`) and fails on any map without a declared slope tier, so a map a later task adds is caught with no wiring of its own; control: a tierless map registered must fail.

## Notes
- Acceptance follows the chart re-plan (`plan/charts/m2-chart-system-replan.md`), with measurement M-B. The plan documents are under `plan/charts/`; the lines above carry what they say.
- Both † edges are kept: the tier is declared in TASK-M2-66's registry rows, and a tier-3 map's samples are TASK-M2-67's CPU evaluator's.
- The requirements for `J_D` by central differences stay with their closing tasks, TASK-M6-07 and TASK-M5-04, which read this task's slopes.
- The re-plan's open item O2 (exact slopes not built in the prototype) is closed by M-B.
- The requirement that each map declares its slope tier is closed by this task alone, and no map task depends on it or carries it, so the registry-wide test `slope_tier_declared` and its control are in the Deliverables and the Acceptance tests (through `plan/tools/reqio.py`). Nothing here changes behaviour.
- The kink flags this task sets are read by the switch's admission check: a quad past `ℓ_switch` whose footprint meets a flagged site is exact per sample (built by TASK-M6-08).
