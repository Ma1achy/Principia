//! The one memory estimator (memory_tiers §3). Every term is a byte count of a buffer the app allocates, taken from the
//! same generated layouts the allocation uses, so the host's slots and the device's buffers are counted by one rule
//! and differ only where their layouts do.
//!
//! ```text
//! payload        = (E+1) · sim_bytes · render_px          one SimState per live sample
//! word           = (E+1) · 16 · render_px                 when symbolic features are on
//! descriptors    = (E+1) · size_of(ICDescriptor) · render_px
//! reduction      = size_of(QuadReduction) · quads         at every N: the leaves and their ancestors
//! targets        = k_d · display_px · 4 + k_r · render_px · 4
//! counted        = payload + word + descriptors + reduction + targets + staging + fixed
//! total          = counted · margin
//! ```
//!
//! Don't read the checkerboard into any term: it masks which slots march, never which exist, so it saves no memory.
//! Don't drop `reduction` at a large `N` because it is small there: at a small Custom `N` it is of the order of the
//! payload.

use kernel::payload::{FreeGroupWord, ICDescriptor, SimStateBase, SimStateFTLE};
use ledger::constants::{
    MEMORY_FIT_MARGIN, RENDER_TARGET_DISPLAY_BUFFERS, RENDER_TARGET_RENDER_BUFFERS,
};

use crate::quad::QuadReduction;

/// Where a sample's record lives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Residence {
    /// The host's slots: [`crate::field::Record`] holds the full tier's `SimStateFTLE` whether or not FTLE is on, so
    /// the host pays the FTLE width in every configuration.
    Host,
    /// The device's buffers: `SimStateFTLE` with FTLE on, `SimStateBase` without.
    Device,
}

/// A configuration to cost.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape {
    /// The display's width and height, in pixels.
    pub display: [u32; 2],
    /// The render resolution over the display's, per axis.
    pub render_scale: f64,
    /// The ensemble size `E`: each sample has `E+1` copies, the shadow inside its `SimState`.
    pub e: u32,
    /// Whether FTLE is on (the device's wider `SimState`).
    pub ftle: bool,
    /// Whether the word buffer is allocated (symbolic features on).
    pub word: bool,
    /// The quad's side `N`, in samples.
    pub n: u32,
    /// Whether the web build's GUI canvas is one more display-sized surface.
    pub web_canvas: bool,
}

/// The bytes of each term, and what the fit check compares with the budget.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Estimate {
    /// The render resolution's pixel count, the live sample count at the screen floor.
    pub render_px: u64,
    /// The quads: leaves and ancestors.
    pub quads: u64,
    /// The `SimState` buffer.
    pub payload: u64,
    /// The word buffer.
    pub word: u64,
    /// The `ICDescriptor` buffer.
    pub descriptors: u64,
    /// The `QuadReduction` buffer.
    pub reduction: u64,
    /// The display-sized targets.
    pub display_targets: u64,
    /// The render-sized targets.
    pub render_targets: u64,
    /// The readback copy of the reductions.
    pub staging: u64,
    /// What the caller adds: the bake texture and the process's own overhead.
    pub fixed: u64,
    /// The sum of every term above.
    pub counted: u64,
    /// `counted` times the margin: what the fit check compares.
    pub total: u64,
}

/// One sample's bytes of `SimState`.
pub fn sim_bytes(residence: Residence, ftle: bool) -> u64 {
    let full = residence == Residence::Host || ftle;
    if full {
        size_of::<SimStateFTLE>() as u64
    } else {
        size_of::<SimStateBase>() as u64
    }
}

/// The render resolution's pixel count: each axis rounds up so the render grid always covers the display.
pub fn render_pixels(display: [u32; 2], render_scale: f64) -> u64 {
    let axis = |d: u32| (f64::from(d) * render_scale).ceil().max(1.0) as u64;
    axis(display[0]) * axis(display[1])
}

/// The quads over `render_px` samples at side `n`: the leaves, one per `n²` samples, and every ancestor up to the
/// root, each level a quarter of the one below (rounded up).
pub fn quads(render_px: u64, n: u32) -> u64 {
    let per_leaf = u64::from(n).pow(2).max(1);
    let mut level = render_px.div_ceil(per_leaf);
    let mut total = 0;
    while level > 1 {
        total += level;
        level = level.div_ceil(4);
    }
    total + level
}

impl Estimate {
    /// memory_tiers §3's total: payload, word, reduction and render targets, without the descriptors, staging, fixed
    /// bytes or margin the fit check adds.
    pub fn model(&self) -> u64 {
        self.payload + self.word + self.reduction + self.display_targets + self.render_targets
    }
}

/// Costs `shape` with `fixed` bytes added and `margin` applied.
pub fn estimate_with(shape: &Shape, residence: Residence, fixed: u64, margin: f64) -> Estimate {
    let render_px = render_pixels(shape.display, shape.render_scale);
    let display_px = u64::from(shape.display[0]) * u64::from(shape.display[1]);
    let copies = u64::from(shape.e) + 1;
    let quads = quads(render_px, shape.n);
    let pixel = size_of::<[u8; 4]>() as u64;
    let k_d = RENDER_TARGET_DISPLAY_BUFFERS.number() as u64 + u64::from(shape.web_canvas);
    let k_r = RENDER_TARGET_RENDER_BUFFERS.number() as u64;
    let reduction = size_of::<QuadReduction>() as u64 * quads;
    let mut e = Estimate {
        render_px,
        quads,
        payload: copies * sim_bytes(residence, shape.ftle) * render_px,
        word: if shape.word {
            copies * size_of::<FreeGroupWord>() as u64 * render_px
        } else {
            0
        },
        descriptors: copies * size_of::<ICDescriptor>() as u64 * render_px,
        reduction,
        display_targets: k_d * display_px * pixel,
        render_targets: k_r * render_px * pixel,
        staging: reduction,
        fixed,
        ..Estimate::default()
    };
    e.counted = e.payload
        + e.word
        + e.descriptors
        + e.reduction
        + e.display_targets
        + e.render_targets
        + e.staging
        + e.fixed;
    e.total = (e.counted as f64 * margin).ceil() as u64;
    e
}

/// Costs `shape` at the register's margin.
pub fn estimate(shape: &Shape, residence: Residence, fixed: u64) -> Estimate {
    estimate_with(shape, residence, fixed, MEMORY_FIT_MARGIN.number())
}
