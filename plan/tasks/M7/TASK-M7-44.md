# TASK-M7-44 — The embedding's tiers: the tier table, the drop from the bottom and never below physics, the colour flag and layout version 4, the report, old records, and capacity re-measured ⚑

- **Milestone:** M7
- **Depends on:** TASK-M7-31, TASK-M7-32, TASK-M7-45
- **Reviewers:** code, qa, physics
- **Pitfalls:** none
- **Size:** ~600 lines, the tests included

## Goal
Every field of `SimConfig` and `RenderState` is given a tier in one compile-time-exhaustive table (`crates/engine/src/contract/tiers.rs`); the image's low-bit writer embeds the largest whole-tier set that fits, never cutting a tier and never below tier 1, writing nothing ("not embedded") if tier 1 does not fit; the record's flags say which tiers it holds (bit 3 `colour`, layout version 4); writer and reader report them; a pre-X1 record (`"links":{}`) recreates under its own build's defaults or on acceptance; §7's capacity is re-measured.

## References
- `docs/design/principia_dd_image_embedding.md` § "2. Layout"
- `docs/design/principia_dd_image_embedding.md` § "6. What travels"
- `docs/design/principia_dd_image_embedding.md` § "7. Measured capacity and behaviour"
- `docs/design/principia_dd_image_embedding.md` § "9. Obligations"
- `docs/contracts/principia_gui_state_contract.md` § "2. The editable state is the entire coupling surface"

## Deliverables
- `crates/engine/src/contract/tiers.rs` and `TIERS`.
- The tiered writer and the flags in `crates/render/src/embed/`; the version-4 layout.
- The old-record reading; the re-measured §7 table, in the PR and in a docs edit through the porting rule.
- Tests `tier_table` (with its compile-fail arm), `embed_tiers`, `embed_tier_flags`, `embed_old_records`; the capacity measurement.
- If tiers 1 and 2 don't fit at 64² or 128² for `tier2_typical_stain`, tier 2 split into 2a above 2b in the tier table, and the capacity table measured on the split tiers.

## Acceptance tests
- `cargo test -p render embed_old_records` — a version-3 record with `"links":{}` under the same build hash recreates labelled this build's defaults; under another build hash it reads links unrecorded and recreates only on acceptance, badged links assumed; a written record's version byte is 4; control: a version-4 record with `"links":{}` is refused as malformed.
- Capacity measurement on the Mac — the measurement table at 64², 128², 256², 512², 1024² for the three tier sets, recorded in §7 (§7's table rewritten), tier 1 holding the four entry hashes; at 64² it states whether one config-only tile still holds; it reports tier 2's own size and, at 64² and 128², whether tiers 1 and 2 fit for the default stain and for the fixture `tier2_typical_stain`, which this task adds: a built-in colour mode other than the default with every parameter off its default, a fixed ramp window, two overlays on, and the line system holding the Grid preset and one contour set of three levels; a record that does not fit reports not embedded and writes no partial tile; if tiers 1 and 2 do not fit at 64² or 128² for `tier2_typical_stain`, tier 2 splits and the table is measured on the split tiers.
- `cargo test -p render embed_tiers` — at each supported resolution, the tier-1 state with a custom shader embeds the largest tier set that fits; the recovered tiers equal the writer's report; tier 1 is bitwise whenever anything is embedded; at a size below tier 1 the result is not embedded and no partial record; mutation arm: a writer that drops tier 1 fields before tier 3 fails.
- `cargo test -p render embed_tier_flags` — a tier-1 record has bits 2 and 3 clear, a tier-1-2 record bit 3 set, all three both; the writer's report and the reader's recovered set equal the flags; control: a record with source set and colour clear is discarded whole.
- `cargo test -p engine tier_table` — `TIERS` assigns every leaf of both structs exactly one tier, `SimConfig`'s all tier 1; the writer's tier bytes are built from the table; a compile-fail test adding a field without a tier fails to build with the field named.

## Notes
- **⚑ Physics review is required** (the instruction's "How to work this", 4): this task does not merge on the code reviewer's word alone; its reviewer list includes physics. It covers that tier 1 holds everything that decides which systems are integrated and how.
- qa files that must change, in this task's qa commit: `crates/render/tests/qa_TASK-M7-27.rs` (`DOC_VERSION` at :19 and :20; the reserved-flags loop at :341–348, bit 3 now defined). The PR lists each `M` line with its reason.
- The version byte is a calibration, confirmed at the M7 gate.
- Whether tier 2 splits waits for this task's capacity re-measure. The PR reports tier 2's own size and, at 64² and 128², whether tiers 1 and 2 fit for the default stain and a typical edited one; the measurement decides. Meanwhile tier 2 is whole.
- Tier 1 carries the four entry hashes beside the build hash and the schema version; the measurement includes them (TASK-M7-45, a dependency).
- The "typical edited" stain is the fixture `tier2_typical_stain`, added by this task with the contents the capacity measurement names.
