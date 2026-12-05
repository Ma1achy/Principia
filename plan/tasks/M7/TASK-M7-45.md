# TASK-M7-45 — The decoder's identity per link: each recorded link's own entry hash, refusing exactly the changed link

- **Milestone:** M7
- **Depends on:** TASK-M7-31, TASK-M7-32, TASK-M2-57
- **Reviewers:** code, qa, physics
- **Pitfalls:** none
- **Size:** ~150 lines, the tests included

## Goal
Each recorded link carries its own registry-entry hash beside the build hash and the schema version, in the destinations built by M7, the embedded record's tier 1, the `tEXt` chunk and the profiler header; a record whose link's entry hash differs from the reading build's is refused, "state present, cannot recreate", naming exactly the changed link, and one whose hashes all match recreates across an unrelated schema change, re-integrating rather than reusing a stored payload.

## References
- `docs/design/principia_dd_image_embedding.md` § "6. What travels"
- `docs/design/principia_dd_generation_root.md` § "3.9 The link registry (consolidated from chart contract Part 2.5)"
- `docs/contracts/principia_gui_state_contract.md` § "2. The editable state is the entire coupling surface"

## Deliverables
- The generated entry hashes (dd_generation_root §3.9, "Each entry's own hash"), written per block beside the build hash and the schema version in the M7 destinations (tier 1, the `tEXt` chunk, the profiler header), and the per-link refusal.
- Tests `decoder_identity_per_link` and `entry_hashes_written`.

## Acceptance tests
- `cargo test -p engine decoder_identity_per_link` — a record whose masses entry hash differs from the build's is refused naming the masses' link and no other; a record whose four entry hashes match but whose schema version differs because a payload-ledger entry no decode reads changed (the f16 pack clamp) recreates, re-integrating rather than reusing its stored payload; a record made before `tanh_sat` changed, and one made before `δ_λ` changed, are each refused, naming the links whose hashes those constants reach (every tanh-bearing link for `tanh_sat`, every link for `δ_λ`), never recreated silently; control: an unchanged record recreates and reuses its payload; a reader that refuses every schema change fails the payload-only arm, one that ignores the entry hashes fails the first, and an entry hash that leaves out `tanh_sat` or `δ_λ` fails the constants' arm. Constants' scope, on the build's generated entry hashes: changing `ε_M01` moves the hash of every mass entry and of no α, β or momenta (q) entry; changing `ε_w` moves every entry's hash; changing `tanh_sat` moves every tanh-bearing entry's hash and leaves every sigmoid_* and softsign_* entry's unchanged; each refusal of a constant's change names the link and the constants its hash covers; controls: an entry hash that leaves out `ε_M01` fails the `ε_M01` arm, one that leaves out `ε_w` fails the `ε_w` arm, one that hashes `tanh_sat` into every entry fails the `tanh_sat` arm, and a refusal that names the link alone fails the naming arm. The all-blocks lead: a record made before `ε_w` changed has all four blocks mismatched and is refused leading with the constants all four hashes cover (`δ_λ` and `ε_w`); on a record whose four links are all tanh-bearing (stick_breaking masses, tanh_alpha, tanh_beta, tanh_q), a `tanh_sat` change mismatches all four and the refusal leads with `tanh_sat` among the shared constants; on a record with a non-tanh link, the same `ε_w` change leads with `δ_λ` and `ε_w` and not `tanh_sat`; controls: a refusal with no lead fails, and one whose lead is fixed to `δ_λ` and `ε_w` fails the all-tanh arm.
- `cargo test -p engine entry_hashes_written` — each of the three M7 destinations (tier 1, the `tEXt` chunk, the profiler header) reads back four entry hashes, each equal to the build registry's entry hash for the record's link id of that block, as decimal strings; a fixture registry with softsign_q's forward altered changes softsign_q's entry hash and the schema version and leaves every other entry's hash unchanged; control: a `SimConfig` whose canonical text holds an entry hash fails (the hashes are the record's, not the view's).

## Notes
- The schema-version refusal stays for a record with no entry hashes. TASK-M7-44 measures tier 1 with the hashes, so it depends on this task.
- **⚑ Physics review is required** (the instruction's "How to work this", 4): this task does not merge on the code reviewer's word alone; its reviewer list includes physics.
- The hashes are kept to the destinations M7 builds. The animation spec (TASK-M8-31), snapshot JSON and a share link (TASK-M8-32) carry the hashes where they are built, and the cross-destination check (TASK-M8-53) checks all six. Each entry's hash also covers the registry constants its decode reaches (`tanh_sat`, `ε_M01`, `δ_λ`, `ε_w`), and `decoder_identity_per_link` has the constants' control.
- This task depends on TASK-M7-32, which builds the `tEXt` chunk that `entry_hashes_written` reads back.
- The refusal names the constants a mismatched link's hash covers as well as the link; `decoder_identity_per_link` checks each constant's scope (`ε_M01` the mass entries only, `ε_w` every entry, `tanh_sat` never a sigmoid_* or softsign_* entry); the decoder's construction, the operators' evaluation and the emitter's rules stay with the build-hash component.
- A record made past `ℓ_switch` names its route, exact or patch, and for a patch the quad's level and address (TASK-M2-87's record contract), so recreation re-forms the patch and reproduces it bitwise, on every machine.
- A record written before the route landed recreates through today's f32
  decode, kept for it, bit for bit. This task
  makes the implementation choice: how a record says which route wrote it (a route marker
  beside the entry hashes, or the build hash and schema version it already carries), under physics review.
