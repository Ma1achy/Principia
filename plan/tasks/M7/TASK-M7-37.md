# TASK-M7-37 — The Chazy flat stains: the seven-class default, four families, Okabe–Ito, the status map, the filter, the ranks and palette separation

- **Milestone:** M7
- **Depends on:** TASK-M7-36, TASK-M7-08, TASK-M7-17, TASK-M7-18, TASK-M7-20, TASK-M1-14, TASK-M2-34
- **Reviewers:** code, qa, gui, physics
- **Pitfalls:** PIT-5, PIT-3
- **Size:** ~450 lines (palettes and presets as data ~150, the separation test ~150, goldens are fixtures, the ranks' definition in the drill-down)

## Goal
The Chazy stains with no lightness encoding, compositions on the backbone (the Chazy drill-down §10): the
seven-class palette on `chazy_final` as the default final-motion stain, with B "bound, or nobody has left yet"; the
four-family and Okabe–Ito variants; the status map on `chazy_status`, its own map; the categorical filter unchanged.
In every stain collision is magenta `#DA85B6` and B is `#141418`; running samples draw their class, never the "not
yet" stipple, and `sim_failed`, reserved codes and NaN draw `#141418`, B's black, and the decoder's own
`decode_failed` the canvas background, with no key or share, never the hatch, which only the
debug view draws (§7). Greyscale and hue modes rank `chazy_final` B, OS, PE, HE, P, HP, H, collision, and the other
fields' ranks are written. The palettes' separation is measured against τ and the palettes proposed for the M7
gate.

## References
- `docs/design/principia_dd_chazy_final_motion.md` § "7. Validity and styles"
- `docs/design/principia_dd_chazy_final_motion.md` § "10.1 The two rules that hold in every stain"
- `docs/design/principia_dd_chazy_final_motion.md` § "10.2 Final motion: Chazy's seven (the default)"
- `docs/design/principia_dd_chazy_final_motion.md` § "10.3 Final motion: four families"
- `docs/design/principia_dd_chazy_final_motion.md` § "10.4 Final motion: Okabe–Ito"
- `docs/design/principia_dd_chazy_final_motion.md` § "10.6 Status"
- `docs/design/principia_dd_chazy_final_motion.md` § "10.7 Filter"
- `docs/design/principia_dd_chazy_final_motion.md` § "10.9 Greyscale and hue modes"
- `docs/design/principia_dd_chazy_final_motion.md` § "11.2.1 Palette separation, measured"
- `docs/design/principia_dd_chazy_final_motion.md` § "12.2 New, for Principia"
- `docs/design/principia_colour_composition.md` § "1.4 Categorical colour-assignment — the outcome-state default palette"
- `docs/design/principia_colour_composition.md` § "4.1 Backbone & `Option` occupants"
- `docs/design/principia_dd_colouring.md` § "3.8 Palettes and CVD"

## Deliverables
- The seven-class, four-family, Okabe–Ito and status palettes as swatch sets, user-editable, and their presets; the
  seven-class stain the default final-motion preset.
- The validity styles in every Chazy stain; collision `#DA85B6`.
- The ranks of `chazy_final` and, written into the drill-down's §10.9, of `chazy_class`, `chazy_status` and
  `chazy_structure`.
- `cargo test -p render chazy_palette_separation` over the seven-class, four-family, Okabe–Ito, structure and status
  palettes, and the Chazy palettes added to `cvd_hatch_distinct`'s entries.
- Golden images of each flat stain on a synthetic payload, and the calibration proposal for the palettes.

## Acceptance tests
- `cargo test -p render chazy_validity` — through each Chazy stain, a running sample draws its class's colour and no pixel equals `debug_not_yet`'s pattern; `sim_failed`, a reserved `state` code and NaN draw `#141418` on the CPU twin and in WGSL, and a `decode_failed` sample with a `DEGENERATE` tag, a `decode_failed` sample from a non-finite decode and a forbidden-lane pixel draw the canvas background, outside every share; no pixel equals `debug_invalid`'s pattern; controls: a control stain drawing the failures with `debug_invalid`'s hatch, one drawing the forbidden lane `#141418`, and one drawing a `decode_failed` sample `#141418`, each fail.
- `cargo test -p render chazy_collision` — runs terminated at `r_coll` for each pair, a triple collision and a t = 0 collision read collision in `chazy_final` and `chazy_status` and render `#DA85B6` in every flat stain.
- `cargo xtask golden chazy` — synthetic payloads with one sample per class render exactly the seven-class colours, the four-family colours, the Okabe–Ito colours and the status colours.
- `cargo test -p render chazy_restyle` — a swatch change re-styles the view and the dispatch counter is unchanged; the default final-motion preset is the seven-class stain.
- `cargo test -p render chazy_filter` — the seven-class stain filtered to {HE, PE} keeps their colours and mutes every other sample by the categorical filter's mute; the same on the status stain.
- `cargo test -p render chazy_rank` — greyscale mode gives `chazy_final`'s class `r` the lightness `(r + ½)/8` and hue mode `t = r/8`, in the order B, OS, PE, HE, P, HP, H, collision.
- Review (physics): the drill-down's §10.9 gives the ranks and K of `chazy_class`, `chazy_status` and `chazy_structure`, consistent with colour_composition §4.1, and their greyscale and hue renders use them.
- `cargo test -p render chazy_palette_separation` — prints each palette's tightest pair and tightest style distance unsimulated and under each simulation; status (0.114, 0.111) and four-family (0.110, 0.137) clear τ = 0.101 unsimulated; seven-class asserts H / HP 0.083 and §11.2.1's simulated values, Okabe–Ito asserts P / collision 0.041 unsimulated and under each simulation, the structure hues their §11.2.1 values, and every entry of each is ≥ τ from the styles unsimulated (0.137, 0.121, 0.137); `cvd_hatch_distinct` passes with the Chazy palettes added.
- Review (gui): the palettes' proposal (seven-class, four families, Okabe–Ito, structure hues, status) with the separation measurements, Okabe–Ito's 0.041 P / collision among them, confirmed by the human at the M7 gate, the seven-class palette the default.

## Notes
- The seven-class palette is the default; it stays below τ within itself, its shortfall asserted by
  the palette-separation test, with Okabe–Ito a preset one click away; B stays `#141418`, near-neutral.
- The time views' dimming and lightness by time are TASK-M7-40's, not this task's.
- The filter's mute is the categorical filter's (TASK-M7-08); the spec's preview `#3A3B40` is not a second rule.
- This task depends on TASK-M2-34, whose
  render draws the forbidden lane's canvas background that `chazy_validity` checks.
