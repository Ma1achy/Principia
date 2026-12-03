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
- The recreate path for a record made under a retired `β` link: its stored latent coordinates decoded through that exact link, bitwise, labelled "made under a retired link", never converted on recreation; the retired-link arm of `decoder_identity_per_link`.
- That arm's expected bits read from `fixtures/retired_beta_links/pre_m2_57.json`, every bit of which TASK-M2-57 writes
  through its baseline commit's decoder, before any link changes: the records' latent coordinates and links the
  fixture's, each pixel's recreated starting state equal bit for bit to the fixture's, and the converting reader's
  control run on the fixture's pixels where conversion changes a bit, for each link TASK-M2-57 does not list as not
  exercisable with its REVIEW_QUEUE entry.
- Tests `decoder_identity_per_link` and `entry_hashes_written`.

## Acceptance tests
- `cargo test -p engine decoder_identity_per_link` — a record whose masses entry hash differs from the build's is refused naming the masses' link and no other; a record whose four entry hashes match but whose schema version differs because a payload-ledger entry no decode reads changed (the f16 pack clamp) recreates, re-integrating rather than reusing its stored payload; a record made before `tanh_sat` changed, and one made before `δ_λ` changed, are each refused, naming the links whose hashes those constants reach (every tanh-bearing link for `tanh_sat`, every link for `δ_λ`), never recreated silently; control: an unchanged record recreates and reuses its payload; a reader that refuses every schema change fails the payload-only arm, one that ignores the entry hashes fails the first, and an entry hash that leaves out `tanh_sat` or `δ_λ` fails the constants' arm. Constants' scope, on the build's generated entry hashes: changing `ε_M01` moves the hash of every mass entry and of no α, β or momenta (q) entry; changing `ε_w` moves every entry's hash; changing `tanh_sat` moves every tanh-bearing entry's hash and leaves every sigmoid_* and softsign_* entry's unchanged; each refusal of a constant's change names the link and the constants its hash covers; controls: an entry hash that leaves out `ε_M01` fails the `ε_M01` arm, one that leaves out `ε_w` fails the `ε_w` arm, one that hashes `tanh_sat` into every entry fails the `tanh_sat` arm, and a refusal that names the link alone fails the naming arm. The all-blocks lead: a record made before `ε_w` changed has all four blocks mismatched and is refused leading with the constants all four hashes cover (`δ_λ` and `ε_w`); on a record whose four links are all tanh-bearing (stick_breaking masses, tanh_alpha, tanh_beta, tanh_q), a `tanh_sat` change mismatches all four and the refusal leads with `tanh_sat` among the shared constants; on a record with a non-tanh link, the same `ε_w` change leads with `δ_λ` and `ε_w` and not `tanh_sat`; controls: a refusal with no lead fails, and one whose lead is fixed to `δ_λ` and `ε_w` fails the all-tanh arm. The retired-link recreate arm, read from `fixtures/retired_beta_links/pre_m2_57.json`: a record made before TASK-M2-57, its latent coordinates and links the fixture's, its β link sigmoid_beta (and one each with tanh_beta and softsign_beta), every entry hash matching, recreates bitwise after TASK-M2-57 lands, each pixel's starting state decoded through the named retired link equal bit for bit to the fixture's decoded starting state, the state the writing build decoded, labelled "made under a retired link"; controls: a reader that refuses such a record fails, and one that converts its z_β to the periodic link before decoding fails the bitwise arm, on the fixture's pixels where that conversion changes at least one bit of the decoded state (at least one per retired link, checked by TASK-M2-57 within a bounded search; a link with none within that budget is listed by TASK-M2-57 as not exercisable, with a REVIEW_QUEUE entry for the owner, and this control is not run for it).
- `cargo test -p engine entry_hashes_written` — each of the three M7 destinations (tier 1, the `tEXt` chunk, the profiler header) reads back four entry hashes, each equal to the build registry's entry hash for the record's link id of that block, as decimal strings; a fixture registry with softsign_q's forward altered changes softsign_q's entry hash and the schema version and leaves every other entry's hash unchanged; control: a `SimConfig` whose canonical text holds an entry hash fails (the hashes are the record's, not the view's).

## Notes
- The schema-version refusal stays for a record with no entry hashes. TASK-M7-44 measures tier 1 with the hashes, so it depends on this task.
- **⚑ Physics review is required** (the instruction's "How to work this", 4): this task does not merge on the code reviewer's word alone; its reviewer list includes physics.
- The hashes are kept to the destinations M7 builds. The animation spec (TASK-M8-31), snapshot JSON and a share link (TASK-M8-32) carry the hashes where they are built, and the cross-destination check (TASK-M8-53) checks all six. Each entry's hash also covers the registry constants its decode reaches (`tanh_sat`, `ε_M01`, `δ_λ`, `ε_w`), and `decoder_identity_per_link` has the constants' control.
- This task depends on TASK-M7-32, which builds the `tEXt` chunk that `entry_hashes_written` reads back.
- The refusal names the constants a mismatched link's hash covers as well as the link; `decoder_identity_per_link` checks each constant's scope (`ε_M01` the mass entries only, `ε_w` every entry, `tanh_sat` never a sigmoid_* or softsign_* entry); the decoder's construction, the operators' evaluation and the emitter's rules stay with the build-hash component.
- Latent `β` takes one periodic link, and `tanh_beta` stays only as a conversion source, not selectable (TASK-M2-57). The all-tanh arm keeps `tanh_beta`, read as the `β` link of a record written before TASK-M2-57 merged and checked against the conversion source's entry hash, which the registry keeps with its forward map: the arm still tests the refusal's lead computed from the record's links, `tanh_sat` in it when all four are tanh-bearing. The periodic link in its place would test that only if it is tanh-bearing, which TASK-M2-57 has not defined, so that reading is not taken.
- Records store latent coordinates only (`principia_dd_image_embedding.md` § 6, tier 1; `principia_gui_state_contract.md` §2), so a record naming one of the three `β` conversion sources, every entry hash matching, recreates by decoding its stored latent coordinates through that exact link, bitwise, labelled "made under a retired link", with no conversion on recreation; conversion into the periodic `β` is only on opening it as an editable view.
- The record writer is built in M7, after TASK-M2-57, so no real record can be made before TASK-M2-57; "a record made
  before TASK-M2-57" is read as one whose latent coordinates and links are what a pre-TASK-M2-57 build writes, with that
  build's decode as the expected states. They come from `fixtures/retired_beta_links/pre_m2_57.json`, written on
  TASK-M2-57's baseline commit, so the retained forward maps are checked against a pre-TASK-M2-57 decode, not against
  themselves. This task depends on TASK-M2-57 for it.
- TASK-M2-57's search for pixels where conversion changes a bit is bounded; a link with none within its budget is listed there as not exercisable, with a
  REVIEW_QUEUE entry for the owner, and this task's converting-reader control is not run for it. The fixture's bits all
  come from TASK-M2-57's baseline commit's decoder, a rewrite included.
- A record made past `ℓ_switch` names its route, exact or patch, and for a patch the quad's level and address (TASK-M2-87's record contract), so recreation re-forms the patch and reproduces it bitwise, on every machine.
- A record written before the route landed recreates through today's f32
  decode, kept for it, bit for bit, so the retired-link arm runs through that retained route, as written. This task
  makes the implementation choice: how a record says which route wrote it (a route marker
  beside the entry hashes, or the build hash and schema version it already carries), under physics review.
