//! What a frame costs as the quad cache fills: the app headless on its real side, its frame timed with 0, 50, 100, 200
//! and 400 earlier maps kept beside the one shown, each the same view at another horizon. Every quad is a copy of one
//! marched beforehand, since what a quad holds is no part of what a frame costs.
//!
//! Each number is the median frame at rest: the median of five blocks' medians, with the blocks' range. A measurement:
//! it reports and never fails on a number.
//!
//! `cargo run --release -p gui --example kept_maps -- [--frames F] [--maps 0,400] [--refined]` (`--refined`: the view
//! refined at rest, so a map is hundreds of quads; else one).

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use engine::contract::set_field::{Edit, SetField, SimField};
use engine::contract::sim_config::{Horizon, SimConfig};
use engine::field::ensemble::Tier;
use engine::field::{Cpu, Field, FieldBackend, FieldError, Stored};
use gui::app::App;
use gui::capture::{FORMAT, PIXELS_PER_POINT, SIZE};
use gui::headless::Headless;
use gui::side::{EngineSide, RealSide};
use gui::windows::quality::Mode;

const BLOCKS: usize = 5;

/// The CPU's march of the first quad asked for, handed to every job after it.
#[derive(Default)]
struct Once(Mutex<Option<Stored>>);

impl FieldBackend for Once {
    fn field(&self, sim: &SimConfig, size: [usize; 2]) -> Result<Field, FieldError> {
        Cpu.field(sim, size)
    }

    fn stored(&self, sim: &SimConfig, size: [usize; 2]) -> Result<Stored, FieldError> {
        let mut held = self.0.lock().expect("the quad");
        if held.as_ref().is_none_or(|s| s.field.size != size) {
            *held = Some(Cpu.stored(sim, size)?);
        }
        Ok(held.clone().expect("a quad"))
    }
}

struct Rig {
    app: App<RealSide>,
    headless: Headless,
}

impl Rig {
    fn frame(&mut self) -> f64 {
        let begun = Instant::now();
        let _ = self.headless.frame(&mut self.app, Vec::new());
        begun.elapsed().as_secs_f64() * 1e3
    }

    fn set(&mut self, edit: SimField) {
        self.app.set_field(SetField {
            edit: Edit::Sim(edit),
            no_history: true,
        });
    }

    fn settle(&mut self) {
        let begun = Instant::now();
        let mut still = 0;
        while still < 3 {
            self.frame();
            let side = self.app.side();
            let done = side.refinement().is_some_and(|r| r.settled()) && !side.computing();
            still = if done { still + 1 } else { 0 };
            assert!(begun.elapsed() < Duration::from_secs(60), "never settled");
        }
    }
}

fn median(v: &mut [f64]) -> f64 {
    v.sort_by(f64::total_cmp);
    v[v.len() / 2]
}

/// The median of [`BLOCKS`] blocks' medians, and the blocks' least and most.
fn blocks(frames: usize, mut frame: impl FnMut() -> f64) -> String {
    let mut of: Vec<f64> = (0..BLOCKS)
        .map(|_| median(&mut (0..frames).map(|_| frame()).collect::<Vec<_>>()))
        .collect();
    let mid = median(&mut of);
    format!("{mid:.3} ({:.3} to {:.3})", of[0], of[BLOCKS - 1])
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let after = |name: &str| {
        let at = args.iter().position(|a| a == name)?;
        args.get(at + 1).cloned()
    };
    let frames = after("--frames").map_or(100, |f| f.parse().expect("a count"));
    let maps = after("--maps").unwrap_or("0,50,100,200,400".to_owned());
    let (side, _canvas) = gui::cli::real::open_capture_following(
        Arc::new(Once::default()),
        None,
        &[SimField::Horizon(Horizon::at(1.0))],
        None,
        None,
        (None, None),
        &[],
    )
    .expect("the real side");
    let mut app = App::new(side, FORMAT);
    app.windows.run.quality.select(Mode::Tier(Tier::Low));
    app.windows.run.quality.set_n(16);
    app.windows.run.refine = args.iter().any(|a| a == "--refined");
    let mut rig = Rig {
        app,
        headless: Headless::new(SIZE, PIXELS_PER_POINT),
    };
    println!("| kept maps | quads held | MiB held, of the budget's | median frame, ms |");
    println!("|---|---|---|---|");
    rig.settle();
    let mut kept = 0;
    for maps in maps
        .split(',')
        .map(|m| m.parse::<usize>().expect("a count"))
    {
        while kept < maps {
            kept += 1;
            let t = 1.0 + kept as f64 / 1024.0;
            rig.set(SimField::Horizon(Horizon::at(t)));
            rig.settle();
        }
        rig.set(SimField::Horizon(Horizon::at(1.0)));
        rig.settle();
        let rest = blocks(frames, || rig.frame());
        let cache = rig.app.side().quad_overlay().expect("quads").cache;
        let mib = |bytes: usize| bytes as f64 / f64::from(1 << 20);
        println!(
            "| {maps} | {} | {:.0} of {:.0} | {rest} |",
            cache.quads,
            mib(cache.bytes),
            mib(cache.budget),
        );
    }
}
