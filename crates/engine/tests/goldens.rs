//! engine's committed baselines and golden images, as one test binary: the tests that read a file under `tests/data`,
//! `tests/golden_frame`, `tests/chart_pictures` or `fixtures/`, and rewrite it when a `PRINCIPIA_BLESS*`,
//! `PRINCIPIA_RECORD*`, `BLESS_PRESET_PINS` or `BLESS_MARCH_PINS` switch is set. Their bless commands name this binary
//! (`cargo test -p engine --test goldens`), so a bless run rewrites only these files.

mod path_shim;
mod path_support;

mod composed_baseline;
mod field_record;
mod golden_frame;
mod march_pins;
mod path_bitwise;
mod preset_pins;
mod registry_baseline;
mod saved_stains;
