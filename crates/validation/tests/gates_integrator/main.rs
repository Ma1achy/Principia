//! gates_integrator: The integrator's gates and measurements on the CPU: the Heggie, Aarseth-Zare and logH gates, drift, order and symplecticity, reversibility, the exact cases and the anchors.
//!
//! One module per file, so the crate links one test executable for the group. `Cargo.toml` sets `autotests = false`
//! and names this file as a `[[test]]`; a file in this folder that no `mod` here reaches compiles into nothing, so
//! its tests would stop running without a word.

pub mod ablation;
pub mod az_gates;
pub mod benettin_measure;
pub mod burrau_acute;
pub mod burrau_smoke;
pub mod butterfly_periods;
pub mod change10;
pub mod chazy_burrau;
pub mod delta_dep;
pub mod drift_proposals;
pub mod exact_cases;
pub mod figure_eight_closure;
pub mod heggie_gates;
pub mod logh_gates;
pub mod nsub_bucket_gate;
pub mod order_symplectic_gates;
pub mod pair_table;
pub mod reregistration;
pub mod reversibility;
pub mod word_calculus;
