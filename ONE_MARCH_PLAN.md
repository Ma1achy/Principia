# One march for the CPU and the GPU (plan only, no code)

Rule: the two backends have the same features; the only difference is where the physics kernel runs. One
implementation of every system above the kernel dispatch.

## 1. What exists (checked against main `7f7e58e` and #275's branch)

All six audit claims hold. Corrections are marked.

- **CPU march, sync-boundary grid.** `Marcher` (`engine/src/field.rs:503`, `new` :514, `carrying` :~566) decodes one
  sample and calls `occupant::bind` (`field/occupant.rs:143`: 16 pairs, `check_cpu`), which calls `sample_under`
  (`field/record.rs:~370`) over `Grid` (`record.rs:263`). Any escape rule, the word, and supersampling copies
  (`Cpu::copies_on`). A sample runs to the horizon in one call; the pool maps samples (`Cpu::field_on`, `stored_until`
  checks `Cancel` between samples only).
- **GPU march, macro-step grid.** On #275, `field/gpu.rs`: `Marching` trait, `Lanes` and `Device`. It refuses any rule
  but the default (:132) and any pair without a survey variant (`NoGpuVariant`), writes the word `FGW_UNBOUND`, counts
  steps on the macro grid, and requires a square `QUAD_SIDE·2ⁿ` grid (:96). It marches a row of quads per
  submission, which is the only cancel point. The kernel entry is `kernel/src/stage/survey.rs:349`
  (`march_ordinary::<A>`); the copy index is a uniform, one dispatch per copy.
- **Correction: a CPU chunked march already exists.** `engine/src/chunking.rs` `Marching` (`round(pool, work)`,
  `settled`, `states`, `carried`) runs `survey_chunk_lane` on the host, tested by `tests/chunked_march.rs`. Only
  `Survey::run_chunked` (`flat_grid.rs:692`) and that CPU twin exist, both default pair only (`check_default_only`),
  both used by tests and an example. Nothing in the app calls either.
- **Schedulers.** `FieldService` (native, threads) and `Stepped` (`gui/src/real/stepped.rs`, one sample at a time
  inside `FRAME_BUDGET`) with `progress.rs` `STRIDES [8,4,2,1]`; `side.rs` `schedule` :515, `settle` :590, `deliver`
  :643 branch on `stepped` or `service` in each. The browser is CPU only.
- **#275's tier branches.** `Backends{cpu,gpu}` (`field_service.rs:277`), `TileKey::on(tier)` (`tile/cache.rs:58`),
  automatic fallback (`side.rs:665`). `gui/src/real/mod.rs:179-233` builds the `Payload` from CPU `Stored` fields
  (`has_ftle:false, has_word:true`) or from outcomes alone (`has_word:false`); the GPU's `FGW_UNBOUND` word fits neither.
- **Hover.** #270 `hover.rs:191` uses `Marcher::new(..)` then `traced`/`decoded`; `trajectory.rs:556` calls
  `field::marched` directly (the same march, not the `Marcher` type).

## 2. Target shape

```
trait Dispatch { fn advance(&self, batch: &Batch, slots: &mut SlotBuffers, substeps: u32)
                  -> Result<Poll, FieldError>; }       // Poll::{Done, More, Pending}
struct Lanes { pool }      // host lanes of the kernel entry, on the engine pool
struct Device { wgpu }     // native and WebGPU in the browser
struct Field<D: Dispatch>  // decode, slots, schedule, cancel, progress, records, supersample copies, trace
```

- **One kernel step: a fixed work count per call.** `march_slot(slot, n)` advances a slot by exactly `n` counted
  steps and returns, wherever that leaves it: never "until the next boundary", which gives lanes variable trip
  counts and costs the device its occupancy. Where the next step would pass a boundary `t_k = k·Δ_sync`, the step
  that lands on it is the one the CPU takes today (the regularised occupants' clamp and landing solve, which
  already end the clock on `t_k` exactly); nothing new is shortened, because a new shortening changes bits. At
  landing the slot writes its boundary record (state at `t_k`, Welford and readout samples, escape sample, word) and
  carries on inside the same `n`. Slots therefore sit at different physical times between calls; every recorded
  state is on the shared grid. The unit is a counted `regularised_step` (a landing's retakes are counted steps);
  `none` pairs count one stepper step of `dt_macro/N_sub`, with `N_sub` fixed at macro-step entry. The CPU takes
  exactly this step; `sample_under` becomes `march_slot` to the end. Survey variants extend to every (pair, rule,
  word) the CPU has.
- **`SlotBuffers`** (SimState words, word, carried, descriptor) are the one record store and the cache body. The
  trait signature gains `Poll` instead of the proposed `bool`: a browser readback cannot block, so `Device` returns
  `Pending` and is polled next frame. Lanes never returns `Pending`.
- **Grid shape.** `Device` pads any `w×h` to whole quads internally; callers never see the square limit.
- **Live loop.** `Field::step(budget)` advances every unsettled slot by `n` counted steps in place; each frame
  reads `snapshot()`: each pixel shows its slot's **latest recorded boundary**, so a close encounter does not hold
  the picture back; the readout reports the **common boundary** (the least over the slots in view) as the playhead.
  Budget: GPU `n` per frame; CPU `FRAME_BUDGET` converted to `n` from the last measured rate; `Cancel` is checked
  between calls. A cancelled field keeps its slots and resumes from them. Coarse-first `STRIDES` becomes the order
  slots enter `step`, not a second loop.
- **Records stay where they were made.** Device records stay on the device for the colouring pass: the stain reads
  the slot buffers directly, with no per-frame device→host→device round trip (the owner's rule: never sacrifice GPU
  speed). `Field::snapshot` reads back to the host only for an allow-listed set: reductions (`QuadReduction`),
  hover and the inspector, and explicit snapshots (save, export, tests). The CPU's `Lanes` upload to the device for
  colouring as today. No other path reads a device field back; a new reader joins the list in this section first.
- **One scheduler.** `FieldService` is the only driver: native runs `step` on a worker thread, the browser calls the
  same `step` once per frame. `Stepped`, `Progress`'s duplicate cursor and the `stepped`/`service` pairs in `side.rs`
  are deleted. The backend choice is a `Dispatch` value; there is no `Backends`, no fallback branch (a failing device
  reports and the user switches), and the payload layout is one function of the slots.
- **Cache.** `TileKey` carries the dispatch id as plain data: Device and Lanes agree within tolerance only, and a
  switch recomputes from the initial conditions. Cache bodies are the live slots, so reuse and resume read one store.

## 3. Order of PRs (each leaves the app working, loses nothing)

#275 is reshaped into PRs 1 and 2 before any of it merges. They are cut from main and take #275's files
(never its branch); #275 is closed once PR 2 lands. Survivors are read from its diff stat; each file is read in
full in its PR. The bound of the aggregate-agreement gate is not yet verified.

1. **Kernel step, `Dispatch`, `Field<Lanes>`.** `march_slot` and extended survey variants (section 2). #275's
   `Batch`/`Marching`/`Lanes` (`field/gpu.rs`) are the seed: renamed `Dispatch`/`Lanes`, over `SlotBuffers`. `Cpu`,
   `Marcher`, `stored_until`, `supersampled`, `trace` are reimplemented on `Field`; their methods stay, so hover and
   trajectory compile unchanged. `chunking.rs` is deleted, its test merged into `field`. App unchanged. Also lands
   from #275, untouched in behaviour: the `variants.rs` additions, the `flat_grid.rs` changes the device needs, and
   `tile/cache.rs`'s key gaining a plain `dispatch` field (`TileKey::on` is not built).
2. **`Device` behind `Dispatch`: the GPU in the app.** The first kernel change in it is the per-slot device entry:
   `advance_work` as the device entry, so regularised pairs, every escape rule and the word run on the device.
   Nothing measures `Device` against `Lanes` before it lands, and other streams wait on it for their device arms.
   From #275: the wgpu `Device` (pipelines, readback, the
   row-at-a-time submission with a cancel check and progress tick between rows, kept as `Device`'s private chunking),
   the Run window switch, the footer readout, `cli.rs`/`capture.rs` flags, `app.rs` device wiring, `ship_modules`,
   module packaging and the CI build-kernel, capture-diff and smoke changes unchanged, and its CPU/GPU agreement tests
   rewritten as section 5's gates. `FieldService` and the browser's `Stepped` each hold one `Dispatch` chosen by tier;
   a tier change swaps it and recomputes. The device check separates the compute dispatch from the draw adapter
   (hardware, else software via `force_fallback_adapter`), so no GPU still gets a canvas; the CPU tier carries the
   FTLE shadow. The GPU now takes every rule, pair, word, copy and FTLE shadow, and any grid
   shape; copies and their merge, the record layout, the payload upload and the collision t=0 pass move into `Field`
   (section 3.1 lists each row).
3. **Live march and one scheduler.** The one kernel resolve (TASK-M5-17, M5-18) lands here. `step`/`snapshot`; `FieldService` drives it natively, the browser calls the same
   `step` per frame; `Stepped`, `Progress`'s cursor and the `stepped`/`service` pairs in `side.rs` deleted.
   App: the picture refines live, native and browser; progressive copies, per-pixel ensemble spread and agreement,
   quad reductions, quad-tree levels and the dispatch-keyed cache land here (section 3.1).
3b. **Checkerboard and transport, after PR 3.** The phase mask is a slot mask in `Field::step` (TASK-M4-11, M4-12,
   M5-23 merged into one line: catch-up at rest, the three-state control, the dt ceiling), and transport (TASK-M5-22:
   pause, restart, loop, the playhead clock). TASK-M4-10 is rewritten as the live loop over `Field::step`, with
   playback speed as dt per second, which moves into M5-21 and M5-22.
4. **WebGPU.** The browser builds `Device` with the `Poll::Pending` path; smoke in `web/skeleton/runner`. WebGPU only
   until PR 5: without WebGPU the page says "needs WebGPU" and the Pages smoke treats that as a deliberate refusal
   (coordinated with #293). That message stands until PR 5 lands.
5. **WebGL2 fallback.** For browsers without WebGPU: physics on the CPU march (wasm, `Lanes`) only; colouring is the
   same stain WGSL through wgpu's GL backend (naga translates WGSL to GLSL ES). The records are packed into data
   textures, and the stain library's one record accessor is swapped for a texture read in the WebGL2 build, so there
   is still one stain implementation and no CPU stain interpreter. The device check gains the WebGL2 case: CPU
   compute tier, WebGL2 draw adapter. The "needs WebGPU" message is then shown only where neither WebGPU nor WebGL2
   exists.
6. **Rewrites of the dependent tasks** (section 7), each as its feature lands on `Field`.

**Deleted from #275:** `Backends` and `set_tier`'s `has_gpu` logic (`field_service.rs:277`), `TileKey::on` and the
backend field's tier meaning, the automatic fallback (`side.rs:665`), the refusal of non-default rules and pairs, the
`FGW_UNBOUND` word, the square `8·2ⁿ` requirement, `check_default_only` for the device, the tests that assert
those refusals or the fallback, and its `plan/` edits (rewritten per section 7). **Behind `Dispatch`:** everything
that touches `wgpu`. **Unchanged:** the build, packaging and capture plumbing.

## 3.1 Parity table (every feature, both backends, one path)

Rule: every feature works on the CPU exactly as on the GPU, through the same code. A feature lives in `Field`
(decode, slots, copies, reductions, payload, cache, schedule) or in the kernel entry; the only per-backend code is
`Dispatch::advance`. Single-sample paths (hover, trajectory) always run `Field<Lanes>` on one sample, so they are
the same code by construction. No row may stay one-sided, and none is built twice.

Read of the checkout (`706ad76`): the only production `FieldBackend` is `Cpu` (`field.rs:361`). The GPU
survey (`flat_grid.rs`, `kernel/src/stage/survey*.rs`) is called by tests only: no decode, no cancel, no
`ICDescriptor`, no path to render `Records`. "GPU today" below means kernel and engine code that exists and is
GPU-tested, not pixels in the app. "Closed in" is PR 2 (Device), 3 (live march, one scheduler), 4 (WebGPU).
"-" in a CPU/GPU column means absent; PR 1 (`Dispatch`, `Lanes`, the resumable step) is built and not a closer.

Shared test form: each row's test runs on `Field<Lanes>` (the CPU path), and its control is a deliberately broken
input that must fail it. PR 2 adds the same test on `Device` within section 5's tolerances.

### Supersampling and ensemble

| Feature | CPU today | GPU today | One shared path | Closed in | CPU-path test and control |
|---|---|---|---|---|---|
| Copy count by tier (0/1/3/7/15) | `field/ensemble.rs:23` | `variants.rs:273`, `trajectories_per_pixel` :234 | `ensemble::copies`; copies are slots of one `Field` (copy-major planes, `ensemble.rs:103`) | 2 | `supersample.rs::copies_by_tier`; control: Low gets one copy |
| Halton(2,3) offsets | `ensemble.rs:47,57,66` | `variants.rs:470` `copy_point` reuses `ensemble::offset` | `offset(k)` in `Field` decode, host side, both | 2 | `halton_offsets_are_the_hand_computed_points`; control: base 3 for both axes |
| Copy k is a march at its offset; copies a fixed prefix | `field.rs:437,479` (one job per copy×sample) | `flat_grid.rs:263` one dispatch per copy, `Slots::repeated` :215 tiles unjittered copies | copies are extra slots in `SlotBuffers` with a copy index; `Dispatch::advance` marches all | 2 | `copy_k_is_a_direct_march_at_its_offset`, `copies_are_a_fixed_prefix`; control: copy k marched at offset k+1 |
| Progressive refinement (coarse-first strides, then more copies) | GUI strides only (`gui/src/real/progress.rs`); no copy refinement exists | none | one order of slots entering `Field::step`: strides first, then copies 1..E in prefix order; E raised without redoing the prefix | 3 | prefix test run mid-refinement: snapshot after copies 1..j equals a direct j-copy march; control: copy order permuted |
| Cancel and progress count copies | `field.rs:181-230`; `expect` is w×h but `tick` counts every copy slot (`supersampled_on` passes no `Cancel`, `field.rs:486`), so progress is wrong at E>0 | none (`run_chunked` `flat_grid.rs:692` only) | `Field::step` checks `Cancel` between calls; `expect` is slots×(E+1) | 3 | `marcher.rs::a_cancelled_batch_goes_on_where_it_stopped` at E=3 reaches exactly 1.0; control: `expect` w×h reads >1 |
| Merge of copies into a pixel | `render/src/resolve.rs:37` (linear-light mean of finished 8-bit colours); nothing in the GUI feeds it | none | the same render function over `Field`'s copy planes, for both | 2 | `render/tests/resolve.rs` fed from `Field<Lanes>` copies; control: sRGB-space mean differs on a bright/dark pair |
| Ensemble spread, agreement, confidence per pixel | none: `ensemble_spread` is one NaN f32 per frame (`bind.rs:127`, `gui/src/real/mod.rs:136`, `record.rs:28`) | none | one kernel `resolve` function (class agreement fraction, impurity, spread of a chosen field) run by `Dispatch` over the copy slots; written to a per-pixel plane that stains read | 3 | copies built to disagree (two classes, 3:1) give agreement 0.75 and impurity from the known mix; control: one copy dropped changes both |
| Per-quad `QuadReduction` (spread, impurity, coherence, suspect fraction) and the `s_*` views | accessors only (`quad/generated.rs:36`); `QuadMeta` is CPU metadata (`quad/meta.rs`) | `resolve_quad` writes zeros (`survey.rs:688`) | the same `resolve` function as the row above (CPU and device both run it); `QuadMeta` stays host metadata computed once in `Field` | 3 | a quad of known classes reads known impurity/coherence; control: zeros writer fails it |
| `has_ensemble`, spread view, `Needs::lacks` gate | `bind.rs:160`, `assemble/matters.rs:1260` | same render code | `has_ensemble` is E≥1 of the `Field`, not the backend | 2 | `render/tests/node_needs.rs` with a `Field<Lanes>` E=0 and E=3; control: flag forced true at E=0 |

### FTLE, the word, escape rules, collisions

| Feature | CPU today | GPU today | One shared path | Closed in | CPU-path test and control |
|---|---|---|---|---|---|
| FTLE shadow march | none in the field (stores the failed shadow, `record.rs:26`); `ftle::lambda_at` (`engine/src/ftle.rs:26`) is test-only | `survey_variants.rs:143,190`, `none`×{kdk,y4,y6,rk4} only; default pair and every regularised pair have no entry (`variants.rs:51`; joint march unbuilt, `wrapper.rs:519`) | the shadow is a slot layout option on `SlotBuffers`; the one kernel entry (`ftle_lane`) is run by `Lanes` and `Device`; `lambda_at` is deleted | 2 | `ftle_chart_independent` on `Field<Lanes>` stored shadow: λ equals `lambda_at`'s current value; control: shadow of the wrong pair |
| FTLE for regularised and default pairs | none | none | the joint march (`regularisation/heggie_joint.rs`, unit-tested only) and the other joint forms, in the kernel, so the shadow exists for all 16 pairs on both; until a pair has one, both backends read "no shadow" for it (`ftle_valid` false) | 2 (largest item; physics review; may split into 2a/2b) | per pair: shadow-on records equal shadow-off records bit-for-bit (the shadow changes nothing, `survey_variants_gpu_shadow_changes_nothing`) and λ is chart independent; control: shadow fed back into the primary |
| `has_ftle` and FTLE views | GUI sets false (`gui/src/real/mod.rs:179,214`) | render tier flag, `field_ramp.rs:148` | tier flag comes from the slot layout, not the backend | 2 | `runtime_wgsl_ftle_ramp_guards_with_has_ftle` fed by a layout with and without the shadow; control: flag true without a shadow |
| Word (free-group, `last_symbol`, length) | `record.rs:626,650,703`; any pair | `survey.rs:573,621,663`; default pair only (`check_default_only`, `flat_grid.rs:901`) | word on/off is a slot layout option; one `WordCadence` in the march entry for every pair | 2 | `field_record.rs::the_zero_views_records_are_the_held_words`, all 16 pairs; control: word off reads `FGW_UNBOUND` |
| `FGW_UNBOUND` | stored when the word is off (`record.rs:739`) | never written; read side substitutes it when `has_word` is false (`read_side.rs:433`) | the substitution at the read side is the only place; the record never stores it | 2 | records with word off equal the layout without a word buffer; control: stored UNBOUND bytes differ |
| Escape rules (Fewbody, Closure, EnergyFloor, DistanceFloor, Chazy) | all five (`record.rs:602`; `sim_config.rs:603`) | Fewbody only (`survey.rs:346`; `cadence.rs:150`) | the rule is a parameter of the one march entry (`escape_rule.rs`), `Lanes` and `Device` | 2 | `escape_record.rs::the_rule_reaches_the_march` and `marcher.rs::marcher_samples_are_the_cpus` over every rule; control: rule silently defaulted |
| Stop on escape | `MarchKey.stop_on_escape` (`field.rs:299`) | uniform `key.w` (`survey.rs:139`) | one key field | 2 | `escape_record.rs::the_stop_reaches_the_march`; control: stop ignored |
| Collision at t=0 | decided before the march in `begin` (`record.rs:741,756`) | left to the march (`flat_grid.rs:189`, `survey.rs:328`) | `Field` decodes and decides t=0 on the host for both; a settled slot is marked finished and never marched | 2 | `field_record.rs::a_sample_settled_at_dispatch_stores_its_label`; control: a start just outside `r_coll` is not settled |
| Pairs (16) | `occupant.rs`, all | `variants.rs`, all 16 | the same | done | `every_pair_runs_on_the_cpu_and_on_the_gpu` |
| Step-count bound | `check_horizon_steps` 65535 boundaries (`error.rs:120`) | horizon×`N_max` ≤ 2³²−1 (`flat_grid.rs:228`) | one `check_steps` in `Field` | 2 | `the_stored_step_count_limit_is_one_check`; control: the 65536th boundary |

### Records, reads, views

| Feature | CPU today | GPU today | One shared path | Closed in | CPU-path test and control |
|---|---|---|---|---|---|
| Stored record (`SimStateFTLE`, word, `ICDescriptor`) | `record.rs:70,102,135` | `SimStateBase` 32 words, shadow in a separate buffer, no descriptor (`survey.rs:216`, `survey_variants.rs:60`) | `SlotBuffers` is the record: one layout (state, optional shadow, optional word, descriptor), one payload function of the slots | 2 | `field_record.rs::every_record_holds_its_marchs_own_values`; control: descriptor of the neighbour pixel |
| Masses for energy drift | each record's own descriptor (`record.rs:82`) | first record's masses, frame uniform (`gui/src/real/mod.rs:127`) | the slot's descriptor | 2 | a window with two mass ratios reads each pixel's own drift; control: first record's masses used |
| Live read-back | `Stored::bytes` (`record.rs:135`) | `Survey::states/words/reductions` blocking (`flat_grid.rs:912-933`) | `Field::snapshot` (`Poll::Done`, or `Pending` in the browser), read back only for the allow-listed readers (reductions, hover and the inspector, explicit snapshots); colouring never reads a device field back | 2 (blocking), 3 (live), 4 (`Pending`) | section 6's live-snapshot test; control: reader sees an unfinished round |
| Payload reads for stains and colour (all field ramps, outcome palette, Chazy) | `Record::read`, render `sample_read` (`bind.rs:543`) | same render code; no upload path from GPU slots | `Lanes` slots upload to render `Records`; `Device` slots are read by the stain in place, with no host round trip; `ensemble: 0` and NaN hard-codes in `gui/src/real/mod.rs:136` removed | 2 | `render/tests/stain.rs` and `field_ramp_node.rs` driven from `Field<Lanes>` slots; control: a stale slot plane |
| Debug views (`frag/debug/*`, derived, accumulators, word, generated) | render only | render only | backend-neutral once the payload row lands; views whose input a layout lacks are refused by `Needs::lacks` | 2 | `debug_views_cover_the_registry` with each layout; control: view with absent input is not drawn |
| `Stored::measured` ranges | `measured.rs:217` | none | host function over slot bytes | 2 | `measured_range.rs::the_range_is_the_views_own_measurement`; control: range from a stale snapshot |
| Welford `mean_y`/`C_ty`, readout `theta`/closure, `t_end_step`, `total_substeps`, budget flag, monitored fields, `dE`/`dLz` | `record.rs:803,879,1004,1007` | same kernel (`wrapper.rs:203`) | the one march entry (PR 1) | done | `every_record_holds_its_marchs_own_values`, `every_records_theta_is_the_wrappers` |
| Energy and Lz drift, `diffusion_slope`, `ftle` | read side, derived at read time (`read_side.rs:146,219,225`) | same generated function (WGSL) | the generated read side | done | `measured_range.rs` name table |
| Boundary cells, area and box-counting statistics | `measure.rs`, `statistic.rs` over outcome classes | none | host functions over `Field` outcomes, both | 2 (wire to `Field` outcomes) | `measure/tests.rs` on `Field<Lanes>` outcomes; control: shuffled classes |
| Branch reads (`kernel/stage/branch_read.rs`) | not in `field/` | GPU test only (`branch_read_gpu.rs`) | to be checked in PR 2 first; if it is per-pixel, it becomes a slot layout option read through `Field` | 2 | decided by the check; control written with it |
| Quad-tree level, tiles | level fixed at 0 | none | `Field` tiles; level is part of `TileKey`; slots are the tile body | 3 | tile reuse test on `Field<Lanes>` (with #280); control: a level-1 tile served for level 0 |
| Cache and reuse key | `tile/cache.rs`, key lacks dispatch, E | none | `TileKey` carries dispatch id and E | 3 | a switch of dispatch recomputes; control: same key across dispatches serves stale |
| Hover and trace inputs | `Marcher::traced`/`decoded` (`field.rs:607-624`); needs a cached readable tile | none | the same `Marcher` on `Lanes`; the f32 line on a device tile reads `Field::snapshot` | 2 (hover on `Marcher`), 3 (live tile read) | `hover/tests.rs::the_trace_ends_as_the_field_does`; control: tap changes the march |
| Hover f64 line uses the sim's escape rule | uses the default rule (`hover/path.rs:104`) | none | the rule parameter of the one march entry | 2 | a non-default-rule window: the f64 line ends as the field does; control: default rule |
| Trajectory (`Integrated`) | `trajectory.rs:465` via `Marcher::carrying` | none | `Marcher` on `Lanes`, always | done by construction | `trajectory_interface_integrator_*`; control: wrong rule |
| Bounded work, resume | `Journey`, `advance_work` (PR 1) | `survey_chunk`, default pair only (`survey.rs:538`) | `advance_work` as the device entry | 2 | PR 1's partition-invariance test on `Device` at section 5's tolerance; control: carried buffer dropped |

### Colouring and the draw adapter

Colouring has one implementation: the stain graph's WGSL. It always runs on a device; there is no CPU interpreter
of stain nodes, and the CPU colour twins (`render/src/colour/*`, `debug_view.rs`) stay test-only. The app therefore
opens two things, chosen separately: the compute dispatch (`Lanes` or `Device`, by tier) and the draw adapter
(hardware if any, else software: WARP on Windows, lavapipe/llvmpipe on Linux, SwiftShader where the browser offers
it; Macs always have Metal; requested with `force_fallback_adapter` or the platform's software backend).

| Feature | CPU today | GPU today | One shared path | Closed in | CPU-path test and control |
|---|---|---|---|---|---|
| Colour a field with no hardware GPU | the CPU tier has no canvas: `check` maps no adapter and a software adapter to the CPU tier and the app does not draw (`gui/src/device.rs:131`, `Found::NoGpu`, `Weakness::Software`) | stain WGSL on the hardware device | the stain WGSL on whichever adapter draws; the compute tier no longer decides the canvas | 2 | on lavapipe in CI, a `Field<Lanes>` field coloured on the software adapter equals the GPU-tier picture for the same records (bit-equal where the shader is deterministic, else the tolerance written before the first run); control: a different stain parameter fails it |
| Device check: compute tier and draw adapter | one answer, `Check.settings.tier` | same | `check` returns the compute tier and the draw adapter (`Hardware`, `Software`, `None`) as two fields; `RealCanvas::open` (`real/mod.rs:480`) succeeds on a software adapter; only no adapter at all refuses, with a short message | 2 | unit test: no hardware adapter plus a software adapter gives CPU compute tier and software draw adapter; control: the old mapping (no canvas) fails it. Also: hardware present gives hardware draw; neither refuses |
| CPU tier keeps the FTLE shadow | `real/mod.rs:175` ("the CPU march keeps no shadow"), `has_ftle: false` at :179,:214 | shadow for unregularised pairs only | the shadow slot layout (FTLE rows above); the tier flag comes from the slots, so the CPU tier is `has_ftle` like the GPU tier | 2 | `Field<Lanes>` stored with a shadow reads `has_ftle`; the FTLE ramp draws on the software adapter; control: layout without a shadow reads `has_ftle` false and hatches |
| Web without WebGPU | CPU tier in the browser draws through WebGPU only (`device.rs` `open_browser`, `NEEDS_WEBGPU`) | same | WebGPU only until PR 5 (WebGL2 cannot read the stain's storage buffers, so it needs the texture accessor); no WebGPU shows the short "needs WebGPU" message and the Pages smoke counts that as a deliberate refusal (with #293's WebKit smoke) | 4 | the smoke: a browser without WebGPU shows the message and passes; control: a page that draws a blank canvas fails it |
| Colour in a browser without WebGPU | none | none | the same stain WGSL; records packed into data textures (one texel run per record, a fixed stride), and the stain library's single record accessor is a storage read or a texture read by build; physics on `Lanes` (wasm) | 5 | CPU-side pack then unpack: the texture accessor yields the same records as the storage accessor for a `Field<Lanes>` window; control: a wrong stride fails it |
| Device check, WebGL2 case | no such case | none | `check` returns CPU compute tier and a `WebGl2` draw adapter when WebGPU is absent and WebGL2 present; no adapter of any kind still refuses | 5 | unit test: no WebGPU plus WebGL2 gives CPU compute and WebGL2 draw; control: the PR 4 mapping (refusal) fails it |
| Pages smoke without WebGPU | smoke accepts the refusal message (PR 4) | none | the smoke runs a browser with WebGPU switched off and must find the field coloured | 5 | non-blank, square, no console errors; control: the smoke fails on a blank canvas |

### Derived per-pixel quantities from several samples or from history (sweep)

From several samples: copy merge, spread, agreement, impurity, coherence, suspect fraction (see Supersampling,
three rows); boundary cells, area and box-counting statistics (host, outcome-based, above); edge lines and pending
hatch (`frag/post/edge_line.wgsl`, geometric only, no payload, backend-neutral). No neighbour-gradient, fold or
Laplacian view exists in render or engine (grep: none), so there is nothing to port.
From march history: Welford, readout, `d_min`/`dmin_pair`/`t_dmin_step`, `I_max`, `dE_max`/`dLz_max`, `dE_reg`,
floor and cap hits, `coll_floor`, budget latch, `t_end_step`, `total_substeps`, word crossings: one kernel path,
both backends (table above). Not stored, so not per-pixel: `dt_max` (regulariser internal, `dt_max.rs`).
Shadow-derived: `ftle`, `ftle_valid`, `S`, `r_sh`, `p_sh`, the FTLE running view: need the shadow (FTLE rows).

### Where the table does not fit PRs 2-4 cleanly

- FTLE for regularised and default pairs needs a joint march that is not in the kernel. It is assigned to PR 2 but
  is the one item that can slip; until then both backends read "no shadow" for those pairs, which is parity but not
  the feature.
- "Progressive refinement through the Halton copies" does not exist today on either backend (no refine loop;
  copies are one batch by tier and nothing in the GUI consumes them). It is built once, in PR 3.
- Ensemble spread, agreement and confidence, and the per-quad reductions do not exist on either backend. They are
  built once, in PR 3, over the copies PR 2 puts in `Field`.
- Branch reads were not traced; PR 2 starts by checking whether they are a per-pixel quantity.

## 4. Open PRs

- **#275:** reshaped as PRs 1 and 2 (section 3); closed when PR 2 lands.
- **#270 (hover):** merge first or after, unchanged; PR 1 keeps `Marcher::new/traced/decoded/carrying`, and hover's
  own tests are the control that PR 1 broke nothing.
- **#271 (listen):** consumes only the trajectory; untouched.
- **#280 (axis repeat, reuse):** merge before PR 3. Its `REUSE_PLAN.md` proposes a `TileMarcher` trait and a
  `LiveTile`; they are this plan's `Dispatch` and slots. It should not build `TileMarcher`; its pool entry becomes the
  live `SlotBuffers`, and its live-alias tests run on `Field<Lanes>`.

## 5. Criteria between the dispatchers (fixed before any run)

Fixture set: the 16 pairs × every escape rule × word on/off over a frozen 24×24 window of the default chart plus the
figure-eight and Burrau anchors. Reference words are recorded from main before PR 1.

- **PR 1, 2 (kernel step vs old CPU):** every record word and outcome **bit-identical**, no tolerance. Also
  bit-identical, at every boundary: any partition of counted steps (1, a prime, whole) against one run; 1 against N threads; cancel at k then
  resume against uninterrupted.
- **Device vs Lanes (PR 2):** same code, different transcendentals and fused multiply-add. Outcome class equal except
  a flip fraction at most the existing aggregate-agreement bound (the CPU↔GPU survey gate, the permanent parity
  suite); `E_0`, `Lz_0`, `(r, p)` within that suite's f32 tolerances. Reported; per-pixel flip maps are read, not
  only the fraction. Any new number is written in the test before its first run.

## 6. Tests with control arms (each `negative_control!`)

| Step | Test | Control that must fail |
|---|---|---|
| 1 | step equals old march, all pairs/rules/word | step drops the carried buffer between chunks |
| 1 | partition invariance (1, a prime, whole): every boundary record bit-identical | resume restarts the interval clock |
| 1 | `Field<Lanes>` equals frozen `Stored`; hover trace unchanged | wrong rule bound |
| 3 | live snapshot at each frame equals march-to-that-step; never a half-written round | reader sees unfinished round |
| 3 | one scheduler: stale frame dropped, cancel latency within a chunk | no epoch check shows old tile |
| 2 | Device vs Lanes (section 5), one per pair; rules and word on the device | rule silently defaulted |
| 2 | software-adapter colouring equals the GPU-tier picture for the same records (lavapipe in CI) | a different stain parameter |
| 2 | device check: no hardware plus a software adapter is CPU compute and software draw | the old mapping (no canvas) |
| 4 | `Pending` then `Done` equals blocking result | result read before ready |
| 4 | no WebGPU: the page shows the refusal and the smoke passes | a blank canvas |
| 5 | texture record accessor equals the storage accessor (CPU-side packing round trip) | a wrong stride |
| 5 | Pages smoke with WebGPU off colours the field: non-blank, square, no console errors | the smoke fails on a blank canvas |
| 5 | device check: no WebGPU plus WebGL2 is CPU compute, WebGL2 draw | the refusal mapping |

## 7. Plan tasks absorbed or rewritten

- **Bounded dispatch (TASK-M4-09):** text becomes "the chunk is `Field::step`'s unit on every dispatch".
- **Frame loop over the flat grid (TASK-M4-10):** rewrite as the live loop over `Field::step`; delete "GPU only";
  playback speed is dt per second and moves into TASK-M5-21 and M5-22 (PR 3b).
- **Checkerboard (TASK-M4-11, M4-12, M5-23):** merged into one line, the phase mask as a slot mask in `step`, both
  dispatches: catch-up at rest, the three-state control, the dt ceiling (PR 3b). Transport (TASK-M5-22: pause,
  restart, loop, the playhead clock) is also PR 3b.
- **FTLE (TASK-M4-13):** the shadow is a slot layout option on `SlotBuffers`; the CPU gains it by the same entry;
  `engine::ftle::lambda_at` is deleted (section 3.1).
- **Supersampling, ensemble spread, agreement and quad reductions:** built once over `Field`'s copy slots
  (section 3.1); no GPU-only or CPU-only version.
- **Inspector engine side and divergence overlay (TASK-M4-16, TASK-M8-17):** f64 trace on `Lanes`, f32 trace
  on `Device`, overlay compares them; the honest comparison is section 5.
- **Quality tiers (TASK-M5-02):** tier sets the default `Dispatch`; delete the automatic-fallback clause.
- **Payload store, state cache (TASK-M5-07, M5-08):** absorbed: the store is `SlotBuffers`; resume points are the slots.
- **Resolve (TASK-M5-17, M5-18):** PR 3's one kernel resolve.
- **Frame loop and live set (TASK-M5-21):** driven by `Field::step`, same on both.

## 8. Risks and open questions

0. **WebGL2 (PR 5).** naga's GLSL ES output has no storage buffers, and texture size limits cap a tile's records per
   texture; the packing must fit the smallest limit the smoke browsers report. Whether naga translates every stain
   shader unchanged is unverified here; PR 5 starts by translating the whole stain library and failing on any shader
   that does not, before any packing code.
0. **Software adapter in CI.** The colouring test needs lavapipe on the Linux runner; the Windows WARP and browser
   SwiftShader paths are checked by the capture smoke, not by a bit comparison. Shader determinism across adapters is
   unmeasured: the tolerance is written before the first run, and the per-pixel difference map is read, not only the max.

1. **Fixed work per call, and what it cannot do.** (a) A landing is an iterative solve (up to 4 secant retakes and 64
   bisections); pausing inside it needs its bracket saved (`lo`, `hi`, `cur`, the retake state), about 30 more words
   a slot; if it is made atomic instead, the one lane that lands runs at most 68 counted steps while its neighbours
   wait. Decided in PR 1 by measurement. (b) The interval's entry size, its `kept` state and its flags are loop
   locals today and become slot state. (c) Aarseth–Zare re-registers at each boundary and logH and Heggie register
   once; each resumes mid-interval from state saved at the last step, never rebuilt from Cartesian, or bits change.
   All three need physics review. PR 2 measures lane occupancy and time per counted step, fixed-`n` against the
   old until-boundary loop, on the device before the old loop is deleted; the criterion is written first.
2. **Cache key by dispatch** (default) means a switch recomputes; alternative is one shared key with a tolerance
   badge. Pick the key; revisit if switching feels slow.
3. **CPU live budget** needs a floor of one chunk, or a slow browser frame never advances.
4. **`kernel-wgsl` goes red** from PR 1 and stays red until the Mac re-emits.
5. **Wasm readback** and `wgpu` WebGPU support in the pinned version are unverified here; PR 4 starts with a
   smoke test, not code.
