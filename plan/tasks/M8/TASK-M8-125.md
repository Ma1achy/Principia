# TASK-M8-125 — Locking doesn't move the view: the pin at the clicked pixel, tilt and zoom about it, centre on pin and the auto-snap setting, exact on nonlinear charts or saying why

- **Milestone:** M8
- **Depends on:** TASK-M2-62
- **Reviewers:** code, qa, physics, gui
- **Pitfalls:** none
- **Size:** ~400 lines, the tests included

## Goal
Locking must not move the view. A lock pins the clicked pixel where it is, its initial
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
- `cargo test -p gui lock_moves_no_view` — a lock at an off-centre pixel through the GUI leaves z₀, the basis and the window bit for bit, the engine leaf's arms (a lock moves no view) read through the GUI; centre on pin brings the pin to (½, ½) as one undoable edit; the setting on gives the same state as lock then centre on pin, in one history entry, and is off by default; controls: a lock that re-centres fails, a GUI route holding its own formula fails.

## Notes
- Locking must be exact on nonlinear charts, where it currently re-centres the window to compute the pin; if it can't be exact there, say why.
- **Build order:** the lock's engine half is TASK-M2-62's, which TASK-M2-65 (stage 2) depends on; this GUI adapter depends on TASK-M2-62 and so comes after TASK-M2-61, whose bitwise re-expression records today's lock as its baseline.
- The shape sphere becomes lockable once the anchor is a stored signed state (TASK-M2-65) or the mirror step is
  gone (TASK-M2-57); until then this task doesn't owe a shape-sphere lock.
- TASK-M8-07 builds the lock's look on the mock engine: the reticle at the pin
  and the badge's centre on pin.
- An inexact pin's bound is a calibration set by the owner before merge, not the task's choice. Holding the pin exactly looks achievable: evaluated as pivot + R·(offset), the pin's chart parameters come out bitwise, pin + R·0 = pin.
- Snap-back undoes the slice only, clearing the hidden excursion and leaving the pin where it is on screen; centre on pin clears the in-plane part; the two together are `z₀ ← z_locked` bit for bit. Auto-snap stays off by default. Stage 2 reads the recorded state at the pin.
- Snap-back alone is a projection on an oblique basis, exact to rounding within `ε_phys`, its construction this task's; the composite with centre on pin is bitwise by assignment. The off-centre case of TASK-M8-48's curved pivot is this task's, since the off-centre pin is built here.
- Snap-back alone carries the rounding bound derived from its construction, stated by this task; a bound that can't be derived is a calibration. The untilt is tested here, where the off-centre pin gives `d0 ≠ 0`, not in TASK-M8-48.
- The pivot persists through unlock, so a centred lock after an off-centre one can carry `d0 ≠ 0`; the persistence is written into the contract.
- The engine half (the nonlinear construction, snap-back and the pivot's persistence in chart_decoder_contract Part 4) is TASK-M2-62's; this task keeps the badge, the setting and the GUI test.
