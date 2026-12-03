# TASK-M8-57 — Deep zoom in repeats and far from the root, and seams between images with a shared edge ⚑

- **Milestone:** M8
- **Depends on:** TASK-M8-56, TASK-M6-08
- **Reviewers:** code, qa, physics, gui
- **Pitfalls:** none
- **Size:** ~400 lines, the tests included

## Goal
Deep zoom works in the extension and in repeats: in a repeat the zoom is on the canonical quad, its f64 centre, half-width, `x₀` and `J_D` the canonical ones; on an affine extension far from the root the quad's f32 centre is taken relative to the root cell's own origin, held in f64; and two adjacent images meet with no background pixel between them at any zoom.

## References
- `docs/gui/principia_render_gui_spec.md` § "G2. Explore — the everyday view (`01_main.png`)"
- `docs/design/principia_deep_zoom.md` § "1. Quad-local coordinates — UV precision"
- `docs/design/principia_deep_zoom.md` § "The precision split (the CPU/GPU seam, decode side)"
- `docs/design/principia_coordinate_conventions_note.md` § "The three coordinate spaces (they nest; each is right for its job)"
- `docs/design/principia_chart_reference.md` § "5.4 Past the unit square — each axis's extension type"
- `docs/design/principia_deep_zoom.md` § "4. Sliding depth bound"
- `docs/design/principia_dd_decoder.md` § "3.7 Energy normalisation (optional; keep-or-drop is decision B9)"

## Deliverables
- The canonical quad's deep-zoom uniforms for a repeat, the root-cell anchor for the f32 centre, and the shared-edge rasterisation of image seams, in `crates/kernel/` and `crates/render/`.
- Tests `deep_zoom_extension` and `image_seams`.
- The far field of a latent or flat chart flat by the decoder's saturation alone, every pixel a system, and the test `far_field_saturates` (`crates/kernel`).
- Proposal: the saturation tolerance, with the measured adjacent-pixel differences at `|z| = 10⁴` and near the origin; the human confirms it at the M8 gate.
- Proposal: the depth tolerance far from the root, with the measured placement depth at the root and at `u ~ 10³` and the fixture's `|x₀|`; the human confirms it at the M8 gate.

## Acceptance tests
- `cargo test -p kernel deep_zoom_extension` — in a repeat the zoom is on the canonical quad, its f64 centre, half-width, `x₀` and `J_D` the canonical ones, only the screen placement mirrored or shifted and a reflected axis flipping the sign of δ; on an affine extension far from the root the quad's f32 centre is taken relative to the root cell's own origin held in f64, the IC still `x₀ + J_D·δ` with `x₀` in f64; the sliding depth bound and the screen floor stay view-relative.
- `cargo test -p render image_seams` — seams between images of the chart are rasterised with a shared-edge rule, so two adjacent images meet with no background pixel between them at any zoom.
- `cargo test -p kernel far_field_saturates` — on a latent or flat chart every pixel is a system at any pan or zoom and the far field goes flat by the decoder's saturation alone, at the default links with `E* = None`: where every coordinate the view varies is saturated (views at `10⁴·d`, `d`'s component on each varied coordinate at least 0.1, asserted for the seed) adjacent pixels agree within the saturation tolerance; at `10⁴·ê_k` adjacent pixels along `ê_k` agree; every pixel a valid system, none tagged; controls: near the origin adjacent pixels differ by more than the tolerance, and at `10⁴·ê_k` the plane's other, unsaturated axis stays structured; (3) at `μ_max = 10`, the cap, no pixel tagged (control: a `μ_max` past the cap whose far-field `M₀₁` falls below 10⁻⁵ tags a far pixel); (4) under the edge-reaching simplex link a far pixel with `M₀₁ < 10⁻⁵` is `DEGENERATE(M01_TINY)` and not a system, the tag carried for the readout; (5) with `Some(E*)` at an unreachable energy a far pixel is `ENERGY_INFEASIBLE` or `ENERGY_UNSCALABLE` and not a system, never decoded unnormalised.
- `cargo test -p gui readout_saturated_axis` — over a quad judged flat along a saturated in-plane axis, the hover readout carries the line "saturated along z_k" naming each saturated axis by its Slice centre coordinate, and none near the origin.

## Notes
- **⚑ Physics review is required**: the precision in repeats and far from the root; it does not merge on the code reviewer's word alone.
- **The anchor** is the root cell's own origin, not a re-set plane anchor, which would re-address the cache.
- **T10** is measured as placement on an affine fixture whose decode is not saturated at `u ~ 10³`, the latent chart's α axes being saturated there.
- Far out the field goes flat, and that is correct; nothing clamps, rescales, wraps or fades it, and precision is never a navigation limit (physics reviews it with the rest, ⚑). The depth tolerance far from the root and the saturation tolerance are calibrated by this task's proposals above.
- "No blank" holds at the default links with `μ_max` in its allowed range, capped at 10; under the edge-reaching simplex link a pixel with `M₀₁ < 10⁻⁵` is genuinely degenerate, tagged `DEGENERATE(M01_TINY)` and drawn as not a system with the reason (arms (3) and (4)). With η_E on, a pixel whose energy cannot be reached is not a system, with the reason, never unnormalised (arm (5)). The hover readout over a band quad names its saturated axis; gui joins the reviewers.
- Flatness is per coordinate (chart_reference §5.4), so `far_field_saturates` judges it only where every coordinate the view varies is saturated, and the saturation tolerance is measured on those views; `E* = None` is pinned. The precision warning in the flat far field, where `AT_F32_FLOOR` fires at home zoom, raises no warning (built by TASK-M6-21); this task's ladder stops refinement there as before.
- The CPU expands the one-cell patch, each sample's `x₀ + J_D·δ` formed in f64 and narrowed once into its record; the GPU reads only records, and no `x₀` or `J_D` is uploaded for the integrator.
