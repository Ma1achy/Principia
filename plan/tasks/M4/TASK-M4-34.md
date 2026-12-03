# TASK-M4-34 — Region D on the GPU: the pair's baked entry, its lowering row and its GPU reference

- **Milestone:** M4
- **Depends on:** TASK-M2-68, TASK-M4-33, TASK-M4-06
- **Reviewers:** code, qa, physics, perf
- **Pitfalls:** none
- **Size:** ~450 lines

## Goal
Region D on the GPU: the third-body pair's baked entry, decoding bit for bit as TASK-M2-68's CPU decode does, its lowering row, and region D's GPU reference, the DECODE-preset golden of the lowering appendix's Anosova physical-frame row, built on TASK-M4-06's variant table; the task doesn't close until that reference reads region D through `in_region_d` on the unmasked full disc.

## References
- `docs/design/principia_chart_composition.md` § "8.2 The closed form"
- `docs/design/principia_chart_composition.md` § "8.3 The pairs it carries"
- `docs/design/principia_chart_composition.md` § "8.4 What the chart is: the domain"
- `docs/design/principia_chart_composition.md` § "8.6 The momentum, and the rescale per pixel"
- `docs/design/principia_chart_composition.md` § "12. Tests that can fail"
- `docs/design/principia_chart_composition.md` § "6.6 The symmetry rule"
- `docs/design/principia_chart_composition.md` § "10.4 The symmetry filter"
- `docs/design/principia_dd_validation_orbits.md` § "1.6 Agekyan–Anosova region D — the near-rest starts"
- `docs/contracts/principia_lowering_contract.md` § "Appendix — worked enumeration of the current chart set"
- `docs/design/principia_colour_composition.md` § "6. Debug views as presets"

## Deliverables
- `crates/kernel/src/stage/decode.rs`: its `DecodeVariant` and entry.
- The lowering appendix's Anosova physical-frame row lowered as this pair, through `region_d_variant`: canonicalise entry with the signed canonicalisation, no region-D mask uniform, no fold to `(ξ, −η)`, and a per-chart checklist row in the PR mapping it to its registry entry and kernel variant.
- Region D's GPU reference: the DECODE-preset golden of the Anosova physical-frame chart in `fixtures/golden/decode_preset/`, rendered with native wgpu offscreen, reading region D through `in_region_d` on the unmasked full disc.

## Acceptance tests
- `cargo test -p engine region_d_variant` — the baked entry decodes every pixel of both presets bit for bit as TASK-M2-68's CPU decode does at f32, the signed half included; controls: the variant decoding through canonicalise (step 3 taken), which lands every η < 0 pixel on its (ξ, −η) partner, fails, and a mantissa bit flipped in its uniform fails.
- Physics + code reviewers: the PR's checklist row for the lowering appendix's Anosova physical-frame row against the chart registry and the kernel variant, no mask uniform; backed by `cargo test -p engine region_d_variant`.
- `cargo xtask golden decode-preset` — the DECODE preset for the Anosova physical-frame chart matches a CPU-decoded reference image, without special-casing, region D read through `in_region_d` on the unmasked full disc; this task doesn't close until it does.

## Notes
- **Build order:** the GPU half of region D, onto TASK-M2-68's pair on the CPU: the baked entry, the lowering row and the GPU reference. It depends on TASK-M2-68, TASK-M4-33 and TASK-M4-06, and starts after M2's gate.
- The remap of TASK-M9-45 shares § 8.3's and § 8.2's lines: one source.
- The target frames (D11, Lehto's lens, Breen's) stay those targets' tested functions (design § 8.5): this pair does not depend on them either way.
- The preset's base point, centre and window are undefined on this pair, which isn't two latent coordinate axes: they are defined at TASK-M2-58, or by a task that defines them as TASK-M9-45 does (design § 20). Only those home values wait: the pair, the mask, the tests and the TASK-M4-06 edge do not.
- The preset is the full disc, signed, with D the filter's output (design §§ 8.4 and 10.4).
- The preset is the full disc rendered literally, unmasked, the window holding the lens, the mirror and the three body swaps declared, region D drawn as a contour, no mask built; at equal masses and rest the symmetry filter (TASK-M8-120) leaves 0.307, D's own. The zoom row reads 1× at the preset's saved view.
- There is no edge from TASK-M4-06 to this task: it would close a cycle through stage 2 (TASK-M2-65). Region D's GPU reference, which reads region D, lives in this task, which can't close until it reads region D through `in_region_d` on the unmasked full disc, and with it the lowering appendix's Anosova physical-frame row, which is this pair. This task depends on TASK-M4-06, whose variant table and golden harness the reference renders through.
- The pair on the CPU, its preset and velocities and the closed round trips are TASK-M2-68's; this task keeps the baked entry, the lowering row and the GPU reference.
- The GPU decode entries are test and parity entries, not a production compute route; the lowering row is the fragment's; the GPU reference compares the fragment's generated code. The Goal's "the third-body pair's baked entry … its lowering row" is read with that.
