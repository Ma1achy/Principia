# TASK-M7-31 — Image embedding: what travels — the contract-named payload and the build-hash refusal

- **Milestone:** M7
- **Depends on:** TASK-M7-14, TASK-M7-17, TASK-M7-27, TASK-M2-40, TASK-M6-48
- **Reviewers:** code, qa, physics
- **Pitfalls:** none
- **Size:** ~480 lines

> **The node SDK** (`docs/design/principia_node_sdk.md`) changes this task: gap 21: the record keeps a custom's id, name and values when its source is dropped.

## Goal
The embedded payload carries the build hash, the slice (chart id + params, z₀ over the 8-D latent, q₁ and q₂ with zoom as their common scale, slice values, lock flag, z_locked, δ), the sim settings (T_horizon, dt_macro, N_max, r_sub, gamma_sub, r_coll, r_close, eps_E, eps_L, tau, the escape window, the integrator occupant as stepper × regularisation, and the compute shaders' fast-math setting), the ensemble (E, N, no jitter field), the full colour spec including brightness field, polarity and ramp window, and the tier settings used — every field named as the contracts name it. Recreating across a decoder change is refused, the detecting build-hash component defined in dd_image_embedding §6. Colour modes travel as enum IDs plus parameters, WGSL source only for genuinely ejected nodes, and any recreate fallback to a different colouring is visible.

## References
- `docs/design/principia_dd_image_embedding.md` § "6. What travels"
- `docs/contracts/principia_gui_state_contract.md` § "2. The editable state is the entire coupling surface"

## Deliverables
- `crates/render/src/embed/payload.rs` — the payload from `SimConfig`, the slice and `RenderState`, and recreate-side validation.
- `docs/design/principia_dd_image_embedding.md` §6 — the build-hash component that detects a decoder change, with the "Removed lines" note.
- Tests.

## Acceptance tests
- `cargo test -p render embed_payload_fields` — embed → extract round-trips every listed field; field names match gui_state_contract §2 and integrator_contract Part 3; the record has no jitter_frac and no 10-component z0.
- `cargo test -p render embed_build_hash_refusal` — a payload with a mismatched build hash yields a refusal.
- Review (physics): dd_image_embedding §6 names the component and what changes it; a decode or chart-version change alters it and an unrelated build change does not.
- `cargo test -p render embed_fast_math` — embed → extract round-trips the compute fast-math setting, off and on; recreating from a record with it on restores it on, and from one with it off restores it off.
- `cargo test -p render embed_colour_spec` — the default preset payload contains no source; an ejected node's payload contains its source; an unknown enum id triggers a visible fallback notice.
- `cargo test -p engine decoder_identity_refusal` — a record naming a link the reading build's registry lacks reads "state present, cannot recreate", naming the link and its block; a record with no per-link entry hashes and another schema version is refused naming both; nothing is rendered; control: a reader that falls back to the default link fails.

## Notes
- Accepted interpretation (revised checkpoint A): `rEsc`, `eta` and `nSync` are dropped from the embedded record.
- The colour "enum ID" is the registry / preset id of each node (TASK-M7-13, -17).
- The compute fast-math setting travels with the sim fields (dd_image_embedding §6); this task builds it (~30 lines).
- The payload list includes the links, the tilt fields, the energy-axis mappings and a saved chart by value; the round-trip test covers them likewise.
- The refusal reads the build's registry plus the record's links; a schema-version mismatch is refused for a record with no entry hashes; the per-link arm is TASK-M7-45.
