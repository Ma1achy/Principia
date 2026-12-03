//! The fixed-`k` preset (design `principia_chart_composition.md` § 3.2, "Fixed `k`"): the chart of
//! `kernel::chart::fixed_k` over its whole domain `D₁₁ ∪ D₁₂`, at a virial coefficient `k` and a rotation sense.
//!
//! **The window** `ξ ∈ [0, 3/2]`, `η ∈ [0, 1]` holds the domain `{ξ ≥ 0, η ≥ 0, (ξ − ½)² + η² ≤ 1}`; a pixel outside
//! the disc is rejected by the chart, not masked here.
//!
//! The plan is unclear here; chose, at masses other than equal, the same plane at those masses, because the paper's
//! maps are at equal masses and the construction is defined at any.

use kernel::chart::FixedK;

/// The preset's masses, `k` and sense.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FixedKPreset {
    /// The masses, `Σ = 1`.
    pub m: [f64; 3],
    /// `k = T/|U|`.
    pub k: f64,
    /// Whether the rotation is clockwise.
    pub clockwise: bool,
}

impl FixedKPreset {
    /// Equal masses at `k`, counter-clockwise.
    pub fn equal(k: f64) -> Self {
        let t = 1.0 / 3.0;
        FixedKPreset {
            m: [t, t, t],
            k,
            clockwise: false,
        }
    }

    /// The chart over the window of the module's note.
    pub fn chart(&self) -> FixedK<f64> {
        FixedK {
            m: self.m,
            k: self.k,
            clockwise: self.clockwise,
            centre: [0.75, 0.5],
            half: [0.75, 0.5],
        }
    }

    /// The preset's statement: the sense, since the source does not print it.
    pub fn statement(&self) -> String {
        format!(
            "The rigid rotation at k = {} over D₁₁ ∪ D₁₂, {}: the source does not print the sense, and the opposite \
             sense is the same systems run backwards.",
            self.k,
            if self.clockwise {
                "clockwise (L_z < 0)"
            } else {
                "counter-clockwise (L_z > 0)"
            }
        )
    }
}
