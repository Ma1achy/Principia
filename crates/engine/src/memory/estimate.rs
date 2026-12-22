//! What a view at given quality settings takes in memory, in bytes, worked out before anything is allocated
//! (`docs/design/principia_memory_tiers.md` §3).
//!
//! A view refined to the screen holds one sample a render pixel, each `E + 1` copies, so the figures are the fully
//! refined ceiling and a view still refining holds less. Every width is the generated layout's own.
//!
//! [`Estimate::total`] is the tiers table's figure: the samples' `SimState`s and words, the quads' reductions and the
//! render targets. [`Estimate::process`] adds what else the process holds, and [`Estimate::fits`] compares that, with
//! its margin, with the memory there is. Don't fit on the total: under a regularised occupant the carried state alone is
//! 72 bytes a sample more.

use kernel::driver::carried::Carried;
use kernel::payload::{IC_DESCRIPTOR_SIZE, SIM_STATE_BASE_SIZE, SIM_STATE_FTLE_SIZE};
use ledger::constants::{DISPLAY_TARGETS, MEMORY_FIT_MARGIN, MEMORY_FIXED_BYTES, RENDER_TARGETS};

use crate::quadtree::QUAD_REDUCTION_SIZE;

/// A word buffer's element, `vec4<u32>`.
type Word = [u32; 4];

/// A render target's texel, 8-bit RGBA.
type Texel = [u8; 4];

/// The settings memory depends on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    /// The display's pixels, across and up.
    pub display: [u32; 2],
    /// Render pixels a display pixel along each axis.
    pub render_scale: f64,
    /// `E`: the ensemble copies beside each nominal sample.
    pub copies: u32,
    /// The FTLE tier, whose `SimState` holds the shadow trajectory.
    pub ftle: bool,
    /// The symbolic features, which keep a word a sample.
    pub word: bool,
    /// A regularised occupant, which carries its own state between landings.
    pub carried: bool,
    /// `N`, a quad's samples along each axis.
    pub n: u32,
    /// The checkerboard march. It changes no term: the half that does not march at a landing stays resident.
    pub checkerboard: bool,
}

impl Settings {
    /// The render resolution: the display's by [`Settings::render_scale`], to the nearest pixel and at least one.
    pub fn render_size(&self) -> [u32; 2] {
        self.display
            .map(|px| libm::round(f64::from(px) * self.render_scale).max(1.0) as u32)
    }

    /// The quads of a view refined to the screen: the leaves that cover its render pixels, and each level above them
    /// to a single quad, about a third as many again.
    pub fn quads(&self) -> u64 {
        let mut cells = self.render_size().map(|px| px.div_ceil(self.n.max(1)));
        let mut quads = pixels(cells);
        while cells != [1, 1] {
            cells = cells.map(|c| c.div_ceil(2));
            quads += pixels(cells);
        }
        quads
    }

    /// Each term's bytes.
    pub fn estimate(&self) -> Estimate {
        let (display_px, render_px) = (pixels(self.display), pixels(self.render_size()));
        let samples = render_px.saturating_mul(u64::from(self.copies) + 1);
        let of = |count: u64, size: usize| count.saturating_mul(size as u64);
        let on = |set: bool, size: usize| if set { of(samples, size) } else { 0 };
        let targets = |count: f64, px: u64| of(px, size_of::<Texel>()).saturating_mul(count as u64);
        let state = if self.ftle {
            SIM_STATE_FTLE_SIZE
        } else {
            SIM_STATE_BASE_SIZE
        };
        Estimate {
            state: of(samples, state),
            word: on(self.word, size_of::<Word>()),
            reduction: of(self.quads(), QUAD_REDUCTION_SIZE),
            display_targets: targets(DISPLAY_TARGETS.number(), display_px),
            render_targets: targets(RENDER_TARGETS.number(), render_px),
            carried: on(self.carried, size_of::<Carried<f32>>()),
            descriptor: of(samples, IC_DESCRIPTOR_SIZE),
            fixed: MEMORY_FIXED_BYTES.number() as u64,
        }
    }
}

fn pixels(size: [u32; 2]) -> u64 {
    u64::from(size[0]) * u64::from(size[1])
}

/// A view's memory by term, in bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Estimate {
    /// The samples' `SimState`s, the shadow in them on the FTLE tier.
    pub state: u64,
    /// The samples' words.
    pub word: u64,
    /// One `QuadReduction` a quad, leaves and ancestors.
    pub reduction: u64,
    /// The display-sized targets.
    pub display_targets: u64,
    /// The render-sized targets.
    pub render_targets: u64,
    /// The samples' carried regularised states.
    pub carried: u64,
    /// The samples' `ICDescriptor`s.
    pub descriptor: u64,
    /// What the process holds whatever the settings.
    pub fixed: u64,
}

impl Estimate {
    /// The payload and the render targets: the tiers table's figure.
    pub fn total(&self) -> u64 {
        [
            self.state,
            self.word,
            self.reduction,
            self.display_targets,
            self.render_targets,
        ]
        .into_iter()
        .fold(0, u64::saturating_add)
    }

    /// Every term.
    pub fn process(&self) -> u64 {
        [self.carried, self.descriptor, self.fixed]
            .into_iter()
            .fold(self.total(), u64::saturating_add)
    }

    /// [`Estimate::process`] with the fit margin on top, to the next whole byte.
    pub fn with_margin(&self) -> u64 {
        libm::ceil(self.process() as f64 * (1.0 + MEMORY_FIT_MARGIN.number())) as u64
    }

    /// Whether the process fits in `available` bytes with its margin.
    pub fn fits(&self, available: u64) -> bool {
        self.with_margin() <= available
    }
}
