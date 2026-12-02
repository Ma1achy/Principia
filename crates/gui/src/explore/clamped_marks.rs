//! Overlays › Chart › clamped / saturated areas: which pixels the toggle marks, and how the figure's shader is told.
//!
//! A pixel is marked when an edge kind acted on it as a clamp or a saturate ([`marked`]); a pixel inside the square,
//! a wrap, an unfold sheet, an affine continuation or a blank pixel never is. The mark is drawn over the field as the
//! forbidden-region overlay is, and only while the overlay set's `clamped_saturated` flag is on (off by default).
//! Two looks exist, dim and hatch ([`Look`]); both are kept so the owner can pick one, and the shader gets the choice
//! as one word of [`Uniform`]. [`shade`] is the CPU reference the shader's arithmetic is checked against.
//!
//! The plan is unclear here; chose to mark by the kind that acted (`applied`), not by [`Count`], because a saturated
//! pixel whose system is shown inside the square counts as a repeat, yet is still a saturated pixel the owner means.
//! The plan is unclear here; chose dim as the look until the owner picks, because a dimmed pixel keeps its outcome colour.

use engine::contract::render_state::Overlays;
use engine::edge::{Kind, Resolved};

/// How a marked pixel is drawn.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Look {
    /// The pixel's colour scaled toward black by [`DIM_PERCENT`].
    #[default]
    Dim,
    /// Diagonal stripes of [`HATCH_RGB`] over the pixel's colour.
    Hatch,
}

/// A dimmed pixel keeps this percentage of its colour.
pub const DIM_PERCENT: u32 = 45;
/// The hatch's stripe period, in pixels along `x + y`.
pub const HATCH_PERIOD: u32 = 8;
/// How many pixels of each period are stripe.
pub const HATCH_WIDTH: u32 = 2;
/// The hatch colour, linear.
pub const HATCH_RGB: [f32; 3] = [0.1, 0.1, 0.1];

/// Whether the edge kinds class the pixel `r` clamped or saturated.
pub fn marked(r: &Resolved) -> bool {
    matches!(r.applied, Some(Kind::Clamp | Kind::Saturate))
}

/// [`marked`] for each of `pixels`.
pub fn mask(pixels: &[Resolved]) -> Vec<bool> {
    pixels.iter().map(marked).collect()
}

/// What the figure's shader reads: two words, the flag and the look.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Uniform {
    /// 1 while the overlay is on, else 0.
    pub on: u32,
    /// 0 for dim, 1 for hatch.
    pub look: u32,
}

/// The shader's words for `overlays` and `look`.
pub fn uniform(overlays: &Overlays, look: Look) -> Uniform {
    Uniform {
        on: u32::from(overlays.clamped_saturated),
        look: match look {
            Look::Dim => 0,
            Look::Hatch => 1,
        },
    }
}

/// The colour `rgb` of the pixel `xy` once the overlay has acted: unchanged unless the overlay is on and the pixel is
/// `is_marked`.
pub fn shade(rgb: [f32; 3], is_marked: bool, u: Uniform, xy: [u32; 2]) -> [f32; 3] {
    if u.on == 0 || !is_marked {
        return rgb;
    }
    if u.look == 0 {
        let k = DIM_PERCENT as f32 / 100.0;
        return rgb.map(|c| c * k);
    }
    if (xy[0] + xy[1]) % HATCH_PERIOD < HATCH_WIDTH {
        HATCH_RGB
    } else {
        rgb
    }
}
