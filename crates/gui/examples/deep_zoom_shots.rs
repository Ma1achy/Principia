//! The app zoomed in on one point, `z_α × z_β` with no tilt and no slice offset, through the level a quad's starts come
//! from its patch and past the level f32 runs out: the picture at each level, and what the frames cost on the way.
//!
//! The point is on an edge between two endings, found by halving, so there is something to see at every depth. It
//! depends on the field alone, so two builds with one field zoom on one point; `--at u v` gives it instead.
//!
//! Reported a level: the wall time from the zoom until every quad the view asks for is held, the app's frame call while
//! it waits (p50 and longest), the quads asked for, the level of the finest, how many stopped at each
//! decision, and the precision label.
//!
//! The Low tier, one copy a sample, to the horizon `--t` (20), so a run takes minutes on four cores.
//!
//! `cargo run --release -p gui --example deep_zoom_shots -- --out DIR [--at U V] [--levels 18,21,24] [--t T]`

use std::path::PathBuf;
use std::time::{Duration, Instant};

use engine::contract::set_field::{Edit, SetField, SimField};
use engine::contract::sim_config::{Horizon, SimConfig};
use engine::field::{Cpu, FieldBackend};
use engine::quadtree::{pow2, Quad, QuadAddress};
use gui::app::App;
use gui::capture::{final_shot, FORMAT, PIXELS_PER_POINT, SIZE};
use gui::explore::manifold_view::depth::{warning, NO_WARNING};
use gui::headless::Headless;
use gui::side::EngineSide;

fn after(name: &str, k: usize) -> Option<String> {
    let args: Vec<String> = std::env::args().collect();
    let i = args.iter().position(|a| a == name)?;
    args.get(i + k).cloned()
}

/// How the plane's point `at` ends, to the last level's cell.
fn ending(sim: &SimConfig, at: [f64; 2]) -> impl PartialEq + std::fmt::Debug {
    let level = QuadAddress::deepest();
    let [i, j] = at.map(|x| (x * pow2(level)).floor() as i32);
    let address = QuadAddress { level, i, j };
    let field = Cpu.field(&Quad { address, n: 1 }.sim(sim), [1; 2]);
    field.expect("a field").outcomes[0].state
}

/// A point between two endings on the row `v = 0.61`, the first from `u = 0.37` on.
fn edge(sim: &SimConfig) -> [f64; 2] {
    let v = 0.61;
    let (mut lo, mut hi) = (0.37, 0.37);
    let from = ending(sim, [lo, v]);
    while ending(sim, [hi, v]) == from {
        lo = hi;
        hi += 1.0 / 64.0;
        assert!(hi < 1.0, "one ending along the row");
    }
    while hi - lo > pow2(-29) {
        let mid = 0.5 * (lo + hi);
        if ending(sim, [mid, v]) == from {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    [hi, v]
}

fn main() {
    let out = PathBuf::from(after("--out", 1).expect("--out DIR"));
    std::fs::create_dir_all(&out).expect("the directory");
    let t = after("--t", 1).map_or(20.0, |t| t.parse().expect("a time"));
    let (side, canvas) = gui::cli::real::open_capture_following(
        std::sync::Arc::new(Cpu),
        None,
        &[SimField::Horizon(Horizon::at(t))],
        None,
        None,
        (None, None),
        &[],
    )
    .expect("the real side");
    let mut app = App::new(side, FORMAT);
    app.windows.run.quality.set_n(64);
    let low = gui::windows::quality::Mode::Tier(engine::field::ensemble::Tier::Low);
    app.windows.run.quality.select(low);
    let home = app.snapshot().sim.clone();
    let number = |k| after("--at", k).map(|x| x.parse::<f64>().expect("a number"));
    let at = match (number(1), number(2)) {
        (Some(u), Some(v)) => [u, v],
        _ => edge(&home),
    };
    println!(
        "home z0 {:?} q1 {:?} q2 {:?}",
        home.plane.z0, home.plane.q1, home.plane.q2
    );
    println!("at {} {}", at[0], at[1]);
    let levels = after("--levels", 1).unwrap_or("18,21,24".to_owned());
    let mut headless = Headless::new(SIZE, PIXELS_PER_POINT);
    println!(
        "| zoomed to level | settled, ms | frame p50, ms | longest, ms | quads | finest | stops | precision |"
    );
    println!("|---|---|---|---|---|---|---|---|");
    for level in levels
        .split(',')
        .map(|l| l.parse::<i32>().expect("a level"))
    {
        // The view is the plane's square shrunk about the point; its centre is `z₀ + (2u − 1) q₁ + (2v − 1) q₂`, the
        // window running from −1 to 1 along each direction.
        let p = &home.plane;
        let [a, b] = if level == 0 {
            [0.0; 2]
        } else {
            at.map(|x| 2.0 * x - 1.0)
        };
        let z0 = core::array::from_fn(|k| p.z0[k] + a * p.q1[k] + b * p.q2[k]);
        let s = pow2(-level);
        for edit in [
            SimField::Z0(z0),
            SimField::Basis {
                q1: p.q1.map(|x| s * x),
                q2: p.q2.map(|x| s * x),
            },
        ] {
            app.set_field(SetField {
                edit: Edit::Sim(edit),
                no_history: true,
            });
        }
        let begun = Instant::now();
        let mut frames = Vec::new();
        loop {
            let t = Instant::now();
            let _ = headless.frame(&mut app, Vec::new());
            frames.push(t.elapsed().as_secs_f64() * 1e3);
            let done = app.side().refinement().is_some_and(|r| r.settled());
            if frames.len() > 2 && done && !app.side().computing() {
                break;
            }
            assert!(
                begun.elapsed() < Duration::from_secs(600),
                "level {level} never settled"
            );
            std::thread::sleep(Duration::from_millis(2));
        }
        let wall = begun.elapsed().as_secs_f64() * 1e3;
        frames.sort_by(f64::total_cmp);
        let r = app.side().refinement().expect("quads");
        let mut stops = std::collections::BTreeMap::new();
        for q in app.side().quad_overlay().map_or(Vec::new(), |o| o.quads) {
            if let Some(leaf) = q.leaf {
                *stops.entry(leaf.decision.name()).or_insert(0) += 1;
            }
        }
        let label = warning(&app.snapshot().precision, f64::from(level));
        println!(
            "| {level} | {wall:.0} | {:.1} | {:.1} | {} | {} | {stops:?} | {} |",
            frames[frames.len() / 2],
            frames[frames.len() - 1],
            r.quads,
            r.level,
            label.as_deref().unwrap_or(NO_WARNING)
        );
        let shot = final_shot(canvas.as_ref(), &mut app, &mut headless);
        let dir = out.join(format!("level_{level:02}"));
        std::fs::create_dir_all(&dir).expect("the directory");
        gui::capture::write(&shot, &dir).expect("the picture");
    }
}
