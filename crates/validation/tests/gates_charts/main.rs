//! gates_charts: The charts' and the colour pipeline's gates on the CPU: the inspector, the decode, encode and shape round trips, the invariant warp and gradient, the projection and the link diagnostics.
//!
//! One module per file, so the crate links one test executable for the group. `Cargo.toml` sets `autotests = false`
//! and names this file as a `[[test]]`; a file in this folder that no `mod` here reaches compiles into nothing, so
//! its tests would stop running without a word.

pub mod bodyplane;
pub mod bringup_cpu;
pub mod decode_sanity_gate;
pub mod decoder_test11;
pub mod embed_capacity;
pub mod embed_roundtrip;
pub mod eps_phys_gate;
pub mod gauge;
pub mod inspector_gates;
pub mod invariant_gradient;
pub mod invariant_warp;
pub mod link_swap;
pub mod link_variation;
pub mod oklab_roundtrip_gate;
pub mod one_projection_agreement;
pub mod projection_parity_gate;
pub mod roundtrip_support;
pub mod shape_roundtrip_gate;
pub mod side_ratio_remap;
