//! The sampler of a real region: the CPU march of the sim key's chart over the region's window, at the resolution of
//! each level, so level `l`'s cell `(x, y)` is the sample `(x, y)` of the `engine::field` of that window at
//! `base·2^l` samples across, bit for bit ([`Region::classes`]).

use std::collections::BTreeMap;

use super::{class_of, Class, Sampler};
use crate::contract::sim_config::{SimConfig, Window};
use crate::field::{FieldError, Marcher};

/// A region of the slice plane to measure, and what marches it.
pub struct Region {
    sim: SimConfig,
    base: u32,
    /// The march of each level asked for, set up once.
    marchers: BTreeMap<u32, Marcher>,
    /// Whether a batch runs on the engine's worker pool: native; the page has no worker threads.
    parallel: bool,
}

impl Region {
    /// The region `rect = [u₀, v₀, u₁, v₁]` of `anchor`'s plane, in the plane's own coordinates, at `base` cells
    /// across at level 0. `anchor` is the sim key the tile it is read from was computed under: everything of it but
    /// the chart's window stays.
    pub fn new(anchor: &SimConfig, rect: [f64; 4], base: u32, parallel: bool) -> Self {
        let mut sim = anchor.clone();
        sim.chart.window = Window {
            centre: [(rect[0] + rect[2]) / 2.0, (rect[1] + rect[3]) / 2.0],
            half: [(rect[2] - rect[0]) / 2.0, (rect[3] - rect[1]) / 2.0],
        };
        Self {
            sim,
            base,
            marchers: BTreeMap::new(),
            parallel,
        }
    }

    /// The sim key the region is computed under: the anchor's with the region as the chart's window.
    pub fn sim(&self) -> &SimConfig {
        &self.sim
    }
}

impl Sampler for Region {
    fn classes(&mut self, level: u32, cells: &[(u32, u32)]) -> Result<Vec<Class>, FieldError> {
        let n = (self.base as usize) << level;
        if let std::collections::btree_map::Entry::Vacant(slot) = self.marchers.entry(level) {
            slot.insert(Marcher::new(&self.sim, [n, n], false)?);
        }
        let marcher = &self.marchers[&level];
        let one = |&(x, y): &(u32, u32)| {
            marcher
                .sample(y as usize * n + x as usize)
                .map(|(outcome, _)| class_of(outcome))
        };
        if self.parallel {
            let pool = crate::pool::shared().map_err(|e| FieldError::Pool(e.0))?;
            pool.map(cells.len(), |j| one(&cells[j]))
        } else {
            cells.iter().map(one).collect()
        }
    }
}
