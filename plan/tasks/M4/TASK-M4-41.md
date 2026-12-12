# TASK-M4-41 — Runtime Δ_sync and η at the kernel level, and the reference quantum Δ_ref

- **Milestone:** M4
- **Depends on:** TASK-M4-40
- **Reviewers:** code, qa, physics
- **Pitfalls:** §4
- **Size:** ~400 lines

## Goal
`Δ_sync` and `η` reach every regularised march as run-time values, not folded constants, and Heggie's and logH's step
is sized from a fixed reference quantum `Δ_ref` (default 1/8), so `Δ_sync` sets how often the march is looked at and
`η` how accurately it integrates.

## References
- `docs/design/principia_one_march.md` § "One clock", § "Accuracy and speed controls"

## Deliverables
- `HgConfig::params()`, `LhConfig` and `AzConfig` take `Δ_sync` and `η` at run time; `Δ_ref` in the step rule, the
  contract's step-size line rewritten.
- The figure-eight anchor's non-dyadic `Δ_sync = T/n` reaches the march as a value, with `Δ_ref = Δ_sync = T/n`, so
  its η ladder is unchanged.

## Acceptance tests
- `cargo test -p engine --test goldens march_pins` — unchanged at the defaults (`Δ_sync = 1/8`; the defaults stay
  bitwise there only).
- Figure-eight closure at `Δ_ref = Δ_sync = T/n` unchanged.
- A test that at fixed `Δ_ref` the state at common times for `Δ_sync = 1/8` against `1/16` differs by less than its
  line, written before the run; control: steps sized from `Δ_sync` fail it.
