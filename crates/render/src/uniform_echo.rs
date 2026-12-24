//! The uniform echo's lane: a march's uniforms, each as the CPU sent it and as the march's device received it, for the
//! `uniform_echo` debug view. It is a sample lane ([`crate::sample_lane::Lane::Echo`]) that holds one table for the
//! whole picture, not an element a sample. `engine::uniform_echo` makes the march's values.
//!
//! **The read side's** ([`READ`]) are the lane's too, as sent alone: the view reads what the device received of them
//! straight from the uniforms bound for its own draw. [`crate::stain_view::StainView::prepare`] writes the lane apart
//! from those uniforms, so a value changed and not bound again is drawn as differing.
//!
//! **The table**, u32 words: the picture's width and a copy's height in samples (both 0 where nothing is known), each
//! of [`MARCH`]'s values sent then received, each of [`READ`]'s sent, each threshold sent then received.

use crate::pipeline_cache::{bytes, FrameInputs};

/// The debug view that draws it.
pub const VIEW: &str = "debug/checks/uniform_echo";

/// The WGSL the assembler places.
pub const BLOCK: &str = include_str!("../wgsl/uniform_echo.wgsl");

/// Whether the values are known, `uniform_echo_known() -> bool`.
pub const KNOWN_FN: &str = "uniform_echo_known";
/// Where the sample is in the picture, `uniform_echo_uv() -> vec2<f32>`, `[0, 1)²`, y up.
pub const UV_FN: &str = "uniform_echo_uv";
/// Value `k` of [`MARCH`], sent and received, `uniform_echo_march(k: u32) -> vec2<u32>`.
pub const MARCH_FN: &str = "uniform_echo_march";
/// Value `k` of [`READ`] as sent, `uniform_echo_read(k: u32) -> u32`.
pub const READ_FN: &str = "uniform_echo_read";
/// Threshold `k`, sent and received, `uniform_echo_threshold(k: u32) -> vec2<u32>`.
pub const THRESHOLD_FN: &str = "uniform_echo_threshold";

/// How many `N_sub` thresholds the march binds.
pub const THRESHOLDS: usize = 256;

/// What a value's 32 bits are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// An f32.
    Real,
    /// A u32.
    Count,
    /// 0 or 1.
    Flag,
}

/// A uniform the view shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Swatch {
    /// Its label.
    pub name: &'static str,
    /// What its bits are.
    pub kind: Kind,
}

impl Swatch {
    const fn new(name: &'static str, kind: Kind) -> Self {
        Swatch { name, kind }
    }

    /// The value `bits` holds, as the legend writes it.
    pub fn value(&self, bits: u32) -> String {
        match self.kind {
            Kind::Real => {
                let x = f32::from_bits(bits);
                let plain = x == 0.0 || (1e-3..1e5).contains(&x.abs());
                if plain {
                    format!("{x}")
                } else {
                    format!("{x:e}")
                }
            }
            Kind::Count => format!("{bits}"),
            Kind::Flag if bits == 0 => "off".into(),
            Kind::Flag if bits == 1 => "on".into(),
            Kind::Flag => format!("{bits}"),
        }
    }
}

/// The march's uniforms, in the order the view draws them from the top.
pub const MARCH: [Swatch; 11] = [
    Swatch::new("tick", Kind::Real),
    Swatch::new("landings", Kind::Count),
    Swatch::new("horizon tick", Kind::Count),
    Swatch::new("Δ_sync", Kind::Real),
    Swatch::new("η", Kind::Real),
    Swatch::new("dt_step", Kind::Real),
    Swatch::new("blocks", Kind::Count),
    Swatch::new("N_max", Kind::Count),
    Swatch::new("r_coll", Kind::Real),
    Swatch::new("r_coll²", Kind::Real),
    Swatch::new("stop on escape", Kind::Flag),
];

/// The read side's uniforms, in the order the view draws them from the top.
// The plan is unclear here; chose `has_ensemble` for the quality tier because no uniform holds a tier: its other flags,
// the FTLE and the word, are compiled into the shader.
pub const READ: [Swatch; 6] = [
    Swatch::new("dt_macro", Kind::Real),
    Swatch::new("δ₀", Kind::Real),
    Swatch::new("n_renorm", Kind::Count),
    Swatch::new("horizon steps", Kind::Count),
    Swatch::new("Δ_sync read", Kind::Real),
    Swatch::new("ensemble", Kind::Flag),
];

/// [`READ`]'s values as the CPU sends them.
pub fn read_words(inputs: &FrameInputs) -> [u32; READ.len()] {
    [
        inputs.dt_macro.to_bits(),
        inputs.delta_0.to_bits(),
        inputs.n_renorm,
        inputs.horizon_steps,
        inputs.delta_sync.to_bits(),
        u32::from(inputs.ensemble >= 1),
    ]
}

/// A march's uniforms, each `[sent, received]`, its bits.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Values {
    /// [`MARCH`]'s.
    pub march: [[u32; 2]; MARCH.len()],
    /// The thresholds `THR[1] … THR[256]`.
    pub thresholds: Box<[[u32; 2]; THRESHOLDS]>,
}

/// The table's size in words.
pub const TABLE_WORDS: usize = 2 + 2 * MARCH.len() + READ.len() + 2 * THRESHOLDS;

/// The table for a picture `size = [w, h]` samples a copy, drawn with the read side's `inputs`.
pub fn table(size: [u32; 2], values: &Values, inputs: &FrameInputs) -> Vec<u32> {
    let mut out = Vec::with_capacity(TABLE_WORDS);
    out.extend(size);
    out.extend(values.march.as_flattened());
    out.extend(read_words(inputs));
    out.extend(values.thresholds.as_flattened());
    out
}

/// The lane's bytes where nothing is known.
pub fn none() -> Vec<u8> {
    bytes(&[0; TABLE_WORDS])
}
