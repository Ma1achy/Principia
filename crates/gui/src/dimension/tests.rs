//! When the tool begins its uniform grid.
//!
//! Pass criteria, written before the runs:
//!
//! - On the CPU no quad of the grid is asked for while the count runs, and the window reads none done; on a GPU the first
//!   is asked for on the first frame. Control: each judged as the other.
//! - Counting again at other levels asks for no quad again; another region gives the grid up and begins its own. Control:
//!   the first region's judged as another.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use engine::contract::sim_config::SimConfig;
use engine::dispatch::measure::Cut;
use engine::field::{Cancel, Cpu, Field, FieldBackend, FieldError, Stored};
use engine::quadtree::device::{Device, Gpu, ModuleHash};

use super::Tool;
use crate::side::RegionKey;
use crate::tests::support::rejects;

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
