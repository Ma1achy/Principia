# TASK-M2-70 — The virial pair: its axis kind, descriptor and entry

- **Milestone:** M2
- **Depends on:** TASK-M2-58, TASK-M2-66, TASK-M2-37, TASK-M2-65
- **Reviewers:** code, qa, physics
- **Pitfalls:** none
- **Size:** ~150 lines

## Goal
The kernel's `AxisVirial` is built on TASK-M2-37: this gives it the descriptor the validator needs, the registry's row, and a baked `(configuration axis, Q)` pair inside the cap.

## References
- `docs/design/principia_chart_composition.md` § "9. Then virial"
- `docs/design/principia_chart_composition.md` § "3. The primitive registry"
- `docs/design/principia_chart_reference.md` § "2.1 Feasibility, and the warp that makes every pixel valid"

## Deliverables
- `crates/engine/src/chart_authoring/`: `InvariantQuantity`'s or its kind's row.
- One baked entry.
- `kernel::chart::physical`'s virial axis at `Q₀ > 0` and a held `L_z ≠ 0`: the floor under the rise only, `max(Q₀, Q_min(U)) + (Q_hi − Q₀)·t^γ_K`, the additive form unchanged at `Q₀ = 0`.

## Acceptance tests
- `cargo test -p engine virial_descriptor` — the validator takes it; refused beside hold E and a K axis; forward by mapping: linear agrees with `virial_ratio`; warped at a held L_z ≠ 0 it reads the axis's own coordinate, the inverse of the decode, `Q₀ + 2(K − max(Q₀·|U|/2, L_z²/2I))/|U|`: at `Q₀ = 0` that is `2(K − L_z²/2I)/|U|`, labelled `Q above the floor`; at `Q₀ > 0` the state's own ratio `2K/|U|` where `Q₀ ≥ Q_min(U)` and that ratio less `Q_min(U) − Q₀` elsewhere; `forward(inverse(x)) = x` on every arm, at `Q₀ = 0` and at `Q₀ > 0` on columns with `Q_min(U)` below, at and above `Q₀` (`Q₀ = 1`, `Q_min(U) = 0.25`, `t = 0` reads 1); controls: no descriptor refused, the warped row read as the state's ratio at `Q₀ = 0`, the `Q₀ = 0` form on a `Q₀ > 0` axis where `Q₀ ≥ Q_min(U)`, mutation: a factor changed in the inverse, the row being a scale solve.
- `cargo test -p kernel virial_floor_under_rise` — the floor under the rise only, `max(Q₀, Q_min(U)) + (Q_hi − Q₀)·t^γ_K`, at `Q₀ > 0` and a held `L_z ≠ 0`, the additive form unchanged at `Q₀ = 0`, each arm with its control.
- `cargo test -p engine virial_descriptor` also: at `Q₀ > 0` the axis is labelled Q, a column with `Q_min(U) > Q₀` marked and one with `Q_min(U) ≤ Q₀` unmarked, the readout the state's own ratio.
- Review: the proposal gives the tolerance at f64 and f32 with its criterion, written before the run, and the measured worst over a stated sample (`cargo test -p engine virial_descriptor`); checked by the physics reviewer; confirmed at the M2 gate.

## Notes
- **Build order:** stage 3, the primitive registry and composed axes, each primitive with its round-trip test. It depends on stage 2's task, TASK-M2-65, and merges only with its tests green.
- The virial ratio is kind 3. The floor is computed in `K`, `K = max(Q₀·|U|/2, L_z²/2I) + (Q_hi − Q₀)·t^γ_K·|U|/2`, not as the ratio `max(Q₀, Q_min(U)) + …` multiplied by `|U|/2` afterwards: `L_z²/(I·|U|)·|U|/2` isn't `L_z²/2I` in floating point. The ratio form in chart_reference § 2.1 is the same quantity, read in `Q`.
- The forward and its round trip follow the decode: the axis's coordinate is chart_reference § 2.1's `Q(t) = Q₀ + (Q_hi − Q₀)·t^γ_K`, so on a column where `Q₀` is feasible it is the state's own ratio, and `Q above the floor` holds only at `Q₀ = 0`. At `Q₀ > 0` the axis is labelled Q, the infeasible columns marked as the floor is, the state's own ratio in the readout.
- The round-trip tolerance § 12 gives only as measured worsts is this task's calibration, its criterion written first, set by measurement, confirmed at the M2 gate.
- The CPU evaluates the pair; the baked entry is the fragment's closed form and a test entry.
