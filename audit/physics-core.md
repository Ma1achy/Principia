# Architecture review: the physics core (slice: physics-core)

Reviewed on `main` at 9c46c9c. Read-only: no code changed, no GPU, no test run. Findings come from reading code,
fixtures and CI config, with greps across `crates/*` and `xtask`. Four parallel read-through passes (steppers and
regularisation; driver and detectors; constants, canon and parity; anchors and test quality) fed this file. I
re-checked the claims marked **(checked)** myself; the rest are the passes' findings, each with file:line evidence,
and are worth a quick look before a PR acts on them.

Severity: **B** blocking-quality, **S** should-fix, **N** nit.
Open PRs that touch this slice (all by the owner): #298 (closure's minimum starts once the shape turns back),
#300 (why the escape tau gap shrank: measurements, validation only), #301 (one march: the GPU as the Device dispatch;
engine only, does not touch the kernel).

## Verdict

The core is sound where it matters. The anchors are real (below), the controls I could judge break the property they
claim, the constants register has one consumer path per value, and there is one canonicaliser, one failure writer
and one sync grid. The mess is in three places:

1. **The default escape rule and the escape/terminal semantics are no longer what the contract and pitfalls say.**
   The code is the source of truth, so the text is wrong, and the shipping rule is not the rule the "not a transient"
   guard tests.
2. **The three regularisations are three copies of one march** (about 600 lines duplicated across `az.rs`,
   `heggie.rs`, `logh.rs`), each 1550+ lines.
3. **The constants lint checks only `const`/`static` items**, so tolerances inside function bodies in the engine and
   kernel are unregistered.

## Anchors: are they real?

| Anchor | Verdict | Evidence |
|---|---|---|
| Figure-eight closure | Real | `crates/validation/tests/gates_integrator/figure_eight_closure.rs:92-132`, gate `validation/src/gate/figure_eight.rs`. Production occupant (Heggie × RK4) over one published period from Simó's digits; closure `abs(dr)` against 1e-6 and fitted order ≥ 3.5. Control: landing off fails. |
| Lagrange / Euler rigidity | Real | `validation/src/gate/lagrange.rs:1-40`, `exact_cases.rs:203,235`. A control with the equilateral residual alone fails on a 1e-6 pulse; a displaced start must fail. |
| Burrau SP-1 / SP-2 / PL-8a | Real | `validation/src/gate/burrau.rs`, `reference/brutus.rs`. SP-1 runs the production wrapper to the horizon; SP-2 uses an independent arbitrary-precision reference (enforced by a scan with its own control) and published table digits; PL-8a's control swaps in an f32 run. |
| Burrau bit anchor (`fixtures/anchors`) | Self-referential by design | `kernel/tests/golden_anchors.rs:114-170`: the decode pin is our own output, labelled so; the encode check against `kernel::burrau::euclid(2,1)` is independent. |
| Convergence reference (Brutus-style) | Real, independent | `reference/brutus.rs:8-12`. |
| Reversibility | Real | Two orbit rows are recorded honestly as expected failures with their measurements; no threshold moved. |
| `mirror_step_baseline` | Self-referential, finished | `validation/tests/mirror_step_baseline.rs`: a frozen record of our earlier output. |

- S `fixtures/gates/figure-eight-closure/heggie_rk4.json`: `closure_bound` 1e-6 is "one decade above its own measured
  `abs(dr)`" (`figure_eight.rs` ~50), so it is run-derived. Smallest fix: state the measured value beside the bound
  so the margin can be audited. The landing-off control shows the bound is not vacuous. Belongs with the next gate-fixture change.
- N No figure-eight closure test goes through `integrate_detecting`, the wrapper the GPU shares (`compare::run`
  uses `Occupant` + `Cadence`). Add one wrapper-level closure check or list it in `plan/KNOWN.md`.
- S The same property is asserted twice: Heggie's figure-eight order in `kernel/tests/heggie.rs:997-1051` and in the validation gate. Keep one owner.
- S Burrau "lightest body escapes in [50,100]" is asserted in three places through `check_burrau_live`:
  `kernel/tests/golden_anchors.rs:240-279`, `validation/tests/references/ground_truth.rs:380-433`,
  `burrau_smoke.rs:89-110`. Keep SP-1 as owner, or say the others are deliberate smoke tests.
- N `docs/incoming/2026-10-29_burrau_pzb2018/table2/table2_reconciled.csv` is committed with no licence or
  provenance line. CLAUDE.md allows only CC BY, CC BY-SA, CC0 or public domain: add the line or move it to `docs/incoming/_local/`. (Owner call: licensing.)

## Contract and plan against code (gaps)

- **B (checked) The default escape rule is not the contract's.** Contract Part 7 and pitfalls §2.2 state
  `escape = (abs(Δn̂) < tau) and E_rel > 0`. `kernel/src/detect/escape_rule.rs:104` has
  `pub type DefaultRule<R> = Fewbody<R>`, whose decision never reads `tau` or the shape lag (it uses Kepler `a`,
  `out_kup`, `tidal_ratio`, `CHAZY_DELTA`). `plan/KNOWN.md:30` records the change; the contract and pitfalls do not.
  `cadence.rs` ~97 still says "the closure detector by default" and `CHAZY_DELTA`'s doc says it is read only by the
  Fewbody reference: both stale. Consequence: `TAU`, `ESCAPE_WINDOW` and PR #300's gap measurements describe only the
  non-default closure rule. Fix: contract Part 7 and the pitfalls §2.2 summary name Fewbody as the default and `tau` as
  closure-only; fix the two comments. Doc-and-comment change, with the next C3 escape PR.
- **B The "not a transient" guard does not cover the shipping rule.** `kernel/tests/escape_not_transient.rs:117`
  runs the closure rule on `fixtures/escape/receding_transient.toml` (control `pre_fix`). `escape_live.rs` checks
  Fewbody only against `validation::fewbody_reference_at` (a port check). Nothing asserts that the default rule does not fire
  on the receding transient, the 895-trajectory failure that pitfalls §1.5 is about. Fix: add a Fewbody case to that
  test with a control (a rule with the distance gate removed).
- **B The contract's terminal semantics are stale.** Part 7 "After escape fires" says `done` is set and the loop ends;
  code has `stop_on_escape: false` by default (`cadence.rs:198`) and a live label (`escape_rule.rs:14`). Only pitfalls
  §2.4 carries the reversal. "Collision beats a live escape" is a third rule the contract does not state (the code comment itself
  says "the plan is unclear here"). Part 7 "A resume" says the detector does not resume yet; code reloads it
  (`cadence.rs` `reload`, `Detector::resumed`). Part 7's `ε ≠ 0` softening of `E_rel` has no code and
  `engine/src/dispatch/validate.rs:230` refuses `ε`: a documented gap, say so in `plan/KNOWN.md`.
- S The contract says the default occupant is Heggie × RK4 at every tier (Part 2, line ~192). Code:
  `engine/src/variants.rs:254-271`, `Edit::Tier` sets `regularisation: None` and a stepper by tier
  (`kernel/src/occupant/table.rs:165`). Code wins: rewrite the paragraph, or the tier edit is wrong. Worth the owner's second look.
- S FTLE is unavailable on every regularised occupant, which includes the default: `driver/producer.rs` ~75 stores
  `failed_shadow` under `OWN_SAMPLING`, `driver/advance.rs:29` and `wrapper.rs:519` say "joint march not yet built",
  and `regularisation/heggie_joint.rs` (268 lines) plus `Stepper::joint_step` have no production caller (only kernel
  tests and `validation/tests/heggie_image_closure.rs`). AZ and logH have no joint step. Fix: put it in `plan/KNOWN.md`
  or wire it into `Heggie::advance_work`; if neither, mark `heggie_joint` validation-only.
- N Euler: the contract keeps it as a debug occupant ("energy-drift view + Euler"), but no GUI path selects it
  (`engine/src/sim_config.rs:506` excludes it; `Selection::Debug` is named only at `embed_payload.rs:311`). It costs a
  `Form::Euler` arm, an `LhStepper` impl, `Euler::joint_step` and six rows of `regularisation/pairs.rs:261-281`. Add the toggle or list the gap.
- N Contract Part 2 profile lists five fields; code (and Part 2a) has six (`owns_time_mapping`). The parity contract table
  lists three tiers (L, N, S) and the code accepts four (`parity_tiers.rs:40`: L, B, N, S); `kernel/src/toolchain.rs:3` cites "Tier B". Add B to the table.
- S The parity contract (§8) says every drill-down test carries a tier; `kernel/tests/parity_tiers.rs:25` enforces six
  integrator-suite files, and only 8 of 123 kernel test files carry a tag. Extend the lint to the decoder/encode rows or narrow §8.
- N The contracts carry many "Was" blocks and old ids (integrator: 47 "Was" notes, about 490 ids; parity: 7 and 84;
  canonical spec: 124 ids), against CLAUDE.md. Rewrite as part of any PR that edits the paragraph; do not do a docs-only sweep.

## Duplicates

- **B (checked) The regularised march is written three times.**
  - `land` (secant retake then bisection, 60 lines) is identical in `regularisation/az.rs:919`, `heggie.rs:934`,
    `logh.rs:914`: a diff after renaming types shows only type names and one doc line.
  - `march_on_work` is byte-identical after renaming (59 lines); `interval` (about 160 lines) in `heggie.rs:1028` and
    `logh.rs:1007` differs by about 22 lines, mostly comments plus the registration hooks; `az.rs` repeats the shape. So do the
    `Count`/`Params`/`Advanced`/`Standing`/`Watch`/`StepSize` types, `pack_state`/`unpack_state`, `state_bits` and the
    `impl Regularisation` blocks (72/74 lines, differing by 12).
  - Smallest fix: one generic march over a small `RegularisedSystem` trait carrying the per-system pieces (rates,
    finiteness bits, registration, carry layout). A first step that stands alone and is low risk: lift `land` into
    `regularisation/march.rs`. Bitwise results must not change; the existing az/heggie/logh seam tests and the figure-eight gate are the proof.
- S Yoshida-4 and -6 weight sequences exist in `occupant/yoshida{4,6}.rs`, `Form::step` (`regularisation/form.rs:107`) and
  logH's own `yoshida4`/`yoshida6` (`logh.rs:486-530`). A transposed weight in one copy is caught only by that copy's
  tests. Expose one weight table per order from `generated::steppers` and iterate it.
- S Three stepper-to-regularised-step dispatch patterns: blanket `impl<S: Stepper> AzStepper/HgStepper for S` on
  `S::FORM` (`az.rs:567`, `heggie.rs:660`), but per-type `impl LhStepper for Kdk/Rk4/Euler/Yoshida4/Yoshida6` plus a
  re-dispatching `Slot<S>` in logH (`logh.rs:547-668`, `1354`). Use the blanket pattern in logH and delete the five impls and `Slot`.
- S `floored` is defined in both `budget.rs:67` and `az.rs:109`; `az.rs` is the de facto utility module (`sub`, `dot`, `norm`,
  `two`, `finite`, `least` are `pub(super)`-imported by heggie, logh, heggie_joint). Move to `regularisation/vec.rs`.
- S A backwards-compatibility re-export: `az.rs:827` `pub use super::budget::over_allowance` plus the wrapper
  `over_budget` (`az.rs:832`), "kept for the callers that took it from this module". CLAUDE.md forbids it. Repoint
  `heggie.rs:44`, `logh.rs:55` and the doc links; `over_budget` is used only by `kernel/tests/az.rs:1618`.
- S Step-control literals (eta 0.01, tiny 1e-37, predictive_f 0.02, rate 4e4, n_min 100_000, tries 4/64) are written
  twice: `kernel/src/stage/survey.rs:70-90` (GPU) and `engine/src/field.rs:253-266` (CPU); tests write them again with other values
  (`dtau_mode.rs:21`). `step_budget_rate` and `N_min` are called calibrations in the contract (Part 3) but are not in the register. Register them once.
- S The march is written again in the engine: `engine/src/field/record.rs:350-431` (`Journey::go`), `:727-775` (`begin`),
  `:873` (`Boundaries`) copy `MacroLoop::step` (`wrapper.rs:783`), the Welford and readout updates and the `t0` then cadence-begin
  sequence (also in `driver/producer.rs:67` and `engine/src/precision/mod.rs:105`). It is the only production caller of
  `Advance::advance_work`/`Resume`; `advance.rs` has near-identical `advance` and `advance_work` loops. Overlaps #301's
  one-march theme but #301 does not touch `record.rs`. Fix: `Journey` calls the kernel loop with pause support; delete `advance_work`.
- S Terminal precedence is decided in two places: `Cadence::events()` drops a live escape when a collision fired and
  `detect/label.rs:99` `precedence()` compares ordinals; `terminal_precedence` (`terminal.rs:778`) tests a case the
  pipeline never produces. Move the decision into `precedence` (an `escape_live` flag) or document it in `label.rs`.
- S The t = 0 collision pass is done twice: `detect/t0.rs` `t0()` and `Detector::new` on the IC in the cadence.
  Seven callers use `t0`, five only for the decode-failed branch (`flat_grid.rs:189` says a start inside `r_coll` is left
  to the march). Same `classify`, so no drift today; reduce `t0` to the decode check or add an agreement test.
- S `detect/collision.rs:461` and `detect/escape.rs:504` `Detector::label` are second writers beside `label.rs`'s "one
  place", dead outside tests (`engine/tests/producer.rs:833` allowlists one). Delete both.
- S `E_rel` and pair energy exist in several forms: `Relative::unbound` (wide) vs `e_rel()` (float, used only by validation),
  `pair_unbound` (`escape.rs`) vs `pair_bound` (`escape_rule.rs`), `body_code` vs `code_of`, a shape vector re-derived inline
  in `escape::settled` beside `crate::shape::shape`. Fewbody decides with `k >= u` where the contract says strict `E_rel > 0`.
  No test pins `unbound() == (e_rel() > 0)`. Add one with a control.
- S Five `inertia(...)` implementations: `kernel/src/canon.rs:435` (the kernel's), `kernel/src/chazy.rs:446`,
  `engine/src/chart_authoring/virial.rs:31` (subtract the centre of mass) and `registry.rs:496`, `engine/src/edge/floor.rs:53` (do not), plus
  variants in `kernel/src/chart/third_body.rs:75` and `validation/src/chazy.rs:58`. Engine calls `kernel::canon::inertia`; document the no-CoM ones as "after canonicalisation".
- S The Chazy bound `2.8 * base^0.4` is a bare formula in `kernel/src/chazy.rs:382` and `engine/src/chart_authoring/registry/elements.rs:142`.
  `validation/src/drift.rs:151` repeats 65535 (`HORIZON_STEPS_MAX`), also `THETA_REF_STEPS`/`NONE`. Register once.
- N `reversed` (time-reversal map) at `heggie.rs:563` and `logh.rs:294`, called only from `validation/src/reversibility.rs:355`: move to validation.
- N Pair-separation code exists beside `physics::PairGeom`: `detect/collision.rs` `Separations::closest`, `decode/descriptor.rs:71`,
  `escape_rule.rs` `pair_d2`. Bitwise agreement not verified; add one agreement test or route through `PairGeom`.
- N `fn energy` (about 18 copies) and `fn lz` (about 16) in tests and validation. The ones read use the naive form, so they are
  independent oracles; consolidate into `validation::oracle` only where the formula is identical. Keep the Brutus right-hand side separate.
  Three identical `canonical()` one-liners: `validation/src/drift.rs:69`, `measure/benettin.rs:44`, `escape_checks/live.rs:447`.

## Dead paths

- S `DtMax` is folded into `AzCount`/`HgCount`/`LhCount` every step (`az.rs:1108`) but nothing in kernel, engine, gui or render reads
  `.dt_max`; per-step work on the GPU march for validation only. Surface it or make it a watch-only hook.
- S Register entries with no consumer: `diverging_x0_E_0`, `diverging_x0_Lz_0`, `log_floor_dE_reg_max`, `log_floor_dLz_max`,
  `log_floor_rho_ratio` (only in ledger tests and docs); `EPS_E_DEFAULT`/`EPS_L_DEFAULT` aliases (`ledger/src/constants.rs:1852,1858`) are not in `REGISTER`. Delete or wire.
- S About 20 `#[ignore]` tests never run in CI (no `--ignored` in `.github/workflows` or `xtask/src`; checked): the converged Burrau reference to 100
  (`validation/tests/references/brutus.rs:431`) and seven in `heggie_image_closure.rs`. Schedule `--ignored --release` weekly or list them in `plan/KNOWN.md`.
- S `kernel/src/driver/wrapper.rs:154-654` has 17 `pub fn integrate_*` (checked) crossing word, co-march, carried, owned, resumed, k_stop and work;
  `integrate_resumed_owned`, `integrate_carrying_for`, `integrate_word_to`, `integrate_carrying` have no callers outside wrapper and tests. Keep `march()` and an options struct.
- N `az::lc_inverse_unstable` (`az.rs:191`) is kept only to measure its loss; `table::table()`, `Row`, `Built` are used only by tests, and the
  "Aarseth–Zare + time-transformed leapfrog" row is a permanently `NotBuilt` row with a control; `PER_STEP` is an ablation switch in the production watch
  trait with no logH equivalent; `Monitor::delta_*` are test-only. Move to validation or drop.
- N `fixtures/controls_qa_m0_38/embedded_header/` and `fixtures/supersample_images/` have no reference in any `.rs`, `.toml`, workflow or the fixtures README (the
  supersample greps found only unrelated `supersampled_on` in engine). Delete after a last grep. `mirror_step_baseline` test and fixture are a finished one-off migration check: delete.
- Clean: no never-set cfg or feature (the 19 `variant_*` features are consumed by `stage/survey_variants.rs`); no `allow(dead_code)` in occupant/regularisation/physics.

## Spaghetti

- S `regularisation` imports `driver::{advance, carried, failure}` (about 10 imports) and `driver/{cadence,terminal,wrapper}.rs` import
  `regularisation::`: a two-way module cycle; `Carried`'s 14-float layout is hard-coded in `heggie.rs:1377/1394` and `logh.rs:1386/1393`.
  Move `Advance`, `Cadence` and `Carried` into a lower `seam` module both depend on. The occupant-to-driver direction is clean.
- S Files of 1547/1588/1590 lines (`az.rs`, `heggie.rs`, `logh.rs`) split along the same four seams (system, step size, march, seam impl); the split is nearly free once the generic march lands.
- S `ledger/src/constants.rs` is 2239 lines mixing schema/gate, builders, 141 entries and `REGISTER`, and physics tolerances with presentation
  constants (`HUE_WHEEL_*`, `TILT_*`, `SAVED_*_WORDS`, `CURVE_GRID*`). Split into schema, physics, payload, presentation, register.
- S The engine reads register values two ways: `ledger::constants::X.number()` (`engine/src/path/anchor.rs:36,41`, `field/error.rs:60`) and `kernel::generated::constants::*`
  (`path/chain.rs:43`, `path/tilt.rs:31,33`). Pick one.
- N The register's `tau` (escape tolerance 1e-3, `ledger/src/constants.rs:1702`) collides in name with 2π (`shape.rs`, `core::f64::consts::TAU`); rename to `escape_tau`.
  `escape_rule::Closure` (an alias of `Detector`) collides with `driver::closure::Closure`. `driver/closure.rs` imports `chord2` from `welford.rs`.
- N `cadence.rs`: the `Cadence` trait has 14 methods forwarded by hand in `Lent`, `Recorder`, `WordCadence`; a missed forward is a silent default,
  and the trait default `escape_final()` is `true` while `WrapperCadence` defaults live. `resume` (`cadence.rs` ~410) decides whether the wrapper wrote the stored state from
  "`_nhat_lag_*` non-zero" (in-band sentinel, and `escape_rule.rs` makes every rule keep a non-zero lag only for it): add an explicit "written" bit in `_march_bits`.
  `shape(r, m)` is computed three times per macro-step.
- N `regularisation/pairs.rs` holds a measured table as `&'static str` data in kernel `src` (lines 141-285); it belongs in validation or ledger.
- N Kernel tests depend on `validation` (`negative_control!`, `validation::drift`) while validation depends on kernel: a cyclic dev-dependency graph that compiles. Controls belong in a lower crate.

## Soundness

- **B The constants lint is thin.** `xtask/src/lint_constants.rs:13` covers kernel, ledger, engine and flags only `const`/`static` items whose initialiser has a
  digit. Literals in function bodies pass: `engine/src/chart_batch.rs:133-137,237,453,491,552` (1e-13, 1e-9, 1e-12, damping 1e-3),
  `engine/src/path/anchor.rs:468,470,480,533,534`, `path/align.rs:43,310,311,372,374`, `kernel/src/slope.rs:285`, `engine/src/precision/rk45.rs:263`,
  `path/plane.rs:193`; epsilon multipliers (4, 16, 64 × EPSILON) in `rk45.rs:263`, `anchor.rs:257`, `path/mod.rs:701`, `scattering.rs:107`. Fix: flag float literals with an
  exponent or magnitude below 1e-3 in non-test fn bodies of kernel and engine, with a small allow-list, then register the dozen it finds. Test code is exempt by design; list that in `plan/KNOWN.md`.
  The lint's own controls are real. Clean in driver/detect: no tolerances outside 0.0 sentinels; the escape and Chazy constants are registered with reasons.
- S The register gate (`constants.rs:132`) demands a citation and, for thresholds, a measured basis, but `Value::Exact` tolerances need no reason
  (`constants.rs:157`): 41 of 141 are `proposed(...)` with gates "until M2/M3/M7" (23/12/6), including `eps_phys`, `lock_tolerance`, `step_reversal_tol`, `escape_window`, `tau`,
  `delta_sync`. Check whether those gates have passed and promote or re-justify.
- S `kernel/tests/physics.rs:899`: `pair_map_r22`'s control has `expected = ""` (checked), which matches any panic including an unrelated index error; the only empty `expected` in the workspace. Set `expected = "separation"`.
- S The `*_gate` tests' controls (`figure_eight_closure.rs:70-80`, `exact_cases.rs:67`, `burrau_smoke.rs:76`, `reversibility.rs:299`) only relabel an input's expected verdict, which proves the runner's plumbing. The property controls are separate and real; say so in the module docs.
- S `gui` declares no `controls` feature, so `xtask controls` skips it (`xtask/src/controls.rs:627`); its tests are exempt from the control rule. Add the feature or state the exemption.
- N The profile-table controls in `occupant.rs:330-490` mutate a copy of the table and prove the checker, not production; `dtau_mode.rs` and `link_swap.rs` prove the assertion fires, not that the switch is wired. `logh.rs:554` says `run_reversible` is "the plan's assignment, not a measurement" while the profile advertises it true: add a whole-march reversal test or mark it unmeasured.
- N `regularisation/pairs.rs:276-285`: logH and TTL rows give identical numbers for KDK, Yoshida-4, Yoshida-6 and differ only for RK4. Likely genuine (the mode changes only `W`), but it is a suspicious number: read the per-trajectory residuals before treating the rows as independent.
- N Comments of the form "The plan is unclear here; chose ..." (about 10, in `cadence.rs`, `terminal.rs`, `producer.rs`, `carried.rs`, `escape.rs`, `escape_rule.rs`, `budget.rs`, `survey.rs`, `ledger/src/constants.rs`) are decision-log text; `escape_rule.rs:25` quotes the owner with a date. Keep the "don't X: Y breaks" content, delete the rest. Old ids in source: kernel src 135 across 12 files, kernel tests 101, `ledger/src/constants.rs` 506, two in `occupant/mod.rs:207` and the panic string at `advance.rs:490`.
- Clean (checked by the passes): every parity control has a real failing arm (`transcendental_pin`, `real_pinned_bits`, `f32_band_label`, `slope_tiers`, `toolchain_native`); about 70 further control arms read in physics, collision, burrau, energy, hold, virial, figure-eight, Lagrange, Burrau and reversibility are real mutants; no vacuous `assert!(true)` or self-comparison; no `unwrap` in the regularisation slice; one canonicaliser (`kernel/src/canon.rs:823`, generic over f32/f64; `stage/canon.rs` and `engine/src/decode_dispatch.rs:583` are thin entries); one failure writer (`driver/failure.rs`); one sync grid (`regularisation/sync.rs`, shared by `engine/time_coordinate.rs`); no numeric literals in occupant, physics or regularisation `src` outside the survey/field blocks; generated tables all used; ledger does not depend on kernel.
- Not checked: `latch.rs`, `substep.rs`, `nsub_table.rs`, `carried.rs` and `benettin.rs` internals; the controls of the `hold_*`, `sync_quantum`, `budget`, `benettin`, `welford`, `theta` and `wrapper` tests (counted only); CPU-versus-GPU agreement of the escape marks (`is_mark`'s f32 `index * quantum`); the pair-geometry bitwise agreement above.

## Test binaries (before any cleanup PR reports its own)

kernel 2 (`cpu` with about 119 modules, `gpu`), validation 12, engine 6, render 4, xtask 14, gui 2, ledger 1, prin 1. No cleanup below adds one.

## Proposed cleanup: ordered PRs

Each is one theme, with the tests that prove it. Sizes are lines changed (net deletions in brackets). A kernel change that alters WGSL-translated code leaves `kernel-wgsl` red for the Mac to re-emit.

1. **The escape text matches the code** (about 120 lines, docs and comments, no code): contract Part 7 (default rule, `tau` closure-only, stop option off, collision-versus-live-escape rule, resume exists, `ε` gap), pitfalls §2.2 summary, the two stale comments, the tier-versus-default paragraph, parity table adds tier B. Ships with the next escape change rather than alone (CLAUDE.md: no record-only PRs), so fold into 2.
2. **The default rule has a transient guard** (about 80 lines): Fewbody case in `escape_not_transient.rs` with a control; the `unbound() == (e_rel() > 0)` agreement test with a control; `pair_map_r22` `expected` fixed; t = 0 versus cadence agreement test. Tests only, in existing files.
3. **One `land`** (about 150, [about 120 deleted]): lift `land`, `floored` and the vector helpers into `regularisation/{march,vec}.rs`; delete the `over_allowance` re-export and `over_budget`. Proof: the az/heggie/logh seam tests and the figure-eight gate are bit-identical (compare golden hashes before and after); the existing controls stay.
4. **One regularised march** (about 600 net [about 700 deleted]): `RegularisedSystem` trait, generic `interval`/`march_on_work`/`Regularisation` impl, logH onto the blanket stepper dispatch (delete `Slot` and five impls), one Yoshida weight table. Bitwise-identical output is the criterion, written before running; the same suites; split the files along the new seams. Physics review: yes.
5. **The seam module** (about 300): move `Advance`, `Cadence`, `Carried` below both `driver` and `regularisation`; explicit "written" bit instead of the lag sentinel; forward the `Cadence` trait through one macro or a `Deref`-style wrapper. Tests: resume and re-boot bitwise (existing `latch`/`sync_quantum`), a control that omits one forward.
6. **One march entry** (about 400 [about 350 deleted]): wrapper options struct, delete the unused `integrate_*`, delete `Advance::advance_work` once `Journey` calls the kernel loop (with #301 landed, so the engine field is not changed twice); delete the second label writers and `t0`'s collision branch. Tests: the existing producer, hover and field suites; the collision pin moves to the cadence path.
7. **The lint finds function-body tolerances** (about 250): extend `lint_constants.rs`, register what it finds (step-control block, `N_min`, step-budget rate, Chazy exponents, the geometry tolerances in `chart_batch`, `anchor`, `align`, `slope`, `rk45`), delete unused entries and aliases, rename `tau` to `escape_tau`, one engine path to register values, one `inertia`. Controls: a planted literal in a fn body fails, an allow-listed one passes.
8. **Split `ledger/src/constants.rs`** (about 200 moved, no behaviour): schema, physics, payload, presentation, register; require a reason for `Value::Exact` tolerances.
9. **Housekeeping** (about 150 [about 400 deleted]): the orphan fixture directories, `mirror_step_baseline` and its fixture, `heggie_joint` marked validation-only or KNOWN.md line, ignored tests scheduled weekly, `gui` controls feature, the duplicate Burrau and figure-eight assertions, `lc_inverse_unstable` and `pairs.rs` data moved to validation.

Calls worth a second look at the next checkpoint: whether FTLE on the default occupant is wanted now (finding on `heggie_joint`); whether `Edit::Tier` swapping the stepper is intended; whether Euler's debug toggle is wanted; the Burrau table's licence; 41 provisional constants whose gates may already have passed.
