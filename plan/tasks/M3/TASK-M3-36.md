# TASK-M3-36 — Cross-implementation checks: BodyPlane bit-for-bit and the change-10 re-run

- **Milestone:** M3
- **Depends on:** TASK-M3-24, TASK-M3-68, TASK-M2-35
- **Reviewers:** code, qa, physics
- **Pitfalls:** PIT-3
- **Size:** ~350 lines

## Goal
The BodyPlane chart (today's slice) is kept and reproduces the Python reference's output, recorded here as its fixture: bit-exact where the operation order is identical, otherwise within a calibrated tolerance, with the Python cross-check green; chart_reference §5.1 defines its Φ and names that reference and cross-check. The change-10 cross-checks are re-run with the patched NumPy reference and the divergence-vs-horizon table regenerated or retired, and any figure quoted past the predictability horizon cites its precision or shadowing evidence.

## References
- `docs/design/principia_chart_reference.md` § "5.1 One trait, one dispatch"
- `docs/design/principia_chart_reference.md` § "5.2 Tests that can fail"
- `docs/design/principia_dd_predictability_horizon.md` § "7. Corrections from external replication (report 4)"
- `docs/design/principia_dd_validation_orbits.md` § "0.1 The mechanism, and the fix — measured, not proposed"
- `docs/design/principia_dd_validation_orbits.md` § "5. Immediate action"
- `docs/design/principia_dd_predictability_horizon.md` § "5.1 Retrospective: which existing measurements are inside the horizon"
- `docs/design/principia_dd_predictability_horizon.md` § "7.6 Escape statistics are shadowing-robust to `t=80`, but `t=240` is untested"
- `docs/design/principia_dd_predictability_horizon.md` § "7.2 `lambda` is 0.6–0.8, not 1 — and `t` is not e-foldings"
- `docs/contracts/principia_parity_contract.md` § "3. The load-bearing discipline: never accumulate before comparing"
- `docs/design/principia_dd_validation_orbits.md` § "2. What the suite tests that the current gates do not"

## Deliverables
- Doc change: `docs/design/principia_chart_reference.md` §5.1 — BodyPlane's Φ, the recorded reference dump and the Python cross-check.
- `crates/kernel` chart `BodyPlane` (a Φ only) and `xtask golden bodyplane` against `fixtures/golden/bodyplane/`, the fixture recorded from the Python reference (`docs/reference/prin-rs/tools/xcheck`, `reference/*.py`).
- Calibration proposal for the tolerance where the operation order differs.
- `xtask gate change10-rerun` driving `workbench/tb_az.py` with the overshoot patch against the Rust AZ; the regenerated (or retired) table in `docs/design/principia_dd_predictability_horizon.md`.

## Acceptance tests
- `cargo test -p kernel gallery_sweep_unit_square` — BodyPlane added to TASK-M2-35's sweep at the parameter sets this task names: 0 forbidden and 0 non-finite pixels over `[0,1]²` at f64 and f32; past `[0,1]²`, on a grid over `[−1, 2]²`, every pixel a system and the map affine; control: a BodyPlane declaring a bounded axis fails.
- `cargo xtask golden bodyplane` — the BodyPlane render/dump against the fixture recorded from the Python reference: bit-exact where the operation order is identical (parity_contract), otherwise within the calibrated tolerance; the Python cross-check passes, agreeing with the Python reference at f64 to ~1e-10 on a small grid (dd_validation_orbits §2).
- `cargo xtask golden bodyplane --propose` — the operations whose order differs from the Python reference listed, BodyPlane's difference against the fixture measured and the tolerance stated; the human confirms it at the M3 gate and it is recorded in decisions.md.
- chart_reference §5.1 gives BodyPlane's Φ and names the reference it matches, the Python reference's output recorded at M3 as a fixture; physics reviewer approved.
- `cargo xtask gate change10-rerun` — re-run outputs recorded; the divergence-vs-horizon table regenerated or marked retired; the f64 horizon figure and the measurement method used for the GPU kernel's `t_max(f32)` are recorded.
- Review (physics): each quoted long-t figure cites its precision or shadowing evidence; escape statistics at t = 240 stay labelled indicative.

## Notes
- The Python cross-check and its reference are imported (`docs/reference/prin-rs/tools/xcheck`, `reference/*.py`; reference, not authority) and this task records their output as the fixture.
- The change-10 re-run supplies the f64 figure and the method; `t_max(f32)` itself is the GPU measurement (M4).
- BodyPlane is not built at M2, so TASK-M2-35's sweep leaves it out and this task, which builds it, adds it to that sweep; its `Φ` must be affine past `[0,1]²` and never forbidden.
- Depends on TASK-M3-68, not TASK-M3-07: Aarseth–Zare is TASK-M3-68, and the change-10 re-run drives the Rust Aarseth–Zare.
