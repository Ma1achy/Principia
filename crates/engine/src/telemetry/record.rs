//! What a frame's record is filled from: the substep histogram's bins, the packer's `d_min` counters, and the camera's
//! motion. The record itself is [`FrameRecord`], which the render crate holds.

use kernel::payload::DminCounters;

use crate::contract::profile::FrameRecord;

/// The bin of a pixel whose largest `N_sub`, a macro-step's substeps, was `n` under the cap `n_max`: `⌊16·n / n_max⌋`
/// for a count below the cap, and the last bin, which is its own, for a cap hit. Don't divide by an integer bin width
/// `⌊n_max/16⌋`: where `n_max` is no multiple of 16 the bins drift from the width they are drawn at.
pub fn substep_bin(n: u32, n_max: u32) -> usize {
    if n >= n_max {
        return 16;
    }
    // Below 16, since n < n_max.
    (16 * u64::from(n) / u64::from(n_max)) as usize
}

/// One frame's counts, gathered while it is computed and moved into its record at its end. The CPU's form: the packer
/// takes [`FrameCounts::dmin`] by reference from every worker, and the histogram takes one count a pixel.
#[derive(Debug)]
pub struct FrameCounts {
    dmin: DminCounters,
    substeps: [u32; 17],
    n_max: u32,
}

impl FrameCounts {
    /// The counts of a frame marched under the cap `n_max`, all zero.
    pub fn new(n_max: u32) -> Self {
        Self {
            dmin: DminCounters::new(),
            substeps: [0; 17],
            n_max,
        }
    }

    /// The pair the frame's `d_min` packs count into.
    pub fn dmin(&self) -> &DminCounters {
        &self.dmin
    }

    /// Counts one pixel, `n` its largest `N_sub` over the macro-steps it marched. Don't pass its `total_substeps`: the cap
    /// is a macro-step's, and a whole march's sum is past it for nearly every pixel.
    /// The plan is unclear here; chose the largest because it is what tells a pixel that hit the cap.
    pub fn pixel(&mut self, n: u32) {
        let bin = &mut self.substeps[substep_bin(n, self.n_max)];
        *bin = bin.saturating_add(1);
    }

    /// Writes the frame's counts into `record` and zeroes them for the next frame.
    pub fn take_into(&mut self, record: &mut FrameRecord) {
        (record.dmin_nan_unset, record.dmin_negative_floored) = self.dmin.read();
        record.substep_histogram = Some(self.substeps);
        self.dmin.reset();
        self.substeps = [0; 17];
    }
}

/// `camera_delta` between two views, `[u₀, v₀, u₁, v₁]` rectangles of one plane: the centre's move in widths of the
/// view before, plus the zoom in octaves. 0 exactly where the view did not move, and above 0 where it did.
/// The plan is unclear here; chose view widths plus octaves because both are free of the zoom's depth.
pub fn camera_delta(before: [f64; 4], now: [f64; 4]) -> f64 {
    if before == now {
        return 0.0;
    }
    let width = |r: [f64; 4]| (r[2] - r[0]).abs().max(f64::MIN_POSITIVE);
    let moved = |k: usize| ((now[k] + now[k + 2]) - (before[k] + before[k + 2])) / 2.0;
    let pan = libm::hypot(moved(0), moved(1)) / width(before);
    let zoom = libm::log2(width(now) / width(before)).abs();
    // A move below the arithmetic's resolution is still a move: the sign is what tells a moving frame from a still one.
    (pan + zoom).clamp(f64::MIN_POSITIVE, f64::MAX)
}
