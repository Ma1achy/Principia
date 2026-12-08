# The tile spine (plan only, no code)

Rule: one implementation of quadtree, scheduler, cache and compositor, native and browser, built first with a stand-in compute; the real march plugs into the same seam.

## 1. What exists (main `7f7e58e`)

| Piece | Where | State |
|---|---|---|
| Address, rectangle, texel maps, `ViewMap` | `engine/src/tile.rs:34-262` | Built; `level: u32`, no parent or children. |
| Fixed-level grid, centre-first order, `missing`, `assemble` | `tile/grid.rs:44-246` | One level (`GRID_LEVEL = 0`), `MAX_TILES = 25`, one lattice. |
| Cache | `tile/cache.rs:94-281` | Whole tiles, plain LRU; no pins or ancestors. |
| Anchor, want, schedule, settle, show_tiles, deliver | `gui/src/side.rs:401-643` | All in `RealSide`; one job in flight (`pending`, :281); cancel per field key, no job ids. |
| Browser path | `real/stepped.rs:30-120`, `progress.rs:21-119` | Hard-codes `Progress`/`Marcher`; `side.rs` branches on `stepped`/`service` in three functions. |
| Overlay | `explore/tile_overlay.rs`; toggle `ov_tile_bounds` (`overlays_menu.rs:26`) | Drawn with egui, not the overlay pass. Boundary lines are a stain Post node (`EDGE_LINE`). |
| Canvas | `real/mod.rs:448-700` | One payload, one lattice. |

Open PRs: #275 (`TileKey::on(tier)`; nothing depended on; its tier is the march plan's dispatch id). #279 (square field) makes the level choice one number. Pan and zoom are already pure view edits on an anchor (TASK-M5-13 built); wheel zoom is about the centre (`navigate.rs:140`).

## 2. Target shape and owners

Spine code is pure `engine::tile`: time and pointer are inputs, never read. `RealSide` shrinks to camera in, draw list out.

| Type | Owner | Notes |
|---|---|---|
| `QuadAddress` (level `i32`; negative levels are 2^k roots wide), `parent`, `children`, `ancestors`, `level_for(texel_px)` | Spine | Roots past the square (TASK-M8-56) are the signed level-0 lattice. Zoom-out coarsens, so `MAX_TILES` goes. |
| `Cover` (visible set plus margin at a level) | Spine | Replaces `Grid::covering`. |
| `Camera { view, pointer, scale_ratio, moving }` | Spine type, GUI fills it | Pointer (`None` outside the view) from egui hover through `pixel_to_view`; velocity as ratios per frame, no logarithms. |
| `Planner::plan(camera, settings, cache, in_flight) -> Plan { submit, cancel }`; `Priority` (`P_tile`) and `Foveation { on, w_f }` | Spine | Priority is the contract's Part 6 formula (below). Not "scheduler": `FieldService` drives a field. |
| `trait TileSource { submit(request) -> JobId; poll(budget) -> deliveries; cancel(job) }` | Spine | Clock-free, several jobs in flight; budget in work units. |
| `StandIn` | Spine | Test and debug source. |
| `Field<D: Dispatch>` and its `TileSource` adapter | March plan | Implements the seam. |
| `TileKey { sim, address, n, dispatch }` | Spine owns the struct | March adds `dispatch` (replacing #275's tier); reuse canonicalises `address` in `TileKey::new`. |
| `TileCache` + `pin`/`unpin`, `nearest_ancestor`, cost | Spine | Reuse's drafted `pin` is dropped; reuse calls this one. |
| `Repeats::image` | Reuse | Canonical addresses in front of the cache. |
| `DrawList` (layers: body, rect in view, stale flag) | Spine | Pure. |
| Compositor draws, blur | GUI (`real/compositor.rs`) | One for both backends. |

**Priority and foveation (TASK-M6-11).** `P_tile = w_v·P_visible + w_z·P_zoom + w_c·P_complexity + w_f·P_focus`, defaults 10/2/3/1, never ad hoc distance. `P_focus` centres on the pointer while in view, else the viewport centre; a quad ranks on its visible part. Decay law, to write into Part 6 (`r_f` a calibration): `P_focus = 1 / (1 + (d/r_f)²)`, `d` the centre's distance from the focus in view widths.

Foveation is an option in the Run window's quality settings (on/off, `w_f`; labels and values only). On: tiles under the pointer go first and refine to the screen's level `L`; the periphery drops one level per ring of `r_f` beyond it, to `L−2` at most, while the budget is short, and completes to `L` once the pointer rests for the debounce. Off: focus is the viewport centre. The pointer is one attention signal for refining, Listen and hover; the planner only reads `Camera.pointer`.

Seam answers to reuse: the pole's level-1 entry comes from `children`; the anchor hook is a `normalise(plane)` step in a spine `Anchor` type (today `anchored`, `side.rs:401`). Caveat for reuse: canonical images exist only at levels at or finer than the period's.

## 3. The stand-in compute

`StandIn` is a `TileSource`. A request completes after `base + hash(address) % spread` polls, counted not timed: deterministic, no thread, works in wasm. The body is an ordinary `Body::Outcomes` N×N: class from integer hashing of `(level, i, j)` plus a texel checker, so level and address show as colour, through the real payload, stain, palette and cache.

Selected by a Run window switch and `--stand-in`. Until the march lands, `FieldSource` and `SteppedSource` adapt today's backends (in flight 1) behind `TileSource`; then `Field<D>` replaces both and `Stepped` goes.

## 4. Order of PRs (the app visibly better after each; screenshots of the real app)

1. **Addresses and level choice** (TASK-M5-03, M5-04, M8-56 roots). `children`/`parent`, `Cover`, level from screen texel density with hysteresis Zoom now refines on the real field.
2. **Seam, stand-in and planner** (TASK-M5-14, M6-11, M6-12, M5-24). `TileSource`, `StandIn`, `Planner` (visible plus margin, `P_tile`, foveation and its Run window controls, in-flight limit, cancel by job, frame budget), replacing `schedule`/`settle`/`deliver`/`pending`. Overlay shows queue rank, in-flight and cancelled tiles.
3. **Cache and compositor** (TASK-M5-09, M5-15, M5-26). Pins, ancestor fallback, cost-weighted eviction, `DrawList`. Ancestors are drawn as layers through `rect_placement`, clipped to missing children, never copied into child records; the canvas keeps a bounded view pool.
4. **Motion** (TASK-M5-25). Camera velocity, prefetch along the pan and zoom direction, coarse cover while moving, refine after a debounce, stale backdrop with blur. Zoom, a separate item: wheel and trackpad pinch zoom about the cursor (new edit); keyboard keys and the zoom buttons zoom about the view's centre, never the cursor.
5. **The real march** (March PR 3). `Field<D>` becomes the `TileSource`; adapters go (TASK-M5-21's live set belongs to that plan).
6. **Overlays on the overlay pass** (after #269). Tile debug views (bounds, texel grid, address, level, queue rank, in-flight, cancelled, cache state) are toggles in a Debug group of the one Overlays menu, drawn by the overlay pass from `Plan` and `DrawList`, never stain nodes; the egui drawing goes. The same PR removes the "Boundary lines" Post node (`EDGE_LINE`, `edge_line.wgsl`), its toggle taking its place in that menu. PRs 1 to 4 keep the egui overlay.

Spine first, so the march plan's `side.rs` rewrite lands on the seam.

## 5. Tests (planner and cache in `engine/src/tile/tests.rs`, zoom in the gui's existing navigation tests; each with a `negative_control!`; criteria fixed before any run)

| Property | Pass criterion | Control that must fail |
|---|---|---|
| Address algebra | `parent(children(a)[k]) == a` and the children's rectangles tile the parent bit for bit, levels −4..24 | child index off by one |
| Level choice | Texel spans 0.75 to 2.5 px at every step of a ±8 octave sweep; 0 level changes under ±1/16 octave jitter | no hysteresis (flaps) |
| Never blank | 600-frame 8-octave zoom, delay 10 to 40 polls, in flight 4: from the first delivery every frame's layers cover the view exactly | no ancestor fallback |
| Pan prefetch | Pan of 1 tile per 20 frames, delay at most 15 polls: at least 90% of entering tiles cached or in flight beforehand | symmetric margin |
| Stale cancel | After a jump, every job outside visible plus margin is cancelled in that plan; 0 painted after cancel | no cancel |
| Foveation on | Pointer at a corner: the first 4 submissions and the finest level are under it; at rest after the debounce the cover reaches `L` | priority by index |
| Foveation off | Same camera: first 4 under the view centre | pointer used anyway |
| Pointer leaves | Pointer `None`: centre within one plan | stale pointer kept |
| `P_tile` | Ranks equal the 10/2/3/1 formula's; `w_f = 0` removes the pointer's effect | weights ignored |
| Wheel zoom | The plane point under the cursor moves less than 1e-9 view widths over 10 octaves | zoom about the centre |
| Key and button zoom | The view centre stays fixed whatever the pointer's place | zoom about the cursor |
| Cache hit on return | Pan away and back: 0 submissions | cache off |
| Pins | Tiny budget: pinned baseline and ancestors survive 1000 inserts | unpinned |
| In-flight and budget | Over 1000 seeded random camera paths: in flight at most K, submits per plan at most the budget | limit ignored |
| Motion regime | Moving: no request finer than one level below the cover; full cover within debounce + 40 polls of stopping | no debounce |
| One implementation | Scripted camera path: identical request log through `FieldSource` and `SteppedSource` | a backend that reorders |

Constants (margin, K, budget, debounce, hysteresis, texel target, `r_f`) go through the ledger as proposed calibrations.

## 6. Plan text to change

- `PLAN.md` vertical-slice paragraph: drop "level 0", `MAX_TILES`, "blank until the quadtree" and "Not built"; the plain-LRU line gains pins and ancestors.
- `principia_scheduler_contract.md` Part 6: `P_focus` decay law and the foveation option. Task text: TASK-M5-03/04, M5-09, M5-14, M5-15, M5-25, M5-26, M6-11/12 as above; M5-13 marked built; M8-56 splits (reuse: canonical map; spine: roots, neighbours).
- `ONE_MARCH_PLAN.md` §2: name the seam, spine first. `REUSE_PLAN.md` step 4: use the spine's pins.

## 7. Risks and open questions

1. **Compositor cost:** a draw per tile is untested; spike in PR 3. Fallback: `assemble` with ancestor texels filled in, costing record memory.
2. Wheel zoom needs a new edit class; check `Class::Zoom` and the bound keys before PR 4. Foveation default (on, `w_f = 1`) is my pick.
3. **Stand-in drift:** PR 5 reruns the tests with the real source.

