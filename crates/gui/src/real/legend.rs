//! The real figure's legend: the pixels each sample of the field is drawn on, counted as the draw maps them, for
//! `engine::contract::legend::drawn` to share out.
//!
//! The draw places the field's `[0, 1]²` at a placement in the viewport and reads, nearest, the sample whose cell holds
//! each pixel's centre; a pixel off `[0, 1]²` draws the canvas background. Columns and rows map independently, so a
//! sample's weight is its column's pixel count times its row's.
//!
//! An area statistic counts each system once: a sample of a cell that is an image of another quad (a repeat across a
//! period or a pole) is drawn but weighs nothing ([`Systems`]).

use crate::layout::Placement;
use crate::real::quadtree::pixel_to_view;

/// How many samples a legend bar is drawn from: the panel blends between them.
pub const BAR_SAMPLES: usize = 32;

/// The figure the legend counts: the viewport's size in pixels, and the pixels the draw is clipped to, `[x₀, y₀, x₁,
/// y₁)`, rows from the top.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Counted {
    pub viewport: [u32; 2],
    pub clip: [u32; 4],
}

/// Which cells of the picture's grid are their own systems: `across` columns and rows of cells, `own` row by row from
/// the bottom left, false for a cell that is an image of another quad.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Systems {
    pub across: [u32; 2],
    pub own: Vec<bool>,
}

/// How many pixels of `counted` the draw at `placement` takes from each sample of a `size` field, row by row from the
/// bottom left; every sample 1 where there is no figure yet. A sample of a cell `systems` marks a repeat weighs 0.
pub fn weights(
    size: [usize; 2],
    placement: Placement,
    counted: Option<Counted>,
    systems: Option<&Systems>,
) -> Vec<u64> {
    let mut weights = drawn_on(size, placement, counted);
    let [w, h] = size;
    if let Some(Systems { across, own }) = systems {
        let [cx, cy] = across.map(|a| a as usize);
        // A field of whole cells only: the picture assembled from the grid is `across · N` samples each way.
        if cx > 0 && cy > 0 && w % cx == 0 && h % cy == 0 && own.len() == cx * cy {
            let (nx, ny) = (w / cx, h / cy);
            for (i, weight) in weights.iter_mut().enumerate() {
                let (x, y) = (i % w, i / w);
                if !own[(y / ny) * cx + x / nx] {
                    *weight = 0;
                }
            }
        }
    }
    weights
}

/// [`weights`] before the repeats are taken out: the pixels each sample is drawn on.
fn drawn_on(size: [usize; 2], placement: Placement, counted: Option<Counted>) -> Vec<u64> {
    let [columns, rows] = pixels_across(size, placement, counted);
    rows.iter()
        .flat_map(|&r| columns.iter().map(move |&c| r * c))
        .collect()
}

/// The pixels each column and each row of a `size` field is drawn on; 1 each where there is no figure yet.
pub fn pixels_across(
    size: [usize; 2],
    placement: Placement,
    counted: Option<Counted>,
) -> [Vec<u64>; 2] {
    let [w, h] = size;
    let Some(Counted { viewport, clip }) = counted else {
        return [vec![1; w], vec![1; h]];
    };
    let vp = viewport.map(f64::from);
    // The cell holding a pixel centre at `at` along axis `k`, of `n` cells.
    let cell = |k: usize, at: f64, n: usize| {
        let mut pixel = [0.0; 2];
        pixel[k] = at;
        let v = pixel_to_view(pixel, vp, placement)[k];
        (0.0..1.0)
            .contains(&v)
            .then(|| ((v * n as f64) as usize).min(n - 1))
    };
    let mut columns = vec![0u64; w];
    for x in clip[0]..clip[2] {
        if let Some(i) = cell(0, f64::from(x) + 0.5, w) {
            columns[i] += 1;
        }
    }
    let mut rows = vec![0u64; h];
    for y in clip[1]..clip[3] {
        if let Some(j) = cell(1, f64::from(y) + 0.5, h) {
            rows[j] += 1;
        }
    }
    [columns, rows]
}
