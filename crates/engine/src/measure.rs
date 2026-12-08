//! Measure: the box-counting dimension of the outcome boundaries in a region of the slice.
//!
//! **The count.** The region is a square of `base × base` cells at level 0, each cell one simulation at its centre;
//! level `l` has `base·2^l` cells a side. A cell is a *boundary cell* when its outcome class differs from a
//! 4-neighbour's inside the region. `N(l)` is the number of boundary cells at level `l`, `ε(l) = 1/(base·2^l)` the
//! cell's side as a fraction of the region's, and the dimension is the slope of `ln N` against `ln (1/ε)`
//! ([`Fit`]), the least-squares line over the levels with its standard error.
//!
//! **Refined where needed.** Level 0 is sampled whole; level `l + 1` is sampled only in the children of level `l`'s
//! boundary cells and of their 8 neighbours, so the cost follows the boundary, not the area. A neighbour never
//! sampled takes its nearest sampled ancestor's class ([`BoxCounter`]'s lookup). Don't sample every level whole: the
//! finest level of a region with a short boundary then costs `4^levels` simulations for a few boundary cells. Don't
//! refine the boundary cells alone either: a fractal boundary has features inside cells that read as one class, and
//! refining only the cells that disagree loses them level by level, a carpet's dimension coming out 0.2 low.
//!
//! **What it cannot see.** A feature smaller than a level-0 cell and wholly inside one class at every sampled centre
//! is missed, and the finer levels never look there; `base` is the resolution of that guarantee.
//!
//! **The uncertainty** is the larger of the scatter about the line and the slope's movement when an end point is
//! dropped ([`fit`]), and is unknown, and reported so, below [`min_points`] points. It is a statement about the range
//! being scaling, not about the boundary's true dimension.

use std::collections::BTreeMap;

use crate::field::{FieldError, Outcome};
use render::colour::outcome::{shown, Shown};

pub mod region;

pub use region::Region;

#[cfg(test)]
mod tests;

/// An outcome's class: the palette class its colour is drawn from, or [`NO_CLASS`] for a sample the palette does not
/// draw (a decode failure).
pub type Class = u8;

/// The class of a sample the outcome palette draws as the background.
pub fn no_class() -> Class {
    Class::MAX
}

/// `outcome`'s class: what two samples must share not to be a disagreeing pair (the default classifier).
pub fn class_of(outcome: Outcome) -> Class {
    match shown(outcome.state, outcome.detail, false) {
        Shown::Swatch(k) => Class::try_from(k).unwrap_or(no_class()),
        Shown::Forbidden | Shown::DecodeFailed => no_class(),
    }
}

/// What the count is run at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settings {
    /// The cells across the region at level 0.
    pub base: u32,
    /// The levels below level 0: the finest is `base·2^levels` cells across.
    pub levels: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            base: 32,
            levels: 4,
        }
    }
}

impl Settings {
    /// The most levels a count takes, so that a cell index is a `u32`.
    pub fn max_levels() -> u32 {
        12
    }

    /// The settings as asked, held to what the count supports: at least 4 cells across, at least 2 levels (three
    /// points to fit), the finest at most `2^30` cells across.
    pub fn clamped(self) -> Self {
        let base = self.base.clamp(4, 1 << 12);
        let room = (30 - base.ilog2()).min(Self::max_levels());
        Self {
            base,
            levels: self.levels.clamp(2, room.max(2)),
        }
    }
}

/// What classifies the cells of a level.
pub trait Sampler {
    /// The classes of `cells`, `(x, y)` with `y` up, of level `level`, whose cells span the region `base·2^level`
    /// across; in order. A sampler may compute them in parallel.
    fn classes(&mut self, level: u32, cells: &[(u32, u32)]) -> Result<Vec<Class>, FieldError>;
}

/// One level's count.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Point {
    /// The level.
    pub level: u32,
    /// The cells across the region at this level.
    pub cells: u64,
    /// The boundary cells.
    pub boxes: u64,
}

/// The least-squares line `ln N = D·ln(1/ε) + c` over the levels that have a boundary.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fit {
    /// The slope: the box-counting dimension of the boundary in this region.
    pub dimension: f64,
    /// The slope's uncertainty ([`fit`]); `None` below [`min_points`] points.
    pub error: Option<f64>,
    /// The line's intercept `c`.
    pub intercept: f64,
    /// The coefficient of determination of the points on the line.
    pub r_squared: f64,
}

/// A finished count.
#[derive(Clone, Debug, PartialEq)]
pub struct Measured {
    /// The count at each level reached, level 0 first.
    pub points: Vec<Point>,
    /// The simulations marched.
    pub samples: u64,
    /// The fit; `None` where fewer than two levels have a boundary cell: no boundary, or one seen at one scale only.
    pub fit: Option<Fit>,
}

/// The fewest levels with a boundary for the fit to report an uncertainty. Measured on the carpet and on a real
/// region: with three or four points the scatter about the line is no bound on the dimension's error (a carpet fitted
/// at 3 points read 1.849 ± 0.009 against 1.893), and with five the stability of the slope under dropping an end is.
pub fn min_points() -> usize {
    5
}

/// Student's `t` for a one-sigma (68 %) interval at `dof` degrees of freedom, so that the scatter's error covers as
/// often as its name says at the few points a fit has.
fn t_one_sigma(dof: usize) -> f64 {
    match dof {
        0..=2 => f64::INFINITY,
        3 => 1.195,
        4 => 1.142,
        5 => 1.106,
        6 => 1.082,
        _ => 1.06,
    }
}

/// The least-squares line through `xy`: slope, intercept, the sum of squared residuals and of squares about the mean.
fn line(xy: &[(f64, f64)]) -> (f64, f64, f64, f64, f64) {
    let m = xy.len() as f64;
    let (mx, my) = (
        xy.iter().map(|p| p.0).sum::<f64>() / m,
        xy.iter().map(|p| p.1).sum::<f64>() / m,
    );
    let sxx: f64 = xy.iter().map(|p| (p.0 - mx) * (p.0 - mx)).sum();
    let sxy: f64 = xy.iter().map(|p| (p.0 - mx) * (p.1 - my)).sum();
    let syy: f64 = xy.iter().map(|p| (p.1 - my) * (p.1 - my)).sum();
    let slope = sxy / sxx;
    let intercept = my - slope * mx;
    let rss: f64 = xy
        .iter()
        .map(|p| {
            let r = p.1 - (intercept + slope * p.0);
            r * r
        })
        .sum();
    (slope, intercept, rss, sxx, syy)
}

/// The least-squares fit of `ln boxes` on `ln cells` over the points with a boundary, `None` with fewer than two.
///
/// The uncertainty is the larger of the scatter's standard error (with Student's `t`) and how far the slope moves when
/// the coarsest or the finest point is dropped: a boundary whose slope still drifts from scale to scale is not in a
/// scaling range, and the scatter alone cannot say so (a real region's three-point fit read 1.673 ± 0.010, and its
/// five-point fit read 1.735). Below [`min_points`] points there is none.
pub fn fit(points: &[Point]) -> Option<Fit> {
    let xy: Vec<(f64, f64)> = points
        .iter()
        .filter(|p| p.boxes > 0)
        .map(|p| (libm::log(p.cells as f64), libm::log(p.boxes as f64)))
        .collect();
    let m = xy.len();
    if m < 2 {
        return None;
    }
    let (slope, intercept, rss, sxx, syy) = line(&xy);
    let error = (m >= min_points()).then(|| {
        let scatter = libm::sqrt(rss / (m - 2) as f64 / sxx) * t_one_sigma(m - 2);
        let without_coarsest = line(&xy[1..]).0;
        let without_finest = line(&xy[..m - 1]).0;
        scatter
            .max((slope - without_coarsest).abs())
            .max((slope - without_finest).abs())
    });
    let r_squared = if syy > 0.0 { 1.0 - rss / syy } else { 1.0 };
    Some(Fit {
        dimension: slope,
        error,
        intercept,
        r_squared,
    })
}

/// A count in progress, advanced a batch at a time by [`BoxCounter::step`]: the same on a worker pool and on a page
/// with no threads, which only differ in how big a batch they afford.
pub struct BoxCounter {
    settings: Settings,
    level: u32,
    /// The classes sampled, by level.
    grids: Vec<BTreeMap<(u32, u32), Class>>,
    /// The cells of the current level still to sample.
    pending: Vec<(u32, u32)>,
    points: Vec<Point>,
    samples: u64,
    done: Option<Measured>,
}

impl BoxCounter {
    /// A count at `settings` (held to [`Settings::clamped`]), nothing sampled.
    pub fn new(settings: Settings) -> Self {
        let settings = settings.clamped();
        let n = settings.base;
        Self {
            settings,
            level: 0,
            grids: vec![BTreeMap::new()],
            pending: (0..n).flat_map(|y| (0..n).map(move |x| (x, y))).collect(),
            points: Vec::new(),
            samples: 0,
            done: None,
        }
    }

    /// The settings it counts at.
    pub fn settings(&self) -> Settings {
        self.settings
    }

    /// The simulations marched so far.
    pub fn samples(&self) -> u64 {
        self.samples
    }

    /// The level being sampled.
    pub fn level(&self) -> u32 {
        self.level
    }

    /// The counts of the levels finished so far.
    pub fn points(&self) -> &[Point] {
        &self.points
    }

    /// The result, once finished.
    pub fn finished(&self) -> Option<&Measured> {
        self.done.as_ref()
    }

    /// The class of cell `(x, y)` of `level`: its own sample, else its nearest sampled ancestor's.
    fn class(&self, mut level: u32, mut x: u32, mut y: u32) -> Class {
        loop {
            if let Some(c) = self.grids[level as usize].get(&(x, y)) {
                return *c;
            }
            level -= 1;
            x /= 2;
            y /= 2;
        }
    }

    /// Samples up to `batch` of the current level's pending cells (at least one), and closes the level when none are
    /// left: its boundary cells are counted and their children become the next level's. Returns the result once
    /// finished, then on every call.
    pub fn step(
        &mut self,
        sampler: &mut dyn Sampler,
        batch: usize,
    ) -> Result<Option<&Measured>, FieldError> {
        if self.done.is_some() {
            return Ok(self.done.as_ref());
        }
        let take = batch.max(1).min(self.pending.len());
        let cells: Vec<(u32, u32)> = self.pending.drain(self.pending.len() - take..).collect();
        let classes = sampler.classes(self.level, &cells)?;
        if classes.len() != cells.len() {
            return Err(FieldError::Shape(format!(
                "a sampler answered {} classes for {} cells",
                classes.len(),
                cells.len()
            )));
        }
        self.samples += cells.len() as u64;
        for (cell, class) in cells.into_iter().zip(classes) {
            self.grids[self.level as usize].insert(cell, class);
        }
        if self.pending.is_empty() {
            self.close_level();
        }
        Ok(self.done.as_ref())
    }

    /// The boundary cells of the current level, in the grid's order.
    fn boundary(&self) -> Vec<(u32, u32)> {
        let side = u64::from(self.settings.base) << self.level;
        self.grids[self.level as usize]
            .iter()
            .filter(|(&(x, y), &class)| {
                let at = |dx: i64, dy: i64| {
                    let (nx, ny) = (i64::from(x) + dx, i64::from(y) + dy);
                    (0..side as i64).contains(&nx) && (0..side as i64).contains(&ny)
                };
                [(1, 0), (-1, 0), (0, 1), (0, -1)]
                    .into_iter()
                    .any(|(dx, dy)| {
                        at(dx, dy)
                            && self.class(
                                self.level,
                                (i64::from(x) + dx) as u32,
                                (i64::from(y) + dy) as u32,
                            ) != class
                    })
            })
            .map(|(&cell, _)| cell)
            .collect()
    }

    fn close_level(&mut self) {
        let boundary = self.boundary();
        self.points.push(Point {
            level: self.level,
            cells: u64::from(self.settings.base) << self.level,
            boxes: boundary.len() as u64,
        });
        if boundary.is_empty() || self.level == self.settings.levels {
            self.done = Some(Measured {
                points: self.points.clone(),
                samples: self.samples,
                fit: fit(&self.points),
            });
            return;
        }
        self.level += 1;
        self.grids.push(BTreeMap::new());
        let side = i64::from(self.settings.base) << (self.level - 1);
        let mut wanted = std::collections::BTreeSet::new();
        for (x, y) in boundary {
            for dy in -1..=1i64 {
                for dx in -1..=1i64 {
                    let (nx, ny) = (i64::from(x) + dx, i64::from(y) + dy);
                    if (0..side).contains(&nx) && (0..side).contains(&ny) {
                        wanted.insert((nx as u32, ny as u32));
                    }
                }
            }
        }
        self.pending = wanted
            .into_iter()
            .flat_map(|(x, y)| (0..4).map(move |k| (2 * x + k % 2, 2 * y + k / 2)))
            .collect();
    }

    /// The sampled cells that disagree with a neighbour at the finest level reached, as points of the region's unit
    /// square `[0, 1]²` (`y` up): where the boundary is, for the figure to mark.
    pub fn boundary_points(&self) -> Vec<[f64; 2]> {
        let cells = (u64::from(self.settings.base) << self.level) as f64;
        self.boundary()
            .into_iter()
            .map(|(x, y)| [(f64::from(x) + 0.5) / cells, (f64::from(y) + 0.5) / cells])
            .collect()
    }
}
