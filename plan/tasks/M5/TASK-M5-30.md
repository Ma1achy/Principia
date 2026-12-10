# TASK-M5-30 — A lint holds readbacks to an allow-list

- **Milestone:** M5
- **Depends on:** TASK-M5-14, TASK-M5-26, TASK-M5-29
- **Reviewers:** code
- **Pitfalls:** PIT-9
- **Size:** ~200 lines

## Goal
Simulation records stay on the device for colouring. The host reads the device only for a reduction or the live
snapshot (`Field::snapshot`), a capture the user asks for, or a decode check; the hover and inspector sample and
a trace or export the user asks for join the list when they exist. The lint (`xtask/src/lint_readback.rs`, run by its
xtask tests) enumerates every buffer map, mapped range and texture-to-buffer copy in
`engine`, `render` and `gui` against an allow-list of those; a read anywhere else, or an entry that reads nothing,
fails.

## References
- `docs/contracts/principia_lowering_contract.md` § "Part 4 — The precompile rule"
- `docs/design/principia_systems_architecture.md` § "3. The membrane — the deployment view (demoted, not diminished)"

## Deliverables
- `xtask/src/lint_readback.rs`: the allow-list, one entry per function with its purpose and reason.

## Acceptance tests
- A seeded per-frame readback fails the lint; a screen-texture copy fails it; an entry that reads nothing fails it.
