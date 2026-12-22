# TASK-M4-12 — Checkerboard self-erasing: catch-up at rest, the three-state control and export force-off

- **Milestone:** M4
- **Depends on:** TASK-M4-11
- **Reviewers:** code, perf
- **Pitfalls:** none
- **Size:** ~420 lines

## Goal
The presentation half of checkerboard. A stale pixel shows only its own value from the previous landing (temporal reuse, never spatial interpolation). When the playhead stops — rest, pause, `t_end` / all-terminated — the stale half is marched one landing and promoted at the next barrier, so t = 0 and every quiescent frame is complete and no frame is served checkerboarded except mid-advance. The three-state control (On-permanent default, On-motion-only, Off) is opt-out and forced off in the blocking export loop. The single-playhead invariant holds at every quiescent moment, with a skew of exactly one dt only while advancing. While checkering a landing takes two frames: the first marches half the texels from `k − 1` to `k`, the second the other half, so no texel marches two landings at once and each frame integrates half the texels. The waiting half's colour approximated from its rate (the nudge) is the next task's, not this one's.

## References
- `docs/contracts/principia_canonical_spec.md` § "5. Temporal & rendering model *(authoritative: `temporal_architecture_note`, `render_contract`, `scheduler_contract`, `checkerboard_contract`)*"
- `docs/contracts/principia_canonical_spec.md` § "9. The load-bearing invariants (the walls — the primary comparison checklist)"
- `docs/design/principia_temporal_architecture_note.md` § "The frame loop — the one genuinely new object (and what makes lockstep clean)"
- `docs/contracts/principia_checkerboard_contract.md` § "2. The mechanism: reconstruct-from-previous, resolved through SSAA"
- `docs/contracts/principia_checkerboard_contract.md` § "5. Self-erasing: catch-up at rest, endpoints, and pause"
- `docs/contracts/principia_checkerboard_contract.md` § "6. The single-playhead invariant, relaxed (the one architectural concession)"
- `docs/contracts/principia_scheduler_contract.md` § "Part 7 — The frame loop (lockstep presentation)"
- `docs/contracts/principia_checkerboard_contract.md` § "8. Build-time settles (measure on the real system)"
- `docs/contracts/principia_checkerboard_contract.md` § "3. The three-state control"
- `docs/contracts/principia_checkerboard_contract.md` § "7. Measured imperceptibility (the evidence for the default)"

## Deliverables
- `crates/engine/src/checkerboard.rs`: the setting, the playhead-stationary catch-up (one landing for the stale half, promoted at the barrier), force-off under the blocking policy.
- `crates/render`: the stale-pixel reconstruction reading the pixel's own previous colour/state only.
- `crates/gui/src/side.rs`: the two-frame step (checkered half, whole half; a playhead more than a landing ahead caught up whole), and an export that waits for a whole picture.

## Acceptance tests
- `cargo test -p engine checkerboard_three_state` — each state checkers when the contract says; an export never checkers.
- `cargo test -p engine checkerboard_catch_up` — the fill-in marches the held half one landing; a checkered job is kept for the whole landing.
- `cargo test -p gui checkerboard_in_play` — the lag is at most one landing in play and none at rest; each texel marches one landing a turn; a kept colour is the texel's own.
- `cargo test -p gui checkerboard_an_export` — an export in play takes a whole picture at the playhead.
- `cargo test -p render stale_reconstruction` — a held texel keeps its own colour, never a neighbour's.

## Notes
- The fill-in after a scrub back marches from zero: the kept march only goes forward.
