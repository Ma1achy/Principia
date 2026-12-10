# REQ-VAL-055: `δ_dep`, the closure's departure threshold, measured (delta-dep --propose)

The chord `|n̂(t) − n̂(0)|` after each completed macro-step, through the wrapper (Yoshida4, `drift::sim_key` at the fixture's horizon, `r_coll = 0`), at f32 and f64. `validation::measure::delta_dep` states the populations and the rule: `δ_dep = √(below_max · above_min)`, two significant figures, written before the run.

## Below: the figure-eight's first return

The least chord over `[P_s/2, 3P_s/2]`, the samples around the first return at `P_s`, `P_s = 7.425443` the shape period (half the orbit's, 14.850886).

| width | dt_macro | first-return chord | at t | greatest step change |
|---|---|---|---|---|
| f32 | 1.0000e-3 | 3.729e-4 | 7.4250 | 9.384e-4 |
| f64 | 1.0000e-3 | 4.155e-4 | 7.4250 | 9.382e-4 |
| f32 | 3.0518e-3 | 3.948e-4 | 7.4250 | 2.863e-3 |
| f64 | 3.0518e-3 | 3.779e-4 | 7.4250 | 2.863e-3 |

## Above: the generic fixtures' greatest chord

| fixture | width | dt_macro | steps / horizon | greatest chord | greatest step change |
|---|---|---|---|---|---|
| Burrau | f32 | 1.0000e-3 | 50000 / 50000 | 2.0000 | 5.250e-2 |
| Burrau | f64 | 1.0000e-3 | 50000 / 50000 | 1.9947 | 2.440e-1 |
| (5, 12, 13) at rest | f32 | 1.0000e-3 | 50000 / 50000 | 1.9995 | 2.725e-2 |
| (5, 12, 13) at rest | f64 | 1.0000e-3 | 50000 / 50000 | 1.9998 | 3.089e-2 |
| (15, 8, 17) at rest | f32 | 1.0000e-3 | 50000 / 50000 | 1.8922 | 1.088e-1 |
| (15, 8, 17) at rest | f64 | 1.0000e-3 | 50000 / 50000 | 1.8964 | 1.052e-1 |
| (7, 24, 25) at rest | f32 | 1.0000e-3 | 50000 / 50000 | 1.8523 | 5.163e-2 |
| (7, 24, 25) at rest | f64 | 1.0000e-3 | 50000 / 50000 | 1.8520 | 9.751e-2 |
| (21, 20, 29) at rest | f32 | 1.0000e-3 | 50000 / 50000 | 1.5167 | 9.698e-3 |
| (21, 20, 29) at rest | f64 | 1.0000e-3 | 50000 / 50000 | 1.5167 | 9.698e-3 |
| (9, 40, 41) at rest | f32 | 1.0000e-3 | 50000 / 50000 | 1.9484 | 1.291e0 |
| (9, 40, 41) at rest | f64 | 1.0000e-3 | 50000 / 50000 | 1.9878 | 1.245e0 |
| close-encounter hierarchy (test 7) | f32 | 1.0000e-3 | 50000 / 50000 | 1.9264 | 4.714e-3 |
| close-encounter hierarchy (test 7) | f64 | 1.0000e-3 | 50000 / 50000 | 1.9264 | 4.714e-3 |
| figure-eight | f32 | 1.0000e-3 | 50000 / 50000 | 1.8765 | 9.384e-4 |
| figure-eight | f64 | 1.0000e-3 | 50000 / 50000 | 1.8765 | 9.382e-4 |

## Beside: the relative equilibria and the Kepler-embedded triple (in neither population)

The Lagrange orbits' shapes are fixed points in exact arithmetic: at f64 their chords stay near zero. Equal masses and (0.5, 0.3, 0.2) are linearly unstable (Routh), so at f32 rounding seeds the growth: the equal-mass chord passes `δ_dep` within the horizon and departs, and (0.5, 0.3, 0.2)'s, on the same growth, is below it at the horizon, so whether it departs depends on the horizon. (0.98, 0.01, 0.01) is stable. The Kepler-embedded triple is a real moving orbit, the same chord at f32 and f64: its excursion is below `δ_dep`, so it never departs and its closure registers stay unset.

| fixture | width | dt_macro | steps / horizon | greatest chord |
|---|---|---|---|---|
| Lagrange, equal masses | f32 | 1.0000e-3 | 30000 / 30000 | 3.289e-2 |
| Lagrange, equal masses | f64 | 1.0000e-3 | 30000 / 30000 | 1.207e-10 |
| Lagrange, (0.5, 0.3, 0.2) | f32 | 1.0000e-3 | 30000 / 30000 | 1.433e-2 |
| Lagrange, (0.5, 0.3, 0.2) | f64 | 1.0000e-3 | 30000 / 30000 | 2.035e-11 |
| Lagrange, (0.98, 0.01, 0.01) | f32 | 1.0000e-3 | 30000 / 30000 | 3.344e-6 |
| Lagrange, (0.98, 0.01, 0.01) | f64 | 1.0000e-3 | 30000 / 30000 | 2.128e-14 |
| Kepler-embedded | f32 | 1.0000e-3 | 50000 / 50000 | 6.746e-3 |
| Kepler-embedded | f64 | 1.0000e-3 | 50000 / 50000 | 6.746e-3 |

## Failed runs

None: every run is finite and full-length.

## The closure the rule stores

The criterion, written before the run: `δ_dep` still separates the figure-eight from the generic runs where the figure-eight's greatest `closure_min` over its runs below is below `δ_dep` and the least `closure_min` of every generic fixture's run that turned back (the figure-eight's own run excepted) is above it. `+∞` is the unset value: the shape departed and never turned back, or never departed.

| run | width | dt_macro | departed | closure_min | closure_step |
|---|---|---|---|---|---|
| figure-eight, horizon 50000 steps | f32 | 1.0000e-3 | true | 5.5658e-5 | 22276 |
| figure-eight, horizon 50000 steps | f64 | 1.0000e-3 | true | 1.0729e-4 | 14851 |
| figure-eight, horizon 65535 steps | f32 | 3.0518e-3 | true | 1.0272e-4 | 36498 |
| figure-eight, horizon 65535 steps | f64 | 3.0518e-3 | true | 5.8248e-5 | 36497 |
| Burrau | f32 | 1.0000e-3 | true | 9.6927e-2 | 2363 |
| Burrau | f64 | 1.0000e-3 | true | 9.7351e-2 | 2362 |
| (5, 12, 13) at rest | f32 | 1.0000e-3 | true | 1.7836e0 | 49998 |
| (5, 12, 13) at rest | f64 | 1.0000e-3 | true | 1.7845e0 | 50000 |
| (15, 8, 17) at rest | f32 | 1.0000e-3 | true | 1.7307e0 | 49994 |
| (15, 8, 17) at rest | f64 | 1.0000e-3 | true | 1.7307e0 | 50000 |
| (7, 24, 25) at rest | f32 | 1.0000e-3 | true | 2.2597e-2 | 877 |
| (7, 24, 25) at rest | f64 | 1.0000e-3 | true | 2.1533e-2 | 870 |
| (21, 20, 29) at rest | f32 | 1.0000e-3 | true | 6.4264e-1 | 2554 |
| (21, 20, 29) at rest | f64 | 1.0000e-3 | true | 6.4263e-1 | 2554 |
| (9, 40, 41) at rest | f32 | 1.0000e-3 | true | 1.8856e0 | 49974 |
| (9, 40, 41) at rest | f64 | 1.0000e-3 | true | 1.8856e0 | 50000 |
| close-encounter hierarchy (test 7) | f32 | 1.0000e-3 | true | 1.1739e-1 | 24828 |
| close-encounter hierarchy (test 7) | f64 | 1.0000e-3 | true | 1.1742e-1 | 24827 |
| figure-eight | f32 | 1.0000e-3 | true | 5.5658e-5 | 22276 |
| figure-eight | f64 | 1.0000e-3 | true | 1.0729e-4 | 14851 |
| Lagrange, equal masses | f32 | 1.0000e-3 | true | inf | 0 |
| Lagrange, equal masses | f64 | 1.0000e-3 | false | inf | 0 |
| Lagrange, (0.5, 0.3, 0.2) | f32 | 1.0000e-3 | false | inf | 0 |
| Lagrange, (0.5, 0.3, 0.2) | f64 | 1.0000e-3 | false | inf | 0 |
| Lagrange, (0.98, 0.01, 0.01) | f32 | 1.0000e-3 | false | inf | 0 |
| Lagrange, (0.98, 0.01, 0.01) | f64 | 1.0000e-3 | false | inf | 0 |
| Kepler-embedded | f32 | 1.0000e-3 | false | inf | 0 |
| Kepler-embedded | f64 | 1.0000e-3 | false | inf | 0 |

The figure-eight's greatest `closure_min`: 1.0729e-4. The generic runs' least `closure_min`: 2.1533e-2. With `δ_dep` = 0.025, the figure-eight's greatest is below it and the generic runs' least is not above it.

## The gap

Below: 4 values in [3.729e-4, 4.155e-4]. Above: 16 values in [1.5167, 2.0000].

**Proposed:** `δ_dep = 0.025`, the geometric middle of the gap (4.155e-4, 1.5167), rounded to two significant figures: 1.78 decades above the largest first return and 1.78 below the smallest generic excursion. The register holds 0.025.

## Record

- The first run of `--propose` took the first return from the samples over `[P_s/4, 3P_s/4]`, a window that misses the
  return at `P_s` (a coding slip in the window, not the rule): it read 1.507 there, inside no gap. The window was
  corrected to `[P_s/2, 3P_s/2]` before any value went into the register; the rule (the geometric middle, two
  significant figures) is unchanged.
- `δ_dep` is provisional until the M3 gate (`cargo xtask gate-provisional --milestone M3` lists it); the human
  confirms it there (R-427). It is not hashed into the schema version: it decides which value `closure_min`,
  `closure_step` and the departed bit take, not what their bits mean.
- Generated by `cargo xtask gate delta-dep --propose` (TASK-M3-11); `cargo xtask gate delta-dep` runs the controls.
