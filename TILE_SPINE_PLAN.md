# The tile spine (plan only, no code)

Rule: one implementation of quadtree, scheduler, cache and compositor, native and browser. Build it first with a stand-in compute; the real march plugs into the same seam.

## 1. What exists (main `7f7e58e`)

| Piece | Where | State |
|---|---|---|
| Address, rectangle, texel maps, `ViewMap` | `engine/src/tile.rs:34-262` | Built. `level: u32`, so no level above the root; no parent or children. |
| Fixed-level grid, centre-first order, `missing`, `assemble` | `tile/grid.rs:44-246` | One level only (`GRID_LEVEL = 0`, `gui/real/tile.rs:90`), `MAX_TILES = 25`. `assemble` takes one lattice. |
| Cache | `tile/cache.rs:94-281` | Whole tiles, plain LRU on bytes. No pins, no ancestor lookup. |
| Anchor, want, schedule, settle, show_tiles, deliver | `gui/src/side.rs:401,463,515,590,601,643` | All spine logic lives inside `RealSide`. One job in flight (`pending`, :281), one tile at a time. |
| Cancel, epoch, trigger | `engine/field_service.rs` (`Trigger`, `cancel`, `is_current`) | Per field key; no job ids. |
| Browser path | `real/stepped.rs:30-120`, `progress.rs:21-119` | `Stepped::ask` hard-codes `Progress`/`Marcher`: nothing behind `FieldBackend` reaches the browser. `side.rs` branches on `stepped`/`service` in each of `schedule`, `settle`, `deliver`. |
| Overlay | `explore/tile_overlay.rs`, `side.rs:155-205`; menu toggle `ov_tile_bounds` (`overlays_menu.rs:26`) | Border by state, address, texel grid, cache use, drawn with egui, not the overlay pass. |
| Boundary lines | stain Post node (`EDGE_LINE`, `render/registry.rs`) | A stain node today; to become an Overlays-menu toggle. |
| Canvas | `real/mod.rs:448-700` | One payload on one lattice, up to two views kept by size. |

Open PRs: #275 (`TileKey::on(tier)`): the spine depends on nothing from it; its tier is the march plan's dispatch id. #279 (square field): makes the level choice one number.

Pan and zoom are already pure view edits on an anchor (TASK-M5-13 is built). Wheel zoom is about the centre (`navigate.rs:140`).

## 2. Target shape and owners

Spine code is pure `engine::tile`: time and pointer are inputs, never read. `RealSide` shrinks to camera in, draw list out.

| Type | Owner | Notes |
|---|---|---|
| `QuadAddress` (level becomes `i32`; negative levels are 2^k roots wide), `parent`, `children`, `ancestors`, `level_for(texel_px)` | Spine | Roots past the square (TASK-M8-56) are the level-0 lattice, already signed. Zoom-out coarsens, so the visible count stays bounded and `MAX_TILES` goes. |
| `Cover` (visible set plus margin at a level) | Spine | Replaces `Grid::covering`. |
| `Camera { view, pointer, scale_ratio, moving }` | Spine type, GUI fills it | Pointer from egui hover through `pixel_to_view`; velocity from the view's change per frame, as ratios (no logarithms). |
| `Planner::plan(camera, cache, in_flight) -> Plan { submit, cancel }` | Spine | Named so, as the march plan's `FieldService` drives a field. |
| `trait TileSource { submit(request) -> JobId; poll(budget) -> deliveries; cancel(job) }` | Spine defines | Clock-free, several jobs in flight. Budget is work units; the host converts time. |
| `StandIn` | Spine | Test and debug source. |
| `Field<D: Dispatch>` and its `TileSource` adapter | March plan | Implements the seam. Dispatch, `step`, `SlotBuffers`, `Poll`. |
| `TileKey { sim, address, n, dispatch }` | Spine owns the struct | March adds `dispatch` (replacing #275's tier); reuse canonicalises `address` in `TileKey::new`. |
| `TileCache` + `pin`/`unpin`, `nearest_ancestor`, cost | Spine | Reuse's drafted `pin` is dropped in favour of this one. Its pinned sources are a caller of it. |
| `Repeats::image` | Reuse | Maps addresses to canonical ones in front of the cache. |
| `DrawList` (layers: body, rect in view, stale flag) | Spine | Pure. |
| Compositor draws, blur | GUI (`real/compositor.rs`) | One implementation for both backends. |

Seam answers to reuse: a level-1 entry for the pole rule comes from `children`; the anchor hook is a `normalise(plane)` step in a spine `Anchor` type (today `anchored`, `side.rs:401`), which reuse fills. Caveat for reuse: a tile coarser than one period contains several, so canonical images exist only at levels at or finer than the period's.

## 3. The stand-in compute

`StandIn` is a `TileSource`. A request completes after `base + hash(address) % spread` polls, counted not timed, so it is deterministic, needs no thread and works in wasm. The body is an ordinary `Body::Outcomes` N×N, outcome class from integer hashing of `(level, i, j)` with a texel checker on top, so level and address show as colour. It goes through the real payload, stain, palette and cache; only the integrator is absent.

Selection: a Run window switch and `--stand-in` on capture. Until the march lands, `FieldSource` and `SteppedSource` adapt today's service and stepped backend (in flight 1) behind `TileSource`. Then `Field<D>` replaces both, `Stepped` is deleted, and the stand-in stays as the test source.

## 4. Order of PRs (the app visibly better after each; screenshots of the real app)

1. **Addresses and level choice** (TASK-M5-03, M5-04, M8-56 roots). `children`/`parent`, `Cover`, level from screen texel density with hysteresis; the overlay shows levels. Zoom now refines on the real field. Overlay screenshots at three zooms.
2. **Seam, stand-in and planner** (TASK-M5-14, M6-11, M6-12, M5-24). `TileSource`, `StandIn`, `Planner` with visible-plus-margin, pointer-distance priority, in-flight limit, cancel by job, per-frame budget. `schedule`/`settle`/`deliver`/`pending` replaced. Overlay shows queue rank, in-flight and cancelled tiles. Screenshots with the stand-in on a slow delay.
3. **Cache and compositor** (TASK-M5-09, M5-15, M5-26). Pins (baseline cover, ancestor chain, backdrop), ancestor fallback, cost-weighted eviction, `DrawList`. Ancestors are drawn as their own layers through `rect_placement`, clipped to the missing children, never copied into the child's records. The canvas keeps a bounded pool of views, one upload per body. Screenshots: zoom with parents sharp-edged under the arriving children.
4. **Motion** (TASK-M5-25). Camera velocity, prefetch along the pan and zoom direction, coarse cover while moving, refine after a debounce, zoom toward the cursor (the new edit), stale backdrop with blur. Screenshots: a pan with prefetched tiles marked.
5. **The real march** (March PR 3). `Field<D>` becomes the `TileSource`; the stand-in default and adapters go (TASK-M5-21's live set and promotion belong to that plan).

6. **Overlays on the overlay pass** (after the line engine, #269, merges). Tile debug views (bounds, texel grid, address, level, queue rank, in-flight, cancelled, cache state) are Overlays-menu toggles drawn by the overlay pass from the planner's `Plan` and `DrawList`, never stain nodes; the egui `tile_overlay.rs` drawing goes. One PR also removes the "Boundary lines" Post node (`EDGE_LINE` and `edge_line.wgsl`) from the stain graph, its menu toggle taking its place. PRs 1 to 4 keep the egui overlay until then.

Spine first, so the march plan's `side.rs` rewrite lands on the seam and does not rewrite the same lines twice.

## 5. Tests (in `engine/src/tile/tests.rs`; each with a `negative_control!`; criteria fixed before any run)

Planner and cache tests are engine-only, so CI runs them without a GPU.

| Property | Pass criterion | Control that must fail |
|---|---|---|
| Address algebra | `parent(children(a)[k]) == a` and the children's rectangles tile the parent bit for bit, levels −4..24 | child index off by one |
| Level choice | Texel spans 0.75 to 2.5 px at every step of a ±8 octave sweep; 0 level changes under ±1/16 octave jitter | no hysteresis (flaps) |
| Never blank | In a 600-frame 8-octave zoom, stand-in delay 10 to 40 polls, in flight 4: from the first delivery, every frame's layers cover the view rectangle exactly | no ancestor fallback |
| Pan prefetch | Constant pan of 1 tile per 20 frames, delay at most 15 polls: at least 90% of entering tiles cached or in flight before they enter | symmetric margin |
| Stale cancel | After a jump, every in-flight job outside visible plus margin is cancelled in the same plan; 0 deliveries painted after cancel | no cancel |
| Pointer priority | The first 4 submitted tiles are the 4 nearest the pointer | priority by index |
| Cache hit on return | Pan away and back: 0 submissions, 0 recomputed texels | cache off |
| Pins | Tiny budget: pinned baseline and ancestors survive 1000 inserts | unpinned |
| In-flight and budget | Over 1000 seeded random camera paths: in flight at most K, submits per plan at most the budget | limit ignored |
| Motion regime | While moving, no request finer than one level below the cover; the full cover complete within debounce + 40 polls of stopping | no debounce |
| One implementation | A scripted camera path gives the identical request log through `FieldSource` and `SteppedSource` | a backend that reorders |
| Stand-in | Bitwise repeatable; distinct per address | address ignored |

Constants (margin, K, budget, debounce, hysteresis band, texel target) go through the ledger and `cargo xtask lint constants` as proposed calibrations. Level and motion tests use powers of two and ratios, no platform maths.

## 6. Plan text to change

- `PLAN.md` vertical-slice paragraph: drop "level 0", `MAX_TILES`, "blank until the quadtree" and "Not built"; the plain-LRU line gains pins and ancestors.
- Task text: TASK-M5-03/04 (signed levels, level from pixels), M5-09, M5-14 (job ids, poll seam), M5-15, M5-26 (draw list), M5-25, M6-11/12 (planner inputs); M5-13 marked built; M8-56 splits (reuse: canonical map; spine: roots and neighbours).
- `ONE_MARCH_PLAN.md` §2 "one scheduler": name the seam, say the spine goes first. `REUSE_PLAN.md` step 4 pins: use the spine's.

## 7. Risks and open questions

1. **Compositor cost.** A draw per tile with a view pool is untested; spike it in PR 3. Fallback: `assemble` with ancestor texels filled in, which costs record memory at the old `max_samples` cap.
2. **Zoom about the cursor** needs a new edit class; check `Class::Zoom` before PR 4.
3. **Deep zoom.** `i32` cells stop at level about 30; deeper is the deep-zoom plan's.
4. **Coarse levels and repeats**, above.
5. **Overlay pass not yet merged** (#269): PR 6 waits on it; the egui overlay carries PRs 1 to 4.
6. **Stand-in drift.** Its timing may flatter the scheduler; PR 5 reruns the tests with the real source.
7. The commit trailer follows the session's attribution line.
