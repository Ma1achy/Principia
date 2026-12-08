//! Measure's dimension. Pass criteria, written before the runs:
//!
//! - A straight boundary, horizontal and slanted, has dimension 1 within 0.05 (`LINE_TOL`) at the default settings,
//!   its standard error reported (`Some`, finite). Control: the same count judged against 1.5.
//! - A smooth curve (a disc's edge) has dimension 1 within 0.05. Control: judged against 1.5.
//! - The Sierpiński carpet's hole edges, the known fractal, has dimension ln 8 / ln 3 ≈ 1.8928 within 0.10
//!   (`FRACTAL_TOL`) at the default settings, and within 0.02 of the whole grid's at the same levels, its standard
//!   error reported. Control: judged against the dimension
//!   of a line.
//! - A region of one class has no fit (`None`) and stops after level 0; a boundary seen at one level only has none.
//!   Control: a fit asked of a single point returning a slope.
//! - The refinement samples where the boundary is: a straight boundary's count marches under a tenth of the finest
//!   level's cells (`REFINED_SHARE`), and its dimension equals the whole grid's at the same finest level within 0.02.
//!   Control: a count that samples every cell fails the share.
//! - The uncertainty is supported: at the default settings (five points) the carpet's and the disc's `|D - known|`
//!   is at most twice the reported error; below `min_points()` points there is none (three, four); a slope that
//!   drifts from scale to scale (the real region's counts 611, 1926, 6211, 21265, 75265 at 32..512 cells, whose
//!   three-point fit read 1.673 and five-point 1.735) reports at least 0.03, the movement it showed. Controls: the
//!   carpet judged against a dimension 0.1 off; a five-point fit that reports no more than the scatter's error.
//! - The real engine: level `l`'s class of every cell of a 16-cell region equals the `engine::field` class of the same
//!   window at `16·2^l` samples across, for `l = 0, 1`, serial and on the pool alike. Control: the neighbouring cell.

use super::*;
use crate::contract::sim_config::{Horizon, SimConfig, Window};
use crate::field::{Cpu, FieldBackend};
use crate::first_slice::Quad;
use kernel::chart::Latent;

const LINE_TOL: f64 = 0.05;
const FRACTAL_TOL: f64 = 0.10;
const REFINED_SHARE: f64 = 0.1;

/// A fixture: the class at a point of the region's unit square.
struct Fixture<F: Fn(f64, f64) -> Class> {
    base: u32,
    at: F,
    asked: u64,
}

impl<F: Fn(f64, f64) -> Class> Sampler for Fixture<F> {
    fn classes(&mut self, level: u32, cells: &[(u32, u32)]) -> Result<Vec<Class>, FieldError> {
        let n = f64::from(self.base << level);
        self.asked += cells.len() as u64;
        Ok(cells
            .iter()
            .map(|&(x, y)| (self.at)((f64::from(x) + 0.5) / n, (f64::from(y) + 0.5) / n))
            .collect())
    }
}

fn run(settings: Settings, at: impl Fn(f64, f64) -> Class) -> (Measured, u64) {
    let mut sampler = Fixture {
        base: settings.clamped().base,
        at,
        asked: 0,
    };
    let mut counter = BoxCounter::new(settings);
    loop {
        if let Some(done) = counter
            .step(&mut sampler, 4096)
            .expect("a fixture never fails")
        {
            return (done.clone(), sampler.asked);
        }
    }
}

fn check_dimension(measured: &Measured, want: f64, tol: f64, what: &str) {
    let fit = measured.fit.as_ref().expect("a boundary has a fit");
    let error = fit.error.expect("the fit's error is reported");
    assert!(error.is_finite() && error >= 0.0, "{what}: error {error}");
    assert!(
        (fit.dimension - want).abs() <= tol,
        "{what}: the dimension {} is not {want} within {tol} (± {error})",
        fit.dimension
    );
}

fn horizontal(_: f64, v: f64) -> Class {
    Class::from(v > 0.5137)
}
fn slanted(u: f64, v: f64) -> Class {
    Class::from(v > 0.21 + 0.43 * u)
}
fn disc(u: f64, v: f64) -> Class {
    Class::from((u - 0.5).powi(2) + (v - 0.5).powi(2) < 0.3 * 0.3)
}

/// Whether the point's ternary digits ever both read 1: a hole of the carpet, to depth 8.
fn carpet(u: f64, v: f64) -> Class {
    let (mut x, mut y) = ((u * 6561.0) as u32, (v * 6561.0) as u32);
    for _ in 0..8 {
        if x % 3 == 1 && y % 3 == 1 {
            return 1;
        }
        (x, y) = (x / 3, y / 3);
    }
    0
}

#[test]
fn a_straight_boundary_has_dimension_one() {
    for (name, f) in [
        ("horizontal", horizontal as fn(f64, f64) -> Class),
        ("slanted", slanted),
        ("disc", disc),
    ] {
        let (measured, _) = run(Settings::default(), f);
        check_dimension(&measured, 1.0, LINE_TOL, name);
    }
}

validation::negative_control!(
    a_straight_boundary_has_dimension_one,
    "a line judged against 1.5 fails",
    expected = "is not 1.5",
    check_dimension(
        &run(Settings::default(), slanted).0,
        1.5,
        LINE_TOL,
        "slanted"
    )
);

#[test]
fn the_carpet_has_its_known_dimension() {
    let (measured, _) = run(Settings::default(), carpet);
    check_dimension(
        &measured,
        libm::log(8.0) / libm::log(3.0),
        FRACTAL_TOL,
        "carpet",
    );
}

validation::negative_control!(
    the_carpet_has_its_known_dimension,
    "a carpet judged against the dimension of a line fails",
    expected = "is not 1",
    check_dimension(
        &run(Settings::default(), carpet).0,
        1.0,
        FRACTAL_TOL,
        "carpet"
    )
);

fn check_no_fit(points: &[Point]) {
    assert!(fit(points).is_none(), "a fit of {points:?} was returned");
}

#[test]
fn no_boundary_has_no_fit() {
    let (measured, asked) = run(Settings::default(), |_, _| 3);
    assert!(measured.fit.is_none() && measured.points.len() == 1);
    assert_eq!(asked, 32 * 32, "a uniform region samples level 0 only");
    let one = Point {
        level: 0,
        cells: 32,
        boxes: 31,
    };
    check_no_fit(&[one]);
    check_no_fit(&[
        one,
        Point {
            level: 1,
            cells: 64,
            boxes: 0,
        },
    ]);
}

validation::negative_control!(
    no_boundary_has_no_fit,
    "two levels with a boundary do have a fit",
    expected = "was returned",
    check_no_fit(&[
        Point {
            level: 0,
            cells: 32,
            boxes: 31,
        },
        Point {
            level: 1,
            cells: 64,
            boxes: 63,
        },
    ])
);

fn check_refined(samples: u64, settings: Settings) {
    let finest = f64::from(settings.base << settings.levels).powi(2);
    assert!(
        (samples as f64) < REFINED_SHARE * finest,
        "{samples} samples is not under {REFINED_SHARE} of the finest level's {finest}"
    );
}

/// Every cell of every level sampled: the count the refinement must agree with.
fn whole_grid(settings: Settings, at: impl Fn(f64, f64) -> Class) -> Vec<Point> {
    (0..=settings.levels)
        .map(|level| {
            let side = i64::from(settings.base << level);
            let class = |x: i64, y: i64| {
                at(
                    (x as f64 + 0.5) / side as f64,
                    (y as f64 + 0.5) / side as f64,
                )
            };
            let mut boxes = 0;
            for y in 0..side {
                for x in 0..side {
                    let c = class(x, y);
                    let edge = [(1, 0), (-1, 0), (0, 1), (0, -1)].iter().any(|&(dx, dy)| {
                        let (nx, ny) = (x + dx, y + dy);
                        (0..side).contains(&nx) && (0..side).contains(&ny) && class(nx, ny) != c
                    });
                    boxes += u64::from(edge);
                }
            }
            Point {
                level,
                cells: side as u64,
                boxes,
            }
        })
        .collect()
}

fn check_agrees(refined: &Measured, whole: &[Point], tol: f64) {
    let (a, b) = (
        refined.fit.expect("fit").dimension,
        fit(whole).expect("fit").dimension,
    );
    assert!(
        (a - b).abs() <= tol,
        "refined {a} is not the whole grid's {b} within {tol}"
    );
}

#[test]
fn refinement_follows_the_boundary() {
    let settings = Settings::default();
    let (measured, asked) = run(settings, slanted);
    check_refined(asked, settings);
    check_agrees(&measured, &whole_grid(settings, slanted), 0.02);
}

validation::negative_control!(
    refinement_follows_the_boundary,
    "a count that samples every cell fails the share",
    expected = "is not under",
    {
        let settings = Settings::default();
        check_refined(u64::from(settings.base << settings.levels).pow(2), settings)
    }
);

#[test]
fn refinement_keeps_a_fractals_fine_structure() {
    let settings = Settings::default();
    let (measured, _) = run(settings, carpet);
    check_agrees(&measured, &whole_grid(settings, carpet), 0.02);
}

validation::negative_control!(
    refinement_keeps_a_fractals_fine_structure,
    "a count that loses the fine structure is not the whole grid's",
    expected = "is not the whole grid's",
    {
        // The boundary cells alone, no neighbours refined: the points the first measurement at the carpet gave.
        let settings = Settings::default();
        let lost: Vec<Point> = [824u64, 2592, 8084, 25852, 86736]
            .iter()
            .enumerate()
            .map(|(level, &boxes)| Point {
                level: level as u32,
                cells: u64::from(settings.base << level),
                boxes,
            })
            .collect();
        let measured = Measured {
            fit: fit(&lost),
            points: lost,
            samples: 0,
        };
        check_agrees(&measured, &whole_grid(settings, carpet), 0.02)
    }
);

fn check_supported(measured: &Measured, want: f64, what: &str) {
    let fit = measured.fit.expect("a fit");
    let error = fit.error.expect("an error at five points");
    assert!(
        (fit.dimension - want).abs() <= 2.0 * error,
        "{what}: {} is not within twice the error {error} of {want}",
        fit.dimension
    );
}

#[test]
fn the_reported_uncertainty_covers_the_fixtures() {
    let known = libm::log(8.0) / libm::log(3.0);
    check_supported(&run(Settings::default(), carpet).0, known, "carpet");
    check_supported(&run(Settings::default(), disc).0, 1.0, "disc");
}

validation::negative_control!(
    the_reported_uncertainty_covers_the_fixtures,
    "a carpet judged against a dimension 0.1 off is outside twice its error",
    expected = "is not within twice the error",
    check_supported(
        &run(Settings::default(), carpet).0,
        libm::log(8.0) / libm::log(3.0) + 0.1,
        "carpet"
    )
);

fn drifting() -> Vec<Point> {
    [611u64, 1926, 6211, 21265, 75265]
        .iter()
        .enumerate()
        .map(|(level, &boxes)| Point {
            level: level as u32,
            cells: 32 << level,
            boxes,
        })
        .collect()
}

fn check_drift_reported(points: &[Point], error_of: &dyn Fn(&[Point]) -> Option<f64>) {
    let error = error_of(points).expect("an error at five points");
    assert!(error >= 0.03, "the error {error} is below the drift 0.03");
}

#[test]
fn a_drifting_slope_is_not_reported_as_tight() {
    check_drift_reported(&drifting(), &|p| fit(p).and_then(|f| f.error));
    // Fewer than five points: no uncertainty at all, however tight the scatter.
    for k in [3, 4] {
        assert!(
            fit(&drifting()[..k]).expect("fit").error.is_none(),
            "{k} points"
        );
    }
}

validation::negative_control!(
    a_drifting_slope_is_not_reported_as_tight,
    "the scatter's error alone is below the drift",
    expected = "is below the drift",
    check_drift_reported(&drifting(), &|p| {
        // The ordinary least-squares standard error with no stability term.
        let xy: Vec<(f64, f64)> = p
            .iter()
            .map(|p| (libm::log(p.cells as f64), libm::log(p.boxes as f64)))
            .collect();
        let m = xy.len() as f64;
        let (mx, my) = (
            xy.iter().map(|q| q.0).sum::<f64>() / m,
            xy.iter().map(|q| q.1).sum::<f64>() / m,
        );
        let sxx: f64 = xy.iter().map(|q| (q.0 - mx).powi(2)).sum();
        let slope = xy.iter().map(|q| (q.0 - mx) * (q.1 - my)).sum::<f64>() / sxx;
        let rss: f64 = xy
            .iter()
            .map(|q| (q.1 - my - slope * (q.0 - mx)).powi(2))
            .sum();
        Some(libm::sqrt(rss / (m - 2.0) / sxx))
    })
);

// ---- The real engine. ----------------------------------------------------------------------------------------------

fn real_sim() -> SimConfig {
    let e = |k: usize| core::array::from_fn(|i| if i == k { 1.0f32 } else { 0.0 });
    let quad = Quad {
        chart: Latent {
            z0: [0.0; 8],
            q1: e(0),
            q2: e(1),
        },
        window: Window::SQUARE,
        size: [1, 1],
    };
    SimConfig {
        horizon: Horizon { t: 2.0 },
        ..quad.sim_key()
    }
}

fn check_region_matches_field(offset: usize, parallel: bool) {
    let rect = [0.2, 0.3, 0.45, 0.55];
    let mut region = Region::new(&real_sim(), rect, 16, parallel);
    for level in [0u32, 1] {
        let n = 16usize << level;
        let field = Cpu.field(region.sim(), [n, n]).expect("the field");
        let cells: Vec<(u32, u32)> = (0..n as u32)
            .flat_map(|y| (0..n as u32).map(move |x| (x, y)))
            .collect();
        let got = region.classes(level, &cells).expect("the region");
        for (i, class) in got.iter().enumerate() {
            let want = class_of(field.outcomes[(i + offset) % (n * n)]);
            assert_eq!(
                *class, want,
                "level {level} cell {i} differs from the field's"
            );
        }
    }
}

#[test]
fn a_region_is_the_engines_field_at_each_level() {
    check_region_matches_field(0, false);
    check_region_matches_field(0, true);
}

validation::negative_control!(
    a_region_is_the_engines_field_at_each_level,
    "the neighbouring cell's class is not the cell's",
    expected = "differs from the field's",
    check_region_matches_field(1, false)
);
