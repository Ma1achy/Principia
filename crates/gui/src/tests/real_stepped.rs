//! The browser's backend of the field service ([`Stepped`]): no worker threads, so the same two passes behind the same
//! view-changed trigger are marched on the calling thread a share a frame. Pass criteria, written before the runs:
//!
//! - The passes come coarse, then full, each at its size; the last equals a one-shot compute at the full size, bit for
//!   bit, and the lattice pictures of the march's own schedule are never delivered. Control: the coarse frame is not
//!   the full field.
//! - A key change in the middle of a job drops it: only the new key's frames are delivered, the last equal to the new
//!   key's one-shot field. Control: the old key's field is not it.
//! - The same key asked again starts nothing (the frame loop asks every frame); a changed key, a restart, and a
//!   changed size do. Control: a key that changed starts one.
//! - Cancel drops the job and its frames, and the same key asked again after it still starts nothing.
//! - A page's side asks through the one trigger: the canvas ends on the key's field at the figure's size.

use std::time::Duration;

use engine::contract::interface::EngineInterface;
use engine::contract::set_field::{Edit, SetField, SimField};
use engine::field::{Cpu, Field, FieldBackend};
use engine::field_service::{Frame, Pass, Passes};

use super::support::rejects;
use crate::real::start;
use crate::real::stepped::Stepped;

const COARSE: [usize; 2] = [4, 4];
const FULL: [usize; 2] = [8, 6];

fn sim_at(horizon: f64) -> engine::contract::sim_config::SimConfig {
    let (mut sim, _) = start();
    sim.horizon.t = horizon;
    sim
}

/// Steps, a share a time, until the backend is idle, returning every frame.
fn run(stepped: &mut Stepped) -> Vec<Frame> {
    let mut frames = Vec::new();
    let mut shares = 0;
    while stepped.busy() {
        stepped.step(Duration::from_millis(1));
        frames.extend(stepped.drain());
        shares += 1;
        assert!(shares < 1_000_000, "the march never finished");
    }
    frames.extend(stepped.drain());
    frames
}

fn one_shot(sim: &engine::contract::sim_config::SimConfig, size: [usize; 2]) -> Field {
    Cpu.field(sim, sim.chart.window, size).expect("a field")
}

#[test]
fn real_stepped_passes_come_coarse_then_full_and_the_last_is_the_one_shot() {
    let sim = sim_at(4.0);
    let mut stepped = Stepped::new(Passes { coarse: COARSE });
    assert!(stepped.request(&sim, FULL));
    let frames = run(&mut stepped);
    let passes: Vec<_> = frames.iter().map(|f| (f.pass, f.size)).collect();
    assert_eq!(
        passes,
        vec![(Pass::Coarse, COARSE), (Pass::Full, FULL)],
        "exactly two passes"
    );
    let full = one_shot(&sim, FULL);
    assert_eq!(*frames[1].field(), full, "the last pass is the one-shot");
    rejects("the coarse frame as the full field", || {
        assert_eq!(*frames[0].field(), full);
    });
}

#[test]
fn real_stepped_a_key_change_drops_the_job_in_hand() {
    let old = sim_at(4.0);
    let mut new = sim_at(4.0);
    new.plane.z0[0] += 0.25;
    let mut stepped = Stepped::new(Passes { coarse: COARSE });
    stepped.request(&old, FULL);
    stepped.step(Duration::from_millis(1));
    assert!(stepped.busy(), "the old job is mid-march");
    assert!(stepped.request(&new, FULL));
    let frames = run(&mut stepped);
    assert_eq!(frames.len(), 2);
    assert!(frames.iter().all(|f| f.generation == frames[0].generation));
    let last = frames[1].field().clone();
    assert_eq!(last, one_shot(&new, FULL), "the new key's field");
    rejects("the old key's field", || {
        assert_eq!(last, one_shot(&old, FULL));
    });
}

#[test]
fn real_stepped_the_same_key_starts_nothing() {
    let sim = sim_at(4.0);
    let mut stepped = Stepped::new(Passes { coarse: COARSE });
    assert!(stepped.request(&sim, FULL));
    run(&mut stepped);
    assert!(!stepped.request(&sim, FULL), "the frame loop's repeat");
    assert!(!stepped.busy());
    rejects("a changed key", || {
        assert!(!stepped.request(&sim_at(5.0), FULL));
    });
    run(&mut stepped);
    assert!(
        stepped.request(&sim_at(5.0), [FULL[0] + 1, FULL[1]]),
        "a new size"
    );
    stepped.restart(&sim_at(5.0), [FULL[0] + 1, FULL[1]]);
    assert!(stepped.busy(), "a restart starts afresh");
}

#[test]
fn real_stepped_cancel_drops_the_job_and_keeps_the_key() {
    let sim = sim_at(4.0);
    let mut stepped = Stepped::new(Passes { coarse: COARSE });
    stepped.request(&sim, FULL);
    stepped.step(Duration::from_millis(1));
    stepped.cancel();
    assert!(!stepped.busy());
    assert!(stepped.drain().is_empty(), "no frame of the cancelled job");
    assert!(
        !stepped.request(&sim, FULL),
        "the same key does not start again"
    );
    rejects("a job still in hand", || assert!(stepped.busy()));
}

#[test]
fn real_stepped_a_side_follows_the_key_through_it() {
    use crate::layout::Placement;
    use crate::real::RealCanvas;
    use crate::side::{EngineSide, FigureView, RealSide};
    use std::sync::Arc;

    let sim = sim_at(4.0);
    let (_, render) = start();
    let canvas = Arc::new(
        RealCanvas::open(&Field {
            size: [2, 2],
            outcomes: vec![Default::default(); 4],
        })
        .expect("a GPU adapter for the real canvas"),
    );
    let mut side = RealSide::with_canvas(sim, render, canvas.clone())
        .following_stepped(Stepped::new(Passes { coarse: COARSE }));
    side.figure_view(FigureView {
        size: [16, 12],
        placement: Placement {
            centre: [0.0, 0.0],
            half: [0.5, 0.5],
        },
        clip: [0, 0, 16, 12],
        background: [0, 0, 0],
    });
    let mut frames = 0;
    loop {
        side.show_span([0.0, 0.0, 1.0, 1.0]);
        side.work();
        if !side.computing() {
            break;
        }
        frames += 1;
        assert!(frames < 1_000_000, "the march never finished");
    }
    side.show_span([0.0, 0.0, 1.0, 1.0]);
    let sim = side.engine().snapshot().sim;
    assert_eq!(canvas.drawn_field(), one_shot(&sim, FULL));
    // A pan is a sim edit: the picture follows.
    let mut z0 = sim.plane.z0;
    z0[0] += 0.25;
    side.engine().set_field(SetField {
        edit: Edit::Sim(SimField::Z0(z0)),
        no_history: false,
    });
    side.show_span([0.0, 0.0, 1.0, 1.0]);
    assert!(side.computing(), "the edit started a job");
}
