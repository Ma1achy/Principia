# TASK-M2-100 — The measurements P2 and P4, reported to the owner, and P3's timing, reported with no pass line

- **Milestone:** M2
- **Depends on:** TASK-M2-99, TASK-M2-90, TASK-M2-82
- **Reviewers:** code, qa, physics
- **Pitfalls:** none
- **Size:** a measurement and its report; no pass line

## Goal
Two measurements of a trace on a blend, off the chart's surface, where almost every trace vertex is: P2 and P4. Both are reported, not gates: neither has a pass line, and no threshold and no fallback is picked by the implementer, the orchestrator or a reviewer. The owner sees both before TASK-M8-49 and TASK-M8-58 (the trace tasks) are built, and decides then.

## References
- `docs/design/principia_chart_composition.md` § "10.6 Placement: one function for "where is this state on this chart""
- `docs/design/principia_chart_composition.md` § "18.7 The trajectory interface"
- `docs/design/principia_lines.md` § "8. Traces"

## Deliverables
- The measurement harness and **the report, shown to the owner through the rulings report**, with every number below, P2 and P4 each as a fraction of picture width and read in px at 512×512, 1024×1024 and 1920×1080 from the same run.
- The set-up both share: the trajectory fixtures built by TASK-M2-82 (the figure-eight and the Lagrange equilateral solution); two blend pairs (the latent chart to the shape sphere's exponential map, and the `(L_z, E)` chart to the shape sphere's exponential map); 16 seeded pixels per pair, **the seed written into this file before any run**; the placement TASK-M2-99's `place`, on the end charts by their own routes and on the blend by its nearest-point route.

## Acceptance tests
- Report: the report exists with every number: P2 (median and worst jump, as a fraction of picture width and in px at 512×512, 1024×1024 and 1920×1080, between `s = 0` and `s = 10⁻⁶` and, reported apart, between `s = 1` and `s = 1 − 10⁻⁶`); P4 (at `s = 0.25`, `0.5` and `0.75`, the distribution of the gaps between neighbouring trace vertices as a fraction of picture width, and the share more than 8 px apart on the blend at each of the three sizes, against the same share on each end chart's own trace; the median and worst residual); P3's timing (the time to place a trace of the length this file's definition gives, on a blend frame, on the Mac, one thread, the slowest of five warm runs, a number with no pass line); P2 and P4 at the three sizes, from the same run; no pass line anywhere; and it has been shown to the owner.
- Definition: P4's unit (the gaps between neighbouring trace vertices, as a fraction of the picture width) and P2's unit (the on-screen jump at both ends, as a fraction of the picture width) are written into this file before any run; nothing was run before them.
- Definition: this file states before any run what a seeded pixel contributes (each seeded pixel gives a pinned trace, the system it shows on the starting chart integrated once and placed again at every `s`), that P2 is read at both ends (`s = 0` against `s = 10⁻⁶` and `s = 1` against `s = 1 − 10⁻⁶`, reported apart), and the trace's vertex spacing in time and the window (the trajectory fixture's own output steps, each chart in its home window at zoom 1); nothing was run before them.
- Definition: the task's file states the trace length P3's timing is taken at, with its reason, written before any run; the reviewers checked it; the report gives the timing at that length; the length sets only P3's trace: P2 and P4 are taken on the traces the vertex-spacing definition gives, never on a trace cut or padded to P3's length; the report also gives the time per vertex.

## Notes
- Acceptance follows the addition (`plan/charts/m2-chart-replan-addition.md`) § A.5. The plan documents are under `plan/charts/`; the lines above carry what they say.
- Stated here and not guessed (the addition's § A.5): what a seeded pixel contributes, whether P2 is also read at `s = 1`, and the trace's vertex spacing in time and the window (the last because both move P4's share). None is chosen by the implementer, the orchestrator or a reviewer; the Acceptance tests state them.
- P3's timing is carried here as a reported number with no pass line. "A trace of a stated length" names no one to state it: the length is a definition owed, written into this file by this task before any run with its reason and checked by its reviewers, the draft's 5,000 vertices a proposal nothing adopts. P3's pass line and degrade rule, fading a trace by its residual as a remedy, and a trace placed by the share-weighted mix of the ends' readings are proposals nothing adopts: none is applied by an implementer or a reviewer.
- TASK-M8-49 and TASK-M8-58 depend on this task and are not built until the owner has seen its report.
- The length defined for P3 sets only P3's trace. P2 and P4 are taken on the traces the vertex-spacing definition gives, never on a trace cut or padded to P3's length, so P3's length does not change what is measured for the owner; the report also gives the time per vertex.
- P4's unit: the gaps between neighbouring trace vertices are counted as a fraction of the picture width and their distribution reported; the share over 8 px is read at 512×512, 1024×1024 and 1920×1080 from the same run, 8 px over each picture's width. P2's unit: P2's on-screen jump, at both ends, is measured as a fraction of the picture width, as P4's gaps are; its median and worst are read in px at 512×512, 1024×1024 and 1920×1080 from the same run, each at that picture's own width.

## Definitions
Written in the harness's header (`crates/engine/tests/trace_measurements.rs`) before its first run, and carried here:
- **Seed:** `0x2100_5EED_0000_0001` (splitmix64), 16 pixels per pair.
- **A seeded pixel** gives one pinned trace: the pixel's decoded masses give one Lagrange fixture of each member, the circular and the elliptic (`e = 0.5`), at 256 boundaries per period over one period; its boundary states are integrated once and placed again at every `s`.
- **Vertex spacing and window:** the fixture's own output steps (a period over 256); each chart in its home window at zoom 1, the frame's address square being the picture.
- **Units:** a distance is the distance between two frame addresses as a fraction of the picture's width; px is that fraction times 512, 1024 or 1920. P2 is read at both ends (`s = 0` against `10⁻⁶`, and `s = 1` against `1 − 10⁻⁶`), reported apart.
- **P3's length: 5000 vertices.** A trace a long session draws: a few thousand vertices fill a full-width picture several times over. It sets only P3's trace; P2 and P4 are read on the traces the vertex spacing gives. Timing: one thread, one untimed run, then the slowest of five; the time per vertex is that over the vertices.
- **The plan is unclear here;** chose the Lagrange fixtures, one member pair per pixel, because a fixture refuses any other start and the figure-eight's quantum is its period (every boundary is its start, one distinct vertex, no gaps).
- The report: `docs/experiments/results/trace_p2_p4_p3.md`. Its P3 times come from a Linux container; the Mac's are owed.
