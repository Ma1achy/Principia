//! `cargo xtask bench path_cover`: one coarse cover of a blend, timed against a 60 Hz frame. A measurement: it reports,
//! and never fails on the number.
//!
//! **The target** (design `principia_chart_composition.md` § 17.12): one coarse cover's chart
//! side, 1920 × 1080 at 1/8 linear (240 × 135 = 32,400 samples), within 4 ms, a quarter of a 60 Hz frame, so a morph
//! leaves the integrator what a tilt leaves it. The whole frame is the cover and the march of its 32,400 starts to the
//! horizon below; it has no target of its own, since the design measured only a stand-in for the chart side.
//!
//! **What is timed.** The cover of the blend of two latent views at a share of ½ ([`engine::blend_cover::cover`]), the
//! CPU's evaluation sent as a forward table, on every available thread and on one; then the whole frame, the cover and
//! the field's march of every start at horizon [`T`], on the engine's worker pool. A blend of closed-form views, each
//! end the latent chart's decode: a numerical end's solve costs what `chart_batch`'s solve costs, which this does not
//! time. Five warm-up runs, then 31 timed ones; the median, the 95th percentile and the maximum are reported. Run it
//! release-built (`cargo xtask bench` does). The Windows arm and the Chrome and Safari arms are separate measurements
//! on their own machines; none of them labels a chart.

use std::num::NonZeroUsize;
use std::time::Instant;

use engine::blend_cover::{cover, Bit, Cover};
use engine::contract::sim_config::{Plane, SimConfig, Window};
use engine::field::{heggie_params, outcome};
use engine::first_slice::{uniforms, Quad};
use engine::path::blend::{Blend, LatentLeaves};
use engine::path::{BlendPath, View};
use kernel::decode::Ic;
use kernel::generated::links::Defaults;

/// One coarse cover: 1920 × 1080 at 1/8 linear.
const SIZE: [usize; 2] = [240, 135];
/// The chart side's budget, milliseconds: a quarter of a 60 Hz frame.
const TARGET_MS: f64 = 4.0;
/// The whole frame's march horizon.
const T: f64 = 2.0;
const WARM: usize = 5;
const RUNS: usize = 31;

fn plane(z0: [f64; 8], q1: [f64; 8], q2: [f64; 8]) -> Plane {
    Plane { z0, q1, q2 }
}

fn view(plane: Plane) -> View {
    let quad = Quad {
        chart: kernel::chart::Latent {
            z0: plane.z0.map(|x| x as f32),
            q1: plane.q1.map(|x| x as f32),
            q2: plane.q2.map(|x| x as f32),
        },
        window: Window::SQUARE,
        size: SIZE,
    };
    let sim: SimConfig = quad.sim_key();
    View::latent(sim)
}

fn blend() -> Blend {
    let a = plane(
        [0.3, 0.0, 0.1, -0.2, 0.05, 0.0, 0.4, -0.25],
        [0.7, 0.2, 0.0, 0.1, 0.0, 0.0, 0.05, 0.0],
        [0.037, 0.333, 0.111, -0.074, 0.0, 0.037, 0.0, 0.0],
    );
    let b = plane(
        [-0.6, 0.45, -0.3, 0.25, 0.4, -0.15, -0.8, 0.6],
        [0.1, -0.9, 0.2, 0.0, -0.1, 0.05, 0.3, 0.0],
        [0.8, 0.1, 0.0, 0.2, 0.15, 0.0, -0.1, 0.4],
    );
    Blend::new(view(a), view(b), BlendPath::BlockLine, 0.5).expect("two latent views blend")
}

/// The median, the 95th percentile and the maximum of `ms`, sorted in place.
fn spread(ms: &mut [f64]) -> (f64, f64, f64) {
    ms.sort_by(f64::total_cmp);
    let at = |q: f64| ms[((ms.len() - 1) as f64 * q).round() as usize];
    (at(0.5), at(0.95), ms[ms.len() - 1])
}

fn time(mut f: impl FnMut()) -> (f64, f64, f64) {
    for _ in 0..WARM {
        f();
    }
    let mut ms: Vec<f64> = (0..RUNS)
        .map(|_| {
            let t = Instant::now();
            f();
            t.elapsed().as_secs_f64() * 1e3
        })
        .collect();
    spread(&mut ms)
}

/// The whole frame's march: every non-blank start of `c`, marched to [`T`] on the pool.
fn march(c: &Cover) -> usize {
    let params = heggie_params();
    let radius = uniforms(T).expect("the horizon").radius;
    let k = engine::field::boundaries(T, &params);
    let pool = engine::pool::shared().expect("the pool");
    let marched = pool
        .map(c.mask.len(), |i| -> Result<u32, ()> {
            if Bit::Blank.is_in(c.mask[i]) {
                return Ok(0);
            }
            let ic: Ic<f32> = kernel::stage::decode::read_ic(&c.words, i);
            Ok(outcome(&ic, None, radius, k, &params).state)
        })
        .expect("the march");
    marched.len()
}

fn main() {
    if cfg!(debug_assertions) {
        println!("path_cover: a debug build; its times say nothing about the release build's");
    }
    let leaves = LatentLeaves::<Defaults>::new();
    let blend = blend();
    let all = std::thread::available_parallelism().unwrap_or(NonZeroUsize::MIN);
    let n = SIZE[0] * SIZE[1];
    println!(
        "path_cover: one coarse cover, {} x {} = {n} samples, a blend of two latent views at s = 1/2, against a \
         4 ms chart side (a 60 Hz frame is 16.7 ms)",
        SIZE[0], SIZE[1]
    );
    for threads in [all, NonZeroUsize::MIN] {
        let (p50, p95, max) = time(|| {
            std::hint::black_box(cover(&blend, &leaves, SIZE, threads).expect("the cover"));
        });
        println!(
            "path_cover: chart side on {threads} thread(s): median {p50:.2} ms, p95 {p95:.2} ms, max {max:.2} ms; \
             the target {TARGET_MS} ms is {}",
            if p50 <= TARGET_MS { "met" } else { "missed" }
        );
    }
    let (p50, p95, max) = time(|| {
        let c = cover(&blend, &leaves, SIZE, all).expect("the cover");
        std::hint::black_box(march(&c));
    });
    println!(
        "path_cover: the whole frame, the cover and the march of every start to t = {T} on the pool: median {p50:.1} ms, \
         p95 {p95:.1} ms, max {max:.1} ms"
    );
    println!("path_cover: a measurement; it reports and does not gate");
}
