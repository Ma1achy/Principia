//! What the supersampling copies cost the quad job: a view at rest, the four level-1 quads of the app's zero view
//! (`z_α × z_β`, `z₀` at the origin) at `N = 16`, horizon 20, asked for at `E = 0` and at `E = 3` (High), on the CPU.
//! A measurement: it reports and never fails on a number.
//!
//! Pass criteria, written before the first run:
//!
//! - **Trajectories.** The jobs a view at rest asks for at `E = 3` march exactly 4× the trajectories of `E = 0`'s:
//!   4 096 against 1 024. PASS iff the ratio is 4 exactly.
//! - **Threaded time.** The wall time of those jobs through the threaded source ([`Threaded`], 4 workers) at `E = 3`
//!   over `E = 0` lies in [3.4, 4.6]. Every copy marches to the same horizon, so the ratio is 4 but for how much
//!   harder one copy's trajectories are than another's; the per-copy times are printed to explain a ratio outside.
//! - **Paced frames.** Through the paced march ([`Stepped`], 256 samples a frame), the frames to settle at `E = 3`
//!   over `E = 0` lie in [3.4, 4.6].
//!
//! Also printed, a measurement with no criterion written before the first run: the median time of a paced frame at
//! `E = 3` over `E = 0`'s. A frame's samples are `Stepped`'s own count, not measured here; its time is.
//!
//! `cargo run --release -p engine --example copies_cost`.

use std::sync::Arc;
use std::time::{Duration, Instant};

use engine::contract::sim_config::{Horizon, SimConfig, Window};
use engine::field::Cpu;
use engine::first_slice::Quad as SliceQuad;
use engine::quadtree::cache::{QuadKey, Source};
use engine::quadtree::march::{Stepped, Threaded};
use engine::quadtree::planner::{QuadSource, Request};
use engine::quadtree::{Quad, QuadAddress};
use kernel::chart::Latent;

const N: usize = 16;
const HORIZON: f64 = 20.0;
const WORKERS: usize = 4;
/// A paced frame's work: 256 samples of the horizon's 160 landings and one each.
const PER_FRAME: u64 = 256 * 161;

/// The app's zero view at the horizon.
fn zero_view() -> SimConfig {
    let e = |k: usize| core::array::from_fn(|i| if i == k { 1.0f32 } else { 0.0 });
    let quad = SliceQuad {
        chart: Latent {
            z0: [0.0; 8],
            q1: e(0),
            q2: e(1),
        },
        window: Window::SQUARE,
        size: [1, 1],
    };
    SimConfig {
        horizon: Horizon::at(HORIZON),
        ..quad.sim_key()
    }
}

/// What a view at rest asks for at `E = e`: every copy of the four level-1 quads, copy 0 of all first.
fn requests(e: u32) -> Vec<Request> {
    let anchor = zero_view();
    (0..=e)
        .flat_map(|copy| {
            let anchor = anchor.clone();
            (0..4).map(move |c| {
                let quad = Quad {
                    address: QuadAddress {
                        level: 1,
                        i: c % 2,
                        j: c / 2,
                    },
                    n: N,
                };
                Request {
                    quad,
                    sim: quad.sim(&anchor),
                    key: QuadKey::of_copy(&anchor, &quad, Source::cpu(), copy),
                    checker: None,
                }
            })
        })
        .collect()
}

fn trajectories(requests: &[Request]) -> usize {
    requests
        .iter()
        .map(|r| r.quad.size()[0] * r.quad.size()[1])
        .sum()
}

/// The wall time of `requests` through the threaded source, and each copy's own job time on one thread.
fn threaded(requests: &[Request]) -> f64 {
    let mut source = Threaded::with_workers(Arc::new(Cpu), WORKERS);
    let start = Instant::now();
    for r in requests {
        source.submit(r);
    }
    let mut got = 0;
    while got < requests.len() {
        for d in source.poll(usize::MAX) {
            d.result.expect("a quad");
            got += 1;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    start.elapsed().as_secs_f64()
}

/// Frames to settle through the paced march, and each frame's time.
fn paced(requests: &[Request]) -> (usize, Vec<f64>) {
    let mut source = Stepped::new(PER_FRAME);
    for r in requests {
        source.submit(r);
    }
    let (mut got, mut frames, mut times) = (0, 0, Vec::new());
    while got < requests.len() {
        let start = Instant::now();
        let delivered = source.poll(usize::MAX);
        times.push(start.elapsed().as_secs_f64());
        frames += 1;
        for d in delivered {
            d.result.expect("a quad");
            got += 1;
        }
    }
    (frames, times)
}

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(f64::total_cmp);
    v[v.len() / 2]
}

fn main() {
    println!("zero view, 4 level-1 quads at N = {N}, horizon {HORIZON}, CPU");
    let zero = requests(0);
    let high = requests(3);
    let (t0, t3) = (trajectories(&zero), trajectories(&high));
    println!(
        "trajectories at rest: E = 0 {t0}, E = 3 {t3}, ratio {:.3}",
        t3 as f64 / t0 as f64
    );

    // One warm-up, then the median of three.
    let _ = threaded(&zero);
    let w0 = median((0..3).map(|_| threaded(&zero)).collect());
    let w3 = median((0..3).map(|_| threaded(&high)).collect());
    println!(
        "threaded on {WORKERS} workers: E = 0 {w0:.3} s, E = 3 {w3:.3} s, ratio {:.3}",
        w3 / w0
    );
    for copy in 0..=3u32 {
        let one: Vec<Request> = high.iter().filter(|r| r.copy() == copy).cloned().collect();
        let t = median((0..3).map(|_| threaded(&one)).collect());
        println!("  copy {copy} alone: {t:.3} s");
    }

    let (f0, p0) = paced(&zero);
    let (f3, p3) = paced(&high);
    let max = |v: &[f64]| v.iter().cloned().fold(0.0, f64::max);
    println!(
        "paced, {PER_FRAME} samples a frame: E = 0 {f0} frames (median {:.2} ms, max {:.2} ms)",
        median(p0.clone()) * 1e3,
        max(&p0) * 1e3
    );
    println!(
        "                             E = 3 {f3} frames (median {:.2} ms, max {:.2} ms)",
        median(p3.clone()) * 1e3,
        max(&p3) * 1e3
    );
    println!(
        "frames to settle, ratio {:.3}; median frame time, ratio {:.3}",
        f3 as f64 / f0 as f64,
        median(p3.clone()) / median(p0.clone())
    );
}
