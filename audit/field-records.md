# Audit: the field, its records, the hover trace and placement (slice: field-records)

Reviewed `main` at `9c46c9c` (after the resumable kernel step, PR #291, `Dispatch`/`Lanes` landed). Read-only.
Open PRs that touch this slice: #301 (the GPU as a `Dispatch`), #290 (Trajectory panel on the real engine), #280
(axis repeat; tile reuse), #299/#297/#298 (not this slice). `ONE_MARCH_PLAN.md` (branch `one-march-plan-d3ngaf`) is
the direction of travel; findings it already schedules are marked **[one-march PR n]**.

Method: read `engine/src/field.rs` and `field/*`, `first_slice.rs`, `hover.rs` and `hover/*`, `trajectory.rs`,
`precision/mod.rs`, `field_service.rs`, `ledger/src/payload.rs`, `kernel/src/payload/*`, `kernel/src/encode/place.rs`
and `project.rs`, `gui/src/real/*` and `gui/src/side.rs`; the #301 diff; the plan's C2/C3 sections and `KNOWN.md`.
Counts and "no caller" claims come from `grep` over `crates/`. I did not build or run anything (the nightly toolchain
was still installing when I stopped; nothing below depends on a run). Claims I could not settle by reading are marked
**(unverified)**.

Severity: **B** blocking-quality, **S** should-fix, **N** nit.

---

## 1. Summary: the five things that matter

1. **There are four CPU marches of one sample, and the app uses two of them for the same pixel.** The field's
   (`record::start`/`Journey`, any occupant, any escape rule), the direct Heggie × RK4 march
   (`record::Direct`, via `field::marched`) that `trajectory::Integrated` reads, the kernel wrapper's
   (`first_slice::march`), and the f64 hover march (`hover::path::march64`). Only the first honours the sim key. The
   trajectory panel and the hover line therefore disagree with the field's colour for any non-default pair or rule (B1).
2. **The field is the latent chart only, and ignores sim-key knobs the GUI lets the user edit** (`links`, `chart.mapping`,
   `collision`, `quality`; decode energy target) (B2). That is a gap against C2's "every chart a registered map".
3. **The CPU/GPU split is not yet one march** and #301 widens, not closes, the divergences (section 6). The plan to
   fix it is sound; the order matters (section 8).
4. **Duplicated constants and decisions**: Heggie's step-control values written out twice (kernel `FieldValues`, engine
   `heggie_params`), the horizon-to-march-key decision made in two places, `widen`/`state_of` copied three times, the
   tier → copies/pair decision in several places. `cargo xtask lint constants` cannot see any of them because it reads
   `const`/`static` items only (S1).
5. **Dead and scaffolding code in production paths** that has no caller until #301/PR 3: `Lanes::inline`, the work
   bound, `Poll::Pending`, `Seam`/`March`/`sample_under`/`sample_tapped`, `FieldBackend::field` and the whole
   outcomes-only payload branch, `check_steps` (cannot fire), the `Collision`/`Quality` placeholders (section 4).

---

## 2. Blocking-quality

### B1. The trajectory and hover paths do not march what the field marches
- `trajectory::Integrated` is Heggie × RK4 with the default escape rule whatever the sim key names:
  `trajectory.rs:445-535` (`Integrated::new`/`under` take only `horizon` and `stop_on_escape`; `run` →
  `field::marched` → `record::Direct`, `field.rs:325-343`, `record.rs:225-257`). It is the engine's own known gap
  (`plan/KNOWN.md:123-126`) but it is stated as a limitation of the GPU, when it is a limitation of the trajectory
  provider: the field's `Marcher::carrying` (`field.rs:559`) already marches any pair and rule and returns the same
  carried buffer. Under #290 the Trajectory panel's word, pin and FTLE mark are drawn from this, so a user who
  selects Aarseth–Zare × Yoshida-4 or the Closure escape rule sees a panel for a different integration than the
  picture.
- `hover::trace` marches the f32 line with the sim's pair and rule (`Marcher::traced`, `hover.rs:199`) but the f64
  line with `march64`, whose cadence is `WrapperCadence::with_radius(...)` (`hover/path.rs:104-112`), which is `with_rule` at the type's default rule (`kernel/src/driver/cadence.rs:150-157`): the **default
  escape rule only**, whatever `sim.escape.rule` says. The two halves of one trace end differently on a non-default
  rule, and `Trace::parts_at` reports that as "rounding amplified" when it is a different rule.
- `Walker` (`hover/path.rs:58-100`) forwards 10 of the 13 `Cadence` methods. It omits `escape_final`, `non_finite` and
  `failure`. The kernel documents the hazard (`kernel/src/driver/advance.rs:246-252`: "one left out would compile and
  silently run the default"). Today the omission is probably benign for hover because `integrate_with`'s result is
  discarded (`path.rs:111`, `let _ =`), but it means a regularised non-finite step is not recorded in the f64 cadence
  (`wrapper.rs:267`, `:820` read `failure()`), and the next person who reads the return value gets the default.
  **(unverified: no run)**.
- Smallest fix: `Integrated` takes a `&Marcher`-built provider (carried buffer from `Marcher::carrying`) instead of
  `heggie_params()`; `march64` takes the rule the way `record::start` does (one `match` on `EscapeRule`; the kernel
  already has `EscapeRule<R>` generic over width); replace `Walker`'s hand-forwarding with one kernel combinator
  (`Lent` already forwards everything; add `Tapped<C, T>` beside it, used by `record::Sampling` too: section 3, D3).
  Test: one test over all sixteen pairs × five rules where the f32 hover end state, the f64 hover end state's class and
  the trajectory's `outcome` equal the field's class on a 16×16 window; control: bind the default rule in `march64`.
- Belongs to: one-march PR 1 ("`Marcher`, `trace` reimplemented on `Field`") and #290 for the trajectory half.

### B2. Sim-key knobs the field never reads
`SimConfig` carries `links`, `chart.mapping`, `collision`, `quality`, `lock`, `slice`; the field reads none of them.
`Marcher::new` builds the decode key from a fresh default (`first_slice.rs:95-115`, `Quad::sim_key`, `links:
Links::defaults()`, `collision: Collision::default()`) and `decode_only_with::<Latent<f32>, Defaults>` (`field.rs:603`)
fixes the link type at compile time; the energy target is `None` at every sample (`field.rs:598-604`).
- `sim.links` is editable in the real app (`gui/src/app.rs:860`, `:1189-1191`, the decoder window and the "off default"
  badge) but changes nothing the CPU field draws. `decode_dispatch.rs:910-918` says so in a comment ("empty until the
  requirements that fill them").
- `sim.chart.mapping` is read only by `path/curved.rs:229` and `chart_authoring/virial.rs:57`, never by a decode.
- `Collision {}` and `Quality {}` are empty structs (`contract/sim_config.rs:588-596`): `r_coll` is "user-exposed"
  in the spec and is hard-wired to the default in `uniforms_for` (`first_slice.rs:246-254`) and
  `precision::march_key` (`precision/mod.rs:66-81`).
- The field marches only `Latent<f32>` (`Marcher.quad: Quad<Latent<f32>>`, `field.rs:501-510`; `Marcher::chart()` returns
  `&Latent<f32>`): no shape-sphere, invariant `(L_z, E)`, fixed-k or blend chart reaches a CPU field, though
  `kernel::encode::place` and `chart_authoring` register them. The plan's C2 items "tilt and slice on every chart on the
  real engine" (TASK-M8-48) and "the Manifold view panel on the real engine" (TASK-M8-89) depend on this.
- Smallest fix: make this visible and stop pretending. Either (a) the field decodes through the registered chart
  (`chart_authoring`'s composition → `decode_only_with<C, S>` generic, a `Marcher<C>` or a `Box<dyn Decoder>` chosen once
  per field), with `links` selecting the `Selection`, or (b) until then `Marcher::new` returns
  `FieldError::Unsupported("links off default")` when the sim key asks for what it will not do, so the GUI's badge and
  the picture cannot disagree silently. (b) is a 40-line PR with a test and control; (a) is C2's real work.
  Belongs to: C2's "on the real engine" tasks (TASK-M8-48, M8-89, M8-52).

### B3. `tests/field_record.rs` is 2212 lines of eight different things
It holds the field's record tests (`:1-1100`) and, after them, render-context and shader checks: "a RenderContext whose
sample is the stored SimStateFTLE" (`:1526`), "a validity lane without energy_drift_valid" (`:1679`), "the picture drawn at
time 1234.5 … RenderContext.time" (`:2028`), "a module with a compute entry point fails" / "binding a read_write buffer"
(`:2171-2205`), tile-edge and quad-depth checks (`:1215`, `:1304`), the Y-down picture (`:1428`). These guard the fragment
shader's contract, not the CPU records, and a failure there would be read as a records failure. Move each block to
the test file for the code it guards (`render` tests for the fragment/context checks, the tile tests for edges and
depths) and drop duplicates; do not add test binaries. Same shape, smaller: `tests/first_slice.rs` (2162 lines) holds
the decode cross-checks and Heggie value equality (`:1287-1320`) under one name. Marked B because the control arms in these blocks are the ones the checks job counts, so the
"guards a property" count for records is inflated by tests that guard something else.

---

## 3. Duplicates

| # | Duplicate | Evidence | Sev | Smallest fix |
|---|---|---|---|---|
| D1 | Four ways to march one sample on the CPU (above, B1) | `field::outcome`/`outcome_stopping`/`marched` (`field.rs:287-343`), `Marcher::carrying`/`traced`/`sample`/`copy` (`:552-650`), `record::sample`/`sample_under`/`sample_tapped`/`start` (`record.rs:455-520, 556`), `first_slice::march`/`outcome` (`first_slice.rs:299-320`), `precision::integrate_ic` (f64) | B | One entry per purpose: `record::start` (begin a slot) + `Slot::go`; delete `sample_under`/`sample_tapped` (production callers: none), fold `field::outcome*`/`marched` into `Marcher`; keep `first_slice::march` only as the kernel-wrapper reference in `validation`, not in `engine/src` |
| D2 | Two bind-and-assemble paths for one sample: `sample_with<M: March>` (direct, `Lent` word cadence, `record.rs:822-870`) and `start_with` + `Cad` + `OwnWord` (`record.rs:546-680`) | both do begin → cadence → optional word → `conclude`; `Seam` implements `March` (`:326-334`) but is **never used** in production or tests (`grep Seam::on` finds only kernel's own); `March` has one live impl (`Direct`) | S | Delete `Seam` and the `March` trait; `Direct` becomes a test-only reference in `tests/field_record.rs` (where `check_seam_is_direct` already lives, `:880-910`) |
| D3 | Three hand-forwarded `Cadence` wrappers | `record::Sampling` (`record.rs:932-1064`, all 13 methods), `hover::path::Walker` (`hover/path.rs:58-100`, 10 of 13), kernel `Lent` (`advance.rs:253-310`) | S | `kernel::driver::advance::Tapped<C, T: Tap>`; the kernel's note says every method must be forwarded: one implementation, one place |
| D4 | `Heggie`'s step-control values written twice | `kernel/src/stage/survey.rs:70-85` (`FieldValues::params`: 0.01, 1e-37/1e-300, 0.02, 4e4, 100_000, 4, 64) and `engine/src/field.rs:253-268` (`heggie_params`); held equal by a test (`tests/first_slice.rs:1287-1320`), not constructed from one source | S | `heggie_params()` = `FieldValues::params::<f32>()`; delete the second literal block; then the register question (S1) is one decision |
| D5 | "Sim key → march key" decided twice | `first_slice::uniforms_for` (`:246-254`) and `precision::march_key` (`precision/mod.rs:66-81`) both build `SimUniforms {t_horizon, dt_macro_for, stop_on_escape, ..default}` and `validate` it; plus `uniforms(t)` (`:257`) and `march_key(&SimUniforms)` (`:267`) in first_slice | S | One `Validated::of(&SimConfig)` in `dispatch::validate`; `MarchKey` and `MarchKey64` read it. This is also where `r_coll` (B2) gets read |
| D6 | `widen` Ic<f32>→Ic<f64> ×3, `state_of` ×2 | `hover.rs:139`, `trajectory.rs:568`, `hover/tests.rs:111`; `hover/sample.rs:46` is `precision/mod.rs:240` verbatim; `narrow` in `first_slice.rs:189` is its inverse and is also what `trajectory`/`ftle`/validation import | N | `engine::first_slice::{narrow, widen}` → move both to `kernel::decode` (`Ic::widen`/`Ic::narrow`) |
| D7 | Placement done outside `place` | `kernel/src/encode/place.rs:1-3` says "none has a copy"; `hover.rs:149` (`plane_point`) and `hover/path.rs:233` (`place`) each call `encode` + `project` directly (two copies of the same 4 lines), latent chart only, tolerance 0.0 | S | Hover calls `place` with `Route::Encode` for a chart that has an inverse; when B2(a) lands it works for every chart |
| D8 | Two decodes of one sample in one trace | `hover.rs:199` (`traced` decodes inside) and `:206` (`marcher.decoded(i)`) and a second `bind` (`:209`) after `Marcher::new` already bound the occupant | N | `Marcher::traced64(i, walk)`; one decode, one bind |
| D9 | Three scheduler loops | `FieldService` (`field_service.rs`, worker + epoch + cancel), the browser's `Stepped`+`Progress` (`gui/src/real/stepped.rs`, `progress.rs`), `HoverService` (`hover.rs:305-440`, "the same shape as the field service") | S | **[one-march PR 3]** one `Driver` trait, `side.rs` holds one `Option<Box<dyn Driver>>` (below, D10); `HoverService` reuses the epoch/latest-wins core |
| D10 | `RealSide` holds `service` and `stepped` as two `Option`s and branches on them in 8 places | `gui/src/side.rs:427-429, 693, 737-752, 853-857, 908-910, 934-936, 1156-1160, 1170-1183, 1257` | S | **[one-march PR 3]**; a 60-line `trait FieldDriver { request, restart, settle, drain, is_current, cancel, busy, progress, take_failure }` can land first and removes the 8 `match`es |
| D11 | Tier → pair/copies decided in several places | `field/ensemble.rs:23-30` (`copies`: 0,0,1,3,7,15), `variants.rs:262-275` (`Selection::apply(Edit::Tier)` sets `Regularisation::None` + `stepper_of(default_occupant(t))`), `gui/windows/quality.rs:42`, `SimConfig`'s `Integrator::default()` (Heggie × RK4) | S | One `Tier → Quality {pair, copies}` in `kernel::occupant::table`; the three read it. **(unverified)** that `Tier` moves the field's pair: the field uses `sim.integrator`, so the tier's `Regularisation::None` does not reach `Marcher` |
| D12 | `Marcher::begin` and (on #301) `begin_with_ic` | #301 `field.rs`: `begin_with_ic` builds the full host slot with `(self.occupant.start)` then discards it for the device | S | one `Begun { slot, ic, degenerate, descriptor }` for both, decided in #301's review |
| D13 | Free functions mirroring the trait and `Cpu` | `field::field`, `field::stored`, `field::supersampled` (`field.rs:676-688`) each wrap `Cpu` with the shared pool; `FieldBackend::field` (`:150`) is only used by `field_service.rs:526` and `gui/real/mod.rs:99` for the outcomes-only fallback | N | Delete the three free functions after moving their 5 test callers to `Cpu.stored` |
| D14 | Two outcome types of one name | `field::Outcome {state, detail}` (`field.rs:77`) and `first_slice::Outcome {state, detail, t_end_step}` (`first_slice.rs:278`), plus `outcome_of` | N | delete `first_slice::Outcome` with D1 |

---

## 4. Dead paths and scaffolding without a caller

Every item says what calls it today. Several are the one-march plan's scaffolding and become live in its PR 2/3;
they are listed so they are not mistaken for features, and so the ones the plan does **not** revive can go now.

| # | Item | Evidence | Sev | Action |
|---|---|---|---|---|
| X1 | `check_steps`, `check_horizon_steps`, `FieldError::HorizonTooLong` cannot fire | A key reaches the march only through `uniforms_for` → `validate`, which already refuses `horizon_steps > HORIZON_STEPS_MAX` (`dispatch/validate.rs:410-418`); sync boundaries are `T/Δ_sync ≤ 200·8 = 1600` (`T_HORIZON_MAX` 200, `ledger/src/constants.rs:1647`) and the `none` grid is ≤ 65535 by the same check. The check runs **after** the whole field is marched (`field.rs:407-414`). The test (`tests/field.rs:282`) calls the function directly | S | Delete the check and variant, or move it into `Marcher::new` and make the test reach it through a key that validates (it cannot). Prefer delete |
| X2 | The outcomes-only payload branch | `FieldError::NoRecords`, `is_no_records`, `FieldBackend::field`'s role, `Body::Outcomes`, `Payload::outcomes`, `OUTCOMES_ONLY`, `Payload::of_body`'s second arm (`gui/real/mod.rs:84-100, 118-150, 190-205`; `field_service.rs:40-50, 517-533`). Only test backends implement `FieldBackend` besides `Cpu`, and `Cpu::stored` never fails with `NoRecords`. #301's `Device` keeps records | S | Delete with the trait's `field` method; a backend returns `Stored` or an error. The outcomes-only path also builds its bytes through `engine::synthetic` (the test harness, `real/mod.rs:155-160`) |
| X3 | `Lanes::inline`, `check_work`, `CHUNK_SUBSTEPS`, `Poll::Pending`, `SlotBuffers::swap`, `SlotBuffers::{boundary,common_boundary}`, `Journey`'s work bound / `Resume` / `paused` | production calls only `Lanes::on(pool).advance(.., u32::MAX)` (`field.rs:470`); `Lanes::inline` has no caller (the browser still uses `Progress`); `CHUNK_SUBSTEPS` is read by an example (`examples/dispatch_chunk.rs`) and a doc; `swap` by `tests/marcher.rs`; `SlotBuffers.n` is read by `into_samples` as `let _ = self.n;` (`dispatch.rs:115`, a dead statement) | S | Keep (one-march PR 3 is their caller), but remove `let _ = self.n`, and until PR 3 lands do not add more |
| X4 | `record::Seam`, `trait March`, `sample_under`, `sample_tapped`, `read_params` | `Seam` unused anywhere; `sample_under`'s only caller is a test (`tests/field_record.rs:825-870`); `sample_tapped` has none; `read_params` (`record.rs:154`) is shadowed by `Grid::read` and used by `tests/field_record.rs` and `kernel/tests/benettin.rs`'s own copy | S | Delete (D2) |
| X5 | `occupant::check_cpu` is `let _ = integrator; Ok(())` | `occupant.rs:85-88`; `bind` calls it; `OccupantRefused` has the single GPU variant `NoGpuVariant`, reached only by `check_gpu`, which has no production caller (test and `flat_grid_gpu.rs`) | S | Delete `check_cpu` and the CPU half of the policy test; move `check_gpu`/`OccupantRefused` to the device side (#301). The CPU module should not name the GPU |
| X6 | Placeholders `Collision {}`, `Quality {}` in the sim key | `contract/sim_config.rs:588-596`; never read | S | Either put `r_coll` in `Collision` and read it (B2, D5) or delete both from the sim key |
| X7 | Measurement code in `engine/src/first_slice.rs` | `forward_table_into`, `records`, `records_into`, `evaluate`, `today`, `SliceChart` for `ShapeSphere`/`InvariantLE`, `outcome_of`, `march`, `outcome`: 0 hits in `engine/src`, `gui`, `render` outside the file; callers are `validation/src/{bench,first_slice,gate}` and engine tests | S | Move to `validation`. What stays (`Quad`, `MarchKey`, `uniforms_for`, `narrow`, `HeggieRk4`) is the field's geometry and belongs in `field/` (naming, section 7) |
| X8 | Supersampling has no consumer | `Cpu::supersampled_on`, `field::supersampled`, `Supersampled` are called by tests and `validation/tests/gpu_scenes` only; `render::resolve` (the merge) is fed by nothing in the GUI (`ensemble: 0`, `ensemble_spread` NaN: `gui/real/mod.rs:127-140`) | N | **[one-march PR 3]** (ensemble spread). Keep; note it is a spec'd feature that exists only as a CPU function |
| X9 | `Field::rgba8`, `rgba8_with`, `classes` colour inside `engine::field` | `field.rs:111-146` imports `render::colour::outcome`; `rgba8` has one production caller (`gui/real/mod.rs:552`) | N | Belongs in `render` or `gui`; `engine` then drops its `render::colour` use in this module |
| X10 | Stale known-gap | `plan/KNOWN.md:83-85` says `SimConfig` cannot set the stop option; `Escape.stop_on_escape` exists and the CPU field honours it (`first_slice.rs:246`) | N | Re-word to "the device must read it" once #301's reading of it is verified **(unverified)** |
| X11 | `kernel::payload::drift` (`DriftReadout`, `STOPPED_AT_EVENT`) | defined in the kernel for "the gui's hover readout" (`drift.rs:10-14`); not in the files I traced | N | **(unverified)**; check for a caller before keeping |

---

## 5. Physics core and tolerances (where this slice touches it)

- **Invariants in one place: good.** The dispatch-time label (`kernel::detect::t0`) is applied once (`record::begin`,
  `record.rs:690-735`), the shape readout and Welford samples once (`Boundaries`), the stored record once
  (`conclude`). The hazard is that `Direct` re-implements the begin/conclude call order (D2); the bit-for-bit test
  `the_seams_march_is_the_direct_march_to_a_spent_budget` (`tests/field_record.rs:880`) is what holds the two equal,
  and it holds only the default pair.
- **Tolerances and constants.** `heggie_params` / `FieldValues` (η 0.01, predictive f 0.02, step-budget rate 4·10⁴,
  floor 10⁵, 4 secant tries, 64 halvings, tiny 1e-37) are "calibrations with no value in the register yet" by the
  module's own admission (`field.rs:27-33`, `occupant.rs:17-19`). They decide every pixel's outcome and are not in the
  register with a reason. `cargo xtask lint constants` does not see them because it reads `const`/`static` items only
  (`xtask/src/lint_constants.rs:1-9`); the same holds for `ensemble::copies`' table, `Journey`'s work accounting and
  `heggie_params`' `n_min`. **S1**: add the values to `ledger/src/constants.rs` with their measurement as the reason and
  make the lint also read numeric literals in struct initialisers of `HgParams`/`AzParams`/`LhParams` (smallest: a
  denylist of the field names `eta`, `predictive_f`, `step_budget_rate`, `n_min`, `secant_tries`, `bisect_tries`).
  Physics review recommended: these values set the f32 field's outcome class.
- **Transcendentals.** The slice uses `libm` throughout (`hover.rs` `libm::hypot`, `hover/path.rs` `libm::exp`, `libm::atan2`,
  `libm::acos` in `hover/sample.rs`). `hover/path.rs:215-221` uses `.sqrt()` and `powi` (`:246`) on f64: both are
  correctly rounded or exact in IEEE, so they are not platform-dependent; mention only because
  `kernel::transcendental_pin` would flag `.exp()` and not these. No finding.
- **The narrowing is right and tested** (`narrow` once; `Marcher::decoded_copy` decodes at f64 from the f32 chart widened,
  `field.rs:598-604`). Hover's `ic` (the f32 IC widened) and `ic64` (the decode) are both kept and compared
  (`hover.rs:99-110`). Good: keep.
- **Marked tests that cannot fail (or fail for the wrong reason).**
  - `occupant::every_pair_runs_on_the_cpu_and_on_the_gpu` (`occupant.rs:171-190`) asserts `check_cpu(i).is_ok() &&
    bind(i).is_ok()` where both are `Ok(())` by construction (X5): the CPU half is a tautology. Its control
    (`measured_bad` pairs refused on the "GPU") fails only the `gpu(i).is_ok()` half. The test guards the GPU table
    only. Rename it and drop the CPU assertions, or give the CPU a real policy.
  - `tests/field.rs:282` (`check_steps` at 65536) guards a check that no key reaches (X1).
  - `field_record.rs` blocks listed in B3 guard shader/context contracts under a records name.
  - Every test in the slice does carry a `negative_control!` (I counted: `field.rs` 10/10, `field_record.rs` 22/22,
    `marcher.rs` 5/5, `supersample.rs` 6 tests / 8 controls, `escape_record.rs` 6/6, `hover/tests.rs` 12/12,
    `field_service/tests.rs` 17/17). The ones I read all swap or break the property named in their message
    (rows flipped, a word moved, one ulp, an off-by-one step); none is a bare panic. I did **not** run them.
- **Cancel and progress are wrong at E > 0** (also found by the one-march plan): `Cpu::supersampled_on` passes no
  `Cancel` (`field.rs:479-491`), so a supersampled field is uncancellable; `Cancel::expect` is `w·h` while `tick` is per
  slot. Not a bug at E = 0 (the only value the app uses). **[one-march PR 3]**.
- **Hover marches the pixel on the CPU always.** On the GPU tier (#301) the pixel's colour is the GPU's and the hover
  outcome is the CPU's; `Trace.outcome` can differ from the pixel by the CPU↔GPU flip fraction and the panel will
  report it without saying so. Needs the divergence flag in section 6 and a footer note.

---

## 6. CPU/GPU divergence beyond the kernel dispatch (main and #301)

Main has one production `FieldBackend` (the CPU). #301 adds `field/device.rs` with `Device<M: Marching>`. What differs, all
above the kernel's `march_ordinary`:

| Divergence | CPU (`Lanes`) | GPU (#301 `Device`) | Where #301 | Is it in the plan? |
|---|---|---|---|---|
| Escape rule | all five (`record.rs:556`) | Fewbody only, refuses the rest (`device.rs` `advance`) | refused with a message | one-march PR 2 |
| Word / `last_symbol` | marched | `FGW_UNBOUND`; a stain that reads the word reads "invalid" | `device.rs` `Sampled { word: FGW_UNBOUND }` | PR 2 |
| FTLE shadow | failed shadow (`has_ftle: false`) | failed shadow too, and `FieldKey.tier` differs | `gui/real/mod.rs:179,214` hard-code `has_ftle: false` in two places | PR 2 |
| Step counts (`t_end_step`, Welford, `closure_step`) | sync boundaries for regularised pairs | macro-step grid | `device.rs` doc ("on the survey's macro-step grid") but `Marcher::read` carries the **host** grid spacing, so `t_end_fraction` is read against the wrong grid for GPU records | PR 2 should assert; **S** until then |
| Grid shape | any `w × h` | whole quads (`grid_of`, spare lanes marched with a stop at 0) | `device.rs` | PR 2 |
| Pairs | 16 | 16 through `plain_entry`; `HostLanes` uses `plain_lane`, another entry than `Lanes` | `device.rs` `HostLanes` | PR 2: `HostLanes` becomes a second CPU march of the pair (**D1 again**) unless it is deleted in favour of `Lanes` |
| Cancel | per slot (`Lanes::advance`) | per submitted row of quads | `device.rs` | PR 2 |
| Scheduler | `FieldService` thread or `Stepped` | `FieldService`'s `Backends{cpu,gpu}`, `FieldKey.tier`, the fallback in `side.rs` | `field_service.rs` diff | the plan **deletes** `Backends`, `TileKey::on` and the fallback; #301 lands them first |
| Masses for the read side | each record's own descriptor (`Record::read`) | first record's masses, one frame uniform (`gui/real/mod.rs:127-139`, `inputs()` parses `ic[0..12]`) | main already | **S2** below |
| Hover / trajectory | CPU f32 + f64 | the same CPU march (B1) | — | PR 1 |

**S2: energy drift on a chart that moves the masses is wrong past the first sample.** `gui/real/mod.rs:127-139` reads
`masses` from the first record's descriptor bytes and hands one set to the read side, while `Record::read`
(`record.rs:92-102`) correctly uses each record's own. The code comment says so ("wrong past the first sample on a
chart that moves the masses"). The latent chart's plane can move the mass coordinates. The read-side `SimState`
(`energy_drift`, `Lz_drift`) is therefore wrong on the GPU draw path and right on the CPU `Record::read` path. Fix:
the shader reads `m` from the record's descriptor (it already has the buffer); or the frame uniform is removed. Test:
a 2-sample window with two mass ratios; assert the drawn drift per pixel equals `Record::read`'s; control: first
record's masses. **[one-march table: "Masses for energy drift"].**

---

## 7. Spaghetti, naming and structure

- **`first_slice` names the wrong thing.** It is the field's geometry (`Quad`, `MarchKey`, `uniforms_for`, `narrow`,
  `HeggieRk4`, imported by `field.rs`, `trajectory.rs`, `tile.rs`, `precision/mod.rs`) and a measurement harness
  (X7). Its doc is headed by four historical requirement ids (`first_slice.rs:1-9`). Rename the surviving half
  `field/quad.rs` + `field/key.rs`, delete the rest (N, but unblocks D1, D5, X7).
- **Circular module dependencies inside `engine`.** `field::occupant::Bound.march64` is a function pointer to
  `hover::path::march64` (`occupant.rs:125-131`), and `hover` imports `field::{Marcher, occupant::bind, record::Tap}`
  (`hover.rs:40-42`). `field` therefore names its own consumer; the f64 march is a method of the hover trace, not of the
  occupant. Move `march64` next to `precision::integrate_ic_rule` (the f64 march lives in `precision`) and have `Bound`
  carry only the f32 `start` (S).
- **`engine → render` for a colour.** `field.rs:42,121-146` (X9). `engine` also hosts `contract::stain` for the same
  reason, so this is not new, but the field's data type should not know the palette.
- **The test harness is in the production path.** `field/record.rs:112-124` writes record bytes through
  `crate::synthetic::{simstate_words, ic_words}`; `gui/real/mod.rs:155-160` builds a real payload with
  `engine::synthetic::Synthetic`. `synthetic.rs`'s own header says "before any physics exists". Rename (`payload_bytes`)
  and move the writers (`simstate_words`, `ic_words`, `simstate_from_words`, 747 lines in the file) next to the ledger's
  offsets (`ledger::gen::rust::offsets`); keep the `Synthetic` set as test support (S).
- **`SimStateFTLE` in the field record when there is never an FTLE.** `record::TIER = Tier::FULL` with a failed shadow
  (`record.rs:1-60`); the full tier's extra words are stored and uploaded for every sample to say "invalid". The
  one-march plan's "shadow is a slot layout option" is the fix; until then it is 2× the upload (N, measure before
  claiming).
- **Hand-written byte parsing in the GUI.** `gui/real/mod.rs:127-134` reads `f32`s out of `RecordBytes.ic` by offset
  `4k`; the ledger has the offsets (`ledger::gen::rust::offsets`). One accessor on `RecordBytes` (S).
- **Two files named like each other**: `field.rs` beside `field/` (module `field` contains function `field`, struct
  `Field`, trait `FieldBackend`, struct `Cpu`): the 689-line root mixes the public data types, the CPU backend, the
  `Marcher` and four march helpers. After D1, split into `field/mod.rs` (types), `field/cpu.rs` (the backend),
  `field/marcher.rs` (N).
- **Historical ids in comments.** `ledger/src/payload.rs` has 120 requirement/ruling ids in comments (`grep -c`),
  `kernel/src/payload/generated.rs` 45 (generated: fix the generator's text, not the file), `first_slice.rs` 9,
  `trajectory.rs` 8, `field.rs` 2 (`R-565` at `:271` and the module note). CLAUDE.md calls them historical labels;
  they are noise that reads as authority. A mechanical sweep (N); the ledger's module note should say in plain words what
  each range citation is, since `NON_NEGATIVE`/`SIGNED`/`DECLARED` use the ids as the citation text the generator
  checks, so the sweep must keep the citation and drop only the ids in prose.
- **Test-binary count.** `crates/engine/tests` has 138 top-level files plus 6 explicit `[[test]]` entries
  (`engine/Cargo.toml:49-77`); `kernel` 119, `render` 73, `gui` 6, `validation` 3. Each file is a link step. A cleanup PR
  that merges the field/record/first-slice/trace files into fewer behaviour-named ones would cut link steps (not
  measured); it reports the before/after count in its body.

---

## 8. Gaps against the plan and design

| Gap | Plan/design | State on main | Task |
|---|---|---|---|
| Field decodes only the latent chart | C2: "every chart is a registered map", TASK-M8-48/89 on the real engine | `Marcher` is `Latent<f32>` (B2) | M8-48, M8-89 |
| `links`, mapping, `r_coll`, `E*` unread | gui state contract; plan's decoder window on the real engine (TASK-M8-52) | B2 | M8-52 |
| Trajectory on the real integrator for any pair | TASK-M3-67 "the trajectory interface on the real integrator" | Heggie × RK4 only (B1) | M3-67 |
| Hover f64 line honours the escape rule | one-march 3.1 | default rule (B1) | M8-09 |
| Hover in the browser "under the same budget" | PLAN C3 (hover bullet) | done (`gui/real/hover.rs:1-35`, inline path) | — |
| Trace drawn in the real app | PLAN C3 trace bullet | `engine::hover` exists; the figure's draw is listed as not done in `KNOWN.md:137` | KNOWN |
| FTLE on the CPU field | TASK-M4-13; one-march PR 2 | no shadow (`has_ftle: false`); `engine::ftle::lambda_at` is test-only | M4-13 |
| Ensemble spread, agreement, quad reductions | spec'd render side | `ensemble_spread` is NaN per frame; no producer (X8) | one-march PR 3 |
| Progressive copies | one-march | none | PR 3 |
| `Precision ring` for the Inspector | TASK-M3-19 | present (`precision/mod.rs`) with the f64 key duplicated (D5) | — |

---

## 9. Proposed cleanup: an ordered list of PRs

Each is one theme; sizes are net lines changed; every one has its own test and a control, and no new test binary.
Order is chosen so no PR is rewritten by a later one, and so #301 and the one-march PRs 2-3 rebase on a smaller
surface. Nothing here is a process-only PR.

1. **One decision for the march key and Heggie's values** (~120 lines; D4, D5, S1, X6 part). `Validated::of(&SimConfig)`
   gives both `MarchKey` and `MarchKey64`; `heggie_params()` = `FieldValues::params::<f32>()`; the values move into the
   register with the measurement as the reason; `r_coll` is read from `Collision` (or the empty structs deleted).
   Tests: `heggie_params` equals the register by construction (the old field-by-field test is deleted); control:
   a changed register value changes a pixel class on a fixture window. *Physics review (values).*
2. **Trajectory and hover march what the field marches** (~250 lines; B1, D8, D6, D3). `Integrated` built from
   `Marcher::carrying`; `march64` takes the escape rule; `Tapped` combinator in the kernel replaces `Walker`'s
   forwarding; `widen`/`narrow` on `Ic`. Tests: sixteen pairs × five rules, f32 hover = trajectory = field class;
   control: default rule bound. *Physics review.* Land before #290 is merged or tell #290.
3. **Delete what cannot be called** (~-600 lines; X1, X2, X4, X5, `let _ = self.n`, D2, D13, D14). `Seam`, `March`,
   `sample_under`, `sample_tapped`, `check_steps`, the outcomes-only branch, `check_cpu`, the free `field*` functions.
   Tests: the existing ones that still guard something; the tautological CPU half of the pair test goes. Report
   test-binary count before and after.
4. **The field says what it will not do** (~60 lines; B2(b)). `Marcher::new` returns a labelled refusal when
   `links` is off default or `mapping` is `Linear`; the footer shows it. Test: refusal per knob; control: a default key
   is not refused. (Interim, so the GUI cannot lie.)
5. **Test files by behaviour** (~±0 lines moved; B3, test-binary count). `field_record.rs` split along the fault line
   in B3; the render-context and shader blocks move to `render`'s tests; dedupe. Controls kept.
6. **`first_slice` becomes `field::{quad,key}`; measurement moves to `validation`** (~400 lines moved; X7, section 7).
   Mechanical; does the id sweep for the touched files.
7. **`FieldDriver` trait in the GUI** (~150 lines; D10). Collapses the 8 `service`/`stepped` branches so one-march
   PR 3 deletes one implementation, not two halves of eight functions. Test: both drivers through one test body;
   control: a driver that ignores the epoch shows a stale frame.
8. **Placement through `place`** (~100 lines; D7, spaghetti circular dependency). Hover uses `place`; `march64` moves to
   `precision`; `field::occupant` stops naming `hover`. Test: hover point equals `place`'s on Latent; control: tolerance 1.
9. **The read side's masses per record** (~80 lines; S2). Test and control in section 6.
10. **Then #301 and one-march PRs 2-3**, rebased on the above; #301's `HostLanes`/`Backends` review against D1 and
    "delete `Backends`" in the plan before it merges, not after.
11. **B2(a): the field decodes the registered chart** (C2 work, not a cleanup; sized by its task).

Items 1-3 and 9 touch physics-adjacent code (values, march wiring, read side) and want a physics review. Items 5-8 and 10
are mechanical or GUI-side.

---

## 10. What is good (keep)

- `Dispatch`/`Slot`/`Journey`: the resumable step is a clean seam, its documentation says what not to change, and
  partition-invariance is tested bit for bit (`tests/marcher.rs`).
- Records are written once by the kernel's own writers (`monitored`, `failed_shadow`) and read back through the ledger's
  generated read side; there is no second layout.
- `ensemble::halton` computes with exact integers (`ensemble.rs:42-52`), with the reason beside it.
- The field service's key/epoch contract and its controls (`field_service/tests.rs`).
- `place` is a good single function with a stated metric; the problem is only that hover does not use it.
