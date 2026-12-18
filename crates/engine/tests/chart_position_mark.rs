//! The hovered system's mark on the state map's legend block (state map SM9): the source's CPU twin
//! (`engine::contract::stain::chart_position::mark`, through `place`, the twin of the fragment's
//! `chart_position_place`) puts a system where it is now on the target chart.
//!
//! **The criterion**, written before the first run. At `t = 0` every system is where it started (SM12's identity), so on
//! the latent view of the `z_α × z_β` plane each of a 20 × 20 grid of samples, its decode narrowed to f32 as the field
//! marches it, is marked at its own point on the target chart: the view's window in the target's units,
//! `c + h·(2u − 1)` across and `1 − (c + h·(2v − 1))` down, within 1e-3 of the block's side on each axis (the f32 encode
//! and projection), white wherever that point is inside the block, and at least 100 of the samples are. A sample marked
//! "no value" or not at all fails it.
//!
//! `z_β` is an angle and the encode gives its principal value in `[−π, π)`, so the point expected takes the sample's
//! `z_β` there too: a sample past it is the same system as its image one period away (π/3 in the target's units).
//!
//! **Control**, which must fail: the mark taken on the plane with `q₁` reversed, so the target chart reads `u` backwards.

use engine::contract::legend::ChartMark;
use engine::contract::sim_config::{Horizon, SimConfig, Window};
use engine::contract::stain::chart_position::{
    is_source, latent_home, mark, view_target, LATENT_HOME_HALF,
};
use engine::contract::stain::graph::{Occupant, StainGraph};
use engine::field::Marcher;
use engine::first_slice::Quad;
use kernel::chart::Latent;
use kernel::payload::SimState;
use validation::negative_control;

const GRID: usize = 20;

/// The plane the CPU field's tests sample, on its `z_α × z_β` axes at four times their unit, so the view holds the
/// target's home square and reaches past it.
fn sim() -> SimConfig {
    let e = |k: usize| {
        let mut q = [0.0f32; 8];
        q[k] = 4.0;
        q
    };
    let quad = Quad {
        chart: Latent {
            z0: [0.180, 0.410, 0.0, -0.227, 0.0, 0.312, 0.333, 0.333].map(|x: f64| x as f32),
            q1: e(0),
            q2: e(1),
        },
        window: Window::SQUARE,
        size: [1, 1],
    };
    SimConfig {
        horizon: Horizon::at(4.0),
        ..quad.sim_key()
    }
}

/// The State map with its source told the latent view, as the host tells it.
fn state_map() -> StainGraph {
    let mut g = engine::contract::stain::preset::library()
        .unwrap_or_else(|e| panic!("{e}"))
        .into_iter()
        .find(|p| p.id == "state_map")
        .expect("the State map preset")
        .graph;
    let source = g
        .nodes()
        .find(|n| matches!(&n.occupant, Occupant::Named(o) if is_source(o)))
        .map(|n| n.id)
        .expect("Chart position's source");
    g.set_param(source, "view", vec![f64::from(view_target(&sim()).code)])
        .expect("the view");
    g
}

/// `reversed` takes the mark on the plane with `q₁` reversed.
fn check(reversed: bool) {
    let sim = sim();
    let g = state_map();
    let at = view_target(&sim);
    assert_eq!(at.code, 1, "the latent view's target");
    let [cx, cy, hx, hy] = at.window.map(f64::from);
    // The target's v at z_β = home_β + κ(2v − 1), z_β taken to [−π, π).
    let home = f64::from(latent_home(&sim).expect("the latent target").0.z0[1]);
    let k = LATENT_HOME_HALF;
    let principal = |v: f64| {
        let pi = std::f64::consts::PI;
        let z = home + k * (2.0 * v - 1.0);
        ((z + pi).rem_euclid(2.0 * pi) - pi - home) / (2.0 * k) + 0.5
    };
    let marked_on = if reversed {
        let mut s = sim.clone();
        s.plane.q1 = s.plane.q1.map(|x| -x);
        s
    } else {
        sim.clone()
    };
    let marcher = Marcher::new(&sim, [GRID, GRID], false).unwrap_or_else(|e| panic!("{e}"));
    let (mut worst, mut inside, mut white) = (0.0f64, 0usize, 0usize);
    for i in 0..GRID * GRID {
        let ic = marcher.decoded(i).unwrap_or_else(|e| panic!("{e}")).ic;
        let [u, v] = marcher.uv(i);
        let state = SimState {
            r: ic.r.map(|p| p.map(|x| x as f32)),
            p: ic.p.map(|p| p.map(|x| x as f32)),
            state: 1,
            ..SimState::default()
        };
        let m = ic.m.map(|x| x as f32);
        let Some(ChartMark::At {
            at,
            inside: drawn_inside,
            ..
        }) = mark(&g, &marked_on, &state, m)
        else {
            panic!(
                "sample {i} is not marked: {:?}",
                mark(&g, &marked_on, &state, m)
            );
        };
        let want = [
            cx + hx * (2.0 * u - 1.0),
            1.0 - principal(cy + hy * (2.0 * v - 1.0)),
        ];
        let within = want.iter().all(|x| (0.0..=1.0).contains(x));
        let held = want.map(|x| x.clamp(0.0, 1.0));
        worst = worst.max((at[0] - held[0]).abs().max((at[1] - held[1]).abs()));
        if within {
            inside += 1;
            white += usize::from(drawn_inside);
        }
    }
    println!(
        "marks at t = 0: worst {worst:e} of the block's side; {inside} of {} inside, {white} drawn white",
        GRID * GRID
    );
    assert!(
        worst <= 1e-3,
        "a system at t = 0 is not marked where it started: {worst:e}"
    );
    assert!(inside >= 100, "too few samples inside the block: {inside}");
    assert_eq!(
        white, inside,
        "a system inside the block is not drawn white"
    );
}

#[test]
fn chart_position_mark_at_its_start() {
    check(false);
}

negative_control!(
    chart_position_mark_at_its_start,
    "a target that reads u backwards marks systems where they did not start",
    expected = "a system at t = 0 is not marked where it started",
    check(true)
);
