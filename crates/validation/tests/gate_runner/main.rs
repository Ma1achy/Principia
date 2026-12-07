//! gate_runner: The gate runner and its report, which spawn the `gate` binary and copy fixtures, and the CPU checks of the harness's own rules.
//!
//! One module per file, so the crate links one test executable for the group. `Cargo.toml` sets `autotests = false`
//! and names this file as a `[[test]]`; a file in this folder that no `mod` here reaches compiles into nothing, so
//! its tests would stop running without a word.

pub mod compare;
pub mod convergence;
pub mod gate_report;
pub mod no_reconcile;
pub mod paths;
