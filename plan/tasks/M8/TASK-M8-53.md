# TASK-M8-53 — The round-trip rule: every export the identity on `SimConfig` and `RenderState`, no empty struct, every destination carrying the links, and the tiers reported in the GUI

- **Milestone:** M8
- **Depends on:** TASK-M8-01, TASK-M8-28, TASK-M8-31, TASK-M8-32, TASK-M8-33, TASK-M7-44, TASK-M8-48, TASK-M8-50, TASK-M8-46, TASK-M8-52, TASK-M2-21, TASK-M2-36, TASK-M2-37, TASK-M2-40
- **Reviewers:** code, qa, gui, physics
- **Pitfalls:** none
- **Size:** ~600 lines, the tests included

## Goal
Importing any export is the identity on `SimConfig` and `RenderState` (T1, over a state with every leaf off its launch value, with the default state as control); no struct of either serialises to `{}` (T2); each of the six destinations carries a non-default link and parameter (C9); the Export & share window reports the tiers that fit before the share, and Import picture reports the tiers recovered and badges a fallback (RT3).

## References
- `docs/contracts/principia_gui_state_contract.md` § "2. The editable state is the entire coupling surface"
- `docs/contracts/principia_export_animation_contract.md` § "Part 5 — Determinism & reproducibility"
- `docs/contracts/principia_export_animation_contract.md` § "Part 6 — Sharing: the spec is the object, the video is its shadow"
- `docs/gui/principia_render_gui_spec.md` § "Export & share"
- `docs/gui/principia_render_gui_spec.md` § "G9. Import picture · saved views · record a sweep (`09_importrecord.png`)"

## Deliverables
- T1's state generator and the round trip over every path.
- T2's struct-walking serializer.
- C9 over the six destinations.
- The tier report in Export & share and Import picture, and the fallback badge, in the figure's header strip.
- Tests `round_trip_identity`, `no_empty_structs`, `every_destination_links`, `export_tier_report`.

## Acceptance tests
- `cargo test -p engine every_destination_links` — every destination (snapshot JSON, a share link, the profiler header, the embedded record, the tEXt chunk and an animation spec) carries a non-default link and parameter that read back equal to the set value, and at the defaults every link field is still present; each also carries, beside the build hash and the schema version, the four entry hashes of its links, with a control (a destination missing one fails) (C9).
- `cargo test -p engine round_trip_identity` — importing any export (snapshot JSON, share links, the pxpack record written whole, the profiler header's config, the animation spec, the PNG tEXt chunk) is the identity on `SimConfig` and `RenderState`, the imported canonical text equal byte for byte; only the image's low-bit embedding may lose tiers (T1).
- `cargo test -p engine no_empty_structs` — every struct of `SimConfig` and `RenderState`, recursively, serialises at least one field in T1's non-default state, never `{}`; a map or a list may be empty (T2).
- `cargo test -p gui export_tier_report` — the Export & share window reports, before the share, which tiers fit the image's embedding at the chosen size (or "not embedded"); Import picture reports the tiers recovered and the fourth outcome "state present, cannot recreate" and "links unrecorded"; a recreated view that is a fallback is badged in the figure's header strip, never over the plot, naming what was not embedded or assumed.

## Notes
- T2 fires on today's `Links {}`, `Chart {}`, `Slice {}`, `Integrator {}`, `Collision {}`, `Quality {}` and `Palette {}`; this task depends on the tasks that fill them, so main never goes red. The PR records that T2 fired on all seven before they were filled.
- Physics reviews that tier 1 round-trips everything that decides integration; this task does not merge on the code reviewer's word alone.
- `ViewUI` is not exported; `f3_fill` rides beside the two structs outside the identity.
- `every_destination_links` also checks the four entry hashes in each of the six destinations, with a control (a destination missing one fails).
