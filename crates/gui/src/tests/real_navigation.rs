//! Navigation on the real side: what each gesture reuses of the quads computed and what it marches, on the CPU march at
//! 16 texels, a horizon of 2 and one level of refinement. A quad is told by what it computes, whatever anchor and
//! address named it. Pass criteria, written before the runs:
//!
//! - **Every gesture and its undoing**, each chart, from a view panned and zoomed off its preset, by the app's own
//!   routes: undone, the view shows the quads it showed before the gesture and asks for none of them, and nothing is
//!   asked for that was delivered before. On the way out, a pan, a zoom and the lock ask for nothing delivered before;
//!   the lock and unlock ask for nothing; a slice, a tilt, a rotation and a horizon show no quad they had. Controls: the
//!   side anchored on the view, whose pan marches its region again; the side that reads no held plane, whose tilt back
//!   marches the picture it had again.
//! - **The app**, on pointer events: a drag away and back, and the wheel in and out, ask for no quad shown before.
//!   Control: the side anchored on the view.
//! - **A tilt keeps the picture it left up, blurred, and reads nothing off it**, on the latent chart and a curved one:
//!   at every frame of a drag with the march held, the canvas holds the old picture where it stood, its pixels are not
//!   the sharp ones, its mean colour is within 0.02 of them in linear light (blurred, not dimmed or tinted; the blur
//!   moves only what crosses the figure's edge), and the lines, the contours, the clock and the legend get nothing of
//!   it. With the march let go, the quads drawn are the new plane's, sharp. Controls: a side whose picture stays up as
//!   the view's own; one that takes it down.
//! - **An export asked for meanwhile** writes no file until the new plane is drawn. Control: a view that has not left
//!   its plane, whose export is written at once.
//! - **The stain** is given no range measured over the old picture. Control: the ranges left in.
//! - **The Stain page**, opened while the old picture is up, takes it down, and a stain edited there compiles within ten
//!   frames. Control: the page given no canvas.
//! - **Cancel** while the old picture is up takes it down, since nothing is loading, and an export waiting is written.
//!   Control: a side that leaves it up.
//! - **A checkered picture left by a tilt**, nothing refined, on a stain that reads the landing's own steps (the closest
//!   approach's step over them), so that half its texels stand a landing behind and some keep their colour: at every frame of a drag with the march held it is drawn blurred, and equals,
//!   byte for byte, the blur of the same picture with every texel shaded again from its record for its own landing.
//!   Control: every texel shaded for the picture's landing. Cancel then, an export waiting: within ten frames nothing is
//!   to come, nothing is blurred and the file is written. Control: the side that still counts the picture as presented.
//!   The Stain page opened instead takes it down, and once left the new plane comes in whole. Control: the page given
//!   no canvas.
//! - **A tilt keeps a kept orbit's line** while the new plane's quads are awaited. Control: a horizon, whose orbit is
//!   another run.
//!
//! What a pan or a zoom asks for beside the quads it ends on is the cover of where it is heading, coarser than they are.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui::{self, Event, Modifiers, PointerButton};
use engine::contract::interface::EngineInterface;
use engine::contract::render_state::{NodeKind, Occupant, StainGraph};
use engine::contract::sample::Start;
use engine::contract::set_field::{Edit, RenderField, SetField, SimField};
use engine::contract::sim_config::{ChartId, Horizon, SimConfig};
use engine::contract::stain::assembled::node_source;
use engine::contract::view_ui::Mode;
use engine::field::{Cpu, Field};
use engine::lock::point;
use engine::outcome_presets::Preset;
use engine::quadtree::cache::QuadKey;
use engine::quadtree::device::Device;
use engine::quadtree::march::Threaded;
use engine::quadtree::planner::{Delivery, JobId, MarchCount, QuadSource, Request};
use engine::render::pipeline_cache::HOLD_KEPT;

use super::support::{headless, rejects_with};
use crate::app::App;
use crate::capture::{render_frame_on, FORMAT, PIXELS_PER_POINT};
use crate::explore::manifold_view::{curved_tilt, lock, navigate, Out, Scratch};
use crate::explore::time::playhead_edit;
use crate::headless::Headless;
use crate::layout::{Layout, Placement};
use crate::real::held::{unkept, PictureHold};
use crate::real::{start, RealCanvas};
use crate::share::{read_figure, Frame, Overlay};
use crate::side::{
    CheckerControls, EngineSide, FigureView, NavigationFault, PlannerControls, RealSide,
};
use crate::windows::export::Act;
use crate::windows::quality::Knob;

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
    /// The level each was last asked for at, on its frame.
    level: BTreeMap<String, i32>,
}

/// The real march, its requests and deliveries logged; while `held`, none is delivered.
struct Logged {
    march: Threaded,
    held: Arc<AtomicBool>,
    jobs: Vec<(JobId, String)>,
    log: Arc<Mutex<Log>>,
}

impl QuadSource for Logged {
    fn submit(&mut self, request: &Request) -> JobId {
        let job = self.march.submit(request);
        let what = computes(&request.key);
        self.jobs.push((job, what.clone()));
        let mut log = self.log.lock().expect("the log");
        log.asked.push(what.clone());
        log.level.insert(what, request.key.address.level);
        job
    }
    fn poll(&mut self, budget: usize) -> Vec<Delivery> {
        if self.held.load(Ordering::Relaxed) {
            return Vec::new();
        }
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
    fn checkers(&self) -> bool {
        self.march.checkers()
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
    /// How many times the side anchored its quads anew.
    anchored: u64,
    /// The finest level asked for but not shown, and the coarsest shown.
    beside: Option<i32>,
    coarsest: i32,
}

/// The side on `sim` at a horizon of 2 over a canvas, its march logged and holdable, and the canvas.
fn side(
    mut sim: SimConfig,
    held: &Arc<AtomicBool>,
) -> (RealSide, Arc<RealCanvas>, Arc<Mutex<Log>>) {
    let (_, render) = start();
    sim.horizon = Horizon::at(2.0);
    let canvas = Arc::new(
        RealCanvas::open(&Field {
            size: [2, 2],
            outcomes: vec![Default::default(); 4],
        })
        .expect("a GPU adapter for the real canvas"),
    );
    let log = Arc::new(Mutex::new(Log::default()));
    let mut side = RealSide::with_canvas(sim, render, canvas.clone()).following(Logged {
        march: Threaded::new(Arc::new(Cpu)),
        held: held.clone(),
        jobs: Vec::new(),
        log: log.clone(),
    });
    side.set_quad_resolution(N);
    let size = [FIGURE.x as u32, FIGURE.y as u32];
    side.figure_view(FigureView {
        size,
        placement: PLACED,
        clip: [0, 0, size[0], size[1]],
        background: [0, 0, 0],
    });
    (side, canvas, log)
}

/// The figure's own rect.
const PLACED: Placement = Placement {
    centre: [0.0, 0.0],
    half: [1.0, 1.0],
};

struct Rig {
    side: RealSide,
    canvas: Arc<RealCanvas>,
    held: Arc<AtomicBool>,
    log: Arc<Mutex<Log>>,
    scratch: Scratch,
    time: f64,
    refine: bool,
}

impl Rig {
    fn new(sim: SimConfig) -> Self {
        let held = Arc::new(AtomicBool::new(false));
        let (side, canvas, log) = side(sim, &held);
        let mut rig = Rig {
            side,
            canvas,
            held,
            log,
            scratch: Scratch::default(),
            time: 0.0,
            refine: true,
        };
        rig.settle();
        rig
    }

    /// The view off its preset: panned and zoomed in.
    fn panned(sim: SimConfig) -> Self {
        let mut rig = Self::new(sim);
        rig.drag(0.3, 0.1);
        rig.wheel(3, (0.5, 0.5));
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
            refine: self.refine,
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
                let step = egui::vec2(x * FIGURE.x, -y * FIGURE.y) / 8.0;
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
        let anchors = self.side.anchors();
        let (asked, before) = {
            let log = self.log.lock().expect("the log");
            (log.asked.len(), log.delivered.clone())
        };
        gesture(self);
        self.settle();
        let shown = self.side.shown_keys();
        let anchored = self.side.anchors() - anchors;
        let log = self.log.lock().expect("the log");
        let asked: BTreeSet<&String> = log.asked[asked..].iter().collect();
        let again = asked.iter().filter(|q| before.contains(**q)).count();
        let shown: BTreeSet<String> = shown.iter().map(computes).collect();
        Cost {
            new: asked.len() - again,
            again,
            reused: shown.iter().filter(|q| !asked.contains(q)).count(),
            shown: shown.len(),
            anchored,
            beside: asked
                .iter()
                .filter(|q| !shown.contains(**q))
                .map(|q| log.level[*q])
                .max(),
            coarsest: self
                .side
                .shown_keys()
                .iter()
                .map(|k| k.address.level)
                .min()
                .expect("a quad shown"),
        }
    }
}

/// The view the app opens on, and the ones the chart picker's outcome presets make of it.
fn charts() -> [(&'static str, SimConfig); 3] {
    let picked = |preset: Preset| {
        let mut sim = start().0;
        for field in preset.edits(&sim) {
            engine::contract::store::write_sim(&mut sim, field);
        }
        sim
    };
    [
        ("latent", start().0),
        ("shape sphere", picked(Preset::ShapeSphere)),
        ("free fall", picked(Preset::FreeFall)),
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
        |r| r.set(SimField::Horizon(Horizon::at(3.0))),
        |r| r.set(SimField::Horizon(Horizon::at(2.0))),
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

/// Whether a gesture leaves the view on the quads of the plane and settings it had.
fn in_plane(gesture: &str) -> bool {
    ["pan", "zoom", "lock"]
        .iter()
        .any(|g| gesture.starts_with(g))
}

/// Whether the chart has the gesture: a curved chart has no rotation and its slice sliders move no start it shows, and
/// the free-fall plane has no tilt.
fn has(chart: &str, gesture: &str) -> bool {
    match gesture {
        "slice" | "rotate" => chart == "latent",
        "tilt" => chart != "free fall",
        _ => true,
    }
}

/// The gestures named by `which` of `chart` from its panned view, each and its undoing, the side following as `fault`
/// has it: a row of the table each, held to the criteria.
fn check_gestures(chart: usize, which: fn(&str) -> bool, fault: Option<NavigationFault>) {
    let (chart, sim) = charts()[chart].clone();
    let mut rig = Rig::panned(sim);
    rig.side.mislaying_the_view(fault);
    for (name, away, back) in GESTURES {
        if !has(chart, name) || !which(name) {
            continue;
        }
        let before: BTreeSet<String> = rig.side.shown_keys().iter().map(computes).collect();
        let (a, b) = (rig.cost(away), rig.cost(back));
        let after: BTreeSet<String> = rig.side.shown_keys().iter().map(computes).collect();
        let row = |c: Cost| {
            let Cost {
                new,
                again,
                reused,
                shown,
                anchored,
                beside,
                coarsest,
            } = c;
            format!("{new}/{again}/{reused}/{shown}, {anchored}, {beside:?} {coarsest}")
        };
        println!("| {chart} | {name} | {} | {} |", row(a), row(b));
        assert_eq!(after, before, "{chart}, {name} undone: the quads shown");
        assert_eq!(
            b.reused, b.shown,
            "{chart}, {name} undone: a quad shown was asked for"
        );
        assert_eq!(
            b.again, 0,
            "{chart}, {name} undone: a quad delivered was asked for again"
        );
        assert_eq!(
            a.again, 0,
            "{chart}, {name}: a quad delivered was asked for again"
        );
        for c in [a, b] {
            assert!(
                c.beside.is_none_or(|level| level < c.coarsest),
                "{chart}, {name}: a quad asked for and not shown is as fine as one shown"
            );
        }
        match in_plane(name) {
            true => assert_eq!(
                (a.anchored, b.anchored),
                (0, 0),
                "{chart}, {name}: anchored anew"
            ),
            false => assert_eq!(
                a.reused, 0,
                "{chart}, {name}: a quad of the picture left is shown"
            ),
        }
        if name.starts_with("lock") {
            assert_eq!(
                (a.new, b.new),
                (0, 0),
                "{chart}, {name}: a quad was asked for"
            );
        }
    }
}

#[test]
fn gestures_reuse_latent_in_plane() {
    check_gestures(0, in_plane, None);
}

#[test]
fn gestures_reuse_latent_off_plane() {
    check_gestures(0, |g| !in_plane(g), None);
}

#[test]
fn gestures_reuse_shape_sphere() {
    check_gestures(1, |_| true, None);
}

#[test]
fn gestures_reuse_free_fall() {
    check_gestures(2, |_| true, None);
}

#[test]
fn gestures_reuse_controls() {
    rejects_with(
        "anchored on the view, a pan",
        "undone: the quads shown",
        || {
            check_gestures(
                0,
                |g| g == "pan, half a view",
                Some(NavigationFault::AnchoredOnTheView),
            )
        },
    );
    rejects_with(
        "no held plane read, a tilt",
        "undone: the quads shown",
        || check_gestures(0, |g| g == "tilt", Some(NavigationFault::HeldPlanesUnread)),
    );
}

/// The app over the logged side, panned and zoomed by the pointer alone, `there` and then `back`.
fn check_app(there: &[Move], back: &[Move], fault: Option<NavigationFault>) {
    let (side, _, log) = side(start().0, &Arc::new(AtomicBool::new(false)));
    let mut app = App::new(side, FORMAT);
    app.side().mislaying_the_view(fault);
    app.windows.run.quality.set_n(N);
    app.windows.run.quality.touch(Knob::E, "0");
    app.windows.run.quality.touch(Knob::MaxRelDepth, "1");
    let mut headless = headless();
    let figure = Layout::new(headless.screen(), PIXELS_PER_POINT).figure;
    let settle = |app: &mut App<RealSide>, headless: &mut Headless| {
        let end = Instant::now() + Duration::from_secs(120);
        let mut still = 0;
        // A few frames past the last job: the gesture's debounce passes on the frames' clock.
        while still < 12 {
            let _ = headless.frame(app, Vec::new());
            still = if app.side().computing() { 0 } else { still + 1 };
            assert!(Instant::now() < end, "the view was never computed");
        }
    };
    let play = |app: &mut App<RealSide>, headless: &mut Headless, moves: &[Move]| {
        for m in moves {
            for events in m.events(figure) {
                let _ = headless.frame(app, events);
            }
        }
        settle(app, headless);
    };
    let shown = |app: &mut App<RealSide>| -> BTreeSet<String> {
        app.side().shown_keys().iter().map(computes).collect()
    };
    settle(&mut app, &mut headless);
    let first = log.lock().expect("the log").asked.len();
    let (before, sim) = (shown(&mut app), app.side().engine().snapshot().sim);
    play(&mut app, &mut headless, there);
    assert_ne!(
        app.side().engine().snapshot().sim.plane,
        sim.plane,
        "the view never moved"
    );
    let asked = log.lock().expect("the log").asked.len();
    assert!(asked > first, "the view moved and asked for no quad");
    play(&mut app, &mut headless, back);
    let log = log.lock().expect("the log");
    let again: Vec<&String> = log.asked[asked..]
        .iter()
        .filter(|q| log_before(&log, asked, q))
        .collect();
    println!(
        "app: {first} asked for at first, {asked} after the move, {} back",
        log.asked.len()
    );
    assert_eq!(shown(&mut app), before, "the quads shown on the way back");
    assert!(again.is_empty(), "marched again: {again:?}");
}

/// Whether `quad` was asked for before the `at`-th request.
fn log_before(log: &Log, at: usize, quad: &String) -> bool {
    log.asked[..at].contains(quad)
}

/// A pointer gesture on the figure.
#[derive(Clone, Copy)]
enum Move {
    /// A primary drag by this many points, right and down.
    Drag(f32, f32),
    /// This many notches of the wheel up, over a point off the figure's centre.
    Wheel(f32),
}

impl Move {
    fn events(self, figure: egui::Rect) -> Vec<Vec<Event>> {
        let from = figure.center();
        match self {
            Move::Drag(x, y) => {
                let button = |pos, pressed| Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    modifiers: Modifiers::NONE,
                };
                let to = from + egui::vec2(x, y);
                vec![
                    vec![Event::PointerMoved(from)],
                    vec![button(from, true)],
                    vec![Event::PointerMoved(from + egui::vec2(x, y) / 2.0)],
                    vec![Event::PointerMoved(to)],
                    vec![button(to, false)],
                    vec![Event::PointerGone],
                ]
            }
            Move::Wheel(lines) => vec![
                vec![Event::PointerMoved(from + egui::vec2(70.0, 30.0))],
                vec![Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Line,
                    delta: egui::vec2(0.0, lines),
                    phase: egui::TouchPhase::Move,
                    modifiers: Modifiers::NONE,
                }],
                vec![Event::PointerGone],
            ],
        }
    }
}

/// A zoom in and out about a point off the centre, on a pan, so that undone the centre is the first one only to
/// rounding: a view anchored on itself again is then another plane.
const ZOOM: ([Move; 2], [Move; 2]) = (
    [Move::Drag(50.0, 30.0), Move::Wheel(13.0)],
    [Move::Wheel(-13.0), Move::Drag(-50.0, -30.0)],
);

#[test]
fn app_pan_and_zoom_away_and_back() {
    check_app(
        &[Move::Drag(120.0, 40.0)],
        &[Move::Drag(-120.0, -40.0)],
        None,
    );
    check_app(&ZOOM.0, &ZOOM.1, None);
}

#[test]
fn app_pan_and_zoom_controls() {
    let fault = Some(NavigationFault::AnchoredOnTheView);
    rejects_with("a pan anchored on the view", "marched again", || {
        check_app(
            &[Move::Drag(120.0, 40.0)],
            &[Move::Drag(-120.0, -40.0)],
            fault,
        )
    });
    rejects_with("a zoom anchored on the view", "marched again", || {
        check_app(&ZOOM.0, &ZOOM.1, fault)
    });
}

/// The figure as the canvas draws it now, 8-bit RGBA.
fn shot(side: &RealSide) -> Vec<u8> {
    let canvas = side.figure(PLACED).expect("the canvas");
    let window = egui::Rect::from_min_size(egui::Pos2::ZERO, FIGURE);
    let frame = Frame::of(window, window, 1.0);
    let clear = [0, 0, 0, 255];
    read_figure(
        canvas.as_ref(),
        FORMAT,
        frame,
        1,
        clear,
        &Overlay::default(),
    )
    .expect("the figure read")
    .bytes
}

/// The mean colour of a shot in linear light.
fn mean(shot: &[u8]) -> [f64; 3] {
    let mut sum = [0.0; 3];
    for p in shot.chunks(4) {
        let l = engine::render::present::srgb8([p[0], p[1], p[2]]);
        (0..3).for_each(|c| sum[c] += l[c]);
    }
    sum.map(|s| s / (shot.len() / 4) as f64)
}

/// A drag that tilts `chart` a frame at a time with the march held, then let go.
fn check_tilt(chart: usize, fault: Option<NavigationFault>) {
    let (chart, sim) = charts()[chart].clone();
    let mut rig = Rig::panned(sim);
    rig.side.mislaying_the_view(fault);
    let old = rig.canvas.drawn_field();
    let (sharp, stood) = (shot(&rig.side), rig.canvas.placement());
    let blank = |f: &Field| f.outcomes.iter().all(|o| *o == Default::default());
    assert!(!blank(&old), "{chart}: no picture to leave");
    assert!(
        rig.side.figure_ground([0; 3]).is_some() && rig.side.figure_scalars().is_some(),
        "{chart}: nothing to read"
    );
    let kept: BTreeSet<String> = rig.side.shown_keys().iter().map(computes).collect();
    rig.held.store(true, Ordering::Relaxed);
    for _ in 0..3 {
        rig.tilt(5.0, 0.0);
        let now = shot(&rig.side);
        assert!(
            !blank(&rig.canvas.drawn_field()),
            "{chart}: the figure is blank"
        );
        assert!(
            rig.side.stale(),
            "{chart}: the old picture is drawn as the view's own"
        );
        assert_eq!(rig.canvas.placement(), stood, "{chart}: the picture moved");
        assert!(now != sharp, "{chart}: the old picture is drawn sharp");
        let (was, is) = (mean(&sharp), mean(&now));
        let off = (0..3).map(|c| (was[c] - is[c]).abs()).fold(0.0, f64::max);
        println!("{chart}: the blurred picture's mean colour is {off:.4} off the sharp one's");
        assert!(off <= 0.02, "{chart}: the blur dims or tints, {off}");
        assert!(
            rig.side.figure_ground([0; 3]).is_none()
                && rig.side.figure_scalars().is_none()
                && rig.side.drawn_landing().is_none(),
            "{chart}: the old picture is read"
        );
        let legend = rig.side.engine().snapshot().legend;
        assert_eq!(
            legend,
            Default::default(),
            "{chart}: a legend of the old picture"
        );
    }
    rig.held.store(false, Ordering::Relaxed);
    rig.settle();
    let now: BTreeSet<String> = rig.side.shown_keys().iter().map(computes).collect();
    assert!(now.is_disjoint(&kept), "{chart}: a quad of the plane left");
    assert!(!rig.side.stale(), "{chart}: the new plane is drawn blurred");
    assert!(
        rig.side.figure_ground([0; 3]).is_some(),
        "{chart}: the new plane is not read"
    );
}

#[test]
fn tilt_blurs_the_old_picture() {
    check_tilt(0, None);
    check_tilt(1, None);
}

#[test]
fn tilt_blurs_the_old_picture_controls() {
    rejects_with("the picture stays up", "drawn as the view's own", || {
        check_tilt(0, Some(NavigationFault::PictureStays))
    });
    rejects_with("the picture is taken down", "the figure is blank", || {
        check_tilt(0, Some(NavigationFault::PictureTakenDown))
    });
}

/// The stain's measured range after a tilt with the march held, on a stain whose node reads one.
fn check_stain(fault: Option<NavigationFault>) {
    let mut rig = Rig::panned(charts()[1].1.clone());
    rig.side.mislaying_the_view(fault);
    rig.side.engine().set_field(SetField {
        edit: Edit::Render(RenderField::StainGraph(super::node_needs_window::ranged())),
        no_history: true,
    });
    rig.side.recompile();
    rig.side.wait_for_stain();
    let ranges = |rig: &mut Rig| {
        rig.frame();
        let _ = shot(&rig.side);
        rig.side.stain_content().expect("a stain").ranges
    };
    assert!(!ranges(&mut rig).is_empty(), "no range is measured");
    rig.held.store(true, Ordering::Relaxed);
    rig.tilt(20.0, 0.0);
    let left = ranges(&mut rig);
    assert!(left.is_empty(), "the old picture's range is read: {left:?}");
}

#[test]
fn tilt_gives_the_stain_no_old_range() {
    check_stain(None);
    rejects_with(
        "the ranges of the picture left",
        "the old picture's range is read",
        || check_stain(Some(NavigationFault::StainReadsThePictureLeft)),
    );
}

/// A stain edited on the Stain page while a tilt's old picture is up, the march held: it compiles, drawn on a blank
/// field.
fn check_stain_page(fault: Option<NavigationFault>) {
    let mut e = exporting("stain-page", fault, |r| r.tilt(20.0, 0.0));
    e.app.pending_png = None;
    e.frame();
    assert!(e.app.side().stale(), "no old picture to leave");
    e.app.view.mode = Mode::Stain;
    e.frame();
    e.app.side().engine().set_field(SetField {
        edit: Edit::Render(RenderField::StainGraph(super::node_needs_window::ranged())),
        no_history: true,
    });
    e.app.side().recompile();
    // Frames enough for the compile, each waiting for what it has asked of the canvas.
    for _ in 0..10 {
        e.app.side().wait_for_stain();
        e.frame();
        e.canvas.wait();
    }
    let content = e.app.side().stain_content().expect("a stain");
    assert!(!content.compiling, "the stain never compiles");
    assert!(content.problems.is_empty(), "{:?}", content.problems);
    assert!(
        !e.app.side().stale(),
        "the Stain page draws the old picture"
    );
}

#[test]
fn the_stain_page_compiles_after_a_tilt() {
    check_stain_page(None);
    rejects_with("no canvas on the page", "the stain never compiles", || {
        check_stain_page(Some(NavigationFault::NoPreviewOfThePictureLeft))
    });
}

/// The app after `edit` with the march held, and a PNG export asked for.
fn exporting(name: &str, fault: Option<NavigationFault>, edit: impl FnOnce(&mut Rig)) -> Exporting {
    let mut rig = Rig::new(charts()[0].1.clone());
    rig.side.mislaying_the_view(fault);
    rig.held.store(true, Ordering::Relaxed);
    edit(&mut rig);
    export_from(name, rig)
}

/// The app over `rig`'s side, and a PNG export asked for.
fn export_from(name: &str, rig: Rig) -> Exporting {
    let (held, canvas) = (rig.held.clone(), rig.canvas.clone());
    let mut app = App::new(rig.side, FORMAT);
    app.windows.run.quality.set_n(N);
    app.windows.run.quality.touch(Knob::E, "0");
    app.windows.run.quality.touch(Knob::MaxRelDepth, "1");
    let dir = crate::tests::scratch_path::unique(None, format!("principia-stale-{name}"));
    std::fs::create_dir_all(&dir).expect("a temp dir");
    let path = dir.join("figure.png");
    app.pending_png = Some(Act::SavePng {
        path: path.clone(),
        multiple: 1,
        pxpack: false,
        wgsl: false,
    });
    Exporting {
        app,
        headless: headless(),
        held,
        canvas,
        path,
    }
}

struct Exporting {
    app: App<RealSide>,
    headless: Headless,
    held: Arc<AtomicBool>,
    canvas: Arc<RealCanvas>,
    path: std::path::PathBuf,
}

impl Exporting {
    fn frame(&mut self) {
        let _ = render_frame_on(self.canvas.as_ref(), &mut self.app, &mut self.headless);
    }
}

/// An export asked for on the frame after `edit`, the march held: no file is written until it is let go, then one is.
fn check_export(name: &str, edit: impl FnOnce(&mut Rig)) {
    let mut e = exporting(name, None, edit);
    e.frame();
    e.frame();
    assert!(!e.path.exists(), "the picture left was exported");
    e.held.store(false, Ordering::Relaxed);
    let end = Instant::now() + Duration::from_secs(60);
    while !e.path.exists() {
        assert!(Instant::now() < end, "nothing was exported");
        e.frame();
    }
    assert!(
        !e.app.side().stale(),
        "exported before the new plane's quads"
    );
}

#[test]
fn export_waits_for_the_new_plane() {
    check_export("tilt", |r| r.tilt(20.0, 0.0));
    rejects_with(
        "a view still on its plane",
        "the picture left was exported",
        || check_export("still", |_| ()),
    );
}

/// The Run window's Cancel while a tilt's old picture is up and an export waits.
fn check_cancel(fault: Option<NavigationFault>) {
    let mut e = exporting("cancel", fault, |r| r.tilt(20.0, 0.0));
    e.frame();
    assert!(e.app.side().stale(), "no old picture to take down");
    e.app.windows.run.cancel = true;
    for _ in 0..3 {
        e.frame();
    }
    assert!(!e.app.side().computing(), "a quad is still to come");
    assert!(
        !e.app.side().stale(),
        "the old picture stays up with nothing loading"
    );
    assert!(e.path.exists(), "the export was never written");
}

#[test]
fn cancel_takes_the_old_picture_down() {
    check_cancel(None);
    rejects_with(
        "Cancel leaves it up",
        "the old picture stays up with nothing loading",
        || check_cancel(Some(NavigationFault::CancelKeepsThePicture)),
    );
}

/// The closest approach's step over the landing's own, a stain whose colours move with the landing they are read at.
fn reads_the_landing() -> StainGraph {
    let view = Occupant::Named("debug/generated/t_dmin_step".into());
    let text = node_source(NodeKind::Map, &view)
        .expect("the view's source")
        .expect("a source");
    engine::presets::view(&text).expect("a view")
}

/// The view on [`reads_the_landing`], nothing refined, played on from 1 until its picture is checkered, some texels' colours kept from the
/// picture before; the march then held.
fn checkered(controls: CheckerControls) -> Rig {
    let mut rig = Rig::new(charts()[0].1.clone());
    rig.refine = false;
    rig.side.checker_controls = controls;
    rig.side.engine().set_field(SetField {
        edit: Edit::Render(RenderField::StainGraph(reads_the_landing())),
        no_history: true,
    });
    rig.side.recompile();
    rig.side.wait_for_stain();
    rig.side.engine().set_field(playhead_edit(1.0));
    rig.settle();
    let _ = shot(&rig.side);
    rig.canvas.wait();
    let _ = shot(&rig.side);
    let end = Instant::now() + Duration::from_secs(120);
    let mut t = 1.125;
    while !holds(&rig.canvas, HOLD_KEPT) {
        assert!(
            Instant::now() < end && t < 2.0,
            "no picture in play keeps a colour"
        );
        rig.side.engine().set_field(playhead_edit(t));
        rig.frame();
        let _ = shot(&rig.side);
        // On by a landing once the figure is whole there, else by a hair: the playhead advances on every frame.
        let whole = !rig.side.computing() && rig.side.at_playhead();
        t += if whole { 0.125 } else { 1e-9 };
        std::thread::sleep(Duration::from_millis(1));
    }
    rig.held.store(true, Ordering::Relaxed);
    assert_eq!(rig.side.lag(), Some(1), "the picture is not checkered");
    rig
}

/// Whether the picture on `canvas` has a texel of the hold's `class`.
fn holds(canvas: &RealCanvas, class: u32) -> bool {
    let picture = canvas.current().1;
    let hold = picture.hold.as_ref();
    hold.is_some_and(|h| h.classes.iter().any(|&c| u32::from(c) == class))
}

/// The picture on `rig`'s canvas shaded again from its records and drawn blurred: each texel for its own landing, or
/// every one for the picture's.
fn blurred_again(rig: &Rig, own_landing: bool) -> Vec<u8> {
    let picture = rig.canvas.current().1;
    let hold = picture.hold.as_ref().expect("a checkered picture");
    rig.canvas.set_payload(crate::real::Payload {
        serial: u64::MAX - u64::from(own_landing),
        hold: own_landing.then(|| {
            Arc::new(PictureHold {
                after: u64::MAX,
                classes: unkept(&hold.classes),
                behind: hold.behind,
                whole: hold.whole,
            })
        }),
        ..(*picture).clone()
    });
    rig.canvas.set_stale();
    shot(&rig.side)
}

fn check_own_landing(drawn: &[Vec<u8>], own: &[u8], sharp: &[u8]) {
    for (frame, picture) in drawn.iter().enumerate() {
        assert!(picture != sharp, "frame {frame}: the picture left is sharp");
        let differ = picture
            .chunks(4)
            .zip(own.chunks(4))
            .filter(|(a, b)| a != b)
            .count();
        assert_eq!(
            differ, 0,
            "frame {frame}: {differ} pixels are not the blur of each texel at its own landing"
        );
    }
}

#[test]
fn a_checkered_picture_left_is_blurred_at_each_texels_landing() {
    let mut rig = checkered(CheckerControls::default());
    let sharp = shot(&rig.side);
    let mut drawn = Vec::new();
    for _ in 0..3 {
        rig.tilt(5.0, 0.0);
        assert!(rig.side.stale(), "the old picture is not left");
        drawn.push(shot(&rig.side));
    }
    assert!(holds(&rig.canvas, HOLD_KEPT), "the picture lost its hold");
    let picture = (*rig.canvas.current().1).clone();
    let own = blurred_again(&rig, true);
    check_own_landing(&drawn, &own, &sharp);
    rig.canvas.set_payload(picture);
    let one = blurred_again(&rig, false);
    rejects_with(
        "every texel at the picture's landing",
        "not the blur of each texel at its own landing",
        || check_own_landing(&[one], &own, &sharp),
    );
}

/// The Run window's Cancel while a tilt's old picture is up, checkered, and an export waits, no quad landing.
fn check_checkered_cancel(controls: CheckerControls) {
    let mut rig = checkered(controls);
    rig.tilt(20.0, 0.0);
    let mut e = export_from("checkered-cancel", rig);
    e.frame();
    assert!(e.app.side().stale(), "no old picture to take down");
    assert!(
        holds(&e.canvas, HOLD_KEPT),
        "the old picture is not checkered"
    );
    e.app.windows.run.cancel = true;
    for _ in 0..10 {
        e.frame();
    }
    assert!(!e.app.side().computing(), "a quad is still to come");
    assert!(!e.app.side().stale(), "the old picture stays up");
    assert!(e.path.exists(), "the export was never written");
}

#[test]
fn cancel_takes_a_checkered_picture_left_down() {
    check_checkered_cancel(CheckerControls::default());
    rejects_with(
        "the picture left still awaited",
        "a quad is still to come",
        || {
            check_checkered_cancel(CheckerControls {
                remembers_the_picture_left: true,
                ..Default::default()
            })
        },
    );
}

/// The Stain page opened while a tilt's old picture is up, checkered, then left with the march let go: the picture is
/// taken down, and the new plane's comes in whole.
fn check_checkered_stain_page(fault: Option<NavigationFault>) {
    let mut rig = checkered(CheckerControls::default());
    rig.side.mislaying_the_view(fault);
    rig.tilt(20.0, 0.0);
    let mut e = export_from("checkered-stain-page", rig);
    e.app.pending_png = None;
    e.frame();
    assert!(e.app.side().stale(), "no old picture to take down");
    e.app.view.mode = Mode::Stain;
    e.frame();
    assert!(!e.app.side().stale(), "the old picture stays on the page");
    e.app.view.mode = Mode::Explore;
    e.held.store(false, Ordering::Relaxed);
    let end = Instant::now() + Duration::from_secs(120);
    while e.app.side().computing() || !e.app.side().at_playhead() {
        assert!(Instant::now() < end, "the new plane never came in");
        e.frame();
    }
    assert_eq!(
        e.app.side().lag(),
        Some(0),
        "the new plane is not whole at rest"
    );
}

#[test]
fn the_stain_page_takes_a_checkered_picture_left_down() {
    check_checkered_stain_page(None);
    rejects_with(
        "no canvas on the page",
        "the old picture stays on the page",
        || check_checkered_stain_page(Some(NavigationFault::NoPreviewOfThePictureLeft)),
    );
}

/// Whether the view's own orbit, its line in, still has one at every frame after `gesture` while no quad lands.
fn check_orbit(gesture: impl FnOnce(&mut Rig)) {
    let mut rig = Rig::panned(charts()[0].1.clone());
    let z = Start::of_latent(rig.sim().plane.z0);
    let end = Instant::now() + Duration::from_secs(60);
    while rig.side.orbit_paths(&[z])[0].is_none() || rig.side.orbits().pending() {
        assert!(Instant::now() < end, "the orbit's run never came in");
        std::thread::sleep(Duration::from_millis(2));
    }
    rig.held.store(true, Ordering::Relaxed);
    gesture(&mut rig);
    for _ in 0..3 {
        rig.frame();
        assert!(rig.side.orbit_paths(&[z])[0].is_some(), "the line is gone");
    }
}

#[test]
fn tilt_keeps_the_orbits() {
    check_orbit(|r| r.tilt(20.0, 0.0));
    rejects_with("a horizon, a new run", "the line is gone", || {
        check_orbit(|r| r.set(SimField::Horizon(Horizon::at(3.0))))
    });
}
