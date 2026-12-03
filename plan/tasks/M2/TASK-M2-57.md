# TASK-M2-57 — The decoder's mirror step removed, latent β over the full circle ⚑

- **Milestone:** M2
- **Depends on:** TASK-M2-40, TASK-M2-107
- **Reviewers:** code, qa, physics
- **Pitfalls:** none
- **Size:** ~400 lines, the tests included

## Goal
The decoder's mirror step goes, and latent `β` runs over the full circle, so every chart, the shape
sphere included, uses one decode path with no special case, and a lower-half state encodes to `β ∈ (π, 2π)` in place
of a mirrored state. `β = π·σ(z_β)` already covers `(0, π)`, so any full-circle link changes every stored latent `z`:
there is one periodic `β` link, the presets and goldens whose plane runs along `z_β` are redefined in the new
coordinates, and an unpinned old saved chart is converted from `sigmoid_beta` with a notice.

## References
- `docs/design/principia_dd_decoder.md` § "3.2 Configuration — hyperspherical mass-weighted Jacobi"
- `docs/design/principia_dd_decoder.md` § "3.3 Canonicalise"
- `docs/design/principia_dd_encode.md` § "3.2 Canonicalisation `C` — the exact ordered procedure"
- `docs/contracts/principia_inverse_encode_contract.md` § "Part 1 — What encode is: a quotient map onto a section"
- `docs/design/principia_chart_reference.md` § "3. Shape-sphere chart `(θ, φ)`"
- `docs/design/principia_lines.md` § "8. Traces"
- `docs/design/principia_dd_generation_root.md` § "3.9 The link registry (consolidated from chart contract Part 2.5)"

## Deliverables
- **First, on its own commit, before the decoder changes: the retired-link fixture,** `fixtures/retired_beta_links/pre_m2_57.json`, written through the decoder as it stands: for
  each of `sigmoid_beta`, `tanh_beta` and `softsign_beta` as the `β` link, the pixels' latent coordinates, the four
  blocks' links and each pixel's decoded starting state as f32 bits, the kernel's f32 decode, with the commit and the
  command that wrote it recorded in the file and its row in `fixtures/README.md`. The precision is f32 because that is
  where conversion can change the last bits (dd_decoder § 3.2, "How a stored value converts"), and an f64 fixture would
  leave the second arm of `retired_link_fixture` unexercisable by construction. Its pixels span `z_β`: for each link,
  257 values, `z_β` the link's inverse of `β = π·k/258`, `k = 1 … 257`, at the fixture's other latent coordinates.
  Every bit in it comes from the baseline commit's decoder and none is edited by hand: it may be written again only by
  running the baseline commit's decoder, never through any later decoder, and only as the bounded extension the
  acceptance line gives. TASK-M7-45's retired-link arm reads it.
- Built to the full-circle link and the signed encode TASK-M2-107 defines in dd_decoder § 3.2 and § 3.3 and dd_encode
  § 3.2; this PR corrects them only where the built code differs, under physics review.
- The decoder without its mirror step, in `crates/kernel` (its shared CPU/GPU source, the generated WGSL regenerated
  from it), the encode to `β ∈ (π, 2π)` for a lower-half state, and the shape sphere through the one decode path.
- The sections marked "[mirror-step removal …]" are rewritten by TASK-M2-107 to the decoder this task builds, in force
  when it merges; this PR corrects them only where the built code differs.
- In the PR: every stored `z`, IC save file or test that relied on the old mirrored encode, and the effect on default
  windows of twice the area in `β`.
- **One periodic `β` link:** the full-circle link is the `β` block's only link. dd_generation_root
  § 3.9's `β` rows and codomain, and the generation root's `β` codomain and default, are rewritten to it by TASK-M2-107;
  the registry in `crates/ledger` is built to match. The three bounded maps are not deleted: they stay as conversion
  sources only, their forward maps kept for converting an old saved chart and for the `latent_conversion` control "a
  value converted by the wrong link fails", not selectable on any block and not counted as `β` links. The PR lists
  what the single `β` link changes in built code (the validation matrix's 54 link selections become 18). A second `β`
  density is not met meanwhile: no second `β` link is added.
- **Presets and goldens whose plane runs along `z_β` redefined, not converted:** each an affine
  plane in the new coordinates, a deliberate change exempt from the conversion test, the PR recording each with why;
  the goldens among them regenerated. No non-affine latent chart kind is defined for them.
- **An old saved chart's `β` link:** converted from the `β` link it pins where it pins one, else from `sigmoid_beta`, the default, with a notice on load naming the assumption.

## Acceptance tests
- On the same baseline commit: `fixtures/retired_beta_links/pre_m2_57.json` written through the decoder as it stands, before
  any link changes, for `sigmoid_beta`, `tanh_beta` and `softsign_beta`: latent coordinates, the four blocks' links and
  decoded starting states as f32 bits, the writing commit and command recorded, every bit from the baseline commit's
  decoder and none edited by hand (read by TASK-M7-45's retired-link arm).
- `cargo test -p kernel retired_link_fixture` — once the periodic link and the conversion exist: every fixture pixel
  decoded through its retained retired link equals the fixture's starting state bit for bit; and, for each of the three
  links, at least one fixture pixel whose `z_β`, converted to the periodic link and decoded, differs from the fixture's
  state in at least one bit. **The search is bounded, its budget fixed here and never raised after seeing results.**
  If a link has none among its 257 pixels, the fixture is written once more, by running the baseline commit's decoder,
  with that link's pixels extended to 4097 (`z_β` the link's inverse of `β = π·k/4098`, `k = 1 … 4097`), never
  edited by hand; that is the whole budget. Why these sizes: if conversion moves a bit at even 1 value in 250, 4097
  evenly spread values miss it only by chance well under one in a million, and 3 × 4097 states as bits keep the fixture
  a few megabytes; 257 is the first write, a sixteenth of it. If a link still has no bit-changing pixel within the
  budget, the task does not loop: the PR lists the link; TASK-M7-45's converting-reader control is marked not
  exercisable for it, with the evidence (the pixel count and the conversion's largest difference over the budget, in
  units in the last place of each state word); and a REVIEW_QUEUE entry goes to the owner as a report against the
  premise that conversion can change the starting state's last bits. The second arm then checks such a link,
  listed in the test with its queue entry, the other way: no budget pixel changes a bit. It is reported, never counted
  as passing. Controls: a fixture state with one bit flipped fails the first arm; a fixture holding only pixels where
  conversion is exact, for a link not so listed, fails the second; and a listed link with a pixel where conversion
  changes a bit fails the second.
- `cargo test -p kernel mirror_step_removed` — a lower-half state off the collinear axes (`|λ̃_y|` well above rounding,
  as near the `−x` half-axis the encode can give just below `π̂`, dd_encode § 3.2) encodes to `β ∈ (π, 2π)` and decodes
  back to itself, not its mirror image; a latent-chart trace through a syzygy at `β = 0` and at `β = π` continuous; controls: the mirror
  step left in fails, a σ-type link that jumps at `β = 0` fails.
- `cargo test -p kernel latent_conversion` — every converted `z` decodes to the same system as its old `z`
  within the encode's physical tolerance `ε_phys` on the decoded state; a saved file of the old version converted on load, one of an unknown kind refused by `Saved::from_words`;
  the converted words marked with a new kind value; an old saved chart converted from the `β` link it pins, an unpinned
  one from `sigmoid_beta` with the assumption reported for the notice on load; controls: a value converted by the wrong
  link fails, an unpinned chart converted with no assumption reported fails.
- `cargo test -p gui mirror_step_presets` and `cargo test -p engine mirror_step_presets` — every chart preset each crate
  holds (the gui's in `crates/gui/src/explore/manifold_view/chart.rs`) whose plane doesn't run along `z_β`, converted,
  by the conversion test; each whose plane runs along `z_β` an affine plane in the new
  coordinates, listed in the PR with why.
- `cargo test -p kernel saved_chart` — the saved charts, converted, by the conversion test.
- `cargo test -p render --test debug_views`, `cargo test -p render --test qa_TASK-M2-32`, `cargo test -p validation --test
  decode_preset_golden` and `cargo test -p validation --test qa_TASK-M2-28` — the golden suites re-run with every
  golden's outcome classes identical and its regenerated hash recorded with the reason, in the GPU jobs that run them;
  a golden whose plane runs along `z_β` (the latent decode golden's `q₁[1]`, `q₂[1]`) redefined in the new coordinates,
  exempt, its regenerated hash recorded with why.
- `cargo test -p kernel --test roundtrip` — with the assertions the removal changes: T1 as the equivariance `E(Π·x)` = the
  mirrored `z` (`z_β → π − z_β` under the offset link, compared by its distance on the circle, `d`, dd_decoder
  § 3.2; the momentum controls reflected, `L_z` negated) in place of `E(Π·x) = E(x)`, and
  `t3_half_mirror` removed.
- `cargo test -p engine --test canon_gpu canonicaliser_seam_sweep` and `cargo test -p engine --test encode_gpu`, in the
  `gpu-kernel` job after `cargo xtask build-kernel` — the signed encode's `β` case (the sign and zero tests on `λ̃_x`
  and `λ̃_y`) equal bit for bit between CPU-f32 and the GPU on Metal and lavapipe over collinear states
  in random gauge whose rotated `λ̃_y` is a rounding residue of either sign, subnormal residues included; control: the
  plain float `λ̃` (`Canonical::lambda_t_y`, the superseded form), evaluated on the CPU under an unfused or flush-to-zero
  emulation, decides the case differently from the unflushed CPU on at least one input.
- `cargo test -p kernel --test ingest kappa_on_beta_seam` — the criterion, written here before the test runs,
  the control's factor `10³` included. **The seam state:** equal masses, `α = π/4`, `β = 0`
  (`λ̃` on the `+x` half-axis, `λ̃_y = 0`, off the `α`-pole), `I = 1`, momenta a fixed, recorded `(p_ρ, p_λ)` with no
  component zero and none above 1 in size, so `hₖ = ε^{1/3}·max(1, |xₖ|)` lies between `6.1·10⁻⁶` and about
  `8.3·10⁻⁶` at f64 (the largest `|xₖ|`, a position, about 1.37); it is put in a random gauge (a fixed, recorded
  turn), so that `C`'s `λ̃_y` is a rounding residue. **The off-seam states:** the same state with `λ̃` turned by
  `β = ±η`, `η = 10⁻³` rad, so `|λ̃_y| = sin(π/4)·sin η ≈ 7.1·10⁻⁴`, over 80 `hₖ`: no `hₖ` step, which moves
  `λ̃_y` by about one `hₖ` at most, crosses the seam from them. **Asserted:** `κ` at the seam state is finite and agrees
  with `κ` at each off-seam state to a relative tolerance of `10⁻²`, `|κ_seam − κ_off| ≤ 10⁻²·κ_seam` (`κ` varies by
  about `η` relative across `±η`; the difference's truncation and rounding are about `hₖ² ≈ 4·10⁻¹¹` and `ε/hₖ ≈
  4·10⁻¹¹`): `kernel::encode::ingest::weighted_encode_jacobian` takes `z_β`'s component of the central difference by
  the signed difference on the circle `δ` (dd_decoder § 3.2, "The distance between two `z_β`"; inverse_encode_contract
  Part 4, "How it is evaluated"). **The mass columns' three-point stencil:** a second seam state, `m₀ = 3·10⁻⁶ ≤ hₖ`,
  `m₁ = m₂`, its positions set so `α = π/4` at `I = 1` and `β = 0`, in a gauge the test takes from a fixed, recorded
  list of turns, the first whose three `E[β]` values in `m₀`'s column (`E(x)`, `E(x + hₖe_{m₀})`, `E(x + 2hₖe_{m₀})`)
  straddle the seam (not all within `π` of each other on the line), the test asserting that it found one: the `z_β`
  component of that column's unweighted three-point difference, unwrapped by `δ` against `E(x)[β]`
  (inverse_encode_contract Part 4, "The mass columns"), is at most `10⁻⁴` in size, the state staying collinear as
  `m₀` moves, so its true value is 0 and its computed value rounding: positions of about 400 (`‖ρ‖ ≈ cos(π/4)/√m₀`)
  times `ε`, over `‖λ̃‖` and `hₖ`, about `10⁻⁷`. **Controls:** the same
  Jacobian with `z_β` subtracted on the line fails: at the first seam state its `κ` exceeds the off-seam states' `κ`
  (their own, which no step crosses the seam to change) by a factor of at least `10³` at f64 (`π/(200·hₖ)` at the
  largest `hₖ`, `8.3·10⁻⁶`, is `1.9·10³`), the expected factor being about `π/(2hₖ) ≈ 2.6·10⁵` for an off-seam `κ` of
  order 1, the margin of about 100 covering that `κ`'s size, and the measured factor reported; and the mass stencil combined on the line gives a `z_β` component of
  at least `π/(2hₖ) ≈ 2.6·10⁵` in size, the straddle putting at least `2π` on one of its three terms.
- `cargo test -p engine --test lookup latent_plane_lift` — on the oblique latent plane `z₀ + u·q₁ + v·q₂` with
  `z₀ = 0`, `q₁ = 4e_β + 4e_q0` and `q₂ = e_q1` (a unit vector orthogonal to `e_β` and `e_q0`), the state whose
  encode is the plane's point at `u = 1, v = 0` (`z_β = z_q0 = 4`, every other component 0) lands on the chart with
  `|u − 1| ≤ 10⁻¹⁰` and `|v| ≤ 10⁻¹⁰`, its lift taken by least plane residual (dd_decoder § 3.2, "Stored reduced or
  unreduced"): the bound is written before the test runs, against `E∘D`'s recovery at f64, the precision the
  lookup runs at, of about `10⁻¹³` in the ball (the round-trip gate's measured 1.2·10⁻¹³) and the `q` link's `1/(σ(1 − σ))
  ≈ 57` at `z_q0 = 4`; control: the lift nearest the centre, `z_β = 4 − 2π`, leaves the plane, its residual nonzero
  and its `u = 1 − π/4 ≈ 0.21`, and fails.
- **The restated requirements' verifies (TASK-M2-107).** Each runs as its requirement now states it, in the file
  named, the implementer's test files among them this task's to change:
  - `cargo test -p kernel --test canon` — a lower-half state keeps `λ̃_y < 0` through canonicalise, with the section's
    three conditions and idempotence; `λ̃_y` at `±δ_λ`, `±0` and straddling keeps its sign, the same output twice, and
    nothing in `C` or the encode reads `δ_λ` (source check; controls: `C` with the mirror step left in fails, a `C`
    reading `δ_λ` fails the source check); `canonical_noop` with `z_β` over the full circle.
  - `cargo test -p engine --test canon_gpu`, in the `gpu-kernel` job — `canonicaliser_seam_sweep` without the mirror
    fork, the line above; `canonicaliser_canonicalise_order` with a lower-half input (control: the mirror step left in
    fails it).
  - `cargo test -p kernel --test encode_core` — `encode_block_inverses` with `z_β` on both halves, read on the circle;
    `encode_collinear_beta`'s f64 sides, f32 expectation and pole landmark; `β` sets no `lookup_clamped`;
    `encode_t1_gauge` as the equivariance, at its built bound, `z_β` on the circle (control: an encode with the mirror
    step left in fails); `encode_notices`: a lower-half state raises none, bit 1 set on no input.
  - `cargo test -p engine --test encode_gpu`, in the `gpu-kernel` job — the generated encode's signed `β` against the
    CPU's on both halves within the decode factor on the circle, `π̂` on the `−x` half-axis with `±0` operands, the
    pole's 0.
  - `cargo test -p kernel --test roundtrip` — T3: `D(E(g·x)) = C(g·x)` and `L_z(D(E(g·x))) = det(Π_g)·L_z(C(x))`
    (`C(x)` at `I = 1` in the CoM frame, so the rescale's `L_canon = L_in/I_in^{1/4}` and the CoM's orbital term are
    taken out); controls: a configuration-only rotation in `C`, and a test-side mirror reflecting the `rᵢ` only, each
    fail, with the line above.
  - `cargo test -p kernel --test encode_by_kind encode_shape_sphere_signed` — the signed shape-sphere encode with its
    three controls.
  - `cargo test -p kernel --test shape_sphere` — the canonical form, `Φ` then the one `C`, on both hemispheres, a
    lower-hemisphere point keeping `n₂ < 0`.
  - `cargo nextest run -p ledger --test all link_registry::` — `periodic_beta` is `β`'s default and resolves by name;
    no selection can name `sigmoid_beta`, `tanh_beta` or `softsign_beta`; control: a selection naming one is refused.
  - `cargo test -p render --test decode_preset` — the fragment arms of the encode and decode.
  - Review: every listed consumer calls the one encode entry point, and the shape sphere goes through the one path.
  - The region-D decode requirement (its statement and `region_d_variant`'s control) and the region-D plane
    requirement (its statement and `region_d_plane`'s verify), and `docs/design/principia_chart_composition.md` § 8.2
    (l.1206), restated to the target wording in the Notes, before this task merges. The restated verifies are what
    TASK-M2-68 (`cargo test -p kernel region_d_plane`) and TASK-M4-34 (`cargo test -p engine region_d_variant`, M4) build
    and run; neither is a dependency of this task, so this task runs either only if it is on `main` by then, reporting
    a test count above 0. The existing control of the region-D decode, a mantissa bit flipped in its uniform fails, is
    kept alongside the new fold control.
- Any preset, saved chart or golden (other than a preset or golden redefined as an affine plane) whose converted value doesn't decode to the same system within the encode's physical tolerance `ε_phys` on the decoded state, or
  whose outcome classes change, stops the task: the list goes to the owner.
- Review: for every saved oblique latent chart whose `q₁[1]` or `q₂[1]` is nonzero, the PR states which form it
  takes, the curved chart under the old link read through the new inverse or a planar approximation, and why: under the
  new `β` link such a plane becomes a curved surface, so a planar approximation is kept only where it passes the
  conversion test, and one that fails it stops the task like any other.

## Notes
- **Requirements that change when this merges.** TASK-M2-107 restated them to the decoder this task builds, binding
  from this task's merge: the `β` equivariance of T1, the mirror-related requirements of encode, canonicalise and the
  shape sphere, and the fragment encode's `β`. This task builds the code that meets them and runs their verifies (the
  acceptance lines above), correcting a statement only where the built code differs, under physics review. The
  numerical round-trip gate read on `C(x)` "where C's mirror puts L⁻ at w = +1" is restated under physics review, never
  changed silently in its PR; this task runs it on its decoder and proposes, with its criterion written before the run,
  its collinear tolerance and its measure, the members judged bit for bit being those whose `C(x)` has `λ̃_y` exactly
  `±0`.
- **The periodic link is the offset `β = z_β + π/2`,** not the identity, so `z = 0` stays the golden IC. This task
  builds it, writes the offset's floating-point form into dd_decoder § 3.2 under physics review, and restates the
  identity's worked values there and in dd_encode § 3.2 and § 3.3 (they read shifted by `−π/2` until it does). The
  Euler gate (at `z_β = ∓π/2`, interior points), T1's mirror map (`z_β → π − z_β`) and the encode's block inverse
  (`z_β = β − π/2`) are restated to it; the anchor and landmark gates stand. The outer-pair fixtures read the
  coincidence as unclamped, a `t = 0` collision state; the outer-pair test that fails as written is restated to it.
  Under the offset a converted `z_β` is `L(z_β) − π/2`, rounded once, and the decode adds `π/2` back; `latent_conversion`
  judges every converted value within `ε_phys`, and the fixture's f32 precision and `retired_link_fixture`'s two arms
  stand.
- The exact values the port asserts (the old golden converting to `z_β′ = 0`, `z = 0` decoding to the old golden's `β`
  bits, "decode at `z_β = π/2` → `β = π̂` at f32 and f64") hold only if the offset constant is `c = π̂/2` at each
  precision, the same `c` in encode and decode. At f64 that is automatic (`fl(π/2) = fl(π)/2`); at f32 it is the
  rounded-toward-zero image 1.5707962513 (dd_generation_root § 3.9's rule for `π̂`), not the nearest f32 1.5707963705,
  with which `z = 0` decodes one ulp above the old f32 golden `β` and `2c` passes `π`. The definition states it.
- **Saved-file format:** no version field, a new kind value instead, `Saved::from_words` refusing unknown kinds. The
  curved form is recommended for oblique latent charts whose `q₁[1]` or `q₂[1]` is nonzero; the PR lists the affected
  charts. Whether a converted `z_β` is stored reduced or unreduced is a definition this task writes. A conversion test
  stands for every preset, stored latent view and saved chart: each converted value decodes to the same system within
  `ε_phys`, the goldens' outcome classes identical and regenerated with a record of why.
- **qa's files.** The qa files that assert the mirror change in this task's qa commit and only there, the PR listing
  each `M` line with its reason and the code reviewer confirming no other assertion is weakened:
  `crates/kernel/tests/qa_TASK-M2-07.rs`, `qa_TASK-M2-07_edge.rs` and `qa_TASK-M2-15.rs` among them, with every other
  qa file the build shows asserting the mirror (32 of them break at compile). `crates/kernel/tests/roundtrip.rs` is
  TASK-M2-16's, the implementer's to change.
- **Traces at syzygies.** With `z_β` periodic, a latent-chart trace through a syzygy is continuous at `β = 0` and at
  `β = π`; a trace that still jumps goes on the list.
- **Not here:** the optional "mirror pairs counted once" statistic is not built by this task.
- The mirror test, the `|λ̃_y|` deadband and the signed-path skip go with the step once this merges.
- After this task merges, `lookup_mirrored` is never set, so the IC record's `hemisphere` and `mirrored`
  (`principia_ic_save.md` § 3.1) need a new definition; it is owed by TASK-M8-84, not by this task.
- **Target wording for the region-D restatements.** The decode ends in `C` (no mirror step): a pixel at `η < 0` decodes
  to its own system, never folded onto `(ξ, −η)`, `Π` of the `(ξ, −η)` pixel's state where the held velocities are
  their own mirror image; control: a test-side fold of every `η < 0` pixel onto its `(ξ, −η)` partner fails. For the
  region-D plane's verify, the signed-half check ("every pixel with `η < 0` decodes to `Π` of the `(ξ, −η)` pixel's
  state … `λ̃_y < 0` kept") carries over unchanged, with the same fold control. After this merges, these clauses have
  no referent: the decode's "C with its step 3, the mirror, not taken", the control "the variant decoding through
  canonicalise (step 3 taken)", the plane's "decode ending in canonicalise" control, and chart_composition § 8.2's "the
  mirror not taken at `η = 0` (the deadband); past `η = 0` the decode takes the signed `C`, `canonicalise_signed`".
