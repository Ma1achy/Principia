# TASK-C7-03 — The editor's structure: selection, copy and paste, reroutes, comments and collapse
- **Checkpoint:** C7. **After:** TASK-C7-02.
- **Spec:** `stain_editor.md` §5 (selection, reroutes, comments, collapse), §9.
## Goal
Selection by click, box and Shift; copy, paste across stains and duplicate; delete; reroutes; comments; collapse; undo and
redo over all of them. Where a node is, whether it is collapsed and the comments save with the stain.
## Tested
- Moving, collapsing, commenting on and rerouting a stain leaves its shader text identical. Control: a node deleted or an
  occupant changed changes it.
- A copy of several nodes keeps their occupants, settings and the wires among them. Control: a copy of fewer nodes.
- A stain laid out by hand saves and loads equal. Control: the same stain saved without its layout.
- Every edit is undone by one undo and made again by one redo.
