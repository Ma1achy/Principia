//! expected_message: `negative_control!` on libtest itself, and the controls of the crate's own unit tests. Its `workspace_doctests` tests run cargo on the workspace's own target directory, so CI's `ci-workspace` job runs them and the `ci` profile leaves them out; apart from the rest so nothing else runs while cargo holds that directory.
//!
//! One module per file, so the crate links one test executable for the group. `Cargo.toml` sets `autotests = false`
//! and names this file as a `[[test]]`; a file in this folder that no `mod` here reaches compiles into nothing, so
//! its tests would stop running without a word.

pub mod controls;
pub mod expected_message;
