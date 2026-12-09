# TASK-M5-06 — Sim key, render key, cache identity and the payload compatibility signature

- **Milestone:** M5
- **Depends on:** TASK-M5-03, TASK-M2-21
- **Reviewers:** code
- **Pitfalls:** PIT-9
- **Size:** ~400 lines

## Goal
The two keys and the cache key exist as typed values. The sim key holds chart id + params, the slice plane
(z₀'s out-of-plane part, span{q₁, q₂}, in-plane orientation), warps, link ids, occupant, T / dt / thresholds, the tier's
sim-key components (N, FTLE, word) and the schema; the render key holds the stain graph, node params, overlays and
palette/compaction; the playhead, in-plane pan and zoom, the lock and E are in neither. Cache identity is
`(chart id + params, slice plane) + QuadID`; the compatibility signature carries chart/decode version, link ids,
occupant + config (incl. `owns_time_mapping`), T, tier flags, thresholds, `copy_index` for a copy (the nominal's excluding
E) and the ledger content hash; lookup requires identity and signature match. v1 has no IC-keyed lookup.

## References
- `docs/design/principia_systems_architecture.md` § "The two keys as ladder geometry"
- `docs/contracts/principia_canonical_spec.md` § "8. Locked vocabulary"
- `docs/contracts/principia_caching_contract.md` § "Part 1 — Two-level keying: identity vs validity"
- `docs/contracts/principia_integrator_contract.md` § "What this preserves, and what it costs"
- `docs/design/principia_dd_generation_root.md` § "2. Consolidated contract"
- `docs/design/principia_dd_generation_root.md` § "4. Seams (obligations → integration tests)"
- `docs/design/principia_dd_generation_root.md` § "5. Tests (properties any generator must satisfy)"
- `docs/design/principia_dd_generation_root.md` § "6. Deferred / flagged"
- `docs/design/principia_dd_simstate_payload.md` § "`sample_descriptor` (low 16 bits of `packed_a`) — 10 used, rest reserved"
- `docs/contracts/principia_caching_contract.md` § "Part 3 — Cross-chart sharing: permitted, deferred"

## Deliverables
- `crates/engine/src/keys.rs`: `SimKey`, `RenderKey`, `CacheIdentity`, `CompatSignature`, built by destructuring
  `SimConfig` and `RenderState` with no `..` and hashing each group's canonical text, the march's loop values through
  `SimUniforms::of` (the schema hash from the ledger generator).
- Tests in `crates/engine/src/keys/tests.rs`: one test per key component flipping exactly the stated key, each with a
  control that drops the component; signature misses per component; E leaves the nominal signature unchanged; a
  schema bit flip changes hash and signature.
- Not built until their inputs exist on `SimConfig`: the compute fast-math setting (a change binds pipelines compiled
  with the other setting and re-boots the march), the build constants' digest (`r_pole`, `δ_dep`, `Δ_sync`: changing a
  register value changes the key), the quality tier's components, and `resolve()` (the compute key and uniforms, the
  fragment key and uniforms, the dispatch plan).

## Acceptance tests
- `cargo test -p engine keys_flip_exactly` — changing each listed component flips exactly the stated key; advancing the playhead, panning or zooming in-plane, toggling the lock or changing E flips neither.
- `cargo test -p engine cache_identity` — same (z,tx,ty) under two charts or two slice planes (tilt, rotation, out-of-plane slice) → two distinct entries; an in-plane pan or zoom on the same plane keeps the identity.
- `cargo test -p engine compat_signature` — changing any listed component misses the cache; changing E leaves the nominal's signature unchanged.
- `cargo test -p engine signature_occupant` — change only the occupant (or the regularisation) -> compatibility hash changes -> payload re-integrated.
- `cargo test -p engine stale_schema` — flip one bit offset → hash and signature change; the cache test serves zero stale-schema payloads.
- Review checklist (code) — no IC-keyed lookup in v1.
- `cargo test -p engine sim_key_link_params` — two views differing only in a link parameter (e.g. `μ_max`) never share a cache entry.

## Notes
- Each per-component test must be shown to fail when that component is dropped from the hash (pitfalls §9).
- "The cache test serves zero stale-schema payloads" is asserted again end to end once the cache exists
  (TASK-M5-08 reuses this test's fixture).
- The M0 check verifies only the schema version; the compatibility signature carrying it is closed here.
- The sim key and the compatibility signature hold each block's link id and parameter values.
