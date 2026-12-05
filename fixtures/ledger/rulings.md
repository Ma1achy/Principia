# Rulings the constants register cites

Each section is a ruling a register entry cites by heading (`Citation::Corpus`); the ledger tests check the heading exists.

## R-86 — The payload doc governs the eight payload items *(closes RQ-37)*
*Amended by R-313.*
*Still in force: all eight items; `ICDescriptor`'s 64 B with explicit padding is its f32 instantiation, and its
width follows `Real` (R-313).*
*25 Sep 2026 · applied in step 7*

- `times` is exact u16 only; dispatch refuses a configuration with ⌈T/dt⌉ > 65535.
- Phase state is vec2-grouped.
- The debug plan's tables are regenerated from the ledger.
- `ICDescriptor` is 64 B with explicit padding; E₀ is derived (K₀ + V₀), not stored.
- Descriptor bits 8–9 are `last_symbol`; 10–15 are reserved.
- `saturated` ⟺ N_sub == N_max.
- The complexity proxy is ⌊log₂⌋, with 0 for a total ≤ 1.
- One name per accessor, the payload §6 names (`fgw_retained_prefix_length`), with `tm_t_dmin` and `fgw_length_raw` in the
  unpack layer.

## R-271 — `d_min`'s unset value is +inf; stored values never reach 0.0 *(closes RQ-163, amends payload §1)*
*30 Sep 2026 · applied in docs/design/principia_dd_simstate_payload.md §1, TASK-M0-10*

"RQ-163: d_min's unset value is +inf (the minimum of an empty set); stored values clamp to f16's smallest positive
subnormal, so 0.0 never appears; readers treat +inf as unset."

*Applied:* a failed sample's `d_min` half, and any sample's before its first step, holds f16 +inf (bits `0x7C00`). A
valid `d_min` below f16's smallest positive subnormal (2⁻²⁴ ≈ 5.96e-8) is stored as that subnormal. `dE_max` and
`dLz_max` keep their 0.0 failed-state value (payload §1), which is the maximum of an empty set of magnitudes.
*Applied per R-204, accepted by R-354 (mechanical consequences, found in payload §1):* WGSL makes `pack2x16float`
indeterminate outside binary16's finite range and lets it flush subnormals to zero. So the `d_min` packer writes the
+inf and subnormal bit patterns itself, not through `pack2x16float`. Readers test the unset value by its bits (`0x7C00`
in bits 16–31 of `packed_a`), not by a float comparison, which WGSL's finite-math rules would leave indeterminate. A GPU
reader that flushes a stored subnormal on unpack sees 0 for display only; the unset test never confuses the two.

## R-926 — The new chart system: a chart is a map from named coordinates to a system state and a time, composed with a flat window of a centre and a basis, every view edit an edit of the window and an axis change a tilt to 90°; time the last coordinate of every map, the playhead the window's centre along it; a morph a blend of two charts' states, linear in masses, momenta and time and a slerp on shape, exact at both ends, navigated by one pixel-space edit on both ends; the lock one constraint, "this pixel shows this system", re-solved; the CPU evaluates charts in f64 and the GPU only integrates records, with no chart code in the integrator; per-quad forward tables and no inverse on that path; a backwards table with a table search fallback for the fragment's needs only; no refusal path; three slope tiers; table debug views; a small quad's one-cell table the linearised decoder *(supersedes R-839; amends R-842; refines R-902)*
*Amended by R-1023 (17 Nov 2026; RQ-783 (a): item 5 gains a named exception, a record written before its route lands recreating through today's f32 decode, bit for bit, each record noting which route wrote it).*
*Refined by R-935 (10 Nov 2026; the re-plan's one-way questions: item 4's re-solve continuous along a path; item 6 keeping R-92's cache re-addressing, its forward table one exact node per sample; item 7's `ctx.chart.z` the forward value; items 9 and 11's slopes the patch's `J_D`).*
*Refined by R-936 (10 Nov 2026; the owner's clarification: item 3's "linear in masses" was loose wording for "linear in the mass coordinates (log-ratios)", a clarification of what was meant, not a change; and no area statistics on a mid-morph frame).*
*Refined by R-942 (10 Nov 2026; RQ-776 (a): on an unfolded chart item 7's backwards table is sheet 1's, searched with the time reverse).*
*Refined by R-943 (10 Nov 2026; the general rule for a morph: item 3's blend is the default path, the shortest in each block's natural geometry; other paths allowed, not built now).*
*Refined by R-945 (10 Nov 2026; the owner's clarification: item 7's "ONLY" list was not exhaustive; the backwards direction serves anything that places a running or saved state on a chart).*
*Refined by R-947 (10 Nov 2026; the re-plan addition's question (A): one placement function with two routes; item 7's "Approximate is acceptable during a morph" binds the fragment's table route, a placement on the CPU refined to the lock's precision).*
*Refined by R-989 (13 Nov 2026; RQ-797 Q1 (a): item 5 read literally past R-90's switch, the CPU expanding each patched sample's `x₀ + J_D·δ` in f64 and narrowing it once, the GPU reading only finished records).*
*Still in force: all of it, its eleven items as the owner wrote them; item 3's "linear in masses" read as linear in the mass coordinates, the log-ratios (R-936, R-943), and item 7's list of the backwards direction's uses read as not exhaustive (R-945), its "Approximate is acceptable during a morph" read as the fragment's table route only, a placement on the CPU refined to the lock's precision (R-947); its open readings answered by R-935 and R-942, RQ-783 alone left open until R-1023 answered it; item 5's one-cell patch expanded on the CPU in f64 and narrowed once (R-989); item 5's "The CPU evaluates charts in f64" excepting the recreation of a record written before its route lands, which decodes through today's f32 decode, bit for bit (R-1023, closing RQ-783).*
*10 Nov 2026 · the owner's re-plan task of that afternoon, sent after the "read and report" message (R-925): its
decisions block; applied in `docs/design/principia_core_design.md` § "3. Kernel eats chart params, decodes in-kernel"
(a dated paragraph, the old one kept as *Was*), `docs/contracts/principia_lowering_contract.md` § "Part 1 — What
lowering is" and § "Compute side" (dated notes), `docs/contracts/principia_scheduler_contract.md` § "`QuadRequest.flags`"
(a dated note), `docs/design/principia_chart_composition.md` (the status block), the forward lines of R-839, R-842 and
R-902, `plan/section_notes.yaml` and `plan/rule_groups.yaml`; its consequences for the plan proposed in
`plan/charts/m2-chart-system-replan.md`*

The owner's words (10 Nov 2026), verbatim, the decisions block of their re-plan task (the task's own instructions,
plan only, the reconciliation, the updated plan, the first slice and the contradictions, are what
`plan/charts/m2-chart-system-replan.md` answers):

> WHAT THE NEW SYSTEM IS (the decisions already made — do not re-open these)
>   1. A chart is a map (named coordinates -> system state + time) composed with a flat window (centre + basis).
>      Pan, zoom, rotate, tilt and slice are edits of the window. An axis change is a tilt to 90 degrees.
>   2. Time is the last coordinate of every map. The playhead is the window centre along time.
>   3. A morph is a blend of two charts' states (linear in masses, momenta and time; slerp on shape).
>      Both ends are exactly the end charts. Navigating a blend applies the same pixel-space edit to both ends.
>      A "window morph" within one map is just a tilt.
>   4. The lock is one constraint: "this pixel shows this system". Window edits re-solve the centre;
>      a map change re-solves by least squares.
>   5. The CPU evaluates charts in f64. The GPU only integrates records. No chart code in the integrator.
>   6. Lookup tables are PER QUAD: a forward table (window position -> state) built on the CPU, bundled
>      with the quad and dispatched with it. Pan, zoom, tilt, slice and morph just recompute the chart
>      and re-integrate. There is no inverse anywhere in that path.
>   7. The backwards direction (running state -> chart position) exists ONLY for the fragment-side needs:
>      chart-position colouring / the state map, ctx.chart.z, and the decode/round-trip debug presets.
>      It is a baked backwards table with a table search as the fallback. Approximate is acceptable
>      during a morph.
>   8. Fragment shaders work for every chart, always. No refusal path. A chart with no closed-form
>      inverse gets the table route, not an error.
>   9. Slopes come in three tiers: exact (dual numbers), implicit, none (per-sample difference).
>      A map that cannot give exact slopes is still a valid chart.
>   10. Debug fragment shaders that show table values as RGB/RGBA are part of the deliverable
>       (forward table by block, forward-table check, backwards table over its key, route, distance off chart).
>   11. A small quad's table collapses to one cell — that IS the linearised decoder (centre + slopes).
>       Grids for large quads, one-cell patches for small ones.
>
> WHAT IS NOT SETTLED
>   - Section 9 of the design (the quadtree) is a prototype stand-in. Do not copy it. It refines by
>     zoom level only, not by dynamics. Plan against the repo's own scheduler/quadtree contracts.
>   - Section 13 lists the open points (a blend that is 0.4–1.0% wrong backwards, folds with no
>     declared extension, ragged grid lines at deep zoom, nothing yet run on the kernel's real charts).
>     Carry each one into the plan as a named open item with an owner and a measurement, not as a solved thing.
>   - Nothing in the prototype has run on the kernel's real charts. Every number is from the JS/WGSL prototype.

*What it decides, item by item* (the owner's "do not re-open these": each item stands as written; where it meets an
earlier ruling, contract or requirement without settling it, the open part is a one-way question in `REVIEW_QUEUE.md`,
not a decision of the plan's):

1. **A chart is a map composed with a flat window.** The map takes named coordinates to a system state and a time;
   the window is a centre and a basis in those coordinates. Pan, zoom, rotate, tilt and slice are edits of the
   window, on every chart, and an axis change is a tilt to 90°.
2. **Time is the last coordinate of every map,** and the playhead is the window's centre along time.
3. **A morph blends two charts' states:** linear in masses, momenta and time, a slerp on shape. Both ends are
   exactly the end charts. Navigating a blend applies the same pixel-space edit to both ends. A turn of the window
   within one map is a tilt, not a morph (R-925's item 4).
   *Clarified by the owner, 10 Nov 2026 (R-936 and R-943, which quote them):* "linear in masses" was loose
   wording for "linear in the mass coordinates (log-ratios)": the mass block blends the logs of the mass ratios, a
   straight line in log-ratios, as the prototype does and the design already had. A clarification of what was
   meant, not a change; the owner's words above are as they wrote them.
4. **The lock is one constraint, "this pixel shows this system".** A window edit re-solves the centre; a map change
   re-solves by least squares.
5. **The CPU evaluates charts in f64, and the GPU only integrates records.** No chart code is in the integrator.
6. **Lookup tables are per quad:** the CPU builds a forward table (window position to state), bundled with the quad
   and dispatched with it. Pan, zoom, tilt, slice and morph re-evaluate the chart and re-integrate. No inverse is
   anywhere on that path.
7. **The backwards direction (running state to chart position) is only for the fragment side:** Chart position and
   the state map, `ctx.chart.z`, and the decode and round-trip debug presets. It is a baked backwards table with a
   table search as its fallback, and approximate is acceptable during a morph.
   *Clarified by the owner, 10 Nov 2026 (R-945, which quotes them):* the "ONLY" list was not exhaustive; the
   backwards direction serves anything that places a running or saved state on a chart, traces and marks on the
   CPU among them. The owner's words above are as they wrote them.
8. **No refusal path:** fragment shaders work for every chart, and a chart with no closed-form inverse takes the table
   route, never an error (R-925's item 1).
9. **Slopes have three tiers:** exact (dual numbers), implicit, and none (a difference per sample). A map with no
   exact slopes is still a valid chart.
10. **Debug fragment shaders showing table values as RGB or RGBA are part of the deliverable:** the forward table by
    block, the forward-table check, the backwards table over its key, the route, and the distance off the chart.
11. **A small quad's table is one cell, and that is the linearised decoder** (a centre and slopes): grids for large
    quads, one-cell patches for small ones.

**What is not settled,** in the owner's words above, and how it is carried: the prototype's quadtree (its § 9) is not
copied, and the plan works against `principia_scheduler_contract.md` and the caching and deep-zoom documents; each of
the prototype's § 13 open points is a named open item in the plan with an owner and a measurement; every number in the
prototype is a prototype measurement (R-649), re-measured on the kernel's charts before anything rests on it.

*What it supersedes:* **R-839**: core seam 3's "*Not* a pre-decoded IC buffer" no longer holds for live views; every
view, live or not, is filled from the CPU's f64 evaluation narrowed to the integrator's records, so a CPU-batch view is
no longer a separate, labelled route that a gesture never reaches.

*What it amends:* **R-842**, in part: time is the last coordinate of every map, not a chart mode; a chart puts time
on a screen axis by a tilt (item 1), and a morph blends time linearly (item 3), so a switch from a time-axis chart to
an IC-only chart is no longer a forced cut. R-842's other parts stand: no fifth `AxisKind`, `T` on the sim key as the
march's top and the window off it, the per-column cache and marching on past a front, no dense output stored, and its
amendments of the temporal note and the caching contract's `T` row.

*What it refines:* **R-902**: on a blend, a pan, a zoom and a rotation are the same pixel-space edit applied to both
ends (item 3); R-902's tilt and slice, each end in its own hidden coordinates and tilt map about the pinned state,
stand.

*What it meets without settling,* each a one-way question in `REVIEW_QUEUE.md` filed with this ruling's plan: the
slopes against the central differences of R-633's step and REQ-DEC-034; the least-squares re-solve against R-849's
continuous slide, R-593's offered re-centre, R-469's stop and design § 17.8's stored-words select; the morph's state
blend against design § 17.2's layer rule and its other arms; a per-sample target time against R-565's integer grid;
the window's per-coordinate scale against R-507 and R-920; R-864's bitwise-first stage against the generic window;
the seed; what the GPU decode entries and R-837's cap become; the forward table's resolution; the table route's
accuracy outside a morph; `ctx.chart.z`, which the corpus defines forwards; and running stage 3 beside stages 1 and 2.

R-926 is in the "design" group of `plan/rule_groups.yaml`.

Changes no requirement here: the requirements it contradicts (REQ-INT-070's in-kernel decode and REQ-CHART-174's
"time never a tilt target" among them) and `plan/tasks.yaml` change once the one-way items are answered, as
`plan/charts/m2-chart-system-replan.md` § A lists them (applied per R-369: task scoping).

## R-10 — μ_max and q_max are settled *(closes RQ-8, amends R-5)*
*Amended by R-481.*
*Still in force: `μ_max = 5` and `q_max = 2` as the values, now the defaults of two tunable link parameters, each with
an allowed range (R-481); the "4" was the IC Inspector's value before its correction; the formulae keep the symbols.*
*24 Sep 2026 · applied in step 3*

`μ_max = 5` and `q_max = 2`. The "4" was the IC Inspector's value before its correction. The values are written
where the constants are defined (`principia_dd_decoder.md` §3, `principia_chart_decoder_contract.md`), and the
formulae keep the symbols. Only `α_min` (0 or 0.05) stays on the step-5 decision sheet.

## R-21 — `α_min = 0` *(CD-1)*
*24 Sep 2026 · applied in step 5*

Full sphere; the poles are represented and fenced by the collision detector, the conditioning readout and the SAT flags.
`α_min` is not a numerical guard. The descriptions calling it "a buffer that keeps ‖ρ‖ bounded away from zero" are
reworded. Files: dd_decoder §3, §3.2; chart_reference §0.2; inverse_encode_contract :74–75.

## R-82 — One mirror test, one seed rule *(closes RQ-33)*
*Amended in part by R-865 (8 Nov 2026, conditionally: the decoder's mirror step is removed and latent `β` runs over the
full circle once TASK-M2-57 has passed the owner's bitwise check and merged; its mirror test then goes).*
*Amended in part by R-934 (10 Nov 2026; RQ-764 (a): the expansion seed `w = r/√I` is the seed everywhere once the seed conversion lands; this ruling's largest-norm rule becomes a named option, its seam declared).*
*Still in force: all of it until TASK-M2-57 merges and the seed conversion lands; then the largest-norm seed rule only as a named legacy option (R-934), the mirror test going with the mirror step (R-865).*
*25 Sep 2026 · applied in step 7*

One mirror test, in encode's frame: mirror iff λ̃_y < −δ_λ (λ̃ = √μ_λ·λ), δ_λ = 1e-12; |λ̃_y| ≤ δ_λ → no mirror. Seed:
among seeds with ‖w⁽²⁾‖²_m > ε_w, take the largest norm; break ties by seed order. Conform all four texts.

## R-428 — The M1 gate's nine provisional register entries are confirmed as proposed: the six log floors and the hatch's colours and stripe width; `d_min`'s floor at 2⁻¹⁴ is intended; `rho_ratio`'s and `r_min_pair_0`'s floors stay provisional until M2 *(amends R-401, R-419 and R-427 as they apply to these values)*
*Amended in part by R-433 (the six M1 calibrations it did not confirm, RQ-279's, are confirmed: five as proposed, the
stipple with its dots changed, R-434; `r_pole` a register entry provisional until M3).*
*Still in force: all of it but its note that the six other M1 calibrations are not confirmed: R-433 and R-434
confirm them, and RQ-279 is closed.*
*14 Oct 2026 · applied in `docs/design/principia_dd_generation_root.md` § "3.8 Metadata schema (what every entry must
carry)" (the provisional entries' table re-marked, a table of the entries confirmed at M1 added),
`docs/gui/principia_render_gui_spec.md` § "10.1 The shared prelude library" (sentences added),
`docs/contracts/principia_render_contract.md` § "Presentation layer (hand-written, small, reused by every debug
view)" (a sentence added), `docs/design/principia_debug_tooling_plan.md` § "G. Cross-check views (certify a *seam*,
not a field — integration tests with a display)" (a parenthesis added), `docs/design/principia_colour_composition.md`
§ "3. The `ctx` contract" (a clause added), REQ-TOOL-160, REQ-TOOL-163 and REQ-COL-055 (reqio), `plan/MILESTONES.md` §
"M1 — The synthetic payload and the eyes", `plan/OPERATIONS.md` § "Order of work", the forward lines of R-401, R-419
and R-427, `REVIEW_QUEUE.md` (RQ-279, open), `crates/ledger/src/constants.rs` and `plan/rule_groups.yaml`*

The human's message of 14 Oct 2026, in reply to the M1 gate report, quoted whole here; R-429 to R-432 quote their
own sentences from it:

"Gate M1 passes.
Calibrations confirmed as proposed: log_floor_d_min 2⁻¹⁴ (intended, keep it — 2⁻²⁰ compresses d_min ∈ [6e-5, 1] from half the ramp to an eighth of it), log_floor_dE_max 2⁻²⁰, log_floor_dLz_max 2⁻²⁰, log_floor_closure_min 2⁻²³, log_floor_rho_ratio 2⁻²³ (provisional to M2), log_floor_r_min_pair_0 2⁻¹⁴ (provisional to M2), hatch_violet #9B00FF, hatch_cyan #48FFFF, hatch_half_period 4 px.
REQ-COL-061's criterion confirmed beside REQ-COL-055: τ = OKLab distance #FF00FF→#E034C6 (0.101); pass by colour, or by the pattern when the two simulated stripes are more than τ apart. Record with it: the pattern argument holds at 1:1 device pixels only; a downscaled export blends the stripes to a flat colour, which under achromatopsia sits on the grey ramp.
Ramps as reported (S, ftle, diffusion pass; q_mass and mean_y provisional on cool-warm; theta cyclic; C_ty per R-369). No veto on #209, the lint's test-code skip, milestone names or the mutation narrowing. Tag m1-gate and start M2."

(The gate run: `gate.yml` run 38629476853 on `main` at ab65c273, 230 of 230 requirements passing and only
`gate-provisional` red, listing these nine entries. Numbered by the orchestrator, applied per R-369: the message's
parts each take a ruling, R-428 to R-432, the calibrations first and the gate's passing last, as R-376 and R-377 did
at M0.)

This ruling holds the message's second line.

*What it decides:*
- **The nine entries the M1 gate report listed as provisional until M1 are confirmed as proposed** (R-71, R-427): the
  log floors `log_floor_d_min` 2⁻¹⁴, `log_floor_dE_max` 2⁻²⁰, `log_floor_dLz_max` 2⁻²⁰, `log_floor_closure_min` 2⁻²³,
  `log_floor_rho_ratio` 2⁻²³ and `log_floor_r_min_pair_0` 2⁻¹⁴ (REQ-TOOL-160), and the invalid hatch's
  `hatch_violet` `#9B00FF`, `hatch_cyan` `#48FFFF` and `hatch_half_period` 4 px (REQ-COL-055).
- **`d_min`'s floor at 2⁻¹⁴ is intended**, in the human's words "intended, keep it — 2⁻²⁰ compresses d_min ∈ [6e-5, 1]
  from half the ramp to an eighth of it". This answers the question R-427 put to the M1 gate: whether a floor at f16's
  smallest normal is intended when `d_min` is stored down to 2⁻²⁴ (R-271), so that the closest approaches, below
  2⁻¹⁴, land at the bottom of the ramp. It is: a lower floor would spend the ramp on the subnormal band and leave the
  decades above it, where close approaches are placed, a fraction of it.
- **`rho_ratio`'s and `r_min_pair_0`'s floors are confirmed provisionally, "provisional to M2"**, as R-419 has them:
  they are re-confirmed at the M2 gate once TASK-M2-03 defines their fields' formulas (REQ-TOOL-163).

*Applied:* each value is confirmed at the M1 gate, as R-71 asks, and recorded here, as R-376 recorded M0's.
- **The register (dd_generation_root §3.8, R-427).** The seven entries confirmed outright lose their `provisional`
  mark, and each one's citation becomes this ruling, as §3.8 says a confirmation does; their values do not change. In
  `crates/ledger/src/constants.rs` they are confirmed entries, `Value::Exact`, citing `decisions.md` § "R-428 — …".
  `log_floor_rho_ratio` and `log_floor_r_min_pair_0` stay at their values, marked provisional until M2. *Applied per
  R-369:* each now cites REQ-TOOL-163, the M2 calibration that re-confirms it, in place of REQ-TOOL-160, which this
  ruling closes; a provisional entry cites the calibration requirement that will settle it (§3.8). None of the nine is
  hashed (§3.8, "The hash"), so the schema version does not change, and no generated file changes.
- **The gate list.** `cargo xtask gate-provisional --milestone M1` lists no entry and exits 0; at M2 it lists the two
  floors, citing REQ-TOOL-163, and `eps_m01` (REQ-DEC-039).
- **§3.8's tables.** The provisional entries' table keeps the entries still provisional: the two floors, now until
  M2 and citing REQ-TOOL-163, and `eps_m01`. A table of the register's entries confirmed at the M1 gate is added after
  it, the seven at their values, each citing R-428. render_gui_spec §10.1's log-floor sentences, render_contract's
  hatch bullet and debug_tooling_plan's edge-map item record the confirmation.
- **The requirements (reqio).** REQ-TOOL-160 and REQ-COL-055 gain R-428 among their rulings and sources, and a note
  giving the confirmed values; REQ-TOOL-160's note also records `d_min`'s statement. REQ-TOOL-163 gains R-428: its two
  floors are the ones confirmed provisionally.
- **The rulings these values touch** carry forward and "Still in force" lines: R-401 (the floors proposed for the
  M1 gate), R-419 (the two floors confirmed provisionally at M1) and R-427 (the register's provisional entries and
  `d_min`'s question).
- **The M1 calibrations this message does not name.** `plan/MILESTONES.md`'s M1 exit gate also holds six
  calibrations that are not register entries, each "confirmed by the human at the M1 gate": REQ-INT-086 (`r_pole`),
  REQ-COL-053 (the "not yet" grey), REQ-COL-062 (the triple-outcome swatches), REQ-COL-064 (the "not yet" stipple),
  REQ-TOOL-152 (the UV preset's banding criterion) and REQ-VAL-122 (the ‖n‖ = 1 tolerance). The message confirms
  none of them by name. They are not recorded as confirmed here; **RQ-279** asks the human. Their proposed values
  stand as built meanwhile (R-182), and nothing waits on it.
- R-428 is in the "values" group of `plan/rule_groups.yaml`.

Changes REQ-TOOL-160, REQ-TOOL-163 and REQ-COL-055: the values are confirmed.

## R-433 — The M1 gate's other calibrations are confirmed: `r_pole` = 0.01, a constants-register entry provisional until M3; the running grey `#4E4E4E`; the triple outcomes' `#D6A1FF` and `#000097`; the banding criterion, 1/16 of a step; the ‖n‖ = 1 tolerance, 64 U = 2⁻¹⁸, one register entry *(closes RQ-279; amends R-389, R-395, R-398, R-399 and R-428 as they apply to these values)*
*Superseded in part by R-444 and R-445 (the triple outcomes' swatches: triple collision `#F29620`, triple ejection
`#611597`; the no-veto on a first-step triple collision in the t=0 orange has nothing left to apply to, the class
being removed).*
*Still in force: all of it but the triple outcomes' swatches and that no-veto: `r_pole` = 0.01, a register entry
provisional until M3; the running grey `#4E4E4E`, the "not yet" style's grey (in the outcome view `running` draws
`#141418`, R-446); the banding criterion, 1/16 of a step; the ‖n‖ = 1 tolerance, 64 U = 2⁻¹⁸, one register entry;
RQ-279 closed.*
*15 Oct 2026 · applied in `docs/design/principia_dd_integrator.md` § "3.7 The shape readout and winding (live, per
macro-step — lockstep, ratified)", `docs/contracts/principia_parity_contract.md` § "Tier B — integer-exact *given the
same branch decisions* (integer & packed fields)", `docs/design/principia_dd_simstate_payload.md` § "`_reserved` (u16) —
`θ̃`'s frozen pole reference (R-397)", `docs/design/principia_dd_generation_root.md` § "3.8 Metadata schema (what every
entry must carry)" (a row in the provisional entries' table, a table of the entries confirmed at the M1 gate by R-433),
`docs/design/principia_colour_composition.md` § "1.4 Categorical colour-assignment — the outcome-state default palette",
`docs/contracts/principia_render_contract.md` § "Presentation layer (hand-written, small, reused by every debug view)",
`docs/gui/principia_render_gui_spec.md` § "10.1 The shared prelude library", `docs/design/principia_deep_zoom.md` § "1.
Quad-local coordinates — UV precision" and `docs/contracts/principia_gui_state_contract.md` § "4. The occupant model —
typed by signature, free inside" (sentences added), REQ-INT-086, REQ-COL-053, REQ-COL-062, REQ-TOOL-152 and REQ-VAL-122
(reqio), TASK-M3-11 (a note), `plan/MILESTONES.md` § "M1 — The synthetic payload and the eyes" and § "M3 — The
integrator, events and physics validation (CPU, native)", the forward lines of R-389, R-395, R-398, R-399 and R-428,
`docs/archive/review_queue/M0.md` (RQ-279 archived), `REVIEW_QUEUE.md`, `crates/ledger/src/constants.rs`,
`crates/ledger/tests/constants.rs`, `crates/ledger/tests/schema_version.rs`, `crates/render/tests/outcome_state.rs`,
`crates/validation/src/lib.rs`, `crates/kernel/tests/theta.rs`, `crates/render/tests/debug_views.rs`,
`crates/render/src/present.rs`, `crates/render/shaders/wgsl/lib/present.wgsl`, `crates/render/src/colour/outcome.rs`,
`crates/render/shaders/wgsl/frag/colour/outcome_state.wgsl`, `crates/render/src/coords.rs` and `plan/rule_groups.yaml`*

The human's message of 15 Oct 2026, in reply to the orchestrator's table of the seven confirmations owed at the M1
gate (RQ-279's six and REQ-TOOL-010's baselines), quoted whole here (its items' tab indents dropped); R-434 and R-435
quote their own items from it:

"Confirmed for M1, closing RQ-279:
1. REQ-INT-086 r_pole = 0.01, made a constants-register entry marked provisional until M3 (R-427's principle), read from there rather than a test constant; M3 re-confirms against real orbits' near-pole arcs.
2. REQ-COL-053 running grey #4E4E4E.
3. REQ-COL-062 triple collision #D6A1FF, triple ejection #000097; no veto on a first-step triple collision drawing in the t=0 orange.
4. REQ-COL-064 stipple confirmed as 2×2 dots on a 4×4 physical-pixel cell over #4E4E4E, with the dots changed to #909090 so the 4×4 block clears the hatch's 0.101 bar (0.115) rather than 0.08; regenerate the affected goldens.
5. REQ-TOOL-152 banding criterion 1/16 of a step.
6. REQ-VAL-122 tolerance 64 U = 2⁻¹⁸, as one register entry instead of two test-file definitions.
7. REQ-TOOL-010 the 131 BASELINES.md rows marked for the M1 gate."

(Numbered by the orchestrator, applied per R-369: the message takes three rulings, as R-428 to R-432 split the gate's
first message. R-433 holds items 1, 2, 3, 5 and 6, the values confirmed as proposed; R-434 item 4, the one value the
message changes, with the goldens it re-renders; R-435 item 7, the baselines.)

This ruling holds the message's first line and items 1, 2, 3, 5 and 6.

*What it decides:*
- **RQ-279 is closed**: the six M1 calibrations R-428 left unconfirmed are confirmed, five here as proposed and the
  stipple by R-434, with its dots changed.
- **REQ-INT-086: `r_pole` = 0.01** (dd_integrator §3.7, R-389), TASK-M1-11's proposal (PR #158, physics review
  5436669140), is confirmed at the M1 gate, and, in the human's words, "made a constants-register entry marked
  provisional until M3 (R-427's principle), read from there rather than a test constant; M3 re-confirms against real
  orbits' near-pole arcs." The parity contract's one-code allowance for `θ̃`'s pole reference needs `r_pole` above
  about 2e-3 (REQ-INT-087); 0.01 satisfies it.
- **REQ-COL-053: the running grey `#4E4E4E`** (OKLab L 0.424), TASK-M1-09's proposal (PR #172), the "not yet" style's
  ground (R-399), is confirmed.
- **REQ-COL-062: triple collision `#D6A1FF`, triple ejection `#000097`**, TASK-M1-10's proposal (PR #178), are
  confirmed. **"No veto on a first-step triple collision drawing in the t=0 orange"**: PR #178's decision per R-369,
  that "collision @ t=0" is a collision with `t_end_step == 0` whatever its `detail`, so a triple collision at step 0
  is orange like any other collision there (`crates/render/src/colour/outcome.rs`), stands, accepted.
- **REQ-TOOL-152: the UV preset's banding criterion is 1/16 of a step**, TASK-M1-07's proposal (PR #160): a run of
  reconstructed UV coordinates is banded, step-quantised, when an adjacent-sample delta departs from the exact step
  `2h/N` by more than 1/16 of it. It is the bound R-395 applies with absolute coordinates up to ℓ_switch and
  REQ-TOOL-158 past it, at every `N` the product offers, each a power of two (R-398).
- **REQ-VAL-122: the tolerance of the paired test asserting ‖n‖ = 1 is 64 U = 2⁻¹⁸ ≈ 3.81e-6** at f32, U = 2⁻²⁴ the
  f32 unit roundoff, TASK-M1-12's proposal (PR #179): a first-order bound of about 30 U on the rounding of `a`, `b`,
  `p`, `q`, `I`, the divisions and the fragment's `length`, rounded up. It is held "as one register entry instead of
  two test-file definitions".

*Applied:*
- **The register** (dd_generation_root §3.8; `crates/ledger/src/constants.rs`).
  - `r_pole` is an entry: 0.01, canonical units (a radius on the unit shape sphere), marked provisional until M3 and
    citing REQ-INT-086, R-427's principle as R-428 applied it to the two floors provisional until M2. `cargo xtask
    gate-provisional --milestone M3` lists it, and the M3 gate is blocked until the human re-confirms it there; the M1
    and M2 runs do not list it. *Applied per R-369:* it cites REQ-INT-086, the calibration requirement that set it,
    since no M3 requirement holds its re-confirmation; TASK-M3-11, which marches the real orbits (REQ-INT-082), gains a
    note to report their near-pole arcs against both `π·r_pole` and `(π/2)·r_pole`, as physics review 5436669140
    asked, for the M3 gate.
  - `n_norm_tol` is a confirmed entry: 2⁻¹⁸, canonical units (a dimensionless deviation of a unit vector's length),
    citing this ruling.
  - Neither is hashed (§3.8, "The hash", hashes the entries that decide what the stored bits mean): `r_pole`
    decides which value `θ̃` and `_reserved` take, not what their bits mean, and `n_norm_tol` is a test's tolerance.
    `crates/ledger/tests/schema_version.rs` lists both among the unhashed entries, and no generated file changes.
- **Read from there.** No product code reads `r_pole` yet: `kernel::shape`'s `theta_step` and `in_disc` take it as a
  parameter, and the real march that passes it is M3's (TASK-M3-11). The kernel's tests read it from the register in
  place of `crates/kernel/tests/theta.rs`'s constant, through `validation`, kernel's dev-dependency, which re-exports
  the entry (kernel reaches `ledger` only as a build-dependency, systems_architecture §7.1, R-185). The render tests
  read `n_norm_tol` from the register in place of `crates/render/tests/debug_views.rs`'s definition; qa's
  `crates/render/tests/qa_TASK-M1-12.rs` kept its own `NORM_TOL`, the same 64 U, until qa changed it (R-290); qa's
  `e526f336` did, and its `NORM_TOL` (`:55`) now reads `ledger::constants::N_NORM_TOL.number()`.
- **The code's marks.** The grey's comments (`present.rs`, `present.wgsl`) read confirmed, R-433; the triple swatches
  are `proposed: false` in `SWATCHES`, their comments citing R-433; `BANDING_BOUND`'s doc and
  `BANDING_BOUND_STATUS` read confirmed by R-433. No value changes. `crates/render/tests/outcome_state.rs` expects the
  swatches unmarked.
- **The triple swatches' evidence, with R-434's dot** (applied per R-369; a contradiction flagged, which changes
  nothing built). `outcome_triple_swatches_proposal` checked that `#000097` is the 8-bit colour farthest from its
  nearest neighbour and `#D6A1FF` the next, counting the stipple's dot among the neighbours. With R-434's `#909090`
  dot counted, `#FD9CFF` (0.2036 from its nearest) edges out `#D6A1FF`, which is 0.197 from the new dot. The human
  confirmed both values, and colour_composition §1.4 and REQ-COL-062's verify measure the swatches against the nine
  classes, the running grey and the hatch's colours, not the dot: so the check counts §1.4's set, under which both
  stand as proposed, and a new check holds each swatch farther than τ = 0.101 from the dot (0.197 and 0.407), so a
  triple outcome never reads as a dot of the "not yet" style.
- **The docs.** dd_integrator §3.7, the parity contract's Tier B paragraph and the payload doc's `_reserved` bullet
  record `r_pole`'s confirmation; §3.8's provisional table gains `r_pole` (gate M3, REQ-INT-086) and a table of the
  entry R-433 confirms, `n_norm_tol`; colour_composition §1.4, the render contract's stipple bullet and render_gui_spec
  §10.1 record the grey's and the swatches' confirmation; deep_zoom §1 records the bound; gui_state_contract §4 the
  tolerance.
- **The requirements (reqio).** REQ-INT-086, REQ-COL-053, REQ-COL-062, REQ-TOOL-152 and REQ-VAL-122 each gain R-433
  among their rulings and sources, and a note giving the confirmed value. REQ-INT-086's note names the register entry
  and M3's re-confirmation. REQ-VAL-122's verify gains "confirmed by the human at the M1 gate", which its statement
  already said; nothing is removed.
- **The rulings these values touch** carry forward and "Still in force" lines: R-389 (`r_pole`), R-395 and R-398 (the
  bound), R-399 (the grey) and R-428 (RQ-279).
- `plan/MILESTONES.md` § M1 records the confirmations under R-427's item, and § M3 gains `r_pole`'s re-confirmation.
- **RQ-279** moves to `docs/archive/review_queue/M0.md` (R-292) with its Ruling line, as RQ-270 to RQ-277, filed in
  the M1 build, did.
- R-433 is in the "values" group of `plan/rule_groups.yaml`.

Changes REQ-INT-086, REQ-COL-053, REQ-COL-062, REQ-TOOL-152 and REQ-VAL-122: each is confirmed.

## R-397 — `θ̃`'s frozen pole reference is stored in `_reserved` as a u16, with 0xFFFF for none; `SimState`'s size is unchanged *(closes RQ-226)*
*7 Oct 2026 · applied in `docs/design/principia_dd_simstate_payload.md` § "1" and § "2", `docs/design/principia_dd_integrator.md`
§ "3.7", `docs/design/principia_dd_generation_root.md` § "3.5" and § "3.8", `docs/contracts/principia_render_contract.md`
§ "Unpack layer", `docs/contracts/principia_parity_contract.md` § "Tier B", `docs/design/principia_colour_composition.md` Appendix A, REQ-PAY-009 (reqio), REQ-INT-082 (reqio),
REQ-INT-087 to REQ-INT-089 (reqio, new), TASK-M3-11, `plan/tasks.yaml`, `plan/rule_groups.yaml`,
`docs/archive/review_queue/M0.md` (RQ-226 archived) and `REVIEW_QUEUE.md`; built by TASK-M3-11*

The orchestrator put RQ-226 to the human: R-389's pole hold stores a longitude on entering `r_pole`, and R-392's IC
that starts inside has none, but the payload gives neither value a slot, so kept in kernel locals they are lost at a
cached-state resume and `θ̃` would depend on how the march is split into dispatches. The human answered, and said
"This is from me.":

> RQ-226: use the spare bits, no size change (R-397).
> - First check why closure_step's _reserved half is marked "do not
>   spend". If the corpus reserves it for a named future use, stop and
>   tell me; otherwise proceed.
> - _reserved holds θ̃'s frozen reference longitude as a u16 (2π/65535
>   steps); 0xFFFF means "no reference" (R-392's IC-starts-inside case).
>   No descriptor bit is used.
> - "Inside the hold" is recomputed from the current state on resume
>   (ρ < r_pole), not stored.
> - SimState's size is unchanged; the schema version updates as usual
>   (R-36).
> - R-389 and R-392 stand as written; document the quantisation (≤ ~5e-5
>   rad per pole passage). Physics reviews.

(Message of 7 Oct 2026; numbered R-397 by the human.)

*The check the ruling asks for first.* The corpus names no future use for `_reserved`. Its "do not spend" is the
alignment argument of payload § "Why 8 B costs the same as 4": "So the `u16 _reserved` is genuinely free — but that
also means **spending it later is not free**, since the next field pushes to 152", and the struct's own comment says
"do not spend it without re-checking the alignment argument below". REQ-PAY-009 says the same ("must not be spent
without re-checking the alignment argument"; its verify: "any ledger change touching _reserved includes a
size/alignment recheck"). No other file in `docs/`, `decisions.md`, `open-questions.md` or `plan/` reserves it for
anything; R-343 and R-351 only name its WGSL home, `closure_step_reserved` bits 16–31. So the port proceeds, and it
carries the recheck (below).

*What it decides:*
- **The slot.** `_reserved`, the u16 beside `closure_step`, holds `θ̃`'s frozen reference longitude, the longitude
  R-389 stores on entering `√(n_u² + n_v²) < r_pole`. Both stored variants carry `θ̃` and `_reserved`
  (`SimStateBase` drops only the shadow), so it applies to `SimStateFTLE` and `SimStateBase` alike, and to every
  precision row (`_reserved` is "u16, fixed" at any `Real`, payload § 1).
- **The code.** A longitude `λ` is stored as the code `c ∈ {0, …, 65534}` of `λ mod 2π ∈ [0, 2π)` in steps of
  `2π/65535`; code `c` stands for the longitude `c · 2π/65535` (mod 2π). **0xFFFF (65535) means "no reference"**:
  R-392's IC that starts inside the radius, which has none. No descriptor bit is used; `sample_descriptor`'s bits
  10–15 stay reserved.
- **"Inside the hold" is not stored.** A march that resumes from a stored `SimState` recomputes whether the sample is
  inside the pole disc from the current state, `√(n_u² + n_v²) < r_pole`, by the same test the uninterrupted march
  uses.
- **The size.** `SimStateFTLE` stays 144 B and `SimStateBase` 96 B at f32 (and 272 B and 176 B at f64). The
  schema version changes as R-36 makes it change: the ledger's content changes, so its hash does.
- **R-389 and R-392 stand as written.** The stored longitude is now the code's longitude, so a pole passage's exit
  delta `wrap(exit longitude − stored longitude)` carries the encode's rounding: at most half a step,
  `π/65535 ≈ 4.8e-5` rad per pole passage (the human's "≤ ~5e-5"). Steps outside the disc are not quantised.
- **Physics reviews** the task that builds it.

*Applied per R-369 (mechanical consequences and routine design choices):*
- **The alignment recheck (REQ-PAY-009).** `_reserved` is spent in place, at byte 142 of `SimStateFTLE` and 94 of
  `SimStateBase`. At f32 both are exact multiples of their 8-byte alignment with no tail padding (144 = 18 × 8,
  96 = 12 × 8), so the struct sizes do not change, and **at f32 any new field, of any width up to 8 B, now costs 8 B**
  (144 → 152, 96 → 104). The f64 and DoubleF64 layouts keep their declared 4 B `_tail`: there a new u32 costs
  nothing, and a new `Real` costs 8 B at f64 and 16 B at DoubleF64, so a new member is rechecked per precision row.
- **The encode and decode, exactly.** Encode: `λ' = λ`, or `λ + 2π` when `λ < 0`; `c = ⌊λ' · 65535/(2π) + ½⌋`, and
  `c = 65535` becomes 0 (it is the longitude 2π ≡ 0), so the encode never yields the sentinel. Decode: `c · 2π/65535`,
  less 2π when it exceeds π, so the decoded reference lies in (−π, π) and the exit difference stays in [−2π, 2π], the
  domain `wrap` takes. 65535 is odd, so no code decodes to exactly π. `encode(decode(c)) = c` for every code, so a
  reference survives any number of resumes unchanged. The worst-case error is half a step plus the encode's
  round-off at the kernel's `Real`, bounded by `4·ulp_Real(2π)` (1.9e-6 rad at f32, 3.6e-15 at f64; the worst over
  evaluation orders measured 9.4e-7 and 1.9e-15 by the physics review of #168), inside the ruling's "≤ ~5e-5".
- **The parity tier.** `_reserved` is not Tier B: its code is rounded from the float longitude, so it is Tier N/S
  with `θ̃`: given the same entry state, backends may differ by one code (mod 65535), and along a trajectory by
  more, within `θ̃`'s envelope. Sentinel-or-code, from the comparison-only disc test formed at the kernel's `Real`,
  is Tier B across backends at the same `Real` only; across precisions it may differ at the disc edge. The one-code
  allowance needs REQ-INT-086's `r_pole` above about 2e-3. The parity contract's Tier B paragraph says so beside
  the f16 display scalars (physics reviews 5441087488, F1, and 5441219965, F4).
- **The exact-π case** (R-389) applies to the difference against the decoded reference: an exit whose
  `exit longitude − decoded reference` is exactly ±π adds +π.
- **One semantics, split or not.** The march quantises the reference when it stores it, on entering the disc, and
  every exit differences against the decoded code, whether or not the march was interrupted inside the hold. Kept
  unquantised in a register within one dispatch, `θ̃` would differ with the dispatch split by up to the
  quantisation, the dependence RQ-226 exists to remove.
- **The stored value's lifecycle.** A fresh sample's `_reserved` is 0xFFFF, wherever its IC lies. Entering the disc
  from outside writes the code of the last longitude outside it; the exit adds its delta and writes 0xFFFF back.
  So outside the disc `_reserved` is always 0xFFFF, and inside it is either the entry's code or, for R-392's IC that
  starts inside, 0xFFFF until its first exit (which adds nothing, R-392). A resumed march reads it with the
  recomputed inside test: inside with a code, a reference; inside with 0xFFFF, R-392's case; outside, unused. This
  gives `_reserved` one value for one trajectory and playhead, so a stored `SimState` is bit-identical however the
  march was split. It changes no `θ̃`.
- **The name stays `_reserved`.** The human's words keep it, and R-343 and R-351 name its WGSL home
  `closure_step_reserved`; a rename would change both and every layout test that cites them. Its meaning is
  documented where it is declared. As a `_`-named member it has no §3.8 field entry, so the read side, the export
  decoder and the debug catalogue do not read it: it is march state, read only by the kernel. The fragment side
  emits no accessor for bits 16–31.
- **The schema version (R-36).** The step count and the sentinel are numbers that decide what the stored bits mean,
  so they enter generation-root § 3.8's constants register as two entries, `theta_ref_steps` = 65535 and
  `theta_ref_none` = 65535 (0xFFFF), class achievable-maximum (the u16's greatest value), citation R-397, and join the
  entries hashed into the schema version (§ 3.8, "The hash"; R-251), seven from five. The kernel reads both from the
  register (`cargo xtask lint constants`). The hash changes with them; no version is bumped by hand.
- **The bring-up pattern and the synthetic harness.** colour_composition Appendix A keeps `_reserved = 0`: the
  pattern is not physics (its `theta` is `32·i + 25`), and 0 is a valid code (reference 0 rad), so the readback
  still tells a slot written one place off. The synthetic harness uploads whatever `SimState` its test builds,
  `_reserved` included, and needs no change.
- **The owning task is TASK-M3-11**, which runs `θ̃` in the kernel's march (REQ-INT-082) and already edits the ledger
  with a schema-version change (REQ-VAL-055, REQ-PAY-059). It gains three requirements: **REQ-INT-087**, the u16
  encode and decode and the sentinel; **REQ-INT-088**, the hold recomputed on resume from the current state, and the
  lifecycle above; **REQ-INT-089**, a march's `θ̃` and `_reserved` bit-identical whether run in one dispatch or
  resumed across `k`, with a resume inside a pole passage. REQ-INT-082 gains R-397 as a ruling, and REQ-PAY-009's
  verify records the recheck. TASK-M3-11's reviewers already include physics.
- **The qa files this touches (R-290).**
  - TASK-M1-11's qa tests, `crates/kernel/tests/qa_TASK-M1-11.rs` (the unquantised hold rule at :84–94) and
    `crates/kernel/tests/qa_TASK-M1-11_config.rs` (`expected` at :55–69, the f64 tolerance from :155,
    `edge_check!(edge64, f64, 1e-12)` at :504), compare `kernel::shape::theta_step` and `theta_step_config` with the
    unquantised hold at tolerances far below `π/65535`. They break only if TASK-M3-11 makes that helper in
    `crates/kernel/src/shape.rs` quantise, a design choice R-397 leaves open, so they are not forced by the ruling.
    If the march quantises on entry and keeps the helper, they stay untouched. If TASK-M3-11 quantises in the
    helper, the changes to those files are qa-file changes its PR lists and justifies.
  - TASK-M0-12's `crates/ledger/tests/qa_TASK-M0-12.rs:447–451` (`SECTION_3_8_HASHED`, five names, and its comment;
    "five" in the module doc at :8) iterates its own five names, which stay hashed, so it still passes with seven
    `STORED_BITS` and nothing forces a change. Its only commit is qa's (`f4cb7e8`), so extending it to seven is an
    ordinary R-290 `M` by qa, with its reason, not a ruling-forced exception.
  - The implementer's own `crates/ledger/tests/schema_version.rs:512–514` (`STORED_BITS.len() == REGISTER.len()`)
    still passes at 7 = 7; only its message, "today all five register entries are hashed", goes stale, and
    TASK-M3-11 updates it.
- **Not a contradiction, noted:** TASK-M3-11's lagged `n̂` register (REQ-PAY-059) and departed bit (REQ-VAL-055)
  are its own layout changes; R-397's "size unchanged" is about this slot, and the recheck above is what such a
  field then costs.
- RQ-226 moves to `docs/archive/review_queue/M0.md` (R-292) with its Ruling line.
- R-397 is in the "physics" group of `plan/rule_groups.yaml`, with R-389 and R-392.

Adds REQ-INT-087, REQ-INT-088 and REQ-INT-089; REQ-PAY-009's statement and verify and REQ-INT-082's rulings change.

## R-699 — `arctan_sum_bits` = 100 is confirmed as proposed: mid-plateau, with margin on both sides *(closes RQ-635)*
*4 Nov 2026 · the owner's batch of that day; applied in `docs/design/principia_dd_generation_root.md` § 3.8 (a dated note), `docs/archive/review_queue/M0.md` (RQ-635), `REVIEW_QUEUE.md`, REQ-GEN-044 (reqio), REQ-GEN-045 (reqio, new), TASK-M2-54 (new), `plan/tasks.yaml` and `plan/rule_groups.yaml`; the register's change is TASK-M2-54's*

The owner's words, 4 Nov 2026, verbatim:

> RQ-635: (a) confirm 100 bits (mid-plateau, margin both sides).

*Context.* RQ-635's option (a): "confirm 100 as proposed". The generator's sum writes the same table at every count from 72 to 121; 100 has 28 bits of room above the first count that writes it and 21 below the last. The entry also asked whether the class `canonical-units` stands.

*What it decides:* the value is 100, confirmed ahead of the M2 gate, recorded here as REQ-GEN-044 asks. The proposal is what the owner confirms, so its class, `canonical-units`, stands with it.

*Applied per R-369:* the register still reads `proposed("arctan_sum_bits", 100.0, …, "REQ-GEN-044", "M2")`, and the mark coming off is a code change, so it is TASK-M2-54, closing REQ-GEN-045: `gate-provisional --milestone M2` blocks until it merges. Not hashed into the schema version, since it decides no stored bit.

*What it amends:* nothing. It closes **RQ-635**.

R-699 is in the "values" group of `plan/rule_groups.yaml`.

Adds REQ-GEN-045; changes REQ-GEN-044 (rq, rulings, source, note).

## R-610 — The horizon's floor is one closure window, 0.4, below which the escape arm cannot fire, and the settings say so; the cap stays at 200 until long horizons are measured for cost: `T_horizon ∈ [0.4, 200]`, default 50 *(closes RQ-555; amends R-575's interim range)*
*25 Oct 2026 · applied in `docs/gui/principia_render_gui_spec.md` § "Run — from the top bar" (the field and its ends),
`docs/contracts/principia_integrator_contract.md` Part 3 and Part 5, `docs/design/principia_dd_integrator.md` §2,
`docs/contracts/principia_gui_state_contract.md` §2, `docs/design/principia_honesty_precision.md` §3.6, R-132's and
R-575's forward lines, `docs/archive/review_queue/M0.md` (RQ-555, moved with its ruling), REQ-INT-081, REQ-INT-026 and
REQ-GUI-102 (reqio), TASK-M3-06 and TASK-M8-24 and `plan/rule_groups.yaml`; built by TASK-M3-06 and TASK-M8-24*

The human's words, verbatim:

> RQ-555: Floor of one closure window (0.4); below it the escape arm cannot fire, and the settings say so. The cap stays
> at 200 until long horizons are measured for cost.

*What it decides:* RQ-555's floor option (b), at one closure window, 0.4 (R-29's escape window), and its cap option
(i). `T_horizon ∈ [0.4, 200]`, default 50; the Run window says why the floor is there.

*Read so (applied per R-369):* "floor" is the lowest value accepted, as RQ-555's options use the word; "the settings say
so" is a line beside the field. A typed value below 0.4 is refused with the reason "below one closure window (0.4) the
escape arm cannot fire"; above 200 it clamps to 200, as before; a press of ↓ or a drag that would take `T` below 0.4
sets it to 0.4 if it is above, and otherwise leaves it, replacing PR #283's interim (to 0.2, the Alt step, with 0 the
limit). `dt_macro` is unchanged.

*Read so (flagged, applied per R-369):* the human's "one closure window (0.4)" is R-29's escape window, the `|Δn̂|`
window of integrator contract Part 3 (`tau`, escape window, "0.4 (provisional)"), and the floor is stated as that
window, not as the literal: one escape window, 0.4 while the window is 0.4. If the window is recalibrated (M3), the
floor, the refusal's reason and the line beside the field move with it, so that they keep agreeing; the 0.4 in the
range and the tests stands while the window is 0.4 (physics review 5644374613 of PR #293, F5).

R-610 is in the "values" group of `plan/rule_groups.yaml`.

Changes REQ-INT-081 (statement, verify, rulings, source, note), REQ-INT-026 (statement, rulings, note) and
REQ-GUI-102 (statement, verify, rulings, note).

## R-132 — The R-71/R-72 classification is accepted, with three changes *(closes RQ-110)*
*Amended by R-610 (the horizon's range: `[0.4, 200]`, the floor one closure window, the cap 200).*
*Amended by R-575 (the horizon: default 50, raised or lowered, not floored at 50).*
*Still in force: all three changes, except that T is no longer floored at 50: its default stays 50 and it can be
raised or lowered (R-575), within `[0.4, 200]` (R-610); `dt_macro = max(1e-3, T/65535)` stands.* *Was (the still-in-force
line):* "its lowest value RQ-555".
*25 Sep 2026 · applied in step 7*

- REQ-COL-055: the invalid colour must collide with no palette entry. Propose a hatched pattern, not a flat colour.
- REQ-INT-081: `dt_macro = max(1e-3, T/65535)`. T keeps [50, 200], with a default of 50; u16 indices stay exact
  (R-86).
- REQ-PERF-086: Ultra and Extreme cap N at 16, and scale through E and render scale (the values are calibrated).

## R-474 — RQ-340 is ruled: two tilt maps, "Tip as sheet", the nav cube's axis-angle map and the default, and "Lean each axis", today's, an option, differing only with one target and both angles set; Tip as sheet carries on over the pole, wrapped only in total tip at 360° and never folded onto its 180° partner; planes are compared up to sign and never written back; the map is recorded everywhere as `tilt_map`; the compass draws the active map, B11 revisited; Lean's Gram factor and warnings; every readout shows each axis's components *(closes RQ-340; amends R-451, R-457 and R-459)*
*Amended in part by R-514 (20 Oct 2026; K1 and R1 on a latent chart saved at a tilt, RQ-404 closed: both maps
act in the orthonormal frame of the saved plane and the projected target, carrying the stored pair).*
*Still in force: all of it; R-514 gives the frame both maps act in on a latent chart saved at a tilt.*
*20 Oct 2026 · applied in `docs/contracts/principia_chart_decoder_contract.md` § "Tilt (basis edit)" (RQ-340's sentence
reworded, with its earlier words kept; a paragraph added, "Two tilt maps"), `docs/gui/principia_render_gui_spec.md` §
"G2. Explore — the everyday view (`01_main.png`)" (Tilt: the map) and § "The compass: look and views (R-451, R-452)"
(the active map, B11 under Lean each axis, the readout's lines, the range) and § "G9. Import picture · saved views ·
record a sweep (`09_importrecord.png`)" (a sentence), § "Export & share" (the sidecar's `tilt_map`),
`docs/contracts/principia_gui_state_contract.md` § 2 (a bullet), `docs/gui/design/GUI_DESIGN_NOTES.md` § "01 Explore —
the everyday view" (conformed), R-451's, R-457's and R-459's heading blocks, RQ-340 (archived with its ruling),
REQ-GUI-231 to REQ-GUI-238, REQ-CHART-071, REQ-TOOL-167 and REQ-TOOL-170 (reqio, new), REQ-GUI-003, REQ-GUI-191,
REQ-GUI-192, REQ-GUI-193, REQ-GUI-203, REQ-GUI-205, REQ-GUI-209 and REQ-GUI-091 (reqio, notes), TASK-M6-48 (new),
TASK-M8-05, TASK-M8-32, TASK-M8-33 and TASK-M6-38 (amended), `plan/tasks.yaml` and `plan/rule_groups.yaml`; built by
TASK-M6-48 (⚑, the mock), TASK-M8-05, TASK-M8-32 and TASK-M8-33*

The human's words, §6 of the instruction R-469 holds, with the §0 lines it rests on:

> - On RQ-340: "make B the default, but then have option A … as an optional option"; "carry on, can just wrap the values internally."
> - On tilt coverage: "you can always reach anything with tilts + slicing + custom charts".

> ## 6. RQ-340: ruled
>
> **Question (i) is ruled for option (b) as the default, with (a) kept as an option.** Question (ii) was already answered by R-457: one target or two, the user's choice.
>
> **R1. Two tilt maps, named by what they do:**
> - **"Tip as sheet"** (option (b), the default) is the nav-cube's axis-angle map. Let `m = √(τ₁² + τ₂²)`. Rotate the plane rigidly by angle `m` about the in-plane axis perpendicular to `(τ₁, τ₂)` (Rodrigues' formula), so the normal tips towards the hidden axis. The sign is chosen so that a single τ₁ moves q₁ towards `e_d`, as the code's map does. The basis stays orthonormal, with no lock at 90°.
> - **"Lean each axis"** (option (a), optional) is today's map: `u₁ = cos τ₁ e_a + sin τ₁ e_d`, `u₂ = cos τ₂ e_b + sin τ₂ e_d`. Each screen axis stays a clean mix of its own coordinate and the target.
>
> **R2. The two maps differ only when both targets are the same (`X = Y`) and both angles are non-zero.** A single tilt is identical under both maps. With `X ≠ Y` both are the contract's two-target form, which is already orthonormal.
>
> **R3. Over the pole.** Tip as sheet carries on past `m = 90°`; nothing clamps it.
> - Angles are stored as set and **wrapped only in total tip, at 360°**: if `m > 180°`, use `τ·(m − 360)/m`. This is the same rotation, so nothing changes.
> - **Never fold onto the 180° partner** `τ·(m − 180)/m`. It gives the same plane, but a half-turn about the tip direction mirrors the image, so the picture would flip as a drag crossed 90°.
> - The rotation is always computed from the stored angles. Rodrigues' formula works for any `m`.
>
> **R4. "Same plane" comparisons** (the readout, any cache key or dedupe) compare planes by their normal **up to sign**. That comparison is never written back into the state. Past 90°, the readout says "same plane as (τ₁′, τ₂′), mirrored".
>
> **R5. The map is recorded.** The tilt map is a field in the view state, the GUI state contract, saved views, exports and the panel sidecar (`tilt_map=sheet|lean`). A view saved under one map reopens under that map.
>
> **R6. The compass draws whichever map is active.** Today it draws (a); after this it draws the active map, which defaults to (b).
>
> **R7. Area under "Lean each axis".** The basis is skewed (`u₁·u₂ = sin τ₁ sin τ₂`), so pixels do not cover equal areas of the plane. R-408's statistics and any per-pixel area weight use the Gram factor `√(|u₁|²|u₂|² − (u₁·u₂)²)`. Tip as sheet needs none.
>
> **R8. Warnings under "Lean each axis".** The readout flags:
> - the dead zone at `|τ₁|` or `|τ₂|` = 90°, where the other angle stops moving the plane;
> - the degenerate corner `τ₁ = ±τ₂ = ±90°`, where the plane collapses to a line, which R-451 B11 already handles.
>
> The readout also shows the angle between the axes whenever it is not 90°. None of this is needed under Tip as sheet.
>
> **R9. Readout.** Under either map, the compass readout shows each screen axis's actual components, for example `H = 0.72 e_a − 0.28 e_b + 0.63 e_d` at 45°/45° under Tip as sheet. Under the default map the axes mix when both angles are set, and this shows by how much.
>
> **R10. Consequences.** Changing the default changes the decoder's basis for every view with `X = Y` and both angles set, so those views re-integrate. Every other view is bitwise unchanged; test this (§9).
>
> Under the new default, R-451 B11's corner points give a plane, so B11 is revisited: the cube draws the plane there under Tip as sheet, and keeps B11's no-slice drawing under Lean each axis.

*What it decides:* RQ-340's question (i) for its option (b) as the default, with option (a) kept as an option;
question (ii) was answered by R-457 (one target or two, the user's choice). R1 to R10 as the human wrote them, above.

*Where the words leave a choice, decided per R-369 (tilt maths: under physics review; the human may veto any):*
- **K1. Tip as sheet, written out.** With `X = Y` (target `e_X`), `m = √(τ₁² + τ₂²)`, the in-plane axis
  `k = (τ₂ e_a − τ₁ e_b)/m` and `R` the rotation by `m` about `k` (Rodrigues: `v ↦ v cos m + (k × v) sin m + k (k·v)(1 −
  cos m)` in the 3-space `(e_a, e_b, e_X)`): `û₁ = R e_a`, `û₂ = R e_b`, then `γ` and the zoom `σ` as `View::basis` applies
  them now; at `m = 0`, `R` is the identity. A single `τ₁` gives `û₁ = cos τ₁ e_a + sin τ₁ e_X`, the sign the human asks
  for (R1) and Lean's exactly (R2). At 45°/45°, `û₁ = 0.722 e_a − 0.278 e_b + 0.634 e_X`, R9's example. It is RQ-340's
  option (b) as that entry wrote it, the reference's x, z and y read as `e_a`, `e_b` and the target.
- **K2. With `X ≠ Y`** both maps are the two-target form (R2), `View::basis` as R-457 built it (REQ-GUI-205); the map
  matters only with `X = Y`.
- **K3. The angles' range.** Under Tip as sheet nothing clamps the tip (R3): `τ₁` and `τ₂` each run over
  `[−180°, 180°]`, the sliders, the number boxes and the compass's tilt-mode drag (at R-451 B3's rate, 180° per width)
  no longer stopping at ±90°; the stored angles are as set, and the rotation is computed from them, wrapped internally
  (R3: for `m > 180°`, `τ·(m − 360)/m`). Under Lean each axis the ±90° clamp stays (R-451 B3, REQ-GUI-193), its dead
  zone and corners being R8's.
- **K4. C4's `m − 360` arm** compares the basis from angles of total tip `m` with the basis from the wrap's own output
  `τ·(m − 360)/m`, computed as the code computes it, so the two are bitwise equal by construction of the one path; the
  180° partner's angles `τ·(m − 180)/m` give the same plane and the mirrored basis (C4, R-477).
- **K5. R4, "same plane".** The readout compares by the normal up to sign; past 90° it reads "same plane as (τ₁′, τ₂′),
  mirrored", `τ′ = τ·(m − 180)/m`, one decimal, signed. A cache or dedupe keyed on the plane alone compares it so. R-92's
  sim key is not such a comparison: it holds the plane and its in-plane orientation, so a mirrored view keeps its own
  key, as a rotation does (R-92: rotating re-integrates); R4 does not change it. Nothing compared is written back.
- **K6. R5, the field.** `SimConfig`'s slice frame gains `tilt_map: Sheet | Lean` (gui_state_contract §2), default
  `Sheet`, chart construction like the targets: undoable, one history entry; changing it re-sends the basis in the same
  entry where the basis changes (`X = Y`, both angles non-zero), and edits the slice frame alone elsewhere, as a target
  change does (R-457). Serialised as `tilt_map=sheet|lean` in the sidecar (the pxpack, the snapshot, the share link),
  the saved views and the exports. A saved view or export with no `tilt_map` field, made before this ruling, reopens
  under `Lean`, the map it was made with, so it stays bitwise as saved.
- **K7. The selector.** The Tilt section gains "map: Tip as sheet / Lean each axis", two radio options after the
  rotation `γ`, registered in the keyboard scope tree (§G3): in the Tilt sub-scope they follow `γ` and precede the
  Tilt reset, the sub-scope's last element (R-466), reached with Tab and the arrows and chosen in interaction mode
  (gui review 5586902228 of PR #255, G7). The Tilt reset and Home leave it, as they leave the targets (R-466 K4).
- **K8. R6 and B11.** The compass's Cube view draws `View::basis` under the active map, in the cube's frame (R-451 B2,
  unchanged otherwise). Under Tip as sheet `q̂₁`, `q̂₂` are orthonormal at every tilt, so `s = 1` (R-451 B11's test) and
  the cube always draws a plane; at the corners `τ₁ = ±τ₂ = ±90°` (`m = 127.3°`) it draws it. Under Lean each axis B11
  stands, its readout line citing "(Lean each axis)" where it cited "(RQ-340)". The GUI's degenerate-basis guards
  (REQ-GUI-203) stay as they are, under either map; under Tip as sheet they never fire.
- **K9. R7, the Gram factor.** Under Lean each axis an area statistic (R-408's, REQ-CHART-056) and any per-pixel area
  weight multiply each pixel's area by `√(|u₁|²|u₂|² − (u₁·u₂)²)`. On an affine chart it is one number over the window,
  so shares are unchanged and absolute areas scale by it; the measure weight `|det J_D|` (REQ-VAL-084) already holds it,
  `J_D` being the derivative through `q₁` and `q₂`. Flagged for physics.
- **K10. R8, the warnings under Lean each axis.** The readout adds "dead zone: |τ₁| = 90°, τ₂ does not move the plane"
  (or the same with the indices swapped) while the displayed angle (one decimal) reads ±90.0°; R-451 B11's line at the
  corners; and "axes at <θ>°" (one decimal, `cos θ = sin τ₁ sin τ₂`) whenever it does not read 90.0°.
- **K11. R9, the components.** Under either map the readout gives "H = 0.72 e_a − 0.28 e_b + 0.63 e_X" and "V = …": the
  unit vectors `q̂₁ = q₁/|q₁|`, `q̂₂ = q₂/|q₂|` (after `γ`) on the dimensions that carry them, two decimals, a term below
  0.005 omitted, the dimensions named as the cube's buttons name them.
- **K12. R10, the views that re-integrate.** Exactly the views with `X = Y` and `τ₁ ≠ 0 ≠ τ₂`, opened or edited under
  the default: their basis changes, so their sim key does. Every other view is bitwise unchanged (C10), and a view saved
  before this ruling reopens under Lean (K6) and is unchanged too. No golden image holds such a view (`fixtures/golden/`
  holds no tilted view); on the mock, the compass capture case `mock_compass_cube_tilt_hex` (45°/45°, one target) draws
  a different plane, so its decoder record `fixtures/screenshot/01_main/compass/decoder/mock_compass_cube_tilt_hex.json`
  and its spec `…/compass/mock_compass_cube_tilt_hex.json` are regenerated in TASK-M6-48's PR (listed, R-110: a fixture
  of the mock's capture, not a golden of `fixtures/golden/`; the reference's own `tilt_45_45` record, drawn by the
  axis-angle map, is unchanged and now agrees with it).
- **K13. Where it is built.** On the mock, in the GUI's `View::basis`, the Tilt section and the compass (TASK-M6-48,
  REQ-GUI-231 to REQ-GUI-238), shared with the real engine; the Gram factor (TASK-M8-05, REQ-CHART-071); the sidecar
  and the saved views (TASK-M8-32, REQ-TOOL-167; TASK-M8-33, REQ-TOOL-170). Reviewers code, qa, gui and physics; it does
  not merge on the code reviewer's word alone.
- **K14. qa's files (R-290, forced by this ruling; decided per R-369).** These assert the old default with one target
  and both angles set, the ±90° clamp or B11's "(RQ-340)" line, and **must change** in TASK-M6-48's qa commit and only
  there, the PR listing each `M` line with its reason and the code reviewer confirming no other assertion is weakened
  (where a test means the Lean map, it may instead set `tilt_map = Lean` and keep its assertions): `crates/gui/tests/
  qa_TASK-M6-33.rs` (the old-map helpers `decoder_basis`, `plane_at` and `decoder_cut`, about :95-135, and the module
  doc :11-16; the cross-section sweep :275-353, whose axis-angle control at 30°/30° becomes the right answer and is
  inverted; the hexagon and triangle cases :427-500; the cut near the corners :559-591; `no_plane_line` :593-604 and the
  corner tests :606-700; the painted cases, `mock_compass_cube_tilt_hex` :1064-1286; the painted corner :1359-1418; the
  readouts :1422-1470; the slice-mode and tilt-mode drags :1522-1634, the 90° clamp and its "unclamped, 180°" control;
  the easing :1636-); `crates/gui/tests/qa_TASK-M6-37.rs` (its `view()` and `plane()` :98-116 with one target, and the
  tests of B11's closed form, the guards at and near the corners and the locked drags, :215-625 and :705-); and
  `xtask/tests/qa_TASK-M6-33.rs` (the helper `decoder()` :370-404 and its module doc :11-13; the decoder-record test
  :406-424; the `negative_control!` at :558-563). `qa_TASK-M6-31.rs`, `qa_TASK-M6-26.rs` and `xtask/tests/qa_TASK-M6-24.rs`
  are expected unchanged. The implementer's own tests (`crates/gui/src/tests/compass_cross_section.rs`,
  `mock_compass_cube.rs`, `mock_compass.rs`, `mock_manifold_view.rs`, `degenerate_tilt_guards.rs`, `compass_support.rs`)
  are theirs to change. The list is a survey of the current tree; the qa reviewer confirms it against the build.
  Also, since `tilt_map` joins the slice frame in `SimConfig`'s canonical text (K6), the two qa files that pin that
  text byte for byte: `crates/engine/tests/qa_TASK-M0-18.rs` (`SIM_TEXT`, :57-61, its `"slice":{}`) and
  `crates/prin/tests/qa_TASK-M0-18.rs` (`expected_config_text`, :162-185, its `"slice":{{}}`), as R-476 M12 names
  them for TASK-M8-50 (code review 5586921473 of PR #255, F2; applied per R-369). The slice frame is not in the tree
  yet (TASK-M6-38 builds `SliceFrame`, and what those files pin then is that task's); the qa files that build
  `SimConfig` by a struct literal (`slice: Slice {}` at `crates/engine/tests/qa_TASK-M0-18.rs`:29,
  `qa_TASK-M1-11.rs`:289, `qa_TASK-M2-22.rs`:106, `qa_TASK-M6-24.rs`:49, `qa_TASK-M6-28.rs`:40, `qa_TASK-M6-29.rs`:47,
  `crates/gui/tests/qa_TASK-M6-24.rs`:86 and `crates/gui/tests/qa_TASK-M6-26.rs`:1152; the gui `qa_TASK-M6-24.rs` added
  on code review 5587720942 of PR #255, F5, applied per R-369) change only where the new field breaks the literal, the field then set
  to its default and no assertion changed.
- **K15. A switch to Lean each axis with an angle past ±90° (gui review 5586902228 of PR #255, G1; applied per
  R-369).** Under Tip as sheet an angle may be stored past ±90°, which Lean each axis's range does not hold. Choosing
  Lean each axis clamps each such angle to ±90°, its sign kept, in the same history entry as the map change, so one
  Ctrl+Z restores the map and the angles together; the sliders and number boxes then read the clamped value, and the
  contract holds it. A switch back to Tip as sheet leaves the angles as they are.
- **K16. "So the normal tips towards the hidden axis" (R1; physics review 5586890917 of PR #255, F5).** In the
  3-space `(e_a, e_b, e_X)` the untilted plane's normal is `e_X`, and K1's rotation tips the normal away from `e_X`,
  toward `−(τ₁ e_a + τ₂ e_b)/m`; it is the plane, and `q₁` under a single `τ₁`, that tips toward `e_X`. The human's
  words are quoted as written above; the contract's restatement says the plane tips toward `e_X` (flagged per
  R-369: a correction of the ruling's own wording; the rotation K1 writes, and R1's sign, are unchanged).

*What it amends:* **R-451** (its drawing follows the active map, not the code's one map; B11 holds under Lean each
axis only, and under Tip as sheet the corner points give a plane, which the cube draws), **R-457** (with `X = Y` the
map is the active one, Tip as sheet by default, where R-457 kept the code's) and **R-459** (the third axis draws the
gesture's plane under the active map; a single tilt is the same under both). It closes **RQ-340**, which moves to the
archive with this ruling. Read with it: R-92 (K5), R-408 (K9), R-466 (K7), R-473 (the rotation on every chart).

R-474 is in the "physics" group of `plan/rule_groups.yaml`, as RQ-340 was physics.

Adds REQ-GUI-231 to REQ-GUI-238, REQ-CHART-071, REQ-TOOL-167 and REQ-TOOL-170; changes REQ-GUI-003, REQ-GUI-191,
REQ-GUI-192, REQ-GUI-193, REQ-GUI-203, REQ-GUI-205 and REQ-GUI-209 (notes) and REQ-GUI-091 (note).

## R-483 — Export, sharing and the embedded record carry the decoder: `SimConfig`'s `Links` holds each block's link id and parameter values, the one place they live, written in full even at the defaults; the embedded record's list gains the links, the tilt fields, the energy-axis mappings and a saved chart by value; a record's decoder is the build's registry plus its links, an unknown or changed link refused and never substituted; an old record reads under its own build's defaults; capacity is re-measured and a record never truncated; a link change between keyframes is a cut; the sim key and the compatibility signature gain the parameter values; two questions queued (RQ-384, RQ-385)
*Amended in part by R-520 (20 Oct 2026; X7 and H7, RQ-384 closed: link parameters interpolate across keyframes in
a blocking export only, flagged).*
*Amended in part by R-521 (20 Oct 2026; X4 and H4 (b), RQ-385 closed: each recorded link carries its own
entry hash; the schema-version refusal holds only for a record with none).*
*Amended in part by R-850 (7 Nov 2026; RQ-721 (a), amended: H7's "as a chart switch is" no longer holds, a chart switch may morph; a change of link id stays a cut, R-520's).*
*Amended in part by R-949 (10 Nov 2026; the re-plan addition's question (G): X7's cut at a changed link id gives way, a
chart change that changes a link id morphing like any chart change; the line above's "a change of link id stays a cut,
R-520's" is read with it).*
*Still in force: all of it, but H7's meanwhile (parameters never interpolated), which R-520 confines to live
playback, and H4 (b)'s meanwhile, which R-521 confines to records without entry hashes; H7's comparison with a chart switch, which may now morph
(R-850); and X7's cut at a changed link id, which may morph too (R-949).*
*20 Oct 2026 · applied in `docs/design/principia_dd_image_embedding.md` § "6. What travels" (the list, the decoder's
identity, old records), § "7. Measured capacity and behaviour" (to be re-measured, never truncated) and § "9.
Obligations" (the fourth outcome, the golden test), `docs/contracts/principia_export_animation_contract.md` § "Part 3 —
The keyframe system (retained)" and § "Part 6 — Sharing: the spec is the object, the video is its shadow",
`docs/contracts/principia_gui_state_contract.md` § 2 (`Links`), `docs/contracts/principia_chart_decoder_contract.md` §
"Integrity: the link is part of the experiment" (a sentence), `docs/gui/principia_render_gui_spec.md` § "Export & share"
and § "G9. Import picture · saved views · record a sweep (`09_importrecord.png`)", RQ-384 and RQ-385 (new), REQ-SYS-083,
REQ-SYS-084, REQ-TOOL-171 to REQ-TOOL-176 and REQ-SCHED-100 (reqio, new), REQ-TOOL-065, REQ-TOOL-066, REQ-TOOL-109,
REQ-TOOL-112, REQ-VAL-098, REQ-SCHED-048, REQ-CHART-033, REQ-CHART-052 and REQ-GUI-036 (reqio), TASK-M7-44, TASK-M7-45
and TASK-M8-53 (new), TASK-M2-21, TASK-M5-06, TASK-M7-31, TASK-M7-32 and TASK-M8-31 (amended), `plan/tasks.yaml` and
`plan/rule_groups.yaml`; built by the tasks H9 names*

The human's words, the follow-up of 20 Oct 2026, whole:

> # Follow-up to the links instruction: export, sharing and the embedded record
>
> This adds to the link-functions instruction already sent. It changes nothing in it; it adds §5b, two queue items and five tests (C9–C13). Amend `principia_dd_image_embedding.md` §6 and §7 and `principia_export_animation_contract.md` Parts 3 and 6 alongside the docs that instruction lists, each with a "Removed lines" note.
>
> ## 5b. Export, sharing and the embedded record
>
> My words: "you'd have to be saving like the decoder parameters as well, like what compactification function and their parameters used … so that people can actually properly recreate the exact settings and stuff you're seeing."
>
> **What the repo already has** (checked against origin/main `d7e6f50`):
> - `SimConfig` has a `links` field (gui_state_contract §2; R-106: "the link ids are the chart's link functions").
> - `SimConfig` serialises one way everywhere (R-309, JCS by R-318). The same canonical serialisation is carried by:
>   - snapshot JSON;
>   - share links;
>   - the profiler header's `config`;
>   - pxpack;
>   - the embedded image record and its `tEXt` chunk (dd_image_embedding §6);
>   - the animation spec object (export_animation Parts 3 and 6).
> - REQ-CHART-033 requires link ids in provenance. The sim key and the payload compatibility signature list link ids.
>
> **What is missing.**
> - In code, `Links` is an **empty struct** (`crates/engine/src/contract/sim_config.rs:88`, `pub struct Links {}`). Every export, share link and embedded record today serialises `"links":{}`, so they record nothing.
> - `Chart` is also `{}`. That matters for the previous instruction's saved charts and energy-axis mapping, which are chart params.
> - dd_image_embedding §6's "What travels" list does not name link ids at all.
>
> **X1. Fill `Links`.** For each block, the link id and its parameter values. The struct is the single place they live, so the canonical serialisation carries them to every destination listed above with no per-destination code. Do **not** add a second copy anywhere.
>
> **X2. Always written in full.** Every block's id and every parameter is written **even at its default**. A record that omits a default reads back under the receiver's default. If that default has since changed, the record has silently laundered a different decoder, which is exactly the failure Part 2.5's "Integrity" section exists to prevent. The schema test asserts that no link field is ever skipped when serialising, including at defaults.
>
> **X3. Amend dd_image_embedding §6.**
> - The `slice` line gains `links (per-block id and parameters)`.
> - The list also gains the previous instruction's fields:
>   - the tilt map (`sheet`/`lean`) and the tilt angles and targets, so the GUI's controls restore, not only `q₁` and `q₂`;
>   - each energy axis's mapping (warped or linear), as chart params;
>   - a **saved chart's full definition**: parent chart, centre, rotation, targets and map.
>
> A saved chart travels **by value, never by name**. A share or embed must not depend on the receiver having the same entry in their own saved-chart library.
>
> **X4. The decoder's identity is now build plus config.** §6's rule "REFUSE to recreate silently across a version where the decoder changed" read the build hash alone. With swappable links, the decoder a record used is the build's link registry plus the record's `links`. On read:
> - **Unknown link id.** A link id the reading build does not have is the third of §9's three outcomes, "state present, cannot recreate", naming the missing link.
> - **Changed definition.** A link id whose registry entry's content hash differs from the writer's is refused the same way. The schema hash already covers registry entries by semantic content (`crates/ledger/src/version.rs`); say in the plan whether that is enough or whether each recorded link should carry its own entry hash.
> - **Never substitute.** Never fall back to a default link. §6: "A fallback must be visible."
>
> **X5. Old records.** Records and exports written before X1 carry `"links":{}`.
> - Reading one under the **same build hash** means "this build's defaults at the time", and recreates.
> - Under a **different build hash** it is "state present, links unrecorded": recreate only if the user explicitly accepts the current defaults, and label the result as assumed.
> - Bump the record `version`, because `deny_unknown_fields` means an old reader cannot read the new struct.
>
> **X6. Re-measure capacity.** §7's table was measured at 596 B of JSON, 382 B deflated. Links, the tilt fields and a saved chart's definition add to that. Re-measure the table at the new size, including a saved-chart record.
> - If 64² no longer holds one config-only tile, say so in §7.
> - The writer **never truncates** to fit. A record that does not fit is reported as not embedded, and the `tEXt` chunk still carries it.
>
> **X7. Animation.** A keyframe's `SimConfig` carries `links`, so a link change between keyframes is a sim-key change at that keyframe (a cut, not an interpolation). Whether link parameters may be **interpolated** across keyframes is queued (§6). It would re-integrate every frame, which the blocking exporter could afford and live playback could not.
>
> **X8. The sim key and the compatibility signature** gain the parameter values beside the link ids. A cache entry made at `μ_max = 5` must never serve a request at `μ_max = 4`.
>
> ## Add to §6 (queue, don't rule)
>
> - Whether link parameters may be interpolated across keyframes in a blocking export (X7).
> - Whether each recorded link carries its own registry-entry hash, or the schema hash suffices (X4).
>
> ## Add to §7 (tests)
>
> - **C9. Every destination carries the links.** Set a non-default link and parameter, then read them back from each destination: snapshot JSON, a share link, the profiler header, the embedded record, the `tEXt` chunk and an animation spec. Each must equal the set value. Control: the same check at defaults must still find every field present (X2).
> - **C10. Embedding golden round trip.** dd_image_embedding §9's golden test at every supported resolution, with a non-default link plus a saved tilted chart, gives bitwise-equal config. Control: the image with its low bits zeroed reads as "no embedded state".
> - **C11. Refusal.** A record naming an unknown link id, or one whose entry hash differs, reads as "state present, cannot recreate", naming the link. It never renders under a default. Mutation arm: a reader that falls back silently must fail this test.
> - **C12. Old records.** A pre-X1 record (`"links":{}`) recreates under the same build hash, and is refused-unless-accepted under another (X5).
> - **C13. Cache separation.** Two views differing only in `μ_max` never share a cache entry (X8).

*What it decides:* X1 to X8 as the human wrote them, above, with C9 to C13; the two items added to §6 are queued, not
ruled (RQ-384, RQ-385).

*The facts the follow-up states, checked against the repo (the porter's reading at `0d6d361f`):*
- **`SimConfig` has a `links` field** (`crates/engine/src/contract/sim_config.rs:24`), and **`Links` is an empty
  struct** (`:88`, `pub struct Links {}`), as is **`Chart`** (`:42`, `pub struct Chart {}`): as stated. So are
  `Slice {}` (`:70`), `Integrator {}` (`:93`), `Collision {}` (`:120`), `Quality {}` (`:125`) and `RenderState`'s
  `Palette {}` (`crates/engine/src/contract/render_state.rs:75`): the M0 skeleton's groups, named and empty until the
  requirements that need them fill them (R-133). R-484's T2 fires on all seven (R-484, J9).
- **"Every export, share link and embedded record today serialises `"links":{}`."** Of the destinations, only the
  profiler header's `config` is built (`prin profile`, TASK-M0-18; `crates/prin/tests/profile.rs` pins its text,
  `"links":{}` in it). Snapshot JSON, share links, pxpack's record, the `tEXt` chunk and the animation spec are not yet
  built (TASK-M7-31, TASK-M7-32, TASK-M8-31 and TASK-M8-32 are open); each is to write the canonical serialisation, so
  each would have written `{}`. The point stands.
- **dd_image_embedding §6's "What travels" names no link id:** as stated.
- **REQ-CHART-033** requires link ids in provenance; the sim key lists link ids (REQ-SCHED-048); a link swap changes the
  payload's compatibility signature (REQ-CHART-052): as stated.
- **The schema hash covers registry entries by semantic content** (`crates/ledger/src/version.rs`, R-340, R-344): as
  stated.
- **"The third of §9's three outcomes, 'state present, cannot recreate'"**: §9's three outcomes are "*no embedded
  state* / *state present, corrupt* / *recovered, and here is how*"; none is "state present, cannot recreate". Applied
  to the intent (per R-369): a fourth outcome, at the step that recreates a view from a recovered record, "state
  present, cannot recreate", naming why. The record layer's three stand (a record is read and voted before it is
  recreated; `crates/render/src/embed/reader.rs`'s `Outcome`), and R-484's RT3 gives the third the tiers recovered.
- **`deny_unknown_fields`** is on every group (`sim_config.rs`): as stated.
- **§7's 596 B of JSON, 382 B deflated:** as §7 and §2 have it (a config-only record of 402 B, an RGB tile of side 33).

*Where the words leave a choice, decided per R-369 (the human may veto any):*
- **H1. `Links`' shape.** `Links { mass, alpha, beta, momenta }`, one choice per row of the Decoder window (R-479, E1),
  each a `LinkChoice { id, params }`: `id` the registry entry's name, `params` a map from each tunable parameter of
  that entry to its value (`{"mu_max":5}`), every one written (X2); an entry with none writes `{}`, a map, not a struct
  (R-484's T2 checks structs, J10). No link field has `skip_serializing_if` or a serde default. It serialises in the one
  canonical serialisation, as every group does (R-309, R-318).
- **H2. "No second copy."** The ViewState record TASK-M2-21 writes is `SimConfig`'s serialisation, and a keyframe's
  state is its `SimConfig` (export_animation Part 3): neither holds a copy of the links.
- **H3. X3, the §6 list.** The links per block; the slice frame's tilt map and targets (R-459, R-474) and a curved
  chart's tilt, its angles, targets and map (R-473); each energy axis's mapping (R-471); and a saved chart's full
  definition (R-475): its parent chart's id and params, its centre, its rotation (the basis), its targets and its map.
  All are `SimConfig`'s, so all are tier 1 (R-484). A saved chart travels by value: the record holds that definition,
  never its name alone, and the receiver's library is not read.
- **H4. X4, the decoder's identity.** Every export carries, beside `SimConfig` and `RenderState`, the build hash and the
  schema version (in the image record already, §6's build hash; in the sidecar of every other path), so a record's
  decoder is the reading build's registry plus the record's links. On read, before anything renders: (a) an id the
  build's registry lacks reads "state present, cannot recreate: link `<id>` (<block>) is not in this build"; (b) a
  changed definition: meanwhile, a record whose schema version differs from the reader's is refused the same way,
  "state present, cannot recreate: the decoder may have changed (schema version <a>, this build <b>)", the schema
  version covering every registry entry by its content (R-340), as §6's build-hash rule already refuses; the arm that
  names exactly the changed link waits on RQ-385; (c) never substitute: no default link stands in for an unknown one,
  and no default value for a missing parameter. One function of the contract reads every path.
- **H5. X5, old records.** A record whose `links` is `{}` (written before X1) is read with its links unrecorded, not
  refused as malformed. Under the same build hash it recreates under this build's defaults, labelled "links: this
  build's defaults"; under another it is "state present, links unrecorded", recreated only when the user accepts
  "Recreate with this build's default links", and then badged "links assumed" (the canvas badge, R-479 E7, and the
  import dialog); never silently. The record layout's version is bumped to 4, an R-71 proposal confirmed with the magic
  at the M7 gate (REQ-TOOL-109; R-380's 3 is the layout before X1), in one layout change with R-484's tier flag (J5),
  TASK-M7-44. The other paths have no version byte: a pre-X1 snapshot, share link or spec is recognised by its empty
  `links`.
- **H6. X6, capacity.** TASK-M7-44 re-measures at the new payload, a saved tilted chart and a non-default link
  included, at 64² to 1024², for tier 1 alone, tiers 1 and 2, and all three (R-484), and rewrites §7's table with the
  measurement. The bound it is read against: a tile holds a record of `3·side²` bits, so at 64² one RGB tile holds a
  record of at most 1,536 B, a payload of at most 1,516 B deflated. The writer never truncates: a record that does not
  fit (under R-484, a tier 1 that does not fit) is reported "not embedded", and the `tEXt` chunk carries it whole.
- **H7. X7.** A keyframe's state is its `SimConfig`, links included, so a change of a link or a parameter between
  keyframes is a sim-key change at that keyframe, a cut, as a chart switch is (Part 3). Meanwhile parameters are never
  interpolated (RQ-384); nothing waits.
- **H8. X8.** The sim key and the payload compatibility signature hold each block's id and parameter values, compared
  bitwise; a cache entry made at `μ_max = 5` never serves a request at `μ_max = 4` (C13).
- **H9. Where it is built.** X1, X2 and C6: TASK-M2-21 (amended). X3, X4's (a), (c) and meanwhile (b), and C11's
  unknown-id arm: TASK-M7-31 (amended). X4's per-link arm: TASK-M7-45, a leaf waiting on RQ-385. X5 and C12, X6, the
  version bump: TASK-M7-44 (with R-484's tiers). X7: TASK-M8-31 (amended). X8 and C13: TASK-M5-06 (amended). C9:
  TASK-M8-53 (with R-484's T1). C10: TASK-M7-32 (amended; REQ-VAL-098's golden).
- **H10. qa's files (R-290, forced by X1; decided per R-369).** Filling `Links` breaks every struct literal `Links {}`
  and every pinned canonical text with `"links":{}`. These are qa files and **must change** in TASK-M2-21's qa commit
  and only there, the PR listing each `M` line with its reason and the code reviewer confirming no other assertion is
  weakened: `crates/engine/tests/qa_TASK-M0-18.rs` (`Links {}` at :34; the texts at :59 and :116),
  `crates/engine/tests/qa_TASK-M6-28.rs` (:45), `crates/engine/tests/qa_TASK-M2-22.rs` (:111),
  `crates/engine/tests/qa_TASK-M6-24.rs` (:54), `crates/engine/tests/qa_TASK-M1-11.rs` (:294),
  `crates/engine/tests/qa_TASK-M6-29.rs` (:52), `crates/gui/tests/qa_TASK-M6-26.rs` (:1157) and
  `crates/gui/tests/qa_TASK-M6-24.rs` (:91). The implementer's own follow in the same task:
  `crates/engine/src/contract/sim_config.rs`, its `tests/canonical.rs` and `tests/conformance.rs`,
  `crates/engine/tests/nav.rs`, `crates/engine/tests/bringup.rs`, `crates/prin/tests/profile.rs` (:141, :407),
  `crates/prin/src/profile/run.rs`, `crates/gui/src/mock/mod.rs`, `crates/gui/src/tests/support.rs` and
  `crates/validation/src/decode_f32_eps.rs`. The same files hold `Chart {}`, so the task that fills the chart params
  in the contract changes them again, under the same exception. The version bump (H5) changes
  `crates/render/tests/qa_TASK-M7-27.rs` (`DOC_VERSION`, :19 and :20) in TASK-M7-44's qa commit. The lists are a
  survey of the current tree; the qa reviewer confirms them against the build.

*What it amends:* dd_image_embedding §6 (the list, the identity, old records), §7 (re-measured, never truncated) and §9
(the fourth outcome, the golden test); export_animation Part 3 and Part 6; gui_state_contract §2 (`Links`); render_gui_spec
§ "Export & share" and §G9. No earlier ruling's decision changes; R-81's contract names hold for the new fields, and
R-309 and R-318's one canonical serialisation is what carries them.

R-483 is in the "design" group of `plan/rule_groups.yaml`.

Adds REQ-SYS-083 (X1, with A3), REQ-SYS-084 (X2), REQ-TOOL-171 (X4, unknown and never substituted, C11), REQ-TOOL-172
(X4's per-link arm, rq RQ-385), REQ-TOOL-173 (X5, C12), REQ-TOOL-174 (X6), REQ-TOOL-175 (X7), REQ-TOOL-176 (C9) and
REQ-SCHED-100 (X8, C13); changes REQ-TOOL-065 (X3), REQ-TOOL-066 and REQ-TOOL-112 (X4), REQ-TOOL-109 (the version),
REQ-VAL-098 (C10), REQ-SCHED-048 (X8), REQ-CHART-033, REQ-CHART-052 and REQ-GUI-036 (notes).
