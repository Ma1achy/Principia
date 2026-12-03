# TASK-M8-57 — Deep zoom in repeats and far from the root, and seams between images with a shared edge (R-537 EX8) ⚑

- **Milestone:** M8
- **Depends on:** TASK-M8-56, TASK-M6-08
- **Reviewers:** code, qa, physics, gui
- **Pitfalls:** none
- **Size:** ~400 lines, the tests included

## Goal
Deep zoom works in the extension and in repeats (R-537 EX8): in a repeat the zoom is on the canonical quad, its f64 centre, half-width, `x₀` and `J_D` the canonical ones; on an affine extension far from the root the quad's f32 centre is taken relative to the root cell's own origin, held in f64; and two adjacent images meet with no background pixel between them at any zoom.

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
- R-570: the far field of a latent or flat chart flat by the decoder's saturation alone, every pixel a system, and the test `far_field_saturates` (`crates/kernel`).
- Proposal: the saturation tolerance, with the measured adjacent-pixel differences at `|z| = 10⁴` and near the origin; the human confirms it at the M8 gate.
- Proposal: the depth tolerance far from the root, with the measured placement depth at the root and at `u ~ 10³` and the fixture's `|x₀|`; the human confirms it at the M8 gate.

## Acceptance tests
- `cargo test -p kernel deep_zoom_extension` — REQ-TOOL-182's verify (R-537 T9, T10).
- `cargo test -p render image_seams` — REQ-RENDER-100's verify.
- `cargo test -p kernel far_field_saturates` — REQ-CHART-087's verify, at the default links with `E* = None`: where every coordinate the view varies is saturated (views at `10⁴·d`, `d`'s component on each varied coordinate at least 0.1, asserted for the seed) adjacent pixels agree within REQ-CHART-088's tolerance; at `10⁴·ê_k` adjacent pixels along `ê_k` agree; every pixel a valid system, none tagged; controls: near the origin adjacent pixels differ by more than the tolerance, and at `10⁴·ê_k` the plane's other, unsaturated axis stays structured; (3) at `μ_max = 10`, the cap, no pixel tagged (control: a `μ_max` past the cap whose far-field `M₀₁` falls below 10⁻⁵ tags a far pixel); (4) under the edge-reaching simplex link a far pixel with `M₀₁ < 10⁻⁵` is `DEGENERATE(M01_TINY)` and not a system, the tag carried for the readout; (5) with `Some(E*)` at an unreachable energy a far pixel is `ENERGY_INFEASIBLE` or `ENERGY_UNSCALABLE` and not a system, never decoded unnormalised.
- `cargo test -p gui readout_saturated_axis` — REQ-GUI-397's verify: the line "saturated along z_k" over the band, none near the origin (gui review 5661813927 of PR #293, G4; *was:* "— REQ-GUI-397's verify.").

## Notes
- **⚑ Physics review is required**: the precision in repeats and far from the root; it does not merge on the code reviewer's word alone.
- **The anchor** is the root cell's own origin, not a re-set plane anchor, which would re-address the cache.
- **T10** is measured as placement (REQ-TOOL-158's criterion) on an affine fixture whose decode is not saturated at `u ~ 10³`, the latent chart's α axes being saturated there.
- **Closes, for gaps the corpus leaves open:** REQ-TOOL-183 (R-71 calibration).
- *Was:* Closes without REQ-TOOL-183 (physics review 5594430380 of PR #263, P4; applied per R-369).
- **R-570 (21 Oct 2026):** far out the field goes flat, and that is correct; nothing clamps, rescales, wraps or fades it, and precision is never a navigation limit (REQ-CHART-087; physics reviews it with the rest, ⚑). **Closes, for gaps the corpus leaves open:** REQ-CHART-088 (R-71 calibration, the saturation tolerance). **R-597 (25 Oct 2026, RQ-536 (a)):** "no blank" holds at the default links with `μ_max` in REQ-GEN-038's range, capped at 10; under the edge-reaching simplex link a pixel with `M₀₁ < 10⁻⁵` is genuinely degenerate, tagged `DEGENERATE(M01_TINY)` and drawn as not a system with the reason (arms (3) and (4)). **R-598 (RQ-552 (a)):** with η_E on, a pixel whose energy cannot be reached is not a system, with the reason, never unnormalised (arm (5)). **R-599 (RQ-554 (c)):** the hover readout over a band quad names its saturated axis (REQ-GUI-397, gui joining the reviewers, applied per R-369). *Was:* "**RQ-536 waits:** under the edge-reaching simplex link, or `softmax_tanh` with a large `μ_max`, the far field reaches the `M01_TINY` fence; that arm of REQ-CHART-087 waits, and the default-link arms do not."
- **Fix round 1 of PR #279** (physics review 5624655553, P1 to P3; applied per R-369): flatness is per coordinate (chart_reference §5.4), so far_field_saturates judges it only where every coordinate the view varies is saturated, and REQ-CHART-088 is measured on those views; `E* = None` is pinned, η_E on the latent chart being R-598's arm (5) (*was:* "being RQ-552 (its arm of REQ-CHART-087 waits, `rq: RQ-552`)"); the precision warning in the flat far field, where `AT_F32_FLOOR` fires at home zoom, is RQ-553, recorded in deep_zoom §4 and not settled. *Was:* "`cargo test -p kernel far_field_saturates` — REQ-CHART-087's verify: at `|z| = 10⁴` the states decoded at adjacent pixels agree within REQ-CHART-088's tolerance, every pixel a valid system at the default links; control: near the origin they differ."
- **RQ-553 decided per R-369** (23 Oct 2026, fix round 2 of PR #279, physics review 5624721489, P4): option (a) with the derivative test; the flat far field raises no precision warning, built by TASK-M6-21. This task's ladder stops refinement there as before.
- *12 Nov 2026 (the chart audit's F7):* where `x₀ + J_D·δ` is formed is RQ-797's question (where the one-cell patch is expanded); the f64 quantities above stand.
- *13 Nov 2026 (R-989, RQ-797 Q1 (a)):* the CPU expands the one-cell patch, each sample's `x₀ + J_D·δ` formed in f64 and narrowed once into its record; the GPU reads only records, and no `x₀` or `J_D` is uploaded for the integrator.
