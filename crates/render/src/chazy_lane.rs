//! The Chazy lane: each sample's `chazy_final`, `chazy_status`, `chazy_structure` and `chazy_q` as a stain reads them,
//! a buffer beside the stored records. The CPU fills it from the records with the kernel's classifier
//! (`engine::field::chazy`), so the CPU and the GPU draw one rule's answer; the shader reads it through `chazy_read()`.
//! It is a sample lane ([`crate::sample_lane::Lane::Chazy`]).
//!
//! Records with no lane set bind [`none`]: every sample reads as not measured, which the Chazy maps draw as the "not
//! yet" stipple and never as a class.
// The plan is unclear here (it wants the fields computed in the shader); chose the CPU's values in a buffer because a
// WGSL classifier must be the kernel's own translation, which only the device build emits.

/// The lane's block: its binding, the sample index `shade_at` writes, and `chazy_read`.
pub const LANE_WGSL: &str = include_str!("../shaders/wgsl/stain/chazy_lane.wgsl");

/// The function a node calls to read the lane.
pub const READ_FN: &str = "chazy_read";

/// An element's size in bytes.
pub const STRIDE: usize = 8;

/// The bit of an element's first word that says the run measured the sample.
const KNOWN: u32 = 1 << 31;

/// A sample's Chazy fields, the codes `kernel::chazy`'s.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Chazy {
    pub final_motion: u32,
    pub status: u32,
    pub structure: u32,
    /// `K/|U|` of the separating motion, 1 parabolic.
    pub q: f32,
}

impl Chazy {
    /// The lane's element.
    pub fn words(&self) -> [u32; 2] {
        [
            KNOWN | self.final_motion | (self.status << 4) | (self.structure << 8),
            self.q.to_bits(),
        ]
    }

    /// The sample an element holds; `None` where it was not measured.
    pub fn of_words([codes, q]: [u32; 2]) -> Option<Chazy> {
        (codes & KNOWN != 0).then_some(Chazy {
            final_motion: codes & 15,
            status: (codes >> 4) & 15,
            structure: (codes >> 8) & 15,
            q: f32::from_bits(q),
        })
    }
}

/// The lane's bytes of `samples`, in sample order.
pub fn bytes(samples: impl IntoIterator<Item = Option<Chazy>>) -> Vec<u8> {
    samples
        .into_iter()
        .flat_map(|s| s.map_or([0; 2], |s| s.words()))
        .flat_map(u32::to_le_bytes)
        .collect()
}

/// The lane of records nobody measured: one element, which every sample reads.
pub fn none() -> Vec<u8> {
    vec![0; STRIDE]
}
