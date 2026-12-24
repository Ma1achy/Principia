//! Where f32 runs out of starts: a quad whose neighbouring samples begin alike on every axis, so a finer quad would march
//! the same starts again.
//!
//! **The measure** is the share of neighbouring samples that narrow to one start, bit for bit, along each axis, over
//! [`LINES`] lines of samples of each. An axis has run out where that share is at least [`SHARE`]; a quad is at the floor
//! where both have. An axis the map is flat along has one start throughout and counts as run out, so a band goes on
//! refining along the axis it varies on, and a quad flat along both stops. Don't take one share over both axes: a band's
//! would be a half, and it would stop with starts left. Don't take the change of energy along the march for it either:
//! that is the integrator's rounding, not the start's.
//!
//! Only a quad small enough for a patch ([`is_deep`]) is ever at the floor: across one the map is all but linear, so its
//! equal neighbours are spread evenly and half of them leaves few starts to find. Don't measure a coarser quad: one that
//! holds the home view and the flat far field beside it has most neighbours alike too, all in the far field, and stopping
//! it would leave the home view coarse.
//!
//! It reads the starts of copy 0 alone, not the records: a record changes with the landing, and copies land in any order,
//! so a floor read from either would come and go under a scrub.

use std::cell::RefCell;
use std::collections::HashMap;

use super::linearise::{components, linearise};
use super::switchover::{is_deep, scale};
use crate::contract::sim_config::SimConfig;
use crate::field::{FieldError, Marcher};
use crate::quadtree::grid::Grid;
use crate::quadtree::resolve::nan_max;
use crate::quadtree::{Quad, QuadAddress};

/// The share of equal neighbours from which an axis has run out.
pub const SHARE: f64 = ledger::constants::F32_FLOOR_SHARE.number();

/// The lines of samples read along each axis, spread evenly over the quad.
const LINES: usize = ledger::constants::F32_FLOOR_LINES.number() as usize;

/// How many of an axis's neighbours begin alike, of how many: see [`alike`].
type Alike = [usize; 2];

/// The neighbours along `axis` of `marcher`'s `n × n` samples that begin alike, and all of them, over the axis's lines.
/// Neighbours of which either is no system are left out: a mask blanks samples alike, and that is not f32 running out.
/// Stops early, with what it has, where more than `most` have been told apart.
fn alike(marcher: &Marcher, n: usize, axis: usize, most: usize) -> Result<Alike, FieldError> {
    let [mut same, mut all] = [0, 0];
    for line in 0..LINES.min(n) {
        let across = (2 * line + 1) * n / (2 * LINES);
        let mut last = None;
        for along in 0..n {
            let i = if axis == 0 {
                across * n + along
            } else {
                along * n + across
            };
            let (ic, degenerate, _) = marcher.start(i, 0)?;
            let bits = degenerate.is_none().then(|| {
                let [a, b, c] = ic.r;
                let [d, e, f] = ic.p;
                (
                    ic.m.map(f32::to_bits),
                    [a, b, c, d, e, f].map(|v| v.map(f32::to_bits)),
                )
            });
            if let (Some(a), Some(b)) = (last, bits) {
                all += 1;
                same += usize::from(a == b);
            }
            last = bits;
            if all - same > most {
                return Ok([same, all]);
            }
        }
    }
    Ok([same, all])
}

/// The share of neighbours along `u` and along `v` that begin alike in the quad of `n × n` samples whose sim key is
/// `sim`; `None` along an axis with no two neighbours that both begin.
pub fn shares(sim: &SimConfig, n: usize) -> Result<[Option<f64>; 2], FieldError> {
    let marcher = Marcher::new(sim, [n, n], false)?;
    let mut out = [None; 2];
    for (axis, share) in out.iter_mut().enumerate() {
        let [same, all] = alike(&marcher, n, axis, usize::MAX)?;
        *share = (all > 0).then(|| same as f64 / all as f64);
    }
    Ok(out)
}

/// Whether the quad of `n × n` samples whose sim key is `sim` is a deep one that has run out of f32 starts along every
/// axis.
pub fn reached(sim: &SimConfig, n: usize) -> Result<bool, FieldError> {
    if !is_deep(sim) {
        return Ok(false);
    }
    let marcher = Marcher::new(sim, [n, n], false)?;
    // Told apart past this, the share is under [`SHARE`] whatever the rest are: most quads are far from the floor, and
    // half an axis's neighbours show it.
    let pairs = LINES.min(n) * n.saturating_sub(1);
    let most = ((1.0 - SHARE) * pairs as f64) as usize;
    for axis in 0..2 {
        let [same, all] = alike(&marcher, n, axis, most)?;
        if all == 0 || (same as f64) < SHARE * all as f64 {
            return Ok(false);
        }
    }
    Ok(true)
}

/// Whether the map is flat along both axes of the quad whose sim key is `sim`: at its slopes a move of a whole chart unit
/// would not change the f64 state. Its samples are then alike because the field is, not because f32 has run out.
///
/// Don't judge it by the f64 decodes being equal, or by the step between samples: both hold of any map zoomed in past
/// f64. A chart with no slope is not shown to be flat.
pub fn flat(sim: &SimConfig) -> bool {
    let Ok(l) = linearise(sim) else {
        return false;
    };
    let size = components(&l.centre.ic)
        .iter()
        .fold(0.0, |m, x| nan_max(m, x.abs()));
    let unit = scale(sim);
    (0..2).all(|k| {
        let half_ulp = 0.5 * f64::EPSILON * size * unit[k];
        l.slopes[k].iter().all(|s| s.abs() <= half_ulp)
    })
}

/// Which quads of an anchor's plane are at the floor, each measured once.
#[derive(Debug, Default)]
pub struct Floors {
    under: Option<(SimConfig, usize)>,
    quads: RefCell<HashMap<QuadAddress, bool>>,
    flat: RefCell<HashMap<QuadAddress, bool>>,
}

impl Floors {
    /// Starts afresh where the anchor or the quads' `n` samples a side differ from those measured under.
    pub fn under(&mut self, anchor: &SimConfig, n: usize) {
        if self
            .under
            .as_ref()
            .is_none_or(|(a, m)| *m != n || a != anchor)
        {
            *self = Self {
                under: Some((anchor.clone(), n)),
                ..Self::default()
            };
        }
    }

    /// Whether the quad at `address` is at the floor; one the field refuses is not, and its job reports why.
    pub fn at(&self, address: QuadAddress) -> bool {
        let Some((anchor, n)) = &self.under else {
            return false;
        };
        *self
            .quads
            .borrow_mut()
            .entry(address)
            .or_insert_with(|| reached(&Quad { address, n: *n }.sim(anchor), *n).unwrap_or(false))
    }

    /// Whether the quad at `address` is at the floor and the field there is not flat: f32 has run out of starts that differ.
    pub fn runs_out(&self, address: QuadAddress) -> bool {
        let Some((anchor, n)) = &self.under else {
            return false;
        };
        self.at(address)
            && !*self
                .flat
                .borrow_mut()
                .entry(address)
                .or_insert_with(|| flat(&Quad { address, n: *n }.sim(anchor)))
    }

    /// The level to cover `rect` at: `level`, or the coarsest under it whose cells there are all at the floor. A view
    /// under the floor is drawn from the quads that stopped: its own would march their starts again.
    pub fn level(&self, rect: [f64; 4], level: i32) -> i32 {
        let mut level = level;
        while level > -QuadAddress::deepest()
            && Grid::covering(rect, level - 1, usize::MAX)
                .cells()
                .into_iter()
                .all(|cell| self.at(cell))
        {
            level -= 1;
        }
        level
    }
}
