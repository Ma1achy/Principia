//! The interval steps' lane: each sample's step count in the interval that ends at the landing shown, beside the stored
//! records and not in them. It is a sample lane ([`crate::sample_lane::Lane::Steps`]).

/// The WGSL the assembler places.
pub const BLOCK: &str = include_str!("../wgsl/interval_steps.wgsl");

/// The function a node calls, `interval_steps() -> f32`.
pub const READ_FN: &str = "interval_steps";

/// The word of a sample whose steps are not known.
pub const ABSENT: u32 = u32::MAX;
