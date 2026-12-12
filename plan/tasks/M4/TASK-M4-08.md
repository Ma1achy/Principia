# TASK-M4-08 — The sim key, the render key and resolve()

- **Milestone:** M4
- **Depends on:** TASK-M4-06, TASK-M2-21, TASK-M3-21
- **Reviewers:** code, perf
- **Pitfalls:** none
- **Size:** ~480 lines

## Goal
The recompute rule made mechanical. The sim key holds chart id + params, the slice plane (z₀'s out-of-plane part, span{q₁, q₂}, the in-plane orientation), warps, link ids, integrator config including the bound occupant, `N_max`, `Δ_sync`, `η` and `dt_step`, the compute shaders' math mode (the shipped mode by default), T, event thresholds, the tier's sim-key components (N, FTLE, word — not depth, not E) and the ledger content hash; a change re-boots the march from t = 0. Everything on the render key only recolours: no compute dispatch, sim buffers byte-identical. `resolve(ViewState, SimKey, RenderConfig)` runs engine-side in Rust and returns the compute key and uniforms, the fragment key and uniforms, and the dispatch plan.

## References
- `docs/contracts/principia_integrator_contract.md` § "The table gains two rows"
- `docs/contracts/principia_integrator_contract.md` § "Part 3 — Parameter ownership (who owns what)"
- `docs/contracts/principia_caching_contract.md` § "Part 2 — What invalidates what (the dependency graph)"
- `docs/design/principia_dd_integrator.md` § "2. Consolidated contract"
- `docs/contracts/principia_render_contract.md` § "Part 3 — Cache tiers and the recompute rule"
- `docs/contracts/principia_integrator_contract.md` § "Part 4 — Determinism, and the substep as the subtle seam"
- `docs/contracts/principia_canonical_spec.md` § "5. Temporal & rendering model *(authoritative: `temporal_architecture_note`, `render_contract`, `scheduler_contract`, `checkerboard_contract`)*"
- `docs/contracts/principia_canonical_spec.md` § "8. Locked vocabulary"
- `docs/contracts/principia_canonical_spec.md` § "9. The load-bearing invariants (the walls — the primary comparison checklist)"
- `docs/design/principia_systems_architecture.md` § "0. The ladder — the organising abstraction"
- `docs/design/principia_systems_architecture.md` § "The two keys as ladder geometry"
- `docs/design/principia_systems_architecture.md` § "5. The seam catalogue"
- `docs/design/principia_core_design.md` § "4. Integrate and colour are separate passes — and now separate *mechanisms*"
- `docs/design/principia_temporal_architecture_note.md` § "Render swapping is unaffected — the struct is the boundary"
- `docs/design/principia_colour_composition.md` § "0. Scope & membrane position"
- `docs/design/principia_dd_colouring.md` § "1. What it is"
- `docs/design/principia_dd_colouring.md` § "4. Seams (obligations → integration tests)"
- `docs/design/principia_dd_colouring.md` § "5. Unit tests"
- `docs/contracts/principia_lowering_contract.md` § "Part 1 — What lowering is"
- `docs/contracts/principia_lowering_contract.md` § "Part 5 — The resolution function (the "switch", concretely)"

## Deliverables
- `crates/engine`: `SimKey` (hashable, every component above) and the render key.
- `crates/engine`: the compute math mode on the sim key; a change binds the compute pipelines compiled with the new mode (TASK-M0-44's entry point) and re-boots the march. The device identity in the cache key is TASK-M4-49's, its one owner; this task leaves room for it.
- `crates/engine/src/resolve.rs`: `resolve` with the five outputs of lowering Part 5 (flat-grid dispatch plan).
- `crates/engine`: sim-key change → re-boot to t = 0; render-key change → fragment rebind only.

## Acceptance tests
- `cargo test -p engine sim_key_components` — changing each sim-key component — the fixture including each SimUniforms field — changes the key and re-boots the state to t = 0; changing E, `MAX_REL_DEPTH`, an in-plane pan or zoom, the lock or any render-key component does not change the sim key.
- `cargo test -p engine link_swap_sim_key` — swap one link: the sim key and the payload signature change, the kernel variant is recompiled and the march restarts at t = 0.
- `cargo test -p engine occupant_on_sim_key` — switching occupant changes the sim key, invalidates the payload and re-integrates; the parity harness asserts both sides bind the same occupant.
- `cargo test -p engine n_max_sim_key` — changing `N_max` changes the sim key; the parity harness passes `N_max` identically to both instantiations.
- `cargo test -p engine render_swap_no_dispatch` — swapping the colour occupant mid-march issues no compute dispatch and leaves the sim buffers byte-identical.
- `cargo test -p engine render_key_property` (proptest; dd_colouring test 12 / seam "render key") — with the playhead held, cycle every render mode, stain-graph node, uniform and palette: zero compute dispatches and an unchanged sim-buffer hash.
- `cargo test -p engine math_mode_sim_key` — changing the compute math mode changes the sim key and the payload signature, binds the compute pipelines compiled with the other mode and re-boots the state to t = 0; the default key has the shipped mode; no render-key edit changes it.
- `cargo test -p engine sim_key_build_constants` — the full sim key carries the payload-shaping build constants `r_pole` and `δ_dep` as a digest of their constants-register values: changing each one's register value changes the key, and an unchanged register leaves it unchanged; negative control: a key built without the digest fails when `r_pole` changes (caching contract Part 2, `r_pole`'s sentence: changing it invalidates all sim buffers and payloads computed under an earlier value are never served; integrator contract Part 3, "2. Wrapper config", whose parameters are on the sim key; `Δ_sync`, `η` and `dt_step` are runtime settings, keyed as such by `sim_key_components`; `δ_dep` added on the same ground, as it decides the departed bit, `closure_min` and `closure_step`).
- `cargo test -p engine resolve_outputs` — `resolve` on a fixture config returns all five outputs; it is Rust, not TS.

## Notes
- The frame loop (TASK-M4-10) consumes the re-boot; this task tests it with the playhead held, driving the march directly.
- The compute math mode is a sim-key component (render contract Part 3; caching contract Parts 1 and 2); this task builds it with the sim key (~30 lines).
- A link swap's sim-key change includes a parameter change (TASK-M5-06).
