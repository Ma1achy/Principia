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
2. **`Device` behind `Dispatch`: the GPU in the app.** From #275: the wgpu `Device` (pipelines, readback, the
   row-at-a-time submission with a cancel check and progress tick between rows, kept as `Device`'s private chunking),
   the Run window switch, the footer readout, `cli.rs`/`capture.rs` flags, `app.rs` device wiring, `ship_modules`,
   module packaging and the CI build-kernel, capture-diff and smoke changes unchanged, and its CPU/GPU agreement tests
   rewritten as section 5's gates. `FieldService` and the browser's `Stepped` each hold one `Dispatch` chosen by tier;
   a tier change swaps it and recomputes. The GPU now takes every rule, pair, word and copy, and any grid shape.
3. **Live march and one scheduler.** `step`/`snapshot`; `FieldService` drives it natively, the browser calls the same
   `step` per frame; `Stepped`, `Progress`'s cursor and the `stepped`/`service` pairs in `side.rs` deleted.
   App: the picture refines live, native and browser.
4. **WebGPU.** The browser builds `Device` with the `Poll::Pending` path; smoke in `web/skeleton/runner`.
5. **Rewrites of the dependent tasks** (section 7), each as its feature lands on `Field`.

**Deleted from #275:** `Backends` and `set_tier`'s `has_gpu` logic (`field_service.rs:277`), `TileKey::on` and the
backend field's tier meaning, the automatic fallback (`side.rs:665`), the refusal of non-default rules and pairs, the
`FGW_UNBOUND` word, the square `8·2ⁿ` requirement, `check_default_only` for the device, the tests that assert
those refusals or the fallback, and its `plan/` edits (rewritten per section 7). **Behind `Dispatch`:** everything
that touches `wgpu`. **Unchanged:** the build, packaging and capture plumbing.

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
| 4 | `Pending` then `Done` equals blocking result | result read before ready |

## 7. Plan tasks absorbed or rewritten

- **Bounded dispatch (TASK-M4-09):** text becomes "the chunk is `Field::step`'s unit on every dispatch".
- **Frame loop over the flat grid (TASK-M4-10):** rewrite as the live loop over `Field::step`; delete "GPU only".
- **Checkerboard (TASK-M4-11, M4-12):** the phase mask is a slot mask in `step`, both dispatches.
- **FTLE (TASK-M4-13):** the shadow is a slot layout option on `SlotBuffers`; the CPU gains it by the same entry.
- **Inspector engine side and divergence overlay (TASK-M4-16, TASK-M8-17):** f64 trace on `Lanes`, f32 trace
  on `Device`, overlay compares them; the honest comparison is section 5.
- **Quality tiers (TASK-M5-02):** tier sets the default `Dispatch`; delete the automatic-fallback clause.
- **Payload store, state cache (TASK-M5-07, M5-08):** the store is `SlotBuffers`; resume points are the slots.
- **Frame loop and live set (TASK-M5-21):** driven by `Field::step`, same on both.

## 8. Risks and open questions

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
