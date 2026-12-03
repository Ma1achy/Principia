# Suggestions

A read-only review of the whole project, written for the owner to choose from. Nothing in the source was changed.

- Started: 2026-12-03 14:17 UTC, against `main` at `eacd8a4`.
- Method: seven passes over the code (the GUI; the engine; the kernel and ledger; render, validation and the CLI;
  `xtask`, CI and the plan files; two passes that read the plan and design first and then checked what in today's
  code gets in the way of each upcoming step). I re-read the lines behind about a dozen of the claims myself
  (marked "checked" below); the rest are the passes' own readings with the file and line given, so check a line
  before relying on it. Nothing was built or run, so no performance number is measured.
- Not covered, because two other audits have them: leftover backwards-compatibility code, and duplicated logic
  or duplicated tests.
- The picture-follows-the-view change (#218) is not on `main` yet. Everything said about the picture, the field
  and the real side describes the code without it. Re-check items 2, 8 and 11 against its branch before acting.

How each item relates to the plan: **needed before** = a planned step is blocked or made much dearer without it;
**helps** = it makes a planned step cheaper; **neutral** = worth doing, the plan does not care; **low** = it
touches code a planned step deletes, so do not spend effort there now. Sizes: S under a day, M a few days, L a
week or more.

## The top ten

1. **One readback helper that returns an error and never blocks the caller (S–M).** Seven copies of
   `map_async(.., |r| r.expect(..))` followed by a blocking `poll` panic on device loss and cannot run in a
   browser. Needed before the GPU frame loop, the browser build and background export. (Item 1.)
2. **A field job with a stale-result guard (L).** Today a field is one blocking call with no cancel, no epoch and
   no key tying a picture to the settings that made it. Needed before the picture follows the view, the GPU
   backend and the tile quadtree. (Item 2.)
3. **Put the chart into the saved settings, and let the field draw any chart (M).** The chart is held in the GUI
   today, and the field can only decode the latent chart. Needed before the forty planned chart tasks. (Item 3.)
4. **Take the real path off the mock (M).** Thirteen non-test places outside `mock/` use it, and the Inspector
   shows an invented number as if measured. Needed before the mock becomes test-only. (Item 4.)
5. **One device setup that asks for what the engine needs, and the two refusals that block DX12 and the browser
   (S).** (Item 5.)
6. **CI that sees the GPU path and the wasm build on pull requests (S).** Engine-only and golden-only changes get
   no GPU checks until after merge; a wasm break shows only on `main`. (Item 6.)
7. **Dispatch refusals as errors, and one typed engine error (S then M).** A long horizon panics the GUI today.
   (Item 7.)
8. **Stop copying whole values every frame in the GUI (M).** The stain content, the whole snapshot during a drag
   and the keyboard tree are rebuilt each frame. (Item 8.)
9. **Fix the plan text where it blocks itself (S).** The tasks file makes the chart tasks in C2 wait on C6 and C8;
   C1 describes work that exists; the GPU task text contradicts the code. (Section "Plan and design".)
10. **Prove every generated file is current (S).** Only two of the generators have a staleness test. (Item 9.)

Next best, not in the ten: many small test binaries (item 14), the GUI's twin lookup and lock paths per chart
(item 15), asynchronous `compute_ic` (item 11), and the locks in the real canvas (item 12).

---

## Ranked suggestions

### 1. One readback helper that returns errors (S–M)

- **Where:** `crates/engine/src/flat_grid.rs:548`, `crates/engine/src/decode_dispatch.rs:164`,
  `crates/engine/src/bringup.rs:93`, `crates/render/src/headless.rs:210`, `crates/validation/src/gpu.rs:367`
  and `:639`, `crates/validation/src/golden_scene.rs:1816`, and `crates/gui/src/capture.rs:659-668`.
- **What is wrong:** each site maps a buffer with a callback that does `r.expect("readback map failed")`, then
  blocks on `device.poll(wait_indefinitely())`. A failed map (device lost, out of memory) panics inside wgpu
  instead of returning the `Result` the function already promises. `flat_grid.rs` reads three buffers with three
  separate staging buffers, submits and waits (`states`, `words`, `reductions`).
- **Evidence:** checked at `flat_grid.rs:548-551`. Seven copies in three crates, plus the GUI capture.
- **Change:** one `readback` function in `render` (or a small shared module): start the map, store the callback's
  `Result`, return `Result<Vec<u8>, ReadbackError>`; a second call that copies several buffers in one encoder
  with one poll. Keep the blocking wrapper for native tests; put a non-blocking `try_take` beside it for the
  frame loop.
- **Benefit:** no panic on device loss; a third of the stalls in the survey; one place to make the wait
  asynchronous.
- **Risk and test:** low. Existing GPU parity and golden tests stay bit-identical. Add a test that a failed map
  returns `Err` (the control: the old code panics).
- **Plan:** needed before the GPU frame loop (TASK-M5-21), the browser build (TASK-M8-37, where a blocking poll
  cannot return) and export as a background job (TASK-M8-30); also the caching contract's "main thread never
  waits".

### 2. A field job with an epoch, cancel and a key (L)

- **Where:** `crates/engine/src/field.rs:139-147` (`FieldBackend::field`), `crates/engine/src/pool.rs:92-108`
  (`Pool::map`), `crates/gui/src/real/mod.rs:459-475` (`set_payload`), `crates/gui/src/real/progress.rs`.
- **What is wrong:** `FieldBackend::field(sim, window, size)` is "whole rectangle, then done": no job handle, no
  progress, no cancel, no epoch. `Pool::map` runs every index, a failing one included, so a pan mid-render keeps
  every core busy on a picture nobody will see. `RealCanvas::set_payload` replaces the payload unconditionally
  and the payload carries no key for the settings that made it, so when recompute arrives a slow result for an
  old view can overwrite a newer one. The browser steps a field through `gui::real::progress::Progress`, which
  wraps `Marcher` directly and bypasses `FieldBackend`, so two scheduling paths make the same bits through
  different code.
- **Evidence:** checked: the module header of `real/mod.rs` says the field is "computed once, blocking, before
  the window opens". No epoch or cancel token exists in the engine.
- **Change:** move `Progress` into `engine::field` as a `FieldJob` (`step(budget)`, cancelled by drop, carries
  an epoch). `FieldBackend::start(request) -> FieldJob`. Give `Pool::map` a cancel token checked per index that
  returns `Err(Cancelled)` all-or-nothing, so the bit-for-bit result on any worker count is kept. Put the
  settings key on the payload and have the side drop any result whose key differs from the latest request. Show
  "computing" and "stale" in the footer rather than hiding them.
- **Benefit:** pan and zoom stay responsive; stale pictures cannot be installed; the CPU, browser and later GPU
  paths share one job shape. #218's fixed coarse pass then full pass belongs inside this job, and the quadtree
  can replace its insides.
- **Risk and test:** medium. Test: request A, request B, deliver A late, assert B is shown (the control: today's
  unconditional `set_payload` shows A). A token set before the call gives `Err` and run counts stop well below
  `n`; a never-set token stays bit-identical to today.
- **Plan:** needed before the picture follows the view (#218), the GPU backend (TASK-M4-10 and TASK-M5-21),
  the tile quadtree (TASK-M5-03) and refinement (TASK-M6-01), and background export.

### 3. The chart belongs in the saved settings, and the field should draw any chart (M)

- **Where:** `crates/engine/src/contract/sim_config.rs:55-61` and `:128` (`Plane`),
  `crates/engine/src/contract/set_field.rs:42-76`, `crates/engine/src/chart_record.rs:40`,
  `crates/gui/src/explore/manifold_view/saved.rs:10-14`, `crates/engine/src/field.rs:195, 401, 456`,
  `crates/engine/src/chart_authoring/composed.rs:177-180`.
- **What is wrong:** `SimConfig.chart` holds a window and two axis mappings; its comment says "Chart id and
  params" but there is no id. `ChartRecord` exists but travels beside the state (its header says "`SimConfig`
  names no chart"). The GUI works round it by holding the active saved chart in its own settings and marking it
  by history depth. `Marcher` holds `Quad<Latent<f32>>` and decodes only the latent chart. A type-erased chart
  already exists (`Composed::decode`), but its boxes (`Box<dyn Erased64>`, `Box<dyn EdgeResolve>`) are not
  `Send + Sync`, so the worker pool cannot share it.
- **Change:** put `ChartRecord` in `SimConfig.chart`, add a `SimField::Chart` edit and carry it in the snapshot;
  add `Send + Sync` bounds on `Composed`'s boxes; make `Marcher` hold a `Composed` (the field already decodes
  at f64 and narrows once).
- **Benefit:** every planned chart appears in the picture without another GUI-held list; the state contract's
  "chart id and params" line becomes true.
- **Risk and test:** medium. The latent chart's field must stay bit-identical (the golden frame). Add a test that
  the same chart through `Composed` and through `Quad<Latent>` gives the same field.
- **Plan:** needed before the forty chart tasks in C2 and before "on the real engine" items such as TASK-M8-48.

### 4. Take the real path off the mock (M)

- **Where:** `crates/gui/src/real/mod.rs:33, 401, 415`, `crates/gui/src/cli.rs:112-116`,
  `crates/gui/src/web.rs:82`, `crates/gui/src/explore/manifold_view/mod.rs:76` (`MOCK_Z0`),
  `crates/gui/src/windows/inspector.rs:479` (`mock::sample::hash`), `crates/gui/src/windows/profiler.rs:546`,
  `crates/gui/src/capture.rs:337-360`, and `crates/gui/src/lib.rs:29` (`pub mod mock;`, always compiled).
- **What is wrong:** the real start state, the real GPU device opening, the window size and options all come
  from `mock::`. The real Inspector shows a fake round-trip error derived from a hash; the real Profiler shows
  mock histogram data. The `mock` feature does not gate compilation; it only picks which side `main` runs.
  Making the mock test-only today would break the real app.
- **Change:** move the shared pieces (start state, device open, window options, default background) to `gui::gpu`
  and `real::start`. Show "not measured" in the Inspector until the engine supplies a value; show the
  Profiler's histogram only when `side.trace()` has one. Then compile `mock` under `cfg(test)` and the feature
  only.
- **Benefit:** the real window stops displaying fiction; the mock can move without breaking the app.
- **Risk and test:** low–medium. Compile, plus the real and mock suites. Add a test that the real Inspector has no
  round-trip row (the control: today it does).
- **Plan:** needed before "the mock becomes test-only".

### 5. One device setup, and the two refusals that block DX12 and the browser (S)

- **Where:** `crates/engine/src/compute.rs:171-180` (`path()`), `:474` and `:529` (`pollster::block_on`),
  `crates/gui/src/mock/canvas.rs:76, 99` (`request_device(&Default::default())`),
  `crates/validation/src/gpu.rs:141-153`.
- **What is wrong:** `path()` returns an error for every backend except Metal and Vulkan, although
  `compiled_modes` already covers DX12 and the browser's WebGPU; the task KNOWN.md points at
  (TASK-M0-85) has no entry in `plan/tasks.yaml`. The app's shared device is opened with default features and
  limits, while the engine asks for `PASSTHROUGH_SHADERS` on Metal for fast-math off (only the validation
  harness requests it), and default limits cap one storage binding at 128 MiB; a 1024² field of 176-byte slots
  is about 184 MiB and will not bind. Pipeline creation blocks on a scope that cannot return in a browser;
  `render::compositor::checked` already has a wasm-safe arm.
- **Change:** map `Backend::Dx12` and `Backend::BrowserWebGpu` to the wgpu path; one `device_descriptor(&adapter)`
  in `engine::contract::canvas` using `required_features(backend)` and the adapter's own limits, called from
  `canvas::open`, `open_browser` and the validation harness; route pipeline creation through `checked`. Add an
  adapter-name filter (`PRIN_GPU_ADAPTER`) so DX12 does not pick Microsoft's software adapter, and read the
  memory budget from an environment variable when the adapter reports none.
- **Benefit:** turns the two biggest unknowns (does the app's device run the survey; does DX12 start) into test
  results.
- **Risk and test:** low. Native Metal and Vulkan paths unchanged: the golden runner shows bit-identity. A test
  that the descriptor requests `PASSTHROUGH_SHADERS` exactly where `required_features` says.
- **Plan:** needed before the GPU frame loop on the app's device, DX12 (TASK-M0-58), and the browser GPU path.

### 6. CI that sees the GPU path and the wasm build on pull requests (S)

- **Where:** `.github/scripts/gpu_touch.sh:9-27` and `:60-67`, `.github/workflows/ci.yml:385, 391`,
  `.github/workflows/pages.yml:6-9`.
- **What is wrong:** the "does this PR touch the GPU path" filter lists the kernel, ledger, `render/wgsl` and the
  kernel build files only. A PR that changes only `crates/engine/src/compute.rs`, `crates/validation`,
  `fixtures/golden` or `xtask/src/golden*` gets "false", so the golden and parity shards run only after the
  merge. `ci.yml` never mentions `wasm32`, so a break of the browser build shows only when Pages builds on
  `main`.
- **Change:** add `crates/engine/src/{compute*,dispatch*,decode_dispatch*}`, `crates/validation`,
  `fixtures/golden`, `fixtures/gates` and `xtask/src/golden*` to the path list; add a `wasm-check` job
  (`cargo check -p gui --target wasm32-unknown-unknown --features web --locked`) behind a path filter, not
  required for the first week. Split the golden suite into its own shard now, since fixtures will grow with the
  quadtree and colour work.
- **Risk and test:** more CI minutes. `xtask/tests/ci_gpu_kernel.rs` asserts the list: extend it with a control
  that an engine-only diff selects the shards.
- **Plan:** needed before the GPU parity suite in CI (TASK-M4-18) and before the browser build is relied on.

### 7. Dispatch refusals as errors, and one typed engine error (S then M)

- **Where:** `crates/engine/src/flat_grid.rs:218-222` (`survey_uniforms`), `crates/engine/src/compute.rs:148`
  (`ComputeError(pub String)`), about 56 `Result<_, String>` signatures in the engine.
- **What is wrong:** checked: `survey_uniforms` does `panic!("dispatch refused: {e}")` when
  `horizon_steps × N_max` passes `2³² − 1`, and it is called inside `Survey::new`, which already returns a
  `Result`. `ComputeError` is a string wrapper used about 134 times across 15 files for pipeline failures, pool
  start, decode failures and refused horizons alike, so callers can only match text. The 65535-step horizon
  check and its message are written out three times (`field.rs:331, 381, 504`).
- **Change:** first make `survey_uniforms` return `Result` and propagate with `?` (S). Then turn `ComputeError`
  into an enum (Pipeline, Pool, Decode, HorizonTooLong, Readback, Shape) with `Display`, and put the horizon
  limit in one `StoredStepCount::check`. Convert the production `Result<_, String>` sites, leaving the
  conformance harness.
- **Benefit:** a long horizon is a visible error, not a GUI crash; a job failure can be classified (retry,
  report, abort).
- **Risk and test:** the first step low, the second medium and mechanical. A horizon over the limit asserts
  `Err` (control: the in-range case stays `Ok`).
- **Plan:** needed before the GPU frame loop and background export.

### 8. Stop copying whole values every frame in the GUI (M)

- **Where:** `crates/gui/src/app.rs:727`, `crates/gui/src/side.rs:295-305`, `crates/gui/src/real/stain.rs:351-366`,
  `crates/gui/src/app.rs:1070-1076`, `:690-740`, `:747`, `:1595`, `:1512`.
- **What is wrong:** `stain_content()` returns an owned `Content` every frame (code and pipeline text, several
  maps), even in Explore mode where the stain page is not drawn; `stained()` and `try_draw` clone the stain
  graph again. While an edit is in flight the whole `Snapshot` is cloned every drag frame to override one
  field. The keyboard tree is rebuilt every frame with eight `join` calls and `to_vec`s although it depends
  only on the snapshot, the saved charts and the window set.
- **Change:** return `Option<Arc<Content>>` built only when the stain page or a window needs it, with a graph
  version counter for the comparison; give the manifold panel a separate `sim: &SimConfig` beside
  `snapshot: &Snapshot`; rebuild the keyboard tree only when a key of its inputs changes.
- **Benefit:** several large allocations per frame removed; the cost no longer grows with stain size or the
  saved-chart list.
- **Risk and test:** medium for the snapshot (many readers of `panel.snapshot.sim`). Test: 100 idle Explore
  frames build content zero times (fails today); a drag frame leaves the snapshot pointer-identical; two
  identical frames build the key tree once.
- **Plan:** helps the stain work (C7) and the node SDK, whose graphs and WGSL are bigger; helps the browser
  worker, where the snapshot crosses a boundary at about 10 Hz.

### 9. Prove every generated file is current (S)

- **Where:** `crates/ledger/tests/all/link_registry.rs:351-377` (`check_current`), `crates/ledger/src/gen/mod.rs`
  (`EMITTERS`), `crates/kernel/build.rs`.
- **What is wrong:** the staleness test is asserted for two generated files (the constants and the links).
  The other emitters write `kernel/src/payload/generated.rs`, `generated/steppers.rs`, `nsub_thresholds.rs`,
  `arctan.rs`, `circle.rs` and `fragment_words.rs`, and I found no test that diffs them against the generator.
  `kernel/build.rs` generates nothing.
- **Change:** one `cargo xtask codegen --check` (or a test) that runs every emitter and diffs every file on disk;
  call it from `xtask ci` and the hosted `checks` job.
- **Risk and test:** low. Control: change one byte of `generated/arctan.rs` and the check goes red.
- **Plan:** needed before the same tables feed SPIR-V, WGSL and wasm outputs.

### 10. Keep the plan and the board honest (S)

See "Plan and design". Summary: `plan/tasks.yaml` has three `done` entries against 234 finished tasks; the README
progress grid reads that file. The INDEX says 183 files in `docs/` (checked: `find docs -type f` gives 2,464).
`plan/KNOWN.md` has the "no dx12 feature" entry three times (lines 58, 67 and 74). **Plan:** neutral, but the
progress grid is how the owner watches the project.

### 11. Make `compute_ic` a request and an answer (M)

- **Where:** `crates/gui/src/side.rs:88` (trait), `crates/gui/src/app.rs:1444-1455`, `crates/gui/src/side.rs:346`.
- **What is wrong:** `compute_ic(ic, at) -> Option<Sample>` is synchronous and called every frame through
  `trajectory.repin`. The mock answers instantly; the real one will integrate a whole orbit on the UI thread,
  and an answer can arrive for a view that has moved. The `Option` cannot say "pending".
- **Change:** `request_ic(ic, at) -> Ticket` and `poll_ic() -> Option<(Ticket, Sample)>`, the trajectory scratch
  keeping the latest ticket and ignoring older ones. `stain/standing.rs` already uses the same pattern with a
  worker and `pending()`/`poll()`.
- **Risk and test:** medium. A slow fake side that answers after the view changed: the old answer is dropped
  (control: a version that applies it fails).
- **Plan:** needed before the real hover integration and Trajectory panel (TASK-M8-09, M8-10, M8-11).

### 12. The real canvas's locks (M)

- **Where:** `crates/gui/src/real/mod.rs:428-624` (18 `.lock().expect(..)`), `:579-615` (`try_draw`), `:608`
  (`v.view.wait()`), `crates/gui/src/side.rs:206`.
- **What is wrong:** `RealCanvas` has seven separate mutexes. `try_draw` holds `view` while the first draw waits
  for the first pipeline compile, so `viewed()`, `compiles()` and `set_payload` on the app thread block behind
  it. One panic while any lock is held poisons it and every later frame panics at the next `expect`: the app
  dies where it could have drawn the last picture.
- **Change:** collect the app-written inputs (stain, reads, placement, background, payload) into one
  `Mutex<Inputs>` copied out in one short critical section; a helper that recovers from poison; document that the
  wait runs only on first build.
- **Test:** poison one lock by panicking in a draw closure; the next draw returns a problem rather than
  panicking.
- **Plan:** helps the GPU frame loop (more frequent draws, from another thread) and the browser worker.

### 13. A frame that computes on the UI thread has no bound (M)

- **Where:** `crates/gui/src/side.rs:324` (`work()`), `crates/gui/src/real/progress.rs:88-102`,
  `crates/gui/src/real/web.rs:36-48`, `crates/gui/src/web.rs:29-31`.
- **What is wrong:** the budget is checked after each sample, so one slow sample overruns it; the browser path
  loops with `Duration::MAX` and computes the first picture synchronously before the first frame.
- **Change:** fold into item 2: the job's `step(budget)` bounds a step by samples-per-step, with a native
  thread draining finished passes.
- **Plan:** needed before the browser worker split; low value in the CPU detail if the GPU backend retires the
  CPU march, so build the trait shape, not more CPU machinery.

### 14. About 800 small integration-test binaries (L)

- **Where:** `ls crates/*/tests/*.rs | wc -l` (kernel 221, engine 187, validation 165, render 119, gui 52, prin 11;
  `xtask` 140), `.github/workflows/ci.yml:100-104`, `.config/nextest.toml`.
- **What is wrong:** every file links its own executable. The CI archive is recorded as 40 GB (8.4 GB after
  stripping) and six shards each download it. The plan adds about 390 tasks, each adding test files.
- **Change:** per crate, one `tests/it/main.rs` with a `mod` per file, starting with `xtask` and `validation`.
  Update the nextest filters (`binary_id(...)`) in the same change; run `cargo xtask controls --list` before and
  after and diff the output.
- **Benefit:** much less link time and disk; the archive and shard downloads shrink.
- **Risk:** shared statics and a lock on the workspace target may need review; filters keyed on binary ids.
- **Plan:** needed before the plan's volume of tests lands.

### 15. Twin lookup and lock paths per chart, and a plane-only GUI dispatch (M)

- **Where:** `crates/gui/src/dispatch.rs:114-130, 176, 201, 207`, `crates/engine/src/path/mod.rs:1255 and 1341`
  (lock and `lock_on_chart`), `:1296 and :1314` (centre on pin), `:1540 and :1502` (`latent_tilt` and
  `curved_tilt`), `:1178 and :1187` (slice and control, latent only), `crates/engine/src/lookup.rs:906-1038`.
- **What is wrong:** the GUI builds a fake latent view from the plane alone and always uses the affine gate and
  locator; the engine has a "latent" and an "other chart" twin of each leaf. The seam traits (`Gate`, `TiltOn`,
  `Locate`, `SliderSpan`) already exist. `lookup.rs` has six near-identical entry points (`lookup`,
  `lookup_params`, `lookup_held_params`, `lookup_partial`, ...) with the same five-line `where` clause and a
  `ladder` of eight parameters.
- **Change:** one engine function that picks gate, locator and tilt target from `view.map`, so `dispatch::leaf`
  takes the engine `View`; delete the twins one operation at a time. For lookup: one `LookupContext { tol,
  params, targets }` with `Default` and two functions; fold the `(Locked, Option<HeldNotice>)` tuple into
  `Locked { held }`; put the repeated bounds in one trait alias.
- **Test:** old and new routes agree bitwise on every registered chart.
- **Plan:** helps the one chart system and its deletions; do these as the deletion order below.

### 16. Adding a chart touches about a dozen places (S–M)

- **Where:** `crates/kernel/src/chart/mod.rs:132` (`REGISTRY`), `crates/kernel/src/stage/decode.rs`,
  `stage/fragment.rs`, `encode/by_kind.rs`, `crates/engine/src/edge/table.rs:52` (`declared(name)` string
  match), `edge/resolve.rs`, `chart_authoring/registry.rs:1616` (`PAIRS`), `crates/engine/src/variants.rs:27,45`
  (`GALLERY`, `BAKED`), `charts.rs`, `presets.rs`.
- **What is wrong:** adding the third-body chart touched about fifteen files. `FixedK` shows the cheaper route
  (the kernel chart, `charts.rs` and one authoring file).
- **Change:** make the descriptor the single declaration; derive the edge table and `PAIRS` rows from it; say in
  the plan that charts from the C2 list lower to a uniform or a CPU table and that baking an entry (against the
  ledger's `BAKED_CAP`) is a GPU-milestone decision.
- **Plan:** helps the forty chart tasks.

### 17. Per-chart decode variants and positional uniform rows in the kernel (M)

- **Where:** `crates/kernel/src/stage/decode.rs:174-537` (13 `impl UniformChart` packing six `Vec4` rows by magic
  indices) and `:549-680` (14 zero-sized `DecodeVariant` structs repeating `Chart`/`Links`/`ENTRY`, where `ENTRY`
  is a string that must match naga's mangled name by hand).
- **Change:** derive `ENTRY` from a macro over `(Chart, Links)`; a typed `UniformRows` builder with named row
  writers, sharing one index struct between the CPU writer, the kernel reader and the WGSL (or generate the layout
  from the ledger like the payload words); a layout test pinning each field's `(row, lane)`.
- **Risk:** medium, it is the GPU ABI. Control: round-trip `uniform()` then `from_uniform()` for every chart.
- **Plan:** needed before per-quad uniforms (TASK-M5-04) and the bounded variant set (TASK-M4-07); when the
  chart registry takes over, replace the per-chart impls with one uniform record.

### 18. Kernel traits and numbers (S–M, neutral to helps)

- **Where:** `crates/kernel/src/real.rs` (`Default` as a supertrait; 84 uses of `R::default()` as zero, for
  example `regularisation/heggie.rs:534, 549, 850`, `logh.rs:213, 274, 839, 865`); the trait ladder `LinkReal`,
  `AzReal`, `AdvanceReal` (`driver/advance.rs:134`), `WrapperReal` (`driver/wrapper.rs:133`) and others;
  `heggie.rs:1025` and `wrapper.rs:651` with four type parameters each; `heggie.rs:687-720` (`HgParams` with a
  `bool clamp` and `secant_tries`/`bisect_tries` where `0` means off).
- **Change:** `Real::ZERO` and `ONE`, replacing the 84 uses mechanically and dropping `Default`; collapse the
  ladder to one `KernelReal` (f32 and f64 are the only implementors); `Landing::{Clamped, Unclamped}` plus
  `NonZeroU32` tries so a forbidden state cannot be written. Loose bool pairs: `budget.rs:118`,
  `failure.rs:62`, `canon.rs:454`, `decode/invariant.rs:546`.
- **Risk and test:** low (compile-time); bitwise goldens show no regression; the compile-discipline lint and the
  list of monomorphised entry points must be unchanged.
- **Plan:** helps the bounded monomorphisation set (TASK-M4-07) and the SPIR-V/WGSL build.

### 19. Boolean trains and eight-argument hot-path signatures in the engine (M)

- **Where:** `crates/engine/src/field/record.rs:197-227` (`sample` with two adjacent bools; `sample_under` with
  eight arguments and `#[allow(clippy::too_many_arguments)]`), `field.rs:206, 218, 243, 455`.
- **Change:** one `MarchSpec { radius, k_target, params, stop: StopOn, word: WordMode, rule }` built once in
  `Marcher::new`, and two enums replacing the bools.
- **Test:** bit-for-bit field equality against today's output; a swap guard test.
- **Plan:** neutral; the CPU march is retired by the GPU frame loop, so keep it small. The GPU path does not
  read `stop_on_escape` (`plan/KNOWN.md`), so the typed enum there is the part that helps.

### 20. `checked()` does nothing on wasm (M)

- **Where:** `crates/render/src/compositor.rs:47-55` (checked: the wasm arm is `Ok(f())`).
- **What is wrong:** a bad custom stain node in the browser produces no error, and the native "last valid occupant
  kept" behaviour depends on that error. `bind()` also blocks the main thread once per pipeline swap.
- **Change:** an async-shaped `checked` (or `on_uncaptured_error` plus a per-call token) so the web arm can
  await the scopes, or return the scopes to the caller to resolve later.
- **Test:** an invalid WGSL module in a wasm-targeted test gives `Err`; native unchanged.
- **Plan:** needed before the browser build with custom nodes and the node SDK's error surface.

### 21. `PipelineCache::wait` and threads (M)

- **Where:** `crates/render/src/pipeline_cache.rs:923-932, 783, 1046` (`recover` calls `wait`).
- **What is wrong:** the doc says "a frame never waits", yet device-loss recovery waits for the worker; the
  worker is a std thread, a wasm blocker (an `inline` variant exists at `:757`).
- **Change:** mark in-flight tickets stale on recovery and drop their answers as they arrive; keep `wait` for
  tests and the startup precompile; gate the thread worker on `not(wasm32)`.
- **Test:** `recover()` returns without a worker answer (existing drop-in-flight tests at `:1288-1304` stay).

### 22. Shader assembly takes long mixed parameter lists (M)

- **Where:** `crates/render/src/assemble.rs:1565` (`source`: seven parameters over 149 lines, with `written: bool`,
  `standard: bool`, `arm: Option<&str>`), `:1727` (`shade`: nine parameters, `debug: bool`), `:1806`
  (`shade_at`), and `:105-115` (the emitted presentation hook contains a decision-id comment; `fn
  note_non_finite() {}` is appended to every presentation shader).
- **Change:** `struct Walk<'a>` built once, `enum Variant { Presentation, Debug { arm } }` replacing `debug`,
  `arm` and `written`; split the long body into head, blocks and shade steps; remove the id comment from the
  emitted text (the fragment key changes once, which is fine).
- **Test:** snapshot `Fragment::source` for the fallback, a custom node and a debug variant before and after;
  the diff must be empty apart from the removed comment.
- **Plan:** helps the node SDK (built-ins and custom nodes through one path) and the tile debug shaders
  (TASK-M5-29), which are another variant.

### 23. Bounded caches and per-call GPU objects in render (S–M)

- **Where:** `crates/render/src/stain_view.rs:300-335` (`place_group` keeps one buffer plus bind group per
  distinct placement and never evicts), `crates/render/src/compositor.rs:387-392` (a bind group created every
  call to `update_backdrop`), `crates/render/src/headless.rs:84-96` (compiles a shader and pipeline on every
  `render()`).
- **Change:** an LRU of about eight placements (at least the frame's paints); cache the backdrop group per
  source view; route `headless::render` through a keyed pipeline cache.
- **Test:** pan through 10,000 distinct placements and assert `groups.len()` is at most the cap (control: today it
  grows without bound); goldens show pixel identity.
- **Plan:** the cap is needed before the tile quadtree, where placements are many; the pipeline cache before
  export as a background job.

### 24. The node registry is per thread, and file access bypasses the reader (M)

- **Where:** `crates/render/src/registry.rs:100-112` (`replaced_in` swaps the registry through a `thread_local`),
  `pipeline_cache.rs:783` and `crates/gui/src/real/stain.rs:135` (other threads), `crates/gui/src/your_stains.rs:139-302`,
  `shaders.rs:71-92`, `settings.rs:229-261`, `render/src/hot_reload.rs:29` (`std::fs`), `render/src/custom.rs`
  (`CustomNodes::answered`, which matches only fully custom nodes; in `plan/KNOWN.md`).
- **What is wrong:** the proof "the app runs with its shipped nodes as a user's folder" holds for one thread
  only, because the compile threads never see the replaced table. `folder.rs` has `Reader`/`Writer` traits, but
  the GUI bypasses them, and wasm has no file system.
- **Change:** make the registry a value (`Arc<Registry>`) held by the app and passed to the workers; route the
  GUI's file access through the existing traits plus an in-memory `Reader` for wasm; fix `answered` so an edited
  built-in is treated like a custom node.
- **Plan:** needed before the node SDK's last steps (TASK-M7-88, TASK-M7-80, TASK-M7-81) and the browser build.

### 25. A key type for the settings (M)

- **Where:** `crates/engine/src/contract/sim_config.rs:18` (`PartialEq` only), `sim_uniforms.rs:226`
  (`sim_key_bytes`, a hand-rolled encoding of one sub-struct), `crates/gui/src/mock/mod.rs:150`,
  `crates/render/src/assemble.rs:1223` (`fragment_key`, 64-bit FNV).
- **What is wrong:** there is no `SimKey` or `RenderKey` type; the blast radius of each setting is a comment.
- **Change:** `SimKey` as the canonical bytes (`contract/canonical.rs`) of `SimConfig` with the non-key paths
  removed; one table of which paths are key paths shared by the cache and undo tasks; compare keys by bytes and
  use any hash only as a bucket, so a 64-bit collision can never show a wrong cached picture.
- **Plan:** needed before the cache work (TASK-M5-06, M5-12) and undo's blast-radius metadata (TASK-M8-03).
  Also fix the tasks, which define the sim key twice (see "Plan and design").

### 26. A quad with an address (S–M)

- **Where:** `crates/engine/src/flat_grid.rs:69-92, 115-127`, `crates/engine/src/quad/meta.rs`.
- **What is wrong:** `FlatGrid::new(depth)` builds equal quads; a quad's identity is its index; the point comes
  from a whole-grid texel; there is one uniform per copy and none per quad. `QuadMeta` has fields (priority,
  lifecycle, cost) that nothing fills.
- **Change:** a quad is `(level, ix, iy)`; compute each sample's point from the integer address
  (`(ix·N + lx + ½)/(N·2^level)`), bitwise-equal at any level and still passing the uniform-grid test; a per-quad
  table indexed by workgroup id.
- **Plan:** needed before the quadtree (TASK-M5-03, M5-04).

### 27. The survey is one fixed, unresumable dispatch (S–M)

- **Where:** `crates/engine/src/flat_grid.rs:329, 376, 388-389, 410, 417` (`Survey::new`),
  `crates/kernel/src/stage/survey.rs:19-22`.
- **What is wrong:** uniforms are created `UNIFORM`-only, with no `COPY_DST`, so a frame loop cannot write a new
  step budget or playhead. `buffer()` builds a `Vec<u8>` copy of every word slice and then `create_buffer_init`
  copies again; the constant fills allocate on the host. No carried regularised state is stored, so a chunked
  march restarts and pays for it. The colour pass reads row-major samples while survey slots are quad-major
  (`q·N² + lane`), and the stain's GPU record is `SimStateFTLE` (176 bytes) against a 128-byte survey slot.
- **Change:** add `COPY_DST` and `set_uniforms(queue)`; keep slots alive across frames; `bytemuck::cast_slice`
  and `mapped_at_creation` for the fills; give the colour entry the grid side and N so it computes the slot with
  `FlatGrid::sample_of`; decide one record tier for the stain; store the carried state or say in the plan that a
  chunked march restarts.
- **Test:** GPU states equal before and after; a counting allocator (the repo already has one in
  `contract/tests/profile_v1.rs`) shows fewer bytes allocated.
- **Plan:** needed before bounded dispatch and the frame loop (TASK-M4-09, M4-10).

### 28. The Heggie calibration lives only in CPU code (S–M)

- **Where:** `crates/engine/src/field.rs:172-185` (`heggie_params`: `eta 0.01`, `tiny 1e-37`,
  `n_min 100_000`, `secant_tries 4`, `bisect_tries 64`).
- **What is wrong:** the comment says these have "no value in the register yet"; the GPU kernel and this
  function can drift and nothing checks they match.
- **Change:** a named calibration in the constants register read by both; a test that the CPU's values equal the
  register's, with a control that perturbs one.
- **Plan:** needed before the GPU backend replaces the CPU march.

### 29. Narrowing to f32 can silently produce infinity (S)

- **Where:** `crates/engine/src/field.rs:195` (`latent`), `first_slice::narrow`, `field/record.rs`
  (`narrow_descriptor`).
- **What is wrong:** the narrowing is deliberate (decode at f64, narrow once, see the pitfall on a stateless
  result generalised to a trajectory), but there is no overflow check, so a huge window coordinate becomes `inf`
  and is later labelled `sim_failed` instead of refused at entry.
- **Change:** one `narrow_checked` returning `Err` on a non-finite result, used at the three entry points.
- **Test:** a plane with `1e40` in `z0` gives a refusal, not a field of failures.

### 30. Errors in the GUI and CLI are strings (M)

- **Where:** `crates/gui` (69 `Result<_, String>` signatures; `real/progress.rs:46, 99, 118`, `real/mod.rs:60`
  repeat `format!("gui: the field: {e}")`), `crates/prin/src/profile/mod.rs:61-82` (every failure becomes exit
  code 2), `crates/prin/src/node.rs:84-109`, `crates/render` (about 108 `Result<_, String>` against 13 typed
  enums), `crates/validation` (467 string errors against one `GpuError`).
- **Change:** a small `GuiError` enum (Field, Gpu, Settings, Stain); a `prin::Error { Usage, Io, NoGpu, Trace,
  .. }` with `exit_code()` so a script can tell "no GPU, skip" from "bad input" (and document the table in the
  help); `RequestError` in render as an enum.
- **Test:** an exit-code test per failure kind (control: a missing file does not give the no-GPU code).
- **Plan:** helps "failing gracefully" (TASK-M8-29) and is needed before `prin bench` and `prin batch`
  (TASK-C8-01, TASK-M8-74).

### 31. The validation gates abort instead of reporting (M)

- **Where:** `crates/validation/src/gpu.rs:233, 258, 284-285, 370-371`, `golden_scene.rs:1364, 1816-1818`,
  `roundtrip.rs`, `tier_l.rs`, `prop.rs`.
- **What is wrong:** `GpuHarness::prepare*` returns a bare `Prepared` and panics, so one gate with no GPU or a bad
  fixture aborts `gate --all` and loses the report for the other gates. Panics in helpers that tests call are
  fine; the gates' paths are the problem.
- **Change:** `prepare*` returns `Result<_, GpuError>`; each gate call is `?`-converted or wrapped so `--all`
  records a failed gate and continues. One more checked item: `heggie::decide_fd` indexes `table[0]` unchecked
  (also listed in `plan/KNOWN.md`).
- **Test:** a gate fed a broken fixture reports failure rather than aborting the process.
- **Plan:** neutral; helps the Windows and browser gate runs (TASK-M8-40, M8-41).

### 32. Panics a user can reach in the engine (S)

- **Where:** `crates/engine/src/path/blend.rs:495` (`decoded.degenerate.expect(..)` on a user-chosen blend end;
  asserts at `:1011, :1031-1032`), `backwards_table.rs:125, 138`, `trajectory.rs:294`, `synthetic.rs:325, 343-344`.
- **Change:** return the typed error that already exists (`NoState`); leave the `serde_json::to_vec(..).expect`
  sites with a one-line invariant comment.
- **Test:** build the degenerate case and assert `Err`.
- **Also:** the GUI has six `unreachable!`/`panic!` sites that a new step kind turns into user-facing panics
  (`explore/manifold_view/navigate.rs:277`, `explore/trajectory.rs:707`, `explore/time.rs:92`,
  `explore/compass.rs:1692, 1704`, `explore/overlays_menu.rs:120`). Replace with typed accessors per step kind
  and an `OverlayToggle` enum (S).

### 33. Settings are written on the UI thread (S)

- **Where:** `crates/gui/src/app.rs:312` (`save_settings`), called at nine sites including splitter and console
  drags (`:1180, :1273`); `crates/gui/src/capture.rs:283, 441, 504, 510, 540` and `bench.rs:447`
  (`let _ = headless.frame(..)`).
- **Change:** mark dirty and write once at the end of a frame, logging every change of failure state, not once;
  have the headless frame return a report and fail the capture on a failed draw, so a screenshot is never taken
  from a stale picture. A settings value of `NaN` makes `to_json` panic (`settings.rs:99`): return an error.
- **Test:** a drag of 100 moves writes once; a capture whose draw fails returns `Err`.
- **Plan:** helps the golden frame (TASK-C1-02) and the browser (no file system).

### 34. The GUI's big types (L, neutral)

- **Where:** `crates/gui/src/app.rs:116-188` (`App` has 37 fields, 15 of them `pub`), `:606-998` (`frame` is 392
  lines), `crates/gui/src/side.rs:24-89` (14 trait methods, five of them no-ops or `None` on the real side;
  `is_mock()` and `window_title(is_mock: bool)`).
- **Change:** split `frame` into `tick_clock`, `rebuild_key_tree`, `layout_and_chrome`, `draw_page`; group the
  console and the hold/history fields into structs; make the fields `pub(crate)`. Split the trait into
  `EngineSide` and an optional `MockExtras` (clock, trace, fit); replace `is_mock()` with a title the side
  supplies.
- **Test:** the existing suites and screenshot goldens identical; one extraction per change.
- **Plan:** the trait split is needed before the mock goes test-only; the clock and trace parts are low value
  because they go with the mock.

### 35. Public surface wider than its users (S, neutral; sequence after item 4)

- **Where:** engine `lib.rs` (about 40 `pub mod`; `backwards_table_extended`, `ftle` have no other users, `lock`,
  `picking`, `flat_grid` one each), render `lib.rs` (about 80), validation `lib.rs` (54), `gui/src/lib.rs`
  (every module `pub`), `crates/render/src/pipeline_cache.rs` (about 40 `pub fn`).
- **Change:** `pub(crate)` module by module; test-only helpers behind `#[doc(hidden)]` or a `testing` feature.
  The compiler is the test. Do the GUI one after the mock moves, since its 52 integration tests are the main
  importers. Also: `crates/engine/src/lib.rs` line 4 still says "the rest is still a skeleton" about a
  49,000-line crate.

### 36. Tooling

- **Job queue default path and a missing directory (S).** Checked: `xtask/src/jobq.rs:58` hard-codes
  `/Volumes/X10 Pro/Principia/orch/jobq`; `CLAUDE.md` and `plan/MACHINES.md` tell agents to compile through
  "the job queue (`orch/`)" but there is no `orch/` directory in the repository (the queue is `cargo xtask job`).
  Default to a per-user state directory with `PRINCIPIA_JOBQ` as the override; reword both docs (edit the
  line in `CLAUDE.md`, which is at its line limit). Test the default does not start with `/Volumes`.
- **The lint job builds the GUI stack (M).** `xtask/Cargo.toml` pulls `egui`, `egui-wgpu`, `wgpu`,
  `cargo-gpu-install` and `naga`; the hosted `checks` job sets `cache-targets: "false"`, so every pull request
  builds `xtask` cold, to run text and metadata lints. Put screenshot, golden, bench, build-kernel and
  web-skeleton behind an xtask feature on by default and run `checks` without it. Compare the job's wall time.
- **Three lists of lints (M).** `xtask/src/ci.rs:22 and :76` (`RUNNERS`, `PROCESSES`), `.github/workflows/ci.yml:67-79`,
  and `xtask/src/main.rs:226-232`. `lint parity-tiers` is in none of them (I found it only run by a kernel
  test). One `const LINTS` table feeding all three, and a test that every `lint` arm is in it.
- **CI file repetition (S).** Checked: `ci.yml:249` has `github.event_name == 'pull_request' && (github.event_name
  != 'pull_request' || ...)`, whose second clause can never differ. The disk-freeing block and the lavapipe
  restore triple are copied three times; make them composite actions.
- **`win-gpu.yml` is 1,360 lines (M–L).** `win-vulkan` and `win-dx12` repeat about 45 steps each with the same
  gating. Move the suites into one table-driven script with a backend parameter; keep the tested security
  guards. Needed before DX12 compute adds suites. The Windows and WSL machinery has about 24,800 lines of tests,
  over a third of `xtask`'s test lines, for a run described as a measurement and never required.
- **Cache key bumped by hand (S).** `ci.yml:94, 139` (`shared-key: test-deps-opt2-strip`): derive it from a
  hash of the archive flags, or test that it contains each flag.
- **Not worth doing yet (low).** `xtask` CLI to `clap` (`main.rs:8-137`, flag parsing written three ways, 200
  lines of measurement code in `main.rs` that belong in `libm_pin.rs`); moving `jobq.rs` (1,892 lines) into its
  own crate.

### 37. Smaller items, grouped (S each, mostly neutral or low)

- **Registry panics (S).** `crates/render/src/colour/outcome.rs:242`, `colour/chazy.rs:321`,
  `colour/field_ramp.rs:628, 636`: `pub` loaders `panic!` if the embedded registry fails, at first colour use.
  Return a `Result`, or add one test over every shipped entry. Helps the node SDK, which edits that loader.
- **Hot reload (low).** `crates/render/src/hot_reload.rs:89-101` re-reads every file each poll and skips read
  errors; only tests call it and the node SDK may replace it. Leave it.
- **Parameter refusals are dropped (S).** `crates/render/src/frame_record.rs:751` (`let _ = current.write_param`):
  record the refusal as an event, as `skipped` already does at `:652`, so a node author sees why a slider does
  nothing.
- **Render's stringly GPU surface (S).** `crates/render/src/headless.rs:74-80` (`Draw` carries `layouts` and
  `groups` as parallel slices checked by length), `pipeline_cache.rs:208` (`encode(ty, &[f64])`), `:333, :358,
  :370` (two near-duplicate group builders). Take `&[(&BindGroupLayout, &BindGroup)]` and one function with
  `Option<&Buffer>`.
- **Primitive obsession in the engine (M).** `survey_uniforms(key, samples: u32, copy_index: u32)`,
  `Marcher::copy(i: usize, copy: u32)`, `[usize; 2]` sizes, `raw: Option<[f64; 8]>, mass: f64` in `ladder`
  (`lookup.rs:1226`), and the `total = samples * (copies + 1)` off-by-one hazard (`flat_grid.rs:359-363`).
  Add `CopyIndex`, `SampleIndex` and `GridSize`; helps typed quad addresses.
- **Shared pool built twice (S, low).** `crates/engine/src/pool.rs:121-131`: `shared()` builds a second `Pool`
  (spawning threads) before losing the `get_or_init` race. Build inside `get_or_init`.
- **Instant on wasm (S).** `crates/engine/src/decode_dispatch.rs:353` uses `std::time::Instant`, which panics on
  wasm (the engine has `web-time`). Also `forward_table.rs:62` spawns a std thread scope.
- **Kernel odds and ends (S, neutral).** `crates/kernel/src/decode/hold.rs:57-85`: the only `unsafe` in the
  kernel is two copy-pasted index helpers whose justification is a caller contract the type does not enforce;
  move to one module and `debug_assert`. `occupant/mod.rs:207, 214` and `driver/advance.rs:459` use `panic!`
  in default associated consts to force a missing item (an ordinary "missing item" error would read better) and
  one message cites a historical id, which the code rules forbid. `driver/advance.rs:67` and `substep.rs:88`
  convert counts to f32 with `as`, exact only below 2²⁴: add a const assertion beside the register's largest
  count.
- **Ledger (M, neutral).** `crates/ledger/src/constants.rs`: `ConstantBuilder` (101-178) makes every field an
  `Option` and turns a missing key into a string that no helper can produce; a threshold's relative basis is only
  checked at run time. Make the builder the complete `Constant` (the schema hash at `version.rs:293` must stay
  byte-identical). The 2,086-line file's `REGISTER` (`:1963`) is a hand-maintained list: a constant defined and
  not listed is silently absent. A test counting definitions against `REGISTER.len()`, or a macro emitting both.
- **Third-party unsafe (S).** `crates/validation/src/escape_checks/march.rs:458`: justified; could be a
  `bytemuck` cast if the type is `Pod`.

---

## Before the next steps

For each upcoming step: what in today's code gets in its way, and the smallest change that clears it. All
locations are above; the item numbers say where.

| Step | What gets in the way | Smallest change |
|---|---|---|
| **The picture follows the view (#218), then the real capture, Play clock and legend** | The field is one blocking call with no job, epoch or key (item 2); `time_source`, `trace` and `compute_ic` are `None` on the real side (`side.rs:287, 291, 346`); the store returns an empty legend (`contract/store.rs:357-359`). Play needs the trajectory interface (TASK-M3-67), because stored records hold only the end state. | Item 2. For the legend: `StateStore::set_legend`, fed from `Field::classes()` (S). Do not build Play before the trajectory interface exists. |
| **Mock becomes test-only** | Thirteen real-path uses (item 4); the trait shaped by the mock (item 34); about 64 test files use it. | Items 4 and 34. Then every mock-only GUI feature (tile bounds, invalid-pixel hook, Fit, clock, trace, pin sample, canned legend, canned stain) gets a real implementation or is deleted. |
| **One chart system** | The chart is not in `SimConfig` (item 3); the GUI's presets, saved list and tilt are chart-specific; the engine has twin lock, centre-on-pin, tilt and slice leaves (item 15); about a dozen places per new chart (item 16). | Item 3 first. Deletion order: the saved chart's own tilt (`manifold_view/saved_tilt.rs`, 276 lines), then the preset table (`PRESETS`, `PRESET_HOMES`, `manifold_view/mod.rs:56, 100`), then the saved list's own plane and frame fields (they become a `ChartRecord`), then the twin leaves in `engine::path`. Each deletion comes with a test that old and new routes agree bitwise on the registered charts. The GUI uses no `chart_authoring` today; its presets should come from the registry. |
| **GPU frame loop replacing the CPU backend** | No code calls the GPU survey; the app's device lacks the engine's features and limits (item 5); readbacks block and panic (item 1); the survey is rebuilt per call and its uniforms cannot be written (item 27); slot order and record size differ from what the colour pass reads (item 27); the Heggie calibration is CPU-only (item 28); the CPU `stop_on_escape` option is not read by the GPU (`plan/KNOWN.md`); the real canvas has seven locks, one held across a wait (item 12); `Payload` holds CPU `Vec<Outcome>` that feeds the histogram, picking and legend. | Items 1, 5, 27, 28, 12. For the payload: let `Payload` hold either CPU records or a GPU buffer, with an outcome readback or the swatch lookup in the shader. Say in the plan which charts the GPU decodes in-kernel and which from CPU tables (see M4-05 below). |
| **Tile quadtree and refinement (C5, C6)** | A quad is an index in a uniform grid (item 26); `Pool::map` has no priority or cancel (item 2); `RealSide::show_span` and `fit` are no-ops and `FIELD_SIZE` is constant (`real/mod.rs:55`); one dense grid is assumed (`real/mod.rs:466-468`); the placement cache is unbounded (item 23); no key type (item 25). | Items 2, 23, 25, 26. Add a place for "these tiles are refined, these are pending" to the field job's pass type. |
| **Node SDK** | The shader text builder's long lists (item 22); the per-thread registry and `std::fs` bypassing the reader (item 24); registry panics (item 37); the GUI's per-frame stain content (item 8); one stain compile worker. | Items 22, 24, 8. |
| **Browser build** | Page-thread compute (item 13); no wasm job in CI (item 6); `checked` is a no-op on wasm (item 20); blocking readbacks (item 1); `Instant`, `thread::scope` and `block_on` (items 5 and 37); the kernel WGSL is a build output under `target/spirv/` that no Pages job builds, so a browser GPU path has nothing to run; the worker layout the tasks describe does not exist. | Items 1, 5, 6, 20; for the WGSL, have the Pages job fetch the kernel cache by `kernel-src-hash` and embed the output; see the M8-37 text change below. The state and snapshot types derive only `Clone, Debug, PartialEq`: serialise `SetField` and `Snapshot` before any worker split. Hazards that are not `Rc`: `thread_local` pipeline counter (`compute.rs:439-443`), `BROKEN` in `gui/src/stain/needs.rs:101`, thread-local memos in `exact.rs`. |
| **DX12 and Vulkan on Windows** | `path()` refuses DX12 (item 5); the `dx12` feature is split across engine, gui and validation and absent from `xtask`; the adapter is whatever wgpu prefers; no VRAM figure on DX12; `win-gpu.yml` copies a job per backend (item 36). | Item 5; one `dx12` feature on `xtask` that turns the others on; an adapter filter; the table-driven Windows script. |
| **Background export and `prin batch`** | `headless::render` recompiles every call (item 23); readbacks (item 1); no job or progress type; a single error type is needed to classify failure (items 7 and 30). | Items 1, 7, 23, 30 and the cancel token of item 2. |
| **Undo with blast-radius metadata, caches** | No key type (item 25). | Item 25. |

## Plan and design

Places where the plan or the design is unclear, contradicts itself or the code, or will be dear as written.

1. **The chart tasks in C2 wait on C6 and C8 in the tasks file.** `plan/PLAN.md` says C2's pieces "land with their
   controls in the running app", but in `plan/tasks.yaml` TASK-M8-89 (listed in C2) depends on TASK-M8-88 (C8),
   which depends on TASK-M6-20, M6-21 and M6-22 (all C6); those depend on M6-01, M6-15, M5-28 (which needs M5-21,
   the frame loop). TASK-M8-87 and M8-90 also depend on M8-88, and M8-55 (C2) on M8-56 (C5), which depends on
   M8-87 (C2): a loop. (Read from the file by one pass; re-check the edges before editing.) Proposed text,
   replacing "Each piece lands with its controls in the running app":
   *"C2's engine tasks land with the chart switcher on the real field (the first task below). The tasks marked
   'on the real engine' wait for their C5 and C6 dependencies; the `depends_on` lines in `tasks.yaml` give the
   order."* Then drop the C6 and C8 dependencies from the C2 tasks, or move those tasks to C6, and add a first C2
   task: the chart in the saved settings (item 3), the field drawing any registered chart, and the GUI's presets
   read from the registry.
2. **C1 describes work that exists.** `plan/PLAN.md` C1 says nothing else starts until TASK-C1-01 merges, and
   describes `engine::field`, `FieldBackend` and `RealSide::canvas`: all in the code (`engine/src/field.rs`,
   `gui/src/side.rs`, `gui/src/real/`, `gui/src/cli.rs:68-90`). `plan/tasks.yaml` has 396 entries and three
   marked done. Replace C1 with: *"C1: the picture follows the view. Move `Progress` into the engine as a field
   job (step, cancel on drop, epoch); the window's pan, zoom and resize restart it; a coarse pass first. No tile
   quadtree yet; C5 replaces the job's internals."* Keep TASK-C1-02, the golden frame.
3. **The field backend text will not carry C4 to C6.** `plan/PLAN.md` C1: "`(SimConfig, window, size) -> Field`
   ... behind a `FieldBackend` trait ... The GUI calls only this." Change to: *"`FieldBackend::start(request) ->
   FieldJob`: a job yields passes, carries an epoch and is cancelled by drop. A `Field` is the CPU readback of a
   finished pass; on the GPU a job holds buffers."* Also the C4 intro says "the GPU only integrates the starting
   systems the CPU hands it" while TASK-M4-05 says the kernel decodes from chart uniforms and variants say every
   view is filled from the CPU's f64 evaluation: say which charts the GPU decodes and which come from CPU
   tables.
4. **TASK-M4-05 contradicts the code and TASK-M6-07.** The task says "there is no IC buffer and per-frame CPU
   work is a uniform write and a dispatch"; `flat_grid.rs:6-9` says "the GPU reads records and decodes
   nothing", and `latent_records` decodes every sample on the CPU at f64. The linearised decoder in TASK-M6-07 is
   CPU f64 work, which only fits the code's approach. Replace with: *"v1 decodes on the CPU at f64 and uploads one
   record per sample; in-kernel decode from chart uniforms is a later optimisation, allowed only where its f32
   decode agrees with the record within the parity tolerance. Per-frame CPU work is the record write for new
   quads, and a dispatch."*
5. **The browser tasks describe a product that does not exist.** TASK-M8-37 names `web/package.json`,
   `src/main.ts`, `src/engine.worker.ts` and `crates/engine/src/wasm/*`; M8-38 names a membrane module and
   `cargo xtask lint membrane`; M8-40 names `web/tests/*.spec.ts`. None exist. What exists is `gui::web`, which
   runs egui and the real engine in one main-thread context on the CPU (`web.rs:1-6`), a worker entry that
   refuses to start, and `cargo xtask web-skeleton`. The architecture note and state contract say the engine
   stays in a worker with an `OffscreenCanvas`. Proposed goal for M8-37: *"v1 web is the gui crate compiled to
   wasm on the main thread, with a progressive field (done). This task replaces the CPU field with the GPU path
   through asynchronous readback. Moving the engine into a worker on an `OffscreenCanvas` is a later task, taken
   only if a measured main-thread stall justifies it; it needs cross-origin isolation, a second device, a copy
   between surfaces, and serialised `SetField` and `Snapshot`.* And for M8-41: *"Pages deploys only after the
   runner in `web/skeleton/runner/` loads the site and reads a field equal to the desktop's."* Today `pages.yml`
   deploys on a push to main and checks only that files exist, so a blank site would deploy. Also, the task files
   cite a frozen decisions file as if it were live; point them at the contract text.
6. **The contract and the code disagree about where the chart lives.** The GUI state contract lists "chart id +
   params" in `SimConfig` and says an active saved chart is "SimConfig's chart id and params"; `chart_record.rs`
   says the opposite. Pick one in the plan: `ChartRecord` is part of `SimConfig.chart`, and the contract line is
   true after the first C2 task.
7. **The sim key is defined twice.** TASK-M4-08 (`resolve.rs`) and TASK-M5-06 (`keys.rs`) both define `SimKey` and
   the render key with different component lists (M4-08 adds fast-math and the ledger hash; M5-06 adds the
   playhead and lock exclusions). Say M4-08 owns `SimKey`, `RenderKey` and `resolve`; M5-06's goal becomes
   *"`CacheIdentity` and `CompatSignature` on top of M4-08's keys"*.
8. **"Deleted, one area per change" has no order.** Add after that sentence in `plan/PLAN.md`: *"Order: saved-chart
   tilt, then the preset table, then the saved list's own plane and frame fields, then the twin lock and
   centre-on-pin leaves in `engine::path`. Each deletion comes with a test that the old and new routes agree
   bitwise on the registered charts."*
9. **The mock's end state is stated three ways.** `plan/PLAN.md` says "the mock stays behind `--features mock`";
   `gui/src/side.rs:1-8` and `lib.rs` say "always compiled"; the owner's direction is "becoming test-only". Say
   once: the `mock` module compiles under `cfg(test)` and the feature only, the real path has no `mock::`
   references, and each mock-only GUI feature gets a real implementation or is deleted.
10. **The board is stale.** `plan/tasks.yaml` marks three tasks done against about 234 finished; the README grid
    reads it. `docs/design/principia_node_sdk.md` says TASK-M7-83, M7-84 and M7-88 are done and the code agrees
    (the built-in table is gone, `saved.rs` and `folder.rs` exist), but `tasks.yaml` has no `done` for them while
    M7-77 (which depends on M7-83) is done. The grid rule (`tasks.yaml:2`, `scripts/progress_banner.py:49`:
    `^task/(TASK-[CM]\d+-\d+)$`) ignores work merged under other branch names, so only a `status: done` line can
    fix it. Mark the finished ones, after checking M7-80 and M7-14 against their acceptance tests. Remove the
    "Done" rows from the SDK doc's table, keeping the open ones.
11. **Dangling and duplicated references.** `plan/PLAN.md` cites TASK-M2-93 (no `tasks.yaml` entry);
    `plan/KNOWN.md` cites TASK-M0-85 for DX12 compute (no entry; the work is mostly item 5); TASK-M3-80 is in no
    plan bullet's file list; `plan/tasks/` has 393 files against 396 entries (C1-01, C1-02 and M3-80 have no
    file). `docs/read_first/principia_INDEX.md` says "183 files in `docs/`" (2,464, of which 1,888 are in
    `docs/incoming` and 393 in `docs/gui`) and names `memory_tiers.md` and `.principia-seq.json`, which I could
    not find. `plan/KNOWN.md`: delete two of the three "no dx12 feature" entries and the "What was run at import"
    status note; tidy the first entry's closing paragraph, which mixes history with a live gap.
12. **`plan/MACHINES.md` says the PC takes "the C4 GPU tasks"**, but only two tasks are marked `machine: pc`
    (M0-58 and M0-73). Mark the C4 GPU tasks or reword, so the Mac's orchestrator does not also dispatch them.
13. **The nodes' "the app is a user's folder" proof.** `docs/design/principia_node_sdk.md` rule: say that the
    registry is a value passed to workers (item 24); until then the proof holds on one thread.

## Found already built, so not suggested

- `engine::field`, the `FieldBackend` trait, a CPU backend and `RealSide`, which the opening of C1 asks for.
- A wasm-safe arm of `compositor::checked` and a worker-less `PipelineCache::inline`: wasm is partly handled
  already.
- Typed errors in the contract code, `Pool::map`'s deterministic design, the one non-test `unsafe` in the
  engine (`compute.rs:517`, with its safety comment), and `xtask deps` enforcing the crate direction. The kernel
  has no runtime `unwrap`, `expect` or `assert!` outside tests; its panics are const-eval build failures.
  `prin` returns an exit code and has no `unwrap` outside tests.
- No kernel `atan2` site I read bypasses the signed-zero select. A few call lines were not individually read.
- Actions are all pinned by commit; the workspace's crate dependency direction is clean (`kernel` depends only on
  `spirv-std`, `ledger` on `libm`, `engine` not on `gui`).
- Not found, and said so rather than invented: no precision bug in the kernel; no per-frame shader text building
  in render; no blocking poll on a per-frame path (all seven are one-shot readbacks).

## Calls worth a second look

- Items 2 and 3 together are the large change; each is useful alone. If one has to wait, do item 3's
  `Send + Sync` bounds and item 2's key-on-payload first: both are small and each removes a failure that arrives
  with the first real recompute.
- Item 14 (test binaries) is the biggest saving in CI time and the biggest diff; it can be done crate by crate.
- Items 22 and 34 are tidy-ups that help later work but change nothing the owner sees; do them only when the next
  task in that file needs them.
