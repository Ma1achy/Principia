//! What a patch changes and what it costs as one point is zoomed on: a quad of 64 × 64 samples at each level about a
//! fixed point of the app's zero view (`z_α × z_β`, no tilt, no slice offset) and of every other chart the field holds. A
//! measurement: it reports and never fails on a number.
//!
//! Pass criteria, written before the run:
//!
//! - **The same starts.** Every start of the routed march is the exact decode's bit for bit, its descriptor included, at
//!   every level of every chart: 0 differ.
//! - **As sharp and no sharper.** The routed march has as many distinct starts as the exact one, at every level. Beside
//!   them, what decoding in f32 would give.
//! - **Mostly patched.** From level 20 on, where a quad has a patch, at most 1 in 20 of its samples is decoded.
//! - **Faster.** From level 20 on the latent plane, the starts of a quad take at most a third of the exact decode's time,
//!   one thread, median of 9.
//!
//! Then, with no criterion, what the starts are of a quad's whole cost: 256 of its samples marched, scaled to its 4096.
//!
//! `cargo run --release -p engine --example deep_zoom`.

use std::collections::HashSet;
use std::time::Instant;

use engine::contract::sim_config::{Horizon, SimConfig, Window};
use engine::deep::{floor, Start};
use engine::field::Marcher;
use engine::first_slice::{today, Quad as SliceQuad};
use engine::outcome_presets::Preset;
use engine::quadtree::{pow2, Quad, QuadAddress};
use kernel::chart::Latent;

const N: usize = 64;

fn axis(k: usize) -> [f32; 8] {
    core::array::from_fn(|i| if i == k { 1.0 } else { 0.0 })
}

/// The app's zero view over `window`.
fn zero_view(window: Window) -> SliceQuad<Latent<f32>> {
    SliceQuad {
        chart: Latent {
            z0: [0.0; 8],
            q1: axis(0),
            q2: axis(1),
        },
        window,
        size: [N; 2],
    }
}

fn bits((ic, degenerate, d): &Start) -> Vec<u32> {
    let state =
        ic.m.into_iter()
            .chain([ic.r, ic.p].into_iter().flatten().flatten());
    let read = [
        d.m0,
        d.m1,
        d.m2,
        d.q_mass,
        d.rho_mag,
        d.lambda_mag,
        d.rho_ratio,
        d.rho_angle,
        d.K_0,
        d.V_0,
        d.virial_ratio,
        d.r_min_pair_0,
    ];
    let mut out: Vec<u32> = state.chain(read).map(f32::to_bits).collect();
    out.push(degenerate.map_or(0, |d| 1 + d as u32));
    out
}

fn distinct(starts: &[Vec<u32>]) -> usize {
    starts
        .iter()
        .map(|s| &s[..15])
        .collect::<HashSet<_>>()
        .len()
}

fn starts(m: &Marcher) -> Vec<Vec<u32>> {
    (0..N * N)
        .map(|i| bits(&m.start(i, 0).expect("a start")))
        .collect()
}

/// The median microseconds of making a quad's march and taking all its starts.
fn time(make: impl Fn() -> Marcher) -> f64 {
    let mut us: Vec<f64> = (0..9)
        .map(|_| {
            let from = Instant::now();
            let m = make();
            for i in 0..N * N {
                std::hint::black_box(m.start(i, 0).expect("a start"));
            }
            from.elapsed().as_secs_f64() * 1e6
        })
        .collect();
    us.sort_by(f64::total_cmp);
    us[4]
}

fn main() {
    let view = SimConfig {
        horizon: Horizon::at(20.0),
        ..zero_view(Window::SQUARE).sim_key()
    };
    let mut views: Vec<(String, SimConfig, [f64; 2])> =
        // The coordinates are `2u − 1`: at zero, near 1, and between.
        [[0.5, 0.5], [0.995, 0.985], [0.37, 0.61], [0.8123, 0.2771], [0.5003, 0.5004]]
            .map(|at| ("latent".to_owned(), view.clone(), at))
            .into();
    views.extend(Preset::ALL.map(|p| (p.id().to_owned(), p.sim(), [0.37, 0.61])));
    let (mut differ, mut fewer, mut share, mut slow) = (0, 0, 0.0f64, 0.0f64);
    println!("| view | at | level | starts that differ | distinct: exact | routed | decoded in f32 | patched | equal neighbours u, v | at the floor | µs: exact | routed |\n|---|---|---|---|---|---|---|---|---|---|---|---|");
    for (name, anchor, at) in &views {
        for level in [0, 12, 16, 18, 19, 20, 21, 22, 23, 24, 26, 28, 30] {
            let [i, j] = at.map(|x| (x * pow2(level)).floor() as i32);
            let sim = Quad {
                address: QuadAddress { level, i, j },
                n: N,
            }
            .sim(anchor);
            let routed = Marcher::new(&sim, [N; 2], true).expect("a field");
            let exact = Marcher::new(&sim, [N; 2], true)
                .expect("a field")
                .unpatched();
            let (r, e) = (starts(&routed), starts(&exact));
            let off = r.iter().zip(&e).filter(|(a, b)| a != b).count();
            let [de, dr] = [distinct(&e), distinct(&r)];
            let single = if name == "latent" {
                let t: HashSet<_> = today(&zero_view(sim.chart.window))
                    .iter()
                    .map(|o| bits(&(o.ic, None, o.descriptor))[..15].to_vec())
                    .collect();
                t.len().to_string()
            } else {
                "-".to_owned()
            };
            let patched = routed.patch().map(|p| {
                let from = |i| p.at(engine::deep::delta(p.half, [N; 2], i)).is_some();
                (0..N * N).filter(|i| from(*i)).count() as f64 / (N * N) as f64
            });
            let us = [
                time(|| {
                    Marcher::new(&sim, [N; 2], true)
                        .expect("a field")
                        .unpatched()
                }),
                time(|| Marcher::new(&sim, [N; 2], true).expect("a field")),
            ];
            differ += off;
            fewer += usize::from(de != dr);
            if let Some(p) = patched {
                share = share.max(1.0 - p);
            }
            if level >= 20 && name == "latent" {
                slow = slow.max(us[1] / us[0]);
            }
            let alike = floor::shares(&sim, N)
                .expect("a field")
                .map(|s| s.map_or("-".to_owned(), |s| format!("{s:.2}")));
            println!(
                "| {name} | {at:?} | {level} | {off} | {de} | {dr} | {single} | {} | {}, {} | {} | {:.0} | {:.0} |",
                patched.map_or("no patch".to_owned(), |p| format!("{:.2} %", 100.0 * p)),
                alike[0], alike[1], floor::reached(&sim, N).expect("a field"), us[0], us[1]
            );
        }
    }
    println!("\n| level | horizon | march, ms a quad on one thread | starts, exact | starts, routed | saved |\n|---|---|---|---|---|---|");
    for level in [20, 22] {
        for t in [5.0, 20.0, 50.0] {
            let mut anchor = view.clone();
            anchor.horizon = Horizon::at(t);
            let [i, j] = [0.37, 0.61].map(|x| (x * pow2(level)).floor() as i32);
            let address = QuadAddress { level, i, j };
            let sim = Quad { address, n: N }.sim(&anchor);
            let routed = || Marcher::new(&sim, [N; 2], true).expect("a field");
            let [exact, patched] = [time(|| routed().unpatched()), time(routed)].map(|us| us / 1e3);
            let m = routed();
            let from = Instant::now();
            for i in (0..N * N).step_by(16) {
                std::hint::black_box(m.sample(i).expect("a march"));
            }
            let march = from.elapsed().as_secs_f64() * 16e3;
            println!(
                "| {level} | {t} | {march:.0} | {exact:.2} | {patched:.2} | {:.3} % |",
                100.0 * (exact - patched) / (march + exact)
            );
        }
    }
    let verdict = |ok: bool| if ok { "PASS" } else { "MISSED" };
    println!(
        "\nThe same starts: {differ} differ: {}",
        verdict(differ == 0)
    );
    println!(
        "As sharp and no sharper: {fewer} quads with another count: {}",
        verdict(fewer == 0)
    );
    println!(
        "Mostly patched: at most {:.2} % decoded: {}",
        100.0 * share,
        verdict(share <= 0.05)
    );
    println!(
        "Faster: at most {slow:.3} of the exact time: {}",
        verdict(slow <= 1.0 / 3.0)
    );
}
