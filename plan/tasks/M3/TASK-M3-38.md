# TASK-M3-38 — The shape sphere's mirror test, its runs: the run from Π·x the run mirrored, bitwise, fates equal and L_z and the frame's winding opposite across pixel pairs on a named non-chaotic fixture, and the frame's winding defined ⚑

- **Milestone:** M3
- **Depends on:** TASK-M3-04, TASK-M3-12, TASK-M2-43
- **Reviewers:** code, qa, physics
- **Pitfalls:** PIT-9
- **Size:** ~250 lines, the tests included

## Goal
The mirror on the shape sphere chart is a test, not an identification. TASK-M2-43 builds the test's
static half: the classification of the held coordinates as mirror-equivariant or not, the "does not
apply" case, the pixel pairs' shape and state checks and the bitwise `Π·x` check. The arms that need real integrator
runs could not be built there, since the stepper (TASK-M3-02), the wrapper (TASK-M3-04) and the outcome classifier
(TASK-M3-12) are not on main; they are this task's, after TASK-M3-04 and TASK-M3-12.

- **The exactly mirrored run.** Where the classification reports mirror-equivariant, the run from `Π·x`,
  `Π` applied to a decoded state, is the run from `x` mirrored, bitwise ("bitwise where the integration is
  mirror-exact"): every sampled state reflected through the x-axis, the outcome and `t_end` equal, `L_z` and the
  frame's winding the negations of `x`'s. Bits are compared where a value is nonzero and zeros by value, as in
  the classification: a march computes an exact zero as `+0` in both runs, so the reflection's `−0` would fail correct code.
- **Across pixel pairs.** The two pixels `(θ, φ)` and `(θ, π − φ)` decode to mirror images only to the decode's
  rounding ("else to rounding"), so their fates are compared on a named fixture whose pair runs the test shows to stay
  close over its horizon: outcome and `t_end` equal, `L_z` and the frame's winding opposite.
- **The frame's winding**. chart_reference §3.3 calls the winding one of "the signed ones" and
  no passage defines it. This task writes its definition into §3.3 for the physics reviewer: which vector's turn in
  the plane it accumulates, at what cadence, from what start, its value where that vector vanishes or at a
  collision, its angle or per-step change where that vector lies on the negative x-axis (its `y`-component `+0` in
  both runs, so `atan2` gives `+π` in both and a principal-value difference of angles is not negated under `Π`; a
  change defined as `atan2(ρ_prev × ρ, ρ_prev · ρ)` is odd there and leaves only the tie and exact-zero sums, and this
  task may take that form), and its value at a per-step
  turn of exactly `±π`: dd_integrator §3.7 closes the wrap at `+π`, so
  a turn of `+π` mirrors to `−π`, which wraps back to `+π`, and the negation under `Π` breaks at that tie; the
  definition either sets the tie so the negation stays exact or the test excludes it explicitly. A tie it sets covers a cross product or `y`-component of either sign
  of zero: under the cross-product form a step along the x-axis from `(−a, +0)` gives a cross product of `−0`, a tie of
  `−π` in both runs. Real runs never turn by exactly `±π`, so `frame_winding` tests the
  tie on a synthetic `ρ` sequence, an exactly antiparallel pair with nonzero components, `(1, 1)` to `(−1, −1)`, its
  mirror `(1, −1)` to `(−1, 1)` (not `(1, 0)` to `(−1, 0)`, which lies on the x-axis, so its mirror rests on signed zeros). It is not `θ̃`, the shape sphere's longitude, which the mirror leaves unchanged
  (`u` and `v` are mirror-invariant, only `w` turns). The port's model, `checks/r544_check.py`'s `run()`, accumulates
  the turn of `ρ = r₁ − r₀` by principal-value deltas per step, from 0; it is a model to check against, not the
  definition.

## References
- `docs/design/principia_chart_reference.md` § "3.3 The chart map"
- `docs/design/principia_chart_reference.md` § "3. Shape-sphere chart `(θ, φ)`"
- `docs/contracts/principia_chart_decoder_contract.md` § "Part 5 — Well-posedness and the validation contract"
- `docs/contracts/principia_inverse_encode_contract.md` § "Part 1 — What encode is: a quotient map onto a section"
- `docs/design/principia_dd_integrator.md` § "3.7 The shape readout and winding (live, per macro-step — lockstep, ratified)"
- `docs/read_first/principia_00_philosophy.md` § "4.4 A test that cannot fail is not a test"

## Deliverables
- Test `shape_sphere_mirror_runs` (`crates/kernel`), using TASK-M2-43's classification and decode, the wrapper's
  `integrate` and the outcome classifier, with its controls and its named fixture (masses, pairs, horizon and the
  pair-separation bound stated in the test).
- The frame's winding: its definition in `docs/design/principia_chart_reference.md` § "3.3 The chart map", beside
  "the signed ones (`L_z`, the winding)" (a port adds; the commit's Removed lines note as usual), and its computation
  from a run's states, with test `frame_winding`.

## Acceptance tests
- `cargo test -p kernel shape_sphere_mirror_runs` — released from rest, and with a held
  momentum with zero y-components, the run from Π·x, Π applied to a decoded state, is the run from x mirrored,
  bitwise, at every sampled state (positions and momenta reflected), its outcome and t_end equal, its L_z and frame's
  winding the negations of x's, each sampled state, L_z and winding compared on its bits where nonzero and by value
  where zero (an exactly zero result, such as a difference of equal y's or a sum that cancels, takes the sign the
  rounding gives, +0 in both runs, so the reflection's −0 would fail a correct run); released from
  rest L_z ≡ 0, so the L_z negation is vacuous on that arm, and the gauge control fails through the held-momentum
  arm's L_z or the winding; the held-momentum arm's fixture has |L_z| above a bound stated in the test (on an L_z = 0
  state "the negation" holds vacuously); on a named fixture (the masses, the pairs and a horizon
  stated in the test, which the test shows non-chaotic there by the pair's state separation staying below a stated
  bound over the horizon) the outcome and t_end are equal and L_z and the frame's winding opposite across each pixel
  pair; with a held p_λ,y ≠ 0 it reports "does not apply" and asserts nothing; controls: the old decode gauge (λ̃_y → −λ̃_y) left in (L_z on
  the held-momentum arm, and the winding, equal, not opposite), a momentum rule that turns p_x below the equator
  (outcome, t_end or winding broken), a configuration-only mirror in the every-sampled-state comparison, applied where
  the run's momenta have y-components (the test asserting that some sampled state has a p_y ≠ 0; sampled states not
  reflected, by value, at that p_y ≠ 0), and a fixture whose pair separation passes its bound over the horizon (the
  test refuses it as chaotic), each fail.
- `cargo test -p kernel frame_winding` and review — chart_reference §3.3 states the frame's
  winding: the vector whose turn it accumulates, the cadence, its start at t = 0, its value where the vector vanishes
  or at a collision, its angle or per-step change where the vector lies on the negative x-axis (or a per-step change
  odd there, such as atan2(ρ_prev × ρ, ρ_prev · ρ)), and its value at a per-step turn of exactly ±π (set so the
  negation under Π stays exact, whichever sign of zero the cross product or y-component takes, or excluded from the
  test explicitly); cargo test -p kernel frame_winding: a rigid rotation through 2πk winds k turns, the run from Π·x
  winds the negation of x's, bitwise where nonzero and by value where zero (a winding whose deltas sum to exactly
  zero, such as ρ held on the x-axis, is +0 in both runs), and, if the definition excludes the ±π tie, on runs the
  test shows free of a per-step turn of exactly ±π; a synthetic ρ sequence that starts on the negative x-axis (ρ_y =
  +0 in it and in its mirror), chosen where a principal-value difference of angles with no negative-x-axis rule is not
  negated (for example (−1.688, +0) → (−0.269, 1.049) → (−1.992, −0.218)): its mirror winds the negation of its
  winding, bits where nonzero and by value where zero; a synthetic ρ sequence with a per-step turn of exactly ±π and
  nonzero components, ρ from (1, 1) to (−1, −1), its mirror (1, −1) to (−1, 1): if the definition sets the tie, its
  mirror winds the negation of its winding, bits where nonzero and by value where zero, and if it excludes the tie,
  the test shows that sequence excluded; controls: θ̃ in its place is not opposite under Π, and, where the definition
  sets the tie, θ̃'s wrap closed at +π used for the winding (under the atan2(ρ_prev × ρ, ρ_prev · ρ) form, the tie
  left at atan2(+0, dot < 0) = +π; the tie sequence and its mirror both wind +π, not opposite), and a principal-value
  difference of angles with no negative-x-axis rule in the winding's place (on the negative-x-axis sequence, not
  negated), each fail; physics reviewer approved.

## Notes
- **⚑ Physics review is required**; this task does not merge on the code reviewer's word
  alone.
- The run arms are split from TASK-M2-43's static half, which cannot reach a stepper, a wrapper or an outcome
  classifier (TASK-M2-43 is after TASK-M2-08, TASK-M2-14 and TASK-M2-17). The frame's winding, which chart_reference
  §3.3's whole-sphere paragraph uses ("the signed ones (`L_z`, the winding)") with no definition, is defined here and
  does not wait on the run arms. Depends on keeps TASK-M2-43 beside TASK-M3-04 and TASK-M3-12, since this task's test
  uses TASK-M2-43's classification and decode.
- dd_integrator §5 test 8's "`retrograde` matches the L_z sign" is against the mirror, which leaves
  `θ̃` unchanged and negates `L_z`; the frame's winding defined here must not lean on test 8's reading.
  Test 8 gains the mirror pair in place of the clause (the run
  from `Π·x` has `θ̃(t)` and `retrograde` bitwise identical and `L_z` opposite; TASK-M3-11). So `θ̃` is
  mirror-invariant, and the frame's winding, signed under `Π`, is not `θ̃`.
- The precision: bitwise only
  for the exactly mirrored state; across pixel pairs, a named non-chaotic fixture, since a rounding-level difference in
  the IC changes a chaotic fate (physics.md §7).
- **Stop and queue** if the integration is not mirror-exact for the stepper the wrapper runs (an operation whose
  rounding is not symmetric under `y → −y`), rather than loosening "bitwise" to a tolerance.
