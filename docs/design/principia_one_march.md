# The one march: a regulariser box around a stepper box

**Built:** the pins; run-time `Δ_sync` and `η` for the regularised marches, with `Δ_ref` in Heggie's and logH's step
rule; the regulariser skeleton and the one loop in the kernel (`driver/march.rs`, `regularisation/interval.rs`); the
GPU survey on the loop, one entry per pair module, chunked at landings, with the live-slot list and the settled count
built on the GPU (`stage/survey.rs`, `engine::flat_grid`); the CPU field, the inspector, the hover line, `first_slice`,
`precision`, the trajectory interface and the validation sites on the loop, with `Resume`, `advance_work` and
`march_on_work` deleted; the FTLE shadow as the loop's co-march under `none` (`driver/benettin.rs`'s `march_ftle`,
on the CPU and in the GPU's FTLE entries, which march whole, unchunked), with the wrapper and `OWN_SAMPLING`
deleted. A regularised pair reports no FTLE until its joint shadow step is built (TASK-M3-74).

Every trajectory, on the CPU and the GPU, for every regulariser × stepper pair, is marched by one loop. The
regulariser owns time and lands on a fixed sync grid; the stepper takes one step; the loop counts landings. The
reference outputs this design is held to are pinned in `crates/engine/tests/march_pins.rs` (TASK-M4-40).

## Why one march

The code marches in two ways, plus a third route:

- **The kernel wrapper** (`crates/kernel/src/driver/wrapper.rs`, the macro-step loop) walks a 0.001 macro grid. The
  GPU survey entries (`crates/kernel/src/stage/survey.rs`), the survey variants, FTLE and the host check use it.
- **The CPU field** (`crates/engine/src/field/record.rs`, `Seam` over a `Grid`) walks `Δ_sync = 1/8` for regularised
  pairs and `dt_macro` otherwise.
- **`Direct`** (`record.rs`) calls `heggie::march` around the seam.

What that costs:

- **Idle passes.** Under a regularised pair, 124 of 125 macro passes integrate nothing but still run the clock
  stamp, the substep law, the Welford update with `welford::y`, `readout.after_macro` (up to 3 `atan2`),
  `CoMarch::after_macro`, `Geom::new` and the rewrite of `carried`.
- **Different diagnostics per backend for one pixel.** The wrapper's Welford counts each frozen state about 125
  times (a staircase); the CPU field counts it once per boundary. `mean_y`, `C_ty`, `t_end_step`, `closure_step`
  and `t_dmin_step` are on different grids.
- **A half-wrong flag.** `saturated` (descriptor bit 5) is set by the unregularised substep law
  (`driver/substep.rs`) under pairs that ignore `n_sub`, as well as by the regularised floor and entry-cap signals,
  which are correct. The refinement's integration floor reads the separation-floor count, not `saturated`, so with
  regularisation off it reads nothing until this is fixed.
- **Dead mid-interval pausing.** `Resume` (39 words, `driver/carried.rs`), `advance_work` and `march_on_work` get a
  finite work bound only in tests; the app passes `u32::MAX`. The pause logic is copied into Heggie, logH and
  Aarseth–Zare, and contradicts the contract's "it never stops between boundaries"
  (`docs/contracts/principia_integrator_contract.md`, Part 2a).
- **Speed on the M3 Pro.** On the latent field the GPU is 3.7× slower than the CPU march of the same kernel
  function (64², 17.7 s against 4.7 s); on identical figure-eights it is 2.5× faster at 64² and 1.4× at 256². 16×
  the pixels take 28× the time, which points at register pressure: the chunk entry is one inlined function of about
  18k WGSL lines with 2,240 variables. Fast math saves 12%.
- **Removing `Resume` is not a speed lever.** The plain `survey` entry, with no `Resume` and one arm, ran 2–4%
  slower than `survey_chunk` at 256² and 10–12% slower at 64², on identical lanes and the same timed work (TASK-M4-40). The outer loop's 75-word WGSL header becomes about
  1,500 live scalars at the Metal IR's loop header, far past about 128 registers a thread, so the interim speed-up
  rests on the stripped-kernel experiment and the hot/cold split (TASK-M4-43), not on deleting the pause.
- **Idle passes are about a third of GPU time.** With `dt_macro = 1/8` (one pass per interval) the outcome classes
  are bit-identical to `dt_macro = 0.001` at 64² and 256², and 256² runs 382 → 257 ms per interval (3.9 fps); the
  CPU at 64² runs 7.1 → 3.3 s. The GPU is still slower than the CPU on the same samples, so most of its cost is in
  the integration itself: code size, spilling and divergence.

## The design

Two nested boxes and one loop. Every regulariser × stepper pair is valid, and each box is a component the user can
swap.

### The regulariser, the outer box

It owns time, through one interface for every choice: none, Heggie (Eq. 20, Eq. 22), logH/TTL, Aarseth–Zare and
later ones.

- `advance_interval(carried, state, k) -> Landing` takes the trajectory from sync boundary `k` toward `k + 1`.
- `Landing` has two separate fields: `landed` (it reached `k + 1`) and `end` (an outcome fired: collision, escape,
  failure, budget). Both can be true at once: a terminal can fire on the landing step, and collision and escape can
  tie (`driver/cadence.rs`).
- Each regulariser contributes only its maths: registering into its coordinates, its time transformation and
  step-size rule, landing on the boundary, and mapping back.
- The skeleton every regulariser shares is written once: step until landing, count steps, check the budget and the
  interval cap, call the per-step watchers, land.
- Boundaries are integer indices everywhere. No float clock is accumulated.

**None** is the identity transform. `dt_step` is its setting, and an interval is `M = Δ_sync / dt_step` integer
blocks; under none, the config refuses a `Δ_sync` that isn't a whole multiple of `dt_step`, and refuses
`M × N_max` above the interval step cap, so none never force-lands. Regularised pairs need no `M`. `N_sub(d²)` is chosen once per
block from the bucket law (`driver/nsub_table.rs`), with no clamped last step.

- At the defaults (`Δ_sync = 1/8`, `dt_step = 0.001`, `M = 125`), `0.125/125 == 0.001` exactly at f32 and f64, so
  none's states are bitwise the wrapper's for `T ≤ 65.535`. Above that the wrapper stretches its step
  (`dt_macro = max(1e-3, T/65535)`) and none does not, so long horizons have less truncation error than the wrapper's
  and more f32 roundoff, from more steps: at `T = 200` (three times the steps), the figure-eight's stored f32 energy
  drift under KDK is 8.0e-5 against the wrapper's 2.0e-5, and Euler's 0.134 against 0.278.
- The `N_sub` thresholds are separations only, calibrated for 0.001. A non-default `dt_step`'s thresholds are
  uncalibrated and shown as such until they are re-measured.

### The stepper, the inner box

KDK, Yoshida-4, Yoshida-6, RK4 and Euler (debug only): `step(state, h) -> state`. It knows nothing of grids,
sampling or statistics.

### The one loop

In the kernel, used by every caller:

```
k = start; done = false; work = 0
while k < end && !done && work < work_bound:                  // flags in the condition (determinism rule 5)
    landing = regulariser.advance_interval(carried, state, k)  // per-step and co-march hooks run inside
    work += landing.steps
    if landing.landed:
        k += 1                                                 // only a landed interval is completed
        done = consumers.on_landing(landing, k)                // may end the march (stop on escape)
    done = done || landing.end
```

- **Per-step watchers** keep their cadence: failure, COM projection, energy/`L_z`, `I_max`, the collision detector,
  the `d_min` latch, word crossings, and closure (per block under none).
- **The co-march hook** for the FTLE shadow: per block under none, replaying each block with the sample's `N_sub`;
  per step (the joint step) under the regularisers, as Heggie × RK4's shadow defines it (TASK-M3-74).
- **Per-landing consumers** run once per boundary: Welford/diffusion, the shape readout `θ̃` and its winding, the
  escape window, and the FTLE renormalisation count.
- **A march that ends mid-interval** stores its latched state off-grid. That interval is not completed, so Welford
  and `θ̃` exclude up to one `Δ_sync` of trajectory.

### One clock

`Δ_sync` is the only sampling grid, for every pair. It is a runtime setting with default 1/8, carried by
`SurveyUniforms`, the sim key, the cache key and the ledger.

- The landing count and the step counts are u32 and internal. The 16-bit tick adds no refusal; `T`'s own range is
  unchanged.
- The kernel's marches take `Δ_sync` and `η` at run time: the direct marches through their parameters, and each
  regulariser's configuration through `params(Δ_sync, η)`. The occupant seam, which carries neither, marches at the
  configuration's `controls()`, the defaults. On the CPU a uniform gives the same bits as the folded constant; the pins
  check it.
- A horizon that is not a multiple of `Δ_sync` ends at `⌊T/Δ_sync⌋·Δ_sync` and labels as reaching the horizon.

### Event times keep 0.001 resolution

The stored event times, `t_end_step`, `t_dmin_step` and `closure_step`, are u16 ticks `τ`, not interval indices.
`τ` is `dt_step` (0.001 by default), or `T/65535` past `T = 65535·dt_step` (65.535 at the default), the stretch for
storage only. One rule holds for every pair and every `τ`:

- Landing `k` is stored at tick `⌈kΔ_sync/τ⌉`. An event, or an unlanded stop, inside interval `k` is stored at
  `⌈kΔ_sync/τ⌉ + ⌊t_local/τ⌋`, `t_local` the interval's own clock (under none, the block it happened in), clamped
  into the interval's range `[⌈kΔ_sync/τ⌉, ⌈(k+1)Δ_sync/τ⌉ − 1]`. So `n_land = ⌊t_end_step·τ/Δ_sync⌋` exactly
  (`T ≤ 200` keeps `τ` well under `Δ_sync`). The float-to-integer conversion clamps before the cast
  (gpu_determinism_note rule 3): exact on one device, structural across backends.
- Where `M = Δ_sync/τ` is an integer (the unstretched tick under none, and at the defaults), this is the same rule
  as `k·M + min(⌊t_local/τ⌋, M − 1)`, and `n_land = ⌊t_end_step/M⌋`. Where it isn't (`Δ_sync = T/n`, a stretched
  tick), the ceilings place each interval's ticks.
- Integration and the landing and step counts are unaffected by `τ`.
- **Raising `T` past 65.535** rescales the stored ticks to the new tick, one integer operation per field, clamped into
  each interval's new range; the march continues, with no restart. It does so once, from the unstretched tick: a raise
  from an already stretched tick is a new run, since each rescale floors and chained ones drift every held tick down to
  its landing. A raised record's event ticks are within one tick of a fresh march; such records live only in the
  session's column store and never enter the quad cache.
- The 16-bit tick adds no refusal; `T`'s own range is unchanged.

### Chunks end only at landings

The work bound is the device watchdog's (`engine::flat_grid::Chunk`, ledger `dispatch_chunk_work` = 32768), tested
at landings only. It is counted in force evaluations: every stepper call, retakes too, costs its pair's evaluations
per call plus a fixed `dispatch_call_work` = 32 (`engine::field::call_work`), and the chunk hands the march its work
over that cost in calls. A count of calls alone let a heavy pair's dispatch run past the watchdog: on one card a
regularised Yoshida-6 call cost about 130 µs where a KDK call cost under 90.

- Every interval has a step cap, `DISPATCH_CHUNK_SUBSTEPS` = 16384 steps. It bounds a stuck interval, not a dispatch:
  an interval at the cap holds a thread for seconds on a GPU (one of Heggie × Yoshida-4 at 16384 calls took over 2 s
  on an RTX 2080 SUPER), so a dispatch is under the watchdog only where no interval nears the cap. None's interval is
  at most `M × N_max` = 8,000 steps at the defaults, and the config refuses `M × N_max` above the cap, so none never
  force-lands.
- The cap counts every step: a landing's secant retakes and bisection halvings stop at it too, and the decision
  below is taken from the state saved before them. No interval takes more than the cap and one forced step.
- On hitting the cap, where the step rule's own step reaches the boundary, the interval lands with one step sized
  to the boundary (`(Δ − t)/d` in the chart's time, kept with no retake, the landing taken whatever the clock then
  reads), and the march continues. Where the rule's step falls short of the boundary, the interval ends at the cap
  with its budget exhausted: a step to the boundary there would be thousands of the rule's steps in one, across a
  close pair, and its state off the trajectory. This happens only under a regulariser. A cap hit sets bit 31 of
  `budget_bits`, so a stain or overlay can show where it happened; it never makes a copy unusable or a footprint
  `Undetermined`, which key on budget exhaustion alone (`Record::first_unusable`). A non-finite result is still caught
  by the failure check.
- A step sized to reach the boundary that leaves the clock where it was has stalled, and lands there, as the forced
  step would, without waiting for the cap. A composition with a negative stage weight can do this from the clock's
  last ulp: Yoshida-4's `w₁, w₀, w₁` take `t` one ulp below `Δ_sync` to `Δ_sync`, two ulp below and back, so the
  next step is the same step and the interval would spin to the cap. A step the landing retook never stalls; a clock
  that keeps moving, however near the boundary, never lands short.
- There is no `Resume`, `advance_work` or `march_on_work`: a chunk ends at a landing, and the next starts from the
  slot's mark.

### The substep law belongs to none

`n_sub` and `N_max` are recorded only under none. `saturated` is the substep law at `N_max` under none, or the
regularised floor or entry-cap signals.

### Winding and closure under coarse sampling

Closure is tracked per step (per block under none): it needs a shape and a chord, no `atan2` (`driver/closure.rs`).
`θ̃` is tracked per landing. How often `θ̃` turns by π or more between landings on the latent field is measured; if
that is not rare, `θ̃` moves per step too.

## Compiled per pair, minimal branching

- Each regulariser × stepper pair compiles to its own GPU module, the loop and both boxes monomorphised, on the
  one-SPIR-V-module-per-variant loading. No runtime switch on the pair and no dead options in a module: none's
  module has no transform code.
- Branches inside a module only where the physics needs them: event checks, the boundary landing, failure.
  Decisions on floats use `select` (gpu_determinism_note).
- **Finished lanes** are compacted through a GPU-side index buffer of live slots. State never moves and slot
  identity stays (lane `l` of workgroup `q` is sample `64·q + l`); carried, word, shadow and reduction buffers and
  `k_stop` are keyed by slot. Lanes share nothing, so compaction cannot change a word; compacted equals uncompacted,
  bitwise, is a guard.
- **The settled check runs on the GPU**, and the host reads a count, not every slot (at 8.4 M trajectories a full
  readback is about 1.7 GB a round).
- **Steps per interval differ within a dispatch.** Live slots may be ordered in the index buffer by the last
  interval's step count, so lanes of one SIMD group have similar work; measured, not assumed.
- Per module: WGSL and MSL size, and register use or spills from the Metal pipeline where it can be read.

## Accuracy and speed controls

- **How often the march is looked at:** `Δ_sync`.
- **How accurately it integrates:** `η` for the regularisers; `M` (so `dt_step`) and `N_max` for none.
- Heggie's and logH's step is sized from a fixed reference quantum `Δ_ref` (default 1/8, so the defaults stay bitwise
  at `Δ_sync = 1/8`; at any other `Δ_sync` the landings move), not from `Δ_sync`, so `Δ_sync` is "how often we look" and `η` is accuracy.
- Landings still depend on `Δ_sync`: the clamp and the landing retakes in `land()` (up to 4 secant and 64 bisection
  tries). States at common times are not bitwise equal across `Δ_sync`, and cost per unit time rises as `Δ_sync`
  falls. `cap_hit` and `overshoots` are defined against `Δ_ref` or `Δ_sync` explicitly.
- Aarseth–Zare re-registers at every boundary, so its accuracy depends on `Δ_sync` whatever the step rule (pitfalls
  §4: 0.44 decades of error per doubling of the re-registration count).
- All of them are in the sim config and the GUI.
- **Per-pair defaults** for the balance are the regularisation matrix: every pair measured across its controls on
  the one march, and each pair's defaults set from the results (TASK-M4-46).

## What the one march replaces

- The wrapper's macro-pass structure; `Journey::go_to`'s own grid logic and the `Direct` route; the `OWN_SAMPLING`
  switch.
- `Resume`, `advance_work`, `march_on_work`, and `Column::poll(work)` with a finite work bound.
- The duplicated fresh and resumed arms of `survey_chunk`.
- The separate `survey`, `survey_word` and `survey_chunk` entries: each module has one entry, and a whole march is
  rounds of chunks, none past `dispatch_chunk_substeps` of work: an unbounded dispatch trips a driver's watchdog.
- The `integrate*` entry points of the wrapper and `benettin.rs`, which collapse to the loop and one entry per use.
- The three inlined `regularised_step` call sites per interval in Heggie: the landing has one step call site.

## Callers on the loop

- **Engine:** the field, the inspector, the hover path, `first_slice`, `precision`, `ftle` and the trajectory
  interface (which already reads by boundary index).
- **Validation**, about 25 sites, among them `measure/delta_dep.rs` (one macro step at a time), `gate/symplectic.rs`,
  `escape_checks/march.rs` (`CoMarch` as a per-macro hook), `gate/burrau.rs`, and the figure-eight anchor, whose
  runtime non-dyadic `Δ_sync = T/n` passes `Δ_ref = Δ_sync = T/n`, so its η ladder is unchanged.
- Callers that observe per block under none use the per-block hook.

## What changes in stored results

- **Welford and diffusion:** one sample per boundary at spacing `Δ_sync`.
- **`t_end_step`, `t_dmin_step`, `closure_step`:** u16 ticks of `dt_step` for every pair (stretched past
  `T = 65.535`). TASK-M4-42 writes them in the kernel, bumps the payload schema and the sim-key version, and moves
  the read side's forms with them: `n_land`, Welford's `h = Δ_sync` and the FTLE's `completed_renorms`, all on the
  compiled-in `DELTA_SYNC`. TASK-M4-45 makes `Δ_sync` a runtime uniform.
- **`saturated`:** the substep law counts only under none.
- **FTLE:** `n_renorm` and `completed_renorms` are in landings and the denominator is the full elapsed time,
  `S/(t_end_step·tick)`; the shortest
  renormalisation interval is one `Δ_sync`. A calibration change, measured.
- **Unregularised runs:** integration unchanged at the defaults; per-sample `k_stop`, the time-tilted views and
  playback move to `Δ_sync` resolution (80 distinct times at `T = 10`). Pitfalls §1 is why coarse `t_end` strata are
  watched for in pictures.
- **Escape under none is tested at landings**, not every macro step: its firing time, `t_end_step`, the `n̂` lag
  registers, the end state under stop-on-escape and labels near `T` move.
- **Closure is read per step under the regularisers** (it was read per macro pass): `closure_min`, `closure_step` and
  the departed bit move.
- **`θ̃` under none is sampled at landings**, not every macro step.
- **Outcome classes:** regularised pairs are unchanged except for cap hits (counted). Under none, the labels that
  move are counted and measured against the wrapper's at `T = 1, 10, 20, 50`.

## Guards

Each has a control arm that fails when the property is broken.

1. **GPU against CPU, structural (TASK-M4-47):** three arms on one grid, GPU f32, CPU f32 and CPU f64; the CPU pair
   gives the chaos floor.
   - Blocking: agreement on the regular mask (label, detail, `t_end` window, `total_substeps` within 1%); the class histogram
     within k× the CPU f32/f64 gap; boundary placement within d pixels.
   - Reported: the flip rate inside the chaotic mask. Pixels whose interval hit the step cap are excluded from the
     regular mask and counted.
   - Controls that must turn it red: a force summed over one pair; inertia without the third body; the
     landing off, its clamp and its retakes; a sign swapped in the start. A 1-ulp IC perturbation stays green.
   - Tier N (one decode, one step) stays blocking.
2. **GPU against itself, exact:** a march split into 1, 2, 3 or 7 intervals per chunk gives the same words, bit for
   bit, for every pair; compacted equals uncompacted; on Metal under the shipped math mode.
3. **Integration unchanged at the defaults:** the state at each boundary and the final words equal the pins of the
   wrapper's march (`crates/engine/tests/march_pins.rs`, `tests/data/march_pins.txt`) for every pair, f32 and f64,
   `T = 1` and `10`. Where a pin moves by design (Welford, the ticks, `saturated`, `θ̃` under none, the closure
   registers, the escape registers and end state, the FTLE sum `S`), the change names the fields and the pin is
   re-blessed for them alone; a cap-hit pin is re-blessed with bit 31 named.
4. **The swap works:** every pair runs through the same loop; a test enumerates the pairs and fails if any has its
   own path.
5. **Anchors:** figure-eight closure and Burrau.
6. **Speed:** the `frames` harness (`crates/engine/examples/gpu_field_render.rs`) at 64², 128² and 256², and the
   CPU rate. A measurement, not a gate; its line, written before the change: the GPU at 256² beats the CPU march of
   the same pixels on the latent field.
7. **`Δ_ref` separates accuracy from sampling:** at fixed `Δ_ref`, the state difference at common times for
   `Δ_sync = 1/8` against `1/16`, the pass line written before the run.

## Speed first on the GPU, error measured

The GPU is the fast atlas and the CPU is the validator (f64 now; emulated double and arbitrary precision on the
precision ladder). Any GPU speed trick is allowed when its error against the CPU f64 reference is measured and
recorded with the run. Three kinds of agreement are kept apart:

- **(a) GPU against CPU:** structural, not bitwise (guard 1).
- **(b) GPU against itself on one device:** whole equals chunked, tile equals tile, a re-render equals the first
  render. Exact, so the atlas never flickers or seams (guard 2).
- **(c) CPU reproducibility:** anchors, the f64 reference, goldens. Strict (guards 3 and 5).

What follows from it (TASK-M4-48, after the one loop, the GPU entries and guard 2):

- **No bit-identical branch inputs across backends.** `IeeeBits::product` in `d2_quantised`, the `Wide` escape tests
  and `branch_inputs.rs` give way to the plain forms; Tier L tests and the cross-backend levels 2–3 are reports
  (`docs/contracts/principia_parity_contract.md`, `docs/notes/principia_gpu_determinism_note.md`).
- **No Vulkan division rewrite** (`compute/division.rs`) on the default path: it adds three correction steps to every
  division.
- **The math mode fuses and reassociates but honours NaN and infinity** (MSL `relaxed`, verified on the device). The
  failure path produces and tests non-finite values (`driver/failure.rs`, `detect/escape.rs`).
- **The error is measured with the run:** the fast-math bench and gate become `math-mode` and `math-mode-error`, with
  a CPU f64 arm and the error recorded in the run header (TASK-M4-48).
- **Pinned in every math mode:** clamp before cast, the loop shape, the NaN-mid-march → `sim_failed` control, the
  `−0` tests, and integer and word arithmetic.
- **The exact-substep assertion of the MSL continuing-block fix** is at 1%, as the GPU tests are; `contract(off)` stays
  until guard 2 passes on Metal without it.
- **The quad cache key carries the adapter, driver and module identity**, so a driver update cannot seam
  persisted quads.
- **Order:** the one loop and guard 2 first, then the math mode, then removing the exact forms. Each step keeps a
  standing (b) test.
- **The precision ladder** over the kernel's `Real` (TASK-M4-50): GPU f32 (fast), GPU emulated double, CPU f64, and
  CPU arbitrary precision for long horizons and cluster runs through `prin batch`. `Real` takes more than f32 and f64
  then.

## Target

The 24 fps lines below are real-time marching: one landing a frame. That is distinct from the default playback
cadence, one minute to `T` (about 9 frames a landing at `T = 50`), which needs far less.

- **The goal:** at least 24 fps at 1024² with supersampling (the High tier, `principia_memory_tiers.md`: E = 3
  jittered Halton (2,3) copies plus the centre, 4 trajectories a pixel), one landing a frame, latent view, M3 Pro.
  - With the FTLE shadow on each, about 8 marched trajectories a pixel (the shadow's cost against its sample is
    measured; ~1× is an assumption): about 8.4 M trajectories, about 2e8 trajectory-intervals a second, about
    1,100× the measured 1.8e5.
  - The copies are the ensemble spread metric (`principia_dd_colouring.md`), so they run on every pixel at every
    depth. Supersampling means depth, not copy count: where the picture needs more, the quad splits and each child
    carries its own `E + 1` copies; a copy count that adapted would break that metric.
  - The regularised shadow's joint march exists for no regulariser yet (TASK-M3-74), so the with-shadow target is
    measured without the shadow until it does.
- **The interim line:** at least 24 fps at 256², E = 0, no shadow (9× the measured rate). 1024² High tier is
  reported against the goal after each step.
- **What playback rests on:** kernel throughput and compacting finished lanes. Quad reuse from the cache does not
  lower playback cost; it lowers pan and zoom cost at a fixed playhead, since only new quads march.
- **A cold 1024² High-tier frame at 24 fps is not shown reachable** by anything measured.
- **Dispatch size:** 256² as sixteen sequential 64² dispatches took 0.60–0.65× the time of one 256² dispatch on the
  same lanes (TASK-M4-40), so the cost per pixel grows with threads in flight. TASK-M4-43 measures 64², 128² and 256²
  tiles and makes the fastest the default.
- Module count, with `xtask build-kernel` time: Heggie (Eq. 20, Eq. 22), logH (its modes), Aarseth–Zare and none,
  each × 4 steppers, each plain and with the shadow.

## Register and spill work

Bit-identical by intent unless noted; guards 2 and 3 check it, and guard 1 structurally.

- **Live state:** about 250 words across one RK4 step, against about 128 registers a thread on Apple GPUs. The
  interval loop carries 158 words (`Recorder` 71, `Resume` 39, `HgCount` 14, current and kept `q, p` 26, flags 8);
  around it, `MacroLoop` 58 (with `Geom` 21, which Heggie never reads), `Carried` 18 and `HgSystem` about 15.
- **The pins (TASK-M4-40):** loop-phi words and WGSL size per module; the plain `survey` entry against
  `survey_chunk`; 256² as sixteen 64² dispatches against one.
- **The kernel skeleton (TASK-M4-42):** one step call site in the landing; no `Geom` in the loop under regularised
  pairs; the invariants (COM projection, `e_0`, `lz_0`, radius, `i_0`, masses: about 17 words) read from a read-only
  per-slot row, not carried as loop phis; runtime-indexed private arrays (`inertia`, `state_bits`, the `d2` lookup)
  unrolled with constant indices in the same order; `Recorder::last` recomputed from the kept `(q, p)` on the
  failure path (guard 3 covers the changed source shape); the per-landing consumers' state taken by slot, not as
  loop-carried structs.
- **The GPU entries (TASK-M4-43):** first a stripped test-only entry, Heggie × RK4 with a do-nothing cadence, at 64²
  and 256². Its line, written first: at least 10× the CPU step rate means the watchers and live state are the
  bottleneck, so the hot/cold split is built; under 2× means the cost is in the step or the device. The split: a hot
  advance-one-interval kernel and a cold landing kernel (or phase) holding Welford, `θ̃`, `Wide`, the escape sample
  and the final write, its state in the slot. Then: the cadence not returned by value (the 126 struct phis);
  workgroup 16/32/64 measured; naga `force_loop_bounding` off (the loops are flag- and budget-bounded).
- **Tools:** wgpu timestamp queries per dispatch; `maxTotalThreadsPerThreadgroup` of the full and stripped MSL;
  `xctrace` Metal System Trace; the Metal Toolchain (`xcrun metal`) for offline IR.

## Order of work

1. The reference pins, the frames harness and the measurements (TASK-M4-40).
2. Runtime `Δ_sync` and `η` at the kernel level, and `Δ_ref` (TASK-M4-41).
3. The regulariser skeleton and the one loop in the kernel, beside the wrapper: the interval cap with its forced
   landing, event ticks with the payload schema and sim-key bump and the read-side forms on the compiled-in
   `DELTA_SYNC`, and the co-march hook (TASK-M4-42).
4. The GPU: one entry per pair module, compaction, the settled check on the GPU, the hot/cold decision
   (TASK-M4-43).
5. Every caller on the loop, and `Resume`, `advance_work` and `march_on_work` deleted (TASK-M4-44).
6. `Δ_sync` as a runtime uniform (TASK-M4-45).
7. The regularisation matrix (TASK-M4-46).
8. The structural CPU/GPU agreement test (TASK-M4-47), then the GPU math mode (TASK-M4-48), the cache key's device
   identity (TASK-M4-49) and the precision ladder (TASK-M4-50).

Each PR rewrites the docs that describe the code it changes: the integrator contract (the loop, chunks, one clock,
`step_count` and the FTLE denominator, the budget per interval), the integrator design doc, the payload doc (the
Welford closed forms with uniform `h = Δ_sync`), the telemetry doc (a chunk is whole intervals), the temporal note
(playback in landings per frame) and the systems architecture, `plan/KNOWN.md`, and the code docs that name
`dt_macro` or macro-steps. Kernel PRs get physics review.
