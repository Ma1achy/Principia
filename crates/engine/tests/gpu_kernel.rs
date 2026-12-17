//! engine's GPU tests that need the GPU kernel build (`cargo xtask build-kernel`'s SPIR-V and WGSL), as one test
//! binary: one module per file beside this one. CI runs this binary only in the `gpu-kernel` profile, on the job that
//! builds the kernel, so it is kept out of the shards of `cpu`.

mod path_shim;
#[allow(dead_code)]
mod saturated;
// The first slice's record comparison, shared with `measurements`.
#[path = "first_slice/measure.rs"]
#[allow(dead_code)]
mod measure;

mod arctan_gpu;
mod baked_cap_gpu;
mod branch_read_gpu;
mod canon_gpu;
mod chunked_march_gpu;
mod continuing_march_gpu;
mod continuing_pins;
mod cos_half_pi_gpu;
mod decode_cross_backend;
mod decode_stage_gpu;
mod encode_gpu;
mod first_slice_gpu;
mod flat_grid;
mod flat_grid_gpu;
mod gpu_trace_gpu;
mod invariant_gpu;
mod lock_gpu;
mod per_pixel_mass_gpu;
mod region_d_variant_gpu;
