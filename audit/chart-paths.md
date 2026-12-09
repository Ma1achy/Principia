# Audit: chart paths (views, paths, morphing, GUI adapters)

Reviewed `main` at 9c46c9c. Read-only: no code changed, nothing run on the GPU. Evidence is by reading and grep (every
"no caller" claim is a grep over `crates/` excluding `tests/` and `tests.rs`, so a caller in a test does not count as
product use). Nothing here was measured by running code; where a bit-for-bit claim would need a run, the finding says so.

Slice: `crates/engine/src/path/*` (9,337 lines), `lock.rs`, `chart_record.rs`, `blend_place.rs`,
`points_of_interest.rs`, `time_coordinate.rs`, the chart part of `contract/sim_config.rs`, and the GUI adapters
(`gui/src/dispatch.rs`, `explore/manifold_view/*`, `explore/lock.rs`, `explore/time.rs`, `explore/compass.rs`'s slice).
Engine test layout is already one binary (`cpu`, plus five special ones; 138 files are its modules): nothing to report there.

Severity: **B** blocking-quality, **S** should-fix, **N** nit.

## Summary

1. The path system is a strong, well-tested engine library that the app barely uses. The real app reaches nine of about
   thirty-five `Segment` constructors, and only on the plain latent plane (pan, zoom, control, tilt, lock, centre on pin,
   unlock, rebase, save). Roughly 4,700 of the 9,300 lines in `path/` (anchor, blend, align, retime, flags, plan, chain,
   curved, plane, timing) have no caller outside tests. Chart switch, kernel-map views, curved saves, blends and locked
   morphs are reachable only from tests. That is the plan's gap (TASK-M8-107, M8-125, M8-48), not hidden dead code, but
   the plan text says "pan, zoom, tilt, save, compose, lock and blend work on every chart alike", and today that is
   false in the app.
2. The same decision is made in several places: which chart is active (three representations), what a saved chart is
   (three), the latent basis from angles (three), the pixel to latent-point formula (four), the pin (two homes).
3. Investigation scaffolding from refuted hypotheses is compiled into production source under `controls`
   (`anchor::probe`), and one GUI test pins a known defect as "not merged".
4. Real tolerances sit inline in function bodies, which `lint constants` does not read, so they bypass the register.

## Findings

### Duplicates

**D1 (S) The latent basis from angles is built three times.** `gui/src/explore/manifold_view/mod.rs:726-746`
(`View::basis`, its own `exact::sin_cos` + `add` for Lean), `engine/src/path/tilt.rs:455` (`latent_basis`, via
`Real::sine_cosine` and `TiltSpec::columns`), and `contract/sim_config.rs:222` (`SliceFrame::latent_basis`, a wrapper).
`View::basis` calls the engine only for Tip as sheet and keeps its own arithmetic for Lean "bit for bit as before"; the
engine's doc even says it does "as the GUI's `View::basis` does" (`tilt.rs:23`). There is no old output to keep, so the
GUI's Lean branch should go and `View::basis` should call `latent_basis` always. Whether the two Lean routes agree to the
bit is unmeasured (different trig entry points: `exact::` against `Real::`); the fix PR measures it first and the pass
criterion is "equal bits on the existing tilt grids", else the engine's is the truth. Smallest fix: delete the GUI branch
(-15 lines) and let the bitwise test in `tests/curved_view.rs`/`path_bitwise.rs` decide. Belongs with TASK-M8-129.

**D2 (S) The latent chart's pixel formula `z₀ + (2s−1)q₁ + (2t−1)q₂` has four implementations.**
`engine/src/lock.rs:79` (`point`, the kernel's own `Φ`, the one the decode reads), `gui/.../manifold_view/mod.rs:1038`
(`point`, its own `add`, whose docs claim chart_decoder_contract Part 3), `time_coordinate.rs:189` and `:348` (own copy
with a `σ/2` factor), and `gui/src/mock/quads.rs:61`. The `kernel::chart::Latent { z0, q1, q2 }` literal built from a
`Plane` is written eight times (`lock.rs:70`, `:168`, `path/blend.rs:97`, `path/mod.rs:1739`, `path/stop.rs:149`,
`embed_payload.rs:58`, `field.rs:278`, `chart_authoring/composed.rs:332`). The GUI also has its own inverse
(`manifold_view/mod.rs:1049` `chart_coords`, `:1019` `in_plane`) and the engine's `nav` has others. Smallest fix: one
`impl From<&Plane> for kernel::chart::Latent<f64>` and one `Plane::point(s,t)`; the GUI calls `engine::lock::point`
(already public). About -60 lines. Test: existing `lock` tests plus one that the GUI's `chart_coords(point(p,s,t))`
round-trips on the engine's `point` (control: a plane with `q₂` scaled by 2 in one copy fails it).

**D3 (S) Three representations of "which chart is active".** `path::View.map: Map` (a registry index by value,
`path/mod.rs:149`, `:234`), the GUI's `Charts` marker for saved charts (`manifold_view/saved.rs:267`, "held in the GUI,
marked by the history's depth"), and, in open PR #302, a new `SimConfig.chart.id: ChartId`. `SimConfig` still has no chart
id on main (`sim_config.rs:55-61`; `chart_record.rs:2` says so), so the sim key does not change when the view's `Map`
does, and a kernel-map view cannot exist in the app. Decision needed before any of M8-107/125 land: make `ChartId` (or
`Map`) the one identity, held in `SimConfig`, with `path::View` reading it, not carrying a second copy. Belongs with #302
(TASK-M2-68/75) and TASK-M2-61's "chart switch on every chart".

**D4 (S) Three representations of a saved chart.** The engine's `path::saved::Saved` (25-word bit-exact layout,
`saved.rs:1-50`), the engine's `chart_record` text (`chart_record.rs:10`, JSON with hex bits), and the GUI's
`SavedChart` settings JSON (`manifold_view/saved.rs:52`, `to_json`/`from_json` at `:178`/`:195`: plane, frame, parent
name, angles, decimal floats). The GUI one is the only one the app writes. `dispatch::save_view` (`dispatch.rs:157`)
calls the engine's `Segment::save_view` and then unpacks its words into a `Plane`, throwing the engine's value away.
Pick one: the settings file stores `chart_record`'s text, `SavedChart` becomes `{name, pin, record}`. Needed before
curved saves reach the GUI (TASK-M8-48). Also `ChartRecord` itself (426 lines, `chart_record.rs`; `view_state::export_chart`,
`embed_payload::payload_for`) has no non-test caller: the app's save and open view go nowhere near it (grep: only
`prin` calls `embed_payload::decoder_record`).

**D5 (N) Vector helpers repeated.** `dot`/`norm`/`add` over `Latent`: `nav/mod.rs:37-57` (the shared set),
`path/saved_tilt.rs:19-29`, `time_coordinate.rs:176`, `gui/.../manifold_view/mod.rs:368-378`, `windows/chart_builder.rs:201`
(`unit`). Make `nav`'s `pub` and delete the rest (-40 lines). Rounding order must match; the GUI copies feed
bit-compared edits, so keep the existing bitwise tests as the check.

**D6 (S) The compass's slice is a second slice.** `explore/compass.rs:1515` (`z₀ + a·n` along the drawn normal) against
`leaf::slice` (`z₀ + a·off_plane(n)`, `path/family.rs:46`). `dispatch.rs:16-21` records that the two differ by 1.6·10⁻³ on a
tilted plane, that "the drawn normal is not normal to the plane in 8D", and leaves it. That is a geometry defect in the
compass (the slice moves partly in-plane), carried as a comment. See T1 for the test that pins it. Smallest fix: make
`latent_normal` return the off-plane part (or send the leaf `off_plane`) and delete `compass::slice`'s own formula. Needs
a physics glance: it changes which direction the compass slice moves `z₀`.

**D7 (N) Central-difference slopes, three places.** `kernel::chart::lock_solve::central_difference` (shared),
`path/flags.rs:86` and `path/blend.rs:1027` (grid Gram factor, hand-rolled, one-sided at the edges), `path/align.rs`
(LM with its own step). The shared one is fine; the Gram ones are a different quantity. Leave, but note `blend_place.rs:5`
says it is "the stand-in the lock's re-solve uses too" (`anchor.rs:377`): two `Map` impls over blends doing one job
(`BlendMap` in `blend_place.rs:22-46` and `Placed` in `anchor.rs:365-378`). Merge when blends reach the app.

### Dead paths and unwired code

**P1 (S) `anchor::probe` is investigation scaffolding in production source.** `path/anchor.rs:59-165` defines a
`probe` module with ten switches (`target`, `block_hold`, `optimality`, `floor`, `offset`, `ceiling`, `restart_seed`,
`failed_is_end`, `five_point`, `polish_unscaled`, `placed_at_hold`), threaded through sixteen `#[cfg(feature = "controls")]`
sites (`anchor.rs:160, 392-418, 458-490, 596, 801, 878-889, 993, 1048-1057, 1316-1330, 1409`; `blend.rs:654, 698, 729, 895`;
`plane.rs:38, 161`). Two docs say outright that the hypothesis was refuted and "not taken" (`anchor.rs:103-105`: `five_point`;
`:92-93`: `offset`). Several restore removed behaviour "as main did" (`failed_is_end`, `placed_at_hold`, `block_hold`,
`polish_unscaled`), and `path_lock.rs:3525-3700` measures "the old target" and "main's slide" (`main_slide`). That is history
as live code: every switch defaults to the shipping behaviour, so the controls build runs the shipping path unless a test sets
one, but each site is a second implementation that a reader has to rule out. `five_point` (`:428-452`), `slide_frame` (`:490-510`) and the `offset`
branches are dead outside ignored measurements. Smallest fix: keep only switches a `negative_control!` needs to break a
property; delete the rest with their measurement tests (`path_lock_solve_floor`, the D1-D6 slide-stall diagnostics,
`burrau_end_logged`'s "main" arm) after recording their numbers in `docs/`/PR text. About -450 lines in `anchor.rs`,
-700 in `tests/path_lock.rs` (ignored measurement tests, run by `measurements`). Belongs with TASK-M2-65 follow-up.

**P2 (S) Product-unreachable engine surface.** No non-test caller exists for: `path::{chain, flags, plan, align, retime}`
(1,500 lines; `plan.rs:1-4` says "the export planner (a later task) prints these rows"), `Segment::{window_ease, turn,
plane_rotation, blend, locked_blend, locked_switch, on_ends, locked_slice, share, slice, raw_tilt, raw_tilt_pair,
lock_centred, centre_on_pin_chart, lock_on_chart (one non-test caller), lock_on_tilted, untilt, lock_on_chart_centred,
recentre, snap_back, cut, chart_switch, save_curved, save_view_curved, curved_tilt, latent_tilt, retimed, aligned,
aligned_fit}`; `leaf::{OnChart, OnCurved, snap_back, recentre, jump, slice, Emitted}`; `lock::{kernel_chart, curve_tilt}`;
`points_of_interest.rs` (324 lines), `time_coordinate.rs` (495), `blend_place.rs` (82), `chart_record.rs` (426). The plan
lists the wiring as TASK-M8-107, -113 to -115, -125, -126, so this is "built ahead of its GUI", but CLAUDE.md's rule is that
product comes first: until each has a GUI surface it is code with only a test as its customer. Do not delete; order the
wiring (see PR list) so the largest unwired blocks (anchor 1,438; blend 1,096) get a real-app surface next, and give each
unwired module a one-line header sentence naming the task that will call it.
`Segment::aligned_fit` has no caller at all, test or product (`mod.rs:956`); `with_timing` is test-only.

**P3 (N) `path/mod.rs` doc comments cite ids and decisions.** 28 id citations in `mod.rs` alone (55 across `path/`, 169 across
the GUI files of the slice, 35 in `sim_config.rs`), plus twenty "The plan is unclear here; chose..." decision-log comments
(`mod.rs:119-123, 163-167, 239-243`; `dispatch.rs:127-130`; `anchor.rs:448-454`; `manifold_view/saved.rs:9-12`;
`chart_record.rs:10`), including review numbers (`mod.rs:123`) and "today's"/"as before" history (13 in `path/`). CLAUDE.md's comment
rule says explain the code, not its history. Mechanical sweep, one PR; keep the "don't X: Y breaks" warnings (there are good ones in
`chain.rs`, `align.rs`, `retime.rs`).

**P4 (N) Stale references.** Engine `tests/chart_path_consolidate.rs:45` describes "the tilt's old route", which no longer
exists in `src`; `dispatch.rs:21` points at a gui test by a path that is right but a test name that records a defect (T1).

### Gaps against the plan and design

**G1 (B for the plan's claim, S as work) One chart system is not true in the app.** PLAN C2 headline and
`principia_chart_space_model.md` §3: every chart is a map seen through one view and one window, and the chart path edits
all of them. In the app: `dispatch::affine` (`dispatch.rs:131-155`) rebuilds a `SimConfig` from the plane alone with
`Window::SQUARE`, default links, default slice frame and the default horizon for every call, and only `stop::affine()` is
ever passed. So pan, zoom, tilt, lock never see a chart window, a chart's own stop, or a pin that is part of state. The
GUI's presets are six latent axis pairs (`manifold_view/mod.rs:58-60`, "placeholder content on the mock"). Fix is the plan's
TASK-M8-48 and -125; start with D3 so the leaves have a `Map` to read from state, then drop `affine()`.

**G2 (S) The pin lives outside the state store.** Engine: `View.pin` (`path/mod.rs:239`), explained as "so the sim key must
not move with a lock". GUI: `scratch.pinned: Option<Pinned>` (`dispatch.rs:99-125`), kept honest by comparing the snapshot's
plane and lock bit for bit, else re-derived from `z_locked` by the GUI's own inverse (`chart_coords`, `dispatch.rs:224-230`).
Undo and redo restore `SimConfig` alone, so the pin can silently change on undo (the code concedes this at
`dispatch.rs:34-38`). Two homes and a heuristic reconciler. Put the pin address (two numbers) in the lock group of the
state store (it is not a sim key: the lock group is already outside the field key; check `contract/store.rs` key list),
and delete `Pinned`. Belongs with TASK-M8-125.

**G3 (S) The GUI reads the angles back from a basis.** `manifold_view/mod.rs:560-720` (`View::framed`, `reading`, `stood`,
`in_frame`, about 300 lines with eleven thresholds written inline) infers `(τ₁, τ₂, γ, σ, axes)` from `(q₁, q₂)`, and the engine's
`LatentTilt` takes the result on trust (`path/mod.rs:2070`, "reads A's frame and angles from the caller"). The slice frame
already stores the angles; the basis is derived from them (`SliceFrame::latent_basis`). The inverse exists because
a typed or steered basis has no stored angles. That is a design hole (a basis with no angles is a different state) rather
than a bug; it makes the GUI the owner of physics-adjacent maths and hides the stored-vs-read ambiguity. Candidate fix:
rebase edits (`leaf::rebase`) carry the frame they were made on and the reader is demoted to an import of foreign bases.
Plan text: add to TASK-M8-125 or a new "basis state is angles" task; do not start before D1.

**G4 (S) The nav stop is wired for no chart that has one.** `stop::affine()` never stops. The kernel stop (`ChartGate`,
`stop.rs`) and `leaf::Emitted` (the "a drag held past the stop sends nothing new" rule) have no product caller, though
TASK-M8-48 lists "the navigation stop in the edit path" as done-on-real-engine work.

**G5 (S) Quad level and precision events.** `manifold_view/depth.rs:12-16` shows "—" for the quad level because "the snapshot
carries no quad level yet" (TASK-M6-21). Not path logic; named here because the Navigate section shows it.

**G6 (N) Time-axis and points-of-interest maths have no surface.** `time_coordinate.rs` is called by
`kernel/driver/wrapper.rs` only in a comment; `explore/time.rs` is the old scrubber and does not use it. Open PR #297 adds
`time_path.rs` (+219) beside it. Fine for "maths first" tasks (TASK-M2-83/91/80), but both need the pixel formula of D2
(`time_coordinate.rs` carries a fourth copy).

### Spaghetti

**S1 (S) `engine::lock` and `engine::path` are mutually dependent.** `lock.rs:37` imports `path::family::tilt_tangent`;
`path/lock.rs:32`, `path/leaf.rs:36`, `path/family.rs:20`, `path/mod.rs:66` import `crate::lock::{finite, point, LockError,
Nearest}`. And `contract/sim_config.rs:223` (a contract type) calls `crate::path::latent_basis`, while `path` is built on
`contract::sim_config`. The `lock` module mixes four jobs: the affine pixel (`point`, `centre`), validation (`Pixel`,
`Report`, `validate`), the curve tangent (`curve_tangent`, `curve_tilt`) and the lock error type. Split: `LockError`,
`finite`, `point`, `centre` go to a leaf module (`nav` already holds `finite`); `validate`/`Nearest` stay; `curve_tilt` moves
under `path::family` where `tilt_tangent` lives. Mechanical, about 150 lines moved, no behaviour change.

**S2 (S) `path/mod.rs` is a 2,286-line god file.** One file holds `View`, `Pin`, `Family` (24 variants), `Segment` and its
~40 constructors, `Path`, `LatentTilt`, the apply/edit helpers and seven private error constructors. The module header
says "no special case is an if-branch outside a family", yet `Segment::frame` (`mod.rs:756-895`, 140 lines) and the pan,
zoom and turn constructors branch on `Map::Blend` (`:862-864, :988-1027`) and the lock constructors on map kind
(`:1416, :1448, :1486`). Split by what a reader looks for: `view.rs` (View, Pin, Map), `segment.rs` (Segment, Family,
`frame`), `ops/{window,tilt,lock,save,blend}.rs` for constructors. Pure moves; the tests are public-API so they do not move.

**S3 (N) `View` carries five optional parts.** `pin`, `tilt`, `pivot`, `anchor` beside `map` and `sim`, each only
meaningful for some maps (`mod.rs:234-249`), with `bytes()` as the identity. Acceptable as a staging type, but each new
operation adds another `Option`; an enum per map (`Latent{…}`, `Kernel{…}`) would make the invalid combinations
unrepresentable. Defer until D3 is decided.

**S4 (N) Names that hide intent.** Two unrelated `Window` types (`sim_config.rs:90`, the chart window; `contract/view_ui.rs:94`,
a GUI window id) and `path::ViewWindow`, a third. Three `View`s (`path::View`, `manifold_view::View`, `kernel::chart::nav::View`).
`Map` (path) vs `kernel::chart::Mapped`, `sim_config::Mapping`, `lock_solve::Map`. `crate::lock` vs `path::lock` vs `lock_solve` vs
`sim_config::Lock`. `path::plane` is plane rotation, `TimedPlane` the time axis, `sim_config::Plane` the slice. Suggested
renames: chart window `ChartWindow`, GUI one `PanelId`; `manifold_view::View` `Frame`; `path::plane` `plane_rotation`;
`crate::lock` `lock_state`. Rename-only PR, last, after the splits.

### Physics core and tolerances

**T1 (B for the bar) A test pins a defect and cannot fail.** `gui/tests/chart_path_consolidate.rs:455-491`:
`path_slice_not_merged` asserts the compass's slice equals `add(&plane.z0, amount, &n)`, which is the expression
`compass::slice` computes (`compass.rs:1517`). It is the code compared to itself and can only break by refactoring. The
only real information (the 1.6·10⁻³ difference from the leaf) is printed and never asserted. Its pair
`path_control_slice_merged` is a hand-written `should_panic`, not a `negative_control!`. Replace with the property:
the compass's slice step is orthogonal to the plane (`|(z−z₀)·q̂₁|, |(z−z₀)·q̂₂| ≤ 16ε·|a|` on the planes the test already
builds), written before the run; today it fails (that is D6), and the fix makes it pass; control: `latent_normal` with
the in-plane part restored fails it.

**T2 (S) Tolerances inline, outside the register.** `lint constants` reads only `const`/`static` items
(`xtask/src/lint_constants.rs:1-6`), so numbers inside function bodies are never checked. In this slice that holds real
tolerances: the lock re-solve's settings, `anchor.rs:466-488` (`200` iterations, first-order optimality `1e-8`, `1e-12`,
damping `1e-3`/`10`/`0.1`, ceiling `1e12`), the continuity test, `anchor.rs:530-537` (`0.6`, `1e-7·h`, `1e-6·h`, depth `32`),
the step `ε^{1/3}·h` (`:565`), and `align.rs:43, 310-311, 372-374` (`1e-4`, LM damping `1e-3`, step `1e-6`, `1e-14`, `1e-12`). Their
reasons are in prose (measured on Burrau; "G8's ratio"), the register has none of them, and the controls build can override
them (P1). Two lock tolerances are registered (`LOCK_TOLERANCE`, `LOCK_SOLVE_TOLERANCE`, `anchor.rs:36-41`), which shows the
pattern. Fix: register the eleven values with their reasons (a `LOCK_RESOLVE_SPEC` group), read them in `spec_at` and
`continuity`, and extend `lint_constants` to flag float literals other than 0, 1, 2, 0.5 in non-test `fn` bodies of
`path/`, `lock.rs`, `blend_place.rs`, `time_coordinate.rs` first (its own control: a fixture with `let x = 1e-9;` must be
flagged). `lint_constants` should land first so the sweep has a failing check.

**T3 (S) The re-solve's tolerance story is in a comment, not a test.** `anchor.rs:448-457` and `:525-534` record measured
facts ("at `10⁻¹⁰` the follow failed to converge at its second frame"; "at `10⁻⁹·h` the test read the still minimiser as ended at
`s = 3/64`") that justify the thresholds. After P1 these need one retained test each with the stated measurement as its
control arm (threshold at the rejected value fails), otherwise the next change to `lock_solve` can silently re-break them.

**T4 (N) Transcendentals.** None in `path/`, `lock.rs`, `time_coordinate.rs`, `points_of_interest.rs` outside `libm::`,
`exact::` or `Real::` (grep for `.sin(`/`.exp(`/`.powf(`... gave only the control's `x.exp()` at `lock.rs:437`, which is the
macOS-only platform arm of a control and intentional). The GUI slice of the files has none either. Clean.

**T5 (N) Controls.** Every path test file has at least as many `negative_control!` as `#[test]` except where a
`should_panic` stands in (`gui/tests/chart_path_consolidate.rs`, T1). I did not read every control; spot checks in
`path_lock.rs` and `curved_view.rs` showed real controls (a reordered pan; a stop applied after the edit). The
`path_lock.rs` measurement block (P1) is where a control's value depends on removed behaviour ("as on main"), so those
are the controls to re-derive when P1 lands.

## Open PRs touching the slice

- #302 (free-fall plane, TASK-M2-68/75): adds `SimConfig.chart.id: ChartId`, changes `chart_record.rs`. Changes D3: it
  becomes the second place a chart is named; decide it before merging, not after.
- #297 (time-axis mode, TASK-M2-83): adds `time_path.rs`, one `pub(crate)` in `path/lock.rs`, +299 lines in `tests/path_lock.rs`.
  Touches P1's file; merge before the probe deletion or rebase onto it.
- #299 (symmetry filter) and #280 (axis repeats, TASK-M2-104): add to `chart_record.rs` / `edge`; no overlap with a finding.
- #296 (plan, missing charts): plan text only; add the G1-G4 wiring to C2's list when it lands.
- #290 (Trajectory panel on the real engine): GUI side only; no overlap.

## Proposed cleanup, in order

Each is one theme, sized in changed lines, with its tests; none changes physics unless marked.

1. **Register the lock re-solve and align numbers; widen `lint constants` to fn bodies in this slice (T2).** About +120 lines
   (+60 in `xtask`). Test: the lint's own fixture test (control: a literal in a `fn` body is flagged); existing path tests
   unchanged (values equal). Physics review: yes (the values are lock tolerances; they must not move).
2. **Delete `anchor::probe` and the measurement tests of refuted or removed behaviour; keep switches a control needs (P1, T3).**
   About -1,150 lines. Test: `cargo xtask controls --package engine` still has a control per test; one retained test per
   recorded measurement in T3.
3. **Replace the self-comparing slice test and fix the compass slice (T1, D6).** About ±40 lines. Test: the orthogonality
   property (control: normal with an in-plane part). Physics review: yes (changes the slice direction).
4. **One latent point and one basis: `From<&Plane> for Latent`, `engine::lock::point`, `latent_basis` for Lean too, shared
   vector helpers (D1, D2, D5).** About -140 lines. Test: bitwise comparison of the old GUI Lean basis with `latent_basis`
   on the existing tilt grids, written first (D1); round-trip test for `chart_coords` (D2).
5. **Break the `lock`/`path`/`contract` cycle (S1).** Pure moves, about 150 lines. Test: `cargo check` plus the existing suites; a
   `deps` check in `xtask` for `contract` not importing `path` (control: a use added back).
6. **Split `path/mod.rs` (S2).** About 2,300 lines moved, 0 changed. Test: none new; public API unchanged (rustdoc diff).
7. **Comment and id sweep over the slice (P3, P4).** About 400 comment lines. Test: a grep in the checks job for the id patterns
   in this slice's paths (control: a file with an id fails).
8. **Decide the chart identity: one `ChartId`/`Map` in `SimConfig` read by `path::View`; one saved-chart record (D3, D4).**
   About ±500 lines. Do it with #302 merged. Test: sim key changes with the chart; settings file round-trips a saved chart
   through `chart_record` bit for bit (control: a `-0` in a word). Physics review: no, but the sim key changes (caching review).
9. **Put the pin in the state store and delete `Pinned` and `dispatch::affine` (G1, G2).** About ±400 lines. Test: undo after a
   lock restores the pin; a lock then centre on pin is one history entry; leaves run on a kernel-map view in the real app
   (screenshot of the real app). This is the first PR after which the app can show chart switch and curved views, so M8-48
   and -125 follow it.
10. **Wire the first unwired block into the app: blend entry and locked morph (anchor, blend; TASK-M8-107) and the nav stop
    (G4).** Size by task. Test: on the real engine, the plan's own criteria.
11. **Rename pass (S4).** About 300 changed lines, no logic.

Items 1-4 are independent and can run in parallel; 5-7 are mechanical and should not overlap in files with 4 or 8; 8 then 9 are
sequential and block the C2 GUI tasks.
