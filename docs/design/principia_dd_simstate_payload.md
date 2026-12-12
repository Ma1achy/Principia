# Drill-down — the SimState payload (consolidated authoritative spec)

*The per-sample payload, in one place. This supersedes the scattered field definitions across the ledger, render contract, and design sessions — it is the single authoritative statement of what a sample stores, in what precision, at what bit offsets, and what is derived rather than stored. When implementation starts, this transcribes directly into the **Rust layout definition** (the codegen source, from which are generated — to two targets, the substrate split — **Rust** pack/unpack for the kernel + the Rust host export decoder, and **WGSL** unpack accessors + debug catalogue for the fragment side; generation-root §1). Bit layouts here are the truth; the accessors in the render contract are illustrative of generated output.*

---

## 0. The two buffers (split by access pattern)

The payload is **two physical buffers, one logical entity**, split by *when the march kernel touches each field*:

| Buffer | Contents | Access pattern | Size |
|---|---|---|---|
| **`SimState`** (hot) | phase state, shadow, accumulators, drift refs, packed status/times/scalars | read/updated **every substep** by the march | **176 B** (FTLE-on); **128 B** (FTLE-off) as generated, with the re-boot's two u32s, `_dmin_d2` and `_march_bits` (§1, "Payload purity"; 168 / 120 B before them), the escape rule's lagged `n̂` register (three `Real`s in place of 4 B of padding, §1) and R-603's and R-605's two u32s, `budget_bits` and `dE_reg` (§1); 160 / 112 B before the two u32s — *before the lagged register: 152 / 104 B as generated, 160 / 112 B from TASK-M3-41 on; was "152 / 104 B from TASK-M3-41 on; 144 / 96 B as generated until then" before the collision floor's 8 B; was 144 / 96 before them (perf review 5661999637 of PR #293, P1), and 136 / 88 before the 8 B closure field, §1* |
| **word buffer** (cold) | the free-group word (`vec4<u32>`) | **append on branch-cut crossing; read at resolve/inspect** — never per-step | 16 B/entry, ×(E+1) (no shadow, appended in place), sharded per-quad |

**Why split.** `SimState` fields are **hot** in the sense of being *co-resident march state updated during marching* — the physics and shadow (every substep), the accumulators, the drift refs and latches, `times`/`total_substeps`/descriptor (updated as the march progresses). Not every field is literally loaded+written at every substep (`packed_a/b`, `times`, `total_substeps` are march bookkeeping updated during marching, not per-substep operands) — they belong in the hot struct because they are co-resident march state, not because each is touched every substep. The word alone is **cold**: appended only on branch-cut crossings and read only at resolve/inspect. Co-locating it inline (a) forced the struct to 16-byte alignment (the `vec4` is the sole 16-align driver), padding the tail with **12 dead bytes**; (b) dragged 16 B of unused word through every hot cache line. Moving the word to a parallel buffer drops `SimState` to **8-byte alignment**, kills the padding (→ 4 B residual), and cuts the persistent hot-state footprint 160→136 (FTLE-on) / 112→88 (FTLE-off) — a **~15% reduction in the persistent hot-state footprint**, expected to reduce storage traffic and working-set pressure (the *measured* bottleneck is unconfirmed — see §3). Cost: one extra buffer binding + an indexed word fetch on the *cold* paths only. **Only the word moves** — splitting the hot fields further would fragment co-accessed data and hurt the prefetcher.

**Indexing & lifecycle.** `word_buffer[i]` is the word for the sample whose state is `simstate_buffer[i]` — same `(quad, sample, copy)`→index map, per-copy. The two buffers are **one logical payload** `f(IC, sim key, t)`: they allocate, evict, recompute, and resume together, and share the cache compatibility signature (caching contract). A `SimState` at index `i` and a word at index `i` must always describe the same trajectory at the same playhead — never desynchronise.

**The carried buffer.** A third buffer sits beside the two, at the same index: the carried regularised state of the trajectory's occupant (§1, "The carried regularised state"). Under Heggie it holds `Qᵢ`, `Pᵢ`, `h`, the interval clock and the running step total, and under logH `B`, `W`, the interval clock and the running step total, registered once at `t = 0` and carried across the integrator's `ADVANCE` calls, so live march, catch-up and re-boot reach the same state bitwise and the occupant never re-registers (integrator contract Part 2a). It is part of the one logical payload `f(IC, sim key, t)` and allocates, evicts, recomputes and resumes with it. It is a buffer of its own, not fields of `SimState`, so `SimState`'s layout, its ledger rows and the schema version are unchanged, and it is allocated only under an occupant that uses it.

---

## 1. `SimState` — the hot struct

```wgsl
// Shown in WGSL read-view syntax for readability; the AUTHORITATIVE/stored definition is the Rust
// kernel layout (the kernel is Rust → SPIR-V — lowering Part 2). Bit offsets/sizes are language-agnostic.
// TWO stored sizes — the Benettin shadow is 48 B, so FTLE-on/off are monomorphised as two Rust variants
// to avoid paying for the shadow when FTLE is off (a MEMORY split, NOT a language limitation):
//   SimStateBase (FTLE off): no shadow, 128 B actual / 128 B effective, with the collision floor's word
//                            (R-973), the lagged n̂ register and the budget and regularised-drift words
//                            (R-603, R-605).
//   SimStateFTLE (FTLE on):  with shadow, 176 B actual / 176 B effective, likewise; both with the re-boot's
//                            two u32s, _dmin_d2 and _march_bits (TASK-M3-21; 168 / 120 B before them).
//   Before the two words (TASK-M3-41) these were 112 / 160 B, and before the lagged register (TASK-M3-12)
//   104 / 152 B.
//   Was (before the collision floor's 8 B, 16 Nov 2026, TASK-M3-71): "96 B actual / 96 B effective as
//   generated until TASK-M3-41, 104 B from TASK-M3-41 on" and "144 B actual / 144 B effective as generated
//   until TASK-M3-41, 152 B from TASK-M3-41 on".
// The fragment READ side is UNIFIED (one type; absent shadow → NaN via the has_ftle const — §5, lowering
// Part 3a), so it needs no runtime member-omission; the two sizes are handled by the baked-per-tier read shader.

struct SimStateFTLE {
    // ── PHASE STATE (f32) — CoM-frame PARTICLE coordinates ──  48 B
    r  : array<vec2<f32>, 3>,     // body 0,1,2 positions (CoM frame), re-projected to CoM each step
    p  : array<vec2<f32>, 3>,     // body 0,1,2 momenta   (CoM frame)
    //   NOT Jacobi. Jacobi (2 vectors, 8D) is the CHART/IC representation; the integrator
    //   works in particle coordinates (clean force loop — no per-step Jacobi↔particle conversion).
    //   Conversion Jacobi→particle happens ONCE at IC decode. The CoM constraint makes one of the
    //   three vectors redundant, but all three are stored symmetrically so the force loop is uniform
    //   and branch-free, and the per-step CoM re-projection operates on all three.

    // ── BENETTIN SHADOW (f32) — CoM-frame particle coords ───  48 B
    r_sh : array<vec2<f32>, 3>,   // shadow trajectory — this sample's own ftle ingredient;
    p_sh : array<vec2<f32>, 3>,   //   marches in lockstep, also re-projected to CoM each step

    // ── ACCUMULATORS (f32 — summed, MUST stay f32) ──────────  16 B
    S      : f32,                 // Benettin sum → ftle = S_final/(t_end_step·tick); finalise partial interval at read (§5)
    theta  : f32,                 // unwrapped phase     → orbit_count, retrograde
    mean_y : f32,                 // Welford diffusion (per-sample)
    C_ty   : f32,                 // Welford diffusion (per-sample)

    // ── DRIFT REFERENCES (f32) ──────────────────────────────   8 B
    E_0    : f32,                 // initial energy — per-step ref: ΔE = H(r,p) − E_0
    Lz_0   : f32,                 // initial L_z    — per-step ref: ΔLz = L_z(r,p) − Lz_0

    // ── PACKED WORDS (u32 ×3) ───────────────────────────────  12 B
    packed_a : u32,               // sample_descriptor[bits 0–15: 0–9, 10–14 I_max, 15 departed (R-545)] | d_min:f16[high 16]
    packed_b : u32,               // dE_max:log16[low] | dLz_max:log16[high] (R-632; diagnostic only under a
                                  //   regularised occupant, R-605)
    times    : u32,               // t_end_step:u16[low] | t_dmin_step:u16[high]  (EXACT step indices)

    // ── EXACT SUBSTEP COUNTER (u32) ─────────────────────────  4 B
    total_substeps : u32,         // exact Σ N_sub over the trajectory (resumable — see note).
                                  //   The log₂ complexity proxy is DERIVED at read (countLeadingZeros),
                                  //   NOT stored in the descriptor (bits 0–9, 10–14 I_max, 15 departed: all 16 spent, R-545).

    // ── REGULARISED-OCCUPANT WORDS (u32 ×2, R-603, R-605) ───  8 B
    budget_bits : u32,            // budget_exhausted:1[bit 0] | floor_hits:15[1–15] | cap_hits:15[16–30] (§2;
                                  //   REQ-PAY-110): R-603's sticky exhaustion flag and its two counted
                                  //   signals, each count saturating. Written by the wrapper from the march
                                  //   under a regularised occupant; all zero under a stepper. Hot.
    dE_reg      : u32,            // dE_reg_final:log16[low] | dE_reg_max:log16[high] (§2, "The log16 form";
                                  //   REQ-PAY-111): R-605's regularised energy drift, the final value signed
                                  //   and the greatest magnitude, beside packed_b's Cartesian latches. The
                                  //   regularised drift stays at round-off (integrator contract Part 1): Heggie
                                  //   × RK4 reads 2e-13 to 6e-13 at f64 on dd_integrator §5's tests 2 and 7,
                                  //   which binary16 would flush to zero, so both halves are log16, floor
                                  //   2^-96. The final value is stored, not derived (§5), because the stored
                                  //   state is Cartesian and the regularised energy is not recoverable from it
                                  //   at read. Under regularisation off the two energies are one, and dE_reg
                                  //   holds the Cartesian drift, so a reader reads dE_reg under every
                                  //   occupant. A failed state's halves are 0.0, as packed_b's are.

    // ── CLOSURE (return-map) ────────────────────────────────  8 B
    closure_min  : f32,           // running min, once the shape has departed and turned back, of |n̂(t) − n̂(0)| — the SHAPE-sphere
                                  //   closure, so rotation is quotiented out and RELATIVE periodic
                                  //   orbits count, not only inertially-periodic ones. Latched in a
                                  //   local f32 during the march (the `d_min` rule); this is a
                                  //   running minimum, NOT a history — two registers, no array.
                                  //   Unset until the turn: +inf, the minimum of an empty set, with
                                  //   closure_step 0, as d_min's unset value: the ledger's
                                  //   sentinel, so a view draws it in the "not yet" grey, never invalid.
    closure_step : u16,           // exact step index of the minimum, same convention as t_dmin_step. This
                                  //   is the period label. Tier N/S with closure_min, not binary-parity: the
                                  //   step follows the float chord (parity contract § "Tier B"; 17 Nov 2026,
                                  //   plan/DECISIONS-LOG.md). Was: "exact step index of the minimum —
                                  //   binary-parity surface, same convention as t_dmin_step".
    _reserved    : u16,           // θ̃'s frozen pole reference (R-397): the longitude stored on entering the
                                  //   pole disc, as a u16 code in steps of 2π/65535; 0xFFFF = "no reference"
                                  //   (§2). Was free under alignment (4 B and 8 B cost the same); spent in place
                                  //   after re-checking the alignment argument below: size unchanged.
    // GENERATED WGSL FORM (R-343): WGSL has no u16, so the generated unpack layer declares closure_step and
    //   _reserved as ONE member, closure_step_reserved : u32 (closure_step bits 0–15, _reserved bits 16–31),
    //   read through fn closure_step(w: u32) -> u32 { return extractBits(w, 0u, 16u); }. The stored bytes and
    //   the Rust closure_step: u16 / _reserved: u16 are as above.

    // ── COLLISION FLOOR (R-954, R-973; TASK-M3-71) ──────────  4 B
    coll_floor_bits : u32,        // bits 0–7: coll_floor, the largest floor of the collision test over its
                                  //   near-firing states and the d_min state, as its code (§2; integrator
                                  //   contract Part 7); bits 8–31 reserved, decoding as zero. Hot: the
                                  //   detector latches it every step.

    // ── THE ESCAPE RULE'S LAGGED n̂ (f32 ×3; TASK-M3-12) ─────  12 B
    _nhat_lag_0 : f32,            // The shape point n̂ at the last window mark of the escape rule (integrator
    _nhat_lag_1 : f32,            //   contract Part 7): set to n̂(0) at t = 0; at the first sampling point at or
    _nhat_lag_2 : f32,            //   after each k·0.4 (the sync boundaries, every pair) the escape test reads
                                  //   |n̂ − n̂_lag| and the register takes n̂. March state, read only by the
                                  //   kernel: `_`-named, as _reserved is, so no ledger entry, field or view.
                                  //   Three scalar members, the layout having no three-vector storage. They
                                  //   follow Real. In the place of the 4 B of declared padding that stood here.

    // ── THE RE-BOOT'S REGISTERS (u32 ×2; TASK-M3-21) ─────────  8 B
    _dmin_d2    : u32,            // The d_min latch's least position-quantised d², an f32's bits at every
                                  //   precision row: the value the march's latch compares, which d_min's f16
                                  //   rounds. A re-boot reloads the latch from it, never from d_min (see
                                  //   "Payload purity" below). March state, read only by the kernel.
    _march_bits : u32,            // near:8[0–7] | latched:8[8–15] | reported:1[16] | zero[17–31] (§2):
                                  //   the collision floor's two codes, of which coll_floor is the larger,
                                  //   and whether the occupant has reported a regularised drift (whether
                                  //   dE_reg holds the regularised or the Cartesian drift). March state, read
                                  //   only by the kernel.
}
// SimStateFTLE: 176 B actual / 176 B effective (8-byte aligned), with budget_bits and dE_reg (R-603, R-605)
//   and the re-boot's _dmin_d2 and _march_bits (TASK-M3-21)
// SimStateBase: drop r_sh,p_sh → 128 B actual / 128 B effective
// Before the re-boot's two u32s (TASK-M3-21): 168 / 120 B.
// Before the two words (TASK-M3-41): 160 / 112 B. Before the lagged register (TASK-M3-12): 152 / 104 B, with 4 B
//   of declared padding (_pad) after coll_floor_bits.
// Was (before the collision floor's 8 B, TASK-M3-71): "144 B ... as generated until TASK-M3-41; 152 B from
//   TASK-M3-41 on" and "96 B ... 104 B from TASK-M3-41 on".
```

### Why closure is here, at this width, unconditionally

**What it is.** A **running minimum** — `if d < closure_min { closure_min = d; closure_step = k }`.
Two registers updated once per step, the same shape as `d_min`. **No array, no history**, so it obeys
*reduce before evaporate* by construction.

**Why f32 and not f16.** The precision that binds is the **trajectory**, not the storage. `r, p` are
f32, so a difference of two O(1) f32 states has a floor of **~1.2e-7**. f16 cannot hold that
linearly — its smallest subnormal is 6.0e-8 with ~1 digit, and a closure of 1e-9 **flushes to zero**,
making every periodic orbit indistinguishable from a merely quiet region. That is the whole signal
destroyed by the storage choice. Log-encoded f16 would work; f32 is chosen because **it is free**
(below) and needs no encode/decode, and because it does not truncate the **f64 CPU path**, where
closure genuinely reaches ~1e-16.

**Why 8 B costs the same as 4.** `SimStateFTLE` was 136 B = 17×8, exactly packed. Adding 4 B gives
140, which pads to **144**; adding 8 B gives **144** as well. So the `u16 _reserved` is genuinely
free — but that also means **spending it later is not free**, since the next field pushes to 152.

**The recheck, on spending `_reserved` (R-397; REQ-PAY-009).** `_reserved` now holds `θ̃`'s frozen pole reference
(§2). It is spent **in place**, at byte 142 of `SimStateFTLE` and byte 94 of `SimStateBase`, so neither size changes:
at f32 `SimStateFTLE` is still **144 B** = 18×8 and `SimStateBase` **96 B** = 12×8, both exactly packed at their
8-byte alignment, with no tail padding left. So **at f32 any new field now costs 8 B**, whatever its width up to 8 B:
the next one takes `SimStateFTLE` to 152 and `SimStateBase` to 104. The other precision rows keep their declared 4 B
`_tail` (f64 272 B and 176 B; DoubleF64 520 B and 328 B, below): there a new u32 fills the tail at no cost, and a new
`Real` costs 8 B at f64 and 16 B at DoubleF64. A new member's recheck is therefore made per precision row. The
schema version changes with the ledger, as R-36 makes it (§2). These are R-397's figures, before R-603's and R-605's
two u32s; the current widths are the next recheck's, below (perf review 5662126729 of PR #293, the sweep).
*12 Nov 2026 (R-973, the owner's answer on RQ-792, option (a) in its cautious form):* the collision test's floor is
recorded per sample as a new field, its exponent in one byte (`2⁻⁴⁰` to `2¹⁰⁴`), latched as the largest floor over every
state at which the test was near firing and over the `d_min` state; each output's flag is read as `r_coll < floor`. Its
placement, 8 B at f32 under the recheck above or a share of TASK-M3-41's 8 B below if it fits there, and its bit-level
definition are TASK-M3-71's, written with integrator contract Part 7 under physics review (REQ-EVT-035), with the
recheck that placement makes.

**The recheck, on the collision floor's record (13 Nov 2026, TASK-M3-71; R-973; REQ-EVT-035).** The record takes its
own 8 B at the end of both variants, after `_reserved`: `coll_floor_bits`, a u32 whose bits 0–7 hold the floor's code
(§2), and `_pad`, a declared u32 of padding (R-86), since at f32 any new member costs 8 B (above). Placed after the
u16s, it leaves no hole at any row. Bytes per copy:
- **f32:** `coll_floor_bits` at 144 and `_pad` at 148 in `SimStateFTLE`, 96 and 100 in `SimStateBase`: 144 → **152 B**
  = 19×8 and 96 → **104 B** = 13×8. +5.6 % FTLE-on, +8.3 % FTLE-off.
- **f64:** `coll_floor_bits` at 268 fills the declared `_tail`, `_pad` at 272, a new 4 B `_tail` at 276:
  `SimStateFTLE` 272 → **280 B** and `SimStateBase` 176 → **184 B** (`coll_floor_bits` at 172). +2.9 %, +4.5 %.
- **DoubleF64:** likewise `SimStateFTLE` 520 → **528 B** (524 used) and `SimStateBase` 328 → **336 B** (332 used).

With TASK-M3-41's two u32s after `total_substeps` as well (below), the rows were to be 160 / 112 B at f32, 288 / 192 B
at f64 and 536 / 344 B at DoubleF64, each 8 B above that recheck's; `_pad` was the 4 B a later u32 might take at no
cost at f32. The lagged register has since taken its place (the next recheck), and these figures are before it.

**The recheck, on the escape rule's lagged `n̂` register (TASK-M3-12; REQ-PAY-059, REQ-PAY-009).** The register is
three `Real`s, `_nhat_lag_0`, `_nhat_lag_1` and `_nhat_lag_2`, at the end of both variants, after `coll_floor_bits`, in
the place of `_pad`, which is removed. Bytes per copy, as generated:
- **f32:** `_nhat_lag_0` at 148, `_1` at 152, `_2` at 156 in `SimStateFTLE`; 100, 104, 108 in `SimStateBase`:
  152 → **160 B** = 20×8 and 104 → **112 B** = 14×8, both exactly packed, no padding. +5.3 % FTLE-on, +7.7 % FTLE-off.
- **f64:** `coll_floor_bits` at 268 ends at 272, a multiple of 8, so the three `Real`s follow with no hole at 272, 280
  and 288: `SimStateFTLE` 280 → **296 B** = 37×8, and `SimStateBase` 184 → **200 B** = 25×8 (`coll_floor_bits` at 172,
  the register at 176, 184, 192). The declared `_tail` is empty. +5.7 %, +8.7 %.
- **DoubleF64:** `coll_floor_bits` ends at 520 / 328, the register takes 48 B: `SimStateFTLE` 528 → **568 B** and
  `SimStateBase` 336 → **376 B**, no tail. +7.6 %, +11.9 %.

So no row has a hole or any padding now: **at every row a further member costs a multiple of 8 B**, and a single
further u32 leaves 4 B of tail to declare. With TASK-M3-41's two u32s after `total_substeps` (below), 8 B at every
row, the rows are 168 / 120 B at f32, 304 / 208 B at f64 and 576 / 384 B at DoubleF64, still exactly packed. The
register is march state, so it is hot, and it is not gated on a tier: the escape rule runs on every sample.
*Applied per R-369:* its own 8 B rather than a share of TASK-M3-41's: those bits are TASK-M3-41's to define
(REQ-PAY-110, REQ-PAY-111) and are not built, and one of its u32s alone would leave an implicit 4 B hole before
`closure_min` at f64 (R-86).

**The recheck, on R-603's and R-605's two u32s (REQ-PAY-009, REQ-PAY-110, REQ-PAY-111; perf review 5661999637 of PR #293, P1,
applied per R-369).** Built by TASK-M3-41; the generated layout is 8 B above the previous recheck's at every row, 168 / 120 B at f32, 304 / 208 B at f64 and 576 / 384 B at DoubleF64. `budget_bits` and `dE_reg` are one u32 each, in the hot struct, after `total_substeps` with the
other u32s: the march updates both under a regularised occupant, so the word buffer's cold precedent does not apply.
Bytes per copy, at every precision row:
- **f32:** `SimStateFTLE` 144 → **152 B** = 19×8 and `SimStateBase` 96 → **104 B** = 13×8, both still exactly packed
  at 8-byte alignment. Either word alone would cost the same 8 B, with 4 B of tail padding; the pair leaves none, so
  at f32 the next member again costs 8 B. +5.6 % FTLE-on, +8.3 % FTLE-off.
- **f64:** the first u32 fills the declared 4 B `_tail` and the second adds 8 B with a new 4 B `_tail`:
  `SimStateFTLE` 272 → **280 B** (276 used) and `SimStateBase` 176 → **184 B** (180 used). +2.9 %, +4.5 %.
- **DoubleF64:** likewise `SimStateFTLE` 520 → **528 B** (524 used) and `SimStateBase` 328 → **336 B** (332 used).
  +1.5 %, +2.4 %.

Every row grows by 8 B. The f64 and DoubleF64 rows keep a 4 B `_tail`, so a further u32 is free there and a further
`Real` costs 8 B at f64 and 16 B at DoubleF64; at f32 any further member costs 8 B. REQ-PAY-059's lagged `n̂`
register is not in this recheck's widths: its own recheck is above, and adds 8 B at f32, 16 B at f64 and 40 B at
DoubleF64 to each figure here. The bits inside the two
words are TASK-M3-41's to define (REQ-PAY-110, REQ-PAY-111); a wider form than one u32 each is a new recheck.

**Why unconditional rather than tier-gated.** The FTLE split exists because the shadow is **48 B —
55% of the 88 B base**, which justifies monomorphising. Closure is **8 B, 5.9%**. Gating it would
turn 2 variants into 4, each needing its own pack/unpack, its own WGSL reader and its own tier-table
row — a large combinatorial surface for 8 bytes. Cost: **136 → 144 (+5.9%)** FTLE-on,
**88 → 96 (+9.1%)** FTLE-off; ~+4 KB per quad at N=8, E+1=8; ~+8 MB against the quoted ~140 MB.

**Why inline and NOT a parallel buffer.** The word lives in its own buffer because it is **cold** —
appended only on branch-cut crossings, read only at resolve. **Closure is hot**: updated every step,
co-resident march state. The word's precedent does not apply, and moving closure out by analogy
would drag an extra binding onto the hot path for no benefit.

**The floor is precision-dependent, and this must be reported.** Closure bottoms out at **~1e-7 on
the f32 GPU path** and **~1e-16 on the f64 CPU path** — so an orbit closing to 1e-9 in the reference
reads as 1e-7 on the GPU. **That is saturation, not a lost orbit**, and it is the same class of
reportable limit as `t_max = ln(1/eps)/lambda`. Note the contrast is still ~7 decades against a
random IC's O(1) closure, so orbits remain unmissable at f32.

**One semantic that must be pinned:** closure is trivially 0 at `t = 0`, and the first chord past the departure threshold
is only just past it, so neither can be the minimum. The minimum starts once the shape has **departed** and **turned
back**. The shape has departed once `|n̂(t) − n̂(0)|` has first exceeded a stated threshold `δ_dep` on the shape sphere; it
has turned back at the first later sample whose chord is below the previous sample's. That sample is the first the minimum
takes, whatever its chord (it may be well above `δ_dep`: a run that left and is now returning); every later sample takes it
where its chord is below the minimum held. A run whose chord departs and never falls (it escapes, or is still on its first
outward excursion at the horizon) keeps the unset value. A minimum started at departure would read about `δ_dep` for
every run that leaves, whatever it did afterwards, and the closure field could not tell an ordinary run from an orbit.
The shape sphere is scale-free, so the rule is gauge-covariant by construction and the field inherits no scale; it is
not an absolute time. **`δ_dep` is set by measurement:** 0.025, provisional until the M3 gate, the geometric middle of the
gap between the figure-eight's first-return chords (at most 4.2e-4) and the generic fixtures' greatest chords (at least
1.52) (`fixtures/gates/delta-dep/REPORT.md`; the register's `delta_dep`). It decides which runs leave the IC's shape at
all: a chord that never exceeds it (rounding noise, the stable relative equilibria) never starts a minimum. Departure is
a latched fact, so it needs one bit per sample: `sample_descriptor` bit 15, `departed` (§2).

**No state beyond the registers and the bit.** The turn compares the sample's chord with the previous sample's, and the
march already holds the previous shape point (the readout's, which a resumed march recomputes from the stored
positions, bit for bit as the unbroken march's), so no previous chord is stored. "Has turned" is `closure_step ≠ 0`: a
taken minimum's step is a completed-step count, at least 1. The descriptor has no free bit and none is needed; the
payload's size and layout are unchanged.

**Before the turn:** the registers hold the minimum of an empty set: `closure_min` is `+∞` and `closure_step` 0. The
departed bit is set from departure, so it can be set while the minimum is unset; a reader tells the unset case by the
value's bits (or by `closure_step` 0), never by the departed bit and never by a float comparison. `+∞` is
`closure_min`'s unset value, as f16 `+∞` is `d_min`'s: the ledger declares it the field's sentinel, and a field view
draws it in the neutral "not yet" grey, not the invalid colour, which stays NaN's. Once turned, `closure_min` is finite.
A sample whose squared chord is not finite, tested on its bits, is no sample: it neither sets the departed bit nor
turns nor moves `closure_min` or `closure_step`, and the sample after it has no previous chord to turn from.

**Coordinate pipeline (resolves the "Jacobi" naming):** Jacobi coordinates (2 position + 2 momentum vectors, the minimal 8D symmetry-reduced set) are the **chart / IC** representation — where configurations are *defined*. The **integrator** works in **CoM-frame particle coordinates** (3 bodies) — where the force loop is direct (no per-substep Jacobi↔particle conversion; the potential depends on pairwise particle separations, which are ugly in Jacobi). Conversion happens **once at IC decode** (Jacobi → 3 particles). **After each step the state is re-projected to the CoM** so numerical error doesn't let the centre of mass drift. This re-projection is **part of the deterministic step** (integrate → project). Re-projection manages CoM position / total linear momentum; it **does not explicitly restore energy or `L_z`** — but note that subtracting the spurious CoM *velocity* removes bulk kinetic energy, so the projection **does numerically affect the evaluated energy** (and, in principle, `L_z`). The correct framing: the projection does not explicitly restore E or `L_z`; any change from removing accumulated CoM position/momentum drift **remains visible in the post-projection invariant diagnostics** (which is what those diagnostics are for).

> **Parity: the float trajectory is NOT bit-identical CPU↔GPU** (see the parity contract's Tier B/N/S model — this summarises).
> WGSL permits operation-specific floating-point error, FMA/fused ops, and binary16 subnormal flushing; JS uses f64; GPU backends differ. So promising bit-identical *particle state* across CPU and GPU is impossible. Split it:
> - **Binary parity (exact):** packed descriptors (except the departed bit, bit 15, Tier N/S with `closure_min`: parity contract § "Tier B"; 17 Nov 2026), the integer ticks (`t_end_step`, `t_dmin_step`), `total_substeps`, enum/`state` values, and the **word arithmetic** (integer mixed-radix) match bit-for-bit **given identical inputs and the same branch decisions** (parity contract Tier B): on one device and on the CPU always; across backends the branch decisions, and so these fields, may differ, and are compared structurally. These are the fields the cache/export machinery compares exactly on one device.
> - **Numerical parity (within declared tolerance):** particle state `r,p`, energy, `L_z`, and any trajectory-derived quantity must match within stated tolerances, **not** bit-for-bit.
> The high-precision locked inspector (f64 CPU) is a **higher-precision validation path** — its purpose is to *check* the GPU trajectory to tolerance, **not** to reproduce it bit-for-bit. (It is the *shared kernel* at f64: its value is **precision**, not independence — it shares source with the survey; the shared-bug-immune reference is the *separate* convergence integrator, `principia_validation_ground_truth_note.md` / Precision ring.) The re-projection being "on the parity surface" means it must be applied **identically in structure** (same operation, same order) on both sides so the *numerical* comparison is apples-to-apples — it does **not** mean the float results are bit-identical.

**Shared derived-time constants (NOT a mutable global):** the Welford time-only moments and step count are *derived*, not stored or barrier-shared — see §4.

**Precision rule (why each field is the width it is):**
- **f32, mandatory:** phase state and shadow (integration — f16 storage of a chaotic state injects rounding that chaos amplifies; empirically confirmed, §5); all summed accumulators `S, theta, mean_y, C_ty` (summing many terms in f16 loses the tail); `E_0, Lz_0` (subtraction operands for drift — f16 resolves O(1) energy to ~1e-3 = the drift magnitude, tested catastrophic).
- **f16, safe — but they are MONOTONE LATCHES, not "written once":** `d_min = min(d_min, d)`, `dE_max = max(dE_max, |ΔE|)`, `dLz_max = max(dLz_max, |ΔLz|)` — updated repeatedly during the march (absolute maxima / running min over the whole trajectory). Two precise semantics, pick one: **(a)** hold the latch in a **local f32** during the march and pack to f16 only when writing persistent state (one requantisation per persist boundary — preferred); or **(b)** accept repeated f16 requantisation at every resume/write. Either way, **threshold/suspect decisions must use the live f32 measurement, never the unpacked f16 latch** (the f16 latch is for display, not for control flow). *1 Nov 2026 (R-669, RQ-636 (a)):* "decisions" here are the march's control flow: a branch of the march reads the live f32 value, never an unpacked latch. The read-time suspect predicates (`drift_suspect`, `suspect_energy`, `suspect_lz`; § 5, REQ-INT-040), which run after the march, when no live value exists, read the stored latches, as the display does. Near a zero `E_0` the stored and the live reading can give different verdicts: for `|E_0|` below about 1.5×10⁻⁵ (2⁻²⁴/τ_E), one f16 subnormal step crosses τ_E (the physics review of PR #360); the floor `ε_E` limits it, and it is recorded, not hidden.
- **The drift latches' encoding (R-632, closing RQ-581 with its option (d), else (b)).** Linear binary16 floors `dE_max` and `dLz_max` near 6e-8, above the f64 path's drift. They take the 16-bit encoding TASK-M3-41 chooses for `dE_reg`'s halves against REQ-INT-106's measured drift (REQ-PAY-111); if TASK-M3-41 does not settle on one encoding for both halves, they take a log-encoded 16-bit form, in the same bits, so `packed_b` keeps its size (REQ-PAY-112). Control flow stays on the live value, as the rule above says. TASK-M3-41 settled on one form for both: `dE_reg`'s halves, `dE_max` and `dLz_max` are all the 16-bit `log16` form (§2), so the f16 wording below covers `d_min` alone, which stays f16.
- **f16 packing does NOT require the `shader-f16` feature.** `pack2x16float`/`unpack2x16float` take/return `vec2<f32>` and are core WGSL — available everywhere. The `shader-f16` extension is only needed for *native f16 types* (`f16` scalars/vectors), which this design does not use. So the f16-packed scalars are **not tier-gated** — no f32 fallback needed.
- **Pack requires clamp/canonicalise first:** `pack2x16float` gives an **indeterminate** result when an input is outside binary16's finite range (±65504). The packer must clamp or canonicalise before packing. **Failed-state contents are defined:** for `sim_failed`/`decode_failed` samples, the `dE_max`/`dLz_max` halves hold **0.0**, and the `d_min` half holds **+inf** (R-271, below) (0.0 is a canonical sentinel — the `state` field already marks the sample untrusted, so the scalar values are not read for those states; 0.0 is chosen over clamped-65504 or NaN so a stray read is visibly-null rather than plausibly-real or `isNan`-unreliable). Valid-state values are clamped to ±65504 before packing (a drift exceeding 65504 in normalised units is already pathological and the sample would be flagged). **`d_min` (R-271):** its unset value is f16 +inf (bits `0x7C00`), the minimum of an empty set: a failed sample's, and any sample's before its first step. A valid `d_min` below f16's smallest positive subnormal (2⁻²⁴ ≈ 5.96e-8) is stored as that subnormal, so 0.0 never appears. The packer writes the +inf and subnormal bit patterns itself, since `pack2x16float` is indeterminate outside the finite range and may flush subnormals. Readers test the unset value by its bits, not by a float comparison. A field view draws an unset `d_min` in the neutral "not yet" grey that `running` samples show (R-96, R-280): not the invalid colour, which stays NaN's, and not a place on the ramp.
- **Storage never holds NaN (R-79).** A blown-up sample stores the defined failed-state values, never the non-finite values that failed it; the failed-state value of each f32 field is the table below, written by one writer (`crates/kernel/src/driver/failure.rs`). A tier-absent (derived) field reads NaN at unpack (§5). Every colouring maps NaN or a sentinel to its invalid colour; debug fields show the literal stored values, and NaN still goes to the invalid colour.
- **A failure is a measurement (philosophy §4.3).** A march ends on its first non-finite step, read every step: on the state the step left, before the COM projection (so a `±∞` is read as itself, not as the NaN `∞ − ∞` makes of it), then on the projected state, then on the energy and `L_z` (a non-finite `E_0` or `Lz_0` at the IC fails before the first step, unless the IC is already a collision at t = 0, a real outcome). A regularised march's own finiteness test (integrator contract Part 2b, step 7) reports its cause to the same record. The sample is stored `sim_failed` with that cause (§2), counted like any outcome, and never dropped, masked or filtered by drift. The interval it failed in is not completed: `t_end_step` holds the last landing before it, and the Welford co-moments, `θ̃` and the closure registers are those of the landings before it; `total_substeps` counts every step taken, the failing one included.
- **The failed-state values.** Each f32 field of a failed sample, and of the FTLE tier's shadow. "Kept" means the value the march measured, where it is finite; the sentinel replaces it otherwise. No value in the table is NaN, and none is the non-finite value that failed the sample.

  | Field | `sim_failed` | `decode_failed` |
  |---|---|---|
  | `r`, `p` | the last finite state the march reached: a regularised march's step-7 exit stores the state it latched (integrator contract Part 2b, the dated line of 13 Nov 2026); any other failure stores the last state the cadence was handed and found finite, after its projection, the IC where no step was taken. Kept whole: where any of the twelve is not finite, all twelve are 0.0 | 0.0 |
  | `r_sh`, `p_sh` (FTLE tier) | the sample's stored `r`, `p` | the sample's stored `r`, `p` (0.0) |
  | `S` | `S_FAILED`, `Real`'s largest finite value (§5, R-972's mark) | `S_FAILED` |
  | `theta` | `θ̃` of the last completed interval (landing), kept; else 0.0 | 0.0 |
  | `mean_y`, `C_ty` | the Welford co-moments over the `n_land` completed intervals (from `t_end_step`, §2), kept; else 0.0 | 0.0 |
  | `E_0`, `Lz_0` | the IC's, kept; else 0.0 | 0.0 |
  | `closure_min` | the register as it stood (closure is tracked per step), `+∞` (unset) before departure, kept unless NaN; `+∞` where NaN | `+∞` (unset), `closure_step` 0, `_reserved` 0xFFFF |
  | `_nhat_lag_0`, `_1`, `_2` | the escape register as it stood, kept; else 0.0 | 0.0 |
  | `packed_b`'s `dE_max`, `dLz_max` (`log16`, R-632) | 0.0 | 0.0 |
  | `dE_reg`'s `dE_reg_final`, `dE_reg_max` (`log16`, R-605) | 0.0 | 0.0 |
  | `budget_bits` (R-603) | kept: the counts up to the failure; `budget_exhausted` is clear, since a march that failed ended non-finite, not on its budget | 0 |
  | `packed_a`'s `d_min` (f16) | `+∞`, unset (R-271) | `+∞`, unset |

  With them, in both states: `dmin_pair` 3, `t_dmin_step` 0 and `coll_floor` 0, unset as `d_min` is; `saturated`, the departed bit, `closure_step` and `budget_bits` are kept under `sim_failed`. A `decode_failed` sample takes no step, so every count is 0.
- **bf16:** nowhere — wrong precision/range trade for bounded normalised quantities (bf16 buys exponent range you don't need at the cost of mantissa you do), and not in web WGSL anyway.

**The payload as a function of `Real` (R-72; REQ-PAY-017, REQ-PAY-087).** The payload width is a function of the kernel's `Real`, never hardcoded to f32 (philosophy §7.1, §7.7). The struct
above is the f32 instantiation, the GPU's (canonical_spec §1 item 3). The one kernel source is instantiated at f32 and
f64 only (R-265), so the `SimState` structs are generated generic over `Real`, one layout per precision row.

**Which fields follow `Real`.** One rule: every f32 member of `SimState` is a `Real`, and every other member keeps its
width.

| Member | f32 | at `Real` of `w` bytes |
|---|---|---|
| `r`, `p`, `r_sh`, `p_sh` (phase state, shadow) | `array<vec2<f32>, 3>`, 24 B | 6 `Real`s each, `6w` |
| `S`, `theta`, `mean_y`, `C_ty` (accumulators) | f32 | `Real`, `w` |
| `E_0`, `Lz_0` (drift references) | f32 | `Real`, `w` |
| `closure_min` | f32 | `Real`, `w` |
| `_nhat_lag_0`, `_nhat_lag_1`, `_nhat_lag_2` (the escape rule's lagged `n̂`, march state) | f32 | `Real`, `w` each |
| `packed_a`, `packed_b` (descriptor, the f16 `d_min` and the `log16` latches `dE_max`, `dLz_max`) | u32 | u32, fixed |
| `times` (the u16 step indices `t_end_step`, `t_dmin_step`) | u32 | u32, fixed |
| `total_substeps` | u32 | u32, fixed |
| `budget_bits`, `dE_reg` (R-603's counters and flag, R-605's regularised drift latches) | u32 | u32, fixed |
| `closure_step`, `_reserved` | u16 | u16, fixed |
| `coll_floor_bits` (the collision floor's record, R-973) | u32 | u32, fixed |

Why: the phase state and shadow are the integration, and a wider `Real` is the point of the CPU path (canonical_spec
§1 item 3). The accumulators are sums, and the precision rule above (summing in a narrower type loses the tail) holds at
every width. `E_0` and `Lz_0` are subtraction operands for the drifts, so an f32 reference would floor the f64 path's
drift at f32's resolution. `closure_min`'s floor is precision-dependent (~1e-7 at f32, ~1e-16 at f64, above); it follows
`Real` so that one rule covers every float member. The packed words hold Tier B integer fields and display latches,
which do not depend on the float type (parity_contract Tier B), so they keep their bits. The word buffer
(`FreeGroupWord`, integer) is not `SimState` and is not generic.

**Layout at a `Real` of `w` bytes.** Members in the order above, each at its own alignment (`Real` at its alignment,
u32 at 4, u16 at 2); the struct aligned to 8, or to `Real`'s alignment if greater. As generated, `SimStateFTLE` stores
31 `Real`s and `SimStateBase` 19, then 24 B of u32s (`budget_bits` and `dE_reg` among them), 4 B of u16s and the
collision floor's 4 B u32, ending at `31w + 32` and `19w + 32`, a multiple of 8 at every width; then the lagged
register's three `Real`s, so the structs end at `34w + 32` and `22w + 32`; then the re-boot's two u32s, `_dmin_d2` and
`_march_bits`, ending at `34w + 40` and `22w + 40`: 176 / 128 B at f32, 312 / 216 B at f64, 584 / 392 B at DoubleF64,
each exactly its size, with no tail padding. Before the re-boot's two u32s they were `34w + 32` and `22w + 32`. Before the two u32s they were `34w + 24` and
`22w + 24`.
Tail padding, where a row has any, is declared, never implicit (R-86): a trailing `_tail` of `(size − end)/4` u32s,
empty at every row today.

**The f64 layout** (`w` = 8, aligned to 8), as generated:
- `SimStateFTLE`: `r` 0, `p` 48, `r_sh` 96, `p_sh` 144, `S` 192, `theta` 200, `mean_y` 208, `C_ty` 216, `E_0` 224,
  `Lz_0` 232, `packed_a` 240, `packed_b` 244, `times` 248, `total_substeps` 252, `budget_bits` 256, `dE_reg` 260,
  `closure_min` 264, `closure_step` 272, `_reserved` 274, `coll_floor_bits` 276, `_nhat_lag_0` 280, `_nhat_lag_1`
  288, `_nhat_lag_2` 296, `_dmin_d2` 304, `_march_bits` 308: **312 B**, no `_tail`.
- `SimStateBase`: the same less `r_sh` and `p_sh`, 96 B earlier from `S`: `coll_floor_bits` 180, the register at 184,
  192 and 200, `_dmin_d2` 208, `_march_bits` 212: **216 B**.
- Before the re-boot's two u32s (TASK-M3-21): the same without them, **304 B** and **208 B**.
- Before the two u32s (TASK-M3-41): every member from `closure_min` 8 B earlier, **296 B** and **200 B**.
- Before the lagged register (TASK-M3-12): `coll_floor_bits` 268, `_pad` 272, `_tail` 276 (one u32), **280 B**, and
  **184 B**.

The f64 layout is the CPU kernel's. It never crosses the GPU membrane, since the GPU is f32-locked (canonical_spec §1
item 3).

**The DoubleF64 stub row.** DoubleF64 is an unevaluated pair (hi, lo) of f64s: 16 B, aligned to 8. It is a precision row
of the ledger for the width function only. It has no `Real` impl, no kernel instantiation (R-265) and no arithmetic
(REQ-SYS-007), and its layout exists only as a row of the generated layout table: `SimStateFTLE` **576 B** and
`SimStateBase` **384 B** as generated, aligned to 8, with no tail (`34·16 + 32` and `22·16 + 32`); 568 B and 376 B
before TASK-M3-41's two u32s. Before the lagged register (TASK-M3-12) they were 528 B (524 used) and 336 B (332
used). A new instantiation
would be one more row, as philosophy §7.1 says, and the generator would not fork.

**The carried regularised state** (`kernel::driver::carried::Carried`; integrator contract Part 2a). One element per trajectory, in a buffer beside `SimState` at the trajectory's own index, as the word buffer is. `repr(C)`, no padding:

| Offset (f32 / f64) | Field | Type | Meaning |
|---|---|---|---|
| 0 / 0 | `x` | 14 × `Real` | the occupant's own numbers; under Heggie `Q₀, Q₁, Q₂` (6), `P₀, P₁, P₂` (6), `h`, the interval clock `t`; under logH `B`, `W`, the interval clock `t`, then eleven 0 |
| 56 / 112 | `steps` | u32 | the running total of the occupant's steps since `t = 0`, which its step budget reads |
| 60 / 116 | `re_registrations` | u32 | registrations made at a sync boundary after `t = 0` (integrator contract § "The profile gains a field") |
| 64 / 120 | `registered` | u32 | 1 once an occupant has registered into `x`, 0 before |
| 68 / 124 | `reserved` | u32 | 0 |

**72 B** at f32, aligned to 4; **128 B** at f64, aligned to 8. The floats' meaning is the occupant's that wrote them: the layout is the slot's, so logH's `B`, `W` and clock take the first three of the fourteen without a new layout (`kernel::regularisation::logh::carried_state`); its positions and momenta are the `SimState`'s own `r` and `p`, logH having no chart, and are not stored twice. The wrapper starts it all zero for a run from its IC, passes it into every `ADVANCE` call, and hands it back with the `SimState`; a resume reads both. Under a stepper alone nothing reads or writes it and it need not be allocated; under Aarseth–Zare only the count is written. It is CPU-side today: no GPU pass binds it yet, and binding it is a new buffer, not a change to `SimState`.

**`ICDescriptor` follows `Real` too (R-313).** The payload is `SimState` + `ICDescriptor`; the descriptor's float fields have the width of `Real`, and R-86's 64 B is its f32 instantiation (generation-root §3.6). Its f64 and DoubleF64 layouts are part of REQ-PAY-087's definition.

---

### Payload purity: what a re-boot reloads (TASK-M3-21)

A sample's stored `SimState` and carried buffer are a pure function of `(IC, sim key, t)` on one backend
(scheduler_contract Part 1): continuous march, catch-up in dispatches of any frame budget, eviction and re-boot, and any
visit order store the same bits (`kernel/tests/payload_purity.rs`). A dispatch's share of a march is whole sync
intervals: it starts and ends at a landing, never inside an interval. So everything the march keeps across landings is
either recomputed from the stored state or stored exactly, and a re-boot reloads it before its first step
(`kernel::driver::cadence`, "A re-boot"): the monitor's `E_0`, `Lz_0`, `packed_b`'s maxima and `dE_reg`'s last value;
the collision detector at the stored positions (so the first block's `N_sub` reads the stored state's `d²`, not
the IC's); `dmin_pair` and `t_dmin_step`; the escape register; the budget word's counts. Three things no stored word
held exactly, so the payload gained two u32s for them:

- **`_dmin_d2`**, the `d_min` latch's least `d²`. `d_min` is its `√` rounded to binary16, and a latch reloaded from
  that rounding sits off the true least `d²` by up to half an f16 spacing: a later step's `d²` between the two is
  latched by one route and not the other, so `dmin_pair`, `t_dmin_step` and `coll_floor` would fork with the persist
  boundaries (`kernel/tests/payload_purity.rs`' closing pair, split at every landing, forks under such a latch:
  the test's control).
- **`_march_bits`' two floor codes**: `coll_floor` is the larger of the near-firing code and the latched state's code,
  and the larger alone does not say what a later, smaller latched code gives.
- **`_march_bits`' `reported` bit**: whether `dE_reg` holds the regularised drift or the Cartesian one, which a
  regularised interval that takes no kept step cannot otherwise tell.

## 2. Bit layouts (the packed u32s)

### `packed_a` (u32)
```
 bit  31 ····························· 16 | 15 ························· 0
      └──────── d_min : f16 ───────────┘ | └──── sample_descriptor ─────┘
                                         |      (all 16 used)
```
`d_min = unpack2x16float(packed_a).y`. The descriptor occupies the low 16 bits, every one spent (bits 0–9, 10–14 `I_max` and 15 the departed bit by R-545 — §2); the `sd_*` accessors read `packed_a` directly. *Was:* "bits 0–9 used, 10–15 reserved — §2".

### `sample_descriptor` (low 16 bits of `packed_a`) — all 16 used
| Field | Bits | Width | Values / scale |
|---|---|---|---|
| `state` | 0–2 | 3 | **enum(6), mutually-exclusive**: 0 escape · 1 bounded · 2 collision · 3 running · 4 sim_failed · 5 decode_failed. **Codes 6–7 reserved** — a binary decoder treats **unknown non-running states as conservatively finished and untrusted** (forward-compat). `detail` meaningful when state ∈ {escape, collision, sim_failed, decode_failed} (enum below) |
| `detail` | 3–4 | 2 | **union keyed by state** — 4 codes per state. escape → body id (0–2), `3` = **triple ejection**; collision → pair id (0–2), `3` = **triple collision** — one rule, *3 means all three* (pending change 7); sim_failed / decode_failed → failure category |
| `saturated` | 5 | 1 | sticky — **`N_sub == N_max` occurred** in some block under `none` (substep cap hit; advance-and-flag, never terminates), or a regularised floor or entry-cap signal fired; the substep law counts only under `none` |
| `dmin_pair` | 6–7 | 2 | categorical(3) — which pair achieved `d_min` (pair id 0–2 per the map below, `3`=unset/invalid; latched, NOT from the word) |
| `last_symbol` | 8–9 | 2 | **final symbol of the free-group word**, cached from the append loop for O(1) fragment read (frozen codes `a=0, A=1, b=2, B=3`). Redundant with the sidecar word `W` (recoverable there only in O(length)); kept coherent by the march (§3). **No in-band "none" code** — validity gates on the sidecar `length`: meaningful iff `length ≥ 1 && length ≠ 127` (empty word → no last symbol; truncated → invalid, like every word-derived read). Written by `set_last_symbol` wherever the loop mutates `prev` (§3, §6) |
| `I_max` | 10–14 | 5 | **the Chazy latch `I_max`** (`principia_dd_chazy_final_motion.md` §6), log-quantised in half-octaves, 32 levels to 2¹⁶; a deliberate, versioned assignment like `last_symbol`'s (R-545, RQ-310), spent by TASK-M7-35 (REQ-PAY-105, REQ-PAY-106). The level `c` is the number of whole half-octaves `I_max` lies above the IC's `I_0`, `2^(c/2) ≤ I_max/I_0 < 2^((c+1)/2)`, saturating at 31 (`2^15.5` and above), decided on `(I_max/I_0)²` against the exact powers `2^c`; it decodes to its lower edge `I_0·2^(c/2)`, so level 0 is `I_0` and a decoded latch is never above the latch stored. The read side recovers `I_0 = M·R_0²` (`kernel::chazy::i_max_code`, `i_max_decode`). Raised at every internal step of the march, never by a shadow's; a resumed march takes the stored level as its floor and stores the greater of it and its own maximum's level, so a split march stores the uncut one's. A `sim_failed` or `decode_failed` sample's is 0 |
| `departed` | 15 | 1 | **the per-sample departed bit** (the closure minimum's departure latch), sticky: set at the first step whose chord `|n̂(t) − n̂(0)|` exceeds `δ_dep`, never cleared; a fresh sample's is 0. While it is clear, `closure_min` holds its unset `+∞` and `closure_step` 0; while it is set the minimum may still be unset, until the shape turns back (§1). |

*Was (before R-545):* "| *reserved* | 10–15 | 6 | `total_substeps_log2` derived at read from the exact `total_substeps` u32 (§1), not stored (a log accumulator is not resumable). Reserved, decode as zero, never opportunistically reused |". `total_substeps_log2` is still derived at read from the exact `total_substeps` u32 (§1), not stored (a log accumulator is not resumable).

> **`last_symbol` (bits 8–9) is a deliberate, versioned assignment — a binary-format version bump, not an opportunistic reuse of reserved space.** Bits 8–15 were held "decode as zero, never opportunistically reused"; spending 8–9 is a format change on the same footing as changing the frozen continuation table (§3) — every reader must agree on the new layout, so it carries a format-version change (automatic: the version is the ledger's content hash, R-36). The remaining 10–15 stayed reserved under the same rule until R-545 (RQ-310) assigned them on the same footing: 10–14 to `I_max`, 15 to the departed bit. The field is a *redundant cache* of the sidecar word's final symbol (§3): it adds no new physical information (the word `W` already determines it), only O(1) fragment access; a reader that ignores it loses only the cheap last-symbol read, never correctness.

*12 Nov 2026 (R-973):* the collision floor's per-sample byte (§1's dated line) takes no bit of `sample_descriptor`,
which has none free; its layout is TASK-M3-71's definition, a format change like `last_symbol`'s.

### `coll_floor_bits` (u32) — the collision test's floor (R-954, R-973; 13 Nov 2026, TASK-M3-71)
```
 bit  31 ································ 8 | 7 ············ 0
      └──────── reserved (decode as zero) ──────┘ | └─ coll_floor ─┘
```
| Code | Meaning |
|---|---|
| `0` | **not recorded**: a failed sample's (`sim_failed`, `decode_failed`; R-79), and any sample's before the collision test first reads it |
| `1 … 145` | the floor `2^(code − 41)`, `2⁻⁴⁰` to `2¹⁰⁴`: the largest over the test's near-firing states and the `d_min` state (integrator contract Part 7) |
| `146 … 255` | not written |

It is named `_bits`, not `_word`: no `SimState` member names the word, which lives in its own buffer (§0; REQ-PAY-025).
The flag an output reads is `r_coll < 2^(code − 41)`, from the sim key's `r_coll`, exactly, at read; it is not stored
(§5). The format change is versioned as `last_symbol`'s was: the schema version is the ledger's hash (R-36).

> **`bounded` (state 1) is a FINITE-HORIZON classification, not a proof of permanent boundedness.** It means: neither escape nor collision occurred **within horizon `T`** (which lives in the sim key). Permanent boundedness is (in general) **not decidable** for the three-body problem — no finite integration can certify it — so `bounded` is the standard field term for "survived to `T`" and carries no claim about `t > T`. This is not a limitation being papered over: finite-horizon outcome *is* the only well-posed classification the system admits. Consequences: basin fractions, ML labels, and quad impurity are all "at horizon `T`"; cross-horizon comparison must account for `T` (the sim key carries it, so a single dataset is automatically horizon-consistent). The UI may render `bounded` as "bounded over the selected horizon." The term stays `bounded` (literature-standard — Lehto et al. etc.); it is not renamed to `survived_horizon`, which would fix nothing (the same might-escape-later caveat applies) while breaking legibility with the field.

**`detail` failure enum — `decode_failed` is DECODER-ONLY (a valid t=0 terminal is NOT a decode failure):**
- **`sim_failed`** (state 4, numerical breakdown *during integration*): `0` = NaN in state; `1` = Inf/overflow in state; `2` = non-finite derived quantity (energy/force blew up); `3` = reserved. *13 Nov 2026 (R-1000, RQ-806 (iii)):* a regularised march whose own state goes non-finite, its stored state the latched last finite one, writes by cause: `2` where its step size went non-finite, otherwise `0` or `1` read on the first non-finite regularised state (0 if any component is NaN, else 1).
  **The codes against the integrator contract's failure modes** (cross-checked, TASK-M3-18): a state that goes non-finite on a step, read on the state the step left before the projection, is `0` (a NaN in it) or `1` (a `±∞`, no NaN); a finite state whose energy or `L_z` is not finite, the IC's included, is `2`; a regularised march's step-7 exit is `2` where the step size was not finite, Heggie's and logH's non-finite entry rate included (an entry size that is not finite), otherwise `0` or `1` on the state the test rejected. Not failures, so no code: the step budget spent (`running` with `budget_exhausted`, R-603), the substep cap (`saturated`), a `dt_max` step skipped on its bits, and a shadow whose sum goes non-finite (`S_FAILED`, R-972). One mode the contract's rule reads differently from its cause: a step of size 0.0, finite, on a state whose force is infinite (logH's TTL mode at coincident bodies) gives a NaN state, so it reads `0`, not `2`.
- **`decode_failed`** (state 5, **the chart/decoder could not produce a valid physical IC** — nothing to do with dynamics): `0` = non-finite decode output; `1` = degenerate configuration (e.g. exact zero-separation collinear); `2` = invalid mass construction (a mass → 0, mass-simplex boundary); `3` = other/reserved.
- **An unusable copy (R-633, closing RQ-604).** "Unusable copy" (`principia_dd_refinement_policy.md` §1) is
  `state ∈ {sim_failed, decode_failed}` (codes 4 and 5) or `budget_exhausted`: a bit test on `sample_descriptor`'s
  `state` and on `budget_bits`'s sticky `budget_exhausted` bit 0 (§2's `budget_bits`; R-603, REQ-PAY-110).
  No other flag or code means it, and no new field carries it.
- **Which `DEGENERATE` reason writes which `decode_failed` code** (R-72; REQ-DEC-038): `principia_dd_decoder.md` §2's
  closed cause set maps `M01_TINY` to `2`; `NO_QUALIFYING_SEED` to `1`; `INVARIANT_INFEASIBLE`, `ENERGY_INFEASIBLE`
  and `ENERGY_UNSCALABLE` to `3`. No reason writes `0`: it is a non-finite decode output, which is not a reason.
- **Body and pair ids (R-22).** Bodies are 0-based (`0, 1, 2`), as the decode is. **Pair id `k` names the side opposite body `k`:**
  pair 0 = bodies (1, 2), pair 1 = (2, 0), pair 2 = (0, 1). Every consumer of `detail` (collision) and `dmin_pair` uses this map.
- **What a person reads (R-449).** The ids above are internal: the payload, `detail`, the pair map, the code, the WGSL
  and every machine-readable dump keep them 0-based. Everything a person reads is 1-based: legends, GUI labels, stain
  and preset names, tooltips, the Inspector, the dev GUI, figure and export captions, and docs prose describing what is
  shown call the bodies 1, 2, 3, and name a pair by its two bodies, smaller first, **never by its pair id**.

  | internal | shown as |
  |---|---|
  | body 0 / 1 / 2 | body 1 / 2 / 3 |
  | pair 2 = bodies (0, 1) | collision 1–2 |
  | pair 1 = bodies (2, 0) | collision 1–3 |
  | pair 0 = bodies (1, 2) | collision 2–3 |
  | collision `detail` 3 | triple collision |
  | escape `detail` 3 | triple ejection |

  An escape of body `k` (`detail` = `k`) reads "escape body `k + 1`". **One conversion function owns the mapping**
  (`state` and `detail` in, the display string out), with the body and pair names it is built from (a body index in,
  "body `k + 1`" out; a pair id in, its two bodies 1-based, smaller first, out), which `dmin_pair`'s legend, the
  Inspector and every per-body label use too; every human-facing surface goes through it (REQ-GUI-188). It is
  exhaustive over every `state` and `detail` value, so a new code fails the build until it has a display name. The
  states with no body or pair read by their names here, applied per R-369: "bounded", "running", and `sim_failed` and
  `decode_failed` with their failure category (`sim_failed` "NaN in state", and so on), a reserved `state` code as
  "reserved state 6" or "7". The same module names the outcome palette's classes (colour_composition §1.4), which
  the outcome legend and swatch labels take: the black class, which `bounded`, `running` and every failure share in
  the outcome view (R-446), reads "bounded / nothing yet", and each of the other eight reads as the function names
  its `state` and `detail` (applied per R-369). **Machine-readable exports** (CSV columns, JSON fields, `.raw` and `.prnq` dumps, the
  export decoder's columns, generation root §3.8) keep the 0-based ids, and their headers or schema say so: "body
  index, 0-based", and for a pair "pair id, 0-based; pair `k` is the side opposite body `k`" (REQ-GEN-036).
- **escape / collision** use `detail` as body id / pair id, and `3` means all three (triple ejection / triple collision, pending change 7). The old `3` = invalid sentinel is dropped. `detail` is written in the same operation as `state` and is meaningful only for `state ∈ {escape, collision, sim_failed, decode_failed}`, so an unwritten `detail` cannot occur without a wrong `state`, which the state field's own gating already catches. (`dmin_pair` keeps its own `3` = unset.)

> **A valid t=0 terminal is a real outcome, NOT a decode failure.** If a validly-decoded IC *begins* inside `r_coll`, that is a **collision outcome at step 0** (`state=collision`, `detail=pair`, `t_end_step=0`) — the decoder *succeeded*; the state is simply already-collided. Escape has no step-0 case: its settling test needs a window of history (R-29), so an IC that is already escaping is classified when its window completes (RQ-19). These must NOT be folded into `decode_failed` — doing so would undercount the collision/escape basins and inflate the failure diagnostics. `decode_failed` is reserved strictly for the decoder failing to produce a valid physical IC.

**Drift latches are ABSOLUTE maxima:** `dE_max = max_t |ΔE(t)|`, `dLz_max = max_t |ΔL_z(t)|`, `dE_reg_max = max_t |ΔE_reg(t)|` (in `packed_b` and `dE_reg`, `log16` — §2, held in f32 during the march). `d_min = min_t |separation|` (in `packed_a` high half). All monotone latches over the whole trajectory.

> **Why `total_substeps` is an EXACT u32, not the log proxy: resumability.** A log-compressed accumulator **cannot be incrementally updated**: `⌊log₂ Σ⌋ = 10` means `Σ ∈ [1024, 2047]` — the exact value is lost, so on a **cached-state resume** (a quad continuing its march from cached `SimState` at `t_cached`, which lockstep does) the next `⌊log₂(Σ + ΔΣ)⌋` cannot be computed from the stored exponent. Storing the **exact** running sum (in the otherwise-dead 4 B tail padding — free) makes it resumable. Proxy derived at read via `countLeadingZeros` (§6). **Dispatch guarantee:** `horizon_steps × N_max ≤ 2³²−1` (joint constraint, asserted at dispatch) so the counter cannot overflow.

### `packed_b` (u32)
```
 bit  31 ··················· 16 | 15 ··················· 0
      └─── dLz_max : log16 ────┘ | └─── dE_max : log16 ───┘
```
`dE_max = pb_dE_max(packed_b)`, `dLz_max = pb_dLz_max(packed_b)`: the two halves in `dE_reg`'s `log16` form (below;
R-632, REQ-PAY-112). Control flow never reads them: the march's branches read the live f32 latch (R-669). A failed
state's halves are 0.0. *Was:* linear binary16, read by `unpack2x16float`.

### `budget_bits` (u32) — the regularised integration floor (R-603; REQ-PAY-110)
```
 bit  31 | 30 ··········· 16 | 15 ··········· 1 | 0
     rsv | └── cap_hits ───┘ | └─ floor_hits ─┘ | budget_exhausted
```
| Field | Bits | Width | Meaning |
|---|---|---|---|
| `budget_exhausted` | 0 | 1 | **sticky**: the copy's step budget ran out (R-604): its `state` stays `running`, it is undetermined, finished (a later dispatch hands it back word for word, never marching it on), never discarded, never a physical outcome (R-563) |
| `floor_hits` | 1–15 | 15 | steps on which the separation floor `TINY` bound (integrator contract Part 6), saturating at `2¹⁵ − 1`, which then reads "at least" |
| `cap_hits` | 16–30 | 15 | steps whose per-step size asked for more than the interval's entry size (Part 6), saturating likewise |
| reserved | 31 | 1 | decodes as zero |

`saturated` (descriptor bit 5) is set when either count is non-zero (R-603). All zero under a stepper. Named `_bits`,
as `coll_floor_bits` is: no `SimState` member names the word (the plan's placeholder was `budget_word`). The counts are
15 bits each because a field declared `[0, 2¹⁶ − 1]` is read as a step index, drawn on `[0, horizon_steps]`.

### `dE_reg` (u32) — the regularised drift (R-605; REQ-PAY-111)
```
 bit  31 ················ 16 | 15 ················ 0
      └─ dE_reg_max : log16 ─┘ | └ dE_reg_final : log16 ┘
```
`dE_reg_final` is the regularised energy's drift where the march stopped, signed; `dE_reg_max` its greatest magnitude,
so `|dE_reg_final| ≤ dE_reg_max` reads back ordered (the form is monotone). Heggie's is Eq. 6 against `h`, Aarseth–
Zare's against its first registration's `E`, logH's against `E₀ = −B` (integrator contract Part 1). Under a stepper the
two energies are one and the halves hold the Cartesian drift. A failed state's halves are 0.0.

### The `log16` form (R-605, R-632)
One 16-bit value: bit 15 the sign, bits 0–14 the magnitude's code `c`. `c = 0` is 0.0; `c ≥ 1` is the f32 whose bits
are `(c − 1 + ((−96 + 127) << 8)) << 15`: an f32 with an 8-bit fraction, code 1 being `2⁻⁹⁶ ≈ 1.26e-29` and the
greatest, `0x7FFF`, `2³¹·(1 + 254/256) ≈ 4.28e9`. Encoding rounds the f32 bits to the 8-bit fraction, half up, on
integer operations only, so every backend gives the same code: a relative error at most 2⁻⁹. A magnitude below
`2⁻⁹⁶` is held as `2⁻⁹⁶`, never flushed to 0.0; one above the greatest code, `+∞` included, as the greatest; NaN as
0.0 (R-79). Chosen against the measured regularised drift (Heggie × RK4 on dd_integrator §5's tests 2 and 7: 2.1e-13
to 5.7e-13 at f64, 3.1e-5 to 6.5e-5 at f32), which linear binary16 (floor 6e-8) flushes to zero at f64; the floor
`2⁻⁹⁶` is the ledger's `log16_octave_lo`, hashed into the schema version.

### `times` (u32)
```
 bit  31 ··················· 16 | 15 ··················· 0
      └── t_dmin_step : u16 ───┘ | └── t_end_step : u16 ──┘
```
**Unsigned 16-bit ticks** — the *only* format. `t_end_step`, `t_dmin_step` and `closure_step` count ticks of `dt_step` (0.001 by default; `principia_one_march.md` § "Event times keep 0.001 resolution"). Past `T = 65535·dt_step` the tick stretches to `T/65535`, for storage only (no Q0.16 fallback; single meaning per bit pattern so cache/export decode never depends on external mode metadata).

**`t_end_step` normative meaning: the elapsed time in ticks, at all times.** The field is not "only meaningful at termination":
- **running:** the last landing, `n_land × M` ticks unstretched (advances at each landing);
- **terminal:** the time latched at terminalisation (stops advancing): a landing, or an off-grid stop in a regulariser's interval as `⌊t/tick⌋`; for escape, the landing it fires at, where the production loop ends (the pitfalls §2.4 checks march on in the validation harness only, on their own state);
- **initial:** 0.
Welford `n` (§4) is the landings completed, `n_land = ⌊t_end_step·tick/Δ_sync⌋` (`⌊t_end_step/M⌋` while the tick is `dt_step`), exact because an unlanded stop's tick is clamped into its interval: in interval `k`, `k·M + min(⌊t_local/dt_step⌋, M − 1)`, and past `T = 65.535` the same clamp into `[⌈kΔ_sync/τ⌉, ⌈(k+1)Δ_sync/τ⌉ − 1]`, landing `k` stored at the range's start. Raising `T` past 65.535 rescales the stored ticks, one integer operation per field, with no restart. The elapsed time, `t_end_step · tick`,  a chunk's next start and termination all read this one self-contained field, consistent with the `f(IC, sim key, t)` lifecycle (the payload carries its own clock, not an external playhead). The landing count itself is u32 and internal to the march.

`t_dmin_step` = the tick (`⌊t/dt_step⌋`) of closest approach (the old `t_dmin_frac`-needing-`t_end` form is gone — undefined mid-march). Display fraction derived with the `horizon_steps` uniform: `f32(t_end_step)/f32(horizon_steps)`, exactly 1 when `t_end_step == horizon_steps` and 0 when `horizon_steps` is 0 (§6). Exact ticks: exact on one device, and structural across backends (parity contract, three kinds of agreement).

> **The 16-bit tick adds no refusal; `T`'s own range is unchanged.** `horizon_steps` is the horizon in ticks, at most 65535; past `T = 65.535` (at the default `dt_step`) the tick stretches to `T/65535` for storage only, and integration and the landing and step counts are unaffected. The binary format stays single-meaning: the tick is a function of the sim key.

### `_reserved` (u16) — `θ̃`'s frozen pole reference (R-397)

`θ̃`'s pole hold (dd_integrator §3.7; R-389, R-392) stores a longitude on entering the pole disc
`√(n_u² + n_v²) < r_pole` and differences the exit longitude against it. The stored longitude persists across a
cached-state resume in `_reserved`, the u16 beside `closure_step` (§1), in **both** stored variants and at every
precision row (it is "u16, fixed", §1). No descriptor bit is used: the hold writes none; bits 10–14 are
`I_max`'s, which the cadence writes, and bit 15 is R-37's departed bit (R-545), which the closure writes, not the hold. *Was:* "No descriptor bit is
used; `sample_descriptor`'s bits 10–15 stay reserved." (R-545 spent bit 15 on the departed bit; TASK-M3-11.)

| Code | Meaning |
|---|---|
| `0 … 65534` | the reference longitude `c · 2π/65535` (mod 2π): steps of `2π/65535` over [0, 2π) |
| `0xFFFF` (65535) | **no reference**: outside the disc, and R-392's IC that starts inside it, until its first exit |

- **Encode** (on entering the disc, of the last longitude outside it, `λ = atan2(n_v, n_u)` ∈ [−π, π]): `λ' = λ`, or
  `λ + 2π` when `λ < 0`; `c = ⌊λ' · 65535/(2π) + ½⌋`, and `c = 65535` becomes 0 (the longitude 2π ≡ 0), so the encode
  never yields the sentinel.
- **Decode:** `c · 2π/65535`, less 2π when it exceeds π, so the reference lies in (−π, π) and the exit difference
  `exit longitude − reference` lies in [−2π, 2π], the domain `wrap` takes. 65535 is odd, so no code decodes to exactly
  π. `encode(decode(c)) = c` for every code, so a reference survives any number of resumes unchanged.
- **The constants.** The step count `theta_ref_steps` = 65535 and the sentinel `theta_ref_none` = 65535 are
  constants-register entries hashed into the schema version (generation-root §3.8; R-36), so the change of meaning
  changes the version, as `last_symbol`'s assignment did.
- **Lifecycle.** A fresh sample's `_reserved` is 0xFFFF, wherever its IC lies. Entering the disc from outside writes
  the code; the exit adds `wrap(exit longitude − decode(c))` and writes 0xFFFF back. So outside the disc it is always
  0xFFFF; inside, it is the entry's code, or 0xFFFF for R-392's IC that starts inside, whose first exit adds nothing.
- **"Inside the hold" is not stored.** A resumed march recomputes it from the current state, `√(n_u² + n_v²) <
  r_pole`, by the same test the uninterrupted march uses (dd_integrator §3.7). Inside with a code: a reference; inside
  with 0xFFFF: R-392's case; outside: unused.
- **One semantics, split or not.** The reference is quantised when it is stored, and every exit differences against
  the decoded code, whether or not the march was interrupted inside the hold, so `θ̃` and `_reserved` are
  bit-identical however the march is split into dispatches.
- **The quantisation.** The decoded reference differs from the stored longitude by at most half a step, `π/65535 ≈
  4.8e-5` rad, plus the encode's round-off at the kernel's `Real`, bounded by `4·ulp_Real(2π)` (1.9e-6 rad at f32,
  3.6e-15 at f64; the worst measured over evaluation orders is 9.4e-7 and 1.9e-15): `|decode(encode(λ)) − λ|`
  (mod 2π) `≤ π/65535 + 4·ulp_Real(2π)`, whatever order the encode and decode evaluate in, at most ~5e-5 rad of `θ̃`
  per pole passage. Steps outside the disc are not quantised.
- **Parity tier (parity contract §2).** `_reserved` is **not** Tier B, like `closure_step` beside it, which follows the
  float chord (parity contract § "Tier B"; 17 Nov 2026, `plan/DECISIONS-LOG.md`; *was:* "unlike `closure_step` beside
  it"): its code is rounded from the float longitude, a runtime transcendental, so it belongs to Tier N/S with `θ̃`. Given the same
  entry state, backends may differ by one code (cyclically, mod 65535: 65534 and 0 are neighbours); along a full
  trajectory the code follows `θ̃`'s Tier N/S envelope and may differ by more. Whether it holds the sentinel 0xFFFF
  or a code follows from the comparison-only disc test (`ρ² < r_pole²·I²`), formed at the kernel's `Real`, not
  position-quantised to f32: on identical stored state at the same `Real` it is Tier B across backends and must match
  exactly; across precisions (CPU-f64 against GPU-f32) it is a branch decision at the disc edge that may differ. The
  one-code allowance needs REQ-INT-086's `r_pole` above about 2e-3; the proposed 1e-2 satisfies it. R-433 confirmed
  1e-2 at the M1 gate, a constants-register entry provisional until M3. Within one
  backend and precision the field is deterministic, so a resumed march is
  bit-identical to an unbroken one (above).
- **The read side does not read it.** As a `_`-named member it has no ledger field entry: no read-side field, export
  field or catalogue view. It is march state, read only by the kernel. In the generated WGSL it is bits 16–31 of
  `closure_step_reserved` (R-343), for which no accessor is emitted.

---

### `_march_bits` (u32) — the re-boot's march bits (TASK-M3-21)

| Bits | Field | Meaning |
|---|---|---|
| 0–7 | `near` | the largest floor code of a pair near firing at a state the collision test read; 0 where none was |
| 8–15 | `latched` | the floor code of the `d_min` latch's pair and state; `coll_floor` is the larger of `near` and `latched` |
| 16 | `reported` | 1 once the occupant has reported a regularised drift: `dE_reg` then holds it, else the Cartesian drift |
| 17–31 | — | zero |

March state, read only by the kernel: `_`-named, so no ledger entry, field or view. A failed sample stores 0, as it
stores `_dmin_d2` 0: it is finished and never re-booted. `_dmin_d2` is the latch's f32 `d²` by its bits, at every
precision row (the detector's `d²` is position-quantised f32 at every `Real`).

## 3. The word buffer — `free_group_word`

Lives in the separate cold buffer (§0), one `vec4<u32>` per sample. Records **branch-cut crossings** (topological), not physical encounters — see terminology note below.

**Mixed-radix constraint packing — 76 symbols in 121 bits.** A symbol is one of the four F₂ generators `a/A/b/B`. A freely-reduced word can never have a symbol followed by its inverse (`aA/Aa/bB/Bb` cancel on append), so given the previous symbol only **3** of 4 continuations are legal → `log₂3 ≈ 1.585` bits/symbol. Pack as a mixed-radix integer built by the **Horner recurrence** (this is the recurrence-compatible definition — the earlier `d₀ + 4(e₁ + 3(e₂+…))` form was NOT compatible with the `3W+e` append and is corrected here):
```
W₁ = d₀                          // first symbol, base-4
W_{k+1} = 3·W_k + e_k            // each subsequent symbol, base-3 digit e_k ∈ {0,1,2}
```
closed form `W = d₀·3^(ℓ−1) + Σ_{k=1}^{ℓ−1} e_k·3^(ℓ−1−k)`. Capacity: 1 + ⌊(121−2)/log₂3⌋ = **76 symbols**.

**Bit budget — 121 bits reclaimed.** Payload spans all of `x, y, z` (96 bits) plus `.w` bits 0–24 (**25 bits**) = 121 bits. Truncation is **NOT** a separate flag bit — it is encoded as an **impossible length sentinel**: `length` (`.w` bits 25–31, 7 bits) holds 0…76 for valid words; **`length = 127` means truncated**. Valid lengths use only 0…76, leaving 77…127 as sentinel space. This frees the bit that a separate `word_truncated` flag would cost, giving the full 121-bit payload and 76 symbols.

**`.w` bit map:**
| Field | Bits (of `.w`) | Width |
|---|---|---|
| payload (high 25 bits of `W`) | 0–24 | 25 |
| `length` | 25–31 | 7 (0…76 valid; **127 = truncated** sentinel) |

(Payload low bits fill `x`, then `y`, then `z`, then `.w[0:24]`.)

**Continuation encoding MUST be a reversible permutation.** For cancellation-pop to recover the *new* previous symbol in O(1), the digit must select a permutation of the symbol set such that both directions exist:
```
next        = continuation_symbol(prev, e)     // forward: prev + digit → next symbol
prev_before = predecessor_symbol(next, e)      // reverse: next + digit → the prev it came from
```
This is arrangeable while still excluding inverse transitions (assign, per `prev`, the 3 legal next-symbols to digits 0/1/2 by a fixed bijection that is invertible given `next` and `e`). **Without this property, a cancellation-pop cannot recover the new final symbol without replaying the entire remaining word** — so the reversible-permutation continuation table is a hard requirement, not a convenience. Carrying the live 2-bit `prev` gives the *current* prev; the reverse table is what recovers prev *after a pop*.

**Append — the normative rule is the LENGTH CAP, not numeric overflow** (a 77-symbol word can have small numeric `W` when early digits are zero, so `push_would_overflow` cannot define capacity — it may remain a defensive assertion). Handles the empty and one-symbol edge cases explicitly:
```
if truncated:                       // length_raw == 127
    ignore later crossings          //   (word-derived quantities are already invalid — see below)
else if length == 0:                // first symbol
    W = symbol_code(s); prev = s; length = 1
else if s == inverse(prev):         // free reduction: pop
    if length == 1:
        W = 0; prev = INVALID; length = 0
    else:
        e_last = W mod 3
        W      = W div 3
        prev   = predecessor_symbol(prev, e_last)   // O(1) via reverse table (REQUIRES reversible perm)
        length -= 1
else if length == 76:               // AT CAPACITY — the normative truncation trigger
    length_raw = 127                //   sentinel; stop tracking
else:                               // push
    e = continuation_index(prev, s)
    W = 3·W + e; prev = s; length += 1
```
Multiply-add (`3W+e`) push / div-mod pop. Detection of a crossing runs per accepted substep (see the branch-cut adequacy note); the multiword arithmetic and word-buffer mutation occur **only when a crossing is detected**.

> **`last_symbol` cache (SimState `packed_a` bits 8–9, §2).** The march's live `prev` is a kernel-local — it evaporates when the kernel returns, so the fragment side (which only reads stored buffers) cannot see it, and decoding the final symbol out of the stored `W` is O(length). To give the frag O(1) access (for the animated last-symbol debug view — a per-pixel debug-catalogue field), the loop mirrors `prev` into the descriptor **every time `prev` changes** — after the push (`prev = s`) and after the cancellation-pop (`prev = predecessor_symbol(...)`): `packed_a = set_last_symbol(packed_a, prev)` (§6). This is one op on an already-resident word, fires only on a crossing, and leaves the append O(1) per crossing. On the empty-word case (`length = 0`, pop-to-empty) there is no last symbol; the field is not read (validity gates on `length`, §2), so it may hold any value. **`last_symbol` is a redundant cache, never a source of truth** — the sidecar `W` is authoritative; the two must be written coherently (same `(quad,sample,copy)` slot, same crossing) exactly as SimState[i] and word[i] must never desynchronise (§0). After truncation the loop stops appending, so `last_symbol` freezes at the cap value and is invalid alongside every other word-derived read.

> **Once truncated, word-derived quantities are INVALID.** After the cap, later crossings are ignored — but a later symbol *might* have cancelled a previously-stored one, and that is no longer tracked. So the retained value is a *prefix*, not the true reduced word, and reduced-crossing-count / any word derivation must be treated as invalid for truncated samples (the `state`/validity plumbing must surface this).

**Decode (at resolve/inspect — cold path):** O(length) sequential — pop the base-3 tail (`while depth: e = W mod 3; W = W div 3`), the residue is `d₀`, replay forward via `continuation_symbol`. Not random-access, but consumers read the whole word anyway.

**Small fixed shader tables:** `inverse(s)`; `continuation_index(prev,s)→{0,1,2}`, and 3 where `s = inverse(prev)` (R-307); `continuation_symbol(prev,e)→s`; **`predecessor_symbol(next,e)→prev`** (the reverse table — mandatory for O(1) cancellation-pop).

**NORMATIVE continuation table (FROZEN — part of the binary format; changing it changes the meaning of every stored word).** Symbol codes `a=0, A=1, b=2, B=3`; `inverse = [1,0,3,2]`. The three digit-maps are permutations of the symbol set that each exclude the inverse of `prev` (verified: no continuation equals `inverse(prev)`; each digit is a permutation ⇒ `predecessor` is well-defined; the 3 digits cover exactly the 3 legal continuations):

| prev | digit 0 | digit 1 | digit 2 | (excluded = inverse) |
|---|---|---|---|---|
| `a` | `a` | `b` | `B` | (`A`) |
| `A` | `A` | `B` | `b` | (`a`) |
| `b` | `b` | `a` | `A` | (`B`) |
| `B` | `B` | `A` | `a` | (`b`) |

As arrays (`next = cont_symbol[digit][prev]`):
```
inverse       = [1,0,3,2]
cont_symbol[0]= [0,1,2,3]   // digit 0 = identity
cont_symbol[1]= [2,3,0,1]   // digit 1
cont_symbol[2]= [3,2,1,0]   // digit 2
```
**Each permutation is self-inverse** (an involution), so `predecessor_symbol[e] == cont_symbol[e]` — the *same* table serves both forward (`prev,digit→next`) and reverse (`next,digit→prev`), and `continuation_index` is derived by inverting `cont_symbol` (`continuation_index[prev][next]` = the digit `e` with `cont_symbol[e][prev]==next`). **The Rust kernel/host and the WGSL fragment side MUST use this identical generated table** — it is frozen in the Rust layout definition (emitted to both targets) and any change is a binary-format version change: the table is hashed with the ledger (R-36), so the change is automatic.

**`continuation_index` at the inverse holds 3 (R-307).** Of its 16 cells, the derivation fills 12; the four where `next = inverse(prev)` have no digit, since no continuation equals the inverse, and the append never reads them (it pops before it pushes). They hold **3 ("invalid")**, which is no digit, as `dmin_pair`'s 3 means unset/invalid (§2). The whole table, frozen with the rest (`continuation_index[prev][next]`, derived from `cont_symbol` above):
```
continuation_index[0]= [0,3,1,2]   // prev a: a→0, A (inverse)→3, b→1, B→2
continuation_index[1]= [3,0,2,1]   // prev A: a (inverse)→3, A→0, b→2, B→1
continuation_index[2]= [1,2,0,3]   // prev b: a→1, A→2, b→0, B (inverse)→3
continuation_index[3]= [2,1,3,0]   // prev B: a→2, A→1, b (inverse)→3, B→0
```

**The table functions are total: each input is `debug_assert!`-ed < 4, then masked to 2 bits (R-321, amending R-319).** Each table function (`inverse`, `continuation_symbol`, `predecessor_symbol`, `continuation_index`), in Rust and in WGSL, reads its table at `input & 3`; a Rust debug build given an input ≥ 4 fails a `debug_assert!` first (WGSL has none). So no out-of-range return value exists: an input ≥ 4 reads the cell at `input & 3`. `continuation_index` returns 3 ("invalid") only for its four inverse cells (R-307). The digit argument of `continuation_symbol` and `predecessor_symbol` is defined for 0–2: it is `debug_assert!`-ed < 3, then clamped with `min(d, 2)` (R-324), so a digit ≥ 3 reads the digit-2 row in a release build and in WGSL; no table row is added.

**Length / truncation accessors (do NOT expose 127 as a crossing count):**
```
fn fgw_length_raw(w:vec4u)->u32     { return extractBits(w.w, 25u, 7u); }        // 0…76 valid; 127 = truncated
fn fgw_truncated(w:vec4u)->bool     { return fgw_length_raw(w) == 127u; }
fn fgw_retained_prefix_length(w:vec4u)->u32 { return select(fgw_length_raw(w), 76u, fgw_truncated(w)); } // clamps sentinel
```

> **Terminology (physical precision).** The word is generated by **branch-cut crossing** events (the shape trajectory crossing a cut on the shape sphere), detected by sign-checking during the march — *not* by physical close-encounter events (though the two often coincide). So: "append on branch-cut crossing," and **`fgw_length` = reduced topological crossing count / reduced word length**, NOT "encounter count." Free reduction means it counts *net* crossings (a cross-and-immediately-recross cancels). The loose term "encounter count" is convenient but physically imprecise — use the topological name.

> **Crossing detection must be topologically adequate, and ordering must be chronological.** Detecting "once per macro-step" can **miss** two crossings within one macro-step, a cross-and-recross, or crossings during a rapidly-resolved close approach. **Crossing detection must run at every accepted adaptive substep** (the word-buffer *mutation* stays event-only/cold, but *detection* is substep-granular), OR the topology contract must prove each tested segment holds ≤1 crossing. **Simultaneous crossings must be ordered chronologically, not by fixed cut-ID:**
> 1. For each cut whose signed-distance endpoints change sign over the segment, estimate the crossing fraction `τ = d₀ / (d₀ − d₁)`.
> 2. **Sort crossings by increasing `τ`** (geometrically-meaningful chronological order within the segment).
> 3. Use a **fixed cut-ID priority only as a tie-break** when `τ` values are equal within a defined tolerance.
>
> A fixed priority alone is deterministic but does *not* preserve the true crossing order near the cuts' shared endpoint, which would corrupt the word. The `τ`-sort gives the right order *and* a deterministic fallback.
> **Endpoint-exactly-on-a-cut: half-open sign convention** (fixed, to avoid duplicate/missed crossings): count a transition as a crossing iff **`negative → non-negative`** (i.e. `d < 0` then `d ≥ 0`); the reverse (`non-negative → negative`) is the other direction — the convention must be fixed and identical CPU/GPU. Word *content* is only as deterministic as these detection branches (Tier-L/Tier-B, parity contract): binary word parity is tested for trajectories away from the numerical-ambiguity band, or under a fully-specified quantised comparison. Specify the `τ`-sort, tolerance, and sign convention in the integrator contract.

**Regime justification (why the extra compute is plausibly cheap — a hypothesis, not a settled fact):** the split is motivated by reducing persistent memory and avoiding loading unused symbolic data on the hot path — true regardless of the bottleneck. The stronger claim that the extra mixed-radix arithmetic is *free* rests on the march being bandwidth-bound, which **depends on dispatch granularity and is unconfirmed**: if one invocation runs many substeps with state held in registers and writes once, storage traffic is per-*dispatch* not per-substep, and the integration may be arithmetic-, transcendental-, occupancy-, or register-pressure-bound instead. Either way the mixed-radix cost is off the hot path (append per-crossing, decode at resolve/inspect). **Phrase as: expected to reduce storage traffic and working-set pressure; confirm the actual bottleneck and any register spilling by measurement.**

---

## 4. Welford diffusion (streaming regression)

Slope of spread `y` on time `t` (the diffusion coefficient), computed as **centered co-moments** — stable, no catastrophic cancellation (unlike raw moments `Σt,Σt²,Σy,Σty,Σy²` whose slope `(nΣty−ΣtΣy)/(nΣt²−(Σt)²)` subtracts large near-equal products).

**Indexing convention (fixed, normative):** `n_land = 0` at the initial state; sample `y` **at each landing on a sync boundary**; sample times are `h, 2h, …, nh` where `h = Δ_sync`, for every pair; **`n = n_land`** (the landings completed, *after* the current one).

**What `y` is, per sample (definition, R-72; REQ-PAY-073).** `y` is the squared chord on the shape sphere between the
sample's shape now and its shape at the IC:
```
y_k = ‖n̂(r_k, m) − n̂(r_0, m)‖²  =  (u_k − u_0)² + (v_k − v_0)² + (w_k − w_0)²      // y_k ∈ [0, 4]
```
- `n̂(r, m) = (u, v, w)/I` is the shape-sphere point of dd_integrator §3.7 (Montgomery's map of the mass-weighted
  Jacobi vectors; the derived `n` of §5), a unit vector.
- `r_k` is `SimState.r` at landing `k` (`k = 1 … n`, post-projection, the state the next interval starts from); `r_0` is the IC's decoded positions; `m` is the sample's masses (`ICDescriptor`'s `m0, m1, m2`).
- `n̂(r_0, m)` is not stored: the march derives it from the sample's own IC, as closure's `n̂(0)` is (§1). An
  interval that a terminal cuts short is not completed, so it takes no sample, and `n = n_land` (from `t_end_step`, §2)
  counts the samples taken.
- So `y` is `|n̂(t) − n̂(0)|²`, closure's distance squared: rotation and scale are quotiented out, so `y` is
  dimensionless and inherits no gauge. It is `0` at the IC's own shape, `4` at its antipode, and `2` on average over
  the sphere.
- Consequently `mean_y ∈ [0, 4]`, the time-average of `y` over the samples `h … nh` (its ledger range, REQ-PAY-098).
  The slope `C_ty / C_tt(n)` is the least-squares rate at which the shape departs from its start, in units of
  1/time. It is signed: positive while the shape spreads away from the IC's, negative while it returns toward it (an
  orbit closing), and near 0 for a shape that stays put.
- The sphere is compact, so `y` saturates near its mean of 2 once the shape has spread over the sphere. The slope
  therefore measures spreading on the window's own timescale, and a shape that has mixed early in the window reads a
  smaller slope than one still spreading at its end.

**The time-only moments are DERIVED, not a mutable shared global.** An earlier draft had one invocation update shared `n, mean_t, C_tt` and broadcast to all samples per landing — **impossible in a GPU dispatch** (synchronisation is workgroup-scoped; no dispatch-wide barrier to publish a global mid-dispatch — the same on Rust → SPIR-V as it was on WGSL). No mutable global is needed: samples are taken once per landing, uniform at `h = Δ_sync` for every pair. For uniform sampling the time-only quantities are **closed-form**:
```
n       = n_land                              // ⌊t_end_step·tick / Δ_sync⌋ (§2)
mean_t  = (n+1)·h / 2                          // mean of t_1..t_n = h,2h,…,nh
C_tt(n) = h² · n(n²−1) / 12                    // Σ(t_i − mean_t)²  — independent of start offset
```

**Per-sample update — the covariance term uses the deviation from the OLD (pre-insertion) time mean**, `δ_t = t_n − mean_{n−1}`, which for uniform sampling is **`δ_t = 0.5·n·h`** (NOT `t_n − mean_n`; using the post-insertion mean gives a systematically wrong `C_ty`):
```
// PER-SAMPLE, at the landing that makes the count = n_land (= n):
let n_f     = f32(n_land);            // count AFTER this landing
let delta_t = 0.5 * n_f * delta_sync; // t_n − mean_{n−1}, h = Δ_sync  (OLD-mean deviation — the Welford cross-term)
let delta_y = y - state.mean_y;
state.mean_y += delta_y / n_f;
state.C_ty   += delta_t * (y - state.mean_y);   // OLD time-dev × NEW y-dev

// READ-TIME (any playhead, or terminal):
// C_tt(n) = h²·n(n²−1)/12 ; slope = C_ty / C_tt(n)
```
Per-sample state: **`mean_y, C_ty`** (2 × f32, in `SimState`). No shared mutable state. Must stay f32.

> **`n < 2` guard.** `C_tt(0) = C_tt(1) = 0` (zero or one time-point has no time-variance). The read accessor **must return an invalid slope (NaN, R-245), not divide by zero** — e.g. `slope_valid = (n ≥ 2)`, and NaN when `n < 2` (R-245: no `−1` marker).

> **Terminal-sample subtlety.** A latched (terminated) sample stops at *its* terminal step, so its denominator uses **its own `n = n_land`** (exact from `t_end_step`, §2), not the current playhead — handled by construction since `n` is derived per-sample from `t_end_step`, and `C_tt` is evaluated at *that* `n`.

> **`(mean_t, C_tt)` for a non-uniform schedule** → a small read-only **precomputed prefix table** indexed by `n`, replacing the closed form. Still no barrier, still no mutable global.

---

## 5. Derived — computed at read, NOT stored

Everything that is a function of stored state is a shader helper, zero storage:

> **This derive-at-read design also gives the shader interface tier-uniformity for free (lowering Part 3a).** Because `ftle`, `ensemble_spread`, and the like are *computed* from stored state rather than stored, their "presence" is just whether the accessor computes a value or returns a **NaN sentinel** — which costs zero bytes. So the read-side `SimState` type is **fixed across all tiers** (built-in and custom shaders read `sample.ftle` by plain field access at every tier); a tier that bakes the *expensive state* out (the shadow trajectory, the word buffer — the ensemble copies are not baked, just not dispatched, R-102) makes the corresponding read-side field return NaN, with a baked `has_<feature>` const for authors who want to branch. No struct-shape change, no memory inflation, no getter pattern. The memory-motivated stored-vs-derived split is what makes the interface uniform.

| Derived quantity | From | Note |
|---|---|---|
| `ftle` | `S_final / (t_end_step · tick)` — see FTLE note | **NOT simply `S/t`**: `S` only contains growth through the last *completed* renormalisation, so at read the **partial interval must be finalised** first. Validity conditional (§6 `ftle_valid`); reads NaN whenever `ftle_valid` is false — `t_end_step = 0` or no completed renorm included — never 0/0 or a value beside a false flag |
| `diffusion_slope` | `C_ty / C_tt(n)` | `C_tt(n)=h²n(n²−1)/12`. **Invalid for `n < 2`** (`C_tt=0`) → reads NaN (R-245), never divide-by-zero (§4, §6) |
| `orbit_count` | `⌊|theta| / 2π⌋` | winding count |
| `retrograde` | `theta < 0` | winding sense |
| current drift `ΔE` | `H(r,p) − E_0` | cancellation-tolerant (feeds thresholds/display); threshold uses live f32 |
| current drift `ΔLz` | `L_z(r,p) − Lz_0` | ditto |
| regularised drift (R-605) | **stored, not derived:** `dE_reg`'s two `log16` halves (§2), `dE_reg_final` (signed) and `dE_reg_max`, read by `dr_dE_reg_final` and `dr_dE_reg_max` | the suspect predicate (`suspect_energy(dE_reg_max, E_0, ε_E)`) and the drift view read it, and the Cartesian `ΔE` above and `dE_max` are diagnostic only, read only from runs that did not stop at an event (`kernel::payload::drift`); the stored state is Cartesian, so the regularised energy cannot be derived here. With regularisation off the two energies are one and `dE_reg` holds the Cartesian drift. A run that stopped at an event (escape or collision) draws as now, its readout saying "stopped at event" (REQ-PAY-111, REQ-TOOL-219) |
| reduced crossing count | `fgw_reduced_length` — **valid only if `fgw_reduced_length_valid`** | **net branch-cut crossings** (free reduction); **INVALID for truncated samples** (later cancellations untracked after the cap — §3). `fgw_retained_prefix_length` (=76 when truncated) is a debug/export quantity, NOT the reduced count; never expose `127` |
| `r_coll` below the collision test's floor (R-973) | the sim key's `r_coll` and `coll_floor`: `r_coll < 2^(coll_floor − 41)`, exactly | read on the host from the sim key, where `r_coll` is (13 Nov 2026, TASK-M3-71); `coll_floor = 0` reads no flag (§2; integrator contract Part 7) |
| `total_substeps_log2` | `total_substeps` (exact u32) via `countLeadingZeros` | complexity proxy derived at read, not stored (§2) |
| `n` (shape) | `shape(r)` or `shape(r, masses)` | current shape-sphere point (`r` mass-weighted, or pass masses); NOT `shape(r,p)` |
| chart position at the playhead (R-542) | `r, p` at the playhead (or the pixel's own IC, at `t = 0`), the `ICDescriptor`'s masses and the target chart, through the encode, the target chart's projection and its quotient fold (`principia_state_map.md` SM1, SM2) | the Chart position node's `point⟨q⟩` and its four-result status (state map SM5); stores nothing, adds no field, accumulator or kernel change; a target other than the view's chart, and the chart it reads, wait on RQ-489 |
| current substep count | live read off the march | animated integrator-effort heatmap (Part-5 live view) |

**The Chazy final-motion fields** (`chazy_class`, `chazy_final`, `chazy_status`, `chazy_structure`, `chazy_q`) are derived here too, from the live state, the masses, `E_0`, `R_0` and one running latch, `I_max` (R-442; `principia_dd_chazy_final_motion.md` §5–§6). `I_max` is stored in §2's descriptor bits 10–14, log-quantised in half-octaves (R-545, RQ-310). `chazy_class` is the Rust read side's function of those inputs (`kernel::payload::generated::read_side::chazy_class`, the one rule `kernel::chazy`); `R_0` is the caller's, from the decoded IC, since no stored field holds `I_0`. Its WGSL twin and the other four fields come with the Chazy stains. *Was:* "Where `I_max` is stored is open: the spec proposes §2's reserved descriptor bits 10–14, which this file holds reserved (RQ-310)."
R-443 adds `chazy_escaper` and `chazy_qk[k]`, from the live state and the `ICDescriptor`'s masses alone; they store nothing and need no latch (drill-down §5.6).

> **FTLE denominator — finalise the partial renormalisation interval.** The Benettin sum `S` accumulates `log(δ/δ₀)` **only at renormalisation boundaries**. If renorm occurs every `M_renorm` steps and a sample reads/terminates at a step that is *not* a boundary (renorm every 16, terminate at step 30), `S` contains growth only through step 16 — dividing by the full elapsed `30·h` gives a systematically **too-small** FTLE. The contract **finalises the partial interval at read/terminalisation**:
> ```
> S_final = S + log(δ_current / δ₀)              // fold in the unfinished interval's growth
> ftle    = S_final / (t_end_step · tick)          // FULL elapsed time, the latched time in ticks
> ```
> (Alternative — ignore the partial interval and divide by `N_renorm · M_renorm · h` — is rejected: it discards real growth and makes the denominator not simply the elapsed time.) `completed_renorms` need not be stored under a uniform schedule: `completed_renorms = n_land / n_renorm`, `n_renorm` in landings (derived). `ftle_valid` requires `completed_renorms > 0` (§6). `ftle` reads NaN whenever `ftle_valid` is false, with no sentinel: at `t_end_step = 0`, where the quotient is 0/0 (`ftle_valid`'s `n > 0` clause), and before the first completed renorm alike, so no consumer sees a value beside a false validity flag (the form `diffusion` has).

*12 Nov 2026 (R-972; TASK-M3-14's mark, applied per R-369, under physics review):* once a shadow's finalised sum
`S + log(δ_current/δ₀)` is non-finite, the sample stores `S = S_FAILED`, `f32::MAX` (bits `0x7f7f_ffff`; `f64::MAX` at
f64), and `r_sh`, `p_sh` its own `r`, `p`: failed-state values, never NaN (R-79). A real `S` stays far below it
(`|S| ≤ 65535 · 103 ≈ 6.8e6`: at most one renorm per interval, each `|log(δ/δ₀)| ≤ 103` for finite nonzero f32 `δ`
and `δ₀` in `[1e-6, 1e-2]`), so the mark is derived from `S` alone, with no new field or bit; §6's `ftle_valid` reads
it by its bits (`S_FAILED_BITS`). *Was:* no failed-state value for `S`.

> **`enc_01/02/12` and `dominant_pair` — MOVED to a separate symbolic-dynamics contract (`principia_symbolic_dynamics_contract.md`), no longer a payload blocker.** These are **not** an authoritative derivation and do not belong in the storage-layout spec: a two-generator (`a/b`) word does not yield three pair-tallies by a symbol histogram — attribution requires the generator↔cut convention, the punctured-sphere relation, and a deterministic third-pair algorithm. That is a topological-dynamics problem, not a payload-bits problem. The payload stores the word (§3); *interpreting* it into pair tallies is specified in the symbolic-dynamics contract. (`dmin_pair` is a *stored* latched fact and is unaffected.)

**Removed from storage entirely** (were eager-era fields): `arc_length_n` (weak/redundant); peak substep (`saturated` + live read replace it); `ftle_valid` (removed as a stored bit; validity is a DERIVED helper — conditional on tier/state/n/renorms, NOT unconditionally true); `energy_drift`/`Lz_drift` current (derived); `orbit_count`/`retrograde`/`encounter_count`/per-pair tallies/`dominant_pair` (derived); ensemble spread (a resolve-stage footprint quantity, not per-sample); the entire `trajectory_stats` u32 (fields derived or moved); `timeout` state (merged into `bounded` — reaching horizon without escape/collision IS bounded).

---

## 6. Accessors (illustrative of generated output; source is the Rust layout definition — emitted as Rust for the kernel/host and WGSL for the fragment side)

```wgsl
// sample_descriptor (read from packed_a low half — all 16 bits used: 0–9, 10–14 I_max, 15 departed, R-545)
// Was: "bits 0–9 used; 10–15 reserved" (TASK-M3-11 spent bit 15, TASK-M7-35 bits 10–14)
fn sd_state(w:u32)->u32               { return extractBits(w, 0u, 3u); }
fn sd_detail(w:u32)->u32              { return extractBits(w, 3u, 2u); }
fn sd_saturated(w:u32)->bool          { return extractBits(w, 5u, 1u)==1u; }
fn sd_dmin_pair(w:u32)->u32           { return extractBits(w, 6u, 2u); }

// last_symbol — packed_a bits 8–9; cached final word symbol for O(1) frag read (codes a=0,A=1,b=2,B=3).
// No in-band "none": meaningful iff length>=1 && length!=127 (empty → no symbol; truncated → invalid).
// `len` is fgw_length_raw(word_buffer[i]) from the SIDECAR (§3) — validity is gated on the word, not packed_a.
fn sd_last_symbol(w:u32)->u32          { return extractBits(w, 8u, 2u); }
fn sd_last_symbol_valid(len:u32)->bool { return len >= 1u && len != 127u; }
// SETTER — kernel-side, mirrors `prev` into the descriptor on every append (§3). Preserves bits 0–7 and d_min (16–31).
fn sd_set_last_symbol(pa:u32, sym:u32)->u32 { return insertBits(pa, sym, 8u, 2u); }

// I_max — packed_a bits 10–14; the Chazy latch's level in half-octaves above I_0 (R-545). Decoded at read, I_0·2^(c/2).
fn sd_I_max(w:u32)->u32                { return extractBits(w, 10u, 5u); }

// State predicates — "finished" (stop marching) is DISTINCT from "resolved outcome" (a real result).
// sim_failed/decode_failed are FINISHED but NOT resolved outcomes. NEVER gate re-dispatch on
// is_resolved_outcome — a failed sample would be re-marched forever. Use is_finished for "stop marching".
fn sd_is_resolved_outcome(w:u32)->bool { return sd_state(w) <= 2u; }   // escape/bounded/collision
fn sd_is_running(w:u32)->bool          { return sd_state(w) == 3u; }
fn sd_is_failed(w:u32)->bool           { return sd_state(w) >= 4u; }   // sim_failed/decode_failed (+reserved 6/7)
fn sd_is_finished(w:u32)->bool         { return !sd_is_running(w); }   // scheduler: stop marching iff finished

// complexity proxy — DERIVED from the exact total_substeps u32 (NOT a descriptor field)
fn total_substeps_log2(total:u32)->u32 { return select(0u, 31u - countLeadingZeros(max(total,1u)), total > 1u); } // max() avoids unsigned underflow in the unused branch

// f16-packed scalars (unpack2x16float → vec2: .x low 16, .y high 16)
fn pa_d_min(pa:u32)->f32              { return unpack2x16float(pa).y; }
fn pb_dE_max(pb:u32)->f32             { return unpack2x16float(pb).x; }
fn pb_dLz_max(pb:u32)->f32            { return unpack2x16float(pb).y; }

// times — EXACT u16 step indices; fraction derived with a horizon_steps uniform (single format, no Q0.16)
fn tm_t_end_step(w:u32)->u32          { return extractBits(w,  0u, 16u); }
fn tm_t_dmin_step(w:u32)->u32         { return extractBits(w, 16u, 16u); }
// the endpoint is exactly 1.0, not a division, which WGSL need not round correctly (R-361); the guard stays outermost (applied per R-204, accepted by R-365, RQ-196)
fn tm_t_end_fraction(w:u32, horizon_steps:u32)->f32  { let s = tm_t_end_step(w);  return select(0.0, select(f32(s)/f32(horizon_steps), 1.0, s == horizon_steps), horizon_steps > 0u); }  // guard /0 in generic tooling
fn tm_t_dmin_fraction(w:u32, horizon_steps:u32)->f32 { let s = tm_t_dmin_step(w); return select(0.0, select(f32(s)/f32(horizon_steps), 1.0, s == horizon_steps), horizon_steps > 0u); }

// validity — DERIVED helpers, no stored bit (ftle_valid is NOT unconditionally true)
fn ftle_valid(state:u32, ftle_tier_on:bool, n:u32, benettin_renorms:u32)->bool {   // false → ftle reads NaN (R-254)
    return ftle_tier_on && !sd_is_failed(state) && n > 0u && benettin_renorms > 0u;
}
fn diffusion_slope_valid(n:u32)->bool { return n >= 2u; }   // C_tt(n)=0 for n<2 → NaN slope (R-245), no divide-by-zero

// word (from word_buffer[i], NOT SimState)
fn fgw_length_raw(w:vec4u)->u32       { return extractBits(w.w, 25u, 7u); }        // 0…76 valid; 127 = truncated
fn fgw_truncated(w:vec4u)->bool       { return fgw_length_raw(w) == 127u; }
// REDUCED crossing count — valid ONLY when not truncated (later cancellations untracked after cap)
fn fgw_reduced_length_valid(w:vec4u)->bool { return !fgw_truncated(w); }
fn fgw_reduced_length(w:vec4u)->u32   { return fgw_length_raw(w); }   // use only when fgw_reduced_length_valid
// RETAINED prefix length — for debug/export tooling only; NOT the reduced crossing count
fn fgw_retained_prefix_length(w:vec4u)->u32 { return select(fgw_length_raw(w), 76u, fgw_truncated(w)); } // clamps 127
// fgw_decode(w) → symbols: sequential base-3 unpack (Horner) + continuation_symbol replay
```

*12 Nov 2026 (R-972, the owner's answer on RQ-791, option (a) for a non-finite shadow `S`):* `ftle_valid` gains a
clause: it is **false once the shadow's `S` is non-finite**, marked as TASK-M3-14 defines (R-79: storage never holds
NaN), so `ftle` reads NaN (R-254) and every aggregate drops the sample (R-255). A shadow that would reach a terminal
does not end (R-972, option (d); `principia_dd_integrator.md` §3.4), so no clause reads a shadow's terminal. The
illustration above shows the clauses before it. *Was:* `ftle_valid` had no clause for the shadow.

**Kernel-side write (authoritative — Rust; the WGSL `sd_set_last_symbol` above is illustrative parity).** The `last_symbol` cache is written by the march, not the fragment side; the setter lives in the Rust layout definition alongside the pack routines:
```rust
#[inline]
fn set_last_symbol(packed_a: u32, sym: u32) -> u32 {
    (packed_a & !(0b11 << 8)) | ((sym & 0b11) << 8)   // clears bits 8–9, writes sym; preserves descriptor 0–7 and d_min 16–31
}
// in the append loop, wherever `prev` changes (push tail + cancellation-pop):
//   packed_a = set_last_symbol(packed_a, prev);
```

**WGSL traps:** use the **u32** overload of `extractBits` (i32 sign-extends); no f64; f16 pairs via `pack2x16float`/`unpack2x16float` (**core WGSL — no `shader-f16` needed**; clamp/canonicalise before packing, §1); `SimState` is 8-byte aligned (word moved out) — pack the live block in vec2 groupings. **Two stored sizes** `SimStateBase`/`SimStateFTLE` (the 48 B shadow — monomorphised Rust variants, §1); the fragment READ side is **unified** (`has_ftle` const + NaN sentinel, §5), so it needs no runtime member-omission.

**Reads load per member (R-378).** The accessors above take the stored words a field needs (`packed_a`, `times`, the word, …); the generated read side loads only those members (`simstate_buffer[i].packed_a`, `simstate_buffer[i].S`, …), never the whole stored struct in one load, so unused data is never fetched on any backend. A word field likewise loads only the components of `word_buffer[i]` it needs (applied per R-369).

---

## 7. Memory

**Storage multiplier is `(E+1)`, NOT `2(E+1)`.** Critical distinction:
- **The *trajectory / compute* count is `(E+1)(1 + 𝟙_FTLE)`** — per nominal sample there are `(E+1)` samples (base + E ensemble copies), each running its own trajectory *plus* a Benettin shadow **only when FTLE is enabled**. So integrations/pixel = `2(E+1)` with FTLE on, `(E+1)` with FTLE off. This is the number for the compute/probe estimate (quality-device note).
- **`(E+1)` is the *storage* multiplier** (both tiers) — there are `(E+1)` `SimState`s per nominal sample, and **each `SimState` already contains its shadow** (the `r_sh, p_sh` fields, part of the 160 B from TASK-M3-41 on, of the generated 152 B until then; *was* "part of the 152 B from TASK-M3-41 on, of the generated 144 B until then" before the collision floor's 8 B, and "part of the 144 B" before R-603's and R-605's words). Multiplying storage by `2(E+1)` would **double-count the shadow** (once in the struct size, once in the multiplier). Memory = `bytes × (E+1) × live_pixels`.

**No double-buffering.** The march updates state **in place** each step (temporal note) — samples are independent (no stencil/neighbour hazard: each sample's force loop couples only its own 3 bodies), so read-modify-write of a sample's own slot is safe, no ping-pong copy.

> **Recomputed at 144 / 96 B (pending change 9).** The closure field (§1) moved `SimStateFTLE` 136 → 144
> (**+5.9%**) and `SimStateBase` 88 → 96 (**+9.1%**). Both stay 8-byte aligned, so nothing repacks. The
> figures below were at the new widths (since recomputed at 152 / 104 B, the next note; perf review 5662126729 of PR #293, the sweep); at the old widths they were 1.261 / 0.863 / 0.431 / 5.043 / 1.725 GB.

> **Recomputed at 152 / 104 B, the widths from TASK-M3-41 on (R-603, R-605; perf review 5661999637 of PR #293, P1); until then the generated 144 / 96 B give the figures quoted at the end of this note.** R-603's and R-605's two u32s (§1) moved
> `SimStateFTLE` 144 → 152 (**+5.6%**) and `SimStateBase` 96 → 104 (**+8.3%**), still 8-byte aligned. The figures below
> are at 152 / 104 B; at 144 / 96 B they were 1.327 / 0.929 / 0.464 / 5.308 / 1.858 GB, with hot parts 1.194 / 0.796 /
> 0.398 / 4.778 / 1.593 GB.

> **The collision floor's 8 B (13 Nov 2026, TASK-M3-71, R-973).** The record's own 8 B (§1) make the generated widths
> 152 / 104 B, the widths the table below is at, so its figures hold as generated now. From TASK-M3-41 on the widths are
> 160 / 112 B: hot 1.327 / 0.929 / 0.464 / 5.308 / 1.858 GB, totals 1.460 / 1.062 / 0.531 / 5.839 / 2.123 GB.

> **The lagged `n̂` register's 8 B (TASK-M3-12).** The generated widths are now 160 / 112 B, so the figures that hold
> as generated are the ones the note above gives for 160 / 112 B: hot 1.327 / 0.929 / 0.464 / 5.308 / 1.858 GB, totals
> 1.460 / 1.062 / 0.531 / 5.839 / 2.123 GB. The table below is still at 152 / 104 B. From TASK-M3-41 on the widths are
> 168 / 120 B: an FTLE-on row's hot part is its 160 B figure times 168/160, an FTLE-off row's its 112 B figure times
> 120/112.

**The carried buffer adds 72 B per sample at f32** under a regularised occupant that carries its state (§1), `×(E+1)` like the word buffer. The default occupant, Heggie × RK4, is one, and so is logH (which uses three of its fourteen floats and pays the same element), so by default every sample pays it: **+45%** on the 160 B FTLE-on `SimState` and **+64%** on the 112 B FTLE-off one. Only a run under a stepper alone pays nothing. On the table's rows that is 0.597 GB at 1080p E=3, 0.299 GB at 1080p E=1, 2.389 GB at 4K E=3 and 1.194 GB at 4K E=1, on top of each row's total (72 B × (E+1) × pixels; decimal GB). The rows below are without it. A Benettin shadow marched beside a regularised sample would need an element of its own, which is not counted here. **It does not have one yet**: the absolute-form shadow (`kernel::driver::benettin`) marches by the seam's uncarried call, so under Heggie it would re-register at every call, uncounted, beside a sample registered once. Nothing runs the FTLE tier under Heggie today; it must carry the shadow's state, or refuse to build, before it does.

Per-sample: hot `SimState` **176 B (FTLE-on) / 128 B (FTLE-off)** effective with the re-boot's two u32s (TASK-M3-21; 168 / 120 B before them; at 176 / 128 B the hot parts are 1.460 / 1.062 / 0.531 / 5.839 / 2.123 GB), with the lagged `n̂` register (TASK-M3-12) and R-603's and R-605's two words (TASK-M3-41); 160 / 112 B before the two words, 152 / 104 B before the register; the table below is at 152 / 104 B, and at 168 / 120 B its hot parts are 1.393 / 0.995 / 0.498 / 5.574 / 1.991 GB + word buffer **16 B** (when symbolic features active; separable — also `×(E+1)`, no shadow, appended in place). Scales as `bytes × (E+1) × live_pixels`. Exact figures (decimal GB, 1920×1080 / 3840×2160):

| Config (at the stated *render* resolution) | Hot | +Word | Total |
|---|---|---|---|
| 1080p E=3 FTLE-on (High-like) | 1.261 GB | 0.133 | **1.393 GB** |
| 1080p E=3 FTLE-off | 0.863 GB | 0.133 | **0.995 GB** |
| 1080p E=1 FTLE-off | 0.431 GB | 0.066 | **0.498 GB** |
| 4K E=3 FTLE-on (High-like) | 5.043 GB | 0.531 | **5.574 GB** |
| 4K E=1 FTLE-off | 1.725 GB | 0.265 | **1.991 GB** |

Span ~96 MB (phone: FTLE-off E=0 720p, hot only) to ~5.6 GB (4K FTLE-on E=3) as generated, at 152 / 104 B with the collision floor's 8 B, and ~103 MB to ~5.8 GB from TASK-M3-41 on, at 160 / 112 B, managed by the quality/device controller. **These rows are payload-only at the stated render resolution** — tier totals including render targets and each tier's `render_scale` are in `principia_memory_tiers.md` §4 (whose High@4K payload split is 5.57 GB at the generated 152 B width, matching the row here, and 5.84 GB at the 160 B width from TASK-M3-41 on, which that task's recheck writes there). Unified-memory devices (Apple Silicon) get a different budget heuristic than discrete-VRAM (build-time note).

> **The payload budget is NOT the process budget.** These figures are the *logical payload only*. They exclude render targets, quad metadata, staging/readback buffers, transient allocations during export or resize, shader/driver overhead, and the browser + OS. So "1080p E=4 FTLE-on fits in 1.8 GB" (1.74 GB at the generated 152 B, with the collision floor's 8 B; 1.82 GB at 160 B from TASK-M3-41 on, past 1.8 GB, so that task's recheck restates the example) means the *payload* fits — the full process budget on, e.g., a 16 GB unified-memory machine is viable but **needs measurement**, not assumed-comfortable. Do not claim large headroom from the payload figure alone.

**WebGPU allocation — logical buffers are SHARDED.** WebGPU guaranteed defaults: **`maxStorageBufferBindingSize` = 128 MiB, `maxBufferSize` = 256 MiB** (adapters may expose larger, but the baseline must be assumed for reach). So "the `SimState` buffer" and "the word buffer" are **logical** entities implemented as *many* physical quad/chunk buffers — a multi-GB payload cannot be one `GPUBuffer` and cannot be bound in one binding, regardless of available memory. Sharding is per-quad (natural — quads are the compute/eviction unit already); the allocator hands out chunk buffers and the scheduler tracks which quad lives in which chunk. Hard constraint, not an optimisation.

---

## 8. Build-time settles (measure / specify once running)

- **`enc_XY`/`dominant_pair` attribution algorithm (BLOCKING for those quantities)** — specify the generator↔cut convention, punctured-sphere relation, and third-pair attribution before per-pair tallies or `dominant_pair` are deterministic (§5). The convention is transcribed at M3; the rest is v2, since per-pair views are out of v1 (R-125).
- **`horizon_steps ≤ 65535`, by the stretched tick** (single time format; §2); `horizon_steps = ⌊T/tick⌋`, and the 16-bit tick adds no refusal; `T`'s own range is unchanged. Also assert intervals × `M` × `N_max` ≤ 2³²−1 for the `total_substeps` counter.
- **Bottleneck confirmation** — the march may be bandwidth-bound *or* arithmetic/occupancy/register-pressure-bound depending on dispatch granularity (per-substep vs per-dispatch storage traffic). Confirm by measurement, and check for register spilling; the mixed-radix "free compute" argument is contingent on this (§3).
- Word truncation rate (drives whether 76 symbols suffices; mixed-radix is the alternative to widening).
- Crossing distribution (whether symbolic-spread `S_word` is additive to outcome-impurity).
- Displacement-vs-absolute f32 shadow: test against known-Lyapunov periodic orbits; switch to displacement only if FTLE accuracy meaningfully improves (accuracy question, not memory — f32 retained either way; shadow-precision experiment).
  *12 Nov 2026 (R-974, the owner's answer on RQ-793, option (a)):* the displacement form is a joint step on the occupant
  interface, `x` bit-identical to `step(x)` and `δ⃗` advanced through the same stages, its force difference formed from
  pair separations; whether that difference is formed plainly in f32 (a1) or cancellation-free (a2) is chosen by a
  measurement whose criterion TASK-M3-72 writes before any run (R-649). TASK-M3-72 builds it and writes the definition
  into `principia_dd_integrator.md` §3.8 (R-72).
  *13 Nov 2026 (TASK-M3-72, the measurement):* (a1) is chosen; on the known-Lyapunov periodic orbits at ‖δ₀‖ = 1e-5
  the f32 displacement form's worst gap to f64 is 0.00017 against the absolute form's 0.204, and Burrau's f32 `λ_T`
  stays finite at ‖δ₀‖ ≤ 1e-5 (`principia_dd_integrator.md` §3.8). The shipped form stays absolute until REQ-PAY-085's
  calibration says whether the gain is meaningful (TASK-M4-13).
- Quality controller thresholds/ladder; device-characterisation budget heuristics (unified vs discrete memory).
- f16 latch semantics (a) vs (b) — confirm the local-f32-pack-at-persist path (a) is what's implemented (§1).
- **Branch-cut crossing detection at every accepted substep** (not per-macro-step) OR a proof that each tested segment holds ≤1 crossing (§3) — required for topological adequacy.
- **Deterministic tie-break for simultaneous both-cut crossings** (§3) — specify in the integrator contract; without it CPU/GPU word parity depends on FP test order.
- **Failure `detail` enum** — the sim_failed/decode_failed category codes (§2) are drawn from the integrator contract's actual failure modes; confirm they match the contract's enumeration when it's finalised.

---

> ### ⚠ ESCAPE CRITERION — LANDED (was: superseded). See `principia_01_pitfalls.md` §2
> The old test (`E_rel > 0 ∧ receding`, optionally `∧ d > r_esc`) **fires on transients**: measured
> 0 of 895 escapes still unbound 8 boundaries later. It is replaced by
>
> ```
> ESCAPE  ⟺  |Δn̂| over a window < tau    AND    E_rel > 0
> ```
>
> **100% precision, 96.3% recall**, against 97.9% for the old test. `receding` and `d > r_esc` are
> **redundant** once both hold (identical to the digit), so three tuned constants are eliminated.
> `tau` sits in a **383× gap** and is not tuned *(to re-measure, R-29)*. Fires at `t≈10` rather than `t≈1.5` — **late rather
> than wrong**, which is correct for a *stored* `t_end`.
>
> `E_rel`, the window and the escaper are defined by R-29 (integrator contract Part 7). The precision, recall and gap above
> predate R-29's `E_rel` and are to re-validate.
>
> **After escape fires (R-31, R-95, R-103),** `state` reads escape and `t_end_step` is fixed; time averages
> (FTLE's `S/T` and the like) freeze at `t_esc`. In production `done` is set and the loop ends. The
> post-escape march for §2.4's three checks runs only in the validation harness, which keeps its own
> state; the payload never sees it. Freezing a trajectory whose displayed quantity is still moving is
> what produced the patchwork artefact (§1). Collision stays terminal — it is a singularity, not a heuristic.


---

## VERTICAL-SLICE ADDITIONS

**`footprint_undetermined` and `Decision::Undetermined` — because a truncated state is a good number.**

A quad with **every footprint budget-exhausted and all 512 copies flagged unusable** reads
`ensemble_spread` **finite on every one**. Measured against a healthy quad in the same region:

| quad | budget | non-finite | `spread_median` | `error_ratio_max` |
|---|---|---|---|---|
| near-field, production | 0/64 | 0/512 | 2.584e-3 | 1.0020 |
| near-field, **starved** | 64/64 | 512/512 | **4.580e-4** | **1.0000** |

**The starved quad reads 5.6× SMALLER — i.e. better resolved — and `error_ratio_max` reads exactly its
converged 1.0000**, because every copy stopped at the same early point and so agrees perfectly. **A
trust metric reporting maximum confidence when there is nothing to be confident about.**

**And it is not a correctable bias**: near-field reads better, `deep interior` worse. It has to be
*detected*, not calibrated out. Hence keying on the real conditions rather than on the statistic.

**`f64::max` ignores NaN**, so `ensemble_spread` silently returns the **event** spread when the shape
spread is undetermined — 11 such footprints in `deep interior` under the old kernel. Same shape as the
`d_min` discriminator poisoned by its own subject: **the measurement was correct and the column chosen
could not see it.**

**Closure** (`closure_min: f32`, `closure_step: u16`) is specified above. It is related to the escape criterion's settling
test but is not the same quantity: `closure_min` is the running minimum of `|n̂(t) − n̂(0)|` against the *initial* shape,
while the settling test is `|Δn̂|` over a 0.4-time-unit window (R-29), which needs `n̂` from one window earlier. Closure → 0
and spectral entropy → 0 are one statement. It is
also the input to the **sonification** channel (`principia_scratchpad_pointer_channels.md`).
