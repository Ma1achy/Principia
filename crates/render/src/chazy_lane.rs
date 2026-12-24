//! The Chazy lane: each sample's `chazy_final`, `chazy_status`, `chazy_structure` and `chazy_q` as a stain reads them,
//! a buffer beside the stored records. The CPU fills it from the records with the kernel's classifier
//! (`engine::field::chazy`), so the CPU and the GPU draw one rule's answer; the shader reads it through `chazy_read()`.
//! It is a sample lane ([`crate::sample_lane::Lane::Chazy`]).
//!
//! Beside them are two facts no stored record holds: whether the class changed since the previous playhead
//! ([`Chazy::changed`]), which the host finds by comparing the two playheads' records, and when it was decided
//! ([`Chazy::decided`]), which only an offline run measures.
//!
//! Records with no lane set bind [`none`]: every sample reads as not measured, which the Chazy maps draw as the "not
//! yet" stipple and never as a class.
// The plan is unclear here (it wants the fields computed in the shader); chose the CPU's values in a buffer because a
// WGSL classifier must be the kernel's own translation, which only the device build emits.

/// The lane's block: its binding, the sample index `shade_at` writes, and `chazy_read`.
pub const LANE_WGSL: &str = include_str!("../shaders/wgsl/stain/chazy_lane.wgsl");

/// The function a node calls to read the lane.
pub const READ_FN: &str = "chazy_read";

/// The function a node calls to read when the class was decided, by which an editor knows the node needs it.
pub const DECIDED_FN: &str = "chazy_decided_read";

/// The function a node calls to read whether the class changed.
pub const CHANGED_FN: &str = "chazy_changed_read";

/// An element's size in bytes.
pub const STRIDE: usize = 16;

/// The bit of an element's first word that says the run measured the sample.
const KNOWN: u32 = 1 << 31;
/// The bits that say the run measured when the class was decided, that there was a previous playhead, and that the
/// class is not the one it read there.
const TIMED: u32 = 1 << 30;
const COMPARED: u32 = 1 << 29;
const CHANGED: u32 = 1 << 28;

/// When a sample's present coarse class was decided.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Decided {
    /// The run did not measure it.
    NotMeasured,
    /// The class is a working state: nothing is decided.
    Never,
    /// The time of the first landing with the class committed, for good so far: at most one landing after the change.
    At(f32),
}

/// A sample's Chazy fields, the codes `kernel::chazy`'s.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Chazy {
    pub final_motion: u32,
    pub status: u32,
    pub structure: u32,
    /// `K/|U|` of the separating motion, 1 parabolic.
    pub q: f32,
    pub decided: Decided,
    /// Whether the coarse class is another than at the previous playhead; `None` where there was none.
    pub changed: Option<bool>,
}

impl Chazy {
    /// The lane's element.
    pub fn words(&self) -> [u32; 4] {
        let (timed, at) = match self.decided {
            Decided::NotMeasured => (0, 0.0),
            Decided::Never => (TIMED, f32::INFINITY),
            Decided::At(t) => (TIMED, t),
        };
        let changed = match self.changed {
            None => 0,
            Some(false) => COMPARED,
            Some(true) => COMPARED | CHANGED,
        };
        let codes = self.final_motion | (self.status << 4) | (self.structure << 8);
        [
            KNOWN | timed | changed | codes,
            self.q.to_bits(),
            at.to_bits(),
            0,
        ]
    }

    /// The sample an element holds; `None` where it was not measured.
    pub fn of_words([codes, q, at, _]: [u32; 4]) -> Option<Chazy> {
        (codes & KNOWN != 0).then_some(Chazy {
            final_motion: codes & 15,
            status: (codes >> 4) & 15,
            structure: (codes >> 8) & 15,
            q: f32::from_bits(q),
            decided: match f32::from_bits(at) {
                _ if codes & TIMED == 0 => Decided::NotMeasured,
                t if t == f32::INFINITY => Decided::Never,
                t => Decided::At(t),
            },
            changed: (codes & COMPARED != 0).then_some(codes & CHANGED != 0),
        })
    }
}

/// The lane's bytes of `samples`, in sample order.
pub fn bytes(samples: impl IntoIterator<Item = Option<Chazy>>) -> Vec<u8> {
    samples
        .into_iter()
        .flat_map(|s| s.map_or([0; 4], |s| s.words()))
        .flat_map(u32::to_le_bytes)
        .collect()
}

/// The lane of records nobody measured: one element, which every sample reads.
pub fn none() -> Vec<u8> {
    vec![0; STRIDE]
}
