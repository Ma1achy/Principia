//! The measurement path without a GPU: the CPU's field, and the GPU's survey on the host's lanes ([`OnCpu`]).
//!
//! Pass criteria, written before the runs:
//!
//! - The grid over the whole square, threaded on the CPU, threaded on the survey's lanes and stepped, is the CPU field
//!   of the square in one piece, every sample's outcome and record bit for bit. Control: a backend that answers each
//!   quad with its left neighbour's samples.
//! - The backend is asked for `across²` quads of `n × n` samples, one after another, under the sim keys the quadtree gives
//!   its quads of that level, on the latent chart and on one that holds a window of its own, and the grid ends with
//!   `(across · n)²` samples. Controls: a cut one quad narrower; a chart's own window written over by the quad's.
//! - While the backend is held inside a quad, a poll and a cancel each return within [`PROMPT`], the grid says it has
//!   not ended, and a cancelled one never finishes and asks for no quad after the one in hand. Control: the thread
//!   joined where it is cancelled.
//! - On the calling thread a poll marches the samples it is asked for: 16 samples take 16 polls of one. Control: two a
//!   poll.
//! - A quad the backend refuses, or one that comes back short of a sample, ends the grid with the reason and no
//!   samples. Control: a backend that refuses nothing.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::{Cut, Uniform};
use crate::contract::sim_config::{ChartId, Horizon, SimConfig, Window};
use crate::field::{Cancel, Cpu, Field, FieldBackend, FieldError, Stored};
use crate::first_slice::Quad as SliceQuad;
use crate::quadtree::device::Device;
use crate::quadtree::gpu::{OnCpu, SurveyField};
use crate::quadtree::{Quad, QuadAddress};
use kernel::chart::Latent;

/// The longest a call that must not wait may take: far over a scheduler's slice, far under [`HELD`].
const PROMPT: Duration = Duration::from_millis(250);

/// How long the held backend holds a quad unless it is let go.
const HELD: Duration = Duration::from_secs(2);

/// How long a grid is waited for.
const WAIT: Duration = Duration::from_secs(120);

/// The chart's whole square, [`Window::SQUARE`].
const SQUARE: [f64; 4] = [0.0, 0.0, 1.0, 1.0];

const CUT: Cut = Cut { across: 4, n: 2 };

/// The zero view: `z_α` by `z_β` at zero tilts and offsets.
fn view() -> SimConfig {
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
        horizon: Horizon::at(4.0),
        ..quad.sim_key()
    }
}

/// A chart that holds a window of its own, off the square's middle.
fn windowed() -> SimConfig {
    let mut sim = view();
    sim.chart.id = ChartId::third_body([3.0, 4.0, 5.0]).expect("three masses");
    sim.chart.window = Window {
        centre: [0.25, -0.5],
        half: [0.75, 0.5],
    };
    sim
}

/// A backend over the CPU's that does to a quad what the test asks.
struct Spy<F>(F);

impl<F> FieldBackend for Spy<F>
where
    F: Fn(&SimConfig, [usize; 2], &Cancel) -> Result<Option<Stored>, FieldError> + Send + Sync,
{
    fn field(&self, sim: &SimConfig, size: [usize; 2]) -> Result<Field, FieldError> {
        Cpu.field(sim, size)
    }

    fn stored_until(
        &self,
        sim: &SimConfig,
        size: [usize; 2],
        cancel: &Cancel,
    ) -> Result<Option<Stored>, FieldError> {
        (self.0)(sim, size, cancel)
    }
}

fn threaded(cut: Cut, backend: Arc<dyn FieldBackend>) -> Uniform {
    Uniform::threaded(&view(), SQUARE, cut, backend, Device::Cpu)
}

/// Polls `grid` to its end.
fn end(mut grid: Uniform) -> Uniform {
    let begun = Instant::now();
    while grid.poll(7) {
        assert!(begun.elapsed() < WAIT, "the grid never ended");
        if grid.thread.is_some() {
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    grid
}

fn check_whole(grids: Vec<(&str, Uniform)>) {
    let side = CUT.side();
    let want = Cpu.stored(&view(), [side; 2]).expect("the square's field");
    let ends: std::collections::BTreeSet<_> = want.field.outcomes.iter().collect();
    assert!(ends.len() > 1, "the fixture ends one way everywhere");
    for (name, grid) in grids {
        let grid = end(grid);
        assert_eq!(grid.failure(), None);
        let got = grid.finished().expect("the grid's samples");
        assert_eq!(got.field.size, [side; 2]);
        assert_eq!(got.records.len(), side * side);
        let differ = (0..side * side)
            .filter(|&i| {
                got.field.outcomes[i] != want.field.outcomes[i] || got.records[i] != want.records[i]
            })
            .count();
        println!(
            "measure, {name}: {differ} of {} samples differ",
            side * side
        );
        assert_eq!(differ, 0, "the grid is not the field in one piece");
        assert_eq!(got.read, want.read);
    }
}

#[test]
fn a_uniform_grid_is_the_field_in_one_piece() {
    check_whole(vec![
        ("the CPU", threaded(CUT, Arc::new(Cpu))),
        (
            "the survey's lanes",
            threaded(CUT, Arc::new(SurveyField::new(OnCpu))),
        ),
        ("stepped", Uniform::stepped(&view(), SQUARE, CUT)),
    ]);
}

validation::negative_control!(
    a_uniform_grid_is_the_field_in_one_piece,
    "each quad answered with its left neighbour's samples",
    expected = "the grid is not the field in one piece",
    {
        let shifted = Spy(|sim: &SimConfig, size, cancel: &Cancel| {
            let mut sim = sim.clone();
            sim.chart.window.centre[0] -= 2.0 * sim.chart.window.half[0];
            Cpu.stored_until(&sim, size, cancel)
        });
        check_whole(vec![("shifted", threaded(CUT, Arc::new(shifted)))]);
    }
);

/// A grid on the calling thread marches the samples a poll asks for and no more: 16 of them take 16 polls of one.
fn check_share(samples: usize) {
    let mut grid = Uniform::stepped(&view(), SQUARE, Cut { across: 2, n: 2 });
    let mut polls = 1;
    while grid.poll(samples) {
        polls += 1;
    }
    assert!(grid.finished().is_some(), "{:?}", grid.failure());
    assert_eq!(polls, 16, "a poll marched another share");
}

#[test]
fn a_stepped_grid_marches_the_samples_asked_for() {
    check_share(1);
}

validation::negative_control!(
    a_stepped_grid_marches_the_samples_asked_for,
    "two samples a poll",
    expected = "a poll marched another share",
    check_share(2)
);

fn check_asked(cut: Cut, keys: fn(&SimConfig, &Quad) -> SimConfig) {
    for anchor in [view(), windowed()] {
        let asked = Arc::new(Mutex::new(Vec::new()));
        let log = Arc::clone(&asked);
        // The samples are not looked at, so every quad is answered with one quad's.
        let one = Cpu.stored(&view(), [CUT.n; 2]).expect("a quad");
        let spy = Spy(move |sim: &SimConfig, size: [usize; 2], _: &Cancel| {
            log.lock().expect("the log").push((sim.clone(), size));
            Ok(Some(one.clone()))
        });
        let grid = Uniform::threaded(&anchor, SQUARE, cut, Arc::new(spy), Device::Cpu);
        let grid = end(grid);
        let asked = asked.lock().expect("the log").clone();
        // Four quads a side are the quadtree's second level.
        let want: Vec<_> = (0..CUT.across * CUT.across)
            .map(|q| {
                let [i, j] = [q % CUT.across, q / CUT.across].map(|k| k as i32);
                let address = QuadAddress { level: 2, i, j };
                let quad = Quad { address, n: CUT.n };
                (keys(&anchor, &quad), [CUT.n; 2])
            })
            .collect();
        assert!(asked == want, "the grid is not the quadtree's quads");
        let samples = grid.finished().expect("the samples").records.len();
        assert_eq!(samples, CUT.side() * CUT.side());
    }
}

#[test]
fn a_uniform_grid_asks_for_equal_quads_and_every_sample() {
    check_asked(CUT, |anchor, quad| quad.sim(anchor));
}

validation::negative_control!(
    a_uniform_grid_asks_for_equal_quads_and_every_sample,
    "a cut one quad narrower",
    expected = "the grid is not the quadtree's quads",
    {
        let narrow = Cut {
            across: CUT.across - 1,
            ..CUT
        };
        check_asked(narrow, |anchor, quad| quad.sim(anchor));
    }
);

/// The second control: a chart's own window written over by the quad's.
#[cfg(feature = "controls")]
mod window_written_over {
    use super::*;

    validation::negative_control!(
        a_uniform_grid_asks_for_equal_quads_and_every_sample,
        "a chart's own window written over by the quad's",
        expected = "the grid is not the quadtree's quads",
        {
            check_asked(CUT, |anchor, quad| {
                let mut sim = quad.sim(anchor);
                sim.chart.window = quad.address.window();
                sim
            });
        }
    );
}

fn check_prompt(cancel: fn(&mut Uniform)) {
    let (inside, go) = (
        Arc::new(AtomicBool::new(false)),
        Arc::new(AtomicBool::new(false)),
    );
    let (tell, let_go) = (Arc::clone(&inside), Arc::clone(&go));
    let asked = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&asked);
    // Deaf to the cancel, as a dispatch under way is.
    let held = Spy(move |sim: &SimConfig, size, _: &Cancel| {
        count.fetch_add(1, Ordering::SeqCst);
        tell.store(true, Ordering::SeqCst);
        let begun = Instant::now();
        while !let_go.load(Ordering::SeqCst) && begun.elapsed() < HELD {
            std::thread::sleep(Duration::from_millis(1));
        }
        Cpu.stored_until(sim, size, &Cancel::new())
    });
    let mut grid = threaded(CUT, Arc::new(held));
    while !inside.load(Ordering::SeqCst) {
        std::thread::sleep(Duration::from_millis(1));
    }
    let call = Instant::now();
    assert!(grid.poll(usize::MAX), "a held grid has more to come");
    let polled = call.elapsed();
    let call = Instant::now();
    cancel(&mut grid);
    let cancelled = call.elapsed();
    println!("measure: held, a poll took {polled:?} and a cancel {cancelled:?}");
    assert!(
        polled < PROMPT && cancelled < PROMPT,
        "a call waited for the backend"
    );
    assert!(!grid.ended(), "the held thread is said to have ended");
    go.store(true, Ordering::SeqCst);
    let begun = Instant::now();
    while !grid.ended() {
        assert!(begun.elapsed() < WAIT, "the cancelled thread never ended");
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(!grid.poll(usize::MAX) && grid.finished().is_none());
    assert_eq!(
        asked.load(Ordering::SeqCst),
        1,
        "a cancelled grid went on to its next quad"
    );
}

#[test]
fn a_measurement_never_holds_its_caller() {
    check_prompt(|grid| grid.cancel());
}

validation::negative_control!(
    a_measurement_never_holds_its_caller,
    "the thread joined where it is cancelled",
    expected = "a call waited for the backend",
    {
        check_prompt(|grid| {
            grid.cancel();
            if let Some(thread) = grid.thread.take() {
                thread.join().expect("the thread");
            }
        });
    }
);

fn check_refused(backends: Vec<(&str, Arc<dyn FieldBackend>)>) {
    for (why, backend) in backends {
        let grid = end(threaded(CUT, backend));
        let said = grid.failure().expect("the grid says why it stopped");
        assert!(said.contains(why), "{said}");
        assert!(grid.finished().is_none());
    }
}

#[test]
fn a_grid_short_of_a_sample_is_no_grid() {
    let short = Spy(|sim: &SimConfig, size, cancel: &Cancel| {
        let mut quad = Cpu.stored_until(sim, size, cancel)?;
        if let Some(quad) = &mut quad {
            quad.records.pop();
        }
        Ok(quad)
    });
    let refused = Spy(|_: &SimConfig, _, _: &Cancel| Err(FieldError::NoRecords));
    let no_records = FieldError::NoRecords.to_string();
    check_refused(vec![
        ("without every sample", Arc::new(short)),
        (&no_records, Arc::new(refused)),
    ]);
}

validation::negative_control!(
    a_grid_short_of_a_sample_is_no_grid,
    "a backend that refuses nothing",
    expected = "the grid says why it stopped",
    {
        check_refused(vec![("", Arc::new(Cpu))]);
    }
);
