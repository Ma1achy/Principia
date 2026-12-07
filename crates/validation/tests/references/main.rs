//! references: The independent references and their suites: the convergence reference, the Chazy classifier, the ground-truth cases, the escape checks, the literature import and the stop images.
//!
//! One module per file, so the crate links one test executable for the group. `Cargo.toml` sets `autotests = false`
//! and names this file as a `[[test]]`; a file in this folder that no `mod` here reaches compiles into nothing, so
//! its tests would stop running without a word.

pub mod arctan;
pub mod brutus;
pub mod chazy;
pub mod chazy_certificates;
pub mod chazy_fields_f32;
pub mod escape_checks;
pub mod escape_live;
pub mod escape_replay;
pub mod escape_rules;
pub mod ground_truth;
pub mod literature_import;
pub mod reference_free_group;
pub mod stop_images;
