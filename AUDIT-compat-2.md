# Audit: backwards compatibility still on main (second pass)

Started 2026-12-03T14:16:29Z. Read-only: no source file changed, no PR opened. Measured on the tree at `eacd8a4`
(main with the kernel/ledger removal merged), after reading the full diffs of the open removals (#211, #213, #223,
#224) and the file lists of #214, #215 and #216.

## Summary

1. Eight findings remain after the open removals: four are old-format or old-behaviour code that nothing needs,
   four are owner's calls (old-app source, old data sets, a pre-pin maths path, shader grammar versions).
2. Biggest: the kernel still carries the "largest-norm" seed rule as a named legacy option next to the one in force
   (the expansion). Production never selects it (call-site count below); about 3 000 lines of tests pin it. Size L.
3. The saved camera-path record still accepts two forms (no version key, and `"version": 2`); #213 removed the
   conversion but kept both readings. One form is enough. Size S.
4. Every gate and the golden-baseline check read `docs/history/*` at run time, so deleting that folder breaks all
   59 gates and `cargo xtask golden`. Size M, and it must land before the folder goes.
5. `docs/reference/prin-rs/` is the old app's source (42 files). Three validation checks run or cite it, and one
   fixture set was recorded from it. This is the owner's call. Size L.
6. The "legacy t = 30" escape set is a comparison against the old classifier, with its own fixtures, gate arm and
   docs. Size M. Owner's call (it is a measurement, not a loader).
7. The libm-pin measurement keeps the pre-pin maths path alive behind two kernel features. Size M. Owner's call.
8. The shader grammar accepts versions 1 to 3 (and refuses later ones). With no old shaders to read, one grammar
   would do. Size M-L. Owner's call.
9. Smaller: one check that pins the previous schema hash (S), stale "old/legacy" wording in comments and docs.
10. Not run: `cargo udeps` / `machete` (not installed here), so dead-code findings are by call-site count only.
    Task-file text is in a state that #214 is rewriting; lines listed below are against main and may already move.

## What the open removals already cover (not repeated)

#210 kernel/ledger compat (merged). #211: embedded-record prototype layout, version tolerance. #213: stain
field-source defaults, path-record conversion, old tilt-map default, saved-file stage tests. #223: retired beta
links, their conversion, `decode/retired.rs`, the mirror-step baselines. #224: test-control switches in shipped
code, including the `MirrorTie` class, `MIRRORED` and the `probe` module in `stain/saved.rs`. #214 task files,
#215 process tooling (`lint_vocab`, plan-id tests, `progress` grid inputs), #216 `docs/incoming`.

Checked and kept, so nobody re-reports it: the by-name stain forms (`builtin`, `field`, `custom`) are written by
the shipped presets (`crates/render/presets/*`, 15 `builtin`, 3 `field`, 18 `custom` uses), so they are a live
format, not an old one; only the comment wording at `crates/engine/src/contract/stain/saved.rs:24` and `:77` still
says "old" (fold into PR 8). Profiler schema "v1" (`crates/engine/src/contract/profile.rs:31-39`) accepts exactly
one value. The share-link and your-stains "version 1" (`crates/gui/src/windows/export.rs:111`,
`crates/gui/src/stain/your_stains.rs:18,109`) accept exactly one value. `ledger::version` is a content hash.

## Findings

### F1. The largest-norm seed rule, kept as "the named legacy option" (kernel) — L

Evidence. The seed in force is the expansion `w = r/√I`. The older rule is still built alongside it:
- `crates/kernel/src/decode/invariant.rs`: `Seed` (338, four legacy seeds beside `Expansion`), `Seeding::LargestNorm`
  (365-370), `choose` (518), `decoded_seed` (532), `alpha_sign` (539), `construct` (773), `construct_seeded` (788),
  `construct_by_norms` (812), `construct_with`'s legacy arm (754), `seed_word` codes 0-3 (835), module notes at
  28-47 and 114.
- `crates/kernel/src/encode/by_kind.rs:929-938` `SeedRule::{Decoded, ByNorms}`; matched at 1011-1012. The only
  production use is `SeedRule::Expansion` (1078).
- `crates/kernel/src/chart/invariant.rs:518,569-580,641-647` (`Seeding` arm, `decode_seeded`),
  `crates/kernel/src/chart/burrau.rs:109-130,206-210,546-563` (`seed`, `seed_input`, `seed_of_sum`,
  `decode_lz_seeded`).
- `crates/kernel/src/stage/branch_read.rs:13,149-153,350-361`: slots "never present, no production decode takes
  it".

Who calls it. Search for `Seeding::`, `SeedRule::`, `construct_by_norms`, `construct_seeded` outside `#[cfg(test)]`
and `tests/`: every non-test hit is `Seeding::Expansion`, `SeedRule::Expansion` or `Seed::Expansion`. Test users:
`crates/kernel/tests/seed.rs` (1 586 lines, 61 hits), `qa_TASK-M2-93.rs` (1 010), `qa_TASK-M2-93_zero.rs`,
`qa_TASK-M2-10.rs:622`, `qa_TASK-M2-17.rs:617`, `invariant_construction.rs`, `branch_read.rs`, `burrau_acute.rs:28`;
engine `nav.rs:914,1090`, `invariant_gpu.rs:646`, `qa_TASK-M2-93_first_slice.rs:12,198-199`, `first_slice.rs`.

Delete. The legacy seeds, `Seeding` (keep a plain call to `construct_expansion`), `SeedRule::{Decoded,ByNorms}`,
`choose`, `decoded_seed`, `construct`, `construct_seeded`, `construct_by_norms`, the legacy slots in `branch_read`,
the Burrau `seed` family, and the notes that describe them. Replace with nothing: the expansion is the only path.
`seed_word` must keep its numeric values for the expansion (payload words are generated and hashed), so do not
renumber: check `Seed::Expansion => 5` against the payload schema hash before and after.

Tests that change. Merge `seed.rs` and the two `qa_TASK-M2-93*` files into one behaviour-named test of the
expansion (seam is gone at `z_α = 0`, Lagrange point, conversion), keeping every control arm; drop the
"expansion vs legacy" comparisons (`seed.rs:1464-1465,1499`, `qa_TASK-M2-93.rs:884-903`). Rewrite the oracle uses in
`nav.rs` and `invariant_gpu.rs` to `construct_expansion`.

Risk. Medium: the decode is shared with the GPU. Removing unselected legacy arms should not change SPIR-V output,
but code that is translated to WGSL changes, so `kernel-wgsl` goes red until the Mac re-emits it. Shown by: the
payload schema hash and `cargo xtask golden` unchanged; `cargo nextest run -p kernel -p engine` green; the
figure-eight and Burrau anchors untouched. Split into two PRs if review size matters: (a) kernel src, (b) tests.

### F2. Path record: two accepted versions (engine) — S

Evidence. `crates/engine/src/path/record.rs:184-191` `Version::{One, Two}`; `:212` `version: Option<u32>`; `:248`
writes the key only when a view carries a lock record; `:317-360` `parse` accepts "no key" (One) and `2`
(Two), refuses anything else, and cross-checks the two (`:353`, `:358`). #213 removed `read_converted` but left
the two-form reading. Only `crates/engine/tests/path_lock.rs:1716-1730` reads `version()` outside the file.

Delete. `Version`, the `version` key, `FrameRecord::version`, and the two cross-checks. A locked view carries its
lock record or the record is refused with one message.

Tests. `path_lock.rs:1700-1735` (the old-versus-new comparison) goes; add one control that a locked view without
its record is refused. Risk: low. Shows no regression: `cargo nextest run -p engine path_lock record`.

### F3. Gates and golden checks read `docs/history` at run time (validation, xtask, ledger) — M

Evidence.
- `crates/validation/src/gate/mod.rs:20,323-366,381,414,440-470,547-550`: `spec()` reads
  `docs/history/requirements.yaml`, and `check_requirement` refuses a threshold whose requirement id is missing or
  "retired" there. Every `fixtures/gates/*/gate.json` (59 folders) names such an id (`"requirement"`, `"ruling"`).
- `xtask/src/golden.rs:658-665,730,1569,1602`: `check_baseline` reads `docs/history/decisions.md` and refuses a
  baseline row with no recorded decision. `fixtures/golden/BASELINES.md` rows are also meant to name a PR now.
- `crates/ledger/src/constants.rs`: 14 citations of the form `file: "docs/history/decisions.md"`, read by
  `crates/ledger/tests/all/constants.rs` (3 refs) and several ledger `qa_*` tests.
- 25 further test files open `docs/history/*` (list: `rg -l 'docs/history' crates xtask`).

Delete / replace. `check_requirement` and `find_requirement`; the `requirement`/`ruling` fields in the 59
`gate.json` files (keep `value`, `status`, and the measurement's own source line); the decisions lookup in
`check_baseline` (a row names the PR that made it, which is already the rule). Constants citations point to the
spec file that states the value, or to the measurement fixture.

Tests. `crates/validation/tests/gate_report.rs`, `qa_TASK-M0-05.rs`, and the 12 gate tests that read the history
(`decode_sanity_gate.rs`, `eps_phys_gate.rs`, `cross_backend.rs` and others) lose the history read; `xtask/tests/
golden.rs`, `qa_TASK-M0-06*.rs`, `qa_TASK-M2-87.rs`, `qa_fix_audit_20_23.rs` change likewise. Keep one control:
a threshold with no source line is refused; a baseline row naming no PR is refused.
Risk. Medium (touches every gate). Shows no regression: `cargo xtask gate --list` and each gate's own test; the
lint-constants check unchanged. This must land before `docs/history` is deleted. Split: (a) validation gates,
(b) xtask golden, (c) ledger citations.

### F4. The old app's source tree and what runs it — L (owner's call)

Evidence. `docs/reference/prin-rs/` (42 files, 688 KB: `src/`, `reference/*.py`, `tools/xcheck`, `examples/`,
`tests/`, `FINDINGS.md`). Run or read by:
- `crates/validation/src/change10.rs:430` runs `docs/reference/prin-rs/tools/xcheck/dump_ref.py` on every
  `change10-rerun`; `crates/validation/src/bodyplane.rs:5` and `crates/validation/xcheck/bodyplane_ref.py:62`
  record from `reference/`.
- Transcription notes in `crates/kernel/src/regularisation/logh.rs:4`, `crates/kernel/src/chart/body_plane.rs:20`,
  `crates/validation/src/escape_checks/{rebind,gate,mod}.rs`, `fixtures/{case_matrix,slices,moving_pulse}.toml`,
  `fixtures/README.md:3,38-39`, `fixtures/golden/bodyplane/reference.tsv:1`.
- `xtask/tests/lint_vocab.rs:242` (goes with #215).

Delete. The folder, after (1) freezing the six `change10` reference cases into a fixture (or deleting that gate),
(2) rewording the transcription notes to say where the number comes from without the path, (3) dropping the
`bodyplane_ref.py` regeneration script (the recorded `reference.tsv` stays as a measurement against outside
numbers). The comparisons are measurements, so none blocks a merge.
Tests. `change10`, `bodyplane` and `escape_checks` tests that shell out. Risk: low for the code; the loss is the
ability to regenerate the Python reference. I would delete; list it at the checkpoint.

### F5. The "legacy t = 30" escape set (validation, fixtures, docs) — M (owner's call)

Evidence. `crates/validation/src/escape_checks/revalidation.rs:1-20,51-70,256,516` (78 hits): `legacy_truth`,
`legacy_slices`, `LEGACY_FIXTURE = fixtures/escape/legacy_t30.json`, a gate input `truth: legacy`, plus the "pre-fix
energy-and-receding rule" control arm of `escape-precision`. Two fixtures: `fixtures/escape/legacy_t30.json` and
`fixtures/gates/escape-revalidation/legacy_t30.json`, which differ (line 2). Only the first is named in code; the
second is read by `gate.json`. Test `crates/validation/tests/escape_replay.rs` (15 hits).
Text that asks to keep it (delete these lines): `plan/tasks/M3/TASK-M3-34.md:12,41,51`; `README.md:72`;
`docs/contracts/principia_canonical_spec.md:179-180`; `docs/contracts/principia_integrator_contract.md:1889`;
`docs/design/principia_dd_integrator.md:222`; `fixtures/README.md:38`.
Delete. The legacy truth, its slices, both JSON files, the `truth: legacy` input and gate arm; keep check 2's
independent ground truth and the precision gate (its control arm is a control, keep that arm only if it still
fails). Tests: `escape_replay.rs` loses the legacy rows, `revalidation` tests lose the legacy scoring. Risk: low.
Shows no regression: `cargo xtask gate escape-revalidation` and `escape-precision` on check 2.

### F6. The pre-pin maths path (kernel features, xtask, validation) — M (owner's call)

Evidence. `crates/kernel/Cargo.toml:51-52` features `measure-std-maths`, `measure-perturb-sin`; about 30 `cfg`s in
`crates/kernel/src/real.rs:43-44,286,320-447`; `xtask/src/libm_pin.rs` (193 lines), `xtask/libm_pin/` (a separate
crate with `run.mjs`), `xtask/tests/libm_pin.rs` (310), `crates/kernel/tests/qa_TASK-M2-106.rs`,
`crates/validation/src/bench.rs:162-180,306` (`FIRST_SLICE_MATHS`), `first_slice.rs`,
`crates/validation/Cargo.toml:36`, `xtask/src/main.rs:122-126`. It exists to run "the maths before the pin" next to
the pin.
Delete. Both features, their cfg arms, the xtask command and crate, and the bench arm. Keep a single test that the
pinned libm gives the recorded bits (a control: one ulp off must fail). The measurement was a one-off; the
transcendental-pin lint already stops platform maths. Risk: low-medium (kernel cfg arms; `kernel-wgsl` may go red).
Shows no regression: `kernel::transcendental_pin`, `cargo xtask lint`, kernel tests.

### F7. Shader grammar versions 1 to 3 (render, prin) — M-L (owner's call)

Evidence. `crates/render/src/assemble/declare.rs:50-52,69` ("a build reads every version up to its own"),
`assemble/grammar.rs:43,148,259` (a per-word `since` table), `assemble.rs:260,351,526-566` (version gates),
`crates/prin/src/node.rs:148`. Shipped sources: 133 `// @version 2`, 2 `@version 1`, 1 `@version 3`
(`rg '^// @version' crates --glob '*.wgsl'`); `crates/prin/tests/fixtures/node/later_grammar.wgsl` is
`@version 99`. A version field with several accepted values and a "refuse later" path exists for readers of
older or newer shader files; no such files exist.
Delete. The `@version` word, `VERSION`, the `since` table and gates, the "later grammar" refusal and its fixture;
the grammar is the current one. Replace: nothing (the two `@version 1` files and 133 `@version 2` lines lose one
line each). Tests: `crates/render/tests/node_declarations.rs`, `node_guide.rs`, prin `node.rs` tests; keep a
control that an unknown word is refused. Risk: medium (touches every shipped shader source; render keys hash with
declarations blanked, so pictures and keys should not change). Shows no regression: the golden frames and
`cargo nextest run -p render -p prin`.

### F8. A check that the previous schema hash is gone (validation) — S

`crates/validation/src/measure/delta_dep.rs:74,655-656`: `VERSION_BEFORE_DEPARTED` pins an older payload hash and
asserts the current one differs. It pins old behaviour and fails on nothing real. Delete the constant and the check
row; the "departed row is one bit" check beside it stays. Tests: `delta-dep` gate test. Risk: none.

### F9. Wording that still describes old forms — S (fold into the PR for the file's crate)

- `crates/engine/src/contract/stain/saved.rs:24-26,41,77,167,206`: "old forms", "old stains", "old per-field
  source" for forms that shipped presets still use; reword to "by-name forms".
- Kernel text for the retired notices bit 1: `crates/kernel/src/stage/encode.rs:26`, `stage/canon.rs:19`,
  `encode/report.rs:3`, `crates/engine/src/lookup.rs:221`; docs `docs/design/principia_dd_encode.md:160,182`,
  `docs/contracts/principia_inverse_encode_contract.md:351`. State "bit 1 is unused" once, drop the history.
- `crates/render/src/custom.rs:561-589` ("values under its old declaration") is the live rename carry-over of the
  editor, not a compat path: keep.
- Plan lines that keep an old path: `plan/tasks/M7/TASK-M7-85.md:13` ("old saved sources open"); legacy-seed lines
  in `plan/tasks/M2/TASK-M2-109.md:12,24,32` and `docs/contracts/principia_chart_decoder_contract.md:663`,
  `principia_inverse_encode_contract.md:275` (go with F1); `plan/tasks/M3/TASK-M3-36.md:12,39` (BodyPlane
  "reproduces the Python reference", `change10-rerun` driving `workbench/tb_az.py`; go with F4).
- `docs/design/principia_dd_generation_root.md:1115,1159-1160`, `principia_dd_decoder.md`, and
  `principia_dd_image_embedding.md` text on retired beta links and old embedded records are handled by #223 and
  #211; check them when those merge.
- `<!-- retired-terms -->` blocks in `docs/contracts/principia_{canonical_spec,caching,lowering,parity}_contract.md`
  and `docs/design/principia_{core_design,dd_integrator,memory_tiers}.md`: lists of words that must not reappear,
  read by `lint_vocab` (deleted by #215). Once #215 merges, delete the blocks.

## Proposed PRs (one crate or concern each)

| # | PR | Findings | Size | Order note |
|---|----|----------|------|------------|
| A | engine: one path-record form | F2 | S | independent |
| B | validation: drop the previous-hash check | F8 | S | independent |
| C | validation + xtask: gates and golden stop reading `docs/history` | F3 (a, b) | M | before the folder is deleted |
| D | ledger: citations stop pointing at `docs/history` | F3 (c) | S | after C |
| E | kernel: the expansion is the only seed rule (src) | F1 | L | `kernel-wgsl` may go red |
| F | kernel/engine tests: merge the seed tests into one behaviour-named file | F1 | M | with or after E |
| G | validation: remove the legacy t = 30 set | F5 | M | owner's call |
| H | the old app's source out of the tree | F4 | L | owner's call; after G |
| I | kernel + xtask + validation: the pre-pin maths path out | F6 | M | owner's call |
| J | render + prin: one shader grammar | F7 | M-L | owner's call |
| K | wording: stain by-name forms, notices bit 1, plan lines, `retired-terms` blocks | F9 | S | after #214 and #215 merge |

Calls worth a second look: F4, F5, F6, F7 remove measurements or tooling the owner may want to keep; the default is
to delete them, because none blocks a merge and the code is the source of truth.

## Method and limits

Searched `crates/`, `xtask/`, `.github/`, `scripts/`, `web/`, `formal/`, `brand/`, `plan/`, `docs/` (not
`docs/history`) for: legacy, compat, deprecat, migrat, upgrade, old/older, retired, previous, pre-`M<n>`, version
constants and comparisons, `#[deprecated]`/`allow(deprecated)` (none found), `serde(default)` (86 uses; the
remaining ones are optional-field encodings, none for an older layout), cargo features (the three listed above plus
`mock`, `dx12`, `web`, which are current), environment variables (only bless/write switches and build paths),
`allow(dead_code)` (12, all cfg-related). `cargo udeps` and `cargo machete` are not installed in this container, so
no unused-dependency or unused-pub-function sweep beyond the call-site counts quoted. Nothing was built or run.
