//! Refined play on the real engine: the playhead goes forward one landing at a time, the view refined and settled at
//! each. The side follows a source that keeps its marches, 16 texels a quad on a 24 px figure (`MAX_REL_DEPTH`
//! 1: the root and level 1), one copy beside each quad, the horizon 8, `Δ_sync = 1/8`; on the CPU's march, and on the GPU
//! survey's lanes on the host, the backend the GPU source runs; each on worker threads, landings 1 to 4, and as the page
//! runs it, paced on the calling thread, landings 1 and 2. Pass criteria, written before the first run:
//!
//! - **`refined_play_continues_each_quads_march`.** At every landing after the first, no march is begun for a quad copy
//!   whose quad the live tree held before the playhead moved, and all ten quad copies (1 + 4 quads, 2 copies) went on
//!   from a kept march. Control: the source told to keep only the marches a pass asks for.
//! - **`refined_play_gives_the_march_from_zeros_records_and_tree`.** Against the side whose source keeps only what a pass
//!   asks for, whose quads below the root march from 0: at every landing the tree, the quads drawn and all ten bodies the
//!   cache holds there are equal. At the last landing the quads drawn are, byte for byte, the backend's own march from
//!   0. Control: a kept march that delivers the landing before's records.

use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use engine::checkerboard::Checker;
use engine::contract::interface::EngineInterface;
use engine::contract::set_field::{Edit, SetField, SimField};
use engine::contract::sim_config::{Horizon, SimConfig};
use engine::field::{Cancel, Cpu, Field, FieldBackend, FieldError, Kept, Step, Stored};
use engine::field_service::Body;
use engine::quadtree::adaptive::Tree;
use engine::quadtree::cache::QuadKey;
use engine::quadtree::device::Device;
use engine::quadtree::gpu::{OnCpu, SurveyField};
use engine::quadtree::march::{Stepped, Threaded};
use engine::quadtree::planner::{Delivery, JobId, MarchCount, QuadSource, Request};
use engine::quadtree::QuadAddress;

use super::support::rejects_with;
use crate::explore::time::playhead_edit;
use crate::layout::Placement;
use crate::real::paced::Paced;
use crate::real::{start, RealCanvas};
use crate::side::{EngineSide, FigureView, PlannerControls, RealSide};

const N: usize = 16;

/// A kept march asked on to a landing: its quad's sim key, its copy and where it stood, `None` where it is begun.
type Asked = (SimConfig, u32, Option<u32>);

/// `inner`, recording what each kept march is asked; `stale`, a march gone on delivers the landing before's records.
struct Recorder {
    inner: Box<dyn FieldBackend>,
    stale: bool,
    asked: Arc<Mutex<Vec<Asked>>>,
}

struct Watched {
    inner: Box<dyn Kept>,
    quad: (SimConfig, u32),
    last: Option<Stored>,
    /// The landing a [`Kept::step`] is part way through.
    stepping: Option<Option<u32>>,
    stale: bool,
    asked: Arc<Mutex<Vec<Asked>>>,
}

impl Watched {
    fn ask(&self) {
        let (sim, copy) = self.quad.clone();
        self.asked
            .lock()
            .expect("the record")
            .push((sim, copy, self.inner.stands()));
    }

    fn give(&mut self, stored: Option<Stored>) -> Option<Stored> {
        let before = std::mem::replace(&mut self.last, stored.clone());
        match (stored, before) {
            (Some(at), Some(before)) if self.stale => Some(Stored {
                read: at.read,
                ..before
            }),
            (stored, _) => stored,
        }
    }
}

impl Kept for Watched {
    fn stands(&self) -> Option<u32> {
        self.inner.stands()
    }

    fn top(&self) -> u32 {
        self.inner.top()
    }

    fn to_checkered(
        &mut self,
        landing: Option<u32>,
        checker: Option<Checker>,
        cancel: &Cancel,
    ) -> Result<Option<Stored>, FieldError> {
        self.ask();
        let stored = self.inner.to_checkered(landing, checker, cancel)?;
        Ok(self.give(stored))
    }

    fn step(
        &mut self,
        landing: Option<u32>,
        checker: Option<Checker>,
        work: u64,
        cancel: &Cancel,
    ) -> Result<Step, FieldError> {
        if self.stepping.replace(landing) != Some(landing) {
            self.ask();
        }
        let mut step = self.inner.step(landing, checker, work, cancel)?;
        if step.stored.is_some() {
            self.stepping = None;
            step.stored = self.give(step.stored.take());
        }
        Ok(step)
    }

    fn texels(&self) -> &[u32] {
        self.inner.texels()
    }

    fn marched(&self) -> usize {
        self.inner.marched()
    }

    fn bytes(&self) -> usize {
        self.inner.bytes()
    }
}

impl FieldBackend for Recorder {
    fn field(&self, sim: &SimConfig, size: [usize; 2]) -> Result<Field, FieldError> {
        self.inner.field(sim, size)
    }

    fn stored_at(
        &self,
        sim: &SimConfig,
        size: [usize; 2],
        copy: u32,
        landing: Option<u32>,
        cancel: &Cancel,
    ) -> Result<Option<Stored>, FieldError> {
        self.inner.stored_at(sim, size, copy, landing, cancel)
    }

    fn kept(
        &self,
        sim: &SimConfig,
        size: [usize; 2],
        copy: u32,
    ) -> Option<Result<Box<dyn Kept>, FieldError>> {
        let kept = self.inner.kept(sim, size, copy)?;
        Some(kept.map(|inner| {
            Box::new(Watched {
                inner,
                quad: (sim.clone(), copy),
                last: None,
                stepping: None,
                stale: self.stale,
                asked: Arc::clone(&self.asked),
            }) as Box<dyn Kept>
        }))
    }
}

/// `inner`, whose finished jobs are handed over once none is still marching: what the side cancels, and so which copies
/// a quad is decided from, does not depend on which worker finishes first. Don't compare two sides' trees without it: the
/// camera splits a quad when its copy 0 lands, and cancels its copy 1 where that is still marching.
pub(super) struct InStep<S = Threaded> {
    inner: S,
    held: Vec<Delivery>,
}

impl<S: QuadSource> InStep<S> {
    pub(super) fn new(inner: S) -> Self {
        Self {
            inner,
            held: Vec::new(),
        }
    }
}

impl<S: QuadSource> QuadSource for InStep<S> {
    fn submit(&mut self, request: &Request) -> JobId {
        self.inner.submit(request)
    }

    fn poll(&mut self, budget: usize) -> Vec<Delivery> {
        self.held.extend(self.inner.poll(usize::MAX));
        if self.inner.busy() {
            return Vec::new();
        }
        self.held.sort_by_key(|d| d.job);
        self.held.drain(..budget.min(self.held.len())).collect()
    }

    fn cancel(&mut self, job: JobId) {
        self.held.retain(|d| d.job != job);
        self.inner.cancel(job);
    }

    fn busy(&self) -> bool {
        self.inner.busy() || !self.held.is_empty()
    }

    fn device(&self) -> Device {
        self.inner.device()
    }

    fn keep(&mut self, wanted: &[QuadKey]) {
        self.inner.keep(wanted);
    }

    fn marched(&mut self) -> MarchCount {
        self.inner.marched()
    }
}

/// Which backend marches, on worker threads or paced on the calling thread.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum On {
    Cpu,
    Survey,
    PagedCpu,
    PagedSurvey,
}

impl On {
    /// The landings played: on one thread the march from 0 of ten bodies a landing is most of the test's time.
    fn landings(self) -> u32 {
        match self {
            On::Cpu | On::Survey => 4,
            On::PagedCpu | On::PagedSurvey => 2,
        }
    }

    fn backend(self) -> Box<dyn FieldBackend> {
        match self {
            On::Cpu | On::PagedCpu => Box::new(Cpu),
            On::Survey | On::PagedSurvey => Box::new(SurveyField::new(OnCpu)),
        }
    }
}

/// A side's arms: as shipped, its source keeping only what a pass asks for, and a kept march that delivers stale records.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Arm {
    Shipped,
    AskedOnly,
    Stale,
}

/// The side settled at one landing.
struct Landed {
    landing: u32,
    /// The quads the live tree held before the playhead moved here.
    before: Vec<SimConfig>,
    asked: Vec<Asked>,
    tree: Option<Tree>,
    /// Every body the cache holds at the landing, by address and copy, each its payload bytes.
    bodies: Vec<((QuadAddress, u32), Vec<u8>)>,
    drawn: Vec<(SimConfig, Vec<u8>)>,
}

fn payload_bytes(body: &Body) -> Vec<u8> {
    match body {
        Body::Stored(s) => {
            let b = s.bytes();
            [b.simstate, b.word, b.ic].concat()
        }
        Body::Outcomes { .. } => panic!("a body with no records"),
    }
}

fn play(on: On, arm: Arm) -> Vec<Landed> {
    let (sim, render) = start();
    let canvas = Arc::new(
        RealCanvas::open(&Field {
            size: [2, 2],
            outcomes: vec![Default::default(); 4],
        })
        .expect("a GPU adapter for the real canvas"),
    );
    let asked = Arc::new(Mutex::new(Vec::new()));
    let backend = Recorder {
        inner: on.backend(),
        stale: arm == Arm::Stale,
        asked: Arc::clone(&asked),
    };
    let side = RealSide::with_canvas(sim, render, canvas);
    let backend = Arc::new(backend);
    let mut side = match on {
        On::Cpu | On::Survey => side.following(InStep::new(Threaded::with_workers(backend, 2))),
        On::PagedCpu | On::PagedSurvey => {
            let begun = Instant::now();
            side.following(InStep::new(Paced::over(
                Stepped::over(backend, Device::Cpu, 32),
                move || begun.elapsed(),
            )))
        }
    };
    if arm == Arm::AskedOnly {
        side = side.keeping_the_asked_only();
    }
    side.set_quad_resolution(N);
    side.set_copies(1);
    side.set_planner(PlannerControls {
        foveation: false,
        focus_weight: 1.0,
        stand_in: false,
        gpu: false,
        time: 0.0,
        motion: false,
        refine: true,
        max_rel_depth: 1,
        frame_budget_ms: None,
    });
    side.figure_view(FigureView {
        size: [24, 24],
        placement: Placement {
            centre: [0.0, 0.0],
            half: [0.5, 0.5],
        },
        clip: [0, 0, 24, 24],
        background: [0, 0, 0],
    });
    side.engine().set_field(SetField {
        edit: Edit::Sim(SimField::Horizon(Horizon::at(8.0))),
        no_history: false,
    });
    (1..=on.landings())
        .map(|landing| {
            let before = side.live_tree().0;
            side.engine()
                .set_field(playhead_edit(f64::from(landing) / 8.0));
            let end = Instant::now() + Duration::from_secs(300);
            loop {
                side.show_span([0.0, 0.0, 1.0, 1.0]);
                let settled = side.refinement().is_some_and(|r| r.settled());
                if settled && !side.computing() && side.drawn_landing() == Some(Some(landing)) {
                    break;
                }
                assert!(
                    Instant::now() < end,
                    "landing {landing} never settled: {:?}",
                    side.refinement()
                );
                std::thread::sleep(Duration::from_millis(1));
            }
            let mut bodies: Vec<_> = side
                .bodies_at(Some(landing))
                .iter()
                .map(|(k, b)| ((k.address, k.copy), payload_bytes(b)))
                .collect();
            bodies.sort_by_key(|((a, copy), _)| (a.level, a.j, a.i, *copy));
            Landed {
                landing,
                before,
                asked: std::mem::take(&mut *asked.lock().expect("the record")),
                tree: side.live_tree().1,
                bodies,
                drawn: side
                    .drawn_bodies()
                    .iter()
                    .map(|(sim, b)| (sim.clone(), payload_bytes(b)))
                    .collect(),
            }
        })
        .collect()
}

/// The shipped side's run and the asked-only side's, each played once.
fn runs(on: On) -> &'static [Vec<Landed>; 2] {
    static RUNS: [OnceLock<[Vec<Landed>; 2]>; 4] = [const { OnceLock::new() }; 4];
    RUNS[on as usize].get_or_init(|| [play(on, Arm::Shipped), play(on, Arm::AskedOnly)])
}

fn check_continues(run: &[Landed]) {
    for l in run.iter().filter(|l| l.landing > 1) {
        let (begun, gone_on): (Vec<_>, Vec<_>) =
            l.asked.iter().partition(|(_, _, from)| from.is_none());
        let restarted = begun
            .iter()
            .filter(|(sim, _, _)| l.before.contains(sim))
            .count();
        println!(
            "landing {}: {} quads held before; {} jobs gone on, {} begun new to the tree, {restarted} begun again",
            l.landing,
            l.before.len(),
            gone_on.len(),
            begun.len() - restarted
        );
        assert_eq!(
            restarted, 0,
            "quad copies the tree held before landing {} marched from 0",
            l.landing
        );
        assert_eq!(
            gone_on.len(),
            10,
            "landing {}: the jobs gone on from a kept march",
            l.landing
        );
    }
}

fn check_same(on: On, run: &[Landed], from_zero: &[Landed]) {
    assert_eq!(run.len(), from_zero.len());
    for (a, b) in run.iter().zip(from_zero) {
        assert_eq!(a.drawn.len(), 4, "landing {}: the quads drawn", a.landing);
        assert_eq!(a.bodies.len(), 10, "landing {}: the bodies held", a.landing);
        assert!(
            a.bodies == b.bodies,
            "landing {}: a body differs from the march from 0's",
            a.landing
        );
        assert!(a.tree == b.tree, "landing {}: the tree differs", a.landing);
        assert!(
            a.drawn == b.drawn,
            "landing {}: the picture's quads differ",
            a.landing
        );
    }
    let last = run.last().expect("a landing");
    let backend = on.backend();
    for (sim, bytes) in &last.drawn {
        let own = backend
            .stored_at(sim, [N; 2], 0, Some(last.landing), &Cancel::new())
            .expect("the quad's march")
            .expect("a march nothing cancelled");
        assert!(
            *bytes == payload_bytes(&Body::Stored(own)),
            "a quad drawn is not the backend's own march from 0"
        );
    }
}

fn continues_on(on: On) {
    let [shipped, asked_only] = runs(on);
    check_continues(shipped);
    rejects_with(
        "the source keeping only the marches a pass asks for",
        "marched from 0",
        || check_continues(asked_only),
    );
}

#[test]
fn refined_play_continues_each_quads_march() {
    continues_on(On::Cpu);
}

#[test]
fn refined_play_continues_each_quads_march_on_the_survey() {
    continues_on(On::Survey);
}

#[test]
fn refined_play_continues_each_quads_march_on_the_page() {
    continues_on(On::PagedCpu);
}

#[test]
fn refined_play_continues_each_quads_march_on_the_page_by_the_survey() {
    continues_on(On::PagedSurvey);
}

fn same_on(on: On) {
    let [shipped, asked_only] = runs(on);
    check_same(on, shipped, asked_only);
    rejects_with(
        "a kept march that delivers the landing before's records",
        "a body differs from the march from 0's",
        || check_same(on, &play(on, Arm::Stale), asked_only),
    );
}

#[test]
fn refined_play_gives_the_march_from_zeros_records_and_tree() {
    same_on(On::Cpu);
}

#[test]
fn refined_play_gives_the_march_from_zeros_records_and_tree_on_the_survey() {
    same_on(On::Survey);
}

#[test]
fn refined_play_gives_the_march_from_zeros_records_and_tree_on_the_page() {
    same_on(On::PagedCpu);
}

#[test]
fn refined_play_gives_the_march_from_zeros_records_and_tree_on_the_page_by_the_survey() {
    same_on(On::PagedSurvey);
}
