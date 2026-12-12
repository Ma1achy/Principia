# Principia — GPU determinism & backend-compilation discipline

*A boundary contract, stated once, at the seam where a shared kernel meets two float precisions and several shader compilers. Foundational: every rule here was earned by a **measured failure** in the toolchain spike (`principia_spike_brief.md` findings), not by assertion — and each failure mode is invisible until it silently corrupts a specific result. The governing law is one sentence; the rest is the enumerated ways to obey it and the failures that prove why. Authoritative for `principia-gpu` / `principia-numerics`; the integrator dd §3.3, integrator contract Part 4/Part 1, and parity contract §Tier-B/§6 point here.*

---

## The one-line law

> **Anything a control-flow decision depends on is frozen at build time or reduced to a comparison — never left hostage to a floating-point operation the backend is free to compute its own way.**

The law binds where agreement is exact: one device against itself, and the CPU against itself (§ "Scope: three kinds of agreement"). Across backends it binds the *rules* (one source, the threshold table shipped bit-exact, integer arithmetic, clamp before cast), not the float inputs: a decision whose float input a backend forms its own way may fork, and the fork is reported.

This is the *same* law as the read-side NaN/validity rule (render contract Part 4, lowering Part 3a): there, validity is a compile-time `const` or a stored flag, never a runtime `isnan()` a fast-math compiler may optimise away. Here, a branch edge is a build-time constant, never a runtime transcendental a shader compiler may round its own way. One principle, two instances — because a control-flow decision that rides on backend-elective floating point is the shared failure mode behind both.

---

## Scope: three kinds of agreement

The rules below hold **within one device** and **on the CPU**; across backends they are reported, not required
(parity contract § "Three kinds of agreement"):

- **(a) GPU against CPU is structural.** The GPU math mode fuses and reassociates but honours NaN and infinity
  (TASK-M4-48). Branch inputs are not built bit-identically across backends: `IeeeBits::product` in `d2_quantised`,
  the `Wide` escape tests and `branch_inputs.rs` give way to the plain forms, and the Vulkan division rewrite is not on
  the default path. A decision that forks between backends is reported with the three-arm agreement test's flip rate.
- **(b) GPU against itself on one device is exact**: whole equals chunked, tile equals tile, a re-render equals the
  first render.
- **(c) The CPU is strict**: anchors, the f64 reference and the goldens.

Pinned in every math mode: clamp before a float-to-integer cast (rule 3), the loop shape (rule 5), the NaN-mid-march
→ `sim_failed` control, the `−0` tests, and integer and word arithmetic. The tile cache key carries the adapter, driver
and module identity (TASK-M4-49), so a driver update cannot seam persisted tiles.

---

## Why branches are special (continuous divergence is fine; branch divergence is not)

The project is unapologetically honest that CPU (f64) and GPU (f32) trajectories **diverge** — that divergence *is* the science (the inspector's divergence overlay, "divergence is the observable"). So it is worth being exact about which divergence is welcome and which is corrosive, because they happen at different points and have opposite character:

- **Continuous divergence** — positions, momenta, energy, the trajectory itself drifting apart at FP scale and then exponentially under chaos, and the **outcome class** (escape/collision/bounded) it eventually decides near a basin boundary. This is *irreducible and correct*: a 1-ulp difference at t=0 is amplified by a positive Lyapunov exponent to O(1) by the horizon. Do **not** try to make it match; trying would corrupt the science. This is the honest-divergence case.
- **Branch divergence at an instantaneous decision** — `N_sub` (the substep count for *this* step), collision, horizon. These are decided *before any accumulation*, from the current state: pure functions of one bit-identical input. Chaos is nowhere near them. If they fork, it is **not** chaos and **not** precision-in-the-honest-sense — it is two library implementations of the same function disagreeing.

The reason the second kind matters: **the CPU's job is to sanity-check the GPU by running the *same* algorithm at higher precision.** A forked `N_sub` means the two sides integrate on *different time grids* from that step on, and a later outcome disagreement can no longer be attributed to chaos alone. So a branch fork **on one device or on the CPU** is a bug and is eliminated (rules 1, 3–5). **Across backends** the GPU ships its fast math mode and its branch inputs are its own (§ "Scope"), so forks happen and are measured instead: the three-arm test (TASK-M4-47) marches one grid as GPU f32, CPU f32 and CPU f64, and the CPU f32/f64 gap is the chaos floor the GPU is judged against. On the regular mask the GPU agrees with the CPU or the test fails; inside the chaotic mask the flip rate is reported. That keeps the CPU check falsifiable — a GPU fork that moves the picture beyond the chaos floor fails — and it answers "is this filigree real or f32 noise?" by measurement rather than by bit-identity.

---

## The mechanism (measured, not inferred — the attribution was overturned by a controlled test)

The spike's as-briefed rule (`N_sub` = f32 evaluation of `⌈(r_sub/r_min)^1.5⌉`, with matched per-stage rounding CPU-side) **forked** — 5/272 boundary states. The initial guess was fast-math; a controlled test (vendored shader compiler with an env-gated safe-math switch, `pow`'s raw result bits read back per sample) **overturned it**:

- Disabling fast-math (Metal `MTLMathMode::Safe`) did **not** restore determinism — still 5/272, a *different* set. **Fast-math is a secondary perturbation, not the cause**, and "turn off fast-math" is not a fix (and is not available in a browser regardless).
- The load-bearing cause is **inherent cross-implementation transcendental latitude**: a GPU's `pow` and libm's `powf` legitimately differ by 1–3 ulp *in every math mode* (measured: `pow(4.000000477, 1.5)` → exactly `8.0` on the GPU vs `8.000001907` in libm — a 2-ulp gap landing exactly on the `ceil` boundary → `N_sub` 8 vs 9). No matched rounding can close this: each library is entitled to its own result.

**Consequence:** *no runtime transcendental feeding a branch is safe on any backend.* The fix is categorical, not numerical — remove the transcendental from the branch path entirely.

---

## The discipline (each rule = one measured failure)

1. **Branch inputs are comparison-only, against compile-time constants or values every backend receives bit-identically** (the sim key's threshold table). No runtime `pow`/`sqrt`/`div` decides control flow. This keeps one device and the CPU exact and keeps the GPU on the CPU's time grid away from bucket edges; across backends it binds the rule, not the float input. The ionisation gate's stored `E_0` sign, whose terms hold a division and a `√`, may differ between backends near `E_0 = 0`, measured and reported, never reconciled.
   - `N_sub` is a **bucket lookup**: `d²` against the sim key's f32 thresholds `THR[n] = round_f32((r_sub·n^{−1/γ_sub})²)` (`(r_sub/n^{2/3})²` at the default `γ_sub = 1.5`), as a generated comparison tree — no runtime sqrt/div/pow/loop/dynamic index. The `pow` moves to *table generation on the host, per sim key* (f64, a pinned pure-software libm, so the native and the wasm hosts give identical bits), shipped as exact f32 bit patterns in `SimUniforms` and read by constant index; every backend then compares against the identical bit-pattern (R-502; integrator dd §3.3). *Was:* "against 64 frozen f32 thresholds `THR[n] = round_f32((r_sub/n^{2/3})²)` … *table-generation time* (f64 libm, run once, frozen into constants)".
   - **Collision** is `d² < r_coll²` against a constant (not `r_min < r_coll` via a runtime `sqrt`).
   - **Horizon** is an **integer step counter** (not `t += dt` then `t ≥ T` — accumulated float time drifts and forks the test).

2. **The float feeding a branch is the plain form.** `d²` is `dx² + dy²` on positions cast to f32, which the shipped math mode may contract to an `fma` on one backend and not another (TASK-M4-48). It is bit-identical within one device, which is what kind (b) needs; across backends a bucket-edge fork is reported by the three-arm test. No branch input is built from `IeeeBits::product` or `Wide` split forms, and none relies on a division rewrite.

3. **Clamp in f32 *before* any float→int cast.** Out-of-range `OpConvertFToU` is **undefined behaviour on the GPU** (Rust's `as` saturates instead) — a fork source independent of rounding. Clamp the value/index into range in f32 first. (Pre-empted from day one in the spike; never fired — remains a discipline rule, not an observed bug.)

4. **No non-finite literals.** `f32::INFINITY` (e.g. as a min-fold seed) compiles to SPIR-V but is **rejected by naga validation** ("Float literal is infinite" — WGSL cannot express it). Seed folds with the first element. A stored `±∞` is tested by a comparison on its bits, never by arithmetic on it or an infinite literal, and a consumer colours it invalid (R-436). A producer of a pole's `±∞` chooses it by comparing its divisor with 0 and a select, and writes the bits by a bitcast of the integer pattern, never by `1/0` (`principia_dd_decoder.md` §3.6, R-436).

5. **Loop shape is load-bearing, not stylistic — the wgpu#4449 hazard.** Terminal/early exit is via a **flag tested in the loop condition, zero `break` statements**, and loops are `while`, never a counted `for s in 0..N_sub` with a mid-body exit. A counted loop with an interior exit lowers, through rust-gpu → SPIR-V → naga → WGSL, to a multi-level-exit shape that **miscompiles** (wgpu#4449). Relatedly, **implicit bounds checks are compiler-injected multi-level exits**: rust-gpu lowers every runtime-indexed `a[i]` to `if in_bounds {…} else {break-to-panic}`, reintroducing the same shape. Measured consequence: a **triangular nested loop silently truncated through naga→MSL — the GPU summed one body-pair of three** (H = −0.577 vs −1.732), a *wrong answer with no error and no crash*. **Fix:** constant indices / unrolled pairs where the iteration count is small (elides the checks); the flag-in-`while`-condition shape for the adaptive wrapper (spike-validated at 100 macro-steps through SPIR-V→MSL *and* SPIR-V→WGSL→Tint). This is the canonical wrapper shape in integrator contract Part 1.

6. **No branch input is required to agree bit for bit across backends.** A rule that did — operations every IEEE backend rounds alike, no subnormal intermediate, exact split products — would hold only on drivers that keep additions and multiplications as written, which nothing enforces, and it costs the speed the GPU exists for. Cross-backend agreement is structural (kind (a)); what stays pinned across backends is integer and word arithmetic, clamp before cast (rule 3), finite literals (rule 4) and the loop shape (rule 5).

*Pointer (R-437):* an `atan2` whose operands can both be 0 takes the value the corpus defines there, chosen by a select on the operands against 0, never `atan2(0, 0)`, which GLSL.std.450 leaves undefined (`principia_dd_decoder.md` §3.2, "Every `atan2` at a possible pole"). And an `atan2` whose second operand can be a zero while its first is not takes that zero as `+0`, by a select on it against 0: Metal's `atan2`, at its default math mode (naga passes the call through), gives `atan2(y, −0)` the opposite sign of `π/2` to IEEE's, which a CPU never shows. A fast-math compiler may fold the select too, so it holds only while each site's cross-backend test of the `−0` case passes (`principia_01_pitfalls.md` §11; TASK-M2-43).

---

## The parity consequence (what shared source does and does not buy)

Single-sourcing the kernel (one Rust source, compiled to CPU-f64 and GPU-f32 — the substrate decision) makes **transcription/logic drift structurally impossible**: there is no second implementation to fall out of sync, so the parity suite's historical Tier-L "did someone update one side only" burden is **retired**. It does **not** retire the parity suite, because the *same source* still passes through a shader compiler **entitled to silently miscompile** (rule 5's truncation is the proof — a wrong answer, no crash). So the suite is **re-aimed, permanent**: it guards **backend miscompilation**, not transcription. It runs as a **native in-process `#[test]`** (instantiate the kernel CPU-f64, dispatch the GPU build, diff `SimState` in one process) — simpler than a cross-runtime harness, and the only thing that catches a silent miscompile. Branch words (`state`, `N_sub`, `total_substeps`, terminals) are asserted **bit-exact on one device** (whole against chunked, tile against tile) and **reported across backends** on identical inputs; the blocking GPU-against-CPU check is structural (TASK-M4-47); continuous words are loose and honest (parity contract §Tier-L/§Tier-B). Along a chaotic trajectory the inputs diverge by precision, so its labels may differ across precisions — that is reported, not a bug.

**Standing caveat — one GPU backend is not enough.** The spike's evidence is **Metal-only**: on the test machine both the native and the browser legs funnelled to the same MSL compiler. Structural agreement on a **different naga backend + driver** (Vulkan / D3D12) is the one thing the spike could not witness on an M-series machine. Run the three-arm report on a real non-Metal GPU before trusting the survey to produce Paper-2 numbers (TASK-M8-41); lavapipe, the second backend on every commit, satisfies M4's two-backend check.

---

*One law: on one device and on the CPU, a branch is frozen or a comparison, never backend-elective floating point. Continuous values diverge — that is the physics, and it is honest. Across backends the GPU computes its own way, fast, and its error against the CPU is measured on the picture. The transcendental lives at build time, inside a constant; the loop exits on a flag, never a break; the cast clamps first; and the parity suite, now guarding the compiler rather than the programmer, stays alive forever and on more than one backend.*
