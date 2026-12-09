# Audit: chart-core (C2 chart system, C3 decode/encode core)

Scope: `crates/kernel/src/chart`, `crates/engine/src/chart_authoring`, `crates/engine/src/edge`, kernel
`decode`, `canon`, `encode`, and the latent links. Reviewed against `main` at 9c46c9c. Read-only; nothing built or run.

**How to read this.** Four readers each took one part. The lead re-checked the findings marked **[checked]** by grep
or by reading the line. The rest are as the reader reported them: line numbers marked `~` are approximate, and
"not verified" says what was not confirmed. Reads were sampled, not complete (about 27k lines in scope). Where a
test's control arm was counted, that shows a control exists, not that it fails for the right reason.

Open PRs that touch this area (reviewed against main, not their branches): #302 (Region D in the app), #297 (time-axis
mode), #299 (symmetry filter), #296 (plan: missing charts), #280 (axis repeats; edges and tile reuse read them).
Whether they fix a finding below was not checked; the per-finding "Owner" names the task it belongs to.

## Summary

The kernel side is in good shape: decode/encode dispatch is one `ByKind` impl per chart type, transcendental maths
goes through `Real`/libm, no engine or gui dependency exists in kernel code, and every kernel test file carries
`negative_control!`. The weak points are all at the seam between the authoring layer and the rest of the app:

1. The chart-authoring layer, the edge layer and several presets are built and tested but not consumed by the app.
2. Per-chart facts are keyed by name string in at least five parallel tables with no test tying them together.
3. Small helpers (`select`, `lerp`, widening, `dot`/`cross`, the signed-zero atan2 wrapper) are copied many times.
4. Two real numerics risks in decode/encode, both on the signed-zero rule.

## Blocking-quality

**B1. Authored warps, pair maps and holds are validated and saved, but nothing evaluates them.**
`registry.rs:1498` (`Warp`), `:1553` (`PairMap`) are validated (`validate.rs`) and serialised (`chart_record.rs:275-333`);
`lowering.rs:~140` routes them to `Lowering::Cpu`; `composed.rs:~346` returns `Err(Unresolved::Cpu)` ("whose solves
are not built here"). `chart_batch.rs` matches no `warp`, `pair_map`, `extension`, `holds`. Kernel `AxisWarp` is used
only by `engine/src/statistic.rs:22` **[checked]** and `validation/src/warp_time.rs`. A builder spec with a power,
log or polar setting therefore reaches a lowering no production code runs, while the plan lists "Warps as options,
polar and log-polar pair maps" as done. Not verified: that no other path exists.
Fix: run `AxisWarp` and the polar maps in the CPU path, or mark the plan line unbuilt. Owner: warps as options
(TASK-M2-71), the Chart builder's composition panels (TASK-M8-103).

**B2. The composed chart has no production constructor.**
`Composed::new` is called only from `composed.rs:376` (tests) and `validation/src/roundtrip.rs:707`; `Charts` has no
`standard()`; nothing in `engine/src` builds a `Composed` **[checked]** (`gui` hits are the unrelated saved-chart `Charts`).
`engine/src/path/{lock,leaf,mod}.rs` take one as a parameter. The name-to-kernel-chart table is populated only by
validation and tests, so "every chart is a registered map through `chart_authoring`" is true on paper only.
Fix: `Charts::standard()` covering every `PAIRS` entry plus a test that each `PAIRS` name resolves; or drop the layer.
Owner: CPU decode and encode through the composition (TASK-M2-67), the Manifold view panel on the real engine (TASK-M8-89).

**B3. A decode risk on the GPU path: `from_jacobi` forms `atan2(0, 0)`.**
`kernel/src/decode/config.rs:128-129` calls the backend `Real::arctangent2` with no signed-zero or pole select, on
`(‖λ̃‖, ‖ρ̃‖)` and `(λ̃_y, λ̃_x)` **[checked]**. The encode side (`encode/blocks.rs:149-179`) uses the bit-exact
`Real::arctan2` with selects, as pitfalls §11 asks. `from_jacobi` is reached by `chart/third_body.rs:132`,
`chart/fixed_k.rs:102`, `chart/burrau.rs:117`. At `λ̃ = 0` the call is `atan2(0, ±0)`, undefined on GLSL/Metal.
`encode/curve.rs:202` has the same pattern when all three bodies coincide (`logarithm(b/c)` at `:204` also unguarded).
Not verified: whether those charts run in the GPU decode stage (`third_body.rs:17` and `fixed_k.rs:18` say fixed-k and
third-body are kept out of it) and whether a cross-backend test covers the point. Fix: route both through
`Real::arctan2` plus the pole select (or share `blocks::beta`), and add the point to the existing cross-backend `-0`
tests (`decode_cross_backend.rs:1128`, `decode_stage_gpu.rs:687`). Needs a physics review. Owner: the decoder's
α/β step; no open task.

## Should-fix

**S1. The edge layer is reachable only from tests and one gui read.** `decode_edged`/`with_edges` have no caller in
`gui` or `render` **[checked]**; the only app consumer of an edge result is `gui/src/explore/clamped_marks.rs`.
Without a caller: `edge/floor.rs` (`draw`, `share`, `Drawn`, `FLAG`), `edge/area.rs` (`count`, `delta_m_valid`,
`pixel_kind`), all of `edge/stop.rs`, `clamp::below_floor`, `clamp::region`, `saturate::{theta_masses, nu_masses}`.
`edge::key::sim_key_bytes`, `in_force`, `requests_new_quads` are called only from `engine/tests/edge_*.rs` and
`chart_record.rs` (which uses only `EdgeKinds`), so the edge part of the sim key is tested in isolation and composed
into nothing. The plan says "CPU evaluator", so CPU-only is fine; the gap is that no real-app surface runs it.
Fix: one caller per feature (the navigation stop in the edit path is the obvious one), or narrow to `pub(crate)` and
record the deferral in the task file. Owner: edge kinds' count, navigation stop and sim key (TASK-M2-105);
open PR #280 changes how edges read axes.

**S2. Per-chart facts are keyed by name string in five parallel tables with no tie.** The tables are
`kernel::chart::REGISTRY` (11 names), `kernel/src/slope.rs:95` `DECLARATIONS` (11), `engine/src/edge/table.rs:53-70`
`declared`, `engine/src/chart_authoring/registry.rs:1609` `PAIRS` (also names `"ThirdBody"`, not in `REGISTRY`), and
`composed.rs` `Charts::with(name)`; further name matches at `lowering.rs:~187` and `field/measured.rs:~36`. A missing
or mistyped name fails at run time (`kind_of(...).expect("a registry chart")` panics in `edge/resolve.rs:~75-99`;
`Unresolved::NoChart` elsewhere). One test covers one table (`kernel/tests/chart_latent.rs:512` `check_wiring`).
Smallest fix: one test that every `REGISTRY` name appears in `DECLARATIONS`, `edge::table::declared` and every
`PAIRS` row names a `REGISTRY` chart or `ThirdBody`. Better fix: put the edge row and slope declaration on the chart
(an `EDGES`/`DECLARATION` const on the impl) so the name lookup disappears. Owner: none; fits the chart-path
consolidation (TASK-M2-64).

**S3. The kernel `REGISTRY` is narrower than its doc.** `chart/mod.rs:~121-135` says "every chart of this crate"; it
lists 11 names, and `BodyPlane`, `ThirdBody`, `FixedK`, `BurrauLattice` are outside it (their module notes say why).
The doc also links `Saved` (`mod.rs:126`, `parent.rs:177`), a type that does not exist. Fix: reword; remove the dead
links. (nit-sized, but the registry is the thing the plan calls the single source.)

**S4. Two chart-description systems in the engine.** Typed path: `charts.rs` (701 lines, `Authored` impls),
`descriptor.rs`, `validate::validate<C>`, `resolve<C>`, whose only non-test caller is `validation/src/roundtrip.rs:34,338`.
Spec path: `registry::Row`, `validate_spec`, `lowering::resolve_spec`, used by `chart_batch.rs`, `chart_record.rs`,
`composed.rs`. Axis kind is declared per chart in `charts.rs` and per row in the registry; only tests tie them.
`kernel/src/encode/by_kind.rs:46-48` is a third place ("describes the same axes, CPU-side"); no tying test found.
Fix: make the spec path the one source and derive descriptors from rows, or delete the typed path and move the
roundtrip gate over. Needs a design call; do not do it in the same PR as B1/B2.

**S5. Edge kinds are enumerated three times.** `engine/src/edge/mod.rs:30 Kind` (8), `kernel/src/chart/energy.rs:~141
ExtensionType` (4), `kernel/src/chart/paired.rs:~38 PairExtension` (4, same names, different docs). `energy.rs sides()`
and `edge/table.rs` state the same fact ("bounded below, affine above") separately; `edge/area.rs:25 count` is a
hand-synced copy of `energy::count`. Fix: a `Kind` to `ExtensionType` mapping and a test that `table::declared` agrees
with `energy::extension` for every row; delete `PairExtension` if it is `ExtensionType`. Owner: TASK-M2-105.

**S6. Constants outside the register.** Inline decision thresholds: `decode/hold.rs:151` (`two_to(-22)`),
`decode/hold.rs:456` (`f64::EPSILON.sqrt()`), `chart/energy.rs:527` (`1 - 4*EPSILON`). In engine:
`region_d.rs:24,29` (`6.67e-8`, `5e-5`, `1e-4`), `scattering.rs:103-104,345` (`0.8`, 60 iterations, `1e-9`),
`registry.rs:670` and `registry/config.rs:133,206` (`1e-12`), `registry/elements.rs:169-174` (`1e-6`, `1e6`, 200 iterations),
`edge/floor.rs:~84` (gauge `I = 1`). The lint only checks `const`/`static` initialisers, so none of these fail it;
they are the "inline literals the lint cannot see". Only `composed.rs:34` reads `ledger::constants` in the slice.
Fix: register the ones that are tolerances or iteration limits (`HOLD_WITHIN_TAU_LOG2`, `PLANE_IMAGE_REL_TOL`, the
`1e-12` guard); leave structural ones with a one-line reason. Needs a physics review for the hold tolerances.

**S7. Dead flag and unreachable branch: `ChartMap::with_second_sheet`** (`encode/place.rs:405`) has no caller
**[checked]**; `second_sheet` is set false at `:399` and never true, so the `Forward::second_sheet` branch at `:285`
is unreachable through `ChartMap`. Fix: delete the setter and field, or wire it with a test. Owner: second sheet of
the invariant construction (TASK-M2-96, TASK-M2-97).

**S8. Slope tier `Implicit` can never be declared.** `kernel/src/slope.rs:36` defines `Tier::Implicit`; unused in
`kernel/src` and `engine/src` **[checked]**. Engine `registry.rs:157 Slope` has only `Exact` and `None`. The plan says
"slopes in three tiers". Fix: add `Slope::Implicit` where a row needs it, or delete the variant. Owner: TASK-M2-88.

**S9. Presets are records, not specs.** `presets::frames()` (8 paper frames) is consumed only by
`engine/tests/preset_paper_coords.rs`; `FixedKPreset`, `HeggieSweatman1991`, `RegionD` are used by `validation` only.
`PaperFrame` (`presets.rs:77`) holds no `ChartSpec`, though the module header says "a preset over the registry".
The scattering "chart" is rows plus a read (`scatter_rows.rs`), with no kernel chart and no `PAIRS` entry.
Fix: `fn spec() -> ChartSpec` per preset and a test that each validates; then the builder can apply them. Owner:
paper frames as presets (TASK-M2-77), scattering chart (TASK-M2-79); open PR #302 moves Region D into the app.

**S10. The same refusal ladder written twice.** `validate.rs:990-1030` (`picked`: Functional, Unclassified, SizeOnly,
NoWarpWritten, NoJointInverse, AxisAndHold) and `:1091-1116` (typed combination over `parts`). Fix: one `check_part(row)`.
Likewise `lowering.rs` `plain()` and `resolve_spec_with`'s `affine` decide "says nothing beyond its rows" with
different warp sets; a change to one drifts from the other.

**S11. Every f64 forward is written twice** in `registry.rs:363` ("Forwards") and `:771` ("Forwards on the dual
numbers"); `registry/primitives.rs:434` says so. The dual copy already uses `Real::hypotenuse`/`Real::arctan2`
(`:823`, `:861`); the f64 copy uses libm, so they can differ in the last bit by construction. Fix: write each forward
once, generic over `Real`/`Dual`. Largest single duplicate in the slice (several hundred lines); needs a physics
review because it changes which transcendental the CPU path calls.

**S12. Copy-pasted small helpers.**
- `select(c, t, f)`: at least 15 identical copies. In chart/: `burrau.rs:78` (`pub(super)`, already shared),
  `energy.rs:245`, `invariant.rs:93`, `physical.rs:75`, `shape_sphere.rs:711`. Elsewhere: `canon.rs:179`, `circle.rs:38`,
  `decode/{hold.rs:49, invariant.rs:90, descriptor.rs:144, energy_norm.rs:92}`, `encode/{curve.rs:91, blocks.rs:94,
  by_kind.rs:120}`, `arctan.rs:~50`. The signed-zero rule rests on these being uniform. Fix: one `pub(crate) fn select` in `crate::real`.
- Zero-selecting atan2 wrappers (four): `canon.rs:599-622`, `descriptor.rs:153-163`, `blocks.rs:158-179`,
  `by_kind.rs:703-712`; zero predicates `canon.rs:595`, `descriptor.rs:171,177`. Fix: one `atan2_selected` plus `is_zero`, with its own test and control.
- `lerp` in two shapes (`burrau.rs:103` three-arg; `mixed.rs:325`, `paired.rs`, `physical.rs`, `warp.rs:124` array form).
- Widen helpers: `shape_sphere.rs:693,699,705`, `physical.rs:85`, ad-hoc closures at `burrau.rs:339`, `mixed.rs:517`, `paired.rs:160`
  (the unrolling is deliberate for SPIR-V, so use a macro).
- The `v < 0` project-to-`KNonNegative` validation tail: `burrau.rs:423-429`, `burrau_acute.rs:230-236`,
  `invariant.rs:304-310`, variant in `energy.rs:601-604`; two `check_axes` shapes in the Burrau family. Fix: one helper in `chart/mod.rs`.
- Engine: `inertia` (`registry.rs:496`, `virial.rs:31`, `edge/floor.rs:53`); `dot`/`cross` (`scattering.rs:85,88`,
  `registry/config.rs:22,26`, `registry/primitives.rs:28,32`, `nav/mod.rs`); the equal-mass `[1/3; 3]` setup
  (`region_d.rs:53`, `fixed_k.rs:26`, `scattering.rs:119`); the Kepler (a, e) computation (`registry.rs:~539`,
  `elements.rs:56`, `scattering.rs:101`); `link_params` readers `contract/links.rs:238` and `contract/sim_config.rs:411`
  (a new tunable must be added in both; a miss is silent).
- Edge: the override fallback `edge.kind(over).unwrap_or(edge.default)` at `edge/resolve.rs:46,~125` and `key.rs:~68`
  (add `Edge::kind_or_default`); kind to string/tag mapping hand-synced in `chart_record.rs:~115` and `edge/key.rs:~88`
  (add `Kind::ALL` and `Kind::id()`).

**S13. God files.** `registry.rs` (1716), `validate.rs` (1301), `kernel/chart/construction.rs` (1124: three wrappers each
repeating the same four impls), `physical.rs` (1156: `MixedEnergy`/`MixedMassRatio` look like one pattern twice; not
verified how much is duplicated). Splits already visible: `registry/{forward,inverse,dual,spec,pairs,kinks}.rs`,
`validate/{typed,spec,tables}.rs`, `construction/{rest,held_lz,held_k}.rs`. Mechanical; do them after S11/S10 so the
duplicates go first, not twice.

**S14. Comment policy.** 260 "The plan is unclear here; chose..." comments in the repository **[checked]**; about 15
in this slice (`decode/config.rs:69`, `decode/hold.rs:30,32,35,443`, `decode/invariant.rs:318`, `decode/mass.rs:12`,
`canon.rs:50`, `encode/place.rs:30`, `chart/third_body.rs:17`, `fixed_k.rs:18`, `edge/{key,table,area}.rs`,
`edge/resolve.rs:~205`, `presets.rs`, `fixed_k.rs`, `virial.rs`, `scattering.rs`, `region_d.rs`). They are decision-log
text that CLAUDE.md rules out. About 35 `REQ-`/`TASK-`/`R-` ids remain in engine authoring (`axis.rs:2,237`, `registry.rs:1,8,187,195,216`,
`lowering.rs:1`, `validate.rs:2`). Fix: keep the algorithmic warning, drop the framing, in the PR that already touches the line.

**S15. Test-name and test-weight issues.** `engine/tests/presets.rs` tests stain presets, not the paper-frame presets
(those are in `preset_paper_coords.rs`). `engine/tests/edge_kinds_count_nav_key.rs:140` `check_fuzz` re-implements the gate
locally; its control skips `edge_view` altogether, so a mutated `edge_view` that ignored the centre would still pass.
Seven `struct Lcg` copies across tests. Chart modules `band`, `body_plane`, `third_body`, `fixed_k`, `burrau_lattice`,
`hidden`, `parent` had no obviously named test file (not verified; they may be covered elsewhere). Control counts are
at or above test counts in every file sampled, but no control was checked for failing for the right reason. Fix for the
fuzz: a control that mutates `edge_view` itself (feed it the wrong point).

## Nits

- `parent::params_len` (`kernel/chart/parent.rs:178`) has no use except its own doc link **[checked]**.
- `pub` items used only in their own file: `encode/by_kind.rs:516 plane_lift`, `encode/ingest.rs:270 singular_values`,
  `canon.rs:675 WideVec`, `encode/curve.rs:101,108 GRID_LOG2/GOLDEN_STEPS`; engine: `GENERAL_SEAMS`, `axis_name`,
  `validate_held`, `plane_of_blocks`, `anosova_1969_radius`, `g_paper`, `paper_velocities`, `Routed`, `EnergyInvariant`.
  `presets::apex_height` has no caller anywhere **[checked]**.
- `saturate.rs:97 Band::EpsEverywhere` exists only as a test's control variant; `edge/key.rs clamp_is_repeat` ignores `_side`.
- Two types named `Latent` (`chart/latent.rs` the chart, `decode/latent.rs` the control vector); rename the vector.
  Three functions called `place` in kernel charts; three `Refusal` types; two `validate`/`resolve` entry points in
  `chart_authoring`; `edge/unfold.rs:~51` uses `.sqrt()` where its neighbours use `libm` (correctly rounded, so fine).
- `edge/mod.rs:134 inside()` exists but `resolve.rs:75,193`, `computed_axes/mod.rs:457`, `chart_exposed`-style code re-write `(0.0..=1.0).contains`.
- `kernel` `controls` feature adds public fields to `lock_solve::Spec` and `warp.rs` (`lock_solve.rs:166-193`, `warp.rs:35-46`):
  intentional (`Spec::new` mitigates), safe while both stay off the SPIR-V build.
- Dead-looking but fine: `variant_none_*` features are consumed by `stage/survey_variants.rs`.

## What was checked and is clean

- No kernel to engine/gui code dependency (doc cross-references only); no engine to gui dependency.
- No raw `sin`/`cos`/`exp`/`ln`/`asin`/`acos` in the slice; `sqrt` and `mul_add` are correctly rounded.
- The navigation-stop decision is made in one place (`kernel::chart::nav::nav_stop`, wrapped by `edge/stop.rs`).
- Wrap/clamp arithmetic is not duplicated between `engine/edge` and kernel charts.
- All four cross-backend `-0` tests named in the pitfalls exist: `encode_gpu.rs:621`, `canon_gpu.rs:1589`,
  `decode_cross_backend.rs:1128`, `decode_stage_gpu.rs:687`.
- Every `engine/tests/*.rs` file except `goldens.rs`, `gpu_kernel.rs`, `measurements.rs` (no `#[test]`) uses `negative_control`.

## Proposed cleanup, in order

Each PR is one theme, no new test binaries; each reports the crate's test-binary count before and after. Sizes are
rough diff lines.

1. **Tie the name tables together** (S2, S3, S5 test half, nit on `params_len`). One test file edit in
   `kernel/tests/chart_latent.rs` and `engine/tests/registry.rs`: every `REGISTRY` name is in `DECLARATIONS`, `declared`,
   and every `PAIRS` row names a registry chart or `ThirdBody`; control: delete one name and the test fails. Fix the dead
   `Saved` links. About 150 lines.
2. **One `select`, one `is_zero`, one `atan2_selected`** (S12 first two bullets, B3's shared helper). Moves the copies into
   `crate::real`; behaviour-preserving; tests: unit tests of the helpers with `-0` inputs and a control. Needs the Mac to
   re-emit WGSL (kernel-wgsl red). About 300 lines, mostly deletions.
3. **Signed-zero guard in `from_jacobi` and `curve.rs:202`** (B3). Physics review; adds the pole point to the existing
   cross-backend `-0` tests. Needs WGSL re-emit. About 80 lines.
4. **Delete dead paths** (S7, S8 decision, nits: `with_second_sheet`, `params_len`, `apex_height`, unused `pub`). About 150 lines.
5. **Register the tolerances** (S6): `HOLD_WITHIN_TAU_LOG2`, `PLANE_IMAGE_REL_TOL`, the `1e-12` guard, scattering and
   element-solve limits. Physics review. About 200 lines.
6. **`Charts::standard()` and one real caller** (B2): the app's chart path builds its `Composed` from the registry; test
   that every `PAIRS` entry resolves, control: remove one. About 300 lines. Do with the engine owner's open PRs in mind (#280, #302).
7. **Evaluate warps and pair maps on the CPU, or mark them unbuilt** (B1). If built: about 500 lines with a round-trip test per
   warp and a control that disables the warp. Physics review.
8. **Edge wiring** (S1, S5 mapping half, S12 edge bullets): the navigation stop in the edit path, `Kind::ALL`/`id`,
   `Edge::kind_or_default`, and the stronger `check_fuzz` control (S15). About 350 lines.
9. **One forward per primitive** (S11), then **split the god files** (S13, S10). The split is mechanical (about 2000 moved lines,
   no logic change); do it last so the duplicates are gone first. Physics review for S11.
10. **Presets as specs** (S9) and the **typed-versus-spec decision** (S4): needs a design call, so a one-page proposal first.
11. **Comment sweep** (S14): only in the PRs above that already touch the lines; no stand-alone PR (process-only PRs are
    not wanted).

Calls worth a second look: whether to keep the typed `charts.rs` path (S4); whether `Tier::Implicit` is wanted at all
(S8); whether the 60-iteration and `1e-9` scattering limits are tolerances or structure (S6).
