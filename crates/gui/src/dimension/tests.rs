//! When the tool begins its uniform grid, and what its shares count.
//!
//! Pass criteria, written before the runs:
//!
//! - On the CPU no quad of the grid is asked for while the count runs, and the window reads none done; on a GPU the first
//!   is asked for on the first frame. Control: each judged as the other.
//! - Counting again at other levels asks for no quad again; another region gives the grid up and begins its own. Control:
//!   the first region's judged as another.
//! - On `(L_z, E)` with `L_z` linear, where part of the square is no system, the window's shares are the legend's of the
//!   same samples to its written decimal, the systems counted are the samples the legend counts, and fewer than all.
//!   Control: the shares taken over every sample, systems or not.
//! - Of a region with no system in it every share reads "—" and none a number.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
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
    sim.horizon.t = 2.0;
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
    let tool = measured([0.0, 0.0, 1.0, 1.0]);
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
    assert!(systems == decoded.count() && 0 < systems && systems < samples);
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
