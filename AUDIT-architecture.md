# Architecture audit

Started 2026-12-02T23:45Z. Read-only on the code. Based on commit `329c4a4` (main). Measured on 4 cores, 15 GB, the pinned
nightly, debug info off (`CARGO_PROFILE_DEV_DEBUG=0`, `CARGO_PROFILE_TEST_DEBUG=0`), a cold target directory for the first
build, and `touch` (modification time only, no content change) for the rebuild timings. Nothing was run on the GPU or the Mac.

"Measured" means I ran it. "Counted" means a grep or script over the tree. "Not measured" means an estimate, said so.

## Summary: the ten changes worth discussing, best first

1. **Cut the `validation` dev-dependency cycle with a small `testkit` crate** (finding 1, M). 226 of the 228 kernel test
   files depend on `validation`, which pulls in engine, render, wgpu and naga. 118 of them use only the control macro and
   the property helper (about 1,000 lines). A leaf crate removes the cycle, the 350-line compile check that polices it, and
   the rebuild of the engine and `validation` before any kernel test links.
2. **Fewer test binaries: one per crate, or a few by topic** (finding 2, M). The workspace has 877 test binaries (kernel
   225, engine 177, validation 159, xtask 140, render 112, gui 52, prin 11, ledger 1). Measured: a one-line kernel change
   rebuilds 226 kernel test binaries, which is 168 of the 175 CPU-seconds and the bulk of a 49 s wall-clock rebuild.
   `ledger` already does this (84 modules, one binary, 11.5 s to compile) and has a test that catches an orphaned file.
3. **Replace about 25,000 lines of CI-text tests with a small policy test** (finding 3, M). `xtask/tests` is 70,000 lines.
   33 files (31,000 lines) read the 5,700 lines of workflows and shell scripts they guard. This is the owner's security
   territory: the proposal keeps every rule and every control arm, and changes only how much text pins them.
4. **Delete the kernel's build-dependency on `ledger`** (finding 4, S). `kernel/build.rs` only declares a lint cfg and does
   `use ledger as _`. The edge makes a ledger change rebuild the kernel (5.4 s measured). A `[lints.rust]` table replaces
   the file.
5. **`MockEngine` re-implements `StateStore`'s edit, undo and redo, and production code reads the mock** (finding 5, S).
   About 80 lines of copy, and `real/mod.rs`, two windows and the web entry import `mock::`.
6. **Four copies of "open a GPU on `PRIN_GPU_BACKEND`"** (finding 6, S). `gui`, `validation` and two places in `xtask`. One
   copy already carries a comment saying a test keeps it in step with another.
7. **Two copies of the JCS number and string writer** (finding 7, S): `engine/contract/canonical.rs` and
   `render/print/graph.rs`.
8. **`xtask` builds egui, wgpu and naga for every `cargo xtask` call** (finding 8, M). Measured cold: 49 s wall, 170 CPU-s,
   239 compile units, of which `xtask` itself is 6.6 s. Only `golden`, `screenshot` and `compass_golden` need them.
9. **115 fault-injection sites inside library source, some changing function signatures** (finding 9, M). The `controls`
   feature makes `kernel`, `engine` and `render` different crates.
10. **Duplicated test helpers: `fn root()` in 129 places, `fn bits` in 103, 200 `#[path]` includes of support files,
    their own random-number generators in 48 files** (finding 10, S to M). Goes with findings 1 and 2.

Not recommended, and why, is at the end. Nothing here proposes dropping a feature.

## Shape of the repository (counted)

| crate | non-test lines | test lines | test : source |
|---|---:|---:|---:|
| kernel | 47,800 | 180,100 | 3.8 |
| engine | 40,000 | 110,300 | 2.8 |
| gui | 36,400 | 104,000 | 2.9 |
| render | 23,300 | 75,500 | 3.2 |
| validation | 49,800 | 66,000 | 1.3 (its source is itself test harness) |
| xtask | 16,500 | 70,100 | 4.3 |
| ledger | 16,100 | 41,200 | 2.6 |
| prin | 1,600 | 5,600 | 3.5 |

74% of the 884,000 Rust lines are tests (anything under a `tests/` directory, a `tests.rs`, or named `qa_*`). The 459 `qa_*`
files alone are 247,000 lines. Test cost is where almost all the build time and most of the reading cost sit, so most
findings are about test shape.

Dependency graph (from `cargo metadata`): `kernel` → (build) `ledger`; `engine` → `kernel`, `ledger`, `render`; `render` →
`ledger`; `gui` → `engine`; `prin` → `engine`; `validation` → `engine`, `kernel`, `ledger`, `render`; `xtask` → `ledger`.
Every one of `kernel`, `ledger`, `render`, `engine`, `prin` and `xtask` has `validation` as a dev-dependency.

---

## Findings, ranked by benefit over risk

### 1. A `testkit` leaf crate to cut the `validation` dev-dependency cycle — size M

**What.** `validation` depends on `kernel`, `engine`, `render` and `ledger`, and all of them dev-depend on `validation`
(`crates/kernel/Cargo.toml:30`, `engine/Cargo.toml:39`, `render/Cargo.toml:53`, `ledger/Cargo.toml:20`, `prin/Cargo.toml:15`,
`xtask/Cargo.toml:45`). Counted: 226 of the 228 files in `crates/kernel/tests` import `validation`. Of those, 225 use
`negative_control!` (`validation/src/control.rs:85`), 47 use `prop` (`validation/src/prop.rs`), and **118 use nothing else**
(control, prop, `paths`). The other 108 use ledger constants that `validation` only re-exports (`validation/src/lib.rs:57-140`,
for example `GAMMA_K`, `K_MAX`, `EUCLID_*`, `BURRAU_*`) or kernel-level reference modules (`decode_f32_eps`, `roundtrip`,
`drift`, `gauge`, `measure`, `chazy`). About 24 files use modules that need the engine or wgpu (`gpu`, `chart_class`,
`decode_preset`, `ground_truth`, `synthetic`).

**Evidence of cost.**
- The cycle forces a policing rule: `xtask/src/deps.rs:7-14` and `compile_check` (`deps.rs:515`, about 350 lines with
  `check_copy`, `copy_workspace`, `strip_manifest`) copy the workspace and compile `kernel` and `ledger` six ways (three
  feature sets, two profiles) to prove no unit test uses `validation`, because a dev-dependency cycle gives unit tests two
  copies of the crate. `xtask/tests/deps.rs` is another 1,407 lines.
- Measured: the first kernel test build compiled `validation` (18.0 s), `engine` (11.1 s), `render` (7.5 s), `naga`, `wgpu-core`
  and `dashu-int` (9.9 s, for a reference that kernel tests never use) before the first test could link. 466 CPU-seconds in
  all, 2m18s wall.

**Proposal.**
1. New leaf crate `testkit` with no workspace dependencies: `control.rs` (99 lines), `prop.rs` (224), `paths.rs` (53), and
   `spawn.rs` (645) with the scratch-directory helper. `validation` re-exports it so nothing else moves at first.
2. Point the 118 kernel files (and the equivalent files in `ledger`, `render`, `prin`, `xtask`) at `testkit`. The 108 others
   take their constants from `ledger::constants` directly. Delete the re-export block in `validation/src/lib.rs`.
3. Move the kernel-only reference modules out of `validation` into a second leaf, or move the 24 engine-bound kernel test
   files into `validation/tests` (it already hosts `chazy.rs`, `arctan.rs`, `brutus.rs`). Several of those modules chain
   through `crate::gate` and `crate::gpu` (for example `decode_f32_eps` → `gpu`), so the 22,300 lines I counted as free of
   engine and wgpu are an upper bound. This is the hard step; steps 1 and 2 do not need it.
4. Once no kernel or ledger unit test can reach `validation`, delete `compile_check` and its tests.

**Benefit.** Kernel and ledger test builds stop waiting on engine, render, wgpu, naga and dashu: about 50 s of CPU on a cold
build and a shorter critical path on every rebuild. About 350 lines of `deps.rs` and a share of its 1,407 test lines go. One
fewer special rule in the allowed-edge table. Fewer concepts: "`validation` is a gate runner" instead of "`validation` is also
the test library".

**Risk.** Low for steps 1 and 2 (import paths only). Step 3 touches how the heavy files link. **No-regression test:** `cargo
nextest list` and `cargo xtask controls --list` for the package give the same test names and the same control pairs before and
after; the existing `cargo xtask deps` run is the check on the edge table.

### 2. Fewer test binaries — size M

**What.** Counted from `cargo metadata`: **877 test binaries**: kernel 225, engine 177, validation 159, xtask 140, render 112,
gui 52, prin 11, ledger 1. Each is a separate link of its crate plus every dependency.

**Evidence (measured).**
- After `touch crates/kernel/src/real.rs` (no content change, so a lower bound; a real edit also recompiles the library, engine
  and validation), `cargo test -p kernel --no-run` took **49 s wall, 175 CPU-s**. The 226 kernel test targets account for
  **168 of those 175 CPU-s**. The median kernel test target takes 1.2 s; the largest 4.4 s. Each executable is about 8 MB
  without debug info. The `target` directory after building them was 1.9 GB.
- The in-repo counterexample: `crates/ledger/Cargo.toml:9` sets `autotests = false` and `[[test]] name = "all"` runs
  `tests/all/main.rs`, 84 modules and 41,000 test lines. Measured: that single binary compiled in 11.5 s. `tests/all/layout.rs`
  fails on any file under `tests/` that no module reaches, so an orphaned file cannot silently stop running.
- CI shards take "23 to 60 minutes" each (comment at `.github/workflows/ci.yml:84`), three shards, plus a GPU job.

**Proposal.** Apply the ledger pattern to every crate, grouped by topic, not necessarily one binary per crate (a binary per
subject keeps incremental builds small and keeps GPU tests apart from CPU tests, which `.github/scripts/gpu_touch.sh` and
`.config/nextest.toml` already separate). For kernel, something like: charts, decode and encode, integrators and
regularisation, payload and words, events and detection, GPU, lints. In the same pass, rename the 99 `qa_TASK-*` kernel files
(459 workspace-wide) into the topic modules they belong to. Topic is easy to see: the energy-axes subject is covered by
ten `qa_TASK-M2-37*` files (5,500 lines, 63 tests), `energy_axes.rs` (3,572 lines, 58 tests), `energy_named.rs` and
`energy_norm.rs`: 13 binaries for one subject, each re-declaring `fn of`, `fn slice`, `fn masses`. I did not diff their
assertions; the first step is to list test names per subject and see which ones assert the same property.

**Benefit.** The relink floor of a kernel change drops from about 226 links to a handful. Estimate, not measured: ledger's one
binary is 11.5 s for 41,000 lines, so kernel's 180,000 lines of tests would be roughly one to two minutes of CPU spread over a
few binaries, against 168 CPU-s per change today; the saving grows with core count and is largest for the common case of an
edit that touches the kernel library. Fewer files to read, and the `qa_*` naming goes with the old process.

**Risk.** Medium, and entirely mechanical:
- `.config/nextest.toml` names binaries in 174 `binary_id(...)` filter lines, for example `kernel::branch_read` (line 123) and
  `validation::cross_backend` (line 121). They must follow the move or nextest refuses the config.
- `xtask/src/controls.rs` pairs a test with its control by the last path segment (`control_of`, line 108; `pairs`, line 395) over
  the listing of every target together, and refuses a shared name. Merging binaries therefore adds no new name clash: the
  listing was already one namespace. Module paths change, but the pairing ignores everything before the last segment.
- Tests that rely on a process of their own (environment variables, global state, a `static`, `#![forbid]` or `#![allow]`
  attributes at the top of a file, `#[path]` support inclusions) need a check per file. nextest runs each test in its own
  process, so statics are not shared in practice.
**No-regression test:** before and after, `cargo nextest list --message-format json` gives the same multiset of test names
(strip the module prefix), and `cargo xtask controls --list` gives the same pairs. Ledger's `layout.rs` is the template for the
orphan check.

### 3. A small policy test in place of 31,000 lines that read CI text — size M (the owner's call)

**What.** `xtask/tests` is 70,100 lines (140 test binaries). 33 files of it (31,300 lines) read `.github/workflows`,
`.github/scripts` or `scripts/`, which together are 5,700 lines. The biggest: `wsl.rs` 5,183, `wsl_mask.rs` 3,747, `jobq.rs` 3,616,
`ci_win_retry.rs` 1,923, `qa_win_wsl_cache.rs` 1,919, `ci_win_no_wsl.rs` 1,383, `qa_wsl_proofs_scripts.rs` 1,288. The header of
`wsl.rs` shows the style: it asserts what the scripts and the workflow say, line by line, for jobs that run only on the owner's PC.
These tests cannot run the scripts (no PowerShell or WSL on Linux), so they pin text.

**Proposal.** CLAUDE.md names the rules that matter (push to main, schedule and dispatch only; the repository and actor guard;
`contents: read`; no secrets; SHA-pinned actions; no Docker). Write them once as a check that walks every workflow and script
(about 400 lines, with `yaml-rust2`, already a dev-dependency) and keep one control arm per rule (a doctored workflow that
breaks it). Delete the per-script transcriptions. Keep `jobq.rs` behaviour tests, which test code in `xtask/src/jobq.rs`, not text.

**Benefit.** Up to roughly 25,000 lines, fewer test binaries (finding 2), and a policy that a new workflow cannot sidestep by
being unlisted. **Risk.** I did not read all 33 files; some assert more than the six rules (for example the exact hashes and the
distro's boot configuration). The owner's rules say the Windows runner's security rules are not mine to loosen, so this is a
proposal to discuss, not a change to make quietly. **No-regression test:** the new check must fail on a copy of each workflow
with each rule broken, and on the current tree must pass; keep the old tests for one cycle and diff which of their assertions
the new check does not cover.

### 4. Delete the kernel's build-dependency on `ledger` — size S

`crates/kernel/Cargo.toml:24-25` has `[build-dependencies] ledger`. `crates/kernel/build.rs` is 12 lines: it prints a check-cfg
line for `target_arch = "spirv"` and does `use ledger as _` (the doc comment says "A stub: it generates nothing yet"). No kernel
source uses `ledger::` (counted; the committed `src/generated/*.rs` only mention it in comments). The edge means any ledger
change rebuilds the kernel library (measured: `kernel` 5.4 s in the rebuild after touching `ledger/src/lib.rs`) and makes the
SPIR-V build cache key depend on ledger source.

**Proposal.** Replace `build.rs` with `[lints.rust] unexpected_cfgs = { level = "warn", check-cfg = ['cfg(target_arch, values("spirv"))'] }`
in the kernel's `Cargo.toml`, delete the build script and the dependency. The generated files keep being written by
`cargo xtask codegen`. **Benefit:** one fewer file, one fewer edge, no kernel rebuild on ledger edits. **Risk:** low; I did not
build the SPIR-V target (not allowed here), so confirm with `cargo xtask build-kernel` on the Mac and that `kernel_cache::INPUTS`
and `gpu_touch.sh` still list the right paths. **Test:** `cargo check -p kernel` shows no `unexpected_cfgs` warning, and the
kernel's source hash in `kernel_cache` is unchanged.

### 5. The mock engine copies the real store, and production code reads the mock — size S

**Copy.** `crates/gui/src/mock/mod.rs:424-504` implements `EngineInterface` for `MockEngine`. `apply`, `log_lines`, `set_field`,
`set_field_under`, `end_key`, `undo` and `redo` are line for line the same as `engine/src/contract/store.rs:53-73` and `311-365`
(`StateStore`). The only differences are what `snapshot` returns (the mock fills in a fake legend, a fake sample and a frame
summary; the store returns empty ones). The shared `write` function is already extracted, which shows the intent.
**Proposal:** `MockEngine` holds a `StateStore` and wraps `snapshot` only, overlaying the fake legend, sample and precision.
About 70 lines go and the two cannot drift. **Test:** the conformance tests (`engine/src/contract/tests/conformance.rs`,
`gui/src/tests/conformance.rs`) run unchanged against both.

**Direction.** The mock is meant to sit below the real side, yet `gui/src/real/mod.rs:31` (`crate::mock::state`), `:398` and `:412`
(`crate::mock::canvas::open`, `default_background`), `gui/src/windows/profiler.rs:541` and `gui/src/windows/inspector.rs:479`
(`mock::profile::SUBSTEPS_PER_PIXEL`, `mock::sample::hash`) import it, and `web.rs:21-22` and `capture.rs:331-384` ship it.
**Proposal:** move the shared pieces (`state`, `canvas::open`, `default_background`, the substep constants) to a neutral module
(`gui::device`, `gui::defaults`); leave the mock as a test stand-in. The inspector line is a mock hash used as a displayed value
in a real window; worth checking whether that is a placeholder that should say so.

**Not proposed:** removing the mock. 53 GUI test files (38,600 lines) run on it and the real side has no legend, sample, hover or
profile yet.

### 6. Four implementations of "open a GPU device on `PRIN_GPU_BACKEND`" — size S

`gui/src/mock/canvas.rs:44` (`backend_in`) and `:72`, `validation/src/gpu.rs:93` (`backend_from`) and `:139`,
`xtask/src/golden.rs:759` (`backend_from`) and `:841`, `xtask/src/screenshot.rs:744`. Each maps `"metal"`, `"vulkan"`, `"dx12"`
(behind a feature) and the platform default to `wgpu::Backends`, with its own error text. The xtask copy says in its comment that
it is "the same rule as `validation::gpu::backend_choice`, which xtask may not depend on", kept equal by a test.

**Proposal.** A tiny crate (or a module in `testkit`) with the parse and the adapter request; `gui`, `validation` and `xtask` use
it. The allowed-edge table is what forced the copies, so it needs one new edge. **Benefit:** about 250 lines, one error message,
one place for the `dx12` flag (26 `dx12` cfg sites across four crates). **Risk:** low. **Test:** the existing backend-selection
tests, run against the one copy; the xtask test that compares two copies disappears.

### 7. Two JCS writers — size S

`engine/src/contract/canonical.rs:94` (`format_f64`) and `:151` (`quote`) against `render/src/print/graph.rs:616` (`number`) and
`:590` (`quote`): a 40-line number formatter and a string escaper, each with its own error type. The `render` crate cannot use
the engine's (the dependency points the other way), and its `Cargo.toml` comment says its numbers are written "as engine's
canonical writer's are". Both depend on `ryu`. **Proposal:** one writer in `ledger` (a root, no workspace dependency), which
engine and render already use. **Benefit:** about 100 lines and `ryu` leaves two manifests. **Test:** the existing
canonical-form tests in both places, plus one shared table of numbers and strings that both old and new writers must match
byte for byte before the old copy is deleted.

### 8. `xtask` carries the whole graphics stack — size M

`xtask/Cargo.toml` depends on `egui`, `egui-wgpu`, `wgpu`, `naga`, `png`, `pollster` and `cargo-gpu-install`. The `cargo xtask`
alias (`.cargo/config.toml`) builds all of that for every subcommand, including `deps`, `lint` and `codegen`. Only
`screenshot.rs` uses egui; `golden.rs`, `compass_golden.rs` and `screenshot.rs` use wgpu. Measured on a fresh target directory:
`cargo build -p xtask` is 49 s wall, 170 CPU-s, 239 compile units; `xtask` itself is 6.6 s, and naga, ash, wgpu-core, vello_cpu,
read-fonts, egui and skrifa are the next ten largest. Warm caches hide this on a developer machine; it is the cold cost of every
fresh CI job.

**Proposal.** Keep `xtask` as the runner (lints, deps, codegen, ci, controls, jobq) and move the three renderers behind a bin
in `validation` or a second crate that `xtask` shells out to (it already spawns `cargo` for most things). **Risk:** medium: the
golden and screenshot paths are the CI proof that real pixels still match. **Test:** `cargo xtask golden --all` and
`cargo xtask screenshot` produce byte-identical outputs to the committed baselines.

### 9. Fault injection inside library source — size M

Counted: 115 `#[cfg(feature = "controls")]` sites in non-test source (engine 63, render 25, kernel 13, validation 12, prin 2). Most
add an enum variant or a branch (`engine/src/ftle.rs`, `ChartTangent`), but some change a function signature
(`kernel/src/chart/lock_solve.rs:465`, `#[cfg(feature = "controls")] unscaled: bool`; `chart/warp.rs:35,46,127`). A crate built
with the feature is a different crate, so the workspace is compiled twice (CI's `cargo check -p engine --lib --features
kernel/controls`, the controls shards). 1,560 other `controls` cfg sites are in tests and are fine.

**Proposal.** Where a control needs the library to misbehave, pass the fault in as a value (a small `Faults` struct or a closure
the test supplies) so the library has one shape. Do this opportunistically, a module at a time, not as a sweep. **Risk:** each
change touches numerics-adjacent code; the pitfalls say a control must still fire. **Test:** the control for each hook still
fails when the property is broken (`cargo xtask controls --package <crate>`).

### 10. Duplicated test helpers — size S to M

Counted across test files: `fn root()` 129 times, `fn bits` 103, `fn scratch` in 46 files, a hand-written random-number generator
in 48 files, 200 `#[path = "...support/..."]` inclusions, of which `validation/tests/support/scratch.rs` is pulled into 41
binaries from other crates through paths such as `../../crates/validation/tests/support/scratch.rs`. 105 `#[allow(dead_code)]`
lines exist mostly because each binary compiles a support file and uses a part of it. **Proposal:** these go in `testkit`
(finding 1) with `workspace_root()`, `scratch_dir()`, `Xorshift`, `f64_bits`. **Benefit:** several thousand lines, no dead-code
allowances for support files. **Test:** each file's tests still pass; a control that breaks the shared helper fails every user.

### 11. A test module inside the GUI library — size M

`gui/src/lib.rs:36-140` declares 105 test modules (63,000 lines) inside the library crate, beside 52 integration binaries
(41,000 lines). Any edit to a GUI source file recompiles the 63,000 lines of `#[cfg(test)]` code and relinks eframe once for the
library tests and once per integration binary. Not measured (a GUI test build is large; I did not run one). 103 of the 105
modules use `crate::` or `super::` internals, so moving them into `tests/all` needs a few `pub(crate)` items (such as
`RealSide::set_compiler`) exposed behind a test-support feature. Treat as finding 2 for the GUI; lower priority because the
internals access makes it harder.

### 12. Bound-bundle traits in the kernel — size M, low priority

`kernel/src/occupant/mod.rs:46` `StepReal`, `driver/advance.rs:134` `AdvanceReal`, `driver/wrapper.rs:133` `WrapperReal`,
`driver/shape.rs:48` `ReadoutReal`, `detect/escape.rs:94` `EscapeReal`, `chazy.rs:40` `ChazyReal`, `regularisation/az.rs:63`
`AzReal`, `generated/links.rs:68` `LinkReal`, `payload/generated.rs:110` `PayloadReal`. Each is a bundle of bounds with a blanket
`impl<R: ...> X for R {}` (for example `advance.rs:136`), so they are not one-implementer traits; they name "f32 or f64 as this
module needs it". Use counts: `LinkReal` 570, `PayloadReal` 278, `AzReal` 135, `WrapperReal` 66, `StepReal` 62, `AdvanceReal` 46.
Each layer adds a name; a function that needs three of them spells out four. A single `Real` with the union of the bounds would
remove the ladder, at the cost of every f32/f64 impl being checked against the union. I would not do it without a rust-gpu
build on the Mac to show the SPIR-V is unchanged. **Test:** `cargo xtask build-kernel` produces byte-identical WGSL.

### 13. `render/build.rs` compiles library modules a second time — size S

`render/build.rs:25-37` pulls `print/graph.rs`, `lex.rs`, `print/ports.rs`, `print/registry.rs` and `registry/scan.rs` in by
`#[path]` so the build runs the library's own registry check, under `#[allow(dead_code)]`, and writes the checked files as
tables. That doubles compilation of those modules and adds `serde_json`, `ryu`, `unicode-ident` as build-dependencies.
**Proposal:** make the check a test (and an `xtask` step) over the same files and embed the data with `include_str!` or a small
`const` list. The Print graph is planned work with a consumer to come (the plan's print milestone), so the module stays; it has
no user outside `render` yet (counted).

### 14. Unwired engine modules — informational

Counted: 14 engine modules have no non-test user in `engine`, `gui` or `prin`: `computed_axes` (1,192 lines), `flat_grid` (562),
`time_coordinate` (495), `points_of_interest` (324), `embed_payload` (290), `fixtures` (274), `statistic` (199), `export` (181),
`variants` (163), `ftle` (121), `bringup` (111), `backwards_table_extended` (107), `forward_table` (94), `structural` (95): about
4,200 lines. The plan wires several of them (for example `computed_axes` is the plan's item for computed axes on the figure).
No action; listed so the owner can see what is compiled but not yet reachable from the app, and check that each has a plan item.

### 15. CI shape — worth measuring, not asserted

`.github/workflows/ci.yml:80-123` runs `cargo nextest run --workspace` in three shards, and `:156` runs `-p xtask -p validation`
again after merge; the GPU shards (`:296`) run `-p validation -p xtask -p engine`. Some of this is deliberate (different features,
GPU on or off), but I did not diff the sets of tests each job runs. A one-off `nextest list` per job and a set difference would
show whether any test runs more than once. Finding 2 shortens every one of these.

---

## What I looked at and do not recommend changing

- **Three "registries"** (`render/src/registry.rs` for the fragment occupants, `render/src/print/registry.rs` for the Print graph's
  nodes, `engine/src/chart_authoring/registry.rs` for chart primitives): different things with different entry shapes. Not
  duplicates.
- **One lexer:** `render/src/lex.rs` is the only WGSL tokeniser; `assemble.rs:1886` `lex` is a wrapper that refuses an unclosed
  comment. `xtask/src/lint_wgsl.rs` uses naga's parser, not its own.
- **`validation`'s `heggie.rs`, `az.rs`, `logh.rs`, `chazy.rs`, `reference/`**: gates and independent references written
  from the contract on purpose, so a fault in the kernel cannot hide in a shared copy. Keep them separate.
- **The three `bringup` modules** (kernel writer, engine dispatch, validation checker) are a writer, a runner and an
  independent check.
- **Engine layering.** `engine/src/contract` imports nothing else from the engine outside its tests; path, chart_authoring,
  lock and others import it. A module-level strongly-connected-component search over `crate::` paths shows a 15-module tangle in
  the engine, but it comes from `#[cfg(test)]` modules importing their siblings, so it is not a layering fault. The engine, kernel and
  GUI have no inverted edges that I could find by grep; I did not use `cargo modules`, which is not installed.
- **The `mock` and `dx12` features**: `mock` only chooses the default front end; `dx12` is 26 `cfg` sites across four crates (finding 6 folds most of them into one). Small.
- **Generated code:** `kernel/src/generated/*` and `payload/generated.rs` are written by `cargo xtask codegen` from the ledger and
  committed because the SPIR-V build cannot run the ledger. Reasonable as is.
- **The `*Real` traits as "one-implementer traits"**: they are bound bundles (finding 12).
- **Ids in comments** (11,700 lines name an old requirement or task): hygiene, not architecture.

## Order I would do them in

1. Finding 4 and finding 5 (a day, nearly risk-free, no test shape change).
2. Findings 6 and 7 (a day).
3. Finding 1 steps 1 and 2, then finding 10, then finding 2 crate by crate, starting with `kernel` (the measurement above is for
   kernel) and checking the numbers again after each.
4. Findings 3 and 8 once the owner has said yes to touching CI-facing tests and the xtask split.
5. Findings 9, 11, 12 and 13 as the code they sit in is next touched.
