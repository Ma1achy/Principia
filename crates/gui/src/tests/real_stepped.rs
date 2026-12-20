//! The browser's march in the real side: the stepped source, paced to the frame, behind the same planner as the
//! desktop's. The source's own properties (bits, cancel, budget, progress) are `engine`'s `quadtree::march` tests. Pass
//! criteria, written before the runs:
//!
//! - A side that follows the paced march, polled once a frame by the planner's pass, ends on the quad's field at `N`
//!   bit for bit, a zoom in starts no job, a pan to the next quad does, and an edit of the horizon does. Control: the
//!   pan claimed to start none.
//! - The progress the side reports runs from nothing to the whole job: it never goes down within a job and passes
//!   through a part of it. Control: a total of another size.
//! - A job that starts on an idle source is paced afresh: a share calibrated on earlier, cheaper samples goes back to
//!   the first share. Control: the share claimed to be the first before the job is submitted.
//! - The share of samples a frame spends scales to the frame budget: a poll twice as slow as the budget halves the
//!   share, one twice as quick doubles it, and no poll more than doubles it. Control: a share that ignores the time.

use std::time::Duration;

use engine::contract::interface::EngineInterface;
use engine::contract::set_field::{Edit, SetField, SimField};
use engine::contract::sim_config::Horizon;
use engine::field::{Cpu, Field, FieldBackend};
use engine::quadtree::Quad;

use super::support::rejects;
use crate::real::paced::{next_share, Paced, FRAME_BUDGET};
use crate::real::start;

const N: usize = 16;

fn sim_at(horizon: f64) -> engine::contract::sim_config::SimConfig {
    let (mut sim, _) = start();
    sim.horizon.t = horizon;
    sim
}

fn one_shot(sim: &engine::contract::sim_config::SimConfig, size: [usize; 2]) -> Field {
    Cpu.field(sim, size).expect("a field")
}

/// A side over a canvas following the paced march at `N` texels, the figure told its size.
fn paced_side() -> (
    crate::side::RealSide,
    std::sync::Arc<crate::real::RealCanvas>,
) {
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
        .following(Paced::new())
        .tracing_hover_inline();
    side.set_quad_resolution(N);
    side.figure_view(FigureView {
        size: [16, 12],
        placement: Placement {
            centre: [0.0, 0.0],
            half: [0.5, 0.5],
        },
        clip: [0, 0, 16, 12],
        background: [0, 0, 0],
    });
    (side, canvas)
}

#[test]
fn real_stepped_a_side_follows_the_key_through_it() {
    use crate::side::EngineSide;

    let (mut side, canvas) = paced_side();
    let settle = |side: &mut crate::side::RealSide| {
        let mut frames = 0;
        loop {
            side.show_span([0.0, 0.0, 1.0, 1.0]);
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
    let quad = Quad::root(N);
    assert_eq!(canvas.drawn_field(), one_shot(&quad.sim(&sim), quad.size()));
    // A zoom in moves the quad on the figure and computes nothing; a pan then shows the neighbour, which computes alone.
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
    assert!(side.computing(), "a pan to the next quad started no job");
    settle(&mut side);
    // The horizon is the sim key's: the job starts.
    side.engine().set_field(SetField {
        edit: Edit::Sim(SimField::Horizon(Horizon::at(5.0))),
        no_history: false,
    });
    side.show_span([0.0, 0.0, 1.0, 1.0]);
    assert!(side.computing(), "the edit started a job");
}

/// The progress the side reports after each frame of a march.
fn progress_of_run(total_of: u64) -> Vec<(u64, u64)> {
    use crate::side::EngineSide;

    let (mut side, _) = paced_side();
    side.show_span([0.0, 0.0, 1.0, 1.0]);
    let first = side.progress().expect("a job in hand reports progress");
    assert_eq!(
        first.0, 0,
        "a job not started has not the whole job's samples to march"
    );
    assert_eq!(first.1, total_of, "the total is not the jobs' samples");
    let mut seen = vec![first];
    let mut frames = 0;
    while side.computing() {
        side.show_span([0.0, 0.0, 1.0, 1.0]);
        seen.extend(side.progress());
        frames += 1;
        assert!(frames < 1_000_000, "the march never finished");
    }
    seen
}

fn check_progress(total_of: u64) {
    let seen = progress_of_run(total_of);
    assert!(
        seen.windows(2).all(|w| w[0].0 <= w[1].0),
        "done went backwards: {seen:?}"
    );
    assert!(seen.iter().any(|&(d, t)| 0 < d && d < t), "never between");
}

#[test]
fn real_stepped_progress_runs_from_nothing_to_the_whole_job() {
    // The `N` x `N` quad's samples: the root quad is the one asked for first.
    check_progress((N * N) as u64);
    rejects("a total of another size", || check_progress(16));
}

fn check_share(share: usize, took: Duration, want: usize) {
    assert_eq!(next_share(share, took), want, "the share ignored the time");
}

#[test]
fn real_stepped_the_share_scales_to_the_frame_budget() {
    check_share(100, FRAME_BUDGET * 2, 50);
    check_share(100, FRAME_BUDGET / 2, 200);
    // A very quick poll grows the share by at most a factor.
    check_share(100, Duration::from_nanos(1), 200);
    // A share is never nothing.
    check_share(1, FRAME_BUDGET * 100, 1);
    rejects("a share that ignores the time", || {
        check_share(100, FRAME_BUDGET * 2, 100)
    });
    assert_eq!(Paced::new().share(), crate::real::paced::FIRST_SHARE);
}

/// A source paced on earlier work starts the next job on the first share.
fn check_share_resets(claim_before_submit: bool) {
    use crate::real::paced::FIRST_SHARE;
    use engine::quadtree::cache::QuadKey;
    use engine::quadtree::planner::{QuadSource, Request};

    let sim = sim_at(4.0);
    let quad = Quad::root(N);
    let request = Request {
        quad,
        sim: quad.sim(&sim),
        key: QuadKey::from(&sim, &quad, engine::quadtree::cache::Source::cpu()),
        checker: None,
    };
    let mut paced = Paced::starting_at(1000);
    if claim_before_submit {
        assert_eq!(paced.share(), FIRST_SHARE, "the share is not the first");
    }
    paced.submit(&request);
    assert_eq!(
        paced.share(),
        FIRST_SHARE,
        "a job on an idle source kept the old share"
    );
}

#[test]
fn real_stepped_a_job_on_an_idle_source_is_paced_afresh() {
    check_share_resets(false);
    rejects("the share claimed to be the first before the job", || {
        check_share_resets(true)
    });
}
