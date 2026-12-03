# TASK-M2-64 — Consolidating the chart path: one leaf per operation through REQ-CHART-060's stop, the merged GUI routes made thin adapters (R-894, R-916, R-919 F1 (a))

- **Milestone:** M2
- **Depends on:** TASK-M2-61, TASK-M2-62, TASK-M2-63, TASK-M2-38
- **Reviewers:** code, qa, physics, gui
- **Pitfalls:** none
- **Size:** ~700 lines, the tests included

## Goal
R-894: right after stage 1 and before stage 2, the chart-path leaves collapse to one per operation: one pan, one zoom, one tilt per R-474 map (each in its `X = Y` and `X ≠ Y` forms), one slice, one lock, each cut kind once, every navigation edit passing through REQ-CHART-060's stop before it is recorded. By R-919 (F1 (a)), the merged GUI routes (keys, panel, compass step, compass drag) become thin input adapters onto these leaves here, with no new UI; the same-frame slips D19 and D23 stay TASK-M8-129's.

## References
- `docs/gui/principia_render_gui_spec.md` § "G2. Explore — the everyday view (`01_main.png`)"
- `docs/gui/principia_render_gui_spec.md` § "The compass: look and views"
- `docs/contracts/principia_gui_state_contract.md` § "2. The editable state is the entire coupling surface"
- `docs/design/principia_chart_composition.md` § "15. Plan"
- `docs/design/principia_chart_space_model.md` § "3. The existing operations are paths of named families"

## Deliverables
- One leaf per operation in `crates/engine`'s chart-path module; a pair measuring bitwise-equal under D2's criterion merged with no bit change.
- Routes differing only in rounding resolved to one canonical formula, the bit change deliberate and documented, with a conversion test; a difference that isn't rounding not merged but brought back to the owner.
- Every navigation edit through REQ-CHART-060's stop in the leaf, the history holding the clamped value.
- The merged GUI routes in `crates/gui` as thin input adapters feeding the same leaf, holding no formula (R-919, F1 (a)); the dispatch classes in `crates/gui/src/dispatch.rs` and the path in `chart_space`.

## Acceptance tests
- `cargo test -p engine --test chart_path_consolidate -- path_merge_bitwise path_canonical_conversion path_pin_kept path_control_` and `cargo test -p gui --test chart_path_consolidate -- path_merge_bitwise path_canonical_conversion path_adapter_same_leaf path_pin_kept path_control_` — merged pairs bitwise; each changed case listed old against new with its largest difference in ulps, within the count derived from the two formulas, and, farther than the stated δ from the binary-collision landmarks (ulp/δ ≤ ε_phys), decoding to the same system within ε_phys; each adapter's output equals its leaf's constructor's bitwise; controls: a reordered operation fails, an adapter holding a formula fails; plus review: the merged-away leaf names gone by a word-bounded git grep.
- `cargo test -p engine nav_stop_edit_path` — on (L_z, E) under linear, a pan past the feasible edge through the leaf: the recorded after equals the clamped z₀ bit for bit, the stop's reason names layer 2 and the constraint; a drag past the clamp emits nothing new and back inside emits the value; controls: the requested value recorded, a stop applied after the edit is recorded, each fail.

## Notes
- Split from TASK-M8-129 by R-916 (9 Nov 2026), its adapters added by R-919 (F1 (a)), so gui reviews it. TASK-M8-129 keeps D19, D23 and REQ-GUI-431. The engine half of REQ-GUI-243 (the stop in the edit path) is REQ-CHART-168.
- The outcome-class arm of the conversion test needs integrated outcomes: M2 checks the decoded state within `ε_phys`, and TASK-M3-67 checks the class.
- A difference that isn't rounding is not merged and not patched around: stop and bring it back (R-864 item 4).
- **Build order:** between stages 1 and 2; TASK-M2-65 depends on it.
- *11 Nov 2026 (the re-plan's § A.1, CHANGE; entered by the re-plan's addition, `plan/charts/m2-chart-replan-addition.md` § F.4):* the end state is window edits (move `c`, scale `Q`, rotate `Q` per R-474 map, cut, rebase, lock, re-solve, set `s`); `engine::nav::directions`' "morph" is renamed a tilt (R-925 item 4; applied per R-369: naming). The lines above stand as written until this task's file is rewritten under those rulings; where they differ, the rulings bind.
