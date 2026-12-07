//! The browser's backend of the field service ([`Stepped`]): no worker threads, so the same one pass behind the same
//! view-changed trigger is marched on the calling thread a share a frame. Pass criteria, written before the runs:
//!
//! - A job delivers one frame at the key's size, equal to a one-shot compute at that size bit for bit; the lattice
//!   pictures of the march's own schedule are never delivered. Control: the field of another size is not it.
//! - A key change in the middle of a job drops it: only the new key's frames are delivered, the last equal to the new
//!   key's one-shot field. Control: the old key's field is not it.
//! - The same key asked again starts nothing (the frame loop asks every frame); a changed key, a restart, and a
//!   changed size do. Control: a key that changed starts one.
//! - Cancel drops the job and its frames, and the same key asked again after it still starts nothing.
//! - A page's side asks through the one trigger: the canvas ends on the tile's field at `N`, a pan of the view starts no
//!   job, and an edit of the horizon does. Control: the pan starts one where the horizon edit's job is asserted absent.

use std::time::Duration;

use engine::contract::interface::EngineInterface;
use engine::contract::set_field::{Edit, SetField, SimField};
use engine::contract::sim_config::Horizon;
use engine::field::{Cpu, Field, FieldBackend};
use engine::field_service::Frame;
use engine::tile::Tile;

use super::support::rejects;
use crate::real::start;
use crate::real::stepped::Stepped;

const FULL: [usize; 2] = [8, 6];
const N: usize = 16;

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
    Cpu.field(sim, size).expect("a field")
}

#[test]
fn real_stepped_a_job_is_one_pass_and_the_one_shot() {
    let sim = sim_at(4.0);
    let mut stepped = Stepped::new();
    assert!(stepped.request(&sim, FULL));
    let frames = run(&mut stepped);
    assert_eq!(frames.len(), 1, "exactly one pass");
    assert_eq!(frames[0].size, FULL);
    let full = one_shot(&sim, FULL);
    assert_eq!(*frames[0].field(), full, "the pass is the one-shot");
    rejects("the field of another size", || {
        assert_eq!(*frames[0].field(), one_shot(&sim, [FULL[0] + 1, FULL[1]]));
    });
}

#[test]
fn real_stepped_a_key_change_drops_the_job_in_hand() {
    let old = sim_at(4.0);
    let mut new = sim_at(4.0);
    new.plane.z0[0] += 0.25;
    let mut stepped = Stepped::new();
    stepped.request(&old, FULL);
    stepped.step(Duration::from_millis(1));
    assert!(stepped.busy(), "the old job is mid-march");
    assert!(stepped.request(&new, FULL));
    let frames = run(&mut stepped);
    assert_eq!(frames.len(), 1);
    let last = frames[0].field().clone();
    assert_eq!(last, one_shot(&new, FULL), "the new key's field");
    rejects("the old key's field", || {
        assert_eq!(last, one_shot(&old, FULL));
    });
}

#[test]
fn real_stepped_the_same_key_starts_nothing() {
    let sim = sim_at(4.0);
    let mut stepped = Stepped::new();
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
    let mut stepped = Stepped::new();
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
    let mut side =
        RealSide::with_canvas(sim, render, canvas.clone()).following_stepped(Stepped::new());
    side.set_tile_resolution(N);
    side.figure_view(FigureView {
        size: [16, 12],
        placement: Placement {
            centre: [0.0, 0.0],
            half: [0.5, 0.5],
        },
        clip: [0, 0, 16, 12],
        background: [0, 0, 0],
    });
    let settle = |side: &mut RealSide| {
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
    };
    settle(&mut side);
    let sim = side.engine().snapshot().sim;
    let tile = Tile::root(N);
    assert_eq!(canvas.drawn_field(), one_shot(&tile.sim(&sim), tile.size()));
    // A zoom in moves the tile on the figure and computes nothing; a pan then shows the neighbour, which computes alone.
    let plane = sim.plane.clone();
    side.engine().set_field(SetField {
        edit: Edit::Sim(SimField::Basis {
            q1: plane.q1.map(|x| 0.5 * x),
            q2: plane.q2.map(|x| 0.5 * x),
        }),
        no_history: false,
    });
    side.show_span([0.0, 0.0, 1.0, 1.0]);
    assert!(!side.computing(), "a zoom in started a job");
    let mut z0 = plane.z0;
    for (z, q) in z0.iter_mut().zip(plane.q1) {
        *z += 2.0 * q;
    }
    side.engine().set_field(SetField {
        edit: Edit::Sim(SimField::Z0(z0)),
        no_history: false,
    });
    side.show_span([0.0, 0.0, 1.0, 1.0]);
    assert!(side.computing(), "a pan to the next tile started no job");
    settle(&mut side);
    // The horizon is the sim key's: the job starts.
    side.engine().set_field(SetField {
        edit: Edit::Sim(SimField::Horizon(Horizon { t: 5.0 })),
        no_history: false,
    });
    side.show_span([0.0, 0.0, 1.0, 1.0]);
    assert!(side.computing(), "the edit started a job");
}

#[test]
fn real_stepped_settle_holds_the_key_with_no_job() {
    let (a, b) = (sim_at(4.0), sim_at(5.0));
    let mut stepped = Stepped::new();
    stepped.request(&a, FULL);
    stepped.step(Duration::from_millis(1));
    stepped.settle(&b, FULL);
    assert!(!stepped.busy(), "settle left a job");
    assert!(!stepped.request(&b, FULL), "the settled key starts nothing");
    assert!(stepped.request(&a, FULL), "the key it left computes");
    rejects("cancel in place of settle", || {
        let mut stepped = Stepped::new();
        stepped.request(&a, FULL);
        stepped.cancel();
        assert!(stepped.request(&b, FULL) && !stepped.request(&a, FULL));
    });
}

/// The progress seen after every share of a run, ending with the one after the last.
fn progress_of_run(stepped: &mut Stepped) -> Vec<(u64, u64)> {
    let mut seen = Vec::new();
    while stepped.busy() {
        stepped.step(Duration::from_millis(1));
        stepped.drain();
        seen.extend(stepped.progress());
    }
    seen
}

fn check_progress(total_of: u64) {
    let mut stepped = Stepped::new();
    assert_eq!(stepped.progress(), None, "an idle backend reports progress");
    stepped.request(&sim_at(4.0), FULL);
    assert_eq!(
        stepped.progress(),
        Some((0, total_of)),
        "a job not started has not the whole job's samples to march"
    );
    let seen = progress_of_run(&mut stepped);
    assert!(
        seen.windows(2).all(|w| w[0].0 <= w[1].0),
        "done went backwards: {seen:?}"
    );
    assert!(seen.iter().any(|&(d, t)| 0 < d && d < t), "never between");
}

#[test]
fn real_stepped_progress_runs_from_nothing_to_the_whole_job() {
    // The 8 x 6 target's 48 samples.
    check_progress(48);
    rejects("a total of another size", || check_progress(16));
}
