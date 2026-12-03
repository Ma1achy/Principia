//! The quad-local `ctx.chart.z` lane: past the deep-zoom switchover the absolute f32 `z` collapses (adjacent samples'
//! `z` differ by less than an f32 step of `z`), so a quad carries its centre's `z₀` from the CPU's f64 evaluation as two
//! f32 words a component, high and low, and each pixel an f32 offset `J_z·δ`, `δ` its chart point's offset from the
//! quad's centre. The offsets are small numbers, so f32 keeps their resolution at any depth. The absolute lane is
//! unchanged.
//!
//! Don't sum `z₀ + J_z·δ` into one f32: that is the absolute lane again, and collapses the samples it was made to
//! separate.

/// One quad's `z` lane: `z₀` as `hi + lo` (`hi` the f32 nearest `z₀`, `lo` the f32 nearest the rest) and the two slope
/// columns `∂z/∂u`, `∂z/∂v` at the centre.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct QuadZ {
    pub hi: [f32; 8],
    pub lo: [f32; 8],
    pub slope: [[f32; 8]; 2],
}

impl QuadZ {
    /// The lane of a quad whose centre has `z0` and slopes `slope`, both from the CPU's f64.
    pub fn new(z0: [f64; 8], slope: [[f64; 8]; 2]) -> QuadZ {
        let hi = z0.map(|z| z as f32);
        QuadZ {
            hi,
            lo: std::array::from_fn(|k| (z0[k] - f64::from(hi[k])) as f32),
            slope: slope.map(|c| c.map(|s| s as f32)),
        }
    }

    /// The per-pixel offset `J_z·δ` for the chart-point offset `delta` from the centre, in f32.
    pub fn offset(&self, delta: [f32; 2]) -> [f32; 8] {
        std::array::from_fn(|k| self.slope[0][k] * delta[0] + self.slope[1][k] * delta[1])
    }

    /// `z₀` in f64, reassembled from its two words.
    pub fn centre(&self) -> [f64; 8] {
        std::array::from_fn(|k| f64::from(self.hi[k]) + f64::from(self.lo[k]))
    }
}
