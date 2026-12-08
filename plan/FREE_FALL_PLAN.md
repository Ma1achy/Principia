# The free-fall plane (plan only, no code)

A chart for three bodies released from rest: bodies 1 and 2 at (−½, 0) and (+½, 0), each pixel (u, v) body 3's starting
position, masses a chart parameter, every start rescaled to I = 1. At rest the start is exactly the shape sphere, and the
chart is its stereographic projection from the point where bodies 1 and 2 collide. Shown in the app as "free-fall plane".

Written against main at fa05beb. Body numbers below are the owner's (1 to 3); the code counts bodies from 0, so body 1 is
`r[0]`, body 3 is `r[2]`. File:line references are on main unless a branch is named.

## 1. The finding that shapes everything

**The chart's maths is already built.** `ThirdBody` at q̄ = 0 is the free-fall plane: `crates/kernel/src/chart/third_body.rs:44`
(struct), `:108` (`decode_at`), `:165` (`plane_at`, the inverse), window `(ξ, η) = centre + half·(2u − 1, 2v − 1)` (`:218`).
It decodes through the one shared canonicaliser to I = 1, CoM at the origin, ρ on +x, and keeps the sign of η (no fold onto the
upper half). Its WGSL decode exists (`crates/render/wgsl/decode.wgsl:7770`, section `third_body`; entry
`stage_decode_third_body_defaults`, `crates/kernel/src/stage/decode.rs:691`), its CPU read-back exists
(`crates/kernel/src/encode/by_kind.rs:774`, `crates/engine/src/chart_authoring/native.rs`), and an offline lifetime map of it exists
(`crates/engine/examples/region_d_map.rs:1`: "the free-fall (exact rest, equal masses) third-body plane").

**What is missing is everything that makes it a chart in the app:** the live field cannot decode it, it is not in
`kernel::chart::REGISTRY`, it has no edge row, the picker cannot choose it, nothing exposes its masses, no overlay draws its
landmarks, the hover trace cannot place a state on it, and the owner's tests 2 to 5 do not exist. So no kernel physics changes
and no WGSL change are planned: the `kernel-wgsl` job should stay green. If a part turns out to need a kernel decode change,
that part says so in its PR and leaves the job red as the brief allows.

## 2. What exists, with file:line

### Charts today
- One chart system: a chart is a map registered through `chart_authoring` and viewed through one `View` and one `Window`
  (`plan/PLAN.md:12-24`). `Map` is `Latent`, `Kernel(KernelMap)`, `Saved`, `Blend` (`crates/engine/src/path/mod.rs:149`);
  `KernelMap` is only an index into `kernel::chart::REGISTRY` (`path/mod.rs:126-143`), which has 11 names
  (`crates/kernel/src/chart/mod.rs:131`). `ThirdBody` is deliberately not in it (`third_body.rs:17`, and `burrau_lattice.rs:14`):
  "a registry name also brings a digest row, an edge row and a saved-chart parent index".
- `Authored for ThirdBody` (`crates/engine/src/chart_authoring/charts.rs:253`): axes ξ, η, both kind 2 (configuration), bijective.
  The pair (ξ, η) is registered as lowering to `ThirdBody` (`registry.rs:1608-1622`, `PAIRS`; rows at `:427-434`).
- `RegionD` (`chart_authoring/region_d.rs`): the preset (equal masses, rest or eq. 3 velocities), window `half = [½, √3/2]`
  (the lens); `in_lens` (`:23`). `presets.rs:91-160`: eight paper frames over the same plane, with `Mask::D` (`:97`, `:229`).
  The mask is not a chart edge; D is the symmetry filter's business.
- A `ThirdBody` chart is saved by value only through a Chart builder spec (`chart_record.rs:41`, `Chart::Builder`).

### Axis primitives, repetition and edge kinds
- Edge kinds (`crates/engine/src/edge/mod.rs:30-47`): Affine, Wrap, PoleCrossing, Repeat, Unfold, Clamp, Saturate, Blank. Per-chart
  rows are keyed by registry name (`edge/table.rs:52`, `declared`), which returns `None` for `ThirdBody`.
- Axis kinds are a closed set of four (`chart_authoring/axis.rs`). Main has no per-axis repetition. Open PR #280 (branch
  `claude/axis-repeat-ugznmc`, read only, not built on) adds `Repetition` (`axis.rs:277` there), derived edge rows
  (`edge/table.rs:59-96` there) and `tile/repeat.rs`. A free-fall plane axis has `Repetition::none()` there, so it needs
  nothing from #280; the only conflict is a new arm in the same `rows` match in `edge/table.rs` (section 8).

### Decode: CPU kernel and the WGSL
- CPU: `ThirdBody::decode` → `decode_at` (`third_body.rs:108`): `physical` (positions from ρ̃, λ̃) → `canon::canonicalise` →
  `I = 1`, momenta `q̄·√ℓ` (zero at rest).
- GPU: `UniformChart for ThirdBody<f32>` (`stage/decode.rs:533`), `ThirdBodyDefaults` (`:691`), fragment (`stage/fragment.rs:99`);
  the WGSL is emitted by `xtask/src/fragment_wgsl.rs:75` into `crates/render/wgsl`, section `third_body`.

### Encode and the state map (how a trace leaves a chart)
- `ByKind for ThirdBody` (`encode/by_kind.rs:774`) returns the signed `plane_at` through the window's affine map, unclamped.
  `plane_at` divides by |ρ|² (`third_body.rs:165`): at ρ = 0 it is not finite.
- The one projection `project()` (`encode/project.rs`) treats a non-finite coordinate as unplaced (`placed = false`,
  `leaves = clamped || !placed`). `Leaving` has impls for Latent, MassSimplex, ShapeSphere, InvariantLE/LK
  (`project.rs:30-85`) and **none for `ThirdBody`**.
- The hover trace places states through `place(chart: &Latent<f32>, …)` (`crates/engine/src/hover/path.rs:233`), latent only; an
  unplaced point becomes `None`, which breaks the line (`HoverPath.points: Vec<Option<[f64; 2]>>`, `crates/gui/src/side.rs:169-183`),
  and `trace_draw.rs:546` (`ring`) draws the dotted ring where the line leaves and a dotted ring where it returns.
- The "Chart position" stain node of the state-map design (`docs/design/principia_state_map.md`) is not built; out of scope here.

### The live field is latent-only
- `Marcher` holds `Quad<Latent<f32>>` and decodes with `latent(sim)` over `sim.chart.window` (`crates/engine/src/field.rs:505`,
  `:273`, `:520-530`). `SliceChart` is implemented for Latent, ShapeSphere and InvariantLE only (`first_slice.rs:121-160`).
  `SimConfig` names no chart: its `Chart` holds a window and axis mappings (`contract/sim_config.rs:55`); the chart's id sits
  in `ChartRecord` (`chart_record.rs`). So **today the real app can only draw the latent chart's field.** Nothing in `crates/gui/src`
  mentions `ThirdBody` or `RegionD`.

### Default window
- There is no default-half table keyed by chart name in this repository. `Window::SQUARE` (centre ½, half ½;
  `contract/sim_config.rs:100`, constants `crates/ledger/src/constants.rs:1818,1822`) is the one global default; a chart's own
  home window lives with its preset (`region_d.rs` half `[½, √3/2]`; `fixed_k.rs:41` centre `[0.75, 0.5]`), and a chart switch takes
  whatever `sim` the caller builds (`Segment::chart_switch`, `path/mod.rs:1727`). So the "row" the owner asks for is a new
  `FreeFall` preset with half `[1.5, 1.5]` (a register constant) and a constructor the picker calls.

### Mass parameters in charts
- `ThirdBody.m` holds the masses (Σ = 1); the tilt coordinates 6, 7 are μ₁ = ln(m₁/m₀), μ₂ = ln(m₂/m₀) offsets from them
  (`third_body.rs:20-21`, `Hidden`). The latent mass link has a bound μ_max and so cannot set an arbitrary mass exactly
  (`third_body.rs:21`). The GUI's mass controls are the latent sliders z_μ1, z_μ2 (`manifold_view/mod.rs:162`) and the Decoder
  window's mass link; nothing sets three masses.

### Picker, saved charts, Overlays
- The chart picker (`crates/gui/src/explore/manifold_view/chart.rs:301`, `picker`) lists six latent axis pairs
  (`manifold_view/mod.rs:56`, `PRESETS`; homes at `:83`, `PRESET_HOMES`) and saved charts; picking only rewrites the latent basis
  (`mod.rs:1162`). It is placeholder content on the mock. There is no chart-type switch in the real front end
  (`crates/gui/src/real/mod.rs:94` computes `backend.field(sim, size)`, latent).
- Saved chart records: `chart_record.rs:41-130` (id + definition + edge kinds); saved curved charts keep a parent by `REGISTRY`
  index (`path/saved.rs:80,118`).
- Overlays menu: 15 toggles in four groups (`explore/overlays_menu.rs:28-45`), flags in `Overlays`
  (`engine/src/contract/render_state.rs:47-77`) and their serialised list (`contract/store.rs:~176`). Two chart overlays exist as
  flags only (`forbidden_region`, `burrau_lattice`); nothing draws them. The line engine (`crates/render/src/lines/`, design
  `docs/design/principia_lines.md`) has contours, grids, axes, traces and no point-marker primitive; the GUI paints marks itself
  (`explore/clamped_marks.rs`, `explore/trace_draw.rs`). No landmark overlay exists for any chart.
- Landmark maths: `kernel::shape::landmarks` (`shape.rs:128-144`: collision points and L±, any masses); the Euler points are
  explicitly not there (`shape.rs` note); `hill_threshold` (`registry/elements.rs:146`) is a scalar only.

### The shape-sphere colour mode
- No node called "Shape n̂" exists as code. What exists: the derived field `n` (`crates/ledger/src/payload.rs:~125-140`;
  `ledger/src/gen/read.rs:273`), the colour node Site blend (`crates/render/shaders/wgsl/frag/colour/site_blend.wgsl`, CPU twin
  `render/src/colour/site_blend.rs`) and debug views on `n`. All read `n` from the state, so they work on any chart with no
  change. n convention: `kernel::shape::shape_vec` (`shape.rs:95`), `n = ((a−b)/I, 2p/I, 2q/I)`.

### The tile spine and the one march (plans on other branches, read only)
- `TILE_SPINE_PLAN.md` (branch `claude/tile-spine-plan-vldv1z`): quadtree addresses with parents and children, signed level-0
  roots past the square, `MAX_TILES` removed, `TileKey { sim, address, n, dispatch }`, reuse only through `Repeats::image`.
- `ONE_MARCH_PLAN.md` (branch `claude/one-march-plan-d3ngaf`): one `Field<D: Dispatch>` for CPU and GPU; PR 1 rewrites `Marcher`.
- Neither plan has a notion of a chart's extent, an unbounded plane or a point at infinity (confirmed by reading both). What the
  free-fall plane needs from them: nothing beyond a decode seam over a chart type (section 7). Conflicts: one-march PR 1 and our
  field change both rewrite the `Marcher` struct (`field.rs:504-515`); tile-spine PR 1 and #280 both touch `tile/grid.rs` and
  `tile/cache.rs`, which we do not touch.

### Tests and tools already there
- `crates/kernel/tests/region_d_plane.rs`: `region_d_plane_stereographic` (200 random masses and points, (ξ − d, η) =
  √(μ_ρ/μ_λ)(n₂,n₃)/(1 + n₁), 64 ε; controls: ratio inverted, d dropped), `_edges` (equilateral apex, isosceles, arc,
  collinear edge, 1–2 collision corner), `_inertia` (I = 1 at every pixel, equal and unequal), `_signed` (η < 0 is Π of the η > 0
  state; control: a fold). `crates/engine/tests/region_d_native.rs`: encode(decode) round trip at 4 ε, f64 and f32.
  `kernel/tests/collision.rs`: the t = 0 pass (`collision_t0_lookup_each_pair`, a dispatch with no t = 0 pass as control).
  `crates/engine/tests/canon_gpu.rs:972`: `canonicaliser_scale_invariance` (GPU; its states are
  `validation/src/cross_backend.rs:1062`). `crates/engine/tests/path_bitwise.rs:1372`: one golden picture per registered chart.
- `negative_control!` (`crates/validation/src/control.rs:85`): a test module under the `controls` feature that must panic with the
  stated text; `cargo xtask controls --list` (CI's checks job, `.github/workflows/ci.yml:76`) refuses a test with none.
- Rendering: `Field::rgba8` (`engine/src/field.rs:120`) colours by the outcome palette (`render/src/colour/outcome.rs`);
  `engine/examples/field_timing.rs` times the field; `region_d_map` colours by lifetime and masks outside the lens, so it is the
  wrong tool for an event-class image.

## 3. The owner's maths, checked

I checked each claim numerically (a throwaway script (no integration): the shape vector of the three-body configuration against the
formula, at equal and 3:4:5 masses) and against `shape.rs` and `config.rs`. All of it holds, with these corrections.

1. **Mass factor.** ζ = √(μ_λ/μ_ρ)·w is right: it is λ̃/ρ̃ of the code's mass-weighted Jacobi vectors (`decode/config.rs:6-16`), so
   it equals tan α·e^{iβ}. It is homogeneous of degree 0 in the masses; equal masses give 2/√3 whatever their sum.
2. **Ambiguity at unequal masses (the one real gap).** The spec says each pixel is body 3's starting position and also
   w = u + iv = λ/ρ. These agree only when m₁ = m₂, because λ is measured from the inner pair's centre of mass, d = (m₂ − m₁)/(2(m₁+m₂))
   from the origin. The code takes the pixel as the *position* (ξ, η), so w = (ξ − d) + iη (`third_body.rs:63`, test
   `region_d_plane_stereographic`). **Call: the pixel is body 3's position, as the existing chart has it.** Consequences at any masses:
   the collisions of 1–3 and 2–3 are at (−½, 0) and (+½, 0), and the equilateral points at (0, ±√3/2); the stereographic identity
   uses (u − d, v). Landmarks that depend on the masses are the Euler points only.
3. **Landmarks at equal masses** (computed; n = (n₁, n₂, n₃) in the owner's order, which is the code's `shape_vec` order
   `(n[0], n[1], n[2])`):

   | landmark | pixel | n |
   |---|---|---|
   | Euler, body 3 in the middle | (0, 0) | (1, 0, 0) |
   | Euler, body 1 in the middle | (−3/2, 0) | (−½, −√3/2, 0) |
   | Euler, body 2 in the middle | (+3/2, 0) | (−½, +√3/2, 0) |
   | collision 1–3 | (−½, 0) | (½, −√3/2, 0) |
   | collision 2–3 | (+½, 0) | (½, +√3/2, 0) |
   | collision 1–2 | ∞ | (−1, 0, 0) |
   | Lagrange, anticlockwise 1→2→3 | (0, +√3/2) | (0, 0, +1) |
   | Lagrange, clockwise | (0, −√3/2) | (0, 0, −1) |

   The owner gave the first, last and the collisions' pixels; the n values for the Euler points of bodies 1 and 2 and for the
   collisions are filled in here. The three collisions sit at 120° on the equator, as they should. The owner's claim that the equator
   (n₃ = 0) is v = 0 holds: ζ real.
4. **Stereographic pole.** Projection from n₁ = −1 (the 1–2 collision), ζ = (n₂ + i n₃)/(1 + n₁): checked algebraically
   (substituting n(ζ) gives ζ back). Matches `shape_vec`'s statement that ρ̃ = 0 is (−1, 0, 0) (`shape.rs:90`).
5. **Relation to preset_shape.** The latent chart's own axes are z_α and z_β, not α and β: α = (π/2)σ(z_α) ∈ (0, π/2) and
   β = z_β + π/2 (`decode/config.rs:1-5`). The sign is right: β is λ̃'s angle from +x with ρ̃ on +x and n₃ = 2q/I with
   q = ρ̃ × λ̃, so v > 0 ⇔ β ∈ (0, π) ⇔ n₃ > 0, no sign flip. Two corrections: the pixel correspondence goes through the two links
   (z_α = logit(2α/π), z_β = β − π/2 mod 2π), and ζ = 0 and ζ = ∞ are reached only in the limit z_α → ∓∞, so the correspondence test
   must avoid |ζ| < 10⁻⁶ and |ζ| > 10⁶ (the Euler point of body 3 at the origin is such a point).
6. **Twelve copies.** Right at equal masses: the symmetry group (relabelling S₃ × reflection) has order 12, and I checked that a
   generic point has 12 distinct images in the plane. D is r₂₃ ≤ r₁₃ ≤ r₁₂ with v ≥ 0 (u ≥ 0 ⇔ r₂₃ ≤ r₁₃; the circle is r₁₃ = 1),
   a triangle with corners at body 3 in the middle (0, 0), the 2–3 collision (½, 0) and the Lagrange point (0, √3/2). Four copies
   lie in the lens `in_lens` (`region_d.rs:23`); the other eight are outside it, and four copies meet at each collision vertex, infinity included. At unequal masses only the
   reflection survives (two copies; four if m₁ = m₂). The "twelve" is an equal-mass statement.
7. **Test 3's left–right claim** needs m₁ = m₂ (not just all equal), and the labels swapped are the two collision pairs involving
   body 3. The code labels a pair by the body not in it (`kernel/tests/collision.rs:5-13`, "the side opposite the third body"), so
   1–3 and 2–3 are ids 1 and 0 (0-based); the test confirms the mapping by measurement before using it.
8. **Collision at (±½, 0) at t = 0** needs r_coll > 0; the production default is 10⁻³. A pixel there has body 3 on body 1 or 2
   exactly, so the t = 0 pass labels it; no NaN is expected because `physical` never divides by a separation.
9. **Infinity is visible at large but finite radius.** At I = 1 and equal masses the 1–2 separation is √6/√(1 + |ζ|²), so the t = 0
   pass labels a pixel a 1–2 collision once |w| ≳ 2×10³ with the default r_coll. Past that radius the plane is one flat colour. This
   is physically right and is what "the point at infinity" looks like on a finite grid; the render and the edge plan rely on it.
   (To be confirmed by measurement, not assumed.)
10. **Conventions where the code differs:** bodies 0-based; the code's n is (n[0], n[1], n[2]), the owner's (n₁, n₂, n₃); the
    shape sphere's own chart uses θ = 2πs, φ = π(1 − t) with +w at the top (`shape_sphere.rs`), not the home frame of the
    registry (`registry.rs:29`, φ = 2α, θ = β); this plan uses the home frame.

## 4. Decisions made (each one line of reason)

- **The chart is `ThirdBody` at q̄ = 0, registered as a new last entry of `kernel::chart::REGISTRY`.** It is already the right maths
  and has a WGSL decode; being in the registry gives it the chart path (pan, zoom, save, lock) and edges for free. Appending keeps
  every existing `KernelMap` index. Cost: its edge row, its row in each per-registry table (`slope.rs:95`, `path/saved.rs:118`,
  the per-chart pictures), found at build time. The Chart builder route was rejected: a builder chart lowers to a CPU batch and the
  live field reads no spec (`field.rs:273`).
- **Pixel = body 3's position** (section 3.2).
- **Masses are three numbers held by value in the sim key** (`Chart` gains the chart's id and, for this chart, `masses`), not μ
  offsets of `z₀`, because a sim-key value changes the integration (so re-integrates, as it must), reaches any ratio exactly (the 3:4:5
  test), and `μ_max` cannot (`third_body.rs:21`). Normalised on entry; shown as m₁ : m₂ : m₃.
- **Default window half = [1.5, 1.5] about the origin**, a register constant; the lens window stays region D's.
- **Euler points at unequal masses by solving the collinear central-configuration equation** (the three roots of Moulton's quintic, by
  bisection with libm, in the engine), checked against the closed form at equal masses; a mass-dependent overlay is more useful than
  hiding it, and the roots are cheap.
- **No kernel decode or encode change.** `Leaving for ThirdBody` is a small kernel addition (`project.rs`), not translated to WGSL;
  if the check says otherwise it is reported on the PR.

## 5. Build order (one PR, in commits; the render lands in the same PR, as asked)

Each part leaves the tests green and is pushed on its own.

**Part A — the chart side of the one-march decode seam (builds on one-march PR 1, #291, once it is on main).**
PR 1 adds `Dispatch`/`Lanes`/`Slot` and leaves the decode latent-only; Part A is the chart half of that seam, not a second rewrite of
`Marcher`: a decode trait (`decode(sample) → DecodeOut`) that the march calls above the dispatch, replacing `Quad<Latent<f32>>`; `SliceChart` for
`ThirdBody<f32>` (the `UniformChart` and `ThirdBodyDefaults` already exist); the sim key names the chart (`Chart` gains an id and the
masses; the contract's canonical record, its conformance test and the golden JSON change with it, no old files kept). Latent stays
bit-identical (its picture goldens do not move: criterion, not hope). Size: a large part; touches `field.rs`, `first_slice.rs`,
`contract/sim_config.rs`, `contract/store.rs`.
**Part B — registered chart and edges.** `ThirdBody` in `REGISTRY`; `edge/table.rs` row: all four edges Affine (also Clamp), because
every finite (ξ, η) is a system; `validate` is already `Valid` everywhere. `ChartRecord` round trip with masses. A per-chart golden
picture row (`engine/tests/chart_pictures/ThirdBody.{png,txt}`), blessed once and checked in with the PR that makes it.
**Part C — the state map and hover.** `Leaving for ThirdBody` (`project.rs`); `hover/path.rs:233` takes the chart generically so the
trace places on either chart; at ρ = 0 `plane_at` is not finite → unplaced → the line breaks and the existing ring marks the exit.
**Part D — landmarks and GUI.** `engine::chart_authoring::free_fall` (new module in the existing authoring folder): the `FreeFall`
preset (masses → `ThirdBody` chart over the 1.5 window; window constant), `landmarks(m) → Vec<Landmark { kind, name, at, n }>`
(collision points and L± from `kernel::shape::landmarks`, Euler by the quintic). GUI: picker entry named "free-fall plane" next to the
six latent pairs, three mass fields, a Home that returns to the 1.5 window; a sixteenth Overlays toggle "landmarks (free-fall
plane)" in the Chart group (`Overlays`, `store.rs`, `TOGGLES`, `GROUPS`, `SHORTCUT_KEYS`, `flag`), drawn through the line-engine overlay pass (section 15), not painted by the GUI,
and greyed out on a chart with no landmarks. Wired to the real front end (`gui/src/real`); the mock's
picker gets the same entry only because its tests read the same menu.
**Part E — the render and the PR's screenshots** (section 8).

Not built: the "Chart position" stain node as a colour node (the state-map placement it needs, section 16, is built); eq. 3 velocities
in the picker (the Region D preset keeps them). The GPU live field **is** in scope (section 14).

## 6. Tests

All criteria are written here before any run; a measurement that misses is investigated, never loosened. Tolerances are in units of
ε = f64 machine epsilon unless said. New tests go into existing behaviour-named files, and each has a `negative_control!`.

**Owner's test 1 — stereographic identity** (`kernel/tests/region_d_plane.rs`, new fn beside `region_d_plane_stereographic`).
Over a 33×33 grid of the window [−1.5, 1.5]², equal masses, then 3:4:5: decode, take `shape_vec` of the weighted Jacobi vectors,
compare with n(ζ) from the formula (forward direction: n₁ = (1 − |ζ|²)/(1 + |ζ|²), n₂ + i n₃ = 2ζ/(1 + |ζ|²), ζ = √(μ_λ/μ_ρ)·((u − d) + iv)).
Criterion: every component within 64 ε absolute (the existing test's 64 ε, on a better-conditioned direction). Controls: the factor 1 in
place of √(μ_λ/μ_ρ) (must fail at equal masses); n₂ and n₃ swapped. The existing test keeps its own controls.
**Test 2 — landmarks** (same file). Each table row decodes to its n within 32 ε absolute; the point at infinity is not a pixel, so
a huge pixel (|w| = 10⁷) gives n within 10⁻¹² of (−1, 0, 0) (a bound by the formula, 2/|ζ|² ≈ 7×10⁻¹⁵ plus rounding). Control: the
table with bodies 1 and 2 swapped (collision rows exchanged) must fail. The collision and no-NaN half
(`engine/tests/field.rs`): the pixels exactly (∓½, 0) end as collision at t = 0 with the pair ids of 1–3 and 2–3, and every
sample of a 32×32 field over the default window has finite decode words (no NaN). Control: a pixel (−½ + 10⁻², 0) is not a
t = 0 collision, so asserting the opposite must fail.
**Test 3 — symmetry** (`engine/tests/field.rs`, the CPU field, 32×32 over the window, horizon 13). First a measurement, not a
claim: the decodes of (u, −v) and (u, v) are mirror images bit for bit (IEEE negation is exact and nothing in the decode orders terms
by sign). Criterion for the march: outcome class and pair of (u, −v) equal (u, v)'s at every pixel; the swap: (−u, v) equals (u, v)
with the pair ids 0 and 1 exchanged and body labels swapped at equal masses. The swap reorders sums in the integrator, so a
chaotic pixel may differ at f32 where the mirror does not; the exemption is written now: a pixel may differ in the swap only if the
same pixel disagrees with itself between the f32 and f64 marches (it is sensitive), and the count of exempted pixels is printed. If
the mirror itself (not the swap) differs anywhere, that is a bug to fix, not exempt. Control: masses 3:4:5, where the left–right
check must fail and the top–bottom check, asserted in the same control, must still pass.
**Test 4 — agreement with the latent shape chart** (`engine/tests/field_record.rs`, which already builds the latent zero view; the
t = 0 identity also as a kernel check in `kernel/tests/chart_latent.rs`). Map each pixel with 10⁻⁶ ≤ |ζ| ≤ 10⁶ through ζ = tan α e^{iβ},
then the links to (z_α, z_β), and decode both (the latent chart at z_μ = 0 must first be measured to give equal masses; if not, its mass block is set to match): criterion at t = 0, the two canonical states (I = 1, ρ on +x, CoM at the origin, equal
masses) agree in all 15 floats within 64 ε·max(1, |x|) and the shape vectors within 32 ε (so the same triangle, not just similar). At
the sync boundaries, over the pixels that are regular (a nudged f32 run, one ulp on one coordinate, ends in the same class and its
states at the first K boundaries differ from the un-nudged run by less than 10⁻⁴; K is the measured last boundary all such pixels
share, reported): the two records agree to within 8× that pixel's own nudged-run divergence at each boundary. Control: α and β
transposed, which must fail the t = 0 shape comparison.
**Test 5 — round trip and scale** (`engine/tests/region_d_native.rs`). (u, v) → IC → encode → (u, v) over the 1.5 window, equal and
3:4:5, f64 within 4 ε·max(1, |u|, |v|) (the file's own bound), f32 within 4 ε₃₂. Scale: the read-back of the IC with every position
multiplied by 2^k, k = ±30, equals the unscaled read-back to 4 ε (it is a ratio); the free-fall grid's decoded states are added to
the states `canonicaliser_scale_invariance` runs (`cross_backend.rs:1062`), which needs the GPU and so runs on the Mac and in CI's
GPU job; the CPU assertion above is the one this machine can run. Control: a read-back that drops d at unequal masses (as the
existing control does); and a deliberately scale-dependent read-back (ρ·λ without dividing by |ρ|²).
**Added by this plan (not the owner's five):** the sample at |w| larger than the collision cut is a 1–2 collision at t = 0, measured at
which |w| it begins and compared with the closed form √6/√(1 + |ζ|²) = r_coll (`engine/tests/field.rs`); the registry/edge/record
tables' existing tests pick the new chart up (`engine/tests/registry.rs`, `path_bitwise.rs` pictures); the overlay's landmark list
at equal masses equals the table in section 3 (engine test), and at 3:4:5 the Euler roots satisfy the central-configuration equation
within 1e-12 (control: the equal-mass roots used at 3:4:5); `Leaving for ThirdBody`: a state with ρ = 0 is unplaced, the same state at
|ρ| = 10⁻⁹ is placed far outside the window, never clamped (`engine/tests/hover*.rs`; control: a `placed` that ignores non-finite).

Run before pushing the build: the touched crates' tests with `--features controls`, `cargo xtask controls --package <crate>`,
`cargo fmt --all --check`, `cargo clippy -p <crate> --all-targets -- -D warnings` with and without `controls`. Numeric constants
(the 1.5 half, tolerances in src, the root-solve tolerance) go through the register (`cargo xtask lint constants`); maths in src uses
libm or `kernel::Real`.

## 7. What the chart needs from the tile spine and the one march

- **Tile spine:** nothing beyond a chart type the decode is generic over; its tile roots are the signed level-0 lattice over the
  plane, which for an unbounded affine chart is exact at every level (no repetition, `Repeats::none`, so `TileKey::new` leaves the
  address alone). The spine's removal of `MAX_TILES` helps zooming out to the whole sphere; today's cap shows the block around the
  centre and blanks the rest. No conflict in code with our PR (we touch neither `tile/grid.rs` nor `tile/cache.rs`).
- **One march:** `Field<D: Dispatch>` keeps decode above the dispatch seam, so our decode trait in Part A is that seam's chart half.
  **Decided: build on #291.** The build starts from main once PR 1 has merged, so Part A is the chart side of its seam and there is no
  second rewrite of `Marcher`.
- **PR #280:** only the `rows` arm in `edge/table.rs`; nothing built on its types.

## 8. Edges, infinity, and a trace that reaches ρ → 0

- The plane is unbounded and every finite (u, v) is a system, so the chart has no edge in the chart's own sense: all four are Affine
  (the formula continues), with Clamp offered. The window is a view of the plane; panning and zooming out are not stopped
  (`validate` is Valid everywhere, so the navigation stop never moves the centre).
- The only point not on the chart is infinity, the 1–2 collision. In the field it appears as a disc about the plane at the radius where
  the t = 0 pass labels the start a 1–2 collision (section 3.9), so a zoomed-out view shows one flat colour outside it and the
  render needs no special case.
- A trace that reaches ρ → 0 (bodies 1 and 2 collide): the encode's `plane_at` is not finite, `project()` marks it unplaced and the
  line breaks, drawing the dotted exit ring (`trace_draw.rs:546`), which is the owner's "the trace leaves the chart there and nowhere
  else". A trace that merely leaves the *window* is clipped by the figure and returns, as on every chart; near ρ → 0 but not at it the
  point is placed far outside the window and the line runs off the figure, which is the same picture seen at a finite scale.
- Live marching needs nothing at ρ = 0: the integrator ends such a start as a collision; the field's pixels never decode at infinity.

## 9. The 1024² render and the PR's GUI evidence

- **Tool.** A new example `engine/examples/free_fall_plane.rs` (examples are not test binaries) calling the CPU field backend
  (`engine::field`, Part A) over the default window with the default occupant and horizon 13, then `Field::rgba8()` with the outcome
  palette (`render/src/colour/outcome.rs`), written as PNG with a text file of the command and the class histogram. It uses the
  product path, not `region_d_map`'s own march, so the image is what the app draws. CPU, because only the Mac builds the GPU kernel and
  the GPU has no live field for this chart.
- **Cost.** 1 048 576 samples. Not estimated from memory: `field_timing` at 64² gives the per-sample cost first, the number goes
  in the PR, and if the extrapolated run is over an hour on this machine it is run in horizontal bands and stitched.
- **Where.** `docs/screenshots/free-fall-plane/event_class_1024.png` and `.txt`, committed in the build PR. Expected size under 2 MB
  (a noisy chaotic image compresses badly), checked before commit; the picture is also a candidate golden only if it is exact across
  debug and release, which the chart-picture test already establishes at 16².
- **GUI.** Screenshots of the real app in the PR: the picker with "free-fall plane", the three mass fields at 1 : 1 : 1 and 3 : 4 : 5,
  and the landmark overlay on the image. There is no proof-of-concept page for this chart, so no feature table beyond the owner's list.

## 10. Risks and open questions for the owner (my pick, and why)

1. **Pixel at unequal masses: body 3's position or λ/ρ?** The spec says both. *Pick: position,* it is what the chart already is and
   keeps the collisions and Lagrange points fixed whatever the masses. If you want λ/ρ the collisions move to −m₂/(m₁+m₂) and
   m₁/(m₁+m₂) and the window re-centres; one parameter in `FreeFall`.
2. **Left–right outcome equality at t = 13 at f32.** The swap reorders sums, so a chaotic pixel may differ. *Pick: demand equality, exempt
   only pixels that disagree with themselves between f32 and f64, print the count.* Alternative: lower the horizon until zero
   exemptions; I would rather keep 13 and see the number.
3. **Registering in `REGISTRY`.** Gives the chart path for free but edits the per-registry tables. *Pick: register.* Alternative: a
   second-class chart outside the registry, which breaks "one chart system".
4. **Masses by value in the sim key.** Changes the canonical sim-key record (no old files kept). *Pick: do it,* the exact ratios need it.
5. **Euler points at unequal masses.** *Pick: solve them,* three bisections; fall back to "equal masses only" if the solve is not
   clean by the part's end.
6. **Order against the one-march PR 1.** *Pick: ours first.* If you would rather it wait, Part A becomes a smaller seam inside that PR.
7. **Real-front-end chart switching does not exist yet** (the picker only rewrites the latent basis). Part D adds the first chart-type
   switch; it is the riskiest GUI part and may need a second look at the picker's layout.
8. **Horizon 13.** The owner's "t = 13" is read as the sim horizon in the field's units (the same as the owner's tests); I will
   check what unit the field's horizon uses and state it in the test, not assume.
9. **Title.** The brief names this plan PR without a task id; the README's progress grid counts merged work by a bracketed id, so this PR
   is left without one on purpose.

## 11. Already built, for the PR body

The chart's decode, WGSL decode, encode read-back, authoring descriptor, pair registration, region-D preset, lens window, eight
paper frames, the stereographic identity test (random masses), edge-corner tests, I = 1 test, the signed-half test, round-trip tests,
the t = 0 collision pass and its tests, the outcome palette, the Overlays plumbing, the line engine, the lifetime map example.

## 12. Owner rulings (decoder, identity test, ring)

- **Pixel = body 3's position at any masses.** Decoder note: w = λ/ρ = (u − δ) + iv with δ = (m₂ − m₁)/(2(m₁ + m₂)) (the owner's
  1-based masses; the code's `offset(m)` is the same number 0-based). At equal masses δ = 0 and the pixel is the offset itself.
- **Stereographic identity test (owner's test 1):** ζ = √(μ_λ/μ_ρ)·((u − δ) + iv), compared with tanα·e^{iβ} of the decoded shape.
  Control arm: the same test with δ dropped. It must **fail at 3:4:5 masses and pass at m₁ = m₂** (both asserted, in the same test
  function; the passing half proves the control only bites through δ). This replaces the "factor 1" control for this purpose; the
  n₂/n₃ swap control stays. Home: `kernel/tests/region_d_plane.rs` next to `check_stereographic`.
- **The ring.** Past the radius where bodies 1 and 2 start within `r_coll`, every pixel is a 1–2 collision at t = 0, reported by the
  ordinary t = 0 collision pass like any other, and a trace breaks there. Test (engine, `field.rs` or `field_record.rs`): a pixel just
  outside the ring (radius measured, not assumed: r₁₂ = √6/√(1+|ζ|²) at equal masses, so |w| ≈ 2×10³ at the default `r_coll`) has outcome
  collision-at-t = 0 with the 1–2 pair id; control arm: a pixel just inside the ring must **not** be a t = 0 collision. The
  radius is solved from the shared constant, and the pass criterion is written before the run.

## 13. Edges and extension: an unbounded affine plane with one point at infinity

- Axes: both u and v are Affine to ±∞ (`edge/table.rs` row: Affine, Clamp offered; no Wrap, Repeat, PoleCrossing, Unfold or Saturate).
  The extension past any finite window is the same formula, so there is nothing to declare beyond Affine. `validate` is Valid everywhere.
- The one missing point is ∞ (the 1–2 collision). It is not a pixel at any finite zoom; the pixels with |w| past the ring (section 12)
  are the neighbourhood of it and are one flat t = 0 collision colour. Nothing is Blank: the guard is the collision outcome, not a mask.
- **Zooming out to cover the whole sphere:** the sphere is the plane plus ∞, so a window of half-width H shows the sphere minus a cap
  of radius ≈ 1/H about ∞; the ring is only reached at H ≈ 10³. It needs **no new edge kind and no second chart**: only the f32
  tile coordinates must stay exact (the spine's signed lattice is exact at any level) and the window must allow half-width to ~10⁴
  (checked in the zoom-limit constant, not changed unless the measurement says so). The far field is dominated by the ring colour; the
  picture of "the whole sphere" is the shape-sphere chart's job (the latent chart reaches ζ = 0 and ∞ only as z_α → ∓∞).
  Open measurement, reported not blocked on: a render at H = 10³ to show the ring is where the section 12 test says.

## 14. GPU live field (in scope)

The WGSL decode of `ThirdBody` exists, so the GPU path is the same decode trait as Part A on the GPU side of one-march's seam. It lands
with one-march PR 2 if that has merged, or in this build's second PR (section 17) if not. The pass criterion is CPU/GPU agreement
within the stated tolerance of the existing field-agreement test (a new `ThirdBody` row in the existing GPU test file, with its control:
the same test with the GPU masses perturbed must fail). `kernel-wgsl` should stay green (no kernel decode change); if kernel-translated
code does change, it is left red and said in the PR body.

## 15. Landmarks and the equator through the line-engine overlay pass

- Drawn by the line engine, toggled from the Overlays menu (`explore/overlays_menu.rs` → `Overlays` in `render_state.rs` → `app.rs:1969`
  → `lines.rs:449`); the GUI paints nothing itself.
- The line engine has only CPU polylines: no point marker. Needed primitive: a `Marker` model type (position in chart units, glyph
  kind, size in points, optional label), a glyph tessellation in `render/src/lines/draw.rs` (ring, cross and disc, drawn like a stroke
  so it shares the pass's ordering and clipping), free-text label placement (today a label is always a numeric value), and a style in
  `Library`. Test: marker lands at the pixel the chart's own forward map gives (control: offset by one marker radius must fail).
- The equator v = 0 is an ordinary polyline; collision points, Lagrange and Euler points are markers. At unequal masses the landmarks
  move (Euler by the quintic); the equator stays v = 0.

## 16. State map end to end

1. A pixel (u, v) → `ThirdBody::decode` (w = (u − δ) + iv, canonical, I = 1, at rest) → a state. 2. The march → a later state.
3. Placement: `place()` with a new `Leaving for ThirdBody` (in `project.rs`; shown mask 0, since ThirdBody's ρ→0 is the only exit),
   through `ByKind for ThirdBody` (`by_kind.rs:774`, unclamped signed `plane_at`). ρ = 0 is non-finite → unplaced → the trace breaks and
   the existing ring marks the exit. Before `Leaving` exists, `ThirdBody` can only use the nearest-point route (`Nearest`).
4. Hover (`hover/path.rs:233`) takes the chart generically so a trace places on either chart; the four results of a projection (on the
   chart, left the chart, past a bounded edge — none here, undetermined) all have a defined reading.
5. **Chart position node** (`principia_state_map.md`, SM11): not built for any chart; the build does not add the stain node. What it
   would need from this chart is exactly steps 3–4, which are built, so the node is purely a colour-pipeline job, not a chart job.
Test: encode then decode round trip within f64 tolerance at 4 ε (existing `region_d_native.rs` pattern), control: a different mass.

## 17. Registry, repetition, morphing, saving, and build split

**Repetition (#280, planned as if merged).** `Repetition::none()` on u and v (not repeating; no mirror, no pole). The chart has a
symmetry group (S₃ × reflection at equal masses; only the reflection v → −v at unequal masses) but #280's `Repetition` is per axis and 1D,
so a 2D symmetry is **not declarable** and none is declared; mirrors are not used for reuse yet, so v → −v is not exploited either.
A reuse type for 2D symmetry is a separate future piece (out of scope, noted for the owner).

**Registry row.** `ThirdBody` becomes the last entry of `kernel::chart::REGISTRY` (a digest row, an `edge/table.rs` row, a saved-chart
parent index, and the pair rows in `chart_authoring/registry.rs`).

**Morphing and the homotopy system.**
- A chart takes part in a morph through the single `Leaves::decode` returning a signed state (`blend.rs:73-77`); the blend is per block:
  μ_k = ln(m_k/m₀) linear, n̂ on the great circle, momenta linear, ends exact, `M01_TINY` guard. So a path between the free-fall plane
  and the latent chart (or another saved chart) exists with **no new code in `path/`**, once it has `ChartLeaves`.
  `ChartLeaves` needs `KernelMap::of(&ThirdBody)` (the registry row) and refuses a tilted curved view (`blend.rs:144`), unchanged here.
- **ζ = tanα·e^{iβ} as a based homotopy with a closed-form frame family: not claimed.** No closed-form based homotopy exists between any two
  charts in the repo; the only based path is the numerical offset-form locked blend (`anchor.rs`). The latent chart reaches α only through the
  sigmoid, with ζ = 0 and ∞ at z_α → ∓∞, so a based morph anchored at the Euler point ζ = 0 is **impossible** (Theorem 7: both ends must
  contain the anchor). The anchor must be a regular point (or use the sliding anchor, Theorem 8, with the retraction onto the latent
  chart's image). Delivered: the numerical locked blend, with tests in `path_lock.rs` (the existing `RegionDLeaves` workaround there is
  replaced by the registered chart).
- **Lock and anchor across a switch.** `Segment::locked_switch` needs `a.anchor` (15 words) and the target's leaves; with `ThirdBody`
  registered, `anchor::nearest` works for it as a kernel chart end. The GUI's switch under a lock still takes `chart_switch`'s labelled
  jump (`plan/KNOWN.md`: leaves are missing in the gui adapter); wiring that adapter for both directions is part of Part D.
- **Save view as chart.** `ParentParams for ThirdBody` (words: m[3], q[4], centre[2], half[2] = 11 ≤ `SAVED_PARENT_WORDS` = 20), so a
  saved curved chart may have this chart as parent instead of being refused; `SliderSpan` and the tilt target spans are added for it, and
  hidden coordinates 2..8 (q̄ components and the two mass offsets) are checked against the saved-tilt chain limit. Test: save, load,
  equal state words; control: change one parent word and the equality fails.
- **Masses in a morph.** Masses blend in μ = ln(m_k/m₀) like any other chart: two free-fall planes of different masses morph through
  the intermediate masses (the pixel stays body 3's position at the morph's masses); the chart's masses are parameters of each end, not
  blended parameters.

**"Adding a chart" checklist** (goes into `docs/design/principia_chart_composition.md` in the build PR): every chart declares its edges
(`edge/table.rs`), its repetition (`Repetition` per axis, or none), a registry row, how it takes part in a morph (`Leaves`/`KernelMap`,
and `ParentParams` if it can be a saved parent), its state map (`ByKind` + `Leaving`), its overlays (landmarks, equator), its picker
entry, CPU and GPU decode with an agreement test, and the tests with controls.

**Build split (ordered PRs, one at a time).** PR 1: Parts A, B (the chart in the march on the CPU, registry, edges, sim key), with tests
1, 2 and the ring test. PR 2: Part C and the GPU field (or in one-march PR 2), tests 3–5. PR 3: Part D (picker, marker primitive,
overlays, morph/save wiring) and Part E (the render and screenshots). The plan file rides with PR 1; PR #294 is closed when PR 1 opens.
