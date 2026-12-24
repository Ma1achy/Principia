//! gpu_kernel: The tests that run on a device against the built kernel (`cargo xtask build-kernel`), which CI's `gpu-kernel` job runs apart from the rest: the toolchain, the codegen self-test, the bring-up readback, the loop's shape, and the GPU halves of the gates. One binary: nextest's `gpu-kernel` profile names it, and the `ci` profile leaves it out.
//!
//! One module per file, so the crate links one test executable for the group. `Cargo.toml` sets `autotests = false`
//! and names this file as a `[[test]]`; a file in this folder that no `mod` here reaches compiles into nothing, so
//! its tests would stop running without a word.

pub mod aggregate_survey_gpu;
pub mod agreement_preset_gpu;
pub mod bringup;
pub mod codegen_selftest;
pub mod cross_backend_gpu;
pub mod cross_checks_gpu;
pub mod decode_f32_eps_gpu;
pub mod f32_horizon_gpu;
pub mod invariant_gradient_gpu;
pub mod loop_shape;
pub mod one_projection_agreement_gpu;
pub mod parity_harness_gpu;
pub mod parity_suite_gpu;
pub mod three_arm_gpu;
pub mod tier_l_gpu;
pub mod tier_n_gpu;
pub mod toolchain;
