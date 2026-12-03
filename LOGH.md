# Is logH used? A read-only measurement

Started 2026-12-03T16:31Z, on branch `audit/logh` (the same commit as `claude/principia-logh-audit-ghyvl9`). No source file was changed and nothing was built or run: every figure below is read from the code, the fixtures or the repo's own recorded measurements.

## Answer in brief

- **No shipped picture or classification depends on logH.** The engine always marches Heggie, and the app's logH option reaches nothing that computes.
- **One gate verdict does depend on it:** `reversibility-xi` has logH's TTL mode as its only bound occupant. Because of that, logH is not "only a losing comparison arm", and the deletion proposal in step 3 stops here.
- **As a comparison arm it loses clearly** to Heggie, by two to three decades of energy error.

## 1. Where logH is used

### Non-test code (`crates/`, `xtask/`)

| Where | What | Does a shipped result depend on it? |
|---|---|---|
| `crates/kernel/src/regularisation/logh.rs` (1,396 lines) | the integrator: `LhSystem`, `LhStepper`, `LhParams`, `register`, `march`, `LogH` (seam) | only through the callers below |
| `crates/kernel/src/regularisation/mod.rs:56-62` | `Kind::LogH`, in `Kind::ALL` | no (a label) |
| `crates/kernel/src/regularisation/pairs.rs:29-82, 276-285` | `LogHMode`, `Choice::LogH`, ten recorded pair-table rows | the table is a ledger of measurements, not an input to a result (see below) |
| `crates/engine/src/embed_payload.rs:288-289` | the strings `"logh"` and `"logh_ttl"` written into the payload | no: the only builder of a payload outside tests, `crates/validation/src/embed_roundtrip.rs:134`, hard-codes `Heggie(Eq22)` |
| `crates/gui/src/windows/run.rs:98-121, 512, 775` | the "logH" entry in the regularisation selector | **no**: `draft.occupant` is only written by the selector (`run.rs:512, 777`) and read back by it. Nothing passes it to the engine |
| `crates/validation/src/logh.rs` (415 lines) | floor-run helpers and the draws for the `separation-floor` gate and `hamiltonian-fd` | gate inputs only |
| `crates/validation/src/compare/mod.rs:42, 106, 202, 335-339, 441-485` | the logH arm of the comparison harness, and `admit_logh_heggie` | measurement only |
| `crates/validation/src/gate/reregistration.rs:512, 852-980, 1567-1650, 1775` | the `logh-falsification` gate; logH in the doubling report | measurement only |
| `crates/validation/src/gate/figure_eight.rs:183-184` | the `logh` and `ttl` input names | gate input |
| `crates/validation/src/reversibility.rs` (whole file, e.g. lines 6-16, 75, 241, 523-527) | the reversibility diagnostic and the `reversibility-xi` gate | **yes, a gate verdict** (below) |
| `crates/validation/src/pair_table.rs:66, 456, 559` | the logH rows of the pair table gate | gate verdict (a check that the table matches a fresh measurement) |
| `crates/validation/src/heggie.rs:940-971, 1141-1142`, `crates/validation/src/az.rs:1286, 1354-1358` | logH draws inside the Hamiltonian finite-difference and floor proposals | gate inputs |

**What the app and CLI run.**
- The engine's real march is Heggie only: `crates/engine/src/field/record.rs:55` imports `heggie::march`, and `crates/engine/src/field.rs:46` imports Heggie's `HgParams`.
- A search of `crates/engine`, `crates/render`, `crates/gui` and `crates/prin` for the other marches finds only `az::End`, a shared end-state type.
- `xtask` and `crates/prin` contain no mention of logH. Only the gate runner reaches it, through `validation::gate`.
- No default or preset selects it: the default is `Heggie × RK4` (`pairs.rs:312`, `run.rs:132`).
- No non-test code outside `validation` calls `logh::march` or `LogH`; the listing above is every non-test use. I did not read the GPU kernel build, so whether the shader carries a logH branch is not checked.

### Tests (listed separately)

- Kernel: `tests/logh.rs` (1,151 lines, 96 mentions), `tests/logh_seam.rs` (1,438 lines, 94). Mentions also sit in `sync_quantum.rs` (25), `pair_definitions.rs` (47), `failure.rs` (20), `qa_TASK-M3-07.rs` (17), `escape.rs` (13), `regularisation.rs` (10), `energy_named.rs` (9), `budget.rs` (6), `occupant.rs` (3), `heggie.rs` (40), `heggie_seam.rs` (12), `discipline_lint.rs` and `qa_TASK-M3-02.rs` (1 each).
- Validation: `tests/logh_gates.rs` (257 lines, 46 mentions), `compare.rs` (38), `reversibility.rs` (44), `reregistration.rs` (12), `heggie_gates.rs` (5), `qa_TASK-M3-78.rs` (1).
- Fixtures under `fixtures/gates/`: about 22 files name logH or its TTL mode.
  - `logh-falsification/` (3 files, the whole gate).
  - `reversibility-xi/` (6 of its 7 inputs).
  - `figure-eight-closure/` (`logh_rk4`, `logh_yoshida4`, `ttl_kdk`).
  - `hamiltonian-fd/` (4), `separation-floor/` (4), `exact-cases/lagrange_logh_rk4`, `pair-table/one_logh_row`.
- No golden image or `BASELINES.md` row names logH; `fixtures/golden/` has no mention.
- Docs and plan: `plan/PLAN.md:183` (the logH falsification) and `:204` (the logH seam), `docs/read_first/principia_01_pitfalls.md:319-343`, and the design and contract documents `principia_dd_integrator.md`, `principia_dd_validation_orbits.md`, `principia_dd_simstate_payload.md`, `principia_chart_composition.md:1548` and `principia_integrator_contract.md` (Parts 1, 2, 2b).

### Which results depend on it

- **Pictures and classifications: none.**
- **Ledger tables: none** by search of `crates/ledger`. The kernel pair table (`pairs.rs`) records logH's measured rows, but the table is a written record that `pair_table.rs` re-checks, not an input to a march.
- **Gate verdicts that exercise it:**
  - `logh-falsification` — a measurement that decides a recorded pitfall.
  - `reversibility-xi` — the only gate whose subject is logH.
  - The logH rows of `figure-eight-closure`, `hamiltonian-fd`, `separation-floor`, `exact-cases` and `pair-table`.
  - Those gates also cover Heggie, and AZ where the case applies; they would remain without the logH rows.

`reversibility-xi` is the one that cannot lose logH without losing its subject. `crates/validation/src/reversibility.rs:6-16` says the occupant is "a logH pair" stepped at one fixed `h`, and `:241` refuses any occupant whose profile has `run_reversible` false. The design document says the same (`principia_dd_validation_orbits.md:123`: "the gate only where it has `run_reversible` (logH-TTL × KDK)"; `:316`: "blocked on a reversible occupant"). Heggie × KDK is recorded as bad in the pair table (`pairs.rs:267, 272`), and AZ was not shown reversible anywhere I looked.

## 2. As a comparison arm: it loses

It is a comparison arm in `logh-falsification`, the doubling report and the pair table. It is the method of record only in `reversibility-xi`. From the repo's own measurements:

- **Against Heggie, same RK4 and step control** (pitfalls `principia_01_pitfalls.md:325-333`, from `cargo xtask gate logh-falsification --res 64`): of 122,880 initial conditions logH wins none against the reference and Heggie wins 17,835. logH's energy error is two to three decades above Heggie's on every Burrau case (`1.4e-9` against `1.8e-12` on `near_field`).
- **Pair table, energy error over 100 orbits** (`pairs.rs:270-285`; RK4, Heggie Eq22 against logH): Heggie `2.6e-6`, logH `3.3e-4`, logH-TTL `6.9e-4`. So logH is about 130 times worse. The gate's own verdict rule is that logH should match or beat Heggie on every decided case (`reregistration.rs:912-923`); it does not.
- **Against AZ:** AZ × RK4 is marked bad, its energy error passing `1e-2` at orbit 14 (`pairs.rs:260`), so logH × RK4 is better than AZ on that row. In the doubling report logH gets better on five of six cases after doubling the sync boundaries, where AZ gets worse on `config_stability` (pitfalls `:337-341`, unexplained for logH).
- **Cost** (steps per orbit or per pixel): the report carries a steps p50 column (`reregistration.rs:930-932`) but no number is written into the repo's prose or fixtures. The sources above say nothing on cost; running the gate would give it. Not measured here.

## 3. Deletion: not proposed

logH is used by `reversibility-xi` as its only run-reversible occupant, so it is not only a losing comparison arm.

- If it were deleted anyway, that gate has no subject, and the design document would have to say the reversibility check is "blocked on a reversible occupant" again (`principia_dd_validation_orbits.md:316`).
- Everything else logH touches is a comparison. The `logh-falsification` verdict is recorded in the pitfalls and could be kept as text. That is the owner's call, not mine.
- A separate small question the owner may want to settle: the GUI's "logH" selector entry (`run.rs:98-121`) does nothing. It could go regardless, as the app does not run it.

## 4. Plan: one shared march for AZ and Heggie (and logH, which stays)

All figures are from the three files' function bodies after renaming the `Az`/`Hg`/`Lh` prefixes and dropping comments and whitespace; a scratch script did this, no repository file was changed.

### What is byte-identical

- `land` is 57 normalised lines in each file with zero differing lines in any pair (`az.rs:918`, `heggie.rs:934`, `logh.rs:914`). It is generic over a `Stepper` (`regularised_step`), a system and a `(q, p)` pair, and uses only `q.t`, `params.delta_sync`, `params.secant_tries` and `params.bisect_tries`.
- `march_on` is identical between Heggie and logH (37 lines, zero differing). AZ has none, because AZ re-registers inside its march.
- `march` in Heggie and logH differs by 3 lines: the `register` call takes `params.time` against `params.mode`, and Heggie also calls `watch.registered(&q0)`.

### What differs

- **`interval`** (95, 107 and 102 lines): Heggie against logH differs by 13 lines.
  - The entry rate: `system.dt_dtau(&q)` against `system.dt_ds(&p)`.
  - The drift reference: `system.energy(..) - system.h` against `system.energy(..) + system.b`.
  - The `sized` callback arguments.
  - Whether the step-size function is `step_size_in` or `step_size`.
  - AZ against Heggie differs by 28 lines. AZ gets its entry from `entry_size`, drifts against `count.e_ref`, counts steps with `over_budget` rather than `over_allowance`, and has no `clamp` test on `q1.t > 2·dt_left`.
- **`step_size`**: each system's own step law (AZ's `ab` floors, Heggie's `dt_dtau` and `r` floors, logH's `drift_raw` and `kick_raw`), but the same skeleton: `c0 = eta·delta_sync/d`, the entry cap, the predictive limit, the final `delta_sync - q.t` clamp. Differences are 23 to 31 lines.
- **`march`** (AZ): a loop that registers again on every landing (`reference` switches, `re_registrations`, `e_ref`), whereas Heggie and logH register once at `t = 0` and enter `march_on`.
- **Types**: `Params`, `Count`, `Advanced`, `Watch` and the `Config` trait are the same pattern with different fields.

### How to share it

1. **Land first, alone.** Move `land` to a new `regularisation/march.rs`, generic over a small `Chart` trait that gives `regularised_step` and the interval clock `t`, and delete the three copies. This is mechanically safe: the bodies are identical.
2. **Then `interval` and `march_on`** behind a trait the three systems implement:
   - `entry_rate(&q, &p)`, which is `dt_dtau`, `dt_ds` or AZ's `ab`.
   - `step_size(...)`, each system's own law, returning one shared `StepSize` shape.
   - `energy_reference(&system, &count)`, which is `h`, `-b` or `count.e_ref`.
   - an associated `PER_STEP` constant, where Heggie has it.
   - `Params` reduced to a shared struct (`eta`, `delta_sync`, `tiny`, `secant_tries`, `bisect_tries`, `predictive_f`, `step_budget_rate`, `n_min`, `clamp`) plus the system's own part.
3. **Heggie and logH `march_on` become one function.** AZ's re-registering `march` stays its own loop and calls the shared `interval` and `land`.
4. **Leave the seam code** (`advance_seam`, the `Regularisation` impls) per system until after the march is shared.
5. **Parameterise by trait, not by branch,** so the monomorphised code for each regularisation stays the same. Don't merge the three step laws into one function with a mode switch: it would put a branch in the GPU hot path and change the f32 instruction order.

### How it is guarded

- **Before and after bitwise comparison** of `march` output on a fixed set of states for each of the three, in f32 and f64, kept in an existing test file (the audit's proposal; the goldens also cover the default path). No tolerance: a one-bit change is a failure. Write this before the first move.
- **The existing tests stay unchanged and must still pass:** `kernel/tests/{az,heggie,heggie_seam,logh,logh_seam,sync_quantum}.rs`. `sync_quantum.rs` is the bitwise check that the seam's `ADVANCE` equals the march.
- **Physics anchors** (blocking, internal correctness): the figure-eight closure gate (`fixtures/gates/figure-eight-closure/`, closure bound `1e-6`, order tolerance `0.5`) and the Burrau gate, for Heggie, AZ and logH. Their control arms must still fail when the property is broken.
- **CPU/GPU agreement** (`cross_backend`, `qa_TASK-M4-27`): unchanged, run on the Mac, since a generic march must give the same SPIR-V result.
- **The independent references in `crates/validation/src/{az,heggie,logh}.rs`** stay separate on purpose; they are what would disagree if the shared march changed a result.
- **A Python cross-check:** I found none in the repo. The `.py` files under `brand/` are for artwork, and the independent references are Rust (`ground_truth/path_a.rs`, `path_b.rs`). If the owner means one outside the repo, I could not read it.
- **Pitfalls to keep in sight** (`docs/read_first/principia_01_pitfalls.md`): don't shrink the step at close approach, because the time transformation already does; and the re-registration cost for AZ (§4.1) must not be hidden by a shared `count`. The shared `interval` must keep AZ's re-registration counter and Heggie's zero.
- **The WGSL check** goes red and needs a Mac re-emit.

### Size

Roughly 1,000 to 1,500 lines gone, as the audit says. `land` alone is about 170. The risk is in `interval` (the drift reference, the clamp and the budget check are where the three differ).
