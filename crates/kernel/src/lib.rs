//! The shared CPU/GPU physics source: decoder, chart system ([`chart`]), canonicalise/encode, the compute
//! kernel and its occupants (systems_architecture §7.1). `no_std`, so rust-gpu can compile it.
#![no_std]

pub mod arctan;
#[cfg(not(target_arch = "spirv"))]
pub mod branch_inputs;
pub mod bringup;
pub mod burrau;
pub mod canon;
pub mod chart;
pub mod chazy;
pub mod circle;
pub mod decode;
pub mod detect;
pub mod driver;
#[cfg(not(target_arch = "spirv"))]
pub mod dual;
pub mod encode;
pub mod exact;
pub mod generated;
pub mod occupant;
pub mod payload;
pub mod physics;
pub mod real;
pub mod regularisation;
pub mod shape;
#[cfg(not(target_arch = "spirv"))]
pub mod slope;
pub mod stage;
pub mod toolchain;
pub mod trig;
pub mod winding;
pub mod word;

pub use real::Real;
