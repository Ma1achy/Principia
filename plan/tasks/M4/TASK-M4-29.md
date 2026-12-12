# TASK-M4-29 — Written forms for `E_rel` and `|Δn̂|` that use no driver division or `√` in the decision

- **Milestone:** M4
- **Depends on:** TASK-M4-02, TASK-M3-12
- **Reviewers:** code, qa, physics
- **Pitfalls:** PIT-2.2, PIT-9
- **Size:** ~250 lines

## Goal
Cross-backend bit-identity is read as bit-identical branch decisions, and that holds only if the escape branch's two inputs reach their decisions through no driver's division or root. This task writes both forms, in the integrator contract, and builds them, so TASK-M4-03 enumerates and tests them. Under speed first GPU against CPU is structural (TASK-M4-47), and TASK-M4-48 replaces both forms with the plain ones once guard 2 holds on the shipped math mode.

## References
- `docs/contracts/principia_integrator_contract.md` § "Part 4 — Determinism, and the substep as the subtle seam"
- `docs/contracts/principia_integrator_contract.md` § "Part 7 — Detectors as the `SimState` producer"
- `docs/notes/principia_gpu_determinism_note.md` § "The discipline (each rule = one measured failure)"

## Deliverables
- `docs/contracts/principia_integrator_contract.md` Part 4: the written form of each decision, for example `E_rel > 0` multiplied through by `d` and squared, and `|Δn̂| < tau` squared and multiplied through by the `I`s; the sign conditions each step of the rewrite relies on; the range over which no product overflows or goes subnormal; approved by the physics reviewer before code.
- `crates/kernel`: the two forms at the decision, f32 and f64 alike; the escape detector (TASK-M3-12) reads them.
- `|Δn̂|`'s inputs traced to the stored or computed values they read: `crates/kernel/src/shape.rs`:51-69 divides by `m01` and `i`, and has a `√` in `s` feeding `p` and `q`, so the form must not rest on `n̂` as computed there.

## Acceptance tests
- `cargo test -p kernel branch_forms` — agreement with the exact comparison on fuzzed states and constructed near-ties at f32 and f64; control: `/` and `√` emulated one ulp off flip the formula as plainly written and not the written form.
- Review checklist (physics reviewer) — the forms, their sign conditions and their range; no `/` or `√` between the state and the decision.

## Notes
- The quantities do not change. A decision may differ from the old form's only at rounding, near a tie; any label fixture that moves is named in the PR.
- If a form cannot avoid a driver operation for an input, stop and queue it: the branch-decision bit-identity rests on these forms.
- This task covers `E_rel` and `|Δn̂|` only; the ionisation gate's total `E > 0` is the enumerated exception, not this task's. The form here at `ε = 0` must agree with the softened form at `ε ≠ 0`, `|Δv|⁴·(d² + ε²) > 4·(M_pair + m_b)²` (integrator contract Part 4; TASK-M9-39).
