# TASK-M3-81 — The hierarchy condition for escape (d/a ≥ 3) and the tau gap it opens

- **Milestone:** M3
- **Depends on:** TASK-M3-34
- **Reviewers:** code, qa, physics

## Pass criterion (written before the build)
Measured per slice on the recorded re-validation set (`fixtures/gates/tau-gap/revalidation_set.json`: `config
stability`, `config basin`, `deep interior`, each 64 × 64, Heggie × RK4, marched to 3·t_max), and on region D and the
latent default view, with `tau = 1e-2`:
- The lowest wrong-firing chord U is at least 3× its value without the condition, on **every** slice (measured:
  `config stability` 1.35e-2 → 0.83, `deep interior` 3.3e-2 → 0.24).
- Recall by 1.5 horizons falls by less than 0.1 on every slice, against the same slice without the condition.
- No false positive against check 2's ground truth on any slice.
- Control: the condition at `d/a ≥ 0` (always satisfied) reproduces the unconditioned U and fails the first line.

## Goal
Escape fires only when the farthest body is at least `k = 3` pair separations from the other two (`d/a ≥ 3`, `a` the
other two bodies' separation), on top of `E_rel > 0` and `|Δn̂| < tau` over the window. A bound triple with a wide
inner pair has chords far below the pooled gap's U; this removes the bound runs that fire early because the shape
point moves slowly, which is what closed the gap to 1.08× (pitfalls §2.2, "Why 383× became 1.08×").

## Deliverables
- The condition in the escape detector (`crates/kernel/src/detect/escape.rs`), `k` in the constants register, shared
  by the CPU and GPU paths.
- The per-slice measurement above, in `crates/validation`'s tau-gap runner, with its control.
- The confirmed `tau` with the new gap as evidence; the tau-gap gate's register-`tau` check then passes without a
  moved threshold.

## Notes
- Needs a physics review: the condition changes what the escape label means near the threshold of a hierarchy.
- Open: the `deep interior` recall of 0.465 at `tau = 1e-2` is a known gap (`plan/KNOWN.md`); this task reports
  whether the condition lets a larger `tau` recover it.
