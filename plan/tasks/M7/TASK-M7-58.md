# TASK-M7-58 — Print graph port, Paint: 15 node types and 26 presets, each with its lab golden

- **Milestone:** M7
- **Depends on:** TASK-M7-56, TASK-M7-57
- **Reviewers:** code, gui, perf
- **Pitfalls:** none
- **Size:** ~1800 lines, the tests and 26 preset files included

## Goal
Port the lab's Paint category to WGSL, one node at a time against the lab's own output: strokes, kuwahara, relief, watercolour, pencil, hatching, pastel, inkwash, tempera, cracks, crosshatch, graphitepencil, fineliner, marker, biro. Each node's registry entry is written from `catalogue/node_catalogue.json` (its `doc`, typed inputs and parameter ranges, each length with its unit), with its provisional cost class and motion policy, `temporally_stable`, and every deviation the design requires listed, never tuned to match. With them, the presets this category completes (each lab preset is ported by the task of the last category its nodes need), converted from the lab's graphs to `principia.print/1`: Acrylic, sculptural; Oil; Light painting; Light painting, overexposed; Watercolour pencil; Watercolour pencil, limited palette; Watercolour pencil, earth; Watercolour pencil, nocturne; Gouache; Egg tempera; Encaustic; Graphite; Charcoal; Chalk pastel; Ink wash; Light painting, solid; Cross-hatching, ruled; Cross-hatching, round the forms; Pencil, HB; Pencil, 6B; Fineliner; Fineliner, stipple, sepia; Marker; Marker, ruled strokes; Biro; Biro, on feint-ruled paper. Goldens: each node at its defaults on the bundled source image against `images/nodes/`, each preset against `images/presets/`, within the fidelity tolerance (ΔE in OKLab, median and p99); the scale (§11 test 4) and stability (test 5) harnesses run on the category's nodes.

## References
- `docs/design/principia_print_graph.md` § "10. Porting from the lab"
- `docs/design/principia_print_graph.md` § "11. Tests (each with an arm that can fail)"
- `docs/design/principia_print_graph.md` § "4.3 Node types are a registry"
- `docs/design/principia_print_graph.md` § "6.2 Units: a medium must look the same at every export size"
- `docs/design/principia_print_graph.md` § "6.3 Anchoring and stability under motion and playback"
- `docs/design/principia_colour_composition.md` § "7. Preset table & golden-image obligation"

## Deliverables
- `crates/render/src/print/nodes/` — the 15 Paint nodes' registry entries and WGSL passes (`shaders/wgsl/print/`).
- `crates/render/print_presets/` — the presets above as `principia.print/1` files.
- `fixtures/golden/print-paint/` — the suite's references and results; golden suite `print-paint`.

## Acceptance tests
- `cargo xtask golden print-paint` — against the baselines in `fixtures/golden/print-paint/` (the lab's references, pinned there per colour_composition §7 "The Print graph's goldens"; the M8 browser suite checks the same baselines), every node of the category, and every preset listed, renders within the median and p99 ΔE tolerance of its reference or is listed in its registry entry with the deviation's reason (§11 test 9); the category's `ref_px` and `fraction` nodes pass §11 test 4 and its `temporally_stable` nodes test 5; controls: one node rendered with a default parameter doubled exceeds the tolerance and fails, a node compared to another node's reference fails, and a registry entry whose listed deviation is removed while the port still deviates fails.

## Notes
- References are the lab's renders in `docs/gui/reference/print_graph/` `images/nodes/` and `images/presets/` (reference, not code to build on); its GLSL is translated, not redesigned (§10).
- A preset that uses a category not yet ported waits for that category's task: the dependencies above are the categories its presets use.
- The gui and perf reviewers review the Print graph; the physics reviewer reviews the field inputs only.
