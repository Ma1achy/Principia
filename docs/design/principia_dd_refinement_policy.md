# Refinement policy — `Policy::Tolerance`

**Status: v0.5. Works, failure modes measured, two known defects.** Settled enough to build on;
expected to improve in the real build.

**Evidence base:** `prin-rs` — `FINDINGS.md` §5 (the policy), `README.md` §7 (the scheduler),
`results/tolerance_scaling/README.md` (where the saving does and does not generalise).

**Supersedes** `principia_ARCHIVE_dd_refinement_criterion_v0.md` and
`principia_ARCHIVE_dd_tree_dump_analysis_v0.md`. Read those only for method and for the record of
how the answer was reached; **do not implement from them.**

---

## 0. What the mechanism is actually for

**Progressive display, and arbitrary zoom. The compute saving is a bonus and is not the argument.**

This was misread for a long stretch, including in this corpus. The quadtree's value is:

1. **Time to first frame.** The root quad is `N² = 64` footprints — effectively instant. You see the
   slice immediately and it sharpens. That is what makes tilting and slicing feel responsive, and it
   is **independent of what the total saving turns out to be**.
2. **Arbitrary zoom.** A uniform grid cannot zoom past its own resolution. The adaptive tree plus the
   linearised decoder (`principia_deep_zoom.md`) reaches, on the f32 GPU path, its measured floor, quoted
   with the coordinate magnitude `|x₀|` (deep zoom §1 and §2; REQ-DEC-051); a floor near ~50 needs the sum
   and the integration in f64 (R-632, closing RQ-578). **This is the feature; the tree exists for it.**
   *Was:* "The adaptive tree plus the linearised decoder (`principia_deep_zoom.md`) reaches depth ~50."
3. **Total compute**, which varies enormously by slice and is the subject of §5.

> A frame does not have to converge within the frame budget. **The application has to stay
> responsive** — show something immediately, keep improving. Those are different requirements and
> only the second is a hard constraint.

---

### 0.1 In view, the camera decides depth and the criterion decides ORDER

**Landed at prin-rs `52caf14`.** A quad may stop only if its texel is at or below one screen pixel:

```
Keep   ⟺  n_unresolved == 0      AND  tile_size_px ≤ 1
Floor  ⟺  area floor fired       AND  tile_size_px ≤ 1
```

**Why.** `alpha_area` measures unresolved area — a *physics* quantity — and cannot see that the
display still wants pixels. It was flooring quads the camera needed, so zooming in made texels
**grow** (39 → 181 px, a 4.63× climb) and `max_depth` went **backwards**, 12 → 8, while the camera's
target depth rose to 14. **The floor was not wrong about physics; it was being asked a question
outside its domain.**

**The consequence, stated rather than inferred.** `adequate` is `tile ≤ 1` and the `ScreenFloor` veto
is `tile ≤ 1` — **they meet on the same value**. So every in-view quad above the screen floor must
split and every one at it stops. **The in-view tree is complete at screen resolution**, which is what a
slippy map displays. **Must-split is the at-rest target:** during a gesture the frame budget governs —
ancestors show, so there are never blanks — and completeness resumes at rest.

**Shipped as a trigger** (`gui::real::FLOOR`), and measured against the veto (Keep first at any size) in
`engine/examples/adaptive_measure.rs`, near-field and `config_stability` at horizon 10 on a 256 px screen. At `N = 8`
the veto used 0.89 and 0.98 of the trigger's trajectories, keeping 13% and 2% of the screen above the floor, with image
error 0 and 0.00017. At the shipped `N = 64` the two trees are identical: no 32 × 32 quadrant is wholly resolved above
the floor. The veto would also bring back the zoom regression above, for any field coloured by a quantity the resolve
does not check (it reads the shape and the event class only). `decide` runs on 8 × 8 blocks of footprints inside each
64 × 64 quad (`gui::real::DECISION_GRAIN`); a block's decision is its quadrant's. With `E = 0`, or a copy refused, the
camera alone decides; a resolved quad with a seam footprint stops as `Seam`. `Undetermined` stops a block only under
the veto, and only where every unresolved footprint is exhausted. Under the trigger an exhausted quad in view splits to
the floor like any other: a quad decided while its copies are still to come splits, so stopping it once they land would
make the converged tree hang on when they landed. So under the shipped trigger the criterion's `tau` changes no depth in
view; it weighs only the planner's order.

**Past the floor and off screen the criterion decides** (`engine::quadtree::adaptive`). At or below the floor in view,
and off screen at any size, a resolved block keeps, §2's stop floors, a repeated decode stops as `Collapsed`, an
exhausted block is `Undetermined`, and an unresolved block splits, down to `MAX_REL_DEPTH` or the picture's budget. A
quad there whose copies are still to come waits for them, so the converged tree does not hang on when they landed.
`ScreenFloor` is now only the camera's stop for a quad with no copies to read. Off-screen quads are asked for after the
picture's while the refinement's cap has room.

**The exponent's unit in the build** is the child quad against its own box in an ancestor: `alpha_area = log₂(4^k ·
s_coarse / s_fine) / k`, `s` the structured unresolved footprints (zero below `refine_structure_min`), the ancestor the
grandparent (`k = 2`) where it is resolved, else the parent (`k = 1`). Texels are cell-centred and tile the quad, so
every footprint weighs one; prin-rs's half weights on quad edges, and its edge-share guard, are for samples on cell
corners and are not ported. A block whose every unresolved footprint is exhausted is never floored.

| region | who decides depth | what the criterion does |
|---|---|---|
| **in view, above screen floor** | the **camera** — must reach `tile ≤ 1` | decides **order** only |
| **in view, below screen floor** | the **criterion** — depth where unresolved | decides depth |
| **off screen** | the **criterion** | decides depth; adequacy is read as *met*, stored nowhere |

**Off-screen is adequate by definition.** `tile_size_px` is a ratio of sizes with no position term —
the same property that keeps `veto` free of `cx`/`cy` — so taken literally it would force the whole
plane to screen depth. Off-screen quads read adequate at query time.

**This subsumes the missing `target_depth` driver.** A quad shallower than the camera wants simply
cannot stop, so no separate wiring is needed.

**It does not reopen the degeneration `alpha_area` exists to close.** Measured on the cases that
matter: `config_stability` +5.5% quads with the floor still stopping 343 leaves, against `alpha_lo =
0` at +49% stopping none; `preset_shape_h1` +18% vs +222%. `cap frac` 0.69 / 0.52 against the
degeneration's ~0.99. **Bounded by the screen; the hole stays closed.**

**Converged, the line is flat:** 1.51, 1.38, 1.53, 1.50 px across the last two octaves, ±5%, `p50`
1.00–1.41.

**So the role of this document shifts.** §0 says the quadtree is for progressive display and arbitrary
zoom. Both still hold — but **in view, "arbitrary zoom" is now delivered by the camera, and the
criterion's contribution there is the order in which the complete tree arrives.** Its depth decisions
govern supersampling and off-screen work, both capped by `MAX_REL_DEPTH` (scheduler Part 3).

**Supersampling means depth, not copy count.** Every footprint carries the same `E + 1` copies at every level: copy 0
the centre, copies `1..E` a fixed Halton (2, 3) prefix over the footprint cell in chart coordinates, the same prefix at
every footprint and every level. `E` comes from the Run window's tier (High, the default, is `E = 3`) and does not
adapt. Where a footprint is unresolved, what adapts is depth: the quad splits and each child carries its own `E + 1`
copies. The display resolves a texel's copies as their mean colour in linear light.

---

## 1. The split rule — no exponent in the split test

```
split(quad)  ⟺  any footprint f in quad is unresolved

unresolved(f)  ⟺  ensemble_spread(f) > tau       the payload has not settled
                ∨  the copies disagree on event class
                ∨  the footprint is undetermined  (non-finite spread, or an unusable copy)
```

**The split threshold is `tau`, on `ensemble_spread`.** `eps` is the scoring tolerance: the error a refined picture is
measured against (§5), never the split test. They are two numbers, and `tau` is not `eps` times a constant (§5.2).
**At `E = 0` nothing splits on spread:** one copy has no spread and no event-class disagreement, so only the screen
floor and an undetermined footprint drive depth.

**No latch in the first build.** `unresolved(f)` reads the footprint's spread at the current boundary only; a
footprint that once exceeded `tau` and has since settled is resolved. A latched running maximum is later work, measured
in step 6.

**A footprint undetermined by a regularised copy's step budget does not split** below the screen floor, or under the
veto; in view above the floor the camera's must-split splits it like any other (§0.1). Its copy ran out of its budget (the
sticky `budget_exhausted` flag, integrator contract Part 6), and halving the cell does not help it: it takes §6's
`Undetermined` decision, never `Split`, and is never discarded and never treated as resolved. Its remedy is finer steps,
as an explicit re-run, never an automatic one. **`Undetermined` keys on budget exhaustion only, never on the cap-hit
bit (bit 31 of `budget_bits`):** a copy that hit its step-size cap or floor but finished its budget is usable. The copy
is unusable from the first landing after the one its budget ran out on (`Record::first_unusable`). The other undetermined footprints (a non-finite
spread, an unusable copy of another kind) split as above.

**An unusable copy.** A copy is unusable iff its `state ∈ {sim_failed, decode_failed}` or its `budget_exhausted` bit is
set: a bit test on the copy's `sample_descriptor` `state` (payload §2) and its `budget_bits`. So the second undetermined case of `unresolved(f)` above is "some copy of
`f` is unusable", and "an unusable copy of another kind" is a copy whose `state` is `sim_failed` or `decode_failed`;
a budget-exhausted copy is the kind the paragraph above takes out of the split.

**`tau` is a threshold in `ensemble_spread`'s own units** — the same units in every region. The previous
policy's threshold had to sit *inside a distribution whose median moves six orders between regions*,
which is why it needed per-region tuning and never got it right.

**`eps` is not the quality knob.** The tiers don't key off it; it stays the tolerance a refined picture is scored
against.

**A footprint that straddles a declared seam** *(15 Nov 2026, TASK-M2-59; REQ-CHART-094; ported from
`principia_chart_composition.md` § 7.4)*. A composed chart is continuous away from its declared seams (the chart-space
model's Theorem 10); across one, two nearby pixels can be far apart in `Z`, and the difference belongs to the chart,
not the dynamics. Three rules follow, for composed charts only: a chart of today's `kernel::chart::REGISTRY`, masked or
not, is bitwise today's.

- **Jitter stays in the chart's own coordinates** (R-80, R-100; scheduler contract Part 9): `copy_index` offsets
  `(u, v)`, and the warps and the pair map run on the offset coordinates. No copy is moved off a seam, and none is ever
  dropped: every copy stays in the SSAA pool and the spread pool (generation root, "Ensemble spread — the two bounded
  contributors").
- **A copy that straddles a seam is flagged and kept.** A footprint is `seam_straddled` iff its copies aren't all on one
  branch, read from each copy's `branch` word (`principia_chart_reference.md` § 6.7); a copy the chart's mask blanks
  reaches the pass as its record's `decode_failed` and is on a different branch from one it doesn't, so a mask counts as
  a seam. The flag is a pure function of the pixel and the copy index, evaluated in the resolve pass on the GPU, only
  the verdict returning.
- **Its spread is `seam-contaminated`, never read as chaos.** On a flagged footprint `spread_shape`, `spread_event`,
  `ensemble_spread` and `error_ratio` keep their values and carry `seam-contaminated`, in the readout and as an overlay:
  the spread is large because the copies began on different branches, and a branch jump inflates `sigma_E(0)`, pulling
  `error_ratio` to 1 where it can hide integration error. What clears a flagged pixel is `worst_energy_drift`, per copy
  against its own `E₀`, which a seam can't contaminate.

**The seam clause on `unresolved(f)`.** A declared seam is a curve at every depth, so `unresolved(f)` would stay true
along it for ever and the scheduler would chase the chart's own fold as structure. So on a flagged footprint the
spread clause and the event-class clause do not fire; the undetermined clause
does not fire on a copy the chart's mask made unusable, and still does on a non-finite one. Unless that clause fires,
the footprint leaves `n_unresolved`, and it is **not** a resolved footprint: it is counted by `n_seam` (generation root
§3.7), and a quad with no unresolved footprint takes §6's `Seam`. A flagged footprint whose undetermined clause fires
on a non-finite copy is unresolved, counted in `n_unresolved` as any other, since the seam contaminates its spread and
not its failure. *(15 Nov 2026, TASK-M2-59, Codex review of PR #545; was: "The footprint leaves `n_unresolved`, and it
is **not** a resolved footprint: its quad's decision is §6's `Seam`, counted by `n_seam` (generation root §3.7).")* In view the criterion decides order (§0.1), and `coherence = 1 − n_unresolved / N²`, so a quad
of flagged footprints reads full coherence and is evicted early, stated and accepted. **The price:** real structure
crossing a seam isn't chased inside the flagged band, one footprint wide; in view the camera still decides depth, so
the band narrows with zoom, and unflagged neighbours fire as before. A final-condition chart's dynamical folds aren't
declared seams, and stay real structure.

---

## 2. The stop rule — `alpha_area` is a DIMENSION, not a tuned constant

A fractal region is unresolved at every level and would descend forever. The stop is an exponent on
the quantity the policy actually optimises — the **unresolved area**:

```
alpha_area = log2( unresolved_area(coarse) / unresolved_area(children) )
```

**A line reads 1. A sea reads 0. A boundary of box dimension `d` reads `2 − d`.** So `alpha_lo` is a
*dimension threshold*, which satisfies the derive-or-absent rule — and it means **the scheduler can
report a measured box dimension as a by-product**, which is a Paper 2 quantity falling out of the
renderer for free.

Shipped default **`alpha_lo = 0.005`** (it stays, R-42): floor only where the children resolved essentially nothing,
judged as no-gain at a noise margin rather than as a dimension cut. At `0.2` the same floor costs
**11% of `config_stability`'s resolvable pixels** and puts its tree *above* uniform at its own error.

### 2.1 Two structural details, each of which cost a measurement

**The exponent is judged over TWO levels, from the grandparent's quadrant.** A footprint cell on a
quad boundary is shared by both quads at half weight, while the finer grid below locates the same
structure on one side at full weight — so a shore in an edge cell reads *no gain* on one side and
*infinite* gain on the other, and its children floor. From the grandparent's quadrant, whose cells
split cleanly at the midlines: **min 1.00, max 1.05 over 15 splits, against 0 under the one-level
form.** This is a constraint on the tree walk, not an optimisation.

**Noise is told from structure by NEIGHBOUR AGREEMENT, per footprint** — not by a coherence statistic
with a base rate in it. An unresolved footprint counts as structure iff **at least two of its eight
neighbours share its class and land within ~11° on the shape sphere**. A sea's neighbours are
independent draws, so two agreeing by chance is a few in ten thousand. Calibrated on white noise and
nearly inert on real charts, where seas are coherent sponges rather than white: it floors **2–37
quads where the dimension floor floors 262–334**.

### 2.2 TWO KNOWN DEFECTS IN `alpha_area` — both ruled (R-42)

**It cannot tell an empty mask from a full one.** Both return exactly `0.0000`, so any positive
`alpha_lo` floors on either. This is a **can't-fail test inside the floor itself**, and it costs
`near-field` its `t = 50` descent: 21 quads at error 0.103 with 93% of the frame resolvable, against
829 quads at error 0.00000 with `alpha_lo = 0`. **Fix (R-42):** tell the empty mask from the full one by
`n_unresolved`.

**The exponent goes negative on sea charts at tight `eps`** (−0.020 to −0.076 at `eps = 1e-3`): the
children found *more* unresolved area than the parent, so `d = 2 − α` reads **above 2 — impossible in
the plane**. The dimension interpretation has lapsed and **the floor fires anyway, hardest where
refinement is discovering structure.** Worst possible failure direction. **Fix (R-42):** refuse the floor on a
negative exponent.

---

## 3. Merging — the split rule read backwards

Under a live playhead the field changes as `t` advances, so the tree must **coarsen**:

> A parent whose four children are all leaves that did not split this boundary is **merged back** when
> the parent has become resolved (`Keep`) or its split shows no gain (`Floor`).

Children become `Decision::Merged`. **`QuadTree::resident` — what a live design actually holds — is
tracked separately from `quads_computed`.** On the moving pulse, prin-rs's resident runs 37 → 85 → 37 → 69
while 181 quads are computed. The build does not produce that shape: its stop floors the band at its widest (area
exponent 0 against a box as unresolved as the quad), so resident falls mid-march, 117 → 13 → 117 → 61, with 285
computed (`plan/KNOWN.md`). **The moving pulse is a synthetic field, not a chart slice:** a step with an
unresolved band around it whose half-width is `w(t) = w_max sin(πt/t_max)` (prin-rs `src/testing.rs:162`), defined in
`fixtures/moving_pulse.toml`. There is no latch in the first build: each boundary's decision reads that boundary's
spread alone. A per-footprint latch is later work. Its cost, the extra resident quads, is measured by
`engine/examples/merge_measure.rs` on §5's `near-field` and `config_stability`: +5.8% and +1.6% mean resident, both
capped by the full tree to the budget's level. `deep interior` and `tilt_plambda` are not measured yet.

A merged parent remembers its structured weight so it is not re-split into the same children every
boundary; the memory stands while that weight stays within `refine_merge_band` (a factor of two) of
where the merge was judged, read afresh at each boundary. There is no expiry flag and no time-to-live.

**In the build** (`engine::quadtree::adaptive::live`). The tree is decided afresh at each landing from
the quads held there, so a parent that has become resolved already reads `Keep` and its children drop
out, and a leaf a cap stopped is decided again like any other: nothing is terminal. The live tree adds
what one landing cannot say: the resident quads (a quad not yet held at a new landing hides those under
it until it lands), the no-gain merge (a split parent every child quad of which stopped as `Floor`
where the criterion decides, by its own criterion and not a Floor its own memory made, is merged back at
the next pass, which under the block grain may be fewer than four children), its memory, and the counts: resident, computed (a quad counted once held, and
again when taken in after a merge) and merged (quads released under `Keep`, `Seam`, `Floor` or a
standing memory; a quad under a cap, the budget or an unreadable block is dropped, not merged). In view above the screen floor the camera splits, so merges happen
only where the criterion decides depth.

**Two subtleties, both measured in prin-rs:**

- **Expiring a memory by DELETING it is the opposite of expiring it.** prin-rs's `decide` reads *no
  memory* as *never merged for no gain* and floors, so clearing floored **more** — 421 quads against
  645. In the build the memory itself is what holds the parent, so deleting it re-splits instead; the
  same rule holds in its other form: a memory is dropped only when its parent splits again, resolves or
  is released, never because it was not read (a parent not yet held at a new landing keeps it), nor
  because a quadrant that outranks `Floor` (`Undetermined`, `Collapsed`) names the parent's whole stop.
- **A capped leaf must stay re-decidable.** A leaf stopped by the camera floor originally left the
  frontier permanently, so a parent that later resolved could never merge it — **149 quads against a
  static 69, finer rather than coarser.** Caps are re-tested every boundary, because a resolved quad
  is decided *ahead* of the caps. On the build's pulse the control (caps never decided again) holds
  105 quads at the horizon against the static tree's 61.

---

## 4. THE METRIC MUST BE PAYLOAD-SPACE. THIS IS NOT OPTIONAL.

**`error(B)` scored in OKLab is void**, and every conclusion drawn from it with it.

The shipping colouring auto-ranges lightness **per region**. So a smooth region's `1e-8` residual
counted as error at every depth, and **breadth-first came out near-optimal by construction of the
metric**. That is the entire explanation for the long-standing "nothing beats uniform" result.

**Score on the payload:** `shape_vec` and event class, against a fixed `eps` in `spread_shape`'s own
units. Shader-agnostic — which is what the architecture wanted anyway, and it resolves the tension
between "refinement must be shader-independent" and "the metric is a colour distance".

**Any future criterion work scored in render space is void before it starts.**

---

## 5. WHERE THE SAVING GENERALISES — and where it does not

**The saving is a property of the FIELD, not of the policy.** Measured across four charts, three
horizons, three tolerances:

| | tolerance vs uniform |
|---|---|
| Burrau regions (`near-field`, `deep interior`) | **5–37×** |
| `config_stability`, `tilt_plambda` (arbitrary latent slices) | **~1×**, sometimes below |

**Read `dp/u` before `tol/u`. This is the methodological result the rest depends on.** A low saving
has two causes — *a field with nothing to find*, and *a policy failing to find it* — and **only the
exact optimum separates them.** Both occur on the same chart one decade of `eps` apart.

On the sea charts the **exact-optimum ceiling is 1.08–1.44×** over breadth-first in all 24 fixed-target
cells, at every horizon, and the policy sits at 1.10–1.45× of that. **It is not underperforming. The
optimum is breadth-first.**

**And that is not bad news for interactivity.** Breadth-first is exactly what progressive display
does — it improves the whole frame evenly, which is what you want while someone tilts. On those charts
the best refinement order and the best *display* order coincide.

### 5.1 `sea_fraction` is the regime test, and it is computable before any descent

`sea_fraction(eps)` is the footprint-spread CDF. Its sensitivity says whether the threshold sits **in
the bulk or in a gap** — and *failing to cut the bulk is what makes the policy simultaneously good and
untunable* on those charts.

**The estimator** (`engine::quadtree::sea`) reads `k` footprints of the deepest level at the Halton (2, 3)
points of the view's square, the share of them over `eps` the estimate. The points are deterministic, so
its error has no general bound; a random sample's `√(p(1 − p)/k)` is the scale it is compared against, and
on the two measured views every estimate fell within three of it. It names the regime (gap under 0.005, bulk over 0.05) *before* descending,
which affects tiering, budget prediction, and possibly the UI.

### 5.2 The tolerance is inert exactly where the policy works

`deep interior` returns **the same quad count at all three tolerances at all three horizons** —
225/225/225, 313/313/313, 309/309/309 — while delivering the grid's best saving, 16.3–18.6×. The sea
charts, where the policy delivers least, are the **most** tolerance-sensitive.

**Two causes of an inert `eps`, separated by the sea span:** a frozen tree with a *frozen*
`sea_fraction` is a gap in the field; a frozen tree with a *moving* `sea_fraction` is **another stop
overriding the tolerance** — `near-field` at `t = 50`, bitwise one tree while `sea_fraction` runs
0.0479 → 0.1011.

**`tau` is a second threshold and is not `eps` times a constant.** The working value ran `eps`,
`eps/10`, `eps/100` across `t = 13, 23, 50` on one chart, and `eps/3.3` over-refines `deep interior`
by 2.4× for no error gain. **Calibration moves cells by an order** — `near-field` at `t=13, eps=1e-3`
runs 0.30× at `tau=eps` and **15.26×** at `tau=eps/3.3`.

---

## 6. Decision variants, and the second budget line

`Keep`, `Split`, `Floor`, `ScreenFloor`, `Undetermined`, `Collapsed`, `Merged`, `BalanceForced`, `IntegrationFloor`.

**`IntegrationFloor`** (`engine::quadtree::adaptive`): a block stops there where, among its unresolved footprints, at
least `refine_floor_share` have a copy whose separation hit the regularised floor and at least as many a drift-suspect
copy, and its quad's box in the parent reads the same (persistence over one level). It is read where the criterion
decides, before the area exponent and the trust rule, never on a block that is blind (out of steps or unreadable) or
collapsed. Terminal: a finer cell re-samples what the integrator does not resolve. It does not read `saturated`, which
the entry-cap hit sets on nearly every regularised copy.

**`BalanceForced`** (`engine::quadtree::adaptive`, `Policy::balance`): after the criterion, a leaf the view sees two or
more levels coarser than a leaf beside it across an edge is split, to a fixed point, its node marked `BalanceForced`
where no quadrant split for the criterion. Only a Keep, Seam or Floor leaf is split this way, never a terminal stop or a
cap, and never past the deepest level the view allows. The quads it makes are counted (`Tree::balance_forced`) so the
share of the budget spent on geometry rather than physics is read, not inferred.

*15 Nov 2026 (TASK-M2-59; REQ-CHART-094; `principia_chart_composition.md` § 7.4):* and **`Seam`**. §0.1's
`Keep ⟺ n_unresolved == 0 ∧ tile_size_px ≤ 1` reads that count as resolved, and a seam-flagged footprint is not (§1).
So a quad with any flagged footprint and none unresolved, which would otherwise keep, takes `Seam`: it stops, with
`Seam` its stop reason in the breakdown, and `QuadReduction`'s `n_seam`, evaluated with `n_unresolved` (R-142), shows how
many of its footprints are flagged. R-603's `Undetermined` is the pattern and not the variant, since it means finer
`eta`.

> **`Undetermined` means FINER `eta`, NOT FINER CELLS.** For a footprint undetermined by a regularised copy's step
> budget the finer steps are an explicit re-run, never automatic (R-603). That is a **second refinement axis** and
> nothing in the architecture currently has one. It measured **exactly 0.0000 in all 36 cells** of the
> tolerance grid — but that is a property of the **shipped step control**, not of the policy. A chart
> that still integrates badly reintroduces it, and the budget model would then need two lines.

**Report the stop-reason breakdown WEIGHTED BY THE SUBTREE EACH STOP FORECLOSES.** Only **4 leaves**
read `floor` at level 2 in the `near-field` case — each foreclosing a quarter of the frame, suppressing
a descent that reaches 829 quads at zero error. **A decisive stop reads as a rounding error in a leaf
count.** This extends the standing rule (never quote a leaf count without its stop breakdown).

---

## 7. Open

- **The two `alpha_area` defects** (§2.2). Both are bugs with reproductions; the fixes are ruled (R-42) and land
  with the refinement task.
- **The `sea_fraction` estimator** (§5.1) is built; its accuracy on a deeper lattice than 8 is unmeasured.
- **Depth beyond level 6.** Every tree in the tolerance study is capped; nothing is known past it.
- **A calibrated grid.** All 36 cells ran shipped defaults; a calibrated `tau` moves several by an
  order.
- **The live playhead.** The tolerance study is static descents. Merging is measured on a pulse
  fixture but not under real camera motion.
- **Frontier scoping.** The camera now reaches depth (§0.1) but the frontier is still unbounded —
  29 → 585 quads while in-view work stays ~130, so the camera is a tie-break rather than a filter. A
  naive cull evicts faster than the descent refills and **stalls worse than the unfixed version**
  (170 px, 4 in view). The margin must be **derived from the refill rate**, which §0.1 has made
  computable: the in-view descent is now bounded by the screen floor rather than unbounded.
