# Architecture audit, second pass

Started 2026-12-03T14:16Z. Read-only on the code. Based on main at `eacd8a4`. Measured on 4 cores, the pinned nightly, debug
info off (`CARGO_PROFILE_DEV_DEBUG=0`, `CARGO_PROFILE_TEST_DEBUG=0`). "Measured" means I ran it. "Counted" means a script or grep
over the tree. "Read" means I (or a reading agent, appendices A to G) compared both bodies. "Suspected" means same subject
and matching names, bodies not compared line by line: nothing marked suspected should be deleted before it is read.

## Summary

1. Of the earlier audit's findings, none is closed on main. Findings 4 to 7 are in flight and not re-planned here. Test binaries
   went **up**, from 877 to **897** (kernel 222, engine 187, validation 165, xtask 140, render 119, gui 52, prin 11, ledger 1).
2. Measured on kernel: one binary instead of 222 cuts a relink after touching `real.rs` from **45 s wall / 163 CPU-s to 12.6 s /
   14 CPU-s**, and the cold test build from 130 s / 456 CPU-s to about 48 s. I merged the kernel's test files into one binary in
   a scratch copy: it compiled after two mechanical edits and lists 1,768 tests.
3. Tests that repeat other tests are the bulk of the test code. The `qa_TASK-*` files are, for the most part, a second suite for the
   same subject as a behaviour-named file (same `check_*` helpers, same test names with a `qa_` prefix). Read and confirmed
   removable: about 12,000 lines across the crates; a further 40,000 to 60,000 lines are suspected (section 2.2).
4. No test I read loses a control: every kept test has a `negative_control!` (or the GUI's `rejects` arm). Where a kept test's
   control is weaker than the removed one's, the appendix says which control to keep.
5. Helper copies: `fn root()` in 132 files, a private PRNG in 138 files (the library's `SplitMix` exists), `rejects` copied in 44 GUI
   test files, 42 `#[path]` includes of one scratch helper. A leaf `testkit` crate (earlier finding 1) is still the way to remove them.
6. New finding, kernel: **three parallel copies of the regularised march** (`az.rs`, `heggie.rs`, `logh.rs`, 4,127 lines).
   `land` is byte-identical in all three after renaming (53 lines each); `interval`, `march`, `march_on`, `step_size`, the `Params`,
   `Count`, `Advanced`, `Watch` and `Config` shapes are the same pattern. Size L, physics risk; it is the largest code duplication.
7. New finding: 141 public items in kernel, engine, render, gui and prin are used only by tests (counted); 14 engine modules
   (3,100 lines) are still not reached from the app.
8. Two tests pin retired behaviour: `retired_link_fixture.rs` (kernel, 391 lines, with `src/decode/retired.rs`) and
   `qa_TASK-M2-41.rs`'s chain of old schema-hash constants (about 700 lines).
9. Proposed as nine PRs, one crate or one concern each (section 5). Biggest gain per risk: merge kernel tests into one binary, then
   delete confirmed subsets, then the shared helpers.
10. Nothing was built on the GPU or the Mac. Where I could not measure, I say so.

---

## 1. The earlier audit's findings, today

| # | Finding | State on main | Evidence |
|---|---|---|---|
| 1 | `testkit` leaf crate, cut the `validation` dev-dependency cycle | **Open** | No `crates/testkit`. Kernel, engine, ledger, render, prin and xtask still dev-depend on `validation` (`crates/kernel/Cargo.toml:30`, `engine:39`, `ledger:20`, `render:53`, `prin:15`, `xtask/Cargo.toml:45`). `xtask/src/deps.rs` is 837 lines and still holds `compile_check` (line 515) and `check_copy` (542). Cold kernel test build still compiles validation (14.7 CPU-s), engine (10.5), render (10.2), naga, wgpu-core, dashu-int (9.3). 221 of 225 kernel test files mention `validation`. |
| 2 | Fewer test binaries | **Open, worse** | 897 binaries (was 877). Only `ledger` has one binary (`autotests = false`). CI builds the tests once and runs six shards (partly addresses finding 15, not this). Measurement in section 2.4. |
| 3 | CI-text tests | **Open** | 32 files in `xtask/tests` read `.github` or `scripts/`: 31,457 lines (was 31,300), against 5,598 lines of workflows and scripts. Owner's call, unchanged. |
| 4 | Kernel build-dependency on `ledger` | **Open, in flight** | `crates/kernel/build.rs` still `use ledger as _;`; `Cargo.toml:24-25`. |
| 5 | Mock copies the store; production reads the mock | **Open, in flight** | `gui/src/mock/mod.rs:428-505` still implements `apply`, `undo`, `redo`, `end_key`; `real/mod.rs:33,401,415`, `windows/profiler.rs:546`, `windows/inspector.rs:479`, `web.rs:82`, `capture.rs:331-431` still use `mock::`. |
| 6 | Four copies of the GPU-backend choice | **Open, in flight** | `gui/src/mock/canvas.rs:44`, `validation/src/gpu.rs:52,93`, `xtask/src/golden.rs:759`, `xtask/src/screenshot.rs:713`. |
| 7 | Two JCS writers | **Open, in flight** | `engine/src/contract/canonical.rs:94,151`, `render/src/print/graph.rs:590,616`; the two `quote` bodies are identical (counted by normalised body). `ryu` still in both manifests. |
| 8 | `xtask` carries the graphics stack | **Open** | `xtask/Cargo.toml:22-36` still has egui, egui-wgpu, wgpu, naga, png, pollster. |
| 9 | Fault injection in library source | **Open** | 96 `cfg(feature = "controls")` sites in non-test source by my count (engine 52, render 25, kernel 11, validation 6, prin 2; the first audit's 115 used another filter, so do not read this as a fall). |
| 10 | Duplicated test helpers | **Open** | `fn root()` in 132 files (xtask tests 34, validation 57, engine 17, render 13, ledger 9, kernel 1), 212 `#[path]` attributes, `scratch.rs` included 42 times, a private PRNG in 138 files. |
| 11 | Test modules inside the GUI library | **Open** | `gui/src` holds 36,839 non-test lines and 63,729 test lines; `lib.rs` still declares them. |
| 12 | `*Real` trait ladder | **Open, low priority** | Use counts now: `LinkReal` 827, `PayloadReal` 415, `AzReal` 262, `WrapperReal` 164, `AdvanceReal` 100, `StepReal` 79, `EscapeReal` 41, `ChazyReal` 32, `ReadoutReal` 13. |
| 13 | `render/build.rs` compiles library modules twice | **Open** | `render/build.rs:25-37` (147 lines) still `#[path]`-includes five modules. |
| 14 | Unwired engine modules | **Partly fixed** | 14 modules, 3,091 lines, are not reached from engine, gui or prin (earlier: 14, 4,200). `computed_axes` is now wired; `f_col` is new. Unwired: `embed_payload` 346, `flat_grid` 562, `time_coordinate` 495, `points_of_interest` 324, `fixtures` 274, `statistic` 199, `export` 181, `variants` 163, `ftle` 121, `bringup` 111, `backwards_table_extended` 107, `forward_table` 94, `structural` 95, `f_col` 53. |
| 15 | CI shape | **Partly fixed** | Tests now built once and run in six shards. Whether a test runs in two jobs is still not measured. |

---

## 2. Test duplication

The detail, with test names, both bodies' shared assertions and the control check, is in the appendices (one per reading agent,
copied verbatim except for formatting). This section ranks it and gives the shape.

### 2.1 What the pattern is

A `qa_TASK-*` file is not a repeat of a crate's unit tests: the kernel has no unit tests under `src`. It is a **second,
independently written suite for the same subject** as a behaviour-named file (`payload_real.rs` and `qa_TASK-M0-14.rs`;
`nsub.rs` and `qa_TASK-M3-03.rs`; `profile.rs` and three `qa_TASK-M0-18*.rs` in prin). Both suites define the same
`check_*` helpers and often the same test names. The overlap is therefore "same property, different or identical inputs".
Each reading agent labelled a pair confirmed (strict subset, every assertion of the removed test covered by the kept one),
partial (fold named assertions into the keeper first), or suspected.

### 2.2 Totals by crate (counted lines, confirmed removable, suspected)

| Crate | Test files / binaries | Test lines | `qa_*` files / lines | Confirmed removable | Suspected more |
|---|---:|---:|---:|---:|---:|
| kernel | 222 | 179,081 | 99 / 68,738 | about 5,300 (A 1,800, B 1,180, C 2,300) plus 1,100 partial | 3,000-4,000 (C), more in A and B |
| engine | 187 | 104,806 | 53 / 31,553 | about 850 subsets, 1,300 profile suites, 3,500 partial | engine total up to 6,000 |
| render | 119 | 79,389 | 48 / 30,118 | about 1,400 | 8,000-10,000 |
| ledger | 1 (85 modules) | 41,171 | 41 / 21,180 | about 1,500 (450 + 300 + 500 + 700 old-hash chain) | 5,000-6,000 |
| prin | 11 | 5,630 | 8 / 3,124 | about 1,300 | 300 |
| validation | 165 | 67,865 | 70 / 22,596 | about 2,900 | not stated |
| gui | 52 (+105 modules in `src`) | 41,424 (+63,729) | 47 / 38,831 | 7,300-10,000 (the 7 files with 10 to 13 of 15 to 17 tests paired) | 12,000-22,000 |
| xtask | 140 | 69,048 | 79 | 4,000-6,000 | |

The confirmed column is only what was read. The suspected column needs one read per pair, and the gain is conditional.
The ranking of the largest confirmed items:

1. gui `qa_TASK-M6-29, 31, 33, 34, 36, 38, 39` against `crates/gui/src/tests/*` (10.3 k lines, 8k-9.5k removable after fold-ins). 26 test names are identical after dropping `qa_`.
2. engine `src/contract/tests/profile_v1.rs` (2,102 lines) against `qa_TASK-M0-17.rs` (2,365): two telemetry-profile suites, about 1,300 lines removable. prin `profile.rs` against `qa_TASK-M0-18*.rs`: about 1,300.
3. kernel `qa_TASK-M3-09` against `collision.rs` (770), `qa_TASK-M3-11` against `readout.rs` and `shape_live.rs` (485 read plus about 1,000 suspected), `qa_TASK-M3-08` against `heggie_system.rs` (450), `qa_TASK-M3-03` against `nsub.rs` (270), `qa_TASK-M3-13` against `welford.rs` (250).
4. kernel `shape_sphere.rs:1096-1497` against `qa_TASK-M2-43.rs` (about 400); `qa_TASK-M2-38*` against `nav_stop.rs` (about 350); `energy_axes.rs` against `qa_TASK-M2-37.rs` (about 330).
5. validation: child-process timeout tested four times (`src/spawn.rs`, `qa_TASK-M0-26`, `_gone`, `_r217`; about 650); `literature_import.rs` against `qa_TASK-M2-20.rs` (430); `convergence.rs`, `gate_report.rs`, `qa_TASK-M0-05` (410).
6. kernel payload group: `payload_real.rs` (264 lines, strict subset of `qa_TASK-M0-14*`), `payload_sizes.rs` (about 340 of 397 lines), `payload_pack.rs` (about 320) against `qa_TASK-M0-10/11/12`; `word.rs` against `qa_TASK-M1-02*` (205).
7. ledger: sixteen copies of "the checked-in generated file equals the emitter's output" (arctan, circle, nsub, steppers, prelude and others); one loop over all emitters replaces them (450-550 lines).
8. xtask workflow-text pairs (`ci_wsl_cache.rs` against `qa_win_wsl_cache.rs`, `wsl_mask.rs` against `qa_wsl_mask.rs`, `ci_win_retry.rs` against `qa_TASK-M0-61*`): flagged only, because these are the owner's security rules. Merge keeping the union of arms.

Spot check I made myself: `payload_real.rs` has two tests, `payload_real_generic` and `payload_real_generic_descriptor`, each with a
control (lines 252 and 259), and its `check_instantiated` and `check_descriptor` are the helpers the `qa_TASK-M0-14*` pair also define.

### 2.3 Tests that pin internals or today's bits

| Where | What | Proposal |
|---|---|---|
| `kernel/tests/retired_link_fixture.rs` (391) with `kernel/src/decode/retired.rs`, and the old-record tests in engine (`field.rs`, `golden_frame.rs`, `lookup.rs`, `qa_TASK-M2-23.rs`) | bit pins for retired links: a compatibility path, which the owner's rules rule out | Delete as one PR; fallback is to keep `latent_conversion.rs` and drop only the bit-pinned arm. Another audit covers compatibility code; listed so the PR is not missed. |
| `ledger/tests/all/qa_TASK-M2-41.rs` | about ten historical schema-hash constants and eight `..._is_the_one_change` tests, about 700 lines | Keep one test that the current hash equals the emitter's; delete the chain. |
| `render` `field_ramp_node.rs` (177 KB of `*_before.txt`), `field_source.rs`, `declared_code.rs` | oracles of old generator text | Keep behavioural assertions, drop text snapshots. |
| `engine` `producer.rs` `writers_exist_in_source`, `writers_single_in_source` | grep source text; break on a rename | Replace with a behaviour check or delete; `writers_are_single` cannot fail from a code change (control only on its own table). |
| `gui` `outcome_legend_recorded.rs` (51), `qa_TASK-M6-55` pixel literals | literal shares and pixels | Delete the first; check the second against the `src` twin. |
| `validation/src/gpu.rs` fuzz-set FNV fingerprint; constant pins of a 600 s timeout and a 5 s grace | pins a value, not a property | `qa_TASK-M0-44` already has the behavioural check. |
| `kernel` z=0 decode is checked four times | only the bit pin is brittle to a reordering of arithmetic | Keep `golden_anchors.rs` and `real_pinned_bits.rs` (anchors); owner decides on the other three. |
| `kernel/tests/mirror_step_removed.rs` | still tests live behaviour; only the name is stale | Rename `encode_beta_full_circle.rs`. |
| `validation/tests/mirror_step_baseline.rs` (622) | transition record | Owner to judge. |

### 2.4 Binaries, and what merging them gains (measured)

Test binaries per crate, with test lines (counted from `cargo metadata`): kernel 222 (179 k), engine 187 (105 k), validation 165
(68 k), xtask 140 (69 k), render 119 (79 k), gui 52 (41 k, plus 105 library test modules), prin 11 (5.6 k), ledger 1 (41 k).

**Experiment.** I copied main to a scratch directory, set `autotests = false`, wrote one `tests/all.rs` that declares all 221
top-level files as `#[path]` modules, deleted four inner `#![allow(non_snake_case)]` lines (moved to the root) and turned 17
`mod decode_support;` lines into `use crate::decode_support;` with one `mod` at the root. That was the whole change; it compiled after
two build attempts. Nothing was run, so I do not claim that the merged binary passes.

| Measure (kernel, `cargo test -p kernel --no-run`) | 222 binaries | 1 binary | Change |
|---|---:|---:|---:|
| Cold: wall | 130 s | 48 s | -63 % |
| Cold: CPU-seconds, whole build (kernel units) | 456 (285) | not summed separately | |
| After `touch crates/kernel/src/real.rs`: wall | 45 s | 12.6 s | -72 % |
| After the touch: CPU-seconds | 163 (kernel units 158 across 227 units) | 14 (kernel 1 unit) | -91 % |
| Test count listed | 1,787 by pattern | 1,768 by `--list` | 19 differ: check before merging (likely `#[test]` inside macros, strings or `cfg`) |

The cold numbers for the merged run reuse the dependencies already built by the baseline, so they understate the saving a little for
the first build and are comparable for the rebuild. The relink floor is the figure that matters per edit.

**Proposed merge (one binary per behaviour, GPU and process-spawning apart).** The reading agents' counts, from their own reads:

| Crate | Now | Proposed | Binaries that must stay apart |
|---|---:|---:|---|
| kernel | 222 | 2-3 (`all`, and `gpu` if any file needs a device) | none found; no test sets an environment variable |
| engine | 187 | 16-20 | `gpu_agreement`, `gpu_render`, `process_spawning` (spawns cargo or git), `goldens`, `measurements` (long runs) |
| render | 119 | 3 (`cpu`, `gpu`, `teardown`) | `teardown` re-executes itself and kills children, `#![cfg(unix)]`; watch `other_peoples_shaders.rs` (global gate state) |
| validation | 165 | about 40 | process-group tests (signals and re-exec), GPU files, control-only targets, `#[ignore]` runs |
| xtask | 140 | about 10 | `jobq` with the jobq qa files (timing), `contain`, `build_kernel` with `kernel_cache`, `web_skeleton` (needs node), `controls` and `ci_partition` (env var, cargo) |
| gui | 52 | 2-3 | `binary.rs` and the env-var launch test (`process`) |
| prin | 11 | 3 | none |
| ledger | 1 (85 modules) | 1 (about 45 modules) | already done; `layout.rs` is the orphan check to copy |

The mechanics that need a decision: `.config/nextest.toml` names binaries in `binary_id(...)` filters, which must follow the merge;
`cargo xtask controls` pairs a test with its control by last path segment across all targets already, so no name clash is
added; the 42 `#[path]` includes of `scratch.rs` become one module per binary. Test binaries merged this way keep one process
per test under nextest, so statics are not shared; `OnceLock` caches and one `thread_local` in the engine are the only globals.

The merge target names (behaviour, not task id) are in the appendices: for kernel for example `payload`, `decode`, `encode`, `energy_axes`,
`shape_sphere`, `nav_stop`, `heggie`, `collision`, `readout`, `nsub`, `welford`, `benettin`.

**Order:** (a) merge binaries first (mechanical, no assertion changes), because it makes (b) cheap to review; (b) delete
confirmed subsets, folding in the named assertions first; (c) collapse helpers into a shared module; (d) read the suspected pairs.

### 2.5 Helper code copied between files

| Helper | Copies | Note |
|---|---:|---|
| `fn root()` | 132 files | 10 variants in xtask; validation 57, xtask tests 34, engine 17, render 13, ledger 9 |
| `fn bits` | 70 files | 20 differing in engine; six of those flatten `Decoded<f64>` |
| `fn scratch` | 46 files | `validation/tests/support/scratch.rs` is `#[path]`-included in 42 binaries, 25 of them xtask's |
| private PRNG | 138 files name one | engine: 10 SplitMix64, 3 xorshift; kernel: 6; validation: 8; `validation::decode_f32_eps::SplitMix` exists |
| GUI test helpers `rejects`, `press`, `settle`, `layout`, `headless`, `key_event`, `Rig` | 7 to 44 copies; `rejects` in 44 of 52 files | `src/tests` has a support module; `tests/` has none |
| kernel precision trait with f32/f64 impls | 11 files, about 475 lines | `tests/decode_support/mod.rs` shows the shared-module pattern |
| render `gpu()` | 36 files | `root()` 13, `read()` 10, `scratch()` 6 with its own atomic counter |
| engine `fn wgsl()` | 20 | |
| `#[allow(dead_code)]` | 26 in non-test code too, plus 105+ in tests | each binary compiles a support file and uses part |

The control for a shared helper is that breaking it must fail every user; a single test of the helper with its own control is enough
because the users cannot compile without it.


### 2.6 The fold map: no `qa_*` file remains

Rule for every `qa_*` test: **DELETE** where a normal (non-qa) test already checks the same property, naming that test; **MOVE** into
the behaviour-named file for its subject where nothing normal checks it, taking its control with it. A `qa_*` file that holds only
controls for tests in another file has its controls moved next to those tests. After the fold no `qa_*` file remains, and the
rule "write no new qa file" is enforced by the existing orphan check.

**What is established and what is a default.** I generated the full per-test list mechanically (appendix F, every one of the 457 `qa_*`
files and 2,802 tests): a qa test whose name, with the `qa_` prefix and task number dropped, equals a normal test's name, or whose
words overlap one at 0.6 or more, is marked `DELETE?` with that twin; every other test is marked `MOVE` to the normal file whose
names overlap most. **`DELETE?` is a candidate, not a verdict**: bodies were not compared. The reading agents compared bodies for the
pairs listed in section 2.2 and the appendices (those are confirmed, or marked partial with the assertions to fold in first). A
mechanical `MOVE` is the safe default: it loses nothing, and a duplicate that survives the move is found and deleted when the
tests are in the same file. So the rule for each per-crate PR is: move first, then delete duplicates that sit side by side, one
reviewable commit each, keeping the control that fails on the stricter assertion.

Counts (qa files, qa tests, `DELETE?` by name, `MOVE` default, qa lines). The delete figures are candidates; confirmed lines
removable are in 2.2.

| Crate | qa files | qa tests | `DELETE?` (twin by name) | `MOVE` (no twin by name) | qa lines |
|---|---:|---:|---:|---:|---:|
| ledger | 41 | 265 | 36 | 229 | 21,221 |
| prin | 9 | 45 | 15 | 30 | 3,156 |
| xtask | 84 | 385 | 39 | 346 | 30,237 |
| validation | 76 | 273 | 12 | 261 | 23,237 |
| render | 48 | 318 | 51 | 267 | 30,166 |
| gui | 47 | 499 | 112 | 387 | 38,878 |
| engine | 53 | 368 | 94 | 274 | 31,606 |
| kernel | 99 | 649 | 200 | 449 | 68,837 |
| **all** | **457** | **2,802** | **559** | **2,243** | **247,338** |

Name overlap understates the duplication: the reading agents found most pairs share a subject and helpers while the test names differ
(the engine and kernel reports find far more than the name match; the GUI's 183 likely twins against 112 here).

Qa files that are only controls for another file's tests (the `foreign controls` column in appendix F: a `negative_control!` naming
a test that is not defined in that file, so the control must move to sit with its test): 39 files. The check is mechanical and
may include a test defined by a macro; read before moving. Example: `crates/prin/tests/qa_TASK-M0-01_controls.rs` (24 lines, two
controls, no tests).

**Order of per-crate PRs.** Ledger, prin and xtask first: they are already one binary or small, their qa files have the most
mechanical twins (generated-file equality, profile, workflow text), and none depends on the chart restructure. Then
validation and render, then gui (no chart dependency, largest confirmed gain). Kernel and engine last, after the chart
restructure's deletions land (the plan's one chart system in `plan/PLAN.md`): it removes and renames chart-related tests
(`chart_tilt`, `saved_chart*`, `chart_*`, the `qa_TASK-M2-5*`/`M2-6*`/`M2-7*` files, the engine's chart authoring tests), and folding qa tests into files about
to be deleted is wasted work. The kernel's non-chart groups (payload, word, collision, nsub, welford, heggie, readout) do not wait.

1. **Ledger** (41 qa files): one loop for the 16 generated-file equalities; the old-hash chain (about 700 lines); `qa_TASK-M2-33` into `display_names`, `qa_TASK-M0-35` into `layout_static` after folding three overlap cases.
2. **prin** (9): `profile.rs` takes the three `qa_TASK-M0-18*` files after the stricter assertions are folded in; `qa_TASK-M0-51` into `profile.rs`; the controls-only file next to the tests it guards.
3. **xtask** (84): per section 2.2 item 8, pairs merged keeping the union of arms; the owner reads the workflow-text pairs.
4. **validation** (76) and **render** (48): as listed in 2.2.
5. **gui** (47), starting with the seven files with 10 to 13 of their tests paired.
6. **engine** (53) then **kernel** (99), after the chart restructure's deletions, except the kernel groups named above.

Each PR: the same multiset of test names (qa prefix stripped, deleted ones listed in the PR), the same control pairs from
`cargo xtask controls --list --package <crate>` minus the controls of deleted tests (named in the PR, with the surviving control that
covers the same property), and the crate's tests with and without `--features controls`.

---

## 3. New architectural findings

### 3.1 Three copies of the regularised march (kernel) , size L

`crates/kernel/src/regularisation/az.rs` (1,335 lines), `heggie.rs` (1,396), `logh.rs` (1,396). Each defines, with its own
prefix: a `Stepper` trait (`az.rs:553`, `heggie.rs:647`, `logh.rs:534`), `Params`, `Count`, `Advanced`, a `Watch` trait
(`az.rs:728`, `heggie.rs:805`, `logh.rs:792`), `step_size`, `Landing`, `land`, `interval`, `march`, `march_on`, a `Config` trait
and `advance_seam`. Evidence:

- `land` (`az.rs:918`, `heggie.rs:934`, `logh.rs:914`) has the same normalised body in all three: 53 lines of secant retakes then
  bisection (found by hashing function bodies after stripping whitespace and comments).
- After renaming the prefixes, `heggie` and `logh` share 144 long lines, `az` and `heggie` 104, `az` and `logh` 95, of about 1,000
  each. The `Stepper` and `Params`/`Count`/`Advanced` blocks differ by 277 diff lines out of about 210 and 270.

**Proposal:** one generic `march` over a small `Chart` trait (state types, `regularised_step`, `step_size`, entry) in a new
`regularisation/march.rs`; keep each file's physics (the Hamiltonian, the stepper, register and reverse). **Benefit:** roughly
1,000-1,500 lines, one place for the landing logic, which the pitfalls call out (do not shrink the step at close approach). **Risk:**
high: this is the integrator and runs on the GPU. Generic code must emit identical SPIR-V and give bitwise identical results.
**Test showing no regression:** the existing `az.rs`, `heggie*.rs`, `logh*.rs` and `physics.rs` tests, the figure-eight and Burrau
anchors, and a bitwise comparison of the integrator's output on a fixed set of states before and after (the goldens). The WGSL
check needs a re-emit on the Mac. Do this after the test merge, one regularisation at a time, `land` first (S).

### 3.2 `retired.rs` and the retired-link fixture, size S-M

See 2.3. `kernel/src/decode/retired.rs` plus the tests that pin it. Benefit: one module and about 391 test lines, and the engine
old-record tests.

### 3.3 Public items used only by tests, size M

Counted by a script: 141 public `fn`, `struct`, `enum` items in kernel, engine, render, gui and prin source, whose name occurs once
outside test files (the definition). Largest groups: `kernel/src/stage/fragment.rs` (7, the `decode_*_defaults` set; also five
`project_*_defaults` that occur once in the whole workspace), `driver/monitor.rs` (4, `delta_e_*`), `render/assemble.rs` (4),
`render/assemble/matters.rs` (4), `engine/backwards_table.rs` (3), `flat_grid.rs` (3), `chart_batch.rs` (3), `chart_authoring/native.rs` (3),
`kernel/stage/parity.rs` (6 including `heggie_rk4_step`, `kdk_step`, `rk4_step`), `render/colour/site_blend.rs` (3), `colour/swatch.rs`
(3), `codegen/eject.rs` (3). Caveat: the count cannot see a call through a trait or a macro, and the GPU entry points are
named in WGSL, so each item needs a look. Proposal: for each, either wire it, make it `#[cfg(test)]`, or delete it. The 22 items that
occur exactly once in the whole workspace are the safest: `project_latent_defaults`, `project_shape_sphere_defaults`,
`project_invariant_le_defaults`, `project_invariant_lk_defaults`, `decode_free_states`, `decode_invariant_states`,
`heggie_rk4_step`, `masses_inverse`, `param_map`, `field_outcomes`, `solve_grid`, `apex_height`, `true_values`,
`with_second_sheet`, `restore_allowed`, `BANDING_BOUND_STATUS`, `MAX_SITES`, `ACCEPTANCE_LEVEL`, `CLAIMED_RATIO`, `production_end`,
`PRECISION`, and one more in `stage/fragment.rs`. Benefit: fewer concepts; I did not size the lines.

### 3.4 Small copies found by function-body hashing, size S

Normalised bodies of eight lines or more that occur in two or more non-test source files (the list is short, which is itself a
result: logic is mostly not copy-pasted outside 3.1):

| Where | Lines each | Proposal |
|---|---:|---|
| `xtask/src/lint_constants.rs:189` `collect` and `xtask/src/lint_no_alloc.rs:99` `collect` | 14 | one shared source-walk |
| `render/src/pipeline_cache.rs:425` `buffer_entry` and `render/src/bind.rs:711` `entry` | 11 | one |
| `validation/src/paths.rs:18` `plain` and `xtask/src/bin/stand_in/plain.rs:15` `plain` | 11 | one |
| `gui/src/real/stain.rs:270` `poll` and `gui/src/stain/standing.rs:205` `poll` | 8 | one |
| `engine/src/decode_dispatch.rs:111` `buffer` and `flat_grid.rs:322` `buffer` | 8 | one |
| `validation/src/gate/lagrange.rs:442` `flags` and `gate/figure_eight.rs:638` `flags` | 8 | one |
| `validation/src/oklab.rs:209` and `shape_roundtrip.rs:75` `input` | 10 | one |

The `ledger/src/constants.rs:474` and `:1535` pair is generated-style code; leave it.

### 3.5 Layering and indirection

- **No inverted dependency found.** Workspace edges (from `cargo metadata`): `engine` to `kernel`, `ledger`, `render`; `gui` to `engine`;
  `prin` to `engine`; `validation` to all four; `xtask` to `ledger`; every crate but `gui` dev-depends on `validation`; `kernel`
  build-depends on `ledger`. `gui` has no dev-dependency on `validation`.
- **Indirection that carries weight: none removable.** The `*Real` bundles (finding 12) are bounds, not layers. The three
  `bringup` modules and the three registries are different things (earlier audit, unchanged).
- **gui production code reading the mock** is finding 5, in flight; `mock/` is 2,587 lines against `real/` 1,344.

### 3.6 Build cost

- Kernel tests are the single largest cost: of 456 CPU-s cold, 285 are the 227 kernel units; touch-relink is 45 s of which 41 s
  is the 222 test links. Section 2.4.
- `xtask` still builds egui, wgpu and naga for every `cargo xtask` (finding 8).
- `kernel`'s `build.rs` makes ledger edits rebuild the kernel (finding 4, in flight).
- `render/build.rs` compiles five library modules a second time (finding 13).
- I did not measure the GUI (not built here) or validation's own links.

---

## 4. Not recommended, and why

- Deleting any physics anchor, golden, CPU/GPU agreement test or control: none is proposed.
- A single binary for all of `validation` or engine: GPU, process-spawning and long-run tests keep their own binary.
- Sharing code between `validation`'s independent references (`heggie.rs`, `az.rs`, `logh.rs`, `chazy.rs`) and the kernel: they are
  independent on purpose, as before.
- Merging `stain_wires_acyclic` with `qa_stain_wires_acyclic_property` (example test against property test) and
  `validate_before_resolve` with its twin (opposite directions): read, not duplicates. Also not duplicates: the two Burrau 3-4-5
  tests in `qa_TASK-M2-16` and `-18`, and `qa_TASK-M4-27` against `cross_backend`.

---

## 5. Proposed PRs

Each is one crate or one concern. "No-regression test" is always: the same multiset of test names after stripping the module path
(`cargo nextest list --message-format json`), the same pairs in `cargo xtask controls --list --package <crate>`, plus the named check.

| PR | Crate / concern | Change | Benefit | Risk | Size |
|---|---|---|---|---|---|
| A | kernel tests | One binary (`tests/all.rs`), shared support modules once, orphan check like ledger's `layout.rs`; update `.config/nextest.toml` | 222 binaries to 1-3; relink 45 s to 13 s (measured), 163 to 14 CPU-s | low, mechanical; check the 19 test-count difference first; check `discipline_lint.rs` and files reading their own path | M |
| B | kernel tests | Delete confirmed subsets after folding the named assertions in (payload group, word, links, nsub, welford, collision, heggie_system, shape_sphere, nav_stop, energy_axes, seed, exponential_sinc, readout); rename `mirror_step_removed.rs` | about 5,000 lines | each fold-in must keep the control; the kept test's control is named in the appendix | M |
| C | kernel tests | Shared `decode_support`-style module for the precision trait (475 lines), PRNG, uniforms, seam helpers (175) | about 800 lines | low | S |
| D | engine tests | Merge into 16-20 binaries (list in section 2.4); delete the confirmed subsets and the two telemetry-profile suite overlap | 187 binaries to about 18, about 2,500 lines confirmed | `process_spawning`, GPU and `measurements` keep their own binaries | M |
| E | render, prin, ledger tests | render 119 to 3; prin 11 to 3; ledger modules 85 to about 45; one loop for generated-file equality (16 tests); drop the old-hash chain | 115 binaries, about 4,000 lines confirmed | `teardown` stays alone | M |
| F | validation tests | 165 to about 40; one child-process-timeout suite; `literature_import` and `convergence` merges | 125 binaries, about 2,900 lines | process-group tests apart | M |
| G | gui tests | 52 to 2-3; shared `rejects` and rig helpers; fold the seven qa files into `src/tests` | 8,000-10,000 lines, 50 binaries | the live-drag check (value rises each frame) must be folded in; the console and profiler Escape test stays as the superset | M |
| H | xtask tests | 140 to about 10; one `root`, `read`, `edited` helper; merge the workflow-text pairs keeping the union of arms; owner confirms the CI text pairs first | 130 binaries, 4,000-6,000 lines | owner's rules: no rule or arm may go | M |
| I | kernel source | One generic march for az, heggie, logh (3.1), starting with `land` | 1,000-1,500 lines | physics; bitwise goldens; WGSL re-emit on the Mac | L |

Not scheduled: 3.3 (items used only by tests) and 3.4 (small copies) go with whichever PR touches the file; the earlier findings
1, 3, 8, 9, 11, 12 and 13 stand as written in the first audit.

Order: A, then B and C together, then D, E, F in any order, then G and H, with I last. Finding 1 (the `testkit` crate) is best done
after A, because the merged kernel binary makes the one cycle cheaper to change.

---

## Appendices: what each reading agent found

The reports below are the working notes of seven read-only passes. Where a line says "V" both bodies were read; "S" means same
subject and names with bodies not compared. They are kept in full so each removal can be checked before it is made. Kernel
reports use approximate line counts (about 10 %).



## Appendix A. kernel tests: payload, word, links and early qa files

## Kernel test duplication audit, part A (crates/kernel/tests)

Scope: qa_TASK-M0-*, qa_TASK-M1-*, qa_TASK-M2-01 .. 30 (25 files in M2; M2-106 left out as out of range) and the
behaviour-named files that overlap them. Read-only; nothing under the repo changed, no cargo run.

How to read this: "CONFIRMED" = I read both bodies and every assertion of the removable test is covered by the kept one
(or the leftover is listed to fold in). "PARTIAL" = same property, different inputs or one extra assertion each way; I
name what to fold. "SUSPECTED" = parallel suite (same check_* names, same subject), bodies only sampled; do not delete on
this alone. Line counts are spans of the test, its helpers that nothing else uses, its constants and its negative_control!
block; they are approximate (+-10%).

Not found in this scope: no unit tests under crates/kernel/src (grep for #[test]/cfg(test): none), so no qa_ file repeats
a src unit test. No `fn root`, `fn scratch` or `fn masses` copies in the qa_ files. The real helper copies are in section C.

### Group sizes (qa_ files in scope)
| group | files | tests | negative_control! | lines |
|---|---|---|---|---|
| M0 payload layout, pack, sizes (09,10,10_r288,11,11_r321,12,14,14_descriptor) | 8 | 48 | 69 | 3982 |
| M0-13 GPU layout (CPU/GPU agreement; do not touch) | 1 | 9 | 9 | 801 |
| M1 (01,02,02_any_word,08,11,11_config) | 6 | 40 | 54 | 3902 |
| M2 links, decode, energy (01,02,02_m01_sum,03,03_axis,04,05,06,07,07_edge) | 10 | 74 | 92 | 9422 |
| M2 shape, seed, pair maps (08,09,10,11,12,13) | 6 | 61 | 69 | 6011 |
| M2 encode (15,16,17,18,20) | 5 | 37 | 42 | 3989 |
| M2 misc (22,24,28,30) | 4 | 16 | 20 | 1873 |
Total about 30 000 lines. Every kept test named below has its own negative_control! (checked per finding).

### A. Findings, ranked by lines removable

#### A1. payload_sizes.rs is a strict subset of qa_TASK-M0-11 + M0-11_r321 (+ M0-10/M0-11 bit checks): about 340 of 397 lines. CONFIRMED
- payload_sizes.rs:continuation_table_rust_equals_payload_section_3 (l.233) and :continuation_table_out_of_range (l.375).
  Same property as qa_TASK-M0-11.rs:qa_continuation_table_rust_equals_payload_section_3_letter_table (l.565) and
  qa_TASK-M0-11_r321.rs:qa_continuation_table_out_of_range_{release_masks_and_clamps (l.180), debug_asserts (l.190)}.
  Shared assertions: inverse/cont_symbol/predecessor/continuation_index tables equal payload section 3, "the inverse cell
  holds 3", release reads cell `& 3` / `min(d,2)`, debug asserts trip for symbols 4.. and digits 3... M0-11_r321 is the
  superset (64 symbols x 21 digits, boundaries, cfg split into two tests).
  Stays: the qa_ ones. Their controls exist and bite (RELEASE_REF/DEBUG_REF mutants, `expected = "CONTINUATION_INDEX[2][3]"`,
  "holds 3, the inverse cell"). Removable: 5+12+43 (tables) + 9+13+65+31 (out of range) + Tables/consts ~25 = ~205 lines.
- payload_sizes.rs:fgw_accessors_read_w_bits_25_to_31 (l.168): `read(word(length))` for 0,1,40,76,127 equals
  qa_TASK-M0-11.rs:qa_fgw_accessors_every_length_over_any_payload (l.455), which runs every length 0..127 over random
  payloads. Stays: M0-11 (control exists, `expected = "reads (length_raw, truncated, prefix)"`). Removable ~41 lines.
- payload_sizes.rs:payload_sizes_icdescriptor_is_64_bytes_with_declared_padding_and_no_e0 (l.58): size 64, `_pad` at 48
  size 16, no E_0 field. All three are in qa_TASK-M0-11.rs:qa_payload_sizes_icdescriptor_members_are_section_3_6_and_declared_padding
  (l.147), which also pins every offset and `_tail`, with six controls. Removable ~48 lines.
- payload_sizes.rs:payload_sizes_descriptor_bits_10_to_14_are_zero (l.134, ~40 lines): PARTIAL. M0-11's
  qa_payload_sizes_descriptor_bits_10_to_15_never_written (l.333) covers bits 10..15 for every packer and setter. Fold in
  two assertions: `pack_packed_a` with u32::MAX in every field (the masking) and "I_max's write keeps every other bit"
  (`wide & !0x7c00 == w & !0x7c00`). Then drop the rest.

#### A2. payload_pack.rs repeats qa_TASK-M0-10 / M0-10_r288 (the two files are parallel suites with the same helper names): about 320 lines removable from payload_pack.rs. CONFIRMED (one PARTIAL noted)
Removable from payload_pack.rs, kept in qa_TASK-M0-10.rs (all have a control that bites):
- sd_accessors_extract_exactly_their_bits (l.83) = qa M0-10 sd_accessors_qa_each_reads_exactly_its_bits (l.117). Same TABLE,
  same "only bit b set, field reads exactly its range" loop. ~49 lines incl. TABLE and `accessor`.
- state_codes_decode_and_6_7_are_finished_and_untrusted (l.207) = qa M0-10 state_codes_qa_reserved_are_finished_and_untrusted
  (l.325): same resolved/running/failed/finished by code 0..7; qa also sets every high bit and asserts "one class". ~40 lines.
- roundtrip_ctl_fails_on_every_flipped_bit (l.317), roundtrip_ctl_property_every_flip_of_every_descriptor_fails (l.329),
  roundtrip_ctl_fails_where_the_recorded_check_passed (l.380): all inside qa M0-10 roundtrip_ctl_qa_property_every_bit_of_every_word
  (l.477: every one of 32 flips plus reserved bits 10..15, over random fields including I_max and departed) and
  roundtrip_ctl_qa_recorded_pitfall_9_pass_now_fails (l.525: the masked forks, and that the recorded check passes them).
  payload_pack's "contaminated" cases (`|1<<10`, `|0x1f<<10`) are flips of bits 10..14 on a clean word with I_max 0, so they
  are covered. ~120 lines (check_flips, fields_ctl, from_bits_ctl, check_contaminated, 3 tests, 3 controls).
- dmin_unset_property_no_valid_input_packs_to_zero (l.584) = qa dmin_unset_qa_property_no_valid_input_stores_zero (l.776),
  which also asserts "finite never stored as unset". ~24 lines.
- dmin_unset_test_reads_bits (l.983) = qa dmin_unset_qa_test_reads_bits (l.820): same loop over all 65 536 d_min halves. ~17.
- dmin_unset_counter_frames_are_separate (l.957) and dmin_unset_counter_roundtrip_repack_counts_nothing (l.921) are inside
  qa M0-10_r288 dmin_unset_qa_r294_frames_count_separately (l.425, 7-step interleave through three packers) and
  dmin_unset_qa_r288_roundtrip_repack_counts_nothing (l.494, eight contaminated halves, frame unchanged). ~70 lines.
Opposite direction, removable from qa files (payload_pack stays):
- qa M0-10 f16_pairs_qa_within_epsilon_over_65504 (l.569, ~66 lines): payload_pack f16_pairs_round_trip_within_f16_epsilon
  checks the same property with a tighter bound (half an ulp, not a full ulp). PARTIAL: fold in qa's uniform
  `-65504.0..=65504.0` strategy and the `b.is_finite()` assert (2 lines).
- qa M0-10 reserved_bits_qa_zero_with_every_field_at_max (l.377, ~54 lines) is inside qa M0-11 descriptor_bits_10_to_15_never_written
  (grid over all fields x levels x departed x D_MINS, plus every setter with 0..u32::MAX). PARTIAL: add f32::MAX to M0-11's
  D_MINS, then drop. The two extra controls on bit 15 are reproduced by M0-11's `descriptor_bit_15_*` controls.
- qa M0-12 qa_m012_state_predicates_classify_every_code (l.62, ~27 lines): same code<=2 / ==3 / >=4 / one-class loop as
  qa M0-10 state_codes_qa_*. Keep qa_m012_state_constants_are_payload_section_2s (the STATE_* constants; nothing else names
  them) and move it to the M0-10 target.
- qa M0-10_r288 dmin_unset_qa_r294_read_returns_nan_then_negative (l.205, ~35 lines) reads `DminCounters::read` after real
  release stores; payload_pack dmin_unset_counter_methods_read checks the same (nan, negative) order after increments, plus
  `default()`. PARTIAL: the swapped-pair control of the qa test is the only extra; fold it in or keep both (small).
Kept and not duplicated: the f16 exactness / rounding / special bits, debug-assert trips, release path, counters under threads,
no-static scan, time-fraction guard.

#### A3. payload_real.rs is covered by qa_TASK-M0-14 + M0-14_descriptor: whole file, 264 lines. CONFIRMED
- payload_real.rs:payload_real_generic (l.162) and payload_real_generic_descriptor (l.222).
  Assertions: member sizes widen with the Real (`size == reals * w`) and fixed members stay (4/2 B); the generated row equals
  size_of/align_of; sizes follow `(reals*w + 40).next_multiple_of(8)`; hard-coded f64 offsets
  [192, 240, 256 ... 312]; DoubleF64 rows 584 / 392 / 208; descriptor members widen, `_pad` is 16 B at `12*w`; descriptor
  sizes 64/112/208.
  All are in qa_TASK-M0-14.rs:{qa_payload_layouts_at_f32_and_f64_are_payload_s1 (l.143, every offset at f32 and f64 plus `_tail`),
  qa_payload_width_follows_the_real (l.347), qa_payload_rows_are_the_width_function (l.439)} and
  qa_TASK-M0-14_descriptor.rs:{qa_descriptor_layout_is_generation_root_3_6 (l.156), qa_descriptor_rows_are_the_width_function (l.286)}.
  Stays: the qa_ ones (controls bite: f64 held to the f32 layout, DoubleF64 at an f64 width). Fold in one assertion:
  `R::NAME == row.real` for f32/f64 (payload_real's check_instantiated). Net removable ~260 lines.

#### A4. payload_layout.rs partly inside qa_TASK-M0-09 (and M0-14): about 150 of 269 lines. CONFIRMED
- payload_layout_offsets_match_payload_section_1 (l.114, with the FTLE offset table, ftle_offsets, base_offsets, base_expected;
  ~110 lines): qa_TASK-M0-09.rs:qa_payload_layout_every_offset_and_type_from_section_1 (l.156) checks every offset and every
  type and that size_of equals the sum of the fields, for both structs. payload_layout's table even stops at `_nhat_lag_2`
  (misses `_dmin_d2`, `_march_bits`), so it is the weaker one.
- closure_fields_are_f32_and_u16_in_both_variants (l.232, ~19): types of closure_min/closure_step are the `f32`/`u16` rows of
  the same M0-09 test.
- icdescriptor_names_are_rho_mag_and_lambda_mag (l.259, ~22): M0-09 qa_icdescriptor_names_offsets_and_word_element (l.333)
  asserts the 12 names in order at offsets 4*i, 64 B, no rho0_mag/rho1_mag, and FreeGroupWord is `[u32; 4]`.
- payload_layout_sizes_are_176_128_and_8_aligned (l.~128, ~35): PARTIAL. 176/128 and align 8 are in M0-09
  qa_payload_layout_widths_are_the_corpus_quotes (l.255) and M0-14. Fold in `FreeGroupWord (16, 16)` and
  `ICDescriptor (64, 4)` alignment assertions. Keep payload_layout_memory_rows_match_payload_section_7 (GB figures; unique).

#### A5. qa_TASK-M1-02 / M1-02_any_word vs word.rs: about 330 lines, split between the two files. CONFIRMED where marked
- word.rs:word_decode_agrees_with_fgw_symbol_on_any_word (l.533) and ...past_the_cap (l.590), about 112 lines with their
  helpers and the decode_wrapping control: asserts `fgw_decode(w) == [fgw_symbol(w,k)]` on arbitrary words (including length
  77..127). qa_TASK-M1-02_any_word.rs:word_any_qa_decode_matches_reference (l.121) and word_any_qa_every_length (l.187) assert
  decode == an independent reference AND fgw_symbol == the same reference, per k, plus FGW_NO_SYMBOL past the end, over any
  word and every length 0..127. Transitive, strictly stronger. Stays: M1-02_any_word (controls `decode_uncapped`,
  `symbol_unmasked` bite). Removable from word.rs: ~112.
- word.rs:word_accessors_rust_at_lengths_0_1_76_127 (l.730) vs qa M1-02 word_accessor_names_qa_rust_lengths_0_1_76_127
  (l.697): same four lengths, same six accessors (length_raw, truncated, reduced_length_valid, reduced_length, retained prefix,
  last_symbol_valid). Keep word.rs's `accessors()` helper (the GPU agree test uses it); remove the test+control: ~23 lines.
  Keep the qa test.
- word.rs:truncated_word_validity_rust_fixture (l.672) vs qa M1-02 truncated_word_validity_qa_fixture_recomputed (l.653):
  both read fixtures/words/truncated.txt, check the stream appends to the stored word, flags, retained prefix 76, decode ==
  prefix. word.rs adds `fgw_symbol` over the prefix. PARTIAL, ~39 lines removable; fold the fgw_symbol loop into the qa test.
  Keep word.rs's `fixture()` (the GPU test uses it).
- word.rs:word_roundtrip_random_reduced_words (l.168) vs qa M1-02 word_roundtrip_qa_random_reduced_words (l.243): word.rs
  asserts packs-as-Horner, length/truncated/prefix, decode, fgw_symbol, FGW_NO_SYMBOL past the end, reduced length valid,
  packed_a other bits kept, prev and last_symbol mirror: a superset. Remove the qa test (~70 lines with generator and control);
  fold in its length weighting (`Just(0), Just(1), Just(75), Just(76)`) and "decode of the reference-packed word". PARTIAL.
- word_decode_reduced_{random,fixed}_streams (word.rs l.389/465) vs qa word_decode_reduced_qa_random_streams (l.467) and
  _long_streams_with_cap (l.514): SUSPECTED, same names, same property (decode(append(s)) = free reduction); not read to the
  end. About 130 lines in word.rs if confirmed.

#### A6. qa_TASK-M2-22 supersedes uv_ic_space.rs (143 lines). CONFIRMED, one PARTIAL
- uv_ic_space.rs:{uv_ic_space_centre_is_z0 (l.~36), uv_ic_space_corner_is_z0_minus_q1_minus_q2 (l.~54),
  uv_ic_space_addresses_are_non_negative_at_any_z0 (l.~99)} versus qa_TASK-M2-22.rs:{qa_uv_ic_space_centre_and_corner (l.58),
  qa_uv_ic_space_centre_is_z0_at_f32 (l.98), qa_uv_ic_space_addresses_unsigned_at_any_z0 (l.159)}: same three claims (UV (1/2,1/2)
  = z0, UV (0,0)/(1,1) = z0 -/+ q1 -/+ q2, the address of a view point is its own (s,t) and non-negative at any z0). The qa_
  versions use 12 random charts across shifts +-1e6 and zooms, add f32, a depth-3 quad sweep and "offset independent of z0".
  Gap to fold in: uv_ic_space asserts the corners with `assert_eq!` (bit equal) and on a `zoomed(0.125)` chart; qa uses 1e-15
  relative. Add the exact `assert_eq!` for the unzoomed corners. Both have bite-checked controls. Removable ~140 lines.

#### A7. qa_TASK-M2-01 vs links.rs (same suite, 3249 lines together). PARTIAL overall; two CONFIRMED pieces
- CONFIRMED: qa_chart_constants_values (qa M2-01 l.1743) and qa_chart_constants_named_not_written (l.1846, with its literal
  scanner, ~150 lines) repeat links.rs:chart_constants_values (l.1169, nine constants including EPS_M01; qa has eight) and
  chart_constants_source_scan (+ _reads_both_module_forms, l.~1250-1381). Same claim: generated constants equal the spec at
  f32/f64, and no float literal equal to a chart constant sits in decode/encode sources. Stays: links.rs (9 values, scanner
  self-test). Removable from qa: ~150 lines.
- CONFIRMED the other way: links.rs:link_selection_defaults_resolve_by_name (l.~1134, ~30 lines) is the first half of
  qa_link_selection_defaults (l.1687), whose `check_defaults` is word for word the same and which adds the decode of each
  default and a swapped selection. Remove the links.rs test.
- PARTIAL, left to a human merge: coverage of every entry, constraint, round trip, log-det, C1 exist in both with different
  checkers (C1: links.rs measures the derivative kink against an allowance along D_ACROSS lines; qa compares the jump at h and
  h/10 at c_points). Each has a control. Unique to qa: forward = docs formula, encode interval/simplex, log-det value on the
  whole domain. Unique to links.rs: log-det finite, half-max, evidence. Merge into links.rs, one C1 checker kept (the qa one is
  scale-free; the links.rs one needs hand-made allowances).

#### A8. decode_blocks.rs vs qa_TASK-M2-02: CONFIRMED for one test, SUSPECTED for the rest
- decode_blocks.rs:decode_alpha_orientation (l.1482, `check_orientation`, ~70 lines with its `swapped` control) is the same
  property as qa_TASK-M2-02.rs:qa_alpha_orientation (l.1335): ‖r1-r0‖ falls and ‖lambda‖ rises with z_alpha, and ‖rho~‖ - ‖lambda~‖
  changes sign at pi/4. qa runs a wider grid and more masses (incl. +-40 and from_masses extremes) with a bite-checked control
  ("‖rho~‖ = sin alpha must fail"). Remove the decode_blocks one.
- units: decode_blocks.rs:units_dimensionless (l.~1550) measures real total mass and I on decoded points; qa_units passes literals
  (G, M, I) to `check_units`, so it tests nothing about the decoder. Keep decode_blocks's, and drop qa_units' body to a
  call of the real measurement (its control is on the literals, not the decoder).
- decode_m01_tiny_* / decode_mass_m01_* (decode_blocks) vs qa_m01_tiny/_reach/_margin/_onset/_precisions and
  qa_TASK-M2-02_m01_sum (qa_m01_one_rounded_sum, qa_m01_crossings): SUSPECTED, same names (check_tag, check_one_sum). qa_TASK-M2-02_m01_sum also
  shares fixtures with qa_TASK-M2-48 (outside this scope). Not read.

#### A9. Parallel suites to merge, each pair PARTIAL or SUSPECTED (same check_* names, same claims, different inputs)
Read enough to say "same claim, different grid"; do not delete one wholesale without the fold-in step.
| qa_ file | behaviour file | what I read | note |
|---|---|---|---|
| M2-04 (993 L) | energy_norm.rs (876 L) | check_earlier, check_chart_flag, check_collision, check_target(s), check_off(s), check_zero | qa is wider on collision (zero momenta, six E*, "through a decode" tag, no NaN) and chart flag (bits equal plain decode); energy_norm is wider on infeasible/target outcomes over four mass links. Each side has assertions the other lacks. Merge into energy_norm.rs; ~400 lines saved after merge. |
| M2-05 (690) | chart_latent.rs (374) | names + check_corners/check_affine | affine slice, zoom, axis-aligned sweep, validate all in both (dyadic grid vs proptest). ~250 saved. |
| M2-09 (1118) | invariant_construction.rs (1356), chart_invariant.rs | seed tie and largest | tie: the `for a,b: n[a]=n[b]=hi; chooser == SEEDS[a]` loop is identical (~12 lines removable, CONFIRMED); largest/fallback/degenerate/decoded and targets/infeasible are the same claims on different fixtures. |
| M1-11 + _config (1776) | theta.rs (1165) + readout.rs theta_* | check_start/passage/ic_inside | same claims (starts at 0, pole passage holds, run ending inside, exact pi, disc edge); qa adds f32 and config paths. ~500 saved if merged. |
| M1-01 (980) | derived.rs (1601) | truth table, fractions, tier absent, resume, drift names + two bodies | same `check_*` names, parallel Rust-side suites; derived.rs adds GPU agreement tests (keep). qa adds "valid ftle value is right" in the truth table; derived adds n_renorm 0 and S-failed. ~700 lines of qa could fold into derived.rs. |
| M2-03 (1663) + _axis | decode_join.rs (1104), ic_descriptor.rs | check names: factorised, independence, momentum, ranges, rest, saturation, landmarks, golden, fixture | SUSPECTED. golden/fixture checks are goldens: keep. |
| M2-08 (1610) | shape_sphere.rs (2979), shape_live.rs | 7 shared check names | SUSPECTED, large (spherical/exponential maps, poles, energy norm, inspector). |
| M2-10 (1180) | burrau.rs, burrau_acute.rs | 5 shared check names (euclid, maps, overlay, annotation, pairs) | SUSPECTED. Burrau anchor: nothing to be dropped, only merged. |
| M2-15 / 17 / 18 | encode_core.rs / encode_by_kind.rs / encode_burrau.rs | check names (conventions, degenerate, fold, minimises) | SUSPECTED. M2-16 vs M2-18 Burrau 3-4-5 are NOT duplicates: M2-16 checks D(E(x)) against the golden pair and canon, M2-18 checks the closed form (nu, theta, coupling) and the Euclid-plane landing. Share the 3-4-5 constructor. |
| M2-24 (604) | decode_totality.rs (1143) | check_identities | qa_m224_identities_every_decode vs decode_identities_every_chart: SUSPECTED. |
| M2-06, M2-28, M2-30, M2-12/13/11 | descriptor_poles.rs, tanh_sat.rs; exp_map_*; warps_and_pair_maps.rs; pair_definitions.rs | names only | no shared check names; likely complementary. |

### B. Tests that pin internals or exact bits
Bit pins I found in scope are all spec or golden pins, so none proposed for removal: M0-10 known raw words (payload section 2
diagrams), M0-09 widths against the doc quotes, M2-03 golden_fixture/golden_ic, M2-16 encode_qa_golden_z0, M2-08
fixture_provenance, M1-02 fixture. One internal pin to question: payload_layout's hard-coded FTLE offset table (A4) restates
what qa M0-09 derives from the section 1 widths; it already drifted (missing `_dmin_d2`, `_march_bits`).
M0-10_r288 dmin_unset_qa_r294_kernel_holds_no_static scans kernel/src text for `static`; it pins a source property, not
behaviour, but has a control and is unique; keep.

### C. Copied helpers (no shared module; each tests/*.rs is its own crate)
- Precision trait with f32/f64 impls (`of`, `f`, `bits`, `up`/`down` or `next_down`, EPS, LABEL, TINY, HUGE), private in
  each of: M2-02 (46 lines), M2-02_m01_sum (44), M2-03 (68), M2-03_axis (44), M2-04 (57), M2-05 (17), M2-09 `Q` (48),
  M2-10 `Q` (52), M2-11 (21), M2-12 (48), M2-13 (30): about 475 lines in 11 files, minus about 90 for one shared copy.
  Target: tests/support/precision.rs, included with `#[path]`/`mod` as decode_support/ already is (tests/decode_support/mod.rs
  is already shared by several files). Same applies to the f32/f64 `narrow` (6 copies), `mirror_image` (M2-07, 15, 18), `mirror_left_in`
  (M2-07, 07_edge, 15), `check_flags` (M2-11, 12, 13), `check_poles` (M2-03, 06, 08, 15), `check_layout`/`check_rows`
  (M0-09, 14, 14_descriptor; M0-10, 14).
- Own PRNGs: splitmix64 copied in M2-15 (`Rng`, ~25 lines), M2-16 (~20), M2-24 (~15), M2-28 (~12); xorshift in M0-11 (~14);
  LCG in M2-22 `draw` (~8). M2-18 already uses `validation::decode_f32_eps::SplitMix` and the property tests use
  `validation::prop`. Replace the six with SplitMix: about 95 lines. (Check SplitMix has `uniform`/unit draws; M2-16 and
  M2-15 need one.)
- fixture reader for fixtures/words/truncated.txt: copied in word.rs `fixture()` and M1-02 `fixture()`/`fixture_text()` (~30
  lines each); one copy in a shared helper.
- `fn controls` duplicated mutants: the qa M0-10 and payload_pack `check_pair`, `check_codes`, `check_all_1024` names collide
  only by name; their bodies differ (see A2), so no helper copy there.

### D. Near-identical negative_control! arms
Found only where the whole test is a duplicate (A1-A8: the controls leave with them; each kept control was read and fails when the
property breaks). Within a single file, the families M2-03 `momentum_*` and M2-07 `*_mirror` mod blocks are separate mutants,
not repeats. payload_pack.rs keeps two controls that both use "the release path has no assertion" as the mutant
(dmin_unset_debug_nan/negative_trips): they are separate properties (NaN vs negative message) and stay.

### E. Proposed merge targets (behaviour-named)
| qa_ file(s) | remaining tests move to |
|---|---|
| M0-09, M0-14, M0-14_descriptor, payload_layout.rs, payload_real.rs | `payload_layout.rs` (offsets, types, widths, rows, descriptor, memory rows) |
| M0-10, M0-10_r288, M0-12, payload_pack.rs | `payload_pack.rs` (accessors, words, state constants/codes, ctl, f16, d_min) and `payload_counters.rs` for the r288 counter tests |
| M0-11, M0-11_r321, payload_sizes.rs | `payload_tables.rs` (continuation tables, fgw accessors, reserved bits) |
| M0-13 | stays as `payload_gpu.rs` (CPU/GPU agreement) |
| M1-01, derived.rs | `derived.rs` |
| M1-02, M1-02_any_word, word.rs | `word.rs` |
| M1-08 | `derived.rs` (shadow reads stored or NaN) |
| M1-11, M1-11_config, theta.rs | `theta.rs` |
| M2-01, links.rs | `links.rs` |
| M2-02, M2-02_m01_sum, decode_blocks.rs | `decode_blocks.rs` |
| M2-03, M2-03_axis, decode_join.rs | `decode_join.rs` (+ `ic_descriptor.rs` for descriptor members) |
| M2-04, energy_norm.rs | `energy_norm.rs` |
| M2-05, chart_latent.rs | `chart_latent.rs` |
| M2-06 | `descriptor_poles.rs` + `tanh_sat.rs` |
| M2-07, M2-07_edge | `canon.rs` (gauge, mirror, scale) |
| M2-08 | `shape_sphere.rs` |
| M2-09, invariant_construction.rs | `invariant_construction.rs` |
| M2-10, M2-11, M2-12, M2-13 | `pair_definitions.rs` / `warps_and_pair_maps.rs` / `burrau.rs` (maps, nu, flags) |
| M2-15, M2-17, M2-18, M2-16, M2-20 | `encode_core.rs`, `encode_by_kind.rs`, `encode_burrau.rs`, `roundtrip.rs`, `encode_core.rs` |
| M2-22, uv_ic_space.rs | `uv_ic_space.rs` |
| M2-24 | `decode_totality.rs` |
| M2-28 | `exp_map_system_image.rs` / `exp_map_targets.rs` |
| M2-30 | `links.rs` (bounded links) |
Order of work by value: A3 + A1 (600 lines, nothing to fold beyond 3 assertions), A2 (320 + 150), A6, A7 constants, A4, A5,
then section C helper extraction (about 560 lines), then the A9 pairs after a per-test read.

### F. Totals
CONFIRMED removable: A1 340, A2 320 + 150, A3 260, A4 150, A5 205 (112 + 23 + 70), A6 140, A7 180, A8 70 = about 1 815 lines.
Helper copies (C): about 560. SUSPECTED, if confirmed on read: A5 130, A9 pairs 2 000+.


## Appendix B. kernel tests: energy, shape, chart, nav and seed

## Test duplication audit, crates/kernel/tests, qa_TASK-M2-35 .. 106 (read-only)

Method: listed `#[test]` fns per file, then read the bodies (helper fns and `negative_control!` arms) of every pair below.
"Confirmed" = both bodies read and every assertion of the removable test is covered by the kept one. "Partial" = same
property, but the removable test has one or two assertions or inputs to fold in first (named). Ranked by lines removable.
Line numbers are the file as it stands. "C" = the kept test's `negative_control!`. No cargo was run, nothing was edited.

Scope numbers (qa files, 156 tests, 18 409 lines): qa_35 3t/551L; qa_36 (+_repeats) 6t/1080L; qa_37 (ten files) 63t/5472L;
qa_38 (six files) 13t/2308L; qa_39 2t/335L; qa_40 10t/936L; qa_43 4t/1142L; qa_47 5t/868L; qa_48 4t/437L; qa_49 2t/190L;
qa_52 20t/2693L; qa_53 6t/417L; qa_56 6t/502L; qa_93 (+_zero) 10t/1223L; qa_106 2t/255L.

### Ranked findings

#### 1. shape_sphere.rs "signed decode" + "mirror test" block is a second copy of qa_43 (about 400 L removable) CONFIRMED
- `shape_sphere.rs:shape_sphere_signed_decode` (1186) and `shape_sphere_mirror_test` (1376), with their helpers and controls
  (section 1096-1497) against `qa_TASK-M2-43.rs:shape_sphere_signed_decode_qa` (379) and `shape_sphere_mirror_test_qa` (561).
- Same property, same shape of input: decode over both hemispheres is the signed `n` (`dist(got, n) <= ROUNDTRIP`), state is
  canonical, held Jacobi momenta equal `p_fixed` at `(s,t)` and `(s,1-t)`; mirror test classifies `REST`/x-only as equivariant
  and held `p_y` as `DoesNotApply`, asserts pair shapes are mirror images. Even the controls match: retired mirror step
  ("not the signed n", "shapes are not mirror images"), `p_x` turned below the equator ("states differ"), a `mirror_asserted_anyway` arm.
- qa_43 is the wider one: 3000 draws on both maps (the other has one `random_sphere`), f32 pole rows (`check_poles_f32`), the
  `lambda_y` sign check, masses `== m_fixed`, a fourth held case (`P_RHO_Y`), and it writes `reference_n`, `pi`, `cross`,
  `jacobi_momenta` itself instead of calling the kernel's `full_mirror`/`shape`. Its oracle is independent, so keep it.
- Stays: qa_43. Remove from shape_sphere.rs: 1096-1497. Fold nothing (check `random_sphere` also drew exponential charts; if it
  did not, qa_43 is a strict superset).
- C: `shape_sphere_signed_decode_qa` has `folded(...)` control, `mirror_test_qa` has three arms; I read the signed one and the first
  two mirror arms; each would fail when the decode lands lower pixels at `(theta, pi-phi)`.
- Merge target: move qa_43 `*_qa` tests into `shape_sphere.rs` (names lose the `_qa`); `t2_per_chart_shape_sphere_qa` and
  `encode_shape_sphere_signed_qa` (qa_43 682-1142) were not compared against `encode_*.rs` (not in scope list).

#### 2. qa_38 nav tests vs nav_stop.rs (about 350 L removable) CONFIRMED except where marked
nav_stop.rs is the behaviour-named home; four qa_38 tests are subsets of its tests.
- `qa_TASK-M2-38.rs:qa_nav_fuzz_never_leaves` (683; fuzz 582-695, ~115 L) and `qa_nav_fuzz_never_leaves_grid` (770; 696-780, ~85 L)
  against `nav_stop.rs:nav_fuzz_never_leaves` (2525) and `nav_fuzz_never_leaves_linear` (2566). Shared assertion: after every
  seeded pan/lock edit "the centre validates" (`left the manifold`); linear: infeasible pixels found inside [0,1]^2 and each
  classified not a system; warped grid all valid. nav_stop runs it over the whole gallery, adds tilts, in-square claim.
  qa's extra: per-stop decoded masses > 0 on the mass simplex (200 draws) - nav_stop's `nav_stop_at_edge_mass_simplex` already
  asserts "every decoded mass > 0" at stops. CAUTION: I saw `(L_z,E)`, `(L_z,K)`, shape spheres, `(nu,K)`, theta charts in
  `gallery()`; confirm `RestStart(MassSimplex)` is in it before deleting, else keep qa's third arm. 200 L.
- `qa_nav_stop_at_edge_latent_nothing_stops` (515; 463-527, ~65 L) against `nav_stop_at_edge_latent` (662). Both: pan on the latent
  chart is taken whole (`stopped none && value == to`), control = a linear (L_z,E) / the simplex sees a stop. nav_stop pans to
  |z| = 1e4 and locks, plus non-finite z0 stops on Phi; the zoom by 1e-6/1e6 is in `nav_stop_at_edge_tilt_zoom`. qa's extra is
  only 200 random small draws. 65 L.
- `qa_nav_stop_at_edge_tilt_passes` (569; 528-580, ~55 L) against `nav_stop_at_edge_tilt_zoom` (480): same fixture (pan to the
  edge of linear (L_z,E), then tilt with no centre edit passes `stopped none && value == to`), same control "tilt with a centre
  edit past the edge stops" ("did not pass"). nav_stop covers three target/map combos, both maps and calls `check_stop`. 55 L.
- `qa_nav_stop_at_edge_lock` (450; 414-462, ~48 L) against `nav_stop_at_edge_lock` (543): lock on a forbidden pixel refused
  with centre unchanged, on a system taken; same control (lock passed as a pan, "is not refused"). nav_stop also asserts
  `lambda == 0`, `steps == 0`, `stopped == verdict(...)`, the exact `Stop` on a taken lock. qa's extra: the hand-written
  `Wall` chart arm (lock past the wall refused with `MassPositive`) - same property, other input; drop with the rest. 48 L.
- PARTIAL: `qa_nav_stop_at_edge_reports_layer` (311; 281-320, ~40 L) against `nav_stop_at_edge_layers` (1679). The 14-row
  constraint-to-layer table is identical. qa also asserts the stop on a wall reports `Failed(c)`; fold that one line into
  `qa_nav_stop_at_edge_to_the_bit` or drop it. C in nav_stop swaps `ComAtOrigin` to layer 2 and would fail.
- Not duplicates, keep: `to_the_bit` (hand-built walls at exact f64 edges), `phi_fails` (`phi_blind` control).
- Small files `_phi`, `_system`, `_slice`, `_linear` (1269 L, 4 tests): same oracle ("accepted centre decodes to a finite system"),
  same control ("stop disabled accepts a centre that is not a system"), four copies of `fn invariant()` (identical bodies,
  `_linear:139 _phi:148 _system:166 qa_38:390`), `shape()` twice (`_span:53 _system:152`). Pans on the invariant charts at up to
  `f64::MAX` appear in `_system`, `_phi` and `_linear`; I did not prove subset (different charts per file), so: merge, not delete.
  `_span` (`qa_nav_stop_at_edge_span_past_f64_max`) is a superset of the stop half of `nav_stop_at_edge_wide_span` (1122) (four end
  pairs, both maps, lambda to 4 eps, 62 steps, lock refused); nav_stop's bitwise path assertions are the unique part. PARTIAL.
- Merge target: qa_38 + `_phi/_system/_slice/_linear/_span` into `nav_stop.rs`, one shared `invariant()`, one `verdict`
  (`verdict` is also copied: `qa_38:62`, `nav_stop.rs:82`).

#### 3. energy_axes.rs against qa_37 / _floor / _band (about 330 L removable, CONFIRMED unless "partial")
Same subject written twice, once through the chart's own targets (energy_axes.rs), once through recomputed physics (qa_37).
- `energy_axes.rs:energy_warp_per_pixel_tilted` (1344) with `check_tilted`, `InvariantOf`, `Warp`, `tilts` (1253-1371, ~118 L)
  is a strict subset of `qa_TASK-M2-37.rs:qa_energy_warp_per_pixel_tilted` (1017). Both: every in-square pixel of tilted
  (L_z,E) and (L_z,K) into masses 6,7 and shape 0,1 validates, is non-degenerate, K = K_max t^g and L_z = (2a-1)L_max at the
  pixel's own U and I. qa adds Lean at one angle, a lone E, and a pixel-count guard. Same control ("warp computed once at the
  centre", "leave the feasible region"; qa's reads `u0 + k - p.u`, would fail). Keep qa. Keep `spec`/`CENTRE`/`SPAN` (used by
  `tilted_own`, `untilted`). ~118 L.
- `energy_axes_warped_bottom_row` (2265; macro + fns 2108-2288, ~50 L) is a strict subset of `qa_TASK-M2-37_floor.rs:
  qa_energy_axes_warped_floor_bottom_row` (330) and `_f32` (382): K, KE, E, virial, f64 and f32, held L_z sweep, bottom row feasible.
  qa uses 4000 held values incl. subnormals, five columns, validate AND decode, and counts that the sweep has rounding hazards.
  Different slice centre (alpha beside vs z_mu1 beside) - same property. C of qa: naive floor `l*l/2` "blanks", fails if the step up is lost. ~50 L.
- `energy_axes_warped_floor_rounding` (`check_floor_least`, 1904-1943, ~40 L) is a strict subset of `qa_TASK-M2-37_band.rs:
  qa_energy_axes_warped_floor_exact_f64` (170): "floor is feasible and the float below is not" against an exact big-integer
  oracle over a stride through every binade, plus the overflow end. C present ("at L_z"). Keep qa. ~40 L.
- `qa_energy_axis_linear_option_shared` (qa_37:795, with `check_shared` 743-807, ~65 L) vs `energy_axis_linear_option_shared`
  (1106): row t=1, point (1/2,0) decode the same under both mappings, L_z=0 on s=1/2; the energy_axes one compares the decode
  bitwise (`format!("{d:?}")`), which is stronger than qa's tolerance compare, and C is the same (centre (1/2,1/2) asserted equal
  must fail). Keep energy_axes; remove qa. ~65 L.
- `energy_axis_linear_option_count` (1142-1187, ~46 L) is a strict subset of `qa_energy_axis_linear_option_count` (832): both assert
  both axes affine and the count on [-1/4,5/4]^2; qa's oracle is independent of `validate` (parabola computed from K, L_z) and
  it also asserts `extension(q, Linear)` for every quantity. Same C shape ("counts DomainEnd"). Keep qa. ~46 L.
- `energy_axis_linear_option_ratio` (1177-1189 + control, ~22 L) vs `qa_energy_axis_linear_option_ratio` (890): blank exactly where
  q <= 0 is covered, qa also asserts the drawn ratio equals q to eps_mu and the linear q formula. Keep qa. ~22 L.
- `qa_pe_axis_refused` (1084; 1067-1097, ~31 L) vs `pe_axis_refused` (1695): every assertion of qa (`written(PE)` is
  `NoWarpWritten(PE)`, `extension(PE, m)` errors, every other quantity written, `PE.energy_type()`) is in energy_axes'
  `check_pe`; energy_axes adds the axes' `QUANTITY` list and `!VirialRatio.energy_type()`. Keep energy_axes; remove qa. ~31 L.
- `energy_axes_mass_ratio_minus_one` (`check_minus_one`, ~33 L) vs `qa_TASK-M2-37_ratio_sign.rs:
  qa_ratio_not_positive_or_not_finite_is_not_realised` (`NOT_POSITIVE` holds -1.0, 7 held masses, 3 mu_max, 6 pairs, both
  links). PARTIAL: the clamp slice z = -atanh(1-1e-6) is its own input; fold that one slice in, then drop. ~33 L.
- `energy_axes_mass_ratio_each_mass` (~35 L incl. control) vs `qa_TASK-M2-37_held.rs:qa_held_realised_each_mass` (the `walk`
  sweeps 601 q per slice, every accepted q has every swept mass within eps_mu; `not_over_refused` pins q=1 style). PARTIAL:
  fold the regression point (q = 1.12 at mu_max = 10) into qa's `MASS`/q grid. ~35 L. Same for `energy_axes_mass_ratio_ratio_binds`
  against `qa_held_realised_implies_held` (~40 L, PARTIAL: accepted implies ratio within eps_mu).
- `physical_axis_warps_mass_ratio` (energy_axes ~2992, `check_ratio_arm` + `check_mass_ratio`, ~75 L) vs
  `qa_physical_axis_warps_mass_ratio` (1240): same arms (stick; softmax_tanh at both ends of mu_max; three pairs; ask
  [0.05,20]) and the same control (softmax at mu_max=5 written ratio, expected "decodes"). PARTIAL: energy_axes also asserts
  `m_c == held` and `extension == Bounded` and reads controls through `controls_from` (another code path than `decode_params`);
  qa asserts the realised range inside the ask and `v = -0.1, 1.1` refused. Merge into one.
- Overlap, not subset (merge, keep both pieces): `energy_axes_warped_t_continues` vs `qa_energy_axes_warped_t_continues` +
  `_below_zero` (same sides table, same K>K_max continued, qa adds lone K/KE/E and `count`); `energy_axes_warped_every_pixel`
  vs qa's (energy_axes has theta,L_z and z_beta/z_mu1 x E arms qa lacks); `energy_axes_mass_ratio_nan` vs `qa_nan_mass_*`
  (qa wider on pairs/links for the NaN held mass; energy_axes uniquely checks NaN mu_max and that stick_breaking ignores it).
  `physical_axis_warps_virial` vs `qa_physical_axis_warps_virial`: qa recomputes U,K from physics and checks t=-0.1,1.1 refused.
  `energy_warp_per_pixel_untilted_bitwise` vs qa's: different inputs (mapped linear charts vs bare + lone E).
- Not compared: qa_37_any_ask, _seed, _narrowed against `energy_axes_mass_ratio_{ask_width,saturated_centre,narrowed}` and
  `physical_axis_warps_mass_ratio_held_*` (doc comments describe the same slices, e.g. "(10,0) saturated, [91.99,148.41]");
  likely the next 200+ L, unconfirmed.
- Merge target: all ten `qa_TASK-M2-37*` files into `energy_axes.rs` (physics-recompute helpers `phys`, `Pixels`, `check_pixels`
  become the one oracle) and `mass_ratio_realised.rs` for `_held/_any_ask/_seed/_narrowed/_nan_mass/_ratio_sign`; `_band` and
  `_floor` stay one file `energy_floor.rs`. Four copies of `fn masses` (`_any_ask:73 _held:75 _narrowed:169 _seed:60`), two of
  `softmax_params` (`_held:60 _seed:266`), `spec`/`tilts` three times (`energy_axes:1237 qa_37:907 _floor:624`), `virial_want`
  twice (`energy_axes:1863 qa_37:1531`), `mu` twice (`energy_axes:3279 _narrowed:72`).

#### 4. seed.rs against qa_93 (about 245 L removable) PARTIAL on the legacy block
- `seed.rs:seed_selection_legacy` (556; `check_legacy` 463-555 plus four control mods to ~640, ~175 L) is covered by
  `qa_TASK-M2-93.rs:qa_m293_legacy_largest/_tie/_fallback/_threshold` (336-530): largest wins, exact tie keeps the earlier seed
  (ties at positions 1, 2, 3 are in qa's table), rho = 0 takes a fallback, DEGENERATE exactly where no norm exceeds eps_w.
  qa's controls (`first`, `later_on_tie`, `primary_only`, `at_least`) are the same four as seed.rs's. Fold in first: the one
  decoded-configuration case `z = (1,0.4,0.2,0.1)` (every norm above eps_w, lambda largest, `construct_by_norms.seed == rule seed`)
  and the scale sweep 2^e (both sides of eps_w reached), then remove. ~175 L. Keep qa (explicit norm tables, one property each).
- `qa_m293_seed_selection_in_force` (234; 180-247, ~68 L) vs `seed_selection_expansion` (187): both assert seed = Expansion,
  Feasible, `w = r/sqrt(I)`, `p = m (L_z J r + a w)`, f64 and f32, control = legacy rule. seed.rs's targets include the floor,
  just above it and well above (edge inputs), qa's are random. Keep seed.rs; remove qa's. ~68 L.
- `qa_m293_seed_selection_unreachable` / `_seam` / `_lagrange` are the same property as `seed_selection_unreachable` /
  `seed_conversion_seam` / `seed_conversion_lagrange` (matching names, same fixture `invariant_at`, `decoded` copied verbatim:
  `qa_93:607 = seed.rs:1100`, `qa_93:129 = seed.rs:85`). I read only the first two lines and doc of each pair, so NOT confirmed.
  `qa_TASK-M2-93_zero.rs` (213 L) vs `seed_selection_zero_norm`/`_coincident`: same, unconfirmed (its `times` = qa_93 `scaled`).
- Merge target: `seed.rs`.

#### 5. chart_tilt.rs against qa_36 / qa_52 (about 125 L confirmed, more likely)
- `chart_tilt.rs:tilt_mass_logits` (2191, `check_mass_logits` 2161-2203, ~43 L) is a strict subset of `qa_TASK-M2-36.rs:
  qa_tilt_mass_logits` (177): positive masses and sum within 4 eps on a 65^2 grid for tau in {15,45,89,135} as tau1 and tau2 into
  logits 6 and 7; same control (tilt added to physical m1, "off the simplex"). qa adds both maps, two spans, four tilts per tau,
  and "masses are the link's at the tilted logit" (+ a second control). Fold: `assert!(view.requires_per_pixel_mass())`. 43 L.
- `tilt_units` (2232, ~40 L incl. control) vs `qa_tilt_units` (341): direction independent of zoom (control "depends on zoom"),
  untilted bitwise, latent basis edit. PARTIAL: qa covers all three; fold the two-target `offsets(0.25, 0.5)` equality with
  spans [2,3]. ~25 L.
- `qa_TASK-M2-52.rs:qa_tilt_every_chart_bottom_row` (639) vs `tilt_every_chart_
  construction_bottom_row` (3393): same HeldLz-on-(nu,K)/(theta,K) bottom row feasible, validate Valid; qa has 2047 held values and
  `L_z(p) == l`, the other the f32 arm (narrow, acute). PARTIAL, merge into one test with both. ~45 L.
- `qa_no_construction_finite_2k` / `qa_decode_no_finite_2k` vs `tilt_every_chart_construction_no_finite_2k` (3681): same subject,
  different layer (predicate and decode vs chart refusal through a view); not a duplicate as far as I read.
- Not compared: the other ~15 `qa_tilt_every_chart_*` / `qa_slice_*` / `qa_refusal_*` tests against their `tilt_every_chart_
  construction_*` namesakes (names line up one for one: held_lz, held_k, warped_k, nu0->, rest_start->rest_momentum, own_precision).
- Merge target: `chart_tilt.rs` (qa_36, qa_36_repeats, qa_39 and qa_52 are all tilt of the same charts; `spec` is copied 8 times:
  `chart_tilt:91 nav_stop:413 qa_36:45 qa_36_repeats:34 qa_40:48 qa_56:36 saved_chart:66 saved_chart_wide:29`; `sphere` twice
  `qa_36:67 qa_40:66`; `is_system` twice `chart_tilt:4177 qa_52:2278`; `nu_k`/`euclid` against `slope_tiers:256/249`).

#### 6. exponential_sinc.rs against qa_53 (about 190 L removable, partial)
- `exponential_sinc_f64_map_bits` (271; `frame`, `old_map`, 223-291, ~70 L) is a subset of `qa_exponential_sinc_f64_is_the_old_line`
  (356): both "f64 map is the old `sin r / r` line, bit for bit" (control "ungated form moves an f64 bit", same expected text);
  qa draws 2^17 frames, s from 1e-1074 up, every sign of zero at r = 0, and also runs `through_point` (chart). Fold:
  `assert_eq!(exponential(n0, ..), n0)` at the centre. 70 L.
- `exponential_sinc_f32_within_the_bound` (122; ~75 L with `radii`, `short_series`) vs `qa_exponential_sinc_f32_bound` (139):
  bound `SINC_BOUND` eps from f64 `sin r/r` (same expected text). qa's radii go to 32 and down to subnormals, plus `r^2` +-1 ulp and
  +-20% around the cut; implementer's go to 4 and calls `Real::sinc`, qa `sinc_f32` (check they are one function). Fold: the
  `worst.below > 0 && worst.above > 0` guard. The `#[ignore]` exhaustive test stays. ~75 L.
- `exponential_sinc_backend_sin_of_zero` (327; ~50 L) vs `qa_exponential_sinc_reads_no_sin_below_the_cut` (216) + `_on_a_conforming_backend`
  (257): qa shows the form below the cut is bit-identical for any backend `sin` (strictly stronger than "flat sin still within the
  bound") and the same control text. Fold: the premise line (`old_form(flat_sin(MEASURED_R))` is 0). ~50 L.
- Keep: `_series_coefficients`, `_cut_boundary`, `_fragment_regenerated`, `f32_exhaustive`, `f64_is_sin_over_r`. `truth()` is copied
  (`exponential_sinc:57 qa_53:71`), so are `Draws`, `radii`, `WGSL_SIN`, `CARD_R`/`MEASURED_R`.
- Merge target: `exponential_sinc.rs`.

#### 7. canon.rs / qa_47 / qa_49 (about 55 L confirmed, more likely)
- `canon.rs:gvn_reproducer` (1766, section 1722-1775, ~55 L) vs `qa_TASK-M2-49.rs:qa_m249_repro_under_the_workspace_config`:
  both build the GVN reproducer at opt-level 1, 2, 3 under the workspace host flags, expect 0.5, control = no host flags prints -0.5.
  qa_49 reads the real `.cargo/config.toml` and asserts the rustflags the build saw, and has a second control (host table emptied);
  canon.rs uses `fixtures/gvn_repro`. There are two copies of the reproducer source (`fixtures/gvn_repro` and `REPRO_MAIN`
  in qa_49). Keep qa_49, drop `gvn_reproducer` and `fixtures/gvn_repro` if nothing else uses it. 55 L.
- `canon.rs:scale_step_skip` / `scale_step_range` (check_range, check_coincident) vs `qa_m247_skip_on_canonical_decodes` /
  `qa_m247_range` / `qa_m247_coincident`: same scales (1e-300..1e300 f64, 1e-37..1e37 f32), same "I = 1, finite, rescaled, no clamp"
  assertions; qa adds `C(s x) = C(x)` and E, L_z preserved. Read the doc and the coincident arm only: PARTIAL, ~120 L, unconfirmed.
- `qa_TASK-M2-37_stick_inverse.rs:qa_stick_flag_is_the_clamp` (298) vs `encode_core.rs:encode_core_stick_flag_is_the_clamp` (671): both
  "the clamp bit is the inverse's clamp at stick_breaking's edge", four clamps, both precisions; qa walks 4000 steps and tests
  clamp-by-saturation, encode_core a 7/3-point ladder and clamp-by-at-edge. PARTIAL, merge, ~55 L.

#### 8. saved_chart.rs against qa_40 / qa_56 (about 110 L, partial)
- `saved_chart_curved_reopens_bitwise` (469) vs `qa_saved_curved_reopens_bitwise` (649): both "a saved curved view reopened at tau' = 0
  is bitwise the saved view", shape sphere. saved_chart checks decode, `decode_at_params`, `map`, `validate`, the tilt path flag and a
  second target and panned centre; qa checks decode on 65 px via `open` from the definition alone AND `reopen` on the parent, the
  untilted case, three controls (hair tilt, tilt lost, centre lost). Neither contains the other. Merge; ~110 L.
- Same for `qa_saved_latent_reopens_bitwise` / `saved_chart_latent_reopens_bitwise`, `qa_saved_second_target_block_form` /
  `saved_chart_block_form`, `qa_56` skewed tests / `saved_chart_skewed`: matching names, unconfirmed. `r_tau1`/`r_tau2` are copied
  qa_40:105/111 and qa_56:138/144.

### Not duplicates / left alone
`qa_TASK-M2-106` (declares it complements `real_pinned_bits` and `transcendental_pin`); `qa_TASK-M2-48`, `qa_TASK-M2-35`,
`qa_TASK-M2-36_repeats` (not compared with a behaviour file; qa_48 overlaps `qa_TASK-M2-02_m01_sum.rs`, out of scope);
the `_floor` and `_band` exact-oracle tests in qa_37 (the strongest versions of what energy_axes tries).

### Tests that pin internals or today's bits
- `exponential_sinc_f64_map_bits`, `qa_..._f64_is_the_old_line`, `energy_axis_linear_option_shared`, `energy_warp_per_pixel_untilted*`:
  bitwise compares are the specified behaviour ("bit-identical to before"), not accidents; keep.
- `seed_selection_*`, `nav_stop_at_edge_lock` assert exact `Stop { lambda: 1.0, steps: 0 }`: today's fields, fine as the contract.
- `qa_m249_this_build_is_not_miscompiled` runs a 6-line float function and compares to 0.5: pins one compiler bug, not a behaviour.

### Totals (rough, lines)
Confirmed removable: shape_sphere 400, nav_stop-side qa_38 350, energy_axes/qa_37 ~330, canon gvn 55, chart_tilt mass_logits 43
= about 1180. Partial (fold first): seed 245, exponential_sinc 190, chart_tilt 70, saved_chart 110, canon/stick 175 = about 790.
Unexamined likely overlap: qa_37_{any_ask,seed,narrowed} vs energy_axes, qa_52 vs chart_tilt (15 tests), qa_93_zero, qa_40/56 rest.


## Appendix C. kernel tests: regularisation, collision, readout and the later qa files

## Kernel test duplication audit, group C (crates/kernel/tests: qa_TASK-M3-*, qa_TASK-M4-*, behaviour files)

Read-only; nothing in the repo changed, no cargo run. **V** = I read both bodies and compared assertions. **S** = same
subject, headers, test names and controls match one for one, bodies not compared line by line (confirm before deleting).
Line counts are approximate (test + helpers + controls, from section markers). Paths are in crates/kernel/tests.

### 0. Overview
* crates/kernel/src has **no unit tests** (no `#[test]`/`#[cfg(test)]`), so no qa_ file repeats a src unit test. The overlap is
  qa_TASK-M3-* against behaviour-named files here. They are second, independent write-ups of the same subjects, often with the
  same test name (`nsub_default_table_bitwise`, `nsub_live_readout`, `saturated_sticky`, `total_substeps_proxy`,
  `az_r3_floor_tiny`, `az_energy_reported`, `delta0_direction`, `welford_slope_matches_least_squares`).
* Sizes. qa M3+M4: 28 files, 208 tests, 20,349 lines, 232 controls. decode/stage 4 files, 41 tests, 4,556 lines. encode 3, 36,
  5,250. terminal/readout/derived/monitor*/failure/budget 7, 79, 8,174. hold_*/latch/joint_step 6, 25, 2,650.
  escape*/collision*/crossing/benettin 8, 69, 6,775. branch_*/ingest/lock/chart_tilt 5, 95, 8,970. az/heggie*/logh* 6, 94, 9,292.
  burrau*/physics/gallery/golden/pins/lint/retired/mirror 11, 74, 8,860.
* Saving: about 2,300 lines confirmed (V), 3,000 to 4,000 more likely (S), of ~40,000. Nothing here drops an anchor, golden,
  invariant, CPU/GPU agreement test or control.

### 1. Findings, ranked by lines removable

#### 1.1 qa_TASK-M3-11 vs readout.rs, shape_live.rs   ~485 V, ~1,000 S
qa_TASK-M3-11.rs (1,958 lines, 19 tests) is a parallel build of readout.rs (1,644, 10 tests); the headers list the same assertions.
* V `qa_m311_theta_ref_code` (l.721) and `_never_sentinel` (l.771) vs `readout.rs:theta_ref_code` (l.232). Shared: every code
  round-trips, decodes into (-pi, pi), encode error <= pi/65535 + 4 ulp(2pi), never 0xFFFF. readout's is a superset (10^6 random
  longitudes, reordered encode, edges, +-0, the cut). The second qa test calls the **same** `check_code::<f64>(kernel_encode)`
  as the first. Keep readout.rs; fold qa's `unwrapped` control (no N->0 wrap, returns 0xFFFF) into it, since readout's only
  control (truncating encode) does not exercise the sentinel. Removable: qa l.569-783, ~215.
* V `qa_m311_shape_identities_f64/_f32` (l.406/412) + `qa_m311_shape_inspector_agreement` (l.501) vs
  `shape_live.rs:shape_identities` (l.179): norm 1, equilateral w=+-1, collinear w=0, inspector within `shape_vec_js_tol` on 5,000
  ICs, same swapped-u/v control. Keep shape_live; fold the 500-IC `shape_vec.json` run. Removable: qa l.176-522, ~270.
* V `qa_m311_closure_registers_eight` (l.1615) vs `readout.rs:closure_registers` (l.1107): registers after every horizon equal the
  offline minimum from departure; same no-departure-gate control. qa adds the T/2 and T return (fold into `closure_departure`).
* S `qa_m311_theta_hold_*`, `theta_resume_split`, `closure_*`, `departed_is_bit_15`, `theta_unwrap_*` (qa l.784-1958, ~1,000 lines)
  vs readout's `theta_hold_state`, `theta_hold_disc_test`, `theta_resume_split`, `closure_*`, `theta_unwrap_real_orbit`. I read the
  two `theta_resume_split` controls (same fault: reference held unquantised in a call) and both lifecycle bodies. Unique to qa,
  move into readout.rs: the `Readout::point` hand-built lifecycle, `departed_is_bit_15`, the two mirror unwraps.

#### 1.2 qa_TASK-M3-03 vs nsub.rs   ~270 lines out of nsub.rs (V)
Keep the qa tests, delete these four (qa versions are stronger and their controls fail correctly).
* `nsub_default_table_bitwise` (nsub l.479, ~47) covered by `qa_nsub_default_table_bitwise` (qa l.453): host generator at
  (0.05, 1.5, 64) equals the build-time table bit for bit; qa also checks it against an exact-rational oracle; control flips bit 41.
  Fold one line: `NsubConfig::DEFAULT == config(0.05,1.5,64)`.
* `nsub_live_readout` (l.682, ~100) by `qa_nsub_live_readout` (l.923). nsub hard-codes `[1,1,2,8,63,64,64,21,1]` (a pin on the
  default table); qa checks the readout against the exact spec at 8 sim keys; control "readout one step behind" fails.
* `saturated_sticky` (l.728, ~75) by `qa_saturated_sticky` (l.990): sticky from the first N_sub == N_max, bit 5 only,
  other bits kept; qa runs 8 N_max values with an independent count and two controls (clears on relax, set at 32 of 50).
* `total_substeps_proxy` (l.800, ~60) by `qa_total_substeps_proxy` (l.1068). Fold nsub's literal totals 1023/1024/1025 (3 rows);
  "65535 x L_max fits u32" is already in `qa_nsub_table_max_bounds`.
* Keep: `nsub_bucket_tree` asserts tree == table count **exactly at the edges**, where qa's spec test excuses edge rounding.
  `nsub_table_host*` vs `qa_nsub_table_host_*`: S, partial (nsub also tests non-finite r_sub/gamma_sub, a rising table).

#### 1.3 qa_TASK-M3-09 vs collision.rs   ~640 out of qa, ~130 out of collision.rs (V)
Same spec, same fixtures family. Keep one side of each pair as noted.
* `qa_t0_no_escape` (qa l.233, ~70) is `check_t0`'s escaping arm (`collision.rs:t0_detectors` l.100-150): same `assert_ne!(ESCAPE)`
  and `== T0{running}`. Remove qa's.
* `qa_t0_decode_failed_decoder_only` (l.321, ~95): collision.rs does the same 15 slots x {NaN,+inf,-inf} and every DEGENERATE
  reason, with a tag beside the non-finite value too. Remove qa's.
* `qa_t0_inside_r_coll` (l.156, ~75): partial. qa loops all three pairs and also asserts the f32 pass; collision.rs does pair 2 at
  f64. Fold loop + f32 line (~8) into `t0_detectors`, remove qa's.
* `qa_collision_two_pairs_one_step` (l.478, ~60) vs `collision_detector_two_pairs_in_one_step` (l.374) + `_stays_fired`
  (l.426); `qa_collision_head_on_march` (l.535, ~70) vs `collision_detector_head_on` (l.292), r_coll=0 arm also in
  `collision_detector_boundary`. Same properties. Remove qa's.
* `qa_collision_shared_d2` (l.624) vs `collision_shared_separation` (l.664): both compare the bucket's d2 along a march; qa's
  independent f32 formation is stronger. Keep qa's walk, keep collision.rs's 3-position `Separations::min == d2_quantised` loop.
* `qa_dmin_pair_latch` (l.762) vs `dmin_pair_latch` (l.917): same property, different fly-by; `qa_dmin_pair_initial` (l.801) is a
  strict subset of `dmin_pair_latch_sentinel`. Remove both qa tests (~175); collision.rs keeps `_edges` and the failed-run arm.
* Other direction (keep qa): `qa_collision_count_before_classify` (l.412; 8 subsets, strict `<` at an exact f32 square) is a
  superset of `collision_detector_count` (l.354); `qa_collision_t0_lookup_each_pair` (l.697; 3 pairs) of `collision_t0_lookup`
  (l.737; pair 0). Remove collision.rs's two (~130).
* Unique to qa, keep: `qa_t0_inside_tiny_r_coll`, `_huge_r_coll`. Merge target collision.rs.

#### 1.4 qa_TASK-M3-08 vs heggie_system.rs   ~450 lines (V for 2, S for 7)
heggie_system.rs (564, 9 tests) mirrors qa_TASK-M3-08.rs (944, 10) test for test: round_trip, gamma_anchor, rates_fd, dt_dtau,
floors, reversed, flow, default, `az_energy_reported`.
* V `heggie_system_rates_fd` (l.287) vs `qa_m308_rates_fd` (l.469): central difference of the transcribed Hamiltonian under Eq. 20
  and 22, dt/dtau = -dH/dh, same sign-flip control; qa has a second control (Eq. 22 control term dropped). Keep qa.
* V `heggie_system_dt_dtau` (l.322) vs `qa_m308_dt_dtau` (l.538): same values, same control; qa adds the TINY-floor case. Keep qa.
* Keep heggie_system's `heggie_system_floors` (l.358): exact floored values; qa's `floors` only asserts finiteness (S).
* S the other six: same assertions and controls in the headers. Remove heggie_system.rs except `floors`.

#### 1.5 qa_TASK-M3-13 vs welford.rs   ~250 lines out of welford.rs (V)
* `welford_slope_matches_least_squares` (welford l.153) vs `qa_m3_13_welford_slope_matches_least_squares` (qa l.171): same stream,
  same reference, same `post_insertion` control. Tolerance: qa's is a **derived** first-order rounding bound (Higham 3.3);
  welford's is `n*eps*scale` ("largest measured 0.045 of it", a chosen number). Keep qa's.
* `welford_slope_sentinel_below_two` (l.217) vs `qa_..._nan_below_two` (l.209): n=0, 1 read canonical NaN, n=2 valid; fold welford's
  n=2 value `(2.5-1.5)/h` (1 line). `welford_slope_no_shared_global` (l.258; interleaved order) vs qa's real-thread lockstep (l.255):
  same property, qa's stronger. `time_moments_closed_form_matches_brute_force` (l.485) vs `qa_m3_13_time_moments_closed_form`
  (l.315): n=0..1000 at dyadic h, exact; qa adds the f32 5u bound and delta_t. Remove welford's four; keep
  `time_moments_closed_form_kernel_is_the_read_side`, `_wrapper_streams_y`, `_cut_short_step...`.
* S/partial: `welford_y_is_the_shape_chord` (0 at IC, 4 at antipode) vs `qa_m3_13_y_landmarks` (landmarks, rotation/scale/translation
  invariance, [0,4]); fold the invariance into welford's.

#### 1.6 qa_TASK-M3-68 / M3-76 vs az.rs   ~280 lines out of az.rs (V for 3), more S
* V `az.rs:az_whole_nan/_negative/_above` (l.1397-1550, 3 tests + 3 controls, ~150) are subsumed by `qa_m368_whole_is_clamped`
  (qa M3-68 l.1186): a model of `whole` over every f32 pattern at stride 4093, named edges and random f64 patterns; control
  "wraps above range". Fold az's NaN payloads (0x7F80_0001, 0xFFFF_FFFF; f64 `0x7FF0_0000_0000_0001`) into qa's edges.
* V `az.rs:az_landing_state_with_clock` (l.2026-2113, ~90) is covered by `qa_az_landing_state_with_clock_fuzzed` (qa M3-76 l.279:
  clock bitwise = Delta_sync, stored state = image of it, time k*Delta_sync over 16 fuzzed states x 3 eta x 3 sync quanta at both
  precisions) plus `_truth` (nearer Cartesian RK4 than the clock-only landing; az's "stored nearer the boundary state"). Both
  controls are the clock-only landing. Remove az's.
* V `az.rs:az_r3_floor_tiny` (l.2120, ~45) vs `qa_az_r3_floor_tiny` (qa M3-76 l.505): same name, same "floor of 0 at f32" control;
  qa adds |R3| in (0, TINY) and f64. az asserts `sys.r3 == |R3|` exactly, qa to 8 ulp: fold az's exact assert, remove az's.
* S: `qa_m368_done_on_each_landing` vs `az_done_on_landing` (l.2939); `_target.rs` vs `az_done_on_target_landing` (l.3032);
  `_seam.rs` vs `az_seam_*` (l.2559-2751); `qa_m368_lc_inverse_any_orientation` vs `az_lc_inverse_branches` (l.963);
  `qa_m368_reference_body` vs `az_reference_body_tie_break` (l.870); `qa_m368_tau_schedule_bound` vs `tau_schedule_bound`
  (l.776); `qa_m368_doubly_degenerate` vs `az_doubly_degenerate_is_finite` (l.254). Possibly ~1,500 more lines.
  `key()` and `burrau()` are copied between `_seam.rs` and `_target.rs` (V).

#### 1.7 qa_TASK-M3-14, M3-14_r972, M3-72 vs benettin.rs   ~80 V, ~600 S
* V `benettin.rs:delta0_direction` (l.938, ~70) is a subset of `qa_m314_delta0_direction` (qa l.1082): same 500-case fuzz at both
  precisions, `x + d0*u` bitwise, momenta/masses unmoved, same "momentum moved" control; qa adds |u|=1, sum u=0, the shadow's start.
* V `close_pair()` is byte-identical in `benettin.rs:991` and `qa_TASK-M3-72.rs:271`.
* S own-projection is covered four times: `shadow_own_projection` (benettin l.710), `qa_m314_shadow_own_com` (l.467),
  `qa_m314_shadow_own_monitor` (l.521), `qa_m372_shadow_own_com` (+ per-axis, l.213-245), plus all of `qa_TASK-M3-14_r972.rs`
  (405 lines, 3 tests). One parametrised check over the three forms should replace them (~400 lines).
  Also S: `qa_m314_sample_untouched`/`_pool_reads_sample` vs `shadow_not_in_pool` (l.273); `ftle_read_known`/`not_biased_low`/
  `dd10_invariance`/`kepler_vs_burrau` vs `benettin_ftle` (l.815); `qa_m372_detector_watches_shadow` vs
  `shadow_terminal_only_watches` (l.1221); `qa_m314_forms_one_map` vs `shadow_forms_agree` (l.1120).
  Unique to qa: `renormalise`, `renorm_cadence`, `completed_renorms`, `lagrange_exponent`, the a1/a2 floor file.

#### 1.8 qa_TASK-M3-07 vs regularisation.rs   ~140 lines (V partial)
`qa_m307_dt_max_property_f64/_f32` (l.377/382) compare the fold with a model over arbitrary bit patterns (NaN payloads of both
signs, +-inf, subnormals, signed zeros) and `_edges` (l.205) over hand edges. Every assertion in `regularisation.rs:
dt_max_skipped_nan_is_counted` (l.735), `_infinity_is_counted` (l.774) and `no_usable_step_sentinel_counts_skipped` (l.802) is a special
case of "fold == model" (I read the infinity and sentinel-count bodies). Keep `dt_max_skipped_count_saturates` (not in qa's model).
qa's six controls share one `expected` text but are six different mutants; give each its own message so a control cannot pass
for a neighbouring reason. S: `qa_m307_pair_table_part_2b`, `_cell_follows_time_transformation`, `_owns_time_mapping`,
`_none_is_the_stepper` vs `regularisation_compose_*`, `owns_time_mapping_composed`.

#### 1.9 qa_TASK-M3-71 vs collision_floor.rs   ~115 lines (V)
* `collision_floor_pairs` (l.94, ~45 with 2 controls) is a strict subset of `qa_floor_is_each_pairs_f32_spacing` (qa l.119): qa's
  seven hand-worked cases include own-coordinates, f32-cast-first and |x|; qa has three controls. Remove collision_floor's.
* `collision_floor_record` (l.263, ~70) vs `qa_record_is_the_largest_near_firing_and_d_min_state_floor` (qa l.257): same record rule,
  qa has four scenarios and five controls. Partial: collision_floor also asserts "a tie keeps the latch's code" and "far pair
  near_code 0". Fold the tie line, then remove. Keep `collision_floor_near_code`.
* `qa_bringup_writes_the_record_and_the_register_as_zero` is a different subject: move to bringup.rs.

#### 1.10 qa_TASK-M3-10 vs latch.rs, monitor.rs   ~160 lines (V partial)
* `qa_clamp_fuzz_any_bits` (qa l.208, ~100) is a subset of `latch.rs:f16_clamp_fuzz` (l.427): over any f32 bits and state code, a
  failed state packs `[0x7C00,0,0]` and a valid one exactly the clamp of the offline latch (exact equality, so qa's finite /
  non-negative / non-zero / top-code inequalities are implied). Both controls fail. Remove qa's.
* `qa_failed_run_packs_failed_state_values` (l.251, ~60): the same overflow fixture and sim_failed + zero drift halves are asserted
  by `monitor.rs:invariant_monitor_marks_a_non_finite_run_failed` (`check_failed`), failed-state words by
  `failure.rs:no_nan_in_storage_failed_state_values`. Not asserted there: real-run `d_min == 0x7C00`; fold into `check_failed`.
* `qa_latches_monotone_across_persists` (l.432) supersedes `latch_across_persist`'s synthetic arm (same `persisted`/`across`
  machinery, `measure()` copied); keep latch's real-march arm. Keep `qa_layout_read_with_unpack2x16float`,
  `qa_reload_persist_is_exact` (exhaustive over f16 halves).

#### 1.11 qa_TASK-M3-01 vs physics.rs   ~75 lines (V partial)
* `qa_one_distance_computation` (l.709) vs `physics.rs:pair_geometry_shared` (l.478): same assertion (3 square roots building, 0
  reading), same control (geometry built twice), and a 40-line counting `Real` copied (`Sq`/`Counted`). Keep physics; fold qa's two
  value checks; remove qa's harness.
* `qa_golden_ic_at_each_precision` z=0 half is weaker than `real_instantiations_golden`; its second asymmetric z is unique, keep.
  `real_instantiations_rows` (generated table) and `qa_real_f32_f64_only` (source scan) are complementary.

#### 1.12 qa_TASK-M4-27 vs branch_read.rs   ~50 lines (V partial)
* `_feasibility.rs` (64): word 1 of `write_feasibility` == `no_construction(k, lz)`. `branch_read_slots_of_the_decode_branches`
  (l.311) asserts the whole slot incl. that word over a superset of pairs (lz=-1 missing), **but its only control is on the M01
  slot** (l.360), so qa's control (drops the no-finite-2K* half) is the only one guarding it. Add lz=-1, move the control, delete.
* `_flags.rs` (67): literal flag words 0..7, all distinct, no write outside the slot. branch_read derives flags from the same
  functions, so this is the literal pin; keep, move into branch_read.rs.

#### 1.13 qa_TASK-M3-77 vs heggie.rs, budget.rs   ~25 V, S for the rest
`heggie_march_budget` (l.886, 5 rows) is inside `qa_m377_budget`'s `check_allowance` (8 rows at f64 and f32); only the NaN row is
missing from qa: fold, remove. S: `qa_m377_landing`/`_clamp_off`/`_registered_once`/`_non_finite`/`_step_size` vs `heggie_landing_*`,
`heggie_march_registered_once`/`_non_finite`/`_step_size`/`_floor_signal`. `budget.rs:budget_rate_allowance_is_max_of_floor_and_rate`
is a third check of max(N_min, rate*t).

#### 1.14 qa_TASK-M3-05 vs monitor.rs   ~45 lines (V partial), S rest
`com_projection_after_one_step` (monitor l.192; 5 occupants x 2 precisions x 3 ICs, one step) vs `qa_com_projection_every_step`
(qa l.271; same 5 x 2, one IC, every step of 2,000, plus drifts against hand E and Lz). Same property, different inputs, so not a
strict subset: fold the three `Z` latents into qa's `audit`, remove monitor's. S: `qa_invariant_monitor_*` vs
`invariant_monitor_*`; `qa_drift_suspect_*` vs `drift_suspect_read_time_*`; `qa_com_projection_velocity_worked` vs `com_projection_velocity_form`.

#### 1.15 qa_TASK-M3-16 vs crossing.rs   ~75 lines (V partial)
`qa_m316_half_open_literal` (l.355) vs `crossing_half_open` (l.549): both check the half-open rule on two independent cuts with
no-duplicate/no-miss telescoping. qa: random doubles (subnormals filtered out by `abs > 1e-30`); crossing: fixed set incl.
+-subnormal via `reads_as_zero`. Neither subsumes the other; merge, keeping crossing's and adding qa's strategy.
`codes()` is byte-identical in `qa_TASK-M3-16.rs:769` and `qa_TASK-M3-16_march.rs:389` (V). S: `qa_m316_syzygy_known_answers`,
`_cuts_invariances`, `_prl_fixture_against_appendix_c` vs `crossing_state_cuts`, `_body_relabelling`, `_published_words`.

### 2. Helper and fixture copies (V, exact text)
* heggie_seam.rs and logh_seam.rs share verbatim: `stored_bits` (36 lines), `seam` (17), `one_call` (15), `resumed` (12),
  `rebuilding`, `forgetting`, `catch_up`, `at_start`, `burrau`, `key` (10 each), `reaching`, `live` (8), `ic_of`, `bits` (7): ~175
  lines. Also `triple` (heggie.rs:81 = logh.rs:81), `at_r` and `state_diff` (heggie.rs = heggie_system.rs). One support module.
* The overflowing-momenta fixture (`p: [[3e19,0],[-3e19,0],[0,0]]`) is written five times: `collision.rs:946`, `failure.rs:64`,
  `monitor.rs:958`, `monitor_failed_detail.rs:46`, `qa_TASK-M3-10.rs:231`.
* Source-tree walker: `discipline_lint.rs:824`, `transcendental_pin.rs:209`, `qa_TASK-M3-01.rs:real_impls`, `links.rs:1294`.
  `uniforms()`: `collision.rs:64` = `collision_floor.rs:310` = `qa_TASK-M3-09.rs:80`. `key()`: `escape_live.rs:45` = `escape_rule.rs:57`;
  `qa_TASK-M3-68_seam.rs:91` = `_target.rs:72`. `energy()`: `escape.rs:191` = `escape_not_transient.rs:187`. About 300 lines in all.

### 3. The two named files
* **retired_link_fixture.rs (391 lines, 2 tests, 4 controls): the code is alive, the thing tested is a compatibility path.** It decodes
  the three retired beta links (`sigmoid_beta`, `tanh_beta`, `softsign_beta`) through `kernel::decode::retired::decode_retired`
  against `fixtures/retired_beta_links/pre_m2_57.json` bit for bit (recorded decoder, pinned soft f32 maths), and a second arm
  asserts that converting an old `z_beta` changes at least one bit per link (a statement about history; `NONE_CHANGED: [&str; 0]`).
  CLAUDE.md says "No backwards compatibility: there is no old app and no old files". `src/decode/retired.rs` describes itself as
  retired links, conversion, and `ASSUMED` (the link an unpinned old saved chart is read under). Other users: engine `field.rs`
  (`check_old_start_view`), `golden_frame.rs` (`frame_before`), `lookup.rs` (`retired::convert`), `qa_TASK-M2-23.rs`; kernel
  `latent_conversion.rs`. Recommend deleting this file, the fixture, `decode/retired.rs` and the old-record tests in one PR (it
  reaches the engine). If conversion stays as a feature, keep `latent_conversion.rs` (eps_phys, behavioural) and drop the bit-pinned
  fixture arm: `retired_link_fixture_decodes_bitwise` breaks on any harmless reordering of decode arithmetic.
* **mirror_step_removed.rs (259 lines, 3 tests, 3 controls): alive.** It tests current behaviour, not a removed step: the periodic
  beta over the full circle (lower-half states keep L_z's sign and round-trip; a syzygy trace continuous via `nearest_lift`;
  z_beta within [-pi/2, 3pi/2]). Controls fail when the property breaks (mirror step left in; sigma-type link jumping at beta=0;
  identity representative). `nearest_lift` is used by no other test. Only the name is history: rename to `encode_beta_full_circle.rs`.
  Not compared: `mirror_step_removed_representative` against `encode_core.rs:encode_t1_gauge`, `beta_case.rs`, `qa_TASK-M2-07*.rs`.

### 4. Bit pins and internals
* `golden_anchors.rs:golden_anchors_decode_bitwise`/`_burrau_encodes`: bit pins on today's decode and encode (anchors, keep). The
  z=0 decode is checked four times (this; `decode_join.rs:golden_ic` within `GOLDEN_EPS`; `physics.rs:real_instantiations_golden`;
  `qa_golden_ic_at_each_precision`). Only the bit pin breaks on a harmless reordering of arithmetic: owner call whether it should be
  eps_phys.
* `real_pinned_bits.rs`: intentional libm 0.2.16 pin for CPU/GPU agreement; fails only on a libm bump. Keep.
* `nsub.rs:nsub_live_readout` literal walk and `retired_link_fixture_*` (section 3).
* Not examined, worth a look: `chart_tilt.rs` (5,029 lines, 49 tests, 61 controls; `tilt_every_chart_untilted_bitwise` is a bit pin; 15
  `construction_*` tests with similar fixtures), `gallery_sweep.rs`, `ingest.rs` (14 tests, 21 controls), `lock_solver_core.rs`,
  `encode_burrau.rs` (1,783), qa_TASK-M3-02/-04/-15/-74 (no counterpart read; likely occupant.rs, wrapper.rs, last_symbol_gate.rs).

### 5. Merge targets for the qa_ files in scope
| qa file (lines, tests) | into | what remains |
|---|---|---|
| M3-01 (785, 13) | physics.rs | force hand states, pair maps, fuzz, `real_f32_f64_only`, `kernel_no_std`, asymmetric golden |
| M3-03 (1080, 11) | nsub.rs | all; nsub.rs loses four tests (1.2) |
| M3-05 (762, 12) | monitor.rs | worked projection, restores_nothing, monitor floors; drop 1.14 duplicate |
| M3-07 (901, 9) | regularisation.rs | dt_max model tests, pair table, none_is_the_stepper |
| M3-08 (944, 10) | heggie_system.rs | all but `floors` (keep heggie_system's) |
| M3-09 (917, 12) | collision.rs | tiny/huge r_coll, count mask, lookup each pair, per-pair/f32 loop |
| M3-10 (446, 5) | latch.rs | layout, reload exact, monotone |
| M3-11 (1958, 19) | readout.rs (shape part to shape_live.rs) | `Readout::point` lifecycle, departed bit, mirror unwraps, 500-IC file |
| M3-13 (500, 6) | welford.rs | slope (derived bound), thread lockstep, time moments, y landmarks |
| M3-14 (1255, 14) + r972 (405, 3) | benettin.rs | renormalise, cadence, completed, lagrange_exponent, one own-projection check |
| M3-16 (947, 9) + march (475, 4) | crossing.rs | model-based tau, tie tolerance, chronological, reverse reads inverse |
| M3-68 (1283, 13) + landing/seam/target | az.rs | `whole_is_clamped`, rest after the S comparison |
| M3-71 (396, 3) | collision_floor.rs (bring-up test to bringup.rs) | floor codes, record scenarios |
| M3-72 (382, 6) + floor (160, 2) | benettin.rs | start_exact, detector_watches_shadow, displacement_is_chosen, a1/a2 floor |
| M3-76 (514, 3) | az.rs | all three |
| M3-77 (1035, 9) | heggie.rs | landing, clamp_off, signals_counted, budget with NaN row |
| M4-27 feasibility + flags (64+67) | branch_read.rs | flags literal pin, feasibility control |
M3-02, -04, -15, -74: not compared (targets above are guesses).

### 6. Order of work (lines for effort)
1. nsub.rs four tests (270, V). 2. qa M3-11 theta_ref_code + shape block (485, V), then compare the rest (1,000, S).
3. collision.rs / qa M3-09 (770, V). 4. welford.rs (250, V). 5. az.rs three groups (280, V). 6. heggie_system.rs (450).
7. regularisation dt_max (140), collision_floor (115), latch/M3-10 (160), physics (75), benettin (80), M4-27 (50).
8. Shared support modules (300). 9. Decide on retired_link_fixture.rs.


## Appendix D. engine tests

## Test duplication audit: crates/engine (read-only)

Scope as found: 187 files in tests/ (not 191; 53 are qa_*), about 103,700 lines, 1202 `#[test]` in tests/ plus 128 in src/ (7 files with `#[cfg(test)]`, and test dirs src/contract/tests, src/telemetry/tests,
compute/tests.rs, computed_axes/tests.rs: 7,773 lines). Every tests/*.rs is its own binary (no [[test]] or harness=false entries in
Cargo.toml). Every test in tests/ has a negative_control! (counts match or exceed `#[test]`), so no kept test lacks one.

How to read the verdicts. The qa_* files were written as a second, independent oracle for the same subject, so
most pairs are "same property, different inputs or a different oracle", not copies. I label each: CONFIRMED (every assertion of the
removable test is in the kept one), or PARTIAL (say what to fold in first). I read both bodies for every pair listed under
"read". Pairs under "not read" are name/structure matches only and are NOT claimed.

### 1. Confirmed or partial duplicates, ranked by lines removable

#### 1. src/contract/tests/profile_v1.rs (2102 lines, 28 tests) against tests/qa_TASK-M0-17.rs (2365, 25) and qa_TASK-M0-51.rs (388, 5)  PARTIAL, ~1300 lines
Two complete suites for the telemetry JSON-lines profile, each with its own copy of the fixture builders (`sections`, `frame`,
`interactive`, `batch`, `lines_of`, `schema_accepts`, `place_validator`, `check_accepted`, `check_rejected`,
`check_every_scope_under_a_stage`, `keys`) about 500 lines each.
Read pairs:
- `profile_v1_stages_exactly_the_five_at_the_top` (profile_v1.rs:557) vs `qa_m017_exactly_the_five_at_the_top_in_order` (qa M0-17:556): both run the check on `interactive()` and `batch()` output; the qa one adds ordering, the src one adds `Stage::ALL`. PARTIAL: fold `Stage::ALL == FIVE` (2 lines) into the qa test.
- `profile_v1_stages_every_scope_under_a_stage` (:574) vs `qa_m017_every_scope_under_a_stage` (:574): same assertion ("has no stage as its ancestor"), same two traces. CONFIRMED subset: src one removable (~15 lines).
- `profile_v1_superset_cut_off_after_summary` (profile_v1.rs:1256, helper :1193) vs `qa_cut_off_line_after_the_summary_line_is_a_complete_session` and `qa_after_the_summary_line_only_a_cut_off_line_is_dropped` (qa M0-51): all say a cut-off line after the summary line reads as a Complete session with `dropped_bytes == tail.len()` and the summaries read. The src version cuts at every byte of two line shapes and also asserts the write-back equals the whole file; the qa version is the weaker. qa M0-51 PARTIAL subset: remove qa M0-51 (388 lines) after confirming its `check_every_cut_after_summary` cuts the same lines (I read only its head).
- Names that mirror, bodies not read: `profile_v1_superset_cut_off_*` (5 tests) vs `qa_m017_r299_*` (3 tests); `profile_v1_json_lines` / `_lines_in_their_places` vs `qa_m017_writer_writes_json_lines` / `_reader_rejects_a_misplaced_blank_or_missing_line`; `profile_v1_ranges_*` vs `qa_m017_range_edges_are_accepted_by_both`.
Keep: profile_v1.rs's version for the cut-off group (stricter), qa M0-17's for the writer/reader refusals and dump checks. Merge into one file with one builder set.
Controls: both have them; the src control for the cut-off test is a reader that treats every line as a frame record, and would fail if the property broke.

#### 2. tests/well_posedness.rs (1753) with tests/qa_TASK-M2-14.rs (1389)  PARTIAL, ~500 lines
Same 14 subjects with mirrored names. Read:
- `chart_descriptors_registered_charts` (well_posedness.rs:1093) vs `qa_m214_chart_descriptors_registered` (qa:874): both assert the latent, shape (spherical, exponential) charts are Bijective, Euclid/Burrau full range DoubleCover and one-sided Bijective. wp adds the straddling shape, Mixed and raw cases and `coupling.collisions`; qa adds more Euclid ranges (0.40-0.43, 0.42-0.9). PARTIAL both ways; fold the qa ranges into wp, delete qa's (~128 lines).
- `chart_descriptors_conserved_along_flow` (wp:1252, 26 lines) vs `qa_m214_chart_descriptors_conserved_along_flow` (qa:1003, 108): E and Lz true, K false, in both; the same control ("K read as conserved"). wp one removable after folding its registered `InvariantLK` flags `[true,false]` (3 lines) into qa's.
- `chart_descriptors_axis_fields` (wp:1279, 92) vs `qa_m214_chart_descriptors_axis_fields` (qa:1112, 126): both assert kinds and touches for the Burrau, Euclid annotation, shape and latent axes. PARTIAL; qa walks every registered axis, wp checks named ones. Keep qa's, fold wp's `direction()` and `is_physical_quantity` asserts.
- `well_posedness_double_written_refused` / `_under_determined_refused` vs the qa ones: same refusal kinds, different fixtures (wp checks exact `pinned`/`dof`, qa checks which block is named). Keep both assertion sets in one test per refusal; saves little (~40).
- NOT duplicates (read): `validate_before_resolve` (wp checks the resolved needs, qa that an invalid chart never reaches resolve): keep both.
Also in this group: `pe_axis_refused_by_validator` (wp:994) vs `qa_pe_axis_refused_by_validator` (qa M2-37): both say the PE axis is refused with `NoWarpWritten`; wp also checks K accepted, qa the axis name and message text. PARTIAL: keep wp's, fold the message assert (3 lines), drop qa's (~35).

#### 3. tests/lookup.rs (2389) with tests/qa_TASK-M2-19.rs (2279)  PARTIAL, ~500 lines
Name-for-name mirror (`lookup_forms_*`, `lookup_validation_ladder_*`, `lookup_coincident_*`). Read:
- `lookup_forms_pythagorean_and_triple` (lookup.rs:113) vs `lookup_forms_qa_pythagorean_and_triple_lock_burrau` (qa:~250): same property (Exact entries lock the Burrau system, no slice, not clamped); qa is a superset (4 pairs, scaled triples, an independent mass/side check). lookup's is removable (~60 lines incl. `check_exact`).
- `lookup_forms_entry_refused` (lookup.rs:141) vs `lookup_forms_qa_entries_refused`: qa lists 15 refusals, lookup 12; lookup also checks the text contains "Entry" and one NaN mass. PARTIAL: fold those two into qa's list, remove lookup's (~45).
- `lookup_forms_raw` (lookup.rs:223) vs `lookup_forms_qa_raw_kept_and_clamped`: qa fuzzes 64 raw z, checks only z_q1 moved; lookup checks z_alpha and z_q1 together (`moved.controls == 0b1001`). PARTIAL: fold the two-control case.
Not read: the layer 1/2/3, zero-band, clamp-rule groups (lookup 600-2389 vs qa 1000-2279): names mirror 1:1 (`..._clamp_rule_qa_beta_accepted` etc.), expect a further ~300 lines once read. Keep qa's versions (random plus fixed), fold lookup's one-off numbers.

#### 4. tests/lock.rs (1709) with tests/qa_TASK-M2-23.rs (1739)  PARTIAL, ~350 lines
Read: `lock_set_affine_centre_is_the_clicked_pixel` (lock.rs:198) vs `qa_lock_set_affine` (qa:244): same assertion (lock centre is z0 + s q1 + t q2); qa uses 100s of random planes plus corners; lock.rs adds non-finite and f64::MAX refusals. PARTIAL: keep qa's, fold lock.rs's 12 refusal lines. `lock_anchor_invariance` vs `qa_lock_anchor_property`: same property (basis edits keep the anchor, pan does not); lock.rs adds `snap_back` on an unlocked state is `NotLocked` and a snap-back control; keep lock.rs's extra control, drop one of the two fuzzers. `lock_setfields` vs `qa_lock_setfields_sim_only`: both walk set, slider, snap-back, unlock, chart lock and assert only sim fields; lock.rs also asserts undo restores; PARTIAL.
Not read: `lock_sliders`/`qa_lock_sliders_rebased`, `lock_infeasible_tilt*`/`qa_lock_validation_*`, `curve_tilt_requires_lock`/`qa_curve_tilt_needs_lock...`.

#### 5. tests/fixtures.rs (770) with tests/qa_TASK-M1-14.rs (908)  PARTIAL, ~400 lines
Both build `filled(name)` from the same named fixtures. Read: `fixtures_accessors_energy_drift_is_a_ramp` (:171) vs `qa_m1_14_fixture_energy_drift_is_a_ramp` (:219): fixtures requires each step 0.4 +- 2e-6 (a pinned value); qa requires equal steps within the accessor tolerance and each equal to the stored-state value; qa is stricter on the property, fixtures pins the constant. `fixtures_forced_failure_holds_the_failed_state` (:727) vs `qa_m1_14_fixture_forced_failure_holds_the_failed_state` (:391): same property, both with a "failed sample keeps a drift latch" control. `stored_values_no_nan*` (fixtures, 5 tests) vs `qa_stored_values_no_nan_*` (qa, 10 tests): the qa file is a superset (reads raw bytes via ledger; fixtures reads via ledger offsets too). Remove fixtures' 5 `stored_values_no_nan_*` tests and the two above (~250 lines) after folding the 0.4 constant; the rest (accessors known values, adversarial raw words) is shared subject but not read.
Also not read: qa_TASK-M1-08 (327) against export.rs (112) and field_record.rs (745): `qa_gen010_decoder_decodes_every_ledger_field` vs `export_decodes_every_field` look the same.

#### 6. tests/nav.rs (1425) with tests/qa_TASK-M2-22.rs (1090)  PARTIAL, ~350 lines
Read: `tilt_zero_leaves_q_unchanged` (nav.rs:360) is a subset of `qa_tilt_follows_the_contract_formula` (qa:375, which checks tau = 0 gives q, 90 gives d, -90 gives -d, for several planes) except the ChartConstructor/q2/z0 assertions (fold 5 lines). `tilt_range_is_minus_ninety_to_ninety` (nav.rs:485) vs `qa_tilt_refuses_tau_outside_plus_minus_ninety` (qa:469): same boundary (90.000001 refused); nav adds NaN and zero-vector refusals, qa adds the ChartConstructor path; PARTIAL. `nav_ops_slice_moves_every_pixel_by_the_same_hidden_step` (nav.rs:169) vs `qa_nav_ops_slice_is_one_hidden_step_for_every_pixel` (qa:202): same property, qa over 4 planes and 4 step sizes, nav on one plane (and a zoom control).
Mirrors not read: `named_directions_*`/`qa_named_directions_*` (6 pairs), `oblique_slice_record_*`/`qa_oblique_slice_record_*`, `tilt_curve_axis_rotates...`.

#### 7. tests/sim_uniforms.rs (1491) with qa_TASK-M3-66 (650), qa_TASK-M3-06 (936), _dt_f32 (329), _positive (157)  CONFIRMED for units, ~190 + PARTIAL ~150
- CONFIRMED: sim_uniforms.rs `units_refusal_g` / `_m_total` (:1158, :1173), `_one_dispatches` (:1198), `_order` (:1245), `_sim_key_g` / `_sim_key_m_total` (:1262, :1275) are subsets of qa M3-66: `units_refusal_listed_g` / `_listed_m_total` (same 9 values 2, 0, -0, -1, 1+-ulp, NaN, +-inf; refusal carries the value bit for bit; nothing launched), `_one_dispatches_once`, `_note_order` (qa checks 10 earlier refusals ahead of the units; sim_uniforms checks 2), `_keyed_not_dispatched`. Fold one assertion into qa's `check_reason`: the message starts "{name} {x} is refused: the kernel runs only at". Remove ~190 lines (sim_uniforms.rs 1105-1285 minus helpers still used: keep `launched`'s peer only if still used).
- PARTIAL: `sim_uniforms_defaults` (:136) vs `qa_sim_uniforms_defaults_part3`; `check_dt_macro` (sim_uniforms.rs:103) vs `check_dt_macro` (qa M3-06:131): same rule (T/65535 above 65.535, else 1e-3); sim_uniforms covers 65.535, 65.536, 65.538 (one-ulp raise); qa covers 200/65535. `horizon_refusal_dt_macro_at_f32` vs qa M3-06_dt_f32 mirror by name (not read). `horizon_refusal_r_coll_*` vs `qa_positive_thresholds_zero_and_negative_refused` mirror by name (not read).
- `dispatch_collision_radius` (collision_radius.rs:~20): its r_coll^2 threshold check duplicates `qa_r_coll_on_the_sim_key` (qa M3-09), and its "IC inside r_coll collides at step 0" is a subset of `qa_lookup_t0_collision_dispatch`. PARTIAL: move its 0.25 and 0.0 values into qa's `check_key`, delete the file's first test (~40 lines). `dispatch_collision_threshold_finite` has no twin: keep.

#### 8. tests/export_index_base.rs (210) against tests/qa_TASK-M2-33.rs (423)  PARTIAL, ~195 lines
Same three properties, same 9-field table, same controls in spirit. `export_index_base_ids_stay_0_based` checks 2 cases (collision of bodies 0,1 and escape of body 0); `qa_m2_33_export_ids_stay_0_based` checks all three pairs, escapes 0-2, triple ejection, triple collision (superset). `..._header_states_the_base`: qa checks schema text and the doc comment contains each base; the older one asserts the doc line exactly, plus `INDEX_BASES == validated ledger keys` and schema length 9: fold those 3 asserts. `..._missing_text_fails_generation`: qa tests 5 bad texts plus all-emptied plus rename; the older one tests 5 bad texts and asserts `lines.len() == 1` and unkeyed `m1` OK: fold both. Keep qa's, delete export_index_base.rs.

#### 9. tests/first_slice.rs (1364) against tests/qa_TASK-M2-86.rs (708), qa_M2-89 (404), qa_M2-93 (235)  PARTIAL, ~250 lines
Read: `first_slice_records_are_write_ic` (first_slice.rs:237) vs `qa_m2_86_records_are_write_ic_per_sample` (qa:294): same three charts, same grids, `record == write_ic(narrowed Ic)`; qa adds the `read_ic` round-trip; first_slice uses the production grid. Duplicate, keep qa's with the grid choice of both. `first_slice_equal_records_integrate_equal` (:461, HeggieRk4 + Kdk) vs `qa_m2_86_equal_records_integrate_equal_kdk` / `_yoshida4`: same property, overlapping integrator (Kdk); union the integrator list. Mirrors not read: `first_slice_runs_bitwise` / `qa_m2_86_runs_bitwise_across_threads_and_orders`; `first_slice_narrowed_correctly_rounded` / `qa_m2_86_narrow_*`; `first_slice_measure_*` / `qa_m2_86_grids_*`; `forward_table_builder_bitwise_per_sample` and `pool_matches_serial_bitwise` / `qa_m2_89_table_is_per_sample_evaluation`, `_evaluation_on_threads`.

#### 10. tests/chart_validate.rs (158) against tests/qa_TASK-M2-12.rs (159)  PARTIAL, ~140 lines
Same refusal (`ForbidsEnergyNormalisation`, naming chart and flag) for `(Lz,E)` and `(Lz,K)`, same `None` passes, same Some(0)/Some(-0) control, and the same latent-allows-everything check. chart_validate adds non-finite targets (12 edge values, message text); qa adds 3 invariant configurations and 206 random targets. Keep chart_validate.rs, fold in the 3 configs and a 200-value loop (~15 lines); delete qa M2-12.

#### 11. tests/energy_axis_mapping.rs (108) against qa_TASK-M2-37.rs (229)  CONFIRMED, ~108 lines
`energy_axis_linear_option_sim_key` (:~60) asserts: default mapping is Warped, each Linear mapping changes the config and the canonical text, the text contains `"mapping":[...]`, the text reads back equal. qa's `qa_energy_axis_linear_option_sim_key` asserts all of it for all four mappings (and the ViewState record), and its mapping check is a strict superset. `energy_axis_linear_option_kernel_mapping` is the same two `Mapping::from` asserts as the tail of the qa test. Read-back differs (serde_json from text vs ViewState restore): fold one line. Keep the qa one; both have controls.

#### 12. tests/bringup.rs (295) against tests/qa_TASK-M1-11.rs (390)  PARTIAL, ~100 lines
`bringup_pattern_native` (:~60), `bringup_pattern_changes_the_sim_key`, `bringup_pattern_sample_limit` are subsets of `qa_bringup_pattern_native_is_appendix_a` (a grid past the 65536 wrap, hand-written pattern), `qa_bringup_pattern_changes_the_sim_key` (also rejects six unknown variants and a missing one) and `qa_bringup_pattern_refusals` (2^19 limit, one quad past). Fold two asserts: the physics-variant message contains "only the bring-up mode is built", and `kernel_variant` reads back as BringUp. Keep `bringup_pattern_words` and `bringup_pattern_gpu_dispatch` (not covered by qa).

#### 13. tests/qa_TASK-M1-07.rs (193) + _boundaries (62) against tests/picking.rs (351)  CONFIRMED/PARTIAL, ~105 lines
- `qa_picking_corners` (qa M1-07:~40) is a subset of `picking_corners_report_their_uv_quad_and_z` (picking.rs:~35): same four corners, same four assertions (uv, quad_xy, quad index, z). picking.rs is stricter (exact uv equality) and has the same flip control. CONFIRMED, ~45 lines removable.
- `qa_picking_quad_boundaries` (62) vs `picking_on_every_quad_boundary` (picking.rs:~300): same property, same `floor(uv*q)` control. picking.rs's loop covers every integer position for every divisor, canvas sides 1-199, each axis; qa's covers square canvases to 512 and quads to 64 on both axes at once. PARTIAL: raise picking.rs's side limit, delete qa file.
- Keep `qa_picking_cross_check_against_the_render` (GPU render vs picking, no CPU twin).

#### 14. Helper copies (all files), ~400 lines
- `fn root() -> PathBuf { Path::new(env!("CARGO_MANIFEST_DIR")).join("../..") }`: 17 copies (invariant_gpu, per_pixel_mass_gpu, encode_gpu, flat_grid_gpu, flat_grid, validated_chart, first_slice_gpu, arctan_gpu, canon_gpu, decode_stage_gpu, baked_cap_gpu, region_d_variant_gpu, decode_cross_backend, qa_M1-14, qa_M2-06_gpu, qa_M2-24_gpu, path_support). `fn wgsl()` reading target/spirv/kernel.wgsl: 20 copies (some read survey.wgsl).
- `fn bits(..)`: 20 copies with different bodies (Ic, Decoded, Record, SimState64) but 6 are the same `Decoded<f64> -> Vec<u64>` flattening (edge_clamp, edge_clamp_floor, edge_saturate_simplex, edge_wrap, curved_view, time_coordinate) which can share one helper.
- Own PRNGs: 9 SplitMix64 copies (qa_M2-19, qa_M2-23, qa_M2-24_gpu, hold_class, chart_path_consolidate, lock_moves_no_view, scattering_chart, prim_full_order, edge_kinds_count_nav_key, trace_measurements::splitmix) plus 3 xorshift (qa_M2-89, qa_M3-06, qa_M0-47_stream). `validation::decode_f32_eps::SplitMix` already exists and is used by qa_M2-12, qa_M2-47_gpu: use it everywhere (note: seeds would change inputs, so fixed-expected values need re-checking; the random-draw tests do not pin values).
- `scratch`: only builtins_as_yours.rs has its own; qa_M0-19 and validated_chart already include `validation/tests/support/{scratch,fixture_tree}.rs` by `#[path]`: use that.
- `#[path = "first_slice/measure.rs"]` (first_slice, first_slice_gpu), `mod path_shim` (14 files) and `mod path_support` (about 18 files): these are shared once already, no duplicate; they compile per binary, which is the cost of many binaries (path_support is 624 lines, path_shim 281, compiled ~32 times).

#### 15. GPU agreement files that overlap (merge, never drop)
`canonicaliser_qa_m207_branches_agree` (qa M2-07_gpu:271) and `canonicaliser_qa_m247_branches_agree` (qa M2-47_gpu): the same CPU-f32 vs GPU-f32 canonicaliser branch check, over different state families (M2-07's `families()`, M2-47's edge/subnormal/coincident/scaled sets). Same for `_range` vs `_edge_range`. Merge the two into canon_gpu.rs as one list of families; the shared `wgsl()`, `narrow()` and `gpu()` copies go (~120 lines). Likewise `encode_qa_m215_gpu_*` (qa M2-15) beside encode_gpu.rs (`encode_beta_*`, `encode_exact_poles` vs `..._gpu_poles`, `_half_axis`): same names for two of four; not read.

#### 16. Pins of internals / today's bits (report only; goldens and anchors left alone)
- producer.rs `writers_exist_in_source` and `writers_single_in_source` (:793, :930) grep source text for `fn <name>` and call sites, so they fail on a rename or a move of a function, not on a behaviour change. `writers_are_single` (:754) only checks that a table inside the test has no repeated field: it cannot fail from a code change. Candidate: delete `writers_are_single` (~25 lines) once `writers_single_in_source` is shown to read the same table (I did not confirm that it does).
- qa_TASK-M1-14 `qa_m1_14_no_isnan_in_generated_validity_logic` and qa_M2-33's `include_str!("../src/export/generated.rs")` header tests read source text: they pin comment wording in generated code. Keep (they guard the generator) but note.
- qa_TASK-M5-01 (510, 5 tests): layout size 176, histogram capacity, accessor bit positions, first-divergence sentinel: these pin layout numbers also guarded by the ledger and by synthetic.rs `synthetic_bytes_match_the_generated_*_layout`. Not read in full; likely overlap (~150).
- qa_TASK-M1-06 `render_context_members_qa_declared_with_part_1_types`, `ctx_lanes_qa_every_section_3_field_declared_and_paired`: struct-shape pins.
- Exact-bit pins that are goldens by design (path_bitwise, composed_baseline, registry_baseline, preset_pins, golden_frame, saved_stains): leave.

#### Also seen, same subject, not compared (follow-ups, not claimed)
- src/contract/tests/canonical.rs (696, 9 tests) against qa_TASK-M0-18 (828, 11): same RFC 8785 vectors by name (`canonical_jcs_rfc8785_vectors` / `qa_canonical_jcs_rfc8785_vectors`, `_numbers_read_back` / `qa_canonical_numbers_read_back_exactly`, `_refuses_what_has_no_form` / `qa_canonical_refuses_what_has_no_form`).
- src/contract/tests/conformance.rs (1404, 22) against qa_TASK-M6-24/-28/-39 and qa_M2-21 (`store_history_key_is_one_entry` / `qa_history_key_a_drag...`, `conformance_non_conforming_double_fails_naming_the_case` / `qa_conformance_each_broken_rule_fails_naming_its_cases`).
- src/contract/tests/stain.rs (1670, 12) against qa_M7-11 (1725), qa_M7-11_ab_bound (254), qa_M1-04 (437), qa_M6-29 (470), tests/stain.rs (789), richer_params.rs: I read `stain_wires_acyclic` vs `qa_stain_wires_acyclic_property` and they are NOT duplicates (example vs property over random edits); the ramp tests (`stain_custom_stop_ramp_ab_bound` vs `qa_ramp_ab_bound_*`) and `stain_renderstate_roundtrip` vs `qa_stain_renderstate_roundtrip` remain candidates.
- src/telemetry/tests/session_header*.rs (18) against qa_M0-19 (10) and qa_M0-44 (8): `session_header_fast_math_*` has the same five names as `qa_session_header_fast_math_*`; `session_header_unified_memory_in_its_own_field` / `qa_m019_unified_memory_is_its_own_field`.
- qa_M2-82 (960) against trajectory_interface.rs (921) / _integrator.rs (609): `trajectory_interface_qa_circular_closed_form`, `_figure_eight_period_in_sim_units`, `_past_horizon_refused` and the `trajectory_interface_*` names mirror.

### 2. Tests and lines per subject group (tests/ only, src/ excluded)
| Group | Files | Tests | Lines |
|---|---|---|---|
| Path / chart switching / views (path_lock 5512, path_bitwise, path_object, chart_path_consolidate, blend_chart, curved_view) | 6 | 107 | 11,648 |
| GPU kernel stages (canon, encode, decode, decode_cross_backend, qa M2-06/07/15/24/47 gpu, dispatch checks) | 12 | 54 | 8,317 |
| Stain graph, nodes, ramps, saved stains, your_shaders (stain.rs, qa M1-04/M6-29/M7-11/M7-12, richer_params ...) | 10 | 81 | 6,405 |
| Telemetry profile and session (qa M0-16/17/18/19/44/47/51) | 7 | 66 | 5,023 |
| Lookup (lookup, qa M2-19) | 2 | 63 | 4,668 |
| Lock (lock, qa M2-23, lock_gpu, lock_moves_no_view) | 4 | 39 | 4,537 |
| Fixtures / payload / export / field records (fixtures, qa M1-14/M1-08/M1-06, export, field_record, synthetic) | 7 | 65 | 4,495 |
| Chart validation / well-posedness / descriptors (well_posedness, qa M2-14/12/37/41/43, chart_validate, energy_axis_mapping) | 8 | 47 | 4,159 |
| Sim key and dispatch (sim_uniforms, qa M3-06 x3, M3-66, M3-09, collision_radius, r_coll_floor) | 8 | 69 | 4,100 |
| First slice / forward table / pool (first_slice, qa M2-86/89/93, forward_table_builder, pool) | 7 | 43 | 3,544 |
| Trajectory interface (qa M2-82 x2, trajectory_interface x2) | 4 | 37 | 2,707 |
| Contract conformance, view state, history (qa M6-24/28/39, M2-21, M6-35) | 5 | 24 | 2,695 |
| Edge kinds (clamp, floor, composed, kinds_count, saturate x2, unfold, wrap) | 8 | 57 | 2,636 |
| Nav (nav, qa M2-22) | 2 | 46 | 2,515 |
| Backwards tables | 4 | 7 | 1,995 |
| Picking and slice uv | 5 | 14 | 1,338 |
| Export index base | 2 | 8 | 633 |
| Bring-up | 2 | 9 | 685 |

### 3. Proposed merge plan (behaviour-named; 187 binaries to about 45)
Merging cuts link time (each binary links engine, kernel, render, wgpu) and compile of path_support (624 lines, built about 32 times).
Binaries that must stay separate:
- GPU binaries: one process, one `GpuHarness` each time; all 32 files that name `GpuHarness`/`wgpu` can share ONE binary `gpu_agreement` (modules per stage: canon, encode, decode, region_d, lock, flat_grid, first_slice, presets, builtin_trig), provided tests are not run with parallel device creation hitting a flaky adapter: keep them in one binary but mark the module `#[serial]`-free; CPU/GPU agreement tests stay. A separate `gpu_render` binary for those that render to a texture (qa M1-06, M1-07 cross-check, M1-16, M7-12, stain_always_renderable, chart_slice_uv, presets) so a lavapipe failure there does not hide the stage checks.
- `validated_chart.rs` (spawns cargo on a forged fixture tree) and `qa_TASK-M0-19.rs`'s git-commit tests (spawn git, create dirs): `process_spawning` binary (2 files).
- Golden and bless binaries (golden_frame with `frame.png`, saved_stains with `data/`, composed_baseline, registry_baseline, preset_pins, path_bitwise): env vars are read-only BLESS switches (`PRINCIPIA_BLESS*`, `RECORD`, `BLESS_PRESET_PINS`), no `set_var` anywhere, so they could merge, but keep `goldens` as one binary so a bless run (`BLESS=1 cargo test --test goldens`) rewrites only goldens. trace_measurements (`TRACE_FULL`, `TRACE_REPORT_OUT`) and first_slice (`FIRST_SLICE_ARM_STRIDE`) are long measurement runs: own binary `measurements`.
- Process-global state: only OnceLock caches (lookup, field_record, supersample, measured_range, composed_decode_encode, path_bitwise, backwards_table_blend_place, your_shaders) and one thread_local (qa M2-23). These are safe to merge (caches are shared on purpose); merging lookup with its caches into one binary is fine.
- No harness=false anywhere; nothing needs it.
Target binaries, by behaviour (each a `tests/<name>/main.rs` with modules):
1. `telemetry_profile` = qa M0-16/17/18/19(minus git)/44/47/51 + src/contract/tests/{profile_v1,canonical} (move out of src: they use only the public API) + src/telemetry/tests/*
2. `lookup_and_lock` = lookup, qa M2-19, lock, qa M2-23, lock_moves_no_view
3. `chart_validation` = well_posedness, qa M2-14/12/37/41/43, chart_validate, energy_axis_mapping, validated_chart stays out, constraint_axis_refused, virial_descriptor, fixed_k_chart, scattering_chart, hold_class/hold_encode, slope_tier_declared
4. `navigation` = nav, qa M2-22, time_coordinate, lock tilt cases, curved_view, picking (+ qa M1-07 boundaries), chart_slice_uv
5. `path_and_views` = path_lock, path_bitwise, path_object, chart_path_consolidate, blend_chart, backwards_table* (7 files) (long: split in two if build time is the limit)
6. `sim_key_and_dispatch` = sim_uniforms, qa M3-06 x3, M3-66, M3-09, collision_radius, r_coll_floor, sync_quantum, stop_option, escape_record, energy ..., decode_dispatch/encode_dispatch/canon_dispatch (the `check_samples` ones that are CPU-only)
7. `payload_fixtures` = fixtures, qa M1-14, M1-08, export, export_index_base (into qa M2-33), field_record, synthetic, qa M1-06 (CPU parts), qa M5-01, bringup (CPU parts) + qa M1-11
8. `first_slice_march` = first_slice, qa M2-86/89/93, forward_table_builder, pool, supersample, flat_grid, marcher, region_d_native/variant/velocity_presets, rk45, trajectory_interface x2, qa M2-82 x2, compute_ic_state, inspector, precision_ring
9. `edges` = the 8 edge_* files
10. `stain_and_shaders` = stain, qa M1-04/M6-29/M7-11 x2/M7-12 (CPU parts), richer_params, saved_stains, field_*, graph_opens, node_*, your_shaders, outcome_palette_source, structural
11. `contract_store` = qa M6-24/28/35/39, M2-21 + src/contract/tests/{conformance,view_state,links,occupant,decoded}
12. `gpu_agreement` (all `*_gpu.rs`, qa M2-06/07/15/24/47 gpu, decode_cross_backend, canon_gpu, region_d_variant_gpu)
13. `gpu_render`, 14. `goldens`, 15. `measurements`, 16. `process_spawning`.
That is 16 binaries; splitting the large ones (5, 8, 10) in two gives about 20 (the "45" above is the cautious figure if each of today's 12 largest suites keeps its own binary). A shared `tests/common/mod.rs` holds `root()`, `wgsl()`, `bits()` helpers and the PRNG (one `SplitMix`).

### 4. Suggested order (largest, safest first)
1. Delete confirmed subsets: export_index_base.rs (after folding 3 asserts), energy_axis_mapping.rs, qa M2-12 (after folding), sim_uniforms.rs units block, qa_picking_corners, bringup's three subset tests: about 850 lines, no property lost.
2. Pair-merge the partial groups 1-6 and 9, folding the listed unique assertions: about 3,500 lines.
3. Collapse helpers (section 14): about 400 lines.
4. Then merge binaries per section 3.
Caveat: the "estimated" figures count the weaker file of each name-mirrored pair whose bodies I read at least in part; the "not read" lists could add or remove some.


## Appendix E. render, prin and ledger tests

## Test duplication audit: render, prin, ledger

Read-only. Nothing in the repo was changed and nothing was built.
"Confirmed" means I read both bodies. "Suspected" means the two files share subject, test names and
`check_*` helper names (found by comparing fn names across files) but I read only some bodies; do not delete on that.
Line counts are file lines, estimated where I say "about".

### 0. Headline

- render/tests: 124 files (48 `qa_*`, 30,118 lines; the other 76 files incl. support ~55k lines). 123 `#[test]` files plus support.
- A `qa_TASK-*` file in render, ledger and prin is, almost always, a second, independently written copy of the
  crate's own test file for the same subject (same test names with a `qa_` prefix, same-named `check_*` helpers,
  its own copy of the fixtures). Eight of the pairs I read fully show the same property on the same inputs, or on
  different inputs through a different entry point.
- Total qa lines: render 30,118; ledger 41 qa files 21,180; prin 3,124. Not all is duplicate, but my read pairs
  suggest 40-60 per cent of it is. That is an upper bound of roughly 25-35k lines across the three crates; the
  confirmed part (read) is in sections 1-3.
- prin: `qa_TASK-M0-18*` (2,153 lines in 3 files) restates `profile.rs` (2,235 lines) test for test. Biggest sure win.
- ledger: about 16 tests say "the checked-in generated file equals the emitter's output", each with its own copy
  of the helper and its own one-digit-edit control. One loop over `gen::generate(.., EMITTERS)` covers all.
- 12 prin test binaries, 124 render, one ledger. Proposed: prin 3, render about 5, ledger 1 (unchanged).

### 1. prin (crates/prin/tests) — confirmed, ranked

Kept file: `profile.rs` (33 tests, every one with a `negative_control!`), unless stated. All its controls exist
and name the test; the ones I read (json_lines, six_percent, p95, threshold_exact, show_pretty, show_plain,
no_gpu, frames_refused, core_counts) each feed a deliberately wrong input and expect the named message.

| removable (qa) | kept | shared assertion | verdict |
|---|---|---|---|
| qa_TASK-M0-18.rs:244 `qa_profile_file_is_json_lines_against_schema_v1` (about 50 incl. helpers) | profile.rs:213 `profile_file_is_json_lines_against_schema` | both: ends with newline, `frames + 2` lines, each compact, each validates against header/frame/summary schema | partial: qa is stricter (frame index `i-1`, runs 0/1/6 frames); profile also runs the typed reader `profile::read`. Fold frame-index check and the frame list [0,1,6] into profile; drop qa |
| qa_TASK-M0-18.rs:679 `qa_profile_diff_six_percent_each_scope_kind` (about 80 incl. `raised_six_percent`, `Times`, `trace`) | profile.rs:760 `profile_diff_six_percent_regression` | exit 1 at 5%, exit 0 at 10% for a 6% rise | partial, and here the qa is the stronger one: five scope kinds (frame_ms, stage_ms, nested CPU, GPU pass) against one (integrate/quadtree). Keep qa's, drop profile's, but fold in profile's "same file at 0% passes" and the `scope integrate/quadtree: ... REGRESSION` line check |
| qa_M0-18.rs:934 `qa_profile_diff_threshold_is_exact` (about 45) | profile.rs:1143 `profile_diff_threshold_is_exact` | 100 -> 107 at 7% passes, not a regression | partial, qa stronger (one ulp above, decimal thresholds). Fold profile's 6.99% and 0.1*1.07 case into qa; drop profile's |
| qa_M0-18.rs:740 `qa_profile_diff_compares_p95_not_mean_or_max` | profile.rs:795 `profile_diff_p95_is_nearest_rank` | the p95, not max/mean, is compared; 19th of 20 | different oracles (qa behavioural, profile also unit-tests `percentile`). Keep both or fold; not a drop |
| qa_M0-18.rs:1270 + 1306 `qa_profile_show_pretty_*` (two tests, about 70) | profile.rs:1309 `profile_show_pretty_indents_each_line` | printed JSON parses to the file's values, indented | qa stricter (per record), profile also covers the 20-frame fixture. Keep qa's `check_pretty`, drop profile's |
| qa_M0-18.rs:1320 `qa_profile_show_plain_prints_file_unchanged` (about 20) | profile.rs:1339 `profile_show_plain_prints_lines_unchanged` | `printed == file bytes` | full duplicate. Drop qa; kept control (pretty output fails the check) is not needed because profile's own control stays |
| qa_M0-18.rs:1381 `qa_profile_no_gpu_synthetic_header` + `_missing_key` (about 85) | profile.rs:1717 `profile_no_gpu_header_nulls_the_gpu_fields` | api "none"; driver, gpu, gpu_cores, memory, precision all present and null | profile stricter (device.cpu equals the system's, core counts). Drop qa; fold the "precision key present and null" negative arm (qa control) into profile |
| qa_M0-18.rs:1562/1597 `qa_profile_no_gpu_typed_and_schema_accept_none`, `_null_is_not_a_missing_key` | profile.rs:1763 `profile_no_gpu_typed_and_schema_accept_the_header` | typed reader and schema accept api "none" | suspected full duplicate (names and helper `typed_reads`/`typed_accepts` match; bodies not read in full) |
| qa_M0-18_rulings.rs:123 `qa_r327_frames_past_u32_refused` (about 50) | profile.rs:1705 `profile_file_frames_past_u32_refused` | `--frames 2^32` exits 2 | qa stricter (also u64::MAX, -1, and checks no file written). Keep qa's check, drop profile's |
| qa_M0-18_rulings.rs:181/200 `qa_r329_run_writes_both_core_counts`, `_total_reported_on_macos_and_linux` (about 70) | profile.rs:1669 `profile_file_header_core_counts` | `cpu_cores` absent, `cpu_cores_available` equals available_parallelism, total >= available | full duplicate (two qa tests are the same call with different frame counts). Drop both; keep profile's |
| qa_M0-18_base.rs:110 (137 lines, own `prin/scratch/path_str`) | profile.rs:1175 `profile_diff_no_frames_new_exits_2` last assert (BASE with no frames exits 2) | exit 2 | partial: qa also checks the message "base has no frame" and does not blame NEW, three shapes of BASE (complete, header only, cut-off frame). Fold those three cases into profile's check_no_frames; delete the file |
| qa_M0-51.rs (593 lines, 4 tests) | profile.rs:1453 `profile_show_cut_off_after_summary`, :1558 `profile_diff_cut_off_after_summary`, :1227 `profile_diff_incomplete_new` | notice "its N bytes" after the summary line; "session incomplete" only when cut before summary | suspected partial (read profile's side and the qa test list, not the qa bodies). qa has its own hand-built `header_line/pool/frame` fixtures (about 120 lines) that duplicate qa_M0-18's |

Estimate: dropping or folding as above removes about 1,300 of the 2,153 lines in the three `M0-18` files, plus about
300 from `qa_M0-51` once its fixtures are shared (suspected). Helper copies that go with it: `prin()` x6,
`scratch()` x5, `s()/path_str()` x6, `saved_backbone` x2 (profile.rs:311, qa_M0-18.rs:161), `show()` x3, `diff()` x3,
`header_line/empty_sections/pool` x2 (qa_M0-18.rs:520-560 and qa_M0-51.rs:51-80).

Not duplicates, keep: `qa_M0-47` (stream flush on kill, unwritable trace; no matching test in profile.rs at the
level of the process), `qa_M0-44` (fast_math header; fold the assertion into profile's no-GPU header test),
`qa_M0-01` + `qa_M0-01_controls` + `support/qa_m0_01.rs` (71 lines in 3 files for two tests; merge into one file,
controls inline under `#[cfg(feature = "controls")]`), `node.rs` (includes `../src/node.rs` by `#[path]`: it
recompiles prin's source as a test module, which is a unit test living under tests/).

`prin/tests/scratch_guard.rs` (7 lines) includes validation's `support/scratch_guard.rs` (227 lines), which is also
included by validation's and xtask's own `scratch_guard.rs`: the same tests (spawning child test processes) run
three times against one shared `scratch.rs`. Keep validation's; drop prin's and xtask's. Removes one binary here,
227 lines of test code compiled and run per extra crate. Its control arms stay in validation's copy.

### 2. render (crates/render/tests) — confirmed, ranked by lines

Kept test: the crate's own (non-qa) file, unless stated. Controls: every kept test I list has one
(`print_registry_entries` 25/25 tests, `assemble` one_path and backbone_absent_slots, `debug_views` winding,
`display_names` 8/8, `combiner` 12 controls for 12 tests); I read each and each feeds a wrong input that the check rejects.

| removable | kept | shared assertion | verdict |
|---|---|---|---|
| qa_TASK-M2-42.rs `qa_teardown_cache_drop_releases_*` (:119-137), plus the whole of pipeline_teardown.rs (215) | the other way: keep qa_M2-42 `qa_teardown_children_exit_by_status` (:355), drop pipeline_teardown.rs `pipeline_teardown_exits_by_status` | child test binary re-run on one test, compiled pipeline must not outlive cache drop (`assert!(first.upgrade().is_none())`), child must not die by signal; qa runs 8 children incl. "fault" control, `sequence`/`leak` arms are subsumed by `check_cache_releases(queued, keep)` | strict subset, about 215 lines (plus duplicated `node()`/`stain()` fixtures, about 25 lines). Keep qa_M2-42's controls (SIGSEGV child named) |
| qa_TASK-M1-12.rs (1,296, 16 tests) | debug_views.rs (1,377) | 8 same-named checks: winding, hash, last_symbol, live_shape_undefined, norm, reduced, reductions, symbols. Read `check_winding` in both: GPU probe of `orbit_count` and `retrograde` against a CPU reference plus the view tile colour | confirmed for winding (`qa_derived_orbit_count_and_retrograde_exact` :474 vs `derived_views_match_cpu_winding` :530; difference: qa references `floor(|theta|/2pi)`, debug_views a separate `winding_reference`). Others suspected. Up to about 700 lines |
| qa_TASK-M2-32.rs (1,797, 14 tests) | outcome_view.rs (1,229) + presentation_no_hatch.rs | 5 same-named checks: classifier, fill, measured, twin, variant_evidence | suspected, bodies differ in length (variant_evidence 74 vs 87 lines, diff 139): possibly different oracle values. Read before merging. Up to about 800 |
| qa_TASK-M1-03.rs (1,390, 12 tests) | prelude.rs (1,540) | `check_generated`: emitter output equals checked-in prelude and says it is generated (prelude.rs:269 vs qa:390); same custom node compiles (`check_custom_node`), range_norm, LUT stops, hatch collides with no palette entry (both have the 8 palettes) | partial. qa asserts exactly one emitted file at the path and "Generated" in first 3 lines; prelude asserts path via `prelude::PATH` and a fixed first line. Equal strength. Drop the qa copy, fold nothing. About 600 lines of 1,390 suspected the same; `check_generated` (about 40) confirmed |
| qa_TASK-M1-04.rs (1,189, 16) | assemble.rs (2,340) | `qa_backbone_none_is_the_identity` (:381) vs `backbone_absent_slots_are_the_identity` (:447); `qa_one_path_a_builtin_is_a_custom_of_its_text` (:459) vs `one_path_a_builtin_...` (:475): both assemble the built-in and a custom of its text and compare after dropping comment lines; `qa_custom_reads_any_tier_*` vs `custom_reads_any_tier` | confirmed partial. qa's one_path also checks an unknown built-in id is refused (fold into assemble). About 450 lines |
| qa_TASK-M7-54*.rs (7 files: 1,178+87+115+155+273+200+222 = 2,230) | print_graph_model.rs, print_registry_entries.rs, print_port_types.rs | `check_categories`: `render == "Print source"` and no label `"Source"` or containing "post" (print_registry_entries.rs:143 vs qa); `check_stain_refuses`: print_registry_entries is stricter (also needs "Print graph" in the error); `check_cycle`, `check_missing`: names the cycle / setting | confirmed for categories, stain_refuses (kept stricter), cycle and missing (crate's `check_missing` also asserts node and parameter names, stricter). About 700 lines of the 1,178-line `qa_M7-54.rs` (18 tests); the 6 small `_blank/_breaks/_comments/_fix/_lex/_names` files are lexer cases (1-3 tests each, 87-273 lines) that belong inside print_registry_entries as parameter rows, not a duplication |
| qa_TASK-M7-04.rs (720, 10) | combiner.rs (979) | `check_ab_bit_stable`: (a, b) unchanged bit for bit, f32 and f64, default and other ranges (combiner.rs:84 vs qa:186). Differs only in entry point (`combine::replace_l_lab` vs `replace_l_oklab`, which is RGB -> OKLab -> read back) | same property. Keep both entry-point arms in one `check_ab_bit_stable`; drop qa. Also shared: default_l_is_b, l_ownership, truth_table. About 350 lines |
| qa_TASK-M7-05.rs (1,290) | compaction_ramps.rs (2,005) | 6 same-named checks: defaults, either_role, gpu_forms, monotone, restyle, sentinel | suspected. About 600 |
| qa_TASK-M7-13.rs (846) + qa_M1-08 (692) | registry_scan.rs (813) + registry.rs (453) | 5 same-named checks: custom, input_domains, six_fields, slots, wired; `scratch()` copies (AtomicUsize counter) in 6 files | suspected. About 500 |
| qa_TASK-M7-27/_n_records/28/29/_present/30/_definition (7 files, 3,370 lines) | embed_record, embed_tiled, embed_survives, embed_hybrid | `check_magic`, `check_new_version`, `check_corrupt`, `check_majority_wins`, `check_none`, `check_report`, `check_survives` (same names); same fixtures `noise()` | suspected. About 1,200 |
| qa_TASK-M1-10 (1,006), M1-09 (942), M2-34 (1,086), M2-33 (101), M3-70 (802), M3-05 (551), M1-14_independence (686), M7-08 (765), M7-02 (860), M7-20 (1,146), M7-03 (654), M1-07 (743), M1-05+_shared (1,184), M3-73 (352) | outcome_state, numeric_views, presentation_no_hatch+debug_view_styles, outcome_state, drift_views, drift_views, colour_independence, categorical_palette, oklab_transcription, cvd, codegen, coords, pipeline_runtime, ftle_views_state_provisional | 3-5 same-named `check_*` per pair (e.g. `check_edit/check_legend/check_outcome/check_running/check_state_view` for M1-10 vs outcome_state; `check_mirror`, `check_achrom` cvd; `check_transfer` oklab; `check_deterministic/comment/slider` codegen) | suspected. Total about 4,000 |
| qa_TASK-M1-17, M1-18_r434, M1-20, M2-29, M2-31, M3-13, M7-12, M7-75 | not_yet_style, structural, numeric_views, stain_graph | same subject, no shared `check_` names | not established; treat as unique until read |

Confirmed + suspected, render qa files: about 8-10k removable lines of 30k.

#### Tests that pin today's bits or old outputs (render)

- `field_ramp_node.rs` (786) pins `data/field_ramps_before.txt` (79 KB), `field_ramp_specs_before.txt` (33 KB), `declared_code.txt`:
  "every default ramp is the node as it was", "every ramp draws the picture it drew". These are a refactor oracle (code
  text of an old generator); they will fail on any legitimate change to generated ramp code and say nothing about
  behaviour beyond the picture test. Keep the picture/CPU-twin assertions; delete the text snapshots once the
  refactor has landed (about 177 KB of data and three tests).
- `field_source.rs:119` `every_field_assembles_as_before` pins an oracle copy of the old generator (:16).
- `declared_code.rs` `declared_code_is_unchanged` is a digest of generated code (22 KB data file).
- `runtime_wgsl.rs` `runtime_wgsl_is_checked_in` is a freshness check (fine, see ledger section).

#### Helper copies (render)

- `fn root()` identical 3-line body in 13 files (cvd, debug_view_styles, decode_preset, not_yet_style,
  oklab_transcription, prelude, qa_M1-03, qa_M7-02, qa_M7-04, qa_M7-12, qa_M7-20, qa_M7-75, read_side_shape);
  `fn read(rel)` identical in about 10 (same two lines after `root()`).
- `fn scratch(case)` with a private `static NEXT: AtomicUsize` in 6 (node_registry, pipeline_runtime, qa_M1-08, qa_M7-13, registry, registry_scan).
- `fn tolerance()` reading the oklab round-trip gate config, same doc line, in qa_M7-04, qa_M7-12, qa_M7-75 and
  variants in oklab_transcription and qa_M7-02 (5).
- `fn noise(len, seed)` xorshift with `seed.wrapping_mul(2_654_435_761) | 1` in embed_hybrid.rs:26 and embed_survives.rs:25 (same first line); embed_tiled.rs:26 and export_png.rs:104 each have their own generator.
- `fn bits(c: [f32;3]) -> [u32;3]` in chazy_stains.rs:339 and qa_M7-12.rs:106.
- `fn gpu()` / `GpuHarness::new` wrapper in 36 files; `node()/stain()` in pipeline_teardown and qa_M2-42 identical 20 lines.
- `#[path = "support/..."]` includes: 18 (palettes.rs in 7 files: chazy_stains, cvd, debug_view_styles, not_yet_style,
  prelude, qa_M7-20, structural; outcome_modes.rs in 3; print_fixtures.rs in 5; decoder_cases.rs in 2; old_ramp.rs in 1).
  Each include compiles the support file once per binary; a merged binary compiles it once.
- Own PRNGs besides noise: the hash/LCG in qa_M1-05.rs:146 (`1_664_525`), prelude.rs:1138 `0x9E37_79B9_7F4A_7C15`.

### 3. ledger (crates/ledger/tests/all) — one binary already; 85 files, 40,976 lines, 590 tests

#### 3a. "Generated file equals emitter output" repeated

Same shape, own helper and own one-digit-edit control each, confirmed by reading arctan, circle, nsub, steppers
(each `check_emitted(&on_disk())`, assert `gen::generate(&layout(), EMITTERS)` has the path and its contents equal the file):
arctan.rs:50, circle.rs:49, nsub.rs:44, steppers.rs:40, prelude.rs:336 `prelude_checked_in_is_the_emitters_output`,
qa_M0-09.rs:46, qa_M0-10.rs:97, qa_M1-08.rs:755, payload_wgsl.rs:474, quad_reduction.rs:1003, reductions.rs:239,
catalogue.rs:910, derived.rs:696, link_registry.rs:373, qa_M0-12.rs:772 (the schema version constant, a different
check), per_member_loads.rs:810, plus the qa_M2-01 and qa_M2-54 equivalents (suspected). One test iterating all
emitters over all disk files, with one control (flip one byte of any file), subsumes them. Each is about 30-40 lines
with its control: about 450-550 lines. Each separate control that edits a literal digit ("0x2168_C235") is tied to
today's file contents.

#### 3b. qa file vs crate file, confirmed by reading

| removable | kept | evidence |
|---|---|---|
| qa_TASK-M2-33.rs (439, 7 tests) | display_names.rs (416) | 5 same-named checks. `check_class_names`: for every state/detail, class equals "bounded / nothing yet" unless state is escape or collision; nine distinct classes (qa:`check_class_names` vs display_names `check_class_names`); `check_predicate` same list of internal-id strings (qa has 11, display_names 13 cases, stricter). display_names also asserts `f(8,0) == None` and `f(0,4) == None`. qa extra: a literal name table for collision/escape (fold into display_names' `NAMES`). Drop qa, about 300 lines |
| qa_TASK-M0-35.rs (549) + _r2 (121) | layout_static.rs (449) | `qa_layout_static_overlap_is_refused_naming_word_fields_and_bits` (qa:107) vs `layout_static_overlap_names_word_and_bits` (:79): both build a ledger with two fields overlapping, assert generation fails and the message names the word, the fields and the bits. qa adds: field over a reserved span, two fields on identical bits, three-way overlap (_r2). Fold those three cases into layout_static, drop qa. Same names for uncovered_bits, float widths, vector at packed location, f16 range. About 450 lines |
| qa_TASK-M0-09.rs, _r2 | payload_ledger.rs | same names: generated file is emitters' output, part_1 names in ledger, precision rule, catalogue scalars; `check_floors`, `check_floor_refused` shared. Suspected about 400 |
| qa_TASK-M0-10.rs (192) | payload_pack.rs | `check_dmin_sentinel` shared; descriptor table, reserved bits 10-15, dmin unset infinity (all same-named). About 150 |
| qa_TASK-M0-13.rs (773) + _members (216) | payload_wgsl.rs (859) | same subject (layout of generated WGSL), no shared helper names. Suspected about 400 |
| qa_TASK-M0-12 (856) + _codes (255), qa_M0-46 (1,008) | schema_version.rs (929), schema_version_links.rs (392) | "every field changes the version", "source order does not change", "citation-only edit leaves version"; `check_refused`, `check_unchanged` shared with schema_version_links. Suspected about 900 |
| qa_TASK-M2-01 (1,035) | link_registry.rs (844) | 5 same checks: current, compat, defaults, refused, two_notes. About 500 |
| qa_TASK-M5-01 (1,578) + _bin (256) | quad_reduction.rs (1,431) | `check_capacity`, `check_no_f16`, `check_table` shared. About 800 |
| qa_TASK-M1-01 (1,810) | derived.rs (1,669), per_member_loads.rs (822) | `check_drifts, check_fractions, check_no_isnan, check_not_stored, check_tier_absent` shared with derived.rs; per_member_loads same subject ("each field loads only its own members"). About 900 |
| qa_TASK-M1-08 (1,076) | catalogue.rs (919) | `qa_gen010_*` vs `one_source_four_artefacts_*`; `qa_gen011_*` vs `new_field_in_catalogue_*`. About 500 |
| qa_TASK-M1-09 (845) | numeric_view_template.rs (1,768) | `check_template` shared; "every numeric view is the template". About 400 |
| qa_TASK-M0-11 (339), qa_M1-06 (171), qa_M0-41_driver (203) | quad_reduction.rs, renderquad.rs, gen_run.rs | `check_members`, `check_subset` shared; driver cases vs gen_run (untouched / rewritten / absent) probably the same list. About 400 |

Ledger qa total 21,180 lines; confirmed and suspected overlap about 5-6k lines.

#### 3c. Tests that pin today's exact bits

- qa_TASK-M2-41.rs (1,304, 15 tests, 16 controls): a chain of historical schema-version hashes
  (`PRE_FLOOR_PROVISIONAL_VERSION`, `PRE_REGISTER_...`, `PRE_DEPARTED_...`, `PRE_SENTINEL_...`, `PRE_LAG_...`, `PRE_PERIODIC_...`,
  `PRE_BUDGET_...`, `PRE_REBOOT_...`, `PRE_IMAX_...`, about ten 64-bit constants) with eight `qa_m241_hash_*_is_the_one_change`
  tests, each rebuilding "today's ledger minus change X" and asserting it hashes to the old constant. These do not test
  a property the current code can lose; they are a record of past versions and need an edit whenever an upstream byte
  moves (the file header says so). The surviving property is "a hashed entry change moves the version, an unhashed one
  does not", which `schema_version.rs` and qa_M0-12 already cover. Candidate: delete the chain, keep `qa_m241_declared`,
  `c1_injected_refused`, `range_widened_refused`, `range_interior_sampled`. About 700 lines.
- `qa_M0-12.rs:772 qa_m012_the_checked_in_constant_is_the_hash` and `schema_version_emitted_equals_the_computed_hash`:
  both say the checked-in schema version equals the recomputed hash; keep one.
- `payload_wgsl.rs`: `continuation_table_generated_rust_and_wgsl_equal_the_frozen_arrays` and qa_M0-11
  `qa_ledger_continuation_table_is_payload_section_3`, qa_M0-12 `..._continuation_table_is_payload_section_3s`: three
  tests hold the same continuation table literal. Keep the involution/inverse properties (continuation_table_digit_maps_are_involutions), one literal.
- `fixtures.rs` `fixtures_figure_eight_digits_are_the_corpus` pins digits to a corpus file (fine as a data check, not behaviour).
- qa_M0-12_codes `qa_m012_the_generated_state_constants_are_payload_section_2s` vs state_detail_roundtrip: one pins
  constants, the other round-trips; not duplicates.

`layout.rs` (319 lines) holds `every_test_source_is_a_module_of_all` and `never_runs`: it is the guard that every
file under tests/ is a `mod` in `main.rs`; good, keep.

### 4. render/src unit tests

Only `src/pipeline_cache.rs` has `#[test]` (5 tests, lines 1348-1454), each with a control. They test the cache in
isolation (inline compile on caller's thread, panicked compile is an error, drop waits for worker, superseded requests
never compile, dropped uniform takes its write). `pipeline_teardown_drop_waits_for_the_worker` (src:1396) and
`pipeline_runtime.rs:704 fragment_cache_latest_request_wins` are about the same cache but do not assert the same thing
(src checks the hold lock; the integration test checks Requested::Pending). No duplicate.

### 5. Merge plan and binary count

Current: render 124 files = 123 test binaries + support; prin 12 binaries; ledger 1.

#### prin (12 -> 3)

1. `prin/tests/profile/main.rs`: profile.rs + qa_M0-18 + _base + _rulings + qa_M0-44 + qa_M0-47 + qa_M0-51, split
   into modules `file`, `scenario`, `diff`, `show`, `no_gpu`, `stream`, `cut_off`. One copy of `prin()`, `scratch()`, fixtures. Uses `CARGO_BIN_EXE_prin`.
2. `prin/tests/node.rs` (own binary only if the `#[path = "../src/node.rs"]` include stays; better, move that to a unit test in `src/node.rs` and merge into 1).
3. `prin/tests/help.rs`: qa_M0-01 + controls + support (one file, controls under cfg).
Delete `scratch_guard.rs`.

#### render (about 123 -> 5)

Process-global state or own binary needed:
- `teardown` (own): qa_M2-42 (the only copy left of pipeline_teardown). It re-execs `current_exe()` with a test name
  filter and `--exact`, children killed by signal, `#![cfg(unix)]`. Cannot share a binary with others because the
  filter and "ran 1 test" check depend on the binary containing the named test and the exit status of the whole process.
- `gpu` (one binary): the 71 files using `GpuHarness` (prelude, assemble, outcome_*, drift, cvd, oklab, embed_*, etc.),
  as modules named by behaviour: `prelude_and_palettes`, `assembly`, `pipeline_cache`, `coords`, `views_numeric`,
  `views_debug`, `outcome_and_palette`, `drift`, `colour_science`, `ramps`, `embed`, `presets`, `registry_gpu`. Devices are created per test
  (`GpuHarness::new`), so shared use is fine. Risk: `other_peoples_shaders.rs` ("the gate's state is the process's:
  each arm has its own source") and `custom_node_fallback.rs` call `device().destroy()` on their own device; they
  tolerate a shared process but keep an eye on lavapipe teardown, which is the reason for the teardown binary.
- `cpu` (one binary): the 52 files that never touch a GPU (print_*, node_declarations, node_guide, registry*, graph_text,
  keyed_by_code, loop_bound, richer_params, resolve, structural text checks, chart_words, codegen parse, read_side_shape,
  runtime_wgsl, node_registry). Several write scratch directories (`fs`, with `AtomicUsize` counters): share one `scratch()` in `support`.
- `data`: `tests/data`, `fixtures/`, `support/` directories stay; with one binary the six `#[path]` includes collapse to `mod support;`.
Possible fifth: `fragment_table_route` and qa_M1-03 use `catch_unwind` for controls only; no global state; they merge into `gpu`.
Nothing in render sets env vars or `harness = false`. There is no `[[test]]` table, so every file is its own binary today; set `autotests = false` and name the one `main.rs` per binary as ledger does (ledger's `layout.rs` guard test already shows how to forbid a stray file).

#### ledger (1, keep)

Already one binary. Inside it: merge each qa module into its crate-file module (section 3b), put the 16 freshness
tests into one `generated.rs`, and drop qa_M2-41's hash chain. Ledger's `main.rs` lists 85 `mod`s; the target is about 45.

#### Proposed behaviour names (render, merged)

- `prelude_and_palettes` <- prelude, qa_M1-03, qa_M1-17, qa_M1-18_r434, qa_M1-20, not_yet_style, not_yet_grey, structural, uv_absolute_banding (about 60 tests, 5,949 lines)
- `assembly` <- assemble, qa_M1-04, qa_M7-12, qa_M7-75, stain_graph, what_matters, loop_bound, node_needs, custom_node_fallback, other_peoples_shaders, keyed_by_code, graph_text, declared_code (109 tests, 9,863)
- `pipeline_cache` <- pipeline_runtime, qa_M1-05(+_shared), stain_view, observation_taps (about 48 tests; teardown separate) (4,745)
- `coords` <- coords, qa_M1-07(+_ctx), synthetic, chart_z_quad_local, fragment_place_depth, chart_words (45, 3,567)
- `numeric_and_debug_views` <- numeric_views, qa_M1-09, qa_M2-31, debug_views, qa_M1-12, qa_M1-15, qa_M3-13, diffusion_sentinel, ftle_views_state_provisional, qa_M3-73, debug_view_styles (80, 6,749)
- `outcome_and_palettes` <- outcome_state, qa_M1-10, qa_M2-33, outcome_view, qa_M2-32, presentation_no_hatch, qa_M2-34, colour_independence, qa_M1-14_independence, categorical_palette, qa_M7-08, chazy_stains, outcome_palette_source, field_kinds (105, 11,022)
- `drift` <- drift_views, qa_M3-05, qa_M3-70 (33, 2,959)
- `colour_science` <- oklab_transcription, qa_M7-02, cvd, qa_M7-20, combiner, qa_M7-04 (about 57)
- `ramps` <- compaction_ramps, qa_M7-05, field_ramp, field_ramp_node, field_source (about 59)
- `codegen_and_declarations` <- codegen, qa_M7-03, node_declarations, node_guide, richer_params, site_blend (79, 4,445)
- `registry` <- registry, registry_scan, qa_M7-13, qa_M1-08, node_registry, read_side_shape, runtime_wgsl (39, 3,521)
- `print` <- print_graph_model, print_port_types, print_registry_check, print_registry_entries, qa_M7-54 (+6 small) (72, 5,108)
- `embed` <- embed_*, export_png, qa_M7-27 (+_n_records), 28, 29 (+_present), 30 (+_definition), fragment_table_route (130, 7,940)
- `presets` <- preset_load, preset_twins, roundtrip_preset, decode_preset, resolve (26, 1,859)
All modules sit in `gpu` or `cpu` binary according to GPU use; `teardown` separate.

Compile-time benefit: render links 123 test executables today; the plan gives 3 (gpu, cpu, teardown).

### 6. Not read, do not act on

Suspected-only rows above (M2-32, M7-05, M7-13, M7-27..30, M1-09, M1-10, M2-34, M7-08, M7-02, M7-20, M7-03, M1-07,
M1-05, M3-70/05, M3-73, ledger M0-09/10/13/12/46, M2-01, M5-01, M1-01, M1-08, M1-09) are matched by test name and
`check_*` helper name; open both bodies for the first three assertions before cutting.
Not examined: render `synthetic.rs`, `site_blend.rs`, `richer_params.rs`, `what_matters.rs` for internal duplication;
ledger `constants.rs` vs qa_M0-08 / M1-18 (same subject, no shared helper names), `declared_ranges.rs` vs qa_M1-17/M1-21/M2-03/M5-32.


## Appendix F0. validation tests

## Test duplication audit: crates/validation (tests/, src/ unit tests, cross-crate)

Read-only. Nothing in the repo was changed, nothing was built. All line counts are file lines, including each test's
negative_control! block. "Keep" means the test that stays. Where I read only one side in full I say so.

### 1. Size by subject group

tests/ holds 168 top-level `*.rs` files (each is its own binary, so 168 integration-test binaries, plus tests/support/*.rs
and tests/projection/mod.rs, which are not binaries), 70 of them `qa_*`. src/ holds 45 `#[test]` (gpu 17, spawn 9, bench 7,
prop 4, first_slice 2, cross_backend 2, control 2, bringup 1, bin/qa_child 1). Nothing uses `harness = false`; nothing calls `set_var`.

| Group | Files | Tests | Lines |
|---|---|---|---|
| Integrator and gate evidence (heggie, az, logh, drift, order, reversibility, brutus, burrau, benettin, escape, chazy, literature import, inspector, ...) | 41 | 282 | 21,448 |
| Round trip, presets, charts, golden scenes, debug and structural scenes, links, bodyplane, stop images | 40 | 180 | 16,498 |
| Cross-backend, parity, tiers, decode agreement, projection, oklab, eps_phys, nsub, shape round trip | 33 | 266 | 15,998 |
| Process helper, scratch, own_target, control pairing, control-only targets | 25 | 65 | 4,329 |
| GPU harness, backend choice, toolchain, codegen self-test, bench | 19 | 77 | 5,459 |
| Convergence and gate report | 6 | 51 | 2,404 |
| Other (reregistration) | 1 | 6 | 388 |

### 2. Confirmed duplicates, ranked by lines removable

Each confirmed finding: both bodies read. Control column says whether the kept test's negative_control! exists and would
still fail when the property breaks (I read each arm).

#### D1. Child-process timeout helper tested four times (about 650 lines)
- Tests: `crates/validation/src/spawn.rs:253-645` (module `tests`, 9 tests, about 390 lines);
  `tests/qa_TASK-M0-26.rs` (349 lines), `tests/qa_TASK-M0-26_gone.rs` (152), `tests/qa_TASK-M0-26_r217.rs` (400).
- Same property, same shape of input (a `sh -c` child that sleeps past a short timeout, with or without a grandchild or a
  SIGTERM trap):
  - `spawn_kills_a_child_that_outlives_the_timeout` (spawn.rs:278) = `qa_m0_26_a_child_past_the_timeout_is_killed_named_and_gone`
    (qa_M0-26.rs:~150). Both assert TimedOut, the error names the child, `kill -0` says it is gone.
  - `spawn_ends_the_group_of_a_child_that_outlives_the_timeout` and `spawn_ends_a_grandchild_that_ignores_sigterm`
    (spawn.rs:~340-380) = `qa_r217_a_hanging_child_and_its_grandchild_are_gone_after_the_timeout` and
    `qa_r217_no_process_of_the_group_remains_after_the_timeout` (r217.rs:~170-230) = `qa_m0_26_a_child_ignoring_sigterm_is_still_killed`.
    All assert child, grandchild and group are gone after the timeout.
  - `spawn_returns_once_the_group_is_gone_after_sigkill` (32 runs) = the three tests of `qa_TASK-M0-26_gone.rs` (16 runs
    each: `a member of the child's process group could still be signalled as the helper returned`). The gone file is the weaker
    on runs, the same on assertion.
  - `spawn_gives_a_timed_out_child_its_grace_after_sigterm` = `qa_r217_a_timed_out_child_gets_sigterm_and_the_grace`
    (same trap script, same 4 s handler as the control; even the assertion text matches).
  - `spawn_times_out_a_child_whose_output_is_held_outside_its_group` = `qa_r217_a_grandchild_holding_the_output_is_gone_after_the_timeout`
    and `qa_m0_26_a_grandchild_holding_the_output_does_not_outlast_the_timeout`.
  - macOS zombie pair in spawn.rs = `qa_r217_a_zombie_left_in_the_group_still_fails_naming_the_child` (partial: spawn.rs
    asserts the "refused the signal" wording and the no-grace-for-zombies bound; the r217 test asserts the naming).
- Keep: the nine tests in src/spawn.rs (they inject a short grace, so they are fast). Controls exist for all nine and each
  fails for its stated reason (read). Remove: all three of qa_M0-26_gone.rs (152), qa_M0-26_r217.rs except the two pins below
  (about 330 of 400, including the `processes/live/exists/still_live/reap_leftovers` helpers), qa_M0-26.rs tests
  killed_named_and_gone, ignoring_sigterm, grandchild_bound and their helpers `scratch/alive/read_pid/run_sleeper` (about 200 of 349).
- Fold in before removing (partial): (a) `qa_m0_26_a_child_in_time_returns_all_its_output` sends 1 MiB on both pipes and the
  exit code 7; spawn.rs's `check_in_time` sends 4 bytes. The 1 MiB case is the only guard against a pipe deadlock, so move it
  into spawn.rs. (b) `qa_r217_a_group_ignoring_sigterm_is_killed_when_the_grace_runs_out` has a lower time bound
  (`took >= timeout + grace`) that spawn.rs lacks: add it to `check_grace`.
- Not duplicates, leave: `qa_m0_26_the_timeout_is_the_confirmed_600_s` and `qa_r217_the_grace_is_5_s` (they pin a constant; they
  are cheap, and the pin is the owner's to keep or drop), and `qa_m0_26_a_control_without_an_expected_message_does_not_compile` (a cargo fixture build).
- Weak control to fix: the three arms in qa_M0-26_gone.rs are the same text (`check_gone_at_return(LEFT_ALIVE)`), so none of them
  shows that its own script can fail. Moot if the file goes.

#### D2. Literature import: the module's own tests against an independent re-derivation (about 430 lines)
- Tests: `tests/literature_import.rs:53-577` (nine tests) against `tests/qa_TASK-M2-20.rs`.
- The qa file states "the physics is this file's own": own CSV reader, own L_z, E, eq. 4, rescale. It covers, on the same fixtures
  (`fixtures/anosova/table1.csv`, `exact_rest.json`, `region_d.json`), every check the other file makes:
  - `literature_import_table1_keeps_every_row` = `qa_m2_20_table1_keeps_every_row_with_its_page` (100 rows, pages 1010/1011/1012, eta used, six rows that differ).
  - `literature_import_angular_momentum_every_row` and `literature_import_printed_m_but_the_exception_list` = `qa_m2_20_angular_momentum_is_eta_e4_on_every_row` and `qa_m2_20_printed_m_matches_but_on_the_exception_list`.
  - `literature_import_energy_by_eq4` = `qa_m2_20_energy_by_eq4` (both: E equals the start's own energy; control drops K0).
  - `literature_import_exact_rest_control` = `qa_m2_20_exact_rest_control` (L_z is +0 and E == U, on the start and on D(z)).
  - `literature_import_region_d_through_the_chart`, `_outside_region_d_refused`, `_column8_recorded`, `_burrau_constants` = the qa tests of the same stems.
- Keep: the qa tests (independent, and strictly wider: they also check Sigma m = 1, I = 1, CoM, lambda, and the not-judged column 8).
  All have a control (read `qa_m2_20_energy_by_eq4`, `qa_m2_20_exact_rest_control`: each fails for its stated reason).
- Partial, fold into the qa file: the csv header line (`TABLE1_HEADER`), the exact_rest.json citation and "table1.csv" checks,
  and `compared.len() == 3` from `region_d_report`. Keep `printed_m_rounds_half_up`, `gate_inputs`, `unit_state_*`, `rescale_factors`,
  `relative_difference`, `csv_fields`, `exception_check`, `worst_and_fails`: these test module functions the qa file does not reach.
- The qa file carries a "Was: negated where the encode reported `mirrored`" comment that the project rules forbid; strip it when touching the file.

#### D3. Convergence and gate report, three files over the same code (about 410 lines)
- Tests: `tests/convergence.rs` (253), `tests/gate_report.rs` (326), `tests/qa_TASK-M0-05.rs` (811).
- Pairs (bodies read):
  - `qa_m0_05_writer_refuses_each_missing_or_blank_section` (scatter, regions, negative results missing or blank; write, markdown, json all refuse)
    = `gate_report_refuses_missing_scatter/_region_count/_empty_negative_results` (same three sections; `check()`, markdown, json, write).
  - `qa_m0_05_region_flag_at_its_boundary` = `gate_report_flags_fewer_regions_than_declared`, `_flags_an_unrecorded_count`, `_does_not_flag_enough_regions`.
  - `qa_m0_05_written_report_has_the_three_sections` = the same refusals plus `gate_report_marks_the_minimum_not_yet_calibrated` (partial).
  - `qa_m0_05_threshold_naming_no_requirement_is_refused` (runs the `gate` binary five times) = `gate_config_refuses_*` (in process, and also asserts the message).
  - `convergence_pitfall_record_fails`, `_converging_sequence_passes`, `_finest_step_above_threshold_fails` (call `passes()` directly) = `qa_m0_05_*_steps_*`,
    `qa_m0_05_finest_step_*` (same rule, through the gate, with the exact-equals-threshold boundary that convergence.rs lacks).
  - `convergence_scatter_two_regions_by_hand` = `qa_m0_05_scatter_two_regions_by_hand` (same property, hand-computed by each; the qa input is deliberately different).
  - `convergence_runner_gives_each_fixture_its_outcome` = `qa_m0_05_binary_on_the_checked_in_fixtures` (partial).
- Keep: gate_report.rs (in process, fast, asserts message text and the flag in markdown and json); the qa verdict tests, the qa
  scatter test and the qa binary test (the binary is the thing xtask runs); convergence.rs's `convergence_steps_are_relative`, `_refuses_wrong_order`.
- Remove: from qa_M0-05: writer_refuses (about 50), written_report (about 45), region_flag (about 35), threshold_refused (about 100);
  from convergence.rs: the three `passes()` tests (about 60), scatter (about 55), runner (about 70, partial). Total about 410.
- Fold in: qa's "a refused report leaves no files" and "no report written on a refused threshold" into gate_report.rs's `check_refused` and `check_config_refused`;
  convergence.rs's refused-order cases `[0,32,4,1]`, `[1,4,32,0]`, `[1,0]` into qa's order test.
- Controls: every kept test has one; the qa verdict controls swap in the opposite sequence and fail with `the gate gave Pass/Fail` (read).

#### D4. Paths helper (about 190 lines)
- `tests/qa_TASK-M0-65.rs` (140, four tests) and `tests/qa_TASK-M0-65_drive.rs` (51) against `tests/paths.rs` (145, four tests).
  Same functions (`plain`, `escaped`, `slashed`), same four properties, and paths.rs's tables are wider (`\\?\UNC\...`, `Volume{0}`, `GLOBALROOT`, quoted
  directory, `\\?\E:a`).
- Keep paths.rs (controls present, each fails with its stated message). Fold three cases into its tables: `\\.\pipe\a` and `""` unchanged,
  and `\\?\E:\` becomes `E:\`, `\\?\e:` not drive-relative. Then delete both qa files.

#### D5. link_swap, three-way (75 lines in validation, 191 more in kernel)
- `tests/link_swap.rs:link_swap_changes_the_links`, `crates/kernel/tests/link_swap.rs:link_swap_swaps_both_directions` and
  `link_swap_t2_registry_inverses`, against `tests/qa_TASK-M2-21_link_swap.rs:qa_link_swap_provenance_and_directions`, `qa_link_swap_t2_every_registry_link`.
- Same: the swap changes provenance in exactly its blocks, encode's controls equal the registry inverses bit for bit, T2 holds after the swap,
  an encode-only swap does not round trip. The qa file covers six selections, both directions (encode-only and decode-only) and the registry list; the kernel file covers three selections, one direction; link_swap.rs covers `Links::of` names and "text differs".
- Keep the qa file (controls present: the tanh/softsign mismatch for T2, the defaults-to-defaults swap for provenance). Remove `tests/link_swap.rs`
  (75) now; fold its one unique case (`Defaults -> AllSwapped` changes `mass, alpha, momenta`, and `canonical::to_string` differs) into the qa file.
  The kernel copy (191) is a strict subset of the qa file: that is the owner's call because it sits in another crate.

#### D6. Compute fast-math and backend choice, src/gpu.rs against qa (about 300 lines)
- `src/gpu.rs` tests `compute_fast_math_off_is_correctly_rounded`, `_switch_acts`, `_defaults_off` against `tests/qa_TASK-M0-44.rs`
  `qa_compute_fast_math_off_halfway_exact`, `_off_fuzzed_exact`, `_switch_per_backend`, `_default_off`. Same: with the setting off the probe divisions
  equal the CPU's correctly rounded f32 division (256 halfway quotients, the fuzzed set); the switch compiles as On only on Metal; the default is Off.
  The qa file re-declares the shaders (`QA_HALFWAY`, `QA_DIVIDE`) and its own fuzzed generator.
- Keep src/gpu.rs's `checks` (controls.rs calls them, so they cannot go). Remove from qa_M0-44: halfway_exact, off_fuzzed_exact, switch_per_backend, default_off
  (about 250 of 422). Keep `qa_compute_fast_math_header_is_the_dispatch` (unique: the session header records what compiled) and
  `qa_compute_fast_math_fuzzed_set_shape` (it checks behaviour: normal range, and that the set separates reciprocal from correct rounding).
- Backend choice is tested three or four times: `src/gpu.rs` (`gpu_backend_env_rejects_unknown`, `_unset_defaults_by_platform`, `_selects_backend`, `_dx12_*`),
  `tests/qa_R-206.rs` (three tests), `tests/qa_TASK-M0-57.rs` (`qa_m0_57_dx12_as_this_build_reads_it`, `_dx12_refusal_names_the_feature`, `_unset_never_selects_dx12`), and
  `tests/qa_TASK-M0-04.rs:qa_gpu_backend_env_governs_harness_new`. All call `backend_choice`/`backend_from` with the same strings (`metal`, `vulkan`, `gl`, `dx12`, unset).
  I read src/gpu.rs and qa_M0-57 in full; qa_R-206 and qa_M0-04 only by name and header, so I mark that pair "likely, verify". Removable about 200 lines in qa files.

#### D7. First-slice and forward-table bench readings (about 120 lines)
- `src/bench.rs:bench_first_slice_reading` (examples: meets, shortfall factor 2.000, `next_down`, empty list; plus size 1920x1080, five runs, registered) against
  `tests/qa_TASK-M2-86_bench.rs:qa_m2_86_bench_numbers` and `qa_m2_86_bench_reading_is_the_slowest_runs` (a property over random runs, and the same size, runs, rate, registered).
  Likewise `bench_forward_table_reading` against `tests/qa_TASK-M2-89.rs:qa_m2_89_reading_on_the_slowest_run`, `qa_m2_89_bench_registered`.
- Keep the qa property tests (wider). Remove the example blocks in `check_reading` and the grid asserts in bench.rs's two `*_reading` tests (about 45 lines);
  fold in "empty runs read `no runs: no reading`" and the exact `slowest 8.1000e6` format. Not removable: the baseline-file tests (`qa_m2_86_bench_baseline_reports_every_run`, `qa_m2_89_baseline_report`).

#### D8. Toolchain kernel (95 lines) and codegen self-test (about 80 lines)
- `tests/toolchain.rs:toolchain_trivial_kernel` is a strict subset of `tests/qa_TASK-M0-14.rs:qa_toolchain_native_and_gpu_are_payload_s2_bit_for_bit` and
  `qa_toolchain_each_tier_b_field_misbuild_is_seen`: native equals the spec word (`w & 0x3ff` on even words), GPU is bit-identical to native, and the detail-offset
  misbuild (`>> bitcast<u32>(3u)` to `4u`) is seen. The qa file does it on 2^16 words plus extremes and edge lengths, and for all seven fields. Keep qa (both controls
  exist; the field-misbuild control swaps the read for itself and must say `went unseen`). Remove toolchain.rs (95).
- `tests/codegen_selftest.rs` `check_times` (the loop `for n in 1..=65535` that asserts host and GPU fraction endpoints are exactly 1 and 0) and `check_zero_horizon` =
  `tests/qa_TASK-M0-15.rs` `check_one_at_horizon` and `check_empty_horizon` (the same loop; the qa one is wider at horizon 0: 7x7 step pairs). Remove the endpoint loop and
  `codegen_selftest_times_zero_horizon` with its control (about 80 lines); keep the pack/unpack and kernel-identity halves of `check_times`.

#### D9. Link variation (about 115 lines, partial)
- `tests/link_variation.rs:link_variation_covers_the_registry` and `link_variation_rows_name_their_selection` against `tests/qa_TASK-M2-21.rs:qa_link_variation_covers_every_selection`
  and `qa_link_variation_reports_each_selections_own`. Same: 18 rows, one per registry selection; the qa test re-derives each row's controls independently and so
  subsumes "rows naming a link place the IC at the same controls". Keep qa. Fold in: first row equals the default `ingest` bitwise, and `Links::defaults()` is unchanged after `diagnose`.
  Keep `link_variation_reports_residual_and_kappa` and `_reaches_a_two_block_ic` (no qa twin).

#### D10. Small ones
- `tests/qa_TASK-M0-33_type.rs:qa_m0_33_the_copies_of_a_fixture_type_share_one_build_directory` (about 45) = `tests/own_target.rs:own_target_every_copy_of_a_type_builds_in_its_one_directory`
  (same `Lease::take(pool, Some("x"))` repeated, same directory expected). Keep own_target.rs; fold qa's "the copy was written" assertion. Keep the cross-process test (different property).
- `tests/bringup.rs:bringup_check_native` and `tests/bringup_cpu.rs:bringup_check_native` have the same name in two binaries and both assert the kernel pattern passes `check` on
  a few samples (6 in the cpu one, 5 in the other). The first adds "one slot off fails". Move that line into bringup_cpu and drop the first (about 15). The GPU-free test sits in a GPU binary.
- `tests/qa_TASK-M2-25_gpu.rs` and `tests/qa_TASK-M2-25_r628.rs` both have `rho_angle_at_the_lambda_pole` tests (read by name only); verify before merging.

### 3. Overlaps looked at and not counted as duplicates
- `qa_TASK-M4-27.rs` against `cross_backend.rs`: both drive `compare`. The qa file uses a model on random records and the real fixture's rows; cross_backend.rs uses
  hand-built clean/flipped records. Different inputs, different pass criteria; complementary.
- `heggie_gates.rs` against `qa_TASK-M3-78.rs` (`falls`, ladder halving, floor, proposal): same functions, but different inputs (boundary values against orders 0, 1, 4, -1); complementary.
- `chazy.rs` (validation, independent reference) against `kernel/tests/chazy.rs`: the reference and the classifier are compared on purpose; only the classifier half of
  `chazy_fewbody_agrees_with_the_classifier_where_the_fixtures_say` repeats a kernel fixture, and that is its job.
- `structural_scene.rs` against `qa_TASK-M1-13.rs` (boundary width, spread, struct colours): same properties, different scenes (fixtures against built cases), GPU; looks like overlap, not checked body by body.
- `roundtrip_preset.rs:roundtrip_preset_shape_sphere_both_hemispheres` (GPU twin) against `qa_TASK-M2-26.rs` lower-hemisphere test (CPU kernel): different code path.
- `kernel/tests/qa_TASK-M0-14`, `engine/tests/qa_TASK-M0-19`, `qa_M0-44`, `qa_M1-14`, `render/tests/qa_TASK-M2-29`, `qa_M7-02` and the like share a task number with a validation file but test other subjects (payload layout, session header fields, accessors, WGSL term, colour coefficients). No overlap.

### 4. Tests that pin internals or today's exact bits
- `src/gpu.rs` `check_fuzzed` pins an FNV fingerprint of the fuzzed division set (`FUZZED_FINGERPRINT`) and the exponent span. The qa test `qa_compute_fast_math_fuzzed_set_shape` checks what matters
  (size, normal range, set separates a reciprocal multiply from correct rounding). Replace the fingerprint by the qa property (about 25 lines); the fingerprint fails on any harmless re-seed.
- `qa_m0_26_the_timeout_is_the_confirmed_600_s`, `qa_r217_the_grace_is_5_s`: constant pins (see D1).
- `tests/mirror_step_baseline.rs` (622 lines, one test plus two ignored writers): compares today's decoder bit for bit against a record taken on a past commit before the mirror step was removed.
  It guards "the goldens did not move", which the golden hash tests already do (`decode_preset_golden`, `roundtrip_preset_golden`, `golden_scene`). It is a goldens-style check so I do not propose removing it, but
  it is a transition record and the owner should decide whether it still earns 622 lines.
- `tests/bodyplane.rs:bodyplane_is_bitwise_todays_slice` pins that the chart equals today's slice: intended (the reference is `c + h(2u-1)`), keep.
- Source-grep lint tests (`qa_TASK-M0-24`, `-27`, `-28`, `qa_TASK-M0-57` manifest checks, `no_reconcile`, the pairing checks of `qa_TASK-M0-21`) read the repository's files and pin its shape,
  not behaviour. They belong in `xtask` lints (which already run lints). Not duplicates of each other (M0-27 covers the three controls groups; M0-28 covers controls.rs and the src checks), but the two
  rules ("no check copied into a controls target", "each control calls its test's shared check") are written twice, with two lexers (M0-27's is about 150 lines of lexing, M0-28's is a line filter).

### 5. Helper functions copied between files
- `fn root()`: 53 copies in 53 test files, all `Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")` (38), `concat!` form (8), `std::path::` form (4), 3 variants. `validation::import::root()` already exists
  (src/import.rs:719) and `validation::decode_f32_eps` has a `root()` too (src/decode_f32_eps.rs:507): one `validation::paths::workspace_root()` would serve all. About 160 lines.
- `fn kernel_wgsl()`: 5 byte-identical copies (bringup, codegen_selftest, qa_M0-14, qa_M2-25_gpu, toolchain), 9 lines each.
- `fn read_png`: 7 files (debug_scenes, decode_preset_golden, qa_M1-14, qa_M2-11, qa_M2-28, qa_M2-28_margin, roundtrip_preset_golden), three different return types (RGB image, grey, ...), the decode core is the same.
- `fn scratch`: 6 versions (cross_backend:1262, qa_M0-26:45, qa_M0-26_r217:32, qa_M0-33:32, qa_M0-39:29, stand_in:66), while `support/scratch.rs` (`Scratch`) already exists and is included by 7 files.
  `CARGO_TARGET_TMPDIR` is joined by hand in 21 files.
- `fn bits`: 5 different meanings (u32 words of an Ic, bitfield extract, f64 array bits, generic, a trait method): not duplicates, but the name clashes if files merge.
- Own PRNGs: eight private copies of SplitMix64 (qa_M2-25, M2-26, M2-26_arctan, M2-26_fragment, M2-27, M2-41_links, M2-50, M3-05_band) next to `validation::decode_f32_eps::SplitMix`, which 19
  files already import (and which sits oddly in a decode module); xorshift32 copies in qa_M0-04, qa_M0-14, qa_M2-29_floors, qa_codegen-selftest-reuse; an xorshift64* in qa_M0-44 and `Rng` in qa_M2-89.
  Move SplitMix to `validation::prop` and delete the copies (about 14 lines each, 100 in all). If the qa files are meant to be independent of the code, a PRNG is still not the thing under test.
- `#[path = "support/..."]` includes, counted in binaries: `scratch.rs` 7 (qa_M0-19, M0-38, M0-39, M0-48, M2-20, scratch_guard, stand_in), `own_target.rs` 4 (own_target, qa_M0-33, _lease, _type),
  `fixture_tree.rs` 3 (qa_M0-26, M0-33, M0-48), `qa_m0_21_fixture.rs` 3, `qa_m0_21.rs` 2, `qa_m0_21_r2.rs` 2, `qa_m0_04.rs` 2, `qa_m0_04_r2.rs` 2, `scratch_guard.rs` 1 (shared with other crates).
  `tests/projection/mod.rs` is a `mod` of two binaries (one_projection_agreement, _gpu). Merged binaries make most of these plain `mod` items.
- Same-shape per-gate helpers: `check_flags` is copied in az_gates and heggie_gates; `check_floor` has the same three-arm shape in az, heggie, logh (the arm text is identical
  in all three: `the floor binds above the least value`, `check_floor("reference")`); `check_fd` in heggie_gates and logh_gates. Each calls its own gate's API, so make them one generic helper taking a closure, not a copy.

### 6. Near-identical negative_control! arms
A script over every `negative_control!` in tests/ and src/ (same expected text and same body) found five groups:
- `qa_TASK-M0-26_gone.rs:120, 133, 146`: three arms with the same text (`check_gone_at_return(LEFT_ALIVE)`). Each only shows the check can fail, not that its own script can.
- `az_gates.rs:676`, `heggie_gates.rs:809`, `logh_gates.rs:220`: same expected text and `check_floor("reference")` (different check functions: fine).
- `heggie_gates.rs:649` and `logh_gates.rs:90`: `check_fd(true)`; `tier_l.rs:229` and `tier_l_gpu.rs:163`: `check_branches(true)` (the GPU one is the same property on the other backend: fine).
- `drift_proposals.rs:380, 387`: two controls with the same body `check_lin_range(&short_lin(), final_energy, 1e9)`; one of them can go.

### 7. Merge plan: behaviour-named files, binaries 168 to about 40
Merging into one binary removes duplicated link time (each binary links wgpu, naga, proptest, png, and the validation lib). Rules: test names must stay unique inside a binary (collisions to fix:
`bringup_check_native`, `check_*`, `root`, `scratch`, `bits`, `read_png`), and the `controls` pairing is by test name inside a binary.

| New binary | Takes | Notes |
|---|---|---|
| `process_helper` | qa_M0-26, _gone, _r217, qa_M0-33, _lease, _type, qa_M0-38, qa_M0-39, stand_in, own_target, scratch_guard, expected_message, qa_M0-48 (13 to 1) | Own binary and `#![cfg(unix)]`: process groups, SIGTERM, a re-exec of `current_exe` by test name (qa_M0-33_type must keep a unique name), `qa_child`. Not with GPU files. |
| `gate_convergence` | convergence, gate_report, qa_M0-05, no_reconcile, compare | Runs the `gate` binary and copies fixtures; no GPU. |
| `gpu_harness` | src/gpu.rs-adjacent: qa_M0-04, _r2, qa_M0-14, qa_M0-15, qa_M0-44, qa_M0-66, qa_R-206, toolchain (gone), codegen_selftest, generated_layout, qa_codegen-selftest-reuse, gpu_fragment, bringup | GPU. Keep separate from CPU-only so CPU CI jobs skip it. |
| `backend_choice` | qa_R-206, qa_M0-57 (the pure `backend_choice` parts), the src/gpu.rs env tests moved here | CPU-only (these test a pure function). The manifest-reading half of qa_M0-57 goes to the lint file. |
| `control_lint` | qa_M0-21, _r2, qa_M0-24, qa_M0-27, qa_M0-28, no_reconcile, part6_catalogue source checks; better, move to xtask | Cannot merge `controls.rs`, `qa_TASK-M0-04_controls.rs`, `qa_TASK-M0-21_controls.rs` until M0-21, M0-27, M0-28 stop reading them by path: they are control-only targets that exist to be paired with tests in other binaries. |
| `bench_gates` | qa_M0-19, qa_M2-86_bench, qa_M2-89 | Runs the `bench` binary; no GPU needed except one test. |
| `cross_backend_cpu` / `cross_backend_gpu` | cross_backend, cross_backend_inputs, cross_backend_gpu, qa_M4-27 / descriptor_inputs, parity_synth, parity_harness_gpu, tier_b, tier_l, tier_n, tier_l_gpu, tier_n_gpu | Split by GPU. cross_backend.rs is 2,082 lines: split by subject on the way in (compare, read-back, measurement gate). |
| `decode_agreement` | decode_agreement, decode_f32_eps, decode_f32_eps_gpu, decode_sanity_gate, agreement_preset_gpu, decode_preset_harness, decode_preset_golden, decode_preset_shape_poles, embed_roundtrip | GPU parts behind their own file. |
| `round_trip` | roundtrip_preset, roundtrip_preset_golden, roundtrip_support, shape_roundtrip_gate, qa_M2-16, qa_M2-26 family (4), eps_phys_gate, oklab_roundtrip_gate, qa_M7-02 | |
| `charts_and_links` | link_variation, qa_M2-21, qa_M2-21_link_swap, link_swap (gone), qa_M2-41_links, qa_M2-25 family (3), qa_M2-28 and _margin, bodyplane, invariant_gradient and _gpu, projection_parity_gate, one_projection_agreement and _gpu (the two `projection/mod.rs` users), qa_M2-12 | |
| `scenes_and_goldens` | golden_scene, shape_scene, structural_scene, debug_scenes, qa_M1-13, _debug_views, qa_M1-14, qa_M1-19, qa_M2-11, qa_M3-05 family (3), supersample_picture, stop_images, mirror_step_baseline | All spawn the golden or scene binaries; GPU. |
| `integrator_gates` | heggie_gates, az_gates, logh_gates, qa_M3-78 family (3), qa_M3-76 family (2), drift_proposals, order_symplectic_gates, reversibility, reregistration, delta_dep, nsub_bucket_gate, exact_cases, figure_eight_closure, pair_table, qa_M2-29 and _floors, qa_M3-72 | Shared `check_floor`, `check_flags` helpers. |
| `closure_and_references` | heggie_image_closure, brutus, burrau_smoke, burrau_acute, benettin_measure, butterfly_periods, chazy family (4), ground_truth, escape family (6), escape_view_truth, invariant_warp, word_calculus, arctan, qa_M2-26_arctan, change10, gauge, literature_import, qa_M2-20, qa_M2-06, qa_M3-14, qa_M7-02 | Several carry `#[ignore]` long runs (heggie_image_closure 7, escape_view_truth 4, brutus, chazy_fields_f32, stop_images): keep their own binaries (`heggie_image_closure`, `escape_view_truth`) so a skipped binary stays visible. |
| `inspector` | inspector_gates, qa_M2-27, qa_M2-50, qa_M2-50_fix | |

That leaves about 40 binaries (the 14 rows above, plus the long-run ones kept apart). Files that must keep their own binary: `process_helper` (process-global signals and `current_exe` re-exec),
the GPU files (so a machine with no GPU can skip them by `--test`), and the `controls`-only targets. Nothing needs `harness = false`, and no test sets an environment variable in process,
so env vars do not force a split; `CARGO_BIN_EXE_*` users (cross_backend, golden_scene, roundtrip_preset, shape_scene, structural_scene, qa_M0-05, qa_M0-19, qa_M0-25, qa_M0-26_r217, qa_M0-39, qa_M0-57, qa_R-206)
work unchanged in a merged binary.

### 8. Summary of removable lines (confirmed, before fold-ins)
D1 spawn timeouts about 650; D2 literature import about 430; D3 convergence/gate report about 410; D6 fast-math and backend choice about 300 (likely, part unverified);
D4 paths about 190; D7 bench readings about 120; D9 link variation about 115; D8 toolchain and codegen about 175; D5 link_swap 75 (+191 in kernel); D10 about 75; fingerprint 25.
Helpers: about 160 (`root`), 100 (PRNGs), 45 (`kernel_wgsl`), 60 (scratch copies). Total about 2,900 lines of 66,500 (4 per cent) plus about 125 binaries of link time.


## Appendix G. gui and xtask tests

## Test duplication audit: crates/gui and xtask (read-only; nothing in the repo touched, no cargo run)

How to read the evidence tags. CONFIRMED = I read both bodies (or both checking functions) and name the shared assertion.
PROBABLE = same topic, same-named or near-same-named tests, and a token diff shows the bodies are close, but I did not read
every assertion. NOT VERIFIED = topic file exists on the other side, per-test cover not checked. I read about 14 gui pairs
and 9 xtask pairs in full. The totals below are therefore ranges, not promises.

### 0. The headline

1. **crates/gui/tests/qa_TASK-M6-24 .. M6-47 (+ M6-56) are the old heavy copies of what is now in crates/gui/src/tests/*.**
   The lean src/tests files carry the same names with the `qa_` prefix dropped (26 test names are identical,
   another 157 pair by name at 50% word overlap or more). The qa files are ~32.6k lines and 41 binaries; the src/tests
   topic files are in the single lib test binary. Same fixtures, same `rejects(...)` control arms, rewritten around shared helpers.
2. **`rejects` is copied into 44 of the 52 gui integration test files** (38 byte-identical bodies, 6 variants), plus the one
   in src/tests/support.rs. The other ~20 helpers (`press`, `settle`, `click`, `layout`, `flatten`, `key_event`,
   `headless`, `Rig`, `NONE`/`SHIFT`/`NAV`/`INTERACT`) are re-declared 7 to 28 times. src/tests has one support module
   (`support.rs`, `compass_support.rs`), used by 122 `use` lines.
3. **xtask has pairs of workflow-text and script tests that check the same property of the same file twice**, written
   independently: ci_wsl_cache vs qa_win_wsl_cache, wsl_mask vs qa_wsl_mask, ci_win_retry vs qa_TASK-M0-61*, win_contain vs
   qa_win_contain, wsl vs qa_wsl_proofs_scripts / qa_ci_win_download_retry, deps vs qa_TASK-M0-01_r19x. Flagged for
   merging only; nothing here is proposed for deletion without keeping the union of assertions and control arms.
4. gui uses `rejects(what, || check)` as its control arm, not `negative_control!` (gui must not depend on validation, and xtask's
   `controls_on_this_workspace_skips_gui` is the matching skip). So "the kept test's control" for gui below means its `rejects` arms.

### 1. gui: confirmed and probable duplicates, ranked by lines removable

Line numbers are the `fn` line. "Stays" is the better test; direction is not always src over qa (see 1.6).

#### 1.1 qa_TASK-M6-39.rs (1278 lines, 13 tests) against src/tests/mock_live_drag.rs and mock_compass_slice_follows_pointer.rs. Removable: about 1250. CONFIRMED on 3 pairs, PROBABLE on the other 10.
- Pair: tests/qa_TASK-M6-39.rs:1056 `qa_mock_live_slider_drag_tau1` and src/tests/mock_live_drag.rs:507 `mock_live_slider_drag_tau1`.
  Same trace (slider drag over 10 frames, `check_slider`): compass mode on frame 1, `figure == plane` each frame, `depth == depth0 + 1`,
  drawn normal changes each frame, `end_depth == depth0 + 1`, exactly one console line. Both then run the same two `rejects`
  arms ("a switch only on a changed value", "a slider that pushes an undo entry per frame").
- Difference to fold in (partial): the qa `check_slider` asserts the value rises strictly (`moved(&s.plane) > moved(&p.plane)`); the src one
  only asserts the plane differs (`!same_plane(.., 1e-12)`). Fold the "moves in the drag's direction" assertion into src `check_slider` (about 6 lines).
- Other pairs by name and token overlap 0.8 to 1.0: `qa_mock_live_compass_drag_slice_mode/_tilt_mode`,
  `qa_mock_live_slider_drag_slice_centre_of_the_normal`, `qa_mock_compass_slice_follows_pointer_untilted/_tilted/_at_the_view_axis`.
  Bodies diff at 0.78 to 0.85 similarity (helpers renamed).
- Stays: src versions. Their `rejects` arms exist (read: mock_live_drag.rs:437-441, 510-516) and would fail on a broken property
  (the controls feed a faulty trace into the same checker).
- The qa file's own header says it re-runs M6-33's tilt-drag test "unchanged" (a second copy inside the qa set).

#### 1.2 qa_TASK-M6-31.rs (1700), M6-33.rs (1769), M6-34.rs (1348), M6-36.rs (1218), M6-38.rs (1452), M6-29.rs (1508). Removable: about 6k to 8k together. PROBABLE, with 4 pairs CONFIRMED.
Each has a src/tests twin: M6-31 to mock_compass.rs and mock_keyboard_modes.rs; M6-33 to compass_cross_section.rs and mock_compass_cube.rs;
M6-34 to compass_plucker.rs, compass_position_gauge.rs, mock_compass_views.rs, mock_compass_steer_latent.rs, mock_compass_view_keys.rs;
M6-36 to mock_trajectory_pin.rs and mock_trajectory_views.rs; M6-38 to tilt_targets.rs and mock_manifold_sections.rs; M6-29 to
canvas_gestures_mock.rs, mock_stain_preview.rs and mock_keyboard_stain.rs. 10 to 13 of each file's 15 to 17 tests have a name twin.
- CONFIRMED tests/qa_TASK-M6-33.rs:675 `qa_compass_cross_section_locked_at_a_corner_the_pin_is_at_the_anchor` and
  src/tests/compass_cross_section.rs:345 same name. Same assertions: `d.slice.is_none()`, pin equals the anchor point to 1e-12 / 1e-15,
  and the control arm "pin hidden while locked" (src: `assert_eq!(d.pin, None)` inside `rejects`). src also paints-checks
  (`check_painted`) and goes through `app.set_field(lock_edit(..))`, so it is the stronger. Stays: src; its `rejects` exists and would fail on
  a missing pin. The qa "free, no pin" line (`draw(&plane, Tilt, &free()).pin.is_none()`) is not in src: fold in, 1 line.
- CONFIRMED tests/qa_TASK-M6-31.rs:1059 `qa_mock_keyboard_modes_tab_ctrl_z_and_question_keep_their_meaning_in_interaction_mode` (29 lines) and
  src/tests/mock_keyboard_modes.rs:234 same name (62 lines). The qa test is a strict subset: Ctrl+Z, `?`, Esc and Tab act identically in navigation and
  interaction mode, ring lands on "Figure" in navigation mode, with a `?`-taken-by-element control. src adds Shift+Tab and "Tab adjusted nothing". Stays: src.
- PROBABLE (names identical, bodies 0.66 to 0.86 similar): M6-31 `..a_slider_needs_enter_and_esc_comes_back_out`, `..the_figure_shortcuts_act_in_either_mode..`,
  `..a_slice_drag_anywhere_moves_along_the_normal`; M6-33 `..untilted_is_the_rectangle_at_the_depth`; M6-34 `..a_rotation_within_the_plane_leaves_every_cell`;
  M6-38 `..a_chart_basis_edit_taking_the_normal_moves_it`; M6-36 `..a_click_pins_and_hover_never_replaces_it` (65 vs 55 lines), `..real_space_drags_and_zooms_about_the_pointer`, `..the_unwrapped_view_pans_and_zooms`.
- Removable: file totals 10.3k for these six plus 1.1; after folding about 30 lines of unique assertions per file, 8k to 9.5k lines go.

#### 1.3 The other qa M6 files with a src/tests topic twin. Removable: about 8k to 14k. NOT VERIFIED per test; sizes only.
| qa file (lines) | src/tests twin | name twins | note |
|---|---|---|---|
| M6-26 (1689) | mock_manifold_view, mock_lock_badge, mock_figure_navigation, mock_axis_labels, mock_compass, mock_keyboard | 5 of 18 | |
| M6-27 (1837) | mock_time, mock_tile_bounds, mock_legend_keys, mock_hover, mock_keyboard_modes | 8 of 15 | M6-27:733 and :883 name-identical to mock_tile_bounds.rs:293 and :361 (0.85 / 0.5 similar) |
| M6-28 (1551), M6-28_recheck (756) | mock_windows_open (2652 lines), mock_keyboard_windows, mock_console_keys | 9 of 30 | |
| M6-25 (837), M6-25_recheck (505) | mock_keyboard, scope_tab_order_mock | 8 of 25 | |
| M6-30 (1100) | f3_fills_window_mock, present_fills_window_mock, f3_fallback_mock | 2 of 8 | |
| M6-32 (1160), M6-32_r456 (568) | mock_console_keys, mock_reachability | 6 of 21 | r456 files click-then-type cases; mock_console_keys has `..a_click_moves_the_keyboards_focus_onto_the_control`: check |
| M6-35 (1074), M6-37 (803) | compass_latent_jacobian, compass_physical_views, mock_compass_steer_physical, degenerate_tilt_guards | 11 of 24 | |
| M6-40 (2163, 40 tests) | mock_cube_axis_buttons (1985), mock_cube_third_axis (1175) | 13 of 40 | the biggest single qa file |
| M6-41 (769) | mock_keyboard_nav_state | 1 of 10 by name, but topic identical (17 src tests) | see 1.6 |
| M6-42 (891), M6-43 (1239) | mock_windows_move_resize, mock_windows_remembered, mock_layout_splitters, mock_layout_remembered, mock_layout_reframe | 10 of 26 | M6-42:287, M6-43:469/566 name-identical |
| M6-44 (1492) + 8 sub-files (1876) | mock_console_height (1253, 38 tests), console_open_close | 4 of 22 by name; topic identical | sub-files `_cpu_part` (the measuring harness) is NOT a twin: see 3 |
| M6-45 (1296) | mock_home (645) | 3 of 16 | |
| M6-46 (806) | mock_debug_view, mock_invalid_hook | 5 of 9 | see 1.5 for the env test |
| M6-47 (761), M6-55 (584), M6-56 (702) | f3_fill_modes, layout_least_window, manifold_view_basis | 2/12, 1/9, 6/16 | M6-56:610 name-identical to manifold_view_basis.rs:879 |

#### 1.4 Legend, same property in four places. Removable: about 100. PARTIAL, CONFIRMED by reading all four.
- tests/qa_TASK-M2-32.rs:171 `qa_m2_32_legend_outcome_key` (text of the nine class keys, in order, no "forbidden", no "degenerate"),
  tests/qa_TASK-M2-33.rs:97 `qa_m2_33_legend_keys_read_the_shown_names` (labels, 1-based body names, no internal id),
  src/tests/mock_legend_keys.rs:66 `mock_legend_keys_exact_keys_in_order` (nine labels, order, no forbidden key, flat swatches, shares, ramp) and
  src/tests/mock_legend_keys.rs:447 `mock_legend_keys_read_the_display_names`.
- `mock_legend_keys_exact_keys_in_order` already asserts the nine labels in order, no forbidden key, no degenerate/running/sim_failed key. The M2-32 outcome-key test
  repeats that list from the drawn frame (the only extra: it reads text from the painted frame, not the legend struct); keep it as the drawn-text check
  and drop its three `rejects` arms that only rebuild the same list. M2-33 `legend_keys_read_the_shown_names`: fold its "running class keyed by its state's name" case into src.
- tests/outcome_legend_recorded.rs:20 (51 lines, own binary): pastes the nine labels, RGB and shares as literals. Labels and colours are the ones `mock_legend_keys_exact_keys_in_order`
  derives from `SWATCHES`; the literal shares (31.2, 6.4, ..) pin today's mock data, not behaviour. Partial: its inline control (one channel off by one) is real.
  Delete the file; the first share and the nine labels are already asserted in src.

#### 1.5 Mock vs real, and process-global state. PARTIAL.
- tests/qa_TASK-M6-24.rs:260 `qa_mock_engine_conformance_same_case_list_as_the_real_engine` and src/tests/conformance.rs:46 `conformance_mock_passes_every_case`.
  Both run `conformance::run(MockEngine::new)` and `(MockEngine::frozen)` and require a faulty mock to fail (`rejects` with a history that takes no-history edits
  vs one with a redo that does nothing). qa's extra: mock case list equals the real engine's list. The real engine's own conformance run is NOT a gui test: it is in
  engine/tests/qa_TASK-M6-24.rs:108 and engine/src/contract/tests/conformance.rs:69. So the real-engine half here is a third run of the same suite on `StateStore`.
  Stay: src; fold in only the one `assert_eq!(mock, real)` line, drop `real_store`.
- Mock vs real side-by-side: no gui test runs the same assertion on `MockSide` and `RealSide`. The real_* files (real_field, real_stain, real_stain_drawn,
  web_real_field, display_real, field_source_window) and the mock_* files check different things (real: content, assembly, undo; mock: gestures, layout). The one real overlap is above.
- Env var: tests/qa_TASK-M6-46_env.rs (134 lines, own binary, 1 test, `set_var("PRIN_MOCK_INVALID")`) and src/tests/mock_invalid_hook.rs:91
  `mock_invalid_hook_launch_flags_as_flag_invalid_does` both run the capture mode with the variable set and compare the PNG to the `flag_invalid` canvas
  (`captured == want.rgba` vs `assert!(rgba == flagged)`). The qa test adds the unset control and five malformed values. Stays: the qa test; its controls (unset capture is plain,
  refusal must name the value) are real. Risk: the src test mutates process env inside the lib binary, racing other threads under plain `cargo test` (nextest isolates per process).
  Move that one test to the env binary, delete the src copy (about 40 lines).

#### 1.6 Where the qa copy is the better one (do not delete, fold the other way)
- tests/qa_TASK-M6-41.rs `qa_esc_closes_a_mouse_opened_window_as_from_the_keyboard_and_shows_the_ring_on_its_opener` (loops console and profiler, requires the same Esc count as when
  opened by keys, then ring on the opener) is a superset of src/tests/mock_keyboard_nav_state.rs `mock_keyboard_nav_state_esc_closes_a_mouse_opened_window` (console only, one Esc).
  Keep qa's loop, move it to src, delete the src one. Likewise check M6-45 `qa_each_way_is_one_entry_locked` against `mock_home_locked_lands_on_the_home_view`.

#### 1.7 Internals and today's numbers (not duplicates; report only)
- tests/qa_TASK-M6-55.rs:397 and :412 pin measured pixel sizes ("155.0 / 157.0 at scales 1, 1.5, 2", "330x177"), and `const { assert!(MIN_BOTTOM_H >= 157.0) }`: today's layout metrics. Keep behaviour ("no compass plane shows below the minimum") and drop the literals.
- tests/qa_TASK-M6-37.rs `qa_the_guards_cut_is_ten_to_minus_six` pins a constant; `qa_m6_44_the_height_is_never_the_contracts` (qa_TASK-M6-44.rs) asserts a negative about a constant.
- tests/mirror_step_presets.rs (bit-for-bit vs fixture) and qa_TASK-M6-53.rs (published hash) are legitimate anchors/goldens: keep.
- two_tilt_maps.rs and saved_tilted_chart_tilt.rs (7 `to_bits` each), mock_lattice.rs (5): bitwise compare of a conversion against itself; fine if they compare two paths, review if against recorded literals.

### 2. gui: helper copies
| helper | files declaring it in crates/gui/tests (52 files) | distinct bodies | src/tests |
|---|---|---|---|
| `rejects` | 44 | 6 (38 identical) | 1 (support.rs) |
| `press` | 19 | 12 | support.rs |
| `settle` | 18 | 6 | 14 files declare their own |
| `layout()` | 21 | 4 | |
| `headless` | 14 | 1 | |
| `key_event` | 10 | 1 | 1 |
| `flatten` | 13 | 5 | 4 |
| `click` | 13 | 10 | 2 |
| `struct Rig` | 17 | 17 | |
| consts `NONE` (22), `SHIFT` (13), `NAV`/`INTERACT` (11), `Z` (10), `FORMAT` (10) | | | |
No `#[path]` support module is used in gui at all. A move into src/tests removes ~44 x 7 lines of `rejects` (about 300), the layout/headless/key_event copies (about 400), and the Rig variants once the qa files go.

### 3. gui tests that are NOT covered elsewhere (keep as they are)
chart_path_consolidate (20 tests, 109 test lines, 1144 file lines: mostly rig), stain_canvas (17), qa_TASK-M6-53 (hash), M6-44_cpu_part (the frame-time measuring harness: Fisher's test vs hypergeometric tail, limits per part, the report; has no src twin),
M8-86 / M8-86_console / M8-86_display / M8-121 (measure panel and refresh report; `qa_m8_86_flags` and `panel_is_beside_the_figure` have near twins in src/tests/measure_panel.rs:558,75 at 0.62 and 0.93 similarity: `qa_m8_86_panel_is_beside_the_figure` (10 lines) is likely a copy of `measure_panel_is_beside_the_figure` (10 lines) - PROBABLE, removable 10).

### 4. gui: subject groups (test count / lines, src/tests + tests/)
| group | src/tests tests/lines | tests/ tests/lines |
|---|---|---|
| compass, manifold view, trajectory, navigation | 414 / 26,358 | 209 / 16,589 |
| console, windows, chrome | 218 / 10,320 | 103 / 7,231 |
| f3 fill, tile bounds, debug view, drawn frame, mock engine | 123 / 6,722 | 60 / 5,760 |
| keyboard, focus, reachability | 120 / 7,249 | 56 / 3,839 |
| layout and measure panel | 76 / 3,984 | 47 / 3,193 |
| stain editor, real engine, shaders | 154 / 9,096 | 34 / 2,797 |
| misc (chart_path, hash, legend, binary) | 0 | 30 / 2,015 |
| total | 1,105 / 63,729 | 539 / 41,424 |

### 5. xtask: workflow-text and script tests duplicating each other (flag only; all keep their control arms)
Evidence: all pairs CONFIRMED by reading both checking functions unless marked.

1. **ci_wsl_cache.rs (1063, 6 tests, 27 controls) and qa_win_wsl_cache.rs (1919, 6 tests, 39 controls).** Same five properties of `.github/scripts/wsl.ps1`:
   registers only a length+SHA-256 checked cached copy; keeps this and the previous image only; fails naming the missing E: folder before writing; writes only under E:; recipe key changes with every build input.
   Pairs: ci_wsl_cache.rs:860 `wsl_cache_keeps_this_image_and_the_one_before` and qa_win_wsl_cache.rs:664 `qa_wsl_cache_keeps_two_and_deletes_nothing_else` both are `check_keep_two(&read(PS))`, with different `check_keep_two` bodies (one simulates the step conditions, the other evaluates the name filter as a regex).
   Two independent checkers per property, no assertion unique to either at the property level. Only the last qa test (`self_hosted_jobs_have_no_pr_trigger_and_no_token`) has no twin there; it overlaps runner_security.rs `self_hosted_jobs_keep_the_runner_rules`.
   Plan: keep one file with the union of the control arms (each arm names a distinct mutation); removable about 900 lines (the checker that has fewer arms).
2. **wsl_mask.rs (3747, 6 tests, 144 controls) and qa_wsl_mask.rs (860, 8 tests, 28 controls).** `wsl_mask_hides_the_tailnet_and_nothing_else` (`check_masked`, table `CASES`) is a subset of
   `qa_wsl_mask_hides_every_tailnet_ipv4_address_and_no_other` (`check_v4`: all second octets 0..255, 10 third and 9 fourth octets, every context, every first octet except 100) and its v6 twin.
   Fold from wsl_mask: the word-boundary case `1100.100.1.2 -> 1100.x.x.x` (qa sweeps a<=255 so does not cover it). Both print-through-mask checks (`wsl_proofs_print_addresses_only_through_the_mask` vs `qa_wsl_proofs_print_addresses_only_through_report`) read the same script text; threat model differs (honest edit vs default-deny statement reader): PROBABLE duplicate, not read in full.
   Removable about 500 lines, only after the boundary case and the controls of `v4_no_boundary` are carried over.
3. **ci_win_retry.rs (1923, 20 tests) and qa_TASK-M0-61*.rs (5 files, 2,289 lines, 16 tests).** ci_win_retry.rs:343 `ci_win_retry_reruns_a_runner_lost_mid_job` (`check_lost`) and :367 `..shut_down_mid_job`
   are covered by qa_TASK-M0-61.rs:834 `qa_win_retry_reruns_a_runner_lost_or_shut_down_once`: both assert `rerun=job <JOB>` for a lost runner on push, schedule and dispatch. Not in qa: ci_win_retry also asserts the evidence line `evidence=win-vulkan: <LOST>` is logged; qa asserts a line contains `win-vulkan`. Partial; fold the exact evidence line into `check_reruns`.
   Also: ci_win_retry.rs:1528 `..decide_logs_every_unclear_stop_and_hang` and qa_TASK-M0-61.rs:884 `qa_win_retry_logs_every_unclear_stop_and_hang` both check that decide logs hang and re-run, no repost. ci_win_retry checks the exact summary row text; qa checks run/job/step/signature substrings. Keep ci_win_retry's, drop qa's `check_logged_*` if the row text covers those fields (it does for step and signature, not the run id: fold one assert).
   PROBABLE for the five small qa_TASK-M0-61_* files (fault_after_failure, fault_after_recovered, recovered_limit, every_hang): they pair with `keeps_a_step_limit_the_job_passed_on_from`, `a_limit_passed_on_from_is_never_the_verdict`, `logs_every_time_limit_once` by name; not read. Removable about 800 to 1,400.
4. **win_contain.rs (683) and qa_win_contain.rs (697).** `check_limits` (win_contain.rs:66) vs `check_cap` (qa:76): both assert the 8 GiB cap, the three `JOB_OBJECT_LIMIT_*` constants
   (`ProcessMemory = 0x100`, `KillOnJobClose = 0x2000`, `ActiveProcess = 0x8`). `check_workflow` (win_contain.rs:601) vs `check_job` (qa:452): both assert the job `if` is dispatch-only and
   the dispatch input names the job. qa's is stricter (conjunction terms, runs-on labels, actor and repository guard, timeout, operations text); win_contain's adds `PRIN_CONTAIN=required` and the call line. Merge into one checker; removable about 250.
5. **wsl.rs (5183, 35 tests, 159 controls) and qa_wsl_proofs_scripts.rs (1288) and qa_ci_win_download_retry.rs (809).**
   - Lavapipe: wsl.rs:4576 `wsl_parity_runs_on_the_hosted_jobs_lavapipe` (`check_parity_lavapipe`: install step before proof 6, same packages as ci.yml) and qa_wsl_proofs_scripts.rs:1136 `qa_wsl_parity_hosted_side_has_ci_lavapipe` (`check_lavapipe`: same, plus every ci.yml Vulkan job installs the same Mesa set, restore step and condition). qa is a superset. Removable about 90, after carrying over the order check if qa lacks it (not confirmed).
   - Download limits: wsl.rs:673 `wsl_download_limits_fit_the_evidence` (`check_limits`: exact limit = 1.5x slower download rounded up; job limit holds two tries) and qa_ci_win_download_retry.rs:635 `qa_download_limits_fit_inside_the_job` (each try > slower whole download; exactly two tries; sum fits the job limit). Same property, two formulations; qa's "exactly two tries" is unique, wsl's exact value pins an evidence figure. Merge, removable about 60.
   - By name, PROBABLE (not read): `wsl_stdin_carries_no_byte_order_mark` and `qa_wsl_stdin_never_starts_with_a_mark`; `wsl_proof_six_says_how_a_side_failed` and `qa_wsl_failed_proof_six_names_each_sides_end`; `wsl_proof_three_tries_the_host_over_the_switch` and `qa_wsl_proof_three_fails_on_a_relayed_connection` (different properties of proof 3, likely not duplicates); `wsl_downloads_run_again_and_stop_if_neither_finished` and `qa_image_download_retries_and_registers_only_a_whole_image`; `wsl_artifacts_are_found_by_a_rerun_of_the_failed_jobs` and `qa_reruns_find_their_artifacts_by_name`. Removable about 400 to 700 if they are.
6. **Security-rule tests** (runner_security, indev_workflows, hold_gated, `wsl_jobs_run_only_when_dispatched_naming_them`, `wsl_jobs_and_scripts_hold_no_credential`, qa_win_wsl_cache's no-PR-no-token): the same three rules (no `pull_request` trigger, no secrets, SHA pinning) are checked in at least 4 files. Flag only; say which file is the single owner of each rule and delete the restatements after the owner's checker covers every self-hosted job (runner_security.rs `self_hosted_jobs_keep_the_runner_rules` is the natural owner; I did not read it in full).

### 6. xtask: other duplicates and non-duplicates
- **deps.rs (1407, 40 tests, 29 controls) against the qa_TASK-M0-01 family** (qa_TASK-M0-01, _controls, _live, _live_controls, _r191, _r191_controls, _r193, _r193_controls, _r194, _r194_controls + 5 support modules, about 2,860 lines in total, 0 to 12 tests each).
  CONFIRMED same checker and same property: deps.rs:705 `deps_a_unit_test_behind_the_release_profile_using_validation_fails` (`assert_gated_unit_test_fails("release_profile", .., "not(debug_assertions)", &["--release"], ..)`) and qa_TASK-M0-01_r193.rs:61 `qa_a_unit_test_gated_on_the_release_profile_fails`
  (`fails_and_its_control_passes("release_kernel", "kernel", .., "all(test, not(debug_assertions))", &["--release"])`); likewise `..behind_a_missing_feature..` (deps.rs:691) and r193.rs:51, which also runs it on ledger. Both ask: does `xtask deps` fail a validation use in a unit test the check never builds.
  r191 (`qa_unit_test_use_in_kernel_or_ledger_fails_and_its_integration_test_passes`, `qa_every_form_of_the_dev_dependency_is_removed`, `qa_path_and_include_routes..`) pairs with deps.rs `deps_a_unit_test_using_validation_fails_and_an_integration_test_passes`, `deps_every_route_to_validation_from_a_unit_test_fails`; r194 default-features cases with `deps_a_unit_test_present_only_without_default_features_using_validation_fails`; `qa_a_ledger_doctest_using_validation_passes` with `deps_a_doctest_using_validation_passes`. Partial: qa runs kernel and ledger, deps.rs runs one crate. Removable about 700 to 1,000 after unifying on one shared checker; the 5 `_controls` files exist only to hold each test's `negative_control!` and can sit beside their tests under `cfg(feature = "controls")`.
- **qa_TASK-M0-30_r191/r193/r194 (612 lines, 21 tests)**: tests that the control-checker functions of the M0-01 family accept the passing case ("..accept..", "..premise.."). They test test-support code; their subject is the M0-01 helpers, so they follow whatever happens to those.
- **qa_TASK-M0-29_live and qa_TASK-M0-01_live**: both run `xtask deps` on the live workspace (`qa_live_workspace_edges_are_all_allowed`, `deps_live_workspace_passes`, `qa_m0_29_live_unmodified_check_accepts_the_live_document`): same assertion three times, PROBABLE (about 150 removable).
- **qa_TASK-M6-24 (377, 5 tests) / screenshot.rs (734) and qa_TASK-M6-33 (604, 5 tests) / compass_golden.rs (933)**: same topic (screenshot surfaces, compass golden records); names differ (`qa_screenshot_surface_forms` vs `screenshot_surface_*`), NOT VERIFIED.
- **qa_TASK-M0-50* (8 files, 1,853 lines) against lint_wgsl_float.rs (31 tests) and lint_wgsl_eval.rs (7)**: same rule names (self-compare, finite-max, unset inf/nan) but I extracted the WGSL case strings from all 21 lint_wgsl* and qa_M0-50* files and found **no shared case**. Different inputs: not duplicates.
- **the jobq qa files (5 files, 2,717) against jobq.rs (3616, 58 tests)**: the queue and its restarts; names differ (`qa_r658_restart_ends_a_dead_runners_whole_group_and_reruns` vs jobq tests): NOT VERIFIED, process-heavy.
- **xtask/src unit tests** (controls.rs, 6 tests, each with a control): `controls_partition_is_fnv1a_of_the_name` and `controls_partition_parses_k_of_n` have no twin in tests/controls_partition.rs (8 tests, other properties). Not duplicates.
- Every xtask test file checked has a `negative_control!` count at or above its test count (e.g. wsl.rs 159 for 35 tests, jobq 59 for 58). Exceptions: qa_TASK-M0-01, _live, _r191, _r193, _r194 hold `nc=0` because their controls sit in the `_controls` file; deps and qa_TASK-M0-44 have fewer controls than tests (29/40, 2/3): worth a look but not a duplication matter.

### 7. xtask: helper copies and `#[path]` includes
| helper | files declaring it (of 140 in xtask/tests) | distinct bodies |
|---|---|---|
| `fn root()` | 36 | 10 (18 are `Path::new(env!("CARGO_MANIFEST_DIR")).join("..")`) |
| `fn read(..)` | 30 | 11 (12 are `read(rel)`, 9 are `read(path: &Path)`) |
| `fn edited(text, from, to)` | 22 | 13 (6+5 differ only in the assert message) |
| `fn scratch(..)` / `fn workspace(..)` | 16 / 14 | all different (each makes its own temp dir; 25 files instead include the shared `Scratch` guard) |
| `fn repo_root()` | 9 | 1 |
| `fn parse(text) -> Yaml` | 12 | 8 (5 identical) |
| `fn tree(..)`, `fn arm(..)`, `fn function(..)`, `fn check` | 10, 8, 5, 9 | mostly differing |
Includes by `#[path]`:
- `crates/validation/tests/support/scratch.rs`: **25 xtask test binaries**, plus 8 in prin/tests, 7 in validation/tests, 1 each in engine/tests, validation/tests/support, prin/src/profile = 42 compiles of the same file.
- `crates/validation/tests/support/own_target.rs`: 2 xtask binaries (qa_TASK-M0-34, controls) and 1 in validation.
- `xtask/tests/support/stand_in.rs`: 6 binaries; `support/qa_m0_01.rs`: 2 (+1); `qa_m0_01_r191.rs`: 3; `_r193.rs`: 3; `_r194.rs`: 3; `_live.rs`: 3.
The text-reading and root helpers are not shared with any `support` module; 36 copies of `root()` and 30 of `read()` could be one `support/repo.rs` (about 400 lines), as `scratch.rs` already is.

### 8. Merge plan (behaviour-named files, fewer binaries)

#### crates/gui: 53 test binaries (52 + lib) to 3
1. **lib test binary (src/tests, keep as is)**: absorbs every surviving qa test (the folds listed in 1.1 to 1.6) into its topic file, using `support::{rejects, press, settle, ..}`. Delete 41 qa M6 files (tier 1.2 first, then 1.3 after per-test reads), M2-32, M2-33 (fold), M6-44's 7 small sub-files (`compass_cover`, `figure_clip`, `figure_menu`, `fit_hide`, `hidden_editor_focus`, `label_strip`, `reach`; they are their own topics of the maximised console: merge into mock_console_height.rs), M8-86 / _console / _display / M8-121 into measure_panel.rs, outcome_legend_recorded (delete), mirror_step_presets, chart_path_consolidate, stain_canvas and M6-53 / M0-57 / M0-66 into topic files named by behaviour (e.g. `chart_path_consolidation`, `stain_canvas_wiring`, `value_noise_hash`).
   Not compatible: the tests/ files use only the public API (`gui::...`); src/tests already uses `crate::` freely, so nothing breaks.
2. **tests/process.rs** (own binary): `binary.rs` (spawns the built binary, `CARGO_BIN_EXE`), `qa_TASK-M6-46_env.rs` (sets `PRIN_MOCK_INVALID`; it states "this binary holds one test, so nothing else reads the environment"), plus the lib's env-mutating `mock_invalid_hook` launch test. Keep separate: process-global state.
3. **tests/anchors.rs** only if a fixture-reading anchor must stay out of the lib (mirror_step_presets reads `fixtures/mirror_step_baseline` by `CARGO_MANIFEST_DIR`; it can sit in the lib just as well). So 2 binaries is the realistic target; 3 if the anchors want isolation.
GPU: `MockCanvas::new()` needs an adapter (27 src/tests files and about 20 qa files use it); that is not a reason for a separate binary, the lib binary already runs those.

#### xtask: 144 test binaries to about 10
Merge by behaviour (each `mod` keeps the shared `Scratch` include once):
1. `lint_rules` (WGSL and Rust lints, 22 files + 8 qa_M0-50 + qa_lint_constants_mutants, qa_M1-18_lint, naga_validate, fragment_wgsl, codegen): about 6,000 lines. They share `lint_wgsl` inputs; `lint_wgsl_lib`, `lint_wgsl_occupant` and `ci_gpu_kernel` mention an adapter (check before merging; likely text).
2. `golden_and_screenshot` (golden, golden_coords, golden_harness, golden_quantise, golden_repro, compass_golden, qa_M0-06 x5, qa_M6-24, qa_M6-33, screenshot, stand_in).
3. `deps_and_crate_graph` (deps, qa_M0-01 x10, qa_M0-29_live, qa_M0-30 x3, qa_M0-06 runners, paths, plan_ids, libm_pin, print_registry_build). Where `#[path]` includes five qa_m0_01 support modules, make them submodules once.
4. `ci_workflows` (ci, ci_partition, ci_win_*, ci_wsl_*, wsl_mask, qa_wsl_mask, qa_win_wsl_cache, qa_ci_win_download_retry, win_contain, qa_win_contain, runner_security, indev_workflows, hold_gated, qa_TASK-M0-61*, qa_git_guard_split, qa_fix_audit_20_23): read-only text tests; one binary or two (`ci_windows`, `ci_wsl`) to keep compile time down.
5. `wsl_scripts` (wsl, qa_wsl_proofs_scripts): runs `inside.sh` under bash and `parity.py`; needs bash and python3 on PATH, unix only.
6. **Own binaries, with reason**: `jobq` (3616 lines; real processes, timing, process groups, locks) + the jobq qa files (same subject; merge those five into it as modules but keep one binary); `contain` (cgroup / namespaces, kills processes; I did not check which qa_TASK-M0-* files share its area); `build_kernel` + `kernel_cache` (cargo invocations, share a target dir; check `own_target.rs` users); `web_skeleton_*` (needs node and `.mjs` files); `ci_partition` / `controls` / `controls_partition` (`ci_partition` touches process env; `controls` spawns cargo on the workspace); `bench` if it times things.
Process-global state: only `ci_partition.rs` calls `set_var` in xtask; no test uses `set_current_dir`; no `harness = false` or `[[test]]` in xtask/Cargo.toml or gui/Cargo.toml.
Rule for merging the text tests: no assertion and no `negative_control!` is dropped when two checkers are joined; the union of their mutation arms stays.

### 9. Totals (estimates)
| area | removable lines | basis |
|---|---|---|
| gui qa M6-29, 31, 33, 34, 36, 38, 39 | 8,000 to 9,500 | 7 files, 10.3k lines; 11 to 13 of 15 to 17 tests have name twins; 7 pairs read |
| gui other qa M6 files with a src twin | 4,000 to 12,000 | 23.7k lines of files; unread; directions can reverse (1.6) |
| gui helper copies (rejects etc.) | 700 | counts in section 2 |
| gui legend, conformance, env, measure panel | 250 | 1.4, 1.5, 3 |
| xtask workflow-text pairs | 2,800 to 4,500 | section 5 (items 1 to 5 about 2,700 to 4,200) |
| xtask deps vs qa_M0-01 family and live checks | 800 to 1,200 | section 6 |
| xtask helper copies | 400 | section 7 |


## Appendix F. The mechanical fold map, every qa test

Generated by a script over every `qa_*` file; `DELETE?` is a candidate by name, `MOVE` the default, the target the normal file whose names overlap most. Read before acting; see 2.6.

#### kernel: 99 qa files, 68837 lines, 200 delete candidates, 449 to move

| qa file | tests | lines | controls | delete? | move | target (behaviour-named) | foreign controls |
|---|---:|---:|---:|---:|---:|---|---|
| `crates/kernel/tests/qa_TASK-M0-09.rs` | 3 | 348 | 3 | 0 | 3 | `crates/kernel/tests/payload_layout.rs` |  |
| `crates/kernel/tests/qa_TASK-M0-10.rs` | 17 | 926 | 19 | 4 | 13 | `crates/kernel/tests/payload_pack.rs` | reserved_bits_qa_bit_15_on_departed_false_word, reserved_bits_qa_pack_bit_15_on_departed_false_word |
| `crates/kernel/tests/qa_TASK-M0-10_r288.rs` | 10 | 629 | 14 | 1 | 9 | `crates/kernel/tests/payload_pack.rs` | dmin_unset_qa_r300_reset_clears_both_counters, dmin_unset_qa_r288_set_d_min_keeps_reserved_bits, dmin_unset_qa_r288_release_path_negative_zero_is_not_counted… |
| `crates/kernel/tests/qa_TASK-M0-11.rs` | 6 | 840 | 17 | 1 | 5 | `crates/kernel/tests/payload_sizes.rs` | qa_continuation_table_array_differs_from_function, qa_payload_sizes_icdescriptor_implicit_tail, qa_payload_sizes_icdescriptor_nonempty_tail… |
| `crates/kernel/tests/qa_TASK-M0-11_r321.rs` | 2 | 337 | 6 | 1 | 1 | `crates/kernel/tests/payload_sizes.rs` | qa_continuation_table_debug_in_range_untouched, qa_continuation_table_debug_digit_boundary, qa_continuation_table_release_symbol_mask… |
| `crates/kernel/tests/qa_TASK-M0-12.rs` | 2 | 73 | 2 | 0 | 2 | `crates/kernel/tests/cross_chart_consistency.rs` |  |
| `crates/kernel/tests/qa_TASK-M0-13.rs` | 9 | 802 | 9 | 0 | 9 | `crates/kernel/tests/payload_sizes.rs` |  |
| `crates/kernel/tests/qa_TASK-M0-14.rs` | 4 | 504 | 4 | 0 | 4 | `crates/kernel/tests/payload_sizes.rs` |  |
| `crates/kernel/tests/qa_TASK-M0-14_descriptor.rs` | 4 | 333 | 4 | 0 | 4 | `crates/kernel/tests/payload_sizes.rs` |  |
| `crates/kernel/tests/qa_TASK-M1-01.rs` | 11 | 981 | 11 | 2 | 9 | `crates/kernel/tests/derived.rs` |  |
| `crates/kernel/tests/qa_TASK-M1-02.rs` | 10 | 765 | 10 | 4 | 6 | `crates/kernel/tests/word.rs` |  |
| `crates/kernel/tests/qa_TASK-M1-02_any_word.rs` | 2 | 213 | 2 | 0 | 2 | `crates/kernel/tests/decode_totality.rs` |  |
| `crates/kernel/tests/qa_TASK-M1-08.rs` | 1 | 171 | 1 | 0 | 1 | `crates/kernel/tests/descriptor_poles.rs` |  |
| `crates/kernel/tests/qa_TASK-M1-11.rs` | 12 | 1214 | 12 | 9 | 3 | `crates/kernel/tests/theta.rs` |  |
| `crates/kernel/tests/qa_TASK-M1-11_config.rs` | 4 | 564 | 4 | 0 | 4 | `crates/kernel/tests/theta.rs` |  |
| `crates/kernel/tests/qa_TASK-M2-01.rs` | 13 | 1869 | 13 | 7 | 6 | `crates/kernel/tests/links.rs` |  |
| `crates/kernel/tests/qa_TASK-M2-02.rs` | 14 | 1405 | 14 | 2 | 12 | `crates/kernel/tests/decode_blocks.rs` |  |
| `crates/kernel/tests/qa_TASK-M2-02_m01_sum.rs` | 2 | 275 | 3 | 0 | 2 | `crates/kernel/tests/single_source.rs` | qa_m01_one_rounded_sum_ulp |
| `crates/kernel/tests/qa_TASK-M2-03.rs` | 12 | 1664 | 12 | 2 | 10 | `crates/kernel/tests/ic_descriptor.rs` |  |
| `crates/kernel/tests/qa_TASK-M2-03_axis.rs` | 3 | 285 | 3 | 0 | 3 | `crates/kernel/tests/rho_angle_config.rs` |  |
| `crates/kernel/tests/qa_TASK-M2-04.rs` | 8 | 994 | 8 | 6 | 2 | `crates/kernel/tests/energy_norm.rs` |  |
| `crates/kernel/tests/qa_TASK-M2-05.rs` | 7 | 691 | 7 | 0 | 7 | `crates/kernel/tests/chart_latent.rs` |  |
| `crates/kernel/tests/qa_TASK-M2-06.rs` | 6 | 525 | 6 | 0 | 6 | `crates/kernel/tests/stage_decode.rs` |  |
| `crates/kernel/tests/qa_TASK-M2-07.rs` | 8 | 1445 | 8 | 3 | 5 | `crates/kernel/tests/canon.rs` |  |
| `crates/kernel/tests/qa_TASK-M2-07_edge.rs` | 1 | 279 | 1 | 0 | 1 | `crates/kernel/tests/gallery_sweep.rs` |  |
| `crates/kernel/tests/qa_TASK-M2-08.rs` | 17 | 1611 | 17 | 13 | 4 | `crates/kernel/tests/shape_sphere.rs` |  |
| `crates/kernel/tests/qa_TASK-M2-09.rs` | 10 | 1119 | 10 | 4 | 6 | `crates/kernel/tests/invariant_construction.rs` |  |
| `crates/kernel/tests/qa_TASK-M2-10.rs` | 13 | 1181 | 13 | 6 | 7 | `crates/kernel/tests/burrau.rs` |  |
| `crates/kernel/tests/qa_TASK-M2-106.rs` | 2 | 256 | 2 | 0 | 2 | `crates/kernel/tests/fragment_words.rs` |  |
| `crates/kernel/tests/qa_TASK-M2-11.rs` | 7 | 812 | 9 | 0 | 7 | `crates/kernel/tests/burrau_acute.rs` | qa_m211_theta_k_angle, qa_m211_theta_k_lz |
| `crates/kernel/tests/qa_TASK-M2-12.rs` | 7 | 538 | 7 | 0 | 7 | `crates/kernel/tests/chart_invariant.rs` |  |
| `crates/kernel/tests/qa_TASK-M2-13.rs` | 7 | 756 | 8 | 1 | 6 | `crates/kernel/tests/mass_mixed.rs` | qa_m213_ternary_masses_formula |
| `crates/kernel/tests/qa_TASK-M2-15.rs` | 11 | 1379 | 13 | 5 | 6 | `crates/kernel/tests/encode_core.rs` | encode_qa_m215_no_wgsl_decode_projection_needs_header, encode_qa_m215_no_wgsl_decode_needs_header |
| `crates/kernel/tests/qa_TASK-M2-16.rs` | 7 | 912 | 6 | 2 | 5 | `crates/kernel/tests/roundtrip.rs` |  |
| `crates/kernel/tests/qa_TASK-M2-17.rs` | 8 | 737 | 8 | 7 | 1 | `crates/kernel/tests/encode_by_kind.rs` |  |
| `crates/kernel/tests/qa_TASK-M2-18.rs` | 9 | 779 | 9 | 6 | 3 | `crates/kernel/tests/encode_burrau.rs` |  |
| `crates/kernel/tests/qa_TASK-M2-20.rs` | 2 | 187 | 2 | 0 | 2 | `crates/kernel/tests/ingest.rs` |  |
| `crates/kernel/tests/qa_TASK-M2-22.rs` | 3 | 185 | 3 | 2 | 1 | `crates/kernel/tests/uv_ic_space.rs` |  |
| `crates/kernel/tests/qa_TASK-M2-24.rs` | 4 | 605 | 4 | 1 | 3 | `crates/kernel/tests/decode_totality.rs` |  |
| `crates/kernel/tests/qa_TASK-M2-28.rs` | 5 | 733 | 5 | 1 | 4 | `crates/kernel/tests/shape_projection.rs` |  |
| `crates/kernel/tests/qa_TASK-M2-30.rs` | 4 | 354 | 4 | 0 | 4 | `crates/kernel/tests/theta.rs` |  |
| `crates/kernel/tests/qa_TASK-M2-35.rs` | 3 | 552 | 3 | 0 | 3 | `crates/kernel/tests/decode_totality.rs` |  |
| `crates/kernel/tests/qa_TASK-M2-36.rs` | 3 | 615 | 3 | 3 | 0 | `crates/kernel/tests/exp_map_targets.rs` |  |
| `crates/kernel/tests/qa_TASK-M2-36_repeats.rs` | 3 | 467 | 3 | 0 | 3 | `crates/kernel/tests/dtau_mode.rs` |  |
| `crates/kernel/tests/qa_TASK-M2-37.rs` | 20 | 1552 | 22 | 18 | 2 | `crates/kernel/tests/energy_axes.rs` | qa_energy_axis_linear_option_corners_warn, qa_energy_axes_warped_below_zero_non_integer |
| `crates/kernel/tests/qa_TASK-M2-37_any_ask.rs` | 3 | 385 | 3 | 0 | 3 | `crates/kernel/tests/stage_decode.rs` |  |
| `crates/kernel/tests/qa_TASK-M2-37_band.rs` | 4 | 377 | 4 | 2 | 2 | `crates/kernel/tests/f32_band_label.rs` |  |
| `crates/kernel/tests/qa_TASK-M2-37_floor.rs` | 9 | 848 | 9 | 8 | 1 | `crates/kernel/tests/energy_axes.rs` |  |
| `crates/kernel/tests/qa_TASK-M2-37_held.rs` | 5 | 541 | 5 | 0 | 5 | `crates/kernel/tests/warps_and_pair_maps.rs` |  |
| `crates/kernel/tests/qa_TASK-M2-37_nan_mass.rs` | 2 | 125 | 2 | 0 | 2 | `crates/kernel/tests/warps_and_pair_maps.rs` |  |
| `crates/kernel/tests/qa_TASK-M2-37_narrowed.rs` | 7 | 568 | 7 | 0 | 7 | `crates/kernel/tests/shape_sphere.rs` |  |
| `crates/kernel/tests/qa_TASK-M2-37_ratio_sign.rs` | 2 | 189 | 2 | 0 | 2 | `crates/kernel/tests/place_routes.rs` |  |
| `crates/kernel/tests/qa_TASK-M2-37_seed.rs` | 5 | 419 | 5 | 0 | 5 | `crates/kernel/tests/place_routes.rs` |  |
| `crates/kernel/tests/qa_TASK-M2-37_stick_inverse.rs` | 6 | 478 | 6 | 1 | 5 | `crates/kernel/tests/encode_core.rs` |  |
| `crates/kernel/tests/qa_TASK-M2-38.rs` | 8 | 780 | 8 | 6 | 2 | `crates/kernel/tests/nav_stop.rs` |  |
| `crates/kernel/tests/qa_TASK-M2-38_linear.rs` | 1 | 255 | 1 | 0 | 1 | `crates/kernel/tests/nav_stop.rs` |  |
| `crates/kernel/tests/qa_TASK-M2-38_phi.rs` | 1 | 259 | 1 | 1 | 0 | `crates/kernel/tests/nav_stop.rs` |  |
| `crates/kernel/tests/qa_TASK-M2-38_slice.rs` | 1 | 342 | 1 | 0 | 1 | `crates/kernel/tests/nav_stop.rs` |  |
| `crates/kernel/tests/qa_TASK-M2-38_span.rs` | 1 | 261 | 1 | 0 | 1 | `crates/kernel/tests/nav_stop.rs` |  |
| `crates/kernel/tests/qa_TASK-M2-38_system.rs` | 1 | 417 | 1 | 0 | 1 | `crates/kernel/tests/uv_ic_space.rs` |  |
| `crates/kernel/tests/qa_TASK-M2-39.rs` | 2 | 336 | 2 | 0 | 2 | `crates/kernel/tests/tip_sheet.rs` |  |
| `crates/kernel/tests/qa_TASK-M2-40.rs` | 10 | 937 | 10 | 3 | 7 | `crates/kernel/tests/saved_chart.rs` |  |
| `crates/kernel/tests/qa_TASK-M2-43.rs` | 4 | 1143 | 4 | 4 | 0 | `crates/kernel/tests/roundtrip.rs` |  |
| `crates/kernel/tests/qa_TASK-M2-47.rs` | 5 | 869 | 5 | 0 | 5 | `crates/kernel/tests/crossing.rs` |  |
| `crates/kernel/tests/qa_TASK-M2-48.rs` | 4 | 438 | 4 | 0 | 4 | `crates/kernel/tests/energy_norm.rs` |  |
| `crates/kernel/tests/qa_TASK-M2-49.rs` | 2 | 191 | 2 | 0 | 2 | `crates/kernel/tests/rho_angle_config.rs` |  |
| `crates/kernel/tests/qa_TASK-M2-52.rs` | 20 | 2694 | 20 | 8 | 12 | `crates/kernel/tests/chart_tilt.rs` |  |
| `crates/kernel/tests/qa_TASK-M2-53.rs` | 6 | 418 | 6 | 2 | 4 | `crates/kernel/tests/exponential_sinc.rs` |  |
| `crates/kernel/tests/qa_TASK-M2-56.rs` | 6 | 503 | 6 | 0 | 6 | `crates/kernel/tests/saved_chart_wide.rs` |  |
| `crates/kernel/tests/qa_TASK-M2-93.rs` | 9 | 1011 | 9 | 3 | 6 | `crates/kernel/tests/seed.rs` |  |
| `crates/kernel/tests/qa_TASK-M2-93_zero.rs` | 1 | 214 | 1 | 0 | 1 | `crates/kernel/tests/invariant_sheet_state.rs` |  |
| `crates/kernel/tests/qa_TASK-M3-01.rs` | 13 | 786 | 13 | 0 | 13 | `crates/kernel/tests/physics.rs` |  |
| `crates/kernel/tests/qa_TASK-M3-02.rs` | 12 | 1670 | 12 | 8 | 4 | `crates/kernel/tests/occupant.rs` |  |
| `crates/kernel/tests/qa_TASK-M3-03.rs` | 11 | 1081 | 11 | 6 | 5 | `crates/kernel/tests/nsub.rs` |  |
| `crates/kernel/tests/qa_TASK-M3-04.rs` | 9 | 967 | 9 | 2 | 7 | `crates/kernel/tests/wrapper.rs` |  |
| `crates/kernel/tests/qa_TASK-M3-05.rs` | 12 | 763 | 12 | 2 | 10 | `crates/kernel/tests/monitor.rs` |  |
| `crates/kernel/tests/qa_TASK-M3-07.rs` | 9 | 902 | 9 | 1 | 8 | `crates/kernel/tests/regularisation.rs` |  |
| `crates/kernel/tests/qa_TASK-M3-08.rs` | 10 | 945 | 10 | 3 | 7 | `crates/kernel/tests/heggie_system.rs` |  |
| `crates/kernel/tests/qa_TASK-M3-09.rs` | 12 | 918 | 12 | 4 | 8 | `crates/kernel/tests/collision.rs` |  |
| `crates/kernel/tests/qa_TASK-M3-10.rs` | 5 | 447 | 5 | 0 | 5 | `crates/kernel/tests/latch.rs` |  |
| `crates/kernel/tests/qa_TASK-M3-11.rs` | 19 | 1959 | 19 | 10 | 9 | `crates/kernel/tests/readout.rs` |  |
| `crates/kernel/tests/qa_TASK-M3-13.rs` | 6 | 501 | 6 | 3 | 3 | `crates/kernel/tests/welford.rs` |  |
| `crates/kernel/tests/qa_TASK-M3-14.rs` | 14 | 1256 | 14 | 1 | 13 | `crates/kernel/tests/benettin.rs` |  |
| `crates/kernel/tests/qa_TASK-M3-14_r972.rs` | 3 | 406 | 3 | 3 | 0 | `crates/kernel/tests/benettin.rs` |  |
| `crates/kernel/tests/qa_TASK-M3-15.rs` | 12 | 951 | 12 | 3 | 9 | `crates/kernel/tests/word_buffer.rs` |  |
| `crates/kernel/tests/qa_TASK-M3-16.rs` | 9 | 948 | 9 | 0 | 9 | `crates/kernel/tests/crossing.rs` |  |
| `crates/kernel/tests/qa_TASK-M3-16_march.rs` | 4 | 476 | 4 | 0 | 4 | `crates/kernel/tests/last_symbol_gate.rs` |  |
| `crates/kernel/tests/qa_TASK-M3-68.rs` | 13 | 1284 | 13 | 1 | 12 | `crates/kernel/tests/az.rs` |  |
| `crates/kernel/tests/qa_TASK-M3-68_landing.rs` | 1 | 204 | 1 | 1 | 0 | `crates/kernel/tests/circle.rs` |  |
| `crates/kernel/tests/qa_TASK-M3-68_seam.rs` | 6 | 682 | 6 | 0 | 6 | `crates/kernel/tests/sync_quantum.rs` |  |
| `crates/kernel/tests/qa_TASK-M3-68_target.rs` | 1 | 267 | 1 | 0 | 1 | `crates/kernel/tests/hold_lz.rs` |  |
| `crates/kernel/tests/qa_TASK-M3-71.rs` | 3 | 397 | 9 | 0 | 3 | `crates/kernel/tests/collision_floor.rs` | qa_floor_is_each_pairs_f32_spacing_unclamped, qa_record_is_the_largest_near_firing_and_d_min_state_floor_inclusive, qa_record_is_the_largest_near_firing_and_d_min_state_floor_every_latch… |
| `crates/kernel/tests/qa_TASK-M3-72.rs` | 6 | 383 | 6 | 0 | 6 | `crates/kernel/tests/tanh_sat.rs` |  |
| `crates/kernel/tests/qa_TASK-M3-72_floor.rs` | 2 | 161 | 2 | 0 | 2 | `crates/kernel/tests/virial_floor.rs` |  |
| `crates/kernel/tests/qa_TASK-M3-74.rs` | 2 | 339 | 2 | 0 | 2 | `crates/kernel/tests/displacement_shadow.rs` |  |
| `crates/kernel/tests/qa_TASK-M3-76.rs` | 3 | 515 | 3 | 3 | 0 | `crates/kernel/tests/hold_outcomes.rs` |  |
| `crates/kernel/tests/qa_TASK-M3-77.rs` | 9 | 1036 | 9 | 0 | 9 | `crates/kernel/tests/heggie.rs` |  |
| `crates/kernel/tests/qa_TASK-M4-27_feasibility.rs` | 1 | 65 | 1 | 0 | 1 | `crates/kernel/tests/place_routes.rs` |  |
| `crates/kernel/tests/qa_TASK-M4-27_flags.rs` | 1 | 68 | 1 | 0 | 1 | `crates/kernel/tests/real_pinned_bits.rs` |  |

Per test:

- `crates/kernel/tests/qa_TASK-M0-09.rs`
  - `qa_payload_layout_every_offset_and_type_from_section_1` MOVE `crates/kernel/tests/payload_layout.rs`
  - `qa_payload_layout_widths_are_the_corpus_quotes` MOVE `crates/kernel/tests/payload_layout.rs`
  - `qa_icdescriptor_names_offsets_and_word_element` MOVE `crates/kernel/tests/payload_layout.rs`
- `crates/kernel/tests/qa_TASK-M0-10.rs`
  - `sd_accessors_qa_each_reads_exactly_its_bits` MOVE `crates/kernel/tests/payload_pack.rs`
  - `sd_accessors_qa_all_1024_descriptors_round_trip` DELETE? `crates/kernel/tests/payload_pack.rs:sd_accessors_round_trip_all_1024_descriptors` (name overlap 1.00)
  - `sd_accessors_qa_setters_keep_every_other_bit` MOVE `crates/kernel/tests/payload_pack.rs`
  - `packed_words_qa_known_values_and_accessors` MOVE `crates/kernel/tests/payload_pack.rs`
  - `state_codes_qa_reserved_are_finished_and_untrusted` DELETE? `crates/kernel/tests/payload_pack.rs:state_codes_decode_and_6_7_are_finished_and_untrusted` (name overlap 0.75)
  - `reserved_bits_qa_zero_with_every_field_at_max` MOVE `crates/kernel/tests/payload_pack.rs`
  - `roundtrip_ctl_qa_property_every_bit_of_every_word` MOVE `crates/kernel/tests/payload_pack.rs`
  - `roundtrip_ctl_qa_recorded_pitfall_9_pass_now_fails` MOVE `crates/kernel/tests/payload_pack.rs`
  - `f16_pairs_qa_within_epsilon_over_65504` MOVE `crates/kernel/tests/payload_pack.rs`
  - `f16_pairs_qa_known_binary16_patterns` MOVE `crates/kernel/tests/payload_pack.rs`
  - `dmin_unset_qa_failed_and_unstepped_store_7c00` MOVE `crates/kernel/tests/payload_pack.rs`
  - `dmin_unset_qa_below_smallest_subnormal_stores_0001` MOVE `crates/kernel/tests/payload_pack.rs`
  - `dmin_unset_qa_property_no_valid_input_stores_zero` DELETE? `crates/kernel/tests/payload_pack.rs:dmin_unset_property_no_valid_input_packs_to_zero` (name overlap 0.70)
  - `dmin_unset_qa_test_reads_bits` DELETE? `crates/kernel/tests/payload_pack.rs:dmin_unset_test_reads_bits` (name overlap 1.00)
  - `dmin_unset_qa_unset_reads_back_as_positive_infinity` MOVE `crates/kernel/tests/payload_pack.rs`
  - `sd_accessors_qa_last_symbol_valid_gates_on_word_length` MOVE `crates/kernel/tests/payload_pack.rs`
  - `sd_accessors_qa_total_substeps_log2_is_floor_log2` MOVE `crates/kernel/tests/payload_pack.rs`
- `crates/kernel/tests/qa_TASK-M0-10_r288.rs`
  - `dmin_unset_qa_r288_release_path_stores_and_counts_each_case` MOVE `crates/kernel/tests/payload_pack.rs`
  - `dmin_unset_qa_r294_read_returns_nan_then_negative` MOVE `crates/kernel/tests/payload_pack.rs`
  - `dmin_unset_qa_r288_set_d_min_counts_into_the_callers_frame` MOVE `crates/kernel/tests/payload_pack.rs`
  - `dmin_unset_qa_r288_pack_packed_a_counts_into_the_callers_frame` MOVE `crates/kernel/tests/payload_pack.rs`
  - `dmin_unset_qa_r288_debug_packers_assert_on_nan_and_negative` MOVE `crates/kernel/tests/payload_pack.rs`
  - `dmin_unset_qa_r288_counters_lose_no_concurrent_count` MOVE `crates/kernel/tests/payload_pack.rs`
  - `dmin_unset_qa_r294_frames_count_separately` MOVE `crates/kernel/tests/payload_pack.rs`
  - `dmin_unset_qa_r288_roundtrip_repack_counts_nothing` DELETE? `crates/kernel/tests/payload_pack.rs:dmin_unset_counter_roundtrip_repack_counts_nothing` (name overlap 0.86)
  - `dmin_unset_qa_r294_kernel_holds_no_static` MOVE `crates/kernel/tests/payload_pack.rs`
  - `dmin_unset_qa_r300_reset_reuses_the_pair_for_the_next_frame` MOVE `crates/kernel/tests/payload_pack.rs`
- `crates/kernel/tests/qa_TASK-M0-11.rs`
  - `qa_payload_sizes_icdescriptor_members_are_section_3_6_and_declared_padding` MOVE `crates/kernel/tests/payload_sizes.rs`
  - `qa_payload_sizes_descriptor_bits_10_to_15_never_written` MOVE `crates/kernel/tests/payload_sizes.rs`
  - `qa_fgw_accessors_every_length_over_any_payload` MOVE `crates/kernel/tests/payload_sizes.rs`
  - `qa_continuation_table_rust_equals_payload_section_3_letter_table` DELETE? `crates/kernel/tests/payload_sizes.rs:continuation_table_rust_equals_payload_section_3` (name overlap 0.86)
  - `qa_continuation_table_rust_properties` MOVE `crates/kernel/tests/payload_sizes.rs`
  - `qa_continuation_table_rust_word_round_trip` MOVE `crates/kernel/tests/payload_sizes.rs`
- `crates/kernel/tests/qa_TASK-M0-11_r321.rs`
  - `qa_continuation_table_out_of_range_release_masks_and_clamps` MOVE `crates/kernel/tests/payload_sizes.rs`
  - `qa_continuation_table_out_of_range_debug_asserts` DELETE? `crates/kernel/tests/payload_sizes.rs:continuation_table_out_of_range` (name overlap 0.71)
- `crates/kernel/tests/qa_TASK-M0-12.rs`
  - `qa_m012_state_constants_are_payload_section_2s` MOVE `crates/kernel/tests/cross_chart_consistency.rs`
  - `qa_m012_state_predicates_classify_every_code` MOVE `crates/kernel/tests/cross_chart_consistency.rs`
- `crates/kernel/tests/qa_TASK-M0-13.rs`
  - `qa_gpu_simstate_ftle_reads_the_rust_layout` MOVE `crates/kernel/tests/payload_sizes.rs`
  - `qa_gpu_simstate_base_reads_the_rust_layout` MOVE `crates/kernel/tests/payload_sizes.rs`
  - `qa_gpu_icdescriptor_reads_the_rust_layout` MOVE `crates/kernel/tests/payload_sizes.rs`
  - `qa_gpu_closure_step_is_the_low_16_bits` MOVE `crates/kernel/tests/payload_sizes.rs`
  - `qa_gpu_accessors_zero_extend_at_payload_bit_positions` MOVE `crates/kernel/tests/payload_sizes.rs`
  - `qa_gpu_pa_d_min_is_unset_agrees_with_the_rust_writer` MOVE `crates/kernel/tests/payload_sizes.rs`
  - `qa_gpu_schema_version_and_binding_constants` MOVE `crates/kernel/tests/payload_sizes.rs`
  - `qa_gpu_continuation_tables_are_payload_section_3` MOVE `crates/kernel/tests/payload_sizes.rs`
  - `qa_gpu_f16_pairs_read_through_unpack2x16float` MOVE `crates/kernel/tests/payload_sizes.rs`
- `crates/kernel/tests/qa_TASK-M0-14.rs`
  - `qa_payload_layouts_at_f32_and_f64_are_payload_s1` MOVE `crates/kernel/tests/payload_sizes.rs`
  - `qa_payload_padding_is_declared_at_every_instantiation` MOVE `crates/kernel/tests/payload_sizes.rs`
  - `qa_payload_width_follows_the_real` MOVE `crates/kernel/tests/payload_sizes.rs`
  - `qa_payload_rows_are_the_width_function` MOVE `crates/kernel/tests/payload_sizes.rs`
- `crates/kernel/tests/qa_TASK-M0-14_descriptor.rs`
  - `qa_descriptor_layout_is_generation_root_3_6` MOVE `crates/kernel/tests/payload_sizes.rs`
  - `qa_descriptor_padding_is_declared_at_every_instantiation` MOVE `crates/kernel/tests/payload_sizes.rs`
  - `qa_descriptor_f32_is_the_generic_at_f32` MOVE `crates/kernel/tests/payload_sizes.rs`
  - `qa_descriptor_rows_are_the_width_function` MOVE `crates/kernel/tests/payload_sizes.rs`
- `crates/kernel/tests/qa_TASK-M1-01.rs`
  - `qa_pay021_rust_ftle_finalises_the_partial_interval` DELETE? `crates/kernel/tests/derived.rs:derived_not_stored_rust_ftle_finalises_the_partial_interval` (name overlap 0.60)
  - `qa_pay032_rust_ftle_valid_truth_table` MOVE `crates/kernel/tests/derived.rs`
  - `qa_pay026_rust_both_variants_read_one_type` MOVE `crates/kernel/tests/derived.rs`
  - `qa_render013_rust_tier_absent_values` MOVE `crates/kernel/tests/derived.rs`
  - `qa_pay027_rust_total_substeps_resume` MOVE `crates/kernel/tests/derived.rs`
  - `qa_pay027_rust_log2_over_u32` MOVE `crates/kernel/tests/derived.rs`
  - `qa_pay030_rust_diffusion_slope` MOVE `crates/kernel/tests/derived.rs`
  - `qa_render019_rust_time_fraction` MOVE `crates/kernel/tests/derived.rs`
  - `qa_pay031_rust_current_drift_hand_configurations` DELETE? `crates/kernel/tests/derived.rs:current_drift_rust_hand_computed_configurations` (name overlap 0.71)
  - `qa_pay031_rust_current_drift_f64_reference` MOVE `crates/kernel/tests/derived.rs`
  - `qa_pay031_rust_orbit_count_and_retrograde` MOVE `crates/kernel/tests/derived.rs`
- `crates/kernel/tests/qa_TASK-M1-02.rs`
  - `word_roundtrip_qa_random_reduced_words` DELETE? `crates/kernel/tests/word.rs:word_roundtrip_random_reduced_words` (name overlap 1.00)
  - `word_roundtrip_qa_capacity_needs_all_121_bits` MOVE `crates/kernel/tests/word.rs`
  - `word_roundtrip_qa_truncation_is_the_sentinel_alone` MOVE `crates/kernel/tests/word.rs`
  - `word_roundtrip_qa_cap_not_magnitude` MOVE `crates/kernel/tests/word.rs`
  - `word_decode_reduced_qa_random_streams` DELETE? `crates/kernel/tests/word.rs:word_decode_reduced_random_streams` (name overlap 1.00)
  - `word_decode_reduced_qa_long_streams_with_cap` MOVE `crates/kernel/tests/word.rs`
  - `truncated_word_validity_qa_rust` DELETE? `crates/kernel/tests/word.rs:truncated_word_validity_rust_fixture` (name overlap 0.80)
  - `truncated_word_validity_qa_fixture_recomputed` DELETE? `crates/kernel/tests/word.rs:truncated_word_validity_rust_fixture` (name overlap 0.67)
  - `word_accessor_names_qa_rust_lengths_0_1_76_127` MOVE `crates/kernel/tests/word.rs`
  - `word_buffer_split_qa_rust_sizes` MOVE `crates/kernel/tests/word.rs`
- `crates/kernel/tests/qa_TASK-M1-02_any_word.rs`
  - `word_any_qa_decode_matches_reference` MOVE `crates/kernel/tests/decode_totality.rs`
  - `word_any_qa_every_length` MOVE `crates/kernel/tests/decode_totality.rs`
- `crates/kernel/tests/qa_TASK-M1-08.rs`
  - `qa_rq228_rust_shadow_reads_stored_or_nan` MOVE `crates/kernel/tests/descriptor_poles.rs`
- `crates/kernel/tests/qa_TASK-M1-11.rs`
  - `qa_theta_unwrap_circulating_paths` DELETE? `crates/kernel/tests/theta.rs:theta_unwrap_circulating` (name overlap 0.75)
  - `qa_theta_unwrap_circulating_property` DELETE? `crates/kernel/tests/theta.rs:theta_unwrap_circulating` (name overlap 0.75)
  - `qa_theta_unwrap_starts_at_zero` DELETE? `crates/kernel/tests/theta.rs:theta_unwrap_starts_at_zero` (same name without qa prefix)
  - `qa_theta_unwrap_pole_passage` DELETE? `crates/kernel/tests/theta.rs:theta_unwrap_pole_passage` (same name without qa prefix)
  - `qa_theta_unwrap_pole_passage_property` DELETE? `crates/kernel/tests/theta.rs:theta_unwrap_pole_passage` (name overlap 0.80)
  - `qa_theta_unwrap_run_ending_inside` MOVE `crates/kernel/tests/theta.rs`
  - `qa_theta_unwrap_exact_pi` DELETE? `crates/kernel/tests/theta.rs:theta_unwrap_exact_pi` (same name without qa prefix)
  - `qa_theta_unwrap_disc_edge` DELETE? `crates/kernel/tests/theta.rs:theta_unwrap_disc_input` (name overlap 0.60)
  - `qa_theta_unwrap_ic_inside` DELETE? `crates/kernel/tests/theta.rs:theta_unwrap_ic_inside` (same name without qa prefix)
  - `qa_theta_unwrap_derived_at_read` MOVE `crates/kernel/tests/theta.rs`
  - `qa_theta_unwrap_shape_map` MOVE `crates/kernel/tests/theta.rs`
  - `qa_debug_variants_exactly_the_bring_up_mode` DELETE? `crates/kernel/tests/bringup.rs:debug_variants_are_the_bring_up_mode_alone` (name overlap 0.67)
- `crates/kernel/tests/qa_TASK-M1-11_config.rs`
  - `qa_theta_unwrap_config_paths` MOVE `crates/kernel/tests/theta.rs`
  - `qa_theta_unwrap_config_paths_f32` MOVE `crates/kernel/tests/theta.rs`
  - `qa_theta_unwrap_config_disc_property` MOVE `crates/kernel/tests/theta.rs`
  - `qa_theta_unwrap_config_disc_edge` MOVE `crates/kernel/tests/theta.rs`
- `crates/kernel/tests/qa_TASK-M2-01.rs`
  - `qa_link_properties_cover_every_entry` DELETE? `crates/kernel/tests/links.rs:link_properties_cover_every_entry` (same name without qa prefix)
  - `qa_link_forward_is_the_docs_formula` MOVE `crates/kernel/tests/links.rs`
  - `qa_link_properties_a_constraint` DELETE? `crates/kernel/tests/links.rs:link_properties_a_constraint` (same name without qa prefix)
  - `qa_link_properties_a_constraint_simplex` DELETE? `crates/kernel/tests/links.rs:link_properties_a_constraint` (name overlap 0.80)
  - `qa_link_properties_b_round_trip` DELETE? `crates/kernel/tests/links.rs:link_properties_b_round_trip` (same name without qa prefix)
  - `qa_link_properties_b_encode_interval` MOVE `crates/kernel/tests/links.rs`
  - `qa_link_properties_b_encode_simplex` MOVE `crates/kernel/tests/links.rs`
  - `qa_link_properties_c_log_det` DELETE? `crates/kernel/tests/links.rs:link_properties_c_log_det` (same name without qa prefix)
  - `qa_link_log_det_value_whole_domain` MOVE `crates/kernel/tests/links.rs`
  - `qa_link_properties_d_c1` DELETE? `crates/kernel/tests/links.rs:link_properties_d_c1` (same name without qa prefix)
  - `qa_link_selection_defaults` MOVE `crates/kernel/tests/links.rs`
  - `qa_chart_constants_values` DELETE? `crates/kernel/tests/links.rs:chart_constants_values` (same name without qa prefix)
  - `qa_chart_constants_named_not_written` MOVE `crates/kernel/tests/links.rs`
- `crates/kernel/tests/qa_TASK-M2-02.rs`
  - `qa_latent_layout` DELETE? `crates/kernel/tests/decode_blocks.rs:decode_latent_layout` (name overlap 0.67)
  - `qa_factorised` MOVE `crates/kernel/tests/decode_blocks.rs`
  - `qa_mass_formula` MOVE `crates/kernel/tests/decode_blocks.rs`
  - `qa_mass_points` MOVE `crates/kernel/tests/decode_blocks.rs`
  - `qa_m01_epsilon` MOVE `crates/kernel/tests/decode_blocks.rs`
  - `qa_m01_tiny` MOVE `crates/kernel/tests/decode_blocks.rs`
  - `qa_m01_tiny_reach` MOVE `crates/kernel/tests/decode_blocks.rs`
  - `qa_m01_margin` MOVE `crates/kernel/tests/decode_blocks.rs`
  - `qa_m01_onset` MOVE `crates/kernel/tests/decode_blocks.rs`
  - `qa_m01_precisions` MOVE `crates/kernel/tests/decode_blocks.rs`
  - `qa_config_formula` MOVE `crates/kernel/tests/decode_blocks.rs`
  - `qa_reconstruct` MOVE `crates/kernel/tests/decode_blocks.rs`
  - `qa_alpha_orientation` DELETE? `crates/kernel/tests/decode_blocks.rs:decode_alpha_orientation` (name overlap 0.67)
  - `qa_units` MOVE `crates/kernel/tests/decode_blocks.rs`
- `crates/kernel/tests/qa_TASK-M2-02_m01_sum.rs`
  - `qa_m01_one_rounded_sum` MOVE `crates/kernel/tests/single_source.rs`
  - `qa_m01_crossings` MOVE `crates/kernel/tests/single_source.rs`
- `crates/kernel/tests/qa_TASK-M2-03.rs`
  - `qa_m2_03_call_order` MOVE `crates/kernel/tests/ic_descriptor.rs`
  - `qa_m2_03_one_block_at_a_time` MOVE `crates/kernel/tests/ic_descriptor.rs`
  - `qa_m2_03_block_independence` DELETE? `crates/kernel/tests/decode_join.rs:decode_block_independence` (name overlap 0.67)
  - `qa_m2_03_momentum` MOVE `crates/kernel/tests/ic_descriptor.rs`
  - `qa_m2_03_ranges` MOVE `crates/kernel/tests/ic_descriptor.rs`
  - `qa_m2_03_golden_ic` DELETE? `crates/kernel/tests/decode_join.rs:golden_ic` (same name without qa prefix)
  - `qa_m2_03_descriptor_members` MOVE `crates/kernel/tests/ic_descriptor.rs`
  - `qa_m2_03_golden_fixture` MOVE `crates/kernel/tests/ic_descriptor.rs`
  - `qa_m2_03_landmarks` MOVE `crates/kernel/tests/ic_descriptor.rs`
  - `qa_m2_03_definitions` MOVE `crates/kernel/tests/ic_descriptor.rs`
  - `qa_m2_03_rho_angle_range` MOVE `crates/kernel/tests/ic_descriptor.rs`
  - `qa_m2_03_canonical_definitions` MOVE `crates/kernel/tests/ic_descriptor.rs`
- `crates/kernel/tests/qa_TASK-M2-03_axis.rs`
  - `qa_m2_03_axis_antiparallel` MOVE `crates/kernel/tests/rho_angle_config.rs`
  - `qa_m2_03_axis_parallel_and_pole` MOVE `crates/kernel/tests/rho_angle_config.rs`
  - `qa_m2_03_rho_angle_half_turn` MOVE `crates/kernel/tests/rho_angle_config.rs`
- `crates/kernel/tests/qa_TASK-M2-04.rs`
  - `qa_energy_normalisation_sets_target` DELETE? `crates/kernel/tests/energy_norm.rs:energy_normalisation_sets_target` (same name without qa prefix)
  - `qa_energy_normalisation_none_is_off` DELETE? `crates/kernel/tests/energy_norm.rs:energy_normalisation_off` (name overlap 0.60)
  - `qa_energy_normalisation_chart_flag` DELETE? `crates/kernel/tests/energy_norm.rs:energy_normalisation_chart_flag` (same name without qa prefix)
  - `qa_energy_normalisation_zero_target` DELETE? `crates/kernel/tests/energy_norm.rs:energy_normalisation_zero_target` (same name without qa prefix)
  - `qa_energy_normalisation_feasibility_boundary` MOVE `crates/kernel/tests/energy_norm.rs`
  - `qa_energy_normalisation_tiny_momentum` MOVE `crates/kernel/tests/energy_norm.rs`
  - `qa_energy_normalisation_collision_pole` DELETE? `crates/kernel/tests/energy_norm.rs:energy_normalisation_collision_pole` (same name without qa prefix)
  - `qa_energy_normalisation_keeps_earlier_tag` DELETE? `crates/kernel/tests/energy_norm.rs:energy_normalisation_keeps_earlier_tag` (same name without qa prefix)
- `crates/kernel/tests/qa_TASK-M2-05.rs`
  - `qa_latent_map_is_the_affine_slice` MOVE `crates/kernel/tests/chart_latent.rs`
  - `qa_latent_zoom_is_common_scale_on_q` MOVE `crates/kernel/tests/chart_latent.rs`
  - `qa_latent_has_no_per_axis_factors` MOVE `crates/kernel/tests/chart_latent.rs`
  - `qa_latent_axis_aligned_is_direct_alpha_beta_sweep` MOVE `crates/kernel/tests/chart_latent.rs`
  - `qa_chart_trait_four_methods_and_header` MOVE `crates/kernel/tests/chart_latent.rs`
  - `qa_chart_decode_is_shared_decoder_on_phi` MOVE `crates/kernel/tests/chart_latent.rs`
  - `qa_latent_validate_valid_everywhere` MOVE `crates/kernel/tests/chart_latent.rs`
- `crates/kernel/tests/qa_TASK-M2-06.rs`
  - `qa_m206_ieee_bits_select_and_test` MOVE `crates/kernel/tests/stage_decode.rs`
  - `qa_m206_pole_bits_both_widths` MOVE `crates/kernel/tests/stage_decode.rs`
  - `qa_m206_decode_mode_bit0` MOVE `crates/kernel/tests/stage_decode.rs`
  - `qa_m206_uniform_round_trip` MOVE `crates/kernel/tests/stage_decode.rs`
  - `qa_m206_tag_round_trip` MOVE `crates/kernel/tests/stage_decode.rs`
  - `qa_m206_tanh_sat_window` MOVE `crates/kernel/tests/stage_decode.rs`
- `crates/kernel/tests/qa_TASK-M2-07.rs`
  - `qa_m207_gauge_quotient` MOVE `crates/kernel/tests/canon.rs`
  - `qa_m207_reference` MOVE `crates/kernel/tests/canon.rs`
  - `qa_m207_mirror_full_state` DELETE? `crates/kernel/tests/encode_core.rs:encode_t1_full_state_mirror` (name overlap 0.60)
  - `qa_m207_deadband_tilde` MOVE `crates/kernel/tests/canon.rs`
  - `qa_m207_noop_extreme` MOVE `crates/kernel/tests/canon.rs`
  - `qa_m207_scale_gauge_powers` DELETE? `crates/kernel/tests/canon.rs:scale_gauge` (name overlap 0.67)
  - `qa_m207_burrau_scale_step` DELETE? `crates/kernel/tests/canon.rs:scale_step` (name overlap 0.67)
  - `qa_m207_coincident_pole` MOVE `crates/kernel/tests/canon.rs`
- `crates/kernel/tests/qa_TASK-M2-07_edge.rs`
  - `qa_m207_edge_range` MOVE `crates/kernel/tests/gallery_sweep.rs`
- `crates/kernel/tests/qa_TASK-M2-08.rs`
  - `shape_vec_qa_l_plus_bc01` MOVE `crates/kernel/tests/shape_sphere.rs`
  - `shape_vec_qa_reference` MOVE `crates/kernel/tests/shape_sphere.rs`
  - `shape_vec_qa_inspector` DELETE? `crates/kernel/tests/shape_sphere.rs:shape_vec_inspector` (name overlap 1.00)
  - `shape_vec_qa_fixture_provenance` MOVE `crates/kernel/tests/shape_sphere.rs`
  - `shape_sphere_chart_map_qa_spherical` DELETE? `crates/kernel/tests/shape_sphere.rs:shape_sphere_chart_map_spherical` (name overlap 1.00)
  - `shape_sphere_chart_map_qa_exponential` DELETE? `crates/kernel/tests/shape_sphere.rs:shape_sphere_chart_map_exponential` (name overlap 1.00)
  - `shape_sphere_roundtrip_qa_chart` DELETE? `crates/kernel/tests/shape_sphere.rs:shape_sphere_roundtrip` (name overlap 0.75)
  - `shape_sphere_roundtrip_qa_closed_form` DELETE? `crates/kernel/tests/shape_sphere.rs:shape_sphere_roundtrip` (name overlap 0.60)
  - `shape_sphere_roundtrip_qa_poles` DELETE? `crates/kernel/tests/shape_sphere.rs:shape_sphere_roundtrip_near_poles` (name overlap 0.80)
  - `shape_sphere_roundtrip_qa_gate_json` DELETE? `crates/kernel/tests/shape_sphere.rs:shape_sphere_roundtrip` (name overlap 0.60)
  - `shape_sphere_canonical_fold_qa` DELETE? `crates/kernel/tests/shape_sphere.rs:shape_sphere_canonical_form` (name overlap 0.60)
  - `shape_sphere_decode_canonical_qa` DELETE? `crates/kernel/tests/shape_sphere.rs:shape_sphere_decode_canonical` (name overlap 1.00)
  - `shape_sphere_energy_norm_qa` DELETE? `crates/kernel/tests/shape_sphere.rs:shape_sphere_energy_norm` (name overlap 1.00)
  - `shape_landmarks_qa_equal_masses` MOVE `crates/kernel/tests/shape_sphere.rs`
  - `shape_landmarks_mass_weighted_qa` DELETE? `crates/kernel/tests/shape_sphere.rs:shape_landmarks_mass_weighted` (name overlap 1.00)
  - `shape_landmarks_qa_inspector` DELETE? `crates/kernel/tests/shape_sphere.rs:shape_landmarks` (name overlap 0.67)
  - `shape_dot_on_collision_landmark_qa` DELETE? `crates/kernel/tests/shape_sphere.rs:shape_dot_on_collision_landmark` (name overlap 1.00)
- `crates/kernel/tests/qa_TASK-M2-09.rs`
  - `qa_m209_targets_property` MOVE `crates/kernel/tests/invariant_construction.rs`
  - `qa_m209_targets_grid` MOVE `crates/kernel/tests/invariant_construction.rs`
  - `qa_m209_follows_section_2_2` MOVE `crates/kernel/tests/invariant_construction.rs`
  - `qa_m209_seed_largest` DELETE? `crates/kernel/tests/invariant_construction.rs:seed_selection_largest` (name overlap 0.67)
  - `qa_m209_seed_tie` DELETE? `crates/kernel/tests/invariant_construction.rs:seed_selection_tie` (name overlap 0.67)
  - `qa_m209_seed_fallback` DELETE? `crates/kernel/tests/invariant_construction.rs:seed_selection_fallback` (name overlap 0.67)
  - `qa_m209_seed_degenerate` DELETE? `crates/kernel/tests/invariant_construction.rs:seed_selection_degenerate` (name overlap 0.67)
  - `qa_m209_seed_backend_identity` MOVE `crates/kernel/tests/invariant_construction.rs`
  - `qa_m209_infeasible_branch_exact` MOVE `crates/kernel/tests/invariant_construction.rs`
  - `qa_m209_infeasible_tagged` MOVE `crates/kernel/tests/invariant_construction.rs`
- `crates/kernel/tests/qa_TASK-M2-10.rs`
  - `qa_m210_euclid_triples` DELETE? `crates/kernel/tests/burrau.rs:burrau_euclid_triples` (name overlap 0.67)
  - `qa_m210_euclid_burrau_system` MOVE `crates/kernel/tests/burrau.rs`
  - `qa_m210_nu_reproduces_the_family` MOVE `crates/kernel/tests/burrau.rs`
  - `qa_m210_nu_acute_angle` MOVE `crates/kernel/tests/burrau.rs`
  - `qa_m210_nu_continuous` MOVE `crates/kernel/tests/burrau.rs`
  - `qa_m210_nu_k_construction` MOVE `crates/kernel/tests/burrau.rs`
  - `qa_m210_plane_maps` DELETE? `crates/kernel/tests/burrau.rs:euclid_plane_maps` (name overlap 0.67)
  - `qa_m210_plane_identical_ics` DELETE? `crates/kernel/tests/burrau.rs:euclid_plane_identical_ics` (name overlap 0.75)
  - `qa_m210_plane_overlay` DELETE? `crates/kernel/tests/burrau.rs:euclid_plane_overlay` (name overlap 0.67)
  - `qa_m210_annotation_axis` DELETE? `crates/kernel/tests/burrau.rs:annotation_axis_guard` (name overlap 0.67)
  - `qa_m210_body_indices` DELETE? `crates/kernel/tests/burrau.rs:body_indices_pairs` (name overlap 0.67)
  - `qa_m210_nu_half` MOVE `crates/kernel/tests/burrau.rs`
  - `qa_m210_validate` MOVE `crates/kernel/tests/burrau.rs`
- `crates/kernel/tests/qa_TASK-M2-106.rs`
  - `qa_m2106_call_sites_take_the_pin` MOVE `crates/kernel/tests/fragment_words.rs`
  - `qa_m2106_inputs_tell_std_from_the_pin` MOVE `crates/kernel/tests/fragment_words.rs`
- `crates/kernel/tests/qa_TASK-M2-11.rs`
  - `qa_m211_theta_nu` MOVE `crates/kernel/tests/burrau_acute.rs`
  - `qa_m211_theta_k` MOVE `crates/kernel/tests/burrau_acute.rs`
  - `qa_m211_theta_lz` MOVE `crates/kernel/tests/burrau_acute.rs`
  - `qa_m211_delta_m` MOVE `crates/kernel/tests/burrau_acute.rs`
  - `qa_m211_flags` MOVE `crates/kernel/tests/burrau_acute.rs`
  - `qa_m211_quotients` MOVE `crates/kernel/tests/burrau_acute.rs`
  - `qa_m211_past_the_square` MOVE `crates/kernel/tests/burrau_acute.rs`
- `crates/kernel/tests/qa_TASK-M2-12.rs`
  - `qa_m212_warp_follows_section_2_1` MOVE `crates/kernel/tests/chart_invariant.rs`
  - `qa_m212_warp_follows_section_2_1_f32` MOVE `crates/kernel/tests/chart_invariant.rs`
  - `qa_m212_warp_feasible_lz_e` MOVE `crates/kernel/tests/chart_invariant.rs`
  - `qa_m212_warp_feasible_lz_k` MOVE `crates/kernel/tests/chart_invariant.rs`
  - `qa_m212_warp_feasible_edge_decode` MOVE `crates/kernel/tests/chart_invariant.rs`
  - `qa_m212_warp_reaches_the_parabola` MOVE `crates/kernel/tests/chart_invariant.rs`
  - `qa_m212_flags` MOVE `crates/kernel/tests/chart_invariant.rs`
- `crates/kernel/tests/qa_TASK-M2-13.rs`
  - `qa_m213_ternary_masses` MOVE `crates/kernel/tests/mass_mixed.rs`
  - `qa_m213_ternary_geometry` MOVE `crates/kernel/tests/mass_mixed.rs`
  - `qa_m213_ternary_marker` MOVE `crates/kernel/tests/mass_mixed.rs`
  - `qa_m213_ternary_validate` DELETE? `crates/kernel/tests/mass_mixed.rs:ternary_mass_validate` (name overlap 0.67)
  - `qa_m213_mixed_alpha_prho` MOVE `crates/kernel/tests/mass_mixed.rs`
  - `qa_m213_mixed_feasibility` MOVE `crates/kernel/tests/mass_mixed.rs`
  - `qa_m213_per_pixel_mass_flags` MOVE `crates/kernel/tests/mass_mixed.rs`
- `crates/kernel/tests/qa_TASK-M2-15.rs`
  - `encode_qa_m215_folds_keep_nan` MOVE `crates/kernel/tests/encode_core.rs`
  - `encode_qa_m215_block_inverses` DELETE? `crates/kernel/tests/encode_core.rs:encode_block_inverses` (name overlap 1.00)
  - `encode_qa_m215_block_inverses_f32` DELETE? `crates/kernel/tests/encode_core.rs:encode_block_inverses` (name overlap 0.75)
  - `encode_qa_m215_clamp_iff` MOVE `crates/kernel/tests/encode_core.rs`
  - `encode_qa_m215_beta_quotient` MOVE `crates/kernel/tests/encode_core.rs`
  - `encode_qa_m215_collinear_beta` DELETE? `crates/kernel/tests/encode_core.rs:encode_collinear_beta` (name overlap 1.00)
  - `encode_qa_m215_collinear_beta_pole` DELETE? `crates/kernel/tests/encode_core.rs:encode_collinear_beta` (name overlap 0.75)
  - `encode_qa_m215_exact_poles` MOVE `crates/kernel/tests/encode_core.rs`
  - `encode_qa_m215_notices` DELETE? `crates/kernel/tests/encode_core.rs:encode_notices` (name overlap 1.00)
  - `encode_qa_m215_no_wgsl_decode` MOVE `crates/kernel/tests/encode_core.rs`
  - `encode_qa_m215_no_wgsl_decode_exemption_is_exact` MOVE `crates/kernel/tests/encode_core.rs`
- `crates/kernel/tests/qa_TASK-M2-16.rs`
  - `t3_qa_reference_canon` MOVE `crates/kernel/tests/roundtrip.rs`
  - `negative_control` MOVE `crates/kernel/tests/roundtrip.rs`
  - `t3_qa_rho_zero` MOVE `crates/kernel/tests/roundtrip.rs`
  - `encode_qa_golden_z0` MOVE `crates/kernel/tests/roundtrip.rs`
  - `encode_qa_burrau_345` DELETE? `crates/kernel/tests/encode_burrau.rs:encode_burrau_fold` (name overlap 0.67)
  - `t2_qa_qmax_no_cap` MOVE `crates/kernel/tests/roundtrip.rs`
  - `conditioning_qa_physical_space` DELETE? `crates/kernel/tests/roundtrip.rs:conditioning_physical_space` (name overlap 1.00)
- `crates/kernel/tests/qa_TASK-M2-17.rs`
  - `qa_encode_axis_kinds_round_trip` MOVE `crates/kernel/tests/encode_by_kind.rs`
  - `qa_encode_axis_kinds_invariant_direct` DELETE? `crates/kernel/tests/encode_by_kind.rs:encode_axis_kinds_invariant` (name overlap 0.80)
  - `qa_encode_axis_kinds_unaligned` DELETE? `crates/kernel/tests/encode_by_kind.rs:encode_axis_kinds_unaligned` (same name without qa prefix)
  - `qa_encode_invariant_reuses_decode` DELETE? `crates/kernel/tests/encode_by_kind.rs:encode_invariant_reuses_decode` (same name without qa prefix)
  - `qa_encode_infeasible_invariant_property` DELETE? `crates/kernel/tests/encode_by_kind.rs:encode_infeasible_invariant` (name overlap 0.75)
  - `qa_encode_infeasible_invariant_lookup` DELETE? `crates/kernel/tests/encode_by_kind.rs:encode_infeasible_invariant` (name overlap 0.75)
  - `qa_encode_infeasible_invariant_degenerate` DELETE? `crates/kernel/tests/encode_by_kind.rs:encode_infeasible_invariant_degenerate` (same name without qa prefix)
  - `qa_encode_residual_convention` DELETE? `crates/kernel/tests/encode_by_kind.rs:encode_residual_convention` (same name without qa prefix)
- `crates/kernel/tests/qa_TASK-M2-18.rs`
  - `qa_encode_burrau_345` DELETE? `crates/kernel/tests/encode_burrau.rs:encode_burrau_fold` (name overlap 0.67)
  - `qa_encode_burrau_closed_form_family` MOVE `crates/kernel/tests/encode_burrau.rs`
  - `qa_encode_burrau_coupling_break` MOVE `crates/kernel/tests/encode_burrau.rs`
  - `qa_encode_curve_projection_on_curve` DELETE? `crates/kernel/tests/encode_burrau.rs:encode_burrau_on_curve` (name overlap 0.60)
  - `qa_encode_curve_projection_fallback` DELETE? `crates/kernel/tests/encode_burrau.rs:encode_curve_projection_fallback` (same name without qa prefix)
  - `qa_encode_curve_projection_within` DELETE? `crates/kernel/tests/encode_burrau.rs:encode_curve_projection_within` (same name without qa prefix)
  - `qa_encode_projection_metric_bruteforce` DELETE? `crates/kernel/tests/encode_burrau.rs:encode_projection_metric_bruteforce` (same name without qa prefix)
  - `qa_encode_curve_past_span` MOVE `crates/kernel/tests/encode_burrau.rs`
  - `qa_encode_burrau_fold` DELETE? `crates/kernel/tests/encode_burrau.rs:encode_burrau_fold` (same name without qa prefix)
- `crates/kernel/tests/qa_TASK-M2-20.rs`
  - `qa_encode_and_decode_jacobians_are_inverse_on_the_section` MOVE `crates/kernel/tests/ingest.rs`
  - `qa_kappa_is_at_least_the_tangent_bound` MOVE `crates/kernel/tests/ingest.rs`
- `crates/kernel/tests/qa_TASK-M2-22.rs`
  - `qa_uv_ic_space_centre_and_corner` MOVE `crates/kernel/tests/uv_ic_space.rs`
  - `qa_uv_ic_space_centre_is_z0_at_f32` DELETE? `crates/kernel/tests/uv_ic_space.rs:uv_ic_space_centre_is_z0` (name overlap 0.75)
  - `qa_uv_ic_space_addresses_unsigned_at_any_z0` DELETE? `crates/kernel/tests/uv_ic_space.rs:uv_ic_space_addresses_are_non_negative_at_any_z0` (name overlap 0.64)
- `crates/kernel/tests/qa_TASK-M2-24.rs`
  - `qa_m224_cause_set_is_the_tables` MOVE `crates/kernel/tests/decode_totality.rs`
  - `qa_m224_every_pixel_labelled` MOVE `crates/kernel/tests/decode_totality.rs`
  - `qa_m224_identities_every_decode` DELETE? `crates/kernel/tests/decode_totality.rs:decode_identities_every_chart` (name overlap 0.75)
  - `qa_m224_eta_switch` MOVE `crates/kernel/tests/decode_totality.rs`
- `crates/kernel/tests/qa_TASK-M2-28.rs`
  - `qa_m228_spherical_whole_sphere` MOVE `crates/kernel/tests/shape_projection.rs`
  - `qa_m228_exp_cap_bijective` MOVE `crates/kernel/tests/shape_projection.rs`
  - `qa_m228_exp_count` MOVE `crates/kernel/tests/shape_projection.rs`
  - `qa_m228_antipode_once` MOVE `crates/kernel/tests/shape_projection.rs`
  - `qa_m228_hammer_equal_area` DELETE? `crates/kernel/tests/shape_projection.rs:shape_projection_hammer_equal_area` (name overlap 0.60)
- `crates/kernel/tests/qa_TASK-M2-30.rs`
  - `qa_f32_pi_images_toward_zero` MOVE `crates/kernel/tests/theta.rs`
  - `qa_f64_pi_images_nearest` MOVE `crates/kernel/tests/theta.rs`
  - `qa_bounded_links_closed_at_exact_bounds` MOVE `crates/kernel/tests/theta.rs`
  - `qa_bounded_links_reach_their_ends` MOVE `crates/kernel/tests/theta.rs`
- `crates/kernel/tests/qa_TASK-M2-35.rs`
  - `qa_m235_stage_entry_sweep` MOVE `crates/kernel/tests/decode_totality.rs`
  - `qa_m235_warp_off_grid` MOVE `crates/kernel/tests/decode_totality.rs`
  - `qa_m235_mixed_closed_edges` MOVE `crates/kernel/tests/decode_totality.rs`
- `crates/kernel/tests/qa_TASK-M2-36.rs`
  - `qa_tilt_mass_logits` DELETE? `crates/kernel/tests/chart_tilt.rs:tilt_mass_logits` (same name without qa prefix)
  - `qa_tilt_units` DELETE? `crates/kernel/tests/chart_tilt.rs:tilt_units` (same name without qa prefix)
  - `qa_tilted_extension` DELETE? `crates/kernel/tests/chart_tilt.rs:tilted_extension` (same name without qa prefix)
- `crates/kernel/tests/qa_TASK-M2-36_repeats.rs`
  - `qa_lattice_orbits` MOVE `crates/kernel/tests/dtau_mode.rs`
  - `qa_lattice_where_there_is_none` MOVE `crates/kernel/tests/dtau_mode.rs`
  - `qa_antipode_per_offset` MOVE `crates/kernel/tests/dtau_mode.rs`
- `crates/kernel/tests/qa_TASK-M2-37.rs`
  - `qa_energy_axes_warped_every_pixel` DELETE? `crates/kernel/tests/energy_axes.rs:energy_axes_warped_every_pixel` (same name without qa prefix)
  - `qa_energy_axes_warped_lone_lz_held_k` DELETE? `crates/kernel/tests/energy_axes.rs:energy_axes_warped_held_k` (name overlap 0.71)
  - `qa_energy_axes_warped_lone_e` DELETE? `crates/kernel/tests/energy_axes.rs:energy_axes_warped_lone_e` (same name without qa prefix)
  - `qa_energy_axes_warped_t_continues` DELETE? `crates/kernel/tests/energy_axes.rs:energy_axes_warped_t_continues` (same name without qa prefix)
  - `qa_energy_axes_warped_below_zero` MOVE `crates/kernel/tests/energy_axes.rs`
  - `qa_energy_axes_warped_mass_ratio` DELETE? `crates/kernel/tests/energy_axes.rs:energy_axes_warped_mass_ratio` (same name without qa prefix)
  - `qa_energy_axis_linear_option_corners` DELETE? `crates/kernel/tests/energy_axes.rs:energy_axis_linear_option_corners` (same name without qa prefix)
  - `qa_energy_axis_linear_option_shared` DELETE? `crates/kernel/tests/energy_axes.rs:energy_axis_linear_option_shared` (same name without qa prefix)
  - `qa_energy_axis_linear_option_count` DELETE? `crates/kernel/tests/energy_axes.rs:energy_axis_linear_option_count` (same name without qa prefix)
  - `qa_energy_axis_linear_option_ratio` DELETE? `crates/kernel/tests/energy_axes.rs:energy_axis_linear_option_ratio` (same name without qa prefix)
  - `qa_energy_warp_per_pixel_tilted` DELETE? `crates/kernel/tests/energy_axes.rs:energy_warp_per_pixel_tilted` (same name without qa prefix)
  - `qa_energy_warp_per_pixel_untilted` DELETE? `crates/kernel/tests/energy_axes.rs:energy_warp_per_pixel_untilted_bitwise` (name overlap 0.83)
  - `qa_pe_axis_refused` DELETE? `crates/kernel/tests/energy_axes.rs:pe_axis_refused` (same name without qa prefix)
  - `qa_physical_axis_warps_virial` DELETE? `crates/kernel/tests/energy_axes.rs:physical_axis_warps_virial` (same name without qa prefix)
  - `qa_physical_axis_warps_virial_linear` DELETE? `crates/kernel/tests/energy_axes.rs:physical_axis_warps_virial` (name overlap 0.80)
  - `qa_physical_axis_warps_mass_ratio` DELETE? `crates/kernel/tests/energy_axes.rs:physical_axis_warps_mass_ratio` (same name without qa prefix)
  - `qa_energy_axes_warped_mapped_is_own` MOVE `crates/kernel/tests/energy_axes.rs`
  - `qa_energy_axes_warped_held_lz_floored` DELETE? `crates/kernel/tests/energy_axes.rs:energy_axes_warped_held_lz_targets` (name overlap 0.71)
  - `qa_energy_axis_linear_option_held_lz` DELETE? `crates/kernel/tests/energy_axes.rs:energy_axis_linear_option_held_lz_blanks` (name overlap 0.86)
  - `qa_physical_axis_warps_virial_asked` DELETE? `crates/kernel/tests/energy_axes.rs:physical_axis_warps_virial` (name overlap 0.80)
- `crates/kernel/tests/qa_TASK-M2-37_any_ask.rs`
  - `qa_any_ask_offered` MOVE `crates/kernel/tests/stage_decode.rs`
  - `qa_any_ask_every_row` MOVE `crates/kernel/tests/stage_decode.rs`
  - `qa_any_ask_saturated_link` MOVE `crates/kernel/tests/stage_decode.rs`
- `crates/kernel/tests/qa_TASK-M2-37_band.rs`
  - `qa_energy_axes_warped_floor_exact_f32` DELETE? `crates/kernel/tests/energy_axes.rs:energy_axes_warped_floor_saturates_f32` (name overlap 0.71)
  - `qa_energy_axes_warped_floor_exact_f64` MOVE `crates/kernel/tests/f32_band_label.rs`
  - `qa_energy_axes_warped_floor_band` DELETE? `crates/kernel/tests/energy_axes.rs:energy_axes_warped_floor_rounding` (name overlap 0.67)
  - `qa_energy_axes_warped_floor_no_value` MOVE `crates/kernel/tests/f32_band_label.rs`
- `crates/kernel/tests/qa_TASK-M2-37_floor.rs`
  - `qa_energy_axes_warped_floor_bottom_row` DELETE? `crates/kernel/tests/energy_axes.rs:energy_axes_warped_bottom_row` (name overlap 0.83)
  - `qa_energy_axes_warped_floor_bottom_row_f32` DELETE? `crates/kernel/tests/energy_axes.rs:energy_axes_warped_bottom_row` (name overlap 0.71)
  - `qa_energy_axes_warped_floor_rigid` DELETE? `crates/kernel/tests/energy_axes.rs:energy_axes_warped_floor_rounding` (name overlap 0.67)
  - `qa_energy_axes_warped_floor_virial` DELETE? `crates/kernel/tests/energy_axes.rs:energy_axes_warped_floor_rounding` (name overlap 0.67)
  - `qa_energy_axes_warped_floor_past_edges` DELETE? `crates/kernel/tests/energy_axes.rs:energy_axes_warped_past_edges` (name overlap 0.83)
  - `qa_energy_axes_warped_floor_links` DELETE? `crates/kernel/tests/energy_axes.rs:energy_axes_warped_floor_rounding` (name overlap 0.67)
  - `qa_energy_warp_per_pixel_floor_tilted` DELETE? `crates/kernel/tests/energy_axes.rs:energy_warp_per_pixel_tilted` (name overlap 0.83)
  - `qa_energy_axis_linear_option_floor_by_value` DELETE? `crates/kernel/tests/energy_axes.rs:energy_axis_linear_option_mapped_value` (name overlap 0.62)
  - `qa_energy_axis_linear_option_floor_edge` MOVE `crates/kernel/tests/energy_axes.rs`
- `crates/kernel/tests/qa_TASK-M2-37_held.rs`
  - `qa_held_realised_implies_held` MOVE `crates/kernel/tests/warps_and_pair_maps.rs`
  - `qa_held_realised_each_mass` MOVE `crates/kernel/tests/warps_and_pair_maps.rs`
  - `qa_held_realised_not_over_refused` MOVE `crates/kernel/tests/warps_and_pair_maps.rs`
  - `qa_held_warped_every_pixel` MOVE `crates/kernel/tests/warps_and_pair_maps.rs`
  - `qa_held_linear_refuses` MOVE `crates/kernel/tests/warps_and_pair_maps.rs`
- `crates/kernel/tests/qa_TASK-M2-37_nan_mass.rs`
  - `qa_nan_mass_no_warped_chart` MOVE `crates/kernel/tests/warps_and_pair_maps.rs`
  - `qa_nan_mass_linear_rows_not_a_system` MOVE `crates/kernel/tests/warps_and_pair_maps.rs`
- `crates/kernel/tests/qa_TASK-M2-37_narrowed.rs`
  - `qa_narrowed_held_near_one` MOVE `crates/kernel/tests/shape_sphere.rs`
  - `qa_narrowed_decode_holds_narrowed_mass` MOVE `crates/kernel/tests/shape_sphere.rs`
  - `qa_narrowed_every_pixel` MOVE `crates/kernel/tests/shape_sphere.rs`
  - `qa_narrowed_decode_softmax` MOVE `crates/kernel/tests/shape_sphere.rs`
  - `qa_narrowed_decode_stick` MOVE `crates/kernel/tests/shape_sphere.rs`
  - `qa_searches_end` MOVE `crates/kernel/tests/shape_sphere.rs`
  - `qa_searches_end_on_nothing_realised` MOVE `crates/kernel/tests/shape_sphere.rs`
- `crates/kernel/tests/qa_TASK-M2-37_ratio_sign.rs`
  - `qa_ratio_not_positive_or_not_finite_is_not_realised` MOVE `crates/kernel/tests/place_routes.rs`
  - `qa_ratio_not_positive_is_no_pixel` MOVE `crates/kernel/tests/place_routes.rs`
- `crates/kernel/tests/qa_TASK-M2-37_seed.rs`
  - `qa_seed_offers_a_realised_range` MOVE `crates/kernel/tests/place_routes.rs`
  - `qa_seed_range_is_the_realised_part` MOVE `crates/kernel/tests/place_routes.rs`
  - `qa_seed_asked_end_at_zero` MOVE `crates/kernel/tests/place_routes.rs`
  - `qa_seed_asked_end_far_out` MOVE `crates/kernel/tests/place_routes.rs`
  - `qa_seed_every_pixel` MOVE `crates/kernel/tests/place_routes.rs`
- `crates/kernel/tests/qa_TASK-M2-37_stick_inverse.rs`
  - `qa_stick_inverse_is_the_table` MOVE `crates/kernel/tests/encode_core.rs`
  - `qa_stick_inverse_corners` MOVE `crates/kernel/tests/encode_core.rs`
  - `qa_stick_inverse_f32_trip` MOVE `crates/kernel/tests/encode_core.rs`
  - `qa_stick_flag_is_the_clamp` DELETE? `crates/kernel/tests/encode_core.rs:encode_core_stick_flag_is_the_clamp` (name overlap 0.71)
  - `qa_stick_flag_says_what_moved` MOVE `crates/kernel/tests/encode_core.rs`
  - `qa_stick_decode_dense` MOVE `crates/kernel/tests/encode_core.rs`
- `crates/kernel/tests/qa_TASK-M2-38.rs`
  - `qa_nav_stop_at_edge_to_the_bit` MOVE `crates/kernel/tests/nav_stop.rs`
  - `qa_nav_stop_at_edge_reports_layer` MOVE `crates/kernel/tests/nav_stop.rs`
  - `qa_nav_stop_at_edge_phi_fails` DELETE? `crates/kernel/tests/nav_stop.rs:nav_stop_at_edge_wrapped_phi` (name overlap 0.71)
  - `qa_nav_stop_at_edge_lock` DELETE? `crates/kernel/tests/nav_stop.rs:nav_stop_at_edge_lock` (same name without qa prefix)
  - `qa_nav_stop_at_edge_latent_nothing_stops` DELETE? `crates/kernel/tests/nav_stop.rs:nav_stop_at_edge_latent` (name overlap 0.71)
  - `qa_nav_stop_at_edge_tilt_passes` DELETE? `crates/kernel/tests/nav_stop.rs:nav_stop_at_edge_tilt_zoom` (name overlap 0.71)
  - `qa_nav_fuzz_never_leaves` DELETE? `crates/kernel/tests/nav_stop.rs:nav_fuzz_never_leaves` (same name without qa prefix)
  - `qa_nav_fuzz_never_leaves_grid` DELETE? `crates/kernel/tests/nav_stop.rs:nav_fuzz_never_leaves` (name overlap 0.80)
- `crates/kernel/tests/qa_TASK-M2-38_linear.rs`
  - `qa_nav_stop_at_edge_linear_centre_is_a_system` MOVE `crates/kernel/tests/nav_stop.rs`
- `crates/kernel/tests/qa_TASK-M2-38_phi.rs`
  - `qa_nav_stop_at_edge_phi_decodes_finite` DELETE? `crates/kernel/tests/nav_stop.rs:nav_stop_at_edge_wrapped_phi` (name overlap 0.62)
- `crates/kernel/tests/qa_TASK-M2-38_slice.rs`
  - `qa_nav_stop_at_edge_slice_held_is_system` MOVE `crates/kernel/tests/nav_stop.rs`
- `crates/kernel/tests/qa_TASK-M2-38_span.rs`
  - `qa_nav_stop_at_edge_span_past_f64_max` MOVE `crates/kernel/tests/nav_stop.rs`
- `crates/kernel/tests/qa_TASK-M2-38_system.rs`
  - `qa_nav_stop_at_edge_centre_is_a_system` MOVE `crates/kernel/tests/uv_ic_space.rs`
- `crates/kernel/tests/qa_TASK-M2-39.rs`
  - `qa_tip_sheet_named_tilts` MOVE `crates/kernel/tests/tip_sheet.rs`
  - `qa_tip_sheet_every_tilt` MOVE `crates/kernel/tests/tip_sheet.rs`
- `crates/kernel/tests/qa_TASK-M2-40.rs`
  - `qa_saved_same_target_composes` DELETE? `crates/kernel/tests/saved_chart.rs:saved_chart_same_target` (name overlap 0.60)
  - `qa_saved_sheet_same_target_composes` MOVE `crates/kernel/tests/saved_chart.rs`
  - `qa_saved_composition_is_a_rotation` MOVE `crates/kernel/tests/saved_chart.rs`
  - `qa_saved_rules_separate` MOVE `crates/kernel/tests/saved_chart.rs`
  - `qa_saved_second_target_block_form` MOVE `crates/kernel/tests/saved_chart.rs`
  - `qa_saved_two_new_targets_per_target` MOVE `crates/kernel/tests/saved_chart.rs`
  - `qa_saved_curved_reopens_bitwise` DELETE? `crates/kernel/tests/saved_chart.rs:saved_chart_curved_reopens_bitwise` (name overlap 0.80)
  - `qa_saved_curved_refuses_other_parent` MOVE `crates/kernel/tests/saved_chart.rs`
  - `qa_saved_latent_reopens_bitwise` DELETE? `crates/kernel/tests/saved_chart.rs:saved_chart_latent_reopens_bitwise` (name overlap 0.80)
  - `qa_saved_latent_is_not_curved` MOVE `crates/kernel/tests/saved_chart.rs`
- `crates/kernel/tests/qa_TASK-M2-43.rs`
  - `shape_sphere_signed_decode_qa` DELETE? `crates/kernel/tests/shape_sphere.rs:shape_sphere_signed_decode` (name overlap 1.00)
  - `shape_sphere_mirror_test_qa` DELETE? `crates/kernel/tests/shape_sphere.rs:shape_sphere_mirror_test` (name overlap 1.00)
  - `encode_shape_sphere_signed_qa` DELETE? `crates/kernel/tests/encode_by_kind.rs:encode_shape_sphere_signed` (name overlap 1.00)
  - `t2_per_chart_shape_sphere_qa` DELETE? `crates/kernel/tests/roundtrip.rs:t2_per_chart` (name overlap 0.60)
- `crates/kernel/tests/qa_TASK-M2-47.rs`
  - `qa_m247_skip_on_canonical_decodes` MOVE `crates/kernel/tests/crossing.rs`
  - `qa_m247_tau_edge` MOVE `crates/kernel/tests/crossing.rs`
  - `qa_m247_range` MOVE `crates/kernel/tests/crossing.rs`
  - `qa_m247_coincident` MOVE `crates/kernel/tests/crossing.rs`
  - `qa_m247_subnormal_differences` MOVE `crates/kernel/tests/crossing.rs`
- `crates/kernel/tests/qa_TASK-M2-48.rs`
  - `qa_m48_strict_eps` MOVE `crates/kernel/tests/energy_norm.rs`
  - `qa_m48_sum_gaps` MOVE `crates/kernel/tests/energy_norm.rs`
  - `qa_m48_crossings_fused_flips` MOVE `crates/kernel/tests/energy_norm.rs`
  - `qa_m48_flush_keeps_tag` MOVE `crates/kernel/tests/energy_norm.rs`
- `crates/kernel/tests/qa_TASK-M2-49.rs`
  - `qa_m249_repro_under_the_workspace_config` MOVE `crates/kernel/tests/rho_angle_config.rs`
  - `qa_m249_this_build_is_not_miscompiled` MOVE `crates/kernel/tests/rho_angle_config.rs`
- `crates/kernel/tests/qa_TASK-M2-52.rs`
  - `qa_tilt_every_chart_hidden_set` DELETE? `crates/kernel/tests/chart_tilt.rs:tilt_every_chart_targets_hidden` (name overlap 0.67)
  - `qa_tilt_every_chart_held_lz` DELETE? `crates/kernel/tests/chart_tilt.rs:tilt_every_chart_construction_held` (name overlap 0.67)
  - `qa_tilt_every_chart_held_lz_linear` MOVE `crates/kernel/tests/chart_tilt.rs`
  - `qa_tilt_every_chart_bottom_row` DELETE? `crates/kernel/tests/chart_tilt.rs:tilt_every_chart_construction_bottom_row` (name overlap 0.83)
  - `qa_tilt_every_chart_held_k` DELETE? `crates/kernel/tests/chart_tilt.rs:tilt_every_chart_construction_held` (name overlap 0.67)
  - `qa_tilt_every_chart_held_k_warped` DELETE? `crates/kernel/tests/chart_tilt.rs:tilt_every_chart_construction_warped_k` (name overlap 0.71)
  - `qa_tilt_every_chart_nu0` DELETE? `crates/kernel/tests/chart_tilt.rs:tilt_every_chart_entries` (name overlap 0.60)
  - `qa_tilt_every_chart_rest_start` MOVE `crates/kernel/tests/chart_tilt.rs`
  - `qa_slice_every_chart_construction_edge` DELETE? `crates/kernel/tests/chart_tilt.rs:slice_every_chart` (name overlap 0.60)
  - `qa_slice_every_chart_construction` DELETE? `crates/kernel/tests/chart_tilt.rs:slice_every_chart` (name overlap 0.75)
  - `qa_tilt_every_chart_shifted_energy_bound` MOVE `crates/kernel/tests/chart_tilt.rs`
  - `qa_no_construction_finite_2k` MOVE `crates/kernel/tests/chart_tilt.rs`
  - `qa_decode_no_finite_2k` MOVE `crates/kernel/tests/chart_tilt.rs`
  - `qa_refusal_at_chart_precision` MOVE `crates/kernel/tests/chart_tilt.rs`
  - `qa_refusal_at_chart_precision_target` MOVE `crates/kernel/tests/chart_tilt.rs`
  - `qa_refusal_at_chart_precision_view` MOVE `crates/kernel/tests/chart_tilt.rs`
  - `qa_refusal_at_placed_domain_end` MOVE `crates/kernel/tests/chart_tilt.rs`
  - `qa_view_check_reads_own_parameters` MOVE `crates/kernel/tests/chart_tilt.rs`
  - `qa_construction_check_free_of_parameters` MOVE `crates/kernel/tests/chart_tilt.rs`
  - `qa_weight_reads_refusals_only` MOVE `crates/kernel/tests/chart_tilt.rs`
- `crates/kernel/tests/qa_TASK-M2-53.rs`
  - `qa_exponential_sinc_f32_bound` DELETE? `crates/kernel/tests/exponential_sinc.rs:exponential_sinc_f32_within_the_bound` (name overlap 0.67)
  - `qa_exponential_sinc_series_coefficients` MOVE `crates/kernel/tests/exponential_sinc.rs`
  - `qa_exponential_sinc_reads_no_sin_below_the_cut` MOVE `crates/kernel/tests/exponential_sinc.rs`
  - `qa_exponential_sinc_on_a_conforming_backend` MOVE `crates/kernel/tests/exponential_sinc.rs`
  - `qa_exponential_sinc_f64_is_the_old_line` MOVE `crates/kernel/tests/exponential_sinc.rs`
  - `qa_exponential_sinc_f32_point` DELETE? `crates/kernel/tests/exponential_sinc.rs:exponential_sinc_f32_exhaustive` (name overlap 0.60)
- `crates/kernel/tests/qa_TASK-M2-56.rs`
  - `qa_skewed_r895_pixel` MOVE `crates/kernel/tests/saved_chart_wide.rs`
  - `qa_skewed_composes_r_r_prime` MOVE `crates/kernel/tests/saved_chart_wide.rs`
  - `qa_skewed_edge_own_sign` MOVE `crates/kernel/tests/saved_chart_wide.rs`
  - `qa_skewed_corner_refused` MOVE `crates/kernel/tests/saved_chart_wide.rs`
  - `qa_skewed_zero_is_saved_view` MOVE `crates/kernel/tests/saved_chart_wide.rs`
  - `qa_skewed_controls_separate` MOVE `crates/kernel/tests/saved_chart_wide.rs`
- `crates/kernel/tests/qa_TASK-M2-93.rs`
  - `qa_m293_seed_selection_in_force` MOVE `crates/kernel/tests/seed.rs`
  - `qa_m293_seed_selection_unreachable` DELETE? `crates/kernel/tests/seed.rs:seed_selection_unreachable` (name overlap 1.00)
  - `qa_m293_legacy_largest` MOVE `crates/kernel/tests/seed.rs`
  - `qa_m293_legacy_tie` MOVE `crates/kernel/tests/seed.rs`
  - `qa_m293_legacy_fallback` MOVE `crates/kernel/tests/seed.rs`
  - `qa_m293_legacy_threshold` MOVE `crates/kernel/tests/seed.rs`
  - `qa_m293_seed_conversion_every_chart` MOVE `crates/kernel/tests/seed.rs`
  - `qa_m293_seed_conversion_seam` DELETE? `crates/kernel/tests/seed.rs:seed_conversion_seam` (name overlap 1.00)
  - `qa_m293_seed_conversion_lagrange` DELETE? `crates/kernel/tests/seed.rs:seed_conversion_lagrange` (name overlap 1.00)
- `crates/kernel/tests/qa_TASK-M2-93_zero.rs`
  - `qa_m293_zero_inertia_degenerate` MOVE `crates/kernel/tests/invariant_sheet_state.rs`
- `crates/kernel/tests/qa_TASK-M3-01.rs`
  - `qa_force_hand_state` MOVE `crates/kernel/tests/physics.rs`
  - `qa_force_hand_state_cube` MOVE `crates/kernel/tests/physics.rs`
  - `qa_force_hand_state_total_zero` MOVE `crates/kernel/tests/physics.rs`
  - `qa_force_hand_state_every_labelling` MOVE `crates/kernel/tests/physics.rs`
  - `qa_pair_map_r22` MOVE `crates/kernel/tests/physics.rs`
  - `qa_pair_map_closest_id` MOVE `crates/kernel/tests/physics.rs`
  - `qa_energy_hand_state` MOVE `crates/kernel/tests/physics.rs`
  - `qa_formulas_fuzzed` MOVE `crates/kernel/tests/physics.rs`
  - `qa_golden_ic_at_each_precision` MOVE `crates/kernel/tests/physics.rs`
  - `qa_real_f32_f64_only` MOVE `crates/kernel/tests/physics.rs`
  - `qa_one_distance_computation` MOVE `crates/kernel/tests/physics.rs`
  - `qa_energy_reads_the_geometry` MOVE `crates/kernel/tests/physics.rs`
  - `qa_kernel_no_std` MOVE `crates/kernel/tests/physics.rs`
- `crates/kernel/tests/qa_TASK-M3-02.rs`
  - `qa_occupant_profiles_equal_part_2` MOVE `crates/kernel/tests/occupant.rs`
  - `qa_occupant_euler_debug_only` DELETE? `crates/kernel/tests/occupant.rs:occupant_profiles_euler_debug_only` (name overlap 0.80)
  - `qa_capability_profile_readers` DELETE? `crates/kernel/tests/occupant.rs:capability_profile_readers` (same name without qa prefix)
  - `qa_occupant_coefficients_yoshida4` DELETE? `crates/kernel/tests/occupant.rs:occupant_coefficients_yoshida4` (same name without qa prefix)
  - `qa_occupant_coefficients_yoshida6` DELETE? `crates/kernel/tests/occupant.rs:occupant_coefficients_yoshida6` (same name without qa prefix)
  - `qa_yoshida6_published` DELETE? `crates/kernel/tests/occupant.rs:yoshida6_published` (same name without qa prefix)
  - `qa_yoshida_order_conditions` DELETE? `crates/kernel/tests/occupant.rs:yoshida_order_conditions_yoshida4_shipped` (name overlap 0.60)
  - `qa_yoshida_convergence_order` DELETE? `crates/kernel/tests/occupant.rs:yoshida_convergence_order_yoshida4` (name overlap 0.75)
  - `qa_step_reversibility_controls_per_dt` MOVE `crates/kernel/tests/occupant.rs`
  - `qa_step_reversibility_per_dt` MOVE `crates/kernel/tests/occupant.rs`
  - `qa_step_reversibility_upper_edge` DELETE? `crates/kernel/tests/occupant.rs:step_reversibility_upper_edge` (same name without qa prefix)
  - `qa_step_tau_positions_are_the_steps` MOVE `crates/kernel/tests/occupant.rs`
- `crates/kernel/tests/qa_TASK-M3-03.rs`
  - `qa_nsub_table_host_correctly_rounded` DELETE? `crates/kernel/tests/nsub.rs:nsub_table_host` (name overlap 0.60)
  - `qa_nsub_table_host_drawn_sim_keys` MOVE `crates/kernel/tests/nsub.rs`
  - `qa_nsub_table_host_refusals` DELETE? `crates/kernel/tests/nsub.rs:nsub_table_host_refusals` (same name without qa prefix)
  - `qa_nsub_default_table_bitwise` DELETE? `crates/kernel/tests/nsub.rs:nsub_default_table_bitwise` (same name without qa prefix)
  - `qa_nsub_bucket_matches_the_exact_specification` MOVE `crates/kernel/tests/nsub.rs`
  - `qa_nsub_bucket_two_legs_no_fork` MOVE `crates/kernel/tests/nsub.rs`
  - `qa_nsub_bucket_floor_pairs_match_the_specification` MOVE `crates/kernel/tests/nsub.rs`
  - `qa_nsub_table_max_bounds` MOVE `crates/kernel/tests/nsub.rs`
  - `qa_nsub_live_readout` DELETE? `crates/kernel/tests/nsub.rs:nsub_live_readout` (same name without qa prefix)
  - `qa_saturated_sticky` DELETE? `crates/kernel/tests/nsub.rs:saturated_sticky` (same name without qa prefix)
  - `qa_total_substeps_proxy` DELETE? `crates/kernel/tests/nsub.rs:total_substeps_proxy` (same name without qa prefix)
- `crates/kernel/tests/qa_TASK-M3-04.rs`
  - `qa_same_spec_twice` DELETE? `crates/kernel/tests/wrapper.rs:same_spec_twice` (same name without qa prefix)
  - `qa_wrapper_is_contract_loop` MOVE `crates/kernel/tests/wrapper.rs`
  - `qa_seam4_trace_shared` MOVE `crates/kernel/tests/wrapper.rs`
  - `qa_cadence_once_per_step` MOVE `crates/kernel/tests/wrapper.rs`
  - `qa_horizon_integer_count` MOVE `crates/kernel/tests/wrapper.rs`
  - `qa_advance_is_nsub_steps` DELETE? `crates/kernel/tests/wrapper.rs:advance_equals_nsub_steps` (name overlap 0.60)
  - `qa_steppers_do_not_own_time` MOVE `crates/kernel/tests/wrapper.rs`
  - `qa_seam3_charts_same_kernel` MOVE `crates/kernel/tests/wrapper.rs`
  - `qa_visit_order_free` MOVE `crates/kernel/tests/wrapper.rs`
- `crates/kernel/tests/qa_TASK-M3-05.rs`
  - `qa_com_projection_worked` MOVE `crates/kernel/tests/monitor.rs`
  - `qa_com_projection_velocity_worked` DELETE? `crates/kernel/tests/monitor.rs:com_projection_velocity_form` (name overlap 0.60)
  - `qa_com_projection_every_step` MOVE `crates/kernel/tests/monitor.rs`
  - `qa_projection_restores_nothing` MOVE `crates/kernel/tests/monitor.rs`
  - `qa_invariant_monitor_references_by_hand` MOVE `crates/kernel/tests/monitor.rs`
  - `qa_invariant_monitor_is_post_projection` MOVE `crates/kernel/tests/monitor.rs`
  - `qa_invariant_monitor_signed_final_unsigned_max` MOVE `crates/kernel/tests/monitor.rs`
  - `qa_invariant_monitor_relative_floors` DELETE? `crates/kernel/tests/monitor.rs:invariant_monitor_relative_forms` (name overlap 0.60)
  - `qa_drift_suspect_read_time_energy_is_relative` MOVE `crates/kernel/tests/monitor.rs`
  - `qa_drift_suspect_read_time_lz_is_absolute` MOVE `crates/kernel/tests/monitor.rs`
  - `qa_drift_suspect_read_time_reads_only_the_latches` MOVE `crates/kernel/tests/monitor.rs`
  - `qa_drift_suspect_euler_on_bound_states` MOVE `crates/kernel/tests/monitor.rs`
- `crates/kernel/tests/qa_TASK-M3-07.rs`
  - `qa_m307_dt_max_edges` MOVE `crates/kernel/tests/regularisation.rs`
  - `qa_m307_dt_max_property_f64` MOVE `crates/kernel/tests/regularisation.rs`
  - `qa_m307_dt_max_property_f32` MOVE `crates/kernel/tests/regularisation.rs`
  - `qa_m307_no_usable_step_reads_apart_from_zero` MOVE `crates/kernel/tests/regularisation.rs`
  - `qa_m307_overflow_2_209e128` MOVE `crates/kernel/tests/regularisation.rs`
  - `qa_m307_pair_table_part_2b` MOVE `crates/kernel/tests/regularisation.rs`
  - `qa_m307_cell_follows_time_transformation` MOVE `crates/kernel/tests/regularisation.rs`
  - `qa_m307_owns_time_mapping` DELETE? `crates/kernel/tests/regularisation.rs:owns_time_mapping_composed` (name overlap 0.75)
  - `qa_m307_none_is_the_stepper` MOVE `crates/kernel/tests/regularisation.rs`
- `crates/kernel/tests/qa_TASK-M3-08.rs`
  - `qa_m308_round_trip` DELETE? `crates/kernel/tests/az.rs:az_round_trip` (name overlap 0.67)
  - `qa_m308_energy_off_registration` MOVE `crates/kernel/tests/heggie_system.rs`
  - `qa_m308_gamma_anchor` MOVE `crates/kernel/tests/heggie_system.rs`
  - `qa_m308_rates_fd` DELETE? `crates/kernel/tests/logh.rs:logh_rates_fd` (name overlap 0.67)
  - `qa_m308_dt_dtau` MOVE `crates/kernel/tests/heggie_system.rs`
  - `qa_m308_floors` MOVE `crates/kernel/tests/heggie_system.rs`
  - `qa_m308_reversal` MOVE `crates/kernel/tests/heggie_system.rs`
  - `qa_m308_flow_sums` MOVE `crates/kernel/tests/heggie_system.rs`
  - `qa_m308_default_eq22` MOVE `crates/kernel/tests/heggie_system.rs`
  - `qa_m308_az_energy_reported` DELETE? `crates/kernel/tests/heggie_system.rs:az_energy_reported` (name overlap 1.00)
- `crates/kernel/tests/qa_TASK-M3-09.rs`
  - `qa_t0_inside_r_coll` MOVE `crates/kernel/tests/collision.rs`
  - `qa_t0_no_escape` MOVE `crates/kernel/tests/collision.rs`
  - `qa_t0_decode_failed_decoder_only` MOVE `crates/kernel/tests/collision.rs`
  - `qa_collision_count_before_classify` MOVE `crates/kernel/tests/collision.rs`
  - `qa_collision_two_pairs_one_step` DELETE? `crates/kernel/tests/collision.rs:collision_detector_two_pairs_in_one_step` (name overlap 0.71)
  - `qa_collision_head_on_march` DELETE? `crates/kernel/tests/collision.rs:collision_detector_head_on` (name overlap 0.60)
  - `qa_collision_shared_d2` MOVE `crates/kernel/tests/collision.rs`
  - `qa_collision_t0_lookup_each_pair` DELETE? `crates/kernel/tests/collision.rs:collision_t0_lookup` (name overlap 0.60)
  - `qa_dmin_pair_latch` DELETE? `crates/kernel/tests/collision.rs:dmin_pair_latch` (same name without qa prefix)
  - `qa_dmin_pair_initial` MOVE `crates/kernel/tests/collision.rs`
  - `qa_t0_inside_tiny_r_coll` MOVE `crates/kernel/tests/collision.rs`
  - `qa_t0_inside_huge_r_coll` MOVE `crates/kernel/tests/collision.rs`
- `crates/kernel/tests/qa_TASK-M3-10.rs`
  - `qa_layout_read_with_unpack2x16float` MOVE `crates/kernel/tests/latch.rs`
  - `qa_clamp_fuzz_any_bits` MOVE `crates/kernel/tests/latch.rs`
  - `qa_failed_run_packs_failed_state_values` MOVE `crates/kernel/tests/latch.rs`
  - `qa_reload_persist_is_exact` MOVE `crates/kernel/tests/latch.rs`
  - `qa_latches_monotone_across_persists` MOVE `crates/kernel/tests/latch.rs`
- `crates/kernel/tests/qa_TASK-M3-11.rs`
  - `qa_m311_shape_reference_has_section_3_7_landmarks` MOVE `crates/kernel/tests/readout.rs`
  - `qa_m311_shape_identities_f64` DELETE? `crates/kernel/tests/shape_live.rs:shape_identities` (name overlap 0.67)
  - `qa_m311_shape_identities_f32` DELETE? `crates/kernel/tests/shape_live.rs:shape_identities` (name overlap 0.67)
  - `qa_m311_shape_inspector_agreement` MOVE `crates/kernel/tests/readout.rs`
  - `qa_m311_shape_takes_no_momenta` MOVE `crates/kernel/tests/readout.rs`
  - `qa_m311_theta_ref_code` DELETE? `crates/kernel/tests/readout.rs:theta_ref_code` (name overlap 1.00)
  - `qa_m311_theta_ref_code_never_sentinel` DELETE? `crates/kernel/tests/readout.rs:theta_ref_code` (name overlap 0.60)
  - `qa_m311_theta_hold_lifecycle` MOVE `crates/kernel/tests/readout.rs`
  - `qa_m311_theta_hold_exact_pi` DELETE? `crates/kernel/tests/theta.rs:theta_unwrap_exact_pi` (name overlap 0.60)
  - `qa_m311_theta_hold_disc_test` DELETE? `crates/kernel/tests/readout.rs:theta_hold_disc_test` (name overlap 1.00)
  - `qa_m311_theta_hold_march` MOVE `crates/kernel/tests/readout.rs`
  - `qa_m311_theta_resume_split` DELETE? `crates/kernel/tests/readout.rs:theta_resume_split` (name overlap 1.00)
  - `qa_m311_closure_registers_eight` DELETE? `crates/kernel/tests/readout.rs:closure_registers` (name overlap 0.67)
  - `qa_m311_closure_departure_synthetic` DELETE? `crates/kernel/tests/readout.rs:closure_departure` (name overlap 0.67)
  - `qa_m311_departed_is_bit_15` MOVE `crates/kernel/tests/readout.rs`
  - `qa_m311_theta_unwrap_real_orbit` DELETE? `crates/kernel/tests/readout.rs:theta_unwrap_real_orbit` (name overlap 1.00)
  - `qa_m311_theta_unwrap_mirror_retrograde` MOVE `crates/kernel/tests/readout.rs`
  - `qa_m311_theta_unwrap_mirror_theta` MOVE `crates/kernel/tests/readout.rs`
  - `qa_m311_theta_unwrap_mirror_lz` MOVE `crates/kernel/tests/readout.rs`
- `crates/kernel/tests/qa_TASK-M3-13.rs`
  - `qa_m3_13_welford_slope_matches_least_squares` DELETE? `crates/kernel/tests/welford.rs:welford_slope_matches_least_squares` (same name without qa prefix)
  - `qa_m3_13_welford_slope_nan_below_two` DELETE? `crates/kernel/tests/welford.rs:welford_slope_sentinel_below_two` (name overlap 0.67)
  - `qa_m3_13_welford_slope_no_shared_global` DELETE? `crates/kernel/tests/welford.rs:welford_slope_no_shared_global` (same name without qa prefix)
  - `qa_m3_13_time_moments_closed_form` MOVE `crates/kernel/tests/welford.rs`
  - `qa_m3_13_y_landmarks` MOVE `crates/kernel/tests/welford.rs`
  - `qa_m3_13_wrapper_mean_y_in_declared_range` MOVE `crates/kernel/tests/welford.rs`
- `crates/kernel/tests/qa_TASK-M3-14.rs`
  - `qa_m314_sample_untouched` MOVE `crates/kernel/tests/benettin.rs`
  - `qa_m314_pool_reads_sample` MOVE `crates/kernel/tests/benettin.rs`
  - `qa_m314_shadow_own_com` MOVE `crates/kernel/tests/benettin.rs`
  - `qa_m314_shadow_own_monitor` MOVE `crates/kernel/tests/benettin.rs`
  - `qa_m314_renormalise` MOVE `crates/kernel/tests/benettin.rs`
  - `qa_m314_renorm_cadence` MOVE `crates/kernel/tests/benettin.rs`
  - `qa_m314_completed_renorms` MOVE `crates/kernel/tests/benettin.rs`
  - `qa_m314_ftle_read_known` MOVE `crates/kernel/tests/benettin.rs`
  - `qa_m314_not_biased_low` MOVE `crates/kernel/tests/benettin.rs`
  - `qa_m314_dd10_invariance` MOVE `crates/kernel/tests/benettin.rs`
  - `qa_m314_kepler_vs_burrau` MOVE `crates/kernel/tests/benettin.rs`
  - `qa_m314_delta0_direction` DELETE? `crates/kernel/tests/benettin.rs:delta0_direction` (name overlap 1.00)
  - `qa_m314_lagrange_exponent` MOVE `crates/kernel/tests/benettin.rs`
  - `qa_m314_forms_one_map` MOVE `crates/kernel/tests/benettin.rs`
- `crates/kernel/tests/qa_TASK-M3-14_r972.rs`
  - `qa_m314_shadow_own_projection_shadow_only_collision` DELETE? `crates/kernel/tests/benettin.rs:shadow_own_projection` (name overlap 0.60)
  - `qa_m314_shadow_own_projection_coincident_shadow` DELETE? `crates/kernel/tests/benettin.rs:shadow_own_projection` (name overlap 0.75)
  - `qa_m314_shadow_own_projection_aggregate_drops` DELETE? `crates/kernel/tests/benettin.rs:shadow_own_projection` (name overlap 0.60)
- `crates/kernel/tests/qa_TASK-M3-15.rs`
  - `qa_m315_binding_same_index` MOVE `crates/kernel/tests/word_buffer.rs`
  - `qa_m315_write_count_equals_crossings` MOVE `crates/kernel/tests/word_buffer.rs`
  - `qa_m315_write_count_one_store_per_crossing` MOVE `crates/kernel/tests/word_buffer.rs`
  - `qa_m315_binding_is_its_own` MOVE `crates/kernel/tests/word_buffer.rs`
  - `qa_m315_last_symbol_mirrors_prev` MOVE `crates/kernel/tests/word_buffer.rs`
  - `qa_m315_last_symbol_keeps_other_bits` DELETE? `crates/kernel/tests/word_buffer.rs:last_symbol_mirror_set_keeps_other_bits` (name overlap 0.71)
  - `qa_m315_packing_closed_form` MOVE `crates/kernel/tests/word_buffer.rs`
  - `qa_m315_packing_mul3_add` MOVE `crates/kernel/tests/word_buffer.rs`
  - `qa_m315_vs_reference_streams` MOVE `crates/kernel/tests/word_buffer.rs`
  - `qa_m315_vs_reference_small_w_77` MOVE `crates/kernel/tests/word_buffer.rs`
  - `qa_m315_vs_reference_pr_reducer` DELETE? `crates/kernel/tests/word_buffer.rs:word_vs_reference_reducer` (name overlap 0.60)
  - `qa_m315_truncation_sentinel` DELETE? `crates/kernel/tests/word_buffer.rs:word_truncation_sentinel` (name overlap 0.67)
- `crates/kernel/tests/qa_TASK-M3-16.rs`
  - `qa_m316_tau_against_the_formula` MOVE `crates/kernel/tests/crossing.rs`
  - `qa_m316_tau_is_chronological` MOVE `crates/kernel/tests/crossing.rs`
  - `qa_m316_tie_tolerance_is_the_working_precision` MOVE `crates/kernel/tests/crossing.rs`
  - `qa_m316_half_open_literal` MOVE `crates/kernel/tests/crossing.rs`
  - `qa_m316_double_crossing_reaches_the_word` MOVE `crates/kernel/tests/crossing.rs`
  - `qa_m316_syzygy_known_answers` MOVE `crates/kernel/tests/crossing.rs`
  - `qa_m316_cuts_invariances` MOVE `crates/kernel/tests/crossing.rs`
  - `qa_m316_march_reversed_reads_the_inverse` MOVE `crates/kernel/tests/crossing.rs`
  - `qa_m316_prl_fixture_against_appendix_c` MOVE `crates/kernel/tests/crossing.rs`
- `crates/kernel/tests/qa_TASK-M3-16_march.rs`
  - `qa_m316_rotations_inside_a_macro_step` MOVE `crates/kernel/tests/last_symbol_gate.rs`
  - `qa_m316_word_leaves_the_run_alone` MOVE `crates/kernel/tests/last_symbol_gate.rs`
  - `qa_m316_march_truncates` MOVE `crates/kernel/tests/last_symbol_gate.rs`
  - `qa_m316_march_reads_the_published_class` MOVE `crates/kernel/tests/last_symbol_gate.rs`
- `crates/kernel/tests/qa_TASK-M3-68.rs`
  - `qa_m368_lc_inverse_any_orientation` MOVE `crates/kernel/tests/az.rs`
  - `qa_m368_unstable_form_loses` MOVE `crates/kernel/tests/az.rs`
  - `qa_m368_reference_body` MOVE `crates/kernel/tests/az.rs`
  - `qa_m368_registration` MOVE `crates/kernel/tests/az.rs`
  - `qa_m368_equations_of_motion` MOVE `crates/kernel/tests/az.rs`
  - `qa_m368_step_control` MOVE `crates/kernel/tests/az.rs`
  - `qa_m368_doubly_degenerate` MOVE `crates/kernel/tests/az.rs`
  - `qa_m368_tau_schedule_bound` DELETE? `crates/kernel/tests/az.rs:tau_schedule_bound` (name overlap 1.00)
  - `qa_m368_boundary_by_products` MOVE `crates/kernel/tests/az.rs`
  - `qa_m368_advance_lands_on_the_grid` MOVE `crates/kernel/tests/az.rs`
  - `qa_m368_slot_profile` MOVE `crates/kernel/tests/az.rs`
  - `qa_m368_clamp_off_reads_no_tolerance` MOVE `crates/kernel/tests/az.rs`
  - `qa_m368_whole_is_clamped` MOVE `crates/kernel/tests/az.rs`
- `crates/kernel/tests/qa_TASK-M3-68_landing.rs`
  - `qa_m368_done_on_each_landing` DELETE? `crates/kernel/tests/az.rs:az_done_on_landing` (name overlap 0.60)
- `crates/kernel/tests/qa_TASK-M3-68_seam.rs`
  - `qa_m368_seam_non_finite_latches` MOVE `crates/kernel/tests/sync_quantum.rs`
  - `qa_m368_seam_exhausted_latches` MOVE `crates/kernel/tests/sync_quantum.rs`
  - `qa_m368_seam_failed_over_collision` MOVE `crates/kernel/tests/sync_quantum.rs`
  - `qa_m368_sync_grid_routes` MOVE `crates/kernel/tests/sync_quantum.rs`
  - `qa_m368_sync_grid_routes_differ` MOVE `crates/kernel/tests/sync_quantum.rs`
  - `qa_m368_none_bitwise_every_stepper` MOVE `crates/kernel/tests/sync_quantum.rs`
- `crates/kernel/tests/qa_TASK-M3-68_target.rs`
  - `qa_m368_terminal_on_target_landing` MOVE `crates/kernel/tests/hold_lz.rs`
- `crates/kernel/tests/qa_TASK-M3-71.rs`
  - `qa_floor_is_each_pairs_f32_spacing` MOVE `crates/kernel/tests/collision_floor.rs`
  - `qa_record_is_the_largest_near_firing_and_d_min_state_floor` MOVE `crates/kernel/tests/collision_floor.rs`
  - `qa_bringup_writes_the_record_and_the_register_as_zero` MOVE `crates/kernel/tests/collision_floor.rs`
- `crates/kernel/tests/qa_TASK-M3-72.rs`
  - `qa_m372_start_exact` MOVE `crates/kernel/tests/tanh_sat.rs`
  - `qa_m372_shadow_own_com` MOVE `crates/kernel/tests/tanh_sat.rs`
  - `qa_m372_own_com_reads_every_position_axis` MOVE `crates/kernel/tests/tanh_sat.rs`
  - `qa_m372_own_com_reads_every_momentum_axis` MOVE `crates/kernel/tests/tanh_sat.rs`
  - `qa_m372_detector_watches_shadow` MOVE `crates/kernel/tests/tanh_sat.rs`
  - `qa_m372_displacement_is_chosen` MOVE `crates/kernel/tests/tanh_sat.rs`
- `crates/kernel/tests/qa_TASK-M3-72_floor.rs`
  - `qa_m372_a1_floor` MOVE `crates/kernel/tests/virial_floor.rs`
  - `qa_m372_a2_below_floor` MOVE `crates/kernel/tests/virial_floor.rs`
- `crates/kernel/tests/qa_TASK-M3-74.rs`
  - `qa_m374_same_time_bitwise` MOVE `crates/kernel/tests/displacement_shadow.rs`
  - `qa_m374_same_time_order` MOVE `crates/kernel/tests/displacement_shadow.rs`
- `crates/kernel/tests/qa_TASK-M3-76.rs`
  - `qa_az_landing_state_with_clock_fuzzed` DELETE? `crates/kernel/tests/az.rs:az_landing_state_with_clock` (name overlap 0.83)
  - `qa_az_landing_state_with_clock_truth` DELETE? `crates/kernel/tests/az.rs:az_landing_state_with_clock` (name overlap 0.83)
  - `qa_az_r3_floor_tiny` DELETE? `crates/kernel/tests/az.rs:az_r3_floor_tiny` (same name without qa prefix)
- `crates/kernel/tests/qa_TASK-M3-77.rs`
  - `qa_m377_landing` MOVE `crates/kernel/tests/heggie.rs`
  - `qa_m377_clamp_off` MOVE `crates/kernel/tests/heggie.rs`
  - `qa_m377_registered_once` MOVE `crates/kernel/tests/heggie.rs`
  - `qa_m377_dt_dtau` MOVE `crates/kernel/tests/heggie.rs`
  - `qa_m377_predictive` MOVE `crates/kernel/tests/heggie.rs`
  - `qa_m377_step_size` MOVE `crates/kernel/tests/heggie.rs`
  - `qa_m377_signals_counted` MOVE `crates/kernel/tests/heggie.rs`
  - `qa_m377_budget` MOVE `crates/kernel/tests/heggie.rs`
  - `qa_m377_non_finite` MOVE `crates/kernel/tests/heggie.rs`
- `crates/kernel/tests/qa_TASK-M4-27_feasibility.rs`
  - `qa_branch_read_feasibility_is_the_decodes_decision` MOVE `crates/kernel/tests/place_routes.rs`
- `crates/kernel/tests/qa_TASK-M4-27_flags.rs`
  - `qa_branch_read_feasibility_flags_keep_their_bits` MOVE `crates/kernel/tests/real_pinned_bits.rs`

#### engine: 53 qa files, 31606 lines, 94 delete candidates, 274 to move

| qa file | tests | lines | controls | delete? | move | target (behaviour-named) | foreign controls |
|---|---:|---:|---:|---:|---:|---|---|
| `crates/engine/tests/qa_TASK-M0-16.rs` | 1 | 77 | 1 | 0 | 1 | `crates/engine/src/telemetry/tests/session_header_fast_math.rs` |  |
| `crates/engine/tests/qa_TASK-M0-17.rs` | 25 | 2366 | 25 | 1 | 24 | `crates/engine/src/contract/tests/profile_v1.rs` |  |
| `crates/engine/tests/qa_TASK-M0-18.rs` | 11 | 829 | 11 | 3 | 8 | `crates/engine/src/contract/tests/canonical.rs` |  |
| `crates/engine/tests/qa_TASK-M0-19.rs` | 10 | 579 | 11 | 1 | 9 | `crates/engine/src/telemetry/tests/session_header.rs` | qa_m019_f64_rate_unavailable_and_headless_display_null_display |
| `crates/engine/tests/qa_TASK-M0-44.rs` | 8 | 315 | 8 | 7 | 1 | `crates/engine/src/telemetry/tests/session_header_fast_math.rs` |  |
| `crates/engine/tests/qa_TASK-M0-47_stream.rs` | 6 | 475 | 6 | 0 | 6 | `crates/engine/tests/field_source.rs` |  |
| `crates/engine/tests/qa_TASK-M0-51.rs` | 5 | 389 | 6 | 0 | 5 | `crates/engine/tests/graph_opens.rs` | qa_m051_cut_off_line_after_the_summary_line_is_a_complete_session_count |
| `crates/engine/tests/qa_TASK-M1-04.rs` | 6 | 438 | 6 | 0 | 6 | `crates/engine/tests/stain.rs` |  |
| `crates/engine/tests/qa_TASK-M1-06.rs` | 10 | 1194 | 10 | 0 | 10 | `crates/engine/tests/field_record.rs` |  |
| `crates/engine/tests/qa_TASK-M1-07.rs` | 2 | 194 | 2 | 0 | 2 | `crates/engine/tests/edge_saturate_simplex.rs` |  |
| `crates/engine/tests/qa_TASK-M1-07_boundaries.rs` | 1 | 63 | 1 | 1 | 0 | `crates/engine/tests/picking.rs` |  |
| `crates/engine/tests/qa_TASK-M1-08.rs` | 2 | 328 | 2 | 0 | 2 | `crates/engine/tests/export.rs` |  |
| `crates/engine/tests/qa_TASK-M1-11.rs` | 4 | 391 | 4 | 2 | 2 | `crates/engine/tests/bringup.rs` |  |
| `crates/engine/tests/qa_TASK-M1-13_view_occupant.rs` | 2 | 136 | 2 | 0 | 2 | `crates/engine/tests/measured_range.rs` |  |
| `crates/engine/tests/qa_TASK-M1-14.rs` | 19 | 909 | 19 | 7 | 12 | `crates/engine/tests/fixtures.rs` |  |
| `crates/engine/tests/qa_TASK-M1-16.rs` | 3 | 345 | 3 | 0 | 3 | `crates/engine/tests/picking.rs` |  |
| `crates/engine/tests/qa_TASK-M2-06_gpu.rs` | 9 | 1061 | 9 | 0 | 9 | `crates/engine/tests/decode_stage_gpu.rs` |  |
| `crates/engine/tests/qa_TASK-M2-07_gpu.rs` | 3 | 519 | 3 | 0 | 3 | `crates/engine/tests/canon_gpu.rs` |  |
| `crates/engine/tests/qa_TASK-M2-12.rs` | 2 | 160 | 2 | 0 | 2 | `crates/engine/tests/chart_validate.rs` |  |
| `crates/engine/tests/qa_TASK-M2-14.rs` | 14 | 1390 | 14 | 13 | 1 | `crates/engine/tests/well_posedness.rs` |  |
| `crates/engine/tests/qa_TASK-M2-15_gpu.rs` | 4 | 451 | 4 | 1 | 3 | `crates/engine/tests/encode_gpu.rs` |  |
| `crates/engine/tests/qa_TASK-M2-19.rs` | 30 | 2280 | 30 | 23 | 7 | `crates/engine/tests/lookup.rs` |  |
| `crates/engine/tests/qa_TASK-M2-21.rs` | 8 | 964 | 10 | 4 | 4 | `crates/engine/src/contract/tests/view_state.rs` | qa_lock_window_undo_dropped, qa_viewstate_tilted_nonlinear_roundtrip_window |
| `crates/engine/tests/qa_TASK-M2-22.rs` | 16 | 1091 | 16 | 5 | 11 | `crates/engine/tests/nav.rs` |  |
| `crates/engine/tests/qa_TASK-M2-23.rs` | 15 | 1740 | 17 | 1 | 14 | `crates/engine/tests/lock.rs` | qa_curve_tangent_refuses_where_a_link_clamps_sticks, qa_lock_set_nonlinear_rebuilt |
| `crates/engine/tests/qa_TASK-M2-24_gpu.rs` | 5 | 783 | 5 | 0 | 5 | `crates/engine/tests/invariant_gpu.rs` |  |
| `crates/engine/tests/qa_TASK-M2-33.rs` | 5 | 424 | 5 | 2 | 3 | `crates/engine/tests/export_index_base.rs` |  |
| `crates/engine/tests/qa_TASK-M2-37.rs` | 2 | 230 | 2 | 2 | 0 | `crates/engine/tests/energy_axis_mapping.rs` |  |
| `crates/engine/tests/qa_TASK-M2-41_charts.rs` | 2 | 306 | 2 | 0 | 2 | `crates/engine/src/chart_authoring/charts.rs` |  |
| `crates/engine/tests/qa_TASK-M2-43.rs` | 1 | 59 | 1 | 0 | 1 | `crates/engine/tests/ftle_chart_independent.rs` |  |
| `crates/engine/tests/qa_TASK-M2-47_gpu.rs` | 2 | 401 | 2 | 0 | 2 | `crates/engine/tests/decode_stage_gpu.rs` |  |
| `crates/engine/tests/qa_TASK-M2-82.rs` | 13 | 961 | 13 | 5 | 8 | `crates/engine/tests/trajectory_interface.rs` |  |
| `crates/engine/tests/qa_TASK-M2-82_refusals.rs` | 2 | 218 | 2 | 0 | 2 | `crates/engine/tests/trajectory_interface.rs` |  |
| `crates/engine/tests/qa_TASK-M2-86.rs` | 11 | 709 | 11 | 0 | 11 | `crates/engine/tests/first_slice.rs` |  |
| `crates/engine/tests/qa_TASK-M2-89.rs` | 5 | 405 | 5 | 0 | 5 | `crates/engine/tests/forward_table_builder.rs` |  |
| `crates/engine/tests/qa_TASK-M2-93_first_slice.rs` | 2 | 236 | 2 | 0 | 2 | `crates/engine/tests/first_slice_gpu.rs` |  |
| `crates/engine/tests/qa_TASK-M3-06.rs` | 16 | 937 | 16 | 5 | 11 | `crates/engine/tests/sim_uniforms.rs` |  |
| `crates/engine/tests/qa_TASK-M3-06_dt_f32.rs` | 4 | 330 | 4 | 0 | 4 | `crates/engine/tests/edge_saturate_simplex.rs` |  |
| `crates/engine/tests/qa_TASK-M3-06_positive.rs` | 2 | 158 | 3 | 0 | 2 | `crates/engine/tests/warps_authoring.rs` | qa_positive_thresholds_signed_zero_floor |
| `crates/engine/tests/qa_TASK-M3-09.rs` | 3 | 209 | 3 | 0 | 3 | `crates/engine/tests/sync_quantum.rs` |  |
| `crates/engine/tests/qa_TASK-M3-66.rs` | 14 | 651 | 14 | 5 | 9 | `crates/engine/tests/sim_uniforms.rs` |  |
| `crates/engine/tests/qa_TASK-M3-71.rs` | 2 | 229 | 6 | 0 | 2 | `crates/engine/tests/r_coll_floor.rs` | qa_flag_follows_the_pairs_coordinates_all_bodies, qa_flag_follows_the_pairs_coordinates_reserved, qa_flag_follows_the_pairs_coordinates_lower… |
| `crates/engine/tests/qa_TASK-M5-01.rs` | 5 | 511 | 10 | 0 | 5 | `crates/engine/tests/arctan_gpu.rs` | qa_quad_reduction_holds_no_spread_t_end, qa_quad_reduction_first_divergence_t_sentinel_nan, qa_quad_reduction_member_off_its_slot… |
| `crates/engine/tests/qa_TASK-M5-01_no_escape.rs` | 1 | 137 | 3 | 0 | 1 | `crates/engine/tests/decode_stage_gpu.rs` | qa_quad_reduction_no_escape_identities_rust_finite_min, qa_quad_reduction_no_escape_identities_rust_zero_start |
| `crates/engine/tests/qa_TASK-M6-24.rs` | 6 | 842 | 6 | 1 | 5 | `crates/engine/src/contract/tests/conformance.rs` |  |
| `crates/engine/tests/qa_TASK-M6-28.rs` | 3 | 275 | 3 | 0 | 3 | `crates/engine/src/contract/tests/conformance.rs` |  |
| `crates/engine/tests/qa_TASK-M6-29.rs` | 5 | 471 | 5 | 1 | 4 | `crates/engine/src/contract/tests/conformance.rs` |  |
| `crates/engine/tests/qa_TASK-M6-35.rs` | 3 | 287 | 3 | 0 | 3 | `crates/engine/src/contract/tests/decoded.rs` |  |
| `crates/engine/tests/qa_TASK-M6-39.rs` | 4 | 332 | 4 | 0 | 4 | `crates/engine/src/contract/tests/conformance.rs` |  |
| `crates/engine/tests/qa_TASK-M7-03.rs` | 3 | 236 | 3 | 0 | 3 | `crates/engine/src/contract/tests/occupant.rs` |  |
| `crates/engine/tests/qa_TASK-M7-11.rs` | 22 | 1726 | 22 | 4 | 18 | `crates/engine/src/contract/tests/stain.rs` |  |
| `crates/engine/tests/qa_TASK-M7-11_ab_bound.rs` | 4 | 255 | 4 | 0 | 4 | `crates/engine/src/contract/tests/stain.rs` |  |
| `crates/engine/tests/qa_TASK-M7-12.rs` | 5 | 604 | 5 | 0 | 5 | `crates/engine/tests/structural.rs` |  |

Per test:

- `crates/engine/tests/qa_TASK-M0-16.rs`
  - `qa_the_five_surfaces_have_no_default` MOVE `crates/engine/src/telemetry/tests/session_header_fast_math.rs`
- `crates/engine/tests/qa_TASK-M0-17.rs`
  - `qa_m017_hand_written_trace_validates` MOVE `crates/engine/src/contract/tests/profile_v1.rs`
  - `qa_m017_exactly_the_five_at_the_top_in_order` MOVE `crates/engine/src/contract/tests/profile_v1.rs`
  - `qa_m017_every_scope_under_a_stage` DELETE? `crates/engine/src/contract/tests/profile_v1.rs:profile_v1_stages_every_scope_under_a_stage` (name overlap 0.62)
  - `qa_m017_not_v1_is_rejected_by_both` MOVE `crates/engine/src/contract/tests/profile_v1.rs`
  - `qa_m017_range_edges_are_accepted_by_both` MOVE `crates/engine/src/contract/tests/profile_v1.rs`
  - `qa_m017_dump_parses_as_telemetry_s2_with_the_nested_sections` MOVE `crates/engine/src/contract/tests/profile_v1.rs`
  - `qa_m017_the_four_reader_only_exceptions` MOVE `crates/engine/src/contract/tests/profile_v1.rs`
  - `qa_m017_config_and_summary_repeated_key_keeps_the_last_copy` MOVE `crates/engine/src/contract/tests/profile_v1.rs`
  - `qa_m017_writer_refuses_what_v1_excludes` MOVE `crates/engine/src/contract/tests/profile_v1.rs`
  - `qa_m017_writer_writes_json_lines` MOVE `crates/engine/src/contract/tests/profile_v1.rs`
  - `qa_m017_written_lines_are_compact` MOVE `crates/engine/src/contract/tests/profile_v1.rs`
  - `qa_m017_reader_rejects_a_misplaced_blank_or_missing_line` MOVE `crates/engine/src/contract/tests/profile_v1.rs`
  - `qa_m017_a_session_without_its_summary_line_reads` MOVE `crates/engine/src/contract/tests/profile_v1.rs`
  - `qa_m017_an_incomplete_sessions_last_frame_is_checked` MOVE `crates/engine/src/contract/tests/profile_v1.rs`
  - `qa_m017_writer_writes_an_incomplete_session_as_it_ended` MOVE `crates/engine/src/contract/tests/profile_v1.rs`
  - `qa_m017_reader_accepts_what_json_lines_allows` MOVE `crates/engine/src/contract/tests/profile_v1.rs`
  - `qa_m017_frame_record_carries_the_dmin_counters` MOVE `crates/engine/src/contract/tests/profile_v1.rs`
  - `qa_m017_by_kind_has_one_entry_per_type` MOVE `crates/engine/src/contract/tests/profile_v1.rs`
  - `qa_m017_allocations_have_one_entry_per_kind_and_pool` MOVE `crates/engine/src/contract/tests/profile_v1.rs`
  - `qa_m017_a_nullable_key_missing_is_not_v1` MOVE `crates/engine/src/contract/tests/profile_v1.rs`
  - `qa_m017_an_error_names_the_line` MOVE `crates/engine/src/contract/tests/profile_v1.rs`
  - `qa_m017_serde_form_keeps_the_session` MOVE `crates/engine/src/contract/tests/profile_v1.rs`
  - `qa_m017_r299_a_cut_off_last_line_is_dropped` MOVE `crates/engine/src/contract/tests/profile_v1.rs`
  - `qa_m017_r299_an_unterminated_last_line_that_parses_is_read` MOVE `crates/engine/src/contract/tests/profile_v1.rs`
  - `qa_m017_r299_a_malformed_line_ending_in_a_newline_is_an_error` MOVE `crates/engine/src/contract/tests/profile_v1.rs`
- `crates/engine/tests/qa_TASK-M0-18.rs`
  - `qa_canonical_skeleton_text_same_bytes_twice_and_reads_back` MOVE `crates/engine/src/contract/tests/canonical.rs`
  - `qa_canonical_key_order_is_bytewise_at_every_depth` MOVE `crates/engine/src/contract/tests/canonical.rs`
  - `qa_canonical_refuses_what_has_no_form` DELETE? `crates/engine/src/contract/tests/canonical.rs:canonical_jcs_refuses_what_has_no_form` (name overlap 0.86)
  - `qa_canonical_float_layout` MOVE `crates/engine/src/contract/tests/canonical.rs`
  - `qa_canonical_jcs_rfc8785_vectors` DELETE? `crates/engine/src/contract/tests/canonical.rs:canonical_jcs_rfc8785_vectors` (same name without qa prefix)
  - `qa_canonical_key_order_is_utf16` MOVE `crates/engine/src/contract/tests/canonical.rs`
  - `qa_canonical_integers` MOVE `crates/engine/src/contract/tests/canonical.rs`
  - `qa_canonical_numbers_read_back_exactly` DELETE? `crates/engine/src/contract/tests/canonical.rs:canonical_jcs_numbers_read_back` (name overlap 0.67)
  - `qa_canonical_numbers_read_back_exactly_shortest` MOVE `crates/engine/src/contract/tests/canonical.rs`
  - `qa_canonical_string_escapes` MOVE `crates/engine/src/contract/tests/canonical.rs`
  - `qa_canonical_equal_state_equal_text` MOVE `crates/engine/src/contract/tests/canonical.rs`
- `crates/engine/tests/qa_TASK-M0-19.rs`
  - `qa_m019_header_records_every_session_field` DELETE? `crates/engine/src/telemetry/tests/session_header.rs:session_header_has_every_field` (name overlap 0.67)
  - `qa_m019_build_without_features_records_none` MOVE `crates/engine/src/telemetry/tests/session_header.rs`
  - `qa_m019_unified_memory_is_its_own_field` MOVE `crates/engine/src/telemetry/tests/session_header.rs`
  - `qa_m019_discrete_records_vram_not_unified` MOVE `crates/engine/src/telemetry/tests/session_header.rs`
  - `qa_m019_unknown_ram_is_never_written_as_zero` MOVE `crates/engine/src/telemetry/tests/session_header.rs`
  - `qa_m019_f64_rate_unavailable_and_headless_display_null` MOVE `crates/engine/src/telemetry/tests/session_header.rs`
  - `qa_m019_no_gpu_session_is_r308s_form` MOVE `crates/engine/src/telemetry/tests/session_header.rs`
  - `qa_m019_ram_probe_reads_both_platforms` MOVE `crates/engine/src/telemetry/tests/session_header.rs`
  - `qa_m019_live_host_probe_fills_the_cpu_and_ram` MOVE `crates/engine/src/telemetry/tests/session_header.rs`
  - `qa_m019_build_commit_is_the_checkouts_head` MOVE `crates/engine/src/telemetry/tests/session_header.rs`
- `crates/engine/tests/qa_TASK-M0-44.rs`
  - `qa_session_header_fast_math_metal_default` DELETE? `crates/engine/src/telemetry/tests/session_header_fast_math.rs:session_header_fast_math_metal_default` (same name without qa prefix)
  - `qa_session_header_fast_math_metal_explicit_off` DELETE? `crates/engine/src/telemetry/tests/session_header_fast_math.rs:session_header_fast_math_metal_default` (name overlap 0.62)
  - `qa_session_header_fast_math_metal_on` DELETE? `crates/engine/src/telemetry/tests/session_header_fast_math.rs:session_header_fast_math_metal_on` (same name without qa prefix)
  - `qa_session_header_fast_math_lavapipe_on` DELETE? `crates/engine/src/telemetry/tests/session_header_fast_math.rs:session_header_fast_math_lavapipe_on` (same name without qa prefix)
  - `qa_session_header_fast_math_lavapipe_default` DELETE? `crates/engine/src/telemetry/tests/session_header_fast_math.rs:session_header_fast_math_metal_default` (name overlap 0.71)
  - `qa_session_header_fast_math_no_gpu` DELETE? `crates/engine/src/telemetry/tests/session_header_fast_math.rs:session_header_fast_math_no_gpu` (same name without qa prefix)
  - `qa_session_header_fast_math_missing_fails` DELETE? `crates/engine/src/telemetry/tests/session_header_fast_math.rs:session_header_fast_math_missing_fails` (same name without qa prefix)
  - `qa_session_header_fast_math_allowed_forms_parse` MOVE `crates/engine/src/telemetry/tests/session_header_fast_math.rs`
- `crates/engine/tests/qa_TASK-M0-47_stream.rs`
  - `qa_m047_stream_count_rule_at_its_edges` MOVE `crates/engine/tests/field_source.rs`
  - `qa_m047_stream_clock_rule_at_its_edge` MOVE `crates/engine/tests/field_source.rs`
  - `qa_m047_stream_never_flushes_later` MOVE `crates/engine/tests/field_source.rs`
  - `qa_m047_stream_refuses_a_frame_as_write_does` MOVE `crates/engine/tests/field_source.rs`
  - `qa_m047_stream_refuses_a_header_as_write_does` MOVE `crates/engine/tests/field_source.rs`
  - `qa_m047_stream_is_the_file_write_writes` MOVE `crates/engine/tests/field_source.rs`
- `crates/engine/tests/qa_TASK-M0-51.rs`
  - `qa_m051_cut_off_line_after_the_summary_line_is_a_complete_session` MOVE `crates/engine/tests/graph_opens.rs`
  - `qa_m051_no_frames_then_summary_then_cut_off_is_complete` MOVE `crates/engine/tests/graph_opens.rs`
  - `qa_m051_cut_off_header_line_alone_stays_an_error` MOVE `crates/engine/tests/graph_opens.rs`
  - `qa_m051_cut_off_line_before_the_summary_line_is_incomplete` MOVE `crates/engine/tests/graph_opens.rs`
  - `qa_m051_after_the_summary_line_only_a_cut_off_line_is_dropped` MOVE `crates/engine/tests/graph_opens.rs`
- `crates/engine/tests/qa_TASK-M1-04.rs`
  - `qa_stain_graph_no_edit_breaks_the_backbone` MOVE `crates/engine/tests/stain.rs`
  - `qa_stain_graph_a_loaded_graph_cannot_break_the_backbone` MOVE `crates/engine/tests/stain.rs`
  - `qa_canonical_hash_construction_order_and_ids_are_not_in_it` MOVE `crates/engine/tests/stain.rs`
  - `qa_canonical_hash_params_move_the_render_key_only` MOVE `crates/engine/tests/stain.rs`
  - `qa_canonical_hash_the_render_text_is_jcs` MOVE `crates/engine/tests/stain.rs`
  - `qa_declaration_a_param_outside_its_schema_is_refused` MOVE `crates/engine/tests/stain.rs`
- `crates/engine/tests/qa_TASK-M1-06.rs`
  - `tile_rasterisation_qa_every_tile_square_is_one_sample` MOVE `crates/engine/tests/field_record.rs`
  - `tile_rasterisation_qa_lanes_point_at_what_is_drawn` MOVE `crates/engine/tests/field_record.rs`
  - `ctx_lanes_qa_tile_and_quad_uv_are_y_up_and_exact` MOVE `crates/engine/tests/field_record.rs`
  - `render_context_members_qa_declared_with_part_1_types` MOVE `crates/engine/tests/field_record.rs`
  - `ctx_lanes_qa_every_section_3_field_declared_and_paired` MOVE `crates/engine/tests/field_record.rs`
  - `synthetic_upload_renders_qa_adversarial_set_on_both_surfaces` MOVE `crates/engine/tests/field_record.rs`
  - `synthetic_upload_qa_rust_accessors_return_the_chosen_values` MOVE `crates/engine/tests/field_record.rs`
  - `render_sample_qa_no_compute_pass` MOVE `crates/engine/tests/field_record.rs`
  - `render_sample_qa_no_writable_buffer` MOVE `crates/engine/tests/field_record.rs`
  - `render_sample_qa_no_buffer_of_the_logical_struct` MOVE `crates/engine/tests/field_record.rs`
- `crates/engine/tests/qa_TASK-M1-07.rs`
  - `qa_picking_corners` MOVE `crates/engine/tests/edge_saturate_simplex.rs`
  - `qa_picking_cross_check_against_the_render` MOVE `crates/engine/tests/edge_saturate_simplex.rs`
- `crates/engine/tests/qa_TASK-M1-07_boundaries.rs`
  - `qa_picking_quad_boundaries` DELETE? `crates/engine/tests/picking.rs:picking_edges_and_quad_boundaries` (name overlap 0.60)
- `crates/engine/tests/qa_TASK-M1-08.rs`
  - `qa_gen010_decoder_decodes_every_ledger_field` MOVE `crates/engine/tests/export.rs`
  - `qa_gen010_decoder_values_are_the_stored_and_derived` MOVE `crates/engine/tests/export.rs`
- `crates/engine/tests/qa_TASK-M1-11.rs`
  - `qa_bringup_pattern_native_is_appendix_a` MOVE `crates/engine/tests/bringup.rs`
  - `qa_bringup_pattern_f32_words` DELETE? `crates/engine/tests/bringup.rs:bringup_pattern_words` (name overlap 0.75)
  - `qa_bringup_pattern_changes_the_sim_key` DELETE? `crates/engine/tests/bringup.rs:bringup_pattern_changes_the_sim_key` (same name without qa prefix)
  - `qa_bringup_pattern_refusals` MOVE `crates/engine/tests/bringup.rs`
- `crates/engine/tests/qa_TASK-M1-13_view_occupant.rs`
  - `qa_each_structural_view_shows_its_own_shader_and_member` MOVE `crates/engine/tests/measured_range.rs`
  - `qa_each_structural_shader_reads_its_rows_member` MOVE `crates/engine/tests/measured_range.rs`
- `crates/engine/tests/qa_TASK-M1-14.rs`
  - `qa_m1_14_accessors_read_the_payload_layout` MOVE `crates/engine/tests/fixtures.rs`
  - `qa_m1_14_fixture_energy_drift_is_a_ramp` DELETE? `crates/engine/tests/fixtures.rs:fixtures_accessors_energy_drift_is_a_ramp` (name overlap 0.62)
  - `qa_m1_14_fixture_set_state_holds_every_code` MOVE `crates/engine/tests/fixtures.rs`
  - `qa_m1_14_fixture_known_escaper_escapes_each_body` MOVE `crates/engine/tests/fixtures.rs`
  - `qa_m1_14_fixture_adversarial_descriptor_spans_each_field` MOVE `crates/engine/tests/fixtures.rs`
  - `qa_m1_14_fixture_forced_failure_holds_the_failed_state` DELETE? `crates/engine/tests/fixtures.rs:fixtures_forced_failure_holds_the_failed_state` (name overlap 0.75)
  - `qa_stored_values_no_nan_every_fixture` DELETE? `crates/engine/tests/fixtures.rs:stored_values_no_nan` (name overlap 0.67)
  - `qa_stored_values_no_nan_ic` DELETE? `crates/engine/tests/fixtures.rs:stored_values_no_nan` (name overlap 0.80)
  - `qa_stored_values_no_nan_f32_inf` DELETE? `crates/engine/tests/fixtures.rs:stored_values_no_nan_misplaced_inf` (name overlap 0.71)
  - `qa_stored_values_no_nan_dmin_f16_nan` DELETE? `crates/engine/tests/fixtures.rs:stored_values_no_nan_dmin_nan` (name overlap 0.83)
  - `qa_stored_values_no_nan_inf_not_in_de_max` MOVE `crates/engine/tests/fixtures.rs`
  - `qa_stored_values_no_nan_inf_not_in_dlz_max` MOVE `crates/engine/tests/fixtures.rs`
  - `qa_stored_values_no_nan_inf_not_in_descriptor_half` MOVE `crates/engine/tests/fixtures.rs`
  - `qa_stored_values_no_nan_negative_inf` DELETE? `crates/engine/tests/fixtures.rs:stored_values_no_nan_negative_inf` (same name without qa prefix)
  - `qa_stored_values_no_nan_unset_before_first_step` MOVE `crates/engine/tests/fixtures.rs`
  - `qa_stored_values_no_nan_unset_on_failed_after_steps` MOVE `crates/engine/tests/fixtures.rs`
  - `qa_stored_values_no_nan_unset_on_valid_outcome` MOVE `crates/engine/tests/fixtures.rs`
  - `qa_m1_14_unset_is_written_as_its_bits` MOVE `crates/engine/tests/fixtures.rs`
  - `qa_m1_14_no_isnan_in_generated_validity_logic` MOVE `crates/engine/tests/fixtures.rs`
- `crates/engine/tests/qa_TASK-M1-16.rs`
  - `qa_slice_uv_follows_each_quads_hand_filled_frame` MOVE `crates/engine/tests/picking.rs`
  - `qa_slice_uv_ignores_where_the_quad_is_drawn` MOVE `crates/engine/tests/picking.rs`
  - `qa_slice_uv_from_the_cpu_frames_at_the_slice_edges` MOVE `crates/engine/tests/picking.rs`
- `crates/engine/tests/qa_TASK-M2-06_gpu.rs`
  - `qa_m206_gpu_saturated_controls` MOVE `crates/engine/tests/decode_stage_gpu.rs`
  - `qa_m206_gpu_saturated_tanh_bound` MOVE `crates/engine/tests/decode_stage_gpu.rs`
  - `qa_m206_gpu_tanh_window` MOVE `crates/engine/tests/decode_stage_gpu.rs`
  - `qa_m206_gpu_pole_bits` MOVE `crates/engine/tests/decode_stage_gpu.rs`
  - `qa_m206_gpu_edits_reach_the_kernel` MOVE `crates/engine/tests/decode_stage_gpu.rs`
  - `qa_m206_gpu_decode_mode_bit0` MOVE `crates/engine/tests/decode_stage_gpu.rs`
  - `qa_m206_gpu_variants_baked` MOVE `crates/engine/tests/decode_stage_gpu.rs`
  - `qa_m206_gate_perturbed_fails` MOVE `crates/engine/tests/decode_stage_gpu.rs`
  - `qa_m206_gate_turns_at_threshold` MOVE `crates/engine/tests/decode_stage_gpu.rs`
- `crates/engine/tests/qa_TASK-M2-07_gpu.rs`
  - `canonicaliser_qa_m207_branches_agree` MOVE `crates/engine/tests/canon_gpu.rs`
  - `canonicaliser_qa_m207_twice` MOVE `crates/engine/tests/canon_gpu.rs`
  - `canonicaliser_qa_m207_edge_range` MOVE `crates/engine/tests/canon_gpu.rs`
- `crates/engine/tests/qa_TASK-M2-12.rs`
  - `qa_m212_refuses_every_override` MOVE `crates/engine/tests/chart_validate.rs`
  - `qa_m212_allowing_chart_accepts` MOVE `crates/engine/tests/chart_validate.rs`
- `crates/engine/tests/qa_TASK-M2-14.rs`
  - `qa_m214_well_posedness_two_swept_six_frozen` DELETE? `crates/engine/tests/well_posedness.rs:well_posedness_two_swept_six_frozen_accepted` (name overlap 0.86)
  - `qa_m214_well_posedness_one_swept_annotation_seven_frozen` DELETE? `crates/engine/tests/well_posedness.rs:well_posedness_one_swept_annotation_seven_frozen_accepted` (name overlap 0.88)
  - `qa_m214_well_posedness_exactly_once_exhaustive` MOVE `crates/engine/tests/well_posedness.rs`
  - `qa_m214_well_posedness_double_written_refused` DELETE? `crates/engine/tests/well_posedness.rs:well_posedness_double_written_refused` (name overlap 1.00)
  - `qa_m214_well_posedness_under_determined_refused` DELETE? `crates/engine/tests/well_posedness.rs:well_posedness_under_determined_refused` (name overlap 1.00)
  - `qa_m214_well_posedness_no_swept_axis_refused` DELETE? `crates/engine/tests/well_posedness.rs:well_posedness_no_swept_axis_refused` (name overlap 1.00)
  - `qa_m214_well_posedness_flags_refused` DELETE? `crates/engine/tests/well_posedness.rs:well_posedness_flags_refused` (name overlap 1.00)
  - `qa_m214_validator_invariant_downstream_refused` DELETE? `crates/engine/tests/well_posedness.rs:validator_invariant_downstream_refused` (name overlap 1.00)
  - `qa_m214_validator_invariant_downstream_joint_solve` DELETE? `crates/engine/tests/well_posedness.rs:validator_invariant_downstream_joint_solve` (name overlap 1.00)
  - `qa_m214_chart_descriptors_registered` DELETE? `crates/engine/tests/well_posedness.rs:chart_descriptors_registered_charts` (name overlap 0.75)
  - `qa_m214_chart_descriptors_conserved_along_flow` DELETE? `crates/engine/tests/well_posedness.rs:chart_descriptors_conserved_along_flow` (name overlap 1.00)
  - `qa_m214_chart_descriptors_axis_fields` DELETE? `crates/engine/tests/well_posedness.rs:chart_descriptors_axis_fields` (name overlap 1.00)
  - `qa_m214_physical_axis_nonlinear` DELETE? `crates/engine/tests/well_posedness.rs:physical_axis_nonlinear` (name overlap 1.00)
  - `qa_m214_validate_before_resolve` DELETE? `crates/engine/tests/well_posedness.rs:validate_before_resolve` (name overlap 1.00)
- `crates/engine/tests/qa_TASK-M2-15_gpu.rs`
  - `encode_qa_m215_gpu_poles` MOVE `crates/engine/tests/encode_gpu.rs`
  - `encode_qa_m215_gpu_half_axis` DELETE? `crates/engine/tests/encode_gpu.rs:encode_beta_half_axis` (name overlap 0.60)
  - `encode_qa_m215_gpu_mirror_image` MOVE `crates/engine/tests/encode_gpu.rs`
  - `encode_qa_m215_gpu_near_half_axis` MOVE `crates/engine/tests/encode_gpu.rs`
- `crates/engine/tests/qa_TASK-M2-19.rs`
  - `lookup_forms_qa_pythagorean_and_triple_lock_burrau` DELETE? `crates/engine/tests/lookup.rs:lookup_forms_pythagorean_and_triple` (name overlap 0.71)
  - `lookup_forms_qa_entries_refused` DELETE? `crates/engine/tests/lookup.rs:lookup_forms_entry_refused` (name overlap 0.60)
  - `lookup_forms_qa_raw_kept_and_clamped` MOVE `crates/engine/tests/lookup.rs`
  - `lookup_forms_qa_physical_locks_the_canonical_state` MOVE `crates/engine/tests/lookup.rs`
  - `lookup_forms_qa_partial_defaults_and_slice` MOVE `crates/engine/tests/lookup.rs`
  - `lookup_forms_qa_partial_burrau` DELETE? `crates/engine/tests/lookup.rs:lookup_forms_partial_burrau` (name overlap 1.00)
  - `lookup_validation_ladder_qa_layer1_clamp` DELETE? `crates/engine/tests/lookup.rs:lookup_validation_ladder_layer1_clamp` (name overlap 1.00)
  - `lookup_validation_ladder_qa_layer1_reject` DELETE? `crates/engine/tests/lookup.rs:lookup_validation_ladder_layer1_reject` (name overlap 1.00)
  - `lookup_validation_ladder_qa_sanity` DELETE? `crates/engine/tests/lookup.rs:lookup_validation_ladder_sanity` (name overlap 1.00)
  - `lookup_validation_ladder_qa_within_r_coll` MOVE `crates/engine/tests/lookup.rs`
  - `lookup_coincident_qa_clamped_never_rejected` DELETE? `crates/engine/tests/lookup.rs:lookup_coincident_clamped` (name overlap 0.60)
  - `lookup_coincident_qa_outer_pair_unclamped` DELETE? `crates/engine/tests/lookup.rs:lookup_coincident_outer_pair_unclamped` (name overlap 1.00)
  - `lookup_validation_ladder_qa_decode_sanity_covers_decode` DELETE? `crates/engine/tests/lookup.rs:lookup_validation_ladder_sanity` (name overlap 0.67)
  - `lookup_forms_qa_mass_unit_keeps_the_motion` MOVE `crates/engine/tests/lookup.rs`
  - `lookup_forms_qa_mass_recorded` DELETE? `crates/engine/tests/lookup.rs:lookup_forms_mass_unit` (name overlap 0.60)
  - `lookup_forms_qa_partial_mass_unit` DELETE? `crates/engine/tests/lookup.rs:lookup_forms_mass_unit` (name overlap 0.80)
  - `lookup_validation_ladder_zero_band_qa_bounds` DELETE? `crates/engine/tests/lookup.rs:lookup_validation_ladder_zero_band` (name overlap 0.83)
  - `lookup_validation_ladder_zero_band_qa_edge` DELETE? `crates/engine/tests/lookup.rs:lookup_validation_ladder_zero_band` (name overlap 0.83)
  - `lookup_validation_ladder_zero_band_qa_one_verdict` DELETE? `crates/engine/tests/lookup.rs:lookup_validation_ladder_zero_band` (name overlap 0.71)
  - `lookup_validation_ladder_clamp_rule_qa_beta_line_moving_stands` MOVE `crates/engine/tests/lookup.rs`
  - `lookup_validation_ladder_clamp_rule_qa_beta_accepted` DELETE? `crates/engine/tests/lookup.rs:lookup_validation_ladder_clamp_rule` (name overlap 0.71)
  - `lookup_validation_ladder_clamp_rule_qa_q1_rejected` DELETE? `crates/engine/tests/lookup.rs:lookup_validation_ladder_clamp_rule` (name overlap 0.71)
  - `lookup_validation_ladder_clamp_rule_qa_q0_accepted` DELETE? `crates/engine/tests/lookup.rs:lookup_validation_ladder_clamp_rule` (name overlap 0.71)
  - `lookup_validation_ladder_clamp_rule_qa_mass_accepted` DELETE? `crates/engine/tests/lookup.rs:lookup_validation_ladder_clamp_rule` (name overlap 0.71)
  - `lookup_validation_ladder_clamp_rule_qa_rule` DELETE? `crates/engine/tests/lookup.rs:lookup_validation_ladder_clamp_rule` (name overlap 1.00)
  - `lookup_validation_ladder_clamp_qa_closed_forms` MOVE `crates/engine/tests/lookup.rs`
  - `lookup_validation_ladder_zero_band_measure_qa_gauge` DELETE? `crates/engine/tests/lookup.rs:lookup_validation_ladder_zero_band_measure` (name overlap 0.86)
  - `lookup_validation_ladder_zero_band_measure_qa_moves` DELETE? `crates/engine/tests/lookup.rs:lookup_validation_ladder_zero_band_measure_moves` (name overlap 1.00)
  - `lookup_validation_ladder_pole_qa_rejected` DELETE? `crates/engine/tests/lookup.rs:lookup_validation_ladder_pole` (name overlap 0.80)
  - `lookup_validation_ladder_pole_qa_accepted` DELETE? `crates/engine/tests/lookup.rs:lookup_validation_ladder_pole` (name overlap 0.80)
- `crates/engine/tests/qa_TASK-M2-21.rs`
  - `qa_viewstate_tilted_nonlinear_roundtrip` MOVE `crates/engine/src/contract/tests/view_state.rs`
  - `qa_viewstate_roundtrip_property` DELETE? `crates/engine/src/contract/tests/view_state.rs:viewstate_roundtrip` (name overlap 0.67)
  - `qa_viewstate_refuses_unread_links` MOVE `crates/engine/src/contract/tests/view_state.rs`
  - `qa_links_filled` DELETE? `crates/engine/src/contract/tests/view_state.rs:links_filled` (same name without qa prefix)
  - `qa_links_one_place` MOVE `crates/engine/src/contract/tests/view_state.rs`
  - `qa_links_written_in_full` DELETE? `crates/engine/src/contract/tests/view_state.rs:links_written_in_full` (same name without qa prefix)
  - `qa_lock_window_undo` DELETE? `crates/engine/tests/lock.rs:lock_window_undo` (same name without qa prefix)
  - `qa_history_key_drag` MOVE `crates/engine/src/contract/tests/view_state.rs`
- `crates/engine/tests/qa_TASK-M2-22.rs`
  - `qa_nav_ops_slice_is_one_hidden_step_for_every_pixel` MOVE `crates/engine/tests/nav.rs`
  - `qa_nav_ops_slice_along_a_hidden_direction_is_z0_plus_t_d` MOVE `crates/engine/tests/nav.rs`
  - `qa_nav_ops_pan_moves_within_the_plane` DELETE? `crates/engine/tests/nav.rs:nav_ops_pan_keeps_the_plane` (name overlap 0.62)
  - `qa_nav_ops_zoom_is_a_common_log_stepped_scale_keeping_z0` MOVE `crates/engine/tests/nav.rs`
  - `qa_tilt_follows_the_contract_formula` MOVE `crates/engine/tests/nav.rs`
  - `qa_tilt_sign_matters` MOVE `crates/engine/tests/nav.rs`
  - `qa_tilt_refuses_tau_outside_plus_minus_ninety` MOVE `crates/engine/tests/nav.rs`
  - `qa_tilt_curve_axis_rotates_the_tangent_at_the_centre` DELETE? `crates/engine/tests/nav.rs:tilt_curve_axis_rotates_its_tangent_at_the_centre` (name overlap 0.89)
  - `qa_tilt_offers_six_directions_completing_the_plane` DELETE? `crates/engine/tests/nav.rs:tilt_offers_the_six_directions_orthogonal_to_the_plane` (name overlap 0.67)
  - `qa_named_directions_energy_is_the_rotation_free_velocity_at_fixed_lz` MOVE `crates/engine/tests/nav.rs`
  - `qa_named_directions_are_recomputed_with_the_centre` MOVE `crates/engine/tests/nav.rs`
  - `qa_named_directions_mass_line_from_burrau_reaches_equal_masses` DELETE? `crates/engine/tests/nav.rs:named_directions_mass_line_reaches_equal_masses` (name overlap 0.78)
  - `qa_named_directions_morph_leaves_the_plane_and_keeps_the_anchor` MOVE `crates/engine/tests/nav.rs`
  - `qa_oblique_slice_record_is_orthonormal_and_exported` MOVE `crates/engine/tests/nav.rs`
  - `qa_oblique_slice_record_raw_tilts_replace` DELETE? `crates/engine/tests/nav.rs:oblique_slice_record_raw_tilts_replace` (same name without qa prefix)
  - `qa_named_directions_energy_at_rest_and_saturated` MOVE `crates/engine/tests/nav.rs`
- `crates/engine/tests/qa_TASK-M2-23.rs`
  - `qa_lock_set_affine` MOVE `crates/engine/tests/lock.rs`
  - `qa_lock_set_nonlinear` MOVE `crates/engine/tests/lock.rs`
  - `qa_lock_set_refuses_infeasible_chart_point` MOVE `crates/engine/tests/lock.rs`
  - `qa_lock_anchor_property` MOVE `crates/engine/tests/lock.rs`
  - `qa_lock_sliders_rebased` DELETE? `crates/engine/tests/lock.rs:lock_sliders` (name overlap 0.67)
  - `qa_lock_setfields_sim_only` MOVE `crates/engine/tests/lock.rs`
  - `qa_kernel_chart_lock_blind` MOVE `crates/engine/tests/lock.rs`
  - `qa_lock_validation_parabola` MOVE `crates/engine/tests/lock.rs`
  - `qa_lock_validation_feasible_view_no_notice` MOVE `crates/engine/tests/lock.rs`
  - `qa_lock_validation_tilt_offers_only_the_switch` MOVE `crates/engine/tests/lock.rs`
  - `qa_lock_validation_excursion_recentres_the_centre` MOVE `crates/engine/tests/lock.rs`
  - `qa_lock_validation_rejected_centre_offers_only_the_switch` MOVE `crates/engine/tests/lock.rs`
  - `qa_curve_tilt_needs_lock_and_reads_the_centre` MOVE `crates/engine/tests/lock.rs`
  - `qa_curve_tangent_still_masses` MOVE `crates/engine/tests/lock.rs`
  - `qa_curve_tangent_refuses_where_a_link_clamps` MOVE `crates/engine/tests/lock.rs`
- `crates/engine/tests/qa_TASK-M2-24_gpu.rs`
  - `qa_m224_gpu_feasibility_tag` MOVE `crates/engine/tests/invariant_gpu.rs`
  - `qa_m224_gpu_new_charts` MOVE `crates/engine/tests/invariant_gpu.rs`
  - `qa_m224_gpu_theta_lz_infeasible` MOVE `crates/engine/tests/invariant_gpu.rs`
  - `qa_m224_gpu_eta_switch` MOVE `crates/engine/tests/invariant_gpu.rs`
  - `qa_m224_gpu_canon_turn` MOVE `crates/engine/tests/invariant_gpu.rs`
- `crates/engine/tests/qa_TASK-M2-33.rs`
  - `qa_m2_33_export_ids_stay_0_based` DELETE? `crates/engine/tests/export_index_base.rs:export_index_base_ids_stay_0_based` (name overlap 0.67)
  - `qa_m2_33_export_header_states_the_base` DELETE? `crates/engine/tests/export_index_base.rs:export_index_base_header_states_the_base` (name overlap 0.83)
  - `qa_m2_33_export_generated_from_the_ledger` MOVE `crates/engine/tests/export_index_base.rs`
  - `qa_m2_33_export_refuses_a_missing_base` MOVE `crates/engine/tests/export_index_base.rs`
  - `qa_m2_33_export_key_follows_the_entry` MOVE `crates/engine/tests/export_index_base.rs`
- `crates/engine/tests/qa_TASK-M2-37.rs`
  - `qa_energy_axis_linear_option_sim_key` DELETE? `crates/engine/tests/energy_axis_mapping.rs:energy_axis_linear_option_sim_key` (same name without qa prefix)
  - `qa_pe_axis_refused_by_validator` DELETE? `crates/engine/tests/well_posedness.rs:pe_axis_refused_by_validator` (same name without qa prefix)
- `crates/engine/tests/qa_TASK-M2-41_charts.rs`
  - `qa_m241_charts_bounded` MOVE `crates/engine/src/chart_authoring/charts.rs`
  - `qa_m241_hatch_iff` MOVE `crates/engine/src/chart_authoring/charts.rs`
- `crates/engine/tests/qa_TASK-M2-43.rs`
  - `qa_m243_chart_descriptors_spherical_bijective` MOVE `crates/engine/tests/ftle_chart_independent.rs`
- `crates/engine/tests/qa_TASK-M2-47_gpu.rs`
  - `canonicaliser_qa_m247_branches_agree` MOVE `crates/engine/tests/decode_stage_gpu.rs`
  - `canonicaliser_qa_m247_range` MOVE `crates/engine/tests/decode_stage_gpu.rs`
- `crates/engine/tests/qa_TASK-M2-82.rs`
  - `trajectory_interface_qa_grid_by_products` DELETE? `crates/engine/tests/trajectory_interface.rs:trajectory_interface_grid` (name overlap 0.60)
  - `trajectory_interface_qa_past_horizon_refused` MOVE `crates/engine/tests/trajectory_interface.rs`
  - `trajectory_interface_qa_row_is_providers_state` MOVE `crates/engine/tests/trajectory_interface.rs`
  - `trajectory_interface_qa_interface_holds_terminal` DELETE? `crates/engine/tests/trajectory_interface.rs:trajectory_interface_terminal_held` (name overlap 0.60)
  - `trajectory_interface_qa_reads_order_free` DELETE? `crates/engine/tests/trajectory_interface.rs:trajectory_interface_reads_order_free` (name overlap 1.00)
  - `trajectory_interface_qa_circular_closed_form` MOVE `crates/engine/tests/trajectory_interface.rs`
  - `trajectory_interface_qa_circular_rows_apart` DELETE? `crates/engine/tests/trajectory_interface.rs:trajectory_interface_circular_rows_differ` (name overlap 0.67)
  - `trajectory_interface_qa_circular_solves_newton` MOVE `crates/engine/tests/trajectory_interface.rs`
  - `trajectory_interface_qa_elliptic_homographic` MOVE `crates/engine/tests/trajectory_interface.rs`
  - `trajectory_interface_qa_homothetic_collapse` MOVE `crates/engine/tests/trajectory_interface.rs`
  - `trajectory_interface_qa_figure_eight_rows_are_start` MOVE `crates/engine/tests/trajectory_interface.rs`
  - `trajectory_interface_qa_figure_eight_period_in_sim_units` DELETE? `crates/engine/tests/trajectory_interface.rs:trajectory_interface_figure_eight_period` (name overlap 0.62)
  - `trajectory_interface_qa_figure_eight_constants_in_ledger` MOVE `crates/engine/tests/trajectory_interface.rs`
- `crates/engine/tests/qa_TASK-M2-82_refusals.rs`
  - `trajectory_interface_qa_inputs_give_a_grid` MOVE `crates/engine/tests/trajectory_interface.rs`
  - `trajectory_interface_qa_homothetic_holds_last_finite_row` MOVE `crates/engine/tests/trajectory_interface.rs`
- `crates/engine/tests/qa_TASK-M2-86.rs`
  - `qa_m2_86_narrow_edges` MOVE `crates/engine/tests/first_slice.rs`
  - `qa_m2_86_narrow_property` MOVE `crates/engine/tests/first_slice.rs`
  - `qa_m2_86_records_are_write_ic_per_sample` MOVE `crates/engine/tests/first_slice.rs`
  - `qa_m2_86_table_is_the_f64_decode_at_the_f64_point` MOVE `crates/engine/tests/first_slice.rs`
  - `qa_m2_86_runs_bitwise_across_threads_and_orders` MOVE `crates/engine/tests/first_slice.rs`
  - `qa_m2_86_equal_records_integrate_equal_kdk` MOVE `crates/engine/tests/first_slice.rs`
  - `qa_m2_86_equal_records_integrate_equal_yoshida4` MOVE `crates/engine/tests/first_slice.rs`
  - `qa_m2_86_grids_are_req_dec_057s` MOVE `crates/engine/tests/first_slice.rs`
  - `qa_m2_86_grids_latent` MOVE `crates/engine/tests/first_slice.rs`
  - `qa_m2_86_grids_shape_sphere` MOVE `crates/engine/tests/first_slice.rs`
  - `qa_m2_86_grids_invariant_lz_e` MOVE `crates/engine/tests/first_slice.rs`
- `crates/engine/tests/qa_TASK-M2-89.rs`
  - `qa_m2_89_table_is_per_sample_evaluation` MOVE `crates/engine/tests/forward_table_builder.rs`
  - `qa_m2_89_every_component_narrowed_once` MOVE `crates/engine/tests/forward_table_builder.rs`
  - `qa_m2_89_one_node_per_sample` MOVE `crates/engine/tests/forward_table_builder.rs`
  - `qa_m2_89_evaluation_on_threads` MOVE `crates/engine/tests/forward_table_builder.rs`
  - `qa_m2_89_first_failing_sample` MOVE `crates/engine/tests/forward_table_builder.rs`
- `crates/engine/tests/qa_TASK-M2-93_first_slice.rs`
  - `qa_m293_first_slice_seed_select_is_the_decodes` MOVE `crates/engine/tests/first_slice_gpu.rs`
  - `qa_m293_first_slice_names_the_seed_in_force` MOVE `crates/engine/tests/first_slice_gpu.rs`
- `crates/engine/tests/qa_TASK-M3-06.rs`
  - `qa_sim_uniforms_defaults_part3` DELETE? `crates/engine/tests/sim_uniforms.rs:sim_uniforms_defaults` (name overlap 0.75)
  - `qa_sim_uniforms_defaults_dt_macro` DELETE? `crates/engine/tests/sim_uniforms.rs:sim_uniforms_defaults_dt_macro` (same name without qa prefix)
  - `qa_horizon_refusal_u16_limit` MOVE `crates/engine/tests/sim_uniforms.rs`
  - `qa_horizon_refusal_launches_nothing` MOVE `crates/engine/tests/sim_uniforms.rs`
  - `qa_horizon_refusal_joint_bound` MOVE `crates/engine/tests/sim_uniforms.rs`
  - `qa_horizon_refusal_t_end_latched` DELETE? `crates/engine/tests/sim_uniforms.rs:horizon_refusal_t_end_step_latched` (name overlap 0.83)
  - `qa_times_roundtrip` MOVE `crates/engine/tests/sim_uniforms.rs`
  - `qa_collision_softening_defaults` DELETE? `crates/engine/tests/sim_uniforms.rs:collision_softening_defaults` (same name without qa prefix)
  - `qa_collision_softening_no_comoving_control_input` MOVE `crates/engine/tests/sim_uniforms.rs`
  - `qa_collision_softening_nonzero_epsilon_never_unsoftened` MOVE `crates/engine/tests/sim_uniforms.rs`
  - `qa_collision_softening_positive_epsilon_refused` MOVE `crates/engine/tests/sim_uniforms.rs`
  - `qa_carried_refused_launches_nothing` MOVE `crates/engine/tests/sim_uniforms.rs`
  - `qa_horizon_default_range_accepted` MOVE `crates/engine/tests/sim_uniforms.rs`
  - `qa_horizon_default_below_floor_refused` MOVE `crates/engine/tests/sim_uniforms.rs`
  - `qa_sim_uniforms_nsub_table_realises_law` DELETE? `crates/engine/tests/sim_uniforms.rs:sim_uniforms_nsub_table` (name overlap 0.67)
  - `qa_sim_uniforms_nsub_table_n_max_refused` MOVE `crates/engine/tests/sim_uniforms.rs`
- `crates/engine/tests/qa_TASK-M3-06_dt_f32.rs`
  - `qa_dt_macro_f32_edges` MOVE `crates/engine/tests/edge_saturate_simplex.rs`
  - `qa_dt_macro_f32_smallest_substep_follows_n_max` MOVE `crates/engine/tests/edge_saturate_simplex.rs`
  - `qa_dt_macro_f32_every_exponent` MOVE `crates/engine/tests/edge_saturate_simplex.rs`
  - `qa_dt_macro_f32_ordinary_keys_unchanged` MOVE `crates/engine/tests/edge_saturate_simplex.rs`
- `crates/engine/tests/qa_TASK-M3-06_positive.rs`
  - `qa_positive_thresholds_zero_and_negative_refused` MOVE `crates/engine/tests/warps_authoring.rs`
  - `qa_lengths_zero_still_accepted` MOVE `crates/engine/tests/warps_authoring.rs`
- `crates/engine/tests/qa_TASK-M3-09.rs`
  - `qa_lookup_t0_collision_dispatch` MOVE `crates/engine/tests/sync_quantum.rs`
  - `qa_r_coll_on_the_sim_key` MOVE `crates/engine/tests/sync_quantum.rs`
  - `qa_dispatch_r_coll_extremes` MOVE `crates/engine/tests/sync_quantum.rs`
- `crates/engine/tests/qa_TASK-M3-66.rs`
  - `units_refusal_listed_g` DELETE? `crates/engine/tests/sim_uniforms.rs:units_refusal_g` (name overlap 0.75)
  - `units_refusal_listed_m_total` DELETE? `crates/engine/tests/sim_uniforms.rs:units_refusal_m_total` (name overlap 0.80)
  - `units_refusal_beside_one` DELETE? `crates/engine/tests/sim_uniforms.rs:units_refusal_one_dispatches` (name overlap 0.60)
  - `units_refusal_not_finite` MOVE `crates/engine/tests/sim_uniforms.rs`
  - `units_refusal_typed_by_field` MOVE `crates/engine/tests/sim_uniforms.rs`
  - `units_refusal_reason_names_field_and_value` MOVE `crates/engine/tests/sim_uniforms.rs`
  - `units_refusal_product_of_one` MOVE `crates/engine/tests/sim_uniforms.rs`
  - `units_refusal_every_horizon` MOVE `crates/engine/tests/sim_uniforms.rs`
  - `units_refusal_note_order` DELETE? `crates/engine/tests/sim_uniforms.rs:units_refusal_order` (name overlap 0.75)
  - `units_refusal_one_dispatches_once` DELETE? `crates/engine/tests/sim_uniforms.rs:units_refusal_one_dispatches` (name overlap 0.80)
  - `units_refusal_keyed_not_dispatched` MOVE `crates/engine/tests/sim_uniforms.rs`
  - `units_refusal_import_converts` MOVE `crates/engine/tests/sim_uniforms.rs`
  - `units_refusal_import_takes_what_dispatch_refuses` MOVE `crates/engine/tests/sim_uniforms.rs`
  - `units_refusal_import_refuses_unconvertible` MOVE `crates/engine/tests/sim_uniforms.rs`
- `crates/engine/tests/qa_TASK-M3-71.rs`
  - `qa_flag_follows_the_pairs_coordinates` MOVE `crates/engine/tests/r_coll_floor.rs`
  - `qa_failed_sample_records_no_floor` MOVE `crates/engine/tests/r_coll_floor.rs`
- `crates/engine/tests/qa_TASK-M5-01.rs`
  - `qa_quad_reduction_size_is_176_aligned_4` MOVE `crates/engine/tests/arctan_gpu.rs`
  - `qa_quad_reduction_histogram_capacity_u32_bins` MOVE `crates/engine/tests/arctan_gpu.rs`
  - `qa_quad_reduction_layout_accessors_read_section_3_7_bits` MOVE `crates/engine/tests/arctan_gpu.rs`
  - `qa_quad_reduction_first_divergence_t_sentinel_is_infinity` MOVE `crates/engine/tests/arctan_gpu.rs`
  - `qa_quad_reduction_holds_no_cpu_metadata_or_spread_t_end` MOVE `crates/engine/tests/arctan_gpu.rs`
- `crates/engine/tests/qa_TASK-M5-01_no_escape.rs`
  - `qa_quad_reduction_no_escape_identities_rust` MOVE `crates/engine/tests/decode_stage_gpu.rs`
- `crates/engine/tests/qa_TASK-M6-24.rs`
  - `qa_conformance_real_engine_passes_every_case` DELETE? `crates/engine/src/contract/tests/conformance.rs:conformance_real_engine_passes_every_case` (same name without qa prefix)
  - `qa_conformance_each_broken_rule_fails_naming_its_cases` MOVE `crates/engine/src/contract/tests/conformance.rs`
  - `qa_store_history` MOVE `crates/engine/src/contract/tests/conformance.rs`
  - `qa_store_frame_summary_absent` MOVE `crates/engine/src/contract/tests/conformance.rs`
  - `qa_store_logs_each_set_field` MOVE `crates/engine/src/contract/tests/conformance.rs`
  - `qa_log_names` MOVE `crates/engine/src/contract/tests/conformance.rs`
- `crates/engine/tests/qa_TASK-M6-28.rs`
  - `qa_horizon_set_field_shows_logs_and_undoes` MOVE `crates/engine/src/contract/tests/conformance.rs`
  - `qa_horizon_no_history_edit_stays_out_of_the_history` MOVE `crates/engine/src/contract/tests/conformance.rs`
  - `qa_conformance_a_store_dropping_the_horizon_fails_the_horizon_case_alone` MOVE `crates/engine/src/contract/tests/conformance.rs`
- `crates/engine/tests/qa_TASK-M6-29.rs`
  - `qa_stain_graph_serialises_as_nodes_and_wires_in_id_order` MOVE `crates/engine/src/contract/tests/conformance.rs`
  - `qa_stain_graph_default_is_the_backbone_alone` DELETE? `crates/engine/tests/stain.rs:stain_graph_new_is_the_backbone` (name overlap 0.62)
  - `qa_stain_graph_set_field_shows_undoes_and_logs` MOVE `crates/engine/src/contract/tests/conformance.rs`
  - `qa_stain_graph_log_writes_custom_and_params` MOVE `crates/engine/src/contract/tests/conformance.rs`
  - `qa_conformance_has_a_stain_graph_case` MOVE `crates/engine/src/contract/tests/conformance.rs`
- `crates/engine/tests/qa_TASK-M6-35.rs`
  - `qa_decoded_state_is_the_particles_after_eta_e` MOVE `crates/engine/src/contract/tests/decoded.rs`
  - `qa_decoded_sphere_is_r14s_and_the_rates_are_d_dt_of_the_motion` MOVE `crates/engine/src/contract/tests/decoded.rs`
  - `qa_decoded_sphere_landmarks_are_r14s` MOVE `crates/engine/src/contract/tests/decoded.rs`
- `crates/engine/tests/qa_TASK-M6-39.rs`
  - `qa_history_key_a_drag_is_one_entry_and_one_line_at_its_end` MOVE `crates/engine/src/contract/tests/conformance.rs`
  - `qa_history_key_a_command_of_two_fields_is_one_entry` MOVE `crates/engine/src/contract/tests/conformance.rs`
  - `qa_history_key_an_unkeyed_edit_closes_the_drag` MOVE `crates/engine/src/contract/tests/conformance.rs`
  - `qa_conformance_an_engine_keeping_no_keys_fails_the_key_cases_alone` MOVE `crates/engine/src/contract/tests/conformance.rs`
- `crates/engine/tests/qa_TASK-M7-03.rs`
  - `qa_occupant_typecheck_only_the_root_is_constrained` MOVE `crates/engine/src/contract/tests/occupant.rs`
  - `qa_occupant_typecheck_inner_types_still_checked` MOVE `crates/engine/src/contract/tests/occupant.rs`
  - `qa_occupant_typecheck_root_sets_the_slot_function` MOVE `crates/engine/src/contract/tests/occupant.rs`
- `crates/engine/tests/qa_TASK-M7-11.rs`
  - `qa_stain_node_kinds_rows` DELETE? `crates/engine/src/contract/tests/stain.rs:stain_node_kinds` (name overlap 0.75)
  - `qa_stain_source_subtype_follows_field` MOVE `crates/engine/src/contract/tests/stain.rs`
  - `qa_stain_brightness_takes_one_field` MOVE `crates/engine/src/contract/tests/stain.rs`
  - `qa_stain_singletons_refused` MOVE `crates/engine/src/contract/tests/stain.rs`
  - `qa_stain_singletons_on_read` MOVE `crates/engine/src/contract/tests/stain.rs`
  - `qa_stain_wires_acyclic_property` DELETE? `crates/engine/src/contract/tests/stain.rs:stain_wires_acyclic` (name overlap 0.75)
  - `qa_stain_cycle_closing_wire_refused` MOVE `crates/engine/src/contract/tests/stain.rs`
  - `qa_stain_free_interior_any_number` MOVE `crates/engine/src/contract/tests/stain.rs`
  - `qa_stain_wire_types_matrix` DELETE? `crates/engine/src/contract/tests/stain.rs:stain_wire_types` (name overlap 0.75)
  - `qa_stain_subtype_not_a_gate` MOVE `crates/engine/src/contract/tests/stain.rs`
  - `qa_stain_in_port_last_write_wins` MOVE `crates/engine/src/contract/tests/stain.rs`
  - `qa_stain_out_port_fan_out` MOVE `crates/engine/src/contract/tests/stain.rs`
  - `qa_stain_renderstate_roundtrip` DELETE? `crates/engine/src/contract/tests/stain.rs:stain_renderstate_roundtrip` (same name without qa prefix)
  - `qa_stain_pick_occupant_one_setfield` MOVE `crates/engine/src/contract/tests/stain.rs`
  - `qa_ottosson_transcription` MOVE `crates/engine/src/contract/tests/stain.rs`
  - `qa_ramp_evaluates_as_9_4` MOVE `crates/engine/src/contract/tests/stain.rs`
  - `qa_ramp_hard_edge_takes_later_stop` MOVE `crates/engine/src/contract/tests/stain.rs`
  - `qa_ramp_cyclic_seamless` MOVE `crates/engine/src/contract/tests/stain.rs`
  - `qa_ramp_invalid_t` MOVE `crates/engine/src/contract/tests/stain.rs`
  - `qa_ramp_stops_checked` MOVE `crates/engine/src/contract/tests/stain.rs`
  - `qa_ramp_renderstate_roundtrip` MOVE `crates/engine/src/contract/tests/stain.rs`
  - `qa_ramp_cyclic_wrap_at_hair_stops` MOVE `crates/engine/src/contract/tests/stain.rs`
- `crates/engine/tests/qa_TASK-M7-11_ab_bound.rs`
  - `qa_ramp_ab_bound_on_reading` MOVE `crates/engine/src/contract/tests/stain.rs`
  - `qa_ramp_ab_bound_admits_srgb_gamut` MOVE `crates/engine/src/contract/tests/stain.rs`
  - `qa_ramp_ab_bound_keeps_rgb_finite` MOVE `crates/engine/src/contract/tests/stain.rs`
  - `qa_ramp_ab_bound_corners_within_figure` MOVE `crates/engine/src/contract/tests/stain.rs`
- `crates/engine/tests/qa_TASK-M7-12.rs`
  - `qa_delete_the_colour_node_gives_the_greyscale_of_the_brightness` MOVE `crates/engine/tests/structural.rs`
  - `qa_every_deletion_renders` MOVE `crates/engine/tests/structural.rs`
  - `qa_post_chain_takes_eight_posts_and_refuses_a_ninth` MOVE `crates/engine/tests/structural.rs`
  - `qa_post_chain_reorder_and_insert_change_the_output` MOVE `crates/engine/tests/structural.rs`
  - `qa_picking_a_vector_field_sets_the_out_port_subtype` MOVE `crates/engine/tests/structural.rs`

#### render: 48 qa files, 30166 lines, 51 delete candidates, 267 to move

| qa file | tests | lines | controls | delete? | move | target (behaviour-named) | foreign controls |
|---|---:|---:|---:|---:|---:|---|---|
| `crates/render/tests/qa_TASK-M1-03.rs` | 12 | 1391 | 15 | 4 | 8 | `crates/render/tests/prelude.rs` | qa_dbg_helpers_cat_chroma, qa_prelude_luts_twilight_is_its_own_table, qa_dbg_helpers_cat_order |
| `crates/render/tests/qa_TASK-M1-04.rs` | 16 | 1190 | 16 | 5 | 11 | `crates/render/tests/assemble.rs` |  |
| `crates/render/tests/qa_TASK-M1-05.rs` | 7 | 831 | 7 | 1 | 6 | `crates/render/tests/pipeline_runtime.rs` |  |
| `crates/render/tests/qa_TASK-M1-05_shared.rs` | 3 | 355 | 3 | 0 | 3 | `crates/render/src/pipeline_cache.rs` |  |
| `crates/render/tests/qa_TASK-M1-07.rs` | 10 | 744 | 10 | 1 | 9 | `crates/render/tests/coords.rs` |  |
| `crates/render/tests/qa_TASK-M1-07_ctx.rs` | 1 | 231 | 1 | 0 | 1 | `crates/render/tests/structural.rs` |  |
| `crates/render/tests/qa_TASK-M1-08.rs` | 6 | 693 | 6 | 0 | 6 | `crates/render/tests/synthetic.rs` |  |
| `crates/render/tests/qa_TASK-M1-09.rs` | 8 | 943 | 8 | 2 | 6 | `crates/render/tests/numeric_views.rs` |  |
| `crates/render/tests/qa_TASK-M1-10.rs` | 11 | 1007 | 11 | 1 | 10 | `crates/render/tests/outcome_state.rs` |  |
| `crates/render/tests/qa_TASK-M1-12.rs` | 16 | 1297 | 16 | 0 | 16 | `crates/render/tests/debug_views.rs` |  |
| `crates/render/tests/qa_TASK-M1-14_independence.rs` | 4 | 687 | 4 | 1 | 3 | `crates/render/tests/colour_independence.rs` |  |
| `crates/render/tests/qa_TASK-M1-15.rs` | 1 | 108 | 1 | 0 | 1 | `crates/render/tests/observation_taps.rs` |  |
| `crates/render/tests/qa_TASK-M1-17.rs` | 3 | 652 | 3 | 0 | 3 | `crates/render/tests/not_yet_style.rs` |  |
| `crates/render/tests/qa_TASK-M1-18_r434.rs` | 4 | 407 | 4 | 0 | 4 | `crates/render/tests/graph_text.rs` |  |
| `crates/render/tests/qa_TASK-M1-20.rs` | 4 | 468 | 4 | 0 | 4 | `crates/render/tests/graph_text.rs` |  |
| `crates/render/tests/qa_TASK-M2-29.rs` | 5 | 426 | 5 | 0 | 5 | `crates/render/tests/preset_twins.rs` |  |
| `crates/render/tests/qa_TASK-M2-31.rs` | 5 | 540 | 5 | 0 | 5 | `crates/render/tests/field_ramp.rs` |  |
| `crates/render/tests/qa_TASK-M2-32.rs` | 14 | 1798 | 14 | 3 | 11 | `crates/render/tests/outcome_view.rs` |  |
| `crates/render/tests/qa_TASK-M2-33.rs` | 1 | 102 | 1 | 1 | 0 | `crates/render/tests/outcome_state.rs` |  |
| `crates/render/tests/qa_TASK-M2-34.rs` | 7 | 1087 | 7 | 3 | 4 | `crates/render/tests/presentation_no_hatch.rs` |  |
| `crates/render/tests/qa_TASK-M2-42.rs` | 5 | 378 | 5 | 0 | 5 | `crates/render/tests/pipeline_teardown.rs` |  |
| `crates/render/tests/qa_TASK-M3-05.rs` | 6 | 552 | 6 | 0 | 6 | `crates/render/tests/not_yet_style.rs` |  |
| `crates/render/tests/qa_TASK-M3-13.rs` | 3 | 178 | 3 | 0 | 3 | `crates/render/tests/diffusion_sentinel.rs` |  |
| `crates/render/tests/qa_TASK-M3-70.rs` | 8 | 803 | 8 | 0 | 8 | `crates/render/tests/drift_views.rs` |  |
| `crates/render/tests/qa_TASK-M3-73.rs` | 5 | 353 | 5 | 0 | 5 | `crates/render/tests/field_ramp_node.rs` |  |
| `crates/render/tests/qa_TASK-M7-02.rs` | 9 | 861 | 9 | 0 | 9 | `crates/render/tests/oklab_transcription.rs` |  |
| `crates/render/tests/qa_TASK-M7-03.rs` | 7 | 655 | 7 | 1 | 6 | `crates/render/tests/codegen.rs` |  |
| `crates/render/tests/qa_TASK-M7-04.rs` | 10 | 721 | 13 | 5 | 5 | `crates/render/tests/combiner.rs` | combiner_none_identity_qa_truth_table_mid_grey, combiner_none_identity_qa_truth_table_none_colour, combiner_replace_l_qa_default_l_is_b_rgb |
| `crates/render/tests/qa_TASK-M7-05.rs` | 13 | 1291 | 13 | 3 | 10 | `crates/render/tests/compaction_ramps.rs` |  |
| `crates/render/tests/qa_TASK-M7-08.rs` | 6 | 723 | 6 | 0 | 6 | `crates/render/tests/categorical_palette.rs` |  |
| `crates/render/tests/qa_TASK-M7-12.rs` | 5 | 641 | 5 | 0 | 5 | `crates/render/tests/stain_graph.rs` |  |
| `crates/render/tests/qa_TASK-M7-13.rs` | 8 | 847 | 8 | 2 | 6 | `crates/render/tests/registry_scan.rs` |  |
| `crates/render/tests/qa_TASK-M7-20.rs` | 10 | 1147 | 10 | 3 | 7 | `crates/render/tests/cvd.rs` |  |
| `crates/render/tests/qa_TASK-M7-27.rs` | 12 | 625 | 12 | 4 | 8 | `crates/render/tests/embed_record.rs` |  |
| `crates/render/tests/qa_TASK-M7-27_n_records.rs` | 4 | 272 | 4 | 1 | 3 | `crates/render/tests/embed_record.rs` |  |
| `crates/render/tests/qa_TASK-M7-28.rs` | 12 | 766 | 12 | 5 | 7 | `crates/render/tests/embed_tiled.rs` |  |
| `crates/render/tests/qa_TASK-M7-29.rs` | 10 | 713 | 10 | 0 | 10 | `crates/render/tests/embed_survives.rs` |  |
| `crates/render/tests/qa_TASK-M7-29_present.rs` | 6 | 411 | 6 | 1 | 5 | `crates/render/tests/embed_survives.rs` |  |
| `crates/render/tests/qa_TASK-M7-30.rs` | 6 | 322 | 6 | 0 | 6 | `crates/render/tests/embed_tiled.rs` |  |
| `crates/render/tests/qa_TASK-M7-30_definition.rs` | 4 | 360 | 4 | 0 | 4 | `crates/render/tests/embed_hybrid.rs` |  |
| `crates/render/tests/qa_TASK-M7-54.rs` | 18 | 1179 | 18 | 4 | 14 | `crates/render/tests/print_graph_model.rs` |  |
| `crates/render/tests/qa_TASK-M7-54_blank.rs` | 1 | 88 | 1 | 0 | 1 | `crates/render/tests/pipeline_teardown.rs` |  |
| `crates/render/tests/qa_TASK-M7-54_breaks.rs` | 1 | 116 | 1 | 0 | 1 | `crates/render/tests/node_declarations.rs` |  |
| `crates/render/tests/qa_TASK-M7-54_comments.rs` | 2 | 156 | 2 | 0 | 2 | `crates/render/tests/preset_load.rs` |  |
| `crates/render/tests/qa_TASK-M7-54_fix.rs` | 2 | 274 | 2 | 0 | 2 | `crates/render/tests/print_registry_check.rs` |  |
| `crates/render/tests/qa_TASK-M7-54_lex.rs` | 3 | 201 | 3 | 0 | 3 | `crates/render/tests/print_registry_entries.rs` |  |
| `crates/render/tests/qa_TASK-M7-54_names.rs` | 2 | 223 | 2 | 0 | 2 | `crates/render/tests/outcome_palette_source.rs` |  |
| `crates/render/tests/qa_TASK-M7-75.rs` | 2 | 353 | 2 | 0 | 2 | `crates/render/tests/loop_bound.rs` |  |

Per test:

- `crates/render/tests/qa_TASK-M1-03.rs`
  - `qa_prelude_generated_by_the_layout_step` DELETE? `crates/render/tests/prelude.rs:prelude_generated_by_the_layout_step` (same name without qa prefix)
  - `qa_prelude_generated_custom_node_compiles` DELETE? `crates/render/tests/prelude.rs:prelude_generated_custom_node_calling_ramp_viridis_compiles` (name overlap 0.62)
  - `qa_prelude_luts_ramps_at_the_published_stops` MOVE `crates/render/tests/prelude.rs`
  - `qa_range_norm_cpu_reference_vs_shader` MOVE `crates/render/tests/prelude.rs`
  - `qa_dbg_helpers_cat` MOVE `crates/render/tests/prelude.rs`
  - `qa_dbg_helpers_flag_hash_lin_log` MOVE `crates/render/tests/prelude.rs`
  - `qa_dbg_helpers_hash_shows_change` MOVE `crates/render/tests/prelude.rs`
  - `qa_dbg_helpers_sentinel` MOVE `crates/render/tests/prelude.rs`
  - `qa_dbg_helpers_sentinel_view_hatches_nan` MOVE `crates/render/tests/prelude.rs`
  - `qa_dbg_helpers_hatch_pattern` DELETE? `crates/render/tests/prelude.rs:dbg_helpers_hatch_pattern` (same name without qa prefix)
  - `qa_dbg_helpers_hatch_collides_with_no_palette_entry` DELETE? `crates/render/tests/prelude.rs:dbg_helpers_hatch_collides_with_no_palette_entry` (same name without qa prefix)
  - `qa_hatch_clear_of_every_colour_composition_lut` MOVE `crates/render/tests/prelude.rs`
- `crates/render/tests/qa_TASK-M1-04.rs`
  - `qa_backbone_no_wiring_reorders_it_or_feeds_post_back` MOVE `crates/render/tests/assemble.rs`
  - `qa_backbone_shade_runs_in_backbone_order` MOVE `crates/render/tests/assemble.rs`
  - `qa_backbone_none_is_the_identity` MOVE `crates/render/tests/assemble.rs`
  - `qa_backbone_field_inputs_arrive_by_port` MOVE `crates/render/tests/assemble.rs`
  - `qa_one_path_a_builtin_is_a_custom_of_its_text` DELETE? `crates/render/tests/assemble.rs:one_path_a_builtin_is_assembled_as_a_custom_of_its_text` (name overlap 0.82)
  - `qa_custom_reads_any_tier_by_member_access` MOVE `crates/render/tests/assemble.rs`
  - `qa_assemble_field_set_is_what_the_stain_reads` DELETE? `crates/render/tests/assemble.rs:assemble_field_set_is_the_stains_reads` (name overlap 0.67)
  - `qa_assemble_field_set_missing_a_read_field_is_refused` DELETE? `crates/render/tests/assemble.rs:assemble_field_set_a_stain_missing_a_field_it_reads_is_refused` (name overlap 0.64)
  - `qa_assemble_field_set_an_ftle_stain_loads_only_ftles_members` MOVE `crates/render/tests/assemble.rs`
  - `qa_slot_colour_is_vec3_and_brightness_is_f32` MOVE `crates/render/tests/assemble.rs`
  - `qa_canonical_hash_one_graph_built_differently_hashes_equal` MOVE `crates/render/tests/assemble.rs`
  - `qa_canonical_hash_different_graphs_hash_differently` DELETE? `crates/render/tests/assemble.rs:canonical_hash_different_graphs_hash_differently` (same name without qa prefix)
  - `qa_canonical_hash_the_text_is_the_defined_form` DELETE? `crates/render/tests/assemble.rs:canonical_hash_the_text_is_the_defined_form` (same name without qa prefix)
  - `qa_declaration_the_format_parses_and_refuses` MOVE `crates/render/tests/assemble.rs`
  - `qa_declaration_input_counts_per_kind` MOVE `crates/render/tests/assemble.rs`
  - `qa_declaration_a_uniform_reaches_the_gpu` MOVE `crates/render/tests/assemble.rs`
- `crates/render/tests/qa_TASK-M1-05.rs`
  - `runtime_snippet_qa_runtime_made_colour_leaves_sim_buffers` MOVE `crates/render/tests/pipeline_runtime.rs`
  - `fragment_cache_qa_fnv1a_key_hits_and_async_swap` MOVE `crates/render/tests/pipeline_runtime.rs`
  - `fragment_cache_qa_failed_compile_keeps_previous` DELETE? `crates/render/tests/pipeline_runtime.rs:fragment_cache_failed_compile_keeps_previous_pipeline` (name overlap 0.86)
  - `node_failure_isolation_qa_middle_of_three_edited_nodes` MOVE `crates/render/tests/pipeline_runtime.rs`
  - `debug_bake_qa_views_on_selection_compositor_at_startup` MOVE `crates/render/tests/pipeline_runtime.rs`
  - `debug_bake_qa_view_keys_clear_of_node_ids` MOVE `crates/render/tests/pipeline_runtime.rs`
  - `frame_record_qa_n_frames_n_schema_v1_lines` MOVE `crates/render/tests/pipeline_runtime.rs`
- `crates/render/tests/qa_TASK-M1-05_shared.rs`
  - `fragment_cache_qa_hits_of_one_pipeline_keep_their_own_params` MOVE `crates/render/src/pipeline_cache.rs`
  - `fragment_cache_qa_prepares_survive_queued_requests_ending_in_a_request` MOVE `crates/render/src/pipeline_cache.rs`
  - `fragment_cache_qa_prepares_survive_queued_requests_ending_in_a_hit` MOVE `crates/render/src/pipeline_cache.rs`
- `crates/render/tests/qa_TASK-M1-07.rs`
  - `qa_wgsl_flip_is_one_minus_frag_y_over_h` MOVE `crates/render/tests/coords.rs`
  - `qa_rust_twin_is_the_same_flip` MOVE `crates/render/tests/coords.rs`
  - `qa_uv_screen_draws_the_post_flip_uv` MOVE `crates/render/tests/coords.rs`
  - `qa_uv_preset_reconstruction_from_first_principles` MOVE `crates/render/tests/coords.rs`
  - `qa_uv_preset_reconstruction_global_form_depth_sweep` MOVE `crates/render/tests/coords.rs`
  - `qa_uv_preset_reconstruction_global_form_bands_on_the_gpu` MOVE `crates/render/tests/coords.rs`
  - `qa_delta_mode_draws_the_normalised_offset` DELETE? `crates/render/tests/coords.rs:delta_mode_draws_normalised_offset` (name overlap 0.83)
  - `qa_coordinate_view_two_modes` MOVE `crates/render/tests/coords.rs`
  - `qa_export_orientation_rows_unreversed` MOVE `crates/render/tests/coords.rs`
  - `qa_export_orientation_of_the_coordinate_view` MOVE `crates/render/tests/coords.rs`
- `crates/render/tests/qa_TASK-M1-07_ctx.rs`
  - `qa_ctx_ic_and_screen_quad_lanes_in_one_module` MOVE `crates/render/tests/structural.rs`
- `crates/render/tests/qa_TASK-M1-08.rs`
  - `qa_gen009_every_ledger_field_is_a_debug_colour_entry` MOVE `crates/render/tests/synthetic.rs`
  - `qa_gen009_hand_written_and_generated_debug_share_one_scan` MOVE `crates/render/tests/synthetic.rs`
  - `qa_gen009_scan_refuses_ambiguous_debug_and_unslotted_files` MOVE `crates/render/tests/synthetic.rs`
  - `qa_tool020_each_view_assembles_reading_only_its_field` MOVE `crates/render/tests/synthetic.rs`
  - `qa_rq227_assembler_refuses_unfilled_or_bypassing_ic_reads` MOVE `crates/render/tests/synthetic.rs`
  - `qa_rq227_rq228_ctx_ic_and_shadow_drawn_per_sample` MOVE `crates/render/tests/synthetic.rs`
- `crates/render/tests/qa_TASK-M1-09.rs`
  - `qa_debug_fields_raw_failed_zero_is_the_ramp_colour_of_zero` DELETE? `crates/render/tests/numeric_views.rs:debug_fields_raw_failed_state_zero_renders_the_ramp_colour_of_zero` (name overlap 0.75)
  - `qa_debug_fields_raw_ftle_nan_is_hatched` MOVE `crates/render/tests/numeric_views.rs`
  - `qa_diffusion_invalid_fit_reads_nan_and_is_hatched` MOVE `crates/render/tests/numeric_views.rs`
  - `qa_diffusion_invalid_fit_sentinels_round_trip_and_show_literally` DELETE? `crates/render/tests/numeric_views.rs:diffusion_invalid_fit_sentinels_round_trip_and_render_literally` (name overlap 0.80)
  - `qa_f16_scalar_views_round_trip_within_f16_eps` MOVE `crates/render/tests/numeric_views.rs`
  - `qa_f16_scalar_views_d_min_unset_is_grey_nan_hatched` MOVE `crates/render/tests/numeric_views.rs`
  - `qa_field_ramp_invalid_lane_and_override` MOVE `crates/render/tests/numeric_views.rs`
  - `qa_cyclic_view_places_whole_turns_together` MOVE `crates/render/tests/numeric_views.rs`
- `crates/render/tests/qa_TASK-M1-10.rs`
  - `qa_col002_each_class_renders_its_section_1_4_colour` MOVE `crates/render/tests/outcome_state.rs`
  - `qa_col002_editing_each_swatch_changes_only_its_class` MOVE `crates/render/tests/outcome_state.rs`
  - `qa_render017_running_samples_are_coloured` MOVE `crates/render/tests/outcome_state.rs`
  - `qa_tool022_detail_view_reads_detail_per_state` MOVE `crates/render/tests/outcome_state.rs`
  - `qa_tool022_outcome_escapes_of_different_bodies_differ` MOVE `crates/render/tests/outcome_state.rs`
  - `qa_col004_detail_legend_switches_per_state` DELETE? `crates/render/tests/outcome_state.rs:detail_legend_per_state` (name overlap 0.67)
  - `qa_col004_detail_legend_is_1_based` MOVE `crates/render/tests/outcome_state.rs`
  - `qa_col004_detail_legend_names_no_pair_id` MOVE `crates/render/tests/outcome_state.rs`
  - `qa_tool021_state_round_trips_with_six_distinct_colours` MOVE `crates/render/tests/outcome_state.rs`
  - `qa_col062_proposed_swatches_match_section_1_4s_figures` MOVE `crates/render/tests/outcome_state.rs`
  - `qa_col062_each_swatch_is_the_farthest_8_bit_colour` MOVE `crates/render/tests/outcome_state.rs`
- `crates/render/tests/qa_TASK-M1-12.rs`
  - `qa_live_shape_mode0_is_half_n_plus_one_of_the_shape_point` MOVE `crates/render/tests/debug_views.rs`
  - `qa_norm_n_within_tolerance_on_the_landmarks` MOVE `crates/render/tests/debug_views.rs`
  - `qa_live_shape_hatches_undefined_values` MOVE `crates/render/tests/debug_views.rs`
  - `qa_live_shape_mode1_is_twilight_of_theta` MOVE `crates/render/tests/debug_views.rs`
  - `qa_derived_orbit_count_and_retrograde_exact` MOVE `crates/render/tests/debug_views.rs`
  - `qa_derived_reduced_crossing_count_exact` MOVE `crates/render/tests/debug_views.rs`
  - `qa_derived_ftle_finalised` MOVE `crates/render/tests/debug_views.rs`
  - `qa_derived_current_drift_is_h_minus_e0` MOVE `crates/render/tests/debug_views.rs`
  - `qa_accumulator_running_ftle_and_welford_slope` MOVE `crates/render/tests/debug_views.rs`
  - `qa_word_hash_is_the_limb_fold` MOVE `crates/render/tests/debug_views.rs`
  - `qa_last_symbol_hatches_the_empty_and_truncated_word` MOVE `crates/render/tests/debug_views.rs`
  - `qa_word_symbol_at_k_is_the_reduced_sequence` MOVE `crates/render/tests/debug_views.rs`
  - `qa_ternary_masses_scaled_by_max` MOVE `crates/render/tests/debug_views.rs`
  - `qa_vector_fields_offer_both_reductions` MOVE `crates/render/tests/debug_views.rs`
  - `qa_t_dmin_step_roundtrips_in_the_fragment` MOVE `crates/render/tests/debug_views.rs`
  - `qa_accumulator_drift_max_vs_final_tells_secular_from_transient` MOVE `crates/render/tests/debug_views.rs`
- `crates/render/tests/qa_TASK-M1-14_independence.rs`
  - `qa_m1_14_independence_slice_meets_every_pair` MOVE `crates/render/tests/colour_independence.rs`
  - `qa_m1_14_independence_edge_maps_agree` DELETE? `crates/render/tests/colour_independence.rs:colour_independence_edge_maps_agree` (name overlap 0.80)
  - `qa_m1_14_independence_modes_are_section_4_1` MOVE `crates/render/tests/colour_independence.rs`
  - `qa_m1_14_independence_modes_rank_failures_zero` MOVE `crates/render/tests/colour_independence.rs`
- `crates/render/tests/qa_TASK-M1-15.rs`
  - `qa_m1_15_debug_views_bind_the_payload_read_only` MOVE `crates/render/tests/observation_taps.rs`
- `crates/render/tests/qa_TASK-M1-17.rs`
  - `qa_not_yet_style_one_stipple_in_every_view` MOVE `crates/render/tests/not_yet_style.rs`
  - `qa_ramp_coolwarm_stops_midpoints_and_neutral` MOVE `crates/render/tests/not_yet_style.rs`
  - `qa_k0_v0_viridis_increasing_dark_minimum` MOVE `crates/render/tests/not_yet_style.rs`
- `crates/render/tests/qa_TASK-M1-18_r434.rs`
  - `r434_qa_stipple_is_909090_dots_on_4e4e4e` MOVE `crates/render/tests/graph_text.rs`
  - `r434_qa_no_flat_colour_within_tau_of_a_block` MOVE `crates/render/tests/graph_text.rs`
  - `r434_qa_triple_swatches_apart_from_the_dot` MOVE `crates/render/tests/graph_text.rs`
  - `r433_qa_banding_bound_is_one_sixteenth` MOVE `crates/render/tests/graph_text.rs`
- `crates/render/tests/qa_TASK-M1-20.rs`
  - `qa_theta_view_is_twilight_at_fract_of_a_turn` MOVE `crates/render/tests/graph_text.rs`
  - `qa_theta_view_one_turn_apart_same_colour` MOVE `crates/render/tests/graph_text.rs`
  - `qa_theta_view_tiny_negative_wraps_to_the_top` MOVE `crates/render/tests/graph_text.rs`
  - `qa_theta_generated_header_is_cyclic_fixed` MOVE `crates/render/tests/graph_text.rs`
- `crates/render/tests/qa_TASK-M2-29.rs`
  - `qa_m229_ratio_is_the_definition` MOVE `crates/render/tests/preset_twins.rs`
  - `qa_m229_term_finite_in_every_association` MOVE `crates/render/tests/preset_twins.rs`
  - `qa_m229_f32_energy_flat_under_refinement` MOVE `crates/render/tests/preset_twins.rs`
  - `qa_m229_flatness_alone` MOVE `crates/render/tests/preset_twins.rs`
  - `qa_m229_small_binary_flat_under_refinement` MOVE `crates/render/tests/preset_twins.rs`
- `crates/render/tests/qa_TASK-M2-31.rs`
  - `qa_gpu_non_finite_views_draw_the_hatch` MOVE `crates/render/tests/field_ramp.rs`
  - `qa_gpu_non_finite_d_min_view_unset_first` MOVE `crates/render/tests/field_ramp.rs`
  - `qa_gpu_non_finite_d_min_ramp_unset_first` MOVE `crates/render/tests/field_ramp.rs`
  - `qa_gpu_non_finite_closure_min_view_unset_first` MOVE `crates/render/tests/field_ramp.rs`
  - `qa_gpu_non_finite_closure_min_ramp_unset_first` MOVE `crates/render/tests/field_ramp.rs`
- `crates/render/tests/qa_TASK-M2-32.rs`
  - `qa_m2_32_outcome_view_twin_and_rank` MOVE `crates/render/tests/outcome_view.rs`
  - `qa_m2_32_outcome_view_declared_sets` MOVE `crates/render/tests/outcome_view.rs`
  - `qa_m2_32_outcome_view_renders_failures_black_and_forbidden_hatched` MOVE `crates/render/tests/outcome_view.rs`
  - `qa_m2_32_oklab_variant_renders_its_swatches` DELETE? `crates/render/tests/outcome_view.rs:outcome_oklab_variant_renders_its_swatches` (name overlap 0.83)
  - `qa_m2_32_oklab_variant_edits_stay_in_their_set` DELETE? `crates/render/tests/outcome_view.rs:outcome_oklab_variant_edits_stay_in_their_set` (name overlap 0.88)
  - `qa_m2_32_oklab_variant_measures_r447` DELETE? `crates/render/tests/outcome_view.rs:outcome_oklab_variant_measures_r_447` (name overlap 0.60)
  - `qa_m2_32_separation_srgb` MOVE `crates/render/tests/outcome_view.rs`
  - `qa_m2_32_separation_variant` MOVE `crates/render/tests/outcome_view.rs`
  - `qa_m2_32_chart_class_validate_and_map` MOVE `crates/render/tests/outcome_view.rs`
  - `qa_m2_32_chart_class_latent_never_forbidden` MOVE `crates/render/tests/outcome_view.rs`
  - `qa_m2_32_chart_class_fill_and_bytes` MOVE `crates/render/tests/outcome_view.rs`
  - `qa_m2_32_goldens_outcome` MOVE `crates/render/tests/outcome_view.rs`
  - `qa_m2_32_goldens_known_escaper` MOVE `crates/render/tests/outcome_view.rs`
  - `qa_m2_32_forbidden_is_a_validity_predicate` MOVE `crates/render/tests/outcome_view.rs`
- `crates/render/tests/qa_TASK-M2-33.rs`
  - `qa_m2_33_swatch_labels_are_the_shown_names` DELETE? `crates/render/tests/outcome_state.rs:display_names_swatch_labels_are_the_modules` (name overlap 0.62)
- `crates/render/tests/qa_TASK-M2-34.rs`
  - `qa_m2_34_presentation_outcome_view` DELETE? `crates/render/tests/presentation_no_hatch.rs:presentation_no_hatch_outcome_view` (name overlap 0.60)
  - `qa_m2_34_presentation_field_ramps` DELETE? `crates/render/tests/presentation_no_hatch.rs:presentation_no_hatch_field_ramps` (name overlap 0.60)
  - `qa_m2_34_presentation_field_ramps_overridden` MOVE `crates/render/tests/presentation_no_hatch.rs`
  - `qa_m2_34_presentation_test_stain` DELETE? `crates/render/tests/presentation_no_hatch.rs:presentation_no_hatch_test_stain` (name overlap 0.60)
  - `qa_m2_34_presentation_debug_field_view_hatches` MOVE `crates/render/tests/presentation_no_hatch.rs`
  - `qa_m2_34_debug_view_styles_and_counts` MOVE `crates/render/tests/presentation_no_hatch.rs`
  - `qa_m2_34_debug_view_presentation_has_no_arm` MOVE `crates/render/tests/presentation_no_hatch.rs`
- `crates/render/tests/qa_TASK-M2-42.rs`
  - `qa_teardown_cache_drop_releases_with_work_queued` MOVE `crates/render/tests/pipeline_teardown.rs`
  - `qa_teardown_cache_drop_releases_when_idle` MOVE `crates/render/tests/pipeline_teardown.rs`
  - `qa_teardown_render_loop_drop_releases` MOVE `crates/render/tests/pipeline_teardown.rs`
  - `qa_teardown_bounded_drop_passes_a_quick_drop` MOVE `crates/render/tests/pipeline_teardown.rs`
  - `qa_teardown_children_exit_by_status` MOVE `crates/render/tests/pipeline_teardown.rs`
- `crates/render/tests/qa_TASK-M3-05.rs`
  - `qa_drift_zero_is_the_neutral` MOVE `crates/render/tests/not_yet_style.rs`
  - `qa_drift_lin_swap_and_log_palette` MOVE `crates/render/tests/not_yet_style.rs`
  - `qa_drift_uniforms_are_the_fields` MOVE `crates/render/tests/not_yet_style.rs`
  - `qa_drift_hatch_every_mode` MOVE `crates/render/tests/not_yet_style.rs`
  - `qa_drift_styling_every_mode` MOVE `crates/render/tests/not_yet_style.rs`
  - `qa_drift_predicates_in_the_shader` MOVE `crates/render/tests/not_yet_style.rs`
- `crates/render/tests/qa_TASK-M3-13.rs`
  - `qa_m3_13_diffusion_reads_t_end_step` MOVE `crates/render/tests/diffusion_sentinel.rs`
  - `qa_m3_13_diffusion_view_hatches_below_two` MOVE `crates/render/tests/diffusion_sentinel.rs`
  - `qa_m3_13_mean_y_view_viridis_fixed` MOVE `crates/render/tests/diffusion_sentinel.rs`
- `crates/render/tests/qa_TASK-M3-70.rs`
  - `qa_tool227_band_is_k_prime_of_the_rounding_scale` MOVE `crates/render/tests/drift_views.rs`
  - `qa_tool227_band_at_rest_and_without_reference` MOVE `crates/render/tests/drift_views.rs`
  - `qa_tool227_fresh_drift_inside_the_band_at_a_zero_reference` MOVE `crates/render/tests/drift_views.rs`
  - `qa_tool227_band_edge_compactions_and_non_finite` MOVE `crates/render/tests/drift_views.rs`
  - `qa_tool227_field_ramp_band_on_drifts_only` MOVE `crates/render/tests/drift_views.rs`
  - `qa_tool227_views_hand_the_suspect_styling_the_drift` MOVE `crates/render/tests/drift_views.rs`
  - `qa_tool227_gpu_near_zero_fresh_neutral_and_past_band_shows` MOVE `crates/render/tests/drift_views.rs`
  - `qa_tool227_scene_twin_ramp_reads_the_band` MOVE `crates/render/tests/drift_views.rs`
- `crates/render/tests/qa_TASK-M3-73.rs`
  - `qa_every_view_reading_the_ftle_states_it` MOVE `crates/render/tests/field_ramp_node.rs`
  - `qa_every_baked_catalogue_view_states_it` MOVE `crates/render/tests/field_ramp_node.rs`
  - `qa_statement_says_what_r976_requires` MOVE `crates/render/tests/field_ramp_node.rs`
  - `qa_silent_once_any_confirming_ruling_is_named` MOVE `crates/render/tests/field_ramp_node.rs`
  - `qa_one_copy_of_the_statement_in_the_workspace` MOVE `crates/render/tests/field_ramp_node.rs`
- `crates/render/tests/qa_TASK-M7-02.rs`
  - `qa_m7_02_rust_coefficients` MOVE `crates/render/tests/oklab_transcription.rs`
  - `qa_m7_02_doc_coefficients` MOVE `crates/render/tests/oklab_transcription.rs`
  - `qa_m7_02_wgsl_coefficients` MOVE `crates/render/tests/oklab_transcription.rs`
  - `qa_m7_02_f64_matches_ottossons_listing` MOVE `crates/render/tests/oklab_transcription.rs`
  - `qa_m7_02_published_pairs_white_black` MOVE `crates/render/tests/oklab_transcription.rs`
  - `qa_m7_02_srgb_transfer` MOVE `crates/render/tests/oklab_transcription.rs`
  - `qa_m7_02_oklch` MOVE `crates/render/tests/oklab_transcription.rs`
  - `qa_m7_02_round_trip_edges_cpu` MOVE `crates/render/tests/oklab_transcription.rs`
  - `qa_m7_02_wgsl_on_gpu` MOVE `crates/render/tests/oklab_transcription.rs`
- `crates/render/tests/qa_TASK-M7-03.rs`
  - `qa_param_schema_ranges_clamp_to_adopted` MOVE `crates/render/tests/codegen.rs`
  - `qa_param_schema_ranges_reach_the_uniform` DELETE? `crates/render/tests/codegen.rs:param_schema_ranges_reach_the_declaration` (name overlap 0.71)
  - `qa_codegen_deterministic_byte_identical` MOVE `crates/render/tests/codegen.rs`
  - `qa_codegen_deterministic_identity_stable_across_edit` MOVE `crates/render/tests/codegen.rs`
  - `qa_codegen_deterministic_comments_name_and_values` MOVE `crates/render/tests/codegen.rs`
  - `qa_codegen_deterministic_params_are_uniforms` MOVE `crates/render/tests/codegen.rs`
  - `qa_codegen_deterministic_slider_rebinds_and_draws` MOVE `crates/render/tests/codegen.rs`
- `crates/render/tests/qa_TASK-M7-04.rs`
  - `combiner_replace_l_qa_defaults_are_zero_and_one` MOVE `crates/render/tests/combiner.rs`
  - `combiner_replace_l_qa_ab_bit_stable` MOVE `crates/render/tests/combiner.rs`
  - `combiner_replace_l_qa_default_l_is_b` DELETE? `crates/render/tests/combiner.rs:combiner_replace_l_default_l_is_b` (name overlap 1.00)
  - `combiner_replace_l_qa_range_maps_the_ends` DELETE? `crates/render/tests/combiner.rs:combiner_replace_l_range_maps_the_ends` (name overlap 1.00)
  - `combiner_replace_l_qa_multiply_is_linear_rgb_times_b` DELETE? `crates/render/tests/combiner.rs:combiner_replace_l_wgsl_multiply_is_rgb_times_b` (name overlap 0.80)
  - `combiner_l_ownership_qa_regardless_of_colour` MOVE `crates/render/tests/combiner.rs`
  - `combiner_none_identity_qa_truth_table` DELETE? `crates/render/tests/combiner.rs:combiner_none_identity_truth_table` (name overlap 1.00)
  - `combiner_none_identity_qa_gpu_table` DELETE? `crates/render/tests/combiner.rs:combiner_none_identity_truth_table` (name overlap 0.67)
  - `combiner_replace_l_qa_gpu_range` MOVE `crates/render/tests/combiner.rs`
  - `combiner_replace_l_qa_shipped_defaults` MOVE `crates/render/tests/combiner.rs`
- `crates/render/tests/qa_TASK-M7-05.rs`
  - `qa_compaction_forms_known_answers` MOVE `crates/render/tests/compaction_ramps.rs`
  - `qa_compaction_forms_monotone_with_no_x_max` MOVE `crates/render/tests/compaction_ramps.rs`
  - `qa_compaction_forms_on_the_gpu` DELETE? `crates/render/tests/compaction_ramps.rs:compaction_forms_on_the_gpu_match_the_twins` (name overlap 0.71)
  - `qa_compaction_forms_log_styles_the_sentinel` DELETE? `crates/render/tests/compaction_ramps.rs:compaction_forms_log_styles_the_sentinel` (same name without qa prefix)
  - `qa_default_ramps_by_field_role` DELETE? `crates/render/tests/compaction_ramps.rs:default_ramps_follow_field_role` (name overlap 0.67)
  - `qa_default_ramps_t_end_white_is_early` MOVE `crates/render/tests/compaction_ramps.rs`
  - `qa_default_ramps_ftle_white_is_high` MOVE `crates/render/tests/compaction_ramps.rs`
  - `qa_ledger_scale_restyle_restyles` MOVE `crates/render/tests/compaction_ramps.rs`
  - `qa_ledger_scale_restyle_leaves_the_sim_buffer` MOVE `crates/render/tests/compaction_ramps.rs`
  - `qa_field_either_role_ftle` MOVE `crates/render/tests/compaction_ramps.rs`
  - `qa_field_either_role_any_field` MOVE `crates/render/tests/compaction_ramps.rs`
  - `qa_default_ramps_diverging_x0_from_the_register` MOVE `crates/render/tests/compaction_ramps.rs`
  - `qa_ramp_kinds_hold_their_ends` MOVE `crates/render/tests/compaction_ramps.rs`
- `crates/render/tests/qa_TASK-M7-08.rs`
  - `categorical_palette_qa_generators_from_their_definitions` MOVE `crates/render/tests/categorical_palette.rs`
  - `categorical_palette_qa_state_and_detail_take_section_1_4` MOVE `crates/render/tests/categorical_palette.rs`
  - `golden_angle_adjacency_qa_consecutive_classes_up_to_96` MOVE `crates/render/tests/categorical_palette.rs`
  - `categorical_filter_qa_mute_values_are_one_hook` MOVE `crates/render/tests/categorical_palette.rs`
  - `categorical_filter_qa_mute_structure` MOVE `crates/render/tests/categorical_palette.rs`
  - `categorical_filter_qa_state_map_filters` MOVE `crates/render/tests/categorical_palette.rs`
- `crates/render/tests/qa_TASK-M7-12.rs`
  - `qa_wiring_each_slot_absent_and_each_chain_length_draws_the_pipeline` MOVE `crates/render/tests/stain_graph.rs`
  - `qa_fanout_one_source_feeds_five_consumers` MOVE `crates/render/tests/stain_graph.rs`
  - `qa_margin_node_has_two_field_ins_and_draws_their_difference` MOVE `crates/render/tests/stain_graph.rs`
  - `qa_invalid_node_lists_render_one_flat_fallback` MOVE `crates/render/tests/stain_graph.rs`
  - `qa_fallback_is_told_from_the_reserved_colours` MOVE `crates/render/tests/stain_graph.rs`
- `crates/render/tests/qa_TASK-M7-13.rs`
  - `qa_registry_scan_each_directory_registers_an_added_file` MOVE `crates/render/tests/registry_scan.rs`
  - `qa_registry_scan_a_runtime_custom_joins_as_a_file_does` MOVE `crates/render/tests/registry_scan.rs`
  - `qa_registry_scan_the_compositor_is_absent` MOVE `crates/render/tests/registry_scan.rs`
  - `qa_registry_slots_an_occupant_is_valid_only_in_its_slot` MOVE `crates/render/tests/registry_scan.rs`
  - `qa_registry_slots_every_entry_carries_its_six_fields` DELETE? `crates/render/tests/registry_scan.rs:registry_slots_every_entry_has_six_fields` (name overlap 0.67)
  - `qa_registry_input_domains_every_entry_has_them` MOVE `crates/render/tests/registry_scan.rs`
  - `qa_registry_input_domains_a_wired_input_takes_its_fields_range` MOVE `crates/render/tests/registry_scan.rs`
  - `qa_registry_input_domains_one_finite_end_is_given_none` DELETE? `crates/render/tests/registry_scan.rs:registry_input_domains_one_finite_end_is_unruled` (name overlap 0.70)
- `crates/render/tests/qa_TASK-M7-20.rs`
  - `qa_cvd_simulation_r383_lms_is_the_quoted_product` MOVE `crates/render/tests/cvd.rs`
  - `qa_cvd_simulation_goldens_are_r383s_construction` MOVE `crates/render/tests/cvd.rs`
  - `qa_cvd_simulation_dd_colouring_transcription_is_r383s` MOVE `crates/render/tests/cvd.rs`
  - `qa_cvd_simulation_mirror_is_r383s_construction_off_the_lattice` MOVE `crates/render/tests/cvd.rs`
  - `qa_cvd_simulation_has_the_methods_properties` MOVE `crates/render/tests/cvd.rs`
  - `qa_cvd_simulation_achrom_is_grey_exactly` DELETE? `crates/render/tests/cvd.rs:cvd_simulation_achrom_is_grey_exactly` (same name without qa prefix)
  - `qa_cvd_modes_the_pass_runs_each_of_the_five_by_its_code` MOVE `crates/render/tests/cvd.rs`
  - `qa_cvd_modes_are_the_specs_five` DELETE? `crates/render/tests/cvd.rs:cvd_modes_are_the_display_windows_five` (name overlap 0.62)
  - `qa_cvd_simulation_prelinearisation_is_detected` DELETE? `crates/render/tests/cvd.rs:cvd_simulation_prelinearisation_is_detected` (same name without qa prefix)
  - `qa_cvd_hatch_distinct_the_proposals_figures_reproduce` MOVE `crates/render/tests/cvd.rs`
- `crates/render/tests/qa_TASK-M7-27.rs`
  - `embed_record_version_qa_new_record_is_not_prototype` DELETE? `crates/render/tests/embed_record.rs:embed_record_magic_is_not_prototype` (name overlap 0.62)
  - `embed_record_version_qa_other_layout_is_read_not_checked` MOVE `crates/render/tests/embed_record.rs`
  - `embed_record_crc_qa_bytes_are_section_2_by_hand` MOVE `crates/render/tests/embed_record.rs`
  - `embed_record_crc_qa_hand_built_records_decode` MOVE `crates/render/tests/embed_record.rs`
  - `embed_record_crc_qa_every_single_byte_corruption_discards_only_its_record` MOVE `crates/render/tests/embed_record.rs`
  - `embed_record_crc_qa_section_2_discard_reasons` DELETE? `crates/render/tests/embed_record.rs:embed_record_crc_discard_reasons` (name overlap 0.83)
  - `embed_record_crc_qa_flags_bits_are_section_2` MOVE `crates/render/tests/embed_record.rs`
  - `embed_record_version_qa_magic_proposal_is_section_2` MOVE `crates/render/tests/embed_record.rs`
  - `embed_tile_side_qa_measured_382_b_record` DELETE? `crates/render/tests/embed_record.rs:embed_tile_side_measured_382_b_record` (name overlap 1.00)
  - `embed_tile_side_qa_formula_over_range_rgb_and_alpha` MOVE `crates/render/tests/embed_record.rs`
  - `embed_tile_side_qa_reproduces_section_7_table` DELETE? `crates/render/tests/embed_record.rs:embed_tile_side_reproduces_section_7_table` (name overlap 1.00)
  - `embed_tile_side_qa_bit_order_and_placement` MOVE `crates/render/tests/embed_record.rs`
- `crates/render/tests/qa_TASK-M7-27_n_records.rs`
  - `embed_tile_side_qa_n_records_counts_rgb_plane_only` DELETE? `crates/render/tests/embed_record.rs:embed_record_n_records_counts_rgb_plane` (name overlap 0.60)
  - `embed_tile_side_qa_alpha_count_at_128` MOVE `crates/render/tests/embed_record.rs`
  - `embed_tile_side_qa_report_pristine_128_is_9_of_9` MOVE `crates/render/tests/embed_record.rs`
  - `embed_tile_side_qa_report_alpha_stripped_512_is_225_of_225` MOVE `crates/render/tests/embed_record.rs`
- `crates/render/tests/qa_TASK-M7-28.rs`
  - `embed_outcomes_qa_own_crc_is_pngs` MOVE `crates/render/tests/embed_tiled.rs`
  - `embed_rgb_alpha_qa_tiles_hold_doc_records` DELETE? `crates/render/tests/embed_tiled.rs:embed_rgb_alpha_tiles_hold_whole_records` (name overlap 0.75)
  - `embed_rgb_alpha_qa_stripped_rgb_alone_recovers` DELETE? `crates/render/tests/embed_tiled.rs:embed_rgb_alpha_stripped_rgb_alone_recovers` (name overlap 1.00)
  - `embed_rgb_alpha_qa_alpha_is_systematic_copy` MOVE `crates/render/tests/embed_tiled.rs`
  - `embed_majority_vote_qa_consistent_minority_loses` MOVE `crates/render/tests/embed_tiled.rs`
  - `embed_majority_vote_qa_vote_is_per_byte` MOVE `crates/render/tests/embed_tiled.rs`
  - `embed_majority_vote_qa_alpha_records_join_the_vote` MOVE `crates/render/tests/embed_tiled.rs`
  - `embed_majority_vote_qa_damaged_records_are_discarded_whole` MOVE `crates/render/tests/embed_tiled.rs`
  - `embed_outcomes_qa_plain_image_is_none` DELETE? `crates/render/tests/embed_tiled.rs:embed_outcomes_plain_image_is_none` (name overlap 1.00)
  - `embed_outcomes_qa_all_records_corrupted_is_corrupt` DELETE? `crates/render/tests/embed_tiled.rs:embed_outcomes_all_records_corrupted_is_corrupt` (name overlap 1.00)
  - `embed_outcomes_qa_valid_is_recovered_with_report` DELETE? `crates/render/tests/embed_tiled.rs:embed_outcomes_valid_is_recovered_with_report` (name overlap 1.00)
  - `embed_outcomes_qa_three_on_one_image` MOVE `crates/render/tests/embed_tiled.rs`
- `crates/render/tests/qa_TASK-M7-29.rs`
  - `embed_searches_qa_section_4_example` MOVE `crates/render/tests/embed_survives.rs`
  - `embed_searches_qa_crop_37px` MOVE `crates/render/tests/embed_survives.rs`
  - `embed_searches_qa_every_transform_and_decimation` MOVE `crates/render/tests/embed_survives.rs`
  - `embed_searches_qa_upscale_rotate_crop_together` MOVE `crates/render/tests/embed_survives.rs`
  - `embed_searches_qa_crc_is_the_oracle` MOVE `crates/render/tests/embed_survives.rs`
  - `embed_searches_qa_averaging_is_not_recovered` MOVE `crates/render/tests/embed_survives.rs`
  - `embed_survives_qa_property` MOVE `crates/render/tests/embed_survives.rs`
  - `embed_survives_qa_list_with_counts` MOVE `crates/render/tests/embed_survives.rs`
  - `embed_survives_qa_max_pixel_delta_1_at_the_extremes` MOVE `crates/render/tests/embed_survives.rs`
  - `embed_survives_qa_alpha_side_is_57` MOVE `crates/render/tests/embed_survives.rs`
- `crates/render/tests/qa_TASK-M7-29_present.rs`
  - `embed_searches_qa_corrupted_records_under_a_transform_are_corrupt` MOVE `crates/render/tests/embed_survives.rs`
  - `embed_searches_qa_magic_on_the_writer_grid_is_present` MOVE `crates/render/tests/embed_survives.rs`
  - `embed_searches_qa_magic_off_the_writer_grid_is_none` DELETE? `crates/render/tests/embed_survives.rs:embed_searches_magic_alone_off_the_writer_grid_is_no_state` (name overlap 0.67)
  - `embed_searches_qa_plain_images_are_none_in_every_view` MOVE `crates/render/tests/embed_survives.rs`
  - `embed_searches_qa_plain_images_regression_run_43689455720` MOVE `crates/render/tests/embed_survives.rs`
  - `embed_searches_qa_plain_images_skip_is_narrow` MOVE `crates/render/tests/embed_survives.rs`
- `crates/render/tests/qa_TASK-M7-30.rs`
  - `embed_hybrid_rotation_qa_angles_at_256_rgb_only_padded` MOVE `crates/render/tests/embed_tiled.rs`
  - `embed_hybrid_rotation_qa_angles_at_1024` MOVE `crates/render/tests/embed_tiled.rs`
  - `embed_hybrid_rotation_qa_angles_non_square` MOVE `crates/render/tests/embed_tiled.rs`
  - `embed_hybrid_rotation_qa_one_tile_no_slack` MOVE `crates/render/tests/embed_tiled.rs`
  - `embed_hybrid_rotation_qa_tiled_does_not_survive_rotation` MOVE `crates/render/tests/embed_tiled.rs`
  - `embed_hybrid_rotation_qa_survives_localised_damage_then_rotation` MOVE `crates/render/tests/embed_tiled.rs`
- `crates/render/tests/qa_TASK-M7-30_definition.rs`
  - `embed_hybrid_rotation_qa_layout_every_block_pixel_is_the_tiled_layout` MOVE `crates/render/tests/embed_hybrid.rs`
  - `embed_hybrid_rotation_qa_layout_writes_nothing_outside_the_grids` MOVE `crates/render/tests/embed_hybrid.rs`
  - `embed_hybrid_rotation_qa_report_angle_direction` MOVE `crates/render/tests/embed_hybrid.rs`
  - `embed_hybrid_rotation_qa_report_k_is_the_one_written` MOVE `crates/render/tests/embed_hybrid.rs`
- `crates/render/tests/qa_TASK-M7-54.rs`
  - `qa_print_doc_linocut_is_jcs_and_round_trips` MOVE `crates/render/tests/print_graph_model.rs`
  - `qa_print_jcs_sorts_by_utf16` MOVE `crates/render/tests/print_graph_model.rs`
  - `qa_print_jcs_numbers` MOVE `crates/render/tests/print_graph_model.rs`
  - `qa_print_equal_graphs_serialise_equal` MOVE `crates/render/tests/print_graph_model.rs`
  - `qa_print_dollar_references_resolve` MOVE `crates/render/tests/print_graph_model.rs`
  - `qa_print_missing_setting_named` DELETE? `crates/render/tests/print_graph_model.rs:print_graph_model_missing_setting_named` (name overlap 0.67)
  - `qa_print_preset_node_is_a_subgraph` MOVE `crates/render/tests/print_graph_model.rs`
  - `qa_print_self_including_preset_names_the_cycle` DELETE? `crates/render/tests/print_graph_model.rs:print_graph_model_self_including_preset_names_cycle` (name overlap 0.67)
  - `qa_print_editor_positions_refused` MOVE `crates/render/tests/print_graph_model.rs`
  - `qa_print_port_type_matrix` MOVE `crates/render/tests/print_graph_model.rs`
  - `qa_print_unconnected_inputs_take_declared_defaults` DELETE? `crates/render/tests/print_port_types.rs:print_port_types_unconnected_inputs_take_defaults` (name overlap 0.62)
  - `qa_print_ports_are_typed` MOVE `crates/render/tests/print_graph_model.rs`
  - `qa_print_entry_lacking_any_field_fails` MOVE `crates/render/tests/print_graph_model.rs`
  - `qa_print_render_is_print_source` DELETE? `crates/render/tests/print_registry_entries.rs:print_registry_entries_render_is_print_source` (name overlap 0.67)
  - `qa_print_two_node_module_compiles` MOVE `crates/render/tests/print_graph_model.rs`
  - `qa_print_stain_codegen_refuses_print_passes` MOVE `crates/render/tests/print_graph_model.rs`
  - `qa_print_check_refuses_out_of_range_through_settings` MOVE `crates/render/tests/print_graph_model.rs`
  - `qa_print_parameter_needs_range_and_unit` MOVE `crates/render/tests/print_graph_model.rs`
- `crates/render/tests/qa_TASK-M7-54_blank.rs`
  - `qa_declaration_lines_opened_by_wgsl_blankspace` MOVE `crates/render/tests/pipeline_teardown.rs`
- `crates/render/tests/qa_TASK-M7-54_breaks.rs`
  - `qa_print_helpers_after_a_line_comment_ended_by_each_wgsl_line_break` MOVE `crates/render/tests/node_declarations.rs`
- `crates/render/tests/qa_TASK-M7-54_comments.rs`
  - `qa_print_use_after_a_comment_ending_in_a_dot_is_the_helper` MOVE `crates/render/tests/preset_load.rs`
  - `qa_print_member_after_a_dot_and_a_comment_stays_a_member` MOVE `crates/render/tests/preset_load.rs`
- `crates/render/tests/qa_TASK-M7-54_fix.rs`
  - `qa_print_two_nodes_of_a_helper_bearing_type_compile` MOVE `crates/render/tests/print_registry_check.rs`
  - `qa_print_preset_unconnected_output_passes_the_picture_through` MOVE `crates/render/tests/print_registry_check.rs`
- `crates/render/tests/qa_TASK-M7-54_lex.rs`
  - `qa_print_run_after_a_nested_comments_inner_close_is_no_run` MOVE `crates/render/tests/print_registry_entries.rs`
  - `qa_print_member_after_a_nested_comment_stays_a_member` MOVE `crates/render/tests/print_registry_entries.rs`
  - `qa_print_unclosed_nested_comment_is_refused` MOVE `crates/render/tests/print_registry_entries.rs`
- `crates/render/tests/qa_TASK-M7-54_names.rs`
  - `qa_print_admitted_names_generate_a_valid_module` MOVE `crates/render/tests/outcome_palette_source.rs`
  - `qa_print_unholdable_passes_refused` MOVE `crates/render/tests/outcome_palette_source.rs`
- `crates/render/tests/qa_TASK-M7-75.rs`
  - `qa_margin_draws_r962_grey_ramp_over_the_whole_line` MOVE `crates/render/tests/loop_bound.rs`
  - `qa_margin_carries_no_provisional_mark` MOVE `crates/render/tests/loop_bound.rs`

#### validation: 76 qa files, 23237 lines, 12 delete candidates, 261 to move

| qa file | tests | lines | controls | delete? | move | target (behaviour-named) | foreign controls |
|---|---:|---:|---:|---:|---:|---|---|
| `crates/validation/src/bin/qa_child.rs` | 0 | 120 | 0 | 0 | 0 | `crates/validation/src/prop.rs` |  |
| `crates/validation/tests/qa_R-206.rs` | 5 | 284 | 5 | 0 | 5 | `crates/validation/src/gpu.rs` |  |
| `crates/validation/tests/qa_TASK-M0-04.rs` | 7 | 385 | 2 | 0 | 7 | `crates/validation/src/prop.rs` |  |
| `crates/validation/tests/qa_TASK-M0-04_controls.rs` | 0 | 143 | 9 | 0 | 0 | `crates/validation/src/prop.rs` | qa_prop_case_count_is_not_replaced_by_proptest_cases, qa_gpu_harness_sees_extractbits_sign_extension_at_every_width, qa_prop_shared_config_runs_256_cases_marked_provisional… |
| `crates/validation/tests/qa_TASK-M0-04_r2.rs` | 2 | 98 | 1 | 0 | 2 | `crates/validation/src/prop.rs` |  |
| `crates/validation/tests/qa_TASK-M0-05.rs` | 18 | 812 | 18 | 1 | 17 | `crates/validation/tests/gate_report.rs` |  |
| `crates/validation/tests/qa_TASK-M0-14.rs` | 2 | 240 | 2 | 0 | 2 | `crates/validation/src/bringup.rs` |  |
| `crates/validation/tests/qa_TASK-M0-15.rs` | 5 | 436 | 5 | 1 | 4 | `crates/validation/tests/codegen_selftest.rs` |  |
| `crates/validation/tests/qa_TASK-M0-19.rs` | 10 | 623 | 11 | 0 | 10 | `crates/validation/src/bench.rs` | qa_m019_baseline_is_a_complete_v1_bench_file_frames |
| `crates/validation/tests/qa_TASK-M0-21.rs` | 5 | 150 | 0 | 0 | 5 | `crates/validation/tests/expected_message.rs` |  |
| `crates/validation/tests/qa_TASK-M0-21_controls.rs` | 0 | 79 | 6 | 0 | 0 | `crates/validation/src/prop.rs` | qa_leaky_control_beside_a_sound_one_of_the_same_name_fails_naming_the_test, qa_unit_test_in_a_binary_target_pairs_with_its_control_in_tests, qa_control_under_another_name_does_not_pair… |
| `crates/validation/tests/qa_TASK-M0-21_r2.rs` | 1 | 42 | 0 | 0 | 1 | `crates/validation/tests/expected_message.rs` |  |
| `crates/validation/tests/qa_TASK-M0-24.rs` | 3 | 215 | 3 | 0 | 3 | `crates/validation/tests/chazy_burrau.rs` |  |
| `crates/validation/tests/qa_TASK-M0-25.rs` | 1 | 63 | 1 | 0 | 1 | `crates/validation/tests/chazy_burrau.rs` |  |
| `crates/validation/tests/qa_TASK-M0-26.rs` | 6 | 350 | 6 | 0 | 6 | `crates/validation/src/spawn.rs` |  |
| `crates/validation/tests/qa_TASK-M0-26_gone.rs` | 3 | 153 | 3 | 0 | 3 | `crates/validation/src/spawn.rs` |  |
| `crates/validation/tests/qa_TASK-M0-26_r217.rs` | 7 | 401 | 7 | 0 | 7 | `crates/validation/src/spawn.rs` |  |
| `crates/validation/tests/qa_TASK-M0-27.rs` | 2 | 423 | 3 | 0 | 2 | `crates/validation/tests/expected_message.rs` | qa_control_under_another_name_does_not_pair |
| `crates/validation/tests/qa_TASK-M0-28.rs` | 4 | 286 | 4 | 0 | 4 | `crates/validation/tests/expected_message.rs` |  |
| `crates/validation/tests/qa_TASK-M0-33.rs` | 5 | 322 | 5 | 0 | 5 | `crates/validation/src/spawn.rs` |  |
| `crates/validation/tests/qa_TASK-M0-33_lease.rs` | 2 | 113 | 2 | 0 | 2 | `crates/validation/tests/own_target.rs` |  |
| `crates/validation/tests/qa_TASK-M0-33_type.rs` | 2 | 187 | 2 | 1 | 1 | `crates/validation/tests/own_target.rs` |  |
| `crates/validation/tests/qa_TASK-M0-38.rs` | 1 | 102 | 1 | 0 | 1 | `crates/validation/tests/stand_in.rs` |  |
| `crates/validation/tests/qa_TASK-M0-39.rs` | 1 | 122 | 1 | 0 | 1 | `crates/validation/tests/stand_in.rs` |  |
| `crates/validation/tests/qa_TASK-M0-44.rs` | 6 | 423 | 6 | 2 | 4 | `crates/validation/src/gpu.rs` |  |
| `crates/validation/tests/qa_TASK-M0-48.rs` | 3 | 388 | 3 | 0 | 3 | `crates/validation/tests/support/scratch_guard.rs` |  |
| `crates/validation/tests/qa_TASK-M0-57.rs` | 8 | 442 | 8 | 0 | 8 | `crates/validation/src/gpu.rs` |  |
| `crates/validation/tests/qa_TASK-M0-65.rs` | 4 | 141 | 4 | 1 | 3 | `crates/validation/tests/paths.rs` |  |
| `crates/validation/tests/qa_TASK-M0-65_drive.rs` | 1 | 52 | 1 | 0 | 1 | `crates/validation/tests/paths.rs` |  |
| `crates/validation/tests/qa_TASK-M0-66.rs` | 1 | 74 | 1 | 0 | 1 | `crates/validation/tests/link_swap.rs` |  |
| `crates/validation/tests/qa_TASK-M1-11.rs` | 1 | 136 | 1 | 1 | 0 | `crates/validation/tests/bringup.rs` |  |
| `crates/validation/tests/qa_TASK-M1-13.rs` | 5 | 517 | 5 | 0 | 5 | `crates/validation/tests/structural_scene.rs` |  |
| `crates/validation/tests/qa_TASK-M1-13_debug_views.rs` | 1 | 124 | 1 | 0 | 1 | `crates/validation/tests/cross_backend_gpu.rs` |  |
| `crates/validation/tests/qa_TASK-M1-14.rs` | 4 | 371 | 4 | 0 | 4 | `crates/validation/tests/golden_scene.rs` |  |
| `crates/validation/tests/qa_TASK-M1-19.rs` | 5 | 533 | 5 | 0 | 5 | `crates/validation/tests/descriptor_inputs.rs` |  |
| `crates/validation/tests/qa_TASK-M2-06.rs` | 4 | 234 | 4 | 0 | 4 | `crates/validation/tests/decode_f32_eps.rs` |  |
| `crates/validation/tests/qa_TASK-M2-11.rs` | 3 | 406 | 3 | 0 | 3 | `crates/validation/tests/roundtrip_preset.rs` |  |
| `crates/validation/tests/qa_TASK-M2-12.rs` | 2 | 217 | 2 | 0 | 2 | `crates/validation/tests/invariant_gradient_gpu.rs` |  |
| `crates/validation/tests/qa_TASK-M2-16.rs` | 2 | 166 | 2 | 0 | 2 | `crates/validation/tests/roundtrip_support.rs` |  |
| `crates/validation/tests/qa_TASK-M2-20.rs` | 14 | 997 | 14 | 4 | 10 | `crates/validation/tests/literature_import.rs` |  |
| `crates/validation/tests/qa_TASK-M2-21.rs` | 3 | 431 | 3 | 0 | 3 | `crates/validation/tests/link_variation.rs` |  |
| `crates/validation/tests/qa_TASK-M2-21_link_swap.rs` | 3 | 268 | 3 | 0 | 3 | `crates/validation/tests/link_swap.rs` |  |
| `crates/validation/tests/qa_TASK-M2-25.rs` | 7 | 1072 | 7 | 0 | 7 | `crates/validation/tests/drift_proposals.rs` |  |
| `crates/validation/tests/qa_TASK-M2-25_gpu.rs` | 3 | 478 | 3 | 0 | 3 | `crates/validation/tests/projection_parity_gate.rs` |  |
| `crates/validation/tests/qa_TASK-M2-25_r628.rs` | 2 | 410 | 3 | 0 | 2 | `crates/validation/tests/pair_table.rs` | qa_m225_rho_angle_is_phis_on_every_chart_mirror |
| `crates/validation/tests/qa_TASK-M2-26.rs` | 4 | 447 | 4 | 0 | 4 | `crates/validation/tests/roundtrip_preset.rs` |  |
| `crates/validation/tests/qa_TASK-M2-26_arctan.rs` | 3 | 193 | 3 | 0 | 3 | `crates/validation/tests/roundtrip_preset.rs` |  |
| `crates/validation/tests/qa_TASK-M2-26_fragment.rs` | 2 | 293 | 2 | 0 | 2 | `crates/validation/tests/roundtrip_preset.rs` |  |
| `crates/validation/tests/qa_TASK-M2-27.rs` | 3 | 385 | 4 | 0 | 3 | `crates/validation/tests/inspector_gates.rs` | qa_round_trip_com_control |
| `crates/validation/tests/qa_TASK-M2-28.rs` | 2 | 296 | 2 | 0 | 2 | `crates/validation/tests/decode_preset_golden.rs` |  |
| `crates/validation/tests/qa_TASK-M2-28_margin.rs` | 2 | 187 | 2 | 0 | 2 | `crates/validation/tests/change10.rs` |  |
| `crates/validation/tests/qa_TASK-M2-29.rs` | 4 | 406 | 4 | 0 | 4 | `crates/validation/tests/decode_agreement.rs` |  |
| `crates/validation/tests/qa_TASK-M2-29_floors.rs` | 2 | 206 | 2 | 0 | 2 | `crates/validation/tests/burrau_acute.rs` |  |
| `crates/validation/tests/qa_TASK-M2-41_links.rs` | 4 | 752 | 4 | 0 | 4 | `crates/validation/tests/mirror_step_baseline.rs` |  |
| `crates/validation/tests/qa_TASK-M2-50.rs` | 12 | 851 | 12 | 1 | 11 | `crates/validation/tests/shape_scene.rs` |  |
| `crates/validation/tests/qa_TASK-M2-50_fix.rs` | 2 | 103 | 2 | 0 | 2 | `crates/validation/tests/expected_message.rs` |  |
| `crates/validation/tests/qa_TASK-M2-86_bench.rs` | 3 | 162 | 3 | 0 | 3 | `crates/validation/src/bench.rs` |  |
| `crates/validation/tests/qa_TASK-M2-89.rs` | 3 | 339 | 3 | 0 | 3 | `crates/validation/src/bench.rs` |  |
| `crates/validation/tests/qa_TASK-M3-05.rs` | 6 | 335 | 6 | 0 | 6 | `crates/validation/tests/drift_proposals.rs` |  |
| `crates/validation/tests/qa_TASK-M3-05_band.rs` | 7 | 638 | 7 | 0 | 7 | `crates/validation/tests/golden_scene.rs` |  |
| `crates/validation/tests/qa_TASK-M3-05_look.rs` | 2 | 168 | 2 | 0 | 2 | `crates/validation/tests/decode_agreement.rs` |  |
| `crates/validation/tests/qa_TASK-M3-14_measure.rs` | 1 | 98 | 1 | 0 | 1 | `crates/validation/tests/decode_f32_eps.rs` |  |
| `crates/validation/tests/qa_TASK-M3-72.rs` | 3 | 193 | 3 | 0 | 3 | `crates/validation/tests/benettin_measure.rs` |  |
| `crates/validation/tests/qa_TASK-M3-76_floor.rs` | 2 | 163 | 2 | 0 | 2 | `crates/validation/src/prop.rs` |  |
| `crates/validation/tests/qa_TASK-M3-76_nonfinite.rs` | 1 | 130 | 1 | 0 | 1 | `crates/validation/tests/link_swap.rs` |  |
| `crates/validation/tests/qa_TASK-M3-78.rs` | 9 | 731 | 9 | 0 | 9 | `crates/validation/tests/heggie_gates.rs` |  |
| `crates/validation/tests/qa_TASK-M3-78_ladder.rs` | 2 | 106 | 2 | 0 | 2 | `crates/validation/tests/heggie_gates.rs` |  |
| `crates/validation/tests/qa_TASK-M3-78_nonfinite.rs` | 2 | 94 | 2 | 0 | 2 | `crates/validation/tests/no_reconcile.rs` |  |
| `crates/validation/tests/qa_TASK-M4-27.rs` | 12 | 967 | 12 | 0 | 12 | `crates/validation/tests/cross_backend.rs` |  |
| `crates/validation/tests/qa_TASK-M7-02.rs` | 2 | 211 | 2 | 0 | 2 | `crates/validation/tests/invariant_gradient.rs` |  |
| `crates/validation/tests/qa_codegen-selftest-reuse.rs` | 4 | 303 | 4 | 0 | 4 | `crates/validation/tests/gpu_fragment.rs` |  |
| `crates/validation/tests/support/qa_m0_04.rs` | 0 | 175 | 0 | 0 | 0 | `crates/validation/src/prop.rs` |  |
| `crates/validation/tests/support/qa_m0_04_r2.rs` | 0 | 51 | 0 | 0 | 0 | `crates/validation/src/prop.rs` |  |
| `crates/validation/tests/support/qa_m0_21.rs` | 0 | 62 | 0 | 0 | 0 | `crates/validation/src/prop.rs` |  |
| `crates/validation/tests/support/qa_m0_21_fixture.rs` | 0 | 148 | 0 | 0 | 0 | `crates/validation/src/prop.rs` |  |
| `crates/validation/tests/support/qa_m0_21_r2.rs` | 0 | 15 | 0 | 0 | 0 | `crates/validation/src/prop.rs` |  |

Per test:

- `crates/validation/src/bin/qa_child.rs`
- `crates/validation/tests/qa_R-206.rs`
  - `qa_r206_unset_defaults_by_platform_and_explicit_overrides` MOVE `crates/validation/src/gpu.rs`
  - `qa_r206_unknown_value_is_still_an_error` MOVE `crates/validation/src/gpu.rs`
  - `qa_r206_harness_opens_the_selected_backend` MOVE `crates/validation/src/gpu.rs`
  - `qa_r206_harness_logs_the_backend_it_ran_on` MOVE `crates/validation/src/gpu.rs`
  - `qa_r206_harness_explicit_value_overrides_the_default` MOVE `crates/validation/src/gpu.rs`
- `crates/validation/tests/qa_TASK-M0-04.rs`
  - `qa_gpu_harness_identity_round_trips_2_16_words_bit_exact` MOVE `crates/validation/src/prop.rs`
  - `qa_gpu_harness_round_trips_lengths_off_the_workgroup_size` MOVE `crates/validation/src/prop.rs`
  - `qa_gpu_harness_binds_several_inputs_in_order` MOVE `crates/validation/src/prop.rs`
  - `qa_gpu_harness_sees_extractbits_sign_extension_at_every_width` MOVE `crates/validation/src/prop.rs`
  - `qa_gpu_backend_env_governs_harness_new` MOVE `crates/validation/src/prop.rs`
  - `qa_prop_seed_printed_and_rerun_through_the_environment` MOVE `crates/validation/src/prop.rs`
  - `qa_prop_shared_config_runs_256_cases_marked_provisional` MOVE `crates/validation/src/prop.rs`
- `crates/validation/tests/qa_TASK-M0-04_controls.rs`
- `crates/validation/tests/qa_TASK-M0-04_r2.rs`
  - `qa_adapter_info_printout_names_the_backend` MOVE `crates/validation/src/prop.rs`
  - `qa_prop_case_count_is_not_replaced_by_proptest_cases` MOVE `crates/validation/src/prop.rs`
- `crates/validation/tests/qa_TASK-M0-05.rs`
  - `qa_m0_05_equal_steps_are_not_strictly_decreasing` MOVE `crates/validation/tests/gate_report.rs`
  - `qa_m0_05_strictly_halving_steps_pass` MOVE `crates/validation/tests/gate_report.rs`
  - `qa_m0_05_finest_step_equal_to_threshold_fails` MOVE `crates/validation/tests/gate_report.rs`
  - `qa_m0_05_finest_step_under_threshold_passes` MOVE `crates/validation/tests/gate_report.rs`
  - `qa_m0_05_largest_step_at_finest_is_not_converged` MOVE `crates/validation/tests/gate_report.rs`
  - `qa_m0_05_negative_values_use_the_magnitude` MOVE `crates/validation/tests/gate_report.rs`
  - `qa_m0_05_rule_is_on_r_not_on_x` MOVE `crates/validation/tests/gate_report.rs`
  - `qa_m0_05_orders_other_than_coarse_to_fine_are_refused` MOVE `crates/validation/tests/gate_report.rs`
  - `qa_m0_05_any_strictly_decreasing_order_ending_at_zero_is_judged` MOVE `crates/validation/tests/gate_report.rs`
  - `qa_m0_05_binary_on_the_checked_in_fixtures` MOVE `crates/validation/tests/gate_report.rs`
  - `qa_m0_05_fixtures_record_their_count_as_not_recorded` MOVE `crates/validation/tests/gate_report.rs`
  - `qa_m0_05_unrecorded_count_is_flagged_like_too_few` MOVE `crates/validation/tests/gate_report.rs`
  - `qa_m0_05_threshold_naming_no_requirement_is_refused` MOVE `crates/validation/tests/gate_report.rs`
  - `qa_m0_05_unknown_gate_is_refused` MOVE `crates/validation/tests/gate_report.rs`
  - `qa_m0_05_writer_refuses_each_missing_or_blank_section` MOVE `crates/validation/tests/gate_report.rs`
  - `qa_m0_05_written_report_has_the_three_sections` MOVE `crates/validation/tests/gate_report.rs`
  - `qa_m0_05_region_flag_at_its_boundary` MOVE `crates/validation/tests/gate_report.rs`
  - `qa_m0_05_scatter_two_regions_by_hand` DELETE? `crates/validation/tests/convergence.rs:convergence_scatter_two_regions_by_hand` (name overlap 0.83)
- `crates/validation/tests/qa_TASK-M0-14.rs`
  - `qa_toolchain_native_and_gpu_are_payload_s2_bit_for_bit` MOVE `crates/validation/src/bringup.rs`
  - `qa_toolchain_each_tier_b_field_misbuild_is_seen` MOVE `crates/validation/src/bringup.rs`
- `crates/validation/tests/qa_TASK-M0-15.rs`
  - `codegen_selftest_qa_fraction_one_at_horizon` MOVE `crates/validation/tests/codegen_selftest.rs`
  - `codegen_selftest_qa_fraction_empty_horizon` MOVE `crates/validation/tests/codegen_selftest.rs`
  - `codegen_selftest_qa_doc_fields_property` MOVE `crates/validation/tests/codegen_selftest.rs`
  - `codegen_selftest_qa_doc_fields_top_bit` MOVE `crates/validation/tests/codegen_selftest.rs`
  - `codegen_selftest_qa_f16_without_shader_f16` DELETE? `crates/validation/tests/codegen_selftest.rs:codegen_selftest_unpack_without_shader_f16` (name overlap 0.83)
- `crates/validation/tests/qa_TASK-M0-19.rs`
  - `qa_m019_adapter_memory_unified_or_refused` MOVE `crates/validation/src/bench.rs`
  - `qa_m019_adapter_report_fills_name_api_driver_and_f64` MOVE `crates/validation/src/bench.rs`
  - `qa_m019_metal_driver_is_the_system_version` MOVE `crates/validation/src/bench.rs`
  - `qa_m019_live_adapter_fills_a_complete_header` MOVE `crates/validation/src/bench.rs`
  - `qa_m019_baseline_is_a_complete_v1_bench_file` MOVE `crates/validation/src/bench.rs`
  - `qa_m019_bench_binary_lists_and_refuses` MOVE `crates/validation/src/bench.rs`
  - `qa_m019_only_metal_takes_the_system_version` MOVE `crates/validation/src/bench.rs`
  - `qa_m019_bench_found_by_name` MOVE `crates/validation/src/bench.rs`
  - `qa_m019_trivial_kernel_bench_times_in_ms` MOVE `crates/validation/src/bench.rs`
  - `qa_m019_trivial_kernel_bench_refuses_a_wrong_first_frame` MOVE `crates/validation/src/bench.rs`
- `crates/validation/tests/qa_TASK-M0-21.rs`
  - `qa_leaky_control_beside_a_sound_one_of_the_same_name_fails_naming_the_test` MOVE `crates/validation/tests/expected_message.rs`
  - `qa_control_under_another_name_does_not_pair` MOVE `crates/validation/tests/expected_message.rs`
  - `qa_unit_test_in_a_binary_target_pairs_with_its_control_in_tests` MOVE `crates/validation/tests/expected_message.rs`
  - `qa_workspace_pairs_within_each_crate_and_skips_the_featureless_one` MOVE `crates/validation/tests/expected_message.rs`
  - `qa_controls_exist_only_under_the_feature` MOVE `crates/validation/tests/expected_message.rs`
- `crates/validation/tests/qa_TASK-M0-21_controls.rs`
- `crates/validation/tests/qa_TASK-M0-21_r2.rs`
  - `qa_binary_only_crate_is_checked_and_passes` MOVE `crates/validation/tests/expected_message.rs`
- `crates/validation/tests/qa_TASK-M0-24.rs`
  - `qa_m0_24_xtask_declares_controls_with_a_validation_dev_dependency` MOVE `crates/validation/tests/chazy_burrau.rs`
  - `qa_m0_24_validation_lists_no_doctest` MOVE `crates/validation/tests/chazy_burrau.rs`
  - `qa_m0_24_a_text_block_is_not_a_doctest` MOVE `crates/validation/tests/chazy_burrau.rs`
- `crates/validation/tests/qa_TASK-M0-25.rs`
  - `qa_m0_25_moved_failing_property_reports_a_draw_the_property_fails_on` MOVE `crates/validation/tests/chazy_burrau.rs`
- `crates/validation/tests/qa_TASK-M0-26.rs`
  - `qa_m0_26_the_timeout_is_the_confirmed_600_s` MOVE `crates/validation/src/spawn.rs`
  - `qa_m0_26_a_child_past_the_timeout_is_killed_named_and_gone` MOVE `crates/validation/src/spawn.rs`
  - `qa_m0_26_a_child_ignoring_sigterm_is_still_killed` MOVE `crates/validation/src/spawn.rs`
  - `qa_m0_26_a_child_in_time_returns_all_its_output` MOVE `crates/validation/src/spawn.rs`
  - `qa_m0_26_a_grandchild_holding_the_output_does_not_outlast_the_timeout` MOVE `crates/validation/src/spawn.rs`
  - `qa_m0_26_a_control_without_an_expected_message_does_not_compile` MOVE `crates/validation/src/spawn.rs`
- `crates/validation/tests/qa_TASK-M0-26_gone.rs`
  - `qa_m0_26_gone_at_return_when_the_child_hangs` MOVE `crates/validation/src/spawn.rs`
  - `qa_m0_26_gone_at_return_when_child_and_grandchild_ignore_sigterm` MOVE `crates/validation/src/spawn.rs`
  - `qa_m0_26_gone_at_return_when_a_grandchild_holds_the_output` MOVE `crates/validation/src/spawn.rs`
- `crates/validation/tests/qa_TASK-M0-26_r217.rs`
  - `qa_r217_a_hanging_child_and_its_grandchild_are_gone_after_the_timeout` MOVE `crates/validation/src/spawn.rs`
  - `qa_r217_no_process_of_the_group_remains_after_the_timeout` MOVE `crates/validation/src/spawn.rs`
  - `qa_r217_the_grace_is_5_s` MOVE `crates/validation/src/spawn.rs`
  - `qa_r217_a_timed_out_child_gets_sigterm_and_the_grace` MOVE `crates/validation/src/spawn.rs`
  - `qa_r217_a_group_ignoring_sigterm_is_killed_when_the_grace_runs_out` MOVE `crates/validation/src/spawn.rs`
  - `qa_r217_a_grandchild_holding_the_output_is_gone_after_the_timeout` MOVE `crates/validation/src/spawn.rs`
  - `qa_r217_a_zombie_left_in_the_group_still_fails_naming_the_child` MOVE `crates/validation/src/spawn.rs`
- `crates/validation/tests/qa_TASK-M0-27.rs`
  - `qa_m0_27_no_check_message_is_copied_into_a_controls_target` MOVE `crates/validation/tests/expected_message.rs`
  - `qa_m0_27_each_control_calls_the_shared_check_its_test_calls` MOVE `crates/validation/tests/expected_message.rs`
- `crates/validation/tests/qa_TASK-M0-28.rs`
  - `qa_m0_28_controls_target_copies_no_check` MOVE `crates/validation/tests/expected_message.rs`
  - `qa_m0_28_each_control_calls_its_tests_shared_check` MOVE `crates/validation/tests/expected_message.rs`
  - `qa_m0_28_no_shader_text_outside_the_shared_module` MOVE `crates/validation/tests/expected_message.rs`
  - `qa_m0_28_dispatched_shaders_are_the_shared_modules` MOVE `crates/validation/tests/expected_message.rs`
- `crates/validation/tests/qa_TASK-M0-33.rs`
  - `qa_m0_33_output_within_keeps_a_grace_after_sigterm` MOVE `crates/validation/src/spawn.rs`
  - `qa_m0_33_the_calibrated_values_are_unchanged` MOVE `crates/validation/src/spawn.rs`
  - `qa_m0_33_an_injected_grace_is_the_one_waited` MOVE `crates/validation/src/spawn.rs`
  - `qa_m0_33_a_fixture_file_is_written_only_when_it_changes` MOVE `crates/validation/src/spawn.rs`
  - `qa_m0_33_a_warm_build_of_an_unchanged_fixture_rebuilds_nothing` MOVE `crates/validation/src/spawn.rs`
- `crates/validation/tests/qa_TASK-M0-33_lease.rs`
  - `qa_m0_33_a_lease_returns_to_the_directory_holding_its_copy` MOVE `crates/validation/tests/own_target.rs`
  - `qa_m0_33_a_warm_run_builds_each_fixture_where_it_was_built` MOVE `crates/validation/tests/own_target.rs`
- `crates/validation/tests/qa_TASK-M0-33_type.rs`
  - `qa_m0_33_the_copies_of_a_fixture_type_share_one_build_directory` MOVE `crates/validation/tests/own_target.rs`
  - `qa_m0_33_a_fixture_type_is_held_by_one_process_at_a_time` DELETE? `crates/validation/tests/own_target.rs:own_target_a_type_is_held_by_one_test_at_a_time` (name overlap 0.62)
- `crates/validation/tests/qa_TASK-M0-38.rs`
  - `qa_m038_no_spawn_while_a_stand_in_is_open_for_writing` MOVE `crates/validation/tests/stand_in.rs`
- `crates/validation/tests/qa_TASK-M0-39.rs`
  - `qa_m039_the_r217_grandchild_is_in_its_own_process_group_at_spawn` MOVE `crates/validation/tests/stand_in.rs`
- `crates/validation/tests/qa_TASK-M0-44.rs`
  - `qa_compute_fast_math_off_halfway_exact` MOVE `crates/validation/src/gpu.rs`
  - `qa_compute_fast_math_off_fuzzed_exact` MOVE `crates/validation/src/gpu.rs`
  - `qa_compute_fast_math_fuzzed_set_shape` DELETE? `crates/validation/src/gpu.rs:compute_fast_math_fuzzed_set` (name overlap 0.83)
  - `qa_compute_fast_math_switch_per_backend` MOVE `crates/validation/src/gpu.rs`
  - `qa_compute_fast_math_default_off` DELETE? `crates/validation/src/gpu.rs:compute_fast_math_defaults_off` (name overlap 0.67)
  - `qa_compute_fast_math_header_is_the_dispatch` MOVE `crates/validation/src/gpu.rs`
- `crates/validation/tests/qa_TASK-M0-48.rs`
  - `qa_m048_failing_tests_scratch_path_in_failure_output` MOVE `crates/validation/tests/support/scratch_guard.rs`
  - `qa_m048_control_scratch_kept_unless_message_matches` MOVE `crates/validation/tests/support/scratch_guard.rs`
  - `qa_m048_control_run_settles_by_the_message` MOVE `crates/validation/tests/support/scratch_guard.rs`
- `crates/validation/tests/qa_TASK-M0-57.rs`
  - `qa_m0_57_dx12_as_this_build_reads_it` MOVE `crates/validation/src/gpu.rs`
  - `qa_m0_57_dx12_refusal_names_the_feature` MOVE `crates/validation/src/gpu.rs`
  - `qa_m0_57_unset_never_selects_dx12` MOVE `crates/validation/src/gpu.rs`
  - `qa_m0_57_harness_reads_dx12_as_this_build` MOVE `crates/validation/src/gpu.rs`
  - `qa_m0_57_manifests_declare_dx12_off_by_default` MOVE `crates/validation/src/gpu.rs`
  - `qa_m0_57_manifest_check_sees_each_miss` MOVE `crates/validation/src/gpu.rs`
  - `qa_m0_57_no_crate_builds_dx12_by_default` MOVE `crates/validation/src/gpu.rs`
  - `qa_m0_57_values_documented_local_testing_only` MOVE `crates/validation/src/gpu.rs`
- `crates/validation/tests/qa_TASK-M0-65.rs`
  - `qa_m0_65_plain_strips_the_requirements_verbatim_forms_only` MOVE `crates/validation/tests/paths.rs`
  - `qa_m0_65_escaped_verbatim_path_reads_back_plain_from_json` MOVE `crates/validation/tests/paths.rs`
  - `qa_m0_65_escaped_path_reads_back_from_json` DELETE? `crates/validation/tests/paths.rs:paths_escaped_reads_back_from_json` (name overlap 0.71)
  - `qa_m0_65_slashed_reads_windows_separators_as_slash` MOVE `crates/validation/tests/paths.rs`
- `crates/validation/tests/qa_TASK-M0-65_drive.rs`
  - `qa_m0_65_plain_never_makes_a_verbatim_drive_relative` MOVE `crates/validation/tests/paths.rs`
- `crates/validation/tests/qa_TASK-M0-66.rs`
  - `qa_the_api_comes_from_the_opened_backend` MOVE `crates/validation/tests/link_swap.rs`
- `crates/validation/tests/qa_TASK-M1-11.rs`
  - `qa_bringup_pattern_spirv_oracle` DELETE? `crates/validation/tests/bringup.rs:bringup_pattern_spirv` (name overlap 0.75)
- `crates/validation/tests/qa_TASK-M1-13.rs`
  - `qa_boundary_width_is_constant_across_quad_size_and_depth` MOVE `crates/validation/tests/structural_scene.rs`
  - `qa_boundary_width_holds_where_a_pixel_block_straddles_the_edge` MOVE `crates/validation/tests/structural_scene.rs`
  - `qa_structural_views_colour_by_the_cpu_struct` MOVE `crates/validation/tests/structural_scene.rs`
  - `qa_spread_present_iff_ensemble` MOVE `crates/validation/tests/structural_scene.rs`
  - `qa_pending_hatch_and_fallback_tint_follow_the_definition` MOVE `crates/validation/tests/structural_scene.rs`
- `crates/validation/tests/qa_TASK-M1-13_debug_views.rs`
  - `qa_every_uncased_debug_view_has_its_structural_fixture` MOVE `crates/validation/tests/cross_backend_gpu.rs`
- `crates/validation/tests/qa_TASK-M1-14.rs`
  - `qa_m1_14_each_tile_shows_its_own_sample` MOVE `crates/validation/tests/golden_scene.rs`
  - `qa_m1_14_whole_word_renders_as_its_fields` MOVE `crates/validation/tests/golden_scene.rs`
  - `qa_m1_14_each_golden_is_its_render_and_can_fail` MOVE `crates/validation/tests/golden_scene.rs`
  - `qa_m1_14_state_view_tells_states_apart` MOVE `crates/validation/tests/golden_scene.rs`
- `crates/validation/tests/qa_TASK-M1-19.rs`
  - `qa_icdescriptor_all_12_shown` MOVE `crates/validation/tests/descriptor_inputs.rs`
  - `qa_simstate_scalars_shown` MOVE `crates/validation/tests/descriptor_inputs.rs`
  - `qa_sample_descriptor_subfields_shown` MOVE `crates/validation/tests/descriptor_inputs.rs`
  - `qa_times_and_derived_shown` MOVE `crates/validation/tests/descriptor_inputs.rs`
  - `qa_quad_fields_all_9_shown` MOVE `crates/validation/tests/descriptor_inputs.rs`
- `crates/validation/tests/qa_TASK-M2-06.rs`
  - `qa_m206_measure_known_answers` MOVE `crates/validation/tests/decode_f32_eps.rs`
  - `qa_m206_measure_tags_exact` MOVE `crates/validation/tests/decode_f32_eps.rs`
  - `qa_m206_gate_refuses_empty_inputs` MOVE `crates/validation/tests/decode_f32_eps.rs`
  - `qa_m206_gate_config` MOVE `crates/validation/tests/decode_f32_eps.rs`
- `crates/validation/tests/qa_TASK-M2-11.rs`
  - `qa_m211_calibration_register` MOVE `crates/validation/tests/roundtrip_preset.rs`
  - `qa_m211_calibration_physics` MOVE `crates/validation/tests/roundtrip_preset.rs`
  - `qa_m211_calibration_renders` MOVE `crates/validation/tests/roundtrip_preset.rs`
- `crates/validation/tests/qa_TASK-M2-12.rs`
  - `qa_m212_gradient_view` MOVE `crates/validation/tests/invariant_gradient_gpu.rs`
  - `qa_m212_view_fixes_geometry_and_spans` MOVE `crates/validation/tests/invariant_gradient_gpu.rs`
- `crates/validation/tests/qa_TASK-M2-16.rs`
  - `phys_norm_qa_part4` MOVE `crates/validation/tests/roundtrip_support.rs`
  - `eps_phys_qa_register` MOVE `crates/validation/tests/roundtrip_support.rs`
- `crates/validation/tests/qa_TASK-M2-20.rs`
  - `qa_m2_20_table1_keeps_every_row_with_its_page` MOVE `crates/validation/tests/literature_import.rs`
  - `qa_m2_20_eta_used_is_paper_twos_only_on_row_88` MOVE `crates/validation/tests/literature_import.rs`
  - `qa_m2_20_angular_momentum_is_eta_e4_on_every_row` MOVE `crates/validation/tests/literature_import.rs`
  - `qa_m2_20_printed_m_matches_but_on_the_exception_list` DELETE? `crates/validation/tests/literature_import.rs:literature_import_printed_m_but_the_exception_list` (name overlap 0.60)
  - `qa_m2_20_gate_judges_the_exception_list` MOVE `crates/validation/tests/literature_import.rs`
  - `qa_m2_20_energy_by_eq4` DELETE? `crates/validation/tests/literature_import.rs:literature_import_energy_by_eq4` (name overlap 0.60)
  - `qa_m2_20_exact_rest_control` DELETE? `crates/validation/tests/literature_import.rs:literature_import_exact_rest_control` (name overlap 0.60)
  - `qa_m2_20_through_the_chart_after_the_rescale` MOVE `crates/validation/tests/literature_import.rs`
  - `qa_m2_20_outside_region_d_refused` DELETE? `crates/validation/tests/literature_import.rs:literature_import_outside_region_d_refused` (name overlap 0.67)
  - `qa_m2_20_column8_is_recorded` MOVE `crates/validation/tests/literature_import.rs`
  - `qa_m2_20_column8_is_not_judged` MOVE `crates/validation/tests/literature_import.rs`
  - `qa_m2_20_burrau_constants` MOVE `crates/validation/tests/literature_import.rs`
  - `qa_m2_20_xi_is_paper_ones_on_every_row` MOVE `crates/validation/tests/literature_import.rs`
  - `qa_m2_20_xi_17_is_the_settled_reading` MOVE `crates/validation/tests/literature_import.rs`
- `crates/validation/tests/qa_TASK-M2-21.rs`
  - `qa_link_variation_covers_every_selection` MOVE `crates/validation/tests/link_variation.rs`
  - `qa_link_variation_reports_each_selections_own` MOVE `crates/validation/tests/link_variation.rs`
  - `qa_link_variation_provenance_and_default` MOVE `crates/validation/tests/link_variation.rs`
- `crates/validation/tests/qa_TASK-M2-21_link_swap.rs`
  - `qa_link_swap_t2_every_registry_link` MOVE `crates/validation/tests/link_swap.rs`
  - `qa_link_swap_provenance_and_directions` MOVE `crates/validation/tests/link_swap.rs`
  - `qa_link_swap_covers_the_registrys_swaps` MOVE `crates/validation/tests/link_swap.rs`
- `crates/validation/tests/qa_TASK-M2-25.rs`
  - `qa_m225_chart_z_is_the_definition` MOVE `crates/validation/tests/drift_proposals.rs`
  - `qa_m225_decode_preset_panels` MOVE `crates/validation/tests/drift_proposals.rs`
  - `qa_m225_decode_off_lattice_and_pole` MOVE `crates/validation/tests/drift_proposals.rs`
  - `qa_m225_agreement_tests_each_operand_on_its_bits` MOVE `crates/validation/tests/drift_proposals.rs`
  - `qa_m225_fragment_encode_of_fragment_decode` MOVE `crates/validation/tests/drift_proposals.rs`
  - `qa_m225_read_side_shape_is_the_translation` MOVE `crates/validation/tests/drift_proposals.rs`
  - `qa_m225_generated_snippets_have_no_infinite_literal` MOVE `crates/validation/tests/drift_proposals.rs`
- `crates/validation/tests/qa_TASK-M2-25_gpu.rs`
  - `qa_m225_two_swapped_descriptors_show_where_they_are` MOVE `crates/validation/tests/projection_parity_gate.rs`
  - `qa_m225_kernel_rho_angle_at_the_lambda_pole` MOVE `crates/validation/tests/projection_parity_gate.rs`
  - `qa_m253_flat_sin_keeps_rho_angle_near_the_lambda_pole` MOVE `crates/validation/tests/projection_parity_gate.rs`
- `crates/validation/tests/qa_TASK-M2-25_r628.rs`
  - `qa_m225_rho_angle_is_phis_on_every_chart` MOVE `crates/validation/tests/pair_table.rs`
  - `qa_m225_rho_angle_at_and_near_the_lambda_pole` MOVE `crates/validation/tests/pair_table.rs`
- `crates/validation/tests/qa_TASK-M2-26.rs`
  - `qa_m226_tags_follow_what_the_trip_reports` MOVE `crates/validation/tests/roundtrip_preset.rs`
  - `qa_m226_colour_is_log_scaled_and_red_only_untagged` MOVE `crates/validation/tests/roundtrip_preset.rs`
  - `qa_m226_no_kernel_variant` MOVE `crates/validation/tests/roundtrip_preset.rs`
  - `qa_m226_shape_sphere_lower_hemisphere_untagged_within_eps_phys` MOVE `crates/validation/tests/roundtrip_preset.rs`
- `crates/validation/tests/qa_TASK-M2-26_arctan.rs`
  - `qa_m226_encode_wgsl_reads_no_backend_atan2` MOVE `crates/validation/tests/roundtrip_preset.rs`
  - `qa_m226_atan2_within_half_ulp_everywhere` MOVE `crates/validation/tests/roundtrip_preset.rs`
  - `qa_m226_light_body_angle_keeps_rho_within_eps_phys` MOVE `crates/validation/tests/roundtrip_preset.rs`
- `crates/validation/tests/qa_TASK-M2-26_fragment.rs`
  - `qa_m226_latent_slices_dark_and_within_eps_phys` MOVE `crates/validation/tests/roundtrip_preset.rs`
  - `qa_m226_le_feasibility_edge_is_tagged` MOVE `crates/validation/tests/roundtrip_preset.rs`
- `crates/validation/tests/qa_TASK-M2-27.rs`
  - `qa_handles_hold_on_randomised_ics` MOVE `crates/validation/tests/inspector_gates.rs`
  - `qa_round_trip_and_canonical_com` MOVE `crates/validation/tests/inspector_gates.rs`
  - `qa_shift_is_added` MOVE `crates/validation/tests/inspector_gates.rs`
- `crates/validation/tests/qa_TASK-M2-28.rs`
  - `qa_m228_references_whole_sphere` MOVE `crates/validation/tests/decode_preset_golden.rs`
  - `qa_m228_scenes_whole_sphere` MOVE `crates/validation/tests/decode_preset_golden.rs`
- `crates/validation/tests/qa_TASK-M2-28_margin.rs`
  - `qa_m228_margin_blank_reference` MOVE `crates/validation/tests/change10.rs`
  - `qa_m228_margin_blank_scene` MOVE `crates/validation/tests/change10.rs`
- `crates/validation/tests/qa_TASK-M2-29.rs`
  - `qa_m229_worst_factor_of_finite_samples` MOVE `crates/validation/tests/decode_agreement.rs`
  - `qa_m229_collision_windows_flat` MOVE `crates/validation/tests/decode_agreement.rs`
  - `qa_m229_scramble_still_fails` MOVE `crates/validation/tests/decode_agreement.rs`
  - `qa_m229_wgsl_term_finite_and_twinned` MOVE `crates/validation/tests/decode_agreement.rs`
- `crates/validation/tests/qa_TASK-M2-29_floors.rs`
  - `qa_m229_burrau_floors` MOVE `crates/validation/tests/burrau_acute.rs`
  - `qa_m229_separation_scale_bound` MOVE `crates/validation/tests/burrau_acute.rs`
- `crates/validation/tests/qa_TASK-M2-41_links.rs`
  - `qa_m241_default_bitwise` MOVE `crates/validation/tests/mirror_step_baseline.rs`
  - `qa_m241_range_admissible_generated` MOVE `crates/validation/tests/mirror_step_baseline.rs`
  - `qa_m241_logdet_params` MOVE `crates/validation/tests/mirror_step_baseline.rs`
  - `qa_m241_active` MOVE `crates/validation/tests/mirror_step_baseline.rs`
- `crates/validation/tests/qa_TASK-M2-50.rs`
  - `qa_beta_images_are_the_links` MOVE `crates/validation/tests/shape_scene.rs`
  - `qa_beta_bit_for_bit` MOVE `crates/validation/tests/shape_scene.rs`
  - `qa_beta_off_line_leaves_images` MOVE `crates/validation/tests/shape_scene.rs`
  - `qa_pole_on_canonical_state` MOVE `crates/validation/tests/shape_scene.rs`
  - `qa_equator_on_canonical_state` MOVE `crates/validation/tests/shape_scene.rs`
  - `qa_off_line_caught_by_w` MOVE `crates/validation/tests/shape_scene.rs`
  - `qa_shape_bounds_from_measurement` MOVE `crates/validation/tests/shape_scene.rs`
  - `qa_collinear_tolerance` MOVE `crates/validation/tests/shape_scene.rs`
  - `qa_randomise_distribution` MOVE `crates/validation/tests/shape_scene.rs`
  - `qa_randomise_arm_measures` MOVE `crates/validation/tests/shape_scene.rs`
  - `qa_randomise_never_loosens` MOVE `crates/validation/tests/shape_scene.rs`
  - `qa_randomise_report` DELETE? `crates/validation/tests/inspector_gates.rs:inspector_randomise_report` (name overlap 0.67)
- `crates/validation/tests/qa_TASK-M2-50_fix.rs`
  - `qa_randomise_arm_fails_above_recorded_bound` MOVE `crates/validation/tests/expected_message.rs`
  - `qa_randomise_arm_passes_within_recorded_bound` MOVE `crates/validation/tests/expected_message.rs`
- `crates/validation/tests/qa_TASK-M2-86_bench.rs`
  - `qa_m2_86_bench_numbers` MOVE `crates/validation/src/bench.rs`
  - `qa_m2_86_bench_reading_is_the_slowest_runs` MOVE `crates/validation/src/bench.rs`
  - `qa_m2_86_bench_baseline_reports_every_run` MOVE `crates/validation/src/bench.rs`
- `crates/validation/tests/qa_TASK-M2-89.rs`
  - `qa_m2_89_reading_on_the_slowest_run` MOVE `crates/validation/src/bench.rs`
  - `qa_m2_89_bench_registered` MOVE `crates/validation/src/bench.rs`
  - `qa_m2_89_baseline_report` MOVE `crates/validation/src/bench.rs`
- `crates/validation/tests/qa_TASK-M3-05.rs`
  - `qa_projection_parity_flags_fewer_classes` MOVE `crates/validation/tests/drift_proposals.rs`
  - `qa_projection_parity_prints_its_classes_against_the_minimum` MOVE `crates/validation/tests/drift_proposals.rs`
  - `qa_proposal_lin_range_separates_euler_and_rk4` MOVE `crates/validation/tests/drift_proposals.rs`
  - `qa_proposal_thresholds_hold_the_criterion` MOVE `crates/validation/tests/drift_proposals.rs`
  - `qa_figure_eight_returns_at_its_period` MOVE `crates/validation/tests/drift_proposals.rs`
  - `qa_close_encounter_is_one_substep` MOVE `crates/validation/tests/drift_proposals.rs`
- `crates/validation/tests/qa_TASK-M3-05_band.rs`
  - `qa_band_fresh_decoded_sample_is_exactly_neutral` MOVE `crates/validation/tests/golden_scene.rs`
  - `qa_band_references_hold_the_neutral_fresh_tile` MOVE `crates/validation/tests/golden_scene.rs`
  - `qa_band_drift_past_it_keeps_its_place` MOVE `crates/validation/tests/golden_scene.rs`
  - `qa_band_never_hides_a_lit_predicate` MOVE `crates/validation/tests/golden_scene.rs`
  - `qa_non_finite_marks_every_occupant_failed` MOVE `crates/validation/tests/golden_scene.rs`
  - `qa_non_finite_stays_past_a_finite_state` MOVE `crates/validation/tests/golden_scene.rs`
  - `qa_drift_views_draw_a_non_finite_operand_invalid` MOVE `crates/validation/tests/golden_scene.rs`
- `crates/validation/tests/qa_TASK-M3-05_look.rs`
  - `qa_look_drift_non_finite_operand_draws_the_hatch` MOVE `crates/validation/tests/decode_agreement.rs`
  - `qa_look_drift_finite_operands_keep_their_place` MOVE `crates/validation/tests/decode_agreement.rs`
- `crates/validation/tests/qa_TASK-M3-14_measure.rs`
  - `qa_m314_measure_coincident_shadow` MOVE `crates/validation/tests/decode_f32_eps.rs`
- `crates/validation/tests/qa_TASK-M3-72.rs`
  - `qa_m372_criterion_rules` MOVE `crates/validation/tests/benettin_measure.rs`
  - `qa_m372_worst_gap` MOVE `crates/validation/tests/benettin_measure.rs`
  - `qa_m372_form_words` MOVE `crates/validation/tests/benettin_measure.rs`
- `crates/validation/tests/qa_TASK-M3-76_floor.rs`
  - `qa_nonfinite_measured_floor_fails_the_arm` MOVE `crates/validation/src/prop.rs`
  - `qa_floor_is_the_larger_of_stated_and_measured` MOVE `crates/validation/src/prop.rs`
- `crates/validation/tests/qa_TASK-M3-76_nonfinite.rs`
  - `qa_nonfinite_rung_fails_the_arm` MOVE `crates/validation/tests/link_swap.rs`
- `crates/validation/tests/qa_TASK-M3-78.rs`
  - `qa_radial_case_is_the_gates` MOVE `crates/validation/tests/heggie_gates.rs`
  - `qa_radial_passage_meets_kepler` MOVE `crates/validation/tests/heggie_gates.rs`
  - `qa_radial_gate_verdicts_and_regions` MOVE `crates/validation/tests/heggie_gates.rs`
  - `qa_radial_ladder_halves` MOVE `crates/validation/tests/heggie_gates.rs`
  - `qa_radial_falls_criterion` MOVE `crates/validation/tests/heggie_gates.rs`
  - `qa_fd_hamiltonians_are_the_contracts` MOVE `crates/validation/tests/heggie_gates.rs`
  - `qa_fd_every_rate_can_fail` MOVE `crates/validation/tests/heggie_gates.rs`
  - `qa_floor_counts_every_floored_step` MOVE `crates/validation/tests/heggie_gates.rs`
  - `qa_floor_proposal_covers_heggie` MOVE `crates/validation/tests/heggie_gates.rs`
- `crates/validation/tests/qa_TASK-M3-78_ladder.rs`
  - `qa_radial_non_halving_ladder_refused` MOVE `crates/validation/tests/heggie_gates.rs`
  - `qa_radial_proposal_is_four` MOVE `crates/validation/tests/heggie_gates.rs`
- `crates/validation/tests/qa_TASK-M3-78_nonfinite.rs`
  - `qa_fd_nan_rate_kept` MOVE `crates/validation/tests/no_reconcile.rs`
  - `qa_radial_no_vacuous_minimum` MOVE `crates/validation/tests/no_reconcile.rs`
- `crates/validation/tests/qa_TASK-M4-27.rs`
  - `qa_rate_counts_inputs_not_rows` MOVE `crates/validation/tests/cross_backend.rs`
  - `qa_compare_is_the_statement_on_random_records` MOVE `crates/validation/tests/cross_backend.rs`
  - `qa_a_row_neither_of_a_pair_reached_is_no_disagreement` MOVE `crates/validation/tests/cross_backend.rs`
  - `qa_n_holds_no_row_off_cpu_operands` MOVE `crates/validation/tests/cross_backend.rs`
  - `qa_report_never_claims_verified_or_supported` MOVE `crates/validation/tests/cross_backend.rs`
  - `qa_real_rows_against_themselves_read_zero_of_the_inputs` MOVE `crates/validation/tests/cross_backend.rs`
  - `qa_real_rows_a_folded_error_term_fails_the_driver` MOVE `crates/validation/tests/cross_backend.rs`
  - `qa_real_rows_an_upstream_operand_is_no_evidence` MOVE `crates/validation/tests/cross_backend.rs`
  - `qa_real_rows_a_stage_difference_is_production_only` MOVE `crates/validation/tests/cross_backend.rs`
  - `qa_every_tag_the_stage_raises_is_a_row` MOVE `crates/validation/tests/cross_backend.rs`
  - `qa_committed_comparison_is_the_report_the_requirement_names` MOVE `crates/validation/tests/cross_backend.rs`
  - `qa_committed_comparison_names_each_drivers_version` MOVE `crates/validation/tests/cross_backend.rs`
- `crates/validation/tests/qa_TASK-M7-02.rs`
  - `qa_m7_02_gate_counts_points_beyond` MOVE `crates/validation/tests/invariant_gradient.rs`
  - `qa_m7_02_measure_first_of_ties` MOVE `crates/validation/tests/invariant_gradient.rs`
- `crates/validation/tests/qa_codegen-selftest-reuse.rs`
  - `qa_reuse_unwritten_words_read_the_cases_sentinel` MOVE `crates/validation/tests/gpu_fragment.rs`
  - `qa_reuse_load_fills_every_word_with_its_sentinel` MOVE `crates/validation/tests/gpu_fragment.rs`
  - `qa_reuse_load_refuses_other_lengths_and_counts` MOVE `crates/validation/tests/gpu_fragment.rs`
  - `qa_reuse_each_case_matches_a_fresh_pipeline` MOVE `crates/validation/tests/gpu_fragment.rs`
- `crates/validation/tests/support/qa_m0_04.rs`
- `crates/validation/tests/support/qa_m0_04_r2.rs`
- `crates/validation/tests/support/qa_m0_21.rs`
- `crates/validation/tests/support/qa_m0_21_fixture.rs`
- `crates/validation/tests/support/qa_m0_21_r2.rs`

#### ledger: 41 qa files, 21221 lines, 36 delete candidates, 229 to move

| qa file | tests | lines | controls | delete? | move | target (behaviour-named) | foreign controls |
|---|---:|---:|---:|---:|---:|---|---|
| `crates/ledger/tests/all/qa_TASK-M0-07.rs` | 8 | 646 | 8 | 0 | 8 | `crates/ledger/tests/all/index_base.rs` |  |
| `crates/ledger/tests/all/qa_TASK-M0-07_r2.rs` | 6 | 417 | 6 | 0 | 6 | `crates/ledger/tests/all/per_member_loads.rs` |  |
| `crates/ledger/tests/all/qa_TASK-M0-08.rs` | 8 | 332 | 8 | 1 | 7 | `crates/ledger/tests/all/constants.rs` |  |
| `crates/ledger/tests/all/qa_TASK-M0-08_r250.rs` | 2 | 134 | 2 | 0 | 2 | `crates/ledger/tests/all/constants.rs` |  |
| `crates/ledger/tests/all/qa_TASK-M0-09.rs` | 10 | 545 | 10 | 1 | 9 | `crates/ledger/tests/all/payload_ledger.rs` |  |
| `crates/ledger/tests/all/qa_TASK-M0-09_r2.rs` | 3 | 130 | 3 | 1 | 2 | `crates/ledger/tests/all/payload_ledger.rs` |  |
| `crates/ledger/tests/all/qa_TASK-M0-10.rs` | 4 | 193 | 4 | 1 | 3 | `crates/ledger/tests/all/payload_pack.rs` |  |
| `crates/ledger/tests/all/qa_TASK-M0-11.rs` | 4 | 340 | 8 | 1 | 3 | `crates/ledger/tests/all/renderquad.rs` | qa_spread_event_n_unresolved_untyped, qa_word_w_bit_map_length_moved, qa_spread_event_duplicated… |
| `crates/ledger/tests/all/qa_TASK-M0-12.rs` | 11 | 857 | 12 | 1 | 10 | `crates/ledger/tests/all/schema_version.rs` | qa_m012_every_field_of_every_entry_changes_the_version_collision |
| `crates/ledger/tests/all/qa_TASK-M0-12_codes.rs` | 3 | 256 | 4 | 0 | 3 | `crates/ledger/tests/all/renderquad.rs` | qa_m012_the_hashed_code_tables_are_the_corpus_detail |
| `crates/ledger/tests/all/qa_TASK-M0-13.rs` | 14 | 774 | 14 | 0 | 14 | `crates/ledger/tests/all/payload_pack.rs` |  |
| `crates/ledger/tests/all/qa_TASK-M0-13_members.rs` | 3 | 217 | 3 | 2 | 1 | `crates/ledger/tests/all/ic_read.rs` |  |
| `crates/ledger/tests/all/qa_TASK-M0-35.rs` | 10 | 550 | 10 | 4 | 6 | `crates/ledger/tests/all/layout_static.rs` |  |
| `crates/ledger/tests/all/qa_TASK-M0-35_r2.rs` | 2 | 122 | 2 | 0 | 2 | `crates/ledger/tests/all/layout_static.rs` |  |
| `crates/ledger/tests/all/qa_TASK-M0-41_driver.rs` | 7 | 204 | 7 | 0 | 7 | `crates/ledger/tests/all/gen_run.rs` |  |
| `crates/ledger/tests/all/qa_TASK-M0-46.rs` | 7 | 1009 | 7 | 0 | 7 | `crates/ledger/tests/all/schema_version_links.rs` |  |
| `crates/ledger/tests/all/qa_TASK-M1-01.rs` | 20 | 1811 | 20 | 3 | 17 | `crates/ledger/tests/all/derived.rs` |  |
| `crates/ledger/tests/all/qa_TASK-M1-02.rs` | 5 | 484 | 5 | 0 | 5 | `crates/ledger/tests/all/word_accessors.rs` |  |
| `crates/ledger/tests/all/qa_TASK-M1-03.rs` | 2 | 196 | 3 | 0 | 2 | `crates/ledger/tests/all/prelude.rs` | qa_prelude_has_consts_e0_draws_the_nan |
| `crates/ledger/tests/all/qa_TASK-M1-06.rs` | 2 | 172 | 2 | 1 | 1 | `crates/ledger/tests/all/renderquad.rs` |  |
| `crates/ledger/tests/all/qa_TASK-M1-08.rs` | 10 | 1077 | 10 | 0 | 10 | `crates/ledger/tests/all/catalogue.rs` |  |
| `crates/ledger/tests/all/qa_TASK-M1-09.rs` | 4 | 846 | 4 | 2 | 2 | `crates/ledger/tests/all/numeric_view_template.rs` |  |
| `crates/ledger/tests/all/qa_TASK-M1-17.rs` | 6 | 800 | 6 | 3 | 3 | `crates/ledger/tests/all/declared_ranges.rs` |  |
| `crates/ledger/tests/all/qa_TASK-M1-18.rs` | 13 | 813 | 13 | 2 | 11 | `crates/ledger/tests/all/constants.rs` |  |
| `crates/ledger/tests/all/qa_TASK-M1-18_r433.rs` | 3 | 220 | 3 | 0 | 3 | `crates/ledger/tests/all/arctan.rs` |  |
| `crates/ledger/tests/all/qa_TASK-M1-21.rs` | 19 | 726 | 19 | 0 | 19 | `crates/ledger/tests/all/declared_ranges.rs` |  |
| `crates/ledger/tests/all/qa_TASK-M2-01.rs` | 12 | 1036 | 12 | 5 | 7 | `crates/ledger/tests/all/link_registry.rs` |  |
| `crates/ledger/tests/all/qa_TASK-M2-03.rs` | 3 | 169 | 3 | 1 | 2 | `crates/ledger/tests/all/link_params.rs` |  |
| `crates/ledger/tests/all/qa_TASK-M2-03_ranges.rs` | 2 | 165 | 2 | 0 | 2 | `crates/ledger/tests/all/link_params.rs` |  |
| `crates/ledger/tests/all/qa_TASK-M2-30.rs` | 2 | 154 | 2 | 0 | 2 | `crates/ledger/tests/all/circle.rs` |  |
| `crates/ledger/tests/all/qa_TASK-M2-31.rs` | 4 | 715 | 4 | 0 | 4 | `crates/ledger/tests/all/renderquad.rs` |  |
| `crates/ledger/tests/all/qa_TASK-M2-33.rs` | 7 | 440 | 7 | 2 | 5 | `crates/ledger/tests/all/display_names.rs` |  |
| `crates/ledger/tests/all/qa_TASK-M2-41.rs` | 15 | 1305 | 15 | 0 | 15 | `crates/ledger/tests/all/payload_wgsl.rs` |  |
| `crates/ledger/tests/all/qa_TASK-M2-54.rs` | 5 | 349 | 5 | 0 | 5 | `crates/ledger/tests/all/fragment_words.rs` |  |
| `crates/ledger/tests/all/qa_TASK-M3-06_tau.rs` | 3 | 150 | 3 | 0 | 3 | `crates/ledger/tests/all/constants.rs` |  |
| `crates/ledger/tests/all/qa_TASK-M3-11.rs` | 4 | 288 | 4 | 0 | 4 | `crates/ledger/tests/all/theta_ref.rs` |  |
| `crates/ledger/tests/all/qa_TASK-M3-13.rs` | 2 | 117 | 2 | 1 | 1 | `crates/ledger/tests/all/link_params.rs` |  |
| `crates/ledger/tests/all/qa_TASK-M3-71.rs` | 2 | 225 | 2 | 0 | 2 | `crates/ledger/tests/all/drift_floor_defaults.rs` |  |
| `crates/ledger/tests/all/qa_TASK-M5-01.rs` | 10 | 1579 | 17 | 3 | 7 | `crates/ledger/tests/all/quad_reduction.rs` | qa_quad_reduction_layout_escape_time_max_option_d, qa_quad_reduction_size_wgsl_u8_sized, layout_static_f16_qa_unbounded_with_overflow_passes… |
| `crates/ledger/tests/all/qa_TASK-M5-01_bin.rs` | 3 | 257 | 5 | 0 | 3 | `crates/ledger/tests/all/quad_reduction.rs` | qa_quad_reduction_bin_index_escape_drops_detail, qa_quad_reduction_bin_index_reserved_reads_detail |
| `crates/ledger/tests/all/qa_TASK-M5-32.rs` | 5 | 401 | 5 | 1 | 4 | `crates/ledger/tests/all/declared_ranges.rs` |  |

Per test:

- `crates/ledger/tests/all/qa_TASK-M0-07.rs`
  - `qa_m007_every_required_key_missing_refuses_naming_field` MOVE `crates/ledger/tests/all/index_base.rs`
  - `qa_m007_complete_ledger_generates_optional_keys_absent` MOVE `crates/ledger/tests/all/index_base.rs`
  - `qa_m007_every_incomplete_entry_is_named` MOVE `crates/ledger/tests/all/index_base.rs`
  - `qa_m007_refused_generation_runs_no_emitter` MOVE `crates/ledger/tests/all/index_base.rs`
  - `qa_m007_entry_carries_every_38_kind` MOVE `crates/ledger/tests/all/index_base.rs`
  - `qa_m007_range_ends_closed_open_unbounded` MOVE `crates/ledger/tests/all/index_base.rs`
  - `qa_m007_unnamed_entry_reported_as_entry_index` MOVE `crates/ledger/tests/all/index_base.rs`
  - `qa_m007_derived_from_must_name_stored_entries` MOVE `crates/ledger/tests/all/index_base.rs`
- `crates/ledger/tests/all/qa_TASK-M0-07_r2.rs`
  - `qa_m007_r2_vector_of_each_scalar_type_accepted` MOVE `crates/ledger/tests/all/per_member_loads.rs`
  - `qa_m007_r2_vector_needs_k_at_least_2_scalar_components` MOVE `crates/ledger/tests/all/per_member_loads.rs`
  - `qa_m007_r2_from_names_stored_entries_only` MOVE `crates/ledger/tests/all/per_member_loads.rs`
  - `qa_m007_r2_from_may_name_a_stored_vector` MOVE `crates/ledger/tests/all/per_member_loads.rs`
  - `qa_m007_r2_worked_entries_generate` MOVE `crates/ledger/tests/all/per_member_loads.rs`
  - `qa_m007_r2_worked_entries_refused_without_an_input_naming_each_reader` MOVE `crates/ledger/tests/all/per_member_loads.rs`
- `crates/ledger/tests/all/qa_TASK-M0-08.rs`
  - `qa_constants_gate_names_every_incomplete_constant` MOVE `crates/ledger/tests/all/constants.rs`
  - `qa_constants_gate_refuses_a_missing_value` MOVE `crates/ledger/tests/all/constants.rs`
  - `qa_constants_gate_pending_value_must_cite_its_calibration_requirement` MOVE `crates/ledger/tests/all/constants.rs`
  - `qa_constants_threshold_closure_inside_bound_range_fails_under_a_distribution_basis` MOVE `crates/ledger/tests/all/constants.rs`
  - `qa_constants_threshold_tau_display_at_the_0_4th_percentile_fails_whatever_its_populations` DELETE? `crates/ledger/tests/all/constants.rs:constants_threshold_tau_display_at_the_0_4th_percentile_fails` (name overlap 0.75)
  - `qa_constants_threshold_beyond_every_population_separates_nothing` MOVE `crates/ledger/tests/all/constants.rs`
  - `qa_constants_threshold_nan_is_refused` MOVE `crates/ledger/tests/all/constants.rs`
  - `qa_constants_register_holds_the_m0_values` MOVE `crates/ledger/tests/all/constants.rs`
- `crates/ledger/tests/all/qa_TASK-M0-08_r250.rs`
  - `qa_r250_threshold_inside_a_population_fails_with_populations_below_and_above` MOVE `crates/ledger/tests/all/constants.rs`
  - `qa_r250_threshold_between_populations_passes_at_whatever_percentile` MOVE `crates/ledger/tests/all/constants.rs`
- `crates/ledger/tests/all/qa_TASK-M0-09.rs`
  - `qa_payload_fields_generated_file_is_the_emitters_output` MOVE `crates/ledger/tests/all/payload_ledger.rs`
  - `qa_payload_fields_part_1_names_are_all_in_the_ledger` MOVE `crates/ledger/tests/all/payload_ledger.rs`
  - `qa_payload_fields_packed_interiors_match_payload_section_2` MOVE `crates/ledger/tests/all/payload_ledger.rs`
  - `qa_payload_fields_dmin_pair_admits_its_unset_code` MOVE `crates/ledger/tests/all/payload_ledger.rs`
  - `qa_payload_buffers_two_buffers_and_simstate_is_section_1` MOVE `crates/ledger/tests/all/payload_ledger.rs`
  - `qa_payload_precision_rule_of_payload_section_1` MOVE `crates/ledger/tests/all/payload_ledger.rs`
  - `qa_catalogue_scalars_section_3_4_table` DELETE? `crates/ledger/tests/all/payload_ledger.rs:catalogue_scalars_match_section_3_4` (name overlap 0.60)
  - `qa_payload_floor_refuses_a_packed_word` MOVE `crates/ledger/tests/all/payload_ledger.rs`
  - `qa_payload_floor_refuses_a_number` MOVE `crates/ledger/tests/all/payload_ledger.rs`
  - `qa_payload_floor_only_the_two_drifts` MOVE `crates/ledger/tests/all/payload_ledger.rs`
- `crates/ledger/tests/all/qa_TASK-M0-09_r2.rs`
  - `qa_payload_precision_generation_refuses_a_non_f32_drift_reference` MOVE `crates/ledger/tests/all/payload_ledger.rs`
  - `qa_closure_fields_generation_refuses_a_closure_step_wider_than_u16` MOVE `crates/ledger/tests/all/payload_ledger.rs`
  - `qa_payload_fields_codegen_refuses_a_member_with_no_entry_and_writes_nothing` DELETE? `crates/ledger/tests/all/payload_ledger.rs:payload_fields_generation_refuses_a_member_with_no_entry` (name overlap 0.62)
- `crates/ledger/tests/all/qa_TASK-M0-10.rs`
  - `descriptor_table_qa_ledger_locations_match_payload_section_2` MOVE `crates/ledger/tests/all/payload_pack.rs`
  - `descriptor_table_qa_emitted_is_the_checked_in_file` MOVE `crates/ledger/tests/all/payload_pack.rs`
  - `reserved_bits_qa_ledger_reserves_exactly_10_to_15` MOVE `crates/ledger/tests/all/payload_pack.rs`
  - `dmin_unset_qa_ledger_sentinel_is_positive_infinity` DELETE? `crates/ledger/tests/all/payload_pack.rs:dmin_unset_ledger_sentinel_is_inf` (name overlap 0.62)
- `crates/ledger/tests/all/qa_TASK-M0-11.rs`
  - `qa_spread_event_quad_reduction_members_are_section_3_7` DELETE? `crates/ledger/tests/all/quad_reduction.rs:quad_reduction_members_are_section_3_7` (name overlap 0.71)
  - `qa_spread_event_member_list_is_not_emitted` MOVE `crates/ledger/tests/all/renderquad.rs`
  - `qa_word_w_bit_map_is_payload_section_3` MOVE `crates/ledger/tests/all/renderquad.rs`
  - `qa_ledger_continuation_table_is_payload_section_3` MOVE `crates/ledger/tests/all/renderquad.rs`
- `crates/ledger/tests/all/qa_TASK-M0-12.rs`
  - `qa_m012_every_field_of_every_entry_changes_the_version` MOVE `crates/ledger/tests/all/schema_version.rs`
  - `qa_m012_body_index_renaming_changes_the_version` MOVE `crates/ledger/tests/all/schema_version.rs`
  - `qa_m012_every_word_struct_member_and_reduction_member_changes_the_version` MOVE `crates/ledger/tests/all/schema_version.rs`
  - `qa_m012_the_hashed_continuation_table_is_payload_section_3s` MOVE `crates/ledger/tests/all/schema_version.rs`
  - `qa_m012_reordering_the_continuation_digits_changes_the_version` MOVE `crates/ledger/tests/all/schema_version.rs`
  - `qa_m012_each_hashed_register_entry_value_type_class_changes_the_version` MOVE `crates/ledger/tests/all/schema_version.rs`
  - `qa_m012_a_citation_only_edit_to_any_hashed_entry_leaves_the_version` MOVE `crates/ledger/tests/all/schema_version.rs`
  - `qa_m012_an_entry_that_does_not_decide_stored_bits_is_not_hashed` DELETE? `crates/ledger/tests/all/schema_version.rs:schema_version_ignores_an_entry_that_does_not_decide_stored_bits` (name overlap 0.62)
  - `qa_m012_the_emitted_constant_is_the_hash_of_base_and_edited_ledgers` MOVE `crates/ledger/tests/all/schema_version.rs`
  - `qa_m012_the_checked_in_constant_is_the_hash` MOVE `crates/ledger/tests/all/schema_version.rs`
  - `qa_m012_no_hand_written_schema_version_exists` MOVE `crates/ledger/tests/all/schema_version.rs`
- `crates/ledger/tests/all/qa_TASK-M0-12_codes.rs`
  - `qa_m012_the_hashed_code_tables_are_the_corpus` MOVE `crates/ledger/tests/all/renderquad.rs`
  - `qa_m012_each_code_reassignment_changes_the_version` MOVE `crates/ledger/tests/all/renderquad.rs`
  - `qa_m012_the_generated_state_constants_are_payload_section_2s` MOVE `crates/ledger/tests/all/renderquad.rs`
- `crates/ledger/tests/all/qa_TASK-M0-13.rs`
  - `qa_wgsl_simstate_layouts_are_payload_section_1` MOVE `crates/ledger/tests/all/payload_pack.rs`
  - `qa_wgsl_simstate_base_drops_only_the_shadow` MOVE `crates/ledger/tests/all/payload_pack.rs`
  - `qa_wgsl_icdescriptor_is_generation_root_3_6` MOVE `crates/ledger/tests/all/payload_pack.rs`
  - `qa_wgsl_icdescriptor_is_64_bytes` MOVE `crates/ledger/tests/all/payload_pack.rs`
  - `qa_wgsl_bindings_are_r343s` MOVE `crates/ledger/tests/all/payload_pack.rs`
  - `qa_wgsl_binding_constants_match_the_rust` MOVE `crates/ledger/tests/all/payload_pack.rs`
  - `qa_wgsl_buffers_are_read_only_storage` MOVE `crates/ledger/tests/all/payload_pack.rs`
  - `qa_wgsl_nothing_in_group_0` MOVE `crates/ledger/tests/all/payload_pack.rs`
  - `qa_wgsl_buffers_read_only_through_sample_functions` MOVE `crates/ledger/tests/all/payload_pack.rs`
  - `qa_wgsl_no_setter` MOVE `crates/ledger/tests/all/payload_pack.rs`
  - `qa_wgsl_sample_functions_index_by_their_argument` MOVE `crates/ledger/tests/all/payload_pack.rs`
  - `qa_wgsl_unset_is_tested_by_bits` MOVE `crates/ledger/tests/all/payload_pack.rs`
  - `qa_wgsl_no_float_stand_in_for_isinf` MOVE `crates/ledger/tests/all/payload_pack.rs`
  - `qa_wgsl_pa_d_min_unset_is_f16_inf` MOVE `crates/ledger/tests/all/payload_pack.rs`
- `crates/ledger/tests/all/qa_TASK-M0-13_members.rs`
  - `qa_wgsl_layouts_members_store_the_ledger_field_by_field` DELETE? `crates/ledger/tests/all/payload_wgsl.rs:wgsl_layouts_match_the_ledger_field_by_field` (name overlap 0.67)
  - `qa_wgsl_layouts_adjacent_u16s_are_paired` MOVE `crates/ledger/tests/all/ic_read.rs`
  - `qa_wgsl_layouts_payload_structs_store_the_ledger_field_by_field` DELETE? `crates/ledger/tests/all/payload_wgsl.rs:wgsl_layouts_match_the_ledger_field_by_field` (name overlap 0.60)
- `crates/ledger/tests/all/qa_TASK-M0-35.rs`
  - `qa_layout_static_overlap_is_refused_naming_word_fields_and_bits` MOVE `crates/ledger/tests/all/layout_static.rs`
  - `qa_layout_static_uncovered_bits_are_refused_naming_word_and_bits` DELETE? `crates/ledger/tests/all/layout_static.rs:layout_static_uncovered_bits_name_word_and_bits` (name overlap 0.60)
  - `qa_layout_static_ubits_width_boundary_is_2_pow_w_minus_1` MOVE `crates/ledger/tests/all/layout_static.rs`
  - `qa_layout_static_ubits_negative_or_unbounded_end_fits_no_width` MOVE `crates/ledger/tests/all/layout_static.rs`
  - `qa_layout_static_float_types_take_exactly_their_width` DELETE? `crates/ledger/tests/all/layout_static.rs:layout_static_float_types_take_their_exact_width` (name overlap 0.78)
  - `qa_layout_static_vector_at_a_packed_location_is_refused_naming_its_type` DELETE? `crates/ledger/tests/all/layout_static.rs:layout_static_vector_at_a_packed_location_fails_naming_its_type` (name overlap 0.77)
  - `qa_layout_static_f16_range_beyond_65504_is_refused_wherever_it_sits` MOVE `crates/ledger/tests/all/layout_static.rs`
  - `qa_layout_static_f16_unbounded_end_needs_overflow` DELETE? `crates/ledger/tests/all/layout_static.rs:layout_static_f16_unbounded_end_without_overflow_fails` (name overlap 0.67)
  - `qa_layout_static_ubits_open_ends_hold_the_integers_inside` MOVE `crates/ledger/tests/all/layout_static.rs`
  - `qa_layout_static_overlap_names_only_the_overlapping_bits` MOVE `crates/ledger/tests/all/layout_static.rs`
- `crates/ledger/tests/all/qa_TASK-M0-35_r2.rs`
  - `qa_layout_static_three_way_overlap_names_exactly_the_shared_bits` MOVE `crates/ledger/tests/all/layout_static.rs`
  - `qa_layout_static_split_pair_overlap_names_exactly_the_shared_bits` MOVE `crates/ledger/tests/all/layout_static.rs`
- `crates/ledger/tests/all/qa_TASK-M0-41_driver.rs`
  - `qa_driver_identical_file_is_left_untouched` MOVE `crates/ledger/tests/all/gen_run.rs`
  - `qa_driver_same_length_edit_is_rewritten` MOVE `crates/ledger/tests/all/gen_run.rs`
  - `qa_driver_prefix_is_rewritten` MOVE `crates/ledger/tests/all/gen_run.rs`
  - `qa_driver_extra_byte_is_rewritten` MOVE `crates/ledger/tests/all/gen_run.rs`
  - `qa_driver_empty_is_rewritten` MOVE `crates/ledger/tests/all/gen_run.rs`
  - `qa_driver_not_utf8_is_rewritten` MOVE `crates/ledger/tests/all/gen_run.rs`
  - `qa_driver_absent_file_in_absent_directory_is_written` MOVE `crates/ledger/tests/all/gen_run.rs`
- `crates/ledger/tests/all/qa_TASK-M0-46.rs`
  - `qa_m046_canonical_bytes_match_the_written_definition` MOVE `crates/ledger/tests/all/schema_version_links.rs`
  - `qa_m046_source_order_does_not_change_the_version` MOVE `crates/ledger/tests/all/schema_version_links.rs`
  - `qa_m046_entries_sorted_by_utf8_bytes` MOVE `crates/ledger/tests/all/schema_version_links.rs`
  - `qa_m046_every_hashed_member_changes_the_version` MOVE `crates/ledger/tests/all/schema_version_links.rs`
  - `qa_m046_sampling_note_is_not_hashed` MOVE `crates/ledger/tests/all/schema_version_links.rs`
  - `qa_m046_chart_constants_hashed_by_value_linked_or_not` MOVE `crates/ledger/tests/all/schema_version_links.rs`
  - `qa_m046_malformed_registry_is_refused` MOVE `crates/ledger/tests/all/schema_version_links.rs`
- `crates/ledger/tests/all/qa_TASK-M1-01.rs`
  - `qa_r378_each_field_loads_only_its_own_members` MOVE `crates/ledger/tests/all/derived.rs`
  - `qa_r378_current_drift_loads_only_the_state_and_its_reference` DELETE? `crates/ledger/tests/all/per_member_loads.rs:current_drift_loads_only_the_state_and_its_reference` (name overlap 1.00)
  - `qa_r378_no_whole_struct_load_at_any_tier` MOVE `crates/ledger/tests/all/derived.rs`
  - `qa_r378_buffers_read_at_the_sample_index` MOVE `crates/ledger/tests/all/derived.rs`
  - `qa_pay026_read_type_one_shape_at_every_tier` MOVE `crates/ledger/tests/all/derived.rs`
  - `qa_pay022_no_isnan_in_generated_validity` MOVE `crates/ledger/tests/all/derived.rs`
  - `qa_pay031_ledger_stores_no_derived_or_removed_field` MOVE `crates/ledger/tests/all/derived.rs`
  - `qa_render077_sentinels_are_lowering_part_3a` MOVE `crates/ledger/tests/all/derived.rs`
  - `qa_pay021_ftle_finalises_the_partial_interval` MOVE `crates/ledger/tests/all/derived.rs`
  - `qa_pay032_ftle_valid_truth_table` MOVE `crates/ledger/tests/all/derived.rs`
  - `qa_pay022_ftle_baked_out_reads_nan_and_invalid` DELETE? `crates/ledger/tests/all/derived.rs:ftle_baked_out_reads_nan_and_is_invalid` (name overlap 0.78)
  - `qa_render013_tier_absent_reads_lowering_part_3a_bits` MOVE `crates/ledger/tests/all/derived.rs`
  - `qa_render013_unbound_word_control` MOVE `crates/ledger/tests/all/derived.rs`
  - `qa_pay027_total_substeps_log2_over_u32` MOVE `crates/ledger/tests/all/derived.rs`
  - `qa_pay030_diffusion_slope` MOVE `crates/ledger/tests/all/derived.rs`
  - `qa_pay030_diffusion_n_below_2_control` MOVE `crates/ledger/tests/all/derived.rs`
  - `qa_render019_time_fraction` MOVE `crates/ledger/tests/all/derived.rs`
  - `qa_pay031_current_drift_hand_configurations` DELETE? `crates/ledger/tests/all/derived.rs:current_drift_hand_computed_configurations` (name overlap 0.67)
  - `qa_pay031_energy_drift_control` MOVE `crates/ledger/tests/all/derived.rs`
  - `qa_pay031_orbit_count_and_retrograde` MOVE `crates/ledger/tests/all/derived.rs`
- `crates/ledger/tests/all/qa_TASK-M1-02.rs`
  - `word_accessor_names_qa_gpu_random_reduced_words` MOVE `crates/ledger/tests/all/word_accessors.rs`
  - `truncated_word_validity_qa_gpu` MOVE `crates/ledger/tests/all/word_accessors.rs`
  - `word_buffer_split_qa_layouts` MOVE `crates/ledger/tests/all/word_accessors.rs`
  - `word_accessor_names_qa_no_alias` MOVE `crates/ledger/tests/all/word_accessors.rs`
  - `word_accessor_names_qa_no_alias_rust` MOVE `crates/ledger/tests/all/word_accessors.rs`
- `crates/ledger/tests/all/qa_TASK-M1-03.rs`
  - `qa_prelude_has_consts_baked_at_compile_time` MOVE `crates/ledger/tests/all/prelude.rs`
  - `qa_prelude_has_consts_e_toggles_without_rebake` MOVE `crates/ledger/tests/all/prelude.rs`
- `crates/ledger/tests/all/qa_TASK-M1-06.rs`
  - `renderquad_fields_qa_generated_layout_is_section_3_7a` MOVE `crates/ledger/tests/all/renderquad.rs`
  - `renderquad_fields_qa_part_1_is_a_subset` DELETE? `crates/ledger/tests/all/renderquad.rs:renderquad_fields_render_contract_part_1_is_a_subset` (name overlap 0.75)
- `crates/ledger/tests/all/qa_TASK-M1-08.rs`
  - `qa_tool020_one_view_and_one_test_per_ledger_field` MOVE `crates/ledger/tests/all/catalogue.rs`
  - `qa_tool020_each_view_reads_its_field_from_its_lane` MOVE `crates/ledger/tests/all/catalogue.rs`
  - `qa_tool017_view_and_test_reference_the_same_accessors` MOVE `crates/ledger/tests/all/catalogue.rs`
  - `qa_gen011_a_field_with_metadata_appears` MOVE `crates/ledger/tests/all/catalogue.rs`
  - `qa_gen011_a_field_without_metadata_fails_naming_it` MOVE `crates/ledger/tests/all/catalogue.rs`
  - `qa_gen011_a_field_no_artefact_reads_fails_naming_it` MOVE `crates/ledger/tests/all/catalogue.rs`
  - `qa_gen010_one_entry_changes_all_four_artefacts` MOVE `crates/ledger/tests/all/catalogue.rs`
  - `qa_gen010_checked_in_files_are_the_emitters_output` MOVE `crates/ledger/tests/all/catalogue.rs`
  - `qa_rq228_rq227_shadow_and_ic_read_on_the_gpu` MOVE `crates/ledger/tests/all/catalogue.rs`
  - `qa_rq227_read_side_refuses_a_field_that_is_no_ic_member` MOVE `crates/ledger/tests/all/catalogue.rs`
- `crates/ledger/tests/all/qa_TASK-M1-09.rs`
  - `qa_numeric_view_template_every_numeric_view_is_the_template` DELETE? `crates/ledger/tests/all/numeric_view_template.rs:numeric_view_template_is_the_two_lines` (name overlap 0.62)
  - `qa_numeric_view_template_log_fields_are_req_tool_160s` MOVE `crates/ledger/tests/all/numeric_view_template.rs`
  - `qa_numeric_view_template_spec_defines_the_cyclic_period` MOVE `crates/ledger/tests/all/numeric_view_template.rs`
  - `qa_numeric_view_template_range_auto_param_round_trips` DELETE? `crates/ledger/tests/all/numeric_view_template.rs:numeric_view_template_range_auto_round_trips` (name overlap 0.88)
- `crates/ledger/tests/all/qa_TASK-M1-17.rs`
  - `qa_diverging_range_payload_tags_agree_with_ranges` MOVE `crates/ledger/tests/all/declared_ranges.rs`
  - `qa_diverging_range_one_signed_is_refused` MOVE `crates/ledger/tests/all/declared_ranges.rs`
  - `qa_diverging_range_spanning_generates` DELETE? `crates/ledger/tests/all/diverging_range.rs:diverging_range_spanning_generates` (same name without qa prefix)
  - `qa_declared_ranges_non_negative_fields` DELETE? `crates/ledger/tests/all/declared_ranges.rs:declared_ranges_non_negative_fields_cite_their_lines` (name overlap 0.62)
  - `qa_numeric_view_template_ramp_follows_declared_range` MOVE `crates/ledger/tests/all/declared_ranges.rs`
  - `qa_numeric_view_template_k0_v0_viridis_both_modes` DELETE? `crates/ledger/tests/all/numeric_view_template.rs:numeric_view_template_k0_v0_are_viridis_increasing` (name overlap 0.60)
- `crates/ledger/tests/all/qa_TASK-M1-18.rs`
  - `constants_provisional_qa_entry_builds_and_reads_at_compile_time` MOVE `crates/ledger/tests/all/constants.rs`
  - `constants_provisional_qa_refuses_a_calibration_value` MOVE `crates/ledger/tests/all/constants.rs`
  - `constants_provisional_qa_refuses_an_entry_naming_no_gate` MOVE `crates/ledger/tests/all/constants.rs`
  - `constants_provisional_qa_refuses_a_milestone_past_m8` MOVE `crates/ledger/tests/all/constants.rs`
  - `constants_provisional_qa_refuses_a_citation_not_a_calibration_requirement` MOVE `crates/ledger/tests/all/constants.rs`
  - `constants_provisional_qa_the_other_gate_rules_still_bind` MOVE `crates/ledger/tests/all/constants.rs`
  - `constants_provisional_qa_the_register_lists_its_entries_by_gate` MOVE `crates/ledger/tests/all/constants.rs`
  - `constants_provisional_qa_the_list_is_exact_on_a_fixture` MOVE `crates/ledger/tests/all/constants.rs`
  - `constants_provisional_qa_the_mark_is_not_hashed_its_value_is` DELETE? `crates/ledger/tests/all/schema_version.rs:constants_provisional_mark_is_not_hashed_but_its_value_is` (name overlap 0.80)
  - `numeric_view_template_qa_each_log_view_reads_its_register_floor` MOVE `crates/ledger/tests/all/constants.rs`
  - `numeric_view_template_qa_different_floors_place_the_same_x_differently` DELETE? `crates/ledger/tests/all/numeric_view_template.rs:numeric_view_template_log_floors_place_the_same_x_differently` (name overlap 0.82)
  - `constants_provisional_qa_hatch_entries_are_the_proposal` MOVE `crates/ledger/tests/all/constants.rs`
  - `constants_provisional_qa_hatch_is_decoded_from_the_register` MOVE `crates/ledger/tests/all/constants.rs`
- `crates/ledger/tests/all/qa_TASK-M1-18_r433.rs`
  - `r433_qa_r_pole_is_the_entry_provisional_until_m3` MOVE `crates/ledger/tests/all/arctan.rs`
  - `r433_qa_n_norm_tol_is_64_u_confirmed_by_r433` MOVE `crates/ledger/tests/all/arctan.rs`
  - `r433_qa_neither_is_hashed` MOVE `crates/ledger/tests/all/arctan.rs`
- `crates/ledger/tests/all/qa_TASK-M1-21.rs`
  - `qa_m1_21_gap_existing_field_refused` MOVE `crates/ledger/tests/all/declared_ranges.rs`
  - `qa_m1_21_gap_fresh_lin_field_refused` MOVE `crates/ledger/tests/all/declared_ranges.rs`
  - `qa_m1_21_gap_fresh_diverging_field_refused` MOVE `crates/ledger/tests/all/declared_ranges.rs`
  - `qa_m1_21_gap_not_coolwarm_existing` MOVE `crates/ledger/tests/all/declared_ranges.rs`
  - `qa_m1_21_gap_not_coolwarm_fresh` MOVE `crates/ledger/tests/all/declared_ranges.rs`
  - `qa_m1_21_gap_state_never_spans_zero` MOVE `crates/ledger/tests/all/declared_ranges.rs`
  - `qa_m1_21_provisional` MOVE `crates/ledger/tests/all/declared_ranges.rs`
  - `qa_m1_21_declared_citations` MOVE `crates/ledger/tests/all/declared_ranges.rs`
  - `qa_m1_21_gap_list` MOVE `crates/ledger/tests/all/declared_ranges.rs`
  - `qa_m1_21_coolwarm_set_unchanged` MOVE `crates/ledger/tests/all/declared_ranges.rs`
  - `qa_m1_21_state_unmarked_unbounded_is_gap` MOVE `crates/ledger/tests/all/declared_ranges.rs`
  - `qa_m1_21_state_unmarked_written_bounds_are_no_gap` MOVE `crates/ledger/tests/all/declared_ranges.rs`
  - `qa_m1_21_state_cited_unbounded_is_declared` MOVE `crates/ledger/tests/all/declared_ranges.rs`
  - `qa_m1_21_state_provisional_unbounded` MOVE `crates/ledger/tests/all/declared_ranges.rs`
  - `qa_m1_21_state_provisional_written_bounds_are_no_gap` MOVE `crates/ledger/tests/all/declared_ranges.rs`
  - `qa_m1_21_marked_fresh_cited_generates_on_coolwarm` MOVE `crates/ledger/tests/all/declared_ranges.rs`
  - `qa_m1_21_marked_fresh_provisional_generates_on_coolwarm` MOVE `crates/ledger/tests/all/declared_ranges.rs`
  - `qa_m1_21_gap_diverging_vector_refused` MOVE `crates/ledger/tests/all/declared_ranges.rs`
  - `qa_m1_21_drawn_fields_cite_a_source` MOVE `crates/ledger/tests/all/declared_ranges.rs`
- `crates/ledger/tests/all/qa_TASK-M2-01.rs`
  - `qa_link_registry_complete_entries_are_the_docs` MOVE `crates/ledger/tests/all/link_registry.rs`
  - `qa_link_registry_complete_deleting_fails_generation` DELETE? `crates/ledger/tests/all/link_registry.rs:link_registry_complete_deleting_a_member_fails_generation` (name overlap 0.75)
  - `qa_link_registry_generated_files_current` DELETE? `crates/ledger/tests/all/link_registry.rs:link_registry_complete_generated_files_are_current` (name overlap 0.71)
  - `qa_link_registry_trees_in_the_closed_list` MOVE `crates/ledger/tests/all/link_registry.rs`
  - `qa_link_codomain_compat_by_codomain` MOVE `crates/ledger/tests/all/link_registry.rs`
  - `qa_link_codomain_compat_defaults` MOVE `crates/ledger/tests/all/link_registry.rs`
  - `qa_link_codomain_compat_registration` MOVE `crates/ledger/tests/all/link_registry.rs`
  - `qa_link_registry_two_notes_per_block` DELETE? `crates/ledger/tests/all/link_registry.rs:link_registry_complete_two_notes_per_block` (name overlap 0.86)
  - `qa_link_registry_chart_constants` DELETE? `crates/ledger/tests/all/link_registry.rs:link_registry_chart_constants` (same name without qa prefix)
  - `qa_link_registry_no_constant_literals` MOVE `crates/ledger/tests/all/link_registry.rs`
  - `qa_link_registry_constants_read_by_name` MOVE `crates/ledger/tests/all/link_registry.rs`
  - `qa_link_registry_params_are_chart_constants` DELETE? `crates/ledger/tests/all/link_registry.rs:link_registry_chart_constants` (name overlap 0.67)
- `crates/ledger/tests/all/qa_TASK-M2-03.rs`
  - `qa_m2_03_q_mass_declared` DELETE? `crates/ledger/tests/all/declared_ranges.rs:declared_ranges_q_mass_declared` (name overlap 0.75)
  - `qa_m2_03_q_mass_baseline_row` MOVE `crates/ledger/tests/all/link_params.rs`
  - `qa_m2_03_rho_angle_declared` MOVE `crates/ledger/tests/all/link_params.rs`
- `crates/ledger/tests/all/qa_TASK-M2-03_ranges.rs`
  - `qa_m2_03_magnitudes_declared` MOVE `crates/ledger/tests/all/link_params.rs`
  - `qa_m2_03_rho_angle_declared_exactly` MOVE `crates/ledger/tests/all/link_params.rs`
- `crates/ledger/tests/all/qa_TASK-M2-30.rs`
  - `qa_hashed_pi_is_the_f64_value` MOVE `crates/ledger/tests/all/circle.rs`
  - `qa_emitted_f32_pi_below` MOVE `crates/ledger/tests/all/circle.rs`
- `crates/ledger/tests/all/qa_TASK-M2-31.rs`
  - `qa_non_finite_twin_every_view_every_payload` MOVE `crates/ledger/tests/all/renderquad.rs`
  - `qa_non_finite_twin_the_infinite_sentinels_are_the_unset_values` MOVE `crates/ledger/tests/all/renderquad.rs`
  - `qa_non_finite_measured_over_the_finite_samples` MOVE `crates/ledger/tests/all/renderquad.rs`
  - `qa_non_finite_wgsl_every_view_bit_test_in_order` MOVE `crates/ledger/tests/all/renderquad.rs`
- `crates/ledger/tests/all/qa_TASK-M2-33.rs`
  - `qa_m2_33_names_every_state_and_detail` DELETE? `crates/ledger/tests/all/display_names.rs:display_names_every_state_and_detail` (name overlap 0.83)
  - `qa_m2_33_bodies_and_pairs` MOVE `crates/ledger/tests/all/display_names.rs`
  - `qa_m2_33_class_names` DELETE? `crates/ledger/tests/all/display_names.rs:display_names_class_names` (name overlap 0.67)
  - `qa_m2_33_no_internal_id_in_any_key` MOVE `crates/ledger/tests/all/display_names.rs`
  - `qa_m2_33_no_internal_id_legends_read_the_names` MOVE `crates/ledger/tests/all/display_names.rs`
  - `qa_m2_33_predicate_agrees` MOVE `crates/ledger/tests/all/display_names.rs`
  - `qa_m2_33_machine_data_stays_0_based` MOVE `crates/ledger/tests/all/display_names.rs`
- `crates/ledger/tests/all/qa_TASK-M2-41.rs`
  - `qa_m241_declared` MOVE `crates/ledger/tests/all/payload_wgsl.rs`
  - `qa_m241_c1_injected_refused` MOVE `crates/ledger/tests/all/payload_wgsl.rs`
  - `qa_m241_range_widened_refused` MOVE `crates/ledger/tests/all/payload_wgsl.rs`
  - `qa_m241_range_interior_sampled` MOVE `crates/ledger/tests/all/payload_wgsl.rs`
  - `qa_m241_hash` MOVE `crates/ledger/tests/all/payload_wgsl.rs`
  - `qa_m241_hash_floor_record_is_the_one_change` MOVE `crates/ledger/tests/all/payload_wgsl.rs`
  - `qa_m241_hash_floor_constants_are_the_one_change` MOVE `crates/ledger/tests/all/payload_wgsl.rs`
  - `qa_m241_hash_departed_is_the_one_change` MOVE `crates/ledger/tests/all/payload_wgsl.rs`
  - `qa_m241_hash_closure_sentinel_is_the_one_change` MOVE `crates/ledger/tests/all/payload_wgsl.rs`
  - `qa_m241_hash_lag_register_is_the_one_change` MOVE `crates/ledger/tests/all/payload_wgsl.rs`
  - `qa_m241_hash_periodic_beta_is_the_one_change` MOVE `crates/ledger/tests/all/payload_wgsl.rs`
  - `qa_m241_hash_budget_and_drift_is_the_one_change` MOVE `crates/ledger/tests/all/payload_wgsl.rs`
  - `qa_m241_hash_reboot_registers_are_the_one_change` MOVE `crates/ledger/tests/all/payload_wgsl.rs`
  - `qa_m241_hash_i_max_is_the_one_change` MOVE `crates/ledger/tests/all/payload_wgsl.rs`
  - `qa_m241_range_with_active` MOVE `crates/ledger/tests/all/payload_wgsl.rs`
- `crates/ledger/tests/all/qa_TASK-M2-54.rs`
  - `qa_m2_54_entry_is_confirmed` MOVE `crates/ledger/tests/all/fragment_words.rs`
  - `qa_m2_54_entry_is_on_no_list` MOVE `crates/ledger/tests/all/fragment_words.rs`
  - `qa_m2_54_generated_file_is_unchanged` MOVE `crates/ledger/tests/all/fragment_words.rs`
  - `qa_m2_54_unhashed` MOVE `crates/ledger/tests/all/fragment_words.rs`
  - `qa_m2_54_doc_row_is_in_the_confirmed_table` MOVE `crates/ledger/tests/all/fragment_words.rs`
- `crates/ledger/tests/all/qa_TASK-M3-06_tau.rs`
  - `qa_tau_is_the_provisional_number` MOVE `crates/ledger/tests/all/constants.rs`
  - `qa_tau_waits_for_the_m3_gate` MOVE `crates/ledger/tests/all/constants.rs`
  - `qa_tau_cites_a_calibration_at_m3` MOVE `crates/ledger/tests/all/constants.rs`
- `crates/ledger/tests/all/qa_TASK-M3-11.rs`
  - `qa_m311_departed_row` MOVE `crates/ledger/tests/all/theta_ref.rs`
  - `qa_m311_departed_moves_the_version` MOVE `crates/ledger/tests/all/theta_ref.rs`
  - `qa_m311_delta_dep_in_measured_gap` MOVE `crates/ledger/tests/all/theta_ref.rs`
  - `qa_m311_theta_ref_entries_each_move_the_version` MOVE `crates/ledger/tests/all/theta_ref.rs`
- `crates/ledger/tests/all/qa_TASK-M3-13.rs`
  - `qa_m3_13_mean_y_declared` DELETE? `crates/ledger/tests/all/declared_ranges.rs:declared_ranges_mean_y_declared` (name overlap 0.75)
  - `qa_m3_13_mean_y_view_ramp` MOVE `crates/ledger/tests/all/link_params.rs`
- `crates/ledger/tests/all/qa_TASK-M3-71.rs`
  - `qa_coll_floor_register_entries` MOVE `crates/ledger/tests/all/drift_floor_defaults.rs`
  - `qa_coll_floor_constants_move_the_version` MOVE `crates/ledger/tests/all/drift_floor_defaults.rs`
- `crates/ledger/tests/all/qa_TASK-M5-01.rs`
  - `qa_quad_reduction_layout_ledger_is_section_3_7_table` DELETE? `crates/ledger/tests/all/quad_reduction.rs:quad_reduction_layout_ledger_is_the_section_3_7_table` (name overlap 0.88)
  - `qa_quad_reduction_members_validity_and_n_unresolved_types` MOVE `crates/ledger/tests/all/quad_reduction.rs`
  - `qa_quad_reduction_f16_members_within_f16_or_overflow` MOVE `crates/ledger/tests/all/quad_reduction.rs`
  - `qa_quad_reduction_histogram_capacity_bins_and_bound` MOVE `crates/ledger/tests/all/quad_reduction.rs`
  - `qa_quad_reduction_size_wgsl_is_176_with_section_3_7_offsets` MOVE `crates/ledger/tests/all/quad_reduction.rs`
  - `layout_static_f16_qa_refuses_and_passes_by_r248_r312` MOVE `crates/ledger/tests/all/quad_reduction.rs`
  - `layout_static_f16_qa_generated_wgsl_has_no_f16` DELETE? `crates/ledger/tests/all/quad_reduction.rs:layout_static_f16_generated_wgsl_declares_no_f16` (name overlap 0.75)
  - `layout_static_f16_qa_wgsl_accessors_read_known_binary16` MOVE `crates/ledger/tests/all/quad_reduction.rs`
  - `qa_quad_reduction_members_no_escape_reads_identities_on_gpu` MOVE `crates/ledger/tests/all/quad_reduction.rs`
  - `qa_quad_reduction_members_f16_sentinel_exact_binary16` DELETE? `crates/ledger/tests/all/quad_reduction.rs:quad_reduction_members_f16_sentinel_is_its_exact_binary16_bits` (name overlap 0.70)
- `crates/ledger/tests/all/qa_TASK-M5-01_bin.rs`
  - `qa_quad_reduction_bin_index_rust_is_payload_rule` MOVE `crates/ledger/tests/all/quad_reduction.rs`
  - `qa_quad_reduction_bin_index_wgsl_is_payload_rule` MOVE `crates/ledger/tests/all/quad_reduction.rs`
  - `qa_quad_reduction_bin_index_doc_states_rule` MOVE `crates/ledger/tests/all/quad_reduction.rs`
- `crates/ledger/tests/all/qa_TASK-M5-32.rs`
  - `declared_ranges_qa_m5_32_doc_rows_match_ledger` MOVE `crates/ledger/tests/all/declared_ranges.rs`
  - `declared_ranges_qa_m5_32_citation_names_formula_section` MOVE `crates/ledger/tests/all/declared_ranges.rs`
  - `declared_ranges_qa_m5_32_template_not_coolwarm` MOVE `crates/ledger/tests/all/declared_ranges.rs`
  - `declared_ranges_qa_m5_32_unbounded_fixture_coolwarm` DELETE? `crates/ledger/tests/all/declared_ranges.rs:declared_ranges_one_signed_unbounded_fixture_is_coolwarm` (name overlap 0.62)
  - `declared_ranges_qa_m5_32_formula_values_in_declared_range` MOVE `crates/ledger/tests/all/declared_ranges.rs`

#### prin: 9 qa files, 3156 lines, 15 delete candidates, 30 to move

| qa file | tests | lines | controls | delete? | move | target (behaviour-named) | foreign controls |
|---|---:|---:|---:|---:|---:|---|---|
| `crates/prin/tests/qa_TASK-M0-01.rs` | 2 | 26 | 0 | 0 | 2 | `crates/prin/tests/node.rs` |  |
| `crates/prin/tests/qa_TASK-M0-01_controls.rs` | 0 | 24 | 2 | 0 | 0 | `crates/prin/src/profile/diff.rs` | qa_prin_refuses_an_unknown_argument, qa_prin_help_succeeds_and_prints_usage |
| `crates/prin/tests/qa_TASK-M0-18.rs` | 27 | 1615 | 27 | 13 | 14 | `crates/prin/tests/profile.rs` |  |
| `crates/prin/tests/qa_TASK-M0-18_base.rs` | 1 | 138 | 1 | 1 | 0 | `crates/prin/src/profile/diff.rs` |  |
| `crates/prin/tests/qa_TASK-M0-18_rulings.rs` | 7 | 403 | 7 | 1 | 6 | `crates/prin/tests/profile.rs` |  |
| `crates/prin/tests/qa_TASK-M0-44.rs` | 1 | 67 | 1 | 0 | 1 | `crates/prin/src/profile/run.rs` |  |
| `crates/prin/tests/qa_TASK-M0-47.rs` | 3 | 265 | 3 | 0 | 3 | `crates/prin/src/profile/run.rs` |  |
| `crates/prin/tests/qa_TASK-M0-51.rs` | 4 | 594 | 6 | 0 | 4 | `crates/prin/tests/profile.rs` | qa_m051_show_states_bytes_dropped_after_the_summary_line_silent, qa_m051_diff_states_bytes_then_compares_after |
| `crates/prin/tests/support/qa_m0_01.rs` | 0 | 24 | 0 | 0 | 0 | `crates/prin/src/profile/diff.rs` |  |

Per test:

- `crates/prin/tests/qa_TASK-M0-01.rs`
  - `qa_prin_help_succeeds_and_prints_usage` MOVE `crates/prin/tests/node.rs`
  - `qa_prin_refuses_an_unknown_argument` MOVE `crates/prin/tests/node.rs`
- `crates/prin/tests/qa_TASK-M0-01_controls.rs`
- `crates/prin/tests/qa_TASK-M0-18.rs`
  - `qa_profile_file_is_json_lines_against_schema_v1` DELETE? `crates/prin/tests/profile.rs:profile_file_is_json_lines_against_schema` (name overlap 0.88)
  - `qa_profile_file_header_has_build_hash_and_canonical_config` DELETE? `crates/prin/tests/profile.rs:profile_file_header_holds_build_hash_and_config` (name overlap 0.70)
  - `qa_profile_file_header_has_build_hash_and_canonical_config_commit` DELETE? `crates/prin/tests/profile.rs:profile_file_header_holds_build_hash_and_config` (name overlap 0.64)
  - `qa_profile_file_reads_back` DELETE? `crates/prin/tests/profile.rs:profile_file_reads_back` (same name without qa prefix)
  - `qa_profile_scenario_same_count_and_sequence_twice` DELETE? `crates/prin/tests/profile.rs:profile_scenario_same_sequence_twice` (name overlap 0.71)
  - `qa_profile_scenario_same_count_and_sequence_twice_count` DELETE? `crates/prin/tests/profile.rs:profile_scenario_same_sequence_twice` (name overlap 0.71)
  - `qa_profile_scenario_unregistered_name_refused` DELETE? `crates/prin/tests/profile.rs:profile_scenario_unregistered_refused` (name overlap 0.80)
  - `qa_profile_diff_six_percent_each_scope_kind` MOVE `crates/prin/tests/profile.rs`
  - `qa_profile_diff_speedup_is_not_a_regression` MOVE `crates/prin/tests/profile.rs`
  - `qa_profile_diff_compares_p95_not_mean_or_max` MOVE `crates/prin/tests/profile.rs`
  - `qa_profile_diff_repeated_scope_sums` MOVE `crates/prin/tests/profile.rs`
  - `qa_profile_diff_from_zero` MOVE `crates/prin/tests/profile.rs`
  - `qa_profile_diff_missing_scope_listed_not_failed` DELETE? `crates/prin/tests/profile.rs:profile_diff_missing_scope_listed` (name overlap 0.71)
  - `qa_profile_diff_unreadable_file_refused` MOVE `crates/prin/tests/profile.rs`
  - `qa_profile_diff_threshold_is_exact` DELETE? `crates/prin/tests/profile.rs:profile_diff_threshold_is_exact` (same name without qa prefix)
  - `qa_profile_diff_new_without_frames_exits_2` DELETE? `crates/prin/tests/profile.rs:profile_diff_no_frames_new_exits_2` (name overlap 0.71)
  - `qa_profile_diff_incomplete_trace_says_so_and_compares` MOVE `crates/prin/tests/profile.rs`
  - `qa_profile_diff_incomplete_trace_says_so_and_compares_bytes` MOVE `crates/prin/tests/profile.rs`
  - `qa_profile_diff_cut_line_with_newline_is_unreadable` MOVE `crates/prin/tests/profile.rs`
  - `qa_profile_show_pretty_indents_and_keeps_values` MOVE `crates/prin/tests/profile.rs`
  - `qa_profile_show_pretty_indents_and_keeps_values_indent` MOVE `crates/prin/tests/profile.rs`
  - `qa_profile_show_plain_prints_file_unchanged` DELETE? `crates/prin/tests/profile.rs:profile_show_plain_prints_lines_unchanged` (name overlap 0.71)
  - `qa_profile_no_gpu_synthetic_header` MOVE `crates/prin/tests/profile.rs`
  - `qa_profile_no_gpu_synthetic_header_missing_key` MOVE `crates/prin/tests/profile.rs`
  - `qa_profile_no_gpu_run_requests_no_adapter` DELETE? `crates/prin/src/profile/run.rs:profile_no_gpu_synthetic_run_requests_no_adapter` (name overlap 0.86)
  - `qa_profile_no_gpu_typed_and_schema_accept_none` DELETE? `crates/prin/tests/profile.rs:profile_no_gpu_typed_and_schema_accept_the_header` (name overlap 0.70)
  - `qa_profile_no_gpu_null_is_not_a_missing_key` MOVE `crates/prin/tests/profile.rs`
- `crates/prin/tests/qa_TASK-M0-18_base.rs`
  - `qa_profile_diff_base_without_frames_exits_2` DELETE? `crates/prin/src/profile/diff.rs:profile_diff_no_frames_base_exits_2` (name overlap 0.71)
- `crates/prin/tests/qa_TASK-M0-18_rulings.rs`
  - `qa_r327_config_frames_is_a_json_number` MOVE `crates/prin/tests/profile.rs`
  - `qa_r327_frames_past_u32_refused` DELETE? `crates/prin/tests/profile.rs:profile_file_frames_past_u32_refused` (name overlap 0.67)
  - `qa_r329_run_writes_both_core_counts` MOVE `crates/prin/tests/profile.rs`
  - `qa_r329_total_reported_on_macos_and_linux` MOVE `crates/prin/tests/profile.rs`
  - `qa_r329_core_counts_in_range_accepted` MOVE `crates/prin/tests/profile.rs`
  - `qa_r329_not_v1_core_counts_rejected` MOVE `crates/prin/tests/profile.rs`
  - `qa_r329_writer_writes_total_or_null` MOVE `crates/prin/tests/profile.rs`
- `crates/prin/tests/qa_TASK-M0-44.rs`
  - `qa_profile_no_gpu_fast_math_recorded` MOVE `crates/prin/src/profile/run.rs`
- `crates/prin/tests/qa_TASK-M0-47.rs`
  - `qa_profile_stream_completed_run_is_a_complete_session` MOVE `crates/prin/src/profile/run.rs`
  - `qa_profile_stream_killed_mid_session` MOVE `crates/prin/src/profile/run.rs`
  - `qa_profile_stream_unwritable_trace_fails_naming_it` MOVE `crates/prin/src/profile/run.rs`
- `crates/prin/tests/qa_TASK-M0-51.rs`
  - `qa_m051_show_states_bytes_dropped_after_the_summary_line` MOVE `crates/prin/tests/profile.rs`
  - `qa_m051_diff_states_bytes_then_compares` MOVE `crates/prin/tests/profile.rs`
  - `qa_m051_diff_states_bytes_before_a_no_frames_refusal` MOVE `crates/prin/tests/profile.rs`
  - `qa_m051_diff_incomplete_session_still_says_so` MOVE `crates/prin/tests/profile.rs`
- `crates/prin/tests/support/qa_m0_01.rs`

#### gui: 47 qa files, 38878 lines, 112 delete candidates, 387 to move

| qa file | tests | lines | controls | delete? | move | target (behaviour-named) | foreign controls |
|---|---:|---:|---:|---:|---:|---|---|
| `crates/gui/tests/qa_TASK-M0-57.rs` | 1 | 86 | 0 | 0 | 1 | `crates/gui/src/tests/present_fills_window_mock.rs` |  |
| `crates/gui/tests/qa_TASK-M0-66.rs` | 1 | 98 | 0 | 0 | 1 | `crates/gui/src/tests/labels_and_values.rs` |  |
| `crates/gui/tests/qa_TASK-M2-32.rs` | 2 | 347 | 0 | 0 | 2 | `crates/gui/tests/outcome_legend_recorded.rs` |  |
| `crates/gui/tests/qa_TASK-M2-33.rs` | 3 | 320 | 0 | 2 | 1 | `crates/gui/src/tests/mock_content.rs` |  |
| `crates/gui/tests/qa_TASK-M6-24.rs` | 15 | 1123 | 0 | 5 | 10 | `crates/gui/src/tests/mock_status_line.rs` |  |
| `crates/gui/tests/qa_TASK-M6-25.rs` | 16 | 838 | 0 | 7 | 9 | `crates/gui/src/tests/mock_keyboard.rs` |  |
| `crates/gui/tests/qa_TASK-M6-25_recheck.rs` | 9 | 506 | 0 | 1 | 8 | `crates/gui/src/tests/mock_keyboard_windows.rs` |  |
| `crates/gui/tests/qa_TASK-M6-26.rs` | 18 | 1690 | 0 | 5 | 13 | `crates/gui/src/tests/mock_manifold_view.rs` |  |
| `crates/gui/tests/qa_TASK-M6-27.rs` | 15 | 1838 | 0 | 3 | 12 | `crates/gui/src/tests/mock_tile_bounds.rs` |  |
| `crates/gui/tests/qa_TASK-M6-28.rs` | 22 | 1552 | 0 | 5 | 17 | `crates/gui/src/tests/mock_windows_open.rs` |  |
| `crates/gui/tests/qa_TASK-M6-28_recheck.rs` | 8 | 757 | 0 | 0 | 8 | `crates/gui/src/tests/mock_lock_badge.rs` |  |
| `crates/gui/tests/qa_TASK-M6-29.rs` | 17 | 1509 | 0 | 7 | 10 | `crates/gui/src/tests/canvas_gestures_mock.rs` |  |
| `crates/gui/tests/qa_TASK-M6-30.rs` | 8 | 1101 | 0 | 2 | 6 | `crates/gui/src/tests/f3_fills_window_mock.rs` |  |
| `crates/gui/tests/qa_TASK-M6-31.rs` | 17 | 1701 | 0 | 12 | 5 | `crates/gui/src/tests/mock_keyboard_modes.rs` |  |
| `crates/gui/tests/qa_TASK-M6-32.rs` | 12 | 1161 | 0 | 3 | 9 | `crates/gui/src/tests/mock_console_keys.rs` |  |
| `crates/gui/tests/qa_TASK-M6-32_r456.rs` | 9 | 569 | 0 | 0 | 9 | `crates/gui/src/tests/mock_text_click.rs` |  |
| `crates/gui/tests/qa_TASK-M6-33.rs` | 15 | 1770 | 0 | 6 | 9 | `crates/gui/src/tests/compass_cross_section.rs` |  |
| `crates/gui/tests/qa_TASK-M6-34.rs` | 17 | 1349 | 0 | 7 | 10 | `crates/gui/src/tests/compass_plucker.rs` |  |
| `crates/gui/tests/qa_TASK-M6-35.rs` | 15 | 1075 | 0 | 1 | 14 | `crates/gui/src/tests/mock_compass_steer_physical.rs` |  |
| `crates/gui/tests/qa_TASK-M6-36.rs` | 16 | 1219 | 0 | 9 | 7 | `crates/gui/src/tests/mock_trajectory_pin.rs` |  |
| `crates/gui/tests/qa_TASK-M6-37.rs` | 9 | 804 | 0 | 1 | 8 | `crates/gui/src/tests/degenerate_tilt_guards.rs` |  |
| `crates/gui/tests/qa_TASK-M6-38.rs` | 16 | 1453 | 0 | 7 | 9 | `crates/gui/src/tests/tilt_targets.rs` |  |
| `crates/gui/tests/qa_TASK-M6-39.rs` | 13 | 1279 | 0 | 9 | 4 | `crates/gui/src/tests/mock_live_drag.rs` |  |
| `crates/gui/tests/qa_TASK-M6-40.rs` | 40 | 2164 | 0 | 5 | 35 | `crates/gui/src/tests/mock_cube_axis_buttons.rs` |  |
| `crates/gui/tests/qa_TASK-M6-41.rs` | 10 | 770 | 0 | 0 | 10 | `crates/gui/src/tests/mock_keyboard_nav_state.rs` |  |
| `crates/gui/tests/qa_TASK-M6-42.rs` | 15 | 892 | 0 | 4 | 11 | `crates/gui/src/tests/mock_windows_move_resize.rs` |  |
| `crates/gui/tests/qa_TASK-M6-43.rs` | 11 | 1240 | 0 | 3 | 8 | `crates/gui/src/tests/mock_layout_splitters.rs` |  |
| `crates/gui/tests/qa_TASK-M6-44.rs` | 23 | 1493 | 0 | 0 | 23 | `crates/gui/src/tests/mock_console_height.rs` |  |
| `crates/gui/tests/qa_TASK-M6-44_compass_cover.rs` | 2 | 205 | 0 | 0 | 2 | `crates/gui/src/tests/mock_compass_views.rs` |  |
| `crates/gui/tests/qa_TASK-M6-44_cpu_part.rs` | 9 | 399 | 0 | 0 | 9 | `crates/gui/src/tests/console_open_close.rs` |  |
| `crates/gui/tests/qa_TASK-M6-44_figure_clip.rs` | 3 | 180 | 0 | 0 | 3 | `crates/gui/src/tests/mock_home.rs` |  |
| `crates/gui/tests/qa_TASK-M6-44_figure_menu.rs` | 3 | 209 | 0 | 0 | 3 | `crates/gui/src/tests/mock_reachability.rs` |  |
| `crates/gui/tests/qa_TASK-M6-44_fit_hide.rs` | 2 | 140 | 0 | 0 | 2 | `crates/gui/src/tests/node_needs_window.rs` |  |
| `crates/gui/tests/qa_TASK-M6-44_hidden_editor_focus.rs` | 2 | 124 | 0 | 0 | 2 | `crates/gui/src/tests/labels_and_values.rs` |  |
| `crates/gui/tests/qa_TASK-M6-44_label_strip.rs` | 5 | 370 | 0 | 0 | 5 | `crates/gui/src/tests/mock_console_height.rs` |  |
| `crates/gui/tests/qa_TASK-M6-44_reach.rs` | 4 | 257 | 0 | 0 | 4 | `crates/gui/src/tests/mock_console_height.rs` |  |
| `crates/gui/tests/qa_TASK-M6-45.rs` | 16 | 1297 | 0 | 0 | 16 | `crates/gui/src/tests/mock_home.rs` |  |
| `crates/gui/tests/qa_TASK-M6-46.rs` | 9 | 807 | 0 | 2 | 7 | `crates/gui/src/tests/mock_debug_view.rs` |  |
| `crates/gui/tests/qa_TASK-M6-46_env.rs` | 1 | 135 | 0 | 0 | 1 | `crates/gui/src/tests/mock_compass_slice_follows_pointer.rs` |  |
| `crates/gui/tests/qa_TASK-M6-47.rs` | 12 | 762 | 0 | 0 | 12 | `crates/gui/src/tests/f3_fill_modes.rs` |  |
| `crates/gui/tests/qa_TASK-M6-53.rs` | 6 | 627 | 0 | 0 | 6 | `crates/gui/src/tests/mock_lattice.rs` |  |
| `crates/gui/tests/qa_TASK-M6-55.rs` | 9 | 585 | 0 | 0 | 9 | `crates/gui/src/tests/layout_least_window.rs` |  |
| `crates/gui/tests/qa_TASK-M6-56.rs` | 16 | 703 | 0 | 5 | 11 | `crates/gui/src/tests/manifold_view_basis.rs` |  |
| `crates/gui/tests/qa_TASK-M8-121.rs` | 5 | 251 | 0 | 0 | 5 | `crates/gui/src/tests/measure_panel.rs` |  |
| `crates/gui/tests/qa_TASK-M8-86.rs` | 15 | 641 | 0 | 1 | 14 | `crates/gui/src/tests/measure_panel.rs` |  |
| `crates/gui/tests/qa_TASK-M8-86_console.rs` | 5 | 384 | 0 | 0 | 5 | `crates/gui/src/tests/mock_text_click.rs` |  |
| `crates/gui/tests/qa_TASK-M8-86_display.rs` | 2 | 98 | 0 | 0 | 2 | `crates/gui/src/tests/measure_display.rs` |  |

Per test:

- `crates/gui/tests/qa_TASK-M0-57.rs`
  - `qa_m0_57_mock_canvas_reads_dx12_as_this_build` MOVE `crates/gui/src/tests/present_fills_window_mock.rs`
- `crates/gui/tests/qa_TASK-M0-66.rs`
  - `qa_the_near_corner_values_are_set_by_the_angles` MOVE `crates/gui/src/tests/labels_and_values.rs`
- `crates/gui/tests/qa_TASK-M2-32.rs`
  - `qa_m2_32_legend_outcome_key` MOVE `crates/gui/tests/outcome_legend_recorded.rs`
  - `qa_m2_32_legend_swatches_drawn` MOVE `crates/gui/tests/outcome_legend_recorded.rs`
- `crates/gui/tests/qa_TASK-M2-33.rs`
  - `qa_m2_33_legend_keys_read_the_shown_names` DELETE? `crates/gui/src/tests/mock_legend_keys.rs:mock_legend_keys_read_the_display_names` (name overlap 0.62)
  - `qa_m2_33_fates_are_the_shown_names` MOVE `crates/gui/src/tests/mock_content.rs`
  - `qa_m2_33_drawn_frame_shows_no_internal_id` DELETE? `crates/gui/src/tests/mock_hover.rs:mock_hover_frame_shows_no_internal_id` (name overlap 0.62)
- `crates/gui/tests/qa_TASK-M6-24.rs`
  - `qa_mock_engine_set_field_undo_redo_and_no_history` MOVE `crates/gui/src/tests/mock_status_line.rs`
  - `qa_mock_engine_conformance_same_case_list_as_the_real_engine` MOVE `crates/gui/src/tests/mock_status_line.rs`
  - `qa_mock_engine_snapshot_follows_the_frame_summary_definition` MOVE `crates/gui/src/tests/mock_status_line.rs`
  - `qa_mock_engine_events_once_in_the_snapshot` DELETE? `crates/gui/src/tests/mock_engine.rs:mock_engine_events_arrive_once_in_the_snapshot` (name overlap 0.88)
  - `qa_mock_engine_clock_plays_and_holds` DELETE? `crates/gui/src/tests/mock_engine.rs:mock_engine_app_clock_plays_and_holds` (name overlap 0.86)
  - `qa_mock_tag_exactly_on_the_mock` DELETE? `crates/gui/src/tests/mock_tag.rs:mock_tag_shown_exactly_on_the_mock` (name overlap 0.83)
  - `qa_f3_hides_and_shows_the_layer` MOVE `crates/gui/src/tests/mock_status_line.rs`
  - `qa_footer_warning_error_and_console_nothing_over_the_figure` MOVE `crates/gui/src/tests/mock_status_line.rs`
  - `qa_status_line_on_the_mock` MOVE `crates/gui/src/tests/mock_status_line.rs`
  - `qa_status_line_absent_values_read_a_dash` DELETE? `crates/gui/src/tests/mock_status_line.rs:mock_status_line_absent_values_read_a_dash` (name overlap 0.88)
  - `qa_theme_dark_default_ubuntu_and_ubuntu_mono` MOVE `crates/gui/src/tests/mock_status_line.rs`
  - `qa_theme_font_committed_with_licence_and_digest` MOVE `crates/gui/src/tests/mock_status_line.rs`
  - `qa_capture_figure_identical_under_f3_warning_and_console` MOVE `crates/gui/src/tests/mock_status_line.rs`
  - `qa_capture_command_writes_png_and_names` MOVE `crates/gui/src/tests/mock_status_line.rs`
  - `qa_window_opens_on_the_mock` DELETE? `crates/gui/src/tests/cli.rs:cli_opens_the_window_on_the_mock` (name overlap 0.83)
- `crates/gui/tests/qa_TASK-M6-25.rs`
  - `qa_scope_tab_order_mock_eight_big_scopes_cycle` DELETE? `crates/gui/src/tests/scope_tab_order_mock.rs:scope_tab_order_mock_footer_is_big_scope_eight` (name overlap 0.60)
  - `qa_scope_tab_order_mock_shift_tab_undoes_tab` DELETE? `crates/gui/src/tests/scope_tab_order_mock.rs:scope_tab_order_mock_shift_tab_cycles_back` (name overlap 0.62)
  - `qa_scope_tab_order_mock_enter_on_manifold_view_enters_chart` DELETE? `crates/gui/src/tests/scope_tab_order_mock.rs:scope_tab_order_mock_enter_manifold_view_enters_chart` (name overlap 0.90)
  - `qa_mock_keyboard_esc_backs_out_one_level` MOVE `crates/gui/src/tests/mock_keyboard.rs`
  - `qa_mock_keyboard_tab_from_a_sub_scope_goes_to_the_next_big_scope` MOVE `crates/gui/src/tests/mock_keyboard.rs`
  - `qa_mock_keyboard_focus_is_view_ui_state` DELETE? `crates/gui/src/tests/mock_keyboard.rs:mock_keyboard_focus_in_view_ui` (name overlap 0.62)
  - `qa_mock_keyboard_arrows_adjust_a_focused_value_shift_x10_alt_x0_1` MOVE `crates/gui/src/tests/mock_keyboard.rs`
  - `qa_mock_keyboard_breadcrumb_reads_the_spec_example` MOVE `crates/gui/src/tests/mock_keyboard.rs`
  - `qa_mock_keyboard_a_later_screen_joins_the_tab_order` MOVE `crates/gui/src/tests/mock_keyboard.rs`
  - `qa_mock_keyboard_held_key_delays_then_repeats_at_the_declared_rate` DELETE? `crates/gui/src/tests/mock_keyboard.rs:mock_keyboard_held_key_delays_then_repeats` (name overlap 0.64)
  - `qa_mock_keyboard_held_key_rate_independent_of_the_frame_rate` MOVE `crates/gui/src/tests/mock_keyboard.rs`
  - `qa_mock_keyboard_held_tab_repeats_too` DELETE? `crates/gui/src/tests/mock_keyboard.rs:mock_keyboard_held_tab_repeats` (name overlap 0.83)
  - `qa_mock_keyboard_question_mark_opens_shortcuts_esc_closes` MOVE `crates/gui/src/tests/mock_keyboard.rs`
  - `qa_capture_focus_moves_only_the_ring_and_the_breadcrumb` DELETE? `crates/gui/src/tests/mock_keyboard.rs:mock_keyboard_focus_moves_only_ring_and_breadcrumb` (name overlap 0.60)
  - `qa_capture_figure_focus_ring_leaves_the_figure_untouched` MOVE `crates/gui/src/tests/mock_keyboard.rs`
  - `qa_capture_shortcuts_over_everything_then_esc_restores` MOVE `crates/gui/src/tests/mock_keyboard.rs`
- `crates/gui/tests/qa_TASK-M6-25_recheck.rs`
  - `qa_mock_keyboard_menu_enter_goes_in_esc_backs_out_one_level` MOVE `crates/gui/src/tests/mock_keyboard_windows.rs`
  - `qa_mock_keyboard_arrows_move_between_the_top_bar_menus` MOVE `crates/gui/src/tests/mock_keyboard_windows.rs`
  - `qa_mock_keyboard_help_keys_entry_opens_the_shortcuts` DELETE? `crates/gui/src/tests/mock_keyboard.rs:mock_keyboard_help_keys_opens_shortcuts` (name overlap 0.75)
  - `qa_mock_keyboard_shortcuts_take_the_pointer` MOVE `crates/gui/src/tests/mock_keyboard_windows.rs`
  - `qa_mock_keyboard_question_mark_closes_the_shortcuts` MOVE `crates/gui/src/tests/mock_keyboard_windows.rs`
  - `qa_mock_keyboard_shortcuts_list_f3_and_a_later_screens_keys` MOVE `crates/gui/src/tests/mock_keyboard_windows.rs`
  - `qa_mock_keyboard_held_key_stops_when_the_window_loses_focus` MOVE `crates/gui/src/tests/mock_keyboard_windows.rs`
  - `qa_mock_keyboard_held_key_adjusts_nothing_while_the_layer_is_hidden` MOVE `crates/gui/src/tests/mock_keyboard_windows.rs`
  - `qa_mock_keyboard_held_key_does_not_resume_after_the_layer_is_shown_again` MOVE `crates/gui/src/tests/mock_keyboard_windows.rs`
- `crates/gui/tests/qa_TASK-M6-26.rs`
  - `qa_mock_manifold_view_every_value_emits_one_set_field_on_z0_or_basis` DELETE? `crates/gui/src/tests/mock_manifold_view.rs:mock_manifold_view_every_value_emits_one_setfield_on_z0_or_the_basis` (name overlap 0.73)
  - `qa_mock_lock_badge_k_locks_at_the_point_and_leaves_the_view` DELETE? `crates/gui/src/tests/mock_lock_badge.rs:mock_lock_badge_k_over_a_point_locks_there_and_leaves_the_view` (name overlap 0.71)
  - `qa_mock_lock_badge_reticle_at_the_pin_and_pin_on_the_compass` DELETE? `crates/gui/src/tests/mock_lock_badge.rs:mock_lock_badge_the_reticle_sits_at_the_pin` (name overlap 0.64)
  - `qa_mock_manifold_view_locked_sliders_read_anchor_plus_offset_and_move_by_excursion` DELETE? `crates/gui/src/tests/mock_manifold_view.rs:mock_manifold_view_locked_sliders_read_anchor_plus_offset_and_move_as_an_excursion` (name overlap 0.80)
  - `qa_mock_lock_badge_unlock_keeps_the_view_and_inspector_opens_a_window` MOVE `crates/gui/src/tests/mock_manifold_view.rs`
  - `qa_mock_figure_navigation_a_pan_is_one_set_field_on_z0` DELETE? `crates/gui/src/tests/mock_figure_navigation.rs:mock_figure_navigation_a_drag_is_one_setfield_on_z0` (name overlap 0.62)
  - `qa_mock_figure_navigation_a_zoom_is_one_set_field_on_the_basis` MOVE `crates/gui/src/tests/mock_manifold_view.rs`
  - `qa_mock_figure_navigation_figure_keys_pan_and_zoom` MOVE `crates/gui/src/tests/mock_manifold_view.rs`
  - `qa_mock_figure_navigation_the_stand_in_is_redrawn_shifted_and_scaled` MOVE `crates/gui/src/tests/mock_manifold_view.rs`
  - `qa_mock_axis_labels_ends_follow_a_pan` MOVE `crates/gui/src/tests/mock_manifold_view.rs`
  - `qa_mock_manifold_view_one_group_sections_in_order` MOVE `crates/gui/src/tests/mock_manifold_view.rs`
  - `qa_mock_manifold_view_precision_warning_by_events_not_depth` MOVE `crates/gui/src/tests/mock_manifold_view.rs`
  - `qa_mock_compass_switches_mode_by_the_slider_touched` MOVE `crates/gui/src/tests/mock_manifold_view.rs`
  - `qa_mock_compass_reads_out_the_tilt_and_rotation_angles` MOVE `crates/gui/src/tests/mock_manifold_view.rs`
  - `qa_mock_compass_arrows_tilt_and_shift_arrows_tilt_ten_times` MOVE `crates/gui/src/tests/mock_manifold_view.rs`
  - `qa_mock_keyboard_enter_reaches_every_control_of_each_section` MOVE `crates/gui/src/tests/mock_manifold_view.rs`
  - `qa_mock_keyboard_shift_and_alt_steps_on_this_screen` MOVE `crates/gui/src/tests/mock_manifold_view.rs`
  - `qa_mock_keyboard_breadcrumb_names_manifold_view_navigate_zoom` MOVE `crates/gui/src/tests/mock_manifold_view.rs`
- `crates/gui/tests/qa_TASK-M6-27.rs`
  - `qa_time_play_advances_through_no_history_setfields_and_pause_stops_it` MOVE `crates/gui/src/tests/mock_tile_bounds.rs`
  - `qa_time_step_moves_one_time_step` MOVE `crates/gui/src/tests/mock_tile_bounds.rs`
  - `qa_time_a_scrub_is_one_setfield` MOVE `crates/gui/src/tests/mock_tile_bounds.rs`
  - `qa_time_keys_in_both_modes` MOVE `crates/gui/src/tests/mock_tile_bounds.rs`
  - `qa_tile_bounds_toggle_is_one_set_field_on_the_overlay_set` DELETE? `crates/gui/src/tests/mock_tile_bounds.rs:mock_tile_bounds_toggle_is_one_setfield_on_the_overlay_set` (name overlap 0.75)
  - `qa_tile_bounds_drawn_by_the_mock_not_the_gui` DELETE? `crates/gui/src/tests/mock_tile_bounds.rs:mock_tile_bounds_drawn_by_the_mock_not_the_gui` (name overlap 1.00)
  - `qa_tile_bounds_pan_and_zoom_with_the_stand_in` MOVE `crates/gui/src/tests/mock_tile_bounds.rs`
  - `qa_tile_bounds_pixels_change_in_the_figure_only` DELETE? `crates/gui/src/tests/mock_tile_bounds.rs:mock_tile_bounds_pixels_change_in_the_figure_only` (name overlap 0.89)
  - `qa_overlays_menu_holds_g2_toggles_grouped_with_all_off_and_save` MOVE `crates/gui/src/tests/mock_tile_bounds.rs`
  - `qa_legend_draws_exactly_the_keys_received` MOVE `crates/gui/src/tests/mock_tile_bounds.rs`
  - `qa_legend_running_swatch_is_the_not_yet_style` MOVE `crates/gui/src/tests/mock_tile_bounds.rs`
  - `qa_hover_label_path_and_under_cursor_follow_the_sample` MOVE `crates/gui/src/tests/mock_tile_bounds.rs`
  - `qa_keyboard_scopes_in_g3_order_and_the_legend_is_read_only` MOVE `crates/gui/src/tests/mock_tile_bounds.rs`
  - `qa_sphere_turns_in_degrees_per_second_frame_rate_independent` MOVE `crates/gui/src/tests/mock_tile_bounds.rs`
  - `qa_kept_orbit_tabs_stay_on_their_orbit_when_another_is_kept` MOVE `crates/gui/src/tests/mock_tile_bounds.rs`
- `crates/gui/tests/qa_TASK-M6-28.rs`
  - `qa_scope_tab_order_mock_footer_after_legend_then_the_top_bar` MOVE `crates/gui/src/tests/mock_windows_open.rs`
  - `qa_mock_keyboard_enter_on_the_footer_opens_the_console_on_its_header_bar` DELETE? `crates/gui/src/tests/mock_keyboard_windows.rs:mock_keyboard_windows_enter_on_the_footer_opens_the_console_on_its_header_bar` (name overlap 0.92)
  - `qa_mock_keyboard_a_footer_click_opens_the_console_with_the_focus_and_esc_returns_it` MOVE `crates/gui/src/tests/mock_windows_open.rs`
  - `qa_mock_keyboard_enter_on_the_footer_takes_the_focus_into_a_console_an_error_opened` MOVE `crates/gui/src/tests/mock_windows_open.rs`
  - `qa_mock_keyboard_console_sections_in_tab_order_stay_inside` MOVE `crates/gui/src/tests/mock_windows_open.rs`
  - `qa_mock_keyboard_console_filters_copy_and_clear_by_the_keys` MOVE `crates/gui/src/tests/mock_windows_open.rs`
  - `qa_mock_keyboard_console_text_filter_types_only_after_enter` MOVE `crates/gui/src/tests/mock_windows_open.rs`
  - `qa_mock_keyboard_console_question_mark_and_ctrl_z_while_typing_are_the_fields` MOVE `crates/gui/src/tests/mock_windows_open.rs`
  - `qa_mock_keyboard_console_entry_list_scrolls_only_after_enter` MOVE `crates/gui/src/tests/mock_windows_open.rs`
  - `qa_mock_keyboard_console_esc_returns_to_the_footer_or_windows_console` DELETE? `crates/gui/src/tests/mock_keyboard_windows.rs:mock_keyboard_windows_esc_closes_the_console_back_to_the_footer` (name overlap 0.67)
  - `qa_mock_keyboard_a_raised_error_opens_the_console_without_moving_the_focus` DELETE? `crates/gui/src/tests/mock_keyboard_windows.rs:mock_keyboard_windows_a_raised_error_opens_the_console_without_moving_the_focus` (name overlap 0.92)
  - `qa_console_is_the_footer_opened_with_its_columns_filters_copy_and_clear` MOVE `crates/gui/src/tests/mock_windows_open.rs`
  - `qa_console_filters_and_clear_by_click` MOVE `crates/gui/src/tests/mock_windows_open.rs`
  - `qa_mock_windows_open_each_window_from_the_windows_menu` DELETE? `crates/gui/src/tests/mock_windows_open.rs:mock_windows_open_each_from_its_windows_menu_entry` (name overlap 0.60)
  - `qa_mock_windows_open_from_the_top_bar_the_manifold_view_and_the_trajectory_panel` MOVE `crates/gui/src/tests/mock_windows_open.rs`
  - `qa_mock_windows_chart_builder_previews_are_square` MOVE `crates/gui/src/tests/mock_windows_open.rs`
  - `qa_mock_windows_run_window_under_the_contract_names` MOVE `crates/gui/src/tests/mock_windows_open.rs`
  - `qa_mock_windows_display_window_fixed_order_and_legend_never_fate` MOVE `crates/gui/src/tests/mock_windows_open.rs`
  - `qa_mock_windows_profiler_tabs_and_trace_in_schema_v1` MOVE `crates/gui/src/tests/mock_windows_open.rs`
  - `qa_mock_windows_export_and_share_image_state_and_present` MOVE `crates/gui/src/tests/mock_windows_open.rs`
  - `qa_mock_windows_present_mode_hides_the_chrome_until_esc` DELETE? `crates/gui/src/tests/mock_windows_open.rs:mock_windows_open_present_mode_hides_the_chrome_and_esc_returns` (name overlap 0.67)
  - `qa_mock_windows_inspector_frame_tabs_panes_and_one_timeline` MOVE `crates/gui/src/tests/mock_windows_open.rs`
- `crates/gui/tests/qa_TASK-M6-28_recheck.rs`
  - `qa_mock_windows_share_link_carries_the_canonical_snapshot` MOVE `crates/gui/src/tests/mock_lock_badge.rs`
  - `qa_mock_windows_run_t_horizon_is_the_horizon_sent_on_recompute` MOVE `crates/gui/src/tests/mock_lock_badge.rs`
  - `qa_mock_keyboard_open_in_inspector_acts_only_while_locked` MOVE `crates/gui/src/tests/mock_lock_badge.rs`
  - `qa_mock_windows_open_full_viewer_opens_the_inspector` MOVE `crates/gui/src/tests/mock_lock_badge.rs`
  - `qa_mock_windows_the_wheel_scroll_stays_and_a_focus_move_scrolls_back` MOVE `crates/gui/src/tests/mock_lock_badge.rs`
  - `qa_mock_windows_inspector_draws_the_g8_readouts` MOVE `crates/gui/src/tests/mock_lock_badge.rs`
  - `qa_inspector_l_z_and_masses_on_a_known_answer` MOVE `crates/gui/src/tests/mock_lock_badge.rs`
  - `qa_inspector_l_z_on_a_two_point_path` MOVE `crates/gui/src/tests/mock_lock_badge.rs`
- `crates/gui/tests/qa_TASK-M6-29.rs`
  - `qa_mock_stain_four_surfaces_laid_out_as_part_ii_1` MOVE `crates/gui/src/tests/canvas_gestures_mock.rs`
  - `qa_mock_stain_library_drawer_collapses_and_the_canvas_takes_its_width` MOVE `crates/gui/src/tests/canvas_gestures_mock.rs`
  - `qa_canvas_gestures_mock_click_selects_opening_the_inspector_and_empty_click_deselects` DELETE? `crates/gui/src/tests/canvas_gestures_mock.rs:canvas_gestures_mock_click_selects_and_empty_deselects` (name overlap 0.73)
  - `qa_canvas_gestures_mock_marquee_selects_exactly_the_nodes_it_covers` MOVE `crates/gui/src/tests/canvas_gestures_mock.rs`
  - `qa_canvas_gestures_mock_dragging_a_node_moves_it_and_its_wires_follow` DELETE? `crates/gui/src/tests/canvas_gestures_mock.rs:canvas_gestures_mock_drag_moves_a_node_and_its_wires_follow` (name overlap 0.77)
  - `qa_canvas_gestures_mock_a_multi_selection_moves_together` DELETE? `crates/gui/src/tests/canvas_gestures_mock.rs:canvas_gestures_mock_selection_moves_together` (name overlap 0.75)
  - `qa_canvas_gestures_mock_middle_drag_pans` MOVE `crates/gui/src/tests/canvas_gestures_mock.rs`
  - `qa_canvas_gestures_mock_space_drag_pans` MOVE `crates/gui/src/tests/canvas_gestures_mock.rs`
  - `qa_canvas_gestures_mock_scroll_zooms` DELETE? `crates/gui/src/tests/canvas_gestures_mock.rs:canvas_gestures_mock_scroll_zooms_about_the_pointer` (name overlap 0.62)
  - `qa_mock_stain_preview_keeps_the_viewports_aspect` DELETE? `crates/gui/src/tests/mock_stain_preview.rs:mock_stain_preview_keeps_the_viewport_aspect` (name overlap 0.75)
  - `qa_mock_stain_preview_is_square_for_a_square_viewport` MOVE `crates/gui/src/tests/canvas_gestures_mock.rs`
  - `qa_mock_stain_preview_an_edit_is_a_set_field_and_the_preview_changes` MOVE `crates/gui/src/tests/canvas_gestures_mock.rs`
  - `qa_mock_keyboard_stain_tab_and_shift_tab_reach_the_big_scopes_in_order` DELETE? `crates/gui/src/tests/mock_keyboard_stain.rs:mock_keyboard_stain_tab_and_shift_tab_walk_the_big_scopes` (name overlap 0.69)
  - `qa_mock_keyboard_stain_enter_reaches_each_kind_of_control` MOVE `crates/gui/src/tests/canvas_gestures_mock.rs`
  - `qa_mock_keyboard_stain_enter_on_a_node_selects_it_in_navigation_mode` DELETE? `crates/gui/src/tests/mock_keyboard_stain.rs:mock_keyboard_stain_enter_on_a_node_selects_it` (name overlap 0.75)
  - `qa_mock_keyboard_stain_a_param_steps_by_its_base_step_in_interaction_mode` MOVE `crates/gui/src/tests/canvas_gestures_mock.rs`
  - `qa_mock_keyboard_stain_one_ring_orange_navigating_blue_interacting` MOVE `crates/gui/src/tests/canvas_gestures_mock.rs`
- `crates/gui/tests/qa_TASK-M6-30.rs`
  - `qa_f3_off_past_the_rect_is_the_field_panned_into_it` MOVE `crates/gui/src/tests/f3_fills_window_mock.rs`
  - `qa_placement_never_reaches_the_quick_render_or_the_preview` MOVE `crates/gui/src/tests/f3_fills_window_mock.rs`
  - `qa_f3_off_tile_bounds_cover_the_window` DELETE? `crates/gui/src/tests/f3_fills_window_mock.rs:f3_fills_window_mock_tile_bounds_cover_the_window` (name overlap 0.67)
  - `qa_f3_off_flagged_pixels_are_hatched_past_the_rect_only` MOVE `crates/gui/src/tests/f3_fills_window_mock.rs`
  - `qa_present_case_fills_the_window_as_f3_off` DELETE? `crates/gui/src/tests/present_fills_window_mock.rs:present_fills_window_mock_as_f3_off` (name overlap 0.67)
  - `qa_layer_shown_returns_the_figure_to_its_rect_and_edits_nothing` MOVE `crates/gui/src/tests/f3_fills_window_mock.rs`
  - `qa_f3_off_bounds_at_panned_and_grid_aligned_views` MOVE `crates/gui/src/tests/f3_fills_window_mock.rs`
  - `qa_f3_off_bounds_unbroken_across_the_shown_rect_edge` MOVE `crates/gui/src/tests/f3_fills_window_mock.rs`
- `crates/gui/tests/qa_TASK-M6-31.rs`
  - `qa_mock_compass_modes_open_in_tilt_and_follow_the_buttons` DELETE? `crates/gui/src/tests/mock_compass.rs:mock_compass_modes_open_in_tilt_and_switch_by_buttons_and_sliders` (name overlap 0.62)
  - `qa_mock_compass_modes_the_buttons_follow_the_slider_touched` MOVE `crates/gui/src/tests/mock_keyboard_modes.rs`
  - `qa_mock_compass_modes_a_tilt_drag_on_and_off_the_plane_tilts_once` MOVE `crates/gui/src/tests/mock_keyboard_modes.rs`
  - `qa_mock_compass_modes_a_slice_drag_anywhere_moves_along_the_normal` DELETE? `crates/gui/src/tests/mock_compass.rs:mock_compass_modes_a_slice_drag_anywhere_moves_along_the_normal` (same name without qa prefix)
  - `qa_mock_compass_modes_locked_a_slice_drag_is_an_excursion_along_the_normal_through_the_anchor` DELETE? `crates/gui/src/tests/mock_compass.rs:mock_compass_modes_locked_a_slice_drag_leaves_the_anchor_along_the_normal` (name overlap 0.69)
  - `qa_mock_compass_modes_no_drag_and_no_key_turns_the_view` MOVE `crates/gui/src/tests/mock_keyboard_modes.rs`
  - `qa_mock_keyboard_modes_a_tab_lands_on_the_big_scope_and_the_arrows_move_between_big_scopes` MOVE `crates/gui/src/tests/mock_keyboard_modes.rs`
  - `qa_mock_keyboard_modes_a_slider_needs_enter_and_esc_comes_back_out` DELETE? `crates/gui/src/tests/mock_keyboard_modes.rs:mock_keyboard_modes_a_slider_needs_enter_and_esc_comes_back_out` (same name without qa prefix)
  - `qa_mock_keyboard_modes_tab_ctrl_z_and_question_keep_their_meaning_in_interaction_mode` DELETE? `crates/gui/src/tests/mock_keyboard_modes.rs:mock_keyboard_modes_tab_ctrl_z_and_question_keep_their_meaning_in_interaction_mode` (same name without qa prefix)
  - `qa_mock_keyboard_modes_the_figure_shortcuts_act_in_either_mode_and_its_arrows_need_enter` DELETE? `crates/gui/src/tests/mock_keyboard_modes.rs:mock_keyboard_modes_the_figure_shortcuts_act_in_either_mode_and_its_arrows_need_enter` (same name without qa prefix)
  - `qa_mock_keyboard_modes_enter_on_the_legend_does_nothing` DELETE? `crates/gui/src/tests/mock_keyboard_modes.rs:mock_keyboard_modes_enter_on_the_legend_does_nothing_and_on_a_button_clicks` (name overlap 0.69)
  - `qa_mock_keyboard_modes_the_compass_scope_and_enter_on_a_button` DELETE? `crates/gui/src/tests/mock_keyboard_modes.rs:mock_keyboard_modes_enter_on_the_legend_does_nothing_and_on_a_button_clicks` (name overlap 0.60)
  - `qa_mock_keyboard_modes_the_ring_is_orange_navigating_and_hyperlink_blue_interacting` DELETE? `crates/gui/src/tests/mock_keyboard_modes.rs:mock_keyboard_modes_the_ring_is_orange_navigating_and_blue_interacting` (name overlap 0.92)
  - `qa_capture_navigation_and_interaction_differ_only_in_the_colours` DELETE? `crates/gui/src/tests/mock_keyboard_modes.rs:mock_keyboard_modes_navigation_and_interaction_differ_only_in_the_colours` (name overlap 0.67)
  - `qa_mock_compass_keys_the_compass_tilt_and_slice_are_siblings_in_that_order` DELETE? `crates/gui/src/tests/mock_compass.rs:mock_compass_keys_the_compass_tilt_and_slice_are_siblings` (name overlap 0.75)
  - `qa_mock_compass_keys_tilt_mode_arrows_tilt_by_the_tilt_step` MOVE `crates/gui/src/tests/mock_keyboard_modes.rs`
  - `qa_mock_compass_keys_slice_mode_arrows_move_along_the_normal_by_the_slice_step` DELETE? `crates/gui/src/tests/mock_compass.rs:mock_compass_keys_slice_mode_arrows_move_along_the_normal` (name overlap 0.83)
- `crates/gui/tests/qa_TASK-M6-32.rs`
  - `qa_r450_the_console_lands_on_its_header_bar_scope_from_the_footer_and_the_menu` MOVE `crates/gui/src/tests/mock_console_keys.rs`
  - `qa_r450_one_script_reaches_every_header_element_the_log_and_close_in_every_state` MOVE `crates/gui/src/tests/mock_console_keys.rs`
  - `qa_r450_enter_on_close_and_esc_at_the_top_level_close_back_to_the_opener` MOVE `crates/gui/src/tests/mock_console_keys.rs`
  - `qa_r450_the_search_field_types_after_enter_and_keeps_its_text` DELETE? `crates/gui/src/tests/mock_console_keys.rs:mock_console_keys_the_search_field_types_after_enter_and_keeps_its_text` (name overlap 0.77)
  - `qa_r450_the_breadcrumb_follows_the_two_scopes` MOVE `crates/gui/src/tests/mock_console_keys.rs`
  - `qa_r450_the_log_scrolls_by_entry_page_and_end_over_the_whole_filtered_list` DELETE? `crates/gui/src/tests/mock_console_keys.rs:mock_console_keys_the_log_scrolls_by_entry_page_and_end_over_the_whole_list` (name overlap 0.73)
  - `qa_r450_an_empty_list_keeps_the_log_in_place` MOVE `crates/gui/src/tests/mock_console_keys.rs`
  - `qa_r450_a_click_on_a_console_control_moves_the_keyboards_focus_onto_it` DELETE? `crates/gui/src/tests/mock_console_keys.rs:mock_console_keys_a_click_moves_the_keyboards_focus_onto_the_control` (name overlap 0.69)
  - `qa_r450_after_an_auto_open_a_click_then_the_keys_reach_copy_clear_and_close` MOVE `crates/gui/src/tests/mock_console_keys.rs`
  - `qa_r450_a_clicked_search_field_follows_g3s_text_field` MOVE `crates/gui/src/tests/mock_console_keys.rs`
  - `qa_r450_every_drawn_console_control_is_reached_in_every_state_in_one_order` MOVE `crates/gui/src/tests/mock_console_keys.rs`
  - `qa_r450_every_other_window_reaches_every_drawn_control_and_its_close` MOVE `crates/gui/src/tests/mock_console_keys.rs`
- `crates/gui/tests/qa_TASK-M6-32_r456.rs`
  - `qa_r456_a_click_on_the_search_field_types_at_once_then_g3s_rules_hold` MOVE `crates/gui/src/tests/mock_text_click.rs`
  - `qa_r456_tab_while_typing_after_a_click_lands_on_the_log` MOVE `crates/gui/src/tests/mock_text_click.rs`
  - `qa_r456_a_click_on_any_other_console_control_lands_in_navigation_mode` MOVE `crates/gui/src/tests/mock_text_click.rs`
  - `qa_r456_typing_then_a_click_on_copy_or_the_log_lands_in_navigation_there` MOVE `crates/gui/src/tests/mock_text_click.rs`
  - `qa_r456_typing_then_a_figure_click_ends_typing_and_keeps_the_focus_on_the_field` MOVE `crates/gui/src/tests/mock_text_click.rs`
  - `qa_r456_a_click_on_a_run_window_text_field_types_at_once` MOVE `crates/gui/src/tests/mock_text_click.rs`
  - `qa_r456_a_click_on_the_stain_librarys_filter_types_at_once` MOVE `crates/gui/src/tests/mock_text_click.rs`
  - `qa_r456_typing_in_the_filter_then_a_click_off_it_ends_typing` MOVE `crates/gui/src/tests/mock_text_click.rs`
  - `qa_r456_a_drag_across_the_search_field_types_at_once` MOVE `crates/gui/src/tests/mock_text_click.rs`
- `crates/gui/tests/qa_TASK-M6-33.rs`
  - `qa_compass_cross_section_sweep_is_the_decoders_plane_and_a_convex_polygon` MOVE `crates/gui/src/tests/compass_cross_section.rs`
  - `qa_compass_cross_section_untilted_is_the_rectangle_at_the_depth` DELETE? `crates/gui/src/tests/compass_cross_section.rs:compass_cross_section_untilted_is_the_rectangle_at_the_depth` (same name without qa prefix)
  - `qa_compass_cross_section_slice_mode_draws_the_tilted_plane_through_z0s_point` DELETE? `crates/gui/src/tests/compass_cross_section.rs:compass_cross_section_slice_mode_draws_the_tilted_plane_through_z0` (name overlap 0.77)
  - `qa_compass_cross_section_rect_hex_and_triangle_cases` MOVE `crates/gui/src/tests/compass_cross_section.rs`
  - `qa_compass_cross_section_a_pan_leaves_the_drawing_and_the_offset_alone_is_clamped` DELETE? `crates/gui/src/tests/compass_cross_section.rs:compass_cross_section_a_pan_leaves_the_plane_and_the_offset_clamps` (name overlap 0.60)
  - `qa_compass_cross_section_the_cut_near_the_corners` DELETE? `crates/gui/src/tests/compass_cross_section.rs:compass_cross_section_near_the_corners` (name overlap 0.86)
  - `qa_compass_cross_section_at_the_four_corners_no_slice_and_the_readout_says_so` MOVE `crates/gui/src/tests/compass_cross_section.rs`
  - `qa_compass_cross_section_locked_at_a_corner_the_pin_is_at_the_anchor` DELETE? `crates/gui/src/tests/compass_cross_section.rs:compass_cross_section_locked_at_a_corner_the_pin_is_at_the_anchor` (same name without qa prefix)
  - `qa_mock_compass_cube_cases_are_painted_as_the_reference_draws_its_cube` MOVE `crates/gui/src/tests/compass_cross_section.rs`
  - `qa_mock_compass_cube_the_slice_sits_among_the_edges_by_its_depth` MOVE `crates/gui/src/tests/compass_cross_section.rs`
  - `qa_mock_compass_cube_no_slice_painted_at_a_corner_and_the_pin_kept_when_locked` MOVE `crates/gui/src/tests/compass_cross_section.rs`
  - `qa_mock_compass_cube_readouts_per_mode` DELETE? `crates/gui/src/tests/mock_compass_cube.rs:mock_compass_cube_readout_per_mode` (name overlap 0.71)
  - `qa_mock_compass_cube_slice_mode_drags` MOVE `crates/gui/src/tests/compass_cross_section.rs`
  - `qa_mock_compass_cube_tilt_mode_drags` MOVE `crates/gui/src/tests/compass_cross_section.rs`
  - `qa_mock_compass_cube_eases_in_the_drawing_only` MOVE `crates/gui/src/tests/compass_cross_section.rs`
- `crates/gui/tests/qa_TASK-M6-34.rs`
  - `qa_compass_plucker_sum_of_squares_is_one_over_random_non_orthonormal_planes` MOVE `crates/gui/src/tests/compass_plucker.rs`
  - `qa_compass_plucker_is_the_basis_not_the_tilt_angles` MOVE `crates/gui/src/tests/compass_plucker.rs`
  - `qa_compass_plucker_an_axis_plane_lights_exactly_its_cell_at_plus_or_minus_one` MOVE `crates/gui/src/tests/compass_plucker.rs`
  - `qa_compass_plucker_a_rotation_within_the_plane_leaves_every_cell` DELETE? `crates/gui/src/tests/compass_plucker.rs:compass_plucker_a_rotation_within_the_plane_leaves_every_cell` (same name without qa prefix)
  - `qa_compass_plucker_dominant_cell_and_readout_name_the_largest_p` DELETE? `crates/gui/src/tests/compass_plucker.rs:compass_plucker_the_dominant_cell_and_the_readout_name_the_largest` (name overlap 0.90)
  - `qa_compass_position_gauge_bars_are_z0_over_the_half_range_clamped` MOVE `crates/gui/src/tests/compass_plucker.rs`
  - `qa_compass_position_gauge_slice_axis_follows_the_preset_and_a_slice_edit_keeps_the_grid` DELETE? `crates/gui/src/tests/compass_position_gauge.rs:compass_position_gauge_highlights_the_slice_axis_and_follows_the_preset` (name overlap 0.64)
  - `qa_mock_compass_views_open_on_cube_and_views_and_modes_are_independent` MOVE `crates/gui/src/tests/compass_plucker.rs`
  - `qa_mock_compass_views_a_slice_slider_in_plucker_sets_slice_and_keeps_the_view` DELETE? `crates/gui/src/tests/mock_compass_views.rs:mock_compass_views_a_slice_slider_in_plucker_sets_slice_and_keeps_plucker` (name overlap 0.85)
  - `qa_mock_compass_views_a_drag_in_a_grid_view_does_nothing` DELETE? `crates/gui/src/tests/mock_compass_views.rs:mock_compass_views_a_grid_view_drops_a_drag_in_progress` (name overlap 0.67)
  - `qa_mock_compass_plucker_names_on_both_edges_no_numbers_in_cells_and_hover` MOVE `crates/gui/src/tests/compass_plucker.rs`
  - `qa_mock_compass_steer_latent_every_cell_steers_once_and_undoes_exactly` MOVE `crates/gui/src/tests/compass_plucker.rs`
  - `qa_mock_compass_steer_latent_locked_keeps_the_anchor` MOVE `crates/gui/src/tests/compass_plucker.rs`
  - `qa_mock_compass_view_keys_seven_siblings_in_order_both_ways` DELETE? `crates/gui/src/tests/mock_compass_view_keys.rs:mock_compass_view_keys_the_siblings_in_order_both_ways` (name overlap 0.82)
  - `qa_mock_compass_view_keys_enter_on_a_view_button_switches_in_navigation_mode` MOVE `crates/gui/src/tests/compass_plucker.rs`
  - `qa_mock_compass_view_keys_the_cell_cursor_space_and_esc` DELETE? `crates/gui/src/tests/mock_compass_view_keys.rs:mock_compass_view_keys_space_steers_to_the_cursor_and_esc_returns` (name overlap 0.69)
  - `qa_mock_compass_view_keys_in_cube_the_arrows_tilt_and_the_first_three_keep_their_keys` MOVE `crates/gui/src/tests/compass_plucker.rs`
- `crates/gui/tests/qa_TASK-M6-35.rs`
  - `qa_compass_latent_jacobian_is_r_550s_on_the_decoder` MOVE `crates/gui/src/tests/mock_compass_steer_physical.rs`
  - `qa_compass_latent_jacobian_rank_is_8_unset_and_7_on_the_shell` MOVE `crates/gui/src/tests/mock_compass_steer_physical.rs`
  - `qa_compass_physical_views_the_grid_and_stretch_on_a_known_j` MOVE `crates/gui/src/tests/mock_compass_steer_physical.rs`
  - `qa_compass_physical_views_every_row_divides_by_its_range` MOVE `crates/gui/src/tests/mock_compass_steer_physical.rs`
  - `qa_compass_physical_views_a_vanishing_wedge_is_degenerate_whatever_js_scale` MOVE `crates/gui/src/tests/mock_compass_steer_physical.rs`
  - `qa_compass_physical_views_are_finite_at_the_decoders_extremes` MOVE `crates/gui/src/tests/mock_compass_steer_physical.rs`
  - `qa_mock_compass_steer_physical_is_js_preimage_on_a_full_rank_fixture` MOVE `crates/gui/src/tests/mock_compass_steer_physical.rs`
  - `qa_mock_compass_steer_physical_the_refusal_is_the_projector_and_scale_free` MOVE `crates/gui/src/tests/mock_compass_steer_physical.rs`
  - `qa_mock_compass_steer_physical_on_the_shell_refuses_what_h_predicts` MOVE `crates/gui/src/tests/mock_compass_steer_physical.rs`
  - `qa_mock_compass_steer_physical_on_the_decoder_lights_its_cell` DELETE? `crates/gui/src/tests/mock_compass_steer_physical.rs:mock_compass_steer_physical_every_cell_on_the_fixture_lights` (name overlap 0.67)
  - `qa_mock_compass_steer_physical_a_click_is_one_setfield_undone_by_one_ctrl_z` MOVE `crates/gui/src/tests/mock_compass_steer_physical.rs`
  - `qa_mock_compass_steer_physical_a_refused_click_logs_and_edits_nothing` MOVE `crates/gui/src/tests/mock_compass_steer_physical.rs`
  - `qa_compass_physical_views_the_pointer_leaving_the_figure_for_the_compass_returns_to_z0` MOVE `crates/gui/src/tests/mock_compass_steer_physical.rs`
  - `qa_compass_physical_views_the_readout_and_help_are_said` MOVE `crates/gui/src/tests/mock_compass_steer_physical.rs`
  - `qa_compass_physical_views_a_slice_edit_moves_j_and_not_plucker` MOVE `crates/gui/src/tests/mock_compass_steer_physical.rs`
- `crates/gui/tests/qa_TASK-M6-36.rs`
  - `qa_trajectory_pin_a_click_pins_and_hover_never_replaces_it` DELETE? `crates/gui/src/tests/mock_trajectory_pin.rs:mock_trajectory_pin_a_click_pins_and_hover_never_replaces_it` (name overlap 0.91)
  - `qa_trajectory_pin_holds_the_ic_through_pan_zoom_and_slice` DELETE? `crates/gui/src/tests/mock_trajectory_pin.rs:mock_trajectory_pin_holds_the_ic_through_a_pan_a_zoom_and_a_slice_edit` (name overlap 0.77)
  - `qa_trajectory_pin_a_drag_pans_and_does_not_pin` DELETE? `crates/gui/src/tests/mock_trajectory_pin.rs:mock_trajectory_pin_a_drag_pans_and_does_not_pin` (name overlap 0.89)
  - `qa_trajectory_pin_unpin_follows_the_cursor_again` MOVE `crates/gui/src/tests/mock_trajectory_pin.rs`
  - `qa_trajectory_pin_unpinned_the_panel_keeps_the_last_hover` DELETE? `crates/gui/src/tests/mock_trajectory_pin.rs:mock_trajectory_pin_unpinned_the_panel_keeps_the_last_sample` (name overlap 0.70)
  - `qa_trajectory_pin_p_pins_under_the_pointer_in_either_mode` DELETE? `crates/gui/src/tests/mock_trajectory_pin.rs:mock_trajectory_pin_p_pins_over_the_figure_in_either_mode` (name overlap 0.62)
  - `qa_trajectory_pin_the_figure_path_and_label_follow_the_pointer` MOVE `crates/gui/src/tests/mock_trajectory_pin.rs`
  - `qa_trajectory_pin_plus_with_the_mouse_keeps_the_shown_sample` MOVE `crates/gui/src/tests/mock_trajectory_pin.rs`
  - `qa_trajectory_pin_a_sim_key_change_reintegrates_the_ic` MOVE `crates/gui/src/tests/mock_trajectory_pin.rs`
  - `qa_trajectory_views_real_space_drags_and_zooms_about_the_pointer` DELETE? `crates/gui/src/tests/mock_trajectory_views.rs:mock_trajectory_views_real_space_drags_and_zooms_about_the_pointer` (name overlap 0.91)
  - `qa_trajectory_views_the_sphere_orbits_clamps_and_zooms` DELETE? `crates/gui/src/tests/mock_trajectory_views.rs:mock_trajectory_views_the_sphere_orbits_and_zooms` (name overlap 0.78)
  - `qa_trajectory_views_ticking_turn_resumes_from_the_view_as_it_stands` MOVE `crates/gui/src/tests/mock_trajectory_pin.rs`
  - `qa_trajectory_views_the_orbit_turns_the_view_never_the_data` DELETE? `crates/gui/src/tests/mock_trajectory_views.rs:mock_trajectory_views_the_orbit_turns_the_view_not_the_data` (name overlap 0.70)
  - `qa_trajectory_views_the_unwrapped_view_pans_and_zooms` DELETE? `crates/gui/src/tests/mock_trajectory_views.rs:mock_trajectory_views_the_unwrapped_view_pans_and_zooms` (name overlap 0.89)
  - `qa_trajectory_views_the_keys_pan_by_pan_and_zoom_by_zoomlog2` MOVE `crates/gui/src/tests/mock_trajectory_pin.rs`
  - `qa_trajectory_views_the_keys_turn_the_sphere_by_angle_and_zoom_it` MOVE `crates/gui/src/tests/mock_trajectory_pin.rs`
- `crates/gui/tests/qa_TASK-M6-37.rs`
  - `qa_s_is_b11s_closed_form_under_the_decoders_map` MOVE `crates/gui/src/tests/degenerate_tilt_guards.rs`
  - `qa_s_is_scale_free_and_two_r_for_unequal_norms` MOVE `crates/gui/src/tests/degenerate_tilt_guards.rs`
  - `qa_the_guards_cut_is_ten_to_minus_six` MOVE `crates/gui/src/tests/degenerate_tilt_guards.rs`
  - `qa_the_guards_decline_at_every_corner` MOVE `crates/gui/src/tests/degenerate_tilt_guards.rs`
  - `qa_the_guards_return_todays_values_off_the_corners` DELETE? `crates/gui/src/tests/degenerate_tilt_guards.rs:degenerate_tilt_guards_return_todays_values_off_the_corners` (name overlap 0.78)
  - `qa_locked_at_a_corner_a_basis_edit_sends_no_z0_edit` MOVE `crates/gui/src/tests/degenerate_tilt_guards.rs`
  - `qa_locked_inside_the_disc_a_drag_turns_about_the_pin` MOVE `crates/gui/src/tests/degenerate_tilt_guards.rs`
  - `qa_app_locked_tilt_drag_at_a_corner_sends_no_z0_edit` MOVE `crates/gui/src/tests/degenerate_tilt_guards.rs`
  - `qa_app_locked_tilt_drag_inside_the_disc_turns_about_the_pin` MOVE `crates/gui/src/tests/degenerate_tilt_guards.rs`
- `crates/gui/tests/qa_TASK-M6-38.rs`
  - `qa_tilt_targets_the_defaults_give_the_old_map_to_1e_15` DELETE? `crates/gui/src/tests/tilt_targets.rs:tilt_targets_the_defaults_give_todays_map` (name overlap 0.60)
  - `qa_tilt_targets_two_targets_tilt_each_axis_into_its_own` MOVE `crates/gui/src/tests/tilt_targets.rs`
  - `qa_tilt_targets_each_dropdown_lists_the_six_dimensions_not_in_the_plane` DELETE? `crates/gui/src/tests/tilt_targets.rs:tilt_targets_each_dropdown_offers_the_six_not_in_the_plane` (name overlap 0.75)
  - `qa_tilt_targets_the_dropdown_by_keys_enter_opens_esc_closes_unchanged_enter_picks` MOVE `crates/gui/src/tests/tilt_targets.rs`
  - `qa_tilt_targets_a_change_at_a_non_zero_angle_retilts_in_one_entry_undone_by_one_ctrl_z` MOVE `crates/gui/src/tests/tilt_targets.rs`
  - `qa_tilt_targets_a_change_at_a_zero_angle_edits_the_frame_alone` DELETE? `crates/gui/src/tests/tilt_targets.rs:tilt_targets_a_pick_at_zero_edits_the_frame_alone` (name overlap 0.75)
  - `qa_tilt_targets_a_preset_taking_x_resets_x_to_the_normal_and_the_angles_to_0` DELETE? `crates/gui/src/tests/tilt_targets.rs:tilt_targets_a_preset_taking_x_resets_it_and_the_angles` (name overlap 0.77)
  - `qa_tilt_targets_a_preset_taking_the_normal_moves_it_in_the_same_entry` DELETE? `crates/gui/src/tests/tilt_targets.rs:tilt_targets_a_preset_taking_the_normal_moves_it_in_one_entry` (name overlap 0.85)
  - `qa_tilt_targets_a_chart_basis_edit_taking_the_normal_moves_it` DELETE? `crates/gui/src/tests/tilt_targets.rs:tilt_targets_a_chart_basis_edit_taking_the_normal_moves_it` (same name without qa prefix)
  - `qa_tilt_targets_the_readout_names_both_targets_with_their_angles_in_either_mode` MOVE `crates/gui/src/tests/tilt_targets.rs`
  - `qa_mock_manifold_sections_navigate_has_centre_zoom_depth_and_lock_and_no_z0_boxes` MOVE `crates/gui/src/tests/tilt_targets.rs`
  - `qa_mock_manifold_sections_slice_centre_eight_sliders_each_number_box_edits_its_component` MOVE `crates/gui/src/tests/tilt_targets.rs`
  - `qa_mock_manifold_sections_tilt_has_tau1_tau2_gamma_with_number_boxes_and_nothing_editing_z0` MOVE `crates/gui/src/tests/tilt_targets.rs`
  - `qa_mock_manifold_sections_names_breadcrumb_and_keys` DELETE? `crates/gui/src/tests/mock_manifold_sections.rs:mock_manifold_sections_names_order_and_breadcrumb` (name overlap 0.75)
  - `qa_tilt_targets_a_retilt_keeps_the_other_angle_gamma_and_the_scale` MOVE `crates/gui/src/tests/tilt_targets.rs`
  - `qa_tilt_targets_a_plane_taking_a_target_resets_it_to_the_normal_moved_first` MOVE `crates/gui/src/tests/tilt_targets.rs`
- `crates/gui/tests/qa_TASK-M6-39.rs`
  - `qa_mock_compass_slice_follows_pointer_untilted` DELETE? `crates/gui/src/tests/mock_compass_slice_follows_pointer.rs:mock_compass_slice_follows_pointer_untilted` (same name without qa prefix)
  - `qa_mock_compass_slice_follows_pointer_tilted` DELETE? `crates/gui/src/tests/mock_compass_slice_follows_pointer.rs:mock_compass_slice_follows_pointer_tilted` (same name without qa prefix)
  - `qa_mock_compass_slice_follows_pointer_at_the_view_axis` DELETE? `crates/gui/src/tests/mock_compass_slice_follows_pointer.rs:mock_compass_slice_follows_pointer_at_the_view_axis` (same name without qa prefix)
  - `qa_mock_live_compass_drag_slice_mode` DELETE? `crates/gui/src/tests/mock_live_drag.rs:mock_live_compass_drag_slice_mode` (same name without qa prefix)
  - `qa_mock_live_compass_drag_tilt_mode` DELETE? `crates/gui/src/tests/mock_live_drag.rs:mock_live_compass_drag_tilt_mode` (same name without qa prefix)
  - `qa_mock_conformance_the_mock_keeps_history_keys` MOVE `crates/gui/src/tests/mock_live_drag.rs`
  - `qa_mock_live_slider_drag_slice_centre_of_the_normal` DELETE? `crates/gui/src/tests/mock_live_drag.rs:mock_live_slider_drag_slice_centre_of_the_normal` (same name without qa prefix)
  - `qa_mock_live_slider_drag_tau1` DELETE? `crates/gui/src/tests/mock_live_drag.rs:mock_live_slider_drag_tau1` (same name without qa prefix)
  - `qa_mock_live_slider_drag_tau2_pressed_at_its_end_switches_with_no_value_change` MOVE `crates/gui/src/tests/mock_live_drag.rs`
  - `qa_mock_live_slider_drag_a_click_into_gammas_box_switches_to_tilt` DELETE? `crates/gui/src/tests/mock_live_drag.rs:mock_live_slider_drag_a_click_into_gamma_switches` (name overlap 0.62)
  - `qa_mock_live_slider_drag_the_scrubber_follows_and_is_one_entry` DELETE? `crates/gui/src/tests/mock_live_drag.rs:mock_live_slider_drag_scrubber_and_pan_are_one_entry` (name overlap 0.62)
  - `qa_mock_live_slider_drag_the_figures_pan_follows_and_is_one_entry` MOVE `crates/gui/src/tests/mock_live_drag.rs`
  - `qa_mock_live_slider_drags_each_one_entry_and_one_line` MOVE `crates/gui/src/tests/mock_live_drag.rs`
- `crates/gui/tests/qa_TASK-M6-40.rs`
  - `qa_cube_axis_buttons_sit_on_their_edges_in_both_modes` DELETE? `crates/gui/src/tests/mock_cube_axis_buttons.rs:mock_cube_axis_buttons_sit_on_their_edges_in_both_modes` (name overlap 0.91)
  - `qa_cube_each_dropdown_lists_the_dimensions_not_on_the_other_two` DELETE? `crates/gui/src/tests/mock_cube_axis_buttons.rs:mock_cube_axis_buttons_each_dropdown_lists_the_dimensions_not_on_the_other_two` (name overlap 0.77)
  - `qa_cube_the_lists_follow_a_pick_so_no_dimension_can_appear_twice` MOVE `crates/gui/src/tests/mock_cube_axis_buttons.rs`
  - `qa_cube_picking_h_sets_the_pair_resets_the_angles_keeps_zoom_and_z0_in_one_entry` MOVE `crates/gui/src/tests/mock_cube_axis_buttons.rs`
  - `qa_cube_picking_v_sets_chart_vertical_and_one_taking_a_target_resets_it` MOVE `crates/gui/src/tests/mock_cube_axis_buttons.rs`
  - `qa_cube_a_locked_pick_turns_about_the_pin_in_one_entry` MOVE `crates/gui/src/tests/mock_cube_axis_buttons.rs`
  - `qa_cube_tilting_a_picked_pair_keeps_its_h_and_v_and_reads_its_angles` MOVE `crates/gui/src/tests/mock_cube_axis_buttons.rs`
  - `qa_cube_a_picked_pair_keeps_its_h_and_v_to_the_ends_of_the_range` MOVE `crates/gui/src/tests/mock_cube_axis_buttons.rs`
  - `qa_cube_a_tilt_dragged_to_90_and_back_stays_on_the_picked_pair` MOVE `crates/gui/src/tests/mock_cube_axis_buttons.rs`
  - `qa_cube_h_and_v_may_be_a_presets_axes_the_other_way_round` MOVE `crates/gui/src/tests/mock_cube_axis_buttons.rs`
  - `qa_cube_editing_q2_in_chart_moves_v` MOVE `crates/gui/src/tests/mock_cube_axis_buttons.rs`
  - `qa_cube_a_preset_change_moves_h_and_v` MOVE `crates/gui/src/tests/mock_cube_axis_buttons.rs`
  - `qa_cube_picking_d_sets_the_normal_and_retilts_a_following_target_in_one_entry` MOVE `crates/gui/src/tests/mock_cube_axis_buttons.rs`
  - `qa_cube_picking_d_at_rest_edits_the_frame_alone_and_a_target_off_it_keeps_its_own` MOVE `crates/gui/src/tests/mock_cube_axis_buttons.rs`
  - `qa_cube_the_third_axis_is_the_shown_targets_dropdown_in_tilt_mode` MOVE `crates/gui/src/tests/mock_cube_axis_buttons.rs`
  - `qa_cube_a_plucker_steer_onto_d_moves_d_by_the_slice_axis_rule_in_one_entry` MOVE `crates/gui/src/tests/mock_cube_axis_buttons.rs`
  - `qa_cube_a_plucker_space_steer_moves_d_too` MOVE `crates/gui/src/tests/mock_cube_axis_buttons.rs`
  - `qa_cube_h_v_d_are_siblings_after_the_view_buttons` MOVE `crates/gui/src/tests/mock_cube_axis_buttons.rs`
  - `qa_cube_keyboard_tab_to_the_compass_enter_right_to_h_enter_down_enter_picks` DELETE? `crates/gui/src/tests/mock_cube_axis_buttons.rs:mock_cube_axis_buttons_keyboard_tab_enter_right_to_h_enter_down_enter_picks` (name overlap 0.64)
  - `qa_cube_the_third_axis_scope_is_named_by_what_it_shows` MOVE `crates/gui/src/tests/mock_cube_axis_buttons.rs`
  - `qa_cube_third_axis_at_rest_follows_the_rule_and_the_readout_names_both_targets` MOVE `crates/gui/src/tests/mock_cube_axis_buttons.rs`
  - `qa_cube_third_axis_during_a_tau2_slider_drag_reads_y_back_to_x_when_it_ends` MOVE `crates/gui/src/tests/mock_cube_axis_buttons.rs`
  - `qa_cube_third_axis_during_a_tau1_slider_drag_reads_x_from_slice_mode_too` MOVE `crates/gui/src/tests/mock_cube_axis_buttons.rs`
  - `qa_cube_third_axis_during_a_compass_drag_shows_the_angle_moved_further_since_it_began` MOVE `crates/gui/src/tests/mock_cube_axis_buttons.rs`
  - `qa_cube_the_third_axis_label_takes_the_active_gestures_colour` MOVE `crates/gui/src/tests/mock_cube_axis_buttons.rs`
  - `qa_cube_a_tau2_drag_changes_the_labels_colour_while_it_lasts` MOVE `crates/gui/src/tests/mock_cube_axis_buttons.rs`
  - `qa_cube_draws_the_gestures_plane_with_the_other_angle_at_0` MOVE `crates/gui/src/tests/mock_cube_axis_buttons.rs`
  - `qa_cube_during_a_tau2_drag_it_draws_tau2s_plane` MOVE `crates/gui/src/tests/mock_cube_axis_buttons.rs`
  - `qa_cube_the_drawn_plane_passes_through_z0s_point_on_the_shown_frame` MOVE `crates/gui/src/tests/mock_cube_axis_buttons.rs`
  - `qa_cube_with_one_target_the_whole_plane_is_drawn_and_no_badge` DELETE? `crates/gui/src/tests/mock_cube_third_axis.rs:mock_cube_third_axis_with_one_target_no_badge_and_the_whole_plane` (name overlap 0.67)
  - `qa_cube_slice_mode_draws_b2s_plane_in_the_normals_frame` MOVE `crates/gui/src/tests/mock_cube_axis_buttons.rs`
  - `qa_cube_the_badge_shows_only_with_both_angles_set_into_different_targets` MOVE `crates/gui/src/tests/mock_cube_axis_buttons.rs`
  - `qa_cube_the_badge_click_sets_the_plucker_view_and_edits_nothing` MOVE `crates/gui/src/tests/mock_cube_axis_buttons.rs`
  - `qa_cube_the_badge_sits_in_the_top_right_corner_clear_of_the_drawing` MOVE `crates/gui/src/tests/mock_cube_axis_buttons.rs`
  - `qa_cube_the_badge_is_the_last_sibling_and_enter_on_it_sets_the_plucker_view` MOVE `crates/gui/src/tests/mock_cube_axis_buttons.rs`
  - `qa_cube_a_focus_on_the_badge_when_it_goes_stays_in_the_tree` MOVE `crates/gui/src/tests/mock_cube_axis_buttons.rs`
  - `qa_cube_a_physical_steer_moves_d_and_the_targets_by_the_rule_in_one_entry` MOVE `crates/gui/src/tests/mock_cube_axis_buttons.rs`
  - `qa_cube_no_physical_steer_leaves_d_or_a_target_on_the_plane_it_reads` MOVE `crates/gui/src/tests/mock_cube_axis_buttons.rs`
  - `qa_cube_a_locked_physical_steer_onto_d_turns_about_the_pin_in_one_entry` MOVE `crates/gui/src/tests/mock_cube_axis_buttons.rs`
  - `qa_cube_a_refused_physical_steer_keeps_the_frame` DELETE? `crates/gui/src/tests/mock_compass_steer_physical.rs:mock_compass_steer_physical_a_refused_steer_keeps_the_frame` (name overlap 0.70)
- `crates/gui/tests/qa_TASK-M6-41.rs`
  - `qa_it_starts_off_and_a_key_turns_it_on_outside_the_contract` MOVE `crates/gui/src/tests/mock_keyboard_nav_state.rs`
  - `qa_any_key_turns_it_on_where_the_focus_is` MOVE `crates/gui/src/tests/mock_keyboard_nav_state.rs`
  - `qa_a_mouse_open_leaves_it_off_whatever_it_was` MOVE `crates/gui/src/tests/mock_keyboard_nav_state.rs`
  - `qa_esc_closes_a_mouse_opened_window_as_from_the_keyboard_and_shows_the_ring_on_its_opener` MOVE `crates/gui/src/tests/mock_keyboard_nav_state.rs`
  - `qa_enter_after_a_click_on_copy_shows_the_ring_and_copies_nothing` MOVE `crates/gui/src/tests/mock_keyboard_nav_state.rs`
  - `qa_after_a_click_each_key_acts_as_always_and_shows_the_ring` MOVE `crates/gui/src/tests/mock_keyboard_nav_state.rs`
  - `qa_a_letter_after_a_click_on_the_figure_acts_and_shows_the_ring` MOVE `crates/gui/src/tests/mock_keyboard_nav_state.rs`
  - `qa_a_secondary_click_and_a_title_bar_drag_hide_it_a_scroll_and_a_hover_do_not` MOVE `crates/gui/src/tests/mock_keyboard_nav_state.rs`
  - `qa_a_clicked_search_field_shows_its_ring_on_the_first_key` MOVE `crates/gui/src/tests/mock_keyboard_nav_state.rs`
  - `qa_the_console_opening_on_an_error_leaves_it_as_it_was` MOVE `crates/gui/src/tests/mock_keyboard_nav_state.rs`
- `crates/gui/tests/qa_TASK-M6-42.rs`
  - `qa_m6_42_the_kept_title_bar_holds_the_title_row` MOVE `crates/gui/src/tests/mock_windows_move_resize.rs`
  - `qa_m6_42_a_title_bar_drag_moves_each_window_by_the_drag` DELETE? `crates/gui/src/tests/mock_windows_move_resize.rs:mock_windows_move_resize_a_title_bar_drag_moves_each_window_by_the_drag` (name overlap 0.69)
  - `qa_m6_42_a_drag_on_a_windows_body_does_not_move_it` MOVE `crates/gui/src/tests/mock_windows_move_resize.rs`
  - `qa_m6_42_each_edge_and_corner_resizes_and_stops_at_the_minimum` MOVE `crates/gui/src/tests/mock_windows_move_resize.rs`
  - `qa_m6_42_a_drag_off_any_side_keeps_it_partly_on_screen_and_draggable_back` MOVE `crates/gui/src/tests/mock_windows_move_resize.rs`
  - `qa_m6_42_a_resize_off_screen_keeps_the_title_bar_on_screen` MOVE `crates/gui/src/tests/mock_windows_move_resize.rs`
  - `qa_m6_42_shrinking_the_gui_keeps_each_window_partly_on_screen` DELETE? `crates/gui/src/tests/mock_windows_move_resize.rs:mock_windows_move_resize_shrinking_the_gui_keeps_each_window_on_screen` (name overlap 0.62)
  - `qa_m6_42_the_console_is_not_moved_by_a_drag_on_its_header` MOVE `crates/gui/src/tests/mock_windows_move_resize.rs`
  - `qa_m6_42_the_keyboard_places_follow_a_moved_window` MOVE `crates/gui/src/tests/mock_windows_move_resize.rs`
  - `qa_m6_42_each_window_opens_where_it_was_left_in_a_new_gui` DELETE? `crates/gui/src/tests/mock_windows_remembered.rs:mock_windows_remembered_a_new_gui_opens_each_window_where_it_was_left` (name overlap 0.71)
  - `qa_m6_42_a_finished_drag_is_remembered_without_an_explicit_save` MOVE `crates/gui/src/tests/mock_windows_move_resize.rs`
  - `qa_m6_42_a_remembered_place_off_a_smaller_screen_is_clamped` DELETE? `crates/gui/src/tests/mock_windows_remembered.rs:mock_windows_remembered_a_place_off_a_smaller_screen_is_clamped` (name overlap 0.80)
  - `qa_m6_42_with_no_settings_each_window_opens_at_todays_place` MOVE `crates/gui/src/tests/mock_windows_move_resize.rs`
  - `qa_m6_42_an_unreadable_file_is_ignored_with_one_line_and_replaced` MOVE `crates/gui/src/tests/mock_windows_move_resize.rs`
  - `qa_m6_42_no_window_place_reaches_the_snapshot_or_the_history` MOVE `crates/gui/src/tests/mock_windows_move_resize.rs`
- `crates/gui/tests/qa_TASK-M6-43.rs`
  - `qa_m6_43_the_minimums_are_sizes` MOVE `crates/gui/src/tests/mock_layout_splitters.rs`
  - `qa_m6_43_a_drag_moves_each_boundary_by_the_drag_the_canvas_taking_the_rest` MOVE `crates/gui/src/tests/mock_layout_splitters.rs`
  - `qa_m6_43_a_drag_past_a_minimum_stops_there` DELETE? `crates/gui/src/tests/mock_layout_splitters.rs:mock_layout_splitters_a_drag_past_a_minimum_stops_there` (name overlap 0.67)
  - `qa_m6_43_a_double_click_resets_that_splitter_only` DELETE? `crates/gui/src/tests/mock_layout_splitters.rs:mock_layout_splitters_a_double_click_resets_that_splitter_only` (name overlap 0.70)
  - `qa_m6_43_a_double_click_never_takes_a_panel_or_the_canvas_below_its_minimum` MOVE `crates/gui/src/tests/mock_layout_splitters.rs`
  - `qa_m6_43_a_splitter_shows_a_resize_cursor` MOVE `crates/gui/src/tests/mock_layout_splitters.rs`
  - `qa_m6_43_the_ring_follows_a_resized_scope` DELETE? `crates/gui/src/tests/mock_layout_splitters.rs:mock_layout_splitters_the_ring_follows_a_resized_scope` (name overlap 0.67)
  - `qa_m6_43_a_layout_saved_comes_back_in_a_new_gui` MOVE `crates/gui/src/tests/mock_layout_splitters.rs`
  - `qa_m6_43_view_reset_layout_restores_every_default_and_is_saved` MOVE `crates/gui/src/tests/mock_layout_splitters.rs`
  - `qa_m6_43_a_wider_canvas_is_reframed_never_reintegrated` MOVE `crates/gui/src/tests/mock_layout_splitters.rs`
  - `qa_m6_43_a_narrower_canvas_then_widened_back_integrates_nothing` MOVE `crates/gui/src/tests/mock_layout_splitters.rs`
- `crates/gui/tests/qa_TASK-M6-44.rs`
  - `qa_m6_44_a_drag_on_the_top_edge_sets_the_height_and_moves_no_panel` MOVE `crates/gui/src/tests/mock_console_height.rs`
  - `qa_m6_44_the_drag_is_clamped_at_the_header_and_four_rows_and_at_the_top_bar` MOVE `crates/gui/src/tests/mock_console_height.rs`
  - `qa_m6_44_the_height_is_its_own_not_the_top_and_bottom_rows_splitter` MOVE `crates/gui/src/tests/mock_console_height.rs`
  - `qa_m6_44_the_height_survives_a_restart_the_maximised_state_leaving_it` MOVE `crates/gui/src/tests/mock_console_height.rs`
  - `qa_m6_44_a_remembered_height_out_of_its_range_is_held_or_refused` MOVE `crates/gui/src/tests/mock_console_height.rs`
  - `qa_m6_44_view_reset_layout_restores_the_height_from_under_a_maximised_console` MOVE `crates/gui/src/tests/mock_console_height.rs`
  - `qa_m6_44_a_click_on_maximise_and_enter_on_it_toggle_the_full_height_and_back_to_the_dragged_one` MOVE `crates/gui/src/tests/mock_console_height.rs`
  - `qa_m6_44_m_toggles_wherever_the_focus_is_in_the_console_in_either_mode_typing_nothing` MOVE `crates/gui/src/tests/mock_console_height.rs`
  - `qa_m6_44_m_while_typing_in_the_search_field_types_m_and_leaves_the_height` MOVE `crates/gui/src/tests/mock_console_height.rs`
  - `qa_m6_44_m_outside_the_console_neither_toggles_nor_types` MOVE `crates/gui/src/tests/mock_console_height.rs`
  - `qa_m6_44_m_is_on_the_shortcuts_sheet` MOVE `crates/gui/src/tests/mock_console_height.rs`
  - `qa_m6_44_the_arrows_cross_the_header_bar_in_k3s_order_with_the_breadcrumb` MOVE `crates/gui/src/tests/mock_console_height.rs`
  - `qa_m6_44_the_controls_are_drawn_in_that_order_at_each_height` MOVE `crates/gui/src/tests/mock_console_height.rs`
  - `qa_m6_44_maximised_nothing_under_the_console_takes_the_pointer` MOVE `crates/gui/src/tests/mock_console_height.rs`
  - `qa_m6_44_dragged_tall_the_part_of_the_figure_it_covers_takes_no_pointer_and_the_rest_does` MOVE `crates/gui/src/tests/mock_console_height.rs`
  - `qa_m6_44_maximised_the_figures_own_marks_do_not_show_through_and_a_resting_pointer_loses_its_hover` MOVE `crates/gui/src/tests/mock_console_height.rs`
  - `qa_m6_44_maximised_the_keys_page_by_the_taller_log` MOVE `crates/gui/src/tests/mock_console_height.rs`
  - `qa_m6_44_every_opening_and_closing_completes_in_the_frame_of_its_input_at_every_log_size` MOVE `crates/gui/src/tests/mock_console_height.rs`
  - `qa_m6_44_a_first_opening_by_the_windows_menu_completes_in_its_frame` MOVE `crates/gui/src/tests/mock_console_height.rs`
  - `qa_m6_44_the_rows_laid_out_do_not_grow_with_the_log` MOVE `crates/gui/src/tests/mock_console_height.rs`
  - `qa_m6_44_the_whole_log_stays_reachable_at_console_rows_docked_and_maximised` MOVE `crates/gui/src/tests/mock_console_height.rs`
  - `qa_m6_44_the_harness_measures_the_three_sizes_and_judges_against_one_frame` MOVE `crates/gui/src/tests/mock_console_height.rs`
  - `qa_m6_44_the_height_is_never_the_contracts` MOVE `crates/gui/src/tests/mock_console_height.rs`
- `crates/gui/tests/qa_TASK-M6-44_compass_cover.rs`
  - `qa_m6_44_the_compass_cube_takes_no_drag_through_the_console` MOVE `crates/gui/src/tests/mock_compass_views.rs`
  - `qa_m6_44_the_compass_column_takes_no_wheel_through_the_console` MOVE `crates/gui/src/tests/mock_compass_views.rs`
- `crates/gui/tests/qa_TASK-M6-44_cpu_part.rs`
  - `qa_m6_44_r667_the_wait_is_not_judged` MOVE `crates/gui/src/tests/console_open_close.rs`
  - `qa_m6_44_r667_each_part_of_the_cpu_is_judged` MOVE `crates/gui/src/tests/console_open_close.rs`
  - `qa_m6_44_r667_the_slowest_cpu_part_of_any_frame_is_judged` MOVE `crates/gui/src/tests/console_open_close.rs`
  - `qa_m6_44_r667_every_size_is_judged_in_the_report` MOVE `crates/gui/src/tests/console_open_close.rs`
  - `qa_m6_44_r667_each_rows_wait_and_the_slowest_whole_frame_are_reported` MOVE `crates/gui/src/tests/console_open_close.rs`
  - `qa_m6_44_r667_fishers_one_sided_p_matches_the_hypergeometric_tail` MOVE `crates/gui/src/tests/console_open_close.rs`
  - `qa_m6_44_r667_the_arms_count_whole_frames_at_or_over_each_limit` MOVE `crates/gui/src/tests/console_open_close.rs`
  - `qa_m6_44_r667_the_comparison_is_reported_and_is_no_gate` MOVE `crates/gui/src/tests/console_open_close.rs`
  - `qa_m6_44_r667_a_draw_on_the_device_splits_its_cpu_from_its_wait` MOVE `crates/gui/src/tests/console_open_close.rs`
- `crates/gui/tests/qa_TASK-M6-44_figure_clip.rs`
  - `qa_m6_44_a_click_on_maximise_moves_the_figures_clip_with_the_console_in_its_frame` MOVE `crates/gui/src/tests/mock_home.rs`
  - `qa_m6_44_a_click_on_the_close_gives_the_figure_back_in_its_frame` MOVE `crates/gui/src/tests/mock_home.rs`
  - `qa_m6_44_the_reticle_goes_and_returns_in_the_frame_of_m` MOVE `crates/gui/src/tests/mock_home.rs`
- `crates/gui/tests/qa_TASK-M6-44_figure_menu.rs`
  - `a_console_opening_by_itself_shuts_the_figure_menu_of_a_point_it_reaches_only` MOVE `crates/gui/src/tests/mock_reachability.rs`
  - `a_menu_left_over_a_console_risen_after_it_locks_its_point_and_one_reached_does_not` MOVE `crates/gui/src/tests/mock_reachability.rs`
  - `a_console_that_opened_by_itself_covers_the_panels_once_it_is_maximised` MOVE `crates/gui/src/tests/mock_reachability.rs`
- `crates/gui/tests/qa_TASK-M6-44_fit_hide.rs`
  - `qa_m6_44_f3_in_fit_draws_the_figure_whole_past_a_maximised_console_and_returns_it_covered` MOVE `crates/gui/src/tests/node_needs_window.rs`
  - `qa_m6_44_f3_in_extend_draws_the_window_past_a_maximised_console` MOVE `crates/gui/src/tests/node_needs_window.rs`
- `crates/gui/tests/qa_TASK-M6-44_hidden_editor_focus.rs`
  - `a_focus_on_the_hidden_field_goes_back_to_the_button` MOVE `crates/gui/src/tests/labels_and_values.rs`
  - `a_focus_elsewhere_stays_where_it_is` MOVE `crates/gui/src/tests/labels_and_values.rs`
- `crates/gui/tests/qa_TASK-M6-44_label_strip.rs`
  - `qa_m6_44_on_a_strip_of_any_height_the_hover_label_shows_and_only_on_the_strip` MOVE `crates/gui/src/tests/mock_console_height.rs`
  - `qa_m6_44_the_keys_that_open_and_maximise_the_console_leave_no_label_on_it_in_their_frame` MOVE `crates/gui/src/tests/mock_console_height.rs`
  - `qa_m6_44_the_cubes_axis_buttons_take_no_click_through_the_console` MOVE `crates/gui/src/tests/mock_console_height.rs`
  - `qa_m6_44_the_badge_takes_no_click_through_the_console` MOVE `crates/gui/src/tests/mock_console_height.rs`
  - `qa_m6_44_maximised_a_panels_open_menu_does_not_show_over_the_console` MOVE `crates/gui/src/tests/mock_console_height.rs`
- `crates/gui/tests/qa_TASK-M6-44_reach.rs`
  - `enter_on_a_menu_the_console_reached_leaves_it_shut_and_the_focus_on_it` MOVE `crates/gui/src/tests/mock_console_height.rs`
  - `opening_by_itself_it_keeps_a_dragged_height` MOVE `crates/gui/src/tests/mock_console_height.rs`
  - `opening_by_itself_closed_maximised_the_toggle_is_kept_on_either_page` MOVE `crates/gui/src/tests/mock_console_height.rs`
  - `enter_on_the_footer_never_paints_the_editor_over_a_maximised_console` MOVE `crates/gui/src/tests/mock_console_height.rs`
- `crates/gui/tests/qa_TASK-M6-45.rs`
  - `qa_presets_carry_g7_table` MOVE `crates/gui/src/tests/mock_home.rs`
  - `qa_mock_opens_at_home` MOVE `crates/gui/src/tests/mock_home.rs`
  - `qa_each_reset_alone_over_every_preset_target_and_tilt` MOVE `crates/gui/src/tests/mock_home.rs`
  - `qa_three_resets_in_all_orders_are_home_over_every_preset_target_and_tilt` MOVE `crates/gui/src/tests/mock_home.rs`
  - `qa_dimming_tilted_reads_the_preset_coordinates` MOVE `crates/gui/src/tests/mock_home.rs`
  - `qa_no_preset_every_command_is_empty` MOVE `crates/gui/src/tests/mock_home.rs`
  - `qa_home_key_on_elements_of_every_kind` MOVE `crates/gui/src/tests/mock_home.rs`
  - `qa_home_key_with_a_menu_open_and_on_the_stain_page` MOVE `crates/gui/src/tests/mock_home.rs`
  - `qa_home_key_after_a_mouse_click_acts_and_shows_the_ring` MOVE `crates/gui/src/tests/mock_home.rs`
  - `qa_home_key_in_a_number_box_moves_the_caret` MOVE `crates/gui/src/tests/mock_home.rs`
  - `qa_home_button_tooltips` MOVE `crates/gui/src/tests/mock_home.rs`
  - `qa_home_button_does_not_take_a_click_on_a_window_over_it` MOVE `crates/gui/src/tests/mock_home.rs`
  - `qa_each_way_is_one_entry_free` MOVE `crates/gui/src/tests/mock_home.rs`
  - `qa_each_way_is_one_entry_locked` MOVE `crates/gui/src/tests/mock_home.rs`
  - `qa_each_reset_is_reached_last_and_enter_is_its_click` MOVE `crates/gui/src/tests/mock_home.rs`
  - `qa_choosing_a_preset_keeps_sigma_and_home_reads_its_window` MOVE `crates/gui/src/tests/mock_home.rs`
- `crates/gui/tests/qa_TASK-M6-46.rs`
  - `qa_m6_46_debug_view_reached_from_the_keyboard` MOVE `crates/gui/src/tests/mock_debug_view.rs`
  - `qa_m6_46_debug_view_clicked_is_one_undoable_set_field_per_toggle` DELETE? `crates/gui/src/tests/mock_debug_view.rs:mock_debug_view_clicked_is_one_undoable_set_field` (name overlap 0.73)
  - `qa_m6_46_debug_view_entry_follows_f3_hide` MOVE `crates/gui/src/tests/mock_debug_view.rs`
  - `qa_m6_46_debug_view_kept_through_f3_and_present_mode` DELETE? `crates/gui/src/tests/mock_debug_view.rs:mock_debug_view_kept_through_f3_and_present_mode` (name overlap 0.89)
  - `qa_m6_46_legend_counts_the_flagged_pixels` MOVE `crates/gui/src/tests/mock_debug_view.rs`
  - `qa_m6_46_flagged_pixels_past_the_square_f3_off` MOVE `crates/gui/src/tests/mock_debug_view.rs`
  - `qa_m6_46_flagged_pixels_inside_the_square` MOVE `crates/gui/src/tests/mock_debug_view.rs`
  - `qa_m6_46_inside_region_warns_once_per_view` MOVE `crates/gui/src/tests/mock_debug_view.rs`
  - `qa_m6_46_past_region_warns_none` MOVE `crates/gui/src/tests/mock_debug_view.rs`
- `crates/gui/tests/qa_TASK-M6-46_env.rs`
  - `qa_m6_46_prin_mock_invalid_at_launch` MOVE `crates/gui/src/tests/mock_compass_slice_follows_pointer.rs`
- `crates/gui/tests/qa_TASK-M6-47.rs`
  - `qa_m6_47_row_is_after_f3_hide_two_radios_extend_marked` MOVE `crates/gui/src/tests/f3_fill_modes.rs`
  - `qa_m6_47_row_keyboard_enter_chooses_moving_does_not` MOVE `crates/gui/src/tests/f3_fill_modes.rs`
  - `qa_m6_47_fit_capture_case_from_the_keyboard` MOVE `crates/gui/src/tests/f3_fill_modes.rs`
  - `qa_m6_47_fit_wider_taller_and_an_odd_margin` MOVE `crates/gui/src/tests/f3_fill_modes.rs`
  - `qa_m6_47_fit_shows_nothing_past_the_square_in_the_debug_view` MOVE `crates/gui/src/tests/f3_fill_modes.rs`
  - `qa_m6_47_fit_region_inside_the_square_lands_at_its_s_t` MOVE `crates/gui/src/tests/f3_fill_modes.rs`
  - `qa_m6_47_quads_finer_in_fit_at_k_2_kept_and_extend_unchanged` MOVE `crates/gui/src/tests/f3_fill_modes.rs`
  - `qa_m6_47_quads_tile_bounds_unchanged_after_fit` MOVE `crates/gui/src/tests/f3_fill_modes.rs`
  - `qa_m6_47_f3_twice_returns_everything_from_a_moved_view` MOVE `crates/gui/src/tests/f3_fill_modes.rs`
  - `qa_m6_47_fit_same_with_a_splitter_moved` MOVE `crates/gui/src/tests/f3_fill_modes.rs`
  - `qa_m6_47_present_follows_the_mode` MOVE `crates/gui/src/tests/f3_fill_modes.rs`
  - `qa_m6_47_extend_at_each_launch_kept_for_the_session` MOVE `crates/gui/src/tests/f3_fill_modes.rs`
- `crates/gui/tests/qa_TASK-M6-53.rs`
  - `qa_m653_the_published_hash_at_known_points` MOVE `crates/gui/src/tests/mock_lattice.rs`
  - `qa_m653_corners_are_the_integer_hash_in_every_quadrant` MOVE `crates/gui/src/tests/mock_lattice.rs`
  - `qa_m653_a_shared_corner_is_one_value_from_each_cell` MOVE `crates/gui/src/tests/mock_lattice.rs`
  - `qa_m653_value_noise_reads_the_cell_floor_gives` MOVE `crates/gui/src/tests/mock_lattice.rs`
  - `qa_m653_the_offset_and_the_cell_stay_integer` MOVE `crates/gui/src/tests/mock_lattice.rs`
  - `qa_m653_the_field_the_jump_check_reads_is_numbers` MOVE `crates/gui/src/tests/mock_lattice.rs`
- `crates/gui/tests/qa_TASK-M6-55.rs`
  - `qa_m6_55_every_minimum_holds_from_the_least_up` MOVE `crates/gui/src/tests/layout_least_window.rs`
  - `qa_m6_55_the_window_refuses_a_point_smaller` MOVE `crates/gui/src/tests/layout_least_window.rs`
  - `qa_m6_55_the_minimums_hold_every_readout_at_every_scale` MOVE `crates/gui/src/tests/layout_least_window.rs`
  - `qa_m6_55_a_tilted_plucker_line_is_whole` MOVE `crates/gui/src/tests/layout_least_window.rs`
  - `qa_m6_55_min_bottom_h_is_what_its_doc_measured` MOVE `crates/gui/src/tests/layout_least_window.rs`
  - `qa_m6_55_min_compass_w_is_what_its_doc_measured` MOVE `crates/gui/src/tests/layout_least_window.rs`
  - `qa_m6_55_the_lines_under_the_grid_stay_in_the_panel` MOVE `crates/gui/src/tests/layout_least_window.rs`
  - `qa_m6_55_at_the_least_window_every_panel_holds_its_text` MOVE `crates/gui/src/tests/layout_least_window.rs`
  - `qa_m6_55_at_the_least_window_a_drag_keeps_every_minimum` MOVE `crates/gui/src/tests/layout_least_window.rs`
- `crates/gui/tests/qa_TASK-M6-56.rs`
  - `manifold_view_basis_the_verifys_first_basis_reads_a_finite_zoom_in_its_frame` MOVE `crates/gui/src/tests/manifold_view_basis.rs`
  - `manifold_view_basis_the_verifys_second_basis_reads_its_sigma_whole` DELETE? `crates/gui/src/tests/manifold_view_basis.rs:manifold_view_basis_q1_reads_its_sigma_whole` (name overlap 0.64)
  - `manifold_view_basis_a_small_wrong_component_is_counted_on_the_presets_own_axes` MOVE `crates/gui/src/tests/manifold_view_basis.rs`
  - `manifold_view_basis_x_on_q2_reads_as_y_on_q1_does` DELETE? `crates/gui/src/tests/manifold_view_basis.rs:manifold_view_basis_x_on_q2_is_counted_as_y_on_q1_is` (name overlap 0.69)
  - `manifold_view_basis_a_target_on_its_own_vector_is_still_a_tilt` DELETE? `crates/gui/src/tests/manifold_view_basis.rs:manifold_view_basis_a_target_on_its_own_vector_stays_a_tilt` (name overlap 0.77)
  - `manifold_view_basis_a_wrong_vector_reads_dominant_on_every_axis_pair` MOVE `crates/gui/src/tests/manifold_view_basis.rs`
  - `manifold_view_basis_the_order_of_the_axes_changes_nothing` MOVE `crates/gui/src/tests/manifold_view_basis.rs`
  - `manifold_view_basis_a_mirrored_basis_no_view_gives_counts_its_wrong_vector_too` MOVE `crates/gui/src/tests/manifold_view_basis.rs`
  - `manifold_view_basis_a_mirrored_basis_with_no_wrong_vector_is_outside_the_requirement` MOVE `crates/gui/src/tests/manifold_view_basis.rs`
  - `manifold_view_basis_a_view_of_the_map_reads_back_at_every_angle` MOVE `crates/gui/src/tests/manifold_view_basis.rs`
  - `manifold_view_basis_no_typed_plane_reads_an_infinite_zoom` MOVE `crates/gui/src/tests/manifold_view_basis.rs`
  - `manifold_view_basis_the_zoom_slider_keeps_the_plane` DELETE? `crates/gui/src/tests/manifold_view_basis.rs:manifold_view_basis_the_zoom_row_keeps_the_plane` (name overlap 0.78)
  - `manifold_view_basis_the_keyboards_zoom_keeps_the_plane` DELETE? `crates/gui/src/tests/manifold_view_basis.rs:manifold_view_basis_the_keyboards_zoom_keeps_the_plane` (same name)
  - `manifold_view_basis_a_zoom_keeps_the_reading_at_either_end_of_the_range` MOVE `crates/gui/src/tests/manifold_view_basis.rs`
  - `manifold_view_basis_a_panel_left_alone_edits_nothing` MOVE `crates/gui/src/tests/manifold_view_basis.rs`
  - `manifold_view_basis_the_other_preset_frames_count_too` MOVE `crates/gui/src/tests/manifold_view_basis.rs`
- `crates/gui/tests/qa_TASK-M8-121.rs`
  - `qa_m8_121_browser_button_run_is_marked` MOVE `crates/gui/src/tests/measure_panel.rs`
  - `qa_m8_121_browser_flag_run_is_unmarked` MOVE `crates/gui/src/tests/measure_panel.rs`
  - `qa_m8_121_native_runs_are_unmarked` MOVE `crates/gui/src/tests/measure_panel.rs`
  - `qa_m8_121_mark_follows_each_run` MOVE `crates/gui/src/tests/measure_panel.rs`
  - `qa_m8_121_browser_frame_path` MOVE `crates/gui/src/tests/measure_panel.rs`
- `crates/gui/tests/qa_TASK-M8-86.rs`
  - `qa_m8_86_window_mean_and_percentile` MOVE `crates/gui/src/tests/measure_panel.rs`
  - `qa_m8_86_mean_is_over_the_window_not_the_frames_span` MOVE `crates/gui/src/tests/measure_panel.rs`
  - `qa_m8_86_the_windows_first_frame_has_its_interval` MOVE `crates/gui/src/tests/measure_panel.rs`
  - `qa_m8_86_percentiles_are_by_the_nearest_rank` MOVE `crates/gui/src/tests/measure_panel.rs`
  - `qa_m8_86_each_figure_is_capped_on_its_own_at_2_percent` MOVE `crates/gui/src/tests/measure_panel.rs`
  - `qa_m8_86_refresh_is_the_median_of_the_idle_loop` MOVE `crates/gui/src/tests/measure_panel.rs`
  - `qa_m8_86_the_delay_does_not_move_the_refresh_rate` MOVE `crates/gui/src/tests/measure_panel.rs`
  - `qa_m8_86_flags` MOVE `crates/gui/src/tests/measure_panel.rs`
  - `qa_m8_86_pan_is_one_width_every_5_s_back_and_forth` MOVE `crates/gui/src/tests/measure_panel.rs`
  - `qa_m8_86_pan_edit_goes_its_offset_in_figure_widths` MOVE `crates/gui/src/tests/measure_panel.rs`
  - `qa_m8_86_a_run_ends_after_the_warm_up_and_the_window` MOVE `crates/gui/src/tests/measure_panel.rs`
  - `qa_m8_86_both_builds_report_the_same_fields` MOVE `crates/gui/src/tests/measure_panel.rs`
  - `qa_m8_86_panel_is_beside_the_figure` DELETE? `crates/gui/src/tests/measure_panel.rs:measure_panel_is_beside_the_figure` (name overlap 0.83)
  - `qa_m8_86_opening_the_panel_edits_nothing` MOVE `crates/gui/src/tests/measure_panel.rs`
  - `qa_m8_86_a_flags_run_starts_as_the_panel_opens` MOVE `crates/gui/src/tests/measure_panel.rs`
- `crates/gui/tests/qa_TASK-M8-86_console.rs`
  - `qa_m8_86_console_over_the_page_ends_at_the_panels_strip` MOVE `crates/gui/src/tests/mock_text_click.rs`
  - `qa_m8_86_panel_buttons_click_beside_a_covering_console` MOVE `crates/gui/src/tests/mock_text_click.rs`
  - `qa_m8_86_console_edge_stops_at_the_strip` MOVE `crates/gui/src/tests/mock_text_click.rs`
  - `qa_m8_86_panel_keys_work_inside_it_beside_a_covering_console` MOVE `crates/gui/src/tests/mock_text_click.rs`
  - `qa_m8_86_a_covering_console_leaves_the_bars_and_the_panel_and_gives_the_rest_back` MOVE `crates/gui/src/tests/mock_text_click.rs`
- `crates/gui/tests/qa_TASK-M8-86_display.rs`
  - `qa_m8_86_the_opening_report_carries_the_windows_rate` MOVE `crates/gui/src/tests/measure_display.rs`
  - `qa_m8_86_a_monitor_with_no_rate_reports_none` MOVE `crates/gui/src/tests/measure_display.rs`

#### xtask: 84 qa files, 30237 lines, 39 delete candidates, 346 to move

| qa file | tests | lines | controls | delete? | move | target (behaviour-named) | foreign controls |
|---|---:|---:|---:|---:|---:|---|---|
| `xtask/tests/qa_R-658.rs` | 10 | 992 | 10 | 0 | 10 | `xtask/tests/jobq.rs` |  |
| `xtask/tests/qa_R-658_contain.rs` | 6 | 446 | 6 | 0 | 6 | `xtask/tests/contain.rs` |  |
| `xtask/tests/qa_R-658_round2.rs` | 2 | 310 | 2 | 0 | 2 | `xtask/tests/lint_compute_pipelines.rs` |  |
| `xtask/tests/qa_R-658_round3.rs` | 4 | 473 | 4 | 0 | 4 | `xtask/tests/ci_win_no_wsl.rs` |  |
| `xtask/tests/qa_R-658_round4.rs` | 5 | 501 | 5 | 0 | 5 | `xtask/tests/ci_win_no_wsl.rs` |  |
| `xtask/tests/qa_TASK-M0-01.rs` | 12 | 185 | 0 | 0 | 12 | `xtask/tests/deps.rs` |  |
| `xtask/tests/qa_TASK-M0-01_controls.rs` | 0 | 173 | 12 | 0 | 0 | `xtask/src/controls.rs` | qa_baseline_graph_passes, qa_ci_workflow_runs_the_per_push_steps_and_not_bench, qa_live_workspace_edges_are_all_allowed… |
| `xtask/tests/qa_TASK-M0-01_live.rs` | 4 | 111 | 0 | 0 | 4 | `xtask/tests/deps.rs` |  |
| `xtask/tests/qa_TASK-M0-01_live_controls.rs` | 0 | 84 | 4 | 0 | 0 | `xtask/src/controls.rs` | qa_live_metadata_with_a_forbidden_edge_fails, qa_live_path_package_outside_the_workspace_is_not_a_workspace_edge, qa_live_deps_sees_every_live_workspace_edge… |
| `xtask/tests/qa_TASK-M0-01_r191.rs` | 8 | 369 | 0 | 2 | 6 | `xtask/tests/deps.rs` |  |
| `xtask/tests/qa_TASK-M0-01_r191_controls.rs` | 0 | 185 | 8 | 0 | 0 | `xtask/src/controls.rs` | qa_unit_test_of_a_lib_with_test_false_fails, qa_the_check_leaves_the_workspace_unchanged_and_uses_a_stable_target_dir_under_target, qa_unit_test_in_a_kernel_binary_fails… |
| `xtask/tests/qa_TASK-M0-01_r193.rs` | 4 | 103 | 0 | 0 | 4 | `xtask/tests/lint_constants.rs` |  |
| `xtask/tests/qa_TASK-M0-01_r193_controls.rs` | 0 | 79 | 4 | 0 | 0 | `xtask/src/controls.rs` | qa_a_unit_test_gated_on_the_host_platform_fails, qa_a_unit_test_gated_on_a_missing_feature_fails, qa_a_lib_with_test_false_in_every_toml_form_fails… |
| `xtask/tests/qa_TASK-M0-01_r194.rs` | 4 | 113 | 0 | 1 | 3 | `xtask/tests/deps.rs` |  |
| `xtask/tests/qa_TASK-M0-01_r194_controls.rs` | 0 | 81 | 4 | 0 | 0 | `xtask/src/controls.rs` | qa_a_unit_test_seen_only_with_default_features_in_dev_fails, qa_a_ledger_doctest_using_validation_passes, qa_a_unit_test_seen_only_with_default_features_in_release_fails… |
| `xtask/tests/qa_TASK-M0-06.rs` | 10 | 462 | 10 | 0 | 10 | `xtask/tests/golden.rs` |  |
| `xtask/tests/qa_TASK-M0-06_edges.rs` | 10 | 491 | 10 | 0 | 10 | `xtask/tests/golden_repro.rs` |  |
| `xtask/tests/qa_TASK-M0-06_list.rs` | 4 | 193 | 4 | 0 | 4 | `xtask/tests/golden.rs` |  |
| `xtask/tests/qa_TASK-M0-06_png.rs` | 4 | 241 | 4 | 0 | 4 | `xtask/tests/fixtures/controls/leaky/tests/pack.rs` |  |
| `xtask/tests/qa_TASK-M0-06_runner.rs` | 3 | 131 | 3 | 0 | 3 | `xtask/tests/ci_partition.rs` |  |
| `xtask/tests/qa_TASK-M0-07.rs` | 1 | 68 | 1 | 0 | 1 | `xtask/tests/ci_partition.rs` |  |
| `xtask/tests/qa_TASK-M0-08.rs` | 3 | 159 | 3 | 1 | 2 | `xtask/tests/lint_constants.rs` |  |
| `xtask/tests/qa_TASK-M0-10.rs` | 2 | 78 | 2 | 0 | 2 | `xtask/tests/lint_constants.rs` |  |
| `xtask/tests/qa_TASK-M0-13.rs` | 14 | 366 | 14 | 1 | 13 | `xtask/tests/lint_wgsl.rs` |  |
| `xtask/tests/qa_TASK-M0-14.rs` | 2 | 112 | 2 | 0 | 2 | `xtask/tests/lint_wgsl_ctx_occupant.rs` |  |
| `xtask/tests/qa_TASK-M0-14_check_cfg.rs` | 3 | 169 | 3 | 0 | 3 | `xtask/tests/kernel_cache.rs` |  |
| `xtask/tests/qa_TASK-M0-16.rs` | 11 | 458 | 11 | 0 | 11 | `xtask/tests/compass_golden.rs` |  |
| `xtask/tests/qa_TASK-M0-16_cli.rs` | 1 | 41 | 1 | 0 | 1 | `xtask/tests/lint_wgsl_context_occupant.rs` |  |
| `xtask/tests/qa_TASK-M0-22.rs` | 4 | 203 | 4 | 1 | 3 | `xtask/tests/ci.rs` |  |
| `xtask/tests/qa_TASK-M0-29_live.rs` | 12 | 311 | 12 | 0 | 12 | `xtask/tests/deps.rs` |  |
| `xtask/tests/qa_TASK-M0-30_r191.rs` | 9 | 262 | 9 | 0 | 9 | `xtask/tests/deps.rs` |  |
| `xtask/tests/qa_TASK-M0-30_r193.rs` | 4 | 123 | 4 | 0 | 4 | `xtask/tests/fixtures/controls/featureless/tests/double.rs` |  |
| `xtask/tests/qa_TASK-M0-30_r194.rs` | 8 | 230 | 8 | 0 | 8 | `xtask/tests/controls_partition.rs` |  |
| `xtask/tests/qa_TASK-M0-34.rs` | 3 | 154 | 3 | 0 | 3 | `xtask/src/controls.rs` |  |
| `xtask/tests/qa_TASK-M0-34_abort.rs` | 2 | 124 | 2 | 0 | 2 | `xtask/tests/lint_wgsl_ctx_occupant.rs` |  |
| `xtask/tests/qa_TASK-M0-34_abort_plural.rs` | 2 | 92 | 2 | 0 | 2 | `xtask/src/controls.rs` |  |
| `xtask/tests/qa_TASK-M0-40.rs` | 11 | 495 | 11 | 1 | 10 | `xtask/tests/screenshot.rs` |  |
| `xtask/tests/qa_TASK-M0-41.rs` | 8 | 442 | 8 | 1 | 7 | `xtask/tests/codegen.rs` |  |
| `xtask/tests/qa_TASK-M0-43.rs` | 6 | 474 | 6 | 1 | 5 | `xtask/tests/golden_quantise.rs` |  |
| `xtask/tests/qa_TASK-M0-44.rs` | 2 | 167 | 2 | 2 | 0 | `xtask/tests/lint_compute_pipelines.rs` |  |
| `xtask/tests/qa_TASK-M0-50.rs` | 11 | 533 | 11 | 5 | 6 | `xtask/tests/lint_wgsl_float.rs` |  |
| `xtask/tests/qa_TASK-M0-50_blocks.rs` | 2 | 122 | 2 | 0 | 2 | `xtask/tests/lint_wgsl_bits.rs` |  |
| `xtask/tests/qa_TASK-M0-50_cfg.rs` | 6 | 271 | 6 | 1 | 5 | `xtask/tests/lint_wgsl_bits.rs` |  |
| `xtask/tests/qa_TASK-M0-50_eval.rs` | 6 | 227 | 6 | 6 | 0 | `xtask/tests/lint_wgsl_bits.rs` |  |
| `xtask/tests/qa_TASK-M0-50_nan_bits.rs` | 3 | 139 | 3 | 3 | 0 | `xtask/tests/lint_wgsl_bits.rs` |  |
| `xtask/tests/qa_TASK-M0-50_paths.rs` | 2 | 154 | 2 | 1 | 1 | `xtask/tests/lint_wgsl_bits.rs` |  |
| `xtask/tests/qa_TASK-M0-50_summary.rs` | 4 | 226 | 4 | 0 | 4 | `xtask/tests/lint_wgsl_bits.rs` |  |
| `xtask/tests/qa_TASK-M0-50_wide.rs` | 3 | 189 | 3 | 3 | 0 | `xtask/tests/lint_wgsl_bits.rs` |  |
| `xtask/tests/qa_TASK-M0-55.rs` | 6 | 1277 | 6 | 0 | 6 | `xtask/tests/runner_security.rs` |  |
| `xtask/tests/qa_TASK-M0-57.rs` | 3 | 199 | 3 | 0 | 3 | `xtask/tests/runner_security.rs` |  |
| `xtask/tests/qa_TASK-M0-61.rs` | 8 | 1187 | 8 | 1 | 7 | `xtask/tests/ci_win_retry.rs` |  |
| `xtask/tests/qa_TASK-M0-61_every_hang.rs` | 1 | 227 | 1 | 0 | 1 | `xtask/tests/ci_win_retry.rs` |  |
| `xtask/tests/qa_TASK-M0-61_fault_after_failure.rs` | 2 | 264 | 2 | 0 | 2 | `xtask/tests/ci_win_retry.rs` |  |
| `xtask/tests/qa_TASK-M0-61_fault_after_recovered.rs` | 2 | 249 | 2 | 0 | 2 | `xtask/tests/ci_win_retry.rs` |  |
| `xtask/tests/qa_TASK-M0-61_recovered_limit.rs` | 3 | 367 | 3 | 1 | 2 | `xtask/tests/ci_win_retry.rs` |  |
| `xtask/tests/qa_TASK-M0-62.rs` | 6 | 1394 | 6 | 0 | 6 | `xtask/tests/ci_wsl_cache.rs` |  |
| `xtask/tests/qa_TASK-M0-65.rs` | 2 | 147 | 2 | 1 | 1 | `xtask/tests/paths.rs` |  |
| `xtask/tests/qa_TASK-M0-66.rs` | 5 | 296 | 5 | 0 | 5 | `xtask/tests/golden_harness.rs` |  |
| `xtask/tests/qa_TASK-M0-69.rs` | 4 | 772 | 4 | 1 | 3 | `xtask/tests/ci_win_no_wsl.rs` |  |
| `xtask/tests/qa_TASK-M0-77.rs` | 1 | 93 | 1 | 0 | 1 | `xtask/tests/lint_builtin.rs` |  |
| `xtask/tests/qa_TASK-M1-01.rs` | 3 | 130 | 3 | 0 | 3 | `xtask/tests/lint_wgsl.rs` |  |
| `xtask/tests/qa_TASK-M1-07.rs` | 2 | 106 | 2 | 1 | 1 | `xtask/tests/golden_coords.rs` |  |
| `xtask/tests/qa_TASK-M1-15.rs` | 5 | 645 | 5 | 0 | 5 | `xtask/tests/lint_wgsl_occupant_rules.rs` |  |
| `xtask/tests/qa_TASK-M1-18_lint.rs` | 2 | 144 | 2 | 0 | 2 | `xtask/tests/lint_constants.rs` |  |
| `xtask/tests/qa_TASK-M2-60.rs` | 20 | 759 | 20 | 0 | 20 | `xtask/tests/lint_wgsl_occupant_rules.rs` |  |
| `xtask/tests/qa_TASK-M2-87.rs` | 3 | 293 | 3 | 0 | 3 | `xtask/src/controls.rs` |  |
| `xtask/tests/qa_TASK-M3-01.rs` | 3 | 143 | 3 | 0 | 3 | `xtask/tests/lint_no_alloc.rs` |  |
| `xtask/tests/qa_TASK-M6-24.rs` | 5 | 378 | 5 | 0 | 5 | `xtask/tests/screenshot.rs` |  |
| `xtask/tests/qa_TASK-M6-33.rs` | 5 | 605 | 5 | 1 | 4 | `xtask/tests/compass_golden.rs` |  |
| `xtask/tests/qa_TASK-M7-04.rs` | 2 | 102 | 2 | 0 | 2 | `xtask/tests/lint_wgsl_occupant.rs` |  |
| `xtask/tests/qa_TASK-M8-96.rs` | 11 | 549 | 11 | 0 | 11 | `xtask/tests/lint_wgsl_baked.rs` |  |
| `xtask/tests/qa_ci_win_download_retry.rs` | 6 | 810 | 6 | 0 | 6 | `xtask/tests/ci_wsl_cache.rs` |  |
| `xtask/tests/qa_fix_audit_20_23.rs` | 7 | 361 | 7 | 0 | 7 | `xtask/tests/golden.rs` |  |
| `xtask/tests/qa_git_guard_split.rs` | 2 | 347 | 2 | 0 | 2 | `xtask/tests/ci.rs` |  |
| `xtask/tests/qa_lint_constants_mutants.rs` | 3 | 119 | 3 | 1 | 2 | `xtask/tests/lint_constants_mutants.rs` |  |
| `xtask/tests/qa_win_contain.rs` | 7 | 698 | 7 | 0 | 7 | `xtask/tests/win_contain.rs` |  |
| `xtask/tests/qa_win_wsl_cache.rs` | 6 | 1920 | 6 | 1 | 5 | `xtask/tests/ci_wsl_cache.rs` |  |
| `xtask/tests/qa_wsl_mask.rs` | 8 | 861 | 8 | 1 | 7 | `xtask/tests/wsl_mask.rs` |  |
| `xtask/tests/qa_wsl_proofs_scripts.rs` | 7 | 1289 | 7 | 0 | 7 | `xtask/tests/wsl.rs` |  |
| `xtask/tests/support/qa_m0_01.rs` | 0 | 525 | 0 | 0 | 0 | `xtask/src/controls.rs` |  |
| `xtask/tests/support/qa_m0_01_live.rs` | 0 | 233 | 0 | 0 | 0 | `xtask/src/controls.rs` |  |
| `xtask/tests/support/qa_m0_01_r191.rs` | 0 | 244 | 0 | 0 | 0 | `xtask/src/controls.rs` |  |
| `xtask/tests/support/qa_m0_01_r193.rs` | 0 | 164 | 0 | 0 | 0 | `xtask/src/controls.rs` |  |
| `xtask/tests/support/qa_m0_01_r194.rs` | 0 | 228 | 0 | 0 | 0 | `xtask/src/controls.rs` |  |

Per test:

- `xtask/tests/qa_R-658.rs`
  - `qa_r658_the_tests_own_kill_names_one_other_process` MOVE `xtask/tests/jobq.rs`
  - `qa_r658_priority_merge_fix_build_peek_then_fifo` MOVE `xtask/tests/jobq.rs`
  - `qa_r658_timeout_kills_term_ignoring_grandchildren` MOVE `xtask/tests/jobq.rs`
  - `qa_r658_a_hung_runners_lock_expires_and_it_steps_aside` MOVE `xtask/tests/jobq.rs`
  - `qa_r658_restart_ends_a_dead_runners_whole_group_and_reruns` MOVE `xtask/tests/jobq.rs`
  - `qa_r658_restart_leaves_a_reused_group_alone` MOVE `xtask/tests/jobq.rs`
  - `qa_r658_restart_ends_a_cancelled_job_as_cancelled` MOVE `xtask/tests/jobq.rs`
  - `qa_r658_wait_reattaches_after_its_waiter_dies` MOVE `xtask/tests/jobq.rs`
  - `qa_r658_violations_are_logged_once_and_never_killed` MOVE `xtask/tests/jobq.rs`
  - `qa_r658_concurrency_two_never_shares_a_target_directory` MOVE `xtask/tests/jobq.rs`
- `xtask/tests/qa_R-658_contain.rs`
  - `contain_run_gives_the_command_its_environment_and_keeps_the_token` MOVE `xtask/tests/contain.rs`
  - `contain_run_gives_the_command_this_shells_limits` MOVE `xtask/tests/contain.rs`
  - `contain_run_returns_the_commands_status_and_reports_it` MOVE `xtask/tests/contain.rs`
  - `contain_run_stops_before_the_disk_fills_and_only_then` MOVE `xtask/tests/contain.rs`
  - `contain_test_asks_for_a_namespace_and_passes_on_a_sigterm` MOVE `xtask/tests/contain.rs`
  - `contain_run_stopped_by_a_signal_ends_what_it_contained` MOVE `xtask/tests/contain.rs`
- `xtask/tests/qa_R-658_round2.rs`
  - `qa_r658_a_command_only_on_the_runners_path_does_not_start` MOVE `xtask/tests/lint_compute_pipelines.rs`
  - `qa_r658_restart_ends_an_unrecorded_group_whole` MOVE `xtask/tests/lint_compute_pipelines.rs`
- `xtask/tests/qa_R-658_round3.rs`
  - `qa_r658_a_pass_with_a_failed_save_starts_no_job` MOVE `xtask/tests/ci_win_no_wsl.rs`
  - `qa_r658_a_runner_that_cannot_write_exits_and_the_next_recovers` MOVE `xtask/tests/ci_win_no_wsl.rs`
  - `qa_r658_a_start_never_saved_leaves_nothing_and_runs_once_later` MOVE `xtask/tests/ci_win_no_wsl.rs`
  - `qa_r658_a_timeout_is_enforced_while_saves_fail` MOVE `xtask/tests/ci_win_no_wsl.rs`
- `xtask/tests/qa_R-658_round4.rs`
  - `qa_r658_no_signal_reaches_the_system_or_the_signaller` MOVE `xtask/tests/ci_win_no_wsl.rs`
  - `qa_r658_a_job_whose_runners_die_ends_lost_at_its_third_start` MOVE `xtask/tests/ci_win_no_wsl.rs`
  - `qa_r658_a_job_with_its_starts_spent_never_runs` MOVE `xtask/tests/ci_win_no_wsl.rs`
  - `qa_r658_a_runner_in_another_environment_ends_a_dead_runners_job` MOVE `xtask/tests/ci_win_no_wsl.rs`
  - `qa_r658_a_start_that_fills_no_slot_neither_stalls_nor_copies` MOVE `xtask/tests/ci_win_no_wsl.rs`
- `xtask/tests/qa_TASK-M0-01.rs`
  - `qa_oracle_is_not_trivial` MOVE `xtask/tests/deps.rs`
  - `qa_baseline_graph_passes` MOVE `xtask/tests/deps.rs`
  - `qa_every_pair_and_kind_matches_the_crate_map` MOVE `xtask/tests/deps.rs`
  - `qa_kernel_ledger_normal_fails_even_beside_the_build_edge` MOVE `xtask/tests/deps.rs`
  - `qa_renamed_workspace_dependency_is_still_an_edge` MOVE `xtask/tests/deps.rs`
  - `qa_target_specific_and_optional_workspace_dependencies_are_edges` MOVE `xtask/tests/deps.rs`
  - `qa_registry_dependency_sharing_a_workspace_name_is_not_a_workspace_edge` MOVE `xtask/tests/deps.rs`
  - `qa_live_workspace_has_the_plan_crates_and_no_contract_crate` MOVE `xtask/tests/deps.rs`
  - `qa_live_workspace_edges_are_all_allowed` MOVE `xtask/tests/deps.rs`
  - `qa_cargo_xtask_alias_runs_deps` MOVE `xtask/tests/deps.rs`
  - `qa_kernel_is_no_std` MOVE `xtask/tests/deps.rs`
  - `qa_ci_workflow_runs_the_per_push_steps_and_not_bench` MOVE `xtask/tests/deps.rs`
- `xtask/tests/qa_TASK-M0-01_controls.rs`
- `xtask/tests/qa_TASK-M0-01_live.rs`
  - `qa_live_deps_sees_every_live_workspace_edge` MOVE `xtask/tests/deps.rs`
  - `qa_live_metadata_with_a_forbidden_edge_fails` MOVE `xtask/tests/deps.rs`
  - `qa_live_path_package_outside_the_workspace_is_not_a_workspace_edge` MOVE `xtask/tests/deps.rs`
  - `qa_live_metadata_with_the_r187_validation_edges` MOVE `xtask/tests/deps.rs`
- `xtask/tests/qa_TASK-M0-01_live_controls.rs`
- `xtask/tests/qa_TASK-M0-01_r191.rs`
  - `qa_unit_test_use_in_kernel_or_ledger_fails_and_its_integration_test_passes` MOVE `xtask/tests/deps.rs`
  - `qa_every_form_of_the_dev_dependency_is_removed` MOVE `xtask/tests/deps.rs`
  - `qa_unit_test_in_a_kernel_binary_fails` MOVE `xtask/tests/deps.rs`
  - `qa_unit_test_of_a_lib_with_test_false_fails` DELETE? `xtask/tests/deps.rs:deps_a_unit_test_of_a_binary_with_test_false_fails` (name overlap 0.70)
  - `qa_ledger_unit_test_behind_a_feature_fails` DELETE? `xtask/tests/deps.rs:deps_a_unit_test_behind_a_feature_using_validation_fails` (name overlap 0.60)
  - `qa_path_and_include_routes_fail_only_when_the_loaded_file_uses_validation` MOVE `xtask/tests/deps.rs`
  - `qa_integration_tests_examples_and_benches_may_use_validation` MOVE `xtask/tests/deps.rs`
  - `qa_the_check_leaves_the_workspace_unchanged_and_uses_a_stable_target_dir_under_target` MOVE `xtask/tests/deps.rs`
- `xtask/tests/qa_TASK-M0-01_r191_controls.rs`
- `xtask/tests/qa_TASK-M0-01_r193.rs`
  - `qa_a_unit_test_gated_on_the_host_platform_fails` MOVE `xtask/tests/lint_constants.rs`
  - `qa_a_unit_test_gated_on_a_missing_feature_fails` MOVE `xtask/tests/lint_constants.rs`
  - `qa_a_unit_test_gated_on_the_release_profile_fails` MOVE `xtask/tests/lint_constants.rs`
  - `qa_a_lib_with_test_false_in_every_toml_form_fails` MOVE `xtask/tests/lint_constants.rs`
- `xtask/tests/qa_TASK-M0-01_r193_controls.rs`
- `xtask/tests/qa_TASK-M0-01_r194.rs`
  - `qa_a_unit_test_seen_only_with_default_features_in_dev_fails` MOVE `xtask/tests/deps.rs`
  - `qa_a_unit_test_seen_only_with_default_features_in_release_fails` MOVE `xtask/tests/deps.rs`
  - `qa_a_unit_test_seen_only_with_all_features_in_release_fails` MOVE `xtask/tests/deps.rs`
  - `qa_a_ledger_doctest_using_validation_passes` DELETE? `xtask/tests/deps.rs:deps_a_doctest_using_validation_passes` (name overlap 0.71)
- `xtask/tests/qa_TASK-M0-01_r194_controls.rs`
- `xtask/tests/qa_TASK-M0-06.rs`
  - `qa_m006_cli_repro_two_fields_refused` MOVE `xtask/tests/golden.rs`
  - `qa_m006_cli_repro_same_number_two_spellings_refused` MOVE `xtask/tests/golden.rs`
  - `qa_m006_repro_profiles_are_analytic` MOVE `xtask/tests/golden.rs`
  - `qa_m006_repro_columns_selftest_step` MOVE `xtask/tests/golden.rs`
  - `qa_m006_repro_size_change_does_not_panic` MOVE `xtask/tests/golden.rs`
  - `qa_m006_can_fire_case_that_passes_fails_suite` MOVE `xtask/tests/golden.rs`
  - `qa_m006_all_fails_on_one_failing_suite` MOVE `xtask/tests/golden.rs`
  - `qa_m006_diff_image_is_the_difference` MOVE `xtask/tests/golden.rs`
  - `qa_m006_case_without_baseline_row_refused` MOVE `xtask/tests/golden.rs`
  - `qa_m006_tolerance_must_be_an_id` MOVE `xtask/tests/golden.rs`
- `xtask/tests/qa_TASK-M0-06_edges.rs`
  - `qa_m006_repro_line_on_last_row_reported` MOVE `xtask/tests/golden_repro.rs`
  - `qa_m006_repro_line_one_past_edge_refused` MOVE `xtask/tests/golden_repro.rs`
  - `qa_m006_repro_distinct_large_integers_differ` MOVE `xtask/tests/golden_repro.rs`
  - `qa_m006_repro_interior_line_profiles` MOVE `xtask/tests/golden_repro.rs`
  - `qa_m006_repro_report_gives_each_arm_configuration` MOVE `xtask/tests/golden_repro.rs`
  - `qa_m006_symptom_metrics_known_values` MOVE `xtask/tests/golden_repro.rs`
  - `qa_m006_case_line_outside_or_malformed_refused` MOVE `xtask/tests/golden_repro.rs`
  - `qa_m006_diff_known_values` MOVE `xtask/tests/golden_repro.rs`
  - `qa_m006_symptom_each_channel_mean` MOVE `xtask/tests/golden_repro.rs`
  - `qa_m006_case_symptom_colour_malformed_refused` MOVE `xtask/tests/golden_repro.rs`
- `xtask/tests/qa_TASK-M0-06_list.rs`
  - `qa_m006_list_refuses_a_rebaseline_without_row` MOVE `xtask/tests/golden.rs`
  - `qa_m006_list_refuses_a_rebaseline_in_a_later_suite` MOVE `xtask/tests/golden.rs`
  - `qa_m006_list_and_run_agree_on_a_refused_baseline` MOVE `xtask/tests/golden.rs`
  - `qa_m006_ci_list_lists_golden_cases_without_a_device` MOVE `xtask/tests/golden.rs`
- `xtask/tests/qa_TASK-M0-06_png.rs`
  - `qa_m006_png_rgba_reference_drops_alpha` MOVE `xtask/tests/fixtures/controls/leaky/tests/pack.rs`
  - `qa_m006_png_other_formats_refused` MOVE `xtask/tests/fixtures/controls/leaky/tests/pack.rs`
  - `qa_m006_png_damaged_reference_refused` MOVE `xtask/tests/fixtures/controls/leaky/tests/pack.rs`
  - `qa_m006_png_round_trip` MOVE `xtask/tests/fixtures/controls/leaky/tests/pack.rs`
- `xtask/tests/qa_TASK-M0-06_runner.rs`
  - `qa_m006_binary_golden_selftest_runs` MOVE `xtask/tests/ci_partition.rs`
  - `qa_m006_ci_golden_runner_renders` MOVE `xtask/tests/ci_partition.rs`
  - `qa_m006_ci_golden_listing_renders_nothing` MOVE `xtask/tests/ci_partition.rs`
- `xtask/tests/qa_TASK-M0-07.rs`
  - `qa_m007_xtask_codegen_runs_on_the_empty_layout` MOVE `xtask/tests/ci_partition.rs`
- `xtask/tests/qa_TASK-M0-08.rs`
  - `qa_lint_constants_names_file_and_line_in_every_linted_crate` MOVE `xtask/tests/lint_constants.rs`
  - `qa_lint_constants_flags_a_register_read_altered_by_a_literal` MOVE `xtask/tests/lint_constants.rs`
  - `qa_lint_constants_run_passes_on_the_workspace` DELETE? `xtask/tests/lint_constants.rs:lint_constants_passes_on_the_tree` (name overlap 0.62)
- `xtask/tests/qa_TASK-M0-10.rs`
  - `qa_lint_constants_run_fails_on_a_bare_const_in_kernel` MOVE `xtask/tests/lint_constants.rs`
  - `qa_lint_constants_run_exempts_the_generated_kernel_file` MOVE `xtask/tests/lint_constants.rs`
- `xtask/tests/qa_TASK-M0-13.rs`
  - `qa_lint_wgsl_generated_file_is_clean` MOVE `xtask/tests/lint_wgsl.rs`
  - `qa_lint_wgsl_i32_extract_bits_fires` MOVE `xtask/tests/lint_wgsl.rs`
  - `qa_lint_wgsl_i32_vector_extract_bits_fires` MOVE `xtask/tests/lint_wgsl.rs`
  - `qa_lint_wgsl_f64_fires` MOVE `xtask/tests/lint_wgsl.rs`
  - `qa_lint_wgsl_enable_f16_fires` DELETE? `xtask/tests/lint_wgsl_rules.rs:lint_wgsl_f16_type_fires` (name overlap 0.67)
  - `qa_lint_wgsl_shadow_not_vec2_grouped_fires` MOVE `xtask/tests/lint_wgsl.rs`
  - `qa_lint_wgsl_word_inside_simstate_fires` MOVE `xtask/tests/lint_wgsl.rs`
  - `qa_lint_wgsl_state_in_group_0_fires` MOVE `xtask/tests/lint_wgsl.rs`
  - `qa_lint_wgsl_word_at_wrong_binding_fires` MOVE `xtask/tests/lint_wgsl.rs`
  - `qa_lint_wgsl_state_buffer_of_base_fires` MOVE `xtask/tests/lint_wgsl.rs`
  - `qa_lint_wgsl_binding_constant_differs_from_attribute_fires` MOVE `xtask/tests/lint_wgsl.rs`
  - `qa_lint_wgsl_extra_group_0_binding_fires` MOVE `xtask/tests/lint_wgsl.rs`
  - `qa_lint_wgsl_state_read_outside_sample_state_fires` MOVE `xtask/tests/lint_wgsl.rs`
  - `qa_lint_wgsl_word_read_in_entry_point_fires` MOVE `xtask/tests/lint_wgsl.rs`
- `xtask/tests/qa_TASK-M0-14.rs`
  - `qa_build_kernel_spirv_is_an_f32_compute_module` MOVE `xtask/tests/lint_wgsl_ctx_occupant.rs`
  - `qa_build_kernel_wgsl_is_the_spirv_translated` MOVE `xtask/tests/lint_wgsl_ctx_occupant.rs`
- `xtask/tests/qa_TASK-M0-14_check_cfg.rs`
  - `qa_m014_no_source_allows_unexpected_cfgs` MOVE `xtask/tests/kernel_cache.rs`
  - `qa_m014_no_manifest_configures_unexpected_cfgs` MOVE `xtask/tests/kernel_cache.rs`
  - `qa_m014_build_rs_declares_spirv_alone` MOVE `xtask/tests/kernel_cache.rs`
- `xtask/tests/qa_TASK-M0-16.rs`
  - `qa_each_term_fails_naming_it_in_an_html_doc` MOVE `xtask/tests/compass_golden.rs`
  - `qa_marked_passage_passes_in_an_html_doc` MOVE `xtask/tests/compass_golden.rs`
  - `qa_retired_ideas_match_as_case_insensitive_phrases` MOVE `xtask/tests/compass_golden.rs`
  - `qa_identifiers_match_whole_and_case_sensitive_in_any_context` MOVE `xtask/tests/compass_golden.rs`
  - `qa_prose_timeout_passes_in_the_docs` MOVE `xtask/tests/compass_golden.rs`
  - `qa_term_after_a_non_ascii_marked_passage_is_found_on_its_line` MOVE `xtask/tests/compass_golden.rs`
  - `qa_term_appended_to_canonical_spec_is_found_on_its_line` MOVE `xtask/tests/compass_golden.rs`
  - `qa_only_archive_and_reference_are_excluded` MOVE `xtask/tests/compass_golden.rs`
  - `qa_runner_fails_on_a_finding_and_passes_clean` MOVE `xtask/tests/compass_golden.rs`
  - `qa_term_at_the_start_of_a_file_is_found` MOVE `xtask/tests/compass_golden.rs`
  - `qa_stray_close_before_a_pair_is_a_finding_and_the_pair_still_works` MOVE `xtask/tests/compass_golden.rs`
- `xtask/tests/qa_TASK-M0-16_cli.rs`
  - `qa_cargo_xtask_lint_vocab_runs_the_lint` MOVE `xtask/tests/lint_wgsl_context_occupant.rs`
- `xtask/tests/qa_TASK-M0-22.rs`
  - `qa_m022_ci_fails_on_a_control_that_leaves_its_test_passing` MOVE `xtask/tests/ci.rs`
  - `qa_m022_ci_fails_on_a_test_without_control` MOVE `xtask/tests/ci.rs`
  - `qa_m022_ci_passes_when_every_control_trips` MOVE `xtask/tests/ci.rs`
  - `qa_m022_list_runs_no_control` DELETE? `xtask/tests/ci.rs:ci_list_runs_no_control` (name overlap 0.80)
- `xtask/tests/qa_TASK-M0-29_live.rs`
  - `qa_m0_29_live_independent_reader_check_accepts_the_live_count` MOVE `xtask/tests/deps.rs`
  - `qa_m0_29_live_independent_count_sees_an_injected_edge` MOVE `xtask/tests/deps.rs`
  - `qa_m0_29_live_unmodified_check_accepts_the_live_document` MOVE `xtask/tests/deps.rs`
  - `qa_m0_29_live_forbidden_check_accepts_each_forbidden_edge` MOVE `xtask/tests/deps.rs`
  - `qa_m0_29_live_forbidden_check_accepts_kernel_ledger_naming_its_kind` MOVE `xtask/tests/deps.rs`
  - `qa_m0_29_live_outside_check_accepts_a_non_member_gui` MOVE `xtask/tests/deps.rs`
  - `qa_m0_29_live_inside_check_accepts_the_member_gui` MOVE `xtask/tests/deps.rs`
  - `qa_m0_29_live_validation_dev_check_accepts_kernel_and_ledger` MOVE `xtask/tests/deps.rs`
  - `qa_m0_29_live_validation_normal_check_accepts_kernel_and_ledger` MOVE `xtask/tests/deps.rs`
  - `qa_m0_29_live_gui_validation_check_accepts_the_dev_edge` MOVE `xtask/tests/deps.rs`
  - `qa_m0_29_live_validation_prin_check_accepts_both_kinds` MOVE `xtask/tests/deps.rs`
  - `qa_m0_29_live_reported_edges_reads_the_figure` MOVE `xtask/tests/deps.rs`
- `xtask/tests/qa_TASK-M0-30_r191.rs`
  - `qa_m0_30_r191_compiler_error_check_accepts_a_unit_test_use` MOVE `xtask/tests/deps.rs`
  - `qa_m0_30_r191_pass_check_accepts_an_integration_test_use` MOVE `xtask/tests/deps.rs`
  - `qa_m0_30_r191_compile_control_accepts_a_real_dependency` MOVE `xtask/tests/deps.rs`
  - `qa_m0_30_r191_lib_test_false_check_accepts_the_use` MOVE `xtask/tests/deps.rs`
  - `qa_m0_30_r191_unchanged_and_stable_target_checks_accept_the_check` MOVE `xtask/tests/deps.rs`
  - `qa_m0_30_r191_unchanged_check_accepts_the_same_bytes` MOVE `xtask/tests/deps.rs`
  - `qa_m0_30_r191_no_orig_check_accepts_a_clean_workspace` MOVE `xtask/tests/deps.rs`
  - `qa_m0_30_r191_new_target_dir_check_accepts_a_new_directory` MOVE `xtask/tests/deps.rs`
  - `qa_m0_30_r191_same_target_dir_check_accepts_the_same_directories` MOVE `xtask/tests/deps.rs`
- `xtask/tests/qa_TASK-M0-30_r193.rs`
  - `qa_m0_30_r193_case_and_control_accept_a_plain_unit_test_use` MOVE `xtask/tests/fixtures/controls/featureless/tests/double.rs`
  - `qa_m0_30_r193_case_check_accepts_a_unit_test_use` MOVE `xtask/tests/fixtures/controls/featureless/tests/double.rs`
  - `qa_m0_30_r193_control_check_accepts_the_workspace_without_the_use` MOVE `xtask/tests/fixtures/controls/featureless/tests/double.rs`
  - `qa_m0_30_r193_deps_passes_without_a_dev_dependency` MOVE `xtask/tests/fixtures/controls/featureless/tests/double.rs`
- `xtask/tests/qa_TASK-M0-30_r194.rs`
  - `qa_m0_30_r194_case_and_control_accept_an_all_features_cell` MOVE `xtask/tests/controls_partition.rs`
  - `qa_m0_30_r194_cell_premise_accepts_the_cell_that_builds_the_test` MOVE `xtask/tests/controls_partition.rs`
  - `qa_m0_30_r194_isolation_premise_accepts_a_cell_that_does_not_build_it` MOVE `xtask/tests/controls_partition.rs`
  - `qa_m0_30_r194_case_check_accepts_a_unit_test_use` MOVE `xtask/tests/controls_partition.rs`
  - `qa_m0_30_r194_control_check_accepts_the_workspace_without_the_use` MOVE `xtask/tests/controls_partition.rs`
  - `qa_m0_30_r194_doctest_checks_accept_a_doctest_use` MOVE `xtask/tests/controls_partition.rs`
  - `qa_m0_30_r194_unit_test_use_check_accepts_a_unit_test_use` MOVE `xtask/tests/controls_partition.rs`
  - `qa_m0_30_r194_runners_report_a_passing_doctest` MOVE `xtask/tests/controls_partition.rs`
- `xtask/tests/qa_TASK-M0-34.rs`
  - `qa_m034_leaky_control_output_is_in_its_finding` MOVE `xtask/src/controls.rs`
  - `qa_m034_wrong_panic_control_output_is_in_its_finding` MOVE `xtask/src/controls.rs`
  - `qa_m034_control_output_after_a_failures_line_is_in_its_finding` MOVE `xtask/src/controls.rs`
- `xtask/tests/qa_TASK-M0-34_abort.rs`
  - `qa_m034_output_after_an_aborted_target_is_its_own` MOVE `xtask/tests/lint_wgsl_ctx_occupant.rs`
  - `qa_m034_output_two_targets_after_an_aborted_target_is_kept` MOVE `xtask/tests/lint_wgsl_ctx_occupant.rs`
- `xtask/tests/qa_TASK-M0-34_abort_plural.rs`
  - `qa_m034_first_output_of_a_plural_target_after_an_abort_is_kept` MOVE `xtask/src/controls.rs`
  - `qa_m034_second_output_of_a_plural_target_after_an_abort_is_kept` MOVE `xtask/src/controls.rs`
- `xtask/tests/qa_TASK-M0-40.rs`
  - `screenshot_qa_control_below_120x20_surface_fails_named` MOVE `xtask/tests/screenshot.rs`
  - `screenshot_qa_control_inside_120x20_surface_passes` DELETE? `xtask/tests/screenshot.rs:screenshot_presence_passes_control_inside_surface` (name overlap 0.71)
  - `screenshot_qa_same_stack_passes_on_a_tall_surface` MOVE `xtask/tests/screenshot.rs`
  - `screenshot_qa_control_right_of_narrow_surface_fails_named` MOVE `xtask/tests/screenshot.rs`
  - `screenshot_qa_checkbox_below_surface_fails_named` MOVE `xtask/tests/screenshot.rs`
  - `screenshot_qa_clipped_and_absent_reported_apart` MOVE `xtask/tests/screenshot.rs`
  - `screenshot_qa_run_fails_on_clipped_control` MOVE `xtask/tests/screenshot.rs`
  - `screenshot_qa_control_touching_bottom_edge_is_clipped` MOVE `xtask/tests/screenshot.rs`
  - `screenshot_qa_control_one_point_over_bottom_edge_is_present` MOVE `xtask/tests/screenshot.rs`
  - `screenshot_qa_control_touching_right_edge_is_clipped` MOVE `xtask/tests/screenshot.rs`
  - `screenshot_qa_control_one_point_over_right_edge_is_present` MOVE `xtask/tests/screenshot.rs`
- `xtask/tests/qa_TASK-M0-41.rs`
  - `qa_codegen_unchanged_run_twice_keeps_every_mtime` DELETE? `xtask/tests/codegen.rs:codegen_unchanged_second_run_keeps_every_mtime` (name overlap 0.75)
  - `qa_codegen_unchanged_prefix_is_rewritten` MOVE `xtask/tests/codegen.rs`
  - `qa_codegen_unchanged_extra_byte_is_rewritten` MOVE `xtask/tests/codegen.rs`
  - `qa_codegen_unchanged_empty_is_rewritten` MOVE `xtask/tests/codegen.rs`
  - `qa_codegen_unchanged_not_utf8_is_rewritten` MOVE `xtask/tests/codegen.rs`
  - `qa_codegen_unchanged_same_length_edit_is_rewritten` MOVE `xtask/tests/codegen.rs`
  - `qa_codegen_unchanged_one_entry_rewrites_only_affected_files` MOVE `xtask/tests/codegen.rs`
  - `qa_codegen_unchanged_refused_register_writes_nothing` MOVE `xtask/tests/codegen.rs`
- `xtask/tests/qa_TASK-M0-43.rs`
  - `qa_m043_quantised_levels_round_half_to_even` MOVE `xtask/tests/golden_quantise.rs`
  - `qa_m043_off_tie_quantised_equals_automatic` MOVE `xtask/tests/golden_quantise.rs`
  - `qa_m043_runner_judges_against_running_backend_reference` MOVE `xtask/tests/golden_quantise.rs`
  - `qa_m043_runner_missing_reference_names_backend` DELETE? `xtask/tests/golden_quantise.rs:golden_missing_backend_reference_names_backend` (name overlap 0.67)
  - `qa_m043_each_backend_reference_needs_its_baseline_row` MOVE `xtask/tests/golden_quantise.rs`
  - `qa_m043_per_backend_references_only_where_named` MOVE `xtask/tests/golden_quantise.rs`
- `xtask/tests/qa_TASK-M0-44.rs`
  - `qa_lint_compute_pipelines_seeded_shapes_fail` DELETE? `xtask/tests/lint_compute_pipelines.rs:lint_compute_pipelines_seeded_violations_fail` (name overlap 0.71)
  - `qa_lint_compute_pipelines_clean_tree_passes` DELETE? `xtask/tests/lint_compute_pipelines.rs:lint_compute_pipelines_passes_on_the_tree` (name overlap 0.62)
- `xtask/tests/qa_TASK-M0-50.rs`
  - `qa_lint_wgsl_unset_isinf_isnan_fire` MOVE `xtask/tests/lint_wgsl_float.rs`
  - `qa_lint_wgsl_unset_inf_nan_constants_fire` DELETE? `xtask/tests/lint_wgsl_float.rs:lint_wgsl_unset_evaluated_inf_nan_constants_fire` (name overlap 0.88)
  - `qa_lint_wgsl_unset_bit_tests_are_quiet` MOVE `xtask/tests/lint_wgsl_float.rs`
  - `qa_lint_wgsl_unset_naga_is_inf_is_nan_fire` DELETE? `xtask/tests/lint_wgsl_float.rs:lint_wgsl_unset_naga_is_nan_fails` (name overlap 0.67)
  - `qa_lint_wgsl_self_compare_fires` MOVE `xtask/tests/lint_wgsl_float.rs`
  - `qa_lint_wgsl_self_compare_near_misses_are_quiet` DELETE? `xtask/tests/lint_wgsl_bits.rs:lint_wgsl_bits_near_misses_are_quiet` (name overlap 0.67)
  - `qa_lint_wgsl_finite_max_fires` DELETE? `xtask/tests/lint_wgsl_bits.rs:lint_wgsl_bits_finite_max_fires` (name overlap 0.83)
  - `qa_lint_wgsl_finite_max_near_misses_are_quiet` DELETE? `xtask/tests/lint_wgsl_bits.rs:lint_wgsl_bits_near_misses_are_quiet` (name overlap 0.67)
  - `qa_lint_wgsl_self_compare_in_the_generated_file_fails` MOVE `xtask/tests/lint_wgsl_float.rs`
  - `qa_lint_wgsl_finite_max_in_a_nested_hand_written_file_fails` MOVE `xtask/tests/lint_wgsl_float.rs`
  - `qa_lint_wgsl_each_rule_names_its_line` MOVE `xtask/tests/lint_wgsl_float.rs`
- `xtask/tests/qa_TASK-M0-50_blocks.rs`
  - `qa_m0_50_every_float_rule_fires_inside_bare_blocks` MOVE `xtask/tests/lint_wgsl_bits.rs`
  - `qa_m0_50_near_misses_inside_bare_blocks_stay_quiet` MOVE `xtask/tests/lint_wgsl_bits.rs`
- `xtask/tests/qa_TASK-M0-50_cfg.rs`
  - `qa_lint_wgsl_self_compare_cfg_fires` MOVE `xtask/tests/lint_wgsl_bits.rs`
  - `qa_lint_wgsl_self_compare_cfg_near_misses_are_quiet` DELETE? `xtask/tests/lint_wgsl_bits.rs:lint_wgsl_bits_near_misses_are_quiet` (name overlap 0.60)
  - `qa_lint_wgsl_self_compare_call_chain_fires` MOVE `xtask/tests/lint_wgsl_bits.rs`
  - `qa_lint_wgsl_self_compare_call_chain_near_misses_are_quiet` MOVE `xtask/tests/lint_wgsl_bits.rs`
  - `qa_lint_wgsl_self_compare_callee_flow_fires` MOVE `xtask/tests/lint_wgsl_bits.rs`
  - `qa_lint_wgsl_self_compare_callee_flow_near_misses_are_quiet` MOVE `xtask/tests/lint_wgsl_bits.rs`
- `xtask/tests/qa_TASK-M0-50_eval.rs`
  - `qa_lint_wgsl_eval_arith_inf_nan_fires` DELETE? `xtask/tests/lint_wgsl_bits.rs:lint_wgsl_bits_inf_nan_fires` (name overlap 0.62)
  - `qa_lint_wgsl_eval_arith_finite_max_fires` DELETE? `xtask/tests/lint_wgsl_eval.rs:lint_wgsl_finite_max_eval_operators` (name overlap 0.62)
  - `qa_lint_wgsl_eval_arith_near_misses_are_quiet` DELETE? `xtask/tests/lint_wgsl_bits.rs:lint_wgsl_bits_near_misses_are_quiet` (name overlap 0.67)
  - `qa_lint_wgsl_eval_builtins_inf_nan_fires` DELETE? `xtask/tests/lint_wgsl_bits.rs:lint_wgsl_bits_inf_nan_fires` (name overlap 0.62)
  - `qa_lint_wgsl_eval_builtins_finite_max_fires` DELETE? `xtask/tests/lint_wgsl_eval.rs:lint_wgsl_finite_max_eval_float_builtins` (name overlap 0.75)
  - `qa_lint_wgsl_eval_builtins_near_misses_are_quiet` DELETE? `xtask/tests/lint_wgsl_bits.rs:lint_wgsl_bits_near_misses_are_quiet` (name overlap 0.67)
- `xtask/tests/qa_TASK-M0-50_nan_bits.rs`
  - `qa_lint_wgsl_nan_bits_inf_nan_fires` DELETE? `xtask/tests/lint_wgsl_bits.rs:lint_wgsl_bits_inf_nan_fires` (name overlap 1.00)
  - `qa_lint_wgsl_nan_bits_finite_max_fires` DELETE? `xtask/tests/lint_wgsl_bits.rs:lint_wgsl_bits_finite_max_fires` (name overlap 0.86)
  - `qa_lint_wgsl_nan_bits_near_misses_are_quiet` DELETE? `xtask/tests/lint_wgsl_bits.rs:lint_wgsl_bits_near_misses_are_quiet` (name overlap 0.88)
- `xtask/tests/qa_TASK-M0-50_paths.rs`
  - `qa_lint_wgsl_self_compare_paths_fire` MOVE `xtask/tests/lint_wgsl_bits.rs`
  - `qa_lint_wgsl_self_compare_paths_near_misses_are_quiet` DELETE? `xtask/tests/lint_wgsl_bits.rs:lint_wgsl_bits_near_misses_are_quiet` (name overlap 0.60)
- `xtask/tests/qa_TASK-M0-50_summary.rs`
  - `qa_lint_wgsl_self_compare_callee_summary_fires` MOVE `xtask/tests/lint_wgsl_bits.rs`
  - `qa_lint_wgsl_self_compare_callee_summary_near_misses_are_quiet` MOVE `xtask/tests/lint_wgsl_bits.rs`
  - `qa_lint_wgsl_refuses_recursion_and_stored_pointers` MOVE `xtask/tests/lint_wgsl_bits.rs`
  - `qa_lint_wgsl_accepts_the_near_misses_of_refused_forms` MOVE `xtask/tests/lint_wgsl_bits.rs`
- `xtask/tests/qa_TASK-M0-50_wide.rs`
  - `qa_lint_wgsl_wide_inf_nan_fires` DELETE? `xtask/tests/lint_wgsl_bits.rs:lint_wgsl_bits_inf_nan_fires` (name overlap 0.71)
  - `qa_lint_wgsl_wide_finite_max_fires` DELETE? `xtask/tests/lint_wgsl_bits.rs:lint_wgsl_bits_finite_max_fires` (name overlap 0.71)
  - `qa_lint_wgsl_wide_near_misses_are_quiet` DELETE? `xtask/tests/lint_wgsl_bits.rs:lint_wgsl_bits_near_misses_are_quiet` (name overlap 0.75)
- `xtask/tests/qa_TASK-M0-55.rs`
  - `qa_pc_jobs_are_exactly_the_ruled_list` MOVE `xtask/tests/runner_security.rs`
  - `qa_pc_jobs_report_under_their_own_names_never_required` MOVE `xtask/tests/runner_security.rs`
  - `qa_pc_jobs_run_when_their_rulings_say` MOVE `xtask/tests/runner_security.rs`
  - `qa_pc_jobs_run_only_for_the_owner_here` MOVE `xtask/tests/runner_security.rs`
  - `qa_gpu_idle_is_the_read_only_sample_alone` MOVE `xtask/tests/runner_security.rs`
  - `qa_runner_headers_cite_r859_beside_r711` MOVE `xtask/tests/runner_security.rs`
- `xtask/tests/qa_TASK-M0-57.rs`
  - `qa_m0_57_no_hosted_job_names_dx12` MOVE `xtask/tests/runner_security.rs`
  - `qa_m0_57_workflow_check_sees_each_way_in` MOVE `xtask/tests/runner_security.rs`
  - `qa_m0_57_xtask_runners_refuse_dx12` MOVE `xtask/tests/runner_security.rs`
- `xtask/tests/qa_TASK-M0-61.rs`
  - `qa_win_vulkan_alone_cancels_an_older_run` MOVE `xtask/tests/ci_win_retry.rs`
  - `qa_runner_starts_on_main_nightly_and_dispatch_only` MOVE `xtask/tests/ci_win_retry.rs`
  - `qa_win_retry_follows_the_runner_alone_from_a_hosted_job` MOVE `xtask/tests/ci_win_retry.rs`
  - `qa_win_retry_is_the_one_reader_of_the_runner` MOVE `xtask/tests/ci_win_retry.rs`
  - `qa_win_retry_reruns_a_runner_lost_or_shut_down_once` MOVE `xtask/tests/ci_win_retry.rs`
  - `qa_win_retry_never_reruns_anything_else` MOVE `xtask/tests/ci_win_retry.rs`
  - `qa_win_retry_logs_every_unclear_stop_and_hang` DELETE? `xtask/tests/ci_win_retry.rs:ci_win_retry_decide_logs_every_unclear_stop_and_hang` (name overlap 0.80)
  - `qa_every_limit_is_one_and_a_half_times_its_measured_time` MOVE `xtask/tests/ci_win_retry.rs`
- `xtask/tests/qa_TASK-M0-61_every_hang.rs`
  - `qa_win_retry_logs_each_hang_of_a_job_once` MOVE `xtask/tests/ci_win_retry.rs`
- `xtask/tests/qa_TASK-M0-61_fault_after_failure.rs`
  - `qa_win_retry_keeps_a_failure_the_runner_going_follows` MOVE `xtask/tests/ci_win_retry.rs`
  - `qa_win_retry_reruns_the_runner_going_and_its_cancel_alone` MOVE `xtask/tests/ci_win_retry.rs`
- `xtask/tests/qa_TASK-M0-61_fault_after_recovered.rs`
  - `qa_win_retry_reruns_a_fault_after_a_step_limit_passed_on_from` MOVE `xtask/tests/ci_win_retry.rs`
  - `qa_win_retry_keeps_a_job_its_step_limit_stopped` MOVE `xtask/tests/ci_win_retry.rs`
- `xtask/tests/qa_TASK-M0-61_recovered_limit.rs`
  - `qa_win_retry_logs_a_step_limit_a_passing_job_went_on_from` DELETE? `xtask/tests/ci_win_retry.rs:ci_win_retry_decide_logs_a_step_limit_the_job_passed_on_from` (name overlap 0.60)
  - `qa_win_retry_decide_logs_a_step_limit_of_a_passing_run` MOVE `xtask/tests/ci_win_retry.rs`
  - `qa_win_retry_reads_a_passing_run` MOVE `xtask/tests/ci_win_retry.rs`
- `xtask/tests/qa_TASK-M0-62.rs`
  - `qa_m0_62_the_pc_s_recipe_key_is_lowercase_hex` MOVE `xtask/tests/ci_wsl_cache.rs`
  - `qa_m0_62_wsl_image_restores_the_pc_s_recipe_key_in_every_run` MOVE `xtask/tests/ci_wsl_cache.rs`
  - `qa_m0_62_wsl_image_builds_only_on_a_miss_and_always_for_wsl_proofs` MOVE `xtask/tests/ci_wsl_cache.rs`
  - `qa_m0_62_wsl_image_saves_only_from_a_register_dispatch_on_main` MOVE `xtask/tests/ci_wsl_cache.rs`
  - `qa_m0_62_wsl_image_uploads_the_image_in_every_run` MOVE `xtask/tests/ci_wsl_cache.rs`
  - `qa_m0_62_no_self_hosted_job_holds_a_credential` MOVE `xtask/tests/ci_wsl_cache.rs`
- `xtask/tests/qa_TASK-M0-65.rs`
  - `qa_m0_65_four_lints_print_finding_paths_with_slashes` MOVE `xtask/tests/paths.rs`
  - `qa_m0_65_escaped_path_reads_back_plain_from_toml` DELETE? `xtask/tests/paths.rs:paths_escaped_reads_back_from_toml` (name overlap 0.62)
- `xtask/tests/qa_TASK-M0-66.rs`
  - `qa_four_files_stand_in_through_the_binary` MOVE `xtask/tests/golden_harness.rs`
  - `qa_the_copied_stand_in_is_native` MOVE `xtask/tests/golden_harness.rs`
  - `qa_the_stand_in_reads_its_configuration_beside_itself` MOVE `xtask/tests/golden_harness.rs`
  - `qa_the_golden_harness_goes_to_the_real_cargo` MOVE `xtask/tests/golden_harness.rs`
  - `qa_cargo_xtask_still_runs_xtask` MOVE `xtask/tests/golden_harness.rs`
- `xtask/tests/qa_TASK-M0-69.rs`
  - `qa_wsl_conf_is_the_owners_with_r1010s_two_additions` MOVE `xtask/tests/ci_win_no_wsl.rs`
  - `qa_boot_command_removes_the_wslinterop_registration` MOVE `xtask/tests/ci_win_no_wsl.rs`
  - `qa_image_cargo_config_is_cis_bytes_and_roots` MOVE `xtask/tests/ci_win_no_wsl.rs`
  - `qa_parity_fails_when_no_test_ran` DELETE? `xtask/tests/wsl.rs:wsl_parity_fails_when_no_test_ran` (name overlap 0.86)
- `xtask/tests/qa_TASK-M0-77.rs`
  - `cached_build_checks_the_fragments_on_a_hit` MOVE `xtask/tests/lint_builtin.rs`
- `xtask/tests/qa_TASK-M1-01.rs`
  - `qa_lint_per_member_whole_struct_load_in_sample_read_fires` MOVE `xtask/tests/lint_wgsl.rs`
  - `qa_lint_per_member_whole_struct_returned_fires` MOVE `xtask/tests/lint_wgsl.rs`
  - `qa_lint_per_member_buffers_at_different_indices_fires` MOVE `xtask/tests/lint_wgsl.rs`
- `xtask/tests/qa_TASK-M1-07.rs`
  - `qa_golden_m1_coords_green_rises_upward` DELETE? `xtask/tests/golden_coords.rs:golden_m1_coords_green_increases_upward` (name overlap 0.67)
  - `qa_golden_m1_coords_takes_the_flip_from_the_library` MOVE `xtask/tests/golden_coords.rs`
- `xtask/tests/qa_TASK-M1-15.rs`
  - `qa_m1_15_guard_follows_part4` MOVE `xtask/tests/lint_wgsl_occupant_rules.rs`
  - `qa_m1_15_nan_tests_fail_everywhere` MOVE `xtask/tests/lint_wgsl_occupant_rules.rs`
  - `qa_m1_15_shadow_read_only_by_sample_read` MOVE `xtask/tests/lint_wgsl_occupant_rules.rs`
  - `qa_m1_15_seams_5_and_6_follow_part4` MOVE `xtask/tests/lint_wgsl_occupant_rules.rs`
  - `qa_m1_15_exceptions_are_each_to_one_rule` MOVE `xtask/tests/lint_wgsl_occupant_rules.rs`
- `xtask/tests/qa_TASK-M1-18_lint.rs`
  - `qa_lint_constants_test_code_skip_reaches_no_shipped_constant` MOVE `xtask/tests/lint_constants.rs`
  - `qa_lint_constants_test_module_is_resolved_from_its_declaring_file` MOVE `xtask/tests/lint_constants.rs`
- `xtask/tests/qa_TASK-M2-60.rs`
  - `qa_m260_a_view_is_a_point_and_a_path_window_edits_plus_the_blend` MOVE `xtask/tests/lint_wgsl_occupant_rules.rs`
  - `qa_m260_the_chart_path_is_in_part_3` MOVE `xtask/tests/lint_wgsl_occupant_rules.rs`
  - `qa_m260_a_morph_is_pairing_path_and_easing_timing_only` MOVE `xtask/tests/lint_wgsl_occupant_rules.rs`
  - `qa_m260_the_default_path_blocks` MOVE `xtask/tests/lint_wgsl_occupant_rules.rs`
  - `qa_m260_the_other_arms_are_retired_as_morphs_and_offered_as_maps` MOVE `xtask/tests/lint_wgsl_occupant_rules.rs`
  - `qa_m260_line_is_the_morph_not_a_retired_arm` MOVE `xtask/tests/lint_wgsl_occupant_rules.rs`
  - `qa_m260_another_path_allowed_not_built_not_designed_out` MOVE `xtask/tests/lint_wgsl_occupant_rules.rs`
  - `qa_m260_two_tests_per_operation_never_across_families` MOVE `xtask/tests/lint_wgsl_occupant_rules.rs`
  - `qa_m260_a_chart_change_may_morph` MOVE `xtask/tests/lint_wgsl_occupant_rules.rs`
  - `qa_m260_a_morph_frame_records_ends_path_and_parameter` MOVE `xtask/tests/lint_wgsl_occupant_rules.rs`
  - `qa_m260_decoder_part_4_carries_the_chart_path` MOVE `xtask/tests/lint_wgsl_occupant_rules.rs`
  - `qa_m260_the_sequence_carries_the_morph` MOVE `xtask/tests/lint_wgsl_occupant_rules.rs`
  - `qa_m260_a_new_chart_change_segment_morphs_on_every_pair_of_ends` MOVE `xtask/tests/lint_wgsl_occupant_rules.rs`
  - `qa_m260_the_ends_compare_s_exactly` MOVE `xtask/tests/lint_wgsl_occupant_rules.rs`
  - `qa_m260_a_morph_frame_is_recorded_by_value` MOVE `xtask/tests/lint_wgsl_occupant_rules.rs`
  - `qa_m260_the_recorded_s_is_its_f64_bits` MOVE `xtask/tests/lint_wgsl_occupant_rules.rs`
  - `qa_m260_a_morph_is_tested_against_the_block_line` MOVE `xtask/tests/lint_wgsl_occupant_rules.rs`
  - `qa_m260_the_tie_is_a_declared_seam_and_the_playhead_left_open` MOVE `xtask/tests/lint_wgsl_occupant_rules.rs`
  - `qa_m260_a_mid_morph_frame_never_claims_a_held_value` MOVE `xtask/tests/lint_wgsl_occupant_rules.rs`
  - `qa_m260_the_mass_block_saturates_never_blank` MOVE `xtask/tests/lint_wgsl_occupant_rules.rs`
- `xtask/tests/qa_TASK-M2-87.rs`
  - `qa_m2_87_record_contract_states_every_element_of_req_int_115` MOVE `xtask/src/controls.rs`
  - `qa_m2_87_every_was_quote_is_kept_verbatim` MOVE `xtask/src/controls.rs`
  - `qa_m2_87_pointers_name_the_record_contract` MOVE `xtask/src/controls.rs`
- `xtask/tests/qa_TASK-M3-01.rs`
  - `qa_no_alloc_planted_uses_fail` MOVE `xtask/tests/lint_no_alloc.rs`
  - `qa_no_alloc_allowed_uses_pass` MOVE `xtask/tests/lint_no_alloc.rs`
  - `qa_no_alloc_this_tree_passes` MOVE `xtask/tests/lint_no_alloc.rs`
- `xtask/tests/qa_TASK-M6-24.rs`
  - `qa_screenshot_surface_forms` MOVE `xtask/tests/screenshot.rs`
  - `qa_screenshot_01_main_cases` MOVE `xtask/tests/screenshot.rs`
  - `qa_screenshot_capture_command` MOVE `xtask/tests/screenshot.rs`
  - `qa_screenshot_names_by_visibility` MOVE `xtask/tests/screenshot.rs`
  - `qa_no_crate_depends_on_gui` MOVE `xtask/tests/screenshot.rs`
- `xtask/tests/qa_TASK-M6-33.rs`
  - `qa_compass_golden_reference_records_draw_the_cube_r451_transcribes` MOVE `xtask/tests/compass_golden.rs`
  - `qa_compass_golden_slice_records_polygon_labels_numbers_and_readout` DELETE? `xtask/tests/compass_golden.rs:compass_golden_the_labels_numbers_and_readout` (name overlap 0.60)
  - `qa_compass_golden_tilt_records_place_their_label_on_the_bottom_right_edge` MOVE `xtask/tests/compass_golden.rs`
  - `qa_compass_golden_decoder_records_are_the_decoders_plane` MOVE `xtask/tests/compass_golden.rs`
  - `qa_compass_golden_compare_refuses_a_label_on_every_wrong_edge` MOVE `xtask/tests/compass_golden.rs`
- `xtask/tests/qa_TASK-M7-04.rs`
  - `qa_occupant_context_presents_each_piece_on_its_own_lines` MOVE `xtask/tests/lint_wgsl_occupant.rs`
  - `qa_occupant_context_refuses_a_uniform_without_name_or_type` MOVE `xtask/tests/lint_wgsl_occupant.rs`
- `xtask/tests/qa_TASK-M8-96.rs`
  - `qa_m8_96_frame_rate_record` MOVE `xtask/tests/lint_wgsl_baked.rs`
  - `qa_m8_96_uncapped_figure_not_marked` MOVE `xtask/tests/lint_wgsl_baked.rs`
  - `qa_m8_96_mean_is_frames_over_window` MOVE `xtask/tests/lint_wgsl_baked.rs`
  - `qa_m8_96_figures_carry_version_and_size` MOVE `xtask/tests/lint_wgsl_baked.rs`
  - `qa_m8_96_text_input_record` MOVE `xtask/tests/lint_wgsl_baked.rs`
  - `qa_m8_96_safari_human_cells_entered_in_full` MOVE `xtask/tests/lint_wgsl_baked.rs`
  - `qa_m8_96_safari_paste_prompt_entered` MOVE `xtask/tests/lint_wgsl_baked.rs`
  - `qa_m8_96_text_input_cases_present` MOVE `xtask/tests/lint_wgsl_baked.rs`
  - `qa_m8_96_isolation_on_pages` MOVE `xtask/tests/lint_wgsl_baked.rs`
  - `qa_m8_96_isolation_both_states` MOVE `xtask/tests/lint_wgsl_baked.rs`
  - `qa_m8_96_where_egui_ran` MOVE `xtask/tests/lint_wgsl_baked.rs`
- `xtask/tests/qa_ci_win_download_retry.rs`
  - `qa_image_download_retries_and_registers_only_a_whole_image` MOVE `xtask/tests/ci_wsl_cache.rs`
  - `qa_proofs_downloads_retry_and_fail_naming_the_artifact` MOVE `xtask/tests/ci_wsl_cache.rs`
  - `qa_reruns_find_their_artifacts_by_name` MOVE `xtask/tests/ci_wsl_cache.rs`
  - `qa_download_limits_fit_inside_the_job` MOVE `xtask/tests/ci_wsl_cache.rs`
  - `qa_each_try_and_registration_check_the_image` MOVE `xtask/tests/ci_wsl_cache.rs`
  - `qa_build_writes_the_images_length` MOVE `xtask/tests/ci_wsl_cache.rs`
- `xtask/tests/qa_fix_audit_20_23.rs`
  - `qa_every_preset_row_is_closed_form` MOVE `xtask/tests/golden.rs`
  - `qa_every_preset_row_has_a_route_cell` MOVE `xtask/tests/golden.rs`
  - `qa_runner_loads_preset_suites_with_routes` MOVE `xtask/tests/golden.rs`
  - `qa_closed_form_and_table_routes_load` MOVE `xtask/tests/golden.rs`
  - `qa_other_routes_are_refused` MOVE `xtask/tests/golden.rs`
  - `qa_route_row_hash_is_checked` MOVE `xtask/tests/golden.rs`
  - `qa_route_row_decision_is_checked` MOVE `xtask/tests/golden.rs`
- `xtask/tests/qa_git_guard_split.rs`
  - `qa_clean_checkout_holds_the_sparse_keys_in_config_worktree` MOVE `xtask/tests/ci.rs`
  - `qa_whole_list_planted_split_passes_the_guards_rule` MOVE `xtask/tests/ci.rs`
- `xtask/tests/qa_lint_constants_mutants.rs`
  - `qa_lint_constants_a_let_named_by_a_raw_keyword_is_no_item` MOVE `xtask/tests/lint_constants_mutants.rs`
  - `qa_lint_constants_reads_past_byte_and_c_raw_strings` MOVE `xtask/tests/lint_constants_mutants.rs`
  - `qa_lint_constants_reads_a_metavariable_named_macro_item` DELETE? `xtask/tests/lint_constants_mutants.rs:lint_constants_reads_a_macro_item_named_by_a_metavariable` (name overlap 0.89)
- `xtask/tests/qa_win_contain.rs`
  - `qa_win_contain_cap_is_eight_gib` MOVE `xtask/tests/win_contain.rs`
  - `qa_win_contain_fails_closed` MOVE `xtask/tests/win_contain.rs`
  - `qa_win_contain_process_limit_only_lowered` MOVE `xtask/tests/win_contain.rs`
  - `qa_win_contain_probe_matches_contain_sh` MOVE `xtask/tests/win_contain.rs`
  - `qa_win_contain_leftovers_are_listed` MOVE `xtask/tests/win_contain.rs`
  - `qa_win_contain_job_dispatch_alone` MOVE `xtask/tests/win_contain.rs`
  - `qa_win_contain_created_in_its_job_or_not_run` MOVE `xtask/tests/win_contain.rs`
- `xtask/tests/qa_win_wsl_cache.rs`
  - `qa_wsl_cache_registers_only_the_checked_cached_copy` MOVE `xtask/tests/ci_wsl_cache.rs`
  - `qa_wsl_cache_keeps_two_and_deletes_nothing_else` MOVE `xtask/tests/ci_wsl_cache.rs`
  - `qa_wsl_cache_fails_cleanly_naming_a_missing_folder` MOVE `xtask/tests/ci_wsl_cache.rs`
  - `qa_wsl_cache_writes_only_under_e` DELETE? `xtask/tests/ci_wsl_cache.rs:wsl_cache_writes_only_under_e` (same name without qa prefix)
  - `qa_wsl_recipe_key_changes_with_every_build_input` MOVE `xtask/tests/ci_wsl_cache.rs`
  - `qa_self_hosted_jobs_have_no_pr_trigger_and_no_token` MOVE `xtask/tests/ci_wsl_cache.rs`
- `xtask/tests/qa_wsl_mask.rs`
  - `qa_wsl_mask_hides_every_tailnet_ipv4_address_and_no_other` MOVE `xtask/tests/wsl_mask.rs`
  - `qa_wsl_mask_hides_the_tailnet_ipv6_prefix_and_no_other` MOVE `xtask/tests/wsl_mask.rs`
  - `qa_wsl_mask_prints_proof_3s_line_without_a_tailnet_address` MOVE `xtask/tests/wsl_mask.rs`
  - `qa_wsl_mask_is_one_function` MOVE `xtask/tests/wsl_mask.rs`
  - `qa_wsl_console_writes_go_through_the_mask` MOVE `xtask/tests/wsl_mask.rs`
  - `qa_wsl_report_prints_and_keeps_only_its_masked_line` MOVE `xtask/tests/wsl_mask.rs`
  - `qa_wsl_proofs_print_addresses_only_through_report` DELETE? `xtask/tests/wsl_mask.rs:wsl_proofs_print_addresses_only_through_the_mask` (name overlap 0.67)
  - `qa_wsl_proofs_decide_on_the_real_addresses` MOVE `xtask/tests/wsl_mask.rs`
- `xtask/tests/qa_wsl_proofs_scripts.rs`
  - `qa_wsl_compare_reads_the_open_stdin_past_a_mark` MOVE `xtask/tests/wsl.rs`
  - `qa_wsl_parity_drops_a_mark_on_every_input` MOVE `xtask/tests/wsl.rs`
  - `qa_wsl_stdin_never_starts_with_a_mark` MOVE `xtask/tests/wsl.rs`
  - `qa_wsl_failed_proof_six_names_each_sides_end` MOVE `xtask/tests/wsl.rs`
  - `qa_wsl_proof_three_fails_on_a_relayed_connection` MOVE `xtask/tests/wsl.rs`
  - `qa_wsl_listen_reports_each_connection` MOVE `xtask/tests/wsl.rs`
  - `qa_wsl_parity_hosted_side_has_ci_lavapipe` MOVE `xtask/tests/wsl.rs`
- `xtask/tests/support/qa_m0_01.rs`
- `xtask/tests/support/qa_m0_01_live.rs`
- `xtask/tests/support/qa_m0_01_r191.rs`
- `xtask/tests/support/qa_m0_01_r193.rs`
- `xtask/tests/support/qa_m0_01_r194.rs`
