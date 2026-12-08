# TASK-C7-04 — The editor's help: quick fixes, Show A by B, suggestions, locked presets, Import and Export
- **Checkpoint:** C7. **After:** TASK-C7-03.
- **Spec:** `stain_editor.md` §4a (locked presets, what a node needs, dimmed controls, Your stains, Your shaders),
  §4d (quick fixes, Show A by B, suggested next nodes).
## Goal
One-click quick fixes on the node and in the inspector (insert the map the type calls for; Class as value, Length as
value or Lightness of before maths; switch a map's mode), each one undo step. "Show A by B" in the add menu builds and tidies
the graph. Up to three suggested nodes when a wire is dropped on empty canvas, from defaults per type and then from what this
person picks, counted per type and kept between sessions. Locked debug and addressing presets that fork on first edit and say
so in the console. "What a node needs" and dimmed controls with reasons. Import and Export of `{format, version, name, graph}`
JSON. Saving a node with its own WGSL as one of Your shaders, which then appears in the add menu.
## Tested
- Each offered fix clears the problem it was offered for in one undo step. Control: an unwired map offers no button.
- For every pair of field types, Show A by B builds a graph with no problems whose legend names both fields. Control: A of
  type category gives a palette, never a ramp.
- Export then Import reproduces the graph exactly; the first edit of a locked preset leaves the preset unchanged and makes "my …".
- Suggestions hide while searching; the counts survive a restart.
