# TASK-M8-32 — Export & share window: image with pxpack, state snapshot and share link, present mode (04_windows.png)

- **Milestone:** M8
- **Depends on:** TASK-M8-30, TASK-M8-31, TASK-M8-87, TASK-M7-32, TASK-M6-28, TASK-M2-34, TASK-M6-47, TASK-M8-46, TASK-M6-48, TASK-M2-37, TASK-M2-40, TASK-M7-45, TASK-M3-39, TASK-M2-52
- **Reviewers:** code, qa, gui, physics
- **Pitfalls:** none
- **Size:** ~400 lines

## Goal
The Export & share window offers image export (size in multiples of the view, format, embed the view as pxpack, optionally the stain's WGSL) so that opening the picture recreates the view exactly; state export (copy snapshot JSON, save snapshot, load, and a `principia://view?…` share link), each recreating the view; and present mode, which hides all chrome until Esc, its figure filling the window as with F3, past the chart's `[0,1]²` by each axis's extension type with the canvas background as fallback.

## References
- `docs/contracts/principia_gui_state_contract.md` § "2. The editable state is the entire coupling surface"
- `docs/gui/design/GUI_DESIGN_NOTES.md` § "04 Windows"
- `docs/gui/principia_render_gui_spec.md` § "Export & share"
- `docs/gui/principia_render_gui_spec.md` § "G9. Import picture · saved views · record a sweep (`09_importrecord.png`)"
- `docs/contracts/principia_export_animation_contract.md` § "Part 6 — Sharing: the spec is the object, the video is its shadow"
- `docs/contracts/principia_chart_decoder_contract.md` § "Past the unit square — each axis's extension type"

- `docs/contracts/principia_integrator_contract.md` § "Every stepper × regularisation pair runs; the pairs measured not to work carry a warning"

## Deliverables
- `crates/gui/src/windows/export_share.rs` — calls the exporter (TASK-M8-30) and the M7 embedding.
- `crates/gui/src/present.rs`.
- If TASK-M2-52 confirms that the clamp arises: the sidecar records the "held at floor" pixels.
- Tests: `png_pxpack_roundtrip`, `state_share_roundtrip`; screenshot cases `04_windows/export`, `01_main/present`, `01_main/present_sphere`, `01_main/present_esc`, `01_main/present_fit`.
- The symmetry filter on export: the dialog's toggle (shown on a chart where `engine::chart_authoring::symmetry::frame_of` gives a frame and the overlay's entry is live, its default the GUI's), the export writer reading the same mask, and the sidecar's line `symmetry::canonical_statement` of the declared names. Test: `symmetry_filter_export` — the exported image's blanked pixels are the mask's, and the sidecar carries the line exactly when the filter is on; control: the filter on in the GUI and the export writer ignoring it fails.
- Present mode's fill on the real engine: the figure given the window as F3 off gives it, in the mode View › F3 fills by sets: in Extend TASK-M8-05's extension per axis type, a forbidden pixel drawn as the canvas background (TASK-M2-34's render); in Fit TASK-M8-46's scaled square, the rest the canvas background.

## Acceptance tests
- `cargo test -p gui png_pxpack_roundtrip` — export a PNG with pxpack, import it: the restored SimConfig + RenderState equal the exported ones field for field.
- `cargo test -p gui state_share_roundtrip` — round-trip each of JSON copy, saved file and share link: the state is equal after load.
- `cargo test -p gui state_canonical_text` — for one state, the `SimConfig` and `RenderState` text in the snapshot JSON, in the decoded share link and in the extracted pxpack record is byte-equal to the canonical serialisation (gui_state_contract §2).
- `cargo xtask screenshot 01_main` (present, present_sphere, present_fit; Esc restores the layout) and Review checklist (physics reviewer) on the fill — screenshot in present mode shows only the figure, filling the window; in Extend, over the shown figure's rect it is pixel-identical to the shown layout's capture (with a stain that reads no screen-lane field), and the window outside it is covered with the extension the axis types give (on the latent chart its formula continued; on the shape sphere θ wrapped and the poles crossed), a forbidden pixel the canvas background and every other pixel never the clear colour, never the shown view stretched; in Fit (`present_fit`) the capture equals F3's Fit capture; Esc restores 01_main.png's layout; controls: a present mode left in the shown rect fails the coverage check, and one that hatches a forbidden pixel fails; the physics reviewer checks the fill against the axis types' extension.
- `cargo test -p gui export_tilt_map` — export at X = Y, τ = (30°, 20°) under Lean; the pxpack, snapshot and link each hold tilt_map=lean; reopened, the basis is bit-identical; control: a reopen under the default differs.
- `cargo test -p gui export_f3_fill` — an export in Fit holds f3_fill=fit, one in Extend f3_fill=extend; restore this view restores the mode; RenderState's text is unchanged by the mode; control: an export without the field fails.
- `cargo test -p gui export_chart_params` — a linear-E export, a tilted shape-sphere export and a saved-chart export each re-open bit-identically; control: an export that drops the mapping re-opens warped and differs; if the clamp arises, a tilted export with clamped pixels records them and re-opens bit-identically (control: an export that drops the flag fails).
- `cargo test -p gui export_pair_warning` — an image, a snapshot and a share link exported under Heggie × KDK carry the occupant and the warning text in their sidecar, and importing each shows the warning; a recording made under Heggie × KDK carries the occupant and the warning in its spec object (its `SimConfig`, TASK-M8-31) and a receiver shows it; under Heggie × RK4 they carry the occupant and no warning; control: an export whose sidecar drops the warning under a measured-bad pair fails .

## Notes
- TASK-M6-28 builds the Export & share window's frame on the mock engine; this task depends on it and wires it to the real export, keeping every requirement it closes.
- Present mode hides the chrome as F3 does, so its figure fills the window the same way, each point of the field where the shown layout puts it. On the real engine the area past the chart's `[0,1]²` follows the extension TASK-M8-05 builds.
- Present mode's fill on the real engine is built here, using TASK-M8-05's extension (this task already depends on TASK-M8-05). The acceptance line for the fill checks that Present fills the window, and the physics reviewer joins for that line. Nothing here computes an area statistic over the extended window; each system is counted once, through the axis types (TASK-M8-05).
- Present mode's fill is the F3-off figure, so it follows F3's fill setting (View › F3 fills by: Extend / Fit; Extend, the default, is TASK-M8-05's extension; Fit draws the chart's own square, scaled to fit, the rest the canvas background), and where it falls back past the formula's validity the pixel draws the canvas background, not the hatch; the debug view, when on, shows the hatch in present mode too (TASK-M8-46).
- This task depends on TASK-M2-34 (the background), TASK-M6-47 (the mode's row) and TASK-M8-46 (Fit on the real engine).
- The sidecar (the pxpack, the snapshot JSON, the share link) carries `tilt_map=sheet|lean`, `f3_fill=extend|fit`, each energy-type axis's mapping, a curved chart's tilt and a saved chart's definition; present mode follows F3's fill mode.
- The window's tier report is TASK-M8-53's; the sidecar carries the links through `SimConfig`.
- Snapshot JSON and the share link carry, beside the build hash and the schema version, the four entry hashes of their links (dd_generation_root §3.9, "Each entry's own hash"); TASK-M8-53's `every_destination_links` checks them. This task depends on TASK-M7-45, which generates the hashes.
- The sidecar's "held at floor" record is conditional. This task depends on TASK-M2-52, which reports the flag.
