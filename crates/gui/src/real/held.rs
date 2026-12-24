//! The checkerboard's picture (`engine::checkerboard`): which texels of a picture the colour pass shades afresh, which
//! it keeps at the colour it last gave them, and which it shades a landing behind.
//!
//! A picture at landing `k` drawn from checkered bodies has texels whose records stand at `k − 1` (the off phase,
//! [`engine::quadtree::grid::behind_from`]). Such a texel shows its colour of `k − 1`: kept from the picture before
//! where that picture showed this very texel, from the same quad, at `k − 1`; otherwise shaded from its own record under
//! the read side's values of `k − 1`. Never from its record under `k`'s: `horizon_steps` is the landing's own tick. A
//! texel is never made from its neighbours.

use engine::contract::stain::view::FrameInputs;
use engine::quadtree::grid::Grid;
use engine::quadtree::QuadAddress;
use engine::render::pipeline_cache::{HOLD_BEHIND, HOLD_FRESH, HOLD_KEPT};

/// The hold a picture is drawn under ([`classes`]).
#[derive(Clone, Debug, PartialEq)]
pub struct PictureHold {
    /// The serial of the picture whose colours the kept texels keep: a canvas that did not shade that one last shades
    /// them a landing behind instead.
    pub after: u64,
    /// Each texel's class, one plane, row by row from the bottom: every copy of a texel stands at one landing.
    pub classes: Vec<u8>,
    /// The read side's values the texels a landing behind are shaded under.
    pub behind: FrameInputs,
    /// The serial of the last whole picture, where it is of the same cells: what a line drawn through the samples reads
    /// until this one is whole. Across two landings' values a contour would follow the checker.
    pub whole: Option<u64>,
}

/// A picture as it was presented, for the next to keep its colours.
#[derive(Clone, Debug, PartialEq)]
pub struct Presented {
    /// Its serial, counted by the side.
    pub serial: u64,
    /// The anchor count, grid, texels across a quad and planes it was drawn under: another of any is another layer.
    pub anchors: u64,
    pub grid: Grid,
    pub n: usize,
    pub planes: u32,
    /// The landing it stands at, `None` the horizon's.
    pub landing: Option<u32>,
    /// Each cell's quad and the part of it drawn there; `None` a blank cell.
    pub cells: Vec<Option<(QuadAddress, [f64; 4])>>,
    /// The landing each texel's colour stands at, one plane; `None` a blank texel's.
    pub shown: Vec<Option<u32>>,
}

impl Presented {
    /// The most landings a texel's colour stands behind the picture's: 0 for a whole picture, 1 for a checkered one.
    pub fn lag(&self) -> u32 {
        let Some(k) = self.landing else { return 0 };
        self.shown
            .iter()
            .flatten()
            .map(|&t| k.saturating_sub(t))
            .max()
            .unwrap_or(0)
    }

    /// Whether `other` is drawn into the same layer texel for texel: the same anchor, grid, quads and planes.
    fn same_layer(&self, other: &Presented) -> bool {
        self.anchors == other.anchors
            && self.grid == other.grid
            && self.n == other.n
            && self.planes == other.planes
            && self.cells.len() == other.cells.len()
    }
}

/// The classes of `now`'s texels (its `shown` not yet filled), `behind` saying which stand a landing behind, against
/// `before`, the picture presented last; and the landing each texel's colour then stands at. `keep` false, a control's,
/// never keeps a colour.
pub fn classes(
    before: Option<&Presented>,
    now: &Presented,
    behind: &[bool],
    keep: bool,
) -> (Vec<u8>, Vec<Option<u32>>) {
    let n = now.n;
    let width = now.grid.across[0] as usize * n;
    // `now.shown` is filled from this: compare `before`'s against the texels classed, not against `now`'s.
    let same = before.filter(|b| b.same_layer(now) && b.shown.len() == behind.len() && keep);
    let mut classes = vec![HOLD_FRESH as u8; behind.len()];
    let mut shown = vec![None; behind.len()];
    for (t, &late) in behind.iter().enumerate() {
        let cell = (t / width / n) * now.grid.across[0] as usize + (t % width) / n;
        let Some(drawn) = now.cells.get(cell).copied().flatten() else {
            continue;
        };
        let at = now.landing.map(|k| if late { k - 1 } else { k });
        shown[t] = at;
        if !late {
            continue;
        }
        let kept = same.is_some_and(|b| b.cells[cell] == Some(drawn) && b.shown[t] == at);
        classes[t] = if kept { HOLD_KEPT } else { HOLD_BEHIND } as u8;
    }
    (classes, shown)
}

/// `classes` with every kept texel shaded a landing behind instead: for a layer that no longer holds their colours.
pub fn unkept(classes: &[u8]) -> Vec<u8> {
    classes
        .iter()
        .map(|&c| {
            if u32::from(c) == HOLD_KEPT {
                HOLD_BEHIND as u8
            } else {
                c
            }
        })
        .collect()
}
