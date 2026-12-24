# Principia — the line system: contours and traces

**Adopted by R-476 (20 Oct 2026, the human's L1: "Build the line system as specified in `principia_lines.md`").**
This document is part of the corpus from R-476 on: where it says "proposed", the proposal is what is built, except
where R-476 or a later ruling says otherwise, and its §11's six open questions are RQ-377, ruled by R-509 (§11).
*Was:* "and its §11's six open questions are not ruled: they are RQ-377, and what is built meanwhile is RQ-377's." Its §3's `Trace` and §8 are amended by R-538 (the trace's markers and icon
sets, syzygies, off-screen pinning, repeats and not-a-system handling, and the trace's defaults). It is read with `decisions.md` § R-469 to R-477 (charts never leave the manifold,
blank non-systems, warped energy axes, tilt on every chart, the two tilt maps, save view as chart), which its §10
anticipates. Its mock-ups are in `docs/gui/reference/lines/`: `images/` (every picture of the "Principia Lines"
canvas, rendered from real data) and `canvas/` (the canvas's artboards, `.dc.html`, and its index `canvas.json`; they
reference the images as uploaded assets, `/_blob/<id>`, so read them for layout and controls with `images/`
alongside). The bundle's Python scripts and its 737 KB background (`outcome_map_preset_shape_h1_n384.bin`, §13) are
not kept: `docs/gui/reference/` holds mock-ups only, and what made them is described in §13. Like every reference
there, the mock-ups are transcribed, not copied (render_gui_spec §G13); what is mock is listed in §13.

*Design proposal, 20 Oct 2026, for review. Not a ruling. Mock-ups: the "Principia Lines" canvas. Revised the same day:
dash-dot, label position and offset, trace colours, direction arrows, trace animation, and axes (§8b).* *(Its status
as delivered; R-476 adopts it, above.)*

---

## 1. What it is

A single, generic system for drawing styled lines over the figure. It has two consumers from the start:

- **Contours**: user-defined, of any quantity or combination of quantities, at any levels.
- **Traces**: the hover trace, the pinned orbit and kept orbits (`principia_trajectory_viewing.md` §3), drawn as the
  trajectory's path through the manifold, projected onto the current chart.

Both are polylines over the figure, so they share one style library, one renderer, one label engine and one smart-ink
rule. A trace is a contour's sibling, not a separate feature.

**It is separate from the stain system.** Lines are not nodes in the stain graph and do not change any pixel's colour
value. They are drawn after the stain, over the finished figure, and read the figure only for smart ink (§6).

**Display only.** Nothing in this system re-integrates anything. Changing a line, a style or a contour set never
touches the simulation key.

### What it absorbs

| today | becomes |
|---|---|
| Overlays → Chart → grid | a contour preset: contours of the chart's own axes (`h`, `v`) |
| Overlays → Stain → `t_end` contours | a contour preset: `t_end`, read at the playhead |
| the hover trace's drawing (render_gui_spec §G2) | the hover trace, drawn by this system |

Unchanged: quad lines and the other quadtree and integration overlays (debug views), class edges (a stain-derived
overlay), and the forbidden-region hatch toggle.

---

## 2. Where it sits

```
stain  →  display chain  →  [ LINES ]  →  egui layer (chrome, hover label, reticle)
```

- Lines belong to the **figure**, not the chrome: they stay visible with F3 and present mode, and they are in exports.
- With F3 Extend, lines continue over the extension wherever the field exists. Where a pixel is not a system (past a
  chart's edge), no contour passes through it and a trace breaks.
- One menu: the lines groups live in **Overlays ▾**, whose all-lines row carries the count and shows or hides all. The traces are not in it: they
  are in Overlays ▾ › Trace, the Trajectory panel and the `Trace…` window (R-541; render_gui_spec §G2, §G5), and
  Overlays ▾ holds the contour sets, the axes, the grid and the presets.

**Over the Print graph, or through it (R-487; `principia_print_graph.md` §2).** Lines are drawn **over** the Print
graph by default, so they stay crisp and readable on any medium. A line set whose style has `through_medium` (§3; a
line may set it as an override in its `LineRef`) is instead composited onto the stain's output **before** the Print
graph, so the medium draws it: a pencil contour comes out as watercolour pencil, a trace as a linocut line. Axes are a
line set, so the same switch applies. The two passes are this renderer called twice with complementary filters on
`through_medium`. The pass drawn over keeps this section's place, after the gamut clamp and before the colour-vision
simulation (R-476 M2), and the Print graph doc §2's diagram is corrected to match; smart ink (§6) for a line drawn over
reads the figure to the clamp, the Print graph's output included, and for a line drawn through the stain's output
(R-531, ruling RQ-395). *Was:* "Where the pass drawn over sits against the display chain, before the display scale (the
Print graph doc §2) or after the gamut clamp (R-476 M2), is RQ-395; so is what smart ink (§6) reads for each pass."
Each line set's style panel shows "Through the medium", off by default (design doc §7.3).

---

## 3. The data model

```
LineStyle {                      // a named entry in the library
  stroke:  { colour, width, opacity, cap, join }
  dash:    Solid | Dashed | Dotted | DashDot | Pattern([on, off, …])   // dotted = round caps on a zero-length dash
  outline: Option<{ colour, width }>      // drawn under the stroke, following the same dashes
  ink:     Fixed | Smart { radius, hysteresis, mode: LightDark | KeepHue }
  label:   LabelStyle
  through_medium: bool            // R-487: drawn before the Print graph, through the medium; default false, drawn over
}

LabelStyle { font, size, format, halo: Option<{ colour, width }>, position: OnLine | Above | Below, offset_px,
             gap_under_label: bool, upright: bool, spacing }

LineRef { style: StyleName, overrides: partial LineStyle }   // a line names a style and may override fields

ContourSet {
  name, visible,
  expr:    Expression,                    // §4
  read_at: StartingState | Playhead,
  levels:  Count(n) | Step(start, step) | List([..]),  spacing: Linear | Log,  follow_view: bool
  line:    LineRef
}

Trace {
  kind:    Hover | Pinned | Kept(id) | Marked(id),      // Marked: an IC marked in the figure (R-586)
  ic:      IcRef = OnChart { chart, uv } | Built(IcRecord),   // with the sim key (R-586; principia_ic_save.md §3.5)
  line:    LineRef,
  length:  ToPlayhead | Window(t0, t1) | LastDt(dt),
  fade:    Option<{ floor }>,             // opacity per vertex from distance to the slice
  ticks:   Option<{ every, labelled }>,
  markers: { icon_set: Principia | Arrows | Pictures | Orbits, icon_size, end_icon: bool, reach_rings: bool,
             syzygy: Option<{ style: FromSet | ThreeInARow | LineAndBead | NumeralTag | CrossingTick | Eclipse,
                              fade_stutters: bool }>,
             edge_pin: bool, window_chevrons: bool, seams: bool },   // §8's markers and icon sets (R-538)
  join_jumps: bool,                       // a dotted line across a break (R-538)
  arrows:  Option<{ shape: Filled | Chevron | Barb | Notched | Dot, size_px, outline: bool,
                    every: Px(n) | Dt(dt) | PerTrace(n) }>,
  colour:  Fixed | AutoFromPalette | AlongTime(TimeRamp),   // TimeRamp: §8's ramp along time (R-538 TF4)
  animate: Static | WithPlayhead | OwnClock { speed, repeat: Once | Loop | BackAndForth },
  tail:    Option<{ dt, ghost_rest: bool }>,   // "Tail only", for the two animated modes (R-538: off by default)
  head_marker: bool,                      // labelled with its time (R-538: on, with or without a tail)
  break_at_chart_exit: bool
}

Axes {
  sides:   { bottom, left, top, right }   // each: Off | Primary | Secondary(quantity)
  frame:   Option<LineRef>
  major:   { every | count | list,  length_px, direction: In | Out | Across,  line: LineRef }
  minor:   Option<{ per_major, length_px, line: LineRef }>
  labels:  LabelStyle + { format, units: Latent | Physical }
  titles:  LabelStyle + text per side
}

Lines { styles: Library, contours: [ContourSet], traces: [Trace], axes: Axes }   // part of the exported view state
```

*`LineStyle` and `Trace` as R-583 and R-586 amend them:* `LineStyle` has no `units` field, since every length is in
base px (R-583; `principia_export_details.md` §3.3); `Trace.kind` gains `Marked(id)` and `Trace.ic` is an `IcRef`, so a
built, off-slice IC can be held (R-586). *Was:* "`units:   ScreenPx | PrintPt`", "`kind:    Hover | Pinned | Kept(id),`"
and "`ic:      the decoded IC (chart, uv, sim key),`".

*`Trace` as R-538 amends it (§8):* `markers` is the icon set and its toggles, `join_jumps` is new and the head marker
no longer sits under `tail`, since its default is on with the tail off. *Was:* "`markers: bool, // start ●, collision ×,
escape →, horizon ▪`" and "`tail: Option<{ dt, ghost_rest: bool, head_marker: bool }>, // for the two animated modes`".
`AlongTime` takes a `TimeRamp { preset: Sunset | Viridis | Magma | Ice | Ember | Aurora | Mono | Custom([c₀, c₁, c₂]),
reverse: bool }`, the line system's own type, not the stain graph's `Ramp` (R-538 TF4, J12). *Was:* "`colour: Fixed |
AutoFromPalette | AlongTime(Ramp),`".

**Rules for styles.**

- A line refers to a style by name and may override single fields without forking it.
- Editing a style updates every line that uses it.
- The library ships with **Screen contour**, **Dashed secondary**, **Trace**, **Grid** and **Print**, and the user can
  add, duplicate and rename styles.
- **Every length is in base px (R-583):** a stroke's, a dash's, an outline's, a label's size, offset, halo and spacing,
  an icon's, an arrow's and a tick's, and smart ink's radius; rendered at `output_width / base_width` of its value, 1 on
  screen (`principia_export_details.md` §3.3). The style editor shows a length in pt beside it when the export has a
  physical size, as a readout. *Was:* "`PrintPt` sizes a style in points for exports, where screen pixels mean
  nothing." (stale value, replaced by R-583).

---

## 4. Contours

### 4.1 The expression

A small, total expression language, evaluated at every point of the slice. It has three parts.

**Variables.**

| group | names | meaning |
|---|---|---|
| Chart | `h`, `v` | the axis values, in each axis's own units (a warped energy axis gives energy, not the fraction) |
| | `s`, `t` | the raw chart coordinates in `[0,1]` |
| Latent | `z_α z_β z_q0 z_q1 z_q2 z_q3 z_μ1 z_μ2` | the 8D point at the pixel, slice and tilt applied |
| Starting state | `E K U Lz I virial m1 m2 m3 r12 r13 r23 area α β θ φ` | from the decoded IC; the payload's decoded-IC quantities (colour_composition §1) plus cheap geometry |
| Playhead | `t_end state d_min drift ftle …` | payload fields at the current playhead |

**On a mid-morph frame** *(11 Nov 2026; R-944, R-940; applied per R-369 under the owner's go-ahead of 10 Nov 2026,
quoted in `principia_chart_composition.md`'s status block, and listed for their veto).* A Chart or Latent variable has
one value per end chart: the pixel's place in that end's own coordinates, its own window and units. An expression that
names a Chart or Latent variable is drawn once per end, that end's values substituted, at that end's share of opacity
(`1 − s` for the starting chart, `s` for the target). So the grid preset draws each end's own grid at its own ruler's
ticks, fading with its share, and grid lines and ticks still agree (§8b). An expression that names neither is drawn
once, on the blend's own state. At `s = 0` and `s = 1`, selected exactly, only that end's contours are drawn, at full
strength, bitwise as on the end chart. A variable of a quantity (a warped energy axis's `h`, which gives energy) is the
end's own value at that pixel, not the blend's: the blend's energy is the Starting-state `E`. The share-weighted sum `(1
− s)·h_A + s·h_B` is not used: it is the summed number R-940 rejects for the ruler.

**Operators and functions.** `+ − × / ^`, `abs sqrt log exp min max atan2`, and comparisons, which give 0 or 1.

*15 Nov 2026 (TASK-M2-59; REQ-CHART-094; ported from `principia_chart_composition.md` § 10.2, as R-509 Y1 and R-952
have it):* the Starting-state variables gain the interior angles `γ1 γ2 γ3`, the angle of the triangle at each body
(shown 1-based, as `m1 m2 m3` are; R-449), and the pair binding energies `Eb12 Eb13 Eb23`, each `½μv² − m_i m_j/r_ij`
of its pair's relative motion, `μ` the pair's reduced mass (`principia_chart_reference.md` § 6.1), and the functions
gain `acos`, which the stain's expression syntax needs too (R-509 Y1). A contour of any registered primitive is its
forward (`principia_chart_decoder_contract.md` Part 3, "The primitive registry"), display-only and never scored
(replication rule 6). Such a contour is evaluated on the CPU's f64
decoded state, on every chart, a blend included (R-952; §4.2).

In an expression a registered primitive is its registry name in brackets: `[Q]`, `[tidal ratio]`, `[γ₀] - [γ₁]`.
Overlays ▾ lists them all, each a switch for five Middle levels, at the end of the menu: the arrows go through every row,
so a long list above the others would put them out of reach.

**Totality.** A pixel where the expression is not finite (division by zero, log of a negative, a non-system pixel) has
no value. No contour passes through it.

Examples: `E`; `m1/m2`; `Lz^2/(2*I*K)`; `min(r12, r13, r23)/max(r12, r13, r23)`; `h` (the grid).

A contour of a quantity that varies out of the plane simply shows where its level sets cut the slice, so lines "from
the other direction" need nothing extra. Contours of the chart's own axes on a tilted chart show how the axes have
turned.

### 4.2 Evaluation

- **Starting state (the default).** Evaluated on the chart's decode only, on a grid at screen resolution, independent of
  the quadtree. So it is exact at any zoom and any depth of refinement, and it updates live during slice, tilt, pan,
  zoom and morph (*was:* "slice, tilt, pan and zoom").
  - *11 Nov 2026 (R-952; R-926 item 5, R-925 item 1):* the decode is the CPU's f64 evaluation of the chart, the same
    evaluator that fills the quads' forward tables, run on the screen grid rather than a quad's, and the expression is
    evaluated on the decoded state on the CPU. It is one route for every chart, a chart with no shader code and a blend
    included, with no reduced resolution forced by a chart's kind. *Was:* "It runs as a GPU pass on the shared decode,
    with a CPU fallback at reduced resolution."
  - It uses the same precision path as the decode (the linearised decoder at depth): the contour's decode is the route
    the picture's forward table takes, the one-cell patch, a centre and slopes, included where R-90's switch fires
    (R-926 item 11; R-935, under RQ-766 (a)). That is what keeps "exact at any zoom and any depth of refinement" true: a contour from
    the plain f64 map alone would stop resolving where f64 rounds while the picture goes on. *11 Nov 2026 (the physics
    review of PR #482, review 5852979675, P4):* this sentence stands. R-952 moves where contours are evaluated, to the
    CPU; the owner's words there do not reach which precision path they follow, and this PR's first commit had wrongly
    listed the sentence as a *Was*. *Was (main's wording):* "It uses the same precision path as the decode (the
    linearised decoder at depth)."
  - During motion it may drop to half resolution and refine at rest: the same degrade-in-motion, converge-at-rest rule
    the coarse-ancestor fill uses.
    *11 Nov 2026 (R-952):* whether the grid in motion is at half or at quarter resolution is decided by R-952's
    measurement, its criterion written before the run: the half-resolution grid, 960 × 540, within 8.3 ms on the Mac, on
    the latent chart, the shape sphere's exponential map and a blend of the two at `s = 0.5`; a miss steps the in-motion
    grid down to quarter resolution. Its report says which the owner will see on each of the three.
  - The browser has no thread for it, so a pass is worked there a share of each frame: the grid and the solving stop
    after 4 ms, and the solved lines are handed over in a frame of their own. The sets a figure starts with keep every
    step under 8 ms of processor time. A set whose hand-over is long does not: `[L_ρ/L_z]` on the Šuvakov plane, a ratio
    of two roundings, takes 24 ms.
- **Playhead.** Read from the resident quads' payload, so its resolution is the displayed texels, and it breaks up in
  chaotic regions, as the `t_end` mock shows. That is the field, not a drawing fault. The editor says which resolution a
  set is drawn at.

### 4.3 Levels

- **Count:** `n` levels evenly across the values in view.
- **Step:** a start value and a step.
- **List:** explicit values.
- **Middle:** `n` levels evenly across the middle 80 % of the values in view, for a quantity with a pole: evenly across
  the whole range, every level would fall beside the pole. A constant quantity has no levels.
- **Spacing:** linear or log.
- **Follow the view's range:** recompute the levels as the view changes. Off by default, so levels stay put when you
  pan, and a level means the same thing everywhere you look.
- The editor shows the range in view and how many levels fall inside it.

### 4.4 Extraction

Marching squares on the evaluation grid. Each crossing is solved along its cell's edge on the quantity itself. A pole or a
jump is no crossing, however small the jump, unless the expression has a comparison, whose step from 0 to 1 is a line. Next
to a place where a continuous quantity crosses its level it goes on changing at the same rate, however steep, and next to a
jump it does not. A quantity left over from larger numbers moves in steps of their rounding, and is a line where it
scatters about a smooth curve by a thirty-second of its last step or more, and that step is under a ten-millionth of its size (or of 1,
where it is smaller), or both it and the scatter over the whole edge are under a sixty-fourth of the cell's change; next to a jump it lies on the curve. An
edge that changes by rounding alone, along a line that runs up a column of nodes, keeps its crossing. In a cell only a few of
`f64`'s steps wide, the deepest zoom, only a jump of at least half the cell's change is told apart. Saddle cells are resolved by the cell-centre value. A cell with a non-finite corner yields no segment. Segments are joined into polylines before
styling, so that dashes and labels run continuously along the whole line.

---

## 5. Drawing a line

- **Polylines in screen space, dashes by arc length.** The dash pattern continues along the whole line instead of
  restarting per segment. The mock-up's first cut restarted it, and dashed lines rendered solid.
  *12 Nov 2026 (R-947, R-395; the chart audit's F23; applied per R-369: an implementation choice that changes no result):* trace and mark vertices reach the GPU in screen space, formed on the CPU in f64 from `place`'s point less the view's centre, never as absolute f32 chart coordinates.
- **Outline first, then stroke,** with the same dash pattern and phase. Dash lengths do not scale with width, so a wider
  outline stays aligned with its stroke.
- **Opacity per vertex** (traces): consecutive vertices of equal ink and quantised opacity are drawn as one run, which
  keeps dashes continuous.
- **Units:** base px, scaled by `output_width / base_width`, 1 on screen; label placement runs at base size and is
  then scaled, so a `k×` export places the same labels (R-583). *Was:* "screen px on screen, pt in a print export."

---

## 6. Smart ink

An option on any style, for both lines and labels.

1. Take the figure **under the lines** (stain plus display chain) and compute its WCAG relative luminance. For a line
   drawn over, that is the figure to the gamut clamp, the Print graph's output included; for a line drawn through the
   medium, it is the stain's output, before the Print graph (R-531).
2. Average it over a disc of `radius` px around each vertex, so one stray pixel never flips the ink.
3. Compare in log contrast against the tie point, where light and dark ink give equal contrast. For the default inks
   `#F5F4F0` and `#111114` that is relative luminance 0.179.
4. Switch only when the contrast favours the other ink by more than `hysteresis`, so the ink does not flicker on a
   mottled edge or while panning.
5. The outline takes the opposite ink.

**Modes.**

- **LightDark** (shown in the mock-ups): two fixed inks.
- **KeepHue:** keep the line's own hue and move only its OKLab lightness to reach a target contrast. For coloured
  contour sets that must stay distinguishable.

Measured on the mock-up's background: white on the green collision basin is 2.5:1, which is why plain white lines
weaken there. Smart ink draws dark there and light over the black and blue regions.

---

## 7. Labels

- **Placement.** Placed along each line every `spacing` px of arc length. Each label is rotated to the local tangent and
  kept upright.
- **Collisions.** A label that would overlap one already placed is skipped. Placement runs across all contour sets in
  list order, so the top set wins.
- **Position.** On the line, above it or below it, with an offset in px. "Above" is measured from the label's upright
  frame, so it stays on the same side as the text turns. A plain style with no halo needs an offset to be readable:
  the mock-up shows digits crossed by the line when they sit on it.
- **Gap under the label.** An option that breaks the line under its label, so text and line do not cross. Only
  meaningful for labels on the line.
- **Format.** Format string, precision and units, with a proper minus sign.
- **Halo.** Colour and width.
- **Trace labels.** A trace's time ticks are labels in the same engine.

---

## 8. Traces

The trajectory comes from `computeIC`: the full CPU f64 state per step (`principia_trajectory_viewing.md` §1). Drawing
it:

- **Projection.** Each state is run through the chart's forward map and read in the chart's own coordinates (§3 there).
  On a shape chart this is exact: the state's shape maps back onto `(z_α, z_β)`. **Per shown axis, in order (R-538
  TF2):** each sample's chart parameters are taken on the branch nearest the previous sample's (θ ± 2π; over a pole
  θ + π with φ reflected), every coordinate of a mix read in the frame the chart's own parameters are defined in (the
  full shape sphere's `(θ, φ)` unmirrored, `ρ` along `+x`; the latent chart's signed and unfolded, R-853, *was:* "the
  latent chart's canonical"); then the axes are mixed (a
  tilt, R-473); then the point is drawn in every image by the extension types. The trace never runs the inverse
  policy's lookup and lock validation (inverse encode Part 6) on a sample: it encodes the shown coordinates without
  clamping and checks each shown axis on its own. On a tilted chart the θ branches are not repeats of one image: θ
  wraps but the tilt target does not, so the chart is affine along that axis and does not repeat.
- **On a mid-morph frame** *(11 Nov 2026; R-947, R-944).* A blend is a chart, so its traces are drawn. A blend has no
  shown axes to read and no hidden coordinates (R-902 invents none), so each trace sample is placed by the placement
  function's nearest-point route (`principia_chart_composition.md` § 10.6): the chart point of the frame whose system is
  nearest the sample's state, found by a solve on the blend's own f64 forward map, seeded by the previous sample's
  place, or by the backwards table where there is no previous one or the solve fails from it. The first vertex of a
  hover trace is the hovered pixel itself, so §12's trace projection holds on a blend. **A blend's trace is drawn
  unfaded.** A blend has no hidden coordinates, so the fade's off-slice distance has no value there, and the rule of
  "Where a trace can leave" below applies (R-509): no fade, and the GUI says so. Fading a blend's trace by the solve's
  residual is a proposal nothing adopts: the owner names it as the likely fallback and keeps the choice (R-951), so it
  is not drawn until they have seen P2 and P4 and said so. *Was (this PR's first commit; withdrawn after the physics
  review of PR #482, review 5852979675, P5):* "The fade is the solve's residual, in place of the hidden coordinates'
  distance." A sample leaves the chart's reach where the solve reports failure, that is, where it does not converge
  (`principia_chart_composition.md` § 10.6, "Accuracy": off the chart's image a large residual is the projection
  distance, never a failure), with the rings. At `s = 0` and `s = 1`, selected exactly, the frame is the end chart and the trace is placed as on that
  chart, bitwise. Where the frame folds and more than one pixel shows the state within the lock's tolerance, the trace
  takes the one nearest its previous sample, the branch rule above; a seam of an end's numerical branch breaks the line
  as a seam does today. **Measured, not yet judged (R-951):** a trajectory is almost always off the picture's surface,
  and on a blend the nearest pixel to an off-surface state can snap from one place to another, so a trace may break into
  pieces mid-morph and may jump as a morph starts or ends. P2 and P4 report how often; they are not gates, the owner
  sees both before TASK-M8-49 and TASK-M8-58 are built, and no threshold or fallback is chosen by anyone else. The
  picture size their pixels are counted at is RQ-785.
  *12 Nov 2026 (R-977, the owner's answer on RQ-785):* P4's gaps are counted as a fraction of the picture width and
  their distribution reported, the share over 8 px read at 512×512, 1024×1024 and 1920×1080 from the same run; each
  seeded pixel gives a pinned trace, P2 is read at both ends, and the vertices are the trajectory fixture's own output
  steps, each chart at its home window, zoom 1.
  *12 Nov 2026, later the same day (R-984, the owner's follow-up on RQ-785, which closes):* P2's jump is measured as a
  fraction of the picture width too, its median and worst read in px at the same three sizes. *Was:* "P2's unit stays
  open on RQ-785."
- **Fade off the plane.** Opacity per vertex falls with the state's distance from the slice, down to a floor (0.18 in
  the mock). See §11 Q3 for what "distance" should be in general.
- **Breaks.** The line breaks where the path leaves the chart and resumes where it comes back. It is never joined across
  the outside by default; an option, **join jumps** (off), joins a jump with a dotted line (R-538).
  That line is thin, white and between breaks; it is not the trace's own line drawn dotted while paused at `t = 0`
  (R-569, "Animation" below).
- **Markers and icon sets (R-538).** One selector, **Icon set**: **Principia** (the default), Arrows, Pictures and
  Orbits, each giving every marker below; Principia is Arrows with Orbits' two rings for leaving and re-entering the
  reach. Every colour is the outcome palette's (colour_composition §1.4, the active preset), so an icon and the pixel
  under it agree: collisions 1–2 `#DE2D2D`, 1–3 `#2EBC4E`, 2–3 `#3462E0`, triple collision `#F29620`; escapes body 1
  `#F0DE32`, body 2 `#E034C6`, body 3 `#30C8DC`, triple ejection `#611597` (the sRGB default). Icons are drawn over a
  dark halo `#0B0B0E` with light ink `#F5F4F0`, so they read on any field; bodies are shown 1, 2, 3 (R-449).

  | Marker | When | Principia | Arrows | Pictures | Orbits |
  |---|---|---|---|---|---|
  | **Start** | `t = 0` | a five-pointed star in the trace's colour | star | the initial triangle in body colours | star |
  | **Collision** | the run ends in a pair collision | two arrows meeting at a burst in the pair's colour, oriented along the trace | the same | two discs touching | a merger: the pair as one point in a flash ring |
  | **Triple collision** | two or more pairs inside `r_coll` (`detail = 3`) | three arrows into a burst, `#F29620` | the same | three discs touching | three discs in a flash ring |
  | **Escape** | one body escapes | a disc in the escaping body's colour with an arrow leaving it, along the trace | the same | a streaking disc | a bound pair (ellipse) left behind, the body leaving |
  | **Triple ejection** | all three unbound (`detail = 3`) | three discs `#611597`, each with an arrow pointing out | the same | three discs flying apart | three dotted streaks out |
  | **Horizon** | nothing happened by `t_max` | an hourglass | hourglass | hourglass | a closed orbit (an ellipse with a body on it) |
  | **Incomplete** | the hover's step budget ran out | "?"; the last stretch of the line dashed | ? | ? | ? |
  | **Leaves the chart's reach** | a coordinate entering a shown axis with non-zero weight has no value (below, "Where a trace can leave") | a dotted ring; the line dashed until it re-enters | an arrow into a bar | an open ring | a dotted ring |
  | **Re-enters the chart's reach** | it comes back | a ring with a centre dot | a bar, then an arrow out | a filled ring | a ring with a dot |
  | **Leaves / enters the window** (optional, off) | the line crosses the view's edge | a chevron at the edge | | | |
  | **Seam** (optional, off) | θ wraps | a short tick at both ends of the jump | | | |
  | **Fold** (optional, off; R-948, 10 Nov 2026) | on an unfolded chart the trace changes sheet away from the fold line | a short tick at both ends of the jump, the seam tick's twin | | | |
  | **Syzygy** (off by default) | the three bodies are collinear | o–o–o | o–o–o | three in a row | an eclipse |

  There is no double escape: it is not an outcome class (two bodies leaving a third is triple ejection, `detail = 3`).
  The end event icon can be switched off. *Was:* "**Markers.** Start ●, collision ×, escape →, horizon ▪. Optional time
  ticks every `Δt`, labelled." The leaves row's *Was* (R-538 TF1): "the state leaves what the chart can show (latent: a
  momentum past `q_max`, or α past its limits)".
- **Where a trace can leave (R-538 TF1).** The trace point is the state projected onto the chart's actual axes.
  Hidden coordinates never make a trace leave: anything orthogonal to the chart's plane feeds only the off-slice
  distance, the fade (where it has no value, R-509: no fade, and the GUI says so). A trace leaves only where a
  coordinate entering a shown axis with non-zero weight has no value: ±∞ from a saturated link, NaN, or a bounded
  axis's inverse outside its domain. Moving off the slice is never leaving. So it depends on the chart's axes, not its
  name:

  | Shown axis | Can it make the trace leave? |
  |---|---|
  | θ or φ of the shape sphere, alone or in any mix | No: `n̂` exists for every shape with `I > 0` (`I = 0` is a total collision, which has ended the run); θ's pole singularity is passed as a jump |
  | a mass or mass ratio | No: masses are constant along a run |
  | a physical quantity (`E`, `L_z`, `K`, a momentum, the dilation rate) | No, unless its warp's inverse has no value (`K ≥ 0` always; R-508 continues `t > 1`) |
  | a curve axis (Burrau's ν) | No: the encode projects onto the nearest point of the curve (inverse encode Part 5(b)) and the distance to the curve is fade (R-509). A point whose nearest ν lies past a bounded edge is not drawn there, the line broken, with no ring; it is a real system the axis does not show, counted in the readout's "past the domain's end: N samples", apart from the not-a-system count (RQ-425 (a), R-553) |
  | a latent coordinate behind a saturating link (`z_q` past `q_max`, `z_α` past the decoder's α limits) | Yes, exactly when it has weight in the shown axis: on the latent momenta chart, or a tilt toward `z_q`; never on the latent `z_α × z_β` chart through a momentum |
  | `z_β` at a syzygy | Continuous, at `β = π` and at `β = 0` alike: `z_β` is the periodic angle (R-898), so a trajectory crossing a syzygy crosses `β = 0` or `π` with no mirror (R-865), and the trace takes each sample's `z_β` on the lift nearest the previous sample's, so it runs past 0 or `2π` rather than jumping by `2π` (`principia_dd_decoder.md` § 3.2, "A syzygy crossing on a latent chart"; TASK-M2-57 shows it). *14 Nov 2026 (R-865, R-898, R-919; TASK-M2-107), the target TASK-M2-57 builds, in force when it merges under R-898's conversion test; until then the Was describes the built decoder on `main`, and R-82, R-438 and R-544 stand:* *Was:* "It runs to ±∞ and comes back: a jump at infinity, not a sample off the chart. *[Waits on TASK-M7-52's definition (TASK-M2-99's since 11 Nov 2026, R-947) and RQ-739, 7 Nov 2026: R-853's 'traces are continuous through syzygies' can't hold on `z_β` while the decoder's `β = π·σ(z_β)` stands, `β` being 0 or π at a syzygy and a signed lower-half state having no `z_β`; this row stands meanwhile (physics review of PR #443, P2).]* *[8 Nov 2026: the removal is ruled by R-865, on RQ-739, which stays open on its item 3 (*was:* 'RQ-739 is ruled (R-865)'); TASK-M2-57 waits on RQ-750: the mirror step goes and latent `β` runs over the full circle, conditional on the bitwise check, and the owner's words say this also fixes the latent-chart traces' jump at syzygies. TASK-M2-57 shows it, or brings back why not (its full-circle link is its definition, REQ-DEC-056); this row stands until it lands. Under a σ-type link only the syzygies at `β = π` become continuous, one at the seam `β = 0` still jumping unless `z_β` is periodic: RQ-750, on which the task waits.]*" |

  A tilted axis is a mix, a weighted sum of the chart's parameters and the tilt target (R-473), and leaves only through
  a term with non-zero weight: tilted toward a latent momentum `z_q` (weight `sin τ`), the trace leaves while the
  target component's own `|q₃| ≥ q_max` (`= |p_λ,y|`, REQ-DEC-019; RQ-424 (a), R-553); tilted toward the physical momentum, it
  never leaves. *Was:* "the target's `|q| ≥ q_max` (RQ-424)".
- **Time ticks.** Every `Δt`, labelled; by default every 2, labelled (R-538).
- **Syzygies (R-538), off by default.** A syzygy is an instant at which the three bodies are collinear: the
  configuration crosses the shape sphere's equator, `w = 0` (R-14). Each has a middle body; the sequence of middle
  bodies is the syzygy word (Montgomery), and the same letter twice running is a **stutter**, drawn faded unless "fade
  stutters" is off. The marker sits where the line actually crosses `w = 0`, interpolated between the two samples on
  either side, never at a sample. Principia's and Arrows' o–o–o is three discs on a short line in the body colours (each
  body's escape colour, R-538 I3), in the order the bodies lie on the line (the outer pair lowest-numbered first, the
  middle body in the centre), the line `#D6D3CB`, the discs dark-haloed, no other dots and no rings; the other styles
  (Three in a row, Line and bead, Numeral tag, Crossing tick, Eclipse) stay selectable, the selector defaulting to "from
  the icon set". On every chart the trace is drawn in the signed, unfolded state, so it is continuous through syzygies
  (R-853, the owner's answer to RQ-736's first open question; R-854; on an axis showing `z_β`, see the table's `z_β` row,
  continuous there too once TASK-M2-57 merges (R-865, R-898), the jump standing on `main` until then; *was:* "which waits on TASK-M2-57, the removal ruled by R-865", and before it "which waits on RQ-739"); a mirror-identified trace may remain only as a
  declared, optional view, labelled as such, never the default. *Was:* "On a chart that carries the y-momenta the
  canonical frame mirrors at every syzygy, so the trace jumps there and a marker is drawn at both ends of the jump."
- **Off-screen icons (R-538, R-569).** An icon whose point is outside the view is drawn faint, pinned just inside the
  view's edge, by default; "Off-screen icons: pin to the edge (faint). Untick to hide them." Window
  chevrons (off) mark where the line crosses the view's edge. Pins are events, chevrons the line.
  *Was (R-538 TM6, before R-569):* "pinned to the nearest point just inside the view's edge".
- **Every icon wholly on screen (R-569).** Every event, start and path icon of the primary copy of every shown trace
  (the hover or pinned trace and each kept trace; the end icons and "?", the start star or Pictures' triangle, the reach
  rings, the syzygy markers and the window chevrons) is placed so that its **whole drawn extent**, halo included and at
  its actual rotation and size, lies inside the view: the icon moves inward from its point just far enough, on each
  axis, and no further. This holds for an icon whose point is on screen near the edge as much as for a pinned one, and
  with the off-screen option on or off. The seam ticks and the direction arrows are line marks, drawn at their points as
  before (the demos draw both raw, outside `withIcon`), as are the head marker and the time-tick labels. *Was (R-569's
  port, before PR #278's fix round 1, gui review 5624167760 G2, G3):* "Every event, start and path icon of the primary
  trace (the end icons and "?", the start star or Pictures' triangle, the reach rings, the syzygy markers, the window
  chevrons and seam ticks)".
  - **The extent is measured, never tabled.** It is the box of what the icon draws, measured from its own drawing, not
    a hand-written radius per icon, so a new icon or icon set needs no entry. The demo's `iconBox` measures it once per
    icon shape and 1/64 turn of rotation, on an offscreen canvas at 2× (a pixel counts where its alpha is above 8 of
    255), pads it by one unit each side, and caches it; `withIcon` clamps the anchor so the box, scaled by the icon's
    size, fits (the trace-playback demos (2026), version 29, and `trace_sound.html`,
    version 10). The pictures set's chart rings (`circle`) go through the same placement.
  - **Faint as before.** An icon is faint only when its event point itself is off screen and pinned (R-538 TM6); moving
    an on-screen icon inward does not make it faint.
  - **The start icon is pinned** like the others; before R-569 it was drawn at its raw point and could sit off screen.
  - **Repeats are never moved or pinned** (below; R-538 TM7).
  - **Larger than the view on an axis** (a tiny view): the icon is centred on that axis and not clamped (R-616,
    closing RQ-533: the human's words win; *was:* "(RQ-533 (a), applied meanwhile)").
- **Repeats (R-538, R-537).** The trace works wherever the view goes. On an affine chart it runs on past the square
  like the field. On a periodic or pole-crossing chart (the shape sphere) it is drawn in every
  image of the chart in view, with every marker and icon (start, events, rings, ticks, arrows, head), at half strength (RQ-412 (a), R-553);
  repeats are never pinned to the edge, only the primary copy pins, so the edge does not fill with duplicates; nor is a
  repeat's icon moved inward to keep it whole (R-569). A hover
  or click in a repeat integrates the canonical system, so the trace is identical in every image. On the shape sphere
  the trace is the signed `n̂` over the whole sphere: it crosses the equator at every syzygy and carries on into the
  other half, with no fold and no kink (R-544). *Was (R-412, R-538 TM7; the toggle removed by R-544):* "On a periodic,
  pole-crossing or fold chart (the shape sphere, its hemisphere)"; "With the hemisphere toggle on (R-412) the trace
  folds at the equator and its repeats continue into the mirror hemisphere".
- **At the new edges** *(11 Nov 2026; R-948, the owner's answer of 10 Nov 2026, physics review confirming; R-932,
  R-937).*
  - **Wrap:** as a periodic axis today, drawn in every image, with the seam tick.
  - **Unfold:** a sample is placed on the sheet its own state lies on, the sign of its momentum along the construction's
    seed: under R-934's seed `w = r/√I`, the sign of the dilation rate, sheet 1 while the system grows (`İ > 0`) and
    sheet 2 while it shrinks. A trajectory changes sheet at every turning point of `I`. Read per shown axis, the trace
    keeps its `L_z` and its place reflects across the fold line, `s ↦ 2 − s`. Where it changes sheet away from the fold
    that is a jump: the line breaks there, and a **fold tick** marks both ends of the jump, optional and off by default,
    as the seam tick is. Where it changes sheet on the fold, where all the kinetic energy is rigid rotation, the line
    runs on. Over a pole the place is continuous because both readings name the same shape; across the fold they name
    time-reversed systems.
  - **Clamp and saturate:** the area past such an edge shows the edge's systems again, many pixels to one system. A
    sample is never placed inside it: a real state is placed at its own point inside the primary range, or, if its shown
    coordinate lies past a bounded edge or its link's reach, it leaves by "Where a trace can leave" above, with the
    rings. On the mass simplex a run's masses are constant inside the simplex, so a trace never meets the saturated
    band.
  - **Confirmed by physics review, 11 Nov 2026** (the review of PR #482, review 5852979675): the sheet by growing or
    shrinking, the jump at the fold with the tick optional and off, and nothing inside a clamped or saturated area,
    R-948's (i-a), (ii-a) and (iii-a), each with a condition, which are the three points below.
  - **The sheet at zero, defined (TASK-M2-96, physics review pending).** A state's sheet is `sheet_of_dot(p·w)` with
    `p·w = Σ pᵢ·wᵢ` and `w` the construction's seed: sheet 2 where `p·w < 0`, sheet 1 everywhere else, so `+0`, `−0`
    and NaN are sheet 1 (never read the sign bit). A rest start, every cell of the untilted `t = 0` row, is on the
    fold, where the two sheets are one state, and is placed on sheet 1. The decode and `place` call this one pure
    function (`kernel::decode::invariant::sheet_of_dot`; `state_sheet` reads a state).
  - **Owed (R-72; REQ-DEC-062 for (a), REQ-GUI-435 for (b) and (c)), three points the rules above leave open.** Each is written here under physics review by
    the task named, and nothing is chosen until then. **(a) The sheet at zero**, by TASK-M2-96: "the sign of its seed
    component" is undefined at `p·w = 0`, `+0` and `−0` included. It is not rare: every rest start has it, and on the
    untilted `t = 0` row every cell is the rest start, shown at `s` and at `2 − s`. The rule must be one pure function
    shared by the decode and `place`. **(b) The linear mapping**, by TASK-M8-58: `s ↦ 2 − s` is written in the warp's
    `s`. Under the linear mapping the definition must say that the fold line and the floor are read at the state's own
    `U` and `I` (its encode), never the slice picture's, and `trace_fold` must test more than the warp, which is all
    "at the register's defaults" covers. **(c) A hover on a clamped or saturated pixel**, by TASK-M8-58: the drawn
    system's own place is the edge point it repeats, so under (iii-a) its trace starts there, not under the pointer,
    and §12's "a trace's first vertex lands on the hovered pixel exactly" needs that exception written.
- **Not a system (R-538).** Every sample of the trajectory is encoded into the chart; a sample whose chart point is not
  a system (fails `validate`'s layers 2 and 3, on the shown axes after the types fold the point, never Part 6's ladder on the whole state, RQ-429 (a), R-553) is
  not drawn,
  the line breaking there. A real trajectory cannot enter such
  a region (masses constant, energy conserved), so the readout's count of such samples, "not a system: N samples" (reading "in forbidden: N samples" only
  while a debug view is the figure, RQ-417 (b), R-553 K1; *was:* "in forbidden: N samples" in every view),
  reads 0, and a non-zero count is reported as an encode or chart-map bug, a console warning. A trace is never started
  in such a pixel: a click there integrates nothing and draws a red ✕ where it was clicked (R-537), and hover shows the
  readout and no trace. On the mass simplex a run's chart point never moves (its masses are constant), so its trace is
  a fading dot, the dot → line → curve rule (`principia_trajectory_viewing.md` §3) for a conserved axis.
- **Colour.** One colour; or automatic, where each new pinned or kept trace takes the next colour of a trace palette,
  any of them settable by hand; or a ramp along time from start to end. **By default (R-538)** the hover and pinned
  trace is a fixed `#FFF27A`, and kept traces take the trace palette in turn: `#7FE3FF #FF9EC4 #B7F28A #FFB86B #C9A7FF
  #9EF0D2`. Width 2.2 px; icon size 1.4×.
- **The ramp along time is selectable (R-538 TF4).** Presets: **Sunset** (the default once the ramp is chosen,
  RQ-422 (a), R-553, `#FFF27A #FF8A5B #E0457B #7A4CFF #3BC7FF`), Viridis, Magma, Ice, Ember, Aurora and Mono; **Custom**, three
  colour stops; **Reverse**, which reverses the ramp; and a preview bar that shows it. The stops are evenly spaced and
  interpolated linearly, over `t` from 0 to the horizon `t_max` (R-538 J12). It colours the line and its time ticks,
  and the marks drawn in the trace's colour (the start star, the direction arrows) at their own time; the event icons
  keep the outcome palette. It is part of the trace style, so it is kept with kept orbits, saved with the view and
  travels in exports (the round-trip rule's tier 2; RQ-428 (a), R-553: a kept orbit's `Trace` is `Lines` state, its tab `ViewUI`). It is not the field's palette: a Chazy or outcome palette
  is a stain (the node graph); this ramp is the line system's.
- **Direction arrows.** Optional arrowheads along the path. Shape: filled triangle, open chevron, half barb, notched or
  dot. Size in px. They follow the line's outline. Frequency every N px of path, every Δt of time, or N per trace.
  Spacing them in time makes them bunch where the motion is slow, so speed can be read off the line.
- **Animation.**
  - Static: the whole path at once.
  - With the playhead: a head marker sits at the playhead and moves as time is scrubbed or played, using the Time
    panel's own play and loop. **When the playhead is not playing and is not being scrubbed (R-538 TF3)**, every trace
    of the default length (to the head) is drawn from `t = 0` to its end (its event, or the horizon), with no head
    marker, and a `Window` or `LastDt` length is kept as chosen (RQ-427 (a), R-553); while playing, or
    while the scrubber is dragged, it is drawn to the head, with the head marker. A step while paused is neither
    (R-538 J11). *Was:* "every trace is drawn from `t = 0` to its end" (gui review 5594407176 of PR #263, G2; applied
    per R-369).
    - **A new trace while playing restarts at `t = 0` (R-569).** With the transport playing, a hover or click that
      integrates an IC other than the shown trace's starts the trace's head at 0 and keeps playing (R-617; *was:*
      "sets the playhead to 0 and keeps playing"). While paused the head does not move. Panning, zooming or re-projecting the same trace (a tilt, a slice, a chart's repeats) is
      not a new trace and does not restart it; nor is a hover or click on a pixel that is not a system, which
      integrates nothing (§8 "Not a system"). The demo's `restartOnNewRun`, called from `compute` after the run is
      integrated (the trace-playback demos (2026)). **Only a new run restarts** (closing
      RQ-533): a hover into a repeat of the same system, or a click that pins the trace the hover already shows,
      integrates no new run and does not restart; "another point" in R-569 meant another run. *11 Nov 2026, while a
      morph plays (R-944; applied per R-369 under the owner's go-ahead of 10 Nov 2026, as §4.1's note, listed for
      veto):* the hovered pixel's system changes with the morph's `s`, so each frame integrates another system; a run
      changed by the morph and not by the pointer is not a new run for this rule and keeps its head's time, and a
      pointer move still restarts. Pinned and kept traces are fixed systems, re-placed each frame. **Only the trace's
      own marker restarts** (R-617, closing RQ-534): under "With the playhead" the new trace's head starts at 0 and runs at
      the transport's rate while the transport plays, as the own clock does; the figure's global playhead (the Time
      panel's) and the field's live march are untouched, so hovering never restarts the field. Each of the Time panel's
      own controls that jumps its playhead (render_gui_spec §G2, the Time panel) puts the head back on the figure's
      playhead (*was:* "moves", which took in play; qa review 5644735344 of PR #293, N5): the scrubber dragged (a
      scrub), the scrubber clicked to a time, a step, and the loop's wrap to 0; while the transport is paused the head
      does not move (applied per R-369, R-617's port; qa review 5644700214 of PR #293, N2). *Was:* "A scrub, a seek or
      a restart of the Time panel itself puts the head back on the figure's playhead". *Was:* "The playhead is the Time
      panel's (above), so the restart is that playhead's (RQ-534 (a), applied meanwhile)." The own clock already
      restarts per trace and is unchanged.
    - **Paused at `t = 0`, the line is drawn dotted (R-569).** With the transport paused, the scrubber not held, and the
      playhead at exactly 0, the trace is drawn to its extent as above (TF3: the default length to its end; a `Window`
      or `LastDt` length as chosen, RQ-427 (a)), but its line is **dotted**: round dots in the trace's own colour (the
      ramp's, where the ramp is chosen), each over its halo, the dark outline pass dotted with it, the gap scaled with
      the line width. That marks it as not yet played. The demo's `preview` in `drawTrace`: a dash of length ~0 with
      round caps, its gap `max(4, 2.4·w)` px at the view's scale, for both passes. Its markers and icons draw as usual.
      Every trace drawn under "With the playhead" is dotted so: the hover or pinned trace, each kept trace, and their
      repeats at half strength (the demo's `preview` is one test for the whole figure). The dots take the whole line,
      the stretches otherwise dashed (leaving the reach, an incomplete run's last stretch) included, their rings and "?"
      still marking them (the demo's). It is a different mark from those dashed "unreliable" stretches and from the
      join-jumps line (thin, white, between breaks; "Breaks" above). Anywhere else (playing, scrubbing, or paused at
      `t > 0`) nothing changes: TF3 and RQ-427 (a) stand. A step back to 0 while paused draws it dotted (a step is
      neither playing nor scrubbing, R-538 J11). The legend's trace block gains the key line "Dotted: paused at t = 0,
      not yet played" (render_gui_spec §G6).
  - Own clock: the trace plays over its own window at its own speed while the figure stays put: once, looped, or back
    and forth. It is always animated (R-538 TF3); static draws the whole trace, as above.
  - Both animated modes take a tail (a bright stretch of Δt behind the head), an option to show the rest of the path
    faintly, and a head marker labelled with its time. **By default (R-538)** the tail is off ("Tail only", Δt 3 when
    on), "show the rest faintly" is off, and the head marker, labelled with its time, is on.
- **Length.** To the playhead (the default), a fixed window, or the last `Δt`. The default draws everything from `t = 0`
  to the head while the playhead is played or scrubbed, and to the trace's end otherwise (R-538 TF3); a fixed window
  or the last `Δt` is kept as chosen, and a finished own-clock "Once" holds its last frame, the whole trace (RQ-427 (a),
  R-553). *Was:* "The default draws everything from `t = 0` to the head (R-538)."
- **Incomplete runs.** When the hover's step budget runs out (the pointer-channels note), the drawn part is marked
  incomplete, rather than drawn as if it were the whole trajectory: its end icon is "?" and its last stretch dashed
  (R-538). A step size that is not finite ends the run at once with the label `sim_failed`, as the integrator contract
  says, and its trace ends with the same "?" icon; "incomplete" means only that the hover's step budget ran out
  (RQ-418 (a), R-553). *Was:* "the drawn part is marked incomplete, e.g. its tail dashed, rather than drawn as if it were the whole
  trajectory".
- **Kinds.**
  - **Hover:** follows the cursor.
  - **Pinned:** the clicked IC (R-453).
  - **Kept orbits:** each has its own line, sharing a style by default, colour overridable. Each is a tab of the
    Trajectory panel, with its own previews, trace and sound (R-541 G4).
- **The look (R-541 G9).** Every art board and the build draw the trace one way, these defaults: the line `#FFF27A`,
  width 2.2, over the style's `outline` (§3), dark, of width `w + 2.2`, so it reads on any stain (the demo's halo);
  time ticks every 2, labelled; filled-triangle arrows every Δt 1.0, 8 px; the start a yellow star; the head a white
  disc labelled with its time; icons at 1.4×; syzygies off. Kept traces take R-538's trace palette in turn, each checked against the body colours and the
  stain classes, a failing colour alone replaced; the boards' `#5ab4ff` is never a trace colour (R-556, RQ-447 (b);
  REQ-GUI-333).
  While Listen is on, the hover or tab's trace on the shape-sphere preview is drawn brighter inside Listen's window
  (render_gui_spec §G2; `principia_listen.md` §4).

---

## 8b. Axes

The frame, ticks, tick labels and axis titles are lines and labels too, so they take styles from the same library and
can be restyled like any contour.

- **Sides.** Each side is off, the primary scale, or a secondary scale in another quantity.
- **Primary scale.** The chart's own coordinates: latent units on a latent chart, physical units on a physical axis. A
  warped axis's ticks fall at round values of the quantity, so they are unevenly spaced.
  *10 Nov 2026 (R-942, R-940; the owner's answers on RQ-780, RQ-778 and RQ-777):* the primary scale is the computed
  axis, derived from the window, on every chart and every frame, a morph frame included. Coordinates linear in the
  window get exact arithmetic; a warped or per-pixel quantity keeps this section's solve, whose tolerance is a
  calibration requirement (R-71), the owner's; an unfold's turning point is a marked fold, never a refusal. On a tilt or
  rotation within one chart the axis shows one number in window units and names every non-zero term, none dropped; in a
  blend it is a dual ruler, one axis line with the starting chart's real ticks on one side and the target chart's on the
  other, each fading with its share; hover gives every true value. No axis shows a number that sums unlike quantities.
  Secondary scales stay as below. Built by the chart addendum's N16 and N17.
- **Secondary scale.** Any quantity that varies monotonically along that edge, placed by solving the chart map. The
  mock-up's print panel puts the shape angles α and β on the top and right: 30°–60° and 60°–120°, unevenly spaced because
  the link is a sigmoid. A secondary scale is refused where the quantity is not monotonic along the edge.
- **Ticks.** Major ticks by step, count or list; inward, outward or across the edge; with their own length. Optional minor
  ticks, given as a number per major tick. A label stride labels every n-th major tick, so density and legibility are
  set separately. Labels can sit outside the figure or inside it on a halo.
- **Frame and labels.** The frame is optional. Tick labels take a format and a style; titles are labels with text.
- **Presets.** Screen (the dev default: no frame, outward ticks, mono labels), Print (frame, inward and minor ticks,
  paper-halo ticks, titles), and Ends only (today's GUI: just the range at each end and the axis name). The canvas's
  variants board shows eight settings: sparse, default, dense minor, count with label stride, four sides framed, top and
  right across, inside the figure, and ends only.
- **Grid.** The Grid preset (§1) can take its spacing from the major ticks, so grid lines and ticks always agree.
- **Chrome.** Axes hide with the chrome under F3 and present mode by default. An option keeps them in exports.

---

## 9. Persistence, undo, provenance

- **Saved with the view.** Contour sets, traces' settings and the style library used are part of the exported view
  state, so a print reproduces its lines.
- **Undo.** Edits are undoable view edits with no re-integration. Hovering is never recorded.
- **Personal library.** The style library is also kept per user. A shared view embeds the styles it uses, so it renders
  the same for someone without them.

---

## 10. How it fits today's other decisions

- **Charts never leave the manifold.** Contours never pass through non-system pixels, and traces break there.
- **Warped energy and Lz axes.** A constant-energy contour on a warped chart is how you read absolute energy. This is the
  "linear reading" without a linear axis.
- **Tilt and slice everywhere (option (b)).** Starting-state contours re-evaluate live because they need only the decode,
  and traces re-project.
- **F3 Extend and Fit.** Lines are part of the figure in both modes.
- **RQ-340.** Unaffected: lines read whatever plane the chart defines.

---

## 11. Open questions

*Queued as RQ-377, parts (1) to (6), one per question (R-476, L5: "Queue them as RQ entries; do not rule on them"), and ruled by R-509 (20 Oct 2026), the human: "1 reuse the stain's expression syntax; 2 any ledger-declared payload field; 3 proxy where defined, else no fade and say so, the real distance waits on RQ-341; 4 trace labels win; 5 class edges move to the line system; 6 Screen contour default, smart ink opt-in." Where §1 keeps class edges in the stain, §4.1's expression is a mini-language, §7 orders labels and §8 fades a trace, R-509 holds. Was: "; what is built meanwhile is RQ-377's."*

1. **Expression language.** A purpose-built mini-language (proposed; total, sandboxed, GPU-compilable), or reuse the
   stain graph's Code view syntax?
2. **Playhead quantities.** Allow any payload field, or a curated list?
3. **Off-plane distance for the trace fade.** The general definition is the distance in z from the trajectory's encoded
   point to the slice plane, which needs the encode at every step (and the metric RQ-341 raises). The mock-up uses a
   proxy: the scale-normalised Jacobi momentum magnitude, which this shape chart holds at zero.
   *Ruled (R-596, 25 Oct 2026, closing RQ-522, option (b)):* the metric on `z` is the physical mass metric pulled back
   through the decoder's Jacobian, `g = Jᵀ W J`: `J` the decoder's own Jacobian `∂(r, p)/∂z` of its particle-frame
   output (after canonicalisation, the scale gauge and `η_E`), eight columns, computed by REQ-DEC-049's method (f64,
   central difference, REQ-DEC-034's step rule, `J_D`'s as `principia_deep_zoom.md` §2 writes it, R-633) at the slice
   centre, not R-550's compass-view Jacobian, whose angles,
   rates and mass fractions `W` is not defined on; and `W` the mass-weighted (kinetic) metric on positions,
   `Σ mᵢ‖δrᵢ‖²`, with its dual on momenta, `Σ ‖δpᵢ‖²/mᵢ`, in canonical units (`G = M = I = 1`), its masses those
   decoded at the slice centre, so that `g` is one metric on `z` for the view; the metric the shape sphere's distances
   already come from. The
   distance is the `g`-length of the part of `z − z₀` that is `g`-orthogonal to the slice plane `span(q̂₁, q̂₂)`
   (REQ-GUI-266). Where `g` is singular along a direction of `z`, as a mass direction may be, the reading is a
   definition (REQ-GUI-400, R-72), written into §8 by TASK-M8-54 and approved by its physics reviewer.
4. **Label collisions.** Between contour labels and the trace's tick labels: which wins?
5. **Class edges.** Should they move onto the line system as "contours of a categorical field", or stay in the stain?
6. **Default style for new contour sets.** Screen contour (white with outline), or smart ink on by default?

---

## 12. Tests (each with an arm that can fail)

- **Exactness.** A contour of `h` lies exactly on the axis ticks. Control: a deliberately offset expression `h + 0.001`
  does not.
- **Totality.** No contour segment is emitted in a cell with a non-finite corner. Control: a field with an injected NaN
  cell must show a gap there.
- **Dash continuity.** Measured dash lengths along a long dashed contour are constant. Control: the per-segment
  renderer fails it, as the mock-up's first cut did.
- **Smart ink.** Over a split background, the ink differs on the two sides and stays put within a hysteresis band.
  Control: hysteresis 0 flickers on a mottled strip.
- **Trace projection.** On the shape chart, a trace's first vertex lands on the hovered pixel exactly.
  *11 Nov 2026 (R-948; the physics review of PR #482, review 5852979675, P6):* an exception is owed and not yet
  written, for a hover on a clamped or saturated pixel, whose trace starts at the edge point the pixel repeats: §8, "At
  the new edges", the point (c) owed under REQ-GUI-435.
- **Provenance.** A print re-opened reproduces its contour sets and styles bitwise.
- **No re-integration.** Changing any line setting leaves the simulation key and quad requests unchanged.
- **Trace markers (R-538).** `principia_trace_markers.md` §11's tests T1 to T12, each with its arm, are in the
  requirements R-538 adds (REQ-GUI-271 to REQ-GUI-276, REQ-INT-096). The follow-up's T14 to T20 and T16b (R-538 TF6),
  each with its arm, are in REQ-GUI-277 to REQ-GUI-282 and REQ-CHART-080.

---

## 13. About the mock-ups

**Real:**

- **Background.** prin-rs `outcome_map` on `preset_shape_h1` (latent `z_α × z_β`, centre 0, half 1, equal masses,
  released from rest), 384² at `t_max = 20`, Heggie, `r_coll = 1e-3`, closure escape, in the agreed outcome palette.
- **Contours.** Computed from the decoder's own formulas: E is the potential at rest; area is the shape sphere's signed
  area coordinate.
- **Trace.** An RK4 integration of the IC at one pixel, mapped back onto `(z_α, z_β)` through the inverse of the angle
  links.
- **Smart ink.** Uses the WCAG rule above.

**Mock:**

- The panels and controls.
- The trace's off-plane proxy (§11 Q3).
- The renderer, which is Python and matplotlib, not the engine.
