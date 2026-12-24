//! cross_backend_cpu: The CPU side of the cross-backend and parity checks: the record's builders and comparison, the descriptor's inputs, the tiers' machinery and the decode gates' host-side parts. None needs a device.
//!
//! One module per file, so the crate links one test executable for the group. `Cargo.toml` sets `autotests = false`
//! and names this file as a `[[test]]`; a file in this folder that no `mod` here reaches compiles into nothing, so
//! its tests would stop running without a word.

pub mod cross_backend;
pub mod cross_backend_inputs;
pub mod cross_checks;
pub mod decode_agreement;
pub mod decode_f32_eps;
pub mod descriptor_inputs;
pub mod f32_horizon;
pub mod generated_layout;
pub mod parity_suite;
pub mod parity_synth;
pub mod survey;
pub mod three_arm;
pub mod tier_l;
pub mod tier_n;
