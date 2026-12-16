# TASK-M5-03 — Quad addresses in the slice plane's frame (the per-slice quadtree)

- **Milestone:** M5
- **Depends on:** TASK-M4-08
- **Reviewers:** code, qa, physics
- **Pitfalls:** none
- **Size:** ~420 lines

## Goal
The engine has a per-slice quadtree whose addresses `QuadID (level, i, j)` are taken in the slice plane's own
frame, relative to the plane anchor (z₀ at the last re-integrating event), against the post-flip Y-up frame. The
CPU computes each quad's f64 centre and half-width from the address; the level-0 cell size of the slice plane's frame is
defined in deep_zoom §1. An in-plane pan or zoom changes which addresses are requested and leaves every
resident address unchanged. No manifold-level hierarchy exists.

## References
- `docs/design/principia_coordinate_conventions_note.md` § "Code paths that must honour the single convention (each is a separate path)"
- `docs/design/principia_coordinate_conventions_note.md` § "The three coordinate spaces (they nest; each is right for its job)"
- `docs/design/principia_deep_zoom.md` § "The precision split (the CPU/GPU seam, decode side)"
- `docs/design/principia_deep_zoom.md` § "1. Quad-local coordinates — UV precision"
- `docs/read_first/principia_00_philosophy.md` § "8.1 An 8D BVH over the manifold, instead of a per-slice quadtree"
- `docs/read_first/principia_00_philosophy.md` § "8. Considered and rejected — with the numbers, so they are not reinvented"

## Deliverables
- `docs/design/principia_deep_zoom.md` §1: the level-0 cell size in the slice plane's frame and how centre and
  half-width follow from it.
- `fixtures/quad/asymmetric_ic.ron`: an asymmetric IC fixture (bodies placed so a mirror is visible).
- Tests `crates/engine/tests/quad_address.rs`: CPU/GPU address agreement (the GPU side through the kernel's quad-local
  coordinate), orientation.

## Acceptance tests
- `cargo test -p engine quad_address` — CPU- and GPU-computed addresses agree for every quad; linearised decode within a quad is not mirrored relative to the full decode.
- Review checklist (physics) — deep_zoom §1 states the level-0 cell size in the slice plane's frame and how the per-quad centre and half-width follow from it; the address unit test uses it; physics reviewer approved; the doc change is in this PR and the physics reviewer approves it before merge.
- `cargo test -p engine quad_address_level0_scale` — the test that follows from the written definition: deep_zoom §1 states the level-0 cell size in the slice plane's frame and how the per-quad centre and half-width follow from it; the address unit test uses it; physics reviewer approved.
- Review checklist (code) — Acceleration structure is the per-slice quadtree; no manifold-level hierarchy exists.
- `cargo test -p engine quad_local_orientation` — an asymmetric IC fixture decodes to the same IC at a given UV on CPU and GPU; exported image orientation matches the reference.

## Notes
- The linearised-decode assertion (linearised decode within a quad is not mirrored relative to the full decode)
  needs `x₀ + J_D·δ`; the linearised decoder's x₀/J_D computation lands with the quad request and the switchover in M6. This task asserts it with a fixture
  `x₀`/`J_D` computed on the CPU by finite differences of the full decoder (see Gaps in the milestone report).
- The linearised decode is closed by the quad request task (which depends on this task); this task's linearised-decode assertion keeps its fixture `x₀`/`J_D`.
- The CPU expands the one-cell patch, each sample's `x₀ + J_D·δ` formed in f64 and narrowed once into its record; the GPU reads only records, and no `x₀` or `J_D` is uploaded for the integrator.

## Checked against the quadtree
- `quad_address_level0_scale`: covered by `plane_and_uv_round_trip`, `children_tile_their_parent_and_name_it`, `signed_levels_are_coarser_cells_of_the_same_frame` and `changing_n_keeps_the_rectangle` in `engine::quadtree`'s tests (`quadtree/tests.rs`). The root is the anchor's `[0, 1]²` and level `L` has side `2^-L` (negative levels are coarser).
- `quad_address`: partly. The GPU marches the CPU's decode, so there is no GPU-computed address to compare; the GPU quad's `ICDescriptor`s equal the CPU's (`flat_grid_gpu.rs` `quad_source::a_gpu_quad_agrees_with_the_cpus_structurally`, and on the host `quadtree::gpu`'s `the_survey_quad_on_the_host_is_the_cpus_bit_for_bit`). The linearised decode is not built (`DecodeMode::Linearised` is refused).
- `quad_local_orientation`: partly. Y-up texel order is `texels_are_simulated_at_their_centres`; the CPU/GPU mirror is guarded by the two GPU tests above, whose controls read back mirrored. The asymmetric-IC fixture and the export-orientation check are not built.
