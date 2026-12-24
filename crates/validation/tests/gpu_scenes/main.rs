//! gpu_scenes: The tests that render through the golden harness or the GPU harness without the built kernel (they run on lavapipe in CI's `ci` job): the golden scenes, the presets' GPU twins, the fragment draw and the compute fast-math switch.
//!
//! One module per file, so the crate links one test executable for the group. `Cargo.toml` sets `autotests = false`
//! and names this file as a `[[test]]`; a file in this folder that no `mod` here reaches compiles into nothing, so
//! its tests would stop running without a word.

pub mod chazy_energy_golden;
pub mod compute_fast_math;
pub mod debug_scenes;
pub mod decode_preset_golden;
pub mod decode_preset_harness;
pub mod decode_preset_shape_poles;
pub mod golden_scene;
pub mod gpu_fragment;
pub mod part6_catalogue;
pub mod roundtrip_preset;
pub mod roundtrip_preset_golden;
pub mod shape_scene;
pub mod structural_scene;
mod substep_heatmap;
pub mod supersample_picture;
pub mod tier_b;
