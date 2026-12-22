# Principia — trajectory viewing (hover trace + click inspector)

*Supersedes the render-contract Part 7 hover mechanics and the earlier inspector-surface draft's tiering. One rule underneath both features: **hover or click integrates that IC on the CPU (f64, `computeIC`); the two features differ only in what you project the trajectory onto and where you draw it.** No tiering, no block-span analysis — a single three-body trajectory is cheap, CPU-side, and off the GPU survey's back. Under lockstep (temporal note, ratified) `SimState` holds no trajectory at all — only live state — so the CPU integration was always the only honest source for a trace.*

---

## 1. The single mechanism

```
on hover / click over pixel →
    uv  = flip_y(pointer_to_uv(event))       // Y-up convention: v = 1 − event.y/H
    IC  = decode(chart, uv, simKey)          // the CPU decode
    traj = computeIC(chart, uv, simKey)      // one f64 integration, full state r(t), p(t)
    project(traj) and draw
```

**Picking honours the single Y-flip (coordinate note).** Pointer events are Y-down top-left; they must be flipped to the post-flip Y-up UV *the same way the render does* before decoding — else the classic wrong-subsystem bug (clicking the top of the screen inspects the bottom of the manifold). The picking cross-check debug view (debug plan §F) certifies this path agrees with the render flip.

`computeIC` is the Precision-ring path already built for parity and used by nothing new here — trajectory viewing is its third consumer. Because it returns the **full state** at every step, it supports **any** projection: onto the current chart's tilted plane, onto the shape sphere, into real space. That is why there is no case analysis — the full state can be projected any way; the survey's `SimState` (live state only, no history under lockstep) never could.

Responsiveness: cancel-on-move by generation counter, as everywhere.

> **SUPERSEDED — see `principia_scratchpad_pointer_channels.md` §3.** "One integration per settled
> hover" was too conservative. Measured: one trajectory is **6.1 ms on a single core at `t = 50`,
> 1.6 ms at `t = 13`** — it fits inside a 60 fps frame and can run *per frame during motion*, not
> only on settle. The budget exists for the **tail** (`total_substeps` is bimodal, ~100× p1→p99), not
> the average: give the hover a **step budget**, and if it exhausts it, **report what it got and mark
> it incomplete** rather than reducing quality. Dwell releases the bound. Same degrade-during-motion,
> converge-on-rest pattern as the coarse-ancestor fill.

There is also a **third consumer of the same integration: sonification** — `θ(t), φ(t)` → spectrum →
audible range. The trace and the sound are the *same measurement*: the loop drawn on the shape sphere
IS `θ(t), φ(t)`, and the sound is its spectrum. Measured, figure-eight vs chaotic: **spectral entropy
0.076 vs 0.177**, one line with harmonics against four comparable peaks. They fail complementarily —
a dense winding is visual mush and a clear high note. Scratchpad §2, §4. The sound is designed in
`principia_listen.md` (R-540), whose default signal adds the triangle's rotation `ψ` to `θ(t), φ(t)` (RQ-451) and whose
entropy is over its own spectrum (RQ-453); the measurement above is of `θ(t)`'s, and stays its anchor; Listen's entropy
has its own anchors (R-555 rules both entries, (a) and (c)). It runs in the dedicated inspector worker (separate from the render-loop worker — caching Part 6a, render Part 7); it never blocks the GPU survey, the frame loop, or the main thread.

---

## 2. Two features = two projections of the one trajectory

| | **Hover trace** | **Click inspector** |
|---|---|---|
| Where drawn | **overlaid on the survey** you're already viewing | a **separate multi-panel surface** |
| Projected onto | the **current chart's own `(q₁, q₂)` plane** | **absolute** shape sphere + real space |
| Answers | "how does this IC move *through the space I'm currently viewing*" | "what *is* this trajectory" (shape + real, in absolute terms) |
| Weight | light — one overlay | heavier — three linked panels |
| Trigger | hover (transient) | click (persistent until closed) |

Same integration; different lens. They're complementary, not redundant.

---

## 3. Hover trace — projection onto the current (tilted, sliced) plane

The trace at each step is the trajectory state projected onto the chart's **actual basis vectors**:

```
trace_x(t) = project(state(t), q₁)        trace_y(t) = project(state(t), q₂)
```

— i.e. run the state through the chart's forward map and read where it lands in the `(q₁, q₂)` plane. **Coordinate-free in the way that matters:** it never asks whether `q₁` is "pure θ" or "0.6·θ + 0.8·mass" — it projects onto the vector, whatever tilting made it. "Combination of axes" is the *general* case; a single clean axis is the degenerate one.

Two behaviours follow, and both are diagnostic value that exists *because* the axes are combinations:

- **Tilt deforms the trace, live.** Rotate a conserved direction (`E`, `L_z`) toward a live one and the trace goes from a **dot** (conserved axis, no motion) → a **line** → a **curve**, as the live component's share grows. The trace's motion along a tilted axis is a direct visual readout of *how much of a live direction is mixed into that axis*. A conserved component contributes exactly zero; the live component contributes its projection. (This is why the projection must be onto the real `q`, never onto "the axis's dominant named coordinate" — the shortcut would freeze a trace that should move.)
- **Slice repositions the trace, live.** Slicing moves `z₀` (the plane's *position* in the hidden dimensions) without changing its orientation — so the same IC's trace shifts as you slice, because you're projecting onto the same plane anchored at a different offset. Tilt changes the plane's orientation; slice changes its position; the trace responds to both.

Works in **any** chart, any tilt, any slice — uniformly, because the full CPU state supports the projection regardless.

*11 Nov 2026 (R-944, R-947).* A mid-morph frame is a chart and its hover trace is drawn. Its IC is the blend's decoded
state at the hovered pixel. There is no `(q₁, q₂)` plane to project onto, so the projection is the nearest-point
placement of `principia_lines.md` §8 and `principia_chart_composition.md` § 10.6. The diagnostic readings above (a
conserved axis showing a dot, a tilt deforming the trace) are properties of an end chart's own axes; mid-morph the dual
ruler (R-940) carries each end's reading. At an unfolded chart's fold and past a clamped or saturated edge the trace
follows R-948 (`principia_lines.md` §8, "At the new edges").

**Drawn by the line system (R-476).** The trace's drawing, the hover, pinned and kept traces with their style and
fade (the proxy where the chart defines one, else none, R-509), is the line system's (`principia_lines.md` §8): its integration is unchanged (`computeIC`, §6), and the same
`Trace` and renderer serve the inspector's views (§4), nothing in them specific to the slice view (R-476, L3).

**Where a trace can leave, and mixed axes (R-538 TF1, TF2).** The projection is per shown axis: hidden coordinates
never make a trace leave, they are the fade; it leaves only where a coordinate entering a shown axis with non-zero
weight has no value (±∞ from a saturated link, NaN, a bounded axis's inverse outside its domain), so on the shape
sphere, the mass simplex or a physical axis it never leaves. Before the mix each sample's chart parameters are taken
on the branch nearest the previous sample's (θ ± 2π; over a pole θ + π with φ reflected), every coordinate read in the
frame the chart's own parameters are defined in; the trace never reuses lookup and lock's whole-state validation
(`principia_inverse_encode_contract.md` Part 6). `principia_lines.md` §8 has the table.

---

## 4. Click inspector — the three-panel absolute surface

Opens on click; shows the **same trajectory three ways at once**, linked by one time cursor. Absolute coordinates (shape + real), not the current chart's axes — the complement to hover.

| Panel | Shows | Source | Comparison? |
|---|---|---|---|
| **3D shape sphere** (rotatable) | `n(t)` polyline on S², landmarks (3 BC equatorial, Lagrange poles) | `computeIC` trajectory → shape | **yes** (§5) |
| **2D UV unwrap** | same `n(t)`, equirect (θ, φ): θ azimuth horizontal, φ polar vertical (R-14) | same | **yes** (§5) |
| **Real space** | the three bodies in the plane, `r_i(t)` | `computeIC` trajectory, and the f32 dispatch's `r_i(t)` (R-574) | **yes** (§5, R-574) |
| **Scalar readout** | `t_end_step`, `state`, escaper, `d_min`, drifts @ cursor | `SimState` + `computeIC` | classification-level (§5) |

**Where each panel lives (R-65).** The click inspector's panels are hosted in the **Inspector window**
(`principia_render_gui_spec.md` §G8), which absorbs the standalone IC Inspector, and in **Explore's Trajectory side panel**
(§G2):

| Panel | Inspector window | Explore's Trajectory panel |
|---|---|---|
| 3D shape sphere / 2D UV unwrap | pane 2, one pane toggled "sphere / unwrapped" (it can also show the canonical bodies) | beside real space, the same toggle |
| Real space | pane 3 | beside the sphere |
| Scalar readout | the readout row (latent `z`, `α, β`, masses, `E · L_z`, outcome, F₂ word, round trip, gauge) | the summary line and the readouts (F₂ word, substeps, min separation, `\|ΔE/E\|`) |
| *the IC itself, editable* | pane 1 (from the absorbed IC Inspector) | — |

The 3D sphere and the 2D unwrap now share one pane and are toggled; they stay in the same config-space frame, so they still
agree. **Both draw the signed `n(t)` over the whole sphere (R-544)**, as Listen does: a trajectory crosses the equator at every
syzygy and its path carries on into the other half, never folded or bounced at the equator. The canonical bodies that pane 2 can
show stay a view of the bodies and never fold the path. In the Inspector window the sphere is also the initial-condition
constructor's (render_gui_spec §G8): every point of both halves reachable, the mirror twin a faint marker at `(θ, π − φ)`.
The sphere turns slowly, with visible axes, and can be stopped ("turn").

- **Real space shows the f32 run beside the f64 (R-574).** The one-pixel f32 dispatch writes `r_i(t)` as well as `n(t)`, so real space draws the f64 run solid and the f32 run dashed, and the separation plot reads their real-space separation over the hyperradius (`principia_honesty_precision.md` §3.3). *Was (before R-574):* "**Real space is CPU-f64 intuition sugar** — "see what this IC looks like", no comparison claimed. There is no GPU real-space trajectory to compare against (the survey never produced one), and that's fine — visualisation, not parity." The table's Real space row reads the same way; its *was:* "**no** — CPU-f64 sugar".
- **Config-space frame (both sphere panels).** Both feed `sph_uv` in the config-space frame (two-rotations rule). The 3D orbit control rotates the **camera, not the data** — so the 3D view and the 2D unwrap always agree. Landmarks fixed in the same frame.
- **Linked brushing.** One `ViewUI.t_cursor` shared across panels: scrub in one → all highlight the same instant; hover a sphere point → real space jumps to that configuration. Pure `ViewUI` state, no engine involvement. This is what makes three panels one instrument. The inspector's cursor is independent of the survey's global playhead (it examines one frozen IC).

---

## 5. What is honestly comparable (click inspector)

The one comparison worth drawing — and the reason it's honest — is on the shape sphere, because it's the only place the GPU and CPU both produced the same quantity.

- **Four runs, two marks and the trust line.** The comparison is `principia_honesty_precision.md`'s, on by default in the Inspector and, in the Trajectory panel, on for a pinned or kept trajectory and off while following the cursor. Four runs of the clicked IC (f32 on the GPU as below, f64 by `computeIC`, and each nudged by one ulp per component); the shape-sphere chord between them, read at the sync boundaries, with two marks, "faithful until" at 10⁻³ and "parted at" at 0.1, both shown and editable; the fates side by side; and the trust line about the atlas pixel. The shape sphere is **bounded**, so this is cleaner than a real-space comparison: escaping real-space paths both shoot to infinity and swamp the signal, whereas on S² the shape trajectories stay compact and genuinely separate. Coincident → agreement; peeling apart → divergence.
- **The f32 trace, defined** (`engine::inspector::gpu_trace`, `engine::inspector::traces`).
  - *Dispatch form.* The survey's own march entry over one slot, the lane that coloured the pixel; no trace kernel exists. The chart is decoded at f64 on the host and narrowed once, as for an atlas pixel.
  - *Bound.* A dispatch takes one sync interval and returns, so none runs to the horizon and frames go between them. The step count is tested only at landings, so no dispatch ends inside an interval and nothing is resumed there: the longest dispatch is one interval at its step cap, in the calibrated chunk's own units. The trace takes as many dispatches as it has landings. Don't use the atlas's longer chunk: the slot keeps the last landing alone. Where both stop, the state is the same to the bit.
  - *Buffers.* None of its own. After each dispatch the slot's mark is read back: the landing's index `k`, `r_i` and `p_i` at f32. The host widens them exactly and forms `n` from `r_i` and the masses at f64, so `n(t)` and `r_i(t)` are host series with one entry a landing, the start at `k = 0`.
  - *Shared times.* Landing `k` is at `t = k·Δ_sync` in both runs. A chord is read only at landings both reached; nothing is interpolated.
  - *The one-ulp nudge.* Applied on the host to the narrowed decode, so after it and before the dispatch: each of the twelve components of `r` and `p` moves to the next larger f32, the masses not at all. The step skips the subnormals: a zero, or a subnormal of either sign, moves to the least normal f32, and the least negative normal to zero. A device that flushes subnormals would read the least subnormal as zero, and a start at rest would keep all six momenta un-nudged. The step's own rounding can still erase the nudge: the twin is then its run bit for bit, and its agreement says nothing about the pixel's horizon.
  - *Divergence criterion.* The first landing whose chord is past "faithful until" (10⁻³) ends the agreement; the first past "parted at" (0.1) is the divergence time. The separation's growth is reported beside it, as the mass-weighted distance over the f64 configuration's hyperradius, and as the mean exponential rate between the two marks. The rate estimates the local Lyapunov rate over that stretch alone.
  - *The f64 trace beside it* is the same occupant, coefficients and step rule at f64, or, for a near-collision, the adaptive RK45 reference; against RK45 the parting mixes method with precision and is not f32's alone.
  - *Past the f32 horizon* the CPU/GPU cross-check does not apply (`principia_dd_predictability_horizon.md` §4.1): it says so rather than reporting the parting as a disagreement.
- **Classification agreement.** Both report outcome class / escaper / `t_end`. In regular regions, agreement certifies the pipeline (disagreement = a real bug). Near a boundary, outcome disagreement is the honest signal that *that pixel's fate is genuinely uncertain* (the two-floor "numerically suspect" story).

**The reading: slightly more trustworthy, not more correct.** In regular regions the CPU integration agrees with the map and certifies it. In chaotic regions CPU (f64) and GPU (f32) diverge exponentially — as any two numerical integrations of a chaotic system must — and neither is the true path; the divergence measures local unpredictability. The inspector certifies the tool where the physics is predictable and reveals the unpredictability where it isn't.

**Footnote (tool + paper), honest form:** *The click inspector integrates each trajectory independently on the CPU in double precision. Where regular, this agrees with the map to high accuracy; where chaotic, the CPU (f64) and GPU (f32) trajectories diverge exponentially — as any two numerical integrations of a chaotic system must — and neither is the "true" path. The divergence is itself a measure of local unpredictability.* (Not "more accurate, minor differences" — that falsely privileges the inspector.)

---

## 6. Placement

- **No new sim machinery.** Both features compose `computeIC` (Precision ring / parity) + the chart projection (hover) or the shape-sphere widget + equirect + real-space draw (click).
- **GUI/state:** both are `ViewUI` surfaces reading the engine only via `computeIC(chart, uv, simKey)`; the engine never knows they exist. Hover overlay + inspector panels + `t_cursor` are all `ViewUI`.
- **Hosts (R-65):** the Inspector window (render_gui_spec §G8) and Explore's Trajectory side panel (§G2). The standalone IC Inspector tool is absorbed into the Inspector window; its HTML stays in `docs/gui/reference/` as prior art.
- **Supersedes** render-contract Part 7's hover tiering table and the earlier inspector draft's block-span tiering — replaced by "always integrate the IC on CPU, project, draw."

---

*One integration, two lenses. Hover projects it onto the plane you're looking through — tilt deforms it, slice repositions it. Click projects it onto absolute shape and real space, three panels, one cursor. Four runs of the clicked point say where its precision runs out, on the sphere and in real space (R-574). Always CPU, no tiers — a single trajectory was never worth optimising.* *(Was, before R-574: "Real space is sugar; the shape divergence is the honest comparison.")*
