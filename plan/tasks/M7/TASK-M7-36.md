# TASK-M7-36 — The Chazy fields: chazy_final, chazy_status, chazy_structure, chazy_q, chazy_escaper and chazy_qk, the escape freeze, and the energy certificates

- **Milestone:** M7
- **Depends on:** TASK-M7-35, TASK-M3-12, TASK-M3-22, TASK-M3-27, TASK-M2-33
- **Reviewers:** code, qa, physics
- **Pitfalls:** PIT-2, PIT-10
- **Size:** ~500 lines (six accessors and the folds ~220, the structure definition in the drill-down, the certificate and Burrau runs ~150, tests ~130)

## Goal
The read-side fields the stains read, each derived at read from `chazy_class` and the live state (R-442; the Chazy
drill-down §5): `chazy_final` folds the ten labels onto Chazy's seven plus collision (§5.3: transient, excursion,
B-stable and B-so-far to B), `chazy_status` onto §5.4's seven values, `chazy_structure` onto dispersal, hierarchy,
interacting and oscillatory, and `chazy_q` gives §5.5's `K/|U|`. Each fold is exhaustive over the label enum. Where
several structure rows apply, the precedence is written into §5.5. An escape-terminated sample is classified on
its fire-time state (§7). The energy certificates are checked per sample (§2), and the Burrau run ends HE (§12.2).
R-443 adds two per-body fields (§5.6): `chazy_escaper`, the body most separated from its pair (the lowest index on a
tie), and `chazy_qk[k]`, body k's `K/|U|` against the other two's centre of mass, both from the live state and the
`ICDescriptor`'s masses, nothing stored. `chazy_escaper` is 0-based, as every machine-readable export of it says; what a person reads names the bodies 1, 2, 3 through TASK-M2-33's one display conversion (R-449,
REQ-GUI-188; the drill-down's §0).

## References
- `docs/design/principia_dd_chazy_final_motion.md` § "2. Chazy's classes"
- `docs/design/principia_dd_chazy_final_motion.md` § "5.2 The fields"
- `docs/design/principia_dd_chazy_final_motion.md` § "5.3 `chazy_final`: the labels folded onto Chazy's seven"
- `docs/design/principia_dd_chazy_final_motion.md` § "5.4 `chazy_status`"
- `docs/design/principia_dd_chazy_final_motion.md` § "5.5 `chazy_structure` and `chazy_q`"
- `docs/design/principia_dd_chazy_final_motion.md` § "5.6 `chazy_escaper` and `chazy_qk`"
- `docs/design/principia_dd_chazy_final_motion.md` § "3.1 Inputs and definitions"
- `docs/design/principia_dd_chazy_final_motion.md` § "7. Validity and styles"
- `docs/design/principia_dd_chazy_final_motion.md` § "9. Gaps between the prototype and Principia"
- `docs/design/principia_dd_chazy_final_motion.md` § "10.5.2 Structure × energy"
- `docs/design/principia_dd_chazy_final_motion.md` § "12.2 New, for Principia"
- `docs/contracts/principia_render_contract.md` § "Part 1 — The payload (render input)"

## Deliverables
- The `chazy_final`, `chazy_status`, `chazy_structure` and `chazy_q` read-side accessors, generated beside
  `chazy_class`, each fold an exhaustive match, collision-terminated samples (pair, triple, t = 0) to collision.
- The drill-down's §5.5 gains the structure rows' precedence and the `q` of each overlapping case.
- The escape freeze: an escape-terminated sample's fields read its fire-time state.
- The `chazy_escaper` and `chazy_qk[k]` read-side accessors, their `from` naming the live state and the
  `ICDescriptor`'s `m0 m1 m2`.
- The per-sample energy-certificate run, and the Burrau gate in the validation harness past the escape stop.

## Acceptance tests
- `cargo test -p kernel chazy_fold_final` — the fold table: every label to its §5.3 class, transient to B, a collision-terminated sample to collision; a negative control adds an unmapped label and fails to build.
- `cargo test -p kernel chazy_fold_status` — every label to its §5.4 status, transient to transient, collision to collision, exhaustive.
- `cargo test -p kernel chazy_structure` — on the §12.1 fixture states, H/HP/P dispersal, HE/PE/excursion hierarchy, transient interacting, an OS-candidate oscillatory, and each precedence case as §5.5 now defines it, the transient and bound-label overlap states among them.
- `cargo test -p kernel chazy_q` — each row's `q` equals its hand-computed `K/U` (outer ratios 2, 1, 0.5) to f64 rounding; for an interacting state `q > 1` exactly when E > 0.
- Review (physics): §5.5's precedence and overlapping `q` are written, consistent with §10.5.2's cells, so that the review's transient overlap state reads `q > 1` and a B-so-far whose outer body approaches with outer `K/U > 1` reads `q < 1`, and REQ-PAY-102's and REQ-COL-078's tests use them.
- `cargo test -p kernel chazy_escaper` — on `binary_plus_escaper(1, 0, 50, 2)` the escaper is 2, and on the same state relabelled it is the escaper's new index (0 and 1 among them); it equals `classify`'s hierarchy body on every §12.1 fixture; an equilateral state at rest built to tie exactly (scale 1) gives 0, the lowest index on a tie, with a control asserting its three ratios bitwise equal; control: a state whose most separated body is 1 gives 1.
- `cargo test -p kernel chazy_qk` — on `binary_plus_escaper(1, 0, 50, q)`, q = 2, 1 and 0.5, `chazy_qk[2]` equals q to f64 rounding; on every HE and PE fixture `chazy_qk[chazy_escaper]` equals `chazy_q`; every value ≥ 0.
- `cargo test -p kernel chazy_escape_freeze` — a fixture run to escape fire: `chazy_class` at every later playhead equals its value at the fire step; the test asserts the freeze, not agreement with the event stain's escape.
- `cargo test -p validation chazy_energy_certificates` — property test: a free-fall chart and an E > 0 chart at t = 10, 50, 200 and the horizon on CPU-f64; no free-fall sample reads H, HP, P or transient, no E > 0 sample reads B-so-far, B-stable or OS-candidate; control: a fixture with the energy's sign flipped reaches a forbidden label.
- `cargo xtask gate chazy-burrau` — the Burrau ICs in the validation harness, past the escape stop on its post-escape march, at the pinned `r_coll`, which the gate records; classified every step to its horizon: the last label HE, no step H, HP or P; a run ending in collision at that `r_coll` fails and is reported.

## Notes
- R-548 (21 Oct 2026): the escape event and the class answer different questions, the freeze is built as the spec
  gives it and no gate is added (RQ-313, option (a)); the E < 0 half (no H, HP or P) is enforced by the rule's E ≥ 0
  guard, so REQ-VAL-185's and REQ-VAL-186's checks assert it and a failure is a bug (RQ-325, option (b)); a stable
  hierarchy whose outer body is far out and receding reads B-stable (RQ-324, option (b)). None of the three waits.
  *Was:* "REQ-EVT-027 waits on RQ-313 (escape-detector alignment); the freeze is built as the spec gives it, and the
  ruling may add a gate. REQ-VAL-185 and REQ-VAL-186 wait on RQ-325 … REQ-PAY-101 waits on RQ-324 for a stable
  hierarchy whose outer body is far out and receding (excursion or B-stable)."
- The Burrau gate runs past the escape stop because the production loop stops at fire, where the class can
  read excursion or B (accepted, R-548, RQ-313); it runs at the pinned `r_coll` because Burrau is a close-encounter benchmark
  (REQ-VAL-049; applied per R-369).
- Collision reaches these fields from the terminal latch (TASK-M3-17); the colour is TASK-M7-37's.
- `chazy_escaper` and `chazy_qk` extend this task, not a new one (applied per R-369): two accessors beside
  the others, reading the same `out_kup`/`pair_kup` quantities. The one-body views read `chazy_escaper` always, a question for the views (TASK-M7-41), not for the field.
- R-449 (16 Oct 2026): `chazy_escaper` and `chazy_qk[k]`'s `k` are body indices, 0-based in storage and computation; a machine-readable export that carries them keeps them 0-based and its header or schema says so (REQ-GEN-036, TASK-M2-33's); what a person reads is 1-based through TASK-M2-33's conversion module.
