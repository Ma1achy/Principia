//! engine's long runs, as one test binary: the first slice's record comparison (a `cargo test --release` run reports
//! it), the trace measurements (`TRACE_FULL`, `TRACE_REPORT_OUT`) and the chart path's lock tests, five of which are
//! `#[ignore]`d with a command of their own (`cargo test -p engine --test measurements -- <name> --include-ignored`).

mod blend_pairs;
#[path = "first_slice/measure.rs"]
#[allow(dead_code)]
mod measure;
mod path_shim;
mod path_support;

mod first_slice;
mod path_lock;
mod trace_measurements;
