# TASK-C7-03 — The editor's structure: routing, groups, parameters, comments and the minimap
- **Checkpoint:** C7. **After:** TASK-C7-02.
- **Spec:** `stain_editor.md` §4d (shortcuts and a minimap), §5 (selection, reroutes, comments, collapse, groups,
  parameters, layout and routing), §9.
## Goal
Reroutes; circuit-style wires (lanes, junction dots, rounded corners) with the curved alternative; Tidy; comments;
collapse; box selection, copy, paste across stains, duplicate; groups (closed groups' pins are the members' outward-facing
ports); promoting a control to a named parameter and the Parameters panel (the main app shows the stain's parameters
there, without opening the graph); align and distribute; a 12-point snap; the knife; alt-drag copies; F to connect;
the minimap. Every key of the requirements' key table.
## Tested
- After Tidy every wire whose source has one target and no column clash is straight. Control: two sources feeding one input
  cannot both be straight, and exactly one is.
- No two trunks from different outputs share an x where their heights overlap. Control: two outputs in one column feeding
  one target column end in different lanes.
- Grouping, closing and reopening leaves the WGSL identical; the closed group's pins are exactly the outward-facing ports.
  Control: a group around a wire that crosses its edge exposes that port.
- Changing a promoted value in the Parameters panel changes the node and the image; control: removing the parameter leaves both as they were.
- A knife line crossing two wires removes exactly those two. Control: a line crossing none removes nothing and adds no undo step.
