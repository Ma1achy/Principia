
- The Python cross-check and its reference are imported (`docs/reference/prin-rs/tools/xcheck`, `reference/*.py`; reference, not authority) and this task records their output as the fixture.
- The change-10 re-run supplies the f64 figure and the method; `t_max(f32)` itself is the GPU measurement (M4).
- BodyPlane is not built at M2, so TASK-M2-35's sweep leaves it out and this task, which builds it, adds it to that sweep; its `Φ` must be affine past `[0,1]²` and never forbidden.
- Depends on TASK-M3-68, not TASK-M3-07: Aarseth–Zare is TASK-M3-68, and the change-10 re-run drives the Rust Aarseth–Zare.
