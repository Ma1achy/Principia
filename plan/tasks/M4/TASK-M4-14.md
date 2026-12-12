# TASK-M4-14 — Seam cross-check views on GPU payloads, and the live steps-per-interval heatmap

- **Milestone:** M4
- **Depends on:** TASK-M4-10, TASK-M3-22
- **Reviewers:** code, qa, physics
- **Pitfalls:** PIT-9, PIT-3
- **Size:** ~480 lines

## Goal
debug_tooling_plan §G's integration tests with a display, now on payloads the GPU wrote: winding consistency (derived `orbit_count`/`retrograde` vs the running θ̃, terminal latch respected), the Welford diffusion slope vs a reference computed the same way (and fit-vs-fit in the CPU parity suite via `computeIC`), word bookkeeping (`fgw_reduced_length` vs the derived reduced-crossing count vs `fgw_truncated`), and drift shape (final vs max). The agreement tolerances of the invariant-chart gradient and the Welford slope are calibrated. A live view renders an animated heatmap of the current interval's step count (`landing.steps`) read off the marching state.

## References
- `docs/contracts/principia_render_contract.md` § "Cross-check views (the seams)"
- `docs/design/principia_debug_tooling_plan.md` § "G. Cross-check views (certify a *seam*, not a field — integration tests with a display)"
- `docs/design/principia_debug_tooling_plan.md` § "B. Payload field views — `sample_descriptor` (bit-packed u32)"

## Deliverables
- `crates/render`: the four cross-check views as fragment presets over the generated accessors; the live steps-per-interval heatmap view.
- `crates/validation/tests/cross_checks.rs`: each cross-check on synthetic payloads and on GPU-written golden-IC payloads; the Welford fit-vs-fit via `computeIC`.
- `xtask` gate `cross-check-tolerances`: the measured f32 disagreement of the invariant-chart gradient and the Welford slope views on a healthy survey and on a deliberately broken case each tolerance must flag.
- Golden fixtures `fixtures/golden/drift-shape/`, `fixtures/golden/substep-heatmap/`.

## Acceptance tests
- `cargo test -p render winding_consistency` — synthetic θ̃ values straddling multiples of 2π give the expected `orbit_count`/`retrograde`.
- `cargo test -p render welford_crosscheck` — the fragment slope equals the CPU-recomputed slope from the same accumulators bit for bit (or to f32 rounding), and `cargo test -p validation welford_fit_vs_fit` runs the full fit-vs-fit through `computeIC`.
- `cargo test -p render word_bookkeeping` — synthetic words with known crossings: lengths agree when not truncated; truncated words flagged.
- `cargo xtask golden drift-shape` — a synthetic payload with a recovered transient spike shows max > final; secular loss shows max ≈ final.
- `cargo test -p validation cross_checks_gpu` — each cross-check (winding with the terminal latch, Welford, drift shape) passes on synthetic and GPU-written golden-IC payloads.
- `cargo xtask gate cross-check-tolerances` — the proposal shows the measured f32 disagreement of each view on a healthy survey and a deliberately broken case each tolerance must flag; checked by the physics reviewer and confirmed by the human at the M4 gate.
- `cargo xtask golden substep-heatmap` — a close-encounter IC (one with `max|ΔE| ≫ |ΔE_final|`) shows a hot spot that moves over playback.

## Notes
- Under the one march the Welford samples are one per landing, `h = Δ_sync`, for every pair (TASK-M4-42).
- The cross-check tolerances are a calibration: the PR carries the proposed value, its evidence and the reviewer's check, marked pending; the human confirms it at the M4 gate.
- Each cross-check is shown able to fail (a deliberately broken accumulator turns it red) before its green result is read (pitfalls §3, §9).
- `cargo xtask gate invariant-gradient` (TASK-M2-12) consumes this gate's gradient part: its `gate.json` cites the cross-check tolerance for the threshold and the region minimum, provisional, with 256 f32 eps proposed by TASK-M2-12's PR from that gate's measurement (healthy: 4.50 eps worst over 40 960 pixels; broken: the perturbed construction at 8.4e6 eps). The value confirmed here replaces it in that `gate.json`. Caveat: the monotone measure means something only while the bottom row's spacing `K_max/(n − 1)^γ_K` exceeds the threshold (true on the gate's 64 rows, not at 512).
