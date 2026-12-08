# TASK-M2-55 — Saved curved charts, the rest: compositions onto three or four hidden coordinates, a saved chart saved again, and the composed chart's area weight and repeat counting ⚑

- **Milestone:** M2
- **Depends on:** TASK-M2-40, TASK-M2-65
- **Reviewers:** code, qa, physics
- **Pitfalls:** none
- **Size:** ~500 lines, the tests included

## Goal
TASK-M2-40 builds the saved chart and its composition up to two hidden offsets and one saved level, and refuses what lies past them. This task builds the rest: (a) a composition whose offsets land on three or four hidden coordinates, each on its own target, one rule for every new target, including planes in which an axis mixes several hidden coordinates; (b) a saved curved chart saved again, its definition the chain of saved tilts, `R·R′·R″`; and (c) the composed chart's area weight and `ray-degenerate` flag and, on the shape sphere, its `system_image`, `pixel` and `counted_total` repeat counting, as a single tilted chart has them.

## References
- `docs/contracts/principia_chart_decoder_contract.md` § "Tilt (basis edit)"

## Deliverables
- `crates/kernel/src/chart/hidden.rs`: a `Shift` carrying up to four hidden offsets, on distinct or shared coordinates.
- `crates/engine/src/path/chain.rs`: the chain of tilts `R·R′·R″` (placement, area weight, the `ray-degenerate` flag, repeat
  counting and the shape sphere's `pixel` and `counted_total`), and `Segment::save_view_again`.
- `crates/engine/src/path/saved.rs`: a saved curved chart's later levels, in its words (the register's `saved_again_levels`
  and `saved_level_words`); the edit of a saved curved chart's window (pan and zoom), which `path/mod.rs` no longer refuses.
- Tests `saved_chart_wide_*` in `engine/tests/curved_view.rs` and `saved_chart_wide_shift` in `kernel/tests/energy_axes.rs`.

## Acceptance tests
- `cargo test -p kernel saved_chart_wide` and `cargo test -p engine saved_chart_wide`.

## Notes
- **Physics review is required:** it builds the composition of tilts.
- A later level's offset on a coordinate an earlier level turned goes through that level (`R·e_X`), never beside it.
- A level at Lean's rank-losing corner, or a Lean each axis level with one target and both angles set, is refused as the
  base of a tilt into its own target; the second is TASK-M2-56's.
- A chain folds a repeat along one axis only; a slanted lattice of a chain is left unfolded and counted.
- The GUI's Save view as chart has no curved view to save yet, so the chain has no GUI control.
