//! The distribution of `closure_min` over a uniform grid, per chart, through the real CPU march: the third-body plane
//! of Region D's preset (equal masses at rest, `RegionD::chart`'s window) and the latent chart's default view (the
//! app's zero view, `field_timing`'s). Production settings: the default occupant, escape rule and sync, the horizon
//! given. A measurement: it reports and never fails on a number.
//!
//! Per chart: the samples, those whose `closure_min` is set (finite), those that departed, the quantiles of the set
//! values (min, 5 %, 25 %, 50 %, 75 %, 95 %, max) and the fraction of them within a factor of 2 of `δ_dep`.
//!
//! `cargo run --release -p engine --example closure_distribution [horizon] [side]`.

use engine::chart_authoring::region_d::{RegionD, Velocities};
use engine::contract::sim_config::{Horizon, SimConfig, Window};
use engine::field::occupant::bind;
use engine::field::record::{narrow_descriptor, Grid, NoTap, Record};
use engine::field::Marcher;
use engine::first_slice::{narrow, uniforms_for, Quad};
use engine::pool::Pool;
use kernel::chart::{Chart, Latent};
use kernel::generated::constants::DELTA_DEP;
use kernel::generated::links::Defaults;

/// The app's zero view at `horizon`.
fn zero_view(horizon: f64) -> SimConfig {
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
        horizon: Horizon { t: horizon },
        ..quad.sim_key()
    }
}

/// The least, 5 %, 25 %, median, 75 %, 95 % and greatest of the sorted `v`.
fn quantiles(v: &[f64]) -> [f64; 7] {
    let at = |q: f64| v[((v.len() - 1) as f64 * q).round() as usize];
    [0.0, 0.05, 0.25, 0.5, 0.75, 0.95, 1.0].map(at)
}

fn report(name: &str, reads: &[(f32, bool)]) {
    let set: Vec<f64> = {
        let mut v: Vec<f64> = reads
            .iter()
            .filter(|(m, _)| m.is_finite())
            .map(|(m, _)| f64::from(*m))
            .collect();
        v.sort_by(f64::total_cmp);
        v
    };
    let departed = reads.iter().filter(|(_, d)| *d).count();
    println!(
        "{name}: {} samples, closure_min set on {}, departed on {departed}",
        reads.len(),
        set.len()
    );
    if set.is_empty() {
        return;
    }
    let q = quantiles(&set);
    println!(
        "  min {:.4e}  5% {:.4e}  25% {:.4e}  50% {:.4e}  75% {:.4e}  95% {:.4e}  max {:.4e}",
        q[0], q[1], q[2], q[3], q[4], q[5], q[6]
    );
    let near = set
        .iter()
        .filter(|x| **x >= DELTA_DEP / 2.0 && **x <= DELTA_DEP * 2.0)
        .count();
    println!(
        "  within a factor of 2 of δ_dep = {DELTA_DEP}: {near} of {} ({:.1}%)",
        set.len(),
        100.0 * near as f64 / set.len() as f64
    );
}

fn main() {
    let horizon: f64 = std::env::args()
        .nth(1)
        .and_then(|a| a.parse().ok())
        .unwrap_or(50.0);
    let side: usize = std::env::args()
        .nth(2)
        .and_then(|a| a.parse().ok())
        .unwrap_or(48);
    let pool = Pool::with_threads(
        std::num::NonZeroUsize::new(engine::pool::available().get()).expect("a worker"),
    )
    .expect("the pool");
    let sim = zero_view(horizon);
    let key = uniforms_for(&sim).expect("the march key");
    let occupant = bind(sim.integrator).expect("the default occupant");
    let grid = Grid::of(occupant.own_sampling, &key, horizon);
    let read = grid.read();
    println!("horizon {horizon}, {side} x {side} samples a chart");

    let chart = RegionD::equal(Velocities::Rest).chart();
    let third_body = pool
        .map(side * side, |i| -> Result<(f32, bool), ()> {
            let (x, y) = (i % side, i / side);
            let (u, v) = (
                (x as f64 + 0.5) / side as f64,
                (y as f64 + 0.5) / side as f64,
            );
            let d = chart.decode::<Defaults, f64>(u, v);
            let mut slot = (occupant.start)(
                sim.escape.rule,
                &grid,
                &narrow(&d.ic),
                d.degenerate,
                key.radius,
                key.stop_on_escape,
                true,
            );
            slot.go(u32::MAX, &mut NoTap);
            let s = slot.finish();
            let r = Record {
                sim: s.sim,
                word: s.word,
                ic: narrow_descriptor(&d.descriptor),
            }
            .read(&read);
            Ok((r.closure_min, r.departed))
        })
        .expect("the third-body plane");
    report("third-body plane (Region D preset)", &third_body);

    let marcher = Marcher::new(&sim, [side, side], true).expect("the marcher");
    let latent = pool
        .map(marcher.len(), |i| -> Result<(f32, bool), ()> {
            let (_, record) = marcher.copy(i, 0).map_err(|_| ())?;
            let r = record.read(&read);
            Ok((r.closure_min, r.departed))
        })
        .expect("the latent view");
    report("latent chart, default view", &latent);
}
