# TASK-M2-61 — The chart-path object, with pan, zoom, tilt, slice, lock, chart switch and Save view as chart as paths of its named families

- **Milestone:** M2
- **Depends on:** TASK-M2-58, TASK-M2-14, TASK-M2-22, TASK-M2-23, TASK-M2-40, TASK-M2-52, TASK-M2-38, TASK-M2-39, TASK-M2-56, TASK-M2-60, TASK-M2-57, TASK-M2-93
- **Reviewers:** code, qa, physics
- **Pitfalls:** none
- **Size:** ~600 lines

## Goal
One chart-path object in `engine`, a view a point in chart space and every edit a path through it, and pan, zoom,
tilt, slice, lock, chart switch and Save view as chart as its named families, before any new capability.

## References
- `docs/design/principia_chart_space_model.md` § "3. The existing operations are paths of named families"
- `docs/design/principia_chart_composition.md` § "17.2 The mechanism"
- `docs/design/principia_chart_composition.md` § "17.3 The constraint: bitwise through the mechanism"
- `docs/design/principia_chart_composition.md` § "17.4 `s = 0` and `s = 1`"
- `docs/contracts/principia_chart_decoder_contract.md` § "The lock (projective microscope)"
- `docs/contracts/principia_export_animation_contract.md` § "Part 3 — The keyframe system (retained)"

## Deliverables
- **First, the type sketch** of the core types (Chart, Path and its families, Lock and anchor, Axis and primitive,
  PairMap, Hold) as one module, with a one-page rationale, in a design note under `docs/design/` named in the PR, on the
  PR's first commit; reviewed there by the physics and code reviewers against the chart-space model, then shown to the
  owner for approval before implementation.
- After the sketch is approved: the module in `crates/engine/src/`, and `engine/nav`, `engine/lock.rs` and
  `engine/chart_authoring` restructured to fit it; pan, zoom, tilt, slice, lock, chart switch and Save view as chart
  each a constructor of the object, a path of a named family.
- **Stage 1's fence ("before any new capability").** The sketch designs every core type; the module implements only
  what these operations use. Composed Axis and primitive and PairMap (stage 3's), Hold (TASK-M8-118's, unplaced) and
  any family beyond these operations are sketched only, and carry no new behaviour until their stage's task.
- Chart maps and decode stay in `kernel`: nothing here changes a kernel bit.

## Acceptance tests
- Review: the type sketch and its one-page rationale approved by the physics and code reviewers, then approved by the
  owner, before any implementation commit: no commit on the branch touches `crates/` before it.
- Review: no special case an if-branch outside a named family; no family, pair map or hold beyond these operations given behaviour.
- `cargo test -p engine -- path_tilt_bitwise path_zoom_bitwise path_lock_bitwise path_save_view_bitwise path_keyframe_bitwise path_ends_bitwise path_record_round_trip` — controls: the general geodesic in tilt's place, a triple in a zoom's key, an end through the blend, s at f32.
- `cargo test -p engine -- path_easing_timing_only path_concat_join` — re-timing a segment changes when frames are shown and no frame's content, bitwise; two eased segments concatenate with the join at the shared end; a saved path and an export read the same timing as the live morph; controls: an easing applied to a frame's content fails, a second easing beside the segment's fails.
- Review: the tie of the default path's shape block at antipodal ends, `n̂_B = −n̂_A`, defined in design § 17.2 and the
  export contract Part 3's "The great circle's tie": the threshold at which two shapes count as
  antipodal, the side the tie itself falls on, and the great circle taken there, each a pure function of the pixel,
  those pixels a declared seam; approved by the physics reviewer before merge.
- Review: each edit that jumps the view under a lock (Home, the resets, presets, steers, capture) labelled as a cut, and the PR stating its non-conformance with the lock's sliding-anchor rule until stage 2's sliding anchor.

## Notes
- **Build order:** stage 1, the path object, before any new capability. Stage 2, TASK-M2-65, depends on this task and
  merges only with its tests green.
- **Routes covered.** Every route of the seven operations on `main` when this task starts goes through the object, the
  PR naming each: at least `engine/nav`'s `pan`, `zoom`, `slice`, `tilt` and `tilt_pair`, `engine/lock.rs`'s lock, and
  the chart switch's route. Save view as chart on curved views is built through the object by TASK-M2-63.
- If an operation seems to need a special case outside a named family, stop and bring it back: never patch around it.
- TASK-M2-38, TASK-M2-39, TASK-M2-56, TASK-M2-60, TASK-M2-57 (periodic `β`) and TASK-M2-93 (the seed conversion) merge
  before this task starts. The type sketch is approved when this task brings it, starting from type-sketch v10; the
  owner sees it then.
- Easing and the path curve are a field of each path segment, built here with the path object, Theorems 4 and 5 stated
  and tested. TASK-M8-129, the consolidation, follows this task and TASK-M8-125, before stage 2. Stage 1 closes when
  this task and TASK-M8-125 merge with their tests green.
- The core types are map, window `(c, Q)`, blend and lock; the type sketch is revised from v10 and taken to the owner.
  Its record already stores both ends whole, so a saved mid frame gains nothing here. **A review point:** its path
  type must not assume the default path; another path is allowed, not built now and not designed out.
- The type sketch states the window's `c` in f64, relative to the plane anchor, and `Q` in f64.
- The antipodal great-circle tie is defined by this task, written into design § 17.2 and the export contract Part 3
  under physics review, nothing chosen until then; TASK-M2-81 lowers the great circle and its seam flag.
