//! The interval steps' lane: each sample's step count in the interval that ends at the landing shown, beside the stored
//! records and not in them. The assembler places [`BLOCK`] before a node that calls [`READ_FN`], and only that stain's
//! pipeline binds the buffer, so every other stain is the shader it was.

/// The WGSL the assembler places.
pub const BLOCK: &str = include_str!("../wgsl/interval_steps.wgsl");

/// The function a node calls, `interval_steps() -> f32`.
pub const READ_FN: &str = "interval_steps";

/// The buffer's binding, in the context's group.
pub const BINDING: u32 = crate::bind::STEPS_BINDING;

/// The word of a sample whose steps are not known.
pub const ABSENT: u32 = u32::MAX;

/// What `shade_at` runs before the walk where the block is placed.
pub(crate) const SET_SAMPLE: &str = "    interval_steps_sample = i;\n";

/// Whether the node code `text` calls [`READ_FN`].
pub fn reads(text: &str) -> bool {
    text.contains(&format!("{READ_FN}("))
}

/// [`BLOCK`] where any of `nodes` reads the lane, else nothing.
pub fn block<'a>(mut nodes: impl Iterator<Item = &'a str>) -> &'static str {
    if nodes.any(reads) {
        BLOCK
    } else {
        ""
    }
}

/// Whether the assembled `source` binds the lane.
pub fn binds(source: &str) -> bool {
    source.contains(BLOCK)
}
