# TASK-M7-48 — Chart position's colour slot: the bases (Gradient, Site blend, Palette), the layers, the brightness occupants and the calibrations

- **Milestone:** M7
- **Depends on:** TASK-M7-47, TASK-M7-06
- **Reviewers:** code
- **Pitfalls:** none
- **Size:** ~1,250 lines, the tests included

## Goal
Chart position's colour slot, colour composition §1.5: one base and an ordered list of layers per quotient, the 2D and 3D gradients one-to-one and in gamut, the sphere's Site blend one code path with Shape n̂'s, Shape n̂ bitwise unchanged; the brightness occupants Displacement and Left its starting tile; the calibration values proposed with their evidence; and the Torus gradient on the plane and the cylinder, periodic in chart units, one-to-one within a period and seamless across periods. **SM2 is a hard constraint:** no change to `SimState`, the payload, the `ICDescriptor` or any layout. The field is derived at read in the fragment stage from data it already has (`r, p` at the playhead, the masses, the `state` lane, the WGSL encode). If anything turns out to need a stored field, stop and queue it in `REVIEW_QUEUE.md`; do not add one.

## References
- `docs/design/principia_state_map.md` § "SM6. Colour maps: one-to-one on the quotient, so they own lightness"
- `docs/design/principia_state_map.md` § "SM11. Colouring Chart position: a base, then layers"
- `docs/design/principia_state_map.md` § "SM12. Tests (each with the arm that fires)"
- `docs/design/principia_state_map.md` § "SM13. Queue, don't rule"
- `docs/design/principia_colour_composition.md` § "1.5 A point on a chart: Chart position's colour slot"
- `docs/design/principia_colour_composition.md` § "2. Site-set kinds"
- `docs/design/principia_colour_composition.md` § "4.1 Backbone & `Option` occupants"

## Deliverables
- The bases, tilings, swatches, layers and brightness occupants (`crates/render/`), transcribed from SM11's *Transcribed from the prototype* paragraph.
- The calibration register entries.
- Tests `chart_position_slot`, `chart_position_injective`, `chart_position_site_blend_shared`, `shape_n_unchanged`, `palette_neighbours_differ`, `whole_periods`, `chart_position_brightness`.
- The Torus gradient, transcribed from SM6's *Transcribed from the prototype* paragraph; test `chart_position_torus`; the Torus's register entries in the calibration register.

## Acceptance tests
- `cargo test -p render chart_position_slot` — per quotient, the offered bases and layers equal SM11's tables (flat tile edges and rings not on the sphere); layers compose in order (grid over checkerboard differs from checkerboard over grid wherever both are in band); a layer at 0 % opacity changes nothing; controls: layers applied as an unordered set, and a flat layer offered on the sphere, each fail.
- `cargo test -p render chart_position_injective` — colours binned at 2e-3 in OKLab over a 300² grid of each quotient: no bin holds points more than a bin's width apart (the plane's worst 0.028 in s, inside the bin's diagonal 0.030); 0 out-of-gamut samples per map on a 200² grid; controls that must fail: the vMF blend at fixed L (antipodes, 2.000), a closed hue circle on a line (1.993), an angle or unwrap on a flat chart, and per-pixel clipping.
- `cargo test -p render chart_position_site_blend_shared` — Chart position ⟨shape sphere⟩ with Site blend (axes6 · Full · vMF κ 3 · OKLab) against Shape n̂'s Site blend at the same settings, worst difference exactly 0 over 300 seeded shapes; control: a second implementation of the sphere's site blend fails.
- `cargo test -p render shape_n_unchanged` — every Shape n̂ colour node at its settings (Site blend over axes6, fib, ico12 and corner8 with each kernel, and every node main has) gives the values of the build before the state map over 400 seeded shapes × 6 settings: bitwise at the OKLab settings (0 differ), and at the encoded-RGB ones, which go through the platform's `powf`, within the bound its error gives, and every saved stain renders bitwise the same; controls: a flat node's code reaching the sphere path, a shape one unit in the last place off, swatches past the bound, and removing Shape n̂'s registration, each change the render and fail.
- `cargo test -p render palette_neighbours_differ` — across 2.5 to 8.6 thousand sampled tile boundaries per tiling, 0 pairs share a colour for square, hexagons, triangles, brick and both stripes; controls: an index not stepping by ±1 to a neighbour, and a hexagon or brick coloured by a 2-colouring, each fail.
- `cargo test -p render whole_periods` — on the cylinder, θ and θ + 2π give the same tile colour, 0 of 7200 differ over 6 patterns × 6 counts; control: a count that is not a multiple of 3 (index colours) or 2 (checkerboard), which draws a seam, fails.
- `cargo test -p render chart_position_brightness` — on constructed pairs per quotient, Displacement matches the formula with the quotient's diameter (sphere 2, cylinder 2√2, simplex √2, plane 2√2) and Left its starting tile gives 0.30 and 0.78; two sources of different quotients raise an error; under a Torus base at each Repeats a system moved by one period along X, and on a flat chart along Y, reads 0.78 and one moved within its period cell reads 0.30, and on the cylinder a move once round θ reads 0.30; controls: the Palette's tile compared in place of the period cell under a Torus base, a colour read as a distance, and a mixed quotient silently cast, each fail.
- Review checklist — each calibration value is a register entry, proposed with the prototype's value and its gamut check (0 out-of-gamut samples) or, for a tolerance, the app's measured worst error, confirmed at the M7 gate; no test picks its own tolerance.
- `cargo test -p render chart_position_torus` — Torus seam: the colour at (u, v) equals the colour at (u + P, v) and (u, v + P_y) to 1e-12, P and P_y one period in chart units from the Repeats count (n across, max(1, round(n·H/W)) down; on the cylinder θ once round and s n times over the square), over a sweep reaching well past the square (ten squares past each edge), on a flat chart of each aspect and the cylinder, at every Repeats (1, 2, 3, 4, 6, 8); Torus one-to-one: within one period the minimum OKLab separation between distinct points of a 200² grid is > 0, and the signed radial chroma (a, b)·(cos θ, sin θ) is > 0 at every grid point, read from the map's output (the tube clear of the L axis); Torus gamut: 0 samples out of sRGB on a 240² (θ, φ) sweep, and no sample changed by a clamp in the shader path; controls: a period computed in squashed or compacted units, an off-by-one in the period count (n + 1 periods, or round(n·H/W) + 1 rows), R ≤ r (R = r), L and chroma swapped (r_L and r exchanged, the tube self-intersecting), constants raised past the gamut (R, r × 1.10) and a per-pixel clamp added over them, each fail (`docs/incoming/2026-10-21_state_map_tiling/checks/r543_tiling_check.py` shows each arm firing on the prototype's transcription).

## Notes
- **The Torus gradient:** its verify is the follow-up's §5's three Torus rows; `docs/incoming/2026-10-21_state_map_tiling/checks/r543_tiling_check.py` is the transcription they were run on and shows each arm firing, a reference for the Rust test, not a substitute. Its constants and default Repeats join the calibration register. The code's period counts fill what the text leaves open; under a Torus base Left its starting tile compares the Torus's own period cell `(⌊X⌋, ⌊Y⌋)`.
- **Settled readings:** Shape n̂ stays `vector`; the code's signed n̂ (the whole sphere), the site-blend test as written; the code's triangle lightness and Fibonacci swatches.
