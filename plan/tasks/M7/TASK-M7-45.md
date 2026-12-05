# TASK-M7-45 — The decoder's identity per link: each recorded link's own entry hash, refusing exactly the changed link

- **Milestone:** M7
- **Depends on:** TASK-M7-31, TASK-M7-32, TASK-M2-57
- **Reviewers:** code, qa, physics
- **Pitfalls:** none
- **Size:** ~150 lines, the tests included

## Goal
Each recorded link carries its own registry-entry hash beside the build hash and the schema version, in the destinations built by M7, the embedded record's tier 1, the `tEXt` chunk and the profiler header; a record whose link's entry hash differs from the reading build's is refused, "state present, cannot recreate", naming exactly the changed link, and one whose hashes all match recreates across an unrelated schema change, re-integrating rather than reusing a stored payload. A record with no entry hashes is not a payload and is refused; there is no schema-version-only path.

## References
- `docs/design/principia_dd_image_embedding.md` § "6. What travels"
- `docs/design/principia_dd_generation_root.md` § "3.9 The link registry (consolidated from chart contract Part 2.5)"
- `docs/contracts/principia_gui_state_contract.md` § "2. The editable state is the entire coupling surface"

## Deliverables
- The entry hashes, computed at runtime from the registry and required in every record (dd_generation_root §3.9, "Each entry's own hash"), written per block beside the build hash and the schema version in the M7 destinations (tier 1, the `tEXt` chunk, the profiler header), and the per-link refusal.
- Tests `decoder_identity_per_link` and `entry_hashes_written`.

## Acceptance tests
- `cargo test -p engine decoder_identity_per_link` — a record whose masses entry hash differs from the build's is refused naming the masses' link and no other, with the constants its hash covers; a record naming a link the build lacks is refused naming that block and id, with no constants; a record whose four entry hashes match but whose schema version differs recreates, re-integrating rather than reusing its stored payload (`reuse_stored` false), and with the build's own schema version reuses it; a record with no entry hashes is not a payload and is refused, naming `entries`; a record is never written naming a link the build lacks. Constants' scope, on the computed entry hashes: changing `ε_M01` moves the hash of every mass entry and of no α, β or momenta (q) entry; changing `ε_w` or `δ_λ` moves every entry's hash; changing `tanh_sat` moves exactly the entries whose trees hold `tanh` and none of the sigmoid_* and softsign_* entries; changing `mu_max`, which no entry's hash covers, moves none. The all-blocks lead: a record whose four hashes all differ is refused leading with the constants all four hashes cover (`δ_λ` and `ε_w`; the default β link, periodic, holds no `tanh`, so `tanh_sat` does not lead). Each test has a control that fails when its property is broken: a reader that refuses every schema change fails the schema arm, one that ignores the entry hashes fails the masses arm, an unknown link reported as a hash mismatch fails the unknown-link arm, a record of the default links taken as refused fails the write arm, and a hash that mis-scopes a constant fails the constants' arm.
- `cargo test -p engine entry_hashes_written` — the record built from state holds exactly four entry hashes, keyed `mass`, `alpha`, `beta` and `momenta`, each equal to the build registry's entry hash for the record's link id of that block, as decimal strings, and they read back unchanged from the record's bytes and from a PNG's `tEXt` chunk; the profiler header's copy is checked in `prin`'s tests; control: a PNG exported with the `tEXt` chunk off yields no payload to read the hashes from.

## Notes
- TASK-M7-44 measures tier 1 with the hashes, so it depends on this task.
- **⚑ Physics review is required** (the instruction's "How to work this", 4): this task does not merge on the code reviewer's word alone; its reviewer list includes physics.
- The hashes are kept to the destinations M7 builds. The animation spec (TASK-M8-31), snapshot JSON and a share link (TASK-M8-32) carry the hashes where they are built, and the cross-destination check (TASK-M8-53) checks all six. Each entry's hash also covers the registry constants its decode reaches (`tanh_sat`, `ε_M01`, `δ_λ`, `ε_w`), and `decoder_identity_per_link` has the constants' control.
- This task depends on TASK-M7-32, which builds the `tEXt` chunk that `entry_hashes_written` reads back.
- The refusal names the constants a mismatched link's hash covers as well as the link; `decoder_identity_per_link` checks each constant's scope (`ε_M01` the mass entries only, `ε_w` every entry, `tanh_sat` never a sigmoid_* or softsign_* entry); the decoder's construction, the operators' evaluation and the emitter's rules stay with the build-hash component.
- A record made past `ℓ_switch` names its route, exact or patch, and for a patch the quad's level and address (TASK-M2-87's record contract), so recreation re-forms the patch and reproduces it bitwise, on every machine.
- A record written before the route landed recreates through today's f32
  decode, kept for it, bit for bit. This task
  makes the implementation choice: how a record says which route wrote it (a route marker
  beside the entry hashes, or the build hash and schema version it already carries), under physics review.
