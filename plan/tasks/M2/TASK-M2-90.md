# TASK-M2-90 — The blend chart: the state blend, nested blends, both ends navigated, the ends exact, a signed fold indicator defined

- **Milestone:** M2
- **Depends on:** TASK-M2-61
- **Reviewers:** code, qa, physics
- **Pitfalls:** none
- **Size:** one task: the plans give no natural split; size is judged by the reviewers alone, with no split for a mutant count.

## Goal
A blend is a chart: the state blend of two charts at a share `s`, its default path per block the shortest in each block's natural geometry, the mass block blending the logs of the mass ratios. A morph frame is a chart and every chart feature works on it, area statistics the one exception.

## References
- `docs/design/principia_chart_composition.md` § "17.2 The mechanism"
- `docs/design/principia_chart_composition.md` § "17.4 `s = 0` and `s = 1`"
- `docs/design/principia_chart_composition.md` § "17.6 Per-axis and pair-map morphs"
- `docs/design/principia_chart_composition.md` § "17.11 Honesty"

## Deliverables
- The blend chart in `crates/engine`: the state blend; a blend's end may be a blend; pan, zoom and rotate on a blend reach both ends; `s = 0` and `s = 1` selected exactly.
- The blend's f64 forward map and decode, exposed to TASK-M2-99 (placement) and to `computeIC` (TASK-M8-09).
- The signed fold indicator's definition, written into the composition design § 17.11 under physics review.
- The report of the held-`E*` miss mid-morph.

## Acceptance tests
- `cargo test -p engine blend_chart` — the ends bitwise (G4); a blend nests (a blend's end may be a blend); pan, zoom and rotate on a blend reach both ends; the blend's f64 forward map and decode are exposed; a fixture whose path crosses a binary-collision point of the shape sphere has the outcome a collision at `t = 0` on every pixel with two bodies within `r_coll`, a small disc of them, recorded with the pair and the least separation, never a blank and never `decode_failed`; a fixture whose path takes `M₀₁` below `ε_M01` between two valid ends, in three arms, of which arms (1) and (2) are checked here and arm (3) (both ends saturated pixels whose saturated states differ in `m₁/m₀`) is TASK-M2-103's (saturate in the CPU evaluator), which builds the saturated pixels it blends; on a chart that sets its masses directly (the edge-reaching simplex link): arm (1), the physics review's first example, end A `μ = (−L, 0)` and end B `μ = (L, L)` in `μ_k = ln(m_k/m₀)` with `L > 24.4`, so that at `s = ½` `μ = (0, L/2)` and `M₀₁ = 2/(2 + e^{L/2}) < 10⁻⁵`; arm (2), at the band with modest ratios, end A ∝ `(1, 0.01, 10⁵)` and end B ∝ `(0.01, 1, 10⁵)` in `(m₀, m₁, m₂)`, both with `M₀₁ = 1.01·10⁻⁵`, whose midpoint ∝ `(0.1, 0.1, 10⁵)` has `M₀₁ = 2·10⁻⁶`. On each of arms (1) and (2) both ends are valid, and at the midpoint the plain blend's masses raise `M01_TINY` while the pixel shows the hold of the Notes: untagged, flagged `m01_held`, never NaN, never dropped and never blank; controls: on arm (1) the same pair with `L` small enough that `M₀₁` stays at or above `ε_M01` for every `s` raises no tag; on arm (2) two controls: the same ends with equal `m₁/m₀` (`q = 1`, for which `g` is constant along the path in exact arithmetic) raise no tag, and, keeping the path, the same ratios with the light pair lifted, ends ∝ `(1, 0.01, 10⁴)` and `(0.01, 1, 10⁴)`, `M₀₁ = 1.01·10⁻⁴` at the ends and its least value on the path `2.0·10⁻⁵` at the midpoint, raise no tag at any `s`. Measurement, reported, labelled, not a gate (mid-morph frames never claim held values): the held-`E*` miss mid-morph (composition § 17.6's 0.054 median), its subject this task's own blend (the miss is the state blend's own).
- Definition: composition § 17.11 states the signed fold indicator on a blend chart; the physics reviewer approved it.

## Notes
- Acceptance follows the chart re-plan (`plan/charts/m2-chart-system-replan.md`), with the addition's note that this task exposes its forward map and decode and the collision fixture. The plan documents are under `plan/charts/`; the lines above carry what they say.
- The † edge to TASK-M2-61 (the chart-path object) is kept: the blend is of that object's maps and windows, and its ends are selected exactly, which TASK-M2-61 closes.
- The plan's item 11 covers this task and TASK-M2-65 (paths under a lock): G8, G9 and the owner's lock-with-morphs test are TASK-M2-65's, which depends on this task.
- The held-`E*` measurement stays here as written: § 17.6 gives the 0.054 median as the miss of "a chart-level blend", which is the state blend; the arm that holds `E*` is one of the arms offered as maps, not morphs.
- This task builds the default path per block; another path is allowed, not built now and not designed out. No area statistic is admitted on a mid-morph frame.
- The re-plan's open item O5 is this task's implementer's: the lifted-blend check, the jump between neighbouring pixels at mid-morph, lifted against per-pixel shortest arc (prototype: 3.14 rad against 0.002, a prototype figure and no threshold). O4 and O6 read the folded share by the signed fold indicator.
- The collision fixture is a small disc of pixels, everything within `r_coll`, a collision at `t = 0`; the antipodal case `n̂_B = −n̂_A` is § 17.2's declared tie.
- A blank can open mid-path, so the `M01_TINY` fixture exists. Masses blend linearly in `μ_k = ln(m_k/m₀)`, so `M₀₁ = g/(1 + g)` with `g(s) = e^{−μ₂(s)} + e^{μ₁(s) − μ₂(s)}` is convex in `s` and can dip below both ends; latent-link ends cannot reach it (`|μ| ≤ 5`).
- The `M01_TINY` fixture has arms beside the `L > 24.4` example, which is right but not the typical case. With `r_k = m_k/m₂` and `g = r₀ + r₁`, two ends on or just outside the band's edge, `g = g*`, whose light pair has the ratios `q` and `1/q`, give `g(½) = g*·2√q/(1 + q)`, below `g*` for every `q ≠ 1`: no extreme mass is needed, and saturated ends reach it, since a saturated end blends its saturated state, which sits on the band's edge. Arm (2) is the pair ∝ `(1, 0.01, 10⁵)` and ∝ `(0.01, 1, 10⁵)`; arm (3) has both ends saturated with different `m₁/m₀`. Each arm asserts the tag and that both ends are valid. Arm (2)'s controls are the `q = 1` pair and the same ratios with the light pair lifted, which never dips below `2.0·10⁻⁵`.
- Arm (3) of the `M01_TINY` fixture is TASK-M2-103's: it blends saturated pixels that TASK-M2-103 (saturate in the CPU evaluator) builds, and TASK-M2-103 stands on this task through TASK-M2-66 and TASK-M2-65, so this task merges before those pixels exist and an edge from this task would make a dependency cycle. This task keeps arms (1) and (2) with their controls. The qualifier "on a chart that sets its masses directly (the edge-reaching simplex link)" covers arms (1) and (2) here and arm (3) in TASK-M2-103's line.
- The interior pixel of arms (1) and (2) saturates and is never blank: the blended `m₁ : m₀` kept and the light pair lifted to the allowed minimum, the rest of the blend unchanged, continuous in `s` and equal to the plain blend where the dip begins and ends. This task builds the hold in the blend and `blend_chart`'s arms assert it where they assert the tag; how the lifted state sits against the guard is this task's definition, under physics review.
