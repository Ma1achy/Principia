# TASK-M8-07 — Lock, compass and time controls: the reticle, the pin, the nav cube and the scrubber (08_lock.png, 01_main.png)

- **Milestone:** M8
- **Depends on:** TASK-M8-06, TASK-M6-26, TASK-M6-27, TASK-M2-23, TASK-M2-64
- **Reviewers:** code, gui
- **Pitfalls:** PIT-1.7
- **Size:** ~450 lines

## Goal
Locking (K or right-click → lock here) leaves the view where it is, draws the gold reticle at the pin and the compass's gold pin, offers centre on pin, and shows the "● locked at z_locked" badge with unlock and open in Inspector. The compass sits bottom left, shows the slice plane inside the chart in a fixed view with no orbit, switches between slicing and tilting by its Tilt and Slice buttons and by itself, the slider touched, tilts when dragged in tilt mode and moves the slice along the plane's normal when dragged in slice mode, and reads out the angles. The time controls offer play, step, a scrubber and speed; scrubbing back sets the playhead and re-integrates progressively with a visible "refining · N%", never replaying stored frames.

## References
- `docs/gui/design/GUI_DESIGN_NOTES.md` § "08 Lock — the reticle and the pin"
- `docs/gui/principia_render_gui_spec.md` § "G2. Explore — the everyday view (`01_main.png`)"
- `docs/gui/design/GUI_DESIGN_NOTES.md` § "01 Explore — the everyday view"
- `docs/gui/principia_render_gui_spec.md` § "G14. Settled by the notes (record)"
- `docs/gui/principia_render_gui_spec.md` § "G4. Lock — the reticle and the pin (`08_lock.png`)"
- `docs/contracts/principia_export_animation_contract.md` § "Part 1 — Playback is the temporal mechanism"

## Deliverables
- `crates/gui/src/explore/lock.rs`, extending the track's badge and reticle (TASK-M6-26) on the mock engine's lock — badge, unlock, open-in-Inspector (opens the window id of TASK-M8-14), reticle mark on the figure.
- `crates/gui/src/explore/compass.rs`, extending the track's compass (TASK-M6-26) — the nav cube; mode set by the Tilt and Slice buttons and following the last-touched slider group; no orbit.
- `crates/gui/src/explore/time.rs`, extending the track's Time (TASK-M6-27) — transport in ViewUI; per-frame playhead write marked no-history; scrub = one coalesced entry; progress from the snapshot.
- Screenshot cases `08_lock/locked`, `01_main/compass_slice`, `01_main/compass_tilt`.

## Acceptance tests
- `cargo xtask screenshot 08_lock` — screenshot against 08_lock.png after K over a point.
- `cargo run -p gui --features mock`, `cargo test -p engine conformance` and `cargo test -p gui conformance` — the app launches on the mock and the conformance suite passes on both engines, every contract field this task adds among its cases (closed by TASK-M6-24, re-run here).

## Notes
- TASK-M6-26 builds the lock badge, the gold reticle, the compass and the lock's re-basing on the mock engine, and TASK-M6-27 builds Time; this task depends on both and builds the badge and reticle on the mock engine's lock. Wiring them to the real engine's lock and re-running the compass acceptance there are TASK-M8-90's, as are the scrubber's re-integration from 0 (a scrub re-integrating, with its progress percentage) and its acceptance line.
- The compass has no orbit, has Tilt and Slice buttons beside its switch by the slider touched, and in slice mode a drag moves the slice along the plane's normal. TASK-M6-31 builds it on the mock, and this task reaches it through TASK-M6-27; this task builds the slice-mode drag on the mock, and its `SetField` on `z₀` on the real engine is TASK-M8-90's.
- This task is built on the mock engine, on spare agent slots, never holding up the physics chain, and merges once its reviews pass and CI is green without waiting for the gates of M3 to M6. A control that needs a contract field adds it as the corpus names it, with the conformance suite re-run on both engines. TASK-M8-90 wires it to the real engine, re-running every acceptance line here on the real engine with the conformance suite on both. The PR description has a "What to try" section: the clicks and keys that show what changed, on `cargo run -p gui --features mock`.
- TASK-M2-23 (merged) is named in Depends on so the requirements it closes stay reachable.
- Locking must not move the view: the gold reticle marks the pin where the clicked pixel is, and the lock badge offers centre on pin beside unlock and open in Inspector (render_gui_spec § G4). TASK-M8-125 builds the real lock's construction. The screenshot against 08_lock.png reads the reticle at the pin, not the centre (the artboards are illustrative).
