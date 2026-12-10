//! The extreme-mass-ratio preset (design `principia_chart_composition.md` § 3.2, "Mass ratio, log"): the chart of
//! `kernel::chart::mass_ratio` over six decades of both small bodies' masses.
//!
//! **The window** `log₁₀(m₁/m₀), log₁₀(m₂/m₀) ∈ [−6, 0]`: from equal masses down to a millionth of body 0. It holds
//! Bengochea, Falconi & Pérez-Chavela's masses (2011, Ap&SS 333, 399: `(1, 3.5×10⁻⁴, 3.5×10⁻⁴)`) at
//! `(−3.456, −3.456)` and Bengochea, Galán & Pérez-Chavela's (2013, Ap&SS 348, 403: `m₂/m₁ = 3.5×10⁻⁴`, `m₃/m₁` from
//! `3.5×10⁻⁴` to `9.7×10⁻⁵`) at `(−3.456, −4.013)`, with body 0 their `m₁`. The papers' initial conditions are not
//! this chart's: it holds its own circular start.
//!
//! The default window spans six decades, the ThreeBodyFractal mass plane's span as the plan states it; its data file
//! is not held, so the comparison with its image is by structure only.

use kernel::chart::MassRatio;

/// The preset's held start: body 2's position in the plane's gauge and the fractions of circular speed.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MassRatioPreset {
    /// Body 2's position `(ξ, η)`.
    pub pos: [f64; 2],
    /// Bodies 1 and 2's speeds about body 0 as fractions of the circular speed.
    pub spin: [f64; 2],
}

impl Default for MassRatioPreset {
    /// Body 2 at `(−½, 2)`, twice body 1's distance from body 0, both on circular orbits.
    fn default() -> Self {
        MassRatioPreset {
            pos: [-0.5, 2.0],
            spin: [1.0, 1.0],
        }
    }
}

impl MassRatioPreset {
    /// The window's lowest and highest `log₁₀` ratio on each axis.
    pub fn window(&self) -> [f64; 2] {
        [-6.0, 0.0]
    }

    /// The chart over the window of the module's note.
    pub fn chart(&self) -> MassRatio<f64> {
        let [lo, hi] = self.window();
        let (centre, half) = ((lo + hi) / 2.0, (hi - lo) / 2.0);
        MassRatio {
            pos: self.pos,
            spin: self.spin,
            centre: [centre, centre],
            half: [half, half],
        }
    }

    /// Bengochea et al.'s two points in the window's `(x, y) = (log₁₀ m₁/m₀, log₁₀ m₂/m₀)`: 2011's equal pair, and
    /// 2013's unequal one at the lighter end of its range.
    pub fn bengochea(&self) -> [[f64; 2]; 2] {
        let (a, b) = (3.5e-4f64, 9.7e-5f64);
        [
            [libm::log10(a), libm::log10(a)],
            [libm::log10(a), libm::log10(b)],
        ]
    }

    /// The preset's statement: the held start, which no source prints.
    pub fn statement(&self) -> String {
        "Body 0 at rest, bodies 1 and 2 each on the circular orbit they would have about body 0 alone, at the plane's \
         unit separation and at twice it: the chart's own start, since the papers' initial conditions are not held."
            .to_owned()
    }
}
