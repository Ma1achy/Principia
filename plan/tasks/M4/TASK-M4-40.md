# TASK-M4-40 — The one march: today's march pinned for every pair, the frames harness and the GPU measurements

- **Milestone:** M4
- **Depends on:** none
- **Reviewers:** code, qa, perf
- **Pitfalls:** none
- **Size:** ~900 lines

## Goal
The reference every later step of the one march is held to: the kernel wrapper's march pinned for every regulariser ×
stepper pair, and the GPU's cost measured where the redesign will act on it.

## References
- `docs/design/principia_one_march.md` § "Guards", § "Register and spill work"

## Deliverables
- `crates/engine/tests/march_pins.rs` and `tests/data/march_pins.txt`: every pair (none, Aarseth–Zare, Heggie Eq. 20
  and Eq. 22, logH and TTL, × KDK, Yoshida-4, Yoshida-6, RK4) at f32 and f64 on the CPU, from the figure-eight, a moved
  figure-eight, the Burrau start and three zero-view close approaches, to `T = 1` and `T = 10`: each sync boundary's
  state, the final `SimState` words and the outcome. `BLESS_MARCH_PINS=1` writes the file.
- `crates/engine/examples/gpu_field_render.rs` with its `frames` mode and two experiments: the plain `survey` entry
  against `survey_chunk`, and `N²` as `(N/64)²` sequential 64² dispatches against one.
- The measurements in the PR: both experiments at 64² and 256² on the latent view and identical figure-eights, the
  loop-phi words and WGSL lines per module, and the Metal IR of the chunk entry.

## Acceptance tests
- `cargo test -p engine --test goldens march_pins` — the pins hold; controls: one ULP of one starting coordinate
  fails its pin, and a capture that swallows the sampling points changes the words.
