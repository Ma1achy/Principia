# TASK-M2-96 — The invariant construction's second sheet, and a state's sheet from one source with it

- **Milestone:** M2
- **Depends on:** TASK-M2-95, TASK-M2-93, TASK-M2-66, TASK-M2-67
- **Reviewers:** code, qa, physics
- **Pitfalls:** none
- **Size:** kernel; no split named

## Goal
The spin edges of the invariant charts unfold onto the time-reversed sheet `vᵢ = vᵢ^(L) − a·wᵢ`, built from the construction as TASK-M2-93 leaves it, with the seed `w = r/√I`. The same source exposes a state's sheet, the sign of its momentum along the construction's seed (sheet 1 while the system grows, sheet 2 while it shrinks), to TASK-M2-99 (placement).

## References
- `docs/design/principia_chart_reference.md` § "2.2 Deterministic momentum construction"
- `docs/design/principia_lines.md` § "8. Traces"

## Deliverables
- In `crates/kernel` (as `decode/invariant.rs` is, one source for f32 and f64): a sheet input to the construction; sheet 2 built by negating `a` in the same expression, `pᵢ = mᵢ(spin·J rᵢ + (−a)·wᵢ)`.
- A state's sheet, the sign of its seed component, from one source with the construction.
- Measurement M-C's test and report.
- The definition of a state's sheet at a zero seed component, `p·w = 0`, `+0` and `−0` included, written into lines § 8 ("At the new edges") under physics review: one pure function, shared by the decode and `place`.

## Acceptance tests
- `cargo test -p kernel invariant_second_sheet` — on sheet 2, chart_reference § 2.2's three checks (`Σpᵢ = 0`, `L_z(p)`, `K(p)`) to machine precision; the feasibility branch identical on both sheets for the same `(L_z, K*)`; the time-reversal identity, bitwise: `a` coming from `mul_add(−L_z, L_z, 2K*)`, which is even in `L_z`, sheet 2 at `L_z` decodes to positions bitwise equal to, and momenta bitwise equal to the negation of, sheet 1 at `−L_z`, on both backends, a component whose sum is exactly zero compared by `==` (`+0` against `−0`) (control: a sheet 2 built as sheet 1 mirrored in `s`, a repeat, must fail it). Measurement M-C, criterion written before any run: on `InvariantLE` at the register's defaults, 256 × 256 samples over `s ∈ [1, 2]`, `t ∈ [0, 1]`, the share of pixels whose decoded state equals a state of the square's 256 × 256 grid, positions bitwise equal (`==` per component), a pixel matching a grid state when `‖Δp‖₂ ≤ 10⁻¹²·‖p‖₂`, the Euclidean norm over all six momentum components, `p` the grid state's (a zero `p`, the rest start, matches only an exactly equal one); PASS if only pixels on the fold columns (`s = 1, 2`) and the `t = 0` row match; the control (sheet 1 mirrored) must match 100%, else the measurement cannot see a repeat and the result is void. Precondition, checked before the run and reported: the register's default configuration has a qualifying seed, so its outcome is not `Outcome::Degenerate`; a degenerate default configuration makes the result void, not PASS.
- Definition: lines § 8 states which sheet a state with `p·w = 0` is on, for `+0` and for `−0`; the decode and `place` call one pure function for it (a test places every cell of the untilted `t = 0` row and reads the same sheet from both); the physics reviewer approved it.

## Notes
- Acceptance follows the addendum (`plan/charts/m2-chart-addendum-extensions-axes.md`) § C item 2 with measurement M-C, and its sheet reading. The plan documents are under `plan/charts/`; the lines above carry what they say.
- On the clamp below the floor: the clamp arm takes no sheet input, and no pixel is averaged across sheets.
- "The sign of its seed component" is undefined at `p·w = 0`, signed zero included (PIT-11's family). It is not rare: every rest start has it, and on the untilted `t = 0` row every cell is the rest start, shown at `s` and at `2 − s`. The rule is a definition owed, written by this task under physics review; nothing is chosen in the plan.
