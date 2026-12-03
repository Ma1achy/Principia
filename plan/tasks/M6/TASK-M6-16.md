# TASK-M6-16 — Auto: device characterisation — limits, probe, info, solve and the tier inversion

- **Milestone:** M6
- **Depends on:** TASK-M6-15
- **Reviewers:** code, perf
- **Pitfalls:** PIT-3
- **Size:** ~490 lines

## Goal
Auto is device characterisation: the limits leg reads `adapter.limits`, `navigator.deviceMemory` and adapter type as authoritative hard caps; the warmed-up probe measures cost-per-dt-per-sample on a spread of cheap and expensive quads at the real 2(E+1) trajectory count and reports a high percentile; `adapter.info` is only a soft cross-check; the solve bounds N, E, live-set size and `MAX_REL_DEPTH` together from one measurement, clamps to the limits and applies thermal headroom, and sizes the cache cap. The tier is derived by inversion (eps, then budget, then cap) with the 16.7 ms target and 41.7 ms floor fallback recorded. Hard limits clamp every preset, including named tiers and Custom. Auto starts the live controller; re-detect re-runs the probe.

## References
- `docs/contracts/principia_gui_state_contract.md` § "6. Quality settings — preset selector over one struct (see `principia_quality_device_note.md`)"
- `docs/design/principia_memory_tiers.md` § "6. Auto-mode tier selection"
- `docs/design/principia_quality_device_note.md` § ""Auto" = device characterisation (three legs: limits · probe · info)"
- `docs/design/principia_quality_device_note.md` § "The five ways the probe can lie (guard each)"
- `docs/design/principia_quality_device_note.md` § "Hard limits clamp EVERY preset (including custom)"
- `docs/design/principia_quality_device_note.md` § "What this subsystem resolves (two previously-open questions)"
- `docs/design/principia_dd_telemetry_and_tiers.md` § "4. Deriving the tier instead of choosing it"
- `docs/design/principia_dd_telemetry_and_tiers.md` § "3. Percentiles, not means — and the specific thresholds"
- `docs/design/principia_dd_simstate_payload.md` § "8. Build-time settles (measure / specify once running)"
- `docs/design/principia_dd_simstate_payload.md` § "7. Memory"
- `docs/design/principia_quality_device_note.md` § "Open sub-questions (settle at implementation)"

## Deliverables
- `crates/engine/src/quality/characterise.rs`: `Limits`, `Probe` (behind a `GpuTimer` trait: timestamp queries or batched wall-clock), `InfoPrior`, `solve()`; a mockable device interface for tests.
- `crates/engine/src/quality/derive_tier.rs`: the inversion against samples/s, bytes/s, the frame budget and `sea_fraction(eps)` (a trait until TASK-M6-19 lands), with the fallback flag.
- Clamp of every preset against the limits; the Custom slider maxima and tooltip text exposed to the GUI.
- `cargo xtask bench device-characterisation` recording thresholds and budget heuristics (unified vs discrete).

## Acceptance tests
- `cargo test -p engine auto_starts_arbiter` — Auto starts the arbiter; selecting a named tier or Custom stops it; re-detect re-runs the probe.
- `cargo test -p engine boot_tier_selection` — with mocked limits/probe: 2 GB integrated at 4K boots Low; a Medium memory fit that fails the compute probe is held at Low.
- `cargo test -p engine limits_hard_caps` — with mocked low limits, no solved knob or allocation exceeds them.
- `cargo test -p engine probe_protocol` — probe log shows discarded warm-up, ≥ 2 quad classes, real trajectory count, timing source, and a high-percentile result.
- `cargo test -p engine info_soft_prior` — fast probe + mobile-iGPU info → conservative defaults; no name-keyed table in the code.
- `cargo test -p engine solve_formula` — solve output for a mocked throughput matches the formula with headroom and clamping.
- `cargo test -p engine limits_clamp_every_preset` — High on a weak mocked device clamps down; Custom slider max equals the limit and the tooltip is present.
- `cargo test -p engine n_clamp_power_of_two` — the solve and the clamp give a power-of-two N: a mocked 384-invocation ceiling yields N = 16, not ⌊√384⌋ = 19.
- `cargo test -p engine cache_cap_from_solve` — cache_cap ≤ hard ceiling and derived from the solve.
- `cargo test -p engine tier_inversion_order` — given synthetic throughput numbers the solver returns the expected three axes in order.
- `cargo xtask bench tier-derivation-fallback` — on a device that cannot hold 16.7 ms, the derived tier records the fallback.
- `cargo xtask bench device-characterisation` — device-characterisation runs record the thresholds and budget heuristics used.
- Proposal: the probe quad set, length, percentile, thermal headroom and inconsistency ratio, each with evidence; the human confirms them at the M6 gate.
- Proposal: the ladder (rung count, presets) and the unified/discrete budget heuristic with device-characterisation evidence; the human confirms them at the M6 gate.

## Notes
- Values the corpus leaves approximate with no calibration requirement: thermal headroom (~60–70%), the probe's percentile and dt count, the "wildly inconsistent" test — see Gaps. The boot-fit margin is REQ-PERF-093 (calibrated at M5, TASK-M5-10).
- RQ-100 ruled: R-113 — the memory-fit margin REQ-PERF-048's boot fit uses is REQ-PERF-093, calibrated at M5 (TASK-M5-10).
- Closes, for gaps the corpus leaves open: REQ-PERF-088 (R-71 calibration), REQ-PERF-090 (R-71 calibration) (classification accepted by R-132).
- R-398 (9 Oct 2026; physics review 5472051445 of PR #175): N is a power of two wherever it is chosen, Auto's solve and the device clamp included; the clamp lands on the largest power of two with N² ≤ the invocation ceiling, and every rung's preset has a power-of-two N.
- *19 Nov 2026 (R-1034, applied by TASK-M0-76; logged in `plan/DECISIONS-LOG.md`):* qa's independent tests are asked only of physics-critical tasks, those naming physics among their reviewers, and this task's list names no physics, so qa no longer reviews it. *Was (Reviewers):* "code, qa, perf".
