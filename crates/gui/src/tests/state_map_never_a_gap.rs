//! `state_map_never_a_gap`: panning or zooming into the extension past the chart's square never shows an uncovered
//! pixel. Two things can leave one on the real route, each measured here with no device:
//!
//! - the grid's cap: the grid holds at most `max_tiles` cells, and a view that needs more would show the block around
//!   its centre and leave the rest blank. Measured through `level_within` and `Grid::covering`, and by driving
//!   `RealSide` itself;
//! - the coarse fill: a cell whose own tile is not held is drawn from its finest held ancestor, and a cell with none
//!   is blank until its tile arrives. Measured through `draw_list`.
//!
//! Pass criteria, written before the run. Over a sweep of centres into the extension (the square, 7 squares out, `10⁴`
//! out), widths from `2⁻⁶` to `2²⁴` squares, three figure shapes and every tile resolution:
//! (cap) the grid at the level `level_within` fits holds the whole view, at every resolution (at the largest the
//! cache's byte budget allows 7 cells and the band's level can need 9); the grid `RealSide` wants after `show_span`
//! holds the view rect too; (fit floor) with `max` in 1 to 3 and a view straddling both axes, no level fits, and
//! `level_within` returns the band's level; (fill) with the gesture's cover held (the fitted level less
//! `cover_offset`, as `follow` asks for it in motion), every cell of the grid has a draw, at every resolution.
//! Controls: the band's level with no regard to the cap fails the first two; a `RealSide` that draws at the screen's
//! level without the fit fails the third; the walk with no floor fails the fourth; an empty cache fails the last.

use engine::contract::sim_config::{ChartId, Plane, SimConfig};
use engine::field::{Field, Outcome};
use engine::field_service::Body;
use engine::tile::cache::{Source, TileCache, TileKey};
use engine::tile::draw::draw_list;
use engine::tile::grid::Grid;
use engine::tile::motion::MotionSettings;
use engine::tile::{level_for, QuadAddress, Tile};

use super::support::{mock_app, rejects};
use crate::layout::Placement;
use crate::real::tile::{level_within, max_tiles, root_px, tile_band};
use crate::real::{samples_held, start, TILE_RESOLUTIONS};
use crate::side::{EngineSide, FigureView, RealSide};

const FIGURES: [[f64; 2]; 3] = [[1000.0, 1000.0], [1600.0, 900.0], [3840.0, 400.0]];
const CENTRES: [[f64; 2]; 4] = [[0.5, 0.5], [7.3, -4.1], [-1.25, 3.9], [1.0e4, -2.0e4]];
/// The binding limit of a default device (`wgpu`'s `max_storage_buffer_binding_size`), 128 MiB.
const BINDING: u64 = 134_217_728;
/// The tile cache's byte budget where the app does not set one.
const BUDGET: usize = engine::tile::cache::BUDGET;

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

/// Whether `grid` covers the whole of `rect`.
fn holds(grid: &Grid, rect: [f64; 4]) -> bool {
    let side = 2f64.powi(-grid.level);
    (0..2).all(|a| {
        let lo = f64::from(grid.first[a]) * side;
        let hi = lo + f64::from(grid.across[a]) * side;
        lo <= rect[a] + 1e-9 * side && hi >= rect[a + 2] - 1e-9 * side
    })
}

/// The most cells any view of the sweep needs at the band's level, and the views whose capped grid does not hold the
/// view; `fit` draws a view too big for the grid at a coarser level, as `follow` does.
fn cap_gaps(fit: bool) -> (usize, usize) {
    let (mut most, mut short) = (0, 0);
    for n in TILE_RESOLUTIONS {
        let max = max_tiles(n, BUDGET, samples_held(BINDING));
        for figure in FIGURES {
            // The level follows the zoom with the band's hysteresis, as the side carries it from frame to frame.
            let mut previous = None;
            for (f, rect) in views().into_iter().filter(|(f, _)| *f == figure) {
                let level = level_for(root_px(rect, f), tile_band(f), previous);
                previous = Some(level);
                let needed = Grid::covering(rect, level, usize::MAX).len();
                most = most.max(needed);
                let level = if fit {
                    level_within(rect, level, max)
                } else {
                    level
                };
                let grid = Grid::covering(rect, level, max);
                let held = holds(&grid, rect);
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

/// The cells of the sweep's grids that have no draw when the cache holds the cover (or, with `held` false, nothing),
/// over every tile resolution: `(cells, cells with no draw)`. The cover is `cover_offset` levels coarser than the level
/// the grid is drawn at, as `follow` holds it.
fn fill_gaps(held: bool) -> (usize, usize) {
    let anchor = anchor();
    let offset = MotionSettings::default().cover_offset;
    let (mut cells, mut bare) = (0, 0);
    for n in TILE_RESOLUTIONS {
        let key_of =
            |address: QuadAddress| TileKey::from(&anchor, &Tile { address, n }, Source::Real);
        let max = max_tiles(n, BUDGET, samples_held(BINDING));
        let mut previous = None;
        for (figure, rect) in views() {
            let level = level_for(root_px(rect, figure), tile_band(figure), previous);
            previous = Some(level);
            let fitted = level_within(rect, level, max);
            let grid = Grid::covering(rect, fitted, max);
            let mut cache = TileCache::default();
            if held {
                for cell in Grid::covering(rect, fitted - offset, max).cells() {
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
    }
    (cells, bare)
}

/// The views of the sweep whose grid, as `RealSide` wants it after `show_span`, does not hold the view's rect:
/// `(views, views not held)`. With `unfitted` the side draws at the
/// screen's level whatever the cap.
fn side_gaps(unfitted: bool) -> (usize, usize) {
    let (sim, render) = start();
    let (mut count, mut short) = (0, 0);
    for n in TILE_RESOLUTIONS {
        for figure in FIGURES {
            let mut side = RealSide::new(sim.clone(), render.clone());
            if unfitted {
                side.without_level_fit();
            }
            side.set_tile_resolution(n);
            let px = figure.map(|x| x as u32);
            side.figure_view(FigureView {
                size: px,
                placement: Placement {
                    centre: [0.0, 0.0],
                    half: [1.0, 1.0],
                },
                clip: [0, 0, px[0], px[1]],
                background: [0, 0, 0],
            });
            for (_, rect) in views().into_iter().filter(|(f, _)| *f == figure) {
                side.show_span(rect);
                let (grid, covered) = side.wanted_grid().expect("the side wants a grid");
                assert_eq!(covered, rect, "the side covers the span it was shown");
                count += 1;
                short += usize::from(!holds(&grid, rect));
            }
        }
    }
    (count, short)
}

/// The walk `level_within` had before it had a floor.
fn level_within_unfloored(rect: [f64; 4], level: i32, max: usize) -> i32 {
    let deepest = QuadAddress::deepest();
    let mut level = level;
    while level > -deepest && Grid::covering(rect, level, usize::MAX).len() > max {
        level -= 1;
    }
    level
}

/// Views straddling the origin on both axes, at a few levels and sizes, with a `max` under the 2x2 cells they need.
fn check_floor(within: &dyn Fn([f64; 4], i32, usize) -> i32) {
    for rect in [
        [-0.3, -0.2, 0.4, 0.5],
        [-5.0, -3.0, 6.0, 2.0],
        [-0.001, -0.001, 0.001, 0.001],
    ] {
        for level in [-3, 0, 4] {
            for max in 1..=3 {
                assert_eq!(
                    within(rect, level, max),
                    level,
                    "floor: {rect:?} at level {level} with max {max} fits no level"
                );
            }
        }
    }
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

#[test]
fn state_map_never_a_gap_the_side_wants_a_grid_that_holds_the_view() {
    let (views, short) = side_gaps(false);
    println!("{views} views, {short} not held");
    assert_eq!(short, 0, "{short} views are not held by the side's grid");
    rejects(
        "a side that draws at the screen's level with no fit",
        || assert_eq!(side_gaps(true).1, 0, "views past the cap"),
    );
}

#[test]
fn state_map_never_a_gap_no_level_fits_a_cap_under_four() {
    check_floor(&level_within);
    rejects("a walk with no floor", || {
        check_floor(&level_within_unfloored)
    });
}
