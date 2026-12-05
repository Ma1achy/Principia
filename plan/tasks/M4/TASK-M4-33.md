# TASK-M4-33 — The baked entries on the GPU, the axis cap and V1's decode time

- **Milestone:** M4
- **Depends on:** TASK-M2-66, TASK-M2-70
- **Reviewers:** code, qa, physics, perf
- **Pitfalls:** none
- **Size:** ~500 lines

## Goal
The baked side of TASK-M2-66's registry on the GPU: the closed-form pairs baked beyond the gallery, at or under the ledger's cap and created lazily on Apply, the virial pair's baked entry (TASK-M2-70) among them, and V1's decode time measured (§ 13).

## References
- `docs/design/principia_chart_composition.md` § "3. The primitive registry"
- `docs/design/principia_chart_composition.md` § "3.3 Every primitive's class"
- `docs/design/principia_chart_composition.md` § "6.1 Refusals: genuine contradictions only"
- `docs/design/principia_chart_composition.md` § "6.2 Labels: reduced capability, never a refusal"
- `docs/design/principia_chart_composition.md` § "7. Lowering: three ways a pair runs"
- `docs/design/principia_chart_composition.md` § "11. The axis cap"
- `docs/design/principia_chart_composition.md` § "12. Tests that can fail"
- `docs/contracts/principia_chart_decoder_contract.md` § "Part 5 — Well-posedness and the validation contract"

## Deliverables
- The baked entries in `crates/engine/src/variants.rs`, the virial pair's included; the ledger constant for the cap.
- V1's decode time: a warped axis's decode against the linear arm on the GPU, recorded, past +2% the warp becomes baked (§ 13 V1).

## Acceptance tests
- `cargo test -p engine baked_cap` — the count of baked pairs in the variant table at or under the ledger constant; control: one entry over fails; a chart switch to a baked pair creates its pipeline once, inside the re-integration; and V1's decode time: a warped axis's decode against the linear arm on the GPU, recorded, past +2% the warp becomes baked (§ 13 V1).

## Notes
- **Build order:** the GPU adapter onto stage 3's registry, which is TASK-M2-66's in M2: the baked entries, the cap and V1's decode time. It depends on TASK-M2-66 and TASK-M2-70, and starts after M2's gate.
- The cap's value is a ledger constant: its criterion's 2 s start-up limit is the Mac's, and issue #427 sets the Vulkan and Windows budget from its own measurements. Nothing here changes a kernel bit.
- The registry, refusals, labels and digest on the CPU are TASK-M2-66's, the digest written by TASK-M2-61's baseline; V1's decode time joins the baked-pairs check here (from TASK-M8-100).
- The GPU decode entries stay as test entries, and the cap on baked pairs is retired once measured; the lines above that have a cap on baked pairs are read with that.
- The GPU decode entries are test and parity entries, not a production compute route; the lowering row is the fragment's; the GPU reference compares the fragment's generated code. The Goal's "baked side of TASK-M2-66's registry on the GPU" is read with that.
