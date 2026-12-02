//! Placement (`kernel::encode::place`, design `principia_chart_composition.md` § 10.6): `place` of each pixel's own
//! decoded state returns that pixel, on each chart of the first slice (the latent chart, the shape sphere's exponential
//! map, the `(L_z, E)` chart), by both routes.
//!
//! The plan is unclear here; chose to run the blend pairs of `place_routes` in the engine (`engine/tests/place_routes.rs`,
//! same name) because the blend chart is the engine's, and the kernel cannot reach it.
//!
//! **Criteria, written before the first run** (a 64 × 64 grid of pixel centres per chart, `s = 0` and `1` of a blend
//! being the engine's):
//!
//! 1. *Coverage, so the gate cannot pass empty.* At least 90 % of the 4096 pixels of each chart carry a state (the rest
//!    are blank: a decode that is not finite or is tagged). Tested and blank counts are reported.
//! 2. *Gate, on the image, the nearest-point route from a hint one pixel away and from the window's centre.* Every
//!    pixel is `Placed` with `residual ≤ 128·ε` (the lock's tolerance in the block metric, `lock_tolerance`), and its
//!    point lies within 1/1000 of a pixel spacing of the pixel; or, where the decode maps another point to the same
//!    state (a saturated edge), the point's own decode is within the tolerance of the state (a *twin*, counted, and at
//!    most 1 % of the tested pixels).
//! 3. *Gate, the encode route, where the chart has an inverse.* The answer is `encode_into_within_params`'s coordinates
//!    bit for bit (the one projection), `Placed`, residual `≤ 128·ε`, and within 1/1000 of a spacing of the pixel, or a
//!    twin as above.
//! 4. *Controls.* The nearest-point route with `max_iterations = 0` (the seed returned unrefined) fails 2's residual
//!    check; an answer one pixel off fails 2's position check; an encode answer one ulp off fails 3's bit test.
//!
//! Reported, never asserted: the worst residual, the worst position error in spacings, the share by status.

use kernel::chart::lock_solve::{Damping, Spec};
use kernel::chart::{Chart, InvariantLE, Latent, ShapeSphere};
use kernel::decode::Ic;
use kernel::encode::by_kind::{encode_into_within_params, Coord};
use kernel::encode::place::{
    blocks, place, ChartMap, Leaving, Nearest, Reading, Route, Settings, Status,
};
use kernel::generated::links::{Defaults, LinkParams};
use validation::first_slice::{Preset, GRIDS};
use validation::negative_control;

/// The lock's tolerance in the block metric: `lock_tolerance·ε` at f64 (the register's 128).
const TOLERANCE: f64 = 128.0 * f64::EPSILON;

/// Samples across and up.
const SIDE: usize = 64;

/// A position this far from the pixel, in spacings, is the pixel.
const POSITION: f64 = 1e-3;

/// The twins' share of the tested pixels, at most.
const TWINS: f64 = 0.01;

fn settings(max_iterations: u32) -> Settings {
    Settings {
        solve: Spec::new(
            max_iterations,
            32.0 * f64::EPSILON,
            1e-10,
            1e-12,
            Damping {
                initial: 1e-3,
                increase: 10.0,
                decrease: 0.1,
                ceiling: 1e12,
            },
        ),
        tolerance: TOLERANCE,
        distinct: 1e-6,
        reading: Reading::Signed,
        params: LinkParams::DEFAULT,
        curve_tolerance: 0.0,
    }
}

/// How the checks are broken, for the controls.
#[derive(Clone, Copy, PartialEq)]
enum Fault {
    None,
    /// The nearest-point route returns its seed unrefined.
    Unrefined,
    /// The answer is one pixel off.
    OnePixelOff,
    /// The encode answer is one ulp off.
    OneUlpOff,
}

#[derive(Default, Debug)]
struct Tally {
    tested: usize,
    blank: usize,
    twins: usize,
    worst_residual: f64,
    worst_position: f64,
    statuses: [usize; 3],
}

impl Tally {
    fn report(&self, name: &str, route: &str) {
        println!(
            "place_routes {name} [{route}]: tested {}, blank {}, twins {}, worst residual {:.3e} ({:.1} eps), worst position {:.3e} spacings, placed/left/ill {:?}",
            self.tested,
            self.blank,
            self.twins,
            self.worst_residual,
            self.worst_residual / f64::EPSILON,
            self.worst_position,
            self.statuses
        );
    }
}

/// The pixel `(i, j)`'s chart point and its decoded state; `None` where it carries none.
fn pixel<C: Chart>(chart: &C, at: [f64; 2]) -> Option<Ic<f64>>
where
    f64: From<C::Param>,
{
    let d = chart.decode::<Defaults, f64>(at[0], at[1]);
    let finite = blocks(&d.ic).iter().all(|c| c.is_finite());
    (d.degenerate.is_none() && finite).then_some(d.ic)
}

fn check<C>(name: &str, chart: &C, window: impl Fn(f64, f64) -> [f64; 2], fault: Fault)
where
    C: Chart + Leaving,
    f64: From<C::Param>,
    kernel::dual::Dual: From<C::Param>,
{
    let spacing = {
        let a = window(0.0, 0.0);
        let b = window(1.0, 1.0);
        (b[0] - a[0]).abs().max((b[1] - a[1]).abs()) / SIDE as f64
    };
    let map = ChartMap::<Defaults, C>::new(chart);
    let nearest_chart = Nearest(map);
    let [mut near, mut enc] = [Tally::default(), Tally::default()];
    let spec = settings(if fault == Fault::Unrefined { 0 } else { 200 });
    let centre = window(0.5, 0.5);
    for j in 0..SIDE {
        for i in 0..SIDE {
            let (s, t) = (
                (i as f64 + 0.5) / SIDE as f64,
                (j as f64 + 0.5) / SIDE as f64,
            );
            let at = window(s, t);
            let Some(ic) = pixel(chart, at) else {
                near.blank += 1;
                enc.blank += 1;
                continue;
            };
            let target = blocks(&ic);
            let twin = |p: [f64; 2]| {
                pixel(chart, p).is_some_and(|d| {
                    let b = blocks(&d);
                    let d2: f64 = (0..9).map(|k| (b[k] - target[k]).powi(2)).sum();
                    d2.sqrt() <= TOLERANCE
                })
            };
            let judge =
                |tally: &mut Tally, point: [f64; 2], residual: f64, status: Status, off_by: f64| {
                    tally.tested += 1;
                    tally.statuses[match status {
                        Status::Placed => 0,
                        Status::Left => 1,
                        Status::IllConditioned => 2,
                    }] += 1;
                    tally.worst_residual = tally.worst_residual.max(residual);
                    let moved = [point[0] + off_by * spacing, point[1]];
                    let position =
                        ((moved[0] - at[0]).powi(2) + (moved[1] - at[1]).powi(2)).sqrt() / spacing;
                    if position > POSITION && twin(moved) {
                        tally.twins += 1;
                    } else {
                        tally.worst_position = tally.worst_position.max(position);
                    }
                    assert!(
                    residual <= TOLERANCE,
                    "the residual {residual:e} exceeds the lock's tolerance at pixel ({i}, {j})"
                );
                };
            let off_by = if fault == Fault::OnePixelOff {
                1.0
            } else {
                0.0
            };
            // The nearest-point route, from the hint one pixel away and the window's centre.
            let seeds = [[at[0] + spacing, at[1] + spacing], centre];
            let n = place::<Defaults, _, 2>(&nearest_chart, &ic, &seeds, &spec);
            assert_eq!(n.route, Route::Nearest);
            judge(&mut near, n.point, n.residual, n.status, off_by);
            // The encode route, where the chart's route is it.
            let e = place::<Defaults, _, 2>(chart, &ic, &seeds, &spec);
            assert_eq!(e.route, Route::Encode);
            let coded = encode_into_within_params::<Defaults, f64, C, _>(
                chart,
                &ic,
                |_, _| 0.0,
                0.0,
                0.0,
                &LinkParams::DEFAULT,
            )
            .coords;
            let Coord::At(u) = coded[0] else {
                panic!("the encode places the pixel's own state")
            };
            let Coord::At(v) = coded[1] else {
                panic!("the encode places the pixel's own state")
            };
            let u = if fault == Fault::OneUlpOff {
                f64::from_bits(u.to_bits() + 1)
            } else {
                u
            };
            assert!(
                e.point[0].to_bits() == u.to_bits() && e.point[1].to_bits() == v.to_bits(),
                "the encode route is not the one projection bit for bit at pixel ({i}, {j})"
            );
            judge(&mut enc, e.point, e.residual, e.status, off_by);
        }
    }
    near.report(name, "nearest");
    enc.report(name, "encode");
    for (route, t) in [("nearest", &near), ("encode", &enc)] {
        let total = t.tested + t.blank;
        assert!(
            t.tested * 10 >= total * 9,
            "{name} [{route}]: only {} of {total} pixels carry a state",
            t.tested
        );
        assert!(
            t.worst_position <= POSITION,
            "{name} [{route}]: the answer is {:.3} spacings from its pixel, one pixel off",
            t.worst_position
        );
        assert!(
            (t.twins as f64) <= TWINS * t.tested as f64,
            "{name} [{route}]: {} twins of {} tested exceed the share allowed",
            t.twins,
            t.tested
        );
    }
}

fn run(fault: Fault) {
    let latent = <Latent<f32> as Preset>::quad(GRIDS[0], [SIDE, SIDE]);
    check(
        "latent chart",
        &latent.chart,
        |s, t| latent.window.at(s, t),
        fault,
    );
    let sphere = <ShapeSphere<f32> as Preset>::quad(GRIDS[0], [SIDE, SIDE]);
    check(
        "shape sphere, exponential map",
        &sphere.chart,
        |s, t| sphere.window.at(s, t),
        fault,
    );
    let invariant = <InvariantLE<f32> as Preset>::quad(GRIDS[0], [SIDE, SIDE]);
    check(
        "(L_z, E)",
        &invariant.chart,
        |s, t| invariant.window.at(s, t),
        fault,
    );
}

#[test]
fn place_routes() {
    run(Fault::None);
}

negative_control!(
    place_routes,
    "a nearest-point route that returns its seed unrefined must fail the residual check",
    expected = "exceeds the lock's tolerance",
    run(Fault::Unrefined)
);

#[test]
fn place_routes_answer_one_pixel_off() {
    run(Fault::None);
}

negative_control!(
    place_routes_answer_one_pixel_off,
    "an answer one pixel off must fail the position check",
    expected = "one pixel off",
    run(Fault::OnePixelOff)
);

#[test]
fn place_routes_encode_is_the_projection() {
    run(Fault::None);
}

negative_control!(
    place_routes_encode_is_the_projection,
    "an encode answer one ulp off must fail the bit test",
    expected = "is not the one projection bit for bit",
    run(Fault::OneUlpOff)
);
