//! The two blends the traces are tested and measured on, each from its start chart to the shape sphere's exponential
//! map, and the placement settings read there.

use engine::contract::sim_config::Plane;
use engine::path::blend::{Blend, ChartLeaves, LatentLeaves};
use engine::path::{BlendPath, View};
use kernel::chart::lock_solve::{Damping, Spec};
use kernel::chart::{InvariantLE, Latent, ShapeSphere};
use kernel::encode::place::{Reading, Settings};
use kernel::generated::links::{Defaults, LinkParams};
use validation::first_slice::{Preset, GRIDS};

use crate::path_shim::sim_of;

/// The lock's tolerance at f64.
pub const TOLERANCE: f64 = 128.0 * f64::EPSILON;
/// The step of a blend's difference slopes.
pub const STEP: f64 = 1e-6;
const SIDE: usize = 64;

pub fn settings() -> Settings {
    Settings {
        solve: Spec::new(
            200,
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

/// A blend with the resolver of its leaves and its end charts.
pub struct Frame<L, A, B> {
    pub name: &'static str,
    pub zero: Blend,
    pub leaves: L,
    pub ends: (A, B),
}

pub fn plane_of(chart: &Latent<f32>) -> Plane {
    Plane {
        z0: chart.z0.map(f64::from),
        q1: chart.q1.map(f64::from),
        q2: chart.q2.map(f64::from),
    }
}

pub type Leaf1 = (
    LatentLeaves<Defaults>,
    ChartLeaves<ShapeSphere<f32>, Defaults>,
);

/// The latent chart to the exponential-map sphere.
pub fn pair1() -> Frame<Leaf1, Latent<f64>, ShapeSphere<f32>> {
    let latent = <Latent<f32> as Preset>::quad(GRIDS[0], [SIDE, SIDE]);
    let sphere = <ShapeSphere<f32> as Preset>::quad(GRIDS[0], [SIDE, SIDE]);
    let plane = plane_of(&latent.chart);
    let mut sim = sim_of(&plane);
    sim.chart.window = sphere.window;
    let to = View::kernel(&sphere.chart, sim).expect("a registry chart");
    let zero =
        Blend::new(View::latent(sim_of(&plane)), to, BlendPath::BlockLine, 0.0).expect("a blend");
    Frame {
        name: "latent to shape sphere",
        zero,
        leaves: (
            LatentLeaves::new(),
            ChartLeaves::new(sphere.chart).expect("a registry chart"),
        ),
        ends: (
            Latent {
                z0: plane.z0,
                q1: plane.q1,
                q2: plane.q2,
            },
            sphere.chart,
        ),
    }
}

pub type Leaf2 = (
    ChartLeaves<InvariantLE<f32>, Defaults>,
    ChartLeaves<ShapeSphere<f32>, Defaults>,
);

/// The `(L_z, E)` chart to the exponential-map sphere.
pub fn pair2() -> Frame<Leaf2, InvariantLE<f32>, ShapeSphere<f32>> {
    let invariant = <InvariantLE<f32> as Preset>::quad(GRIDS[0], [SIDE, SIDE]);
    let sphere = <ShapeSphere<f32> as Preset>::quad(GRIDS[0], [SIDE, SIDE]);
    let plane = plane_of(&<Latent<f32> as Preset>::quad(GRIDS[0], [SIDE, SIDE]).chart);
    let mut from = sim_of(&plane);
    from.chart.window = invariant.window;
    let mut to = sim_of(&plane);
    to.chart.window = sphere.window;
    let a = View::kernel(&invariant.chart, from).expect("a registry chart");
    let b = View::kernel(&sphere.chart, to).expect("a registry chart");
    let zero = Blend::new(a, b, BlendPath::BlockLine, 0.0).expect("a blend");
    Frame {
        name: "(L_z, E) to shape sphere",
        zero,
        leaves: (
            ChartLeaves::new(invariant.chart).expect("a registry chart"),
            ChartLeaves::new(sphere.chart).expect("a registry chart"),
        ),
        ends: (invariant.chart, sphere.chart),
    }
}
