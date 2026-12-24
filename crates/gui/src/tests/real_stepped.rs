//! The browser's march in the real side: the stepped source, paced to the frame, behind the same planner as the
//! desktop's. The source's own properties (bits, cancel, budget, progress) are `engine`'s `quadtree::march` tests. Pass
//! criteria, written before the runs:
//!
//! - A side that follows the paced march, polled once a frame by the planner's pass, ends on the quad's field at `N`
//!   bit for bit, a zoom in starts no job, a pan to the next quad does, and an edit of the horizon does. Control: the
//!   pan claimed to start none.
//! - The progress the side reports runs from nothing to the whole job: it never goes down within a job and passes
//!   through a part of it. Control: a total of another size.
//! - No poll passes the frame's budget by more than one step, whatever a landing costs: a clock that counts 20 µs a
//!   landing marched, a quad gone on one landing a poll at a time and then begun again from 0 at landing 400, and every
//!   poll takes at most the budget and one texel's march from 0 (8 ms); and a poll with work left spends the budget.
//!   Control: a source that sizes one step on what the last cost, whose first poll of the march from 0 stalls.
//! - What the planner tells the source to keep reaches the march, and what the march counts reaches the planner. Control:
//!   a source that forwards neither.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use engine::contract::interface::EngineInterface;
use engine::contract::set_field::{Edit, SetField, SimField};
use engine::contract::sim_config::Horizon;
use engine::field::{Cpu, Field, FieldBackend};
use engine::quadtree::cache::{QuadKey, Source};
use engine::quadtree::device::Device;
use engine::quadtree::planner::{Delivery, JobId, MarchCount, QuadSource, Request};
use engine::quadtree::Quad;

use super::support::{rejects, rejects_with};
use crate::real::paced::{Paced, FRAME_BUDGET};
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

/// A landing's cost by the test's clock.
const LANDING: Duration = Duration::from_micros(20);

/// A source of one quad's 4 096 texels whose work advances a clock by [`LANDING`] a unit: a texel's march is never split,
/// and a poll marches texels until `share` is spent, as [`engine::quadtree::march::Stepped`] does.
struct Counted {
    clock: Rc<Cell<Duration>>,
    /// The landings each texel of a job marches, and the texels left, oldest job first.
    jobs: Vec<(u64, u64)>,
    /// The landings a texel of the next job marches.
    landings: Rc<Cell<u64>>,
    share: u64,
    kept: Rc<Cell<usize>>,
}

const TEXELS: u64 = 4096;

impl QuadSource for Counted {
    fn submit(&mut self, _: &Request) -> JobId {
        self.jobs.push((self.landings.get(), TEXELS));
        JobId(0)
    }
    fn poll(&mut self, _: usize) -> Vec<Delivery> {
        let mut spent = 0;
        while let Some((landings, left)) = self.jobs.first_mut() {
            if spent > 0 && spent >= self.share {
                break;
            }
            spent += *landings;
            self.clock
                .set(self.clock.get() + LANDING * *landings as u32);
            *left -= 1;
            if *left == 0 {
                self.jobs.remove(0);
            }
        }
        Vec::new()
    }
    fn cancel(&mut self, _: JobId) {}
    fn busy(&self) -> bool {
        !self.jobs.is_empty()
    }
    fn progress(&self) -> Option<(u64, u64)> {
        self.jobs.first().map(|j| (TEXELS - j.1, TEXELS))
    }
    fn device(&self) -> Device {
        Device::Cpu
    }
    fn keep(&mut self, wanted: &[QuadKey]) {
        self.kept.set(wanted.len());
    }
    fn marched(&mut self) -> MarchCount {
        MarchCount {
            kept: self.kept.get(),
            ..MarchCount::default()
        }
    }
}

fn request() -> Request {
    let sim = sim_at(4.0);
    let quad = Quad::root(N);
    Request {
        quad,
        sim: quad.sim(&sim),
        key: QuadKey::from(&sim, &quad, Source::cpu()),
        checker: None,
    }
}

/// The page's source as `paced` makes it from a [`Counted`] and its clock: each poll's time over a job gone on by one
/// landing and one begun again from 0 at landing 400.
fn check_never_stalls(paced: impl Fn(Counted, Rc<Cell<Duration>>) -> Box<dyn QuadSource>) {
    let clock = Rc::new(Cell::new(Duration::ZERO));
    let landings = Rc::new(Cell::new(1));
    let counted = Counted {
        clock: Rc::clone(&clock),
        jobs: Vec::new(),
        landings: Rc::clone(&landings),
        share: 32,
        kept: Rc::default(),
    };
    let mut source = paced(counted, Rc::clone(&clock));
    let most = FRAME_BUDGET + LANDING * 400;
    for from_zero in [1, 400] {
        landings.set(from_zero);
        source.submit(&request());
        while source.busy() {
            let begun = clock.get();
            source.poll(1);
            let took = clock.get() - begun;
            assert!(took <= most, "a poll of {took:?} stalls the page");
            assert!(
                !source.busy() || took >= FRAME_BUDGET,
                "a poll of {took:?} left its budget unspent"
            );
        }
    }
}

/// A source that marches as many texels a poll as the last poll's cost says fit the budget.
struct Calibrated {
    inner: Counted,
    clock: Rc<Cell<Duration>>,
    texels: u64,
}

impl QuadSource for Calibrated {
    fn submit(&mut self, request: &Request) -> JobId {
        self.inner.submit(request)
    }
    fn poll(&mut self, budget: usize) -> Vec<Delivery> {
        let landings = self.inner.jobs.first().map_or(1, |j| j.0);
        self.inner.share = self.texels * landings;
        let begun = self.clock.get();
        let out = self.inner.poll(budget);
        let took = (self.clock.get() - begun).as_secs_f64();
        self.texels = (self.texels as f64 * FRAME_BUDGET.as_secs_f64() / took).max(1.0) as u64;
        out
    }
    fn cancel(&mut self, _: JobId) {}
    fn busy(&self) -> bool {
        self.inner.busy()
    }
    fn device(&self) -> Device {
        self.inner.device()
    }
}

#[test]
fn real_stepped_no_poll_stalls_the_page() {
    check_never_stalls(|inner, clock| Box::new(Paced::over(inner, move || clock.get())));
    rejects_with(
        "a step sized on the last one's cost",
        "stalls the page",
        || {
            check_never_stalls(|inner, clock| {
                Box::new(Calibrated {
                    inner,
                    clock,
                    texels: 500,
                })
            })
        },
    );
}

fn check_forwards(source: &mut dyn QuadSource) {
    let key = request().key;
    source.keep(&[key.clone(), key]);
    assert_eq!(
        source.marched().kept,
        2,
        "the keep did not reach the march, or its count did not come back"
    );
}

#[test]
fn real_stepped_the_keep_reaches_the_march() {
    let counted = || Counted {
        clock: Rc::default(),
        jobs: Vec::new(),
        landings: Rc::default(),
        share: 1,
        kept: Rc::default(),
    };
    check_forwards(&mut Paced::over(counted(), || Duration::ZERO));
    rejects_with("a source that forwards neither", "did not reach", || {
        check_forwards(&mut Calibrated {
            inner: counted(),
            clock: Rc::default(),
            texels: 1,
        })
    });
}
