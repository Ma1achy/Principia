# TASK-C7-01 — The stain graph model and engine, and the shipped presets rebuilt
- **Checkpoint:** C7. **After:** TASK-M7-17 and TASK-M7-86. **Spec:** `docs/gui/design/stain_editor.md` §4, §4a, §4e, §9a, §10; render GUI spec Part II §2–§6, §11.
## Goal
A typed general graph replaces Source, Colour, Brightness, Combiner, Post and Out: field (category, scalar, vector), colour and value
types; a value is a colour, as grey, and nothing else converts. Kinds: source, map, combiner, constant, maths, reroute, the one OUT.
Every shipped shader, preset, palette, ramp and field gets a home (§4e); fields the payload lacks are listed absent, not faked.
## Touches
- `engine::contract::stain::graph`, the assembler's `Kind`, the canonical form, `RenderState`'s graph; Chart position is a source field.
- `render/shaders/wgsl/lib`: the §9a functions, each with a CPU twin. Registry directories become source, map, combiner, math.
- Presets and the locked Debug group rebuilt in the new kinds. The Boundary lines post node and the `boundaries/*` presets are gone: the
  boundary lines are the Overlays ▾ Debug group's tile bounds, lines of the overlay pass (TASK-M8-08); the fallback tint and pending hatch become compositor passes.
- Delete the old kinds, directories and any loader for old saved stains. Stain mode keeps working on the generic node box.
## Tested (criteria written before the first run)
- Each shipped preset's CPU image equals its image before the rebuild, within the tolerance its golden states; control: one node's mode changed fails.
- A value into OUT renders grey; a scalar straight into OUT is a problem on OUT. Control: each fails the other's way.
- Each library function's WGSL against its CPU twin within a tolerance stated per function; `monotone_cubic` never overshoots. Controls: a perturbed twin, a plain cubic.
- Inserting a reroute leaves the shader text identical; control: deleting it without rewiring changes the text.
