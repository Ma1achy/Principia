//! `state_map_never_a_gap`: panning or zooming into the extension past the chart's square never shows an uncovered
//! pixel. Two things can leave one on the real route, each measured here through the functions the side calls
//! (`level_for`, `level_within`, `Grid::covering`, `draw_list`), with no device:
//!
//! - the grid's cap: the grid holds at most `max_quads` cells, and a view that needs more would show the block around
//!   its centre and leave the rest blank;
//! - the coarse fill: a cell whose own quad is not held is drawn from its finest held ancestor, and a cell with none
//!   is blank until its quad arrives.
//!
//! Pass criteria, written before the run. Over a sweep of centres into the extension (the square, 7 squares out, `10⁴`
//! out), widths from `2⁻⁶` to `2²⁴` squares, three figure shapes and every quad resolution:
//! (cap) the grid at the level `follow` draws at holds the whole view, at every resolution (at the largest the cache's
//! byte budget allows 7 cells and the band's level can need 9); (fill) with the gesture's cover held (the level two
//! coarser over the view, as `follow` asks for it in motion), every cell of the grid has a draw. Controls: the band's
//! level with no regard to the cap fails the first; an empty cache fails the second.

use engine::contract::sim_config::{ChartId, Plane, SimConfig};
use engine::field::{Field, Outcome};
use engine::field_service::Body;
use engine::quadtree::cache::{QuadCache, QuadKey, Source};
use engine::quadtree::draw::draw_list;
use engine::quadtree::grid::Grid;
use engine::quadtree::motion::MotionSettings;
use engine::quadtree::{level_for, Quad, QuadAddress};

use super::support::{mock_app, rejects};
use crate::real::quadtree::{level_within, max_quads, quad_band, root_px};
use crate::real::{samples_held, QUAD_RESOLUTIONS};

const FIGURES: [[f64; 2]; 3] = [[1000.0, 1000.0], [1600.0, 900.0], [3840.0, 400.0]];
const CENTRES: [[f64; 2]; 4] = [[0.5, 0.5], [7.3, -4.1], [-1.25, 3.9], [1.0e4, -2.0e4]];
/// The binding limit of a default device (`wgpu`'s `max_storage_buffer_binding_size`), 128 MiB.
const BINDING: u64 = 134_217_728;
/// The quad cache's byte budget where the app does not set one.
const BUDGET: usize = engine::quadtree::cache::BUDGET;

/// An anchor on the latent chart whose second axis repeats with a period that is a whole number of cells from level 0.
fn anchor() -> SimConfig {
    let mut sim = mock_app().snapshot().sim.clone();
    assert_eq!(sim.chart.id, ChartId::Latent, "the latent chart");
    let e =
        |k: usize, c: f64| -> [f64; 8] { core::array::from_fn(|i| if i == k { c } else { 0.0 }) };
    sim.plane = Plane {
        z0: [0.0; 8],
        q1: e(0, 1.0),
        q2: e(1, core::f64::consts::PI),
    };
    sim
}

/// The views of the sweep: `(figure, rect)`.
fn views() -> Vec<([f64; 2], [f64; 4])> {
    let mut out = Vec::new();
    for figure in FIGURES {
        for centre in CENTRES {
            for k in -6..=24 {
                let w = 2f64.powi(k);
                let h = w * figure[1] / figure[0];
                out.push((
                    figure,
                    [
                        centre[0] - 0.5 * w,
                        centre[1] - 0.5 * h,
                        centre[0] + 0.5 * w,
                        centre[1] + 0.5 * h,
                    ],
                ));
            }
        }
    }
    out
}

/// The most cells any view of the sweep needs at the band's level, and the views whose capped grid does not hold the
/// view; `fit` draws a view too big for the grid at a coarser level, as `follow` does.
fn cap_gaps(fit: bool) -> (usize, usize) {
    let (mut most, mut short) = (0, 0);
    for n in QUAD_RESOLUTIONS {
        let max = max_quads(n, BUDGET, samples_held(BINDING));
        for figure in FIGURES {
            // The level follows the zoom with the band's hysteresis, as the side carries it from frame to frame.
            let mut previous = None;
            for (f, rect) in views().into_iter().filter(|(f, _)| *f == figure) {
                let level = level_for(root_px(rect, f), quad_band(f), previous);
                previous = Some(level);
                let needed = Grid::covering(rect, level, usize::MAX).len();
                most = most.max(needed);
                let level = if fit {
                    level_within(rect, level, max)
                } else {
                    level
                };
                let grid = Grid::covering(rect, level, max);
                let side = 2f64.powi(-level);
                let held = (0..2).all(|a| {
                    let lo = f64::from(grid.first[a]) * side;
                    let hi = lo + f64::from(grid.across[a]) * side;
                    lo <= rect[a] + 1e-9 * side && hi >= rect[a + 2] - 1e-9 * side
                });
                short += usize::from(!held);
            }
        }
    }
    (most, short)
}

fn body(n: usize) -> Body {
    Body::Outcomes {
        field: Field {
            size: [n; 2],
            outcomes: vec![Outcome::default(); n * n],
        },
        why: engine::field::FieldError::NoRecords,
    }
}

/// The cells of the sweep's grids that have no draw when the cache holds the cover (or, with `held` false, nothing):
/// `(cells, cells with no draw)`.
fn fill_gaps(held: bool) -> (usize, usize) {
    let (anchor, n) = (anchor(), 16);
    let offset = MotionSettings::default().cover_offset;
    let key_of = |address: QuadAddress| QuadKey::from(&anchor, &Quad { address, n }, Source::cpu());
    let (mut cells, mut bare) = (0, 0);
    let mut previous = None;
    for (figure, rect) in views() {
        let level = level_for(root_px(rect, figure), quad_band(figure), previous);
        previous = Some(level);
        let max = max_quads(n, BUDGET, samples_held(BINDING));
        let grid = Grid::covering(rect, level_within(rect, level, max), max);
        let mut cache = QuadCache::default();
        if held {
            for cell in Grid::covering(rect, level - offset, max).cells() {
                cache.insert(key_of(cell), body(n));
            }
        }
        let wanted = grid.cells();
        let draws = draw_list(&wanted, &cache, &key_of);
        cells += wanted.len();
        bare += wanted
            .iter()
            .filter(|c| !draws.iter().any(|d| d.cell == **c))
            .count();
    }
    (cells, bare)
}

#[test]
fn state_map_never_a_gap_the_grid_holds_the_view() {
    let (most, short) = cap_gaps(true);
    println!("the most cells a view of the sweep needs at the band's level: {most}");
    assert_eq!(short, 0, "{short} views are not held by the capped grid");
    rejects("a view drawn at the band's level whatever the cap", || {
        assert_eq!(cap_gaps(false).1, 0, "views past the cap")
    });
}

#[test]
fn state_map_never_a_gap_a_cell_is_drawn_from_the_cover() {
    let (cells, bare) = fill_gaps(true);
    println!("{bare} of {cells} cells have no draw with the cover held");
    assert_eq!(bare, 0, "{bare} of {cells} cells have no draw");
    rejects("an empty cache", || {
        assert_eq!(fill_gaps(false).1, 0, "cells with no draw")
    });
}
