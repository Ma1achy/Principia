//! What a small `r_coll` does under `none`: the share of samples that collide and the share whose substeps reached
//! `N_max` (`saturated`), as `r_coll` falls past the saturation radius `r_sub·(N_max − 1)^(−1/γ_sub)`. A measurement:
//! it reports and never fails on a number.
//!
//! Criteria, written before the run: (1) at an `r_coll` of twice the saturation radius no sample is saturated, since a
//! pair that close has collided first; (2) below it the saturated share rises, or stays, as `r_coll` falls to 0; (3) the
//! collided share falls, or stays, as `r_coll` falls.
//!
//! `cargo run --release -p engine --example r_coll_saturation [horizon] [side]`, on the app's zero view.

use engine::contract::sim_config::{
    Collision, Horizon, Integrator, Regularisation, SimConfig, Stepper, Window,
};
use engine::contract::sim_uniforms::SimUniforms;
use engine::field::{Cpu, FieldBackend};
use engine::first_slice::Quad;
use kernel::chart::Latent;
use kernel::payload::STATE_COLLISION;

fn main() {
    let arg = |n: usize, d: f64| -> f64 {
        std::env::args()
            .nth(n)
            .and_then(|a| a.parse().ok())
            .unwrap_or(d)
    };
    let (horizon, side) = (arg(1, 50.0), arg(2, 64.0) as usize);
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
    let law = SimUniforms::default();
    let r_sat = law.r_sub * libm::pow(f64::from(law.n_max) - 1.0, -1.0 / law.gamma_sub);
    println!("horizon {horizon}, {side} x {side}, saturation radius {r_sat:.4e}");
    println!("r_coll      collided  saturated  mean substeps");
    for r_coll in [1e-2, 2.0 * r_sat, r_sat, 1e-3, 1e-4, 1e-5, 1e-6, 0.0] {
        let sim = SimConfig {
            horizon: Horizon::at(horizon),
            integrator: Integrator {
                regularisation: Regularisation::None,
                stepper: Stepper::Kdk,
            },
            collision: Collision { r_coll },
            ..quad.sim_key()
        };
        let stored = Cpu.stored(&sim, [side, side]).expect("a field");
        let n = (side * side) as f64;
        let (mut collided, mut saturated, mut substeps) = (0u32, 0u32, 0f64);
        for i in 0..side * side {
            let s = stored.sample(i % side, i / side);
            collided += u32::from(s.state == STATE_COLLISION);
            saturated += u32::from(s.saturated);
            substeps += f64::from(s.total_substeps);
        }
        println!(
            "{r_coll:<10.3e}  {:.4}    {:.4}     {:.0}",
            f64::from(collided) / n,
            f64::from(saturated) / n,
            substeps / n
        );
    }
}
