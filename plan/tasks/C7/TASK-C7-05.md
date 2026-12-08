# TASK-C7-05 — Around the image: colour checks, playhead-driven parameters, parameter sets and history
- **Checkpoint:** C7. **After:** TASK-C7-04 and the legend (TASK-M8-22).
- **Spec:** `stain_editor.md` §4d (colour checks, parameters follow the playhead, parameter sets, version history); the
  legend and the parameter panel are built in TASK-M8-22 and TASK-C7-03 to the same sections, never copied here.
## Goal
Colour checks, off by default, in one tool-strip menu: colour-blind and greyscale views of the preview, the lightness-order
note and the palette-separation note, shown as notes and a ◇ on the node, never problems. Any numeric parameter can follow
the playhead (a value at t = 0, a value at t_max, an easing). Parameter sets: save, switch, update and delete, each switch one
undo step. A filmstrip of versions with thumbnails, descriptions and times; rapid edits of one kind fold into one; going back
is a new step.
## Tested
- With the tool off, nothing is drawn on any node and no notes appear. Control: "Outcome primaries" under deuteranopia flags a pair.
- A driven parameter equals its "from" at t = 0 and its "to" at t_max under every easing. Control: an undriven parameter does not move.
- Saving a set, changing a value and switching back restores it exactly. Control: a parameter promoted after the set was
  saved keeps its value when the set is applied.
- Going back to version k reproduces its graph bitwise and adds one step; control: undo afterwards returns to the version before it.
