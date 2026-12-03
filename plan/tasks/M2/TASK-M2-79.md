# TASK-M2-79 — The binary-plus-single scattering chart, with f_col and Heggie & Sweatman 1991 alongside

- **Milestone:** M2
- **Depends on:** TASK-M2-58, TASK-M2-76, TASK-M2-73, TASK-M2-65
- **Reviewers:** code, qa, physics
- **Pitfalls:** none
- **Size:** ~500 lines

## Goal
Binary-plus-single scattering becomes a chart and builder axes like any other, with Heggie & Sweatman 1991 alongside and the f_col diagnostic built with it. Its missing definitions, `b_max`, the pericentre phase, and the pull-in distance from infinity to a finite start with a stated tidal error, are written here under physics review, never guessed. TR-1, MK-1 and SL-1 score on it in M9 (TASK-M9-23).

## References
- `docs/design/principia_dd_replication.md` § "5.12 Targets that wait for a chart, a diagnostic or data"
- `docs/design/principia_chart_composition.md` § "3.2 The primitives of the full order"

## Deliverables
- The scattering chart: its axes from § 3.2's rows, the hyperbolic-Kepler pull-in with its stated tidal error and recorded distance, the phase at pericentre passage, `b_max`; each definition first, physics-reviewed.
- Heggie & Sweatman 1991's planar set-up as a preset, where the held copy settles it (the gap named otherwise).
- The f_col diagnostic.

## Acceptance tests
- `cargo test -p engine scattering_chart` — a pixel's start pulled in from infinity by the hyperbolic Kepler solution reaches the stated distance with its tidal error within the stated bound; b and the phase read back from the decoded state; controls: a start not pulled in fails the tidal arm; the phase taken from t = 0 rather than pericentre passage fails.
- `cargo test -p engine f_col` — on a fixture of known neighbourhoods f_col (12 nearest neighbours, regular above 2/3) reads the fraction of the 12 nearest neighbours sharing the outcome; control: 11 neighbours fails.

## Notes
- **Build order:** stage 3, after stage 2 (TASK-M2-65); TASK-M2-81, stage 4, depends on it, and TASK-M8-108 through it.
