# Principia: honesty as a measurement — f32 against f64 in the trajectory viewer

**Adopted by R-574 and R-575 (21 Oct 2026, the human's gap sweep, PR 2).** This document is part of the corpus from
those rulings on: where it says "proposal", the proposal is what is built, except where R-574, R-575 or a later ruling
says otherwise. Its source is the bundle's `designs/honesty_precision.md` (drafted against main @45caf8be), recorded
byte for byte in the gap sweep's results and honesty designs (2026) with the probe its marks were measured with
(`evidence/parting_probe.rs`, prin-rs PR #34) and its output. The human's "Decided" section (§5) supersedes the draft's
§3 where they differ; this document is written as decided. The owner's request, as the draft quotes it: "showing how
the fp32 and fp64 trajectories in real space & on the shape sphere differ in the trajectory viewer". Line numbers cited
below are the draft's, against main @45caf8be.

---

## 1. What exists

The Trajectory panel and the Inspector integrate a pixel's IC on the CPU at f64 (`principia_trajectory_viewing.md` §1;
`principia_render_gui_spec.md` §G2, §G8). Trajectory viewing §5 specified an optional, off-by-default **shape
divergence overlay**: a one-pixel GPU dispatch of the survey kernel at f32, drawn over the f64 `n(t)`; its §4 called
real space "CPU-f64 sugar, no comparison claimed" (*both before R-574*). The atlas runs at f32 with horizon `t ≈ 23`
(`principia_00_philosophy.md` §2, §4.1) against a default `T_horizon` of 50. The horizon is a field,
`ln(1/eps)/ftle(IC)` (`principia_dd_predictability_horizon.md` §4.2); 23 and 52 assume `λ ≈ 0.7` (§7.2), and the f32
value must be measured on the GPU (R-119, REQ-VAL-071). REQ-SYS-061 requires the atlas to state it (TASK-M8-41). The
README said "What it can't resolve is hatched"; R-467 and R-470 removed the hatch from presentation views.

**prin-rs evidence, before this design** (prin-rs `docs/RESULTS.md`, `results/output/f32_report.txt`; Aarseth–Zare,
near-field 32 × 32, `t = 13`): median `|dE/E|` 9.4e-6 at f32 against 2.8e-9 at f64; outcome labels agree on 1022 of
1024; two pixels with `|dE/E| > 1`; on the unconditioned branch 152 of 1024 labels flip. All inside the horizon, under
the old integrator: they say nothing about `t = 50`.

## 2. The gap, and the measurement that closes it

The overlay was optional, sphere-only and yielded no number. Nothing tied one trajectory's parting to the clicked atlas
pixel or to the stated horizon. And f64 was treated as the reference although at `T = 50` it is near its own horizon
(~52).

**The parting probe** (`evidence/parting_probe.rs`, prin-rs PR #34; its output `evidence/parting_probe_output.txt`):
1000 ICs, 250 from each of four regions (config_stability, near-field, deep interior, preset_shape), each run four
ways under Heggie to `t = 50` with termination off: f64, f64 nudged by one ulp per component, f32 from the f32-rounded
IC, and f32 nudged. Each run records the shape-sphere vector `n` on a fixed boundary grid (Δ = 0.1); three pairs are
compared by the chord `|n_a − n_b|` (0 to 2; random uniform pairs average 4/3). One IC had a run out of step budget and
is listed, not used (999 used). Transcribed from the output:

| reading | value |
|---|---|
| f32–f64 first-event fates agree, event before the chord passes 10⁻³ | 717 events, **0.999** (pooled) |
| the same, event after the chord passes 0.1 | 16 events, **0.250** (pooled; thin) |
| median `t_part(0.1)`, f32–f64 | deep interior 12.1, preset_shape 25.5, near-field 43.2, config_stability 38.9 (14 % parted by 50), pooled 22.2 |
| median `t_part(0.1)`, f64–f64′ | pooled 40.3, 5 % parted by 50 (deep interior 39.4, 19 %) |
| median `t_part(0.1)`, f32–f32′ | pooled 22.3, 47 % parted by 50 |

A single global "f32 trustworthy to ~23" is right pooled and wrong for any given point, which is why the readout is per
point.

## 3. The design

### 3.1 Four runs of one IC

| run | where | what it is |
|---|---|---|
| **f32** | GPU, the survey kernel, a one-pixel dispatch | what coloured the pixel: the same decode path, integrator occupant and nominal copy as the atlas |
| **f32 nudged** | GPU, the same dispatch | the f32 run from its decoded IC moved one ulp per component |
| **f64** | CPU, `computeIC`: the shared kernel at f64 under the f32 run's sim key | the same integrator occupant, coefficients and step rule as the f32 run, never the Inspector's adaptive RK45 |
| **f64 nudged** | CPU, the same | the f64 run from its IC moved one ulp per component |

**What the four runs cost** (perf review 5627960807 of PR #283, P1, P2; applied per R-369). The runs are on by default
(§3.4), so their dispatch is bounded and their cost measured:
- **The f32 traces are chunked.** Each f32 run, and its nudged twin, dispatches in bounded chunks of whole landings
  that return, interleaved with frames, never one dispatch to the horizon and never resumed mid-interval
  (`principia_dd_telemetry_and_tiers.md` §6.3 and § "GPU": "Bound the dispatch, not just the total work").
  At `T = 200` a single dispatch would march 1600 landings on the queue the frame loop's march uses.
- **The f64 runs run on the inspector worker** (`principia_trajectory_viewing.md` §1; render contract Part 7), never
  the main thread or the render-loop worker.
- **Runs start only when needed.** A pin, or showing a kept orbit, starts exactly two f32 traces and two `computeIC`
  runs. A playhead move, a mark edit (the marks read the recorded chord series), expanding or collapsing Precision, or
  showing the same trajectory again starts none. A new pin or an unpin cancels the runs in flight by generation
  counter (trajectory_viewing §1, "cancel-on-move by generation counter").
- **Measured on the Mac** (R-186), in REQ-SYS-060's form: while a pin's four runs are in flight, frame p50, p95, p99,
  max and `frac_frames_over_41.7ms` (telemetry §3) equal the no-pin baseline within noise, at `T = 50` and `T = 200` on
  a chaotic IC. The work held constant (telemetry §1.1) is the fixed suite's `pan-nearfield` (`principia_benchmark.md`
  §3), its frames during motion, with the pin re-issued each time its runs finish so that four runs are in flight
  throughout (perf review 5628071919 of PR #283, Q3; applied per R-369).
- **Each chunk is within the planner's bound.** The trace's chunks come from TASK-M4-09's chunk planner: every
  dispatch ends at a landing, its steps tested against the per-dispatch bound only at landings (the bound a
  calibration), and the count is the planner's; a split that is merely "more than one dispatch" does not satisfy it (Q2).

**One integrator for all four runs** (physics review 5627073272 of PR #283, F3; applied per R-369). Both f64 runs, and
both nudged runs, take the f32 run's sim key: the same occupant (stepper × regularisation), coefficients and step rule,
so the chords measure precision and nothing else. An f64 run under another integrator would mix truncation error into
the f32–f64 chord, the "category error dressed as a bug" of integrator contract Part 6 ("Integrator-family mismatch in
cross-checks"); the marks were measured so, with Heggie at both precisions and one step rule (`parting_probe.rs`).
*Was:* the f64 row "| **f64** | CPU, `computeIC` | the Inspector's standard |" and the nudged row "| **f64 nudged** |
CPU | the f64 run from its IC moved one ulp per component |".

**The nudge.** Each component of the decoded Cartesian IC, the three bodies' positions and momenta in the plane
(twelve numbers, as the kernel holds `p`), is moved one ulp toward `+∞` at its run's precision (`next_up`), as the probe does. f32 against
nudged f32 gives f32's own sensitivity at this point; f64 against nudged f64 gives f64's own trustworthy time, so f64
never poses as truth. How the GPU dispatch takes the nudge after its own decode, and what a zero component becomes
where the GPU flushes subnormals, is part of the f32 trace's definition (REQ-TOOL-127, trajectory viewing §5).

**The f32 dispatch writes `r_i(t)` as well as `n(t)`.**

**Past a terminal event.** The marks were measured with termination off, every run reaching the horizon, and each
run's fate its first event. The atlas latches its first terminal event and stops there (integrator contract Part 7).
**The four runs stop at their first event, as the atlas does**: each run's fate and `t_end` are its first event,
latched as the atlas latches it, and its landings end there; a run that fails or runs out of its step budget ends there
too, shown as such with its end time. The chords are read only at landings both runs reached, so they end at the
earlier `t_end`, and the marks past it read "> `t`". Stopping makes an early-colliding pair look trivially alike, so the
fates read "settled" only where the two `t_end` lie within one `Δ_sync`: a fate latched later than that is past every
landing compared, and reads "agree, but one run ended first: not evidence". The cost of stopping: two runs that
collide alike within one `Δ_sync` read "settled before the runs parted" though nothing past the collision is compared,
so an early-colliding pair still agrees on that alone. The f32 runs are the survey's own march, which has no mode that
carries on past an event.

### 3.2 The chord and the two marks

**The chord** between two runs at time `t` is `|n_a(t) − n_b(t)|`, the distance between their signed shape-sphere
unit vectors (R-544), from 0 to 2; a non-finite value reads 2, as in the probe. It is read at the sync grid's
boundaries (R-565; the probe's grid was 0.1), for three pairs: **f32–f64** (what the atlas's precision costs),
**f64–f64′** (f64's own horizon) and **f32–f32′** (f32's own horizon).

**Two marks, measured and from the literature, both shown and editable** (the thresholds are `ViewUI`):

- **Faithful until**: the first boundary at which the chord exceeds **10⁻³**, the reliability threshold of Boekholt
  & Portegies Zwart (2015, 2020, 2023), stated as keeping the difference in the linear regime.
- **Parted at**: the first boundary at which the chord exceeds **0.1**, the decorrelation threshold (separation at the
  system's own scale: Boekholt 2015, Hernandez et al. 2020).

*4 Nov 2026 (R-702, closing RQ-648):* both values are chosen by analogy with those papers, not transferred: their 10⁻³ and 10⁻¹ are phase-space measures, for f64 against a converged code, and these marks are chords on the shape sphere, for f32 against f64. The marks themselves do not change: they are measured, shown and editable.

A pair whose chord never exceeds a mark reads "did not part by `T`" for it. `t_part(f32)` below is the f32–f64 pair's
"parted at", and `t_part(f64)` the f64–f64′ pair's.

**Self-check.** In a chaotic region the gap between the two marks is about `ln(100)/λ` (generally `ln(θ_part /
θ_faithful)/λ`, with `λ` this point's FTLE, the `ftle` its own f32 run writes, §3.3). A gap far off that says the
reading is in the noise floor or saturation, and the panel says "unreliable". How far is "far off" is a calibration
(R-71, REQ-VAL-198).

### 3.3 What the user sees

- **Real space and the shape sphere**: f64 solid, f32 dashed, the same body colours. *Applied per R-369 (the port):*
  the nudged runs are not drawn on the two views; they are in the separation plot.
- **A separation plot**, log scale: the three chords (each bounded by 2), and the real-space separation over the
  hyperradius, so escape does not swamp it.
- **The marks**, each pair's "faithful until" and "parted at", drawn on the plot and marked on both views and the
  playhead; otherwise "did not part by `T`".
- **The starting gap** `|Δr|`, `|Δv|` at `t = 0` (the f32 run starts from the f32 decode).
- **Fates side by side** (outcome, escaper, `t_end`), with one of: "settled before the runs parted"; "agree, but after
  parting: not evidence"; "agree, but one run ended first: not evidence" (the two `t_end` more than one `Δ_sync`
  apart); "not determined at f32 here".
- **The trust line**, about the atlas pixel at the atlas playhead `t_p`:
  - before `t_part(f32)`: "The atlas colour here is within f32's trustworthy time for this point."
  - after: "The atlas colour here is past f32's trustworthy time (parted at `t = 18.4`). It shows a possible outcome,
    not this point's." — the human's example: "the atlas shows t = 30; this point's f32 run parted at t = 18".
  - after `t_part(f64)` too: "Past f64's as well: neither run can be trusted here."
  - beside it the estimate `ln(1/eps₃₂)/ftle`, "estimate from FTLE", against the measured parting: a point check of the
    field REQ-SYS-061 states. Its `ftle`, and the self-check's `λ` (§3.2), is the one the IC's own f32 one-pixel
    dispatch writes under its sim key's FTLE tier (render contract `SimState`; lowering contract Part 3, `sample.ftle`):
    for an atlas pixel of the current view bitwise the atlas pixel's nominal copy's `ftle`, because the run is that copy
    (under SSAA or an ensemble each copy computes its own `ftle`, `principia_dd_generation_root.md` § "derived fields",
    the `ftle` row, and the pixel's colour is resolved over the copies' colours, never their data:
    `principia_render_contract.md` § "Averaging (SSAA colour resolve)"; so another copy's `ftle`, or a mean over the
    copies', is not this run's; physics review 5627640864 of PR #283, F11); for any other IC (§3.4) that IC's own, never
    the atlas pixel it was edited from or the pixel now under it. When the sim key's FTLE tier is off, `ftle_valid` is
    false (R-254), or a valid `ftle` is ≤ 0 (`ftle` is signed, the same `ftle` row), the line shows no estimate and no
    self-check verdict, never a NaN, a negative or infinite estimate, or a neighbour's value, and states only the
    measured marks (physics review 5627518149 of PR #283, F7; physics review 5627584997, F9, F10; applied per R-369).
  - "unreliable" when the self-check fails (§3.2).

**The wording that ships** is the three forms above (REQ-GUI-370); the human's "the atlas shows t = 30; this point's f32
run parted at t = 18" is the human's illustration of them, not a fourth form (gui review G9).

*Applied per R-369 (the port):* the trust line and the fates' wording key on the "parted at" mark, as the draft's
single threshold did and the human's example does; "faithful until" is drawn and reported beside them ("faithful
until `t = …`").

### 3.4 Where it lives

**The trust line shows in the trajectory inspector panel when a trajectory is clicked** (the human's words, §5): the
click inspector's panels, hosted in the Inspector window (§G8) and Explore's Trajectory panel (§G2) (R-65). The four
runs and their readouts are on by default in the Inspector, chunked and measured as §3.1 says; in the Trajectory panel, on for a pinned or kept
trajectory (a click pins one, R-453), off while the panel follows the cursor. The toggle and the two marks are
`ViewUI`. An exported Inspector figure carries all four runs' settings.

**In the Trajectory panel** (gui review 5627122883 of PR #283, G6; applied per R-369): a collapsible **Precision**
section, after Numbers in R-541 G4's panel order (render_gui_spec §G2). Collapsed it is one row, the trust line; expanded
it holds the marks, editable, the separation plot, the starting gap and the fates side by side; the f32 run is dashed
over the f64 in the panel's previews. The four runs and every readout are the same as the Inspector's.

**Whatever the IC's source** (gui review G7; physics review 5627216712 of PR #283, F5; applied per R-369): the four
runs run from the clicked trajectory's own IC, under the trajectory's own sim key (its occupant and coefficients, never
the current view's).
- **An atlas pixel of the current view**: the f32 run is the survey kernel's one-pixel dispatch through the atlas's
  decode path, bitwise what coloured the pixel (*13 Nov 2026, R-995:* past `ℓ_switch` the record names its route, exact
  or patch, and for a patch the quad's level and address, so the one-pixel run re-forms the patch and is bitwise the
  record that was integrated, on every machine with R-991), and the trust line takes REQ-GUI-370's three forms at the current atlas
  playhead `t_p`. An atlas pixel needs a live view: while the view source is `Result` (`principia_results.md` §3.4),
  no pixel is an atlas pixel. A **kept orbit** counts as an atlas pixel only if it was kept from an atlas pixel of a
  live view (the view source `Live` when it was kept), and only while the view it was kept from is unchanged: the view
  source `Live` now, the same sim key and the same chart view (`z₀`, the basis and the zoom level),
  bitwise; a result opened over it, even one whose `SimConfig` is bitwise the same, changes it. A stain or playhead
  edit leaves it unchanged; a pan, zoom, slice, chart or sim-key edit changes it (gui review 5627389542 of PR #283, R1;
  applied per R-369). An orbit kept in a result view is never an atlas pixel, even after *Explore from here* loads the
  result's `SimConfig` bitwise: its IC is a grid cell's, not one decoded through the atlas's path (gui review
  5627439632 of PR #283, R2; applied per R-369).
- **Any other IC** (one edited in the Inspector, one built in Create & locate, possibly off the slice, a kept orbit
  once its view has moved, or a pixel clicked in a result view, whose IC is its grid cell's and whose runs are under
  the result's own `SimConfig`: an f64 result's colour, and an f32 result's uniform grid with refinement off, are not
  the atlas's decode path; R1): there is no decode path, so the f32 run is the same survey kernel's one-pixel dispatch
  from the IC rounded to f32 (Cartesian), the nudge following the rounding and the starting gap being the f32
  rounding. The trust line makes no atlas claim, never "The atlas colour here …"; its forms mirror the atlas forms one
  for one, "these runs" in place of "the atlas colour here" (gui review 5627280803 of PR #283, N1; applied per
  R-369):
  - before `t_part(f32)`: "Not an atlas pixel: these runs are within f32's trustworthy time for this point."
  - after it: "Not an atlas pixel: these runs are past f32's trustworthy time (parted at `t = …`). The f32 run shows a
    possible outcome, not this point's."
  - after `t_part(f64)` too: "Not an atlas pixel: these runs are past f64's as well: neither run can be trusted here."
  - read at the same time as the atlas forms, the current atlas playhead `t_p`, against the same marks; beside it the
    same "estimate from FTLE" and, when the self-check fails, the same "unreliable", both from the `ftle` this IC's own
    f32 dispatch writes, and neither when its FTLE tier is off, `ftle_valid` is false or its `ftle` is ≤ 0 (§3.3; F7,
    F9).

*Was:* "**Whatever the IC's source** (gui review G7; applied per R-369): the four runs and the trust line run from the
clicked trajectory's own IC, whether it came from an atlas pixel, an Inspector edit, Create & locate, or a kept orbit
after the view has moved. The f32 run is the survey kernel's one-pixel dispatch of that IC through the same decode
path, so for an atlas pixel of the current view it is bitwise what coloured the pixel; the trust line reads the current
atlas playhead `t_p`." (F5: the decode path does not exist for an IC with no pixel, and the atlas wording would be false
for it.)

### 3.5 Nothing changes in the atlas

**The atlas stays f32 on the GPU, coloured as now** ("Why would we show different colours in the atlas for
precision?"). The draft's stain preset **How far f32 sees** is not made, and the draft's header text for the atlas
("Horizon `T = 50` · f32 trustworthy to about `t ≈ 23` (derived, not yet measured on this GPU)") is not applied: the
human decided "The header states the horizon; the viewer states each point's parting." **The header strip states `T`
and the f32 trust time** (R-621, closing RQ-556, option (b) with a change): the trust time is measured for the current
view, not a constant such as the draft's derived "≈ 23", and the per-point trust stays in the viewer (§3.3). How the
current view's trust time is measured (which points, which runs, which statistic, and when it is re-measured) is a
definition, REQ-VAL-200 (R-72), written here by TASK-M8-76, which also states what the measurement gives when no
parting is found before `T`, the header then reading "f32 trusted through T" (applied per R-369, gui review 5661892857 of PR #293, H4); the
header's text is REQ-GUI-398. The atlas's colours are
unchanged. *Was:* "What the header strip states, against REQ-SYS-061's "The interactive atlas must state its
predictability horizon", is RQ-556."

**The measurement's work is bounded** (perf review 5661999637 of PR #293, P3, applied per R-369). It runs §3.1's machinery over several starts of
the view, so whatever the definition chooses it is held to a budget:
- **Starts:** at most `N_trust` starts of the current view per measurement. The corpus gives no value, so `N_trust` is
  a calibration (R-71, REQ-PERF-114): TASK-M8-76 proposes it with its evidence and the human confirms it at the M8
  gate.
- **Runs:** at most §3.1's four runs per start, each dispatched as a pin's are: the f32 runs in bounded chunks that
  carry state (REQ-TOOL-127), the f64 runs `computeIC`.
- **Horizon:** each run to the view's `T` at most (§3.6), never past it.
- **Latest wins.** A change of the view, as §3.4 lists it (a pan, zoom, slice, chart or sim-key edit, or a result
  opened), cancels the measurement in flight by generation counter (render contract Part 7; trajectory_viewing §1,
  "cancel-on-move by generation counter") and starts the new view's; a cancelled measurement's result never reaches the
  header. A stain or playhead edit leaves the view as it is and starts none.
- **Off the frame loop.** The f64 runs stay on the inspector worker, never the main thread or the render-loop worker;
  where they use more than one core they keep REQ-PERF-108's limit, at least one core left free.
- **Measured on the Mac** (R-186), in REQ-SYS-060's form: `precision-runs-frame` (REQ-PERF-106) has an arm that pans
  `pan-nearfield` while the view is being measured, its frame times equal to the no-measurement baseline within noise.

### 3.6 The horizon

The default horizon stays 50, and it can be **raised or lowered**, not floored at 50. This amends the Run window's
`T_horizon ∈ [50, 200]` (render_gui_spec § "Run — from the top bar") and R-132 (R-575). The lowest horizon, and
whether 200 still caps it, are ruled (R-610, closing RQ-555): `T_horizon ∈ [0.4, 200]`, default 50, the floor one escape
window (0.4 provisional, R-29; the floor follows the window's value), below which the escape arm cannot fire, and the
cap 200 until long horizons are measured for cost, with the one clock `Δ_sync` unchanged by `T` (`docs/design/principia_one_march.md`).

### 3.7 The README line

> **Honesty** — *It shows where its precision runs out: open any point to watch its single- and double-precision
> orbits part, and when. Failed runs are kept and counted, never painted over.*

(R-467, R-470: failures draw `#141418`; the hatch lives in the debug view.)

## 4. Fit with rulings

- **Amends** trajectory viewing §5 (on by default in the Inspector; the numbers, real space, the nudged runs) and §4
  ("no comparison claimed" for real space). REQ-VAL-106 and REQ-TOOL-127 follow.
- **Within R-93:** that gate is about the automated cross-check; this is a per-point display reporting parting.
- **R-84:** precision-dependent labels on chaotic trajectories are expected; the panel says so.
- **Never discard:** a failed or budget-exhausted run is shown as such, with its end time (R-563).
- **What this rests on (R-661):** no paper in this set tests f32 ensemble statistics. Boekholt & Portegies Zwart 2015 is f64 against a
  converged code; its "unbiased" result holds only after an energy cut. That f32 statistics agree with f64's or a
  converged reference's is a hypothesis Principia will measure, and no paper establishes it (the validation plan (2026) § 3.2,
  BZ-1C), and nothing here depends on it: this design shows per-point parting.
- **R-132** is amended as to the horizon's range (R-575).

## 5. Decided (Malachy, 21 Oct 2026), superseding §3 of the draft where they differ

The human's words, verbatim from the design's "Decided" section:

> - **Four runs, not three**: f32, f64, and **each nudged by one ulp** ("Do fp32 nudged the smallest amount also").
>   f32 against nudged f32 gives f32's own sensitivity at this point.
> - **Two marks, measured and from the literature**, both shown and editable:
>   - **Faithful until**: f32 and f64 within a shape-sphere chord of **10⁻³**, the reliability threshold of Boekholt &
>     Portegies Zwart (2015, 2020, 2023), stated as keeping the difference in the linear regime.
>   - **Parted at**: chord **0.1**, the decorrelation threshold (separation at the system's own scale: Boekholt 2015,
>     Hernandez et al. 2020); random shapes average 4/3.
>   - Measured over 1000 ICs, four regions, Heggie to t = 50 (prin-rs PR #34, `parting_probe`): first-event fates agree
>     **99.9%** before the 10⁻³ mark and **25%** after the 0.1 mark (n = 16, so thin). Median parting at 0.1: deep
>     interior 12, preset_shape 26, near-field 43, config_stability 39 (14% parted), pooled 22. A single global "f32
>     trustworthy to ~23" is right pooled and wrong for any given point, which is why the readout is per point.
>   - Self-check: in a chaotic region the gap between the two marks is about ln(100)/λ. A gap far off that says the
>     reading is in the noise floor or saturation, and the panel says "unreliable".
> - **Where the trust line shows**: in the trajectory inspector panel when you click a trajectory, e.g. "the atlas shows
>   t = 30; this point's f32 run parted at t = 18". **Nothing changes in the atlas**: it stays f32 on the GPU, coloured as
>   now ("Why would we show different colours in the atlas for precision?").
> - **Horizon**: default stays 50, and it can be **raised or lowered**, not floored at 50 ("Keep horizon to 50. (Also
>   horizon shouldn't be capped to 50 should be able to raised or lowered)"). Amends the Run window's `T_horizon ∈ [50,
>   200]` (render_gui_spec §G5) and R-132. The header states the horizon; the viewer states each point's parting.

The draft's open questions, as closed: (1) the threshold, two marks, 10⁻³ and 0.1, visible and editable; (2) the
nudged f64 run, always, and the nudged f32 run with it; (3) which copy, the nominal (the draft's "copies on request" is
not taken up); (4) the default horizon against ≈ 23, the default stays 50 and the horizon can be raised or lowered.
*Applied per R-369 (the port), question 3:* the human's texts do not take up "copies on request", so the runs are of
the nominal copy, as the f32 run must be to equal the atlas pixel's.

## 6. Tests (each with what makes it fail)

- **same_run_never_parts**: f64 against itself: the chord is exactly 0 throughout. *Fails if* the harness adds a
  difference.
- **regular_orbit_does_not_part**: figure-eight: every pair reads "did not part by `T`" at the 0.1 mark. *Fails if* the
  mark fires.
- **chaotic_orbit_parts**: Burrau: `t_part(f32)` and `t_part(f64)` both found, f32's earlier. *Fails if* either is
  missing. The fixture's horizon may need to exceed 50 (up to 200) for f64–f64′ to part: in the probe it parted by
  50 in only 5 % of ICs (19 % in the deep interior); the task records the horizon it uses.
- **nudge_is_one_ulp**: each of the twelve components of the nudged IC is `next_up` of the run's own, at its precision.
  *Fails if* a component is unmoved or moved by more (control: a nudge by `ε·|x|` fails on a component near a power of
  two).
- **f32_run_is_the_atlas**: the f32 run's outcome and `t_end` equal the atlas pixel's nominal copy bitwise. Control: a
  CPU f32 run differs on a chaotic fixture, so emulation would fail it.
- **non_atlas_f32_start** (REQ-VAL-196; physics review 5627518149 of PR #283, observation; applied per R-369): for an
  IC edited in the Inspector, a pixel clicked in a result view and an orbit kept in a result view, the f32 run starts
  from the IC rounded to f32 (a result-view pixel's from its grid cell's IC, under the result's `SimConfig`), its
  starting gap the rounding. *Fails if* the run re-decodes a pixel through the atlas's decode path or takes the current
  view's sim key.
- **trust_line** (REQ-GUI-370; the same observation): an atlas pixel reads the three atlas forms and any other IC
  (§3.4) the three "Not an atlas pixel:" forms, compared as whole strings, with the estimate from its own dispatch's
  `ftle` and none when `ftle_valid` is false or `ftle` ≤ 0. *Fails if* the atlas wording shows for a non-atlas IC, a
  line is the bare prefix, the estimate is read from the atlas pixel an IC was edited from, or a negative or infinite
  estimate, or "unreliable" from the sign, shows.
- **marks_follow_edits**: editing a mark to 10⁻² moves "parted at" to the first boundary above 10⁻² on a recorded
  chord series. *Fails if* the mark is a constant.
- **ensemble_ratio**: over 256 chaotic starts, all of them, not a subset (R-600, closing RQ-557, option (b)), each
  start's parting time predicted from its measured initial gap, `ln(tol/δ₀)` for each precision (`δ₀` the pair's chord
  at the first sync boundary, `k = 1`, `t = Δ_sync`, `tol` the parted mark, 0.1; *was:* "at the first boundary"), so its predicted ratio is `ln(tol/δ₃₂)/ln(tol/δ₆₄)`. The gate's
  statistic is the median, over all 256 starts, of each start's measured ratio `t_part(f32)/t_part(f64)` divided by
  its predicted ratio, compared with 1, never with `ln eps₃₂ / ln eps₆₄ ≈ 0.44`. Never read off one trajectory. A
  start a pair of which has not parted by the horizon `T` is censored: that pair's `t_part` is taken as `T`, the
  start's ratio is a bound, it stays in the median over all 256, and the count of censored starts is reported; the
  gate is valid only if fewer than half of the 256 are censored (R-632, closing RQ-575: Q1 (a), Q2 (ii)). *4 Nov 2026
  (R-703, closing RQ-655):* with neither pair parted the ratio bounds nothing, so such a start reads "unresolved" in the report, counted apart from the one-sided bounds, and stays in the median. The
  tolerance on the median's distance from 1 is a calibration for the gate (REQ-VAL-199). It tests the parting ratio, not
  outcome statistics. Its median's 95% rank interval over 256 is ranks 112 to 145, the quantiles 0.44 to 0.57, and c bounds
  of one direction move the affected end out by c ranks, unbounded at 112 or more; for scale, a KS at 5% over 256 has critical
  distance 0.12, so differences of a few percent are out of its sight (R-661; re-sizing was RQ-647, and R-669 keeps 256). *Was (R-600):* "the
  median measured `t_part(f32)/t_part(f64)` compared with the predicted one, never with `ln eps₃₂ / ln eps₆₄ ≈ 0.44`.
  Never read off one trajectory. The tolerance is a calibration for the gate (REQ-VAL-199). How a start whose pair
  has not parted by the horizon enters the median, and which statistic compares the measured with the predicted
  ratios, are RQ-575." *Was:* "over ≥ 256 chaotic ICs, the median
  `t_part(f32)/t_part(f64)` near `ln eps₃₂ / ln eps₆₄ ≈ 0.44`. … Its expected value and tolerance are RQ-557 and
  REQ-VAL-199."
- **agreement_wording**: the same fate latched after parting reads "not evidence". Mutation: drop the before/after
  check and it reads "settled": fails.
- **self_check_unreliable**: with Δ = 0.1, a chord series whose two marks are one boundary apart (a measured gap of
  0.1) at λ = 0.7, where `ln(100)/λ ≈ 6.6` is expected, reads "unreliable" (the noise floor or saturation). Control:
  the same gap at λ = 46, where `ln(100)/λ ≈ 0.1` is expected, reads its times, not "unreliable". *Fails if* the
  self-check is absent, or keyed the wrong way round on λ. *Was:* "a chord series whose two marks are one boundary
  apart at a large FTLE reads "unreliable". *Fails if* the self-check is absent." (backwards: at a large FTLE that gap
  is the expected one; physics review 5627073272 of PR #283, F1).
- **precision_view's dispatch count** (REQ-GUI-369; perf review 5627960807 of PR #283, P2; applied per R-369): a pin
  starts exactly two f32 traces and two `computeIC` runs; a playhead move, a mark edit, expand or collapse, and
  re-showing start none; a new pin or an unpin cancels by generation counter. *Fails if* the panel re-runs per frame
  or on a mark edit.
- **precision-runs-frame** (Mac benchmark, R-186; P2, Q3): over the fixed suite's `pan-nearfield`, with a pin
  re-issued so four runs are in flight throughout, frame p50/p95/p99/max and `frac_frames_over_41.7ms` equal the
  no-pin baseline within noise, at `T = 50` and `T = 200`. *Fails if* the runs take frame time, the f64 runs leave the
  inspector worker, or no runs are in flight at the window's end.
- **trace_chunked** (REQ-TOOL-127; P1, Q2): at `T = 200` every dispatch is at or under the chunk planner's bound (a
  bound under `T/2` in the test) and the count is ⌈steps / bound⌉, the series bitwise the same at two bounds. *Fails
  if* it is one dispatch to `T`, or a fixed two-way split.
- **atlas_unchanged**: the atlas frame is bitwise the same with the viewer's runs on and off. *Fails if* the viewer
  writes to the atlas's colours or stains.
