//! Deep zoom's linearised decoder, on the CPU in f64. Past the depth where a quad's samples differ by less than f32
//! resolves in the chart coordinate, one decode at the quad's centre and the map's slopes there place every sample:
//! `x = x₀ + J_D·δ`.
//!
//! - [`linearise`]: `x₀`, `J_D` and `|det J_D|`, once per quad, or why the quad has none.
//! - [`morph`]: the same for a morph between two views, its slopes differences checked against the exact decode.
//! - [`patch`]: the expansion, each sample's sum taken in f64 and narrowed once into the record an exact sample has.
//! - [`switchover`]: which quads a march places by a patch, and which of their samples.
//! - [`floor`]: where f32 has no more starts to tell apart, and a quad stops.
//! - [`events`]: when a view crosses either, for the snapshot.
//!
//! The GPU reads finished records: neither `x₀` nor `J_D` is uploaded. Don't expand on the GPU: at f32 the sum rounds
//! three times where the record rounds once, and two backends would start from different records.
//!
//! `field::Marcher` chooses the route once a quad, so the CPU's march, the starts uploaded to the GPU, a hovered pixel's
//! trace and a kept march share it.

pub mod events;
pub mod floor;
pub mod linearise;
pub mod morph;
pub mod patch;
pub mod switchover;

pub use linearise::{linearise, Linearised, Refusal};
pub use morph::linearise_morph;
pub use patch::{delta, delta_at, table};
pub use switchover::{Patched, Start};

#[cfg(test)]
mod tests;
