# Dev GUI (egui) — design notes for the artboards

*Written 25 Sep 2026 by the reviewer, from the design sessions. The PNGs show the layout; this file holds the decisions
the pictures can't. Where the two disagree, this file wins. Where either disagrees with a ruling in decisions.md, the ruling wins.*

## Rules that hold everywhere

- **egui is a toggleable debug layer (F3) over the wgpu render.** It is the dev GUI, and the native app's and v1 web's UI, with
  every feature; a separate final UI, if there ever is one, is v2 web's *(conformed to R-571; was: "not the final UI, but it has
  the same structure and every feature")*. With the layer hidden the figure fills the window by Extend, the default, more of the
  field at the same scale, or Fit, the view's square scaled to the window's shorter side, chosen in View › "F3 fills
  by" *(conformed to R-468)*. Pan and zoom reach past the chart's square with the layer shown too, with no gaps, every
  interaction working there *(conformed to R-537)*.
- **Presentation views draw no hatch.** A pixel that is not part of the chart draws the canvas background, a
  `sim_failed` sample or a non-finite value black `#141418`, and a `decode_failed` sample blank; View › Debug view shows
  them, each with a key and a count *(conformed to R-467 and R-511; was: "and a failure or a non-finite value black
  `#141418`")*.
- **Not a system is blank, never a colour.** A pixel that is not a system draws the background in every view; the hatch
  is only the optional Overlays › Chart › forbidden region, over those pixels alone. A chart never leaves the manifold:
  a pan, slice, zoom, tilt or lock stops at the last value whose centre validates, and the readout says which check
  stopped it *(conformed to R-469, R-470)*.
- **Contract first.** Every control reads a `Snapshot` and sends a typed `SetField`. Nothing touches simulation internals,
  and data flows one way (UI → SetField → core → snapshot → UI). Undo and redo live in the contract (GU-1).
- **Navigation is chart construction.** There is no camera object: pan, zoom and slice edit z₀ and the basis
  (chart_decoder_contract rule 6).
- **Every preview of the slice keeps the viewport's aspect ratio** — square for the slice. No preview may stretch or crop it.
- **The figure is never covered.** No toasts or labels over the plot. Warnings go to the footer console. The one
  control over it is the Home button in its top-right corner, by the human's words *(conformed to R-466)*. The rule is
  about panels and chrome: figure marks, the trace and its icons, contour lines and icons for points of interest, may
  cover the figure *(conformed to R-539)*.
  Badges go in the chrome or the status line, never over the figure: the decoder badge, naming the chart and any link
  off its default, sits in the figure's header strip above the plot, a badge being chrome and not a figure mark *(conformed to R-479, R-523
  and R-539; was: "A decoder
  badge in the top-left corner names the chart and any link off its default, applied meanwhile while RQ-387 asks
  whether it may be there", a stale value, replaced by R-523)*.
- **Dark default egui theme, Ubuntu / Ubuntu Mono.** It's a dev tool; no styling beyond egui's own.
- **Not in the dev GUI:** Chazy subtitles (captions over the figure), and the object-based stain desk. The Stain panel is the plain node-graph editor. *(conformed to R-548; RQ-312 (a))*

## 01 Explore — the everyday view

- **Top bar:** mode switch (Explore / Stain); Overlays ▾ (with a count of how many are on); Run…, Profiler…, Export…; the
  keyboard breadcrumb; status (t, fps, quads, undo depth).
- **Left: "Manifold view" is ONE group** — chart, navigation, centre z₀, slice and tilt, rotation. They are one thing: how
  you view the manifold.
  - **Chart:** preset (named by its axes, e.g. "z_α × z_β" — never nicknames), the two basis vectors, Chart builder…
  - **Navigate:** centre (u, v), zoom (log₂); no grid of z₀ values, which the Slice centre sliders hold *(conformed to
    R-457)*.
  - **Slice centre** (eight z₀ sliders, each with its number box) and **Tilt** ("tilt τ₁ into [X]", "tilt τ₂ into [Y]",
    each target a dropdown of the dimensions not in the plane, and γ; no step slider) *(conformed to R-457)*.
  - **Resets and Home:** Slice centre, Tilt and Navigate each have a "reset" beside the heading, returning the section
    to the active chart preset's own values (its base point, τ₁ = τ₂ = γ = 0, its centre and window), never literal
    zero; Home does all three in one command, from a button in the figure's top-right corner, the Home key and View ›
    Home. Each is one undo step, dimmed when already home, and the compass follows it live *(conformed to R-466)*.
  - **Depth readout, and a precision warning** raised by events (GU-3: `DECODE_SWITCHOVER` on visible quads, `AT_F32_FLOOR`),
    not fixed depths.
  - **Lock:** a "● locked" badge, the anchor's value under it, with unlock. **Sliders are RE-BASED to the anchor, not frozen**: each shows
    anchor + offset, and moving one is a deliberate excursion.
- **Figure:** axis labels (short axis names, range at each end). The orbit's path is drawn from the cursor's IC.
  - **The path is z(t) through the manifold, projected onto this chart's q₁, q₂** — not real space. It's solid near the slice
    and faint where it leaves the plane. It's exact in the shape-sphere (θ, φ) chart, where the map IS the state space.
  - **The hover label names a fate only once it's decided.** Before that: "undecided · t t of t_max".
- **Right: the Trajectory panel,** for the IC under the cursor or a kept orbit (tabs). Real space and the shape sphere side by
  side; F₂ word, substeps, min separation, |ΔE/E|; playhead; **listen** (sonification, can follow the cursor); kept orbits below.
  Everything about one trajectory lives here: its previews, its trace and its sound. Each kept trajectory is a tab;
  under the previews are three collapsible sections, Trace, **Listen** (the trajectory heard as sound) and Numbers, each
  opening its window, `Trace…` or `Listen…`, for the full set *(conformed to R-540, R-541; was: "**listen**
  (sonification, can follow the cursor); kept orbits below")*.
  - **The shape sphere turns slowly, with visible x, y, z axes,** and switches to an unwrapped (equirectangular) view.
- **Bottom:**
  - **Compass** (the nav cube), bottom left under the view controls. It shows the slice plane inside the chart, in a fixed
    orthographic view at its default angle, with no orbit. Its **Tilt** and **Slice** buttons switch its mode (Tilt by
    default) and always show it, and it still **switches mode by itself**: touching a slice slider shows slicing,
    touching a tilt shows tilting. When locked it carries a gold pin at the pivot, and the plane turns about the pin.
    Dragging tilts in tilt mode; in slice mode it moves the slice plane along its normal *(conformed to R-409)*.
    Drags are live both ways, each one undo entry: the sliders, readout and figure follow a compass drag, and a slider's
    drag switches the mode and moves the plane *(conformed to R-458)*. In slice mode the plane follows the pointer: the
    drag counts along the normal's direction as drawn on the screen; tilt mode's drag is unchanged *(conformed to
    R-465)*. The cube's H, V and D labels are buttons that pick the slice's dimensions; in Tilt mode the third axis
    names what the gesture tilts into, with a "4D: see Plücker" badge when the two targets differ and both angles are
    set *(conformed to R-459)*.
  - **Tilt maps and every chart:** the Tilt section's "map: Tip as sheet / Lean each axis", Tip as sheet (the cube's
    axis-angle map, ±180°) the default; the compass draws the active map; the readout gives each screen axis's
    components. Every chart tilts and slices, curved ones included *(conformed to R-473, R-474)*.
  - **Save view as chart** (after Chart builder…, and on View ›) saves the view as a named chart in the picker's Saved
    group, to tilt and save again *(conformed to R-475)*.
  - **Lines ▾** (beside Overlays ▾): the line system, contours of any expression, traces, axes and grids, drawn over the
    figure outside the node graph; the grid, `t_end` contours and class edges are its presets *(conformed to R-476,
    R-509)*. The traces' controls are not in it: they are Overlays ▾'s Trace group, the Trajectory panel and `Trace…`
    *(conformed to R-541; R-556, RQ-448 (a))*.
  - **Listen in the band:** with sound on, the Time column gains an event lane and a mini spectrogram, the band's
    height unchanged; expanded, the band grows upward, the spectrogram sharing the scrubber's time axis and the
    Legend's column showing the spectrum at the head *(conformed to R-541)*.
  - **Layout:** every panel boundary is a draggable splitter; the layout is remembered, View › reset layout restores
    it, and resizing the canvas re-frames the figure without re-integrating *(conformed to R-462)*.
  - **Time:** play, step, a scrubber. **Scrubbing back re-integrates** to that time, so the figure refines progressively. It
    is not instant, and says so.
  - **Legend**, generated from the stain and titled "Legend" alone (see 06).
- **Footer:** warning and error counts, the latest message, memory, and the passive-logging indicator while logging is on
  *(conformed to R-129)*. Click to open the console (12).
- **Run settings are NOT on the page** (rarely changed): horizon, integrator, escape settings, quality, budget,
  recompute/cancel live in the Run window (04), under their contract names — there is no integrator "tolerance" field
  *(conformed to R-68)*.

## 02 Stain — the plain node-graph editor

Built to `stain_editor.md` and its prototype (`stain_editor_prototype.html`, `stain_editor.png`). Library (search, groups, your own stains; each entry shows its colour map; New, Rename, Save, Import, Export). Graph with typed pins (field / colour / value) and wires. Graph | Pipeline WGSL toggle, per-node WGSL from the node; problems on the node and in the status line and console, with auto-recompile. Preview keeps its aspect. The node inspector holds every setting the old dev GUI had.

## 03 Chart builder

- **Each axis has a kind:** latent direction (any mix of the eight z components, normalised), physical quantity (energy, L_z,
  virial ratio, mass ratio…), or Burrau dimension. **Presets are saved pairs of axes and are editable.**
- **A physical-quantity axis makes the chart nonlinear (Φ).** Lock then replays Φ and the decoder on the CPU.
- **The Domain preview:** the chart's admissible region in its own coordinates, the forbidden region hatched, the current view
  as a rectangle, and "forbidden in view: N%". Each chart supplies its domain function (CD-6). **Both previews are square.**
- **The links are shown, not edited, here:** read-only beside the Domain preview, with a link to the Decoder window; the
  axis warps get the Decoder's preview widget *(conformed to R-478, R-480)*.

## 04 Windows

Every window is dragged by its title bar, resized from its edges and corners, kept partly on screen, and remembers its
position and size across sessions *(conformed to R-461)*.

- **Profiler:** frame-time trace; where the frame goes (donut); stacked per-frame bars; substeps-per-pixel histogram; flame
  chart of nested scopes; GPU timestamps per pass; memory (heap, GPU, tile cache) over time; live allocations by type with
  their change over 60 s; a leak detector that flags steady growth while idle. An Arbiter tab (the arbiter's debug overlay),
  and a passive-logging switch with its indicator in the footer *(conformed to R-129)*.
  - **For agents, the same data structured:** `prin profile --scenario … --json`, `prin profile diff base new --threshold`,
    `prin profile query … --live`. Schema v1 (GU-5): telemetry §2's frame record and five stages at the top, with nested scopes,
    GPU passes, allocations and events beneath. JSON. Leak flags and hot-path summaries precomputed.
- **Decoder:** one row per block (masses, α, β, momenta), each a compatible-only link dropdown, its parameters, a live
  preview and "reset to default"; a footer with Reset all, Apply / Revert and "Changing a link re-integrates every
  pixel" *(conformed to R-478, R-479, R-480)*.
- **Export & share:** PNG with pxpack (and optionally the stain's WGSL), snapshot JSON, share link, present mode.
- **Display:** fixed order — SimState *(conformed to R-111)* → stain → [the lines drawn through] → Print graph → display
  scale → gamut clamp → [the lines drawn over] → colour-vision simulation → screen; the simulation sees the final
  in-gamut colours *(conformed to R-67, R-487 and R-531)*. The Print graph replaces Style: a node graph of its own after
  the stain, Plain (the identity) by default, figure only; measurement never reads it and scientific checks run under
  Plain. Its presets are the lab's 103 and R-130's eight, watercolour & pencil and the seven print presets, in a family
  of their own, "Poster" *(conformed to R-485, R-486, R-489 and R-532; was: "→ stain → style → display scale → gamut
  clamp → colour-vision simulation → screen; the simulation sees the final in-gamut colours (conformed to R-67). Style
  is optional and applies to the figure only; scientific checks run with plain. The styles are the poster's
  (`workbench/principia_poster_both_sides.html` and its press module): plain, watercolour & pencil (its painted
  treatment), and the seven print presets — Default, Drops, Newspaper, Vintage, Poster78, Riso, Duotone (:2875)
  (conformed to R-130).")*.
- **Run:** as listed under Explore; the Custom quality fields under "quality: Custom", and the target-utilisation ceiling
  *(conformed to R-129)*.

## 05 Inspector — one IC, its trajectory, one timeline

The IC Inspector and the trajectory viewer are ONE window. Pane 1, the IC: drag bodies and velocity arrows, with ghost markers
at the playhead. Pane 2: the canonical representative, bodies or shape sphere (turning, with axes, or unwrapped). Pane 3: the
trajectory in real space. **One timeline scrubs all three; editing the IC re-integrates the orbit live.** Reset, Randomise,
Burrau-ish, Rotate, Scale, Boost demonstrate the gauge quotient. Tabs: **Inspect** and **Create & locate** (build an IC, see
where it lands in z and its distance from the slice, then lock the view on it, centre a slice through it, mark it, or keep it).

## 06 Legend — generated by evaluating the stain

Walk back from OUT; sample each map over its declared input domain (GU-2); push through the real
combiner. **Each dimension gets its own key:** categorical swatches (with shares), then a separate bar for what a lightness
(or any second channel) encodes. Number ramps get ticks placed through the curve; direction fields a sphere key; coordinate maps
their colour square. It's called "Legend", never "Fate". A presentation legend has no
"forbidden region" key; View › Debug view adds its own "Debug" key, forbidden, decode or sim failure and NaN / Inf, each
with a count *(conformed to R-467)*.

## 07 Keyboard — design note, not a screen

The GUI is a tree of scopes. Tab / Shift+Tab between big scopes (numbered order); Enter drills in; Esc backs out; arrows move
within a scope or adjust the focused value; Shift ×10, Alt ×0.1; held keys use the delay-then-repeat (DAS / ARR) model; `?`
shows shortcuts. What the user sees: a focus ring and the top-bar breadcrumb, nothing else.
Two modes *(conformed to R-409)*: every landing is in navigation mode (orange ring; arrows move between siblings); Enter on
an element starts interaction mode (blue ring; it takes the arrows, see below); Esc returns to navigation on the same element, and
Esc again goes up a scope. The ring's colour is the one thing the mode changes on screen (and the breadcrumb's, per R-409
A6).
Arrows need Enter *(conformed to R-409's follow-up answers)*: in navigation mode they always move between siblings, and a
scope's arrow actions (the Figure's pan, Time's step, the compass's tilt and slice, the console's entry list) act only
in interaction mode; its letter and Space shortcuts act whenever the focus is in the scope, in either mode. Shift ×10
and Alt ×0.1 hold on the compass too. Tab lands on the big scope itself; Enter goes in onto its first element, except on the Figure (below).
In interaction mode *(conformed to R-409 G1–G6)* the element takes the arrows; Tab, Ctrl+Z, `?` and the shortcuts keep
their meaning, except while a text field is being typed in, Tab leaving for the next big scope in navigation mode (inside a
window, for its next section), and Enter, like Esc, returns to navigation. On a big
scope itself the arrows move between the big scopes. The Figure, with nothing inside, takes Enter as interaction; the
Legend takes it as nothing. A text field starts typing on Enter; while typing it takes every key, Ctrl+Z (undoing the
text edit) and `?` (a character) included, but Esc and Enter (back to navigation, text kept) and Tab (move on).
A click on a text field starts typing at once, in interaction mode; a click anywhere else ends any typing and leaves the
keyboard in navigation mode, moving the focus only where a rule already says a click does (the console's controls,
R-450 A3) *(conformed to R-456)*.
Focus and keyboard navigation are separate: a window opened with the mouse takes the focus but shows no ring; keyboard
navigation, and with it the ring, starts only on keyboard input (Tab, the arrows, Enter) *(conformed to R-460)*.
After any mouse click or drag the ring is hidden, the focus moving only as the click rules say; the next key press
shows it again where the focus is, so a clicked text field types with no ring until the first key, which shows it
blue *(conformed to R-464)*.
The Home key is Home in both modes, wherever the focus is: Slice centre, Tilt and Navigate reset to the chart preset's
values in one undo step; on the console's log in interaction mode it still goes to the first entry, and in a text field
being typed in it moves the caret *(conformed to R-466)*.

## 08 Lock — the reticle and the pin

Locking (K, or right-click → lock here) does not move the view: it pins the clicked pixel where it is and marks it with a gold
reticle there; "centre on pin" is an optional action, and a setting, off by default, snaps automatically *(conformed to
R-866; was: "recentres the view on that point and marks it with a gold reticle at the centre")*. Every
tilted plane passes through it, so it's the one point that stays still while the picture turns. The compass shows the same point
as a gold pin. Sliders are re-based (see 01). Affine charts compute z_locked directly; nonlinear charts replay Φ and D on the CPU.
K is the Figure's shortcut, acting with the focus in the Figure in either keyboard mode *(conformed to R-409)*.

## 09 Import picture · saved views · record a sweep

Drop a Principia PNG: read its pxpack, show what differs from now, offer restore / only its stain / open side by side. Saved
views as pxpack snapshots. **Recording a time sweep integrates each frame to its own t**, so it's exact, unlike scrubbing.

## 10 Measure — a tool on the figure

Drag a square region on the plot itself; sampled pairs show on it. The side panel shows the method (uncertainty exponent or box
count), the log-log fit and D. The resolution hazard is two buttons: a threshold sweep, and a matched N / 2N pair. **The
measurement path owns `FULL_RETENTION`** (uniform grid, every sample kept) — ruling PL-4.

## 11 Research — first pass (v2)

Periodic-orbit seeding from spiral cores (checked against the Šuvakov–Dmitrašinović catalogue); continuation along a parameter,
with stability from the monodromy matrix's Floquet multipliers (fold: a multiplier crosses +1; period-doubling: −1);
Poincaré return map on syzygy crossings (w = 0), a chosen shape-sphere great circle, or a Jacobi-coordinate hyperplane
*(conformed to R-127)*; side by side with a linked cursor and navigation.

## 12 Console

The footer opened: severity, time, source, message; filters; copy and clear. The same stream as the profiler's telemetry.
Errors open it automatically. Its height drags and it has a maximise toggle (M); it opens and closes within one frame
*(conformed to R-463)*.
