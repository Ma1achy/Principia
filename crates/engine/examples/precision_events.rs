//! Where the precision events begin on the way in and end on the way out, chart by chart, and what a view costs to
//! measure: a 1000-pixel figure of quads of 64 samples, refined to sixteen quads, zoomed about (0.37, 0.61) by a
//! sixty-fourth of an octave a view.
//!
//! Criteria, written before the run: an event ends within an octave out of where it began; and no view takes longer than
//! 4 ms to measure, a quarter of a frame at 60 Hz.
//!
//! `cargo run --release -p engine --example precision_events`

use std::time::Instant;

use engine::contract::sim_config::{Horizon, SimConfig, Window};
use engine::deep::events::{Events, View};
use engine::deep::floor::Floors;
use engine::first_slice::Quad;
use engine::outcome_presets::Preset;
use engine::quadtree::adaptive::Camera;
use kernel::chart::Latent;

const STEPS: i32 = 64;

fn view(zoom: f64) -> View {
    let half = 0.5 * libm::exp2(-zoom);
    View {
        camera: Camera {
            view: [0.37 - half, 0.61 - half, 0.37 + half, 0.61 + half],
            root_px: 500.0 / half,
        },
        n: 64,
        cover: zoom.round() as i32,
        cap: Some(16),
        max_rel_depth: 8,
    }
}

/// The latent plane at `z0` by axes `a` and `b`.
fn latent(z0: [f32; 8], a: usize, b: usize) -> SimConfig {
    let axis = |k: usize| core::array::from_fn(|i| f32::from(u8::from(i == k)));
    let [q1, q2] = [axis(a), axis(b)];
    let quad = Quad {
        chart: Latent { z0, q1, q2 },
        window: Window::SQUARE,
        size: [1, 1],
    };
    // A horizon of 0 is refused, and with it every start.
    SimConfig {
        horizon: Horizon::at(1.0),
        ..quad.sim_key()
    }
}

fn main() {
    let slice = [0.1, -0.2, 0.15, 0.3, -0.1, 0.2, 0.25, -0.15];
    let mut charts = vec![("z_α × z_β, zero offsets".to_owned(), latent([0.0; 8], 0, 1))];
    charts.extend(
        [(0, 1), (2, 3), (4, 5), (6, 7), (0, 6), (5, 6)]
            .map(|(a, b)| (format!("latent axes {a}, {b}"), latent(slice, a, b))),
    );
    charts.extend(Preset::ALL.map(|p| (p.id().to_owned(), p.sim())));
    let (mut lag, mut slow) = (0.0f64, 0.0f64);
    println!("| chart | f64 patch: in | out | f32 floor: in | out | ms a view: median | longest |");
    println!("|---|---|---|---|---|---|---|");
    for (name, anchor) in charts {
        let (mut events, mut floors) = (Events::default(), Floors::default());
        floors.under(&anchor, 64);
        let mut now = [false; 2];
        let mut at = [[f64::NAN; 2]; 2];
        let mut ms = Vec::new();
        let range = 14 * STEPS..=28 * STEPS;
        for step in range.clone().chain(range.rev()) {
            let zoom = f64::from(step) / f64::from(STEPS);
            let from = Instant::now();
            let told = events.follow(&anchor, view(zoom), &floors);
            ms.push(from.elapsed().as_secs_f64() * 1e3);
            let Some(p) = told else { continue };
            for (k, is) in [p.decode_switchover, p.at_f32_floor]
                .into_iter()
                .enumerate()
            {
                if is != now[k] {
                    assert!(at[k][usize::from(!is)].is_nan(), "{name}: twice");
                    at[k][usize::from(!is)] = zoom;
                    now[k] = is;
                }
            }
        }
        ms.sort_by(f64::total_cmp);
        let longest = ms[ms.len() - 1];
        slow = slow.max(longest);
        for [begins, ends] in at {
            lag = lag.max(begins - ends);
        }
        let [[a, b], [c, d]] = at;
        println!(
            "| {name} | {a:.2} | {b:.2} | {c:.2} | {d:.2} | {:.3} | {longest:.2} |",
            ms[ms.len() / 2]
        );
    }
    let verdict = |ok: bool| if ok { "PASS" } else { "MISSED" };
    println!("\nEnds within {lag:.2} octaves: {}", verdict(lag <= 1.0));
    println!("Longest view {slow:.2} ms: {}", verdict(slow <= 4.0));
}
