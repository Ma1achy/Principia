# TASK-M6-21 — The event-driven precision warning: DECODE_SWITCHOVER and AT_F32_FLOOR in the snapshot

- **Milestone:** M6
- **Depends on:** TASK-M6-08, TASK-M6-26
- **Reviewers:** code, qa, gui, physics, perf
- **Pitfalls:** none
- **Size:** ~340 lines

## Goal
The snapshot carries, GUI-sized, whether `DECODE_SWITCHOVER` has fired on visible quads and whether `AT_F32_FLOOR` has been hit, and the Explore view's precision warning is raised by those events — never by fixed depth thresholds.

## References
- `docs/contracts/principia_gui_state_contract.md` § "2. The editable state is the entire coupling surface"
- `docs/contracts/principia_scheduler_contract.md` § "Part 4 — Terminal vs refinable, tied to the two floors"
- `docs/design/principia_deep_zoom.md` § "2. Linearised decoder — IC precision"
- `docs/gui/principia_render_gui_spec.md` § "G2. Explore — the everyday view (`01_main.png`)"
- `docs/gui/design/GUI_DESIGN_NOTES.md` § "01 Explore — the everyday view"
- `docs/design/principia_deep_zoom.md` § "4. Sliding depth bound"

## Deliverables
- `crates/engine/src/contract/snapshot.rs`: two event fields fed from TASK-M6-08's event stream, filtered to visible quads.
- `crates/gui`: the depth readout's precision warning bound to those fields.
- `crates/engine/src/deep/saturation.rs` (new): the per-direction saturation test. TASK-M6-08's collapse comparison in `crates/engine/src/deep/switchover.rs` is extended to record, per in-plane direction, which adjacent pairs collapsed and whether each pair's f64 sample points are distinct; `saturation.rs` reads the quad's f64 `J_D` (`crates/engine/src/deep/linearise.rs`, TASK-M5-04 and TASK-M6-07, the same `J_D` the linear uniform carries) and classifies the quad saturated iff it has at least one collapsed pair and every collapsed pair lies along a direction whose `J_D` column is 0 with its points distinct, so an `ℓ_switch` switchover with no collapsed pair is never saturated. The result travels as a `saturated` bit on the quad's `DECODE_SWITCHOVER` and `AT_F32_FLOOR` events, and `snapshot.rs`'s two fields count only events without it, so the events, the ladder and the cache facts are unchanged.
- The per-pair collapse record is a CPU-side by-product of TASK-M6-08's existing comparison: a few bits per direction (whether some pair along `k` collapsed, and the f64 distinctness per collapsed index along `k`, `N − 1` checks per direction), with no GPU output or readback beyond TASK-M6-07's and TASK-M6-08's, made off the main thread (`principia_caching_contract.md` Part 6).

## Acceptance tests
- `cargo test -p engine snapshot_precision_events` — snapshot fields for both events exist and flip when the scheduler reports the event on a visible quad.
- `cargo test -p engine precision_warning_event_driven` — zoom a visible region through the switchover and to the linear floor; the warning event is raised exactly at each event and not at any fixed depth when the events do not fire (e.g. early switchover at shallow depth with tiny q); (a) `z₀ = 10⁴·d` set by SetField on the latent chart at home zoom (default links, `E* = None`) raises no warning while the events fire, and a never-suppressing executor fails; (b) at `z₀ = 10⁴·ê_k` a band quad collapsed along `ê_k` only raises none and a quad also collapsed along the other axis at the genuine floor still warns, an all-columns executor and an any-pair executor each failing; (c) an unsaturated linear-floor quad with bitwise-identical adjacent f64 decodes and `J_D ≠ 0` still warns, the identical-decodes executor failing; (d) an unsaturated linear-floor quad whose f64 sample points coincide, `J_D` reading 0, still warns, an executor without the distinct-points clause failing; (e) an ℓ_switch switchover with no collapsed pair at an unsaturated centre still warns, its precondition asserting no pair collapsed, an executor that treats an empty collapse record as saturated failing; each arm asserts its precondition, (b) to (e) on synthetic quad facts.

## Notes
- The Manifold view's depth readout and its precision warning are built on the mock engine by TASK-M6-26, on which this task depends; this task binds the warning to the real engine's event fields.
- A saturation collapse, f64 `J_D`'s columns along the view's plane 0 at a quad whose f64 sample points are distinct, raises no precision warning; the genuine floor still does (deep_zoom §4). The saturation test needs f64 `J_D` at the quad, which the switchover computes (deep_zoom §2 a).
- The saturation test is per direction (the bands along the axes covered), the genuine floor is two cases whose controls can fail, the saturated view is set by SetField, and the classification's file and route to the snapshot are named (the `saturation.rs` deliverable).
- The quad is saturated only if it has at least one collapsed pair, so an `ℓ_switch` switchover with none still warns (arm (e)).
- An equal pair at distinct f64 sample points is saturation only under the slope condition `|J_dual,k|·h < ½ ulp_f64(x_k)` for every component (`h` is deep_zoom §2's step; no central difference); a pair placed symmetrically about a flagged fold is excluded; and a switch at `ℓ_switch` with no collapse raises no warning (arm (e) inverted). The measurement runs here: arms (a) to (f), the fold pairs listed apart, its control on arm (f).
- On a tier-3 map, with no dual or implicit slope, an equal pair at distinct f64 sample points is the f64 floor and warns, never silenced, and no central difference is taken. This task writes its tier-3 arm's criterion before its run, physics-reviewed: a saturated tier-3 field and one at the f64 floor; it reports how many saturated tier-3 pairs warn.
