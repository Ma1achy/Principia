# TASK-M8-84 — Saving an IC: the `principia.ic/1` record, copy, paste, Save IC… and Open IC…, and the twin on reopening

- **Milestone:** M8
- **Depends on:** TASK-M8-17, TASK-M8-83, TASK-M8-67
- **Reviewers:** code, qa, gui, physics
- **Pitfalls:** none
- **Size:** ~900 lines, the tests included

## Goal
An IC is saved, shared and reopened as the `principia.ic/1` record (JCS, bitwise at f64, −0 normalised): Ctrl+C and
Copy as text, Ctrl+V, File › Save IC… and Open IC… into Create & locate with three outcomes and a residual; a reopened
IC sits in the hemisphere it was built in, its twin opposite. Marks in `Lines` and the trajectory CSV are TASK-M8-132's.

## References
- `docs/design/principia_ic_save.md` § "3.1 The IC record"
- `docs/design/principia_ic_save.md` § "3.2 Copy, save, open"
- `docs/design/principia_ic_save.md` § "3.3 The mirror twin"
- `docs/gui/principia_render_gui_spec.md` § "G8. Inspector — one IC, its trajectory, one timeline (`05_inspectors.png`)"

## Deliverables
- The IC record's type, writer and reader (`crates/engine/src/ic_record.rs`), with the −0 normalisation and the non-finite refusal.
- The Inspector's Copy, Copy as text, Paste, File › Save IC… and Open IC… (and a drop), the three outcomes and the residual; the twin on reopening.
- Tests: `ic_record`, `ic_copy_save_open`, `ic_reopen_twin`.
- The record's `hemisphere` and `mirrored` defined in `principia_ic_save.md` § 3.1 for the decoder without its mirror
  step, under physics review, before the record is built to them.

## Acceptance tests
- `cargo test -p engine ic_record` — save, open and re-save give a byte-identical file, the re-save keeping the opened record's made; as_built is bitwise over 10⁴ random ICs, −0 included, a −0 written 0; the constructor's entry given a NaN or an infinite value refuses it naming the field, the IC unchanged; a hand-written record whose velocity is the token 1e999 is refused on load naming the field, and one holding a bare NaN does not parse and opens as corrupt; a record missing a field opens as corrupt naming it; a record whose stored hemisphere or mirrored contradicts the value re-derived from as_built opens as corrupt; a record whose stored z differs from the recomputed within the calibrated bound on ‖Δz‖ opens as recovered with the residual shown, and one beyond it as corrupt; a record saved and reopened on the machine and build that saved it has a residual of exactly 0; a branch-cut IC, collinear on the x-axis with ρ̃_x < 0, r1_y = +0 and r2_y = −0, entered in the constructor, saved and reopened, has a residual of exactly 0 and a computeICState initial state bitwise the original's; over built states whose λ̃_y lies within 10⁻³·δ_λ either side of +δ_λ and of −δ_λ, and over dyadic collinear states on the seam, hemisphere is +1 exactly when the reflected state reads as below (a record whose stored mirrored disagrees with hemisphere = −1 is the contradiction arm) (controls: a lossy number format, a −0 that survives, p stored as primary, a re-save stamped with a new made, a record with a missing field that loads, a contradiction that loads, a value refused only on load and not at entry, a residual within the bound read as corrupt, a save that rounds z, giving a non-zero residual on the saving machine, hemisphere taken from the rounded lambda_t_y, and −0 normalised only on write, each fail).
- `cargo test -p gui ic_copy_save_open` — Ctrl+C puts the record's JSON on the clipboard and Copy as text a table naming bodies 1, 2, 3; Ctrl+V of that JSON opens the IC in Create & locate bitwise; Save IC… writes <label>.principia-ic.json and Open IC… reads it back as recovered with its residual shown; a record with one link's entry hash changed opens as physics only, as_built loaded and locate refused naming that link; truncated JSON opens as corrupt; Ctrl+V of a record while a mass field is being typed in pastes the text into that field and opens no IC, and Ctrl+C there copies the field's selected text, not the record; Copy as text (after Keep in Create & locate), File › Save IC… and File › Open IC… are each reached from the keyboard, Enter acting as its click (controls: any of the three the keyboard cannot reach, a Copy as text out of that order, a default link standing in, a table numbering bodies 0, 1, 2, a corrupt record that loads, and a record pasted over a typed field, each fail).
- `cargo test -p gui ic_reopen_twin` — an IC built in the lower hemisphere, saved and reopened, has its dot in the lower hemisphere and the twin marker in the upper, and its record's hemisphere −1; one built on the seam reopens with no twin marker (control: an open that loads the canonical, folded form fails).
- Calibration: the PR proposes the bound on ‖Δz‖, measured as the decode, canonicalise, z round trip measures ‖z − z′‖, with its evidence (the residual exactly 0 when reopened on the saving machine, and the largest residual over 10⁴ random ICs saved on the reference machine and reopened on CI and the reverse, against a record with one z component perturbed by a known amount); a reviewer checks it; the human confirms it at the M8 gate.
- Review: `hemisphere` and `mirrored` defined in `principia_ic_save.md` § 3.1 for the decoder without its mirror step,
  approved by the physics reviewer.

## Notes
- The bound on the z residual is a calibration value.
- −0 is normalised at entry, with the branch-cut arm.
- Ctrl+C and Ctrl+V act on a text field's text while one is being typed in (render GUI spec §G3).
