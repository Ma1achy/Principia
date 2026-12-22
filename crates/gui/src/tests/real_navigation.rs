//! Navigation on the real side: what each gesture reuses of the quads computed and what it marches. The gestures are the
//! app's own routes (`navigate`, `dispatch` and the panel's edits through `Out::sends`), a frame every 16 ms while one
//! lasts, then at rest until every quad is in; the quads are the CPU march's, at 16 texels, a horizon of 4 and one level
//! of refinement.

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui;
use engine::contract::interface::EngineInterface;
use engine::contract::set_field::{Edit, SetField, SimField};
use engine::contract::sim_config::{ChartId, Horizon, SimConfig};
use engine::field::{Cpu, Field};
use engine::lock::point;
use engine::outcome_presets::Preset;
use engine::quadtree::cache::QuadKey;
use engine::quadtree::device::Device;
use engine::quadtree::march::Threaded;
use engine::quadtree::planner::{Delivery, JobId, MarchCount, QuadSource, Request};

use crate::explore::manifold_view::{curved_tilt, lock, navigate, Out, Scratch};
use crate::layout::Placement;
use crate::real::{start, RealCanvas};
use crate::side::{EngineSide, FigureView, PlannerControls, RealSide};

const N: usize = 16;
/// The figure, in points: what a drag is read against.
const FIGURE: egui::Vec2 = egui::vec2(480.0, 480.0);

/// What a quad copy computes, whatever anchor and address named it: the chart, the starts at the quad's corners to nine
/// decimals, and the rest of the march's key.
fn computes(key: &QuadKey) -> String {
    let sim = key.sim.config();
    let quad = engine::quadtree::Quad {
        address: key.address,
        n: key.n,
    };
    let window = quad.sim(sim).chart.window;
    let nine = |x: f64| format!("{:.9}", x + 0.0).replace("-0.000000000", "0.000000000");
    let corners: Vec<String> = [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0)]
        .iter()
        .flat_map(|&(s, t)| {
            let [u, v] = window.at(s, t);
            match sim.chart.id {
                ChartId::Latent => point(&sim.plane, u, v).map(nine).to_vec(),
                _ => vec![nine(u), nine(v)],
            }
        })
        .collect();
    format!(
        "{:?} {:?} {:?} {} {} {corners:?}",
        sim.chart.id, sim.horizon, key.landing, key.n, key.copy
    )
}

/// The quads asked for, and those delivered, each by what it computes.
#[derive(Default)]
struct Log {
    asked: Vec<String>,
    delivered: BTreeSet<String>,
}

/// The real march, its requests and deliveries logged.
struct Logged {
    march: Threaded,
    jobs: Vec<(JobId, String)>,
    log: Arc<Mutex<Log>>,
}

impl QuadSource for Logged {
    fn submit(&mut self, request: &Request) -> JobId {
        let job = self.march.submit(request);
        let what = computes(&request.key);
        self.jobs.push((job, what.clone()));
        self.log.lock().expect("the log").asked.push(what);
        job
    }
    fn poll(&mut self, budget: usize) -> Vec<Delivery> {
        let done = self.march.poll(budget);
        for d in &done {
            if let Some(at) = self.jobs.iter().position(|(j, _)| *j == d.job) {
                let what = self.jobs.swap_remove(at).1;
                self.log.lock().expect("the log").delivered.insert(what);
            }
        }
        done
    }
    fn cancel(&mut self, job: JobId) {
        self.jobs.retain(|(j, _)| *j != job);
        self.march.cancel(job);
    }
    fn busy(&self) -> bool {
        self.march.busy()
    }
    fn device(&self) -> Device {
        self.march.device()
    }
    fn progress(&self) -> Option<(u64, u64)> {
        self.march.progress()
    }
    fn keep(&mut self, wanted: &[QuadKey]) {
        self.march.keep(wanted)
    }
    fn marched(&mut self) -> MarchCount {
        self.march.marched()
    }
}

/// What a gesture asked for: quads never computed before, and quads computed again though an equal one was delivered;
/// and how many of the quads shown at rest were not asked for by it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Cost {
    new: usize,
    again: usize,
    reused: usize,
    shown: usize,
}

struct Rig {
    side: RealSide,
    log: Arc<Mutex<Log>>,
    scratch: Scratch,
    time: f64,
}

impl Rig {
    fn new(mut sim: SimConfig) -> Self {
        let (_, render) = start();
        sim.horizon = Horizon::at(4.0);
        let canvas = Arc::new(
            RealCanvas::open(&Field {
                size: [2, 2],
                outcomes: vec![Default::default(); 4],
            })
            .expect("a GPU adapter for the real canvas"),
        );
        let log = Arc::new(Mutex::new(Log::default()));
        let mut side = RealSide::with_canvas(sim, render, canvas).following(Logged {
            march: Threaded::new(Arc::new(Cpu)),
            jobs: Vec::new(),
            log: log.clone(),
        });
        side.set_quad_resolution(N);
        let size = [FIGURE.x as u32, FIGURE.y as u32];
        side.figure_view(FigureView {
            size,
            placement: Placement {
                centre: [0.0, 0.0],
                half: [1.0, 1.0],
            },
            clip: [0, 0, size[0], size[1]],
            background: [0, 0, 0],
        });
        let mut rig = Rig {
            side,
            log,
            scratch: Scratch::default(),
            time: 0.0,
        };
        rig.settle();
        rig
    }

    fn sim(&mut self) -> SimConfig {
        self.side.engine().snapshot().sim
    }

    fn frame(&mut self) {
        self.time += 0.016;
        self.side.set_planner(PlannerControls {
            foveation: true,
            focus_weight: 1.0,
            stand_in: false,
            gpu: false,
            time: self.time,
            motion: true,
            refine: true,
            max_rel_depth: 1,
            frame_budget_ms: None,
        });
        self.side.show_span([0.0, 0.0, 1.0, 1.0]);
    }

    /// Frames past the debounce, until every quad of the view is in and drawn.
    fn settle(&mut self) {
        self.time += 1.0;
        let end = Instant::now() + Duration::from_secs(120);
        loop {
            self.frame();
            if !self.side.computing() {
                break;
            }
            assert!(Instant::now() < end, "the view was never computed");
            std::thread::sleep(Duration::from_millis(1));
        }
        self.frame();
    }

    /// The panel's sends of one frame, as the app writes them, then the frame.
    fn send(&mut self, ask: impl FnOnce(&SimConfig, &mut Scratch, &mut Out)) {
        let sim = self.sim();
        let mut out = Out::default();
        ask(&sim, &mut self.scratch, &mut out);
        for edit in out.sends(&sim).into_iter().flatten() {
            self.side.engine().set_field(edit);
        }
        self.frame();
    }

    fn set(&mut self, field: SimField) {
        self.send(|_, _, out| {
            out.send_edit(SetField {
                edit: Edit::Sim(field),
                no_history: false,
            })
        });
    }

    /// A drag of `(x, y)` figure widths, right and up, over eight frames.
    fn drag(&mut self, x: f32, y: f32) {
        for _ in 0..8 {
            self.send(|sim, _, out| {
                let step = egui::vec2(x * FIGURE.x / 8.0, -y * FIGURE.y / 8.0);
                out.send_edit(navigate::pan(&sim.plane, step, FIGURE));
            });
        }
    }

    /// The wheel by `notches` eighths of an octave about `at`.
    fn wheel(&mut self, notches: i32, at: (f64, f64)) {
        for _ in 0..notches.abs() {
            self.send(|sim, _, out| {
                let octaves = 0.125 * f64::from(notches.signum());
                out.send_command(navigate::zoom_at(&sim.plane, octaves, at))
            });
        }
    }

    /// The Tilt section's `τ₁` and `γ` moved by `degrees`, on the latent chart, or the curved chart's `τ₁`.
    fn tilt(&mut self, tau1: f64, gamma: f64) {
        self.send(|sim, _, out| {
            let edit = if sim.chart.id == ChartId::Latent {
                let from = crate::explore::manifold_view::View::read(sim);
                let mut to = crate::explore::manifold_view::tilt::Angles::read(sim);
                to.tau1 += tau1;
                to.gamma += gamma;
                crate::dispatch::one(&sim.plane, crate::dispatch::Class::Tilt { from, to })
            } else {
                let tilt = engine::contract::sim_config::ChartTilt {
                    tau1: sim.chart.id.tilt().map_or(0.0, |t| t.tau1) + tau1,
                    tau2: 0.0,
                    map: Default::default(),
                    x: 6,
                    y: 6,
                    pivot: sim
                        .chart
                        .id
                        .tilt()
                        .map_or(sim.chart.window.centre, |t| t.pivot),
                };
                curved_tilt::tilt_edit(sim, tilt).expect("a tilt")
            };
            out.send_edit(edit);
        });
    }

    /// What `gesture` cost, at rest after it.
    fn cost(&mut self, gesture: impl FnOnce(&mut Self)) -> Cost {
        let (asked, before) = {
            let log = self.log.lock().expect("the log");
            (log.asked.len(), log.delivered.clone())
        };
        gesture(self);
        self.settle();
        let shown = self.side.shown_keys();
        let log = self.log.lock().expect("the log");
        let asked: BTreeSet<&String> = log.asked[asked..].iter().collect();
        let again = asked.iter().filter(|q| before.contains(**q)).count();
        let shown: BTreeSet<String> = shown.iter().map(computes).collect();
        Cost {
            new: asked.len() - again,
            again,
            reused: shown.iter().filter(|q| !asked.contains(q)).count(),
            shown: shown.len(),
        }
    }
}

fn charts() -> [(&'static str, SimConfig); 3] {
    [
        ("latent", start().0),
        ("shape sphere", Preset::ShapeSphere.sim()),
        ("free fall", Preset::FreeFall.sim()),
    ]
}

type Gesture = fn(&mut Rig);

/// Each gesture and the one that undoes it.
const GESTURES: [(&str, Gesture, Gesture); 9] = [
    (
        "pan, half a view",
        |r| r.drag(0.5, 0.25),
        |r| r.drag(-0.5, -0.25),
    ),
    (
        "pan, three views",
        |r| r.drag(3.0, 0.0),
        |r| r.drag(-3.0, 0.0),
    ),
    (
        "zoom in, two octaves at the cursor",
        |r| r.wheel(16, (0.3, 0.7)),
        |r| r.wheel(-16, (0.3, 0.7)),
    ),
    (
        "zoom out, one octave",
        |r| r.wheel(-8, (0.5, 0.5)),
        |r| r.wheel(8, (0.5, 0.5)),
    ),
    (
        "lock and unlock",
        |r| {
            r.send(|sim, scratch, out| lock::lock_at(&sim.plane, (0.3, 0.6), scratch, out));
        },
        |r| r.send(|sim, _, out| lock::unlock(sim, out)),
    ),
    ("slice", |r| step(r, 0.2), |r| step(r, -0.2)),
    ("tilt", |r| r.tilt(20.0, 0.0), |r| r.tilt(-20.0, 0.0)),
    ("rotate", |r| r.tilt(0.0, 25.0), |r| r.tilt(0.0, -25.0)),
    (
        "horizon",
        |r| r.set(SimField::Horizon(Horizon::at(5.0))),
        |r| r.set(SimField::Horizon(Horizon::at(4.0))),
    ),
];

fn step(r: &mut Rig, by: f64) {
    r.send(|sim, _, out| {
        let value = sim.plane.z0[5] + by;
        out.send_edit(crate::dispatch::one(
            &sim.plane,
            crate::dispatch::Class::Control { k: 5, value },
        ));
    });
}

#[test]
fn measure() {
    println!(
        "| chart | view | gesture | away: new/again/reused/shown | back: new/again/reused/shown |"
    );
    for (chart, sim) in charts() {
        for panned in [false, true] {
            for (name, away, back) in GESTURES {
                if (chart != "latent" && name == "rotate")
                    || (chart == "free fall" && name == "tilt")
                {
                    continue;
                }
                let mut rig = Rig::new(sim.clone());
                if panned {
                    rig.drag(0.3, 0.1);
                    rig.wheel(3, (0.5, 0.5));
                    rig.settle();
                }
                let (a, b) = (rig.cost(away), rig.cost(back));
                println!(
                    "| {chart} | {} | {name} | {}/{}/{}/{} | {}/{}/{}/{} |",
                    if panned { "panned, zoomed" } else { "opened" },
                    a.new,
                    a.again,
                    a.reused,
                    a.shown,
                    b.new,
                    b.again,
                    b.reused,
                    b.shown
                );
            }
        }
    }
}
