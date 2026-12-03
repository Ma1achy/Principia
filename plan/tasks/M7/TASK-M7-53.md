# TASK-M7-53 — The schema version hashes only the layout and kernel columns; a ledger scale edit re-styles with zero recompute

- **Milestone:** M7
- **Depends on:** TASK-M7-05, TASK-M5-06
- **Reviewers:** code, qa, physics
- **Pitfalls:** none
- **Size:** ~200 lines

## Goal
The schema version hashes only the ledger columns that decide the payload's layout or the kernel's output. `scale`, and any other render-only column, leaves the hash. Today
`crates/ledger/src/version.rs` hashes each entry's `scale` into the schema version, so a ledger scale edit invalidates
every cached payload, against seam 5's "zero recompute" (dd_colouring §4). This task takes `scale` out of
the hash and runs seam 5 end to end.

## References
- `docs/design/principia_dd_generation_root.md` § "2. Consolidated contract"
- `docs/design/principia_dd_generation_root.md` § "4. Seams (obligations → integration tests)"
- `docs/design/principia_dd_colouring.md` § "4. Seams (obligations → integration tests)"
- `docs/contracts/principia_caching_contract.md` § "Part 1 — Two-level keying: identity vs validity"

## Deliverables
- `crates/ledger/src/version.rs`: the schema version hashes only the columns that decide the payload's layout or the
  kernel's output; `scale` leaves the hash; the set of excluded columns is one named list.
- Seam 5's end-to-end test: a regenerated ledger with one field's `scale` changed.

## Acceptance tests
- `cargo test -p ledger schema_version_columns` — changing one entry's `scale` leaves the schema version unchanged;
  changing a bit offset, a width, a type or a continuation-table entry changes it; control: a variant hashing `scale`
  fails.
- `cargo test -p engine schema_signature_scale` — the cache test extended: one field's `scale` changed alone
  leaves the hash and the compatibility signature unchanged and the cached payload is served; a bit offset flipped still
  invalidates it; control: a variant hashing `scale` fails.
- `cargo test -p render seam5_scale_edit_schema_zero_recompute` — seam 5 end to end: with the regenerated ledger the
  schema version is read and unchanged, the view re-styles, the cache serves the same payload and the dispatch counter
  is unchanged; control: a variant hashing `scale` changes the schema version, invalidates the cached payload and
  fails. A new test, distinct from `crates/render/tests/compaction_ramps.rs:1615`'s
  `ledger_scale_restyle_zero_recompute`, which never consults the schema version and passes on main today.

## Notes
- The zero-recompute arm of TASK-M7-05's scale re-style runs here. TASK-M5-06's schema-signature requirement reads "a layout or kernel change"; TASK-M0-12's (merged) stays as built. Every `scale` arm is here, since neither earlier task can pass it.
- qa exception: `crates/ledger/tests/all/qa_TASK-M0-12.rs:143-149`, the
  `scale` edit in `entry_edits` run by `qa_m012_every_field_of_every_entry_changes_the_version` (module doc :4), asserts
  that a `scale` change moves the version, the opposite of the ruling. It changes here as an `M` line on a qa file whose
  commits are all qa's (f4cb7e8e, 1c68f65c): the `scale` edit moves to a "leaves the version unchanged" arm. The code
  reviewer confirms no other assertion is weakened.
- The ledger qa path above is under `crates/ledger/tests/all/` (ledger's tests are one binary, `all`); the line span is unchanged.
