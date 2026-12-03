# TASK-M7-18 — The §7.1 map presets and their golden-image suite

- **Milestone:** M7
- **Depends on:** TASK-M7-07, TASK-M7-09, TASK-M7-10, TASK-M7-17
- **Reviewers:** code, qa, physics
- **Pitfalls:** PIT-8, PIT-3
- **Size:** ~500 lines (presets as data; images are fixtures)

## Goal
Every map of colour_composition §7.1 — the `principia_colour_explorer.html` group (VMF OKLAB, VMF Okabe–Ito, the nine LUT spheres, Turbo from Google's published table (Mikhailov 2019, Apache-2.0; R-139), direction cosines, which is in `principia_colour_presets.html`) and the `principia_colour_presets.html` group (Octant, Voronoi 6, Hemispheres, Icosahedral, Soft Voronoi, Fibonacci and dot lattices, checkerboard, latitude/longitude stripes, Truchet, grid overlay ε = 0.04, iso-hue contours, gradient magnitude, 4-octave value noise, checker + VMF, real spherical harmonics ℓ ≤ 3, Turing standing waves, custom N-pole, basin blend, physics overlay κ = 11 BC / 9 Euler-Lagrange) — and every debug view exists as a composition preset implementing its row's definition, with no Stability × Hue. Each ships with a golden-image test against its render in the two reference HTML files, `docs/gui/reference/principia_colour_explorer.html` and `principia_colour_presets.html`, named the oracle in colour_composition §7; invalid samples render REQ-COL-055's hatched pattern; the agreement tolerance is proposed with per-map evidence.

## References
- `docs/design/principia_colour_composition.md` § "7. Preset table & golden-image obligation"
- `docs/design/principia_colour_composition.md` § "7.1 The complete map list"
- `docs/design/principia_dd_colouring.md` § "3.2 The vMF engine"
- `docs/design/principia_dd_colouring.md` § "3.8 Palettes and CVD"
- `docs/contracts/principia_parity_contract.md` § "6. The harness"
- `docs/design/principia_dd_colouring.md` § "3.4 Physics overlay (blob blend) and the house encoding (stability × hue)"

## Deliverables
- `crates/render/presets/maps/` — one preset per §7.1 entry.
- `crates/render/tests/map_formulas.rs` — formula-level tests for the closed forms (Octant index, Voronoi argmax, icosahedron vertices, Fibonacci lattice, dot radius cos(1.4/√N), checkerboard, stripes, Truchet hash, grid ε, gradient magnitude, noise normalisation, the Yℓm forms, the Turing triple, N-pole ring, basin-blend t).
- `fixtures/golden/colour-maps/` — the reference renders, one per §7.1 entry, captured from the two reference HTML files, and the `colour-maps` golden suite.
- `fixtures/gates/colour-golden-tolerance/` and the gate producing the per-map difference table.
- A generated checklist mapping each §7.1 row and each debug view to its preset file.

## Acceptance tests
- Review (code, qa): every §7.1 entry and every debug view maps to a preset in the library, per the generated checklist.
- `cargo xtask golden colour-maps` and `cargo test -p render map_formulas` — each map vs its render in the reference HTML files within tolerance REQ-COL-052 (calibrated); the closed forms pass their formula tests; LUT samples match the published tables; the preset library has no Stability × Hue entry.
- `cargo xtask golden colour-maps` — one golden image per §7.1 map, none for Stability × Hue; invalid samples render the REQ-COL-055 pattern.
- `cargo xtask golden colour-maps` — per preset, render vs the reference HTML render within tolerance REQ-COL-052 (calibrated); the suite fails while any §7.1 entry lacks a preset or a passing test.
- `cargo xtask gate colour-golden-tolerance` — the proposal shows per-map pixel differences between the composition engine and the reference HTML renders over the §7.1 list, and the tolerance with its margin; confirmed by the human at the M7 gate.

## Notes
- Calibration: REQ-COL-052; the same tolerance serves the M8 Playwright fragment golden diffs (parity §6, R-134).
- PIT-8: the invalid pattern must stay distinguishable from any map's data colours (R-132: it collides with no palette entry).
- RQ-101 ruled: R-122 — the two reference HTML files are the oracle (colour_composition §7 conformed in step 7); LUT data from the published matplotlib tables and Moreland's cool-warm table, the Principia stops from the explorer (TASK-M7-07). This settles both gaps.
- R-139 names Turbo's source: Google's published Turbo table (Mikhailov 2019, Apache-2.0), checked in with its source named; the §7.1 group labels name the two oracle files.
