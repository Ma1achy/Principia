//! When a view crosses into deep zoom, as two events: `DECODE_SWITCHOVER`, some quad in view takes its starts from an f64
//! patch ([`super::switchover`]), and `AT_F32_FLOOR`, some quad in view has run out of f32 starts and stops with its
//! texels larger than a pixel ([`super::floor`]).
//!
//! **Where.** Both are read of the quads the view is drawn from once it is at rest: the cells at [`View::finest`]. Don't
//! read the quads held: they arrive in any order and a zoom draws their parents meanwhile, so an event read from them
//! would blink. So a zoom that jumps past the place meets it on its first frame.
//!
//! **Once a crossing.** An event is raised at its place, and lasts until the view is a factor [`MARGIN`] back out of it, or
//! its quads are off the view by that much of its side. The quad count of a level steps as a pan crosses a seam, and the
//! budget's level with it, so while an event lasts the level is the one the best pan would give.
//!
//! **When.** A view is measured once, when it changes, and an unchanged one costs a comparison.

use super::floor::Floors;
use super::switchover::{is_deep, Patched};
use crate::contract::keys::placed;
use crate::contract::sim_config::SimConfig;
use crate::contract::snapshot::Precision;
use crate::quadtree::adaptive::Camera;
use crate::quadtree::grid::Grid;
use crate::quadtree::{pow2, Quad, QuadAddress};

/// How far back out a view goes before an event ends, as a factor of its size.
pub const MARGIN: f64 = ledger::constants::PRECISION_EVENT_MARGIN.number();

/// How far inside the view its outermost quads are read, as a share of its side.
const INSET: f64 = ledger::constants::PRECISION_EVENT_INSET.number();

/// What decides which quads a view is drawn from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    /// The view's rectangle of the anchor's plane, and the root's pixels.
    pub camera: Camera,
    /// The quads' samples a side.
    pub n: usize,
    /// The level the view is covered at before it is refined.
    pub cover: i32,
    /// The most quads a finer level may take; `None` where the view is not refined past its cover.
    pub cap: Option<usize>,
    /// `MAX_REL_DEPTH`.
    pub max_rel_depth: u32,
}

/// The finest level from `from` whose cells over `rect` are at most `cap`.
pub fn budget_level(rect: [f64; 4], from: i32, cap: usize) -> i32 {
    deepest_within(from, cap, |level| {
        Grid::covering(rect, level, usize::MAX).len()
    })
}

fn deepest_within(from: i32, cap: usize, cells: impl Fn(i32) -> usize) -> i32 {
    let mut level = from;
    while level < QuadAddress::deepest() && cells(level + 1) <= cap {
        level += 1;
    }
    level
}

impl View {
    /// The level of the quads the view is drawn from at rest: the first whose texels are no larger than a pixel, or where
    /// the budget or `MAX_REL_DEPTH` ends before it. Quads finer than a pixel, which a complex block may be given, are not
    /// counted.
    pub fn finest(&self) -> i32 {
        self.finest_by(|level| Grid::covering(self.camera.view, level, usize::MAX).len())
    }

    /// [`View::finest`] wherever the grid's seams lie.
    fn finest_panned(&self) -> i32 {
        let [x0, y0, x1, y1] = self.camera.view;
        self.finest_by(|level| {
            let across = |side: f64| (side * pow2(level)).ceil().max(1.0);
            (across(x1 - x0) * across(y1 - y0)) as usize
        })
    }

    fn finest_by(&self, cells: impl Fn(i32) -> usize) -> i32 {
        let Some(cap) = self.cap else {
            return self.cover;
        };
        let depth = i64::from(self.camera.level()) + i64::from(self.max_rel_depth);
        let depth = depth.min(i64::from(QuadAddress::deepest())) as i32;
        let mut level = deepest_within(self.cover, cap.max(cells(self.cover)), cells)
            .min(depth)
            .max(self.cover);
        while level > self.cover && self.camera.texel_px(level - 1, self.n) <= 1.0 {
            level -= 1;
        }
        level
    }

    /// The view a factor [`MARGIN`] further in, about its centre.
    fn further_in(&self) -> Self {
        let [x0, y0, x1, y1] = self.camera.view;
        let (x, y) = (0.5 * (x0 + x1), 0.5 * (y0 + y1));
        let [w, h] = [x1 - x0, y1 - y0].map(|side| 0.5 * side / MARGIN);
        Self {
            camera: Camera {
                view: [x - w, y - h, x + w, y + h],
                root_px: self.camera.root_px * MARGIN,
            },
            ..*self
        }
    }

    /// The cells at `level` that hold the points `at` along each side.
    fn cells<'a>(&self, level: i32, at: &'a [f64]) -> impl Iterator<Item = QuadAddress> + 'a {
        let [x0, y0, x1, y1] = self.camera.view;
        let cell = move |lo: f64, hi: f64, t: f64| {
            // Saturates past `i32`, as the grid clamps.
            ((lo + t * (hi - lo)) * pow2(level)).floor() as i32
        };
        at.iter().flat_map(move |&s| {
            at.iter().map(move |&t| QuadAddress {
                level,
                i: cell(x0, x1, s),
                j: cell(y0, y1, t),
            })
        })
    }

    /// Which events hold where the view is drawn at `finest`, read at the points `at` along each side.
    fn holds(&self, anchor: &SimConfig, floors: &Floors, finest: i32, at: &[f64]) -> Precision {
        let stops = if self.camera.texel_px(finest, self.n) > 1.0 {
            finest
        } else {
            finest - 1
        };
        Precision {
            decode_switchover: self.cells(finest, at).any(|address| {
                let sim = Quad { address, n: self.n }.sim(anchor);
                is_deep(&sim) && Patched::of(&sim).is_ok()
            }),
            at_f32_floor: self
                .cells(stops, at)
                .any(|address| floors.runs_out(address)),
        }
    }
}

/// The events as they stand for the view last followed.
#[derive(Debug, Default)]
pub struct Events {
    seen: Option<(SimConfig, View)>,
    now: Precision,
    measured: u64,
}

impl Events {
    /// Follows `view` of `anchor`'s plane, whose `floors` are measured under the same `n`; the events where one began or
    /// ended.
    pub fn follow(&mut self, anchor: &SimConfig, view: View, floors: &Floors) -> Option<Precision> {
        let last = self.seen.as_ref();
        if last.is_some_and(|(a, v)| *v == view && a == anchor) {
            return None;
        }
        self.measured += 1;
        // The view's corners, edges and middle: a region that reaches into it across a straight edge holds a corner.
        let [a, b, c] = [INSET, 0.5, 1.0 - INSET];
        let mut next = view.holds(anchor, floors, view.finest(), &[a, b, c]);
        // A margin is about the place a view crossed: another plane or chart has its own.
        let same_plane = last.is_some_and(|(a, _)| placed(a, anchor).is_some());
        let lasts = |was: bool, is: bool| same_plane && was && !is;
        if lasts(self.now.decode_switchover, next.decode_switchover)
            || lasts(self.now.at_f32_floor, next.at_f32_floor)
        {
            let past = MARGIN - 1.0;
            let near = view.further_in();
            // The level of the nearer view, the points about the view itself.
            let still = View {
                camera: Camera {
                    root_px: near.camera.root_px,
                    ..view.camera
                },
                ..view
            }
            .holds(
                anchor,
                floors,
                near.finest_panned(),
                &[-past, a, b, c, 1.0 + past],
            );
            next.decode_switchover |= self.now.decode_switchover && still.decode_switchover;
            next.at_f32_floor |= self.now.at_f32_floor && still.at_f32_floor;
        }
        self.seen = Some((anchor.clone(), view));
        self.settle(next)
    }

    /// No quads are drawn, so no event holds; the events where one ended.
    pub fn clear(&mut self) -> Option<Precision> {
        self.seen = None;
        self.settle(Precision::default())
    }

    fn settle(&mut self, next: Precision) -> Option<Precision> {
        if next == self.now {
            return None;
        }
        self.now = next.clone();
        Some(next)
    }

    /// How many views have been measured.
    pub fn measured(&self) -> u64 {
        self.measured
    }
}
