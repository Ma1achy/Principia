# TASK-M7-50 — Replace-L's keep in gamut option: a colour out of gamut brought to the gamut's edge, off by default

- **Milestone:** M7
- **Depends on:** TASK-M7-04, TASK-M7-48
- **Reviewers:** code
- **Pitfalls:** none
- **Size:** ~150 lines, the tests included

## Goal
Replace-L's option **keep in gamut**, off by default: a colour out of gamut is brought to the gamut's edge at its own lightness and hue, and a colour in gamut is left bit for bit, so every brightness level stays in gamut where it is on; Replace-L as it stands stays the default, so dd_colouring §3.5, its test 6 and colour composition §4.1's truth table hold and every saved stain renders bitwise as before. **SM2 is a hard constraint:** no change to `SimState`, the payload, the `ICDescriptor` or any layout. The field is derived at read in the fragment stage from data it already has (`r, p` at the playhead, the masses, the `state` lane, the WGSL encode). If anything turns out to need a stored field, stop and queue it in `REVIEW_QUEUE.md`; do not add one.

## References
- `docs/design/principia_state_map.md` § "SM15. In the stain graph editor"
- `docs/design/principia_state_map.md` § "SM12. Tests (each with the arm that fires)"
- `docs/design/principia_dd_colouring.md` § "3.5 Combiners"
- `docs/design/principia_colour_composition.md` § "4.1 Backbone & `Option` occupants"

## Deliverables
- The option, a parameter of the Replace-L combiner, off by default (`crates/render/`); its inspector checkbox is TASK-C7-02's.
- Test `replace_l_chroma`.

## Acceptance tests
- `cargo test -p render replace_l_chroma` — with keep in gamut on, 0 samples out of gamut over every flat colour node at the brightness levels 0.18, 0.30, 0.50, 0.78 and 0.84, and every colour in gamut bitwise what it is with it off; with it off (the default), (a, b_ab) bit-stable and every output bitwise the build's before the option; controls: per-pixel clipping, Replace-L without the option, chroma scaled by a function of the lightness, and the option on by default, each fail.