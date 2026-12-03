# TASK-M8-125 — Locking doesn't move the view: the pin at the clicked pixel, tilt and zoom about it, centre on pin and the auto-snap setting, exact on nonlinear charts or saying why (R-866, R-863 stage 1)

- **Milestone:** M8
- **Depends on:** TASK-M2-62
- **Reviewers:** code, qa, physics, gui
- **Pitfalls:** none
- **Size:** ~400 lines, the tests included

## Goal
R-866, the owner's words: "locking must not move the view." A lock pins the clicked pixel where it is, its initial
in-plane excursion that pixel's offset from the view's centre, and edits neither `z₀`, the basis nor a nonlinear
chart's window; tilt and zoom turn about the pin, so the pinned pixel stays fixed on screen. "Centre on pin" is an
optional action, and a setting, off by default, snaps automatically. The engine half, the pin exact on nonlinear charts
or the reason it can't be, is TASK-M2-62's; this task is the GUI's adapter onto it.

## References
- `docs/gui/principia_render_gui_spec.md` § "G4. Lock — the reticle and the pin (`08_lock.png`)"
- `docs/contracts/principia_chart_decoder_contract.md` § "The lock (projective microscope)"
- `docs/contracts/principia_gui_state_contract.md` § "2. The editable state is the entire coupling surface"
- `docs/design/principia_chart_space_model.md` § "0. Revision after #422's review (7 Nov): the corpus wins where it measured"

## Deliverables
- The GUI's lock routes in `gui`, thin adapters onto TASK-M2-62's engine leaf, holding no formula.
- The lock badge's **centre on pin** and the setting, **Centre on pin when locking**, off by default, a preference outside `SimConfig` and `RenderState` (render_gui_spec § G4); the setting applying centre on pin in the same command as the lock, one history entry.

## Acceptance tests
- `cargo test -p gui lock_moves_no_view` — a lock at an off-centre pixel through the GUI leaves z₀, the basis and the window bit for bit, the engine's REQ-CHART-166 arms read through the GUI; centre on pin brings the pin to (½, ½) as one undoable edit; the setting on gives the same state as lock then centre on pin, in one history entry, and is off by default; controls: a lock that re-centres fails, a GUI route holding its own formula fails.

## Notes
- Added by R-866 (8 Nov 2026), the owner's reply 2 to the code map of that day: "Confirm this works on nonlinear charts,
  where locking currently re-centres the window to compute the pin; if it can't be exact there, say why."
- **Build order, applied per R-369:** stage 1, after TASK-M8-124's (now TASK-M2-61's) bitwise re-expression, which records
  today's lock as its baseline; TASK-M8-117 (now TASK-M2-65), stage 2, depends on this task.
- *9 Nov 2026:* the line above is a record: the lock's engine half is TASK-M2-62's, which TASK-M2-65 depends on; TASK-M2-65 no longer depends on this task, the GUI's adapter, which depends on TASK-M2-62 and so comes after TASK-M2-61.
- The shape sphere becomes lockable once the anchor is a stored signed state (R-867, TASK-M2-65) or the mirror step is
  gone (R-865, TASK-M2-57); until then this task doesn't owe a shape-sphere lock.
- What stage 2's test reads once the pin is off the centre is RQ-749's; this task builds R-866 either way.
- TASK-M8-07 builds the lock's look on the mock engine and keeps REQ-GUI-099, which R-866 rewords: the reticle at the pin
  and the badge's centre on pin.
- *Physics review 5817348709 of PR #449, P5:* an inexact pin's bound is a calibration ruled by the owner before merge, not the task's choice. Holding the pin exactly looks achievable: evaluated as pivot + R·(offset), the pin's chart parameters come out bitwise, pin + R·0 = pin.
- *8 Nov 2026:* The brief's Q2 (a): snap-back undoes the slice only, clearing the hidden excursion and leaving the pin where it is on screen; centre on pin clears the in-plane part; the two together are `z₀ ← z_locked` bit for bit. Auto-snap stays off by default. RQ-749 is ruled: stage 2 reads the recorded state at the pin; the note above is answered.
- *Fix round of PR #455 (P5 of physics review 5820410914; code review 5820413299 finding 4, applied per R-369):* snap-back alone is a projection on an oblique basis, exact to rounding within `ε_phys`, its construction this task's; the composite with centre on pin is bitwise by assignment. The off-centre case of TASK-M8-48's curved pivot is this task's, since the off-centre pin is built here. *Was (acceptance):* "snap-back after a slice under an off-centre lock clears the hidden excursion bit for bit, the pin's pixel unmoved; snap-back then centre on pin equals `z₀ ← z_locked` bit for bit"; *was (header):* "- **Closes:** REQ-GUI-425, REQ-GUI-429". The 8 Nov note above reads with this one.
- *Round 2 of PR #455 (physics review 5820482634, code review 5820497276):* P12: snap-back alone carries the rounding bound derived from its construction, stated by this task; a bound that can't be derived is a calibration. Code item 3: the untilt (a1) is tested here, where the off-centre pin gives `d0 ≠ 0`, not in TASK-M8-48. *Was (acceptance, the clauses):* "its residual decoding to the same system within REQ-ENC-024's `ε_phys` on the decoded state," and "control: a tilt about the window's centre with an off-centre pin fails".
- *Round 3 of PR #455 (physics review 5820540415 P17):* the pivot persists through unlock (the sketch's design, applied per R-369), so a centred lock after an off-centre one can carry `d0 ≠ 0`; the acceptance gains that arm, and the persistence is written into the contract. *Was (acceptance, the clause):* "controls: a tilt about the window's centre with an off-centre pin, an untilt that jumps by `d0`", now preceded by the inheritance arm.
- *9 Nov 2026:* the chart core is M2's, so this header follows plan/tasks.yaml. *Was:* "Closes: REQ-GUI-425, REQ-GUI-429, REQ-CHART-163"; "Depends on: TASK-M4-37, TASK-M8-124".
- *9 Nov 2026:* split: the engine half (REQ-CHART-166, the old `cargo test -p engine lock_moves_no_view` and `curved_pivot_off_centre` arms, the nonlinear construction, snap-back and the pivot's persistence in chart_decoder_contract Part 4, and REQ-GUI-429's proposal) is TASK-M2-62's; this task keeps the badge, the setting and the GUI test. *Was (Deliverables):* the lock as a family of the chart-path object in `engine` and `gui`; the nonlinear construction; the curved pivot's persistence. *Was (Acceptance):* the engine arms listed above, now at TASK-M2-62.
