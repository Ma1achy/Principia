# Telemetry, profiling, and deriving the quality tiers from real hardware

**The point: the tier constants are currently picked. With measurements from real devices they can
be DERIVED.** That is the same standard §4.2 of the philosophy applies everywhere else — *a quantity
is admissible if it is bounded by its own achievable maximum, fixed by a conservation law, or
expressed in canonical units* — and the tiers currently fail it.

---

## 1. The two modes, and why both are needed

**They answer different questions and neither substitutes for the other.**

### 1.1 The fixed suite — comparability across devices

A scripted sequence run identically on every device: a fixed set of slices, a fixed zoom ladder, a
fixed pan path, a fixed playhead march, each at several quality settings. **No user input, no
variation.** This is the only thing that lets two devices be compared, because it is the only thing
where the *work* is held constant.

**It must sweep, not sample.** A single setting tells you pass/fail on that device; a sweep tells
you *where the device's boundary is*, which is what a tier needs.

**The suite is `principia_benchmark.md` (R-493 to R-499).** Its scenarios are data, run by one runner that `prin
profile`, `cargo xtask bench` and the Profiler window's Run benchmark… share; its §3 is this suite written out, swept
across the tier ladder with the arbiter off and one arbiter row; its result file is §5's artefact plus a benchmark block,
profiler schema v2 (R-534).

### 1.2 Passive telemetry — what interaction actually looks like

Log while someone uses it normally. **The benchmark tells you what the device can do; this tells you
what people ask of it**, and those are usually nothing alike. If the suite spends its time on smooth
zooms and real users hammer the playhead, the tier tuned on the suite is tuned for the wrong thing.
In the dev GUI, passive logging is a Profiler switch, with its indicator in the footer (`principia_render_gui_spec.md`
§G5, R-129).

---

## 2. What to record — and the rule that makes it useful

> **A frame time is meaningless without the work it did.** Every frame record carries what was asked
> of it, or the whole log is uninterpretable.

Per frame:

```
frame_ms           wall clock, the number that matters
quads_computed     new quads this frame
quads_reused       cache hits
samples            quads x N^2 x (E+1) — the actual integration work
substeps_total     the honest cost measure; steps are not comparable across steppers
substep_histogram  [u32; 17], substeps per pixel this frame: 16 equal bins of width N_max/16 over [0, N_max),
                   half-open, and a separate 17th bin for the cap hits, N_sub = N_max (R-545, RQ-286; R-614,
                   closing RQ-520; was "[u32; 16] … cap hits their own last bin (…; the bin edges are RQ-520)")
playhead_dt        how far time moved
camera_delta       pan/zoom magnitude — 0 for a static frame
tree_depth_max     and leaf count
stage_ms           breakdown: integrate / reduce / colour / upload / present
```

`quads_computed`, `samples`, `substeps_total` and `substep_histogram` count a quad in the frame it lands. A frame that
marched a quad part way has its cost in `stage_ms.integrate` and no count, so on a march that runs on the frame's own
thread, read a run of frames, not one, against the work it did. The histogram counts each pixel once, by its largest
`N_sub`, the substeps of one macro-step, which is what `N_max` caps; never by its `total_substeps`, a whole march's sum.

- `dmin_nan_unset` — u32, the number of `d_min` packs this frame that stored a NaN as the unset value (R-281, R-288)
- `dmin_negative_floored` — u32, the number of `d_min` packs this frame that clamped a negative value to the floor (R-281, R-288)

Both are atomic counters, counted in release builds as well as debug ones, and read back asynchronously on the
profiler/telemetry readback a frame or two late, never stalling the frame; `QuadReduction` is unchanged and stays the
sole automatic return of simulation data (R-142, R-288).

`substep_histogram` (R-545, RQ-286) is what the Profiler's substeps-per-pixel histogram draws
(`principia_render_gui_spec.md` § "Profiler"). It is counted on the GPU beside the two counters above and read back
with them on the existing readback, a schema v1 change made by the ruling; schema v2 (R-534) is v1 plus, so it
carries it too. A file written before it reads with the key not recorded, never as zeros.

**The print stage (R-488, R-497).** The Print graph (`principia_print_graph.md`) is a stage of its own: `stage_ms` gains
`post`, its ms, between `colour` and `upload`, and each frame records `post_level`, the degrade level that ran (`full`,
`reduced` or `plain`; design doc §8.2), so a profile shows when the medium degraded. They bump the profiler schema to
v2 (§5, "Schema v2"; R-534). *Was:* "They bump profiler schema v1 (§5, "The bumped schema"; the version is RQ-399)."
The stage is named the print stage (the human's ruling on RQ-497, 21 Oct 2026: "print stage"); its keys stay `post` and `post_level`, as the
human's rulings on RQ-479 and RQ-495 name them (R-557; applied per R-369). The stage's time is recorded but excluded
from the Auto arbiter's rung solve, and `post_level` is recorded under every tier, Auto, named or Custom (R-557). *Was:* "The post stage", here and in §5.

**`stage_ms` is the load-bearing one.** Without it you know a frame was slow and not *which resource
ran out* — and different devices will bottleneck differently. Integrated graphics is bandwidth-bound;
a 5090 at small workloads may be latency- or dispatch-bound and never approach its throughput at all.
A tier that assumes everything is compute-bound will be wrong on both.

Per session, once:

```
device            GPU/CPU model, core counts, VRAM or unified memory size
backend           Metal / Vulkan / DX12 / WebGPU, and driver version
precision         f32 / f64 support and reported f64 rate
build             commit hash, release profile, feature flags
display           resolution, refresh rate, DPI scale
```

**Unified memory needs its own field.** On Apple silicon there is no VRAM/RAM split, so a tier
derived from discrete-GPU memory limits will be nonsense there. 18 GB shared on the M3 and 64 GB on
the M5 are *different tiers on the same architecture*, which is exactly the case a
VRAM-threshold rule gets wrong.

**Where the session fields come from (R-72; REQ-TOOL-121; TASK-M0-19).** One probe fills the header for `prin profile`
and the benchmark runner alike (`engine::telemetry::session`). The GPU's fields come only from the adapter the run
opened for its own work, as the harness that opened it reports it; a run never opens one to fill the header (R-308).
- **The f64 rate is recorded as unavailable:** `precision.f64_rate` is `null` unless the adapter reports a rate. Of the
  three sources, a reported value, a measured probe, or unavailable, only the first is used: wgpu reports whether f64
  is supported (its `SHADER_F64` feature, which fills `precision.f64`) and no rate on any backend, and a measured probe
  would be a benchmark inside every session's header, its value moving with the machine's load. f32 is always
  supported (WebGPU requires it).
- **A headless session's display is `null`.** A headless run (`prin profile`, `cargo xtask bench`) presents to no
  surface, so it has no resolution, refresh rate or DPI scale of its own, and the machine's monitor is not recorded in
  their place, since nothing the run does depends on it. A run that presents to a window records that window's
  surface.
- **Memory:** an adapter that shares the machine's RAM, which wgpu reports as an integrated GPU or a CPU (Apple silicon,
  an integrated GPU, lavapipe), records unified memory, its size the machine's physical RAM. A discrete adapter records
  its VRAM and the RAM; wgpu reports no VRAM size, so the harness refuses to write a header for a discrete adapter rather
  than give a size it does not know (RQ-201, decided per R-369).
- **The driver** is the adapter's reported driver name and version. Metal reports none, and its driver ships with
  macOS, so on Metal it is the system's version, `macOS <version> (<build>)`.
- **The GPU's core count** is `null`: wgpu does not report it.

---

## 3. Percentiles, not means — and the specific thresholds

**A mean frame time hides stutter, and stutter is what makes something feel broken.** Report p50,
p95, p99, max.

| target | frame budget | what it means |
|---|---|---|
| 60 fps | **16.7 ms** | the goal |
| 30 fps | 33.3 ms | comfortable |
| **24 fps** | **41.7 ms** | **the HARD FLOOR, not a goal — below this it is not interactive** |

**60 fps is the target. 24 is the floor.** A tier that lands at 24 has failed to find a good setting,
not succeeded at finding an acceptable one. The distinction matters for the inversion in §4: solve
for **16.7 ms first**, and only fall back toward 41.7 ms when nothing fits — recording that it had
to, because a device that can only reach the floor is telling you something about either the device
or the settings ladder.

**The headline number is `frac_frames_over_41.7ms`, measured DURING MOTION.** Static frames can take
longer without anyone minding; a dropped frame mid-pan is immediately visible. So the telemetry must
separate moving frames from still ones — `camera_delta > 0` is the discriminator and it is free.
`prin profile report` prints both, and the headline; a trace in which nothing moved has no headline, never 0. In a
bounded session (§5) the still frames' percentiles are over the frames kept, and the report says how many were left out.

---

## 3.5 THE TIER IS THREE COUPLED AXES, NOT ONE — v0.5

**`eps` replaced resolution as the quality knob** (`principia_dd_refinement_policy.md`). That is a
better knob — a tolerance is *a guarantee about the answer* rather than *a resource allocation*, and
the same number means the same thing on every slice.

**But a tolerance is a quality promise and a tier is a cost bound, and they conflict.** Reaching a
given `eps` costs **5–37× less than uniform on Burrau regions and about the same on arbitrary latent
slices** — the cost is a property of the field, not of the setting. **So `eps` cannot be fixed and the
cost bounded at the same time.**

### The three axes

| axis | what it is | what happens when it binds |
|---|---|---|
| **`eps`** | the **convergence target** — where the tree stops refining | the image is *done*; nothing further to compute |
| **frame budget** | the **per-frame cap** — how much work per frame | the image is *still arriving*; it keeps improving next frame |
| **hard cap** | quads / bytes — **memory safety** | the image **stops improving short of `eps`**, and must say so |

**They are independent because refinement is progressive.** A frame does not have to converge; the
application has to stay responsive. `eps` says what *done* means, the budget says what you get *this
frame*, and the two do not have to agree. **The old tiers conflated them** — resolution and max-depth
set both the final quality *and* the time to reach it, one axis where there should be three.

**The hard cap is not optional and is new.** Under the old model, resolution fixed the quad count and
memory was predictable. Under `eps` the tree size is **slice-dependent and unbounded**, so a
pathological slice OOMs without one.

### ALWAYS REPORT WHICH AXIS BOUND

```
converged      reached eps            -> nothing more to do
budget-bound   still refining         -> normal during motion; suspicious if it persists at rest
cap-bound      stopped short of eps   -> the image is NOT what was asked for, and must say so
```

**This is the whole point of the v0.5.** A tier that silently misses its target is the failure mode
this project exists to eliminate — and *which* constraint bound is exactly what telemetry needs to
improve the numbers.

### v0.5 means the NUMBERS are guesses; the SHAPE is not

Ship with plausible values per tier and **calibrate from real devices** (§1, §4). The numbers are
expected to be wrong. What must be right now is that there are **three axes**, that the **binding one
is reported**, and that the **hard cap exists** — those are hard to retrofit; the constants are a
config change.

**And `sea_fraction` (`principia_dd_refinement_policy.md` §5.1) is computable before descending**, so
the system can *predict* what a given `eps` will cost on this slice and pick sensibly. The old model
had no way to do that. **A cheap estimator is the named next step.**

---

## 4. Deriving the tier instead of choosing it

With measured throughput per device, the tier becomes an **inversion** rather than a guess:

```
given   measured samples/second and bytes/second on this device
and     a 16.7 ms budget (fall back toward 41.7 only if nothing fits, and RECORD that it had to)
and     sea_fraction(eps) for the slice in hand
solve   for the three axes: eps, per-frame budget, hard cap
```

**Solve for `eps` first, then the budget, then the cap** — quality target, then responsiveness, then
safety. And **report which one bound**, per §3.5.

**That makes the tier a function of measured capability**, and it means a device nobody tested still
gets a sensible answer by running the suite once on first launch, when the user accepts the first launch's opt-in
prompt (R-528; §8: "Explicit, opt-in, run when asked"). The alternative — a table of device
names — is unmaintainable and wrong for anything unlisted.

**Report which constraint binds**, per device: samples, bandwidth, memory, or dispatch overhead.
A tier that lowers `N` on a bandwidth-bound device is optimising the wrong axis.

---

## 5. The artefact: one file, plain text, readable by the sender

**It is going to friends over Discord. It must be a single file they can open and read.**

- **One self-describing file.** Header block with the session info, then the frame records. No
  binary, no separate manifest, nothing that needs a tool to inspect.
- **Readable.** Anyone sending it should be able to see exactly what they are sending. That is both
  a courtesy and the reason they will actually send it.
- **Self-contained.** It must carry the build hash and the full config, or it cannot be interpreted
  six weeks later — the same provenance rule that `refine_flagged` propagation made non-negotiable.
- **The header records the compute math mode and each shader stage's mode:** the mode asked for, which is the sim
  key's, the shipped mode by default (fused and reassociated, NaN and infinity honoured; TASK-M4-48); and the mode of
  each stage, compute, vertex and fragment, as compiled on the running backend. The two can differ, and the header shows
  both. Every division is the backend's own. The display stages may keep fast math on (`principia_parity_contract.md`
  §4). In the browser build, where WebGPU offers no math-mode control, the header records the mode asked for and each
  stage's compiled mode as "unknown". On a native backend a driver not measured records "driver unverified"; the cache
  key carries the adapter, driver and module identity (TASK-M4-49), so the header is a report, not what agreement rests
  on.
- **Format: JSON Lines, profiler schema v1 (R-56, R-286).** At the top level, §2's frame record and its five stages;
  beneath them, nested scopes, GPU passes, allocations and events. The dev GUI's profiler and `prin profile` read and
  write it (`principia_render_gui_spec.md` §G5). JSON Lines is plain text, so the file stays readable by the sender:
  the header on the first line, then one compact frame record per line. Pretty-printing is on demand
  (`prin profile show --pretty`, or `jq`), never in the file, so the file meets "readable" and "bounded size"
  together (R-286).
- **Also: Chrome Trace Event format (R-207).** Export trace also writes the same capture in the Chrome Trace Event
  format, openable in Perfetto and `chrome://tracing`, alongside schema v1: CPU scopes as complete events, GPU passes
  on their own track, counters as counter events. Schema v1 stays the file `prin profile` and the dev GUI read.
- **Bounded size.** A long session at 60 fps is 200k+ frame records, so an app's session is downsampled on write
  (`engine::telemetry::writer`): every frame that moved, played, computed a quad or had one being marched is kept, and of
  the idle ones the first of each stretch, every Nth after it and the session's last, each record unchanged with its
  own `frame` index. N is the register's
  `telemetry_idle_keep`, 300 (one idle record every five seconds at 60 fps), a proposal not yet confirmed. Ten minutes
  at 60 fps, a tenth of it moving, are 7.9 MB at 2.1 kB a record, against 75.6 MB with every frame written; nearly all
  of it is the motion, so a session's size follows how long it moved. A profile's or a benchmark's trace is never
  thinned: its frame count is part of what it is compared by.

**Profiler schema v1: the keys and the nesting (R-56, R-72).** This is the definition REQ-TOOL-120 asks for. Its typed
form is `engine::contract::profile`, and its JSON Schema is `crates/engine/src/contract/schema/profile_v1.json`; both
follow it. Every object below has exactly the keys listed, all required: an absent value is `null`, never a missing
key. One key is the stated exception: the frame record's `substep_histogram`, which the human's ruling adds to
schema v1 (R-545, RQ-286), may be missing from a frame written before it; the schema and the reader both accept such a
frame and report the histogram as not recorded, never as zeros. Where the key is present it is an array of exactly 17
integers (R-614; *was:* "exactly 16"), never `null` (fix round 1 of PR #274, qa Q4, applied per R-369). A key named `ms` or ending in `_ms` is wall-clock milliseconds, a number ≥ 0; counts and sizes are integers ≥ 0.
The typed form gives every count and size an explicit width, u32 or u64, never `usize` (R-329).

The ranges, which the typed form and the JSON Schema both hold: `cpu_cores_available`, `cpu_cores_total`, `gpu_cores`,
`width_px`, `height_px`, `tree_depth_max`, `dmin_nan_unset` and `dmin_negative_floored` are at most 2^32 − 1, and every
other count or size at most 2^64 − 1. `camera_delta`, `refresh_hz`,
`dpi_scale` and `f64_rate` are ≥ 0 too; `playhead_dt` is signed. Every number is finite. A frame's `stage_ms.present`
and `stages.present` are both `null` or both present; each pool's `bytes` in `live_memory` is the sum of its `by_kind`
bytes; and a pool's `by_kind` has at most one entry for each `kind`, and a stage's `allocations` at most one for each
`kind` and `pool` (all three below). A writer given a value outside its range, NaN or an infinity, or a frame that
breaks any of those three rules, fails rather than write it, and a reader rejects all of them, so every line of a file
the reader accepts validates against the JSON Schema's definition for its place (below). The reverse holds with four
exceptions, which the schema accepts and the reader rejects: a count or size written with a zero fraction
(`"cpu_cores_available": 4.0`), which JSON Schema's `integer` admits; a key repeated within an object whose keys this
section lists, where the schema sees only the last copy; a
pool whose `bytes` is not the sum of its `by_kind` bytes, a sum JSON Schema cannot express; and two `by_kind` entries
in one pool with the same `kind`, or two `allocations` entries in one stage with the same `kind` and `pool`, a
uniqueness by key that JSON Schema cannot express. A key repeated anywhere inside `config` or inside a leak-flag or
hot-path entry is not an exception: the reader and the schema both keep the last copy. A writer produces none of the
four: it writes every count and size as a JSON integer, each key once, each pool's `bytes` as that sum, one `by_kind`
entry per type in a pool, and one `allocations` entry per kind and pool in a stage.

**The file** is JSON Lines (R-286): one compact JSON object per line. The writer ends every line with a newline, and
a reader also accepts a last line without one, as JSON Lines allows. The header line comes first, then one line per
frame record (none, for a session that recorded no frame), then the summary line, last:

```
header line    {"schema": "principia-profile-v1", "header": the session header}
frame lines    one frame record per line, in the session's order
summary line   {"leak_flags": [leak flag, ...] or null, "hot_paths": [hot-path summary, ...] or null}
```

Each line is one object whose keys this section lists: the header line has exactly `schema` and `header`, a frame line
is exactly a frame record, and the summary line has exactly `leak_flags` and `hot_paths`. A line that is not the object
its place calls for, or a blank line among them, is not schema v1. The writer
writes each line compact, buffered, and never pretty-prints; `prin profile show --pretty`, or `jq`, pretty-prints on
demand (R-286). A writer can stream the frames as the session runs, since nothing before the summary line depends on a
later frame. The JSON Schema defines one line for each place, in `$defs`: `header_line`, `frame` and `summary_line`.
A file's lines are not one JSON document, so the schema checks the file line by line, each line against the
definition for its place.

**`prin profile` streams its trace (R-341).** It writes the header line first, then each frame record as the frame
completes, and flushes the file at least every 60 frames or every 1 s, whichever comes first, so a run that crashes or
is killed loses at most the frames written since the last flush. The summary line is appended as the final line when
the session ends (R-286, R-298). The run's memory does not grow with `--frames` beyond what the summaries themselves
need: a frame record is not kept once it is written. A run killed mid-session leaves the incomplete session described
below, which a reader reports as "session incomplete". *Applied per R-204, accepted by R-346:* the header line is
flushed as soon as it is written, so even a run killed before its first frame leaves a valid trace.

**A session that ended before its summary line** (R-298), because it crashed or is still running, leaves a trace whose
last line is a frame record, or the header line when it recorded no frame. That trace is valid schema v1. A reader
returns its header and frames, reports `leak_flags` and `hot_paths` as absent with "session incomplete", and never
rejects the file for the missing summary line; `prin profile query --live` reads an in-progress trace this way. Each
line is checked against the definition for the place it holds, so the last line is a `frame` (or the `header_line`).
Only the summary line may be missing, besides the cut-off line below.

**A line cut off at the end** (R-299, R-356, R-358). A last line with no newline after it that is not one complete JSON value
is the part of a line the session was writing when it stopped, not a line of the trace. A reader drops it, reads the
lines before it as the trace, and states the number of bytes it dropped. When the line before it is a frame record or
the header line, the session ended before its summary line, and the reader reports it incomplete, with "session
incomplete" as above. When the line before it is the summary line, the reader keeps the summary line and the frames
(R-356): the session wrote its summary, so `leak_flags` and `hot_paths` are read from it, and the session is complete
(applied per R-204, accepted by R-358: the bytes after the summary line are reported as dropped, not as "session
incomplete"). There is no third session state, and the dropped bytes are always reported, by `prin profile show` and
`prin profile diff` alike, so nothing is compared silently (R-358, R-323). A last line with no newline that is one
complete JSON value is read as any last line is. A line that ends in a newline and is not the object its place calls
for is not schema v1, wherever it is, and a reader rejects the file for it. A file whose only line is cut off has no
header line, and a reader rejects it as it does an empty file (R-299, R-356).

`leak_flags` and `hot_paths` are the precomputed leak flags and hot-path summaries that `principia_render_gui_spec.md`
§ "Profiler" puts in schema v1, so an agent reads conclusions, not raw traces. They summarise the whole session, so
they sit at the file's top level, on the summary line after the frames, where a writer that streams the frames writes
them once the session ends, as `prin profile` does (R-341). Each entry is a JSON object, and the task that closes REQ-TOOL-100 (M8)
defines its keys; until then, a writer writes `null`, and a reader accepts any object as an entry.

**The session header** carries §2's per-session fields, and the full config that §5 requires:

```
device     gpu (model), cpu (model), cpu_cores_available (the cores this process may use), cpu_cores_total
           (the machine's cores; null when not cheaply reported), gpu_cores (null when not reported),
           memory: {"unified": {bytes}} or {"discrete": {vram_bytes, ram_bytes}}
backend    api ("metal" / "vulkan" / "dx12" / "webgpu" / "none"), driver (its version)
precision  f32, f64 (supported: true / false), f64_rate (the reported f64 rate as a fraction of the f32 rate;
           null when not reported)
math_mode  setting ("shipped" / "strict": the compute shaders' math mode asked for, the sim key's; shipped by
           default), compiled: {compute, vertex, fragment}, each stage's mode as compiled on the running backend
           ("shipped" / "strict" / "unknown"); compiled is null for a session that opens no GPU. A driver not on the
           measured list (`engine::compute::MEASURED`) records `driver_unverified: true` (not measured; the Run control
           stays enabled)
build      commit (the hash), profile (the release profile), features ([flag, ...])
display    width_px, height_px, refresh_hz, dpi_scale; null for a headless run
config     the run's full configuration, a JSON object, in the canonical serialisation (R-309)
```

Unified memory is its own variant, not a VRAM size of zero (§2).
`device.cpu_cores_available` is what `std::thread::available_parallelism` reports, and `device.cpu_cores_total`
the machine's own count, `null` where the platform doesn't report it cheaply (R-329).

**A session that opens no GPU (R-308)** writes `backend.api` "none", and `null` for the GPU's own fields:
`backend.driver`, `device.gpu`, `device.gpu_cores`, `device.memory` and `precision`. `device.cpu`,
`device.cpu_cores_available` and `device.cpu_cores_total` are written as always. Readers accept this header. A run
never opens a GPU adapter only to fill the header: `prin profile` running a scenario that does no GPU work (M0's
`synthetic_frames`) writes this form.

**`config` (R-309)** holds `SimConfig` and `RenderState` in their one canonical serialisation, the same text snapshot
JSON, share links and pxpack carry (`principia_gui_state_contract.md` §2). A `prin profile` run writes it as
`{"scenario": NAME, "frames": N, "sim": SimConfig, "render": RenderState}`: the scenario it ran, the frame count, and
the two structs. The frame count is a u32, so it is a JSON number (R-327, R-322).
Written canonically (JCS, R-318), the object's members appear sorted: `frames`, `render`, `scenario`, `sim`.

**The frame record** is §2's, key for key, followed by the five stages' nested sections and the memory live at the
frame's end:

```
frame           the frame's index in the session, from 0 (so downsampled frames keep their place)
frame_ms        wall clock
quads_computed  quads_reused  samples  substeps_total
substep_histogram  [u32; 17]: §2's per-pixel substep bins, 16 equal bins then the cap bin (R-545, RQ-286; R-614)
playhead_dt     how far time moved (signed): the change in the playhead's simulation time t this frame
camera_delta    pan/zoom magnitude: > 0 when the camera moved this frame, 0 when it did not; the centre's move in
                widths of the view before, plus the zoom in octaves (`engine::telemetry::record::camera_delta`)
tree_depth_max  leaf_count
dmin_nan_unset  dmin_negative_floored
stage_ms        {integrate, reduce, colour, upload, present}: each stage's ms
stages          {integrate, reduce, colour, upload, present}: each stage's nested sections
live_memory     {heap, gpu, quad_cache}: each pool's live memory at the frame's end,
                {bytes, by_kind: [{kind (the type), count, bytes}, ...]}
```

`live_memory` is what `principia_render_gui_spec.md` § "Profiler" draws: memory (heap, GPU, quad cache) over time is
each pool's `bytes` frame by frame, and live allocations by type, with their change over 60 s, is each pool's
`by_kind`. A pool's `bytes` is its total live bytes; `by_kind` has one entry for each type with live allocations in the
pool, its live count and bytes; and a pool's `bytes` is exactly the sum of its `by_kind` bytes, so every tracked live
byte has a type. The three pools are disjoint: a tracked allocation counts in exactly one pool, so the three stack
without counting a byte twice. The quad cache lives in heap or GPU memory, and its bytes count in `quad_cache` only,
never also in `heap` or `gpu`: `heap` and `gpu` are the tracked memory outside the quad cache. The same holds for the
stages' `allocations`, whose `pool` names the one pool. The leak detector reads the same figures across idle frames.
It is a snapshot, not a change, so a downsampled file still shows each kept frame's memory. The stages'
`allocations` say which stage made the allocations.

`stage_ms` and `stages` have exactly the five stages as keys, written in that order, and nothing else. A batch render
has no present stage (§5.5), so its `stage_ms.present` and `stages.present` are `null` and the keys stay the same.
The two are `null` together or present together: a frame with a present time and no present sections, or the reverse,
is neither a batch render nor an interactive frame, and is not schema v1.

**Schema v2 (R-488, R-497, R-534).** The Print graph's stage and the benchmark add to schema v1 as follows, and the
result is **profiler schema v2**: the header line's `schema` is `"principia-profile-v2"`, and nothing else of this
section changes. Schema v1 stays as defined above, and every reader accepts both: a v1 file is checked against v1's
closed set, a v2 file against v2's (R-534). *Was:* "**The bumped schema (R-488, R-497; its version and name are
RQ-399).** The Print graph's stage and the benchmark add to schema v1 as follows; nothing else of this section
changes."
- **The print stage.** `stage_ms` and `stages` gain `post`, so the stages are integrate, reduce, colour, post, upload
  and present, written in that order; `post` is `null` in a frame that runs no Print graph stage (a headless scenario
  with no figure), as `present` is in a batch render. The finer category "stain + style" (below) is "stain" under
  `colour`; the Print graph's own scopes nest under `post`.
- **`post_level`**, per frame: `"full"`, `"reduced"` or `"plain"` (R-488), or `null` where `post` is `null`.
- **The benchmark block** (`principia_benchmark.md` §6, R-497): a benchmark result's header line carries `bench`
  (`mode`, `suite_hash`, `complete`, each scenario's `ran | skipped(reason) | aborted`, power source, low-power mode and
  thermal state at start; `surface`, the run's offscreen surface, `{width, height}` in pixels (R-535); and, for a phone
  (R-530), `mobile`, `"best effort"` or `null`, `visual_viewport`, `{width, height, device_pixel_ratio}` at start in CSS
  pixels, or `null`, and `wake_lock`, `"granted"`, `"refused"`, `"unsupported"` or `null`, each `null` off a phone;
  perf review 5596612647 of PR #268, F4, applied per R-369), each scenario is bracketed by a `scenario_begin` and a `scenario_end` line, and the last line
  is the run summary. These lines are part of schema v2, one schema (R-534); a trace that is not a benchmark result
  has none of them. *Was:* "Whether these lines are part of the bumped schema or a block beside it is RQ-399."
- **How an earlier file is read (R-497, K3).** A file written as schema v1 before the print stage stays readable: a
  reader takes its frames, with no `post` stage and no `post_level`, and reports both as not recorded, never as 0 ms or
  `"full"`; `prin profile diff` between it and a later file lists `post` and its scopes as only in one file, as any
  missing scope is listed (`principia_render_gui_spec.md` § "Profiler"), and compares the rest; `prin bench report`
  and `compare` read it as a trace with no benchmark block. Writers write only the later form, v2 (R-534).

`dmin_nan_unset` and `dmin_negative_floored` are telemetry §2's two per-frame `d_min` counters (R-288, closing
RQ-171), each a u32 count for the frame: how many `d_min` values the packer received as NaN and stored as unset, and
how many it received negative and clamped to the floor (R-281). They are counted in release builds too, and come back
on the profiler/telemetry readback a frame or two late, never stalling a frame (R-288).

`playhead_dt` is the change in the playhead's simulation time `t` over the frame, in the unit of `T_horizon`
(`principia_integrator_contract.md` Part 3, physical time). It is negative when the playhead moves back and 0 when it
does not move, and it is not wall-clock time. v1 makes only the sign of `camera_delta` normative: `camera_delta > 0`
means the camera moved (panned or zoomed) this frame and 0 means it did not, the moving/still discriminator of §3.
The magnitude's metric is the one the key list above gives.

**A stage's nested sections** sit beneath it:

```
scopes       [scope, ...]        CPU scopes, nested: {name, start_ms, ms, children: [scope, ...]}
gpu_passes   [gpu pass, ...]     {name, start_ms, ms}, from the GPU timestamps
allocations  [allocation, ...]   {kind (the type), pool ("heap" / "gpu" / "quad_cache"), count, bytes}: the
                                 allocations the stage made, one entry per kind and pool
events       [event, ...]        {name, at_ms, detail (text, or null)}
```

`start_ms` and `at_ms` count from the start of the frame. A scope exists only beneath a stage, so every scope has one
of the five as its ancestor. The finer categories (quadtree, stain + style, IC decode, readback, egui;
`principia_render_gui_spec.md` § "Profiler") are scopes nested in whichever stage runs them. A scope at the top of a
frame record, beside the stages, is not schema v1.

---

## 5.5 Profiling is FIRST-CLASS, not a debug mode

**Instrumentation that can be compiled out will be**, and the numbers it produces will not match the
build people actually run. `stage_ms` and the frame record are part of the render loop's contract,
always present, with the *reporting* toggleable rather than the *measurement*.

This is the same lesson as `ab_floored` and `ab_min`: they were computed on every march and read by
nothing, and **a sticky bit nothing reads is indistinguishable from one that never fires.** The
inverse failure is equally bad — a counter that only exists in a debug build measures the debug
build.

**Consequences:**

- The overhead must be small enough to leave on. A timestamp per stage and a counter increment per
  frame is nanoseconds against a 16.7 ms budget; it does not need to be conditional.
- **`prin` and the interactive path share the frame record.** A batch render emits the same
  structure with no present stage, and `camera_delta = 0` unless its scenario moves a camera. One format, one parser, one set of
  percentile code.
- The provenance line from §5 is part of it, not a separate concern.

---

## 6. Failing gracefully — and what "gracefully" means here

**The instrument's first commitment is to say where it stops knowing (§4.1 of the philosophy). A
crash says nothing; a wrong picture says something false. Neither is acceptable, and the second is
worse.**

### 6.1 No suitable GPU, or no GPU at all

**Fall back to the CPU path and say so, loudly and permanently in the UI.** The kernel is already
generic over `Real` and the CPU path exists — it is the reference. It will be slow, and that is a
legitimate state to be in as long as it is *visible*: a CPU-rendering session at 2 fps that presents
itself as normal is a bug report waiting to happen.

**Record the reason in the telemetry.** "No adapter", "adapter lacks required features", "backend
init failed" are different problems and the log must distinguish them, or the device spread in §1
teaches nothing.

### 6.2 Memory pressure — CONTINUOUS, not an error condition

**The budget measured at startup is a snapshot, not a contract.** Another application takes memory,
the OS reclaims, a browser tab is throttled. The number available at launch is not the number
available at frame 10,000, and any design treating it as one **will fail on a real device**.

**On Apple silicon this is the normal case, not the edge case.** Unified memory means the GPU
allocation competes with everything else running — there is no separate VRAM to be safely inside.
Expect pressure; do not treat it as exceptional.

#### Three states, not two

```
comfortable   below the cap, refining freely
pressured     approaching it -- STOP GROWING THE TREE, keep serving what is cached,
              report cap-bound (§3.5). The image STOPS IMPROVING; it does not degrade.
reclaiming    over it -- evict, lowest cost-weighted resistance first (R-120)
```

**The middle state is the one that matters and the one most likely to be missed.** A design with only
*fine* and *OOM* oscillates between them.

#### Eviction order, and the trap in it

Drop the cached quads with the **lowest cost-weighted resistance** first — eviction resistance ∝ `computeCostMs`
(scheduler Part 6, caching Part 7), so the cheapest to recompute go first; expensive quads resist (R-120).

> **Never drop the coarse ancestors.** They are what the fill draws during motion, so losing them
> turns a memory problem into **a blank screen**. That is the difference between degrading and
> breaking.

#### And test it deliberately

Run with an **artificially low cap** and assert the system stays responsive, keeps drawing, reports
cap-bound, and never blanks. **An OOM path that has never executed is an OOM path that does not
work** — this project has already found a sticky bit nothing read and a diagnostic that folded from
`0.0`.

### 6.2a Budgeting before allocating

**This is the one that must not be handled by crashing, because it is predictable.** The payload
size is known in advance: `quads x (N^2 x (E+1) x sizeof(SimState) + sizeof(QuadReduction))`, the
per-quad `QuadReduction` counted at every `N` (R-422; memory_tiers §3). So:

- **Budget before allocating.** Query the adapter's reported limits, compute the requirement, and if
  it does not fit, **reduce the tier and report it** rather than attempting the allocation.
- **On an allocation failure mid-session** — eviction pressure, another application taking memory —
  drop the cached quads with the lowest cost-weighted resistance first (R-120), since they are the
  cheapest to recompute. Never drop the coarse ancestors: those are what the fill uses during motion, and
  losing them turns a memory problem into a blank screen.
- **Unified memory has no separate budget.** On Apple silicon the GPU allocation competes with
  everything else on the machine, so the "reported limit" is not a promise. Treat OOM as
  *expected* there, not exceptional.

### 6.3 Device loss, timeouts, driver resets

A long compute dispatch can trip a watchdog. **Bound the dispatch, do not bound the work** — split
into chunks small enough to return, and carry the state between them. A chunk is whole sync intervals: it ends at a
landing, never inside an interval, and every interval has a step cap that fits under the watchdog
(`principia_one_march.md` § "Chunks end only at landings"). That is the same structure the
tiled prebake (§7.2, philosophy) already needs, so it is not a special case.

On an actual device loss: **the payload is a pure function of `(IC, sim key, playhead t)`**, so
everything is reconstructible. Reinitialise, rebuild from the cache metadata, and say what happened.

### 6.4 Compute pressure — being a good citizen, not just a fast one

Everything above asks **how much can we get away with**. The other question is **how much should we
take**, and it is not the same question.

**A renderer that saturates every core and the GPU makes the whole DEVICE unusable, not just itself.**
Scrolling stutters elsewhere, the compositor drops frames, a laptop fan spins up, a phone gets hot in
the hand. The user does not experience *"Principia is fast"* — they experience *"my computer got
worse"*.

**And it is self-defeating.** On a phone or laptop the OS will thermally throttle, so hogging loses
over any session longer than a burst.

#### CPU

**Leave cores.** Do not size the rayon pool to all available cores — leave at least one, more on
small-core devices, configurable. The compositor, the browser and the OS all need to run. **Measure
the marginal return**: if core `N+1` buys 3%, it is not worth the stutter it causes elsewhere.

**Drop priority on background work.** The prebake, the export job and the catch-up march are all lower
priority than the frame loop *and* than the rest of the system. A long batch render should be
pre-emptible without a fight.

**Yield.** Long-running work returns to the scheduler regularly rather than holding a core for a
second. Same requirement as the watchdog bound in §6.3 and should share a mechanism.

#### GPU

**Bound the dispatch, not just the total work.** The tiled prebake already needs this, so it is not a
special case: split into chunks that *return*, and carry state between them. A long dispatch blocks
the compositor and on some platforms trips a driver reset.

**Do not queue ahead.** Submitting several frames deep keeps the GPU saturated and makes the
application **unresponsive to input**, because a gesture cannot jump a queue already committed. Keep
the in-flight depth shallow — it costs throughput and buys responsiveness, which is the correct trade
here. *This is the one most likely to be got wrong: it improves every throughput benchmark and
directly damages the thing that matters, which is that a tilt feels immediate.*

**Respect backgrounding.** Window loses focus or tab hidden → **stop**, not throttle. A background tab
burning a GPU is the most user-hostile thing this application could do, and the telemetry should
record that it happened at all.

#### Thermal is the honest budget

Peak throughput is a burst measurement; **what matters is what the device sustains.** A phone holding
60 fps for ten seconds and 30 for ten minutes should be tiered on the thirty — and §7's campaign has
to run long enough to see it.

If a throttling signal is exposed, log it. **If not, infer it**: a monotone decline in achieved fps at
constant settings and constant scene *is* thermal, and is measurable without platform APIs.

#### A deliberate ceiling, user-visible

Offer a **target utilisation**, not only a target framerate. *"Use up to N cores"* and *"cap at 30
fps"* are legitimate things to want — on battery, in a lecture, while compiling something else. **The
application must not assume it is the only thing running.**

**Default to leaving headroom.** Full utilisation is opt-in, and the telemetry records which was in
force so the calibration is not polluted by mixing the two. In the dev GUI the target-utilisation ceiling is set in the
Run window (`principia_render_gui_spec.md` §G5, R-129).

---

### 6.5 The rule underneath all of these

> **A failure is a measurement outcome, not an absence.** The no-discard rule (§4.3) already says
> this about trajectories that will not integrate; it applies identically to devices that will not
> render. Log it, show it, carry it in the telemetry — do not let a degraded session look like a
> healthy one.

---

## 7. The calibration campaign — collect everything, decide nothing yet

**The tiers ship with defaults keyed on crude specs** — VRAM/unified memory, core counts, backend.
Good enough to put a device in roughly the right bracket. **The boundaries between tiers are then
found from data, not chosen.**

### Push every device past where it is comfortable

**Do not only run each device at its assigned tier.** Run it across the whole ladder, including
settings it will obviously fail, because **the boundary is what is being measured** and you cannot see
a boundary from one side of it.

> *What does an iPhone actually do at maximum settings?* is a more useful measurement than *does it
> hold 60 fps at Potato?* — the second confirms a guess; the first locates the edge.

### Collect everything relevant, in one file

Beyond §2's per-frame record and session block:

```
device        model, SoC/GPU, core counts, unified vs discrete, total and AVAILABLE memory
os            version, thermal state if exposed, power source, low-power mode
runtime       backend + driver, f64 support and rate, max workgroup/buffer limits
pressure      memory pressure state per frame, evictions, bytes resident, peak resident
load          CPU utilisation, GPU utilisation if exposed, whether the app was backgrounded
cores         pool size vs cores available, and the utilisation ceiling in force (§6.4)
queue         in-flight GPU depth, and any dispatch that overran its bound
thermal       any throttling signal available -- a device that sustains 60 fps for ten seconds
              and 30 fps for ten minutes is a different device
binding axis  converged / budget-bound / cap-bound, per frame (§3.5)
slice         which chart, and sea_fraction -- the SAME device on TWO SLICES is two data points,
              and the cost is a property of the field
```

**Thermal is the one most likely to be forgotten and most likely to matter on phones and laptops.** A
burst benchmark measures a device that does not exist after two minutes.

### Then invert

With that corpus: for each device, **the highest `eps` and budget that held 16.7 ms** — and where it
fell back toward 41.7. **That is the tier boundary, measured.** Until then the defaults in the tier tables (§3.5) are
placeholders and should be labelled as such in the config.

**A device nobody tested still gets a sensible answer** by running the fixed suite once on first
launch (§1.1) — which is why the suite must exist even after the tiers are calibrated.

---

## 8. What this is not

**Not a benchmark score.** The output is a set of settings that fit a budget on that device, not a
number to compare against other people's.

**Not automatic telemetry.** Explicit, opt-in, run when asked. The suite is a thing someone chooses
to run, and passive logging is a mode with a visible indicator.

**And not a substitute for the tier table having a rationale.** Measured data tells you where a
device's boundary is; it does not tell you which side of it the default should sit. That is still a
judgement about how much quality to trade for how much smoothness, and it should be written down
rather than fitted.
