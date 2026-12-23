//! When the tool begins its uniform grid, and what its shares count.
//!
//! Pass criteria, written before the runs:
//!
//! - On the CPU no quad of the grid is asked for while the count runs, and the window reads none done; on a GPU the first
//!   is asked for on the first frame. Control: each judged as the other.
//! - Counting again at other levels asks for no quad again; another region gives the grid up and begins its own. Control:
//!   the first region's judged as another.
//! - A region replaced twice while the first grid's quad is held on the device: one quad is on it at most, no frame waits
//!   for it, and once it is let go the last region's grid alone is marched and finishes. Control: the next grid begun
//!   without waiting for the one given up.
//! - On the CPU, counting again at other levels while the grid is held inside a quad counts no sample until the quad is
//!   let go, no frame waits for it, and the grid is marched again after the count. Control: the unfinished grid left
//!   standing.
//! - On `(L_z, E)` with `L_z` linear, where part of the region is no system, the window's shares, of more
//!   than one outcome, are the legend's of the
//!   same samples to its written decimal, the systems counted are the samples the legend counts, and fewer than all.
//!   Control: the shares taken over every sample, systems or not.
//! - Of a region with no system in it every share reads "—" and none a number.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use engine::contract::legend::drawn;
use engine::contract::legend::LegendKey;
use engine::contract::sim_config::{Mapping, SimConfig};
use engine::dispatch::measure::Cut;
use engine::field::{Cancel, Cpu, Field, FieldBackend, FieldError, Stored};
use engine::outcome_presets::Preset;
use engine::quadtree::device::{Device, Gpu, ModuleHash};
use engine::render::colour::outcome;

use super::Tool;
use crate::side::RegionKey;
use crate::tests::support::rejects;
use crate::windows::measure::{share_rows, share_text};

const CUT: Cut = Cut { across: 2, n: 1 };

/// Counts the quads asked for, and answers each with one short sample.
#[derive(Clone, Default)]
struct Asked(Arc<AtomicUsize>);

impl FieldBackend for Asked {
    fn field(&self, sim: &SimConfig, size: [usize; 2]) -> Result<Field, FieldError> {
        Cpu.field(sim, size)
    }

    fn stored_until(
        &self,
        sim: &SimConfig,
        size: [usize; 2],
        cancel: &Cancel,
    ) -> Result<Option<Stored>, FieldError> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Cpu.stored_until(sim, size, cancel)
    }
}

fn region(x: f64) -> RegionKey {
    let (mut sim, _) = crate::real::capture_view();
    sim.horizon.t = 0.5;
    let plane = [x, 0.25, x + 0.5, 0.75];
    RegionKey {
        sim,
        plane,
        view: plane,
        parallel: false,
    }
}

fn tool(asked: &Asked, device: Device) -> Tool {
    Tool {
        cut: CUT,
        backend: Some((Arc::new(asked.clone()), device)),
        ..Tool::default()
    }
}

fn gpu() -> Device {
    Gpu::web("test", "counted", ModuleHash::of(""))
}

/// Frames until the grid's samples are in.
fn finish(tool: &mut Tool) {
    let begun = Instant::now();
    while tool.counts.is_none() {
        tool.run();
        let failure = tool.grid.as_ref().and_then(|g| g.failure());
        assert_eq!(failure, None, "the grid failed");
        assert!(begun.elapsed() < Duration::from_secs(60), "no shares");
    }
}

#[test]
fn the_cpus_grid_waits_for_the_count_and_the_gpus_does_not() {
    let begins = |device: Device| {
        let asked = Asked::default();
        let mut tool = tool(&asked, device);
        tool.start(region(0.25));
        tool.run();
        assert!(tool.counting(), "the count ended in one frame");
        let begun = tool.grid.is_some();
        assert_eq!(tool.reading().shares.expect("the grid's rows").quads.1, 4);
        assert!(begun || asked.0.load(Ordering::SeqCst) == 0);
        begun
    };
    let check = |cpu: bool, gpu: bool| assert!(!cpu && gpu, "begun at the wrong time");
    let (cpu, on_gpu) = (begins(Device::Cpu), begins(gpu()));
    check(cpu, on_gpu);
    rejects("each judged as the other", || check(on_gpu, cpu));
}

#[test]
fn counting_again_at_other_levels_keeps_the_grid() {
    let asked = Asked::default();
    let mut tool = tool(&asked, gpu());
    let quads = || asked.0.load(Ordering::SeqCst);
    tool.start(region(0.25));
    finish(&mut tool);
    let first = quads();
    assert_eq!(first, CUT.across * CUT.across);
    tool.levels = 3;
    tool.start(region(0.25));
    tool.run();
    let check = |tool: &Tool| assert!(tool.counts.is_some(), "the grid was given up");
    check(&tool);
    assert_eq!(quads(), first);
    tool.start(region(0.3));
    rejects("another region", || check(&tool));
    finish(&mut tool);
    assert_eq!(quads(), 2 * first);
}

/// `(L_z, E)` with `L_z` linear, whose square runs past the domain's end.
fn past_the_domain(plane: [f64; 4]) -> RegionKey {
    let mut sim = Preset::LzEnergy.sim();
    sim.chart.mapping = [Mapping::Linear, Mapping::Warped];
    sim.horizon.t = 6.0;
    RegionKey {
        sim,
        plane,
        view: plane,
        parallel: false,
    }
}

/// The finished tool over `plane`, on a grid of 16 × 16.
fn measured(plane: [f64; 4]) -> Tool {
    let mut tool = tool(&Asked::default(), gpu());
    tool.cut = Cut { across: 2, n: 8 };
    tool.start(past_the_domain(plane));
    finish(&mut tool);
    tool
}

/// The outcome rows the window writes of `tool`.
fn outcomes(tool: &Tool) -> Vec<(&'static str, String)> {
    let mut rows = share_rows(&tool.reading().shares.expect("the grid's rows"));
    rows.retain(|(label, _)| outcome::SWATCHES.iter().any(|s| s.label == *label));
    rows
}

#[test]
fn the_shares_are_the_legends_where_some_samples_are_no_system() {
    // The foot of the parabola, where pairs collide close by the domain's end.
    let tool = measured([0.375, 0.0, 0.625, 0.2]);
    let all = tool
        .grid
        .as_ref()
        .and_then(|g| g.finished())
        .expect("a grid");
    let samples = all.field.outcomes.len();
    let (_, render) = crate::real::capture_view();
    let legend = drawn::legend(
        &drawn::Frame {
            graph: &render.stain_graph,
            field: &all.field,
            records: Some(all),
            ranges: &Default::default(),
            horizon_steps: 1,
            bar_samples: 2,
        },
        &vec![1; samples],
    );
    let Some(LegendKey::Categorical { entries, .. }) = legend.keys.first() else {
        panic!("no outcome key: {legend:?}");
    };
    let want: Vec<_> = entries
        .iter()
        .filter(|e| e.share > 0.0)
        .map(|e| (e.label.clone(), format!("{:.1}%", e.share)))
        .collect();
    let check = |rows: &[(&str, String)]| {
        let rows: Vec<_> = rows
            .iter()
            .map(|(l, v)| (l.to_string(), v.clone()))
            .collect();
        assert_eq!(rows, want, "the shares are not the legend's");
    };
    let counts = tool.counts.expect("the counts");
    let systems: usize = counts.iter().sum();
    let decoded = all.field.outcomes.iter().filter(|o| o.class().is_some());
    println!("{systems} of {samples} are systems: {want:?}");
    assert!(systems == decoded.count() && systems < samples);
    assert!(want.len() > 1, "one outcome alone");
    let rows = share_rows(&tool.reading().shares.expect("the grid's rows"));
    assert!(rows.contains(&("counted", format!("{systems} / {samples}"))));
    assert!(rows.contains(&("shares", "per pixel of this chart".to_owned())));
    check(&outcomes(&tool));
    rejects("shares of every sample, systems or not", || {
        let over_all: Vec<_> = outcome::SWATCHES
            .iter()
            .zip(counts)
            .filter(|(_, count)| *count > 0)
            .map(|(s, count)| (s.label, share_text(count, samples)))
            .collect();
        check(&over_all);
    });
}

#[test]
fn a_region_with_no_system_reads_a_dash() {
    let dashes = |tool: &Tool| {
        let rows = outcomes(tool);
        assert!(
            rows.len() == outcome::K && rows.iter().all(|(_, v)| v == "—"),
            "a share where nothing was counted: {rows:?}"
        );
    };
    let none = measured([0.0, 0.0, 0.02, 0.02]);
    assert_eq!(none.counts, Some([0; outcome::K]), "a system in the corner");
    dashes(&none);
    let some = measured([0.0, 0.0, 1.0, 1.0]);
    rejects("a region with systems in it", || dashes(&some));
}

/// Holds every quad until it is let go, and counts those on the device at once.
#[derive(Clone, Default)]
struct Gated(Arc<(Mutex<Gate>, Condvar)>);

#[derive(Default)]
struct Gate {
    open: bool,
    here: usize,
    most: usize,
    asked: Vec<SimConfig>,
}

impl FieldBackend for Gated {
    fn field(&self, sim: &SimConfig, size: [usize; 2]) -> Result<Field, FieldError> {
        Cpu.field(sim, size)
    }

    fn stored_until(
        &self,
        sim: &SimConfig,
        size: [usize; 2],
        cancel: &Cancel,
    ) -> Result<Option<Stored>, FieldError> {
        let (gate, moved) = &*self.0;
        let mut g = gate.lock().expect("the gate");
        g.here += 1;
        g.most = g.most.max(g.here);
        g.asked.push(sim.clone());
        moved.notify_all();
        // A round already submitted runs to its end, whatever is cancelled.
        let mut g = moved.wait_while(g, |g| !g.open).expect("the gate");
        g.here -= 1;
        drop(g);
        Cpu.stored_until(sim, size, cancel)
    }
}

/// Lets every quad go when dropped, so a failed check does not leave the tool's drop waiting for a held one.
struct LetGo(Gated);

impl Drop for LetGo {
    fn drop(&mut self) {
        let (gate, moved) = &*self.0 .0;
        gate.lock().unwrap_or_else(|e| e.into_inner()).open = true;
        moved.notify_all();
    }
}

/// [`region`], counted on the worker pool.
fn short(x: f64) -> RegionKey {
    let mut key = region(x);
    key.parallel = true;
    key
}

/// A tool whose first grid is held inside a quad, marched on `device`.
fn holding(gated: &Gated, device: Device) -> Tool {
    let mut tool = Tool {
        backend: Some((Arc::new(gated.clone()), device)),
        ..tool(&Asked::default(), gpu())
    };
    tool.levels = 1;
    tool.start(short(0.25));
    let begun = Instant::now();
    while gated.0 .0.lock().expect("the gate").here == 0 {
        assert!(tool.run(), "the grid never began");
        assert!(begun.elapsed() < Duration::from_secs(60), "no grid");
    }
    tool
}

/// The most measurements on the device at once as a region is replaced twice, the first grid held; `waits` false, the
/// tool forgets the grids it gave up, so the next does not wait for them.
fn most_at_once(waits: bool) -> usize {
    let gated = Gated::default();
    let mut tool = holding(&gated, gpu());
    let mut forgotten = Vec::new();
    let let_go = LetGo(gated.clone());
    for x in [0.3, 0.35] {
        tool.start(short(x));
        if !waits {
            forgotten.append(&mut tool.ending);
        }
        for _ in 0..5 {
            assert!(tool.run(), "the grid is not waited for");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    let first = gated.0 .0.lock().expect("the gate").asked.len();
    drop(let_go);
    finish(&mut tool);
    let g = gated.0 .0.lock().expect("the gate");
    if waits {
        assert_eq!(g.asked.len(), first + CUT.across * CUT.across);
    }
    g.most
}

#[test]
fn a_region_replaced_puts_one_measurement_on_the_device_at_most() {
    let check = |most: usize| assert_eq!(most, 1, "measurements on the device at once");
    check(most_at_once(true));
    rejects("the next begun without waiting", || {
        check(most_at_once(false))
    });
}

/// The samples a new count at other levels takes while the CPU's grid is held inside a quad; `stands` true, the
/// unfinished grid is left standing beside it.
fn counted_beside_the_grid(stands: bool) -> u64 {
    let gated = Gated::default();
    let mut tool = holding(&gated, Device::Cpu);
    assert!(!tool.counting(), "the grid began beside the first count");
    let let_go = LetGo(gated.clone());
    tool.levels = 2;
    tool.start(short(0.25));
    if stands {
        tool.grid = tool.ending.pop();
    }
    for _ in 0..5 {
        assert!(tool.run(), "the count is not waited for");
        std::thread::sleep(Duration::from_millis(5));
    }
    let beside = tool.reading().samples;
    assert_eq!(gated.0 .0.lock().expect("the gate").here, 1);
    drop(let_go);
    if !stands {
        finish(&mut tool);
        assert!(!tool.counting() && tool.reading().samples > 0);
        // The quad held, which was given up, and the grid again.
        let asked = gated.0 .0.lock().expect("the gate").asked.len();
        assert_eq!(asked, 1 + CUT.across * CUT.across);
    }
    beside
}

#[test]
fn a_new_count_never_runs_beside_the_cpus_grid() {
    let check = |samples: u64| assert_eq!(samples, 0, "counted beside the grid");
    check(counted_beside_the_grid(false));
    rejects("an unfinished grid left standing", || {
        check(counted_beside_the_grid(true))
    });
}
