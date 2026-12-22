//! `cargo xtask bench contour_pass`: the lines of the default contour sets over the grid drawn while the view moves,
//! timed against half a 60 Hz frame. A measurement: it reports, and never fails on the number.
//!
//! **The criterion**: at half a 1920 × 1080 screen's resolution, 960 × 540, the slowest of [`RUNS`] runs after a warm-up
//! takes at most [`TARGET_MS`], on the latent chart, on the shape sphere's exponential map and on the blend of the two
//! at `s = 0.5`. Where it misses, the quarter-resolution grid is held to the same time; where that misses too, the
//! numbers say so and nothing coarser is tried. The full grid, drawn at rest, is reported and not judged.
//!
//! **What is timed**: every node's decode and expressions, the levels, and the lines at them, on the engine's shared
//! pool. Run it release-built (`cargo xtask bench` does).

use std::time::Instant;

use engine::contours::{blend_lines, lines, ChartSource};
use engine::contract::sim_config::{SimConfig, Window};
use engine::field::chart::shape_sphere;
use engine::first_slice::Quad;
use engine::outcome_presets::Preset;
use engine::path::blend::{Blend, ChartLeaves, LatentLeaves};
use engine::path::{BlendPath, View};
use engine::render::lines::model::{ContourSet, Levels, LineRef, ReadAt, SCREEN_CONTOUR};
use kernel::chart::shape_sphere::ShapeMap;
use kernel::chart::ShapeSphere;
use kernel::generated::links::Defaults;

const SCREEN: [usize; 2] = [1920, 1080];
const TARGET_MS: f64 = 8.3;
const RUNS: usize = 5;

fn set(expr: &str, levels: u32) -> ContourSet {
    ContourSet {
        name: expr.to_owned(),
        visible: true,
        expr: expr.to_owned(),
        read_at: ReadAt::StartingState,
        levels: Levels::Count(levels),
        log_spacing: false,
        follow_view: true,
        line: LineRef::named(SCREEN_CONTOUR),
    }
}

fn latent() -> SimConfig {
    Quad {
        chart: kernel::chart::Latent {
            z0: [0.25, 0.0, 0.125, -0.25, 0.0625, 0.0, 0.375, -0.25],
            q1: [0.75, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
            q2: [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.5],
        },
        window: Window::SQUARE,
        size: [1, 1],
    }
    .sim_key()
}

/// The slowest of the runs of `f` after a warm-up, milliseconds.
fn slowest(mut f: impl FnMut()) -> f64 {
    f();
    (0..RUNS)
        .map(|_| {
            let t = Instant::now();
            f();
            t.elapsed().as_secs_f64() * 1e3
        })
        .fold(0.0, f64::max)
}

/// Times `pass` at the half, quarter and full grids and says what the view shows while it moves.
fn report(chart: &str, pass: &dyn Fn([usize; 2])) {
    let at = |parts: usize| {
        let size = SCREEN.map(|n| n / parts);
        let ms = slowest(|| pass(size));
        println!(
            "contour_pass: {chart}: {} x {}: {ms:.1} ms",
            size[0], size[1]
        );
        ms
    };
    let says = if at(2) <= TARGET_MS {
        "PASS: half resolution while moving"
    } else if at(4) <= TARGET_MS {
        "the half grid misses: quarter resolution while moving"
    } else {
        "the half and the quarter grid both miss"
    };
    at(1);
    println!("contour_pass: {chart}: {says}, against {TARGET_MS} ms");
}

fn main() {
    if cfg!(debug_assertions) {
        println!("contour_pass: a debug build; its times say nothing about the release build's");
    }
    let pool = engine::pool::shared().expect("the pool");
    let sets = [set("E", 5), set("min(r12, r13, r23)", 4)];
    let whole = [0.0, 0.0, 1.0, 1.0];
    let on_chart = |sim: &SimConfig, size| {
        let source = ChartSource::new(sim, whole).expect("the chart builds");
        let drawn = lines(&source, &sets, size, &mut [None, None], Some(pool));
        std::hint::black_box(drawn);
    };
    let (a, b) = (latent(), Preset::ShapeSphere.sim());
    report("latent", &|size| on_chart(&a, size));

    let sphere = ShapeSphere {
        map: ShapeMap::Exponential,
        ..shape_sphere([0.0; 2], [0.0; 4], 0.0, 1.0)
    };
    let leaves = (
        LatentLeaves::<Defaults>::new(),
        ChartLeaves::<_, Defaults>::new(sphere).expect("a registered chart"),
    );
    // The sim key names the sphere's spherical map alone, so the exponential map is timed as a blend's end by itself,
    // which a blend at `s = 1` decodes and nothing else.
    for (name, s) in [
        ("shape sphere, exponential", 1.0),
        ("their blend at s = 0.5", 0.5),
    ] {
        let end = View::kernel(&sphere, b.clone()).expect("a registered chart");
        let blend = Blend::new(View::latent(a.clone()), end, BlendPath::BlockLine, s)
            .expect("the two charts blend");
        report(name, &|size| {
            for set in &sets {
                let drawn = blend_lines(&blend, &leaves, set, size, &mut [None, None], Some(pool));
                std::hint::black_box(drawn);
            }
        });
    }
}
