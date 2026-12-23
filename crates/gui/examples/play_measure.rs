//! What refined playback costs a landing, through the window's own side: the app's start view on a 1024² figure, `N =
//! 64`, `E = 3` (High's four planes), refining on, `Δ_sync = 1/8`, horizon 38, the CPU's march on 4 workers. A
//! measurement: it reports and never fails on a number.
//!
//! The playhead goes to landings 1, 2, … in turn, and each is played until the tree is settled and every quad of it is
//! held. Reported a landing: the wall time from the playhead's arrival until then, the side's own frame call (its p50),
//! the jobs begun new (a quad copy never marched before), begun again and gone on, the landings marched, and the marches
//! kept with their bytes. Then the p50 of the wall time over an early and a late window of landings.
//!
//! `--in-step` hands the jobs over once none is still marching, so what the side cancels does not depend on which worker
//! finishes first, and prints a digest a landing of the settled tree's leaves (cell, quad shown, decision) and one of
//! every body delivered there: two builds with the same digests drew the same tree from the same records.
//!
//! Criteria, written before the run: no quad copy begins again; the late p50 at most 1.5× the early; the digests are
//! those of a build whose quads march from 0.
//!
//! `cargo run --release -p gui --example play_measure -- [--landings L] [--px P] [--copies E] [--in-step]`

use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use engine::contract::interface::EngineInterface;
use engine::contract::set_field::{Edit, SetField, SimField};
use engine::contract::sim_config::{Horizon, SimConfig};
use engine::field::{Cancel, Cpu, Field, FieldBackend, FieldError, Kept, Stored};
use engine::field_service::Body;
use engine::quadtree::cache::QuadKey;
use engine::quadtree::device::Device;
use engine::quadtree::march::Threaded;
use engine::quadtree::planner::{Delivery, JobId, MarchCount, QuadSource, Request};
use gui::explore::time::playhead_edit;
use gui::layout::Placement;
use gui::real::{start, RealCanvas};
use gui::side::{EngineSide, FigureView, PlannerControls, RealSide};

fn arg(name: &str, default: u32) -> u32 {
    let args: Vec<String> = std::env::args().collect();
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1))
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}

fn p50(mut v: Vec<f64>) -> f64 {
    v.sort_by(f64::total_cmp);
    v[v.len() / 2]
}

/// The CPU's march, recording the quad copies whose kept march it begins.
#[derive(Default)]
struct Begins(Arc<Mutex<Vec<String>>>);

impl FieldBackend for Begins {
    fn field(&self, sim: &SimConfig, size: [usize; 2]) -> Result<Field, FieldError> {
        Cpu.field(sim, size)
    }

    fn stored_at(
        &self,
        sim: &SimConfig,
        size: [usize; 2],
        copy: u32,
        landing: Option<u32>,
        cancel: &Cancel,
    ) -> Result<Option<Stored>, FieldError> {
        Cpu.stored_at(sim, size, copy, landing, cancel)
    }

    fn kept(
        &self,
        sim: &SimConfig,
        size: [usize; 2],
        copy: u32,
    ) -> Option<Result<Box<dyn Kept>, FieldError>> {
        self.0
            .lock()
            .expect("the record")
            .push(format!("{copy} {sim:?}"));
        Cpu.kept(sim, size, copy)
    }
}

/// The march's source, recording a hash of each body it delivers; `in_step`, handing jobs over once none is marching.
struct Watched {
    inner: Threaded,
    in_step: bool,
    held: Vec<Delivery>,
    asked: HashMap<JobId, String>,
    delivered: Arc<Mutex<Vec<(String, u64)>>>,
}

fn hash(x: impl Hash) -> u64 {
    let mut h = DefaultHasher::new();
    x.hash(&mut h);
    h.finish()
}

impl QuadSource for Watched {
    fn submit(&mut self, request: &Request) -> JobId {
        let job = self.inner.submit(request);
        let k = &request.key;
        self.asked
            .insert(job, format!("{:?} {} {:?}", k.address, k.copy, k.landing));
        job
    }

    fn poll(&mut self, budget: usize) -> Vec<Delivery> {
        if !self.in_step {
            return self.inner.poll(budget);
        }
        self.held.extend(self.inner.poll(usize::MAX));
        if self.inner.busy() {
            return Vec::new();
        }
        self.held.sort_by_key(|d| d.job);
        let out: Vec<Delivery> = self.held.drain(..budget.min(self.held.len())).collect();
        for d in &out {
            if let Ok(Body::Stored(s)) = &d.result {
                let b = s.bytes();
                self.delivered
                    .lock()
                    .expect("the record")
                    .push((self.asked[&d.job].clone(), hash((b.simstate, b.word, b.ic))));
            }
        }
        out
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

fn main() {
    let in_step = std::env::args().any(|a| a == "--in-step");
    let (landings, px, copies) = (arg("--landings", 8), arg("--px", 1024), arg("--copies", 3));
    let (sim, render) = start();
    let canvas = Arc::new(
        RealCanvas::open(&Field {
            size: [2, 2],
            outcomes: vec![Default::default(); 4],
        })
        .expect("a GPU adapter for the real canvas"),
    );
    let backend = Begins::default();
    let begun = Arc::clone(&backend.0);
    let delivered = Arc::new(Mutex::new(Vec::new()));
    let mut side = RealSide::with_canvas(sim, render, canvas).following(Watched {
        inner: Threaded::with_workers(Arc::new(backend), 4),
        in_step,
        held: Vec::new(),
        asked: HashMap::new(),
        delivered: Arc::clone(&delivered),
    });
    side.set_quad_resolution(64);
    side.set_copies(copies);
    side.set_planner(PlannerControls {
        foveation: false,
        focus_weight: 1.0,
        stand_in: false,
        gpu: false,
        time: 0.0,
        motion: false,
        dragging: false,
        refine: true,
        max_rel_depth: gui::windows::quality::tier_settings(gui::windows::quality::AUTO_TIER)
            .max_rel_depth,
        frame_budget_ms: None,
    });
    side.figure_view(FigureView {
        size: [px, px],
        placement: Placement {
            centre: [0.0, 0.0],
            half: [0.5, 0.5],
        },
        clip: [0, 0, px, px],
        background: [0, 0, 0],
    });
    side.engine().set_field(SetField {
        edit: Edit::Sim(SimField::Horizon(Horizon::at(38.0))),
        no_history: false,
    });
    let mut seen = HashSet::new();
    let mut walls = Vec::new();
    let mut totals = [0u64; 4];
    for landing in 1..=landings {
        side.engine()
            .set_field(playhead_edit(f64::from(landing) / 8.0));
        let arrived = Instant::now();
        let mut frames = Vec::new();
        let (mut gone_on, mut marched, mut kept, mut bytes) = (0, 0, 0, 0);
        loop {
            let begun = Instant::now();
            side.show_span([0.0, 0.0, 1.0, 1.0]);
            frames.push(begun.elapsed().as_secs_f64() * 1e3);
            if let Some(m) = side.marched() {
                gone_on += m.continued;
                marched += m.landings;
                (kept, bytes) = (m.kept, m.kept_bytes);
            }
            if side.refinement().is_some_and(|r| r.settled())
                && !side.computing()
                && side.drawn_landing() == Some(Some(landing))
            {
                break;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        let wall = arrived.elapsed().as_secs_f64() * 1e3;
        walls.push(wall);
        let begun = std::mem::take(&mut *begun.lock().expect("the record"));
        let all = begun.len() as u64;
        let new = begun.into_iter().filter(|b| seen.insert(b.clone())).count() as u64;
        for (t, x) in totals.iter_mut().zip([new, all - new, gone_on, marched]) {
            *t += x;
        }
        println!(
            "landing {landing:>3}: {wall:>9.1} ms · side call p50 {:.2} ms · begun new {new}, begun again {}, gone on \
             {gone_on} · landings marched {marched} · kept {kept}, {:.1} MiB",
            p50(frames),
            all - new,
            bytes as f64 / f64::from(1u32 << 20)
        );
        if in_step {
            let mut bodies = std::mem::take(&mut *delivered.lock().expect("the record"));
            bodies.sort();
            let mut leaves: Vec<String> = side.quad_overlay().map_or(Vec::new(), |o| {
                let leaf = |q: &gui::side::OverlayQuad| format!("{:?} {:?}", q.address, q.leaf);
                o.quads.iter().map(leaf).collect()
            });
            leaves.sort();
            println!(
                "  tree of {} cells {:016x} · {} bodies {:016x}",
                leaves.len(),
                hash(&leaves),
                bodies.len(),
                hash(&bodies)
            );
        }
    }
    let [new, again, gone_on, marched] = totals;
    println!(
        "all: begun new {new}, begun again {again}, gone on {gone_on}, landings marched {marched}"
    );
    // Landing 1 makes the tree; the rest split in two windows of a third each.
    let rest = &walls[1.min(walls.len() - 1)..];
    let third = rest.len().div_ceil(3);
    let (early, late) = (
        p50(rest[..third].to_vec()),
        p50(rest[rest.len() - third..].to_vec()),
    );
    println!(
        "landing wall time, p50: first {third} after landing 1 {early:.1} ms, last {third} {late:.1} ms, {:.2}×",
        late / early
    );
}
