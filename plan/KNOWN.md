# Known gaps and open findings

Carried over from the old repository's review follow-ups and open threads. Fix one when you're in that code;
delete its line when it's done.

- **The refinement stop floors a band wider than a coarse texel, where a split would find its edges.** On the moving
  pulse at its widest (`adaptive/tests.rs`, boundaries 2–4) a level-1 quad is 25% unresolved, and so is its box in the
  root, so the area exponent is 0 and the quad stops as `Floor`: 13 quads where prin-rs's pulse peaks at 85. The stop
  reads the fraction unresolved, which a band wider than the box's texel keeps under a split; reading the band's
  edges needs another measure of gain.

- **No occupant passes the collinear problem's exact binary collisions, so the Mikkola–Hietarinta chart is defined but
  not marched.** Every start of the collinear problem meets repeated head-on binary collisions. Under the default `r_coll` each ends at the
  first meeting, a collision; at `r_coll = 0` (f64, RK4, horizon 5, 9 pixels of the chart's window) Heggie and
  Aarseth–Zare end `sim_failed` and logH `running`, its step budget spent: 0 of 27 marches end `bounded` or `escape`.
  `MikkolaHietarintaPreset::marchable` refuses, and `collision_radius`'s `exact_collision_refused` fails the day an
  occupant passes, which is when the refusal lifts.
- **On the isosceles section the exact head-on meetings pass, at f64 only, and Heggie fails on more of them than
  Aarseth–Zare.** On that section (`kernel::chart::isosceles`, equal masses, a 16 × 16 grid of the half-disc, 202 starts, RK4, `r_coll = 0`),
  at horizon 20: at f64 Aarseth–Zare ends 173 bounded, 5 escape, 18 running, 6 `sim_failed`, and Heggie 126 bounded,
  1 running, 75 `sim_failed`; at f32 Aarseth–Zare ends 131 and Heggie 113 `sim_failed`. At horizon 50, f64: Aarseth–Zare
  158 bounded, 10 escape, 24 running, 10 failed; Heggie 91 bounded, 110 failed. Where both end bounded (123 at
  horizon 20) their final positions agree within 1e-3, `|ΔE/E| ≤ 1.2e-7` and the mirror holds to 1.7e-9. The failures
  near the circle and near `(Q₁, P₁) = (1, 0)` are the triple collision; Heggie's in the interior are not (one row,
  `P₁ ≈ 0.19`, fails 13 of 16 where Aarseth–Zare decides 15 and runs one out of budget). So the isosceles preset is CPU-only at f64 under
  Aarseth–Zare, with no sim-key chart id or GPU decode.
- **The time-axis chart is held and read out by the GUI, but the figure does not draw it.** The state
  (`RenderState.time_axis`, undoable entry), the controls, keys, badges, hover, lock and builder are built and tested
  without an adapter (`explore::time_mode`). What needs the real field service and a GPU adapter is one piece:
  drawing the axis on the figure (rows from `engine::field::rows::Column` driven through the real march, its ticks and
  `paper scale differs` drawn on it) and its screenshots. No GUI writer of the export block exists to call
  `TimeAxis::export_block`; it is wired when the export window writes `range_policy`.
- **The symmetry filter is not yet on export or in the legend.** The toggle, its chart defaults and the overlay are
  built (Overlays ▾ › SYMMETRY, `gui::explore::symmetry_overlay`). The Export window's own toggle and the sidecar's line
  are owed by the Export & share window (TASK-M8-32) when the export writer exists: the line is `engine::chart_authoring::symmetry::canonical_statement` of the
  mask's `declared`, the pixels `view_mask` of the exported view. The legend's line is
  `symmetry_overlay::Cache::legend_line(sim, span, on)`, for the real-engine legend to draw. Region D's swaps need a
  frame whose domain is the lens, with its paper preset; the free-fall plane declares the mirror only.
- **The Sequence has no window to draw in.** `time_mode::sequence_lane` and `keyframe_playhead_policy` give the Playhead
  lane's and a keyframe policy's dimmed standing and are tested, but nothing draws them until the Sequence window exists.
- **Two stains can still hand a browser a NaN constant.** Chrome's WGSL compiler folds `bitcast<f32>(<u32 constant>)` and
  rejects a NaN result; naga accepts it, so native never shows it. `crates/render/wgsl/table_route.wgsl:176` still writes
  `bitcast<f32>(0x7fc00000u)`, and `crates/render/tests/stain_graph.rs:793` hands the assembler a user stain with the
  same spelling, so a user-authored stain with that constant fails to compile in the browser. Read `canonical_nan()`
  instead.
- **Escape from a binary fires late.** The shape point of a hierarchy keeps turning with the inner binary's
  phase, so the chord over the 0.4 window falls only as `1/d`, `d` the third body's distance. Measured on
  `fixtures/escape/hyperbolic_ejection.toml` (masses 1, 1, 1, a circular binary of separation 1; not the kernel's
  `M = 1` gauge, and `shape` takes the masses as given): the chord is `0.558/d`, below the provisional
  `tau = 1e-3` only at `d = 558`, so it fires at `t = 529`, not by 20. The coefficient is the fixture's: it is
  `2·√(μ_ρ/μ_λ)·(a/d)·2 sin(0.2·ω)` for a circular binary of separation `a` and angular speed `ω`, at most
  `4·√(μ_ρ/μ_λ)·a/d`. Systems that fly apart settle much sooner (the app's start view: every sample by `t = 32`).
  The golden frame (horizon 3) has no escape. In plain words: within the app's horizon of 50, a single body
  leaving a binary is in most cases still drawn as `bounded`, so the bounded region of a picture contains
  escapes that are not labelled yet; only starts that fly apart and escapes from tight binaries are caught.
  `tau` and the window are provisional. The re-validation (TASK-M3-34) measured, on 64 × 64 of `config stability`,
  `config basin` and `deep interior`: at `tau = 1e-3` precision 1.0000 and recall 3.4% (config) and 14.8% (deep
  interior) against check 2's ground truth; no false positive at any `tau` up to `1.353e-2`; the gap between escapers'
  and bound runs' `|Δn̂|` is 1.08× pooled, 1.9× and 2.4× by the claim's statistic, not 383×. Its criterion, written
  before the run, did not set a new `tau`, so the owner decides (the PR's "For the owner").
  Burrau (PR #29, TASK-M3-24) is an instance: the march and the RK45 reference both leave the lightest body unbound
  from `t ≈ 59.6` of Szebehely & Peters' units, but the chord's envelope is `≈ 0.85/d` (log–log slope `−0.97`
  against the escaper's distance `d`), so the escape label fires at `t = 157.6` at `tau = 1e-3`, in `[50, 100]` from
  `tau = 3e-3` (96.5) and by 65 only from about `5e-2`, which has false positives. Since escape-live-label the default
  rule is Fewbody, the label live: Burrau's first label is at 77.2 naming body 0 and its live label at the horizon is the
  same, so the two Burrau label tests run again. Under the live label the closure rule flickers: on a single escape
  from a binary its chord crosses `tau` with the binary's phase, so its live label switched 23,991 times on 1,820 of
  the re-score's trajectories and stays correct on 1,128 of 7,450 escape truths.
- **The escape rule fires on a bound system with a light, slow inner pair.** `E_rel` tests one body against the
  other two as if they were one mass, whether or not they are the bound pair. Measured: masses
  `(0.001, 0.001, 1)`, the light pair on a circle of separation 1, the heavy body at 400 on a circular orbit;
  every pair bound, total `E = −3.0e-6`. The far member of the pair is the farthest body (`d = 400.10` against
  400), its `E_rel = +1.2e-4`, and the window chord is `4.5e-5`, so `escape` fires at the first window mark
  naming that member. At `d = 300` and 150 it does not (`E_rel < 0`). For a light equal pair, each of mass `m`
  at separation `a`, on a circular orbit at `D` round a heavy body `M`, it fires for roughly
  `0.34 < m·D/(M·a) < 0.5` (the physics review's band: below it the far member's `E_rel < 0`, above it the heavy
  body is the farthest and is bound); the measured case is at 0.4, and 300 and 150 are 0.3 and 0.15. For the
  same reason, when a heavy single leaves a light pair the escape's `detail` can name a member of the pair.
- **A stepper's collision test steps over `r_coll` inside one block of `none`.** `N_sub` is chosen from the separation
  at the block's start (once per block of `dt_step`), so an encounter that begins
  and ends inside one block is taken in a few substeps that jump across `r_coll`, and the sample is labelled
  `bounded` or `escape` instead of `collision`. Measured on 48 fuzzed ICs (`tests/terminal.rs`'s totality seed),
  KDK at `N_max = 64`: at the production key (`dt_step = 1e-3`, `r_coll = 1e-3`, 10 time units) 9 collisions,
  against 18 at `dt_step = 2.5e-4` and 17 at `1e-4`, where the count has converged, so about half are missed. At
  `r_coll = 0.01` over 30 time units: 1 at `dt_step = 0.02` (`N_max` 3 and 64 alike), 20 at 0.005 (12 at `N_max = 3`)
  and 30 at 0.002 (29). The engine's field marches Heggie, whose collision test runs after every regularised step,
  so the shipped picture is less exposed; the steppers are the occupants affected.
- **The inverse encode's T2 range.** `docs/contracts/principia_inverse_encode_contract.md` Part 1 still
  requires E's representative in `[0, 2π]`, but under the offset link `β = z_β + π/2` (which keeps z = 0 at
  the equilateral) the inverse returns β below π/2. The contract needs restating when the decoder's mirror
  step is removed.
- **`validation::heggie::decide_fd` indexes its table's first row unchecked.** No caller passes an empty
  table; it should return an error rather than panic.
- **The radial-collision gate's failure path is tested only through its helpers.** No test runs a faulted
  passage through the whole gate. Add one before relying on the gate at a checkpoint.
- **Windows Vulkan:** four suites are reported rather than asserted on the PC runner, pending the NVIDIA
  driver investigation (see `win-gpu.yml`).
- **The shipped math mode's error is not yet measured.** The GPU fuses and reassociates (TASK-M4-48), so whether a
  backend contracts `x * x - c` to one rounding no longer decides agreement; what matters is the error against CPU
  f64, which TASK-M4-48 measures and TASK-M4-47's three-arm test bounds structurally. Until both run, the GPU's error
  is unmeasured on every backend.
- **The docs carry old ruling ids and *Was* blocks** (about 10,000 ids, 900 blocks across `docs/contracts`
  and `docs/design`). They are correct, just noisy. Clean a passage when you next edit it; don't run a
  mechanical sweep, because the reasons in them matter.
- **Test file names** (`qa_TASK-…`) are historical. Rename when touched.
- **What was run at import** (Linux, lavapipe): fmt, clippy with and without `controls`, every lint, `xtask
  controls --list`, and the ledger, validation, kernel and engine suites, plus the xtask and render tests the
  move touched. **Not run:** the GPU-kernel suites (they need `cargo xtask build-kernel`, which CI's
  `gpu-kernel` job runs on main), the GUI's and the remaining render and xtask tests (CI runs them on the first
  PR), and the WSL trust tests that need `ssh-keygen`.
- **The lock's gate test does not run every G9 pair through its tilt and slice** (TASK-M2-65, PR #59). It runs latent
  to latent, the mixed chart to the mixed chart and latent to the mass simplex at rest (the rest chart's end untilted);
  latent to the exponential shape sphere and the `(L_z, K)` chart to latent run only as locked morphs; a mixed or
  invariant chart to a rest chart and to Burrau do not run through the gate at all. Region D waits on TASK-M2-68 (an
  ignored placeholder in `path_lock.rs`, whose control is a bare panic because the controls lint needs one per test).
  The time-axis pair runs its time arm and the IC arm of its anchor only on the ends, not through the blend's frames:
  the time and the latent parts are carried beside each other (`engine::time_path`). The gui's chart switch under a lock still takes `Segment::chart_switch`'s
  labelled jump; `Segment::locked_switch` needs the chart's leaves in the gui adapter.
- **The GPU path does not read the stop option** (`SimUniforms::stop_on_escape`): neither the dispatch nor the WGSL
  kernel carries it, so the CPU and GPU fields agree today only because `SimConfig` cannot set it. The GPU path must
  read it before `SimConfig` can set it, or the two fields will disagree.
- **`CustomNodes::answered` (render::custom) only matches fully custom nodes**: an edited built-in is never answered, so
  the window calls `problem_of` directly for it.
- **The Stain preview has no shape-sphere view.** render_gui_spec §1 names the slice as the preview's default and a
  shape-sphere preview as its toggle; only the slice is drawn (`gui::stain::preview`).
- **The preset library is partly built** (TASK-M7-17). Built: the preset files (`render/presets/`), the loader, locked
  debug presets that fork on the first edit (`engine::contract::stain::preset`), the catalogue's outcome entry reading
  its file, the addressing presets, two bivariate presets (Outcome × FTLE, Outcome × t_end), and the window's side: the
  library by group with a lock badge, every stain edit through `Loaded::apply`, the measure shown. Not built: the
  tile-index and sample-index grey presets (`ctx.tile` carries no index; adding one moves every assembled text); the
  debug views generated from the ledger, which keep the catalogue's one wiring rule (`presets::named_view`) rather than
  one file each, and which §9.6's six groups file all as diagnostic; the other bivariate presets (the shape-sphere n̂ ×
  FTLE, × diffusion, × ensemble spread and × t_end); the `fuzziness` and `map_gradient` effects (a node sees one
  fragment, so the map gradient needs a pass over the colour buffer; neither is a stain node now); the OKLab-uniform swatch set listing.
- **The stain library lacks part of `stain_editor.md` §4e.** Not built: the quad lanes (index, level) as source fields in
  the shipped library, so the UV and quad-index presets still carry their own WGSL; site colours taken from a ramp and
  sites placed on a ring; the Fibonacci preset holds 32 sites, the node's cap, where the design asks for 48; the inspector
  has no editor for a list, a lookup table or an image setting, so a palette's own swatches, a curve's points and the
  plane blend's sites cannot be changed there. The payload does not hold the escaping body, the escape direction, an
  eight-class word or a continuous time to event, which the picker lists as absent.
- **The GPU's held decode and the CPU's give different tags.** On main and after PR #147, the decode stage's held
  decode on the GPU (Metal) under `E* = 5`, `L* = 0.3` on the latent chart gives a different `DEGENERATE` tag from the
  CPU's f32 `sample_held` at 2,935 of 4,096 points, though the hold's tags are meant to be exact. The 1-ulp GPU/CPU
  differences of the decode feed the exact tests, so some flips are expected, but not that many. Nothing dispatches a
  held GPU decode yet; fix it before the GPU hold is wired into the app. Measured with a scratch diagnostic (PR #147's
  `zz_hold_diag`, not committed). To reproduce, use the chart `z₀ = (0.1, −0.2, 0.3, 0.05, −0.1, 0.2, 0.15, −0.25)`,
  `q₁ = 0.3·e₀` and `q₂ = 0.3·e₁`, and a 64 × 64 grid of `(u, v)` over `[−0.9, 0.9)²`. Dispatch
  `DecodeStage::<LatentDefaults>::dispatch_uniforms` with the energy row `stage::decode::hold(Some(5.0), Some(0.3))`,
  then compare its tag words with `stage::decode::tag(sample_held::<Latent<f32>, Defaults, f32>(…).degenerate)` at
  each point.
- **Region D's native-coordinate test lacks two Anosova 1969 cases.** Row 1 at (3, 1, 1) and row 1 at (3, 3, 1) are in a
  paper the repo does not hold (`region_d_native` runs row 1 at (9, 3, 1) and row 51 at (3, 3, 1)). Add them when the
  paper's Table 1 is transcribed.
- **The extended-chart table is tested on the warped mapping only.** `engine::backwards_table_extended` unfolds the
  spin edge of the warped `InvariantLE`; the linear option's period in `L_z/L_max(E)` has no chart decode to look up
  yet, so its period-equivalent cells are not exercised. Add that arm when the linear chart decodes.
- **The f32 encode's clamped latent coordinate differs from f64's near a link's clamp.** `1 − ε` is not one f32 number,
  so the logit's clamp is `z` = 7.219 in f32 and 7.254 in f64 (13.745 and 13.724 for a momentum link), and the plane's
  Gram solve carries the difference into the other coordinate: 54 of the 330 chart-and-state cases in `one_projection_agreement` (latent and mass simplex)
  differ by up to 39 052 f32 eps in the decoded state (held there only to a regression bound). Find whether the f32
  clamp should be placed on an f32-representable value, and the point's accuracy near the clamp that gives.
- **The GPU edge walk has nothing to label.** The stage decode never refuses a pixel the f64 chart accepts: on the GPU
  job's lavapipe, 148 470 pixels gave no refusal and no band refusal. A GPU arm of the f32 band label needs a refusal in
  the shader first; the CPU arm (`kernel/tests/f32_band_label.rs`) stands.
- **Every pair runs on the GPU, each in a module of its own** (`engine::variants::plain_entry`; `cargo xtask build-kernel` writes `target/spirv/variants/<regularisation>/<stepper>/survey[_ftle].{spv,wgsl}`), the pair table's measured-bad ones too, with the CPU's warning, each module one entry on the one loop, chunked at
  landings. The FTLE entries (the `none` pairs') march the loop with the shadow as its co-march, whole and
  unchunked: the shadow's state between chunks is not kept in a slot. A regularised pair has no FTLE entry, and on
  the CPU its FTLE reads invalid (`has_ftle` false): its joint shadow step is not built (TASK-M3-74). The trajectory
  interface (`engine::trajectory::Integrated`) marches Heggie × RK4 whatever the sim key names.
- **No export carries the line system.** The styles, contour sets and landmarks (`render::lines::model::Lines`) are the
  window's own and not in `RenderState`, so a shared picture opens without its lines. In `RenderState` they are tier 2b.
- **Recreating a record is not yet wired into the GUI's record reading.** `engine::embed_payload::recreate` and `Recreation::reuse_stored` have no caller outside tests, so a refused record or a stored payload not to be reused is not yet acted on by the app. `reuse_stored` reads the schema version alone: before a stored payload is reused, a different march identity must block it too.
- **The app's shared picture does not say how many samples or which backend drew it.** The ensemble's `E` and `N` are tier 1 in the design, and only the typed record (`engine::embed_payload::Settings`) holds them.
- **The kernel's `stage::decode` entries (`*Defaults::ENTRY`) are still compiled per chart.** No pair is baked in the engine any more (the lowering names a registered chart, nothing counts entries), but the entries stay as the GPU's test and parity entries (`baked_cap_gpu`, `region_d_variant_gpu`, the decode-stage cross-backend checks). Deleting them is a kernel change with a WGSL re-emit, and takes those GPU tests with it.
- **The GUI still holds chart code of its own** (one chart system, the last of step c). Its saved-chart record
  (`gui/src/explore/manifold_view/saved.rs`: `SavedChart`, its settings JSON, `holds`, `split`, the active-chart mark)
  sits beside `engine::path::saved::Saved`; the engine refuses pan, zoom and tilt of a `Map::Saved` view, so a saved
  oblique chart is still edited as a latent plane. The compass's slice (`compass::slice`) is not the slice leaf
  (1.6·10⁻³ apart on a tilted plane, `chart_path_consolidate::path_slice_not_merged`). `Out::agreeing` reads a tilt's
  angles back from a basis the GUI wrote. The pin's address is read from `z_locked` by `manifold_view::chart_coords`,
  the engine having no inverse of `lock::point`. The leaves for pan, zoom, control and tilt are given the plane alone;
  `Out::sends` turns their basis edits about the pin through `leaf::rebase`.
- **Nine long kept orbits draw slower than a 60 Hz frame.** At horizon 50 on a 4-core machine with a software renderer,
  release build, a GUI frame's CPU time is 1.1 ms with no orbit kept, 26.9 ms with nine (204,560 points) and 54.3 ms
  while the plane tilts. The still frame places nothing, so its cost is the drawing; what the tilt adds is not
  explained. The browser build also places the lines on the page's thread, 24 to 57 ms each as timed natively.
- **Under momentum links other than the default ones, a trace is placed as if they were the default.** Every vertex is
  encoded with `kernel::generated::links::Defaults` (`engine::hover::path`), so the line is off the pixels the view
  shows; encode with the view's links (`engine::field::links`). `Sample.ic` is written by the same encode, so what
  still opens a sample by it (the Inspector) gets a clamped start where the default links don't reach the state; the
  traces and the Trajectory panel use `Sample.start`.
- **The line engine is built to the boards except the trace and a few settings.** Not yet drawn in the real app: the trace's icon sets, fade and sound (the trace sessions); the area contour set (the records carry no triangle area, so the second default set is the starting closest-pair distance); the Print preset's through-the-medium drawing order; colour-vision simulation of the lines (no mode in the render state yet); the lines' settings are not saved with the view. The web build of the lines is unverified (no wasm target on the build machine).
- **The extreme-mass-ratio chart's f32 energy drift below 10⁻⁴ has no known mechanism.** With one small body beside two large ones, `decode_blocks::mass_ladder` reads f32 drift 5·10⁻⁵ at 10⁻⁵, 6·10⁻³ at 10⁻⁶ and 0.14 at 10⁻⁷ while f64 stays under 10⁻⁹ to 10⁻⁷; the chart clamps f32 at −4. Refined four times (64 steps of period/64) the f64 drift at 10⁻⁸ falls from 5·10⁻⁸ to 1·10⁻¹⁰, so that failure is step control; the f32 drift and the f64 drift at 10⁻⁷ do not fall (3·10⁻¹⁰ either way, f32 0.2 at 10⁻⁷ and 10⁻⁸), so they are not step-limited. Ratios above 0 (body 1 or 2 the large one) are unmeasured and clamped at 0.
- **The hatch and the decoded image can disagree.** The axis extension types (`kernel::chart::extension`) hatch the
  mass simplex's negative-mass pixels and the invariant warp past its spin edges and below `t = 0`, while the
  evaluator's edge kinds (`engine::edge`) saturate the simplex and clamp the invariant there, decoding a system. Nothing
  in the app calls the classifier yet; its first consumer must pick one of the two, or the hatch and the decoded image
  disagree on the same pixel.
- **The free-fall plane's Compass panel and hover readout still read the latent chart.** On that preset the panel
  and the hover show latent coordinates, not the plane's (ξ, η); the other two outcome presets' axes and slice blocks
  probably do the same (not checked). Landmark labels are 0-based (Euler 0 is the middle body 0, as the masses row
  numbers them), where the kernel's landmark check and the plan text number bodies from 1.
- **A constructor drag is integrated through the IC's latent point, not as built.** The sphere's `V₀ · E₀` readout and
  its `t = 0` label are of `C` of the state built (`engine::inspector::constructor::start`), but the app sends every IC
  edit, a drag included, through `PlainIc::latent` (`State::take_request`). Off a collision the two agree to the
  round trip; at the exact collision there is no latent point, and the pane then shows the IC unintegrated.
- **On the 3 × 3 zero view every sample hits Heggie's step cap.** Under Heggie × RK4 to `T = 8` each sample hits the
  per-interval cap 1264–4660 times at Δ_sync = 1/8, and 5–17% more at 0.4. No budget is exhausted and the outcomes are
  the same. Samples 2 and 8 are bounded to `T = 50`, and every sample collides before `T = 200`; under `none` 4 of 9 are
  bounded at `T = 50` and 3 of 9 at `T = 200`. So that view cannot say whether Δ_sync = 0.4 is usable. Unmeasured: the
  per-pixel `d_min` and collision tick under both regularisations, one variable at a time.
- **A drag of `T` past 65.535 restarts the column on every frame after the first.** The stored ticks are rescaled once,
  from the unstretched tick; a raise from a stretched tick is a new run, since chained rescales drift. Keeping a drag
  continuous needs each held tick's original rule.
- **While playing, a view of two or more quads never moves the figure.** A freed slot goes to the first-ranked
  quad not cached or in flight under its exact key (`quadtree::planner::plan`); the playhead's landing moves faster
  than a quad marches, so it goes to the top-ranked quad at the newest landing every time, while that quad's earlier
  jobs are kept (`on_the_way`). The other quads never reach a later landing, and the figure switches only once every
  view cell has one landing (`side::show_quads`), so it stays put until play stops. The fix: don't start a quad at a
  newer landing while another view cell lacks the landing a kept job marches to. Its test: a 4-quad view on the
  stepped source with the playhead advanced a landing every few polls draws a second landing; its control, today's
  planner.
- **The trust rule is unmeasured where it acts.** On the replay lattices the step-5 stop floors nothing, so no Floor is
  there for an untrusted block to be refused (`adaptive_measure trust`: 0 refused on both views). And a fixed
  `refine_error_ratio_trust` flags more of a deeper lattice: the median `error_ratio` holds near 1, but the untrusted
  share rises from 0 to 27% (near-field) and 2% to 15% (sea) from lattice 3 to 8. Its p90 grows about 1.9× a lattice,
  about 1/cell: σ_E(0) shrinks with the cell while the integration error does not, so the share grows without bound.
- **`error_ratio` misreads a σ_E(0) of 0 or a few ulps.** Copies whose f32 `E_0` are equal give NaN, read trusted
  however far `E_t` spread; a σ_E(0) of a few ulps makes the ratio rounding noise, read untrusted. Both reach an
  energy-normalised view (every `E_0 = E*`) and cells past the f32 floor. The fix: read `s0 = 0` with a spread `E_t`
  as infinite, and floor σ_E(0) at a few ulps of `|E_0|` or mark normalised views as no meter; a test for each.
- **The integration floor never fires on the measured views.** It reads the separation floor (`floor_hits > 0`), not
  `saturated`, which the entry-cap hit sets on every regularised copy. On lattices 3–8 of both replay views no copy hit
  the separation floor or the interval step cap, so no block reaches the floor (`adaptive_measure integration`). Under
  default settings it is all but unreachable: Heggie's floor signal needs a regularised separation `|Qᵢ|²` or `dt/dτ`
  below 1e-37 (f32; 1e-300 in f64) at a step point, a near-exactly collisional orbit, the singularity the
  regularisation removes. Once a signal that fires is wired in: the f32 and f64 thresholds differ, so it needs a
  CPU/GPU agreement test; a partly budget-exhausted block still counts its exhausted footprints in the shares, and the
  parent's box in `persists` has no blind test. The entry-cap rate (median 0.66 near-field, 0.55 sea) runs the other way: a footprint whose copies hit the cap more often
  resolves more often under refinement (AUC 0.41 and 0.35 for staying unresolved). What marks a footprint the
  integrator cannot resolve under Heggie is open: the calibration traces on near-collision fixtures are not built.
- **In the browser, Listen's sound is computed on the page's own thread.** cpal's browser output calls back there, so a
  long frame or an analysis can leave a gap in the sound; an audio worklet would give it a thread. Heard in Chromium
  only: Safari may refuse the audio context, which is opened from a frame rather than in the click.
- **Starts at or beside the equilateral triangle at rest can pass through the triple collision unlabelled.** On the
  `z_α`, `z_β` plane, `z = 0` and starts up to 0.002 from it end "bounded" at `t = 60` with the bodies flung out to
  between 900 and 270,000 starting radii, at an energy of −0.19: the march steps through the meeting, at `t` near 2.53. Other starts as near
  are labelled a collision there, as are those from 0.008 out, or a plain escape.
