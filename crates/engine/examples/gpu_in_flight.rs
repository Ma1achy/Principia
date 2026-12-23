//! How many quads the GPU's source should march at once: what each number gives in throughput and costs a view that
//! moves. A measurement: it reports and never fails on a number.
//!
//! The view is `z_α × z_β` at zero tilts and offsets, its sixteen level-2 quads of `--side` (64) samples a side, horizon
//! `--horizon` (6); a software adapter wants a smaller side. A frame every 16.7 ms asks as the planner does: up to its own number of jobs outstanding
//! ([`Settings::in_flight`]), whatever the source marches of them.
//!
//! - **Throughput**: the sixteen quads from the first ask to the last delivery, quads a second.
//! - **Pan**: the sixteen asked for, and at the third delivery every job cancelled and the plane `z₀ = 0.25` on the third
//!   axis asked for instead: from the cancel to the first delivery of the new plane, ms.
//! - **Hold**: the longest a frame's thread was held in either by destroying a buffer, which needs the lock a present
//!   does, ms. On lavapipe a submit waits for the dispatch before it under that lock, so there it reads the driver.
//!
//! Each number 1 to 4 in turn, `--reps` (3) times over, its median reported. The rule, written before the first run: the
//! smallest number in 2 to 4 whose throughput is at least 95% of the best of them. A larger one only puts more rounds
//! ahead of a frame's draw.
//!
//! `cargo run --release -p engine --example gpu_in_flight -- [--side N] [--horizon T] [--reps R]`, after `cargo xtask build-kernel`.

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use engine::contract::sim_config::{Horizon, SimConfig, Window};
use engine::first_slice::Quad as SliceQuad;
use engine::quadtree::cache::{QuadKey, Source};
use engine::quadtree::device::{Device, Gpu, ModuleHash};
use engine::quadtree::gpu::{OnGpu, SurveyField};
use engine::quadtree::march::Threaded;
use engine::quadtree::planner::{JobId, QuadSource, Request, Settings};
use engine::quadtree::{Quad, QuadAddress};
use engine::variants::ModuleLoader;
use kernel::chart::Latent;
use validation::gpu::GpuHarness;

const QUADS: i32 = 16;
const FRAME: Duration = Duration::from_micros(16_667);

fn view(offset: f32, horizon: f64) -> SimConfig {
    let e = |k: usize| core::array::from_fn(|i| if i == k { 1.0f32 } else { 0.0 });
    let quad = SliceQuad {
        chart: Latent {
            z0: core::array::from_fn(|i| if i == 2 { offset } else { 0.0 }),
            q1: e(0),
            q2: e(1),
        },
        window: Window::SQUARE,
        size: [1, 1],
    };
    SimConfig {
        horizon: Horizon::at(horizon),
        ..quad.sim_key()
    }
}

fn arg(name: &str) -> Option<f64> {
    let args: Vec<String> = std::env::args().collect();
    let at = args.iter().position(|a| a == name)?;
    args.get(at + 1)?.parse().ok()
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1e3
}

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(f64::total_cmp);
    v[v.len() / 2]
}

/// The frame's thread: what it asks the source for, and how long it was held.
struct Frames<'a> {
    h: &'a GpuHarness,
    source: Threaded,
    device: Device,
    n: usize,
    outstanding: Vec<JobId>,
    held: Duration,
}

impl Frames<'_> {
    fn requests(&self, anchor: &SimConfig) -> Vec<Request> {
        (0..QUADS)
            .rev()
            .map(|q| {
                let address = QuadAddress {
                    level: 2,
                    i: q % 4,
                    j: q / 4,
                };
                let quad = Quad { address, n: self.n };
                Request {
                    quad,
                    sim: quad.sim(anchor),
                    key: QuadKey::from(anchor, &quad, Source::Real(self.device.clone())),
                    checker: None,
                }
            })
            .collect()
    }

    /// Frames until `count` of `asks` are delivered: the time from the first.
    fn until(&mut self, asks: &mut Vec<Request>, count: usize) -> Duration {
        let begun = Instant::now();
        let mut delivered = 0;
        loop {
            let frame = Instant::now();
            for d in self.source.poll(usize::MAX) {
                self.outstanding.retain(|j| *j != d.job);
                d.result.expect("the quad");
                delivered += 1;
            }
            if delivered >= count {
                return begun.elapsed();
            }
            while self.outstanding.len() < Settings::default().in_flight {
                let Some(ask) = asks.pop() else { break };
                self.outstanding.push(self.source.submit(&ask));
            }
            let buffer = self.h.device().create_buffer(&wgpu::BufferDescriptor {
                label: None,
                size: 4,
                usage: wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let call = Instant::now();
            buffer.destroy();
            self.held = self.held.max(call.elapsed());
            std::thread::sleep(FRAME.saturating_sub(frame.elapsed()));
        }
    }

    fn leave(&mut self) {
        for job in self.outstanding.drain(..) {
            self.source.cancel(job);
        }
    }
}

fn main() {
    let horizon = arg("--horizon").unwrap_or(6.0);
    let n = arg("--side").unwrap_or(64.0) as usize;
    let reps = arg("--reps").unwrap_or(3.0) as usize;
    let h = GpuHarness::new().unwrap_or_else(|e| panic!("{e}"));
    let info = h.adapter_info();
    println!(
        "{} · {:?} · {} {} · horizon {horizon} · {QUADS} quads of {n}² · {reps} reps",
        info.name, info.backend, info.driver, info.driver_info
    );
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/spirv");
    let wgsl = std::fs::read_to_string(dir.join("survey.wgsl"))
        .expect("the survey's module: run `cargo xtask build-kernel`");
    let run = OnGpu::new(h.device(), h.queue(), &wgsl, ModuleLoader::from_dir(&dir))
        .unwrap_or_else(|e| panic!("{e}"));
    let field = Arc::new(SurveyField::new(run));
    let device = Gpu::web("measured", "gpu_in_flight", ModuleHash::of(&wgsl));
    let (here, there) = (view(0.0, horizon), view(0.25, horizon));
    let frames = |workers: usize| Frames {
        h: &h,
        source: Threaded::keyed(field.clone(), workers, device.clone()),
        device: device.clone(),
        n,
        outstanding: Vec::new(),
        held: Duration::ZERO,
    };
    // The pipelines built, so no arm pays for them.
    let mut warm = frames(1);
    let mut asks = warm.requests(&here);
    warm.until(&mut asks, 1);
    warm.leave();
    drop(warm);

    let mut found: [[Vec<f64>; 3]; 4] = Default::default();
    for rep in 0..reps {
        for workers in 1..=4 {
            let mut f = frames(workers);
            let mut asks = f.requests(&here);
            let took = f.until(&mut asks, QUADS as usize);
            drop(f.source);
            let whole = f.held;
            let mut f = frames(workers);
            let mut asks = f.requests(&here);
            f.until(&mut asks, 3);
            f.leave();
            let mut asks = f.requests(&there);
            let pan = f.until(&mut asks, 1);
            f.leave();
            let row = [
                f64::from(QUADS) / took.as_secs_f64(),
                ms(pan),
                ms(whole.max(f.held)),
            ];
            println!(
                "rep {rep}, {workers} at once: {:.2} quads/s, pan {:.0} ms, hold {:.1} ms",
                row[0], row[1], row[2]
            );
            for (all, value) in found[workers - 1].iter_mut().zip(row) {
                all.push(value);
            }
        }
    }
    let medians = found.map(|arm| arm.map(median));
    let best = medians[1..].iter().map(|m| m[0]).fold(0.0, f64::max);
    println!("at once | quads/s | of the best | pan ms | hold ms");
    for (k, m) in medians.iter().enumerate() {
        println!(
            "{:7} | {:7.2} | {:10.0}% | {:6.0} | {:7.1}",
            k + 1,
            m[0],
            100.0 * m[0] / best,
            m[1],
            m[2]
        );
    }
    let pick = (2..=4).find(|k| medians[k - 1][0] >= 0.95 * best);
    println!("the rule picks {}", pick.expect("the best is one of them"));
}
