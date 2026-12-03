# TASK-M8-71 — Print graph provenance and round trip: `RenderState.print` by value in every destination, tiers 2 and 3, the custom node dropped and badged, and keyframes

- **Milestone:** M8
- **Depends on:** TASK-M8-53, TASK-M8-31, TASK-M8-32, TASK-M8-69, TASK-M7-66
- **Reviewers:** code, gui, perf
- **Pitfalls:** none
- **Size:** ~500 lines, the tests included

## Goal
`RenderState.print` recorded by value (a preset as the graph it expanded to, its id a label) in snapshot JSON, share links, pxpack, the embedded record, the `tEXt` chunk, the profiler header's `config` and the animation spec, round-tripping bitwise (§11 test 10); every `PrintGraph` field in the tier table, built-ins tier 2, custom WGSL tier 3, a dropped tier recreating as the design doc §9 says, badged; numeric settings interpolating across keyframes and a structure or preset change a cut, with the definition of which settings count as numeric.

## References
- `docs/design/principia_print_graph.md` § "9. Provenance"
- `docs/design/principia_print_graph.md` § "6.1 Determinism"
- `docs/design/principia_print_graph.md` § "11. Tests (each with an arm that can fail)"
- `docs/design/principia_dd_image_embedding.md` § "6. What travels"
- `docs/contracts/principia_gui_state_contract.md` § "2. The editable state is the entire coupling surface"
- `docs/gui/principia_render_gui_spec.md` § "Export & share"

## Deliverables
- `crates/engine/src/contract/` — `PrintGraph` in `RenderState`'s serialisation and the tier table.
- `docs/design/principia_print_graph.md` §9 — the numeric-settings definition, with a "Removed lines" note.
- Tests `print_round_trip`, `print_tiers`, `print_keyframes`.

## Acceptance tests
- `cargo test -p engine print_round_trip` — such a graph survives each of the seven destinations bitwise; control: a record that stores a preset by id alone fails after the built-in preset fixture is changed.
- `cargo test -p engine print_tiers` — every `PrintGraph` field is in the tier table; an image too small for tier 3 recreates the graph with the custom node missing and the fallback badge set; one too small for tier 2 recreates Plain, badged; control: a `PrintGraph` field added to a fixture without a tier fails the table's completeness check (RT4).
- `cargo test -p engine print_keyframes` — `depth` 0.2 → 0.8 over ten frames passes through 0.5 at the midpoint; Linocut → Halftone switches at the keyframe with no blended frame; control: an interpolator that cross-fades the two graphs fails.
- Definition: §9 classes every setting type; the gui reviewer checks that no interpolated value ever feeds a seeded stream a non-integer seed.

## Notes
- Reviewers: the gui and perf reviewers for the Print graph; the physics reviewer for the field inputs only.
