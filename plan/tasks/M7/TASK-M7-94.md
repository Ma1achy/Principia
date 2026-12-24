# TASK-M7-94 — The figure's lines kept in a GPU buffer, sent again only when they change

- **Milestone:** M7
- **Depends on:** TASK-M7-72

## Goal
A still view sends the GPU no lines. The strokes over the figure are already kept between frames, but egui copies and
uploads them in every one. Measure on a real graphics card first: if the lines cost it little, close this undone.

Measured at 1920 × 1080 on software WebGPU with the two default contour sets: with a disc at every point, 28.4 MB a frame,
16.7 ms to tessellate and 11.8 ms to upload; with round joins as wedges, 5.5 MB, 4.5 ms and 2.7 ms; with no contours,
0.3 MB, 0.4 ms and 0.2 ms.

## Deliverables
- The strokes in a buffer rewritten only when `Strokes` is rebuilt, drawn from a paint callback in egui's own pass, over
  the figure and under the labels, as `FigureCallback` draws the figure. One path for the browser and the window. Lines
  stay an overlay: nothing is drawn into the field.

## Acceptance tests
- `cargo test -p gui`: a still view uploads no line vertices, control: a line that moves; the same pixels as through egui,
  clipped to the figure, control: a buffer a frame behind.
