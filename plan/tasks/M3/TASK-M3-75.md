# TASK-M3-75 — logH, Heggie's and logH's seam, and the visible re-registration count

- **Milestone:** M3
- **Depends on:** TASK-M3-78
- **Reviewers:** code, qa, physics, perf
- **Pitfalls:** PIT-4, PIT-4.3, PIT-4.4
- **Size:** ~700 lines, the tests included

Split from TASK-M3-08: TASK-M3-08 keeps Heggie's direct march and the gates that run it; logH and the seam wiring are here.

## Goal
The regularisation slot is complete: logH (time transformation only) is the no-chart arm, with its TTL time mode the
reversible occupant, and Heggie and logH are reached through the occupant seam, `ADVANCE`, wired into
`integrate_with`, each carrying its own regularised state across `ADVANCE` calls (Heggie and logH register once at `t = 0` and never re-register; Aarseth–Zare re-registers at every sync boundary), so the default occupant, Heggie × RK4, runs as the kernel runs it. The
re-registration count is visible downstream, and integrator contract Part 2b defines where it lives — a
`re_registrations` profile field, a per-trajectory payload count, or both — with any payload field added to the ledger as
a schema change. Each requirement TASK-M3-08 built a Heggie or Aarseth–Zare arm of is closed here with its logH arm.

## References
- `docs/contracts/principia_canonical_spec.md` § "8. Locked vocabulary"
- `docs/design/principia_dd_predictability_horizon.md` § "The predictability horizon"
- `docs/contracts/principia_integrator_contract.md` § "The profile gains a field"
- `docs/design/principia_dd_validation_orbits.md` § "4. What the suite cannot do"
- `docs/contracts/principia_integrator_contract.md` § "Part 2b — Regularisation is a SECOND swappable axis, not a property of the stepper"
- `docs/design/principia_dd_validation_orbits.md` § "2. What the suite tests that the current gates do not"

- `docs/contracts/principia_integrator_contract.md` § "COM projection and invariant monitoring"
- `docs/contracts/principia_integrator_contract.md` § "Every stepper × regularisation pair runs; the pairs measured not to work carry a warning"
- `docs/contracts/principia_integrator_contract.md` § "Part 6 — Three boundaries stated honestly (deferred work lands here)"
- `docs/contracts/principia_integrator_contract.md` § "Part 2a — Widening the slot: `owns_time_mapping`, and the `advance` signature"
- `docs/contracts/principia_integrator_contract.md` § "The sync grid is a fixed quantum of physical time"
- `docs/contracts/principia_integrator_contract.md` § "Rules the new kernel must hold by construction"

## Deliverables
- `crates/kernel/src/regularisation/logh.rs` — logH transcribed: its own time modes, logH and TTL, the reference's
  drift–kick–drift leapfrog with `W` advanced at the midpoint velocity in TTL mode (selected as logH × KDK; logH × RK4 is
  classical RK4 on `(r, v, t, W)`), its TTL time mode the reversible occupant, its profile `run_reversible` true, the only one; its
  landing tested after the step, no landing tolerance, the state landing on the boundary together with the clock (the final step sized or retaken to land), the secant on by default.
- Heggie's and logH's seam `ADVANCE` (each one's `Regularisation` impl), wired into `integrate_with`, each carrying its regularised state
  and reporting its march's end through `Regularisation::advance_reaching` (`Reached::NonFinite`,
  `Reached::Exhausted`).
- Default occupant config = Heggie × RK4; `none`, AZ, logH selectable, and every stepper under each.
- Doc change: `docs/contracts/principia_integrator_contract.md` § "The equations and the step control" —
  the logH and TTL equations of motion, time transformations and step control, transcribed from
  `docs/reference/prin-rs/src/integrate/logh/` with citations (Mikkola & Tanikawa 1999; Preto & Tremaine 1999), beside
  TASK-M3-08's Heggie transcription.
- Doc change: `docs/contracts/principia_integrator_contract.md` § "The profile gains a field" — where the re-registration
  count lives; if a payload field: the ledger row in `crates/ledger`, its generated accessors and the
  schema-version change.
- logH's arms of `cargo xtask gate hamiltonian-fd`, `separation-floor --propose` and `regularised_step_reversibility`,
  beside TASK-M3-08's Heggie and Aarseth–Zare arms.

- The carried regularised state: Heggie's `Qᵢ`, `Pᵢ` and `h` (13 numbers) and its own clock, and logH's `B` and, in TTL mode, `W`, registered once at `t = 0` and passed through the seam beside `(m, r, p)` on every ADVANCE call; doc change: payload §1, the carried state's layout, widths and place (in `SimState` or a buffer beside it), a definition, physics- and perf-reviewed, with §7's memory figures recomputed and the ledger's schema change.

## Acceptance tests
- `cargo test -p kernel regularisation_default` — every stepper × regularisation pair, `none` included, runs a step on a
  fixture state; the default config selects Heggie × RK4, with Eq. 22 at n = 3/2 as Heggie's time transformation and
  Eq. 20 selectable; controls: a default config of Heggie × KDK fails, and a config builder that refuses any pair
  fails; logH × KDK is logH's own leapfrog.
- `cargo test -p kernel heggie_seam` and `cargo test -p kernel logh_seam` — each occupant drives a non-finite and an
  exhausted march through `integrate_with`, as `az_seam_non_finite_fails` and `az_seam_exhausted_stops` do, and its
  re-registrations are counted where Part 2b puts them (0 for Heggie and logH).
- Part 2b gives the equations, time transformations and step control for Heggie, logH and TTL and the predictive step
  limit, each cited to its paper and to the prin-rs file it was transcribed from; the physics reviewer approved; the human
  confirmed it at the M3 gate.
- Review (physics): a consumer can read, per method or per trajectory, how many sync-boundary re-registrations occurred.
- Part 2b states the choice; any payload field appears in the ledger with a schema-version change; physics reviewer
  approved.
- `cargo xtask gate separation-floor --propose` — for Heggie and logH, on their own floored quantities: Heggie's pre-floor `dt/dτ` and `S` under Eq. 20 and Eq. 22, logH's drift denominator in its logH and TTL modes, over the radial collision passage and the close-encounter fixtures, with the floored-step counts (every step on which the floor acts, integrator contract Part 6) and the control (a `TINY` above the smallest pre-floor value floors steps and is reported); with TASK-M3-68's Aarseth–Zare evidence  it gives the proposed `TINY` at f32 and f64, which the human confirms at the M3 gate and is recorded in decisions.md. TASK-M3-08 built Heggie's arm, and this one adds logH's and closes it.
- `cargo xtask gate hamiltonian-fd` — for each occupant, the analytic derivatives match the finite-differenced Hamiltonian within the calibrated step and tolerance over random states; a sign-flipped derivative fails. TASK-M3-08 built Heggie's and Aarseth–Zare's arms, and this one adds logH's and closes it.
- `cargo test -p kernel regularised_step_reversibility` — dd test 3 run on each built regularised occupant (Heggie, logH in each time mode, Aarseth–Zare + RK4) through its time-reversal map, the residual and its norm taken on the full extended state, at the calibrated rounding-level criterion: each residual and verdict printed; fails if one is missing or its profile's `step_reversible` differs from its measured verdict; a verdict other than the listed values (Aarseth–Zare + RK4 false, logH's TTL time mode true) is reported for the review queue; controls: the measurement at the same `dt` on RK4 and on the asymmetric Yoshida-4 reads not reversible, a profile with one regularised occupant's flag flipped fails, and a measurement set with one built occupant left out fails. TASK-M3-08 built the Heggie and Aarseth–Zare + RK4 arms, and this one adds logH's time modes and closes it.
- Doc change: integrator contract Part 2b — each regularised occupant's time-reversal map (Heggie's regularised coordinates and momenta and physical time; logH's time variable and its conjugate; TTL's auxiliary `W`; Aarseth–Zare + RK4's pairs), each an involution on its full state, derived from its equations; physics reviewer approves. TASK-M3-08 wrote Heggie's and Aarseth–Zare + RK4's maps.
- Doc change: integrator contract Part 1 § "COM projection and invariant monitoring" — each regularised occupant's regularised energy, with the equation it is read from (Heggie's and Aarseth–Zare's from their regularised coordinates and momenta; logH's from its transcribed equations); on the radial collision it stays at round-off through the passage while the Cartesian energy does not; physics reviewer approves. TASK-M3-08 wrote Heggie's and Aarseth–Zare's.
- `cargo xtask gate hamiltonian-fd --propose` — the step and tolerance with the measured discrepancy per occupant; the human confirms them at the M3 gate and they are recorded in decisions.md. TASK-M3-08 proposed for Heggie and Aarseth–Zare, and this one adds logH's.

- `cargo test -p kernel regularised_state_carried` — Heggie × RK4 and logH in each time mode marched across `k` ADVANCE calls with the carried state equal one direct march registered once at `t = 0`, bitwise, with 0 re-registrations, and live march, catch-up and re-boot after eviction agree bitwise; controls: a seam rebuilding the regularised state from `(m, r, p)` at each call (Heggie's clock included), a carried state not restored on re-boot, and a re-boot that restores Heggie's `Q`, `P` and `h` but not its own clock, fail; the last control first asserts its precondition, at least one landing on its fixture whose landed clock differs from the boundary bitwise, shown before the assertion, planting one if the fixture has none or reporting the control void with the reason.
- Review checklist — payload §1 states the carried state's layout, widths and place, §7's figures recomputed, the ledger's schema change recorded; physics and perf reviewers approve.

## Notes
- The Notes of TASK-M3-08 that bear on logH, the seam and the count stand here as there: the prin-rs reference set, the transcription, Eq. 22's default, TTL a prior finding; the default occupant at every tier, every pair runs, the radial collision gate's regularised energy; the finite-difference check; and the `advance_reaching` note.
- The carried regularised state moves here from TASK-M3-08 with its Deliverable and its two Acceptance lines; perf joins the reviewers for the payload schema change. The carried-state notes stay on TASK-M3-08.
- Depends on TASK-M3-78, and through it on TASK-M3-77 and TASK-M3-08, since Heggie's march and gates, which this task wires and extends, are theirs.
