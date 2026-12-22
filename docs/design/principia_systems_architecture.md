# Principia — systems architecture

*The consolidated map. Everything here is already specified in the contracts — this document assembles the scattered pieces into one view. It is deliberately high-level: responsibilities, contracts, dataflows, hierarchy. Per-component drill-down files (with tests) come later. Among the detailed docs this is the one to read first — sitting just under `principia_canonical_spec.md`, the navigational layer that states the landed decisions and points here.*

*The architecture has three legitimate views, presented in this order: the **ladder** (the conceptual pipeline — what things mean), the **rings** (cross-cutting services wrapped around it), and the **membrane** (the deployment view — where things run). Earlier drafts led with the third; the first is the real hierarchy.*

---

## 0. The ladder — the organising abstraction

Data makes a one-way trip from a human intention to an image. Each rung transforms it and hands it down:

```
INTENT      navigation · lock · keyframes · playhead        (gestures & time)
                └─ constructs ↓
QUESTION    CHART — a projection of the 8D manifold;
            defines a *family* of ICs (each pixel one member)
                └─ per point: Φ ↓                     ▲ ENCODE — the door back in
MATTER      z → decode → canonicalise → (m, r, p)        (lock · lookup · literature ICs)
                └─ ↓
PHYSICS     SIMULATE — wrapper(occupant) · detect · classify
                └─ ↓
MEMORY      PAYLOAD — the recorded answer (SimState + ICDescriptor)
                └─ ↓
MEANING     COLOUR — the stain graph; colour *is* the data
                └─ ↓
IMAGE       COMPOSITE → SCREEN
```

Three facts of the ladder's geometry:

- **The waist is Memory.** Everything above it produces the payload; everything below consumes it. The payload is the one concept invariant across all three views.
- **The two keys are ladder geometry.** The **sim key** governs everything above the waist (change → re-integrate); the **render key** governs everything below (change → recolour). The recompute boundary is literally a horizontal line on the ladder.
- **Encode is the only upward edge** — the quotient map from the physical world back onto the manifold. The lock, IC lookup, and literature reproduction all enter through this one door.

---

## 1. The rings — cross-cutting services

**The test:** a *rung* is a stage data passes through and is transformed by. A *ring* is a system nothing passes through — it decides **how, when, how often, or how faithfully** the rungs fire, without ever changing what a given firing produces.

| Ring | Contents | Wraps | Service | Must guarantee |
|---|---|---|---|---|
| **Allocation** | scheduler · cache · quad pyramid · the two regimes · `MAX_REL_DEPTH` | Question → Memory | *which points on the manifold get evaluated, and when* — the chart defines the set; allocation chooses the sampling | **the firewall**: a payload is `f(IC, sim key)` regardless of when/whether/how-often scheduled; baseline-first is a hard tier; refinement density is never read as probability; in-plane navigation re-addresses; a new slice plane re-integrates (R-92); navigation never invalidates what is already computed |
| **Precision** | the CPU-f64 inspector/hover witness (the shared kernel at f64, in its dedicated CPU worker) · f32 GPU survey · linearised decode (`x₀ + J_D·δ`) · **the independent high-precision convergence reference** (a *separate* integrator, not the shared kernel — CPU arbitrary precision with convergence gating, double-double only as a fast screen (the reference itself serves as the screen), for the integration-floor falsifiability probe and Burrau ground truth; its independence is the point — fuller treatment in validation / the gap-hunt) | Matter → Memory | *how faithfully* the Matter and Physics rungs run — the inspector witness is the *same shared kernel* at higher precision (f64; double-double parked), so its logic equality with the survey is **structural** (one source); the convergence reference is *deliberately independent* so it can catch shared-source bugs the parity path cannot. Numerics is the sole independent variable **for continuous values**; **branch decisions are held exact on one device and on the CPU by the comparison-only rule** (`principia_gpu_determinism_note.md`); across backends GPU against CPU is structural, its flip rate measured and recorded (parity contract § "Three kinds of agreement"). **Divergence is exposed, never reconciled**; match-integrator mode for honest comparison |
| **Time & motion** | the frame loop (playhead) · keyframe interpolator · export job · spotlight reel | Question → Image | **the playhead is a live clock**: the frame loop marches the Physics rung by whole sync intervals `Δ_sync` (the one march, `principia_one_march.md`) and presents the barrier-synced live set (lockstep — temporal note; scheduler Part 7); **keyframes/export re-run the ladder per frame where the sim key moves** | no stored history — state is O(1) in time; exported frames fully caught-up and refined (blocking barrier, no fallback); the shareable object is the spec, the video its shadow; the job never blocks the UI |
| **Observation** | debug catalogue (field + cross-check views, passthrough modes) · hover trace · **sonification** · **telemetry / profiling** | every rung | a tap on each rung's output — *the display is the assertion*; each view certifies one producer or one seam | generated from the layout table, exhaustive by construction; observation never perturbs (taps read payloads and uniforms only). **Telemetry is FIRST-CLASS, not a debug mode** — the frame record and `stage_ms` are part of the render loop's contract, always present, with only the *reporting* toggleable. Instrumentation that can be compiled out will be, and then it measures the debug build (`principia_dd_telemetry_and_tiers.md` §5.5). **Hover trace and sonification are two projections of ONE integration**, not two subsystems (`principia_scratchpad_pointer_channels.md`, normative only where render_gui_spec, trajectory_viewing or a ruling cites it — R-96) |
| **Provenance** | ViewState / sim-key / link-id / animation-spec serialisation · sharing · gallery · **in-pixel embedding (LSB)** | every rung | records the ladder's entire configuration so any figure or animation can be re-run and interrogated | everything a result is conditional on **travels with it**; URL-encodable; re-renderable. **An image carries its own config in the low bit of every RGB pixel** — full slice, sim, colour mode and ramp window, plus a custom shader's source from 128² up (`principia_dd_image_embedding.md`). Max pixel delta **1 of 255**; survives crop, rotation, flip, PNG re-encode and alpha stripping. **Off by default for figure export** — a scientific figure must be exactly the pixels the renderer produced |
| **Deployment** | the CPU/GPU + wasm/JS membranes (§3) · lowering/`resolve()` · monomorphised compute + hand-WGSL fragment assembly (lowering Part 2) · precompile | maps the rungs onto hardware, and the engine onto wasm | *where each rung runs* — and the machinery that exists *only because* rungs are split across devices | see §3; a gesture can never reach the compiler; instant things precompile, re-integrating changes compile lazily inside their own cost |

Note the classification insight: **lowering belongs to the Deployment ring, not the ladder** — in a single-device world it wouldn't exist. And the scheduler is a ring, not a rung: no pixel's data ever passes *through* it; it only turns the crank.

---

## 2. Component inventory, by rung

| Rung | Components | Responsibility | Must guarantee |
|---|---|---|---|
| **Intent** | navigation (view state) · lock · keyframe/playhead state | owns `(z₀, q₁, q₂)` + slice values; pan/slice edit the centre, zoom/tilt edit the basis; the lock pins the centre | **navigation is chart construction** — every gesture is an edit to one uniform; no view/camera object exists apart from the chart |
| **Question** | chart system (authoring, validation, registry) — plus **encode** as the rung's upward door | charts as 2D projections through the 8D; four axis kinds; link registry per block; flags (`system_image`, feasibility, coupling, annotation). Encode: `physical → z`, the quotient onto the decode's section | every chart handed down is **well-posed** (8 DOF pinned exactly once); links constraint-preserving, invertible, C¹, carrying their measure. Encode: T1/T2/T3; rigid ops act on the **full state**; **encode reuses decode** for fibre choices; tolerances in physical units |
| **Matter** | link functions (generated Rust) · factorised decoder · canonicaliser | `z → mass × config × momentum → canonicalise → (m, r, p)` | the decoder factorises; no latent coordinate on a gauge direction; canonicalise is the one seam every input converges through |
| **Physics** | the one loop (`principia_one_march.md`): the regulariser box (owns time; `none`'s substep law) around the stepper box · per-step watchers (project, monitor, detect) · per-landing consumers (state readout, Welford, escape window) · detectors | integrate to horizon; classify; pack | **one input type forever**; the integrator never learns the chart's name; occupants carry a capability profile; **branch decisions (`N_sub`, collision, terminal) are exact on one device and on the CPU, and compared structurally across backends** (parity contract § "Three kinds of agreement"); per step, via the comparison-only rule** (the sim key's threshold table, frozen per sim key; integer horizon, `d²`-comparisons — not runtime transcendentals; `principia_gpu_determinism_note.md` / integrator dd §3.3), and the wrapper loop uses the flag-in-condition/zero-break shape (integrator contract Part 1) that survives SPIR-V→WGSL; continuous values diverge freely; every pixel gets a labelled output (totality) |
| **Memory** | `SimState` (live, tier-sized, 8-aligned, 152/104 B eff as generated, with the collision floor's 8 B, 160/112 B from TASK-M3-41 on (with the two u32s `budget_bits` and `dE_reg`) — hot per-step state) + a parallel **word buffer** (~16 B/copy, the cold per-crossing/resolve symbolic word (append on branch-cut crossing), indexed identically) + `ICDescriptor` (64 B, explicit padding, E₀ derived), GPU-resident; `QuadReduction` as its per-quad summary (180 B, aligned to 4, with u32 histogram bins: dd_generation_root §3.7) | the marching answer — the live state at the playhead, O(1) in time (lockstep; temporal note). Hot state and cold word split by access pattern (word touched per branch-cut crossing + at resolve, never per-step) | pure: `f(IC, sim key, t)` under a march that lands on one fixed grid; the compute pipeline (monomorphised Rust → SPIR-V) and the fragment pipeline (hand-WGSL) meet **only** here — the payload is the sole interface between the two, and the split-mechanism boundary (lowering Part 2); leaves the GPU only via the sole automatic reduction or sanctioned pulls |
| **Meaning** | fragment pipeline (the stain — a typed general node graph: sources, maps, combiners, maths, one `OUT`) · baked-texture tier | payload → colour at the current playhead | the graph is data — nodes, wires and per-node params serialise with `RenderState` (gui_state_contract §5); wires are type-checked and acyclic; L-ownership; categorical values never averaged |
| **Image** | compositor passes (backdrop ▸ blur ▸ composite) ▸ display stages (style ▸ display scale ▸ gamut clamp ▸ colour-vision simulation — R-67) · screen | layers → final frame | sits **above** the stain graph; blur means exactly "not current" — nearby identity, behind the playhead, or still arriving (one grammar: sharp is real, fuzzy is arriving — temporal note); **never blank, never lies, never freezes** |

---

## 3. The membrane — the deployment view (demoted, not diminished)

**The CPU decides *what* gets computed and *when*; the GPU decides *what it computes to*.** This is the critical *implementation* invariant — the firewall, purity, and honest divergence all live on it — but it is a mapping of the ladder onto hardware, not the conceptual hierarchy. Rungs Intent and Question run CPU-side; Matter through Image run GPU-side; **rings run wherever they must and cross the membrane freely** (the Precision ring's witness is CPU; Allocation is CPU; Observation taps both sides).

The membrane is thin, typed, and enumerable — exactly five crossings:

| Crossing | Type | Direction | Nature |
|---|---|---|---|
| **Dispatch** | uniforms (`SimUniforms`, chart params, per-quad `c,h,x₀,J_D,T`, flags) | CPU → GPU | per frame / per quad; the only thing navigation touches |
| **Render config** | stain-node params · playhead `t` | CPU → GPU | the render key's path; never touches sim buffers |
| **Bake** | equirect texture | wasm engine → GPU | colour cache tier; chart- and IC-independent |
| **Reduction** | `QuadReduction` (one per quad; 180 B, aligned to 4, with u32 histogram bins: dd_generation_root §3.7, R-410) | GPU → CPU | the **sole automatic** return of simulation data (R-332; R-288's telemetry readback is not simulation data); feeds the Allocation ring only |
| **Sanctioned pulls** | single-IC f32 GPU trace (click inspector's divergence overlay) · columnar decode (export) | GPU → CPU | user-initiated, tiny, async, latest-wins. (The hover trace is NOT a pull — it re-integrates on the CPU via `computeIC` in the inspector worker and reads no payload; render Part 7) |

*12 Nov 2026 (R-926 item 5; the chart audit's F7):* the CPU evaluates the chart in f64 and the integrator reads records; the compute-side lines here (the invariant's "the GPU decides *what it computes to*" read as a GPU decode, and the Dispatch crossing's chart params and per-quad `c,h,x₀,J_D,T`; where `x₀ + J_D·δ` is formed is RQ-797's) are *Was* until TASK-M2-59 and TASK-M2-60 rewrite this part.
*13 Nov 2026 (R-989):* RQ-797 is answered, Q1 (a): the CPU expands `x₀ + J_D·δ` in f64 and narrows it once into the records; no per-quad `x₀` or `J_D` crosses to the integrator.

The Deployment ring's machinery — `resolve()`, monomorphised compute pipelines (and hand-WGSL fragment assembly — lowering Part 2), the precompile rule — exists to serve this mapping: code differences baked, moving values as uniforms, and *a gesture can never reach the compiler*.

*12 Nov 2026 (R-926 item 5; the chart audit's F7):* the CPU evaluates the chart in f64 and the integrator reads records; the compute-side lines here ("monomorphised compute pipelines" over the chart) are *Was* until TASK-M2-59 and TASK-M2-60 rewrite this part.

**There are now two membranes, and they obey the same law.** Under the substrate decision (`principia_spike_brief.md`: whole CPU engine in Rust → wasm, thin TS GUI shell) the CPU/GPU membrane above is joined by a **wasm↔JS membrane** — the boundary between the wasm engine (which owns *all* CPU-side state: scheduler, cache, quad pyramid, the Precision-ring reference, the physics) and the TS GUI shell (which owns *only* DOM and view-scratch state). This is the firewall (seam 9 / GUI contract §1) made physical: the engine and GUI do not share a linker, so the one-way rule is a fact of the binary rather than a lint. It is thin and enumerable in the same way:

| Crossing | Type | Direction | Nature |
|---|---|---|---|
| **Field edit** | `set_field(path, value)` — serialised data | JS → wasm | the GUI's only write; navigation, quality and the clock's playhead writes (marked "no history" — transport itself is `ViewUI`, R-101) all arrive as one of these |
| **State snapshot** | GUI-*sized* state (view state, tier, scalars the panels show) — serialised data | wasm → JS | throttled to **~10 Hz**, never per-frame (caching Part 6a); the GUI (egui) redraws at frame rate from the latest snapshot (R-94); **never engine-sized** (payload / quad tree / reductions stay wasm-side, summarised only) |
| **Canvas transfer** | `OffscreenCanvas` handle | JS → wasm | **once, at startup**; the engine then drives `wgpu` against it directly. The sole handle that crosses; no state crosses with it |

**v1 web, and what it crosses (R-571; R-619 and R-620, closing RQ-550 and RQ-551).** v1 web is the whole native app compiled to run in the browser, its GUI the native app's egui GUI, not a TS shell; the thin TS GUI shell this membrane was drawn for is v2 web's, if there is one. **Where the GUI runs (R-620, option (b)):** egui runs in a wasm context of its own on the main thread, the gui crate built against the engine surface; the engine and the frame loop stay in their worker. R-113's split holds as it does natively: the thread that takes input and draws the GUI never runs the scheduler, the cache or the GPU work. The main thread holds the GUI's context, a small loader and the input pump, and no engine state. The figure is drawn on the worker's OffscreenCanvas and the GUI on a main-thread canvas above it, two surfaces with no compositing step (applied per R-369: WebGPU does not share a texture between a worker's device and the main thread's, so a compositing step would copy the figure each frame). **What crosses (R-619, option (a), two lists, enforced in CI):** the three crossings stay the engine↔GUI membrane's for engine state, its law unchanged: `set_field` edits in, the GUI-sized snapshot out, the canvas transferred once; in v1 web the three are messages between the GUI's wasm context and the engine's worker, serialised data. v1 web's platform crossings are a second, enumerated list, the table below, each plain data, none engine state and none engine-sized. CI checks each wasm module's imports and exports, and the messages between the two contexts, against the two lists, and a crossing on neither fails (REQ-SYS-059). The three gaps with no native control to disable are crossed, each by its row (applied per R-369 under R-619): runtime-authored colour occupants come from files the user picks or drops (row 7), the browser having no folder to scan, and are kept in the page's persistent storage (row 11); persistence across reloads is row 11; and `prin profile query --live` is row 14, its browser transport a definition (REQ-SYS-091, R-72). *Was:* "**v1 web, and what it crosses (R-571; RQ-550, RQ-551).** … The rule above, "exactly three crossings" (REQ-SYS-059), is not redesigned here: it stands as written, and whether and how it holds for v1 web is queued, RQ-550. Where the GUI runs in the browser and what the main thread holds is queued with it, RQ-551." What v1 web needs to cross between its wasm and the browser beyond those three, measured from the native app's specified features:

| # | Crossing | Direction | The native feature that needs it (where it is specified) |
|---|---|---|---|
| 1 | Input: pointer, wheel, keys, touch, text entry; the cursor's shape back | browser → wasm (cursor: wasm → browser) | navigation and every control (`principia_render_gui_spec.md` §G2, §G3); the input path of `principia_caching_contract.md` Part 6a (SharedArrayBuffer or postMessage), which the three above already leave out |
| 2 | Resize | browser → wasm | one message per resize, reconfiguring the swapchain (caching Part 6a; REQ-SYS-045) |
| 3 | The inspector worker's messages: cursor coordinates in, the f64 result back | between two wasm contexts, through the browser | click-to-inspect (caching Part 6a; REQ-SYS-044); Listen's analysis, which runs in the inspector worker (R-555) |
| 4 | GPU commands | wasm → the browser's WebGPU | every compute and render pass: in the browser `wgpu` drives WebGPU through the browser's JavaScript API, so "the engine then drives `wgpu` against it directly" (the canvas row above) is itself a crossing, one call per command |
| 5 | Downloads: files out | wasm → browser | an image with its pxpack and, optionally, the stain's WGSL (render_gui_spec §G5, "Export & share"); save snapshot (the same, "State"); a time sweep's PNG frames, zipped, and its GIF (§G9; `principia_export_animation_contract.md` Part 4; R-131, R-155); the benchmark's result file, "saved through the browser's download" (`principia_benchmark.md` §5.3; render_gui_spec §G5, Profiler, "Save file…"); a profiler capture (§G5, Profiler; `principia_dd_telemetry_and_tiers.md` §5) |
| 6 | Video frames to the browser's encoder | wasm → browser | MP4/WebM through WebCodecs where supported (§G9; export_animation Part 4; R-131): image-sized frames, not engine state |
| 7 | File drops and file picks: files in | browser → wasm | Import picture, "drop a Principia PNG (or File › Import picture…)" (§G9); load a snapshot (§G5, "State"); custom colour occupants, the fragment registry being "the scanned filesystem", runtime-authored customs joining it (`principia_gui_state_contract.md` §3), where the browser has no folder to scan |
| 8 | The clipboard | wasm → browser | copy snapshot (JSON) and the share link (§G5, "State"); the benchmark's Copy summary (§G5, Profiler); the console's Copy (§G12) |
| 9 | The page's URL | both | the share link, `principia://view?…` (§G5, "State"), which in the browser is a link to the GitHub Pages site, read when the page loads |
| 10 | Audio out | wasm → browser | Listen: the synthesis graph's samples to an AudioWorklet or `cpal`'s WebAudio backend (`principia_listen.md` §5, §9; R-555; REQ-GUI-349) |
| 11 | Persistent storage | both | the user-side stores, saved presets, "Your stains" and the per-choice warning suppressions (REQ-GUI-160; render_gui_spec §G7 and Part II §11; `principia_memory_tiers.md` §7); saved views (§G9); "save as default" (§G2's Overlays ▾, §G5's Trace…); the quality model, "the resolved model persists" (gui_state_contract §6); the benchmark prompt's first launch (§G5, Profiler; R-528) |
| 12 | Device and page facts in | browser → wasm | the adapter's info and limits (gui_state_contract §6; benchmark §5.3); the browser's name, and on a phone the visual-viewport size and the mobile mark (benchmark §5.3; R-530); the page's visibility, a throttled tab (`principia_dd_telemetry_and_tiers.md` §6); the clocks: the frame loop's animation frame, and the log entry's wall-clock `at` (gui_state_contract §2) |
| 13 | A wake lock | wasm → browser | a benchmark run on a phone requests one (benchmark §5.3; R-530) |
| 14 | The live profiler query | both | `prin profile query --live`, asked of the page itself: a page cannot be connected to, so `prin` does not reach it, and the same query text is typed in the browser's console as `principia.profile("top 10 scopes by p95")`. The page posts `{ type: "profile", id, query }` to the engine's worker and resolves the call with the answer's `{ type: "profiled", id, text }`, `text` being the JSON the native query prints, in the same schema. Two strings and a number cross, no handle; the answer is the scopes asked for, never the capture, which is a download (row 5) |

None of them carries the payload, the quad tree or the reductions; rows 5 and 6 carry files and frames the user asked for, image-sized. The coi-serviceworker (REQ-SYS-042) is deployment, not a crossing. *Measured by R-571's port, from the corpus as it stands on 22 Oct 2026; nothing in it is ruled.*

**Measured on the v1 web skeleton (R-627; TASK-M8-86, measured by TASK-M8-96).** The skeleton, the egui app and the mock engine compiled to wasm on WebGPU and deployed to the GitHub Pages site, measures, without arguing, what the human asked measured on Pages (R-627, after R-619 and R-620 had ruled RQ-550 and RQ-551): whether it runs in a Web Worker on an OffscreenCanvas, and if not, the fallback it runs in; whether the `coi-serviceworker` makes the page cross-origin isolated on Pages, and whether SharedArrayBuffer and wasm threads then work (caching_contract Part 6a); text input and the clipboard (rows 1 and 8), each with what it needed from the browser; and the frame rate. TASK-M8-96 records the results here, from the deployed Pages URL, each a number or an observed outcome with its browser, version, machine and method, under this paragraph. They are a record against RQ-550 and RQ-551, which R-619 and R-620 closed, and reopen neither; v1 web itself is built as R-620 rules, egui on the main thread (merged with PR #293, which ruled both (R-619, R-620), applied per R-369; *was:* "what this table and RQ-551 leave open" and "They are a record for RQ-550 and RQ-551, not a ruling of either.").

**Measured on the Pages deploy of 6 Nov 2026 (TASK-M8-96).** The deploy: https://ma1achy.github.io/Principia/, `pages.yml` run 42309608779, built from `main` at 1090506d; `index.html`, `loader.js`, `worker.js`, `probe-worker.js` and `coi-serviceworker.js` as served were compared with that commit and match. The machine: Mac15,6, Apple M3 Pro, 18 GB, macOS 27.0.1, the built-in display at 1512 × 982 pt, scale 2, 120 Hz. Chrome stable is 155.0.8059.85, driven by Playwright 1.64.1 headed on the installed browser, with a fresh profile per context. The tables below up to the Safari paragraph are Chrome's and the native app's; Safari's are under that paragraph, from a run with the screen locked and a second run with it unlocked. Each figure is an observation, not a gate (R-649); none settles or reopens anything (R-619, R-620).

*Where egui ran.* Both layouts opened from the Pages URL, with the app's "mock engine" tag on screen.

| Browser, version | Asked | Where egui ran | Fallback reason | Observed by |
|---|---|---|---|---|
| Chrome 155.0.8059.85 | `?layout=worker` | a Web Worker on an OffscreenCanvas | none | the panel's `layout` and `fallback_reason`, a screenshot |
| Chrome 155.0.8059.85 | `?layout=main` | eframe's web runner on the main thread | none (not a fallback: asked for) | the panel's `layout`, a screenshot |

*COOP/COEP.* In Chrome 155.0.8059.85, the same in both layouts. `coi-serviceworker.js` is served from the site's own origin: the controller's `scriptURL` and the resource entry both read `https://ma1achy.github.io/Principia/coi-serviceworker.js`. The page's own response from Pages carries neither COOP nor COEP; through the service worker it carries `same-origin` and `require-corp`.

| Service worker | `crossOriginIsolated` | `SharedArrayBuffer` | Wasm-threads probe | Method |
|---|---|---|---|---|
| Active, first visit in a fresh profile | true, after the service worker's reload | exists | ok | the panel's fields, after the one reload `coi-serviceworker` makes |
| Active, second load | true | exists | ok | the panel's fields |
| Unregistered, the same document | true | exists | ok, as read before the unregistering | `unregister()` resolved true and `getRegistrations()` read empty; the document keeps the headers it loaded with |
| Unregistered, then reloaded | true, once the page has registered it again | exists | ok | the page registers the service worker and reloads itself, so this reading is the active row's |
| Never registered: `register()` refused | false | missing | `DataCloneError: Failed to execute 'postMessage' on 'Worker': SharedArrayBuffer transfer requires self.crossOriginIsolated.` | Playwright's `serviceWorkers: "block"`; both layouts still ran. Its stand-in makes `register()` resolve with nothing, which gives the page error "Cannot read properties of undefined (reading 'scope')": the stand-in's, not the site's |
| Never registered: the script's request aborted | false | missing | the same `DataCloneError` | a route aborting `coi-serviceworker.js`; both layouts still ran |

*Text input and the clipboard (rows 1 and 8).* In Chrome 155.0.8059.85, in the console's filter field, the page opened with `?measure`. Keys and text go in through Playwright, the composition through the DevTools protocol (`Input.imeSetComposition`, then `Input.insertText`): none is the operating system's keyboard or a real input method, and Playwright emulates the page's focus. Each result was read back as the field's text through a copy to the system pasteboard (`pbpaste`), and the browser's events were logged from the page. Each cell below held in the worker layout and in the main layout, every cell reading "works".

| Case | Worker layout's mechanism | Main layout's mechanism | Permission prompt |
|---|---|---|---|
| ASCII typing, "Abc xyz 123 ~!" | a hidden `<input id="ime">` takes the keys; its `input` event's text is posted to the worker | eframe's text agent, a hidden `<input>` on the main thread | none |
| Non-ASCII, "é ß Ω 日本" | the same input, `input` events with no `keydown` for the characters | the same agent, likewise | none |
| An IME composition, "にほ" committed as "日本", and a dead key, "´" committed as "é" between "a" and "b" | `compositionstart` to `compositionend` on that input; the committed text is posted | `compositionstart` to `compositionend` on the agent | none |
| Copy and cut out of the field, to the pasteboard | Cmd+C or Cmd+X, then a `copy` or `cut` event on the input; a message to the worker, whose text comes back in a message; `navigator.clipboard.writeText` on the main thread | Cmd+C or Cmd+X, then a `copy` or `cut` event on the agent; `navigator.clipboard.writeText` on the main thread | none: `clipboard-write` read `granted` before and after, and each `writeText` resolved |
| Paste from another application (`pbcopy`) into the field, "from another app é" | Cmd+V, then a `paste` event on the input; its `clipboardData` text is posted to the worker | Cmd+V, then a `paste` event on the agent | none: `clipboard-read` read `prompt` before and after, and `readText` was never called |

Two differences a user would see. In the worker layout a composition's text in progress is not drawn in the field: it appears only when committed. In the main layout it is drawn, underlined, as it is composed. And in both layouts "日本" is stored and copied correctly but drawn as two empty boxes, the app's fonts having no glyph for it.

*Frame rate.* The window is 30 s after a 5 s warm-up, as TASK-M8-86's frame statistics define it, the scripted pan and idle each. The runner's scripts are as merged. The page opens at 1512 × 813 pt, scale 2, on a `--window-size` of 1740 × 900 that the display clips, so the app's part is 1212 × 813 pt beside the panel's 300 pt; natively the window is clipped the same way in width and has the height it asked for, 1212 × 900 pt, scale 2, so the native rows draw 87 pt more height. Native is the `cargo build -p gui --features mock --release` binary with `PRIN_MEASURE=1` and `PRIN_MEASURE_RUN`, its window brought to the front. The browser's refresh rate is the empty `requestAnimationFrame` loop run before the app starts, natively winit's monitor rate. "capped" is the report's own mark, a figure within 2% of the refresh rate on its row. All the rows are the one set, taken from 00:13 to 00:17 GMT on 7 Nov 2026 with no job in the build queue and load1 falling from 4.94 to 2.48 on the Mac's 11 cores. Every Chrome row reads `cross_origin_isolated` true and `build` release.

| Browser, version | Layout | App size, pt | Run | Refresh, Hz | Frames | Mean fps | 5th-percentile fps | Work mean, ms | Work p95, ms | Surface wait mean, ms | Work less wait p95, ms |
|---|---|---|---|---|---|---|---|---|---|---|---|
| Chrome 155.0.8059.85 | worker | 1212 × 813 | pan | 119.98 | 3600 | 120.00 capped | 110.13 | 0.88 | 1.06 | 0.05 | 1.00 |
| Chrome 155.0.8059.85 | worker | 1212 × 813 | idle | 120.05 | 3600 | 120.00 capped | 109.47 | 0.77 | 0.92 | 0.04 | 0.87 |
| Chrome 155.0.8059.85 | main | 1212 × 813 | pan | 119.98 | 3600 | 120.00 capped | 109.77 | 0.88 | 1.06 | 0.04 | 1.01 |
| Chrome 155.0.8059.85 | main | 1212 × 813 | idle | 119.98 | 3600 | 120.00 capped | 108.64 | 0.82 | 0.97 | 0.04 | 0.92 |
| Native, release | native | 1212 × 900 | pan | 120.00 | 3584 | 119.47 capped | 112.13 | 8.25 | 8.82 | 7.85 | 0.54 |
| Native, release | native | 1212 × 900 | idle | 120.00 | 3582 | 119.40 capped | 112.38 | 8.25 | 8.80 | 7.90 | 0.49 |

Three readings go with the table. Every mean is capped, so it reads the display and not the work; the work times are what compare, and natively the work time is mostly the surface's vsync wait, so "work less wait" is the column to read across. Under other load the Chrome means did not move, and the 5th percentile and the work time did: with two queue jobs running and load1 from 16.23 to 19.33, the four Chrome rows read 120.00 to 120.10 capped, 5th percentile 106.95 to 109.41, work mean 1.04 to 1.22 ms and p95 1.76 to 2.02 ms; with the queue empty at the start and load1 from 12.80 to 4.35, 5th percentile 99.30 to 100.25, work mean 0.69 to 0.95 ms and p95 0.81 to 1.12 ms. And a native window behind other windows loses frames: launched without being brought forward, with load1 from 17.88 to 11.37, it read 84.07 fps on the pan and 17.80 idle, 5th percentile 92.89 and 73.39, `display_changed` false; brought forward, with load1 from 12.85 to 20.63, 119.43 to 119.87 capped. The report has no maximum interval, so what those runs lost is not told apart further.

*Safari 27.0.1, on 7 Nov 2026.* Safari was quit before each run, and its WebDriver was already enabled (`safaridriver` opened a session, browser version 27.0.1), with no setup step taken. Each WebDriver session starts with no service-worker registration: a fresh session's first page on the site read none, though earlier sessions had registered one.

The first run, 15:18 to about 15:30 UTC, was taken with the Mac's screen locked (since 14:06:56 UTC, `CGSSessionScreenIsLocked` true) and the page hidden (`document.visibilityState` "hidden", `hasFocus()` false). Its COOP/COEP readings matched the second run's. Nothing else from it is reported: the main layout drew no frame while hidden, and the worker's 45.9 and 37.4 fps had no refresh rate.

The second run, 20:15 to 20:30 UTC, had the screen unlocked, checked before each step, with the page visible and focused. Load1 was 4.53 to 5.82, with one build-queue job running throughout, a `cargo mutants` run of another task.

| Cell, Safari 27.0.1 | Worker layout | Main layout |
|---|---|---|
| Where egui ran | a Web Worker on an OffscreenCanvas, no fallback: the panel's `layout` "worker", `fallback_reason` null; the "mock engine" tag on screen | eframe's web runner on the main thread, as asked: the panel's `layout` "main"; the "mock engine" tag on screen |
| Service worker active, first and second load | `crossOriginIsolated` true; `SharedArrayBuffer` exists; wasm threads "ok" | the same |
| Unregistered, the same document | `unregister()` resolved true and `getRegistrations()` read empty; still isolated, `SharedArrayBuffer` exists, threads "ok" | the same |
| Unregistered, then reloaded | the page registered `coi-serviceworker.js` again; isolated, threads "ok" | the same |
| Never registered | `crossOriginIsolated` false; `SharedArrayBuffer` missing; the loader's probe procedure, against the deployed `probe-worker.js`, gave `DataCloneError: The object can not be cloned.` | the same reading: it is the origin's, not a layout's |

Never registered: Safari's WebDriver has no preload script (asked for WebDriver BiDi, it returned no socket), so nothing can stop the skeleton's page registering the service worker as it loads. The reading is therefore taken on the site's own 404 page, `https://ma1achy.github.io/Principia/never-registered-arm`, in a fresh session. That page is the same origin, has no `coi-serviceworker` script, and showed no registration and no controller. The probe is the loader's procedure, run there by script. The app does not run on that page, so where egui runs without isolation is not observed in Safari. In Chrome, both layouts ran without it.

The controller and the registration both read `https://ma1achy.github.io/Principia/coi-serviceworker.js`, the site's own origin. The "mock engine" tag was seen in both layouts in two ways: in the footer of every screenshot the text run took, and in the page title, "principia · dev — mock engine", read on every load of the COOP/COEP run.

*Text input and the clipboard, Safari 27.0.1.* The console's filter field, the page opened with `?measure`. Keys and text go in through WebDriver actions, except the IME composition and the paste from another application (the paragraph after this table); each result is read back through Cmd+A, Cmd+C and `pbpaste`, with the page's events logged. The run was taken twice, alike. The cells hold in both layouts, through the same mechanisms as in Chrome: in the worker layout the hidden `<input id="ime">` and messages to the worker, in the main layout eframe's text agent.

| Case | Worker layout | Main layout | Permission prompt |
|---|---|---|---|
| ASCII typing, "Abc xyz 123 ~!" | works: `input` events on the hidden input | works: `input` events on the agent | none |
| Non-ASCII, "é ß Ω 日本" | works | works | none |
| Copy and cut out, to the pasteboard | works: a `copy` or `cut` event, then `navigator.clipboard.writeText`, which resolved; after the cut, the field's emptying was seen in the run's screenshot (its "Filter…" placeholder), since the read-back of an empty field copies nothing | works, the same, the emptied field seen the same way | none observed: each `writeText` resolved |
| Paste in, text the field itself had copied | works: Cmd+V, then a `paste` event on the input, then the text | works: a `paste` event on the agent | none: `readText` was never called |
| An IME composition, Japanese – Romaji: n i h o n, Space, Return (by System Events key events, below) | works: the IME composes on the hidden input; the text in progress is not drawn in the field, and the IME's candidate window opens at the page's top-left corner, where that 1 px input sits; "日本" committed and read back | works: composed in the agent, drawn in the field underlined, with the candidate window beneath it; "にほん", the first candidate offered, committed and read back | none |
| A paste from another application, "café — test 123" put on the pasteboard by `pbcopy`, then Cmd+V (by System Events key events, below) | works: read back "café — test 123" | works: read back "café — test 123" | none: no paste callout or prompt in the screenshot after Cmd+V |

In the worker layout the IME's committed text was not drawn in the field, as its text in progress was not: the screenshot taken 0.8 s after Return shows the field empty, its "Filter…" placeholder showing, though the read-back a moment later gave "日本". Other text is drawn in the worker layout's field: the paste, and plain "nihon" typed with the source not yet switched (below).

"日本" is stored and copied correctly but drawn as two empty boxes in both layouts, as in Chrome. In the main layout the kana "にほん" are drawn as empty boxes too, both while composed (two boxes and the "n" still being typed) and after the commit (three boxes): the app's fonts have no glyph for them either.

*Frame rate, Safari 27.0.1.* The same method and window as the Chrome rows, the merged runner, at `--window-size` 1740 × 900. Safari keeps that width, so the app's part is 1440 × 848 pt, at scale 2 (`devicePixelRatio` 2): a larger area than the Chrome rows' 1212 × 813. Every row reads `cross_origin_isolated` true and `build` release, and the refresh rate is the one Safari's `requestAnimationFrame` gets, about 60 Hz on this 120 Hz display, as the task's notes predicted.

| Browser, version | Layout | App size, pt | Run | Refresh, Hz | Frames | Mean fps | 5th-percentile fps | Work mean, ms | Work p95, ms | Surface wait mean, ms | Work less wait p95, ms |
|---|---|---|---|---|---|---|---|---|---|---|---|
| Safari 27.0.1 | worker | 1440 × 848 | pan | 59.95 | 1838 | 61.27 | 58.62 | 0.85 | 1.02 | 0.07 | 0.94 |
| Safari 27.0.1 | worker | 1440 × 848 | idle | 60.02 | 1841 | 61.37 | 56.95 | 0.82 | 1.46 | 0.07 | 1.36 |
| Safari 27.0.1 | main | 1440 × 848 | pan | 59.95 | 1800 | 60.00 capped | 53.42 | 2.36 | 3.48 | 0.11 | 3.36 |
| Safari 27.0.1 | main | 1440 × 848 | idle | 59.95 | 1800 | 60.00 capped | 53.76 | 2.13 | 3.22 | 0.10 | 3.10 |

The worker's two means are not marked capped. Each is measured against that row's own refresh rate, taken on the main thread before the run: 61.267 against 59.952 Hz on the pan and 61.367 against 60.024 Hz idle. That is 2.19% and 2.24% above, just past the 2%. The rounded figures printed in the table give 2.20% for the pan. The worker's `requestAnimationFrame` counted about 39 and 40 frames more in the window than that row's measured rate allows (1838 − 59.952 × 30 and 1841 − 60.024 × 30). Those are callbacks that did work; whether each was presented is not observed. The cause is not traced, and the table keeps the report's marks as they stand.

The worker layout's work time, as a ratio of the main layout's, is 0.36 on the pan and 0.39 idle for the mean, and 0.29 and 0.45 for the p95. In Chrome the two layouts were alike. The comparison is across unlike runs: the Safari rows ran with a `cargo mutants` job in the build queue, at load1 4.53 to 5.82, and on a larger app area, 1440 × 848 pt; the Chrome rows ran with the queue empty, at 1212 × 813 pt.

*The IME composition and the paste from another application, Safari 27.0.1, 7 Nov 2026, 21:06 to 21:12 UTC.* These were measured by System Events key events, not the owner's hands; the owner asked for them to be done by an agent. Safari keeps OS input out of a WebDriver-controlled window: a test key sent with Safari frontmost reached no page listener. So the page was opened in plain Safari, with no WebDriver; a real mouse click focused the filter field; and every key, including the read-back's Cmd+A and Cmd+C, was a System Events key code. Each step first checked that the screen was unlocked and that Safari was frontmost. A test key, "q", read back correctly in each layout before the cells. The "mock engine" page title read on each load.

For the IME, Japanese – Romaji was listed in the input-source preferences but not enabled as far as the system's input-source API (TIS) reported. It was enabled through TIS for the run, with the owner's leave, and disabled after; the input-source preferences were then compared with a copy taken before. They differed in one key only, `AppleInputSourceUpdateTime`, which the system had added (dated 21:12:40 UTC); that key was deleted from the preferences, and they then matched the copy. A selection made through TIS from another process changed the menu bar but not Safari's input: the keys typed plain "nihon". The source was therefore switched with the system's own Ctrl+Space shortcut while Safari was frontmost, and switched back the same way to British. The pasteboard was saved before the run and restored after it. Screenshots were taken with `screencapture` during the composition, at the candidate window and 0.8 s after the commit.

The cells above are the run from 21:11:33 to 21:12:43 UTC. The run before it, ending at 21:10:15, is not counted as a result, and its outcome was this. The system's input-source API reported Japanese – Romaji selected in both layouts, but neither IME read-back copied anything: each gave the sentinel the read-back puts on the pasteboard before copying. Its screenshots, kept only in a crop taken at 21:10:25 before the next run overwrote them, show plain "nihon" in the field in both layouts, with no composition. Its pastes from another application read back "café — test 123" in both layouts. Before the reported run, Ctrl+Space was tried once on its own, as a System Events key event with Safari frontmost; the screenshot at 21:10:55 shows a composed character in the field, drawn as an empty box, with the IME's candidate window beneath it. The run's script was then edited, at 21:11:11. Its earlier text was not kept, so what that edit changed is not recorded. The reported run's script switches the source with Ctrl+Space and stops if the source then reported is not Japanese – Romaji. Why the earlier run's read-back copied nothing is not traced.

**The shared law on both membranes: big data never crosses.** The CPU/GPU membrane returns only the per-quad `QuadReduction` automatically (180 B per quad, with u32 histogram bins: dd_generation_root §3.7, R-410) and sanctioned tiny pulls otherwise; the wasm/JS membrane carries only GUI-sized snapshots and single field edits. The payload, the tree, and the reductions are summarised across each boundary, never shipped whole — the *same* discipline stated twice, once per membrane. And the boundary must stay a **data** boundary, not an **object** one: the GUI holds no wasm handles, only the last snapshot (GUI contract §1 — wasm-bindgen makes handing JS a live Rust struct easy, and that would make the firewall decorative).

*12 Nov 2026 (R-926 item 5; the chart audit's F7):* the CPU evaluates the chart in f64 and the integrator reads records; the compute-side lines here (the CPU/GPU crossing read without the records the CPU now sends each quad) are *Was* until TASK-M2-59 and TASK-M2-60 rewrite this part.

---

## 4. Dataflow

### The pixel's life = one ladder traversal

```
Intent ──constructs──▶ Chart ──validate──▶ resolve() [Deployment ring]
                                                │ dispatch ▼
      per quad:  (s,t) ─Φ─▶ z ─decode─▶ canonicalise ─▶ (m,r,p)
                                                │
                     wrapper( occupant ADVANCE → t_target ) · project · monitor · detect
                                                ▼
                          PAYLOAD  [the waist — GPU-resident]
                                                │  @ playhead t
                    stain graph: sources ─▶ maps / maths ─▶ combiners ─▶ OUT
                                                ▼
                blurred backdrop ▸ fresh cover ▸ trace ▸ overlay pass ▸ style ▸ display scale ▸ gamut clamp ▸ CVD ▸ SCREEN   (R-67)
```

*12 Nov 2026 (R-926 item 5; the chart audit's F7):* the CPU evaluates the chart in f64 and the integrator reads records; the compute-side lines here (the per-quad Φ → decode → canonicalise chain drawn on the GPU side of the dispatch) are *Was* until TASK-M2-59 and TASK-M2-60 rewrite this part.

### The return paths

1. **Automatic:** `QuadReduction → Allocation ring` — coherence, impurity, spread, suspect fraction → split/keep/merge. Nothing else automatic ever comes back.
2. **User pulls:** click inspector → an on-demand single-IC f32 GPU trace (divergence overlay); export → columnar decode through the layout-table decoder. (Hover pulls nothing — CPU `computeIC` in the inspector worker.)
3. **Display only:** the screen texture → the backdrop's snapshot tier (never readable as data).

### The two keys as ladder geometry

```
SIM KEY      (above the waist)  chart id+params · slice plane (z₀'s out-of-plane part, span{q₁,q₂}, in-plane orientation — R-92) · warps · link ids ·
             occupant · T/dt/thresholds · tier (sim-key components: N/FTLE/word; E is live, cached per copy_index — R-89) · schema   ⇒ re-integrate (march re-boots; a tier's render_scale component invalidates nothing — caching Part 2)
RENDER KEY   (below the waist)  stain graph (nodes, wires, sources) · node params · overlays ·
             palette/compaction                               ⇒ recolour only
THE PLAYHEAD  is neither key — it is the live clock (frame loop): advancing it
             is sim work (the march); it never invalidates, it only progresses
NAVIGATION   in-plane pan/zoom ⇒ re-address which quads are asked for
             (revealed quads catch up to the playhead off-loop);
             slice out of the plane / tilt / rotate ⇒ a new slice plane (sim key) ⇒ re-integrate;
             lock ⇒ neither (R-92)
```

---

## 5. The seam catalogue

Each seam: the two parties, what crosses, and the single invariant that holds it. These are the contracts *between* components — most are **ladder seams** (between rungs); a few are **ring laws**.

| # | Seam | Crosses | The invariant |
|---|---|---|---|
| 1 | physics definition ↔ numerics *(Precision ring law)* | one source, compiled f64 + f32 | logic equality is **structural** (one Rust source); precision is the only difference in *continuous* values (exposed, never reconciled); **branch decisions are exact on one device and on the CPU, structural across backends** (parity contract § "Three kinds of agreement"; `gpu_determinism_note` § "Scope"); the residual to test is backend miscompilation (`principia_parity_contract.md`) |
| 2 | chart → decoder | latent z (or physical via 8) | the decoder factorises `mass × config × momentum`; no latent coordinate on a gauge direction |
| 3 | decoder/canonicalise → integrator | `(m, r, p)` | **one input type forever**; the integrator is stateless and chart-blind |
| 4 | occupant ↔ wrapper | `advance_interval(carried, state, k) → Landing` around `step(state, h)` (`principia_one_march.md`) | the regulariser and the stepper are the swappable boxes; the loop owns the boundaries and project/monitor/detect, the regulariser owns how it gets to the next one; **branch decisions exact on one device, structural across backends** ( comparison-only rule; loop is flag-in-condition/zero-break — integrator contract Part 1) |
| 5 | integrate → render *(the waist, above)* | typed payload | integrate/colour split: render changes never recompute; debug views are free |
| 6 | compute pipeline ↔ fragment pipeline | the payload buffer | the two meet **only** here — compute is monomorphised shared-Rust (parity-critical, single-sourced), fragment is hand-WGSL (parity-free, runtime devkit); different mechanisms by design (lowering Part 2) |
| 7 | stain pipeline ↔ compositor | layer textures | compositor above the stain graph; blur is a compositor pass; blur means exactly "not current" (spatially stale / temporally behind / arriving — one grammar) |
| 8 | physical world → manifold | `encode = inverses ∘ C` | quotient onto the section: rigid ops act on the **full state**; CoM subtracted, then scale rescaled (R-23); everything discarded is reported |
| 9 | Allocation ring ↔ the ladder *(ring law)* | dispatch decisions | the **firewall**: payloads are pure of all scheduling state; two users, different quadtrees, same answers |
| 10 | scheduler ↔ cache *(within Allocation)* | (identity, validity) keys | identity says which quad; validity says computed how; preview ≠ refined |
| 11 | adaptive structure ↔ quantitative claims *(ring law)* | — (deliberately no crossing) | adaptive is for **looking**; uniform grids + `|det J_D|` are for **measuring** |
| 12 | interaction ↔ GPU work *(Deployment ring law)* | field edits in / snapshots out; **the whole frame loop runs in a worker (OffscreenCanvas) — and that worker is the wasm engine** (§3 second membrane; in v1 web, the whole native app in the browser, the GUI runs in its own wasm context on the main thread, R-620; *was:* "where the GUI runs is RQ-551, R-571") | the main thread is the input pump and the GUI's host (in v1 web the egui GUI in a wasm context of its own, R-620; a TS DOM GUI being v2 web's) — it owns no sim state (it *cannot*, being a different binary), so it cannot hitch on physics or freeze the GUI; edits via `set_field` (SharedArrayBuffer where cross-origin-isolated, else postMessage), snapshots throttled; a gesture can never reach the compiler; the compositor always has something legal to draw (caching Part 6a) |
| 13 | layout table → {pack, unpack, export, catalogue} | generated code (Rust + WGSL) | **one source generates all four**, to both targets (Rust kernel/host, WGSL fragment); a field without metadata fails generation loudly |
| 14 | live instrument ↔ shared artefacts *(Provenance/Time rings)* | export job / spec objects | exported pixels are converged data only; the spec is the object, the video its shadow |

---

## 5.5 THE DISPATCH SHAPE — one thread per texel, one dispatch per ensemble copy

**Measured by the lowering spike, and it is a design decision the CPU never forced.**

At `N=8, E+1=8` a quad is **512 trajectories × 144 B = 72 KB** (recomputed at 144 B, R-40 / D6). At 152 B, from TASK-M3-41 on, with R-603's and R-605's two u32s (payload §1; perf review 5661999637 of PR #293, P1), it is 76 KB, 4.75× WebGPU's and 2.4× Metal's limit below; the spike's figures are kept as measured. Workgroup storage limits: *13 Nov 2026 (TASK-M3-71, R-973):* the collision floor's own 8 B (dd_simstate_payload §1) make the generated widths 152 / 104 B, so the figures quoted at 152 / 104 B hold as generated now; from TASK-M3-41 on the widths are 160 / 112 B, whose figures that task's recheck gives.

| | WebGPU | Metal |
|---|---|---|
| shared memory | **16 KB** | **32 KB** |
| invocations | **256** | 1024 |

**Nothing fits anywhere** — 4.5× over on WebGPU, 2.25× on Metal — and the two backends bind for
*different* reasons, so there is no single strictest one to design against. And it does not improve on
better hardware: **these are spec ceilings, not performance ones.** A 5090 has the same 32 KB per
workgroup as an M3.

### The shape

```
ONE WORKGROUP PER QUAD
  64 threads, one per TEXEL (N²)
  each ensemble copy is the SAME KERNEL DISPATCHED AGAIN, copy_index a uniform (R-102, R-89)
  the across-copy REDUCTION is its own RESOLVE PASS, after all E+1 dispatches (R-135)
```

**This makes the working set independent of `E+1` entirely.** The ensemble becomes a **time** cost
(8 copies are 8 dispatches, 8× as long) rather than a **space** cost — which is what you want, since `E+1` is a
quality knob and space limits are hard ceilings while time is a budget.

**The across-copy reduction is its own resolve pass (R-135).** It runs after all `E+1` copy dispatches for a quad
complete, reads their `SimState` slices, and writes the footprint resolve and the `QuadReduction` fields.

### Why parallelism is not lost

**A frame has hundreds to thousands of quads.** Dropping from 512 threads per quad to 64 means running
**8× more quads concurrently**. Total threads in flight is unchanged; the GPU does not care whether
occupancy comes from within a workgroup or across them. **Per-quad latency is 8× worse; frame
throughput is identical** — and latency only matters for the root quad, which is 8 copies of one
trajectory.

64 is also a good workgroup size on its own: two warps on NVIDIA, one wavefront on AMD, two SIMD
groups on Apple.

### And serial copies probably IMPROVE load balance

> **Was (R-102):** kept as history, not current design. It argued for copies serial within one thread; each copy is now
> its own dispatch (above) and the across-copy reduction its own resolve pass (R-135).

Trajectory cost is bimodal with a **~100× p1→p99 spread**. With copies **parallel across threads**, a
warp finishes when its *slowest* thread does — you pay the **max** of a heavy-tailed distribution.
With copies **serial within a thread**, each thread's cost is a **sum of 8 draws**, with roughly
√8 ≈ 2.8× lower relative variance.

**Max of a heavy tail is much worse than sum of a few.** The serial arrangement is likely better
balanced, not merely adequate.

### Not doing: worker tiles

The general form is `64/k` threads each handling `k` texels. **`k = 1` is the natural point** — `k = 2`
drops the workgroup below one wavefront on AMD, and going the other way needs shared memory for live
states, which is the original problem. A tiling knob would be a tunable with no measured need behind
it, and this project's history says that is a liability. **Revisit only if profiling shows a specific
problem** — the profiler is being built anyway.

### Still to check

**`N` scales too.** At `N = 16` a quad wants **256 threads**, which hits WebGPU's invocation ceiling
exactly. `N = 8` may be forced on WebGPU regardless — **measure it rather than assume**, since limits
in this area have already been misquoted once (a spec fetch gave 49152 for workgroup storage; measured
Metal is 32768, and Dawn runs on Metal, so the cited figure was impossible).

---

## 6. Cross-cutting invariants (the load-bearing walls)

*The architecture-level set. The complete enumeration (18 walls, with the per-doc pointers) is `principia_canonical_spec.md` §9; these ten are the ones this map most turns on.*

1. **The firewall** (seam 9): Allocation never reaches payload contents.
2. **Payload purity**: `SimState = f(IC, sim key)`. Buys free eviction, safe recompute, device-loss recovery, cross-chart cache sharing (v2).
3. **The sim/render key split** (seam 5): the recompute boundary — a horizontal line on the ladder.
4. **Navigation is chart construction** (Intent rung): all gestures are uniform edits; the lock is chart construction too (it lives in `SimConfig` and is undoable — R-69); the GPU has no modes.
5. **Never blank, never lies, never freezes** (Image rung + Deployment): baseline-first + blurred live backdrop + the frame loop in the **wasm-engine worker** (the main thread is a *different binary* — a TS shell owning only DOM, and in v1 web the egui GUI in a wasm context of its own (R-620) — so it *cannot* hold sim state and the GUI cannot freeze; §3 second membrane, caching Part 6a; *was:* "in v1 web, whose GUI is the native app's, what the main thread holds is RQ-551, R-571"). Blur is the single vocabulary item for "not current"; sharp means true.
6. **Measure honesty** (seam 11 + link registry): every arbitrary choice (link, warp, refinement density) either carries its Jacobian or is barred from quantitative claims; findings must survive link swaps and tilts to count as dynamics.
7. **Generate from one source** (seam 13): bit layouts, link inverses, debug catalogue, export decoder — never hand-duplicated; the generator now targets **Rust** (the kernel's pack/unpack + host) *and* **WGSL** (the fragment-side unpack + generated debug views), still from the one layout table.
8. **Totality** (Physics rung): every pixel gets a labelled output — a dynamical outcome (escape/collision/bounded — the last includes reaching the horizon; there is no separate timeout state, payload §2), a `sim_failed`/`decode_failed` terminal, or (under lockstep) `RUNNING` while in flight. Substep-cap saturation is a *confidence flag* on the eventual dynamical outcome, not a terminal label — the trajectory still reaches an outcome. Nothing is dropped; failure regions and low-confidence regions are both data.
9. **Shared-source logic equality, and branch determinism** (Precision + Physics rungs; the substrate walls): the CPU and GPU physics are **one Rust source** compiled twice, so logic/transcription drift is *structurally impossible* — the residual difference is precision (the honest signal) plus what each shader compiler does with the source (caught by parity, now re-aimed at **backend miscompilation**, `principia_parity_contract.md`). And **branch decisions** (`N_sub`, collision, terminal) are held **exact on one device and on the CPU by the comparison-only rule, and compared structurally across backends** (parity contract § "Three kinds of agreement"; the GPU math mode, TASK-M4-48) (threshold tables frozen per sim key; integer counters, `d²`-comparisons — never a runtime transcendental; `principia_gpu_determinism_note.md`), because a forked branch is a *different computation*, not honest divergence — it breaks the CPU's standing as a check on the *same* run, and it injects non-physical noise into the very basin boundary Paper 2 measures. Continuous values diverge freely; branch words never on one device or on the CPU, and across backends they are measured.
10. **Two membranes, one law: big data never crosses** (Deployment): the GPU↔CPU membrane returns only the per-quad `QuadReduction` automatically (180 B per quad, with u32 histogram bins: dd_generation_root §3.7, R-410) (+ tiny sanctioned pulls); the wasm↔JS membrane carries only GUI-sized snapshots and single `set_field` edits (v1 web's platform crossings are a second, enumerated list, §3, both lists enforced in CI, R-619; *was:* "what v1 web crosses besides is measured in §3 and queued, RQ-550, R-571"). The payload, the quad tree, and the reductions are *summarised* across each boundary, never shipped whole — one discipline stated twice — and each boundary is a **data** boundary, not an **object** one (no live handles across; §3).

---

## 7. Hierarchy and dependency (the build DAG, abstract)

Arrows read "requires". The *can't-exist-before* graph, not the milestone plan.

```
                    layout table ─────────────┐
                         │                     ▼
                   pack/unpack gen      debug catalogue gen
                         │                     │
   link registry ──▶ decoder (factorised) ──▶ compute KERNEL (Rust→SPIR-V) ◀── occupants + wrapper
        │                │                         │
        │           canonicalise ◀── encode        │
        │                │                         ▼
   chart system ──▶ validation ──▶ resolve/lowering ──▶ dispatch
        │                                              │
   navigation (uniform edits) ─────────────────────────┤
                                                       ▼
                                            payload (SimState/ICDescriptor)
                                                       │
                        fragment assembly (WGSL, per graph) ──▶ compositor ──▶ screen
                                                       │
                                    QuadReduction ──▶ scheduler ◀──▶ cache
                                                       │
                       inspector / hover (CPU f64+)  │  animation/export runner
                                    └──────── consume payloads + view state ────────┘
```

Reading it: the **layout table and link registry are roots** (everything generated flows from them); the **decoder is the first real artefact**; **canonicalise is the neck**; the **payload is the waist**; the **Allocation ring** sits beside the flow, deciding what flows, never what it contains.

### 7.1 Crate map

*The kernel has no workspace dependency.*

Each node of the graph above is assigned to one crate of the confirmed layout (R-146; there is no contract crate, R-172).
`cargo xtask deps` checks the workspace's crate graph against the allowed edges below (REQ-SYS-004). Edges *inside* one
crate (decoder before kernel, canonicalise before the integrator) are not visible to a crate-graph check; they stay a
code-review item.

| §7 node | crate | note |
|---|---|---|
| layout table | `ledger` | a root: no workspace dependency |
| link registry | `ledger` | a root |
| pack/unpack gen | `ledger` | the generator; its Rust output lands in `kernel`, its WGSL output in `render` |
| debug catalogue gen | `ledger` | the generator; its output (the debug fragment variants) lands in `render` |
| decoder (factorised) | `kernel` | shared CPU/GPU source |
| chart system | `kernel` | the chart maps and `validate(u, v)` (R-26) |
| canonicalise, encode | `kernel` | shared source; lookup and lock (CPU, `SimConfig`) are in `engine` |
| compute KERNEL, occupants + wrapper | `kernel` | compiled twice: f32 SPIR-V → WGSL, and native f64; `no_std`, so rust-gpu can compile it (R-185) |
| validation (the §7 node: chart-aware validation before lowering) | `engine` | not the `validation` crate, which is the test harness |
| resolve/lowering, dispatch | `engine` | |
| navigation (uniform edits) | `engine` | behind the typed surface (`crates/engine/src/contract/`) |
| payload (`SimState`/`ICDescriptor`) | `ledger` → `kernel` | the layout is the ledger's; the generated types are the kernel's; the buffers are the engine's |
| fragment assembly, compositor, screen | `render` | |
| QuadReduction, scheduler, cache | `engine` | |
| inspector / hover (CPU f64+), animation/export runner | `engine` | their windows are in `gui` |

Crates outside the graph: `gui` (the dev GUI: depends on `engine`'s typed surface only; nothing depends on it),
`validation` (the harness: may depend on any crate but `gui` and `prin`; every crate but `gui` may reach it, and only
as a dev-dependency, R-176, R-187), `prin` (the CLI:
depends on `engine`), `xtask` (the runners: reads `cargo metadata`; no crate depends on it). `cargo xtask screenshot` reaches `gui`'s windows by
spawning `gui`'s headless capture mode as a separate process (R-274), as `gate` spawns validation's binary; that is
not a crate edge.

**Allowed workspace edges** (arrows read "depends on"):

| from | to | the §7 arrow it realises |
|---|---|---|
| `kernel` | `ledger` | layout table → pack/unpack gen → kernel; link registry → decoder. **Build-dependency only (R-185)**: the ledger generates code into the kernel at build time; a normal dependency on this edge is forbidden |
| `render` | `ledger` | layout table → pack/unpack gen (WGSL), debug catalogue gen |
| `engine` | `ledger`, `kernel` | kernel → dispatch; chart system → validation → resolve/lowering |
| `engine` | `render` | payload → fragment assembly (the frame loop and dispatch drive the fragment side) |
| `gui` | `engine` | GUI → state → engine (gui_state_contract §1) |
| `prin` | `engine` | |
| `xtask` | `ledger` | `cargo xtask codegen` runs the generator (R-241); a normal dependency. Nothing depends on `xtask` |
| `validation` | any of the above except `gui` and `prin` | the harness exercises each seam; where it needs the CLI it runs the built `prin` binary as a separate process (R-187) |
| any except `gui` (dev-dependency only) | `validation` | R-176, R-187. Never a normal or build dependency, so the no_std kernel and rust-gpu builds never see it. In `kernel` and `ledger`, a test that uses `validation` is an integration test (`tests/`), not a unit test in `src/`, because the dev-dependency cycle would give unit tests two copies of the crate; `cargo xtask deps` enforces it |

The kernel is `no_std`. Every other workspace edge is forbidden; in particular `ledger` and `kernel` depend on no workspace crate (dev-dependencies per the `validation` row above),
`render` never on `engine` (the edge would run against the payload's direction), and nothing on `gui`.

---

## 8. What drills down from here

**Ring drill-downs now written:** Observation → `principia_dd_telemetry_and_tiers.md` (the frame
record, `stage_ms`, deriving tiers from measured hardware, graceful failure) and
`principia_scratchpad_pointer_channels.md` (trace / sound / inspector as three projections of one
integration; normative only where render_gui_spec, trajectory_viewing or a ruling cites it — R-96). Provenance → `principia_dd_image_embedding.md` (LSB payload, tile grid, the three
recovery searches). Allocation → `principia_dd_refinement_policy.md` (`Policy::Tolerance`, `eps`,
`alpha_area` as a dimension, merging under a live playhead).

Each rung and each ring gets its own drill-down file when planned in detail, with its tests: internals, its side of each seam it touches, and the test list (unit tests per contract clause; the debug views as visual assertions; round-trip/gauge sweeps for encode; the golden-IC suite for the integrator; the firewall test — scheduled twice, byte-identical payloads — for Allocation). The seam catalogue in §5 is the test index: **every row is at least one integration test.**

---

*One ladder from intent to image, a waist at Memory, one upward door at Encode. Around it, six rings that decide when, how often, how faithfully, and where — never what. The two membranes (GPU↔CPU, wasm↔JS) are facts about deployment, not about meaning. Sim key above the waist, render key below; and no ring may touch what a rung returns.*
