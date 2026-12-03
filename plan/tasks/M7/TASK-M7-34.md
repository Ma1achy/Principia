# TASK-M7-34 — Image embedding: the hybrid variant re-measured on real rendered figures, and §5's ~8 % reconciled

- **Milestone:** M7
- **Depends on:** TASK-M7-30, TASK-M7-32, TASK-M7-18, TASK-M7-21
- **Reviewers:** code, qa
- **Pitfalls:** PIT-3
- **Size:** ~250 lines (a measurement harness and a doc reconciliation)

## Goal
Before the M7 gate, re-measure the hybrid embedding at `k = 25` on real rendered figures, not random canvases, and reconcile `principia_dd_image_embedding.md` §5's "nearest rotation is recoverable but leaves ~8% bit error" with the 37.6 % raw low-bit error TASK-M7-30 measured on random canvases where the rotated-back pixel centres fall on the original's pixel corners. A real rendered figure is one the renderer produces from a computed field through the M7 display chain, coloured by a §7.1 preset and written by the PNG export with the hybrid embedding. The measurements join the evidence for the hybrid variant's `k` calibration, which the human confirms at the M7 gate.

## References
- `docs/design/principia_dd_image_embedding.md` § "5. Two variants, one choice"
- `docs/design/principia_dd_image_embedding.md` § "7. Measured capacity and behaviour"

## Deliverables
- `crates/render/tests/embed_hybrid_real_figures.rs` — the measurement harness: at least three real rendered figures of different §7.1 presets, among them a smooth one and one with a fine fractal boundary, at 512² and 1024², each embedded by the hybrid variant at `k = 25` (and at `k = 9`, for comparison) through the PNG export; for each, the raw low-bit error after nearest rotation and nearest rotation back at each whole degree 0–89 and at 7.3° and 34.7°, and the intact records recovered at each of §7's angles (7°, 34°, 45°, 7.3°, 34.7°).
- `docs/design/principia_dd_image_embedding.md` §5 (and §7 where it gives the figure) — the raw error on real figures and the conditions under which ~8 % and ~37.6 % hold, with a "Removed lines" note for any reworded line. No decision changes: the default stays tiled and `k` stays the proposed calibration.
- The measurements, added to the `k` calibration proposal for the M7 gate.

## Acceptance tests
- `cargo test -p render embed_hybrid_real_figures` — measures and records the per-angle recovery of the hybrid variant at `k = 25` on the real figures and reports it, with the raw low-bit error table. It asserts that the measurement ran over every listed figure, size and angle and that the report was written; it does not fail on a recovery shortfall. A shortfall goes to the M7 gate for the human, because `k = 25` is the human's calibration, and the reconciliation of 37.6 % with ~8 % goes in the same report.
- Review (code, qa): §5 states the raw error measured on real figures and the conditions under which ~8 % and ~37.6 % hold, reconciled with TASK-M7-30's random-canvas figures (8.13 % at 34°, 8.53 % at 45°, 4.30 % at 12°; 37.6 % at 7°, 20°, 60°, 83°; 43.3 % and 43.1 % at 7.3° and 34.7°); the measurements are cited in the `k` calibration proposal.

## Notes
- The dependencies are what produces a real rendered figure: the hybrid (TASK-M7-30), embedding in PNG export (TASK-M7-32), the §7.1 presets (TASK-M7-18) and the display chain (TASK-M7-21).
- The task does not change `k`.
- The capacity table is re-measured at the new payload by TASK-M7-44; measure against that table.
