# Plan

Every unfinished product task from the old repository is here: none dropped, each in plain English with its old
id in brackets. A task's full spec is its file in `plan/tasks/<milestone>/<id>.md`. Those files were written
under the old process, so read them for what to build and why, and ignore their process (reviewers, rulings,
requirement ids). Where a spec is wrong or has a gap, do the sensible thing and leave one comment in the code.

The order is your 10 November chart plan's (charts, then integrator, then visuals), with two changes: the first
frame comes first, so every later piece lands in a running app, and each feature's GUI is built with the feature,
not saved for the end. Non-visual work (validation, replication harnesses) runs in parallel with visual work.

**Working with the code that exists.** The 234 finished tasks are in the code: the kernel's integrators,
decoder, charts and events; the engine's state store and CPU slice path; the colouring; the ledger; the
validation suite; and the whole GUI, built on a mock engine. There is one chart system: every chart, today's
included, is a map registered through `chart_authoring`, viewed through one view and one window, and edited by the
chart path (pan, zoom, tilt, save, compose, lock and blend work on every chart alike). A chart keeps its name, its
default window and its place in the chart switcher; its map Φ is physics and is unchanged. The code that gave a
chart its own tilt, save or view handling is deleted, one area per change. Some tasks below are partly or wholly
done already, mostly the GUI's, because the mock GUI was built under other tasks' names. So every task starts by
reading the code and builds only what's missing.

At each checkpoint: show the running app, the key numbers and the calls worth a second look; the owner reacts; a
fix pass; then the next checkpoint. The progress grid in the README draws `plan/tasks.yaml`.

## C1 — First frame

Open the app and see a real three-body field. The smallest piece, and nothing else starts until its first task
(TASK-C1-01) merges.

- **TASK-C1-01 `RealSide` draws a real field.** First, one entry point in the engine, `engine::field`:
  `(SimConfig, window, size) -> Field` (an outcome per sample), behind a `FieldBackend` trait with a CPU
  implementation now and the GPU's at C4. The GUI calls only this, never `first_slice` or the kernel. Then in
  `crates/gui/src/side.rs`, `RealSide::canvas` and `figure` return a canvas showing a 64×64 field: the CPU
  backend decodes the latent chart at each sample (as `engine::first_slice` does) and integrates it on the
  CPU (Heggie, the kernel's default, at the default horizon), coloured with
  `render::colour::outcome`'s CPU palette, uploaded as a texture and drawn into the figure rect the way
  `mock::canvas` draws its stand-in. Blocking and slow is fine. The app starts on the real side; the mock
  stays behind `--features mock`. Test: a fixed 16×16 frame's outcome-class histogram matches a stored one,
  and the control (the mock's field swapped in) fails. Screenshot in the PR.
- **TASK-C1-02 A golden frame.** A fixed 64² frame of a fixed chart window, stored as an image and its class
  histogram, checked in CI, so a regression is caught by a test and not by eye.
- **TASK-C1-03 The real app's picture follows the view (the real march).** `engine::quadtree::march` is the real
  `QuadSource`: it takes a quad's sim key and size and delivers its pass from a worker, several jobs at once, each
  cancelled by its own id; `RealSide` plans the quads each frame, submits those it lacks and the real canvas swaps in
  what is delivered. The figure keeps a square plane-to-screen scale in every window shape: the field's `[0, 1]²` is the largest
  square centred in the default figure rect, the free space left bare, and no button floats over the figure.

**Vertical slice (a grid of quads).** The app shows the quads of the slice plane that cover the view: at the start the root quad alone, `N × N` texels with `N`
the quality table's (64 on every tier; the Run window's N field takes 16 to 256, a multiple of the decision grain), each texel one simulation at its centre, drawn nearest-sampled into
the quad's rectangle of the figure. The quad is anchored on the sim key at the last edit that was not a pan or a zoom, so
a pan or zoom moves the quad on the figure and recomputes nothing, while any other edit of the key (the horizon, a tilt,
a chart choice) or Recompute anchors a new quad; a resize of the figure changes no texel. `engine::quadtree` holds the
address, the rectangle, the texel mappings and the view's map of the plane, `gui::real::quadtree` the screen's pixel ↔ view
pair and the quad's placement; the "quad lines" overlay (Overlays ▾, Debug group) draws the border, the texel grid where texels are at least six
pixels wide, and the address, as lines of the line engine (`render::lines`: styles, labels clear of each other). The browser build runs the same quad through the stepped march (`engine::quadtree::march::Stepped`). **The quad cache** (`engine::quadtree::cache`) keeps each
computed quad under `(sim key, quad address, N, device, landing)`, the landing the playhead's (TASK-M8-90), the sim key (`engine::contract::keys::SimKey`: the config's fields a march reads, the compute math mode among them, and
the digest of the payload schema and the build's constants) with the anchor's window reset since the address is the
rectangle, and the device (`engine::quadtree::device`: the CPU, or the GPU's API, adapter, vendor, driver and module hash,
which its quad source reports) so a quad is served only to the device that wrote it; `RealSide` looks the quad up when the key changes, draws a hit on that frame with no pass and keeps each finished pass. A byte budget
(its share of the memory cap, `engine::memory::budget`, counting outcomes and stored records) evicts the unpinned quad that is cheapest to rebuild and longest unused; only whole `N × N` quads are kept, and
a cancelled pass delivers nothing, so it leaves no entry. It is in memory, the same code native and in the browser; the
quad lines overlay says whether each quad came from the cache and how full it is. Of the full cache (the sim key and
signature, the current-state cache, eviction) this is the identity half and eviction; resume points and preview versus
refined wait for the quadtree and the scheduler.

**The grid** (`engine::quadtree::grid`): one level at a time, chosen from the view's size on screen, so the start view is
exactly one quad. `QuadAddress` levels, columns and rows are signed: level `L ≥ 0` has cells `2^-L` across, a negative
level cells `2^-L` roots across (a zoom out coarsens instead of adding roots), and a pan reaches the cells beside the
root. `parent()` and `children()` go between levels; `deepest()` bounds them. `level_for` (`engine::quadtree`) takes the
root's size in physical pixels and a band of 0.5 to 2.5 figure sides (`QUAD_FIGURES_LO`, `QUAD_FIGURES_HI`): the level
goes finer while a quad is at least the band's top across and coarser while under its bottom, so a jittering zoom keeps
its level, and the start view is one quad at any figure size. It is the
quad's size on screen that is chosen, not a texel size, so the Run window's `N` still sets the resolution. `Grid::covering` takes the view's rectangle of the anchor's plane and gives the fewest whole cells that hold it
(an edge within a thousand-millionth of a cell of a seam is on it), at most `MAX_QUADS` of them, 25 (five across a square
view): each quad is a pass and the cache holds its budget over `N² × record size` of them, which the cap also keeps under (a
view that needs more than the cache would evict its own quads and compute them again each frame), and the canvas's
`max_samples` bounds the one picture. Past the cap the grid is the block around the view's centre and the rest of the
figure is blank where the cap holds the view past it. `RealSide` asks its source for the missing quads, up to the planner's in-flight limit (4),
nearest the view's centre first; a pass in hand finishes while the view still shows its quad and is cancelled when
it does not; a quad already in the cache is drawn on the frame it enters the grid, with no pass, and a pan by a quad
width computes only the new column. The canvas draws one picture, `grid::assemble`: each held quad's block of
texels where it belongs on the one lattice `s/N` apart across seams, a blank texel for a quad not yet computed. Cancel
halts the queue until the grid moves; a quad whose pass failed is not asked for again until the view's key changes. The
overlay draws every quad's border (by state: computed, from cache, computing, queued, failed), its address and the cache
use. The browser build's stepped march runs the same planner, a share of its frame's time. Below the cover the side grows the adaptive tree
(`engine::quadtree::adaptive`): each resolved quad's `decide`, per 8 × 8 block of texels, keeps it, splits it or stops it.
In view above the screen floor the camera splits (a trigger: every quad in view reaches one pixel a texel;
`engine/examples/adaptive_measure.rs` measures it against the veto, the grain and the copies). At or below the floor, and
off screen, the criterion decides depth: a resolved block keeps, the area exponent's stop floors a split that showed no
gain (with neighbour agreement telling structure from noise, an empty box told from a full one, a negative exponent
never floored), a repeated decode is F32Floor, and an unresolved block splits down to `MAX_REL_DEPTH` levels below
the view, the picture's budget or the deepest level. Off-screen quads are asked for after the picture's, within the
refinement's cap. The draw list shows the mixed-level leaves the view sees; the quad lines label each leaf with its depth
and decision, and their readout weighs the stops by the subtree each forecloses. The live tree (`engine::quadtree::adaptive::live`) holds the tree across the playhead's landings: it coarsens by merges, a
parent merged for no gain remembers its structured weight, and the quad lines' readout gives resident apart from computed
and labels a leaf a merge re-formed. The planner's queue is the persistent frontier
(`engine::quadtree::frontier`): held across frames, bucketed by `P_complexity`, the camera's terms derived at query time,
updated only when the tree is decided again and checked against the planner's from-scratch rank after every update; the
quad lines read its size, its margin and the check. In play each quad copy of the live tree goes on from the landing before (`engine::quadtree::keep`), its march kept
within a byte budget (its share of the memory cap, at most `KEPT_MARCH_BYTES`, 640 MiB; in the browser, whose march on
its one thread keeps them by the same rule, at most `PAGE_KEPT_MARCH_BYTES`, 144 MiB): past it the quads least useful to
the view march from `t = 0` again.
Not built: the stain-graph quad lines on the overlay pass. Next slice step: the stain
graph colouring the real quads (their records, not the outcome palette alone).

## C2 — The chart system

The new chart system as you re-planned it on 10 November, in that plan's build order: the chart as a map seen
through a flat window, the chart-path object, the lock, the blend (morph) chart, the registry and every map,
slopes, the forward and backwards tables, edges (saturate, unfold, wrap), placement, time as a coordinate and
computed axes. Every chart is a registered map. Each piece lands with its controls in the running app.

- The decoder's mirror step removed, latent β over the full circle, under the owner's bitwise check (TASK-M2-57)
- The first slice's integrated arms on the default occupant, Heggie × RK4, once its joint march is built
  (TASK-M2-108)
- The chart-path object: pan, zoom, tilt, slice, lock, chart switch and Save view as chart, each a path
  operation on every chart (TASK-M2-61)
- Locking doesn't move the view, in the engine: the pin at the clicked pixel, tilt and zoom about it, snap-back,
  exact on nonlinear charts or saying why (TASK-M2-62)
- Save view as chart on curved views, the pivot record at a centred pin, and tilts into the held ν₀, L_z and K, in
  the engine (TASK-M2-63)
- Consolidating the chart path: one leaf per operation through REQ-CHART-060's stop, the merged GUI routes made
  thin adapters (R-894, R-916, R-919 F1 (a)) (TASK-M2-64)
- The lock's solver core, from TASK-M2-73 (TASK-M2-94)
- The blend chart: the state blend, nested blends, both ends navigated, the ends exact, a signed fold indicator
  defined (TASK-M2-90)
- Paths under a lock: the stored anchor (TASK-M2-65)
- The primitive registry, the refusals, the labels and the bitwise digest, on the CPU (TASK-M2-66)
- CPU decode and encode through the composition: every chart through resolve, every inverse through the registry
  (TASK-M2-67)
- Slopes in three tiers: exact (dual numbers), implicit or none, a flag at each kink site (TASK-M2-88)
- The backwards table on the CPU: bake, key, fold flag, search (TASK-M2-92)
- The invariant construction's second sheet, and a state's sheet from one source with it (TASK-M2-96)
- The backwards table on an extended chart: sheet 1 only, a state looked up as itself and as its time reverse
  (TASK-M2-97)
- The one placement function, `place(state, chart) → {point, sheet, residual, route, status}`, and the two
  definitions it owes (TASK-M2-99)
- Unfold in the CPU evaluator: past a fold the chart shows its second sheet (TASK-M2-101)
- Clamp in the CPU evaluator, the clamp below the floor included (TASK-M2-102)
- Saturate in the CPU evaluator (TASK-M2-103)
- Wrap in the CPU evaluator: periodic and pole-crossing edges (TASK-M2-104)
- The edge kinds' count, navigation stop and sim key: `energy::count`, the view state's override, blank's controls
  (TASK-M2-105)
- Region D on the CPU: the third-body pair, its preset, its velocities and the closed round trips; and the same
  (ξ, η) chart in the app as the free-fall plane: registered with its edges, the live field decoding it on CPU and
  GPU, any masses m₁ : m₂ : m₃, the window ±1.5, the landmarks and the equator as overlays, the hover trace
  breaking at the 1–2 collision, and an event-class render (1024², equal masses, ±1.5: `cargo run --release -p engine
  --example free_fall_render`, committed in `docs/screenshots/free_fall_plane/`) (TASK-M2-68)
- Hold L_z on any chart, on the CPU (TASK-M2-69)
- The virial pair: its axis kind, descriptor and entry (TASK-M2-70)
- Warps as options, polar and log-polar pair maps, and a statistic's measure (TASK-M2-71)
- Curved slices off the shape sphere: the momentum and mass spheres (TASK-M2-72)
- Numerical inverses and the general numerical solve, on the CPU (TASK-M2-73)
- The primitives of 6 Nov: axes and overlays (TASK-M2-74)
- Region D's exact map and every target's native coordinates; on the free-fall plane, the stereographic identity
  with the offset δ = (m₂ − m₁)/(2(m₁ + m₂)), its landmarks, its mirror and swap symmetries, its agreement with
  the shape chart and the ring past which every start is a 1–2 collision at t = 0 (TASK-M2-75)
- The primitives of the full order (TASK-M2-76)
- Paper frames as presets (TASK-M2-77)
- The fixed-k chart: rigid rotation at a chosen virial coefficient over D₁₁ ∪ D₁₂, a chart and builder axes
  (TASK-M2-78)
- The binary-plus-single scattering chart, with f_col and Heggie & Sweatman 1991 alongside (TASK-M2-79)
- The Mikkola–Hietarinta collinear (R, θ) chart (MH89-1), the one-dimensional problem at a fixed energy: its
  definition, their eq. 7, read from the held paper on the page, then a registry row with a closed inverse where one exists, and a preset; with no readable
  definition in a held source, the task stops and reports what is missing (TASK-M2-110)
- The collinear-perpendicular Jacobi plane (a, c; L) behind the Three Body Orbits atlas's BHH orbits: its
  definition read from a held source, Janković, Dmitrašinović & Šuvakov 2020 first (its 99 L ≠ 0 orbits printed as
  (a, c)), then a registry row and a preset, never a value from atlas-params.json; with no readable definition in
  a held source, the task stops and reports what is missing (TASK-M2-111)
- Isosceles families with matched velocities, which the fixed-k chart does not define: the planar isosceles
  problem (two equal masses mirrored across an axis, the third on it, velocities mirrored), from Zare & Chesley
  1998 eq. 11, then a registry row and a preset. Built: the kernel chart on their section `(Q₁, P₁)`, the `Q₁` and
  `P₁` rows and the preset, marched on the CPU at f64 under Aarseth–Zare at `r_coll = 0`. Not built: a sim-key chart
  id, the switcher entry and the live field, since every start's pair meets head-on and the march passes those
  meetings at f64 only, not at the GPU's f32 (TASK-M2-112)
- The Šuvakov-plane chart, at equal masses and at the eight values of m₃, defined and built, with GPU parity as
  the one baked pair; unequal m₃ by zero total momentum (v₃ = −2v/m₃) if that is all it takes, else from Li, Li &
  Liao 2018 if held, never from an unattributed table; otherwise the unequal part stops (TASK-M9-40)
- Named L ≠ 0 outcome presets: one on the (L_z, E) chart and one on the latent or mass-simplex chart at a fixed
  L ≠ 0, each showing outcome, escaper and t_end per pixel, with the escape criterion in its provenance
  (TASK-M2-113)
- The prin-rs and principia-ii charts as named presets in the switcher: config_stability, config_basin, shape,
  prho, plambda and shape_pl, their constants from principia-ii's frag.glsl (MU_MAX = 5, Q_MAX = 2) and their
  windows from prin-rs's Chart::default_half (TASK-M2-114)
- An extreme-mass-ratio preset: a log mass-ratio chart, through the existing log warp on the mass-ratio axis,
  reaching the near-restricted limit past the latent chart's e⁵ cap and the mass simplex's 10⁻⁴ floor, covering
  Bengochea et al. 2011/2013's masses (3.5×10⁻⁴, 9.7×10⁻⁵) and ThreeBodyFractal's six-decade mass plane; the
  smallest mass the decoder and integrator are trusted to, and the test that measures it, stated in the task.
  Built: the kernel chart, its authored preset and registry row, and the mass ladder. Not built: the switcher
  entry (waits on the chart picker, PR #302), state map, per-axis repetition, blends and paths, landmark
  overlays, the GPU decode with its CPU/GPU agreement test, and an app screenshot (TASK-M2-115)
- Points of interest's maths: the signed point, the nearest chart point, the off-slice distance and the near-match
  (TASK-M2-80)
- Path re-timing, alignment and flags (TASK-M2-81)
- Time-axis chart mode's maths, through the trajectory interface (TASK-M2-83)
- Time as the last coordinate: the map's time coordinate, the playhead the window's centre, a target time to an
  integer index (TASK-M2-91)
- Computed axes, the maths: terms, name, ticks and marks from the window; the dual ruler in a blend (TASK-M2-98)
- The symmetry filter's maths: the mask, the partner check and the statistics, on a synthetic payload (TASK-M2-84)
- The acute-angle Burrau charts over the full acute range, both labellings, the leg swap through the symmetry
  filter (TASK-M2-85)
- Saved curved charts, the rest: compositions onto three or four hidden coordinates, a saved chart saved again,
  and the composed chart's area weight and repeat counting (TASK-M2-55)
- The measurements P2 and P4, reported to the owner, and P3's timing, reported with no pass line (TASK-M2-100)
- REQ-DEC-060's seam clause: the seam measurement across `z_α = 0` under the criterion R-1022 rules, the seed
  conversion's other clauses built by TASK-M2-93 (TASK-M2-109)
- Manifold view panel: Chart, Navigate, depth readout, Slice centre, Tilt, and the figure's axis labels (TASK-M8-06)
- Lock, compass and time controls: the reticle, the pin, the nav cube and the scrubber (08_lock.png, 01_main.png)
  (TASK-M8-07). Built, and checked on the real engine: K and lock here, the reticle at the pixel, the badge's centre
  on pin, unlock and open in Inspector, the compass's pin, its Tilt and Slice modes and drags, step and scrub as one
  entry each, Play on the wall clock, a lock that recomputes nothing, and "refining · N%" read from the engine side;
  the scrub's re-integration and the fraction it reports are TASK-M8-90's
- Chart builder window: axis kinds, presets, domain preview, quick render, Apply (03_chartbuilder.png) (TASK-M8-18)
- The shape sphere past [0,1]² as the whole sphere: no hemisphere mode, and the area statistics over the whole
  sphere (TASK-M8-44)
- A Chart-builder chart that fails validity inside [0,1]²: its drawing, and its console warning only for warped
  axes (TASK-M8-47)
- On the real engine: tilt and slice on every chart, the energy axes' mapping control, the navigation stop in the
  edit path, and Save view as chart on curved views (TASK-M8-48). Built: each curved chart's own tilt and the shape
  sphere in the sim key, decoded by the field, the Tilt section on curved charts and the mapping row
- On the real engine: the Decoder window's Apply re-integrating, the Chart builder's read-only links, and the warp
  previews (TASK-M8-52). Built: Apply re-integrating, the field decoding the key's links
- Past the square with the controls shown: pan and zoom past [0,1]², drawn with no gaps, every interaction working
  there, a repeat resolving to its canonical system, the ✕ and the round trip (TASK-M8-55). Built: the zoom row's box and slider no
  longer clamp, and the Overlays › Chart outline of the primary square (the anchor plane's [0,1]²); not built: the repeat
  label and canonical readout, the ✕ and "not a system" readout, the unwrapped view-state centre and the export round
  trip, and the navigation, no-gaps and pick tests past the square
- The state map in Explore: the legend and its ring, never a gap past the square, copies as the canonical sample
  and the scheduler's firewall (TASK-M8-66). Built: the copies' bitwise test on the latent chart, the scheduler's
  firewall test, the coarse fill drawn from a cell's own ancestors (a copy at levels 0 and 1 had none), and the grid
  drawn at a coarser level when the cache budget allows fewer cells than the view needs (resolution 256: 7 against
  9); the legend's Chart position block and its ring at the hovered system, the Torus period line and the
  `state_map_legend` board
- The initial-condition constructor's shape sphere: every point of both halves reachable, the drag across the
  equator flipping the triangle, and the mirror twin shown as a faint marker with its note (TASK-M8-67)
- Past `[0,1]²` on the real engine: the axis extension types, the area statistics and the F3 fill (TASK-M8-87)
- The Manifold view panel on the real engine (TASK-M8-89)
- Lock, compass and time controls on the real engine, and the scrub that re-integrates (TASK-M8-90). Built: the
  figure follows the playhead on the quadtree. Each quad job marches from 0 to the playhead's landing (the latest
  landing of the sim key's `Δ_sync` grid at or before it, the horizon's own top past it), the quad cache keeps each
  landing its own entry, a scrub re-requests the view's quads at the new landing, a job on the way to a later landing
  is finished and one past a scrub back is cancelled, and one picture is at one landing: the figure moves to the
  playhead's landing the frame every quad of the view is there. The fraction is the view's quads at the playhead's
  landing over the view's quads, from the scrub to the first frame drawn there. The real app opens with the playhead
  at the horizon. The lock, compass and time controls were built on the real engine with TASK-M8-07
- CPU batch: numerical inverses, their branch rule and seam (TASK-M8-102)
- The Chart builder's composition panels (TASK-M8-103)
- 1D charts in the GUI (TASK-M8-104)
- Live paths: the blend entry and the coarse cover (TASK-M8-107)
- Time-axis chart mode on the real integrator: the column march (TASK-M8-113)
- Time-axis storage and the column cost (TASK-M8-114)
- Time-axis mode in the GUI (TASK-M8-115)
- The symmetry filter: a display option after rendering, GUI and export (TASK-M8-120)
- Locking doesn't move the view: the pin at the clicked pixel, tilt and zoom about it, centre on pin and the auto-
  snap setting, exact on nonlinear charts or saying why (TASK-M8-125)
- Points of interest: saved signed states, their stars on every chart and path frame, and similar-systems overlays
  (TASK-M8-126)
- Final-condition charts: a CPU batch chart of state functions at time T, the round-trip miss measured, large
  misses masked (TASK-M8-128)
- The same-frame slips D19 and D23, fixed in the GUI's adapters onto the chart-path leaves (TASK-M8-129)
- The figure draws the computed axes: the dual ruler, the edge marks, mixed names (TASK-M8-130)
- Marking clamped and saturated areas: a toggle, off by default (TASK-M8-131)
- The Šuvakov-plane chart, at equal masses and at the eight values of m₃, defined and built, with GPU parity as the
  one baked pair
- Last, after every chart task above has merged, and never per chart during C2: the chart comparison pass, for the
  owner's eye. One row of images per preset, the prin-rs and principia-ii presets (TASK-M2-114) included: ours,
  prin-rs's (Ma1achy/prin-rs, the physics reference, at its production config) and the original app's
  (Ma1achy/principia-ii) where it has the preset, over the same window. The owner looks for the same structure and
  no obvious warp; the pairs that clearly differ are listed first. No new tests or gates, and nothing fixed without
  the owner's say. Collision regions only until escape detection (TASK-M3-12) lands, then re-run (TASK-C2-01)

## C3 — Physics you can trust

Escapes and terminal states labelled, failures stored honestly, the inspector's precision paths, the trajectory
panel, and the validation harnesses (anchors, convergence reference, cross-chart and cross-implementation checks).
The non-visual validation runs alongside C2, never instead of it.

- The escape detector: closure and E_rel, the window, the escaper and ionisation (TASK-M3-12)
- Terminal states, precedence and the terminal latch (TASK-M3-17)
- The failure path: sim_failed, NaN-free storage and the failed-state values (TASK-M3-18)
- The Precision ring: computeIC, computeQuad, stepOnce, decodeOnly and the RK45 inspector reference (TASK-M3-19)
- The CPU worker pool and the hover-trajectory benchmark (TASK-M3-20)
- After M2: the trajectory interface on the real integrator, and the outcome-class arms of the conversions
  (TASK-M3-67)
- The hover integration: the pixel under the cursor marched twice from one decode (`engine::hover`). The field's own
  f32 march, tapped on its sync boundaries, gives the outcome the pixel is coloured by; `computeIC`'s f64 march gives
  the line, every integrator step projected onto (q₁, q₂) by the kernel's one projection and read off the cubic
  Hermite where two steps are more than 2 px apart on the figure. A worker off the UI thread, cancelled when the cursor
  moves on, cut to a boundary budget while it moves and run whole once it rests (TASK-M8-09). The browser build marches
  on the page's thread under the same budget.
- The traces on the figure, the hover's, the pinned orbit's and the kept ones' in their palette, and the orbit views'
  paths, all by the line system's one renderer (`render::lines::trace`): the smooth stroke over its dark outline, faded
  off the slice, broken where a shown control is clamped, its last stretch dashed where the run was cut short, time
  ticks with labels, direction arrows (four shapes and a dot; spaced by path length, time or count), colour along time
  in the proof of concept's seven ramps, the head, its tail and the faint rest while the Trajectory panel plays, the
  start star, the icon of how the run ended, rings where the line leaves and re-enters the chart, at the proof of
  concept's looks and defaults, pinned by a per-pixel golden test against its own drawing code
  (`crates/gui/golden/poc_trace.js`); the outcome label beside the cursor (TASK-M8-10). Next: the controls for all of
  it in the Trace window, Overlays ▾ and the Trajectory panel, the other icon sets and the syzygies, seams, window
  edges and join jumps, the own clock and once / loop / back and forth, the custom ramp.
- The Trajectory panel on the real engine: the hovered trajectory in real space, the centre-of-mass frame and the
  shape sphere or unwrapped view, with its time slider, and "Kept orbits" keeping one (TASK-M8-11, first part). Not
  yet: pinning an IC and re-integrating it, the FTLE and the F₂ word (the hover does not compute them), the Trace
  window, the time dock and Listen.
- Payload purity and the parity-tier tags (TASK-M3-21)
- Seam 5: the producer writes every ledger field, and the scalar and shape views (TASK-M3-22)
- The occupant-comparison harness (TASK-M3-23)
- The ground-truth harness: Path A, Path B, the fixture set and the golden anchors (TASK-M3-24)
- The independent convergence reference (Brutus-style) (TASK-M3-25)
- Order scaling and the symplectic-vs-not gates (TASK-M3-26)
- The Burrau anchor smoke tests: SP-1 run to its horizon, SP-2, and the f64 run against R-33's reference
  (TASK-M3-27)
- Figure-eight closure and Lagrange rigidity (TASK-M3-28)
- Free-fall brake orbits and the reversibility diagnostic (TASK-M3-29)
- Word calculus against the braid classes, and the truncation rate (TASK-M3-30)
- The predictive step limit and the two-artefact ablation (TASK-M3-31)
- Re-registration: the Heggie default gate, the control, the doubling protocol and the logH falsification
  (TASK-M3-32)
- The validation harness's post-escape march and pitfalls §2.4's checks (TASK-M3-33)
- Escape re-validation: precision, recall and the tau gap (TASK-M3-34)
- The escape label live by default (the selected rule's label at the playhead, free to change as the march goes on),
  stopping at the first label an option (`stop_on_escape`, off by default, on the sim key); every escape rule re-scored
  at playheads 5 to 200 in both modes, the escaping body counted, on wider cases (periodic orbits, a stable triple, a
  positive-energy slice); the default rule picked from those numbers (TASK-M3-80)
- The patchwork regression and the stop_on_escape images (TASK-M3-35)
- Cross-implementation checks: BodyPlane bit-for-bit and the change-10 re-run (TASK-M3-36)
- Cross-chart consistency: the same state through the shape sphere and the latent chart gives the same z, payload
  and outcome (TASK-M3-37)
- The shape sphere's mirror test, its runs: the run from Π·x the run mirrored, bitwise, fates equal and L_z and
  the frame's winding opposite across pixel pairs on a named non-chaotic fixture, and the frame's winding defined
  (TASK-M3-38)
- Every stepper × regularisation pair: its exact composition, the measured pair table and its warnings (TASK-M3-39)
- The fixed sync quantum: one grid of physical time, the march stopping only on it, live, catch-up and re-boot
  bitwise (TASK-M3-40)
- The regularised integration floor: the step budget as a rate, undetermined on exhaustion, the counted signals
  and the two energies' reading (TASK-M3-41)
- The FTLE field's chart independence (TASK-M3-69)
- LogH, Heggie's and logH's seam, and the visible re-registration count (TASK-M3-75)
- Heggie's landing-order check: the figure-eight convergence order under R-1021's criterion (TASK-M3-79)
- The regularised FTLE shadow's joint march on the one loop: Heggie × RK4 first, then one regulariser at a time
  (TASK-M3-74)
- Inspector window and pane 1: the editable IC on the physical canvas (05_inspectors.png) (TASK-M8-14)
- Inspector pane 2: the canonical representative, the gauge buttons, the round-trip ghost, the JS oracle
  (TASK-M8-15)
- Inspector pane 3, the one timeline, and the readouts (TASK-M8-16)
- Inspector: Create & locate, degeneracy routing, and the honest CPU / GPU comparison (TASK-M8-17)
- The Precision ring's state-in entry, `computeICState(state, simKey)`, beside `computeIC`, and the frame the
  constructor integrates (TASK-M8-83)
- Saving an IC: the `principia.ic/1` record, copy, paste, Save IC… and Open IC…, and the twin on reopening
  (TASK-M8-84)
- Marks in `Lines` and the trajectory CSV: a marked IC travelling with the view, and Export trajectory… with its
  bodies labelled 1-based (TASK-M8-132)

## C4 — GPU

The same field from the GPU kernel, agreeing with the CPU structurally and with itself exactly on one device, at
interactive speed. The GPU
only integrates the starting systems the CPU hands it.

- The shared kernel compiled to f32 SPIR-V and WGSL, under the compile-discipline lint (TASK-M4-01)
- The native in-process wgpu parity harness: GPU stepOnce and decodeOnly on shared states (TASK-M4-02)
- Tier L: branch decisions on identical inputs, at the enumerated branch inputs, compared across backends and reported (TASK-M4-03)
- Tier B and Tier N: integer fields exact, continuous values within measured native-wgpu tolerances (TASK-M4-04)
- Flat-grid compute: in-kernel decode from chart uniforms, one workgroup per quad, an in-place march (TASK-M4-05)
- The baked compute variants: regularisation × stepper × FTLE, each its own precompiled module loaded on first use, every pair on the GPU, with copy_index a uniform (TASK-M4-06)
- The sim key, the render key and resolve() (TASK-M4-08). Built, with the compute math mode on the sim key; the app's
  frame still calls the planner and the colour pass itself, and moves onto `resolve()` with the frame loop.
- Bounded dispatch: marches chunked at landings that return before a watchdog (TASK-M4-09)
- The frame loop over the flat grid, advancing whole landings (TASK-M4-10). Superseded in form: the figure follows
  the playhead on the quadtree, each quad job marched to the playhead's landing (TASK-M8-90); the flat grid is no
  longer the app's picture, so the tasks that waited on this one build on that
- Checkerboard march: a per-pixel phase mask over whole sample bundles (TASK-M4-11)
- Checkerboard self-erasing: catch-up at rest, the three-state control and export force-off (TASK-M4-12)
- FTLE on the GPU: the f32 shadow form and the horizon map (TASK-M4-13)
- Seam cross-check views on GPU payloads, and the live steps-per-interval heatmap (TASK-M4-14). Built: the views are
  locked Debug stains, `validation::cross_checks` follows every landing of a kept march on the CPU and on a device, and
  `gate cross-check-tolerances` holds the two tolerances. The heatmap hatches under the checkerboard, where no
  interval is counted, and counting stops each quad's first march to a landing once at the one
  before, a readback not yet measured on a GPU; the winding view does not check the phase against the current shape's
  longitude, the word view cannot see a length out by leading `a`s, and the diffusion view sees only a co-moment no fit
  can reach: the marched checks hold the phase, the accumulators, and every word empty at landing 0
- The closure field on the Config α×β z_q = 0 plane: free-fall orbits light up (TASK-M4-15)
- The pixel inspector's engine side: f64 trace, f32 GPU trace and the divergence overlay (TASK-M4-16). Built
  (`engine::inspector::traces`, `cargo xtask gate f32-horizon`); the horizon is measured on the CPU's lanes and lavapipe,
  not yet on Metal or DX12, and the Inspector window does not call it yet
- The uniform-grid survey: CPU↔GPU aggregate agreement, and the prebake path (TASK-M4-17). `engine::prebake` marches
  uniform quads to one time and stitches them; `gate survey-statistic --measure` sets the sampling noise and
  `gate aggregate-survey --run` reports the GPU against the CPU within it, nightly
- The permanent parity suite in CI: the three-arm test, Tier N, Tier S and the label-flip report (TASK-M4-18).
  `validation::parity` holds the scenes, each marked regular or chaotic by measurement; the GPU shards hold the regular
  ones on every kernel change; `gate label-flip-report --run` reports a backend, `--compare` two, and `parity-metal` does
  both on Metal, never required
- First kernel benchmarks: the march's bottleneck, N = 8 vs 16, and one quad thread-count constant (TASK-M4-19)
- Compute fast-math on against off: the march's speed, and the differences measured and reported (TASK-M4-20)
- Link parameters on the GPU: the uniform, bitwise today's at the defaults, and a parameter change that moves only
  the masses it should (TASK-M4-21). Needed only once the decode runs on the GPU: today the field decodes on the CPU
  with the key's links and parameters, and the GPU marches those starts
- The kernel cross-backend check: the same IC set marched on NVIDIA Vulkan, Metal, lavapipe and CPU f32, labels
  and branch-sensitive results compared per backend pair (TASK-M4-28)
- Written forms for `E_rel` and `|Δn̂|` that use no driver division or `√` in the decision (TASK-M4-29)
- The header records "Off" only for drivers measured, otherwise wgpu's path with "driver unverified" (TASK-M4-30)
- Near-tie golden cases held only on CI's backends, elsewhere reported (TASK-M4-31)
- V1's decode time on the GPU; no baked chart pairs and no axis cap (TASK-M4-33)
- Region D on the GPU: the third-body chart's decode entry, its lowering row and its GPU reference (TASK-M4-34)
- Per-backend accuracy of cos near π/2 against f64 (TASK-M4-38)
- The render pipelines' loops on Metal and DX12 as WGSL runs them: the decode, project and encode WGSL's continuing
  blocks pinned before naga's MSL and HLSL writers, as the compute pipelines' are (TASK-M4-39)
- The one march (`docs/design/principia_one_march.md`): today's march pinned for every pair at f32 and f64, the frames
  harness and the GPU's code-size and dispatch-size measurements (TASK-M4-40)
- Runtime `Δ_sync` and `η` at the kernel level, and the reference quantum `Δ_ref` (TASK-M4-41)
- The regulariser skeleton and the one loop in the kernel: none in M blocks, landings, consumers, the interval cap
  with its forced landing, event ticks, the co-march hook; no `Resume`, `advance_work` or `march_on_work` (TASK-M4-42)
- One GPU entry per pair module on the loop, compaction through an index buffer, the settled check on the GPU, and
  the hot/cold decision after the stripped-kernel experiment (TASK-M4-43)
- Every caller on the loop: the field, `Direct`'s callers and the validation sites (TASK-M4-44)
- `Δ_sync` as a setting: uniforms, sim key, cache key, ledger and GUI, with the schema bump (TASK-M4-45)
- The regularisation matrix: per-pair defaults measured across each pair's controls (TASK-M4-46)
- GPU against CPU structurally: three arms (GPU f32, CPU f32, CPU f64) on one grid, the regular mask, the histogram and
  boundary placement blocking, the flip rate reported (TASK-M4-47)
- The GPU math mode: fused and reassociated, NaN and infinity honoured; no cross-backend bit-identical branch inputs
  and no Vulkan division rewrite on the default path (TASK-M4-48)
- The quad cache key carries the adapter, driver and module identity (TASK-M4-49)
- The precision ladder over `Real`: GPU emulated double, CPU arbitrary precision for long horizons and `prin batch`
  cluster runs (TASK-M4-50)

## C5 — Quads and caching

Quads, the scheduler and the cache: pan and zoom reuse computed squares, each square travelling with its forward
table.

- Quality tiers and the one settings struct (TASK-M5-02). The device check and the CPU tier are built: `gui::device::check`
  maps adapter facts (none, a software renderer, a storage binding too small for the largest quad, or capable) to
  `engine::contract::quality::DeviceTier`, and on the CPU tier the app shows one prompt (what was found, that it computes
  on the CPU, OK) before its first compute, native and in the browser alike. The field is computed on the CPU in every
  tier until the GPU backend is wired in; there the tier decides the default of a manual CPU/GPU switch, which warns that
  the CPU may be slower and recomputes from the initial conditions. Not built: the six named tiers, their presets and
  the rest of `QualitySettings`
- Quad addresses in the slice plane's frame (the per-slice quadtree) (TASK-M5-03). The address, its rectangle, its
  texel mappings, parent and children across signed levels, the grid of cells covering a view at one level and the
  choice of level from the view's size on screen are built (the vertical slice); the per-quad refinement is not
- The quad request: the quad, its sim key, its cache key and the planner's flags (TASK-M5-04). Built, with the sample
  positions of the CPU backend (the quad's window; texel centres); the per-quad uniforms are not
- Chart-domain quad skip and the label of skipped pixels (TASK-M5-05). Built: the march's worker asks the chart's
  `validate` about each quad copy, and labels one wholly outside the domain without asking the backend. The planner does
  not ask, because labelling a quad takes milliseconds and the planner runs on the frame's thread
- Sim key, render key, cache identity and the payload compatibility signature (TASK-M5-06). Built
  (`engine::contract::keys`).
- Payload store: the per-copy index map, chunk sharding, SimState and word in lockstep (TASK-M5-07)
- The current-state cache: lookup, resume points, preview vs refined, no history (TASK-M5-08)
- Eviction: cost-weighted LRU with t_cached, and the pinned classes (TASK-M5-09). Built for the quad cache: each
  quad's cost is its march's time from `t = 0`, ages out when unused, and the view's quads and its baseline chain are
  pinned; the backdrop's and a Sequence preview's pins wait for those features
- Memory estimator: payload, word buffer and render targets (TASK-M5-10). Built as
  `engine::memory::estimate`; the budgets call it, the tier controller does not yet
- Memory budgets, the hard cap and continuous pressure (TASK-M5-11). Built (`engine::memory::{budget, pressure,
  device}`): the quads and the kept marches share a cap of half the memory the device has free, read once a second, and
  a tier that does not fit runs with fewer copies, then with a smaller `N`, said in the Run window. Past nine tenths of the cache's share the
  tree stops growing; at the cap quads are let go down to eight tenths. A browser reports no free memory: the page takes
  half what `navigator.deviceMemory` says the machine has, else 1 GiB. The render targets are counted in the fit and not capped
- Blast radius: what each knob invalidates, and r_coll on the sim key (TASK-M5-12). Built (`engine::contract::invalidate`,
  read off the keys; the Run window sends `r_coll`). The warning beside each setting (TASK-M8-03) is not
- Navigation as chart-uniform edits: in-plane re-addressing and new identities (TASK-M5-13). Built
  (`engine::contract::keys::anchor`: one rule for the frame quads are addressed on). On a curved chart the window's pan and
  zoom still move the latent plane, which the chart does not read, and not `chart.window`: the axis labels, landmarks and
  symmetry overlay read the window and do not follow. A slice below the f64 rounding of a panned centre (5% of the view at
  2⁴⁰ zoom) passes for a pan
- The quad source seam: submit, poll and cancel by job; a source never blocks, the browser's read is `Poll::Pending`,
  and the planner holds the in-flight limit (TASK-M5-14). The seam, the real march on worker threads and on the calling thread (several jobs in flight, each cancelled by
  its own id, `engine::quadtree::march`), the stand-in source, the GPU's positional readback, polled so that it never holds the
  frame (`engine::dispatch::readback`), its bound on quads at once (`gpu_jobs_in_flight`, to be confirmed on a real GPU
  with `engine/examples/gpu_in_flight.rs`), the planner's word on which quads the view has left (`planner::superseded`)
  and the measurement path (`engine::dispatch::measure`, a uniform grid with every sample, the outcome shares in the
  Measure window) are built; the browser's GPU source is not: its page marches on the CPU
- Baseline-first tier and display-only ancestor fallback (TASK-M5-15). The ancestor fallback is built as a draw list
  (a missing cell is drawn from its finest held ancestor, marked stale); the baseline-first tier is not
- Ensemble copies: Halton offsets and copies as scheduler leaves (TASK-M5-16)
- Resolve stage: outcome and validity reductions, and Undetermined quads (TASK-M5-17)
- Resolve stage: ensemble spread, error_ratio and the co-computations. The CPU resolve is built
  (`engine::quadtree::resolve`); the GPU's is the kernel's Rust, a `no_std` footprint the CPU resolve calls, filling
  `survey::resolve_quad`, never hand-written WGSL
- Roundtrip_error and the per-footprint temporal accumulators (TASK-M5-19)
- SSAA colour resolve: colour per sample, average last, no interpolation (TASK-M5-20)
- Frame loop: the live set, off-loop catch-up and atomic promotion (TASK-M5-21). Superseded in form: the quadtree's
  playhead march is the frame loop (TASK-M8-90), its live set the view's quads and its promotion the picture moving to
  the playhead's landing once every quad is there; what is left is the off-loop catch-up, and the tasks that waited on
  this one build on TASK-M8-90
- Transport: pause, restart, loop and the playhead clock (TASK-M5-22). Built: play moves whole landings
  (`engine::frame::transport`), waits at each for the figure to refine, a quarter of a second at most; loop restarts at `T` or when every visible sample has latched. A view refined on the
  CPU does not come within the wait, so there play shows the cover; the off-loop catch-up is what is left (TASK-M5-21)
- Checkerboard in the frame loop: live set only, render resolution, three-state control, landings-per-frame ceiling (TASK-M5-23)
- Loop hygiene: never wait, the planner's per-frame submit budget and its focus stop, background priority,
  backgrounding (TASK-M5-24). The per-frame budget and the in-flight limit are built; the rest is not
- The two-regime scheduler: in-motion coarse cover, debounce and the backdrop reference (TASK-M5-25). The gesture, the debounce, the coarse cover and the prefetch are built (`engine::quadtree::motion`); the backdrop reference is not
- Compositor: the stale backdrop, blur as the one signal, never blank (TASK-M5-26). Built for a plane change:
  the picture left stays up blurred, in its own texels, until the new plane's first quads land. The backdrop under a
  half-covered new plane, its pins and the blur's calibrated radius are not
- No compile on the gesture path: the variant set as built, loaded on first use, and a lint that fails if a gesture handler reaches pipeline creation (TASK-M5-27)
- The frame record, percentiles and the bounded telemetry file (TASK-M5-28). Built: the record with its substep
  histogram, the bounded file, `prin profile report`, the `deep_zoom_03` scenario and the overhead bench. Left: the
  app's own loop filling the record and the Profiler window drawing it, and the GPU's `d_min` and substep counts with
  their asynchronous readback
- Tier 3 quad debug shaders and the quad-state transition table (TASK-M5-29). Built: the quad debug views as lines of
  the line engine's overlay pass, one Debug-group toggle each (quad lines, with in flight as the Computing border colour;
  texel grid; quad address and level; queue rank; cancelled quads; cache state), and the table of moves a quad makes
  between the planner and the cache (`engine::quadtree::state`, held to scripted camera paths by a test in `engine::quadtree`).
  The stain graph has no boundary-lines node and no `boundaries/*` presets. The five frag/debug views `s_state`,
  `s_depth`, `s_cache_age`, `s_priority` and `s_ancestor_gap` stay stain data views: each fills a quad's pixels with a
  colour from the quad's metadata, which a line engine cannot do; the same facts are labels in the overlay, so the
  overlays are the way to read them per quad and the shaders the way to see them as a field. Not built: the per-quad
  metadata buffer behind those views, the visible-set and locked overlays, and the refinable and terminal states (M6)
- A lint holds readbacks to an allow-list: reductions and the live snapshot, captures, and the pulls the user asks for as they land (TASK-M5-30)
- The uniform echo view (TASK-M5-31). Built: `debug/checks/uniform_echo`, each uniform of the march, the `N_sub`
  thresholds and the read side as its bits, red where the device holds another value than the CPU sent; the legend
  gives the values
- The quadtree past the square: roots tiling the plane, canonical addresses, neighbours across seams, poles and
  folds, scheduling by the union of images, the statistics unchanged (TASK-M8-56)
- Deep zoom in repeats and far from the root, and seams between images with a shared edge (TASK-M8-57)

## C6 — Adaptive refinement and deep zoom

Refinement where the picture needs it, and zoom down to the f32 floor, where a quad stops.

- The refinement decision and the quad lifecycle: terminal vs refinable (TASK-M6-01)
- The split gate: the screen floor, the sliding MAX_REL_DEPTH and the motion refinement floor (TASK-M6-02)
- Policy::Tolerance's split rule: `tau` on `ensemble_spread`, nothing splitting at E = 0; no latch in the first build,
  the latch later work, measured in step 6 (TASK-M6-03)
- The stop rule: alpha_area over two levels, neighbour agreement, and the R-42 fixes (TASK-M6-04)
- Error_ratio as the trust flag, and the refinement gate / integrator tolerance pair (TASK-M6-05). The flag and its
  third scale are built (an untrusted block floors only where both spans agree); the threshold's calibration and the
  gate / tolerance pair sweep are not
- Merging under a live playhead: coarsening, resident count and merge memory (TASK-M6-06)
- The linearised decoder: x₀ and J_D in f64 on the CPU, x₀ + J_D·δ expanded on the CPU in f64 and narrowed once
  (TASK-M6-07). Built, J_D by the chart's exact slopes and a morph's by differences checked against its exact decode. A
  tilt, a linear axis mapping and a curved chart under other links have no patch and are decoded exactly
- The decoder switchover and AT_F32_FLOOR (TASK-M6-08). Built. From level 20 (`DEEP_ZOOM_SWITCH_LEVEL`, counted with the
  length of the plane's directions) `field::Marcher` takes a sample's start from the quad's patch where the patch's bound
  shows it is the exact decode's bit for bit, and decodes it otherwise (gate `patch-admission`). So the switch moves no
  pixel, opens no seam, needs no `DECODE_MODE` on the GPU, no uniform and no collapse to trigger it, and one start
  serves the CPU's march, the GPU's, a hovered trace and the inspector. The decode is f64 on either route, so a patch
  buys time and no sharpness. A quad stops as `F32Floor` once at least half the neighbouring starts along every axis are
  equal in f32 (`engine::deep::floor`): a band, flat along one axis, goes on; and the view's own cover is drawn from
  the quads that stopped, not from quads under them. Sharper than that needs an f64 march, not planned here
- The per-quad measure weight |det J_D| and the quantitative-claims path (TASK-M6-09)
- The integration floor: quads the integrator does not resolve stop refining, flagged floor-limited (TASK-M6-10).
  Built: a block stops as `IntegrationFloor` where most of its unresolved footprints have a copy at the separation
  floor and a drift-suspect copy, in it and its parent's box; it never fires on the two measured views
  (`adaptive_measure integration`), and under default settings all but cannot: Heggie's floor (1e-37 in f32) needs a
  near-exactly collisional orbit, which the regularisation removes. The calibration traces on near-collision fixtures and regularisation off are not
  built.
- The 2:1 balance: `BalanceForced` splits a Keep, Seam or Floor leaf two levels coarser than a neighbour, counted in the
  quad lines' readout
- Quad priority: P_quad, the pointer-centred P_focus and foveation as a Run window option. Built in the
  planner, ordering the quads the view wants and cancelling the jobs nothing wants, through the persistent frontier;
  quad-relative relevance and baseline-first are not
- The frontier margin derived from the refill rate, benchmarked against a widened margin. The planner
  ranks the margin's quads after the visible ones; the margin is measured (`adaptive_measure frontier`), not yet derived
- Symbolic spread S_word: the word-reduction diagnostic and its measurement (TASK-M6-14)
- QualitySettings on three axes, the tiers, and the preset selector (TASK-M6-15)
- Auto: device characterisation — limits, probe, info, solve and the tier inversion (TASK-M6-16)
- The arbiter: one writer, the throughput model, the ladder and the lever order (TASK-M6-17)
- The arbiter's timescales: motion offset, change under cover, hysteresis, sensors and persistence (TASK-M6-18)
- The sea_fraction(eps) estimator (TASK-M6-19). Built and measured (`engine::quadtree::sea`); the tier inversion that
  reads it is not
- Refinement reporting: per-chart reports, weighted stop breakdowns, the binding axis, dp/u (TASK-M6-20)
- The event-driven precision warning: DECODE_SWITCHOVER and AT_F32_FLOOR in the snapshot (TASK-M6-21)
- Quality in the GUI: the arbiter overlay and the arbiter's writes (TASK-M6-22). The Run window's selector and Custom
  fields are built, and the tier's E drives the quadtree's copies
- The first refine milestone's measurements: depth past level 6, tau, merging under motion, zoom regression
  (TASK-M6-23)
- The GUI track: RQ-340 ruled — Tip as sheet the default, Lean each axis an option, over the pole, the compass
  drawing the active map, the readout's lines (TASK-M6-48)
- The GUI track: Save view as chart on the mock — the button and View entry, the Saved group, provenance, one undo
  entry, the oblique latent chart reopened bitwise (TASK-M6-49)
- The GUI track: the Decoder window on the mock, its rows, staged Apply, live previews through the engine's link
  evaluator, the Chart section's Links row, and the decoder badge (TASK-M6-50)
- The GUI track: a latent view saved at a tilt, tilted again in the orthonormal frame of its projected targets,
  the stored pair kept (TASK-M6-51)
- Where precision runs out: four runs of the clicked point, the chord's two marks, the trust line, and nothing
  changed in the atlas (TASK-M8-76)

## C7 — Colour

The stain graph, colour composition, legends, traces and contours on the real field, and the print stage.
Built-in and custom stain nodes are made and shown one way: `docs/design/principia_node_sdk.md` gives the order, and
where it differs from an older task below, it stands.

- Site-blend: kernels, blend space, swatches, static site sets and the vMF engine (TASK-M7-06)
- The seamless LUT sphere and analytic Cubehelix (TASK-M7-07): one node, its map chosen in the inspector; Twilight is
  not offered, because no licence for its table is stated that the repository takes
- ScalarField sources, derived operators and the physics site generators (TASK-M7-09)
- Combinators and the physics blobs (blob blend), as combiner and map modes of the graph (TASK-M7-10)
- A node's own source describes it: name, group, glyph and controls, the same for built-in and custom (TASK-M7-76)
- One registry of stain nodes: every shipped source named by its id, the second table gone (TASK-M7-83)
- The stain editor draws every node from its description: titles, glyphs, controls and choices, no special cases
  (TASK-M7-77)
- Stain keys by code: a shipped node's id cannot change under a stain you saved (TASK-M7-84)
- Your shaders: a folder the app reads, their ids and versions, and update (TASK-M7-80)
- Custom per-node WGSL: async compile, last-valid fallback, errors in the console and revert to generated (TASK-M7-14)
- What can change the picture, proved from the shader: dead controls, inputs, fields and nodes dropped (TASK-M7-89)
- Richer node parameters: gradients, lists, lookup tables, field inputs and how controls relate (TASK-M7-78)
- What a node needs, read from its source, and the standard treatment of invalid pixels (TASK-M7-79)
- Field sources as one shipped node with a field parameter (TASK-M7-85)
- Field ramps as one shipped node: field, gradient, curve, polarity and range as parameters (TASK-M7-86)
- The outcome palette read from its own source by the legend, the CPU image and the editor (TASK-M7-87)
- Other people's shaders: import, allowed before they run, loops bounded, a lost GPU recovered (TASK-M7-81)
- The node author's guide, generated from the grammar, and `prin node check` (TASK-M7-82)
- A shader opens as a graph: code edits inside a node come back as that node (TASK-M7-90)
- Shaders that are not nodes: one box, run through an adapter, the instrument's guarantees kept (TASK-M7-91)
- One description per readable field, read by the shaders, the node system and the window alike (TASK-M7-92)
- Stain graph: one typed general graph (fields, colours, values; source, map, combiner, constant, math, reroute, one OUT), the stain WGSL library with CPU twins, every preset rebuilt, post nodes gone (TASK-M7-93)
- The built-ins prove the path: the app run with its shipped nodes as a user's folder, and the lint that keeps it so
  (TASK-M7-88)
- The render key and render freedom (TASK-M7-15)
- The bake tier: the equirect texture for pure-f(n̂) occupants, and the sphere widget (TASK-M7-16)
- The preset library: presets as whole graphs, debug views as locked presets (TASK-M7-17)
- The §7.1 map presets and their golden-image suite (TASK-M7-18)

**The stain editor, redesigned.** Requirements: `docs/gui/design/stain_editor.md`; the interactive prototype
`docs/gui/design/stain_editor_prototype.html` (screenshot `stain_editor.png`) answers wherever the requirements are
silent. The editor is a typed general graph, not colour × brightness. Five stages, one PR each, each leaving the app
working and its stain editor on the real engine; each deletes what it replaces and keeps no old editor, format or saved
stain. Overlays are not in the stain: they are the app's one Overlays menu's (Overlays ▾ task below).

- **The graph model and engine.** A typed general graph (source, map with modes, combiner, constant, maths, reroute, the
  one OUT) replaces Source, Colour, Brightness, Combiner, Post and Out in `engine::contract::stain::graph` and the
  assembler; the new WGSL library functions, each with a CPU twin; every shipped shader, preset, palette, ramp and
  field given a home in the new kinds (`stain_editor.md` §4e is the list). The fixed-slot layout and the backbone rules
  are deleted; Stain mode keeps working because the existing canvas already draws any node from its description, so it
  draws the new kinds with the generic node box and inspector until the next stage (TASK-C7-01)
- **The editor core.** The canvas, nodes with inline editors, the one searchable popup (pictograms, synonyms, typo
  tolerance, did-you-mean), the add menu, drag off a pin, the inspector, preview on demand, the status line and console
  in place of the Problems pane, and the Graph | Pipeline WGSL toggle with per-node "Edit WGSL…" in place of the Node
  WGSL tab (TASK-C7-02)
- **Structure.** Selection by click, box and Shift, copy, paste and duplicate, delete, reroutes, comments and collapse,
  each saved with the stain and undone with it (TASK-C7-03)
- **Structure, the rest.** Circuit routing and Tidy, groups, parameters and the Parameters panel, align and snap, the
  knife, alt-drag, F to connect, and the minimap (TASK-C7-06)
- **Help.** Quick fixes, Show A by B, suggested next nodes, locked presets that fork, what a node needs, dimmed controls
  with their reasons, Import and Export, and Your shaders (TASK-C7-04)
- **Around the image.** The legend (the legend task below, built to the requirements' legend section), colour checks off
  by default, parameters that follow the playhead, parameter sets, and version history with thumbnails (TASK-C7-05)
- The seam-free guarantee and the two rotations (TASK-M7-19)
- The display chain: Print graph → display scale → gamut clamp → colour-vision simulation → screen, the line
  passes either side (TASK-M7-21)
- The Display window: display settings outside the pipeline, CVD on every surface (TASK-M7-25)
- The print stage: the Print graph's executor in style's place, Plain the bitwise identity, measurement blind to
  it, debug views bypassing it, goldens under Plain (TASK-M7-26)
- Image embedding: what travels — the contract-named payload and the build-hash refusal (TASK-M7-31)
- Image embedding in PNG export: defaults, the tEXt chunk, capacity and the resolution round trip (TASK-M7-32)
- Pipeline precompile at startup and the render-target counts (TASK-M7-33)
- Image embedding: the hybrid variant re-measured on real rendered figures, and §5's ~8 % reconciled (TASK-M7-34)
- The Chazy classifier: the rule, the Fewbody reference, the ten fixtures and the I_max latch (TASK-M7-35)
- The Chazy fields: chazy_final, chazy_status, chazy_structure, chazy_q, chazy_escaper and chazy_qk, the escape
  freeze, and the energy certificates (TASK-M7-36)
- The Chazy flat stains: the seven-class default, four families, Okabe–Ito, the status map, the filter, the ranks
  and palette separation (TASK-M7-37)
- The Chazy energy-channel stains: seven classes × energy, structure × energy, and B's hue (TASK-M7-38)
- Chazy parity: the f32 against f64 label disagreement, measured and reported (TASK-M7-39)
- The Chazy time views: when it was decided, and what just changed (TASK-M7-40)
- The Chazy one-body stains: the body lens, its energy form, the escaper map, the mass-rank views and their tie
  fallback (TASK-M7-41)
- The line engine: its overlay pass, data model and styles, polylines with dashes by arc length, smart ink and
  labels (TASK-M7-42)
- Contours: the expression's variables and totality, evaluation on the decode, levels, marching squares, and
  energy contours that follow the active mapping (TASK-M7-43). Built: all of these in the app's window, and in the
  engine a blend frame's lines from both its ends. Not built: the patch past a one-cell decoder switch, blend
  frames in the window, the further playhead fields (TASK-M8-51), and the evaluation-pass budget, which the CPU
  route misses at half and quarter grids and is still to be timed on the Mac
- The embedding's tiers: the tier table, the drop from the bottom and never below physics, the colour flag and
  layout version 4, the report, and capacity re-measured (TASK-M7-44). Tier 2 is split by the measurement: the stain
  above what is drawn over it, a flag each
- The decoder's identity per link: each recorded link's own entry hash, refusing exactly the changed link
  (TASK-M7-45)
- Chart position: the source, its projection onto each target's quotient, the four results, the edge clamp, the
  colour frame and the t = 0 identity (TASK-M7-47). Built: the source and its result node, the production stain
  "Chart position", targets the view's own chart (latent, (L_z, E), mass simplex) and the shape sphere, the edge clamp
  with its side, "No value", after its end, the chart and View frames, the mirror-identified view, the lint's
  exception; not built: "past a bounded edge" (no app chart has a curve axis), the (L_z, K) target in the app (no
  such held chart), and the per-outcome palette after its end, which is the colour slot's (TASK-M7-48)
- Chart position's colour: the bases (Gradient with the Torus, Site blend, Palette), the layers and the brightness
  occupants, and the calibrations (TASK-M7-48). Built: the slot in the colour node, its three layer slots mixed in
  OKLab in the node itself (no combinator nodes), the field in chart units, the calibrations provisional until M7, the
  legend's base, bar, Torus period and results keys; not built: the brightness occupants in the app (Displacement and
  Left its starting tile need the t = 0 point, which no stain input carries; their CPU twins are built), the cylinder
  in the shader (no app chart reaches it), and the per-outcome palette after its end
- Chart position's Picture base, the fade off the slice and the ensemble's nominal copy, and the wrap mode named in the legend's readout (TASK-M7-49)
- Replace-L's keep in gamut option: a colour out of gamut brought to the gamut's edge at its own lightness and hue, a
  colour in gamut left bit for bit, off by default (TASK-M7-50)
- The one projection: each target chart's projection, the leaving rule on main's clamped encode and a curve axis's
  nearest point, one Rust source for Chart position and the trace (TASK-M7-52)
- The schema version hashes only the layout and kernel columns; a ledger scale edit re-styles with zero recompute
  (TASK-M7-53)
- Print graph determinism, units and stability: seeded streams, `ref_px` / `device_px` / `fraction`, the screen-
  anchored sheet and `boil`, with the §11 harnesses 3, 4 and 5 (TASK-M7-55)
- Print graph port, Analyse and Generate: 5 node types, each with its lab golden (TASK-M7-56)
- Print graph port, Adjust & combine: 13 node types and one preset, each with its lab golden (TASK-M7-57)
- Print graph port, Paint: 15 node types and 26 presets, each with its lab golden (TASK-M7-58)
- Print graph port, Print: 9 node types and 11 presets, each with its lab golden (TASK-M7-59)
- Print graph port, Screen: 10 node types and 31 presets, each with its lab golden (TASK-M7-60)
- Print graph port, Craft: 11 node types and 16 presets, each with its lab golden (TASK-M7-61)
- Print graph port, Photographic: 5 node types and 9 presets, each with its lab golden (TASK-M7-62)
- Print graph port, Machines: 2 node types and 5 presets, each with its lab golden (TASK-M7-63)
- Print graph port, Slots: the six slot nodes and the slot chain template; Palette on the finished colour; screen
  media and Viewing; the sheet, never the marks, on a pixel that is not a system (TASK-M7-64)
- R-130's eight styles as the Print graph's Poster family: their definitions in the design doc, any node they
  need, and their goldens (TASK-M7-65)
- Print graph field inputs: the `field` node, the stain's window, absent fields, and the four "Driven by the data"
  presets on their real fields (TASK-M7-66)
- `through_medium` in the line renderer: two passes with complementary filters, the sets drawn through before the
  Print graph, smart ink reading each pass's figure (TASK-M7-67)
- Print graph cost classes measured: every node at 1024² on the reference machine, classed from the numbers, and
  each reduced node's factor (TASK-M7-68)
- `device_px` and the screen-anchored sheet in a second pass at screen resolution, at every render_scale and at
  export (TASK-M7-69)
- Base px: every mark length of the line system and the Print graph in one unit, scaled by `output_width /
  base_width`, labels placed at base size, `RenderState.base_width` (TASK-M7-70)
- Contours of any registered primitive (TASK-M7-72). Built, switched on in Overlays ▾
- The figure's lines kept in a GPU buffer, sent again only when they change (TASK-M7-94). Built
- The five table debug views (TASK-M7-73)
- The fragment table route: the GPU side of the backwards table, for Chart position and the presets (TASK-M7-74)
- The escape-rule agreement view: how many escape rules agree on each pixel's outcome, and which one disagrees
  (TASK-M7-75)
- Legend generated by evaluating the stain (06_legend.png); the stain editor shows this one legend under its preview,
  built to the requirements' legend section, and no second copy is planned (TASK-M8-22)
- Display window: the last stages (04_windows.png) (TASK-M8-23)
- The Chazy legends: the playhead in the title, B's label, the status legend's full names, the one-body legends
  and the three-body panels (TASK-M8-45)
- On the real engine: View › Debug view and its counts, the decoder-bug warning for the gallery charts, the mass
  simplex's background and hatch at the same pixels, and F3's Fit mode (TASK-M8-46)
- Traces on the line system: the hover, pinned and kept traces drawn by §8, shared with the orbit viewer
  (TASK-M8-49)
- Overlays ▾'s lines groups, its editors, the axes and presets, Grid, t_end and class edges out of Overlays, and lines in the
  exported view state (TASK-M8-50)
- The line system's open questions as R-509 rules them: the stain's expression syntax and the ledger's fields, the
  trace fade's proxy, trace labels winning, Screen contour the default (TASK-M8-51)
- The trace fade's general off-plane distance in the pulled-back mass metric (TASK-M8-54)
- The trace's markers and icon sets, its defaults, syzygies, off-screen pins, repeats, not-a-system handling and
  computeIC's guards; where a trace can leave, mixed axes, playback and the time ramp (TASK-M8-58)
- Display › Print, the Print panel: Plain / Print, the slots with live thumbnails and their settings, Boil, the
  111-preset gallery in 12 families, Edit graph…, Reset; and each line set's "Through the medium" (TASK-M8-68)
- The Print graph editor: the Stain's node editor reused on the slots' graph, typed wire refusal, positions in
  `ViewUI`, unstable nodes marked, and custom WGSL nodes (TASK-M8-69)
- The instrument stays honest in the GUI: the "Print: …" badge in the header strip, Styled / Plain export
  defaulting to Plain, and every readout blind to the print (TASK-M8-70)
- Print graph provenance and round trip: `RenderState.print` by value in every destination, tiers 2 and 3, the
  custom node dropped and badged, and keyframes (TASK-M8-71)
- Degrade while moving: per-node motion policies, settle, the playhead not motion, and the print stage in the
  frame record (`stage_ms.post`, `post_level`, schema v2) (TASK-M8-72)
- The print stage's budget: excluded from the Auto rung solve, the post level the arbiter's motion-regime lever
  under Auto only, the budget's definition and the print share (TASK-M8-73)
- The Display window on the real engine: the last stages (TASK-M8-94)

## C8 — The whole app

Everything else the instrument does: the state contract, inspector, Listen, run and display windows, export and
sequences, measurement and research tools, the browser build and the release checks.

- The state contract: SimConfig / RenderState / ViewUI, provenance serialisation and the GUI-sized snapshot
  (TASK-M8-01)
- Headless drive: the engine from a JSON state file, and the native headless survey (TASK-M8-02)
- Undo in the contract: the shared SetField history, coalescing, and per-field blast-radius metadata (TASK-M8-03)
- The gui crate and its firewall: F3 layer, crate-graph wall, and the GUI string lints (TASK-M8-04)
- Explore shell: top bar, footer, theme, and the figure left uncovered (01_main.png) (TASK-M8-05)
- Overlays ▾: the one menu for quad lines, boundaries, contours, pins and the diagnostics (its Debug group), all drawn
  by the overlay pass above the stain's image, never graph nodes; their tiers, the Tier-3 buffer and quad drill-down
  (TASK-M8-08)
- Listen, 1: the signal, spectrum, pitch, windows, channels and loudness from the one computeIC integration, with
  the audio out (TASK-M8-12)
- Keyboard scopes, global and in-scope keys, focus ring and breadcrumb (07_keyboard.png) (TASK-M8-13). Built, and
  checked on the real engine: every key row in both modes, held keys at the GUI's own rate, K at the view's centre with
  the pointer off the figure, and the `?` sheet taking every key
- Run window: integration, escape and refinement settings under their contract names (04_windows.png) (TASK-M8-24)
- Quality warnings (Green / Yellow / Red), per-choice suppression, and the target-utilisation ceiling (TASK-M8-25)
- Telemetry: the full calibration record, binding resource, throttling inference, passive mode (TASK-M8-26)
- Console: the footer opened, on the telemetry stream (12_console.png) (TASK-M8-27)
- Profiler window, leak detector, precomputed summaries and `prin profile query --live` (04_windows.png)
  (TASK-M8-28)
- Profiler › Run benchmark…: the dialog, the run, the results sheet and Apply suggested tier, and the first-launch
  Quick prompt (TASK-C8-02)
- Failing gracefully: no-GPU fallback, device loss, and every degradation shown and logged (TASK-M8-29)
- Export: the frame loop in blocking mode, as a background job (TASK-M8-30)
- Keyframes, the export planner and the spec object: serialise, share, re-render (TASK-M8-31)
- Export & share window: image with pxpack, state snapshot and share link, present mode (04_windows.png)
  (TASK-M8-32)
- Import picture, saved views, and record a time sweep (09_importrecord.png) (TASK-M8-33)
- Measure: the box-counting dimension of the outcome boundaries in a square dragged on the figure, shown with its
  fit and its standard error in the Measure window (10_measure.png), on the real engine natively and, where the platform allows, in the browser (the browser build is not yet run);
  the uncertainty-exponent method, the threshold sweep, the matched N / 2N pair, Export CSV and Keep region follow
  (TASK-M8-34)
- Research (v2): periodic-orbit seeding, Newton refinement, catalogue comparison (11_research.png) (TASK-M8-35)
- Research (v2): continuation, Poincaré return map, side by side with linked views (11_research.png) (TASK-M8-36)
- Browser build (v1 web): the wasm engine in a Web Worker on an OffscreenCanvas, the main-thread shell, coi-
  serviceworker (TASK-M8-37)
- V1 web's membranes: set_field and SAB input in, the ~10 Hz snapshot out, the inspector worker (TASK-M8-38). Built: both
  workers' entries, the messages and input cells, the GUI's remote engine and the lint. Not built: the page starting
  them (it still runs the whole app on its main thread), a consumer for the motion, and click-to-inspect in the page
- The fixed scripted suite and the calibration campaign (TASK-M8-39)
- Benchmark scenarios as data, one runner, and `prin bench run/show/report/compare` (TASK-C8-01)
- Browser gates: Tier-N on real browsers, and the Playwright fragment goldens (TASK-M8-40)
- Release gates: the non-Metal parity run, the seam test index, the atlas horizon label, v1 web on GitHub Pages
  (TASK-M8-41)
- Screen sweep: every artboard screen present, every schema field exposed (TASK-M8-42)
- The compute math mode in the GUI: the Run window control and the Profiler's math-mode line (TASK-M8-43)
- The round-trip rule: every export the identity on `SimConfig` and `RenderState`, no empty struct, every
  destination carrying the links, and the tiers reported in the GUI (TASK-M8-53)
- Listen, 2: the voices, the 39 instruments and makeVoice, strikes on the trajectory's beats, the events and the
  effects (TASK-M8-59)
- Listen, 3: horizon and dwell, the spectrum, spectrogram and readout, sweep a row and the known orbits (TASK-M8-60)
- The trace in Explore, 1: the Trajectory panel's tabs, previews, Trace and Numbers sections, Overlays ▾ › Trace,
  T, ⇧T and Y, and the trace's look (TASK-M8-61)
- The trace in Explore, 2: the Trace… window (TASK-M8-62)
- The trace and Listen in Explore, 3: Listen in the bottom band, the shared time axis and the legend's trace block
  (TASK-M8-63)
- Listen in Explore, 1: the Trajectory panel's Listen section, the Figure's L and the window highlight (TASK-M8-64)
- Listen in Explore, 2: the Listen… window (TASK-M8-65)
- Result, the job: one job.json run in the app or by `prin batch`, f32 or f64, the result folder and its payload,
  cancel and resume (TASK-M8-74)
- Result, the GUI: the Result window, the result view and Compare (TASK-M8-75)
- The Sequence window: whole keyframes, the timeline and its lanes, easing and transitions per segment, the
  `.principia-seq.json` file (TASK-M8-77)
- Sequence: Play preview, the proof strip, the planner's estimate and its basis, and export with the spec beside
  it (TASK-M8-78)
- The spotlight reel's machinery, natively: the reel builder and its manifest, the film played without compute,
  the takeover that keeps playing, the Spotlights window (TASK-M8-79)
- Export details: every measured colour window frozen at export and at Record, the clipped shares and the export
  block, the colour-vision simulation never in an export unless asked, `render_scale` 1, and the physical size
  (TASK-M8-80)
- The video carrier: a recording's record once per file in its container, always (a GIF's comment and application
  extension, an MP4's comment, a WebM's tag), read back with the embedding's three outcomes (TASK-M8-81)
- The uploaded picture: ingest in the app's own code, the SHA-256 `PictureRef` in tier 2, the content-addressed
  store, the `prPc` chunk, and a visible "Picture missing", never a substitute (TASK-M8-82)
- The WebM carrier in the browser build: the `PRINCIPIA_SPEC` tag on the file, tested by the Playwright suite
  (TASK-M8-85)
- The Explore shell on the real engine: egui-wgpu on the engine's device, the status line, the footer and `budget-
  bound` (TASK-M8-88)
- Keyboard scopes and keys on the real engine (TASK-M8-91)
- The Run window on the real engine, and the stepper pairs' warnings (TASK-M8-95)
- The Sequence's morph segment (TASK-M8-108)
- Time-axis mode in Sequence and export sidecars (TASK-M8-116)
- Hold L_z on the GPU: the outcome tags across backends and the calibration of τ (TASK-M8-118)
- Duplicate tests removed from the engine and validation crates, every control arm kept (TASK-M0-74)

## C9 — Replication (last)

The published results reproduced as measurements, never gates: each target declares its tier and reports pass,
explained divergence or unexplained.

- The orbit atlas through encode and decode: E and L per row (OC-2), and every atlas IC in the 8D latent chart
  (AT-D6) (TASK-M9-01)
- Atlas closure at order (OC-1, the first batch's DRAFT-VAL-01) (TASK-M9-02)
- Published against refined: each atlas source's published initial conditions measured (OC-3) (TASK-M9-03)
- The syzygy count against the atlas's `syz` on every row (OC-5), and its counting convention (TASK-M9-04)
- The atlas's per-family coverage report (OC-6) (TASK-M9-05)
- Li & Liao's free-fall orbits: closure, rest at T/2 and the alias pairs (LL-1, LL-2, the first batch's DRAFT-
  VAL-02), and the website-only rows (LL-5) (TASK-M9-06)
- Li & Liao's known orbits against Standish 1970 and Yasko & Orlov 2015 (LL-3) (TASK-M9-07)
- Heggie 1974's regularisation targets: the step ratio against Aarseth–Zare (H-1, H-2, DRAFT-VAL-04) and C/3
  toward the Lagrange triple collision (H-3, DRAFT-VAL-03) (TASK-M9-08)
- Tanikawa & Mikkola 2021's triple-collision points on the free-fall plane (TM-1) (TASK-M9-09)
- Agekyan & Anosova II: decay times from exact rest (AA-6, the first batch's DRAFT-VAL-05) (TASK-M9-10)
- The no-integration controls: Monaghan's planar eccentricity row and the random-triangle Z (Q-2's Theory row,
  Q-4; DRAFT-VAL-06) (TASK-M9-11)
- The butterflies' two published periods, decided by closure (BG-4, the first batch's DRAFT-VAL-07) (TASK-M9-12)
- The Belgrade orbits close: the PRL's 15, the gallery's 206 sequence orbits and 57 BHH satellites, Hudomal's 38
  and his E = −0.5 periods (SD-1, BG-1, BG-2, HU-3, HU-5) (TASK-M9-13)
- Period against word length: Li & Liao's period per letter (LL-4) and Hudomal's seven sequence fits (HU-4)
  (TASK-M9-14)
- The prototype's integrator and classifier numbers, reproduced or explained (tier D: D-1, D-2, D-4, D-5)
  (TASK-M9-15)
- Burrau and the Pythagorean family: Chitan et al.'s sixteen triangles, Boekholt et al.'s lifetime and τ_L and
  Mikkola's bounce orbit (CH-1, B-1, B-2, V-6) (TASK-M9-16)
- Aarseth et al. 1994a: the Burrau neighbourhood on six rings per body (P-1 to P-6) (TASK-M9-17)
- Aarseth et al. 1994b: triple approaches and parameter distributions over region D, circle R and the Pythagorean
  escapers (Q-1 to Q-3) (TASK-M9-18)
- Agekyan & Anosova's near-rest runs and Anosova 1969's unequal masses (AA-2 to AA-5, AA-7, AA-8, AN-1) (TASK-M9-19)
- Lehto et al. 2008 at a small grid: local homogeneity, reversibility and the step-halving controls (L-3, L-4,
  L-5) (TASK-M9-20)
- Region-D statistics: the lifetime tail and lifetime against Lyapunov time (V-9, MT-1) (TASK-M9-21)
- Converged-code references: Boekholt et al. 2020's lifetime grid and Breen et al. 2020's Brutus runs (GG-1, BR-1)
  (TASK-M9-22)
- Binary-plus-single targets: Trani et al.'s planar row, Manwadkar et al.'s escape probabilities, Stone & Leigh's
  closed forms (TR-1, MK-1, SL-1) (TASK-M9-23)
- Parischewsky et al.'s equilateral-triangle experiment around Lagrange (PA-1) (TASK-M9-24)
- Hierarchical stability limits, prograde and retrograde (V-11) (TASK-M9-25)
- Lehto's lifetime map at full resolution, and the shield's mirror symmetry (L-1, V-8 (a)) (TASK-M9-26)
- Hudomal's return-proximity map over the Šuvakov plane and the butterfly III zoom (HU-1, HU-2), after the
  Šuvakov-plane chart (TASK-M9-40) (TASK-M9-27)
- Symbol-sequence maps: Tanikawa & Mikkola's free-fall and non-zero-L maps, and Valtonen et al.'s L/M/A/H
  partition (TS-1, TS-2, V-1/V-3/V-7) (TASK-M9-28)
- The L ≠ 0 outcome presets (TASK-M2-113) against Standish 1972, Valtonen 1975, Anosova et al. 1984 and DS-1:
  outcome fractions per cell, never per pixel (TASK-M9-46)
- Li, Li & Liao's mass-plane contours for one periodic family (LLL-1) (TASK-M9-29)
- The raised-cap run: the targets recorded as "not evaluated within cap", evaluated at a calibrated raised horizon
  (TASK-M9-30)
- Deep zooms of the shield: Lehto's 3.125×10⁻⁶ zoom and Valtonen et al.'s three windows (L-2, V-8 (b)) (TASK-M9-31)
- The prototype's Chazy-classifier numbers against Fewbody, reproduced or explained (D-3) (TASK-M9-32)
- Stability as structure: atlas orbits off the Šuvakov plane against their published stability (OC-4, AT-D5),
  after the Šuvakov-plane chart (TASK-M9-40) (TASK-M9-33)
- The atlas's free-fall orbits marked on the closure field, one plane per mass set (AT-D2) (TASK-M9-34)
- The Šuvakov plane rendered, at equal masses and at the eight values of m₃, and OC-4 there (AT-D1, AT-D3, OC-4 on
  the Šuvakov plane), after the Šuvakov-plane chart (TASK-M9-40) (TASK-M9-35)
- The ruled external targets scored: FF-H, the figure-eight's published shape-sphere curve and SP-1 against
  Szebehely & Peters (TASK-M9-36)
- M9's report: every external target with its tier, outcome and like-for-like checks (TASK-M9-37)
- The GPU-path tightening defined: what agreeing better means, while staying interactive (TASK-M9-38)
- The softened force law: Plummer softening, built after the core build, and the refusal of ε ≠ 0 lifted
  (TASK-M9-39)
- Candidate original results: per-point FTLE maps over the batch-152 planes and a time-weighted shape-sphere
  occupancy accumulator (TASK-M9-41)
- GG-1: the eight neighbours of (3, 43), a peek (TASK-M9-42)
- LL-6: all 316 free-fall orbits against the authors' table, a peek target (TASK-M9-44)
- The side-ratio remap onto the shape sphere at rest, its preset on the equilateral point, and the two side ratios
  in the Inspector (TASK-M9-45)
- The closure field as a stability reading: well width and `alpha`, and Szebehely–Peters located on it, a
  measurement (TASK-C9-01)

## Excluded

- Chazy *subtitles* (captions over the figure) are excluded from the dev GUI by an old decision; the Chazy
  classifier and its stains are in C7.

## The PC

Work for the Windows PC's own session (`plan/MACHINES.md`). Not a checkpoint.

- The Windows runner's DX12 run, Phase 2: the GPU suites on DX12 as a named measurement (TASK-M0-58)
- Mutation testing off the merge path: the PC's weekly sweep of the kernel (TASK-M0-73)

