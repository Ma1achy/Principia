# TASK-C7-02 — The editor core on the real engine
- **Checkpoint:** C7. **After:** TASK-C7-01.
- **Spec:** `stain_editor.md` §1–§3, §4b, §4c, §5 (inline settings, searchable everything, drag off a pin, pan and zoom), §6–§8;
  render GUI spec Part II §1, §7–§10; the prototype for every layout and widget.
## Goal
The stain editor is built to the prototype on the real engine and replaces the old one: the library with colour-map keys,
Your stains (New, Rename, Save), the canvas with nodes showing inline editors (palette swatches, gradient bar, editable
monotone curve, bands, hue wheel, drag values), the one searchable popup used by every dropdown and the add menu
(pictograms, descriptions, synonyms, typo tolerance, did-you-mean), the add menu from right-click, A or the tool strip,
drag off a pin both ways, the inspector with the same controls, the preview with "Preview this node", the app's status
line and console with problems red on their nodes, and the Graph | Pipeline WGSL toggle with a node's "Edit WGSL…".
The Node WGSL tab, the code pane, the Problems pane and the per-shader right-click palette are deleted.
## Touches
`crates/gui/src/stain/`, the field service for the preview, the shared console; `theme.rs` is not changed.
## Tested
- The add menu from a scalar output lists the ramp, curve, bands and maths and not palette or hue wheel; from a category
  output it lists palette and not ramp (control both ways).
- "grdient" finds Colour ramp, "lyapunov" finds FTLE, "inf" in the ramp picker leaves Inferno and Enter picks it.
  Control: "zzqx" offers no did-you-mean and Enter does nothing.
- Screenshots of the real app beside `stain_editor.png`, and the prototype's features as built / not yet in the PR.
