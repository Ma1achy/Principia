//! process: The tests that start copies of this test binary or spawn children that signal each other: the scratch guard, the one-build-folder-per-fixture lease and the stand-in writer. Each re-runs a named test of this binary by its libtest path, so they stay out of binaries whose tests share a process.
//!
//! One module per file, so the crate links one test executable for the group. `Cargo.toml` sets `autotests = false`
//! and names this file as a `[[test]]`; a file in this folder that no `mod` here reaches compiles into nothing, so
//! its tests would stop running without a word.

// The shared support, each loaded once: a second `mod` of one file is a second copy of its statics.
#[path = "../support/scratch.rs"]
pub mod scratch;
#[path = "../support/own_target.rs"]
pub mod support_own_target;

pub mod own_target;
pub mod scratch_guard;
pub mod stand_in;
