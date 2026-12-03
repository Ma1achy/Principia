# TASK-M9-44 — LL-6: all 316 free-fall orbits against the authors' table, a peek target

- **Milestone:** M9
- **Depends on:** TASK-M9-06
- **Reviewers:** code, qa, physics
- **Pitfalls:** PIT-3
- **Size:** ~200 lines

## Goal
LL-5 stays closure on the atlas's rows. LL-6 runs what LL-5 can't: the authors' own starts, for all 316 orbits, the 82 website-only ones included, against the authors' own table.

## References
- `docs/design/principia_dd_replication.md` § "5.3 Free-fall periodic orbits: Li & Liao 2019"
- `docs/design/principia_dd_replication.md` § "12.5 Peeks"
- `docs/design/principia_dd_replication.md` § "12.3 Outcomes, the like-for-like check and the forbidden moves"

## Deliverables
- A parser for `docs/incoming/2026-10-27_hp_ics_freefall/data/liliao_github/free-fall-3b-pictures.md`, with a sha256 check of the file.
- The target in `crates/validation`, through the replication gate: the frame conversion a tested function, each row's closure at its T, and the table against the atlas's `pub_*`.
- The tolerance's proposal; the result a row of `docs/verification/peek_log.md`, stating its tier, per-orbit spread and conventions.

## Acceptance tests
- `cargo xtask gate replication --target LL-6` — 316 rows parsed from the committed file; each row's closure at its T on the CPU IC inspector at f64; the table against the atlas's `pub_*` for the rows it holds; control: a row with its T perturbed fails closure; the frame conversion a tested function; the outcome recorded with its tier: PASS, EXPLAINED DIVERGENCE or UNEXPLAINED, never a merge condition; the control still has to fire.
- `cargo xtask gate replication --target LL-6 --propose` — the proposal measures what sets the tolerance; reviewer-checked, confirmed by the human with the M9 report and recorded in `decisions.md`.

## Notes
- Li & Liao's 2017 tables were found not correct to the last printed digit on 5 orbits, so a similar limit is plausible here, unmeasured: a row failing by its last digit is a finding about the table's rounding, stated with its measurement, and nothing is tuned.
- The 82 are cited to the table, never as Li & Liao 2019's published results (rule 13).
