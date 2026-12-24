# Principia — Dev GUI (egui / F3)

*Status: canonical. Rewritten in step 6 (24 Sep 2026). This is the single source of truth for the **developer GUI**: the
egui debug layer over the wgpu render, toggled with F3. It is the native app's UI and v1 web's, with every feature; a
separate final UI, if there ever is one, is v2 web's (R-571; was: "It is not the final UI, but it has the same structure
and every feature."). It is the interface of the native app **and of v1 web**, the whole native app compiled to run in the
browser, with the same interface, features and stains (R-571). A production TS GUI, if there ever is one, is v2
web's, a separate product designed later; it would re-skin the same operations through the same contract
(`principia_gui_state_contract.md` §1, §7). Was: "The production (TS) GUI is out of scope; it re-skins the same
operations through the same contract".*

*Sources, in order of authority: `decisions.md` rulings, then `gui/design/GUI_DESIGN_NOTES.md` (the reviewer's design
notes), then the twelve artboards in `gui/design/`. The notes win over the pictures, and a ruling wins over both. Where the
notes and the corpus disagreed, the entries (RQ-20 to RQ-24) are ruled by R-64 to R-68. §G13 lists where a picture is
overridden.*

*Building the dev GUI on the mock engine (R-390), the sources rank `decisions.md`, then the design notes, then the
artboards, then this spec, then `principia_gui_state_contract.md`; the higher wins where they disagree. R-68 still makes
corpus values win over artboard values, as §G13 lists; the order governs layout, look, feel and behaviour.*

*Part I covers the GUI as a whole. Part II is the stain editor, the typed node-graph editor over the composition algebra. It conforms to `principia_colour_composition.md`: where the two overlap, the composition spec
is authoritative on semantics and this spec on interaction.*

**Vocabulary.** A **stain** is a composition in `principia_colour_composition.md`'s sense: the graph that colours the
data. The two words name one object. The **figure** is the rendered slice.

| artboard | screen | section |
|---|---|---|
| `01_main.png` | Explore, the everyday view | §G2 |
| `stain_editor.png` (`docs/gui/design/`) | Stain, the node-graph editor | Part II |
| `03_chartbuilder.png` | Chart builder | §G7 |
| `04_windows.png` | Profiler, Export & share, Display, Run | §G5 |
| `05_inspectors.png` | Inspector: one IC, its trajectory, one timeline | §G8 |
| `06_legend.png` | Legend, generated from the stain | §G6 |
| `07_keyboard.png` | Keyboard (a design note, not a screen) | §G3 |
| `08_lock.png` | Lock: the reticle and the pin | §G4 |
| `09_importrecord.png` | Import picture, saved views, record a sweep | §G9 |
| `10_measure.png` | Measure, a tool on the figure | §G10 |
| `11_research.png` | Research, first pass (v2) | §G11 |
| `12_console.png` | Console | §G12 |

---

# Part I — The dev GUI

## G1. Rules that hold everywhere

- **egui is a toggleable debug layer (F3) over the wgpu render.** Natively, egui-wgpu shares the engine's `wgpu`
  context and paints onto the same surface (`principia_gui_state_contract.md` §1). In v1 web egui runs in a wasm
  context of its own on the main thread and paints its own canvas above the figure's `OffscreenCanvas`, which is
  transferred to the engine's worker once at startup, with no shared context or surface and no compositing; `set_field`
  and the snapshot cross between the two contexts as serialised data (R-620, closing RQ-551; gui_state_contract §1).
  *Was:* "egui-wgpu shares the engine's `wgpu` context and paints onto the same surface" (true natively only; gui review 5661813927 of PR #293, G5).
- **v1 web is this GUI (R-571).** In the browser the app is the same: the same windows, controls, features and stains,
  with no separate interface design. Where the browser cannot do something the native app does, the app says so where
  the native app has the feature: the control is shown disabled, with a note that the browser cannot do it, as the
  Run window's math-mode control is; it is never removed, moved or redesigned. Which features those are follows from what v1 web may cross, two lists enforced in CI: the three engine-state crossings and the platform list (`principia_systems_architecture.md` §3). The gaps with no native control to disable are crossed: runtime-authored colour occupants come from files the user picks or drops, the browser having no folder to scan, kept in the page's storage; persistence across reloads is the page's storage; `prin profile query --live` reaches the page by its own transport.
- **With the layer hidden, the figure fills the window (R-406), by one of two modes (R-468).** **Extend**, the
  default and R-406's fill: F3 hiding egui makes the figure fill the whole window, showing more of the field at the
  same scale in every direction, never the shown view stretched: each point of the field keeps the screen position it
  has in the shown layout, so the figure's rect there is unchanged, and nothing already computed is invalidated.
  **Fit**: the view's square, `UV ∈ [0,1]²` at the current `(z₀, q₁, q₂)`, is scaled uniformly to the window's shorter
  side and centred, never stretched, its extent ratio kept, and the rest of the window is the canvas background; the
  larger screen scale asks for finer quads (the screen floor, REQ-REF-011). Either way it is a view change, not an
  edit: hiding and showing send no `SetField` and add no undo entry; showing the layer returns the normal layout, in
  either mode, with nothing moved. The mode is chosen in View › **F3 fills by: Extend / Fit** (§G2's top bar) and kept
  for the session, each launch starting at Extend; present mode follows it, and an image export, a snapshot and a
  share link name it in their sidecar, `f3_fill=extend|fit` (R-472). Past the chart's `[0,1]²` each axis extends by its declared type
  (affine, periodic, pole-crossing or bounded, the default), and a pixel whose `Φ` fails or whose state fails
  validation is classified forbidden (R-407, `principia_chart_decoder_contract.md` Part 3), drawn as the canvas
  background in a presentation view and with the hatch in the debug view (R-467; next bullet). Extension is free for
  every affine chart, the latent chart and the flat and body-plane slices, tilted or rotated, planes onto which the
  square is only the current window; the types and the fallback matter for the charts whose square is their whole
  domain (the warp, the mass simplex, the Burrau family) and for custom physical-quantity axes (R-468, clause 4). The
  screen lane is the one exception to "nothing moves": `ctx.screen.uv` and `ctx.screen.pixel` are taken over the
  figure area as shown, the full window with the layer hidden in Extend and the scaled square in Fit, so a stain that
  reads them (the UV-view debug preset among them) draws differently over the shown rect when F3 toggles; in Extend the
  figure is identical over the shown rect for a stain that reads no screen-lane field (R-407, A4;
  `principia_coordinate_conventions_note.md`). *Was (R-406, R-407):* "a pixel whose `Φ` fails or whose state fails
  validation is hatched as forbidden"; "the full window with the layer hidden"; "the figure is identical over the shown
  rect"; one mode. **Past the square with the controls shown (R-537):** the extension is a property of the chart, not
  of F3: pan and zoom reach it with the layer shown, Extend only adding window area, and wherever the view lands it
  renders with no gaps (§G2, "Past the square with the controls shown").
- **Presentation views draw no hatch (R-467).** The outcome view, the Chazy stains, every other stain that is not a
  debug view, the figure filling the window with F3 and present mode are presentation views. In them a pixel that is
  not part of the chart (past `[0,1]²` a state that fails validity or an axis beyond its bounded edge; inside the
  square a validity failure, a decoder bug, §G12) draws the plain canvas background, the colour the window is cleared
  to, with no hatch, legend key or share, as the area outside a map is blank; and NaN, `±∞`, `sim_failed` and
  `decode_failed` are never a category: NaN, `±∞` and `sim_failed` draw R-446's black `#141418`, and `decode_failed`
  draws blank (R-511; *was:* "they draw R-446's black `#141418`"). The debug views show them, View › Debug view
  all three at once (§G2), and the Chart builder's Domain preview keeps its hatch and its "forbidden in view: N%", a
  diagnostic for building charts (§G7). **R-470:** such a pixel is blank, the view's background, in every view, never a
  palette colour, the outcome view included; the hatch outside the debug views is only the optional Overlays › Chart ›
  forbidden region, over those pixels alone; NaN, `±∞`, `sim_failed`, `decode_failed` and the classification behind
  the hatch show only in the debug views; a `decode_failed` sample the chart does not classify draws blank too, and
  `sim_failed` keeps `#141418` (R-511). *Was:* "(whether a `decode_failed` sample the chart does not classify is blank
  instead of `#141418` is RQ-379)".
- **A chart never leaves the manifold (R-469).** Every pixel is a valid three-body system or explicitly not one, and no
  chart, tilt, slice or extension integrates a state that is not a system. Navigation stops at the edge (§G2).
- **Contract first.** Every control reads a `Snapshot` and sends a typed `SetField`. Nothing touches simulation internals,
  and data flows one way: UI → `SetField` → core → snapshot → UI (gui_state_contract §1, §2). **Undo and redo live in the
  contract** as a history of typed `SetField` edits, shared by every GUI (R-52). A drag coalesces into one entry (R-96).
  Playback never enters undo: the GUI's clock advances the playhead through a `SetField` marked "no history" (R-101).
  The top bar shows the undo depth; Ctrl+Z undoes from the contract's history.
- **Navigation is chart construction.** There is no camera object: pan, zoom and slice edit `z₀` and the basis
  (`principia_chart_decoder_contract.md`, design axiom 6; canonical_spec §9, invariant 4). No control, window or log line is named
  after a camera.
  In a **result view** (R-572, § "Result…") zoom and pan are display magnification of the stored result pixels, each
  cell a square: they construct no chart, edit no `SimConfig` field and no sim key, and enter no undo history; *Explore
  from here* builds a live view from the result's own `SimConfig`, bitwise (gui review 5627122883 of PR #283, G1;
  applied per R-369).
- **Every preview of the slice keeps the viewport's aspect ratio** — square for the slice. No preview may stretch or crop it.
- **The figure is never covered.** No toasts or labels over the plot. Warnings go to the footer console (§G12). The hover
  label and the lock reticle are the figure's own marks, not notifications. The one control over the figure is the
  **Home** button in its top-right corner, by the human's words (§G2's Figure, R-466 K7). **R-539:** the rule is about
  the generic GUI panels and chrome (windows, panels, toasts, notifications and the GUI's own labels); figure-level
  marks may cover the figure: the trace and its icons, contour lines and the line system's other lines, icons for
  points of interest, the icons pinned to the view's edge (R-538) and the red ✕ pick marker (R-537), as the hover
  label and the lock reticle are the figure's own marks.
  **Badges go in the chrome or the status line, never over the figure (R-523; a badge is GUI chrome, not a figure mark, R-539).** The decoder badge, and every badge
  that says what the figure is or how it was recreated, sits in the figure's header strip, the chrome at the top of the figure region
  above the plot and outside it (§G2's Figure). *Was:* "The decoder badge in
  the top-left corner (§G2's Figure, R-479 D4) is applied meanwhile as a second mark; whether it may be is RQ-387."
  (stale value, replaced by R-523).
- **Text is labels and values.** No subtitles, captions, formulas beside values, summary lines or gesture hints; what
  helps is a hover tip of a few words, and a note shows only for what is happening now (a refusal, an error), short.
- **Dark default egui theme, Ubuntu / Ubuntu Mono.** It's a dev tool; there is no styling beyond egui's own.
- **Not in the dev GUI:** Chazy subtitles (captions over the figure), and the object-based stain desk. The Stain mode is the plain node-graph editor
  (Part II).
- **Sim key or not.** Each control knows whether its field re-integrates (sim key) or is live (render key), and warns per
  field from the caching blast-radius table (gui_state_contract §2).

## G2. Explore — the everyday view (`01_main.png`)

**Top bar.** Menus (File, View, Windows, Help; File holds, after **Import picture…** (§G9), **Make a result…** and
**Open result…** (R-572, § "Result…"; gui review G5 of PR #283, applied per R-369); View holds, in order, **Home**, its first entry, R-466, a separator,
**F3 hide**, **F3 fills by: Extend / Fit**, one row of two radio options, R-468, **Debug view**, a check entry, R-467,
**Save view as chart**, R-475, and **reset layout**, R-462); the mode switch **Explore / Stain**; **Overlays ▾**, with a count of how
many are on; its lines groups (contour sets, axes) below the toggles, the all-lines row carrying the count; **Run…**, **Profiler…**, **Export…**; the keyboard breadcrumb (§G3); status: `t`, fps, frame ms, quad count,
`budget-bound` when the frame budget binds, undo / redo depth, and, while the bound occupant is a pair
measured not to work, that pair's warning, the integrator contract's measured text (R-615, closing RQ-525: "the
Problems panel" of R-561 is the status line and the Run window).

**Overlays ▾** holds the toggles, grouped, the first fifteen each with an Alt+digit shortcut (the five quad toggles after quad lines have none), plus **all off** and **save as default**:
- Quadtree (the Debug group's first entries): quad lines (each quad's border, coloured by where the quad is, so a quad in flight is the
  Computing colour), texel grid, quad labels (address and level), queue ranks, cancelled quads, cache state (held, from the cache, drawn
  stale from an ancestor). Each is lines of the overlay pass, never a node of the stain graph.
- Debug: the diagnostics, each off by default: depth colouring, priority heatmap, unresolved (each resolved quad's
  footprints over `tau`, undetermined or exhausted, or on a seam, outlined, with the ensemble-spread readout), split / merge
  activity, substep density, substep-cap hits, NaN / invalid pixels, energy drift.
- Chart: forbidden region (the chart's domain function, R-26), Burrau lattice (primitive triples), outline the
  chart's primary square (R-552, RQ-408 (a)): one toggle with one state, on by default and drawn whatever its state
  while a debug view is the figure, as RQ-461's reconciliation rules it (R-556), outlining `[0,1]²` of the chart's own
  parameters as a figure mark (R-539) where its edge is in view.
- Trace (R-541 G2): trace under cursor (`T`), kept traces (`⇧T`), syzygies (`Y`), end event icon, off-screen icons
  pinned to the edge, repeat in wrapped copies, outline the chart's square, and a **Trace…** button, which opens
  `Trace…` (§G5). A trace is an overlay, so it lives with the overlays. Each item is the trace's own setting in
  `Lines`' state (R-538 I1), the same field as `Trace…`'s and the Trajectory panel's marker chips, one undoable
  `SetField` from any of the three, re-integrating nothing: every setting is set in at most two places, Overlays ▾ ›
  Trace holding view toggles of the same fields (R-556, RQ-460 (a)). The outline's entry reaches Overlays › Chart's one
  outline toggle, one state, on by default and on in the debug view (R-556, RQ-461; RQ-408, R-552). *Was:* "(RQ-460,
  its option (a) applied meanwhile, R-541 P4). The outline's entry is built only once RQ-408 is ruled, and as it rules
  (RQ-461)." The group comes after Chart: the Stain
  group it follows in the file has gone (R-509, above).

*Was (before R-476):* "- Chart: forbidden region (the chart's domain function, R-26), grid, Burrau lattice (primitive
triples)." and "- Stain: class edges, `t_end` contours." The grid and the `t_end` contours are presets of the line
system now, under Lines ▾ (R-476, L2). *Was (before R-509):* "- Stain: class edges." Class edges are the line
system's preset too (R-509), so Overlays ▾ has no Stain group.

Each entry is drawn by the overlay pass, above the stain's image, and sorted by Part II §12.1's rule into the overlay pass's own shader (Tier 1, derived from the address), a sim shader (Tier 2,
already resident) or a quad debug shader (Tier 3, a scheduler verdict). The Overlays menu and the Display window (§G5)
replace the corpus's global display bar (R-67). The Chart group's "forbidden region" and the Debug group's
"NaN / invalid pixels" are diagnostics the person turns on, off by default, beside View › Debug view (R-467, applied per
R-369); whether they stay beside it, go, or show only while it is on was RQ-374, ruled by R-470: **forbidden region**
stays, off by default, and draws the hatch over exactly the pixels the chart classifies as not a system (blank pixels)
and the `decode_failed` samples, blank too (R-511), and nothing else, in any view; **NaN / invalid pixels** draws only while a debug view is the figure (View › Debug view
on, or a debug-catalogue stain), dimmed with a tooltip saying so otherwise (RQ-374's option (c), applied per R-369).

**The debug view (R-467).** View › **Debug view** switches the figure, over whatever stain is active, to the one view
that shows what the presentation views leave out: every system pixel as the stain draws it; a pixel the chart
classifies as not a system with the hatch, `debug_invalid`; a decode or sim failure with `debug_invalid`; NaN and `±∞`
with a style of their own (REQ-COL-110; not magenta, which sits at τ from escape body 2, R-505). The legend gains a
"Debug" key, its three entries "forbidden (chart)", "decode or sim failure" and "NaN / Inf", each with its count of the
figure's pixels and their share, drawn always (§G6; colour_composition §6). It is a render-side toggle sent as a
`SetField`, undoable as an Overlays ▾ toggle is (R-69), re-integrating nothing (gui_state_contract §2; applied per
R-369). *Was (R-467 D5 as first ported):* "marked 'no history': a view, not an edit, adding no undo entry". It is off at
launch, keeps its state through F3, present mode and both fill modes, and has no key of its own; the View menu reaches
it from the keyboard (§G3). On the mock its forbidden pixels are the region the test hook flags (`PRIN_MOCK_INVALID`,
R-467 D8).

**Lines ▾ (R-476).** The line system of `docs/design/principia_lines.md`, a separate system, not a node of the stain
graph, drawn over the finished figure: contours of any expression over chart, latent and payload quantities, the hover,
pinned and kept traces, the axes (frame, ticks, labels, titles), grids and style presets. The menu lists the contour
sets and axes with their visibility (the traces are in Overlays ▾ › Trace, the Trajectory panel and `Trace…`, R-541;
R-556, RQ-448 (a), Lines ▾ keeping the rest), opens the contour-set editor and the style library, and holds the presets,
among them **Grid** (contours of the chart's own axes), **t_end** (`t_end` at the playhead) and **Class edges**
(contours of the stain's categorical field, the edges between pixels of different class, R-509), which were Overlays
toggles. Lines belong to the figure: they stay with F3 and present mode and are in exports; wherever the view
reaches past the square, the controls shown or hidden (R-537), they continue wherever the field exists and never pass
through a pixel that is not a system. *Was:* "under F3's Extend they continue wherever the field exists".
Editing a line is one undoable
`SetField` that re-integrates nothing. Mock-ups: `docs/gui/reference/lines/`. Its six open questions are ruled (R-509,
ruling RQ-377): a contour expression is typed in the stain's expression syntax; the playhead reads any payload field
the generation root's ledger declares; a trace fades off the plane by the proxy where the chart defines one, and
elsewhere fades by the general off-plane distance, the distance in `z` from the trajectory's encoded point to the
slice plane under the pulled-back mass metric `g = Jᵀ W J` (R-596, closing RQ-522; `principia_lines.md` §8; REQ-GUI-266,
TASK-M8-54), and until that lands does not fade and its settings say so (*was:* "(the general distance waits on
RQ-522, its metric on `z`, which RQ-341's ruling, R-550, leaves open; *was:* "waits on RQ-341")"); a trace's tick labels win
over contour labels; class edges are a Lines preset; a new contour set takes Screen contour, smart ink opt-in.
In the keyboard tree the lines entries are Overlays ▾'s own, after its toggles; the contour-set editor and the style library are windows (§G5), their sections reached with
Tab. A chart may add lines of its own to the menu: the free-fall plane lists its landmarks and its equator (`η = 0`)
under their own heading, on that chart only, and the side-ratio plane its landmarks and its collinear edge. On the mock, which has no line system, the lines groups of Overlays ▾ are shown
dimmed, their count 0, the tooltip saying the line system draws on the real engine.

**Trace settings (R-538).** The **`Trace…`** window (§G5) holds every trace setting, the Trajectory panel's Trace
section the everyday ones and Overlays ▾ › Trace the view's toggles (R-541 G1, G2, G4), in this order, with their defaults
(`principia_lines.md` §8): **Icon set** (Principia; Arrows, Pictures, Orbits; "Compare icon sets" draws the table),
icon size (1.4×), syzygy markers (off) and their style (from the icon set: o–o–o in Principia; Three in a row, Line
and bead, Numeral tag, Crossing tick, Eclipse), fade stutters (on), leaving / re-entering the chart's reach (on), end
event icon (on), "Off-screen icons: pin to the edge (faint). Untick to hide them." (on), leaving / entering the window
(edge chevrons, off), seams (θ wrap, off), join jumps with a dotted line (off), length (to the head, everything from
`t = 0`, while played or scrubbed; to its end otherwise, R-538 TF3), tail only (off; tail Δt 3 when on), show the rest faintly (off), head marker labelled with its time (on), time
ticks (every 2, labelled), direction arrows (filled triangle, 8 px, every Δt 1.0), width (2.2 px) and colour (the hover
and pinned trace fixed `#FFF27A`; kept traces the trace palette in turn, `#7FE3FF #FF9EC4 #B7F28A #FFB86B #C9A7FF
#9EF0D2`; or **Ramp along time**, R-538 TF4: the ramp's preset, Sunset by default, Viridis, Magma, Ice, Ember, Aurora,
Mono or Custom… with three colour stops, a Reverse toggle and a preview bar). Each is `Lines`' state, one undoable `SetField` that re-integrates nothing (R-476 M5), and each control is in
the keyboard tree as a window's or a panel's others are (§G3; R-541). The icons are figure marks (R-539). A click on a pixel
that is not a system starts no trace and draws the red ✕; hover there shows the readout and no trace, and draws no ✕
(R-537 EX5, R-538 TM8). A trace of the default length (to the head) not being played or scrubbed is drawn whole, to
its end, with no head marker; while the Time panel plays or its scrubber is dragged it is drawn to the head (R-538
TF3); a `Window` or `LastDt` length is kept as chosen, paused or not (RQ-427 (a), R-553). The ramp is the trace's style, saved with the view and exported, never the stain's palette (R-538 TF4). The
trace's readout gains "past the domain's end: N samples" on a curve axis (R-538 J5; RQ-425 (a), R-553), and its count of
samples that are not a system reads "not a system: N samples", "in forbidden: N samples" only while a debug view is the
figure (RQ-417 (b), R-553 K1). *Was:* "length (to the head,
everything from `t = 0`)" and "colour (the hover and pinned trace fixed `#FFF27A`; kept traces the trace palette in
turn, …)", with no ramp control. *Was:* "A click or hover on a pixel that is not a system starts no trace and
draws the red ✕ (R-537). A trace not being played or scrubbed is drawn whole," (gui review 5594407176 of PR #263, G1
and G2: only a click draws the ✕; RQ-427 (a); applied per R-369). *Was (R-538 I2, before R-541):* "Each trace's entry
in Lines ▾ holds its settings, in this order," and "each control is in the keyboard tree as Lines ▾'s others are
(R-476 M13)".

**Trace playback and icon placement (R-569).** Three rules, each in `principia_lines.md` §8 with its transcription
from the demos in the trace-playback demos (2026):
- **A new trace while playing restarts at `t = 0`.** Under "With the playhead", while the Time panel plays, a hover or
  click that integrates a different IC starts the new trace's own head at 0 and runs it at the transport's rate;
  paused, the head does not move; a pan, zoom or re-projection of the same trace never restarts it. Each of the Time
  panel's own controls that jumps its playhead (the scrubber dragged, the scrubber clicked to a time, a step, and the
  loop's wrap to 0; the Time bullet below) puts the trace's head back on the playhead (R-617, applied per R-369;
  `principia_lines.md` §8). *Was:* "a hover or click that integrates a different IC sets the playhead to 0 and keeps
  playing; paused, the playhead does not move" (R-569 ruling 1 before R-617; gui review 5661813927 of PR #293, G1). Only a new run restarts: a hover into a repeat of
  the shown system, or a click that pins the trace the hover already shows, integrates no new run and restarts nothing
  (R-616, closing RQ-533). Only the trace's own marker restarts (R-617, closing RQ-534): the new trace's head starts at
  0 and runs at the transport's rate while the transport plays; the figure's global playhead, the Time panel's, and
  the field's live march are untouched, hovering never restarting the field. *Was:* "(RQ-534 (a), applied meanwhile:
  the restart is the Time panel's playhead)".
- **Paused at `t = 0`, the trace is drawn dotted.** Paused, not scrubbed, the playhead at exactly 0: the trace is drawn
  (every trace shown, kept traces and repeats included) to its end as TF3 has it, but its line is dotted (round dots in
  its own colour over their halo, the gap scaled with the width), marking it as not yet played; its markers and icons
  draw as usual; the legend's trace block keys it (§G6). It is neither the dashed "unreliable" stretches nor the
  join-jumps line.
- **Every icon is wholly on screen.** Every event, start and path icon of each shown trace (hover, pinned or kept) is
  moved inward just far enough that its whole drawn extent, measured from what it draws, halo included, at its rotation
  and size, lies inside the view; faint only when its point is off screen and pinned; the start icon pinned like the
  others; a repeat's icons never moved or pinned; an icon larger than the view on an axis centred on that axis (R-616,
  the words; *was:* "(RQ-533 (a), applied meanwhile)"); the seam ticks and direction arrows are line marks and unchanged.

**Left: "Manifold view" is ONE group.** Chart, navigation, centre `z₀`, slice and tilt, and rotation are one thing: how you
view the manifold. **No trace controls** (R-541 G3): nothing about a trajectory is in the left panel, which is about
the chart; the kept trajectories are the Trajectory panel's tabs and `Trace…`'s list.
- **Chart:** the preset, named by its axes (e.g. "z_α × z_β", never a nickname); the two basis vectors `q₁`, `q₂`, each with
  an edit button, a basis the user types kept as typed, a mirrored tilt on its own target included: the app never
  rewrites it (R-858); **Chart builder…** (§G7). When the chart is the shape sphere,
  the section also shows the **projection selector** (equirectangular, or an equal-area alternative) —
  `principia_chart_reference.md` §3.3 (R-113). There is no hemisphere toggle: the shape sphere chart is the whole sphere,
  always (R-544). *Was (R-113, R-412, the toggle removed by R-544):* "and the **hemisphere toggle** (one hemisphere, or
  both with the redundancy flagged) …; with one hemisphere drawn, φ's span runs from the pole to the equator (R-412)".
  **Save view as chart** (R-475), a button after Chart builder… (and on View ›), commits the current view as a named
  custom chart: a latent view as the oblique chart `(z₀, q₁, q₂)`, a curved one as its parent chart, slice centre and
  tilt (map, angles, targets). It is one undo entry, makes the saved chart active (reproducing the view bitwise at zero
  tilt) and adds it to the preset selector's **Saved** group, named "Saved <n>", renamed inline, its provenance (parent
  chart, map, angles, targets, and a latent view's `q₁`, `q₂`) shown beside it; it is then tilted, sliced and saved like
  any chart, so tilts compose. Saved charts are the GUI's own settings, kept across sessions, deleted as a preset is
  (§G7), at once and not undoable; deleting the active one leaves the view as it is, the picker naming it "unsaved
  chart" with its provenance until another chart is picked or it is saved again (R-475 L3). A latent view saved at a
  tilt offers as its targets the named dimensions other than its first parent's axes, each projected off the saved
  plane and normalised (listed as "<name> ⊥" where the projection changed it, with the hover tip "projected off the plane"), the vanishing ones dropped, and both
  maps act in the orthonormal frame of the stored pair and the target, carrying the stored pair (R-514); a saved
  curved chart's target dropdowns offer its saved target too, a new tilt into it composing the rotations (R-513).
  *Was:* "A latent view saved at a tilt keeps its Tilt section dimmed meanwhile, its tilt waiting on RQ-404; a saved
  curved chart's target dropdowns do not offer its saved target, which waits on RQ-403 (R-475 L4, L5)."
  With an energy-type axis (`E`, `L_z`, `K`, `KE`)
  or, on a Chart-builder chart, any physical-quantity axis (R-506), the section offers each such axis's **mapping**,
  warped (the default, every pixel feasible) or linear (an affine axis, its infeasible pixels blank), one undoable edit
  that re-integrates (R-471): one row per axis after Save view as chart, each two radio options, in that keyboard
  order (R-471 H10). *Was:* "With an energy-type axis (`E`, `L_z`, `K`)".
  On an `(L_z, E)` chart with softening on, the `E` axis is labelled as Newtonian energy, which is what it reads, so a
  pixel's start never depends on `ε` (R-791; `principia_chart_reference.md` §2.1).
  A shape-chart preset centred on the equilateral (Lagrange) point, at rest, sits among the chart presets, no new chart type, so
  that view is one click away (R-798).
  **Links (R-478):** one compact row, `Links: softmax·tanh (μ_max 5) · sigmoid · sigmoid (q_max 2)`, the masses, the
  configuration and the momenta, each by its link's display name with its tunable parameters' active values (the
  configuration one item while α and β use one link family, `α tanh / β sigmoid` when they differ), and a
  **Decoder…** button that opens the Decoder window (§G7a). The row is tinted amber whenever any block is off its
  default, its tooltip naming the blocks, so a non-default decoder is never invisible. The links are the decoder's,
  not the chart's: no chart edit changes them (R-478, W1), but for one: loading a chart preset or a saved chart that
  pins links applies its pinned links with it, with a notice (§G7's presets; R-516). *Was:* "no chart edit changes
  them (R-478, W1)." (stale value, replaced by R-516).
- **Navigate:** centre `(u, v)`; zoom (log₂, relative to the preset's window, the `log₂(σ_h / σ)` of "Resets and Home"
  below, R-466). With the depth readout, the precision warning and the lock row (the next
  two bullets) that is all it holds, with the reset beside its heading (R-466): no grid of `z₀` values, which repeated
  the Slice centre sliders (R-457). Its **reset** returns the centre `(u, v)` to the chart preset's centre and the zoom
  to the preset's window, which the zoom row reads as × 1.00 (R-466).
- **Depth readout** (`2^-k`, quad level) **and a precision warning**. The warning is **raised by events** (R-54):
  `DECODE_SWITCHOVER` firing on visible quads, and `AT_F32_FLOOR`. It is never tied to fixed depths. The artboard's readout
  is "f64 · 7 digits left · linearise decode".
  A saturation collapse raises no warning (RQ-553, decided per R-369; `principia_deep_zoom.md` §4): at a quad that has
  at least one collapsed adjacent pair, every one of which lies along an in-plane direction whose f64 `J_D` column is 0,
  the pair's f64 sample points being distinct, neither event raises it, the bands along the axes included; the genuine
  floor and a switchover at `ℓ_switch` with no collapsed pair still do (REQ-GUI-012). *Was (fix round 3):* "at a quad
  every collapsed adjacent pair of which lies along an in-plane direction whose f64 `J_D` column is 0, the pair's f64
  sample points being distinct, neither event raises it, the bands along the axes included; the genuine floor still
  does (REQ-GUI-012)." *Was:* "at a quad where f64 `J_D`'s columns along the view's plane are 0 while its f64 sample points
  are distinct, neither event raises it; the genuine floor still does (REQ-GUI-012)."
- **Lock:** a "● locked" badge with **unlock** and **centre on pin**, the anchor's value under it; free, "○ not
  locked", its hover tip how to lock (§G4, R-866). Sliders are **re-based to the anchor, not frozen** (§G4).
  *Was (before R-866):* "a "● locked at z_locked" badge with **unlock**".
- **Slice centre** (named "Centre z₀" before R-457): eight sliders, `z_α, z_β, z_q0…z_q3, z_μ1, z_μ2`, each with its
  number box beside it. Moving the slice along its normal is the slider of the normal's dimension, the cube's D axis
  (R-457, R-459). Its **reset**, beside its heading, returns every out-of-plane coordinate of `z₀` to the chart preset's
  base point, the six coordinates off the preset's axes, tilted or not (R-466, K2). On every chart (R-473, T6) the
  sliders of the coordinates its axes do not set are its hidden coordinates and move the slice centre along them, each
  through its latent control (a mass through its logit), the physical value at the centre read out beside it (the
  masses on the shape-sphere chart, applied per R-369); the stop (below) holds. The sliders of the coordinates a curved
  chart's axes set (on the shape sphere `z_α`, `z_β`) stay in the section and the keyboard order, read-only and
  dimmed, each showing the centre's value, with the tooltip "set by the chart's axes: pan to move it" (R-473, J11).
  **The slider span (R-920, ruling RQ-679; a definition, R-72):** a latent slider's span is 2: rail `[−1, 1]` free,
  anchor `± 1` locked. A held physical coordinate's slider spans its sibling axis's full range at the chart's home
  window (`principia_chart_reference.md` §4.5): the held `ν₀` over `[1/32, 31/32]`; the held `L_z` over
  `2√(2·K_max)`, rail `[−√(2K_max), +√(2K_max)]`; the held `K` 1 in its warp coordinate `t` (`K_max` on a linear axis),
  its handle in `t` and the rail, fixed per preset, drawn evenly in `t`, its number box in `K`; a slice moves the handle, not the rail. Under a lock each anchor runs over `±` half
  its span. The span is fixed per chart; a pan, a zoom or a slice never changes it. It is what R-507 divides a tilt's
  hidden offset by.
- **Tilt** (named "Slice & tilt" before R-457): "tilt `τ₁` into [X]" and "tilt `τ₂` into [Y]", each a slider with its
  number box and a dropdown that picks the latent dimension the angle tilts into, and the rotation `γ`. `τ₁` tilts the
  horizontal axis `q₁` toward `e_X` and `τ₂` the vertical axis `q₂` toward `e_Y`: `u₁ = cos τ₁ e_a + sin τ₁ e_X`,
  `u₂ = cos τ₂ e_b + sin τ₂ e_Y`, then `γ` turns them as before (`View::basis`). A dropdown offers only the dimensions
  not in the plane (not `e_a`, `e_b`); both default to the slice normal, the cube's D axis, which is today's one shared
  target, so the defaults draw what the code drew before. Changing a target while its angle is non-zero re-tilts into
  the new dimension, one undoable edit. There is no step slider: it set `z₀`'s component on the slice axis, which the
  Slice centre slider for that dimension sets (R-457). Its **reset**, beside its heading, sets `τ₁`, `τ₂` and `γ` to 0;
  it changes neither tilt target nor the H, V and D choice (R-466).
  **The map (R-474):** "map: Tip as sheet / Lean each axis", two radio options after `γ`, Tip as sheet the default.
  With one target (`X = Y`) and both angles set, Tip as sheet turns the plane rigidly by `m = √(τ₁² + τ₂²)` about the
  in-plane axis perpendicular to `(τ₁, τ₂)`, orthonormal, and Lean each axis is the formula above; otherwise the two are
  the same. Under Tip as sheet each angle runs over ±180°, not clamped at 90°; under Lean each axis over ±90°, and choosing
  Lean each axis clamps an angle stored past ±90° to ±90°, its sign kept, in the same undo entry as the map change
  (R-474 K15). In the keyboard order the two radio options follow `γ` and precede the Tilt reset (R-474 K7). The map is
  `SimConfig`'s `tilt_map`, one undoable edit, and neither the Tilt reset nor Home changes it. **Every chart (R-473):**
  the section tilts every chart, curved ones included, the targets offering the chart's hidden coordinates, the
  rotation acting on the chart's own parameters (`principia_chart_decoder_contract.md` Part 4), in units that do not
  depend on zoom: each screen axis in its full range at zoom 1, the hidden coordinate in its slider span (R-507). The
  shape sphere's targets also offer the physical `p_λ` components `p_λ,x` and `p_λ,y`, the one exception to R-473 J2's
  hidden coordinates, once REQ-CHART-084 defines them and not before, the readout naming the physical target (R-554
  L5, RQ-474 (a); REQ-GUI-350).

**Resets and Home (R-466).** "Reset" means the active chart preset's own values, never literal zero: the masses `z_μ1`,
`z_μ2` are slice coordinates, and zeroing them would change the physical system. Each reset reads its target from the
preset's definition, which carries, with its pair of axes, a base point, a centre `(u, v)` and a window (the scale at
which the zoom reads × 1.00), defined here and in §G7 by TASK-M6-45 (R-72, REQ-GUI-224); no value is hardcoded.
**The three values (REQ-GUI-224):** a preset's **base point** `b` is a value for each of the eight latent coordinates;
its **centre** `(u, v)` is the base point's two coordinates on the preset's axes, `u = b·e_a`, `v = b·e_b`, so the two
can never disagree (the definition R-466 allows); its **window** is a scale `σ_h > 0`. The preset's **home view** is
`z₀ = b`, `q₁ = σ_h e_a`, `q₂ = σ_h e_b`. These formulae hold for a preset whose axes are two of the eight latent
coordinate axes at one scale, as all six of the mock's are (§G7). What the three values are for any other chart a
preset can hold (an oblique or unequal-scale pair, an axis of another kind, a curved chart) and for a view saved
tilted is not yet defined: RQ-711, for TASK-M8-18. *7 Nov 2026 (R-820, RQ-711 (a)):* a saved preset stores its whole
saved triple `(z₀, q₁, q₂)` as its home view, so Home returns the chart that was saved. *8 Nov 2026 (R-888, RQ-711):* the
saved view itself reads 1×, so on such a preset the zoom row reads × 1.00 at the saved view and zoom is relative to what
was saved. *Was:* "the scale the zoom row reads against on such a preset is still to be named, and RQ-711 stays open for
it." The equilateral preset (`outcome_side_ratio`) is on a chart of its own, so it has a map and a window
in the place of the three values: the side-ratio plane at rest, `(p, q) = (r₂₃/r₁₃, r₂₃/r₁₂)` with bodies counted from 1, over
`[0, 2]²`, the equilateral triangle `(1, 1)` at its centre, the masses equal until edited. A pixel whose three sides break the
triangle inequality is no system and shows the canvas background. The zoom row reads `log₂(σ_h / σ)` and its magnification `σ_h / σ`, so it
reads 0 and × 1.00 at the window whatever `σ_h` is; with no active preset there is no window, and the row reads
`−log₂ σ` and `1 / σ`, `σ_h = 1` (applied per R-369). The depth readout stays absolute, `−log₂ σ` (§G2's depth readout):
it counts the chart's own scale, which a preset's window does not change. On the mock's presets, choosing one keeps
`σ` (applied per R-369), so the row then reads against the new preset's window; the equilateral preset, which choosing centres
and puts at rest, lands on its own window. The values of each preset are §G7's. The
active preset is the one Chart names, tilted or not; with a basis edited out of every preset's frame there is none, and
the resets and Home are dimmed. All three sections are read in the active preset's coordinates, its axes `e_a`, `e_b`
and the six dimensions off them, tilted or not (applied per R-369, R-466 K2): Slice centre's values are `z₀`'s six
coordinates off `e_a` and `e_b`; Navigate's are `z₀`'s two coordinates on them and the zoom `σ`; Tilt's are `τ₁`, `τ₂`,
`γ`. The Slice centre reset sets the six to the base point's; the Navigate reset sets the two to the preset's centre
and the zoom to the window, the angles kept; the Tilt reset edits the basis only, turning the plane about the view's
centre `z₀`, the zoom kept. Untilted, these are the chart decoder contract's split (Part 4): a move across the plane, a
pan within it and a zoom, and a basis edit. Each reset sets only its own values, so it leaves the other two sections
untouched at every tilt, and the three commute: in any order they compose to Home. Navigate's centre row reads `z₀` in
the current plane, along `q̂₁`, `q̂₂`, the coordinates its pan edits; untilted they are the section's values, and tilted
the dimming and the checks compare the section's values, not the row's figures. **Home** is all three resets in
one command: the button in the figure's top-right corner (below), the Home key in both keyboard modes (§G3) and
**View › Home**. It leaves alone the chart preset and its axes (Chart's `q₁` and `q₂` axes, the cube's H and V), the H,
V and D choice and the tilt targets, the time playhead, the stain, and the panel and window layout, and also the lock,
the compass's mode and view, the overlays and the Trajectory panel's pin and kept orbits (R-466 K4). Home and the
section resets leave the links and their parameters alone too, staged or applied: they are the decoder's, and Home
is navigation (R-479, D3). Each reset, and
Home, is **one undoable command**: its edits are sent in one frame under one history key, so one Ctrl+Z restores all it
set, and a command with nothing to change sends nothing. A section's reset is **dimmed** (egui's disabled style, no
click) while the section is already at its home values, within 10⁻¹², and Home, its button and its menu entry while all
three are. A reset drives the compass, its readout, the sliders and the figure live, as any change to the slice does
(R-458), and switches no compass mode. Locked, the edits go through the lock's rule for their kind (§G4), and the lock
and its anchor stay (R-466 K5): a locked Tilt reset, or a locked Navigate reset's zoom, turns about the pin and so may
move `z₀`, so the checks that a reset leaves the other two sections untouched run unlocked. The commands are named
"Reset Slice centre", "Reset Tilt", "Reset Navigate" and "Home" (tooltips, the menu and the `?` overlay).

**Navigation stops at the edge (R-469).** A pan, slice, zoom, tilt or lock that would take the chart's centre out of
`validate`'s layers 2 and 3 stops at the last valid value: a dragged slider's handle stops there and goes no further,
the drag staying live up to it, the compass shows the clamped plane, and the compass's readout adds "stopped at the
edge: <check> (validate layer <n>)" until the next edit. Undo and the contract hold the clamped value.

**Past the square with the controls shown (R-537).** The view is a window onto the chart's extended parameter plane:
with the controls shown or hidden, pan moves the window and zoom scales it past `[0,1]²` in any direction, and F3's
Extend only adds window area; Fit scales the view's own square, wherever it sits, and draws whatever that square holds,
R-472 X2's "with no extension" meaning no window area beyond that square (R-468 E2; R-552, RQ-416 (a)). What is drawn past
the square is the axes' types (`principia_chart_decoder_contract.md` Part 3): an affine chart continues, a periodic axis
repeats, a pole-crossing one continues over the pole with θ shifted by half its period (the shape sphere has no fold at the
equator, R-544; *was:* "the hemisphere's fold shows the mirror hemisphere"), and past a bounded edge or a validity failure a pixel is not a system, blank, the hatch only through
Overlays › Chart › forbidden region. The only navigation limit is the stop above, judged on the centre after the types
fold it: a pan across a seam or a pole never stops. Periodic charts have no zoom-out limit beyond the frame budget
and the baseline cover; the demo's 3× cap applies only to its fixed maps (R-552, RQ-409 (a)). **Never any gaps:** every visible point is drawn at whatever
resolution is available, a quad not yet computed showing its nearest computed ancestor; the only blank pixels are not
systems. Until the first baseline cover lands (launch, a chart switch with no backdrop, or a cold cache with no
snapshot) the canvas background is drawn, and the rule holds from then on (R-552, RQ-419 (a)). **Every interaction works at every visible pixel:** hover, click and pin (R-453), lock, the inspector, the
trace, keep and the readouts. Comments on the figure and the console's pick are not yet specified: the human will
define what a comment on the figure is (where it is stored, how it is placed, whether it exports) and what the console's
pick is, and the rule applies to each once it is defined, a comment pinned in a repeat attaching to the canonical point
and appearing in every image (R-552, RQ-420 (b), RQ-411 (a)). A pixel in a repeat resolves to its canonical chart point, the same system: the readout
shows the canonical coordinates and labels the pixel a repeat, and the trajectory, outcome and inspector are the
canonical system's. A click on a pixel that is not a system integrates nothing and draws a red ✕ where it was clicked, a
transient pick marker and a figure mark (R-539), kept until the next click, edit or the pointer leaving the figure; it
pins nothing and leaves a pin as it is, and a lock there is refused (R-469). Its readout says "not a system" and names
the check that failed (e.g. "a mass ≤ 0"); the label `decode_failed` and its detail show there only while a debug view
is the figure, as is the word "forbidden" (RQ-417 (b), R-553; R-470). Hover over such a pixel shows the same readout and no trace. Repeats of the field are drawn at full strength, because
they are the same systems (R-552, RQ-407 (a)). Traces repeat in every image
in view, fainter, with every marker (R-538, `principia_lines.md` §8). The view state records the centre as it is, on a
periodic axis unwrapped, keys and addresses taking the canonical value (R-552, RQ-406 (a)), so an export, its JSON and its embedded payload reproduce the same window, repeats
included.

**Latent and flat charts: no limit on pan or zoom-out (R-570).** On the latent chart and the flat and body-plane
slices, tilted or rotated, a pan may take the centre anywhere and a zoom may go out as far as asked
(`principia_chart_decoder_contract.md` Part 4): the stop above never fires there for a pan, and the only limits on
zoom-out are the frame budget and the baseline cover, a frame's cost set by the screen, not by the view's extent. **No
control caps either.** The drag, the wheel, the arrows and + / −, the centre `(u, v)` and `z₀` fields, the Slice
centre sliders and Navigate's zoom row all send the value asked for, and the view state records it unclamped; a
slider's span is the range its handle covers, never a clamp, so a zoom past the zoom row's span is kept and shown, the
handle at the end of the rail (REQ-GUI-357). Every pixel is a system at any pan or zoom: no hatch, no blank, no "not a
system" (at the decoder's default links with `μ_max` inside REQ-GEN-038's range, which is capped at 10, η_E off (`None`); R-597 and R-598, closing RQ-536 and RQ-552: under the edge-reaching simplex link a pixel with `M₀₁ < 10⁻⁵` is genuinely degenerate, and with η_E on a pixel whose target energy cannot be reached has no system at that energy; each draws as not a system, with the reason in the readout; *was:* "(at the decoder's default links, η_E off (`None`); RQ-536, RQ-552)"). Far out the field goes flat, because the decoder saturates every
coordinate; that is correct, nothing clamps, rescales, wraps or fades the view to hide it, and the readout states the
decoded system as for any pixel. **Two readout lines name the field's state (their words applied per R-369, gui review 5661813927 of PR #293, G4):**
over a pixel of a quad whose collapse is judged flat along a saturated in-plane axis (R-599, closing RQ-554, "The
readout names the saturated axis"), the hover readout adds the line "saturated along z_μ1", naming each saturated
in-plane axis by its Slice centre coordinate, comma-separated when there are two ("saturated along z_α, z_β"); and
under a regularised occupant, in the energy-drift view, the hover readout of a run that stopped at an event adds the
line "stopped at event" (R-605, closing RQ-528; REQ-TOOL-219), the run drawing as before. Precision is never a navigation limit: the deep-zoom ladder handles it
(`principia_deep_zoom.md` §4). **The reference demos' caps are never ported:** the trace demo, the Listen demo and the
state map prototype (`docs/gui/reference/trace/trace_markers.html`, `trace_sound.html`,
`docs/gui/reference/state_map/state_flow.html`) cap zoom-out at 3× on the sphere and clamp the view to their maps in
`clampView` only because their maps are precomputed images; the app has neither.

**Figure.** Axis labels carry the short axis name and the range at each end. *(R-476: the axes are the line system's,
its Screen preset the dev default; this line is its Ends only preset, offered.)* A **Home** button, a house icon 24 × 24
points, sits in the canvas's top-right corner, inset 8 points (R-466; its look applied per R-369, K7), the corner of
the shown rect below the header strip (R-523, the decoder badge below; gui review G3 of PR #265): a click on it is
Home, never a click on the figure (it pins nothing and starts no pan); it is dimmed while all three sections are home,
and it hides with the layer (F3, present mode). It is the figure's control, not a window's: where the console or an
open window reaches its rect it is not drawn, and a click there is the window's (applied per R-369, R-461; review of
PR #429). **At launch and after Home** (applied per R-369, gui review
5595357065's note on PR #265; accepted by R-559), the chart's unit square [0,1]² spans the shown rect's shorter side, centred in it, at
one scale in both directions, and the extended field is drawn around it (R-537); a resize then keeps that scale and
shows more or less of the field (Layout, below). The orbit's path is drawn from the cursor's IC:
- **The path is `z(t)` through the manifold, projected onto this chart's `q₁`, `q₂`** — not real space. It is drawn by
  the line system (R-476, `principia_lines.md` §8), as the pinned and kept orbits are. This is
  `principia_trajectory_viewing.md` §3's hover trace (the full CPU state, `computeIC`, projected onto the chart's actual
  basis). It is **solid near the slice and faint where it leaves the plane.** The notes add that it is exact in the
  shape-sphere `(θ, φ)` chart, where the chart's coordinates are the shape itself.
- **The hover label names a fate only once it's decided.** Before that it reads "undecided · t `t` of `t_max`". A decided fate is a terminal `state` (escape, collision) or `bounded` at the horizon (payload §2); its labels
  name the bodies 1, 2, 3 and a pair by its two bodies, "collision 1–2", never a pair id, from the one display function
  (R-449; payload §2, "What a person reads").

**The decoder badge (R-479, D4; its place R-523).** A badge in the figure's header strip, a one-line strip of chrome at the
top of the figure region above the plot and outside it, left-aligned, names the chart by its axes and, while any block is
off its default, each block off its default after a "·", for example "z_α × z_β · stick-breaking masses" or "z_α × z_β
· μ_max 4 masses"; at the defaults it names the chart alone. The strip holds the badges and, at its right end, R-621's horizon item
(below), and nothing else (*was:* "The strip holds badges only."; gui review 5661813927 of PR #293, G2). **Where it sits (applied per
R-369, gui review G1 of PR #265; accepted by R-559):** the strip takes its height, one line of the body font with its padding, from the
top of the figure region (the rect `01_main`'s proportions give the figure). **The shown rect (applied per R-369, gui
review G3 of PR #265; accepted by R-559)**, the rect R-406, R-468 and REQ-GUI-229 read, is the whole of the figure region below the strip,
at that region's own aspect, with the field drawn at one scale in both directions across it, as Layout below says
("the canvas showing more or less of the field at the same scale", R-462) and as R-537's window onto the extended
plane has it (never any gaps): there is no centred square, no margin and no gap, and nothing of the strip draws over
it. A window resize or a splitter drag changes how much of the field shows, never its scale. The axis labels' strips
(Figure, above; *was:* "(Figure, below)", reworded, kept here) and the Home button hang from the shown rect, so Home sits in its top-right corner, below the strip.
*Was* (round 1, gui review G1 of PR #265): "the plot is fitted into the rest at its aspect, square for the slice,
centred, and that plot rect is the shown rect R-406, R-468 and REQ-GUI-229 read, so nothing of the strip draws over
the plot and the plot is never stretched" (stale value, replaced by gui review G3 of PR #265, applied per R-369 under
R-523). It hides with the layer (F3, present mode),
as the Home button does, and the figure then fills the window as R-406 and R-468 say. A recreated view that is a fallback (an import that assumed default links, or an embedding that dropped a tier)
says so in the same badge (R-483, X5; R-484, RT3). *Was:* "**The decoder badge (R-479, D4; applied meanwhile,
RQ-387).** A badge in the canvas's top-left corner names the chart" (stale value, replaced by R-523).

**The horizon item (R-621, closing RQ-556; its text, place and visibility applied per R-369, gui review 5661813927 of PR
#293, G2).** The header strip states `T` and the f32 trust time measured for the current view
(`principia_honesty_precision.md` §3.5, REQ-VAL-200, REQ-GUI-398), at the strip's right end, right-aligned, the badges
keeping the left: "T 50 · f32 trusted to t 21.4 · measured for this view", `T` as the Run window shows it and the trust
time to three significant figures; until the current view's measurement has a value it reads "T 50 · f32 trust:
measuring for this view", and when the view's measurement finds no parting before `T` (REQ-VAL-200) it reads "T 50 · f32
trusted through T · measured for this view" (applied per R-369, gui review 5661892857 of PR #293, H4). It is not a
badge, since it states the horizon rather than what the figure is, so R-523's badge rule does not place it, but like the
badges it is chrome in the strip and never draws over the shown rect. It hides with the strip (F3, present mode); it
stays under View › Debug view, which shows the same view's systems; during a preview or a reel's play it hides, as the
decoder badge does (§G9a), since the frames shown are not the current view. It shows only over the live atlas figure,
whose pixels are the f32 run it measures: in a result view (§G5 "Result…", f64, whose own badge already states its "T
50") and on the result side of Compare with live it hides (`principia_results.md` §3.4, §3.5; applied per R-369, gui
review 5661892857 of PR #293, H2). **When the strip is short of room** (applied per R-369, gui review 5661892857 of PR
#293, H3), the badges keep priority, since they say what the figure is, and the item elides first, by one rule for all
three forms: it first drops a trailing "· measured for this view", then everything after "T 50", and if even "T 50" does
not fit it hides; it is never clipped mid-clause (gui review 5661938984 of PR #293, J1; *was:* "it drops "· measured for
this view", then "· f32 trusted to t …", leaving "T 50", and if even that does not fit it hides"). It never overlaps a
badge, a fallback note or "Picture missing…".

**Right: the Trajectory panel,** for the IC under the cursor or a kept orbit (tabs: "under cursor", `#1`, `#2`, `+`):
- **a click on the figure pins that sample's trajectory here (R-453).** A primary click with no drag pins the sample
  under it (a drag still pans); the pin holds the sample's IC, so a later pan, zoom or slice edit leaves it, and a
  click on another point moves it. Hover never replaces a pinned trajectory, and **the cursor moving into the panel
  never clears it**; without a pin, the panel keeps the last sample hovered over the figure until the pointer hovers
  another point. An **unpin** button returns the first tab to following the cursor. The path drawn on the figure and
  the hover label keep following the pointer, pinned or not (the Figure, above); the pinned orbit is the panel's. The
  pin, like the kept orbits, is `ViewUI` state, never undoable; the first tab reads "pinned" while a pin is held
  (R-453, D1 to D3, D5);
- a one-line summary (fate, `t_end`, FTLE, `E₀`);
- real space (CoM frame) and the shape sphere side by side. **The shape sphere turns slowly, with visible x, y, z axes,** and
  switches to an unwrapped (equirectangular) view; a "turn" checkbox stops it. **Both views are interactive (R-453):**
  on real space (and the unwrapped view) a drag pans and the wheel zooms about the pointer; on the sphere a drag orbits
  the view (yaw, and pitch clamped to ±90°) and the wheel zooms, a drag turning "turn" off; a double-click restores a
  view's default. The orbit turns the view of the sphere, never the data (trajectory_viewing §4), and is the panel's
  own `ViewUI` state; it is not the compass's, which has none (R-409);
- the F₂ word, substeps, minimum separation, `|ΔE/E|`;
- **for a pinned or kept trajectory, where its precision runs out (R-574)**: the **Precision** section (below, item
  4), from the four runs of `docs/design/principia_honesty_precision.md` §3: the trust line, the two marks, "faithful
  until" and "parted at", editable, the separation plot, the starting gap and the fates side by side, with the f32
  run dashed over the f64 in the previews; off while the panel follows the cursor. *Was:* "the trust line about the
  atlas pixel and the two marks, "faithful until" and "parted at", from the four runs of
  `docs/design/principia_honesty_precision.md` §3, with the f32 run dashed over the f64 in the previews; off while the
  panel follows the cursor;" (gui review 5627122883 of PR #283, G6, applied per R-369);
- a playhead for this orbit;
- **listen**: **Listen** (R-540, `docs/design/principia_listen.md`), the trajectory heard as sound, the panel's Listen
  section (below) and `Listen…` (§G5). It follows the cursor, or the pinned or kept trajectory of the tab shown. Its
  signal is R-540's (RQ-451), within `principia_scratchpad_pointer_channels.md` §4's constraints (normative with §3 —
  R-109, R-144) as R-540 reads them (RQ-450, RQ-452; the three ruled by R-555, (a)). *Was (before R-540):* "sonification
  (`principia_scratchpad_pointer_channels.md` §4, normative with §3 — R-109, R-144; `θ(t), φ(t)` → spectrum), which can
  follow the cursor. The mapping is the corpus's; the artboard's selector ("separations → pitch") is illustrative
  (R-68);" (the selector's row is stale, RQ-443, its option (a) applied);
- **Open full viewer…** and **IC Inspector…** (both open §G8);
- **Kept orbits** are the header's tabs, each with its fate and time, removable, each with its own previews, trace and
  sound; their list is in `Trace…` too (R-541 G4). *Was (before R-541):* "**Kept orbits** below, each with its fate and
  time, removable."

**The panel from the top (R-541 G4).** The bullets above give each item's behaviour; this is their order.
1. **Header**: `Trajectory`, then the tabs `under cursor` (`pinned` while a pin is held), `#1`, `#2`, …, `+ keep`.
   Switching tabs switches the trace, the previews and the sound together.
2. **Status line**: running or pinned, the end event with its time, `|ΔE/E|`, and the summary's FTLE and `E₀` (R-556,
   RQ-462 (a)).
3. **Previews**: real space (bodies 1 yellow, 2 magenta, 3 cyan, R-538 I3's body colours) and the shape sphere, side by
   side, with `sphere / unwrapped` and `turn`. **While Listen is on, the stretch of the shape-sphere path inside the
   analysis window** (`windowAt(t)`, `principia_listen.md` §4) **is drawn brighter**, `#5ab4ff`, width 2.4, so what is
   being heard is visible.
4. **Three collapsible sections**, each a single row when collapsed:
   - **Trace** (collapsed by default). Collapsed: a switch, the line's colour swatch, a summary (`to the head · ticks 2
     · left 0×`) and `⋯`, which opens `Trace…`. The switch sets, on the under-cursor tab, Overlays ▾ › Trace's
     trace-under-cursor field (`T`'s), and on a kept tab that kept trace's own visibility, its line's visible field in
     `Lines`' state, `⇧T` showing or hiding all kept traces (gui review 5595359543 of PR #267, G5; applied per R-369, a
     mechanical reading of G2 and G4). Expanded: show (up to the head / tail only, `Δt`), colour and swatch,
     ramp, width, time ticks and labels, arrows, then the **marker chips**, then the icon set. The marker chips are
     toggle buttons that show the icon they draw: end event, syzygies, leaving the chart, off-screen pins, wrapped
     copies, head marker.
   - **Listen** (collapsed until first used, then remembered per user, in the GUI's own settings as a window's place
     is, never the contract; R-556, RQ-445 (a)). Collapsed: `♪` on / off, the instrument and `⋯`, which
     opens `Listen…`. Expanded: instrument, volume, listen mode, loudness, the event and effect chips (toggle buttons
     with short glyphs), a small spectrum at the head, the two strongest lines as notes with their sides, the interval
     and the entropy.
   - **Numbers** (collapsed). Expanded: the F₂ word, substeps, minimum separation.
   - **Precision** (R-574; added after the three, gui review 5627122883 of PR #283, G6, applied per R-369), for a pinned
     or kept trajectory only. Collapsed: the trust line. Expanded: the two marks, editable, the separation plot, the
     starting gap and the fates side by side (`principia_honesty_precision.md` §3.3, §3.4).
5. The panel's playhead, then **Open full viewer…** and **IC Inspector…** (R-556, RQ-462 (a)).

**Bottom.**
- **Compass** (the nav cube), bottom left under the view controls. It shows the slice plane inside the chart, in a fixed
  orthographic view at its default angle: it has **no orbit** (R-409). It has two modes, **Tilt** and **Slice**, with a
  button for each beside it; Tilt is the default, and the buttons always show the current mode. A click on a button
  switches the mode, and the compass still **switches mode by itself** too: touching a slice slider switches it to
  Slice, and touching a tilt to Tilt (R-409). In tilt mode, dragging on it tilts the plane; in slice mode, dragging
  anywhere on it moves the slice plane along its normal, the tilt fixed (R-409). When locked it carries a gold pin at the
  pivot, and the plane turns about the pin (§G4). It reads out the tilt and rotation angles. From the keyboard it is one
  element, beside its Tilt and Slice buttons (§G3). It is drawn as `docs/gui/reference/principia_nav_cube.html` draws
  its cube, isometric, the slice its true cross-section polygon (R-451), and it has four **views**, Cube (the default),
  Plücker, Jacobi and Shape, chosen on the compass and independent of its Tilt and Slice modes (R-452); the next
  subsection gives both. Its drags are live in both directions: a drag on it moves the sliders, its readout and the
  figure every frame, and a drag on a Slice centre or Tilt slider switches its mode and moves its plane every frame,
  each drag one undo entry (R-458). Its cube's H, V and D axis labels are buttons that choose the slice's dimensions
  (R-459). A section reset or Home drives it live too, the cube easing to the new plane as after a click, its mode
  unchanged (R-466).
- **Time:** restart, play, step, loop, a scrubber, speed. Transport (play / pause / speed / loop) is `ViewUI` state: not
  undoable, not on the sim key. The GUI's clock advances `RenderState`'s playhead through a `SetField` marked "no
  history", a whole number of landings a frame (speed is landings per frame), and waits at each for the figure: every
  landing played is drawn once, refined as at rest where that comes within a quarter of a second, else as far as it came. Pause holds the playhead and not the compute, so a view moved while
  paused catches up to the held time. Restart is the playhead at 0, one undo entry like a manual scrub, which is one
  coalesced undo entry. A horizon lowered below the playhead brings it to the horizon, a playhead at the horizon follows it up, and any
  other stays, in the horizon's own undo entry. Loop starts again from 0 at `T`, or when every visible sample has latched. **Scrubbing back re-integrates** to that time, so the figure refines
  progressively, the scrubber's hover tip saying so. It is not instant, and its progress shows ("refining · 72%"). The
  figure follows the playhead: each quad of the view is marched from 0 to the playhead's landing, the latest landing of
  the sim key's `Δ_sync` grid at or before it (the horizon past it), and one picture is at one landing, so the figure
  moves there the frame every quad of the view is. The percentage is the view's quads at the playhead's landing, by
  their own quad or an ancestor's, over the view's quads: shown from the frame the playhead's landing moves to the first
  frame the figure is drawn there, which reads 100%, and on no frame before it. The scrubber sets the display time and never replays
  stored frames; the export contract's "no scrub" applies to exported animations only (R-66). While the scrubber is
  dragged the display time follows the drag every frame, the whole drag one undo entry (R-458).
- **Time on a time-axis chart (`principia_chart_composition.md` § 19).** Time is the last coordinate of every map, and a
  time-axis chart is a view with one screen axis tilted 90° toward time (`engine::time_coordinate::TimedPlane`); there is
  no chart-mode arm. While the chart has one, the playhead stops being a control and becomes that axis. Play, step, the
  scrubber, speed and their keys are dimmed, shown and never removed, each with the reason "time-axis chart: time is the
  vertical axis" (the horizontal axis where time is there) beside the control, never over the figure; the controls keep their
  places in the keyboard order. `RenderState`'s playhead is not written, so leaving restores it
  exactly: the transport stops on entry and stays paused on leaving, and the trace's own clock stops with it. Entering
  and leaving are chart changes, one undo entry each, held in `RenderState.time_axis`; a pan or zoom along time is
  navigation, sent with no history, and raising or lowering `T` moves the axis's top with it. The header strip carries the badge `Time axis · t 0.5–13 · playhead held at 7.20`,
  so a frozen playhead never reads as a fault, and its horizon item reads `t 0.5–13`. The hover readout's first line
  gains `t = 7.21`, the real boundary time the row reads; a click pins, and **Open full viewer…** and the IC Inspector
  open at that `t`. The axis's ticks are the computed axes' round values in canonical time units (a `gauge` paper time is
  not offered; where `ℓ` moves the axis carries `paper scale differs`); zoom stops at one boundary, reading "one
  boundary: Δ_sync".
- **Listen in the band (R-541 G7).** The band is **Compass · Time · Legend**, 196 px high by default, the Compass at
  the left panel's width and the Legend 360 px by default (R-462's splitters, each height remembered; R-556, RQ-463 (a)). Listen
  adds to the Time column and nothing else:
  - **Sound off**: as above.
  - **Sound on**: the band's height unchanged; an **event lane** and a **mini spectrogram** (≈54 px) fill the Time
    column's spare height, with `♪ strip ⏶`; the Legend gains the trace block (§G6).
  - **Strip expanded (⏶)**: the band grows upward to its second height, 420 px by default, its own remembered splitter
    position, and the view gives up the height. The Time column shows the full spectrogram on the scrubber's own time
    axis, with the window, signal and channels shown, and `Listen…`. The Compass draws its cube only, in its current
    view and mode, its buttons hidden and out of the keyboard tree until `⏷`, a drag on it working as before (R-556,
    RQ-463 (a)). The Legend's column shows **the spectrum at the head** until `⏷`, the band staying at its expanded
    height, never growing to ≈ 520 px to stack it (R-556, RQ-446 (a)).

  The spectrogram and the scrubber **share one time axis**, so the playhead is one line through both. The spectrogram
  is blank past the run's end, which is labelled. F3 still hides the whole band. The spectrogram, the event lane and the
  spectrum are `principia_listen.md` §11's.
- **Legend**, generated from the stain and titled "Legend" alone (§G6), with the trace block while a trace is shown (§G6, R-541 G8).

**Footer.** Warning and error counts, the latest message, memory (GPU, heap), "? keys", and the passive-logging
indicator while logging is on (R-129). Clicking it opens the console
(§G12).

**Run settings are NOT on the page** (they're rarely changed). Horizon, integrator, escape settings, quality, budget, and
recompute / cancel live in the Run window (§G5).

**Every drag is live (R-458).** Dragging any slider (or the number box beside it, or the compass) applies its value
every frame while the pointer moves, at most once a frame, pointer events coalesced, so the figure, the other controls
showing the value and the compass follow the drag, not the release; the whole drag is one undo entry (R-96) and one
console line. A sim-key field re-integrates progressively as it is dragged, as a scrub back does.

**Layout: every panel boundary is a splitter (R-462).** The Manifold view, the Trajectory panel, the Compass, Time and
Legend each meet their neighbours at a draggable splitter, and the figure's canvas takes the space that remains. Each
panel has a minimum size; a double-click on a splitter resets that splitter to its default; the layout is remembered
across sessions, and **View › reset layout** returns every splitter to its default, which is `01_main.png`'s layout.
Resizing the canvas re-frames the figure by R-406's rule (each point of the field keeps its screen position, the
canvas showing more or less of the field at the same scale) and sends no `SetField`; it never re-integrates the view,
only computing what it newly exposes.

### The compass: look and views (R-451, R-452)

*References for look and behaviour, transcribed, not copied (§G13): `docs/gui/reference/principia_nav_cube.html`
("Principia — navigation cube"), `docs/gui/reference/principia_plucker_compass.html` ("Principia — orientation
compass") and `docs/gui/reference/principia_compass_charts.html` ("Principia — compass, position & chart transform").
Their light cream palette is copied nowhere: every colour is the dev GUI's dark theme (§G1).*

**The Cube view (R-451).** The cube `[−1,1]³` in the frame of the preset's axes, Width = chart x (`e_a`), Height = chart
y (`e_b`), Depth = the slice axis (`e_d`), drawn as the reference draws it:
- **Projection:** isometric, `P(x,y,z) = (CX + S·√3/2·(x − z), CY + S·(½(x + z) − y))`, `S = min(0.78·w/(2√3),
  0.78·h/4)`, centred.
- **Edges** depth-sorted by `x + z`, nearer ones more opaque and thicker (opacity `0.28 + 0.55·near`, width
  `0.8 + 1.0·near` px, `near = (x + z + 2)/4` at the edge's middle); the slice is sorted among them by its own mean
  `x + z`, so edges in front of it draw over it.
- **The slice** is the true cross-section polygon of the plane through the cube, 3 to 6 vertices: a rectangle
  untilted, rectangles to hexagons as it tilts. Through the cube's central axis (the plane through a point `(0, 0, d)`,
  `|d| < 1`) it has 4 to 6, never a triangle, a pentagon possible off the centre; off that axis a plane can cut off one
  corner, a triangle, and at `|d| = 1` a tilted plane can be one (at `τ₁ = τ₂ = −45°` the plane `x + y + z = 1` through
  `(0, 0, 1)`), which the 3-to-6 bound covers (R-451 B2). Its fill is Lambert-shaded from the slice's own normal,
  two-sided (`0.2 + 0.8·max(0, n·L)`, `n` flipped to face the view `(1,1,1)`, light `(0.35, 1.0, 0.55)` normalised, a
  depth term `±0.05`), at opacity 0.6; an in-plane grid (spacing 0.5) is clipped to the polygon; an outline (1.7 px)
  closes it.
  Both modes draw the decoder's plane: its normal `n` is that of `View::basis`'s `(q₁, q₂)` in the cube's frame, and
  its offset is `n·p`, `p` the point whose coordinates are `z₀`'s components on `e_a`, `e_b` and `e_d`, each over the
  slice step's half-range, unclamped, so a pan, which moves `z₀` within the plane, leaves the drawing unchanged. Only
  the offset is bounded, clamped to `±|n|₁`; at the bound the plane touches the cube, and a face is drawn as the
  polygon, an edge or a corner as the outline alone. The modes differ in the drag, the labels and the readout, never
  in the plane drawn, and untilted the plane is the reference's slice-mode rectangle at its depth (R-451 B2). The three
  axes share one scale, so the drawn tilt is the latent angle; the cube is [−1, 1] on each axis in units of the
  half-range, absolute, free or locked (free, the sliders' range; locked, the sliders span the anchor ± the
  half-range), and the chart window's extent is not drawn. The drawing follows the decoder's tilt mapping, not the
  reference's axis-angle map; RQ-340 holds the difference (R-451). *R-474 (ruling RQ-340):* it draws the active map,
  `View::basis` under `tilt_map`, Tip as sheet (the reference's axis-angle map) by default.
  All of this holds where the compass draws the plane, tested by `s = 2|q₁ × q₂| / (|q₁|² + |q₂|²)`, `q₁`, `q₂` in
  the cube's frame, `s ≥ 10⁻³` (under the decoder's map `s = √(1 − sin²τ₁ sin²τ₂)` for every `γ` and `σ`). The cut
  is the compass's own, numerical, set by the 1e-12 normal check (the normal's error is about `ε/s`): only at the
  four corner points `τ₁ = ±τ₂ = ±90°`, where `q₁` and `q₂` both lie along `e_d`, is there no plane, and within
  about 0.057° of them a plane exists that the compass does not draw. Where `s < 10⁻³` no slice is drawn (no polygon,
  fill, grid or outline), only the cube's edges, labels and corner numbers, and, locked, the gold pin at the anchor
  (R-451 B7); the readout says so and a slice-mode drag sends no edit (R-451 B11; RQ-340).
  *R-474:* B11 holds under Lean each axis only. Under Tip as sheet `q̂₁`, `q̂₂` are orthonormal at every tilt, so
  `s = 1` and the plane is always drawn, at the corners `τ₁ = ±τ₂ = ±90°` (`m = 127.3°`) too.
- **Labels:** each axis name centred on its edge, pushed 20 px outward from the cube. Slice mode names Width
  (bottom-left edge), Depth (bottom-right) and Height (left vertical), with −1.0 and 1.0 at the corners, one number per
  corner, 12 px outward. Tilt mode names only the tilt target, on the bottom-right edge: under the decoder's mapping q₁
  and q₂ share one target, the slice axis, and the other edges are left unnamed (R-451 B1). From R-459 the three
  edges' labels are the H, V and D buttons below, in both modes, and the third axis names what the gesture tilts into.
- **Readout:** slice mode, "plane ⟂ <axis>" untilted, or the tilt as tilt mode reads it when a tilt is set, and
  "<axis> = +0.25 of range" (`z₀` on the slice axis over the slice step's half-range); tilt mode, q₁'s and q₂'s target
  and their angles in degrees, one decimal. Both tilt targets are always named, each with its angle ("τ₁ → z_q3
  +12.0°", "τ₂ → z_μ1 0.0°"), whichever the third axis shows (R-457, R-459).
  Where `s < 10⁻³` (above), either mode adds the line "no plane drawn: s < 10⁻³ at τ₁ = <τ₁>°, τ₂ = <τ₂>°
  (RQ-340)", the angles signed, one decimal (R-451 B11). *R-474:* that line, under Lean each axis only, ends
  "(Lean each axis)". **The readout's lines under R-474**, in either mode: each screen axis's components, "H = 0.72 e_a −
  0.28 e_b + 0.63 e_X" and "V = …", the unit axes after `γ`, two decimals, terms below 0.005 left out (R9); past `m =
  90°` under Tip as sheet, "same plane as (τ₁′, τ₂′), mirrored", `τ′ = τ·(m − 180)/m` (R4); under Lean each axis,
  "dead zone: |τ₁| = 90°, τ₂ does not move the plane" (or with the indices swapped) while an angle reads ±90.0°, and
  "axes at <θ>°", `cos θ = sin τ₁ sin τ₂`, whenever it does not read 90.0° (R8); and R-469's "stopped at the edge" line.
- **Drag:** slice mode, the drag moves the slice along the drawn plane's normal, the decoder's (R-409 A3's), by its
  2-D displacement projected onto that normal's direction on the screen (`ŝ`, along `P(n̂) − P(0)`), so the drawn
  plane moves with the pointer at every tilt, the component across `ŝ` doing nothing, a drag of the cube's full width
  along `ŝ`, `2√3·S`, spanning the whole range (R-465). Untilted, `ŝ` points to the lower left, so a drag to the lower left moves
  the plane toward `+e_d` and a drag to the right moves it back, up and right. Where the drawn unit normal's screen
  image is shorter than `0.25·S` (the normal near the view axis `(1, 1, 1)`, as at `τ₁ = τ₂ = −45°`), the drag reads
  its vertical component instead, up moving the plane toward the viewer, at the same rate, the whole range per `2√3·S`
  of vertical travel (R-465 N3). Tilt mode, unchanged by R-465: a
  horizontal drag sets τ₁ and a vertical one τ₂ (up raising it), the full width
  or height 180°, each clamped to ±90° (under Lean each axis; under Tip as sheet to ±180°, nothing clamping the tip at
  90°, R-474). One undo entry per drag (R-96), the edit applied every frame of the drag so the
  sliders, the readout and the figure follow it (R-458). The displayed values ease toward their targets,
  `v ← v + (target − v)·(1 − 0.0016^dt)`, `dt` capped at 0.05 s, in the drawing only; the contract holds the target
  (R-451 B3, B4), so during a drag only the cube's drawing trails the pointer (R-465 N1). Slice mode and tilt mode
  stay two separate modes (R-465).
  Where `s < 10⁻³`, a slice-mode drag sends no edit, the compass drawing no normal to move along; a tilt-mode drag
  acts as anywhere else, free or locked: off the corner points a plane exists there, and locked the drag turns about
  the pin (§G4), its pivot and the figure's samples kept. The GUI's guards for a degenerate basis have their own cut,
  not the compass's: they decline where their sine test fires or `s < 10⁻⁶` on the plane's own basis (the corner
  points, and `s`'s own rounding floor), and there no `z₀` edit is sent and the figure shows nothing new (R-451 B11;
  REQ-GUI-203).
- Kept from R-409: no orbit, the Tilt and Slice buttons and the switch by the slider touched, Tilt the default, the
  gold pin when locked, §G3's keys. The reference's own controls (axis selectors, sliders, Animate) are not on the
  compass; the Manifold view owns them.
- **Live, both ways (R-458).** A drag on the cube applies its edit every frame, at most once a frame, so the Manifold
  view's sliders, the readout and the figure follow the pointer during the drag; the whole drag is one undo entry.
  The other way, a drag on a Slice centre slider switches the compass to Slice and a drag on a Tilt slider (`τ₁`,
  `τ₂`, `γ`) to Tilt, from the drag's first frame, and the drawn plane moves or tilts with the drag every frame (a
  Slice centre slider moves the plane where its dimension is one the cube draws, by B2's rule; a pan along `e_a` or
  `e_b` of an untilted plane, or a move along a dimension the cube does not draw, leaves the drawing where it is).
- **Axis buttons (R-459).** The cube's three edge labels are buttons: **H** (the bottom-left edge, chart x, the same as
  Chart's "horizontal q₁"), **V** (the left vertical edge, chart y, Chart's "vertical q₂") and **D** (the bottom-right
  edge, the slice normal, the dimension the slice moves through). Each reads its letter and its dimension
  ("H z_α") and opens a dropdown of the latent dimensions not on the other two, so no dimension appears twice across
  H, V and D. Picking H or V sets the plane to the new axis pair, the tilts and `γ` reset to 0, the zoom and `z₀` kept
  (locked, about the pin), as the preset does, and Chart's rows follow; an edit in Chart moves H and V with it.
  Picking D sets the slice normal; a tilt target that was the old D follows it. Each pick is one undoable edit. The
  slice normal and the two tilt targets are `SimConfig`'s slice frame (gui_state_contract §2), read by no kernel.
- **The third axis (R-459).** In Slice mode the bottom-right edge shows D, the slice normal. In Tilt mode it shows
  what the gesture tilts into: X while `τ₁` is being dragged and Y while `τ₂` is; when nothing is being dragged, X if
  `τ₁ ≠ 0`, else Y if `τ₂ ≠ 0`, else the slice normal. A compass drag that moves both angles shows the one it has
  moved further since it began, `τ₁` on a tie. The label takes the active gesture's colour (slice, `τ₁` or `τ₂`). The
  cube draws the plane of that gesture exactly: `View::basis` with the other angle at 0, in the frame `(e_a, e_b,
  e_T)`, `T` the dimension the third axis shows. While the third axis shows X or Y it is that target's dropdown, the
  same choice as the Tilt section's. When both angles are non-zero and X ≠ Y the plane leaves any one cube, and the
  cube shows a badge, **"4D: see Plücker"**; a click on it switches the compass to the Plücker view, which is exact
  (R-452). Both targets are always named in the readout.

**The views (R-452).** Four buttons on the compass, **Cube**, **Plücker**, **Jacobi** and **Shape**, Cube the default,
the current one shown. A view sets what the compass draws; Tilt and Slice set what a drag on the Cube does; the two are
independent, and in a grid view a drag does nothing. The view is the compass's own GUI state, not undoable.
- **Plücker (the latent heading).** The slice plane `span(q₁, q₂)` in the eight latent coordinates, from the `q₁`, `q₂`
  the decoder uses, orthonormalised, never from a reconstructed tilt: `p_ij = q₁ᵢ q₂ⱼ − q₁ⱼ q₂ᵢ` (i < j) as the upper
  triangle of an 8 × 8 grid, labelled with the chart's coordinate names on both edges, the diagonal empty. `Σ p² = 1`,
  and the grid is unchanged by any rotation of `q₁`, `q₂` within the plane. A cell's colour is its sign in one of two
  dark-mode hues, its intensity `|p|`, zero the cell background; no number in a cell, its value on hover ("z_i × z_j
  +0.123", a tooltip beside the compass). The dominant cell is outlined (when `|p| > 0.02`) and the readout gives it
  and `Σ p²`: "strongest: z_a × z_b +0.993 · Σ p² 1.000". It shows heading, not position.
- **Position readout,** under the Plücker view: `z₀` as one signed bar per latent coordinate, the slice axis
  highlighted (`principia_compass_charts.html`, "position gauge"). A readout, not a view.
- **Jacobi and Shape (the decoded heading; R-550).** The plane pushed through the decoder's Jacobian at `z₀`, or at
  the hovered pixel while the pointer is over the figure (on an affine chart; on a nonlinear chart `z₀`). `J` is the latent Jacobian, the eight-column, f64, central-difference `∂x/∂z` of the decoder's output in
  the view's coordinates, after canonicalisation, the scale gauge and `η_E`, the state the integrator starts from
  (`principia_deep_zoom.md` §2; RQ-341 (a), RQ-345 (b)), never `J_D`. `u₁ = J q̂₁`, `u₂ = J q̂₂`, with `q̂₁`, `q̂₂` the
  slice plane's pair orthonormalised, drawn as the same grid over eight physical coordinates, each divided by its fixed
  reference range: angles by the length of their domain, masses by 1, momenta by the decoder's momentum saturation bound
  `q_max`, and Shape's rates and `L_z` by the fixed ranges this section states (RQ-346 (c)). The readout gives the dominant pair and the area stretch `√(|J q̂₁|²|J q̂₂|² − (J q̂₁ · J q̂₂)²)` on the
  orthonormalised pair, so it does not move with the zoom σ or the tilts' shear; where `J q̂₁ ∧ J q̂₂` vanishes the view
  says so rather than draw. Jacobi's eight are `α, β, p_ρₓ, p_ρᵧ, p_λₓ, p_λᵧ, m₀/M, m₁/M`, each named as the decoder
  writes it (RQ-342 (b)); Shape's `θ, φ, θ̇, φ̇, L_z, Ṙ, m₀/M, m₁/M`, `θ` and `φ` in R-14's convention (`φ` the polar
  angle from `+w`), the rates `d/dt` at `t = 0` of the decoded state's mass-weighted `ρ̃`, `λ̃`, and the sphere's poles
  named as the chart's singularities (RQ-343 (b)). Both sets have full rank on the decoder's image; with `E*` set
  every physical Jacobian has rank 7, the direction normal to the energy shell out of reach (RQ-345). The reference's
  Jacobian is a synthetic placeholder and is not copied. The Jacobi and Shape buttons' hover tip says that J is taken at the hovered
  pixel; the Plücker button's, that it shows the latent heading; both, that a click steers. *Was (before R-550):* "`u₁ = J q₁`,
  `u₂ = J q₂`, orthonormalised, … the area stretch `√(|J q₁|²|J q₂|² − (J q₁ · J q₂)²)`. Jacobi's eight are `ρ̃ₓ, ρ̃ᵧ,
  λ̃ₓ, λ̃ᵧ, p_ρₓ, p_ρᵧ, p_λₓ, p_λᵧ`, as the decoder writes them; Shape's `n₁, n₂, n₃, R, ṅ₁, ṅ₂, ṅ₃, Ṙ`. Both sets, and
  which Jacobian (the corpus's `J_D` is `∂physical/∂(u, v)`, `principia_deep_zoom.md`), are under physics review and
  wait on RQ-341 to RQ-343, RQ-345 and RQ-346".
- **The reference ranges (REQ-GUI-347, R-72; TASK-M6-35, under physics review).** Each a fixed expression in the
  decoder's own bounds, never a spread over the image. Jacobi: `α` by `π/2` and `β` by `π` (their domains, `α_min = 0`),
  the four momenta by `q_max`, the masses by 1. Shape: `θ` by `2π`, `φ` by `π`, the masses by 1, and the four RQ-346
  does not class from the rates' bound at the mass simplex's centre (`m₀ = m₁ = m₂ = 1/3`, so `μ_ρ = 1/6`, `μ_λ = 2/9`)
  with each momentum component at `q_max`, where `|ρ̃̇|² + |λ̃̇|² = 2q_max²/μ_ρ + 2q_max²/μ_λ = 21·q_max²`: `L_z` and `Ṙ`
  by `√21·q_max` (each is at most `√(|ρ̃̇|² + |λ̃̇|²)` on `I = 1`, by Cauchy–Schwarz), `θ̇` and `φ̇` by `2√21·q_max`
  (`|ṅ| ≤ 2√(|ρ̃̇|² + |λ̃̇|²)` on `I = 1`). They are reference scales at that centre, not bounds over the whole simplex,
  whose small masses go further; `q_max` is the active one.
- **Click to steer.** A click on Plücker cell (i, j) sets the slice plane to `z_i × z_j`, the tilts and `γ` reset to 0,
  the zoom and `z₀` kept. A click on a physical cell (i, j) sets it to the latent preimage at `z₀`, `q₁ ∝ J⁻¹ e_i`,
  `q₂ ∝ J⁻¹ e_j`, Gram–Schmidt orthonormalised: both sets have full rank, so `J⁺ = J⁻¹` and no metric on `z` enters
  (RQ-344 (a)). It is refused, with the reason logged to the console, where the smaller singular value of
  `[P e_i, P e_j]`, `P = J J⁺`, is below a calibrated tolerance (RQ-344's (a2) test, R-71): at a chart singularity (the
  Shape view's poles, a saturated link) and, on an `E*`-normalised chart, where the plane needs the direction normal to
  the energy shell, logged "normal to the energy shell" (RQ-345 (b)). **`J⁺` drops the directions `J` cannot reach
  (R-633, ruling RQ-601 (a)):** a central-difference `J` is never exactly rank-deficient, its smallest singular value being the
  difference's error where its exact rank is 7, so the exact pseudo-inverse makes `P = J J⁺ = I` to rounding and the
  test would never refuse. `J⁺` is formed from `J`'s singular value decomposition, every singular value below `c·σ₁`
  dropped, `σ₁` the largest; `c` is a second calibrated value (R-71) beside the tolerance, starting at `10⁻⁹`, the
  geometric middle of the measured gap (on the default decoder, 500 fixed-seed `z` in `[−3, 3]⁸`, the Jacobi set over
  R-550's ranges: `σ₈/σ₁ ≤ 1.9·10⁻¹²` with `E* = 0`, `≥ 3.9·10⁻⁶` with `E*` unset), the measurement recorded as its
  basis. Its arms: on an `E* = 0` chart the shell-normal direction is refused at every sampled `z`; with `E*` unset none
  is; at a saturated link the cell is refused. Where nothing is dropped `J⁺ = J⁻¹`, so the steer's `q ∝ J⁻¹ e` above
  reads `J⁺` (applied per R-369, R-633). The analytic energy-normal projector, `P = I − n̂ n̂ᵀ` on an `E*` chart, is
  noted for later, if the gap ever narrows (f32 or deep zoom). **The tolerance (REQ-GUI-346, proposed by TASK-M6-35,
  confirmed at the M6 gate) is `0.1`.** The value tested is the light the steer can reach: the steered plane's cell
  `(i, j)` reads the smaller singular value of `[P e_i, P e_j]`, which on an `E*` chart is `√(1 − n_i² − n_j²)`, `n`
  the shell's unit normal in the scaled coordinates, so the steer refuses a cell it could light at under 0.1. Measured
  on the default decoder, the Jacobi set over its ranges, `J`'s `c = 10⁻⁹`, 500 `z` in `[−3, 3]⁸` (splitmix64, seed
  `0x5EED`), as `mock_compass_steer_cut_the_gap_holds_on_the_sample` prints it: with `E*` unset, exactly 1 to rounding on
  every cell, so the margin there is 0.9; with `E* = 0`, the least over the cells of a `z` runs from `5.7·10⁻³` to 0.74,
  its median 0.37, 0.1% of all the cells below `4.3·10⁻²`, 35 of the 500 `z` having a cell refused at 0.1, and the
  shell's normal itself reads 0 to rounding. On the Shape set, by the same test and the same `z`, a `z` inside the pole's
  radius set apart since that radius has its own measurement below (none of the recorded 500; at most 2 of 500 at seven
  further seeds): with `E*` unset, exactly 1 to rounding on every cell; with `E* = 0`, the least over the cells of a `z`
  runs from `2.7·10⁻²` to 0.78, its median 0.45, 0.1% of all the cells below `4.8·10⁻²`, 15 of the 500 `z` having a cell
  refused at 0.1, and the shell's normal reads 0 to rounding. **The pole's radius (REQ-GUI-411, R-71, proposed by TASK-M6-35, confirmed at
  the M6 gate) is `sin φ < 0.1`.** Below it the Shape view's state is near the chart's pole, and the readout shows the pole's
  line, "near the chart's pole". A refused cell is named for the pole, except on an `E*`-normalised chart where `J` keeps
  seven values: the shell alone accounts for that refusal, the pole costing `J` nothing further there, so it is logged
  "normal to the energy shell" (R-550, RQ-345 (b)). `θ̇` and `φ̇` grow without bound toward the
  pole, so `σ₈/σ₁` falls through `c` before `sin φ` reaches 0. Measured by
  `mock_compass_steer_cut_the_pole_radius_holds_on_the_sample` on a walk of 12,000 points, 2000 `z` of the sample's
  generator each moved to 6 points about the pole, at any azimuth in `(z₀, z₁)` and `t` log-uniform on `[10⁻⁴, 2]`: the
  pole costs `J` a value out to `sin φ = 7.5·10⁻²` with `E*` unset and `1.0·10⁻³` with `E* = 0`, and a second walk at
  another seed gives `7.8·10⁻²` and `9.4·10⁻⁴`, so 0.1 clears the wider by about 1.3 and no point lost a value at
  `sin φ ≥ 0.1`. This is a sampled figure, not a bound: with `E*` unset the first 3000, 6000 and 12,000 points read
  `5.7·10⁻²`, `7.5·10⁻²`, `7.5·10⁻²` on the first walk and `6.7·10⁻²`, `6.7·10⁻²`, `7.8·10⁻²` on the second. The same
  sample's `σ₈/σ₁` is at most `1.97·10⁻¹²` with `E* = 0` and at least `4.2·10⁻⁶` with `E*` unset. These differ from the
  gap quoted above, and `c` lies between the sides of both. With `E* = 0` that side is rounding, not a property of the
  decoder: seven further seeds give `1.0·10⁻¹²` to `5.7·10⁻¹²`, and `3.6·10⁻⁶` to `5.2·10⁻⁶` with `E*` unset, each with
  `c` between them. On the Shape set, `z` inside the pole's radius set apart as above, the sample's `σ₈/σ₁` is at most
  `9.4·10⁻¹²` with `E* = 0` and at least `2.4·10⁻⁸` with `E*` unset, and the seven further seeds give `7.9·10⁻¹²` to
  `3.1·10⁻¹¹` and `9.5·10⁻⁹` to `6.4·10⁻⁸`, each with `c` between them. So `c` clears Shape's lower side by about 24 on
  the sample and about 9.5 at the narrowest seed, against about 4000 on Jacobi's. The Manifold view's sliders follow as after the
  Chart builder's Apply (§G7). *Was (before R-550):* "`q₁ ∝ J⁺ e_i`, `q₂ ∝ J⁺ e_j`, Gram–Schmidt orthonormalised, and
  is refused, with the reason logged to the console, where the preimage is no 2-plane; the construction waits on RQ-344
  to RQ-346." Every steer is one `SetField` on the basis through the
  contract: undone by one Ctrl+Z, logged in the console, the Manifold view's sliders following.
- **Keys:** the Compass scope's siblings are the compass, Tilt, Slice, Cube, Plücker, Jacobi and Shape (§G3).

## G3. Keyboard — a design note, not a screen (`07_keyboard.png`)

The GUI is a tree of scopes. The big scopes, in Tab order: 1 top bar · 2 Manifold view · 3 Figure · 4 Trajectory ·
5 Compass · 6 Time · 7 Legend · 8 footer (R-405). Manifold view's sub-scopes (Chart, Navigate, Slice centre, Tilt; named Centre z₀ and Slice & tilt before R-457) are reached with Enter.
The reset of Navigate, Slice centre and Tilt is its sub-scope's last element, so Enter into a sub-scope still lands on
its first; Enter on a reset acts as its click, and on a dimmed one does nothing, the order unchanged (R-466). The Home
button over the figure is not an element; the Home key does its work.

| key | action |
|---|---|
| Tab / Shift+Tab | next / previous big scope, in the numbered order, landing on the scope itself in navigation mode, from either mode; inside a window, its next / previous section, in navigation mode, staying in the window (R-409) |
| Enter | in navigation mode: on a scope, into it, on its first element, but on the Figure, which has nothing inside, start interaction, and on a read-only scope with nothing inside (the Legend), nothing; on an element, start interaction; on a button, its click. In interaction mode: back to navigation mode on the same element (R-409) |
| Esc | in interaction mode, back to navigation mode on the same element; in navigation mode, up one scope (R-409) |
| arrows | in navigation mode, always between siblings, and on a big scope itself between the big scopes in Tab order; in interaction mode, adjust the focused element (R-409) |
| Shift · Alt | ×10 · ×0.1 steps, everywhere, the compass included (R-409) |
| letters, Space | a scope's shortcuts (below), whenever the focus is in that scope, in either mode, except while a text field is being typed in (R-409) |
| held keys | delay, then repeat (the DAS / ARR model) |
| Ctrl+Z | undo, from the contract's history (R-52), in either mode, except while a text field is being typed in, when it undoes the text edit (R-409) |
| Ctrl+C · Ctrl+V | in the Inspector, copy the IC's record (`principia.ic/1`) and paste one, opening it in Create & locate (R-586, §G8), in either mode, except while a text field is being typed in, when they copy and paste its text (R-409; applied per R-369, fix round 1 of PR #287, gui review 5638052211, G2) |
| ? | shortcuts, over everything, in either mode, except while a text field is being typed in, when it types a character (R-409) |
| Home | Home: Slice centre, Tilt and Navigate reset to the chart preset's values, one undoable command, wherever the focus is, in either mode, except on the console's log in interaction mode (its first entry, R-450) and while a text field is being typed in (the caret to the line's start); Shift and Alt change nothing, Ctrl and Cmd make it no Home; it does not repeat (R-466) |

In scope: a scope's arrow actions need Enter, acting in interaction mode only, and its letter and Space keys are
shortcuts, acting whenever the focus is in the scope, on it or on an element inside it, in either mode, except while a
text field is being typed in (R-409).
Figure — arrows pan; + / − zoom, Space keeps the orbit, L listens, K locks (§G4), P pins the sample under the pointer
in the Trajectory panel (R-453). T shows or hides the trace under the cursor, ⇧T the kept traces and Y the syzygies,
Overlays ▾ › Trace's toggles, and L turns the sound on or off (R-541 G2); R-541 G2's "`K` keep the current trajectory"
is Space here, K staying the lock: R-541's G2 now reads "Space keep the current trajectory" (R-556, RQ-449 (a)). T, ⇧T,
Y and L are Figure-scope shortcuts, as L already was, and with Space and K are on
the shortcuts sheet (`?`). *Was:* "All five are on the shortcuts sheet (`?`)." (gui review 5595359543 of PR #267, G6;
applied per R-369).
Trajectory — Enter reaches, in §G2's order from the top (R-541 G4), the tabs and `+ keep`, the two views with
`sphere / unwrapped` and `turn` (gui review 5595467390 of PR #267, H4; applied per R-369), the Trace, Listen and
Numbers sections (each its row, then, expanded, its controls in the section's order), the playhead, unpin, Open full
viewer… and IC Inspector… (*was:* "Enter reaches the tabs, the Trace, Listen and Numbers sections (R-541 G4), the
playhead, listen, kept orbits, unpin and its two views", listen and kept orbits being the Listen section and the tabs;
gui review 5595359543 of PR #267, G2; applied per R-369); on the real-space view in interaction mode the arrows pan by
R-404's `Pan` step and + / − zoom by its `ZoomLog2` step, and on the sphere the arrows orbit by its `Angle` step (1°)
and + / − zoom; the unwrapped view, while shown in the sphere's place, is that element and takes the real-space view's
keys (R-453, D6). Compass — in interaction mode, arrows tilt in tilt mode and move the slice along the
plane's normal in slice mode, Shift ×10 and Alt ×0.1 as everywhere (R-409; there is no orbit, and no separate fine
step). **On a time-axis chart** (§G2): Space does nothing and posts the reason to the footer once per press (a held key's
repeats post none); ← → on Time do nothing, the same; the Figure's arrows pan the IC along the IC axis and time along the
time axis, Shift ×10 and Alt ×0.1; **+ / −** zoom the IC axis and **Ctrl + / −** zoom time (egui's own Ctrl + / − UI zoom
stands aside while the chart is a time axis; the figure's plain + / − ignore Ctrl); the compass's tilt arrows move `τ₁`
only, the time axis's own doing nothing, with the reason "time is not tiltable here". K locks `(IC, t)`.
Time — Space plays; ← → step, in interaction mode on its scrubber (applied per R-369, R-409 F1); with sound on, Enter
reaches the `♪ strip ⏶` (`⏷` while expanded) and, expanded, its `Listen…` after the scrubber (R-541 G7; gui review
5595359543 of PR #267, G2; applied per R-369). Legend is
read-only.

**The gap sweep's controls in the tree** (R-581 to R-586; applied per R-369, gui review 5638421533 of PR #287, G10).
Each is an element of the scope it sits in, reached as every element is: Enter on a button or a checkbox acts as its
click, and Enter on a choice opens it, ↑ ↓ choose, Enter picks and Esc closes it unchanged, as the cube's axis buttons
do. **Re-measure** is the last element of a frozen node's inspector. Export & share's Image section ends with the
**As seen with** checkbox (while it is offered) and then the **physical size** fields, width in mm then DPI, text
fields under the rules below. The **Your image…** dialog is a window whose sections are the preview, then **Apply**
(an element only once the preview is shown) and **Cancel**; Esc in navigation mode acts as Cancel. In the Import
picture report **Locate picture…** is a button after each missing picture's line; the header strip's "Picture missing"
badge is not an element, as the Home button is not, the report being the keyboard's way to it. In the Inspector's
Create & locate, **Copy as text** and **Mark all kept** follow *keep it*, in that order, *mark it in the figure* being
**Mark**; Ctrl+C and Ctrl+V act as the key table says. **File › Save IC…** and **File › Open IC…** are File menu
entries, reached as every menu entry is. The colour window choice (§G9) is one element of the Record dialog and of the
Sequence's planner.

What the user sees, while keyboard navigation is on (R-460): a focus ring on the current scope, orange in navigation mode and blue in interaction mode (R-409),
and the breadcrumb in the top bar (e.g. "Manifold view › Navigate › zoom"). Nothing else changes on screen.

**Keyboard navigation is on or off, apart from the focus (R-460, R-464).** The focus (where keys go) and keyboard navigation
(the ring, and R-409's two modes below) are separate. Keyboard navigation starts only on keyboard input: any key press
turns it on and shows the ring where the focus is once the key has acted, a modifier pressed alone excepted (R-460,
R-464; there is no navigation shortcut today). Tab, Shift+Tab and the arrows act as always, from the focus where it
is; Esc, the letter and Space shortcuts, Ctrl+Z and `?` act as always; in a text field being typed in every key acts as
typing does; Enter in navigation mode, while it is off, only turns it on and shows the ring where the focus is, so
nothing unseen is pressed (applied per R-369, R-460 H1, R-464 M2). Opening a
window with the mouse (a click on the footer, a menu entry, a top-bar button or a panel's button) gives the window the
focus, on its landing as below, but shows no ring and leaves keyboard navigation off, whatever it was; opening one from
the keyboard turns it on, landing as below with the ring. A menu opened with the mouse takes the focus the same way,
with no ring. After any mouse click or drag, whatever was clicked or dragged, clicking off to close something
included, keyboard navigation is off and the ring hidden; the click moves the focus only as the click rules below say
(R-450 A3, R-456), and the next key press shows the ring again where the focus already is (R-464, amending R-450 A3 and
R-456 only as to whether the ring is drawn). A scroll or a hover is neither a click nor a drag and leaves the ring as
it is (applied per R-369, R-464 M3). The GUI starts with it off. It is the GUI's own state, beside the focus, never
undoable and never read by the engine.

**Two modes: navigation and interaction (R-409).** While keyboard navigation is on (R-460), the keyboard is always in one of two modes. In **navigation mode**
the ring is orange and the arrows move between siblings; on a big scope itself, the big scopes are the siblings, and
the arrows move between them in Tab order. In **interaction mode** the ring is blue and the focused element takes the
arrows, with Shift ×10 and Alt ×0.1; Tab and Shift+Tab, Ctrl+Z, `?` and the letter and Space shortcuts keep their
meaning in both modes, except while a text field is being typed in, and Tab or Shift+Tab from interaction mode lands
in navigation mode on the next or previous big scope, or, inside a window, on the window's next or previous section,
staying in the window (applied per R-369, R-409 G1, G2, G5, G6). Every landing is in navigation mode: a Tab on a big scope lands on the scope
itself, the whole scope highlighted, the Figure and the Compass included, as REQ-GUI-095 has it; Enter into a scope
lands on its first element; and a window opens on its first section, as the console opens on its header bar scope (R-450);
opened with the mouse it takes the focus there with no ring (R-460).
The landings above are the keyboard's; a click on a text field is not one (R-456). Enter
on an element starts interaction with it, and Enter on a scope goes in, with two exceptions: the Figure, which has no
elements inside, takes Enter as the start of interaction, and a read-only scope with nothing inside, such as the
Legend, takes Enter as nothing (R-409 A2, G3). Esc or Enter in interaction mode returns to navigation mode on the same
element, and Esc in navigation mode goes up one scope (R-409, G1). Enter on a button acts as its click and stays in
navigation mode (applied per R-369, R-409 A1). The blue is egui's dark theme's `hyperlink_color` (R-404); the orange
is a look choice (R-390). The Compass scope holds the compass, then its Tilt and Slice buttons, then its view buttons
Cube, Plücker, Jacobi and Shape, then the cube's axis buttons H, V and D and, while it is shown, the "4D: see Plücker"
badge (R-459; Enter on an axis button opens its dropdown, ↑ ↓ choose, Enter picks and Esc closes it unchanged; Enter on
the badge acts as its click), in that order, as siblings in navigation mode (R-409, the human's follow-up answer;
A2; R-452): Tab lands on the Compass scope, Enter goes in onto the compass, → moves to Tilt, Slice and on through the
views, Enter on the compass starts interaction with it, Enter on Tilt or Slice sets the mode, and Enter on a view
button switches the view. In the Cube view interaction is as above; in a grid view (Plücker, Jacobi, Shape) the arrows
move a highlighted cell over the grid's upper triangle, Space steers to it as a click does, and Esc or Enter returns to
navigation mode (R-452). A text field, such as the console's search field, lands in navigation mode (a keyboard
landing; a click on it is not one, R-456); Enter on it starts
typing, which is interaction mode, and while typing every key goes to the field but Esc, Enter and Tab, Ctrl+Z
undoing the text edit and `?` typing a character: Esc and Enter return to navigation mode on the field and keep the
text, and Tab and Shift+Tab leave it and move on, to the window's next or previous section inside a window (applied
per R-369, R-409 G4, G5, G6). A click on a text field starts typing at once, in interaction mode, the ring blue, the
caret where the click lands (the ring hidden from the click until the next key press: the first character typed goes
into the field and shows the ring blue, and Esc, Enter or Tab shows it orange where the focus then is, R-464); from there the typing rules above hold, Esc, Enter and Tab included. A click anywhere else
ends any typing and leaves the keyboard in navigation mode (the mode keys find; the click hides the ring until the
next key press, R-460, R-464); it moves the keyboard's focus only where a rule already says
a click does, as a click on a console control does (R-450 A3), landing in navigation mode on what was clicked, so a
click on the Figure that pins a sample (R-453) ends typing and leaves the focus where it was (R-456, amending R-450 A3
and R-409 G4 for text fields; its scope applied per R-369). The footer and the console follow the same two modes (R-405, R-409).

**The docked Sequence (R-577, §G9a).** It is a window, not a big scope: the order above is unchanged. Esc from its top
level returns the focus to the Figure, and Windows › Sequence… on an open Sequence gives it the focus again, on its
header bar in navigation mode (fix round 1 of PR #286, gui review 5631060675, F3; applied per R-369).

**Spotlights (R-578, §G9a).** A window too, with two sections in this order: the header bar (Play reel, Stop, Open the
sequence, ×) and the segment list (Enter, then ↑ ↓, Home and End, select a segment; the first segment is selected when
it opens with a reel, and with no reel nothing is, fix round 5 of PR #286, K1). The order does not depend on
state: Stop stays in it, disabled when nothing plays (a film pending its first frame counts as playing, §G9a,
fix round 16 of PR #286, G6), and with no reel the list is still there. Esc from its top level
returns the focus to the top bar's Windows menu and leaves it open; Windows › Spotlights… on an open Spotlights gives
it the focus on Stop while the film plays, on its header bar otherwise (fix round 4 of PR #286, gui review 5631472413,
J1, J2; applied per R-369; `principia_spotlight_reel.md` §3.4).

**The footer and the console are scopes too (R-405).** The footer, the bar at the bottom of the window, is big scope 8,
after Legend, so Tab runs 1 top bar · … · 7 Legend · 8 footer and wraps to the top bar. Enter on the footer opens the
console (§G12), as a click does, with the focus inside it. The console is a window with exactly two scopes, top to
bottom (R-450, amending R-405 and R-409): the **header bar** (the filters All, Warnings, Errors, Info, then the search
field, Copy, Clear and the close button ×, in that visual order) and the **log** (the entry list). Opened by the
footer or from Windows › Console, it takes the focus, landing in navigation mode on the header bar scope itself, the
whole scope highlighted when it was opened from the keyboard; opened with the mouse it lands there with no ring (R-460,
R-464). In navigation mode on a scope, ↑ and ↓ move between the header bar and the log, and Tab and
Shift+Tab do the same, staying in the window. Enter on the header bar goes in, onto All; ← and → move across every
header element in visual order, the search field, Copy, Clear and × included, stopping at the row's ends; Esc goes
back up to the header bar scope. The search field is a text field, as below. × is an ordinary focusable button: Enter
on it, or a click, closes the console and returns the focus to whatever opened it, the footer or Windows › Console;
Esc from the window's top level, on the header bar or the log scope, closes it too. Enter on the log starts
interaction: ↑ and ↓ scroll it one entry, Page Up and Page Down a page (the entries the log shows), Home and End go to
the first and last entry, and Shift gives ×10, as everywhere; the whole filtered log is reachable, not only the rows
drawn; Esc returns to navigation mode on the log scope. A click on a console control moves the keyboard's focus onto
it, in navigation mode, but a click on the search field starts typing, in interaction mode (R-456). The ring and the breadcrumb follow ("Console › Header › Copy", "Console › Log"). Nothing about this order depends
on state: an empty filtered list, a hidden row, or how the console was opened (R-450, A1 to A6). The console opening
by itself on an error does not take the focus.

The ring's, the breadcrumb's and the `?` overlay's look, the held-key delay and repeat (500 ms, 40 ms) and the base
steps are confirmed as #174 built them, and recorded in R-404.

## G4. Lock — the reticle and the pin (`08_lock.png`)

Locking (K, a shortcut with the focus in the Figure, in either keyboard mode (§G3, R-409); or right-click → lock
here) **does not move the view** (R-866): it pins the clicked pixel where it is on screen and marks it with a gold
reticle there. K with the pointer off the figure pins the view's centre. The pin's initial in-plane
excursion is that pixel's offset from the view's centre.
Every tilted plane passes through it, so it's the one point that stays still while the picture turns: tilt and zoom turn
about the pin, and the pinned pixel stays fixed on screen. The compass shows the same point as a gold pin.
*Was (before R-866):* "Locking (K, a shortcut with the focus in the Figure, in either keyboard mode (§G3, R-409); or
right-click → lock here) recentres the view on that point and marks it with a gold reticle at the centre."
- **Centre on pin** (R-866): an optional action, on the lock badge, that brings the pin to the view's centre; a
  navigation edit, a `SetField` on `z₀` (or, on a nonlinear chart, its window), undoable as any navigation (R-69). A
  setting, **Centre on pin when locking**, off by default, snaps automatically: with it on, a lock and its centre on pin
  are one command, one history entry. The setting is a preference, not undoable.
- **Sliders are re-based, not frozen:** each shows the anchor plus an offset, and moving one is a deliberate excursion from
  the anchor. The lock flag, the anchor and the excursion `δ` are `SimConfig` — lock is chart construction, so locking and unlocking
  are undoable (R-69; gui_state_contract §2); the lock itself edits no view field (R-866), and centring on the pin is a
  `SetField` on `z₀`. *Was (before R-866):* "recentring is a `SetField` on `z₀`".
- **On a time-axis chart** the anchor is `(IC, t)`, `t` outside the sim key: the badge reads `locked · IC ξ 0.214 η 0.30
  · t 7.20`, the gold reticle at that pixel, and **open in Inspector** opens the IC at that `t`. Morphing to an IC-only
  chart slides: the lock keeps the IC, drops `t`, and the badge says so (`t dropped, playhead restored at 7.20`).
- **Still works:** tilt, rotation, zoom and chart changes all turn about the pin.
- **Unlocking:** the view as it stands becomes the new free start.
- **The point:** affine charts compute `z_locked = z₀ + (2s−1)q₁ + (2t−1)q₂` directly (chart_decoder_contract Part 3, the
  affine chart); nonlinear charts replay Φ and D on the CPU. On a nonlinear chart, where locking re-centred the window to
  compute the pin, the pin is held without moving the view, exactly, or with the reason stated and its bound a
  calibration the owner rules on before merge (R-866, R-71; TASK-M2-62, R-916; *was* TASK-M8-125).
- The lock badge offers **unlock**, **centre on pin** (R-866) and **open in Inspector** (§G8). *Was (before R-866):* "The
  lock badge offers **unlock** and **open in Inspector** (§G8)."

## G5. Windows (`04_windows.png`)

**Every window moves and resizes (R-461).** The Profiler, Export & share, Display, Run, the Chart builder (§G7) and the
Inspector (§G8) are windows, not overlays: each is dragged by its title bar and resized from its edges and corners, down
to a minimum size that keeps its title bar and controls usable. Each stays at least partly on screen: a drag or a
change of the GUI's size never leaves less than its title bar's height of it, and 64 points of its title bar's width,
inside the GUI. Each window's position and size are remembered across sessions, in the GUI's own settings, never the
contract; with none remembered a window opens where the artboards put it. The console is docked along the bottom
instead, its height dragged (§G12). `Trace…` and `Listen…` (R-541, below) are windows too, under the same rules,
opened like `Profiler…` and `Export…`.
The Decoder window (§G7a, R-478) is one of these windows, opened from Windows › Decoder… or the Chart section's
**Decoder…** button; with no place remembered it opens beside the Manifold view, never over the figure.

### Profiler

Tabs: Timeline, Flame, GPU, Memory, Counters, **Arbiter** (the arbiter's debug overlay — estimated throughput, current
rung, headroom, recent decisions and why; `principia_quality_device_note.md`, R-129); live / pause / Capture; a
**passive logging** switch (telemetry §1.2), with its indicator in the footer (R-129). It shows:
- the frame-time trace, with frame ms, p50, p95, p99 and the worst frame;
- where the frame goes (a donut), stacked per-frame bars for the last 60 frames;
- a substeps-per-pixel histogram, with the cap marked (the long tail near close encounters is the GPU divergence), drawn
  from the frame record's `substep_histogram` (telemetry §2; R-545, RQ-286): sixteen equal bins of width `N_max/16`
  over `[0, N_max)`, then the cap hits in a seventeenth bin of their own, the cap marked at its edge (R-614);
- a flame chart of nested scopes on the main thread; GPU timestamps per pass;
- memory (heap, GPU, quad cache) over time; live allocations by type, with their change over 60 s;
- a **leak detector** that flags steady growth while idle;
- the compute shaders' math mode, from the session header, with the compute stage's mode as compiled beside it
  where the two differ (telemetry §5).

**Schema v1 (R-56):** telemetry §2's frame record and its **five stages** (integrate / reduce / colour / upload / present)
at the top level; nested scopes, GPU passes, allocations and events beneath them. JSON. Leak flags and hot-path summaries
are precomputed, so an agent reads conclusions, not raw traces. The artboard's finer categories (quadtree, stain, IC
decode, readback, egui) are scopes nested under the five stages, the stain under `colour`; under schema v2 the stages
are six, `post` among them, and the Print graph's own scopes nest under `post` (telemetry §5, R-534). *Was:*
"(quadtree, stain + style, IC decode, readback, egui) are scopes nested under the five stages" (stale value, replaced
by R-485 and R-534; telemetry §5's "stain + style" is "stain").

**The print stage (R-488, R-497).** The Print graph is a stage of its own in the frame record, `stage_ms.post`, with the
degrade level that ran, `post_level` (`full`, `reduced` or `plain`), per frame; the profiler shows it beside the five.
Its time never enters the Auto arbiter's rung solve, and the post level is the arbiter's motion-regime lever, under
Auto only; `post_level` is recorded under every tier (R-557, rulings RQ-479 and RQ-495).
It bumps the schema to v2, `principia-profile-v2`, and every reader accepts v1, a file written before it read as
telemetry §5 says (R-534; R-497, K3). *Was:* "It bumps the schema, whose version is RQ-399's; a file written before it
is read as telemetry §5 says (R-497, K3)." The profiler names the stage "print stage" (the human's ruling on RQ-497, 21 Oct 2026), its key `post`
(applied per R-369). *Was:* "The post stage".

**For agents, the same data structured:**
```
prin profile --scenario deep_zoom_03 --frames 600 --json out/prof.json   # a fixed scenario, headless
prin profile report out/prof.json                                       # p50 / p95 / p99 / max, moving and still
prin profile diff out/base.json out/prof.json --threshold 5%            # exits non-zero on regression
prin profile query "top 10 scopes by p95" --live                        # query while running, same schema
```
Scenarios are deterministic.

**`deep_zoom_03`** zooms the quadtree the app draws from, on the CPU, with no adapter and no present stage:
- **the chart:** the start plane, `z₀ = 0` over the first two latent axes, on the default integrator, to a horizon of 1;
- **the camera path:** a square view centred on (0.38598510206627, 0.03), a point on the edge between the starts that
  collide by the horizon and those that do not. It is one plane unit wide at frame 0 and halves every 25 frames until
  frame 500, then holds still. The path is a function of the frame's index alone;
- **the depth:** twenty octaves, to a view 2⁻²⁰ wide. A 64-point figure keeps a quad at 32 to 64 points across, so the
  view is one or two quads wide and the tree goes from level 1 to level 21;
- **the work:** quads of 4 × 4 samples, one copy, 4 samples marched a frame on the calling thread, so which quads land
  in which frame is counted and never timed;
- **the frame count:** 600, 500 of them moving. A shorter run is the start of the same path.

Buttons: Export trace (JSON; it also writes the Chrome Trace Event format for Perfetto
and `chrome://tracing`, R-207), Open in Tracy, Headless render….

**Run benchmark… (R-493 to R-499; `principia_benchmark.md` §5.1).** A button of the Profiler window, beside Export trace.
- **The dialog:** the mode, Quick, Full or Soak, each with its estimated time (the design doc §4's, until the first Full
  run on the reference machine measures them, R-495); a plain statement of what is recorded, "device, OS, driver,
  build, the scenarios' settings and the timings", then "Nothing about you or your files. You can read the file before
  sending it."; **Plug in**, for Soak and, on battery, recommended for Full, the power source and low-power mode
  recorded; Cancel and Run.
- **During the run:** the chrome is hidden and the scenarios draw into a fixed-size offscreen surface in Fit, the same
  on every device, which the window shows scaled to fit and letterboxed, so the window's size never changes the work
  (R-535; *was:* "the figure fills the window (the window's size and the work, RQ-400)"); on a phone the run records
  the visual-viewport size, requests a wake lock and is marked "mobile, best effort" (R-530); a thin progress strip shows the scenario's name, `n of N` and the time remaining; **Esc aborts**, the file still
  written, marked `"complete": false`, every finished scenario intact; every other input is ignored (R-496).
- **The results sheet:** per scenario p50, p95 and p99 frame time during motion, frac over 41.7 ms, time to settle and
  which axis bound; the suggested tier, "the highest `eps` and budget that held 16.7 ms"; **Save file…**, **Copy
  summary** and **Apply suggested tier**, applying it one undo entry and never automatic. The file is one plain-text
  JSON Lines file with no score (R-497). The look is `docs/gui/reference/print_graph/boards/bench.png` (layout only; no
  value in it is a measurement; its IBM Plex is not copied, the dev GUI being Ubuntu and Ubuntu Mono, §G1 and §G13).
- **First launch:** an opt-in prompt offers the Quick suite once; nothing runs unless the user accepts, and declining
  leaves the default tier (R-528).
- **Collecting results:** by hand, the saved file or the copied summary; there is no upload (R-529).
- **From the command line** the same runner (R-493): `prin bench run [--mode quick|full|soak] [--scenario ID...]
  [--out FILE]`, `prin bench show FILE [--pretty]`, `prin bench report FILE [FILE...] [--format md|json]` (R-498) and
  `prin bench compare A B [--threshold ...]`.

**What `prin profile diff` compares (REQ-TOOL-119, R-72).** Each scope's p95 in NEW against its p95 in BASE. A scope
regresses when NEW's p95 is more than P% above BASE's, `(p95_NEW − p95_BASE) / p95_BASE × 100 > P`, or, where BASE's
p95 is 0, when NEW's is above 0. The diff exits 1 when any scope regresses, 0 when none does, and 2 when it cannot read
either file as schema v1 or v2 (R-534; *was:* "as schema v1").
- **The statistic.** A scope's p95 is the nearest-rank 95th percentile of its per-frame ms over the file's frames: the
  samples sorted ascending, the ⌈0.95 n⌉-th, counted from 1 (telemetry §3: percentiles, not means). `prin` and the
  interactive path share the percentile code (telemetry §5.5).
- **The scope set.** The frame (its `frame_ms`); each of the file's schema's stages, five in v1 and six in v2, `post`
  compared wherever both files have it (its `stage_ms`, in the frames where it is not `null`; R-534, applied per R-369,
  perf review 5596612647 of PR #268, F3; *was:* "each of the five stages"); each CPU scope, named by its stage and the names from the stage down to it (`integrate/quadtree`); and each
  GPU pass, by its stage and name. A scope that occurs more than once in a frame gives that frame the sum of its ms; a
  frame where it does not occur gives it no sample.
- **A missing scope.** A scope in only one of the two files is listed, as only in BASE or only in NEW, and is not
  compared; it does not by itself make the diff exit non-zero. The output names each one, so a scope renamed or gone
  is shown, not passed over in silence.
- **The threshold, exactly (R-323).** P is a percentage ≥ 0 written as a plain decimal (`5%`, `5`, `7.5%`), and is
  read as the decimal it is written as; each p95 is the double the file gives. The test is decided exactly, as
  `100 × p95_NEW > (100 + P) × p95_BASE` in rationals, not in rounded floating-point arithmetic: a p95 of 100 → 107 is
  a rise of exactly 7%, so it is not a regression at `--threshold 7%`.
- **A file with no frames (R-323, R-328).** A NEW trace with no frame records has no p95 to compare,
  and the diff exits 2, as it does for a file it cannot read, saying that NEW has no frame records (R-323). A BASE
  trace with no frame records is treated the same way, saying that BASE has no frame records: with nothing in BASE the
  gate could never fail (R-328, confirming physics's finding 2 on TASK-M0-18).
- **A cut-off or incomplete trace (R-323, R-298, R-299, R-358).** When either file is a session that ended before its
  summary line, its last line perhaps cut off, the diff first prints, for that file, "session incomplete" and the number
  of bytes the reader dropped from a cut-off last line (0 when none). It then compares that file's frames and exits as
  it would for a complete one, so an incomplete trace is never compared over fewer frames in silence. When either file
  is a complete session whose last line, after its summary line, was cut off (R-356), the diff first prints, for that
  file, the number of bytes the reader dropped after the summary line, without "session incomplete", since the session
  is complete; it then compares the file as any complete trace. The bytes are printed before a refusal for no frame
  records too, so they are always reported and nothing is compared silently (R-358).

### Export & share

On a time-axis chart the export block gains `time_axis: { ic_axis, t_lo, t_hi, warp, rows }` beside `range_policy: frozen`
(a time axis takes one colour window over all its rows; per-frame is refused).

- **Image:** size (multiples of the view), format; **embed the view (pxpack)**, and optionally **the stain's WGSL**. The
  picture carries its own settings, so opening it recreates the view exactly (§G9).
  **What an image export fixes (R-581 to R-583; `principia_export_details.md`).** Every measured colour window is frozen
  at the window on screen when Export is pressed, and the share of pixels each clamped is recorded; the colour-vision
  simulation is never in the pixels unless **As seen with: <mode>** is picked (a checkbox, off by default, offered while
  the simulation is on), which is recorded and suffixes the file name; `render_scale` is 1 in every export; every mark
  length is in base px, scaled by `output_width / base_width`; and an optional **physical size** (mm and DPI) sets the
  width and writes the PNG's `pHYs`. The export block beside the record says which.
  **Styled / Plain (R-489):** with a Print graph active the dialog offers the figure styled or plain, and figure export
  defaults to **Plain**, a scientific figure being the renderer's pixels (`principia_dd_image_embedding.md` §9); the
  Print graph travels in the record either way (`RenderState.print`, R-491).
- **State:** copy snapshot (JSON), save snapshot, load; a share link (`principia://view?…`). The spec is the object and the
  picture is its shadow (`principia_export_animation_contract.md` Part 6).
  Snapshot JSON, share links and pxpack carry `SimConfig` and `RenderState` in their one canonical
  serialisation (`principia_gui_state_contract.md` §2, R-309).
  That record is the export's sidecar: with `SimConfig` it carries the tilt map (`tilt_map=sheet|lean`, R-474), a
  curved chart's tilt (R-473), each energy-type axis's mapping (R-471) and a saved chart's definition (R-475), and
  beside it F3's fill mode (`f3_fill=extend|fit`, R-472) and the lines (`Lines`, R-476).
  If TASK-M2-52 confirms that R-709's clamp arises, it also carries, per pixel, which pixels are "held at floor".
  With `SimConfig` it carries the occupant, its regularisation and stepper, and, for a pair measured not to work, its
  warning, the measured text (R-561).
  With `SimConfig` it carries the links, each block's id and parameter values, written in full even at the defaults
  (R-483, X1, X2), and beside it the build hash and the schema version, so a receiver refuses a decoder it lacks
  rather than substituting one (R-483, X4). Importing any of these is the identity on `SimConfig` and `RenderState`
  (R-484, RT1).
- **What the image embeds (R-484, RT2, RT3).** When the view's record does not fit the image's low bits, the embedding
  drops whole tiers from the bottom, the custom shader source first, then the colour, never the physics; before the
  share the window shows which tiers fit at the chosen size, for example "embedded at 64²: physics; colour and custom
  shader in the PNG text only", and if the physics does not fit, "not embedded". The PNG's `tEXt` chunk always carries
  everything. The record is never cut to fit (R-483, X6).
- **Present:** hide all chrome; Esc returns.
  With the chrome hidden the figure fills the window, as with F3 (R-406), in the mode View › F3 fills by sets (R-468;
  applied per R-369).

### Display — the last stages

**Order is fixed (R-67, R-487, R-531, R-618):** SimState → stain → [the lines drawn through] → Print graph → display scale → Print graph's screen pass → gamut clamp → [the lines drawn over] → colour-vision simulation → screen (R-111): the lines drawn over keep the line system's place after the gamut clamp (R-476 M2; R-531, ruling RQ-395), and the Print graph's `device_px` nodes and screen-anchored sheet run in its screen pass, after the display scale (R-618, closing RQ-538; `principia_print_graph.md` §6.2). *Was (before R-618, gui review 5661813927 of PR #293, G3):* "SimState → stain → [the lines drawn through] → Print graph → display scale → gamut clamp → [the lines drawn over] → colour-vision simulation → screen (R-111)". *Was:* "SimState → stain → [the lines drawn through] → Print graph → display scale → gamut clamp → colour-vision simulation → screen (R-111), the lines drawn over coming after the Print graph (R-487; where exactly is RQ-395, and until it is ruled they keep the line system's place after the gamut clamp, R-476 M2)." The stain colours the data, the Print graph prints it,
the display scale and gamut clamp finish it, and colour-vision simulation shows how the finished picture is seen: the
simulation sees the final in-gamut colours. *Was (R-67, before R-485 and R-487):* "SimState → stain → style → display
scale → gamut clamp → colour-vision simulation → screen (R-111). The stain colours the data, the style draws it".
- **Print** (R-485 to R-492; `principia_print_graph.md` §7.1) replaces Style: the **Print panel**, Display › Print.
  - A **Plain / Print** toggle at the top. Plain is the default and the identity.
  - **Slots**, top to bottom: Palette, Medium (the preset families as groups), Ground, On the ground, Unfinished, Age,
    Viewing (design doc §5), each a dropdown with a small live thumbnail of the current view in that choice, and the
    slot graph's **settings** beneath it, not its node parameters; and **Boil** (off, per frame, every N frames; off
    by default, R-490). Palette acts on the finished colour (R-524). While the Medium is a screen medium, Viewing is
    off by default and the panel shows why, "Viewing assumes a sheet: off by default for a screen medium" (R-525).
  - A **preset gallery**: the 111 presets as live thumbnails of the current view, grouped in 12 families, the lab's 103
    in its 11 and R-130's eight in a twelfth, labelled "Poster", its "Default" always shown as "Poster › Default", never
    a bare "Default" (R-532; *was:* "the 103 presets … grouped by the lab's 11 families");
    picking one fills the Medium slot. Thumbnails render at low resolution, lazily, at most a few per frame.
  - **Edit graph…** opens the graph editor, the Stain's node editor reused (same wiring, typed ports, undo and keyboard
    scopes) on the same graph the slots show (design doc §7.2).
  - **Reset to Plain**, one undo entry.
  - While any Print graph but Plain is active, a badge names it ("Print: Linocut", R-489) in the figure's header strip,
    above the plot, never over the figure (R-523, ruling RQ-397; *was:* "its place on the canvas is RQ-397"). Measurement never reads the print, and goldens and scientific checks run under Plain (R-489). The look is
    `docs/gui/reference/print_graph/boards/panel.png` (reference only, R-485), with four departures (§G13): its canvas
    corner badge is the header strip's (R-523), its "103 in 11 families" is 111 in 12 (R-532), its IBM Plex is not
    copied, the dev GUI being Ubuntu and Ubuntu Mono (§G1), and its six slots gain "On the ground", between Ground and
    Unfinished, which the slots above require (applied per R-369, gui review 5608411706 of PR #281, F3). *Was:* "with
    three departures (§G13): …, and its IBM Plex is not copied, the dev GUI being Ubuntu and Ubuntu Mono (§G1)."
- *Was (before R-485, which with R-486 supersedes R-130; R-130's eight styles are ported as additional Print graph
  presets, R-532, ruling RQ-396, where this note read "R-130's styles are kept as RQ-396 decides"):*
  **Style** is optional and applies to the figure only. Scientific checks run with **plain**. The styles are the poster's
  (`workbench/principia_poster_both_sides.html` and its press module; ✱ R-130). **Watercolour & pencil** is its painted
  treatment (`window.stainPaint`, :2375–2388: a slight blur and desaturation, a soft graphite line where the colour
  changes, and the paper grain when Paper is on). **Print** is paper.design's CMYK halftone shader (Paper Shaders,
  Apache-2.0; :2872) with the poster's patches (:2876–2892): each plate slips as a whole (per-plate misregistration,
  :2881–2888), the finest screen is a cell ceiling (`u_maxCells`, :2879, :2892), and the base dot is controllable (:2878).
  v1 offers plain, watercolour & pencil, and the seven print presets, named as the file names them (:2875): Default,
  Drops, Newspaper, Vintage, Poster78, Riso, Duotone.
- **Colour-vision simulation:** off, deuteranopia, protanopia, tritanopia, achromatopsia (R-123). It is the viewer's
  setting, `ViewUI.cvd`: never undoable, never written to a record or restored from one, remembered across sessions,
  and never in an export unless Export & share's "As seen with" is picked (R-582; `principia_export_details.md` §3.2).
- **Overlays:** cursor crosshair. *Was (before R-509):* "class edges, cursor crosshair"; class edges are a Lines ▾
  preset (§G2; R-509). *Was (before R-476):* "grid, class edges, `t_end` contours, cursor
  crosshair"; the grid and the `t_end` contours are Lines ▾ presets (§G2; R-476, L2).

The display stage stays global and outside the pipeline (Part II §12). This window and the Overlays menu (§G2) replace the
corpus's top display bar (R-67).

### Run — from the top bar

On a time-axis chart the Integration section's horizon row gains the axis's range: `T_horizon` stays the top of the axis,
beside the window `t_lo`, `t_hi ≤ T` and the warp (linear or log; log needs `t_lo` at one boundary or later). Integration
still starts at `t = 0`; the strip's horizon item reads `t 0.5–13`.

Rarely changed, so it lives in a window, not on the page. Every field is a `SimConfig` field (gui_state_contract §2).
The window is titled "Run". **Its text is labels and values only:** no captions or explanatory lines; a few words
appear beside a field only when an entry is refused ("min 0.4"), and a cryptic name may carry a short hover tip.
**The Run window exposes the parameters the contracts define, under their contract names (R-68).**
- **Integration:** integrator_contract Part 3's parameters — `T_horizon` (physical time, default 50, raised or
  lowered, `∈ [0.4, 200]`, Part 5; R-132 as amended by R-575, its range R-610: the floor one escape window (0.4
  provisional, R-29; the floor follows the window's value), below which the escape arm cannot fire, the cap 200 until
  long horizons are measured for cost; *was:* "`∈ (0, 200]` meanwhile, … its range RQ-555"; *was:* "`∈ [50, 200]`,
  default 50"),
  `Δ_sync` (default 1/8), `dt_step` (`none`'s block, default 0.001; under `none`, `Δ_sync` a whole multiple of it; a non-default value's `N_sub` thresholds shown as uncalibrated) and `η` (the regularisers' accuracy), editable runtime settings on the sim key, `N_max` (default 64; at most the substep table's maximum length, a larger value refused with its reason), `r_sub` / `gamma_sub` (editable: the substep thresholds are generated from them per sim key), `r_coll` (a user-exposed sim key, Part 7), `r_close`,
  `eps_E` / `eps_L` — and the integrator occupant (stepper × regularisation; Heggie × RK4 is the default (R-560),
  Aarseth–Zare is kept for benchmarks; Part 2b). The regularisation (`none` included) and the stepper are two
  selectors, and every pair can be chosen (the Euler pairs in the debug selection only, Euler never being a production
  option, REQ-INT-015; applied per R-369, qa review 5607548278 of PR #277, Q6); a pair measured not to work shows its warning beside the selectors, the
  integrator contract's measured text, and stays selectable (R-561; Part 2b's pair table). The warning is also in the
  status line (R-615, closing RQ-525: "the Problems panel" is the status line and the Run window; *was:* "Problems
  panel (which panel is RQ-525)") and in each export's settings (§ "Export & share"). *Was:* "Heggie with KDK
  leapfrog is the general default".
- **Compute math mode:** the shipped mode (fused and reassociated, NaN and infinity honoured) is the default; the
  GPU agrees with the CPU structurally and with itself exactly on one device (`principia_parity_contract.md`, three
  kinds of agreement). The mode is on the sim key and the cache key, so changing it re-integrates. In the browser
  build the control is shown disabled, with a note that the browser chooses the mode.
- **Escape:** the escape rule, by the kernel's names (`kernel::detect::escape_rule`: Fewbody by default, Closure (shape
  closure + energy sign, R-29), Energy floor, Distance floor, Chazy), whether the first label stops the march (off by default:
  the label is live), `tau` and the escape window (0.4 time units, provisional).
  There is no persistence count (change 11).
- **Refinement:** quality (the preset selector — Auto, named tiers, Custom; gui_state_contract §6), with the **Custom
  quality fields** (`N`, FTLE; R-129), greyed under Auto or a tier and switching to Custom when edited; frame budget (ms), max depth, ensemble `E` (samples
  per pixel); the **target-utilisation ceiling** (telemetry §6.4, "A deliberate ceiling, user-visible"; R-129).
- **Recompute** and **Cancel**, with progress.

**`T_horizon`'s ends (R-575, R-610; gui review 5627122883 of PR #283, G8, applied per R-369).** A typed value in
`[0.4, 200]` is taken; a value below 0.4 is refused, since below one closure window the escape arm cannot fire, the
field showing "min 0.4" beside it until the next entry; a value above 200 is clamped to 200, the cap staying until long horizons are measured for cost (R-610).
The 0.4 in the range and the note is the escape window's value (integrator contract Part 3, 0.4
provisional, R-29), and moves with it (R-610, flagged).
**The floor** (applied per R-369 under R-610, replacing PR #283's interim): a press of ↓, with or without Shift or Alt
(§G3), or a drag, that would take `T` below 0.4 sets `T` to 0.4 if `T` is above it, and otherwise leaves `T`
unchanged; ↓ never raises `T`. So Shift+↓ at `T = 10` gives 0.4, and ↓ at `T = 0.4` leaves 0.4. ↑ and a drag stop at
200. *Was:* "A typed value in `(0, 200]` is taken; a value at or below 0 is refused with its reason; a value above 200
is clamped to 200, as before R-575, since only RQ-555 can move the cap. **The floor** (gui review 5627280803 of PR #283,
N3; applied per R-369): a press of ↓, with or without Shift or Alt (§G3), or a drag, that would take `T` to 0 or below
sets `T` to the Alt step, 0.2, if `T` is above 0.2, and otherwise leaves `T` unchanged; ↓ never raises `T`. So Shift+↓
at `T = 10` gives 0.2, and ↓ at `T = 0.2` leaves 0.2."

The surfaces with no artboard (the Custom quality fields, the utilisation ceiling, the Profiler's Arbiter tab, the
passive-logging switch and indicator, the compute math-mode control and the Profiler's math-mode line) are checked by presence only, not layout, until the M8 dev GUI.

### Result… — the full-precision batch run (R-572)

`docs/design/principia_results.md` is its design. **File › Make a result…**, the Measure tool's kept region (§G10) and
the Inspector (§G8) open the **Result** window, prefilled from the view: it lists every field that differs from the
view (the region, a uniform `nx × ny` grid with refinement off, precision **f64** by default or **f32**, the horizon,
`E` and `r_coll`, the stored times, the horizon by default plus any playheads added, and the copies, one per pixel by
default or all `E + 1`), with a cost and size estimate from a timed 64-pixel pilot and a warning when `T` passes the
precision's predictability horizon. **Start** runs the job in the background, with rows done, failures and time left;
**Cancel** keeps what finished ("cancelled at 37 %") and **Resume** continues it; **Copy command** gives
`prin batch --job job.json`. **File › Open result…** opens a result view: the badge "Result · f64 · 1024² · T 50" in
the figure's header strip (R-523), drawn from the stored payload with nothing integrated, stain edits live, sim-key
edits disabled with the reason, **Explore from here**, the scrubber snapping to the stored times; **Compare** flips
against the live view ("visual only: different sampling") and **Make the f32 twin** gives the per-pixel difference
map. Like the other windows here, it moves and resizes (R-461).

*Fix round 1 of PR #283 (gui review 5627122883, G1, G2, G5; applied per R-369):* the launch control is **Make a
result…**, in File (after Import picture…), Measure's side panel (§G10) and the Inspector (§G8); **Open result…** is
in File beside it. In a result view zoom and pan are display magnification of the stored pixels (§G1), and the view
source is engine state (`principia_gui_state_contract.md` §2, "The view source"). While a result view is open the
Result window shows its record, with a **Compare** section holding **Compare with live** (a labelled toggle that flips
the figure), **Make the f32 twin**, and, once the twin has run, the difference map as an image with its counts and
distribution beside it (`principia_results.md` §3.5).

### Trace… — every trace setting (R-541 G5)

Opened from Overlays ▾ › Trace's button and the Trajectory panel's Trace `⋯`. It holds **every trace setting** in the
trace demo (`docs/gui/reference/trace/trace_markers.html`) and the Listen demo (`trace_sound.html`), with their defaults
(`principia_lines.md` §8, R-538), under a preview strip drawn with the current settings. It applies to `all traces` or
to the current tab only: the current tab's own settings, kept with its trajectory, its edits one `SetField` as the
others (applied per R-369, R-541 P7).

| Group | Controls (default **bold**) |
|---|---|
| Line | colour **Fixed** `#fff27a` / Ramp along time; ramp **Sunset** · Viridis · Magma · Ice · Ember · Aurora · Mono · Custom… (three stops), `rev`; width **2.2**; **fade off the slice** (momentum proxy, R-509, floor 0.18); time ticks Off · Every 1 · **Every 2** · Every 5, **labels** |
| Direction arrows | shape Off · **Filled triangle** · Open chevron · Half barb · Notched · Dot; size **8 px**; every N px of path · **Δt of time** · N per trace; value (**Δt 1.0**) |
| Animation | mode Static · **With the playhead** · Own clock; repeat Once · **Loop** · Back and forth; speed **3 t/s**; tail only (off); tail Δt **3.0**; show the rest faintly (off); **head marker, labelled with its time** |
| Markers | **end event icon**; syzygies, coloured by the middle body (**off**) with style From the icon set · o–o–o · Three in a row · Line and bead · Numeral tag · Crossing tick · Eclipse, and **fade stutters**; **leaving / re-entering the chart**; leaving / entering the window (off); seams (off); join jumps dotted (off) |
| At the edges | **off-screen icons pinned (faint)**; **repeat in wrapped copies**; **outline the chart's square**, Overlays › Chart's one toggle (R-556, RQ-461; *was:* "(built once RQ-408 is ruled, as it rules; RQ-461)"); forbidden hatch (off, R-470) |
| Icons | icon set **Principia** · Arrows · Pictures · Orbits, `key…` opens the icon key; icon size **1.4×** |
| Kept traces | one row each with its swatch, end and `×`; `clear kept` |

Footer: `reset`, `save as default`. When nothing is playing or scrubbing, the whole trace to the horizon is drawn
(R-538 TF3), for a trace of the default length; a `Window` or `LastDt` length is kept as chosen (RQ-427 (a); R-556, RQ-465
(a)). The kept traces' colours are R-538's trace palette, each checked against the body colours and the stain classes,
a failing colour alone replaced (R-556, RQ-447 (b); REQ-GUI-333). The table is R-541 G5's, the outline entry included
(R-556, RQ-461; *was:* "its outline entry excepted"); the bold defaults are R-538's. *Was:* "the whole trace to the horizon is drawn (R-538 TF3).
The kept traces' colours …" (merging main's PR #263, which applied RQ-427 (a); applied per R-369).
Paused at `t = 0` the trace is drawn dotted, not yet played; a new trace while playing restarts at `t = 0`; every
icon, the start's included, is kept wholly on screen (R-569; §G2's "Trace playback and icon placement").

### Listen… — every sound setting (R-541 G6)

Opened from the Trajectory panel's Listen `⋯` and the expanded strip (§G2). It holds **every sound setting** in
`docs/design/principia_listen.md`, in two columns, left Sound, Loudness and Listen, right Pitch & analysis, Events and
Effects, with a readout row under both (`principia_listen.md` §11's readout).

| Group | Controls (default **bold**) |
|---|---|
| Sound | ♪ sound on (**off** at launch), `sweep a row` + speed (**10 s**), known orbit (**—** · figure-eight · figure-eight 1% · Burrau 3:4:5 · Lagrange), instrument (**Sine (pure)**), voices (**16**), strikes on (**each syzygy** · every crossing time ÷ · only when a line changes) with ÷ **2** |
| Loudness | **follows the shape's movement** / normalised; min level **15%**; max **100%**; volume **60%** |
| Listen | **follow the head** / whole run; horizon t ≤ 20 · **60** · 150 · 400 |
| Pitch & analysis | signal **angles + rotation** · angles only · shape vector; channels **stereo by winding** · stereo θ/φ · mono; window **fixed, centred** · grows · grows, last half; fixed × t_c **6.0**; 1/t_c is 110 · **220** · 440 Hz; **fit to hearing**; **spectrogram strip in the Time column** |
| Events | **close approach**, **collision by pair**, **escape / ejection**, syzygy tick (off); event level **80%** |
| Effects | each a switch + amount slider + value: **reverb ← spread (×1.40)**, **Doppler ← expansion (×1.50)**, bit-crush ← entropy (off, ×0.60), **width ← angular momentum (×1.50)** |

The defaults are R-555's (RQ-454 with the human's Listen effects follow-up): the demo's code, sound off at launch and
Sine (pure), but for reverb, Doppler and width, on by default, which the code has unchecked (`principia_listen.md`
§9). *Was:* "The defaults are the demo's code (`principia_listen.md`), where R-541 G6 has sound on, Warm sine, reverb
on and width on (RQ-454, the code applied meanwhile)." and the Effects row "reverb ← spread (off, ×1.40), Doppler ←
expansion (off, ×1.50), bit-crush ← entropy (off, ×0.60), width ← angular momentum (off, ×1.50)". **The instrument menu is grouped**: pure (5), keys (3), struck (10), bowed and
blown (7), voices (4), synths (8), textures (2), one instrument per row; which instrument is in which family is
written by TASK-M8-65, which builds the menu, meeting the counts, reviewed by gui (R-556, RQ-459 (a); R-72). The art board compresses rows to fit. Each control is a field
of Listen's state, the GUI's own, never the sim key: none re-integrates but the horizon, which integrates the shown
trajectory on (`principia_listen.md` §10).

## G6. Legend — generated by evaluating the stain (`06_legend.png`)

Walk back from OUT; sample each map over its **declared input domain** (the node interface declares it, inheriting the
manifest's per-field domain by default); push the samples through the real combiners. The stain editor shows this same
legend under its preview, built the same way, so there is one legend and no second copy; it updates with every edit and
goes out with an exported figure (`stain_editor.md` §4d). **Each dimension gets its own key:**
- categorical: swatches, with their shares of the view (a share is undefined, drawn "—", never 0%, where every area
  weight is 0, as at Lean each axis's one-target corner `|τ₁| = |τ₂| = 90°`, `ray-degenerate`; R-554, ruling RQ-471);
- then a separate bar for what lightness (or any second channel) encodes, "dark ← → light" with the range ends;
- number ramps: ticks placed through the curve (a log curve gets log-spaced ticks);
- direction fields: a sphere key (the node's own sphere colouring, sampled);
- coordinate maps: their colour square (e.g. `u → red`, `v → green`);
- a compose-colour node: which field drives lightness, chroma and hue.

It's called **"Legend"**, never "Fate". The outcome legend uses colour_composition §1.4's canonical palette (R-77) and
its 1-based class names (R-449, superseding R-22's 0-based display labels): "collision 1–2", "collision 1–3", "collision
2–3", "triple collision", "escape body 1", "escape body 2", "escape body 3", "triple ejection", each from the one display
function (payload §2, "What a person reads"); no key shows "body 0" or a pair id. Under a Burrau chart preset each
key that names a body shows its mass beside its number, e.g. "escape body 1 (m = 5/12)" (R-549, RQ-335). Its keys are the nine classes,
physical outcomes only (R-444), each a flat swatch: the black key reads "bounded / nothing yet", which `running`,
`sim_failed` and a reserved code share in the outcome view (R-446), a `decode_failed` sample drawing blank, with no key
or share (R-511; *was:* "which `running` and every failure share"); it has no "degenerate", "collision @ t=0", `running` or `sim_failed`
key. **Each key's name is the outcome class's name from the same display module** (applied per R-369): the black
class's is "bounded / nothing yet", the other eight's the function's names for their `state` and `detail`.
**No forbidden-region key (R-467, amending R-446).** A presentation legend has no "forbidden region" key and no
share for it: a pixel REQ-COL-102's lane marks forbidden, either of the chart contract's hatches (the domain's end and
the universal fallback; colour_composition §1.4), is not part of the chart and draws the canvas background, unkeyed.
**The nine classes' shares are area statistics over the chart's own pixels** (chart_decoder_contract Part 3; §G7): a
visible pixel counts only if every axis is inside its primary range, and a pixel that is not a system, a domain's end
or a state that fails the validity check, leaves every share and the total, so the shares sum to 100 % of the
counted systems (applied per R-369). Inside `[0,1]²` the shares are unchanged. **The debug view's key** (§G2, View ›
Debug view) comes after the stain's own keys: "Debug", three entries, "forbidden (chart)" in the hatch style, "decode
or sim failure" in `debug_invalid`'s style and "NaN / Inf" in its own style (REQ-COL-110), each compared as the style,
not as one colour (R-136), each drawn always with its count, the number of the figure's pixels drawn in it, and its
share of the figure's pixels, raw pixel counts, not R-408's statistic. *Was (R-446, applied per R-369):* "A forbidden
chart region keeps the hatch, and the outcome legend keys it with one more key after the nine, labelled "forbidden
region", drawn in the hatch style (`debug_invalid`) …; it is drawn always, its share 0 where the view holds no
forbidden pixel"; "Its share and the nine classes' shares are area statistics over the view …; a pixel hatched because
the domain ends there … is drawn with the key's hatch but leaves every share and the total; the forbidden key's share
is that of the states that fail the validity check, §G7's "forbidden in view".".

**A free-fall slice under `η_E` is almost all `decode_failed`, drawn blank, and that is expected (R-441, reworded by
R-446 and R-511; dd_decoder §3.7).** *Was:* "drawn black". Energy
normalisation scales the momenta, `pᵢ ← η_E·pᵢ`; with zero momenta it cannot reach any `E*` above the potential, since
scaling zero momenta cannot raise the kinetic energy. So with `η_E` on, every pixel of a zero-momentum (free-fall)
slice whose `E*` is above its potential `U = V₀` is tagged `DEGENERATE(ENERGY_UNSCALABLE)`, and any pixel whose `E*` is
below it `DEGENERATE(ENERGY_INFEASIBLE)`: these are `decode_failed`, drawn blank in the outcome view, as a pixel that is
not a system, with no key or share (R-511, ruling RQ-379; colour_composition §1.4). *Was (R-446):* "drawn black
`#141418` in the outcome view, the bounded / nothing yet key of the outcome legend". A pixel the mass block has already
tagged, such as `DEGENERATE(M01_TINY)`, keeps that tag rather than an energy one, but it is `decode_failed` too and
drawn the same, blank (R-511; *was:* "drawn the same black"). The one exception to the colour is where `E* = V₀` exactly: the IC is already at the target, the
decode is untouched and untagged, and the pixel integrates, drawn in its outcome's colour once its event fires.
`V₀` varies over the slice and is negative, so only an `E* < 0` inside its range has such a contour
`V₀ = E*`, between the `ENERGY_INFEASIBLE` and `ENERGY_UNSCALABLE` regions; on a sampled grid it shows only as
scattered pixels where a sample lands on it exactly, not as a drawn line. `η_E` is then a no-op on every free-fall
preset, and the near-uniform blank (R-511; *was:* "black"), with that contour its only exception, is expected, not a bug.
The Chazy stains draw the same samples blank too, as every presentation view draws a `decode_failed` sample (R-511,
ruling RQ-379; dd_chazy_final_motion §7), so the same slice reads blank there; View › Debug view shows them as "decode
or sim failure". In both systems these samples leave every share and its total (R-511 Z1), so the black key's share
counts only the systems drawn; the debug view counts them (dd_chazy_final_motion §10.10). *Was (R-467, ruling RQ-319,
applied per R-369):* "The Chazy stains draw the same samples black too, Chazy B's `#141418`, as every presentation
view draws a failure …, so the same slice reads black there"; "In both systems the black key's share counts these
samples, so there it reads near 100 % and is not a bound fraction; the debug view's counts separate them". *Was (RQ-319, decided per R-369):* "The Chazy stains draw the same samples with the render contract's hatch
(`debug_invalid`), as they draw `sim_failed`, not black, …, so the same slice reads hatched there." The
tags show in the η_E debug view (R-446), the debug views that keep the invalid hatch and their own palettes: the
`state` view shows `decode_failed` and the `detail` view its failure category (debug_tooling_plan §B), and together they
are the η_E debug view, R-467's View › Debug view; nothing new is built (R-546, RQ-333 (a)). *Was:* "today the `state`
view shows `decode_failed` and the `detail` view its failure category (debug_tooling_plan §B); which view the ruling's
"η_E debug view" is, is RQ-333." *Was (R-441):* drawn degenerate's white `#ECECF0`.

**The trace block (R-541 G8).** While a trace is shown, the legend gains an `on the trace` block under the stain's own
keys, before the debug view's key: the line (and each kept trace's colour), the start star and the end icon for this
run, each drawn as the figure draws it. With sound on it adds `♪ ◀ left ▶ right` in `principia_listen.md` §11's
channel colours. The full key is `Trace… › key…`. The block is a key of figure marks (R-539), not a dimension of the
stain; walking the stain adds nothing to it (applied per R-369, R-541 P13).
While the trace is drawn dotted, paused at `t = 0` (R-569; `principia_lines.md` §8, "Animation"), the block gains one
key line, its line drawn dotted as the figure draws it: "Dotted: paused at t = 0, not yet played" (the human's words,
which win, R-616; the demos' key reads "Dotted: paused at t = 0, the whole trace, not yet played"; *was:* "…, RQ-533"). The full key
(`Trace… › key…`) carries the line always (applied per R-369; REQ-GUI-328).

**The state map's legend (R-542; `principia_state_map.md` SM9).** A Chart position stain's legend is its colour slot,
base and layers, drawn with no brightness over the target chart in the chart's own aspect ratio (2 : 1 on the sphere,
the triangle on the simplex, `rgb(18, 19, 21)` past it), with a 6 px ring (a 1.6 px stroke over a 3 px `#0b0b0e` outline,
legible on light bases) at the hovered system where it is now: white
inside the chart, grey `#a8a8a8` and pinned 5 px inside the edge when the system is past it, and not drawn under
"none", the readout saying why (SM9's transcription of `smLegend`; board 6). It is the stain's own colour key, first;
the brightness key follows where a value drives lightness, then R-541 P13's trace block, then the debug view's key
(applied per R-369). *Was:* "drawn over the target chart's square, with a ring at the hovered system where it is now,
drawn on the edge when it has left (board 6)".

## G7. Chart builder (`03_chartbuilder.png`)

- **Each axis has a kind:** latent direction (any mix of the eight `z` components, normalised; a normalise button shows
  `|q|`), physical quantity (energy, `L_z`, virial ratio, mass ratio…, with a range and what is **held fixed**, e.g. "z₀ along
  the other 7" — the kind-2 residual convention, chart_decoder_contract Part 3), or Burrau dimension (Euclid `(m, n)` → the
  primitive triple, and the neighbourhood swept, e.g. mass × momentum).
- **Time, once per chart.** Time sits beside the kinds of either axis but is not a fifth kind (the four kinds map an axis
  into `z`; time picks when to read): choosing it tilts that screen axis to 90° toward time. On the other axis it is dimmed
  with "one time axis per chart". Its row shows the range, the warp and the rows, with the store's size at this tier
  ("stored rows 1× ≈ 1.3 GB", 2× offered). Morphing to an IC-only chart is a slide, not a cut.
- **Presets are saved pairs of axes and are editable:** Save, Duplicate, Delete. Each preset also carries the values
  the resets and Home read (§G2, R-466): a base point, a centre `(u, v)` and a window, defined by TASK-M6-45 (R-72,
  REQ-GUI-224); a saved preset stores them with its axes. Save of a chart within §G2's formulae, `q₁ = σ e_a`,
  `q₂ = σ e_b` on two latent coordinate axes, stores its `z₀` as the base point, so the centre its coordinates on the
  axes, and its scale `σ` as the window, and that saved view is the preset's home view. Any other saved chart, a
  physical or Burrau axis, a mix of components, or two scales, stores its whole saved triple `(z₀, q₁, q₂)` as its home
  view: its base point is `z₀`, its centre the square's, its window 1, so the zoom row reads 1× at the saved view and
  zoom is relative to what was saved. Duplicate copies the three, exactly. Save on a user preset whose axes were edited
  writes over it; on a built-in one it adds a new preset. On the mock the presets are these, placeholder content, the real
  engine's being REQ-GUI-082's; at the decoder's default links, with `μ_max` in range and η_E off, each base point
  decodes to a system (chart_decoder_contract Part 4, R-570, R-597, R-598), the masses being `softmax(0, μ₁, μ₂)` with
  `μₖ = μ_max · tanh(z_μk)` and `M₀₁` above `ε_M01` (dd_decoder §3.1):

  | Preset | Base point `(z_α, z_β, z_q0, z_q1, z_q2, z_q3, z_μ1, z_μ2)` | Centre `(u, v)` | Window `σ_h` |
  |---|---|---|---|
  | `z_α × z_β` | `(0.180, 0.410, 0, −0.227, 0, 0.312, 0.333, 0.333)`, 01_main.png's | `(0.180, 0.410)` | 1 |
  | `z_q0 × z_q1` | `(0.250, 0.500, 0.125, −0.250, 0.0625, 0.375, 0.250, −0.125)` | `(0.125, −0.250)` | 0.5 |
  | `z_q2 × z_q3` | 01_main.png's | `(0, 0.312)` | 1 |
  | `z_μ1 × z_μ2` | 01_main.png's | `(0.333, 0.333)` | 1 |
  | `z_α × z_μ1` | 01_main.png's | `(0.180, 0.333)` | 1 |
  | `z_q3 × z_μ1` | 01_main.png's | `(0.312, 0.333)` | 1 |
- **Where the builder's stores live.** All are the GUI's own, never in `SimConfig`, never undoable, and read back when
  the next GUI starts. *Chart presets* and *saved charts* are in the GUI's settings file (`crate::settings`): the
  user's saved pairs of axes after the six built-in ones, key `chart_presets`, each its two axes (kind, direction,
  quantity and range, Euclid `(m, n)` and neighbourhood) and its home values, at most sixteen in all; and key
  `saved_charts` (§G2's Save view as chart), the whole triple and the slice frame. A saved chart and a preset that stores
  a whole triple read the same resets. *Your stains* (§11) are files in the stains folder beside your shaders', one per
  stain, written as each change is made, at most 64 rows. *Warning suppression* (memory tiers §7) is a per-setting
  choice to be kept in the settings file by the setting's id, so dismissing one risky choice silences no other; it is
  not built yet.
- **A preset may pin links (R-516).** Pinning is optional and off by default. **Pin the active links** is a toggle beside
  each entry in the preset selector (the builder's presets and the Saved group, §G2's Chart section) and beside each
  preset in this window's preset list (R-516 K2), reached from the keyboard as the entry's last control (§G3). A preset,
  or a saved chart (§G2's Save view as chart), with **Pin the active links** on stores the whole `Links`, each block's id and parameter values, as
  they are when it is pinned ("designed under stick-breaking"); turning it off clears the pin. The pin is the preset's,
  the GUI's own settings, kept with the preset and never in `SimConfig`. Loading a pinned preset whose pin differs from
  the active links applies the pin with the chart, one command and one undo entry (one Ctrl+Z restores the chart and
  the links together), and posts a notice to the console, shown as the footer's latest message, naming each block it
  changed, for example "Preset 'Burrau edge' pinned its links: masses stick-breaking (was softmax·tanh μ_max 5)"; the
  Links row's amber and the decoder badge then show the change (§G2). A pin equal to the active links changes nothing
  and posts nothing; an unpinned preset leaves the links as they are (R-478, W4). The picker marks a pinned entry
  with a pin icon, its tooltip naming the pinned links. Toggling the pin is not undoable and is kept across a relaunch
  (the GUI's own settings, K3); Save, Duplicate and Delete keep or drop the pin with the preset.
- **A physical-quantity axis makes the chart nonlinear (Φ).** Pixels map through Φ, then the decoder. Lock replays Φ and the
  decoder on the CPU instead of the affine `z₀ + s·q₁ + t·q₂`.
- **Each axis carries its extension type past `[0,1]²` (R-407):** a latent direction is affine; a physical-quantity axis
  mapped linearly onto its range is affine, what fails validation not a system and blank (R-470; *was:* "the fallback
  hatching what fails validation", a stale value, replaced by R-470), and one behind a nonlinear
  warp declares nothing and is bounded (R-408's port, B1: first made bounded, by R-407's default). B1 covers the
  non-periodic quantities listed above (energy, `L_z`, virial ratio, mass ratio); an angle-like quantity declared affine
  would redraw systems and count them again, so it takes its type only by a declaration under physics review. A Burrau
  dimension takes the Burrau family's types (`principia_chart_reference.md` §5.4). The chart inherits its extension
  from its axes. **R-471:** an energy-type physical quantity (energy, `L_z`) is warped by default
  (`principia_chart_reference.md` §2.1, per pixel), every pixel of `[0,1]²` feasible and the axis bounded past its edge;
  its range mapped linearly is the option, B1's affine axis, whose infeasible pixels draw blank and log no decoder-bug
  warning (§G12). **R-506:** every physical-quantity axis, the virial ratio and the mass ratio included, likewise:
  warped to its feasible range by default (the mass ratio through the mass link), linear as an option, its pixels
  that are not a system blank; a warp not yet written (the virial ratio's) is REQ-CHART-070's, written before the
  builder offers the axis.
- **The Domain preview:** the chart's admissible region in its own coordinates, the forbidden region hatched, the current view
  as a rectangle, the boundary's formula, and "forbidden in view: N%". **Each chart supplies its domain function** (R-26:
  `validate(u, v)` on the `Chart` trait). **"Forbidden in view" counts each system once (R-408):** a visible pixel
  counts only if every axis is inside its type's primary range (periodic, one period; pole-crossing, pole to pole;
  affine, unbounded; bounded, its domain); a pixel hatched where the domain ends (a bounded axis past its edge, or a
  failed `Φ`) leaves both the count and the total; only states that fail the validity check count as forbidden. Inside
  `[0,1]²` the share is unchanged (`principia_chart_decoder_contract.md` Part 3). The preview keeps its hatch and its
  share under R-467: it is a diagnostic for building charts, not a presentation view (R-467, clause 6).
- **A quick render** (e.g. 64 × 64 at a short horizon), at the view's aspect. **Both previews are square.**
- **The links, read-only (R-478, W3):** beside the Domain preview, the active links as the Chart section's row names
  them, with a link that opens the Decoder window (§G7a); the builder never edits them.
- **The axis warps' preview (R-480, P3):** each warped axis (`K = K_max t^γ_K` and the like) has the Decoder window's
  preview widget, chart coordinate `t ∈ [0, 1]` against the quantity, with its density and, off its default, the
  default's ghost, so warps and links are inspected the same way. An energy-type axis's warp is evaluated per pixel
  (R-471), so its curve is drawn at the slice centre's `U`, `I` and masses and labelled "at the centre".
- The footer checks `q₁ · q₂ = 0` and lists the hidden directions (and the residual). Revert / Apply.

**Composed axes, as ruled** *(15 Nov 2026, TASK-M2-59; REQ-CHART-094; ported from `principia_chart_composition.md` § 2,
§ 3, § 5 and § 6.3, as R-834, R-835, R-836, R-840, R-841, R-849, R-925 and R-926 rule them)*. The builder composes; it
adds no chart type and no fifth axis kind (R-834). Its panels gain what each axis and the chart declare
(`principia_chart_decoder_contract.md` Part 3, "The primitive registry"):

- **Each axis** is a registered primitive or a combination of primitives typed in the stain's expression syntax
  (`principia_lines.md` §4.1), with its warp (linear, power, log or its feasibility warp;
  `principia_chart_reference.md` § 6.3), its extension per edge (R-942) and what it holds fixed. "Physical quantity"
  above is a registry entry under kind 2 or 3, and the side ratios are offered as a registered closed pair, on the
  side-ratio plane. A combination with no registered inverse is offered through the general numerical
  solve on the CPU, its branch rule, seams and convergence per pixel shown (R-849).
- **The chart** declares a pair map (affine by default; polar, log-polar or exponential, builder options built for no
  target, R-840) and its constraints: hold `E`, as today, and hold `L_z` (`L*`), off by default (R-836;
  `principia_dd_decoder.md` §3.7). On a free chart the `L*` slider is a slice, by value, and never a tilt target.
- **The Domain preview shows why.** Under the hatch it gains one line: a refused pair shows its refusal's name and text,
  with no quick render; a labelled pair shows its label, and a numerical axis its seam, drawn. It reads the `Refusal`
  and the label (`principia_chart_decoder_contract.md` Part 5), so nothing is written twice. The same contours a
  primitive's overlay draws are drawn on it.
- **The route** the chart takes on the fragment side, `closed form` or `table`, is its label (R-935); no chart is
  refused for want of closed-form shader code (R-925), and every chart is evaluated on the CPU (R-926).

## G7a. Decoder (no artboard; R-478 to R-482)

The **Decoder** window (Windows › Decoder…, or **Decoder…** in the Chart section) chooses and tunes the link functions,
which belong to the decoder every chart passes through (R-478, W1;
`principia_chart_decoder_contract.md` Part 2.5). It is a window under §G5's rule.

- **One row per block** (R-479, D1): Masses; Configuration α; Configuration β; Momenta, the last setting the four
  momentum controls together. Each row has:
  - **a link dropdown** listing only the registry entries onto that block's codomain, so an incompatible link cannot be
    chosen; the default first, marked "(default)";
  - **the link's parameters** (R-481), numeric fields with sliders, each showing its allowed range and taking no
    value outside it, greyed with "no parameters" when the link has none; switching link keeps a parameter of the same
    name and sets the others to their defaults;
  - **a preview** (below);
  - **"reset to default"**, dimmed while the row is at its default link and parameters.
- **The footer** (D2): **Reset all to defaults**; the text "Changing a link re-integrates every pixel"; **Apply /
  Revert**, as in the Chart builder. Edits are staged, so dragging a parameter does not re-integrate on every frame;
  Apply sends the whole `Links` in one `SetField`, one undo entry, and re-integrates; Revert drops what is staged. Both
  are dimmed with nothing staged, and closing the window keeps the staged edits.
- **Home and the section resets** do not touch links (D3, §G2).
- **A non-default decoder** shows in the decoder badge, in the figure's header strip (§G2's Figure, R-523), and in
  every sidecar and export (D4), since the links travel in `SimConfig` (R-483). *Was:* "shows in the canvas badge
  (§G2's Figure, RQ-387)" (stale value, replaced by R-523).
- **No robustness button (R-517).** Comparing the view under the default links and under the active ones is the v2
  side-by-side view's **compare links** (§G11); until it is built the comparison is made by hand: Apply, look,
  Revert.
- **From the keyboard** it is reached as every window is (§G3): its rows in order, each its dropdown, its parameters and
  its reset, then the footer.

**The previews (R-480).** Each is about 160 × 110 px, drawn in the line system's style presets
(`principia_lines.md` §3), and live: it updates while a parameter is dragged, before Apply, nothing re-integrating.
- **A one-dimensional block** (α, β, the momenta): latent `z` across against the physical value up, the curve over a
  span of the visible range widened by half its width each side and never narrower than `[−4, 4]`; dashed horizontal
  lines at the codomain's bounds (±`q_max` at the active value, α's `[α_min, π/2 − α_min]`); the window's current range
  of `z` on this block, shaded; a dot at the slice centre's value; the derivative `d(value)/dz`, `exp` of the log-det,
  drawn faint under the curve and labelled "resolution", where the link spends pixels; and, off the default, the
  default's curve faint behind. The Momenta row's tabs `q₁ … q₄` choose whose range and centre are drawn.
- **The masses** (two latent dimensions onto the simplex): a small triangle, its corners labelled `m₁`, `m₂`, `m₃`
  (1-based, R-449); the image of an even grid of `z` lines, so the bunching shows where the link concentrates
  resolution; the current view's footprint in mass space, shaded; the slice centre, a dot; the equal-mass point
  marked. `stick_breaking` visibly reaches the edges and `softmax_tanh` visibly does not.
- **Exact, not sketched** (P4): every preview evaluates the generated link functions, the code the kernel runs, on the
  CPU at f64, through the engine's link evaluator (`principia_gui_state_contract.md` §1); the GUI never reimplements a
  formula.

## G8. Inspector — one IC, its trajectory, one timeline (`05_inspectors.png`)

**The IC Inspector and the trajectory viewer are ONE window (R-65).** trajectory_viewing §4's panels are hosted here and in
Explore's Trajectory panel (§G2); trajectory_viewing §4 says where each lives. The standalone IC Inspector tool is absorbed;
its HTML (`docs/gui/reference/ic_inspector.html`) is prior art.

- **On a time-axis chart** the Inspector opens on the column's IC, editable, with the state at the row's `t` read-only
  ("State at t = 7.21"); an edit that leaves the chart's line is marked `off this chart`. The hover trace's marker moves
  with the row, with no new run.
- **Pane 1, the IC:** drag bodies 1, 2, 3 (internally 0, 1, 2; R-449) and their velocity arrows, with ghost markers at the playhead. **Right-click a
  body** for its properties popover (mass, position, velocity, momentum, distances, per-body share of P / L / E — all
  editable, in sync with dragging); each body's disc radius is ∝ ∛m (R-96; `ic_inspector_scratchpad.md`).
- **Pane 2, the canonical representative:** bodies or the shape sphere (turning, with axes, or unwrapped); "ghost the gauge
  transform" shows what the gauge buttons did.
- **The initial-condition constructor's shape sphere (R-544).** Pane 2's sphere, beside the triangle and the bodies, is
  the constructor's: it shows where the IC being built sits, and it is a different thing from the shape sphere chart.
  Its point is the IC's **signed** `n̂`, and it reaches every point of both halves, with no limit and nothing blocked
  off; dragging the point sets the IC's shape to it, as the shape sphere chart places a shape (its masses and its
  momenta in the frame `ρ̃` on `+x` held; `principia_chart_reference.md` §3, the held values), so a drag across the
  equator flips the triangle's orientation in the triangle view (pane 1), which is correct. The **mirror twin** is shown,
  not enforced: a faint marker at `(θ, π − φ)`, never a snap, a limit or a shaded half, and the inspector notes it,
  "mirror twin of the system at (θ, π − φ)": the IC reflected, positions and momenta, which ends the same way (R-544).
  The bodies view may stay the canonical representative; the sphere's path is never folded.
  Applied per R-369 (PR #273, gui review 5603356729, G1, G2, G5; physics reviews 5603309678, P5, and 5603529679, P8):
  - **Which drag moves the point.** A press within 8 logical px of the point, on the 3D sphere or on the unwrap,
    drags the point; any other drag orbits the 3D view or pans the unwrap, as R-453 D7 and D8 give it.
  - **What a drag holds.** Only the shape changes: the IC keeps its own `√I`, the direction of `ρ`, its CoM position
    and CoM velocity, and its Jacobi momenta in the frame `ρ̃` on `+x`. So pane 1's triangle changes shape, and flips
    when the point crosses the equator, but does not jump in size or turn; the gauge buttons' Scale, Rotate and Boost
    survive a drag.
  - **The twin** is `Π·x`, positions and momenta reflected, `L_z` opposite, its shape at `(θ, π − φ)`. When the held
    momenta have a `y`-component, dragging the point onto the marker reaches a different system, not the twin, and the
    readout does not call it the twin.
  - **A binary-collision landmark** on the equator is reachable like every other point. The constructor sets the IC
    through the chart's decode, never through the lookup, with no NaN anywhere. At an exact `n̂ = (−1, 0, 0)` the
    decode emits `ρ̃ = 0`, `r₀ = r₁` exactly, so the descriptor stores `V₀` and `E₀` as `−∞`, as computed
    (`principia_dd_decoder.md` §3.6, R-436). A drag does not reach that `n̂` exactly: the unwrap's `(π, π/2)` decodes
    to `‖ρ̃‖ ≈ 6.8e−17`, and a 3D pick gives a generic `n̂`, so at a dragged landmark `V₀` and `E₀` are `−∞` where
    the emitted `r₀ = r₁` and finite otherwise. No snap is added (physics review 5603638748 of PR #273, P10, its
    option (ii), applied per R-369). The readout draws a non-finite `V₀` or `E₀` as R-436 and R-467 draw a non-finite
    value. Either way the run ends `collision` at `t = 0`, its bodies within `r_coll`, the one valid `t = 0` terminal
    (R-60; `principia_integrator_contract.md` Part 5). The
    constructor never looks that IC up; a lookup of it elsewhere reads `lookup_clamped` (R-13;
    `principia_inverse_encode_contract.md` Part 6, step 2).
  - **The frame at `ρ̃ = 0`** (a definition, R-72, applied per R-369; physics review 5603529679 of PR #273, P8). There
    the direction of `ρ` is undefined, so the constructor keeps the frame angle, the direction of `ρ`, from the IC's
    last point with `ρ̃ ≠ 0` and holds the Jacobi momenta in that frame; a drag off the landmark restores `ρ` along
    it, with `√I` and the momenta continuous. An IC that has never had `ρ̃ ≠ 0` takes the decode's frame angle 0
    (R-437).
- **Pane 3:** the trajectory in real space, in the centre-of-mass frame the march runs in: the CPU-f64 march's path,
  a visualisation with no comparison claimed.
- **One timeline scrubs all three; editing the IC re-integrates the orbit.** The time is `ViewUI.inspector.t_cursor`,
  read by the three panes, the readouts and the plots; it is independent of the survey's playhead, which nothing in
  the Inspector reads or writes. A hover over pane 2's sphere jumps it to the orbit's configuration nearest the
  pointer. Integration is on the CPU in f64 (trajectory_viewing §1), and the engine is reached only two ways: a picked
  IC (an atlas pixel, a kept orbit) through `computeIC`, once when the window opens on it; an IC built or edited in
  pane 1 through its state-in sibling `computeICState` (`principia_ic_save.md` §3.4), once when the edit is over, with
  the IC as built taken to its canonical state `C(as_built)`. The Inspector holds no sound control: Listen is in the
  Trajectory panel and `Listen…` only.
- **Where its precision runs out (R-574).** On by default: four runs of the clicked trajectory's IC under its own sim
  key (f32 on the GPU, f64, and each nudged by one ulp; for an atlas pixel of the current view the f32 run is bitwise
  what coloured the pixel, and only an atlas pixel's IC is decoded), the f32 run dashed over the f64 in panes 2 and 3, a
  separation plot of their shape-sphere chords with the two marks, "faithful until" (10⁻³) and "parted at" (0.1), shown
  and editable, the fates side by side, and **the trust line** at the atlas playhead: for an IC that is an atlas pixel,
  about the atlas pixel, in REQ-GUI-370's three forms (`docs/design/principia_honesty_precision.md` §3.3; the human's
  "the atlas shows t = 30; this point's f32 run parted at t = 18" is the human's illustration, not a form; gui review
  G9 of PR #283). Nothing in the atlas changes with it. An atlas pixel of the current view, or a kept orbit kept from
  an atlas pixel of a live view while its view is unchanged (the view source `Live`, the same sim key and chart view,
  `z₀`, basis and zoom level, bitwise), gets the three forms; while the view source is `Result` no pixel is an atlas
  pixel (gui review 5627389542, R1), and an orbit kept in a result view stays non-atlas even after *Explore from here*
  (gui review 5627439632, R2). Any other IC (edited in pane 1, built in Create & locate, a kept orbit after its view
  has moved or once a result is opened, or a pixel clicked in a result view, run under the result's own `SimConfig`)
  runs f32 from the IC rounded to f32, and its line takes REQ-GUI-370's three "Not an atlas pixel:" forms, with no
  atlas claim (`principia_honesty_precision.md` §3.4; G7, physics review 5627216712 F5, gui review 5627280803 N1, N4;
  applied per R-369). The "estimate from FTLE" and the self-check take `λ` from the `ftle` the IC's own f32 one-pixel
  dispatch writes, bitwise the atlas pixel's nominal copy's for an atlas pixel; with the FTLE tier off, `ftle_valid`
  false or a valid `ftle` ≤ 0 the line shows neither, only the measured marks (physics review 5627518149, F7; physics
  review 5627584997, F9, F10; applied per R-369). *Was:* "the trust line about
  the atlas pixel at the atlas playhead, e.g. "the atlas shows t = 30; this point's f32 run parted at t = 18"
  (`docs/design/principia_honesty_precision.md` §3). Nothing in the atlas changes with it." and the bullet's opening
  "On by default: four runs of the IC (f32 on the GPU as the atlas ran it, f64, and each nudged by one ulp),".
- **Make a result…** (R-572) opens the Result window prefilled from the view the Inspector was opened over (§G5 §
  "Result…"; gui review G5 of PR #283, applied per R-369).
- **Reset, Randomise, Burrau-ish, Rotate 15°, Scale × 1.25, Boost →** demonstrate the gauge quotient: the canonical pane
  doesn't move.
- **Readouts:** latent `z`, `α, β`, masses (each body's mass beside its number, e.g. "body 1 (m = 5/12)"),
  `E · L_z`, outcome, F₂ word, round-trip error, gauge error; plots of energy error `|ΔE/E|` and the pair separations
  against the one time. On an `(L_z, E)` chart with softening on, the softened energy is shown beside the Newtonian
  energy the axis reads. The readout shows the two side ratios, `r₂₃/r₁₃ · r₂₃/r₁₂`, the equilateral preset's own coordinates. The frames:
  - `z`, `α, β`, the masses, `E`, `L_z` and everything else of the class are read off the canonical state `C(x)`
    (translate, boost, rotate `ρ̃` onto `+x`, scale to `I = 1`), so none of them moves under the four gauge buttons;
  - the round-trip error is the IC encoded to `z`, decoded and carried back through the gauge it was taken out of,
    its largest body offset over the IC's size; the gauge error is the largest phase-space distance
    (`principia_inverse_encode_contract.md` Part 4's norm) between `C(h·x)` and `C(x)` over the four handles `h`, each
    applied once to the IC as built (translate by its size, boost by its speed unit, rotate 1 rad, scale × 2);
  - the outcome, the energy error and the separations are the march's, in its centre-of-mass frame at `I = 1`.
- **At the cursor:** the scalars of the march read at `t_cursor`: the time of its state there, `t_end_step` (the
  macro steps the march took), its state (`running` before its end, its terminal state after), the escaper, `d_min`
  and its pair, the closest approach so far, and the drifts `|ΔE/E|` and `|ΔL_z|` there.
- **Measurements:** two groups. *Class, canonical frame*: the separations, the distances from the centre of mass, the
  triangle's angles, `(α, β)`, `|pᵢ|`, the Jacobi momenta, `E`, `L_z` and `I`, all read off `C(x)`. *Gauge, as built*:
  the size `R = √I`, the raw built `P`, the removed `v_COM` and the conditioning number `κ_C`, read off the IC as built,
  so each moves with its own button. `κ_C` is defined in `ic_inspector_scratchpad.md`
  § Degeneracy routing; past its flag the value carries `⚠ ρ → 0` or `⚠ R → 0`.
- **Tabs: Inspect** and **Create & locate**: build an IC, see where it lands in `z` and its distance from the slice, then
  **lock the view on it**, **centre a slice through it**, **mark it in the figure**, or **keep it**.
- **Copy, save, open, mark and export (R-586, R-587; `principia_ic_save.md`).** Ctrl+C copies the IC's record
  (`principia.ic/1`), *Copy as text* a 1-based table, and Ctrl+V pastes one, except while a text field is being typed
  in (§G3); **File › Save IC…** writes
  `<label>.principia-ic.json` and **File › Open IC…** (or a drop) opens one in Create & locate, in its as-built frame,
  recovered, physics only (naming the link) or corrupt, the stored `z` against the recomputed shown as a residual. A
  reopened IC sits in the hemisphere it was built in, its twin opposite, and is integrated there, `C(as_built)` with
  the mirror step not taken, never as its twin (R-589). **Mark** is the durable act: a marked IC is a
  `Trace` in `Lines`, travelling with the view, as a kept orbit's `Trace` does while the kept-orbit tabs do not (R-553,
  R-590); **Mark all kept** promotes the kept list, each `Kept(id)` trace becoming a `Marked(id)` one, so no IC is drawn
  twice (`principia_ic_save.md` §3.5; applied per R-369, gui review 5638421533 of PR #287, G9); each is one `SetField` on
  `RenderField::Lines` and one undo entry (R-69). **Export trajectory…** writes
  `<label>.traj.csv`, one row per step as taken, its body columns labelled 1-based (`body1_x` …).

**"Held at floor" (R-709).** If TASK-M2-52 confirms that a held energy's warp coordinate reaches `t < 0` on a tilted
Burrau chart in warped mode (`principia_chart_reference.md` §4.5), the Inspector labels a clamped pixel "held at floor".
It is a real system, opened and read like any other; the label says only that its tilted held value was clamped.

## G9. Import picture · saved views · record a sweep (`09_importrecord.png`)

- **Import picture:** drop a Principia PNG (or File › Import picture…). It reads the pxpack, shows what's stored (chart,
  centre, zoom, tilt, stain, time, when it was made) and **what differs from now**, and offers **restore this view**, **only
  its stain**, or **open side by side**.
  What it reports (R-483, R-484): beside §9's record outcomes (`principia_dd_image_embedding.md` §9), "state present,
  cannot recreate", naming the link the build lacks or the decoder that changed; "state present, links unrecorded",
  with **Recreate with this build's default links**, the view then badged "links assumed"; and, recovered, which tiers
  the image held, for example "custom shader source not embedded (it was in the original), rendering with the built-in
  fallback". Restoring is the identity on `SimConfig` and `RenderState` for every tier recovered (R-484, RT1).
  A GIF, MP4 or WebM recording is read from the record its container carries (R-584). A picture the view refers to that
  neither the store nor the PNG's `prPc` chunk holds is listed as missing, and the view draws "Picture missing" in its
  header strip, never a substitute (R-585; `principia_uploaded_picture.md` §3.5). A frozen colour window reads "frozen
  at export" in its node's inspector and on the Legend's key for it, and **Re-measure** clears it, one undo entry
  (R-581). An image exported "As seen with <mode>" carries the badge "As seen with <mode>" in the preview's header
  strip, and the report names it; restoring the view leaves the colour-vision simulation as the user has it (R-582;
  `principia_export_details.md` §3.2). *Was:* "A frozen colour window reads "frozen at export" on its node, and
  **Re-measure** clears it, one undo entry (R-581)."
- **Saved views:** pxpack snapshots, each with a thumbnail and "go"; "Save this view". A saved view reopens under the
  tilt map it was saved with, one saved before R-474 under Lean each axis (R-474). A saved view is a whole view; a
  saved chart (§G2's Save view as chart, R-475) is a chart in the picker.
- **Record a time sweep:** a time range, a frame count, the quality each frame is refined to, a size at the view's aspect,
  GIF / PNG frames / MP4 (MP4 through a system `ffmpeg` when present; in the browser, PNG frames zipped, GIF via a wasm
  encoder, MP4/WebM through WebCodecs where supported — export_animation Part 4, R-131), overlays on or off, and the colour window, one exclusive choice of three (applied per R-369, gui review 5638421533 of PR #287, G8): frozen when Record is pressed, by default, or **per frame**, labelled
  "re-ranges every frame: frames not comparable" (R-581; `principia_export_details.md` §3.1), or, opt-in, from a
  **pre-pass**, a quick low-resolution pass over every frame whose windows' union is frozen (R-581, fix round 3 of PR #287, code review 5638122561, C1).
  *Was:* ""re-ranges every frame: frames not comparable" (R-581; `principia_export_details.md` §3.1)." The recording carries its
  record once per file in the format's own metadata, always: a GIF's comment and application extension, an MP4's
  comment, a WebM's tag; PNG frames keep the low-bit pxpack in every frame; and its settings file is written beside
  every recording, `<name>.principia-sweep.json` (R-584; `principia_video_carrier.md`). *Was:* "overlays on or off,
  pxpack in every frame." **Recording integrates each frame to its own `t`**, so
  it's exact, unlike scrubbing. That is the export contract's blocking mode (export_animation Part 4: a hard barrier per
  captured frame).

## G9a. Sequence · Spotlights (no artboard; R-576 to R-578)

### Sequence — keyframed view animations (R-576, R-577)

On a time-axis chart the Playhead lane is dimmed with "time-axis chart: time is the vertical axis" beside it, and a
keyframe's playhead policy is disabled; its stored value is kept. A time axis morphs to an IC-only chart and back as any
two views do.

The screen that makes a keyframe spec (`principia_export_animation_contract.md` Part 3); the design is
`docs/design/principia_sequence.md`.
- **Where:** Windows › Sequence…; docked along the bottom of Explore, below the bottom row (Compass, Time, Legend) and
  above the footer, its top edge a splitter (R-462), its height remembered with the layout; the console docks over it
  as over the bottom row (R-463). × closes it. Its sections, in §G3's order: the header bar (Add keyframe, Play
  preview, Proof strip, Export…, Open…, Save…, ×; while a proof strip runs, Proof strip becomes Cancel in the same
  place, its progress "proof 3 / 5" beside it), the timeline, the inspector. In its scope **K** adds a keyframe and
  **Delete** removes the selected one; the Figure's K stays the lock (§G4). Esc from its top level returns the focus to
  the Figure, the window staying open. It is a window, not a big scope, so §G3's Tab order is unchanged; Windows ›
  Sequence… on an open Sequence gives it the focus on its header bar, the keyboard's way back (fix round 1 of PR #286,
  gui review 5631060675, F3; applied per R-369).
- **Keyframes:** Add keyframe captures the whole `SimConfig` and `RenderState` at the timeline cursor. A keyframe shows
  its values, **Go to** (one undoable entry), **Update** from the view, a drag in time (clamped between its neighbours)
  and its playhead policy (hold, advance with wall time, set to a value). Add keyframe at a frame a keyframe already
  holds is refused with the reason in the header bar; a drag stops one frame short of a neighbour's frame; advance's
  rate starts at the Transport's speed and is editable; an fps that merges two keyframes is refused inline in the
  planner, naming both. **In a result view** (`principia_results.md` §3.4) Go to, Add keyframe, Update and Play preview are disabled, each with the reason "result view — switch to Live" shown in the Sequence beside it, never over the figure (§G1); the
  way back is the existing view-source request, never an implicit switch, and opening a result ends a preview first
  (fix round 9 of PR #286, gui review 5631987230, G1, G2; applied per R-369).
- **The timeline:** wall time across, keyframes as diamonds; read-only lanes Navigate, Plane, Chart, Links, Playhead,
  Stain, Print, Lines and Run light where a field in the lane differs between a segment's two keyframes; segments
  coloured by class (a), (b) or (c) with their frame counts; a chart or link-id change shows a cut mark unless it
  morphs, a morph segment showing instead a band across the Chart lane labelled with its path's name (R-850, R-949;
  `principia_sequence.md` §3.3). *Was (15 Nov 2026, TASK-M2-60):* "a chart or link-id change shows a cut mark."
- **A segment:** its easing, set per segment (R-576); at a chart change, a changed link id included (R-949), a morph
  with its path's name, `retime` and `align`, a cut, or a dissolve with its length, a new such segment a morph on
  every pair of ends (R-850, R-1028; *was:* "where the ends allow (R-850; RQ-830)") and a saved one reopening as saved (export contract Part 3; *was (15 Nov 2026,
  TASK-M2-60):* "cut or dissolve, with its length, at a chart change"); at a
  link-parameter change a choice, interpolate (export only; the default, shown with R-520's words "link parameters
  interpolated: every frame a different decoder") or cut (R-623, closing RQ-560; *was:* "R-520's rule, shown (…;
  whether a cut is offered there is RQ-560)"); REQ-TOOL-075's fixed rules shown, not offered.
- **Play preview** runs the sequence in the live frame loop, link parameters and dissolves as cuts (R-520 F3) and a
  morph segment as the live blend, never a cut (R-850; *15 Nov 2026, TASK-M2-60*), under
  the banner "Preview: not converged; cuts where the export interpolates". It is a transient view the engine plays from
  a preview request carrying the spec: no `SetField` is sent, nothing enters the history, and when it stops or ends
  the view is the user's view from before it, bitwise; a user edit that enters the history, or an undo or redo, while
  it plays stops it first and applies to the user's view, the hover not stopping it; Esc in the Sequence stops it and
  does nothing else. While it plays the header strip shows a badge **preview** and no decoder badge, the Legend only
  "Preview: the legend returns when it stops", `t` reads "—" and no hover is sent (fix round 2 of PR #286, gui review 5631227164, G1, G2, G4; applied per
  R-369). *Was:* "its frames entering no undo (R-101)." (fix round 1 of PR #286, gui review 5631060675, F2;
  applied per R-369).
  **Proof strip:** one small frame per keyframe and per segment midpoint through the blocking exporter at the lowest
  tier, as a lower-priority, cancellable background job with progress; the frame's size is REQ-GUI-388's calibration.
  While it runs the button reads Cancel in place, "proof 3 / 5" beside it; Cancel keeps the finished frames and leaves
  the rest as empty slots; the job renders the spec it started from, and an edit marks the strip stale (fix round 15 of PR #286, gui review 5634549430, G1).
  While a preview runs the user's baseline cover stays pinned, so returning is never blank (fix round 12 of PR #286, perf review 5632950982, P3, P6).
- **Export…** opens the planner first (one row per segment: class, frames, integration cost, flags (a morph's "a morph:
  every frame a different decoder" with its path's name, R-850; *15 Nov 2026, TASK-M2-60*), estimated time, the
  estimate the cost over the device throughput model of `principia_quality_device_note.md` §2, per trajectory-step
  (the model over `2(E_probe + 1)`), the export's samples × `2(E_export + 1)` × steps, derated by the solve's thermal
  headroom, one value with its provenance key, shown once under the rows as "measured on <adapter name> · probe v<version>" (`principia_sequence.md` §3.7; fix round 13 of PR #286, perf review 5634346116; fix round 15 of PR #286, gui review 5634549430, G3), or "no measurement on this machine yet", never a number; *was:* "the estimate a range from this
  machine's measured throughput"; fix round 12 of PR #286, perf review 5632950982, P1, P2),
  then the export's parameters (size, fps, quality tier, format, Plain or styled, R-489); Start runs it in the
  background with progress, ETA, the last frame's thumbnail and Cancel. The `.principia-seq.json` is written beside
  every export.
- **Open… / Save…** a `.principia-seq.json`, the spec in its canonical serialisation (R-309) with the build hash, the
  schema version and the link entry hashes (R-521); opening is the identity (R-484). Every edit to the sequence is a typed
  `SetField` in the contract's one history, the sequences being shared state (R-622, closing RQ-559; *was:* "Whether an
  edit to the sequence is undoable, and in which history, is RQ-559's; nothing is applied meanwhile.").

### Spotlights — the reel, natively (R-578)

The reel's machinery, natively, with a rough presentation; its polished presentation is v2 web's (R-571). The design
is `docs/design/principia_spotlight_reel.md`.
- **Where:** Windows › Spotlights…, a window under §G5's rules (R-461): the reel's segments in order, each with its
  provenance (chart, horizon, integrator, build, date); **Play reel**, **Stop**, **Open the sequence** (into Sequence).
  With no reel in the build: "No reel in this build", Play reel disabled. Its sections, in §G3's order: the header bar
  (Play reel, Stop, Open the sequence, ×) and the segment list, where Enter starts interaction and ↑ ↓, Home and End
  select a segment, the first segment selected when the window opens with a reel and none with no reel, Play reel and
  Open the sequence then disabled (fix round 5 of PR #286, gui review 5631560484, K1; applied per R-369); the order is
  the same in every state, no reel, the film playing or not, Stop staying in it,
  disabled when nothing plays (a film pending its first frame counts as playing, below). × closes it; closed while the film plays, it stops the film first, as Stop does. Esc
  from its top level returns the focus to the top bar's Windows menu, the window staying open, and Windows ›
  Spotlights… on an open Spotlights gives it the focus on Stop while the film plays, on its header bar otherwise, the
  keyboard's way back (fix round 4 of PR #286, gui review 5631472413, J1, J2; applied per R-369;
  `principia_spotlight_reel.md` §3.4).
- **Playing:** the film plays in the Explore canvas, the live view paused and hidden beneath, nothing computed; the
  header strip shows the badge **preview** and the segment's provenance (R-523), never over the plot, and no decoder
  badge. Play reel leaves the focus on Stop in the Spotlights window, and Esc from the window's top level returns it to
  the top bar's Windows menu, Spotlights staying open (fix round 4, J1), so Stop, the window and the top bar stay reachable by §G3's keys (*was:* "Play reel gives
  the focus to the Figure scope."; fix round 3 of PR #286, gui review 5631344897, H1; applied per R-369). While it plays the hover is held off (no `Hover` sent), the
  Legend shows only "Film: the legend returns when live", `t` reads "—", and the top bar's undo and redo do nothing.
  Stop leaves the view as it was. *Was:* "and undo and redo are disabled." (fix round 2 of PR #286, gui review 5631227164, G3).
  In a result view Play reel is disabled with the reason "result view — switch to Live", and opening a result while
  the film plays stops it first, as Stop does, so no takeover happens there (fix round 9 of PR #286, gui review
  5631987230, G1; applied per R-369).
  When the decode ring runs dry the displayed frame is held and every film frame is shown in order, never skipped and
  never blank (fix round 15 of PR #286, gui review 5634549430, G4). **Before the first frame:** from Play reel the film
  counts as playing, Stop enabled with the focus on it; until the selected segment's first frame is shown the canvas
  is the live view under its normal rules, no badge and none of the holds above, and any interaction that would take
  over, or an undo or redo, cancels the pending film as Stop does and then acts on the live view as usual, with no
  takeover (fix round 16 of PR #286, gui review 5634604753, G6; applied per R-369; `principia_spotlight_reel.md`
  §3.2).
- **The takeover:** a press, drag or scroll on the figure, any key in the Figure scope (Tab, Esc and Ctrl+Z included; a
  modifier alone excepted), or a
  touch on any control that would send a `SetField` takes over at the displayed frame, consumed: its spec's state
  loaded live, bitwise the exporter's, and it keeps playing, live, the player's frames coalesced into the takeover's one
  undoable entry until the spec ends, or a user edit that enters the history, an undo or a redo stops it (the hover
  does not). (*Was:* "The keyboard's way out of the film is a key, then one Ctrl+Z, which returns to the view before the reel.";
  fix round 3 of PR #286, gui review 5631344897, H1: the keyboard's Stop is Enter on Stop.) The film frame stays as the backdrop until the live
  baseline cover is complete; then the badge goes. (Fix round 1 of PR #286, gui review 5631060675, F2 and F4; applied
  per R-369.)

## G10. Measure — a tool on the figure (`10_measure.png`)

Drag a square region on the plot itself; the sampled pairs show on it, with the pairs that disagree marked. Esc leaves the
tool. The side panel shows:
- the method: **uncertainty exponent** or **box count**; samples (pairs per ε), the ε range, and what classifies a pair
  (e.g. outcome class);
- the log-log fit, `α ± error`, and `D = 2 − α` for this slice;
- **the resolution hazard as two buttons:** a threshold sweep, and a matched **N / 2N** pair;
- Export CSV, Keep region, and **Make a result…** of the kept region (R-572; gui review 5627122883 of PR #283, G5,
  applied per R-369). *Was:* "Export CSV, Keep region."

**What is built: the box count.** The square is limited to the quad the figure draws. Level 0 is a `32 × 32` grid of
the region, each cell one simulation at its centre; each finer level halves the cells and is sampled only in the
children of the boundary cells above it and of their 8 neighbours (`engine::measure`). A cell is a boundary cell where
its outcome class differs from a neighbour's. `D` is the slope of `ln N` on `ln (1/ε)` over the levels, with the fit's
uncertainty, the larger of the points' scatter about the line (with Student's `t`) and the slope's movement when the
coarsest or the finest point is dropped, shown as `—` below five points: measured, a three-point fit of a real region
read 1.673 ± 0.010 and its five-point fit 1.735. Four levels below level 0 (five points) is the default. The default
classifier is the outcome class. The validation fixture is the edges of the holes of the Sierpiński carpet, whose
dimension is `ln 8 / ln 3 ≈ 1.8928`, and a straight boundary, whose dimension is 1. The count runs a share of each
frame, the same stepped count in the native and the browser build.

**And the outcome shares.** The same square on a uniform grid of `256 × 256` samples, marched to the horizon by the
figure's own backend (`engine::dispatch::measure`): the window shows the grid, whether the CPU or the GPU computed it,
how many of the samples are systems, and the share of those each outcome takes, by the legend's rule (§G6): a sample
that is not a system leaves every share and the total, and a region with no system reads "—". The shares are `per pixel
of this chart`, not of a measure on the initial conditions.

## G11. Research — first pass (v2) (`11_research.png`)

- **Periodic-orbit seeding** from spiral cores, where the winding number diverges; Newton-refine from each; residual and
  period per seed; compared with the Šuvakov–Dmitrašinović catalogue (`principia_dd_validation_orbits.md` §1.4).
- **Continuation** along a parameter (e.g. a mass ratio), with a step, marking folds where stability changes. Stability
  is read from the monodromy matrix's **Floquet multipliers**: a **fold** is where a multiplier crosses +1;
  **period-doubling**, where one crosses −1 (R-127).
- **Poincaré return map** on a chosen section, for a kept orbit. The sections offered: **syzygy crossings** (w = 0), a
  chosen **shape-sphere great circle**, and a **Jacobi-coordinate hyperplane** (R-127). Transcribed with citations,
  physics-reviewed, confirmed at the gate.
- **Side by side** with a linked cursor and navigation, and a difference view. The linked views are a separate
  `ViewUI` item, specified with these v2 research tools (R-106) — not the chart's link ids in `SimConfig`.
- **Compare links (R-517).** The side-by-side view offers, in one click, the current view under the default links
  (left) and under the active links (right), both integrated, linked as any two sides are, the estimate shown before it
  runs; the robustness test of chart_decoder_contract Part 2.5, "same chart, different link". Each side's header strip
  names its links (§G1's badges); the difference view reads the two.

## G12. Console (`12_console.png`)

The footer, opened: severity, time, source, message; filters (all, warnings, errors, info, text); copy and clear. It is the
same stream as the profiler's telemetry. Errors open it automatically. Sources include the stain, the integrator, the
quadtree, the contract (each `SetField` is logged) and the app.

The keyboard reaches it through the footer, big scope 8 (§G3, R-405). Its entry list scrolls with ↑ ↓ only after
Enter on it, in interaction mode, and Esc returns to navigation mode on the list (§G3, R-409).
It is reached from Windows › Console too, and Esc returns the focus to whichever opened it.

**Its keyboard model is two scopes (R-450):** the header bar (All, Warnings, Errors, Info, the search field, Copy,
Clear and ×) and the log. It opens on the header bar scope, in navigation mode; ↑ ↓ and Tab move between the two;
Enter on the header bar goes in and ← → cross every header control, × included, Enter on × closing the console; Enter
on the log scrolls it by entry (↑ ↓), page (Page Up, Page Down) and to its ends (Home, End), Shift ×10, over the whole
filtered log. Every visible control is reachable, whatever the console's state (§G3). A click on the search field
starts typing, in interaction mode; a click on any other console control lands in navigation mode on it (R-456).

**Its height and a maximise toggle (R-463).** The console is docked along the bottom of the GUI, over the bottom row.
Its height is dragged from its top edge, between a minimum of its header bar and three log rows and the height below
the top bar, and is remembered with the layout (R-462). A **maximise** button in the header bar, between Clear and ×,
and the console's shortcut **M** (§G3's scope shortcuts, not while the search field is being typed in) toggle it
between its height and the full height below the top bar, covering the panels and the figure until toggled back; the
user chose it, so it is no notification over the figure (§G1). Opening and closing it each complete within one frame
at 60 fps, measured on the human's Mac before and after the fix, with where the time went: the CPU part of each frame,
the frame less its wait on the device, is under 16.7 ms in the slowest frame at every log size; the wait is reported,
and so is a comparison with the same frames with no console action, which is not a gate (R-667). *Was:* "Opening and
closing it each complete within one frame at 60 fps (16.7 ms), measured on the human's Mac before and after the fix,
with where the time went."

**A decoder bug inside `[0,1]²` is warned here (R-467, clause 4).** Inside the square every gallery chart is valid by
construction, so a pixel the chart classifies as not a system there (a validity failure, or a `Chart::map` that fails)
is a decoder bug: it draws the canvas background in a presentation view and the hatch in the debug view, and the
console logs one warning per chart and view, severity warn, source `app`, "decoder bug: chart <name> fails validity
inside [0,1]² at pixel (<x>, <y>), (s, t) = (<s>, <t>); <n> pixels in this view", the first such pixel in row order
from the bottom-left, logged again only when the view or the chart changes (applied per R-369). The real engine should
log none (REQ-CHART-058's sweep). A Chart-builder chart's in-square failure warns when its physical-quantity
axes are all warped, valid by construction there, and not when any is linear (R-506, ruling RQ-372). *Was:* "Whether
a Chart-builder chart's in-square failure warns is RQ-372." An energy-type
axis under its linear option (R-471, E2) has infeasible pixels inside the square by design: they draw blank and warn
nothing. So do the shape sphere's exponential-map pixels with `r > π` inside the square, and those exactly on `r = π`
if REQ-CHART-078 makes them the domain's end: R-503's domain's end by design, blank, logging no warning, the same
exception R-506 W1 makes for the energy axes' linear option (R-554, ruling RQ-470).

## G13. Where the artboards are overridden

The pictures are layouts, and **their values are illustrative: corpus values win, and the Run window exposes the parameters
the contracts define, under their contract names (R-68).** Where a detail in one differs from a ruling, the notes or the
corpus, the spec follows the authority:
- **Body and pair labels** are 1-based, as the artboards show them ("body 1 escapes", "collision 1–2", "body 3
  crosses"): R-449 supersedes R-22's 0-based display labels, which overrode the artboards here. A pair is named by its
  two bodies, smaller first, never by its pair id; storage, computation and machine-readable exports stay 0-based
  (payload §2, "What a person reads").
- **Escape has no persistence count** (R-29, change 11). The Run artboard shows "persistence 8".
- **The profiler's top level is telemetry §2's five stages** (R-56). The donut shows other categories.
- **The compass references** (R-451, R-452): `docs/gui/reference/principia_nav_cube.html`,
  `principia_plucker_compass.html` and `principia_compass_charts.html` are references for look and behaviour,
  transcribed through §G2's compass subsection. Where they differ, the spec follows the rulings: their light cream
  palette is not copied (the dark theme, §G1); the cube opens in Tilt, not Slice (R-409); their own controls (axis
  selectors, sliders, Animate) are not on the compass; the cube's tilt follows the decoder's mapping, not the
  reference's axis-angle map (RQ-340); the cube's slice drag follows the pointer along the drawn normal's screen
  direction, not the reference's horizontal `dx` along its z axis (R-465); the grids draw no in-cell numbers; the
  physical compass's Jacobian and its body position labels are a synthetic placeholder, replaced by the decoder's
  Jacobian over R-452's coordinates.
- **The console's header** (R-450). The console artboard's row is "copy · clear · console ▾"; the header bar adds a
  focusable × after Clear, which closes the console, and the console is two scopes, the header bar and the log (§G12).
  R-463 adds the maximise button between Clear and ×.
- **The Navigate section and the slice controls** (R-457). Where `01_main.png` shows the eight `z₀` values under
  Navigate and a step under the slice and tilt, the GUI has neither: the `z₀` values are the Slice centre sliders,
  and the sections are named Slice centre and Tilt, each tilt angle with its target dropdown.
- **The resets and Home** (R-466). `01_main.png` shows no reset beside the Manifold view's headings, no Home button
  on the figure and no View › Home; the GUI has all three. The Home button is the one control drawn over the figure,
  in its top-right corner, by the human's words; nothing else covers it (GUI_DESIGN_NOTES, "The figure is never
  covered").
- **The View menu's fill modes and the debug view** (R-467, R-468). No artboard shows View › "F3 fills by: Extend /
  Fit" or View › Debug view; the GUI has both. `06_legend.png` shows no forbidden-region key, and the presentation
  legends have none (R-467); the debug view's "Debug" key is not drawn there.
- **The Decoder window and the decoder badge** (R-478 to R-480). No artboard shows the Decoder window, the Chart
  section's links row or the decoder badge; the GUI has all three (§G7a, §G2; the badge in the figure's header strip,
  R-523). *Was:* "or the canvas's decoder badge; the GUI has all three (§G7a, §G2; the badge's place is RQ-387)"
  (stale value, replaced by R-523).
- **The layout and the windows' places** (R-461, R-462). The artboards' panel sizes and window positions are the
  defaults; splitters and the windows' title bars and edges change them, and View › reset layout returns the panels to
  the artboards'. One departure from `01_main`: the figure region's top line is the figure's header strip (R-523, §G2),
  and the shown rect is the rest of the region at its own aspect, the field at one scale across it, so the shown
  figure is one line shorter than the artboard's and shows that much less of the field at the same scale, with the
  axis labels' strips and Home hung from it (applied per R-369, gui review G3 of PR #265; accepted by R-559). *Was:* "and the plot is
  fitted below it at its aspect, so the plot's rect is that much shorter than the artboard's figure (applied per
  R-369, gui review G1 of PR #265)." (stale value, replaced by gui review G3 of PR #265, applied per R-369).
- **No camera** (notes, G1). The Research artboard shows "linked camera", and the console shows "SetField CameraZoom".
- **"Legend", never "Fate"** (notes). The Stain artboard shows "Time of fate", and the Display artboard shows "fate edges".
- **The compass and the focus ring** (R-409). The main artboard shows the compass's "slicing / tilting" labels and "drag
  the cube to orbit"; the compass has Tilt and Slice buttons and no orbit. The keyboard artboard shows one blue ring; the
  ring is orange in navigation mode and blue in interaction mode.
- **The reference HTML files' event palette** (R-444 to R-446). `principia_render_modes.html` and
  `principia_dev_gui.html` label the outcome classes "coll @ t=0" and "degenerate", and the render-mode catalogue's
  outcome row gives "t=0 orange, degenerate white"; the outcome view has neither class, and its classes and colours are
  colour_composition §1.4's.
- **The trace and Listen art boards** (R-541; `docs/gui/reference/trace/artboards/` and the two demos in
  `docs/gui/reference/trace/`). They are the layout reference for the Trajectory panel, Overlays ▾ › Trace, `Trace…`,
  `Listen…`, the bottom band and the legend's trace block, and R-540 and R-541 are the rule where they differ. Where
  they differ from other rulings, the rulings stand: the step under the slice (R-457); the compass's orbit (R-409);
  labels drawn over the figure, such as "hover · trace to the playhead…" and "#2 start · off-screen", which are GUI
  labels kept off the plot (§G1), the icons themselves being figure marks (R-539); the demos' mock menu bars with
  `Lines ▾` and `Listen ▾` (R-541 G2; R-556, RQ-448 (a)); the boards' kept #2 in `#5ab4ff`, never a trace colour (R-556,
  RQ-447 (b)); the boards' numbers (legend
  shares, readouts), illustrative (the bundle's README).
- **The state map's art boards** (R-542; `docs/gui/reference/state_map/boards/`). They are read for their new elements
  only: the Chart position node, its inspectors, ports and presets, the legend's colour block and the Problems rows; the
  shell follows `02_stain.png` and `01_main.png`, and the hover trace and its label stay as R-541 and §G2 give them
  (RQ-501 (a), R-558). Their fonts (Ubuntu, Ubuntu Mono) conform, and they badge nothing over the figure. Where they depart, the
  spec stands: board 1's top bar (a stain-name dropdown, "Compile", "Apply to view" and the Graph / Pipeline WGSL / Node
  WGSL tabs), its library groups (Sources / Colour·Base / Colour·Layers) and its Problems pane spanning the window with a
  WGSL tab; board 1's two nodes BASE and LAYERS (RQ-502 (a), R-558: one colour node, boards 1 and 4 redrawn
  to match); board 6's floating legend over the figure's edge, its
  placeholder compass, its status box beside the figure, its top-bar "Stain [Chart position]" and "Edit graph…" (RQ-500 (a), R-558: Explore's stain
  button reads "Edit stain…" when the shell builds it, the Print panel keeping "Edit graph…"; until then none is added),
  and its ring with no hover trace (RQ-501 (a), R-558); board 4's "Shape n̂ already is one — point(sphere)" and its row "Shape n̂'s
  nodes | point(sphere)" (RQ-497 (a): Shape n̂ stays `vector`), its "at: … fixed t" (struck, RQ-489 (a), R-558) and its last paragraph
  (superseded by SM11, RQ-497 (a), R-558); board 3's header promising Position ↔ Gradient and Bands ↔ Palette (RQ-497 (a): Site blend ↔ Site blend
  only). Board 1's Problems-row buttons ("Use Multiply", "Show as grey", "Use outcome colour") and board 4's "Set both to
  this chart" are not in SM15's text and are board-only, not built (applied per R-369).
- **Artboard values are illustrative; corpus values win (R-68):** the outcome palette's hex values, the substep cap
  (`N_max`, default 64), and the sound mapping (R-540's signal, `principia_listen.md` §1; *was (before R-540):*
  "`θ(t), φ(t)` → spectrum"). The Run window exposes the parameters the
  contracts define, under their contract names — so the artboard's integrator "tolerance" field has no counterpart.
- **The Print graph and benchmark boards** (R-485, R-496; `docs/gui/reference/print_graph/boards/`). `panel.png`'s
  footer, "Canvas corner badge while active", is overridden by R-523: the print badge sits in the figure's header strip,
  never over the figure; its gallery header, "103 in 11 families", is 111 in 12 by R-532 (R-130's eight in a family of
  their own, "Poster"). `panel.png` and `bench.png` are drawn in IBM Plex (`boards/source/boards.html`); their fonts
  are not copied, the dev GUI's being Ubuntu and Ubuntu Mono (§G1). (gui review 5596618095 of PR #268, G4, applied per
  R-369.) `panel.png` draws six slots, Palette, Medium, Ground, Unfinished, Age and Viewing; the panel has seven, "On the
  ground" between Ground and Unfinished, as § "Display — the last stages" and `principia_print_graph.md` §5 and §7.1
  require (gui review 5608411706 of PR #281, F3, applied per R-369).

## G14. Settled by the notes (record)

1. The dev GUI is a debug layer (F3), and the native app's and v1 web's UI, with every feature; a separate final UI, if there ever is one, is v2 web's (R-571; *was:* "with the final UI's structure and every feature").
2. Explore and Stain are the two modes; everything else is a window or a tool.
3. "Manifold view" is one group: chart, navigation, centre, slice and tilt, rotation.
4. Run settings live in a window, not on the page.
5. The figure is never covered by panels or chrome; warnings go to the footer console. Figure marks (the trace and its
   icons, contour lines, icons for points of interest) may cover it (R-539). *Was:* "5. The figure is never covered;
   warnings go to the footer console."
6. Every slice preview keeps the viewport's aspect.
7. The compass switches mode by itself, and by its Tilt and Slice buttons, with no orbit (R-409); lock re-bases the
   sliders and pins the compass.
8. The legend is generated by evaluating the stain, with one key per dimension.
9. Keyboard: a tree of scopes, a focus ring and a breadcrumb, nothing else on screen; the ring is orange in navigation
   mode and blue in interaction mode (R-409).
10. The measurement path is a uniform grid with every sample kept (§G10).
11. Users keep their own stains in the library (New, Rename, Import, Export).

---

# Part II — The stain editor

*The Stain mode: `docs/gui/design/stain_editor.md` is the requirements, `docs/gui/design/stain_editor_prototype.html` the prototype and
`docs/gui/design/stain_editor.png` its screenshot. Where the requirements and the prototype disagree the requirements
win; where the requirements are silent the prototype is the answer. This Part states what the editor is and how it meets
the rest of the app; the requirements hold the gestures, menus and keys in full, and are not repeated here.
`principia_gui_state_contract.md` §5 describes the same object as state.*

---

## 0. The core claim

**There is one object, a typed graph, and every layer of the editor is a view onto it.** The library picks a whole
graph, the canvas wires it, the inline editors and the inspector set one node's controls, and the WGSL views show the
code the graph generates. A user can stay at "pick a stain" or descend to hand-written WGSL for one node; it is one path,
not four tools.

There is no separate render-mode GUI, colour-map GUI or debug GUI: they are one editor over one piece of state, differing
only in whether the stain is editable or a locked preset.

---

## 1. Layout

```
┌──────────────── the app's top bar (Overlays ▾ · Display…) ────────────────┐
├──────────┬──┬─────────────────────────────────────────┬──────────────────┤
│ Library  │T │          graph canvas                   │ Preview          │
│ filter   │o │   (Graph | Pipeline WGSL toggle,        │ Legend           │
│ groups   │o │    minimap, hint strip, history         │ Parameters       │
│ Your     │l │    filmstrip on demand)                 │ Inspector for    │
│ stains   │s │                                         │ the selection    │
├──────────┴──┴─────────────────────────────────────────┴──────────────────┤
│ the app's status line and console                                         │
└────────────────────────────────────────────────────────────────────────────┘
```

- **Library** (left): a filter box with a count; collapsible groups; each entry shows its colour map, not a picture of the
  field (swatches for a palette, the gradient for a ramp, a hue sweep, a lightness fade where the stain darkens its colour
  by a value). The current stain's key updates as it is edited. Below: Your stains with New, Rename, Save, Import and
  Export, and Your shaders.
- **Tool strip** (beside the canvas): select, pan, cut wires, add, comment, group, tidy, frame all, wire style, snap, the
  minimap, colour checks, history, and the console at the foot.
- **Canvas** (centre): the graph, or the whole generated shader when Pipeline WGSL is on.
- **Right:** the preview, the legend built from the graph, the Parameters panel, then the inspector for the selection,
  each with a heading at heading size.
- **Bottom:** the app's one status line and console. There is no code pane under the canvas, no Node WGSL tab and no
  Problems pane: a problem is red on its node and a line in the console (§10).
- **No overlay panel.** Quad lines, boundaries, contours and pins are the app's Overlays menu's (§12.1), not the stain's.

The look is the app's: egui's stock dark theme, Ubuntu Light for text, Ubuntu Mono for numbers, readouts, code and the
status line. A node is a window-fill box with a one-point grey stroke, a three-point corner radius, a title "kind · name"
with the kind in weak text and the name in strong text, and a rule under it; a selected node has a 1.5-point outline in the
selection stroke colour. The canvas has the extreme-background fill, a dot grid and a hint strip along its foot with the
type key.

The **preview** renders the stain's result on the slice, in the current view's aspect. "Preview this node" (the eye on a
node's title, Space over it, or Ctrl+Shift+click) shows that node's output instead (categories in the default palette,
scalars greyscale over their range, vectors as a hue sweep), says what it shows, and offers "Show result" to go back. No
node carries a thumbnail on the canvas. The preview has the app's playhead (§G2); a parameter set to follow it changes
the stain as the march plays.

---

## 2. The graph — model

- **Node** = `{ id, kind, mode, inputs, params }`, with a position, a collapsed flag and a comment or group membership that
  belong to the editor and not to the graph's meaning.
- **Port** = a typed, directional connection point.
- **Wire** = `out-port → in-port`, type-checked.
- Any number of sources; any node may feed any node whose input accepts the type; combiners and maths take any number of
  inputs; the one fixed node is `OUT`, and there is exactly one.
- The graph is acyclic. An in-port takes one wire (a new wire onto an occupied port replaces the old); an out-port fans
  out without limit.

**Types.** `field` (with the subtypes category, scalar and vector), `colour` and `value`. Ports and wires are coloured by
type: field grey, colour salmon, value cyan.

**Implicit conversion.** A value is accepted wherever a colour is, as grey. Nothing else converts: a category, scalar or
vector goes through a map first. A wire the type does not accept is drawn, and the node says so as a problem (§10); the
add menu is what filters by type, at drop time. A quick fix offers the obvious map (§9).

## 3. Node kinds

| kind | inputs → output | modes |
|---|---|---|
| `source` | none → field | one per field the payload has; the port's subtype follows the field |
| `map` | one input → colour or value | palette, class as value, colour ramp, curve, bands, hue wheel, site blend, channels, angle as value, length as value, lightness of, lightness range |
| `combiner` | n colours or values → colour | multiply, Replace-L, Modulate-L, colour × lightness, mix, add, screen, lighten, mask, pass-through |
| `constant` | none → value or colour | number, colour |
| `math` | values → value | one minus, clamp, remap, power, step, add, multiply, minimum, maximum, mix; and compose colour (three values → colour, in OKLCh or RGB) |
| `reroute` | any → the same | a bend point |
| `OUT` | colour or value | none |

`stain_editor.md` §4 lists each mode's input and output types. A map's mode is chosen on the node; it is not a different
node per mode. The editor a map shows follows the type wired into it, never a toggle: wiring a field whose type the mode
does not accept switches to the mode last used for that type (or the first that accepts it), and every mode's settings stay
on the node, so wiring back restores them exactly.

Compose colour is what makes the graph general rather than colour × brightness: any three fields can drive lightness,
chroma and hue.

**Custom WGSL is an occupant of a node, not a kind.** Any node can hold its own function body (§10); it keeps the
node's signature, shows a WGSL mark in its title, and reverts to generated.

**Comments, groups, collapse and reroutes** are layout and reuse. A comment is a titled frame in the saved stain with no
meaning for the WGSL. A group is a sub-graph shown as one node; the `OUT` node stays outside; a closed group's pins are its
members' outward-facing ports plus unwired member inputs, each labelled "member · port"; the WGSL is the members' functions,
marked with a group comment. A reroute passes its type through and changes no generated code.

**Parameters.** Any slider, curve, ramp, palette or constant colour can be promoted to a named parameter. The Parameters
panel lists them with the same live controls, and that is what the main app shows for the stain without opening the graph.
A parameter set is a named snapshot of the parameter values (save, switch, update, delete); each switch is one undo step. A
numeric parameter can follow the playhead, from a value at `t = 0` to a value at `t_max` under an easing.

---

## 4. Sources

- A `source` is `{ field } → typed out-port`; picking the field sets the port's subtype. The field picker takes its groups
  from the ledger (all of its fields, in the groups of `crates/ledger/src/display/fields.rs`) and shows each field's type
  and the ctx member it reads. The quad and tile lanes are sources too. A field the payload lacks is listed as absent.
- **Fan-out is free:** one source can drive hue and lightness at once; that is a visible wire.
- A field the run lacks is a note on the source saying what the pixels show instead (§9).
- **Chart position.** The position on the quotient (state map SM15) is a source field, with its own settings
  (chart, at, when it leaves the chart, after its run ends). Its out-port is a vector field, so the maps that take a vector
  take it.

---

## 5. Wire rules

- A wire connects an out-port to an in-port of an accepted type (§2). Dropping a wire on empty canvas opens the add menu
  filtered to nodes that accept its type; the choice is placed there and wired to its first accepting port. Dragging from an
  unwired input does the reverse; dragging from a wired input detaches the wire.
- Compatible ports highlight and incompatible ones dim while a wire is dragged.
- A node's in-port of the wrong type is never silently cast: it is a problem on that node.

---

## 6. Port typing

- A field output is accepted by maps, and by nothing else; a colour output by combiners, maths that take colours (lightness
  of), maps that take a colour, and `OUT`; a value output by maths, combiners, maps that take a value, and `OUT`
  (as grey).
- Within `field`, the subtype is not a gate on the wire: it picks the map's mode (§3).
- A wire the type does not accept is a problem on the receiving node, with a quick fix where the fix is obvious (§9).

---

## 7. Canvas interactions

Pan and zoom are the app's canvas gestures: space-drag, middle-drag or the pan tool, scroll to zoom about the pointer.

`stain_editor.md` §5 and §9 give the rest: box and toggle selection, copy, paste and duplicate across stains, alt-drag
copies, snap to a 12-point grid, circuit-style wires with lanes and junction dots (or curves), Tidy, align and distribute,
reroutes, comments, collapse, groups, the knife, F to connect, the minimap, and every key.

**The add menu** is one searchable popup, from right-click on the canvas, A or the tool strip. It holds every kind and every
mode, constants, maths, reroute, comment, paste, saved groups, Your shaders and "Show A by B", grouped when the search is
empty. Every dropdown in the editor is a searchable popup of the same component, with a picture beside each label and a
one-line description; context menus are the same popup without the search box. The shipped sources, maps, combiners and
maths are one registry: the menu is drawn from it, with no per-shader entries to list by hand.

**Search** (the same everywhere a list can be typed into): every token must match the label, group, description or another
name in any order, ranked by label-word prefix, any-word prefix, substring, synonym, letters in order and typos; synonyms
cover British and American spelling and the words people use for the same thing, and live in a table beside the catalogue;
when nothing matches the editor says "no match for X · did you mean Y?" and lists Y's results.

**Suggested nodes.** Dropping a wire on empty canvas puts up to three suggested nodes at the top of the menu, from defaults
per type, then from what this person actually picks, counted per type and kept between sessions.

---

## 8. Node visuals

Each node shows its setting as an editable picture, in the manner of a shader editor, and no thumbnail of its output:
palette swatches, the gradient bar, an editable monotone cubic curve drawn over the input's distribution, a stepped bar, a
small hue wheel, drag values. Typed ports sit left (in) and right (out). A node's problems show in red; a colour-check note
is a ◇; a promoted control is marked; a node with its own WGSL shows the mark.

---

## 9. Inspector and help

The inspector shows the selected node's controls, larger, bound to the same state as the node's own, plus class shares for a
palette, the input distribution coloured by the map for a ramp or bands, and curve presets. Keyboard scopes are the app's:
Enter on a control acts or goes into it, arrows step a number, ×10 with Shift and ×0.1 with Alt.

The editors that carry settings over from the previous editor: the range of every scalar map (low and high end each
measured, typed or the horizon; the curve lin, log, cyclic, diverging or flag with its scale; symmetric about zero;
polarity); the invalid colour (`#141418`, or the hatch in a debug view, with magenta selectable; overridable) for a non-finite input; the custom gradient of up to eight
stops; palettes with every class recolourable and "classes shown"; site blend (kernel, sharpness, blend space, site
generators, the disc for a 2D direction and the turnable sphere with its flat unwrap for the shape n̂); channels (UV red and
green, top-left red and blue, centre blue and green); hue wheel, angle and length as value; lightness range.

Help the editor gives without being asked:

- **Quick fixes.** A problem with an obvious fix carries a one-click button on the node and in the inspector (insert the
  map the field's type calls for; insert Class as value, Length as value or Lightness of before maths; switch a map to the
  mode last used for the type). A fix is one undo step; a problem with no obvious fix offers none.
- **Show A by B.** From the add menu: choose the field for colour and, optionally, the field for lightness; the editor builds
  the graph and tidies it.
- **What a node needs.** The inspector says what the node reads from the run and what the run lacks of it, with what the
  pixels show instead; a map with a measured end says what range the window wrote.
- **Dimmed controls.** A control that cannot change the picture with the settings as they are is dimmed, with why in words.
  It is information, never a lock.
- **Locked presets.** The debug and addressing presets are locked; the first edit makes an editable copy ("my …") and says
  so in the console.
- **Colour checks** are an optional tool, off by default: a colour-blind or greyscale view of the preview, a lightness-order
  check on ramps and a palette-separation check, reported as notes, never problems.
- **History.** Every edit is a version with a small picture of its result; going back is a new step, so nothing is lost.
- **The legend** under the preview is built from the graph (§G6) and goes out with an exported figure.

---

## 10. Graph | Pipeline WGSL

A toggle at the canvas's top right switches the canvas between the graph and the whole generated shader (all node functions,
the shared library calls and the `shade()` that calls them from `OUT` backwards). The status line carries the shader's line
count and the fields it reads. Each node's own WGSL is opened from that node (its context menu, "Edit WGSL…", or the
inspector button); editing keeps the function's signature and the body is the user's; its controls stay live, drawn from the
declarations its edited source still carries. A node with its own WGSL can be saved as one of Your shaders and then appears
in the add menu.

The graph is the source of truth; the shader view is a rendering of it. Editing a node's function never dissolves the graph.

**Status line and console.** One line along the bottom: problems and errors with the console, the compile state and time, the
first problem, the node and line counts and the fields read, and auto-recompile with Recompile. This is the app's one
console. A problem is red on its node and a console line; clicking the line selects the node and centres it, opening its
group if needed. A drag edits uniforms only, and a structural edit recompiles once the gesture ends.


### 10.1 The shared prelude library

The assembled WGSL is three layers: a **fixed shared prelude** (emitted / shipped once) → the
**per-node functions** → the `shade()` that walks the graph. The prelude is a library of general
helpers **any** node function may call — including a node's own hand-written WGSL (§10). It carries
the colour-space maps (`srgb_to_oklab` / `oklab_to_srgb` …), the ramps (`ramp_viridis`,
`ramp_coolwarm`, `hue_wheel`, `lut_sample` …), the reserved-colour constant, and value mapping,
and the functions the editor's generated shader calls, each with a CPU twin for tests: `compact_lin`, `compact_log`,
`compact_cyclic`, `compact_diverging` and `compact_flag` (x, lo, hi, scale); `gradient(stops, t)` for a custom ramp of up to
eight stops; `monotone_cubic(points, t)` for the curve, which never overshoots; `site_blend(x, sites, colours, sharpness,
kernel, space)` in 2D and on S²; `remap_measured` for channels; `with_lightness`, `lightness`, `srgb_to_oklab`,
`oklab_to_srgb` and `oklch_to_srgb`; and `INVALID_COLOUR` with its override.
Like everything else, it is emitted from the one Rust layout definition (canonical spec §8) — the
fragment side of the generation root, not hand-maintained per shader.

Two prelude members underpin the generated debug catalogue and are documented here because custom
shaders share them:

- **`range_norm(x, lo, hi, auto, meas) -> f32`** — min–max normalise `x` to `0..1` for ramp lookup:
  `clamp((x − l)/(h − l), 0, 1)` where `(l,h) = select((lo,hi), meas, auto)`. The `auto` flag chooses
  the range source. **`auto = false`** uses the **fixed `[lo,hi]`** — a per-field domain **declared in
  the manifest** from what is known *a priori*: physics/constraints (mass fraction `mᵢ ∈ [0,1]`;
  `|ρ| ∈ [0,1]`, `√I = 1` under `I = 1` canonicalisation; virial ≈ 1) or the encoding (a `u16` step
  index `[0, horizon_steps]`; an `f16` latch's range; `d_min ∈ [0, ~2]`). **`auto = true`** ignores
  the declared range and uses the **measured min/max** of the field over the current draw, supplied in
  `meas` (`meas.x = lo`, `meas.y = hi`) — a per-draw reduction uniform off the same machinery that
  produces `QuadReduction`. Trade: fixed is **absolute / stable / comparable across frames** but must
  know the range and **clamps out-of-range**; auto is **always full-contrast** with no prior knowledge
  but is **relative** (the mapping shifts with the data — absolute values are not readable, renders are
  not comparable). `range_norm` is a general helper, not debug-specific.
  **A third source, frozen (R-581).** A node with an entry in `RenderState.frozen_ranges`, written at an image export or
  when Record is pressed, reads that `(lo, hi)` as its `meas`, with `auto` set, and is not measured
  (`principia_export_details.md` §3.1).
- **`debug_invalid(frag_xy: vec2<f32>) -> vec3<f32>`** — the reserved invalid-pixel treatment (the validity-first
  invariant, §13): it draws the hatch from the pixel position (R-136), a pattern that collides with no palette entry, its
  exact pattern a calibration (REQ-COL-055, R-71; R-132), confirmed at the M1 gate as proposed (R-428). Only NaN, and
  a stored `±∞` (below), get it: a stored sentinel such as −1.0 shows as its
  literal value on the ramp (R-79's exception, R-136). A NaN reads as "no data", never as a value. A stored `±∞` that
  is no declared sentinel or unset value gets it too, on the CPU and the GPU alike (R-436): `rho_ratio`'s `+∞` at the `α = 0` pole,
  `V_0`'s and `E_0`'s `−∞` at the collision pole (`principia_dd_decoder.md` §3.6).

Each numeric debug field therefore generates a two-line `colour()` — the NaN guard, an exact **bitcast comparison** of
`raw` against the canonical quiet-NaN bits that returns `debug_invalid(frag_xy)` (since R-436, the non-finite guard: an
exponent of all ones, which also masks a `±∞` that is no declared sentinel or unset value, below) (`principia_render_contract.md` Part 2's rule; never a
self-comparison or `isnan()`, which fast-math may fold away — R-114), then `ramp( range_norm(raw, lo, hi, RANGE_AUTO, u_range) )` — where `RANGE_AUTO` is the
fixed↔auto flag, editable identically in the node inspector, on the node in the graph, and in the
code (§9, §10). **Debug fields are raw** — the stated exception to §13's validity-first rule (R-79): apart from the NaN
guard (the non-finite guard, R-436) there is no validity masking — a failed-state sentinel (e.g. `0.0`) is shown as its literal value, cross-checked
against the raw `state` field, not silently recoloured. NaN still goes to the invalid pattern, and so does a stored `±∞`
that is no declared sentinel or unset value (R-436).

**The template as built (TASK-M1-09; RQ-231, decided per R-369; R-72 for the cyclic period, R-71 for the log
floor).** `ledger::gen::numeric` emits it for every numeric field but the drifts, which keep R-381's `symlog` view.
`raw` is the field's value compacted per its ledger scale: `lin` and `diverging` the identity; `log`
`1 − 1/(1 + ln(1 + |x|/ε))`, `dbg_log`'s place, on the fixed `[0, 1]`; `cyclic` `fract(x / period)` on the fixed
`[0, 1]`, on `ramp_twilight`. Every other ramp is `ramp_viridis`, except for a field whose declared range spans zero,
which is on `ramp_coolwarm` centred at zero (R-400; TASK-M1-17). **The cyclic period is one turn, 2π:** a cyclic
field is an angle in radians (REQ-TOOL-161). `rho_angle` and `theta` are the cyclic fields: `rho_angle`'s formula is
REQ-PAY-088's, and `theta`, the unwrapped longitude `θ̃` in radians, is cyclic because it is an angle, although its
range spans zero (R-423; REQ-RENDER-085). `fract(x) = x − ⌊x⌋`, WGSL's `fract`, so `raw ∈ [0, 1)` for a negative
angle too (R-423); that half-open range holds in exact arithmetic. In f32 or f64, a negative `x / period` close enough to
0 gives `1 − |x / period|` rounded to exactly 1.0 (in f32, any `|x / period| ≤ 2⁻²⁵`), as WGSL's `fract` allows; for a cyclic
quantity 1.0 is the same turn as 0, so it is no error (applied per R-369). **The log floor** of a field with no ledger `floor` is that field's own,
`ε_f` in its units, a calibration proposed with its evidence for the M1 gate (R-401, REQ-TOOL-160; TASK-M1-18),
`rho_ratio`'s and `r_min_pair_0`'s provisionally, re-confirmed at M2 once their formulas are defined (R-419,
REQ-TOOL-163): `rho_ratio`'s assumes the mass-weighted ‖ρ̃‖/‖λ̃‖ and says so, and for `r_min_pair_0` only the
evidence is provisional; TASK-M1-09 built one ε for every such field, 2⁻²⁴, f16's smallest positive subnormal,
which R-401 replaces. The M1 gate confirmed the six as proposed (R-428): `d_min` 2⁻¹⁴, intended, `dE_max` and
`dLz_max` 2⁻²⁰, `closure_min` 2⁻²³, and, provisionally until M2, `rho_ratio` 2⁻²³ and `r_min_pair_0` 2⁻¹⁴.
`[lo, hi]` is the ledger range's finite ends; a step index's is
`[0, horizon_steps]`; a `diverging` field's range, and under R-400 every range that spans zero, is symmetric about 0.
**An undeclared range is a ledger gap, not one that spans zero (R-426; dd_generation_root §3.8):** a field is on
`ramp_coolwarm` only when its declared range spans zero; `q_mass` and `mean_y` stay there provisionally, recorded as
provisional at the M1 gate, until TASK-M2-03 and TASK-M3-13 declare their ranges and the physics reviewer re-checks
each ramp. **Each log floor is a constants-register entry** (dd_generation_root §3.8), marked provisional until the M1
gate and read from the register like any other, never a function in its place (R-427). Since the M1 gate, four are
confirmed entries citing R-428, and `rho_ratio`'s and `r_min_pair_0`'s are marked provisional until M2 (R-419, R-428).
A field carries the `diverging` scale only when its declared range spans zero (R-403; dd_generation_root §3.8), so
the scale and the ramp agree; the one-signed `K_0` `[0, ∞)` and `V_0` `(−∞, 0]` are `lin`, on `ramp_viridis`, mapped
monotonically, `V_0`'s most negative value at the dark end.
An end with no finite bound takes the measured end (*12 Nov 2026, R-978:* an untransformed colour node's input
wired to such a field inherits the same domain, its finite end kept and the other measured per draw, built with
TASK-M8-22's legend, gui_state_contract §3), and a field whose ledger range
is unbounded defaults to `RANGE_AUTO = 1`, except a cyclic one, on its fixed `[0, 1]`. `RANGE_AUTO` and `u_range` are
the view's uniforms, declared in its header (gui_state_contract §3): `// @uniform RANGE_AUTO: u32 = <0|1> [0, 1]`,
whose default the generator writes from the node's param and the assembler's declaration parser reads back, and
`// @uniform u_range: vec2<f32> = (lo, hi)`, the measured `(min, max)` of `raw`.
**A non-finite value is invalid (R-436).** The guard sends a stored `±∞` that is no declared sentinel or unset value to
`debug_invalid(frag_xy)` as it sends NaN, on the CPU twin and in the WGSL alike, by a comparison on the value's bits
before any arithmetic (an exponent of all ones; never `isinf`, an infinite literal or arithmetic on `±∞`, which WGSL
lets an implementation assume away; R-114, gpu_determinism_note rule 4); and the measured range is taken over the
samples whose stored value is finite, since the others are not on the ramp. Before the guard (the order below), a
stored sentinel shows as its literal value through `dbg_sentinel`, fed the compacted value (R-136, R-381), and
`d_min`'s unset value, f16 +∞ tested by its bits, is drawn in the "not yet" style of running samples,
`debug_not_yet(frag_xy)`: the neutral grey `DBG_NOT_YET` with a fine dot stipple from the pixel position (R-271,
R-280, R-399; REQ-COL-053, REQ-COL-064; the grey `#4E4E4E` confirmed at the M1 gate, R-433, and the stipple, its dots
`#909090`, R-434). `closure_min`'s unset value, f32 `+∞` before departure (payload §1; RQ-835 (a), 17 Nov 2026,
`plan/DECISIONS-LOG.md`), is drawn the same way, tested by its bits (`0x7f800000`), as RQ-835 (a) has it: "a view draws
it as R-271 has `d_min`'s, in the "not yet" grey".

**The order of a view's lines (R-436; applied per R-369).** The generator emits a view's lines in the order this
section gives them, and the widened guard, an exponent of all ones, would catch `d_min`'s unset `+∞` if it came
first. So a numeric view's `colour()` tests, in this order:
1. a declared sentinel's or unset value's own bit test (`d_min`'s and `closure_min`'s unset `+∞`, drawn "not yet"; a finite sentinel,
   shown through `dbg_sentinel`; a `±∞` sentinel, below);
2. the non-finite guard: NaN, and every stored `±∞` that is no declared sentinel or unset value, to `debug_invalid`;
3. the ramp.

**A `±∞` sentinel is tested on its bits (R-436; applied per R-369).** R-418's identities, `escape_time_min`'s `+∞`
(binary16 `0x7c00`) and `escape_time_max`'s `−∞` (`0xfc00`), "no escape", are declared sentinels. Such a sentinel is
tested on its bits, never against a literal: the literal-sentinel line `if (raw == <literal>)` would need an infinite
literal, which naga rejects (gpu_determinism_note rule 4), and it is tested before the guard and before any
arithmetic, never through the compaction or `range_norm`, which would do arithmetic on `±∞`. Its drawn style is not
defined by the corpus: it is a definition requirement (R-72), REQ-COL-071, written here by TASK-M5-17, the resolve
stage that first stores those bits and adds quad fields to the field-view catalogue, and reviewed by the gui reviewer.

**The prelude as built (TASK-M1-03; R-72 for the definitions, R-369 for the rest).** The ledger emits it into
`crates/render/shaders/wgsl/lib/prelude.wgsl`, the full tier's. The assembler emits it per variant
(`ledger::gen::prelude::wgsl(tier)`). Its members, beyond the two above:
- **The tier's features:** `const has_ftle: bool` and `const has_word: bool`, baked from the variant's tier bits: the
  stored variant is `SimStateFTLE` exactly when `has_ftle`, and the word buffer is bound exactly when `has_word`.
  `has_ensemble` is read from a uniform (R-145), so authors write `has_ensemble()`. WGSL has no bool in a uniform and
  no module-scope value from one. The uniform is `PreludeUniforms { has_ensemble: u32, … }`, 16 bytes, 1 when E ≥ 1,
  bound at `@group(0) @binding(0)`, in group 0 with the assembler's per-frame uniforms. The ledger writes the numbers
  as `PRELUDE_UNIFORMS_GROUP` and `PRELUDE_UNIFORMS_BINDING`. The read side's `sample_read` takes `has_ensemble()` as
  its argument.
- **`is_absent_nan(x)`:** the absence test, `bitcast<u32>(x) == 0x7FC00000u`, the canonical quiet NaN's bits
  (lowering Part 3a), never `isnan` (R-114, R-297).
- **`range_norm`:** `range_norm(x, lo, hi, auto_range, meas)`. `auto` is a WGSL reserved word, so the argument is
  named `auto_range`. A degenerate range, `h = l`, reads 0, not the implementation-defined clamp of `0/0`.
- **Colour space:** `srgb_to_linear` and `linear_to_srgb` (dd_colouring §3.1's transfer), `oklab_to_linear` (§3.1's
  inverse), and `oklch_to_linear(l, c, turns)`. The hue is in turns and reduced to [−½, ½) before `cos` and `sin`,
  whose WGSL error is bounded on [−π, π].
- **The ramps return linear RGB**, the colour slot's space (render contract Part 2). `ramp_viridis(t)` and
  `ramp_twilight(t)` read matplotlib's published tables (R-122), checked in under `crates/ledger/data/lut/` with their
  source named: matplotlib 3.8.0, `_cm_listed.py`, 256 and 510 stops. Stop `k` sits at `t = k/(N − 1)`, with `t`
  clamped to [0, 1]. The ramp interpolates linearly between stops in the tables' sRGB encoding, then decodes. A cyclic
  caller passes `fract(·)` to `ramp_twilight`. `ramp_magma(t)` reads the same release's `_magma_data` table, 256
  stops, under the same rules: the ramp of the `s_impurity` view (colour_composition §6; TASK-M1-13).
  `ramp_grey(t)` is OKLab `(t, 0, 0)`, `t` clamped: the colour slot's
  None grey (colour_composition §4.1). `hue_wheel(t)` is OKLCH with L = 0.75 and C = 0.12 at hue `t` turns, periodic
  in `t`, and in gamut at every hue.
- **`debug_invalid(frag_xy)`** draws the hatch defined in the render contract's presentation layer (Part 5;
  proposed, R-71, REQ-COL-055; confirmed at the M1 gate, R-428).

**Added by R-399 and R-400 (TASK-M1-17).** `ramp_coolwarm(t)` reads Moreland's cool-warm table (R-122), checked in
under `crates/ledger/data/lut/` with its source named, as `ramp_viridis` and `ramp_twilight` read theirs, and returns
linear RGB; its midpoint, `t = ½`, is the table's neutral, where a zero-spanning field's 0 lands.
`debug_not_yet(frag_xy)` draws the "not yet" style, `DBG_NOT_YET` with a fine dot stipple from the pixel position,
defined beside the hatch in the render contract's presentation layer (proposed, R-71; REQ-COL-053, REQ-COL-064;
confirmed at the M1 gate, R-433 and R-434: the grey `#4E4E4E`, 2 × 2 px dots of `#909090` in each 4 × 4 px cell).

---

## 11. Presets = whole graphs

- The library is the catalogue. Its entries, production groups first and the debug groups (addressing, quad structure,
  decoded IC, validity, diagnostic, profiling) below, are the browsable rows, each showing its colour-map key. The filter
  box searches names with the search of §7.
- **A preset is an entire serialised graph**: sources, maps, combiners, constants, maths and every per-node param. Selecting
  one replaces the current graph wholesale. The catalogue's default composition is the preset payload, one set of data.
- The shipped presets are built in the node kinds of §3. A stain that was colour × brightness is a combiner in colour ×
  lightness mode over a map and a map; a bivariate preset is the same graph with a second source feeding the lightness
  input. There is no special bivariate UI.
- **Debug and addressing presets load locked.** The first edit makes an editable copy ("my …") and says so in the console.
  Production presets load editable.
- The relation at load is one-way: preset → graph. Your stains (New, Rename, Save, Import, Export as
  `{format, version, name, graph}` JSON) are kept beside the shipped ones; Import and Export are the way a stain leaves or
  enters the app. They are kept in the GUI's own store, never in the graph or `SimConfig` (§G7, "Where the builder's stores
  live").
- The locked Debug group is built from source and map nodes (a view with no node form is a built-in custom WGSL node);
  `stain_editor.md` §4e lists the presets and the views that must have a home.
- **State map presets.** Classic shape colour (Shape n̂ → Site blend) and, on Chart position on any chart: Where, Graph
  paper, Basins, Displacement, Flow and Mixing. Each inserts an ordinary editable graph; the settings are in the state map.

---

## 12. Display stage — global, outside the pipeline

Order: stain → the lines drawn through → Print graph → display scale → the Print graph's screen pass → gamut clamp → the
lines drawn over → colour-vision simulation → screen (§G5, Display). The simulation sees the final in-gamut colours.

Applied to `OUT` after the graph, as settings, never nodes of the stain graph: the Print graph (`principia_print_graph.md`;
Plain, the identity, by default; figure only), render→display scale, gamut clamp and colour-vision simulation, in that
order. The Print graph is a node graph of its own, with its own registry, codegen and WGSL; the stain's codegen never sees it,
and in the stain graph's terms it is a display setting.

### 12.1 Structural overlays and quad debug shaders

Overlays are not stain nodes. Quad lines, tile boundaries, contours, pins and every diagnostic overlay are toggles of the
app's one Overlays menu, with the diagnostics under its Debug group, and are drawn by the overlay pass above the stain's
image. They never serialise with the graph, and the stain editor has no overlay panel. What separates overlays from each
other is where the value comes from, and that alone decides what plumbing one needs. Three tiers:

| Tier | Value is | Path | Examples |
|---|---|---|---|
| **1 · derived** | a function of position or address | the overlay pass's fragment shader, zero data | quad and tile boundaries, Morton |
| **2 · resident** | already on the GPU | sim shader, no new crossing | `QuadReduction` aggregates: depth, impurity, priority, coherence, valid-count |
| **3 · scheduler verdict** | a CPU decision, nowhere else | quad debug shader: a small CPU→GPU buffer, read in the overlay pass | refine decision, dirty, resident, generation, budget, ancestor gap |

**Tier 1.** Boundary-ness is a pure function of position within the quad. Quad boundaries are drawn today as lines of
the line engine (the Overlays menu's quad lines, from the quads' rectangles), never as a stain node; a shader that draws
the boundaries of quads from `ctx.quad.uv` and `ctx.tile.uv` needs no data source, no buffer and no CPU involvement, and
its core is:

```wgsl
fn edge_line(uv: vec2<f32>, width_px: f32) -> f32 {
  let d = min(min(uv.x, 1.0 - uv.x), min(uv.y, 1.0 - uv.y));   // distance to nearest edge, cell-local
  let w = fwidth(d);                                            // cell size in UV per pixel
  return 1.0 - smoothstep(0.0, w * width_px, d);                // constant px width, antialiased free
}
```

`fwidth` converts a UV distance into a pixel distance, so a line is the same width at any quad size, depth and zoom.
Thresholding UV directly (`u < 0.01`) would give fat borders on coarse quads and hairlines on deep ones. Convert to
pixels with `fwidth(uv)`, each derivative taken modulo the cell (`dpdx(uv) − round(dpdx(uv))`, and so for `dpdy`), and
divide each axis's edge distance by its own pixel size before taking the nearer; don't use `fwidth(d)` there: `d` is
equal on both sides of an edge that a 2 × 2 pixel block straddles, so it reads 0 and no line is drawn. The width is the
line's full width across the edge at half coverage. The style of each overlay is set in the Overlays menu.

The visible-set and locked/stale overlays are Tier 3 by this test: they are values attached to a quad, not functions of
position within it. The fallback tint, pending hatch, "not yet" style, not-a-system background, forbidden hatch and the
ftle-valid gate are not overlays at all: they are fixed validity passes in the compositor, which no toggle removes.

**Tier 3.** When such an overlay is active the CPU packs per-visible-quad data into a small buffer (about 16 KB for a typical
viewport) and a quad debug shader reads it in the overlay pass; zero cost when off. These share the compilation pipeline and
prelude (§10.1) with the sim shaders. The membrane law is not in tension with this: "big data never crosses" governs
per-sample records, and this is per-visible-quad metadata, hundreds of entries, uploaded only while the overlay is on. The
16 KB is the design budget: a quantity that does not fit goes to inspector drill-down (click a quad, see its metadata as text).

**Sorting rule.** Can the fragment shader compute it from the address alone? Tier 1. Already GPU-resident? Tier 2, a sim
shader. Only if neither, Tier 3, and only then does it cost a buffer.

Display-stage settings live in the Display window and apply uniformly to the main render and the preview; quad debug shaders
are toggles in the Overlays menu but are shaders, not settings.

---

## 13. Invariants

- **Always renderable.** The graph is evaluated on every change. An unwired input never leaves a black screen: an input with
  no wire reads its node's default (an unwired map reads nothing and is a problem on the node, the picture falling back to
  flat mid-grey where `OUT` has nothing to draw), and a genuinely invalid graph shows a defined fallback (flat grey and an
  error tint), never a crash.
- **One `OUT`.** Exactly one, not deletable.
- **Validity first.** Every field carries its validity lane; every colouring has an explicit invalid-pixel treatment, the
  invalid colour of §9 (the hatch in a debug view and `#141418` in a presentation view, which draws no hatch; magenta is a
  selectable choice). A NaN or sentinel must read as "no data", not as a value. Debug fields are the stated exception: they show literal
  stored values, and NaN still goes to the invalid pattern (§10.1), as does a stored `±∞` that is no declared sentinel or
  unset value.
- **Reroutes, comments, groups, collapse and positions change no generated WGSL.**

---

## 14. Where the editor's pieces come from

| source | role in this GUI |
|---|---|
| `docs/gui/design/stain_editor.md` | the requirements: every gesture, menu, key, test and the engine change |
| `docs/gui/design/stain_editor_prototype.html` | the interactive prototype: layout, widgets, behaviour; its sample field and maths are not ported |
| `principia_colour_composition.md` | the algebra the graph edits: sources, maps, combiners, ctx, defaults |
| `principia_node_sdk.md` | how built-in and custom nodes are described and shown one way |

---

## 15. Settled decisions

1. **A source is a node** with a field param, not implied by presets.
2. **The graph is general:** typed ports, any number of sources, combiners and maths with any number of inputs, one `OUT`.
3. **Modes live on the node**, and the editor follows the wired type.
4. **Drag off a pin** creates a type-filtered node.
5. **In-ports take one wire**; multiple inputs are multiple ports (or a combiner or maths node's growing list).
6. **Graph | Pipeline WGSL** is a representation toggle; per-node WGSL is opened from the node.
7. **Presets are whole graphs**; debug presets load locked and fork on first edit.
8. **Overlays are not the stain's:** one Overlays menu, one overlay pass.
9. **The display stage** (Print graph, scale, gamut, colour-vision simulation, in that order) is global, outside the pipeline.
10. **No conversion of saved stains:** the shipped library is built in the kinds of §3, and Your stains start empty.

---

## 16. Open / next

- The build is staged in `plan/PLAN.md`: the graph model and engine, the editor core, structure, help, and what is around
  the image (legend, colour checks, playhead-driven parameters, parameter sets, history).
