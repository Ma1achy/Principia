//! The scrub on the real engine: the figure follows the playhead on the quadtree, and a scrub re-integrates. The side
//! follows the CPU march on one worker, 16 texels a quad, the horizon 8, refining off, its view panned by a quarter
//! each way so it shows four quads, each its own job. The playhead is put at 6 and the view settled there; then the
//! playhead is scrubbed to 2, one `SetField`, and the frames run until the figure is at 2. Pass criteria, written
//! before the first run:
//!
//! - **`scrub_reintegrates`.** At 6 the figure stands at landing 48 (`6 / Δ_sync`, `Δ_sync = 1/8`). After the scrub the
//!   backend is entered once for each of the view's quads, every time at landing 16, each a march begun at `t = 0`
//!   ([`engine::field::Marcher::at_landing`]: its backend keeps no march, so each landing is marched from 0); the figure ends at landing 16; and
//!   every quad it draws holds, byte for byte, the records the CPU march of that quad stores at landing 16. No record
//!   of landing 48 is drawn at 2: the picture held at 6 is never read as the one at 2. While it re-integrates the
//!   progress is shown: some frame reads a fraction below 1. Control: a side keyed on the sim key alone, the playhead
//!   ignored, draws the horizon at 6 and fails.
//! - **`scrub_progress_real`.** The fraction read each frame (`EngineSide::refining`, landed quads over the view's
//!   quads) from the scrub's frame to the first frame the figure is drawn at the playhead: present on every such frame,
//!   never falling, below 1 on every frame before that first frame and exactly 1 on it. Controls: the recorded sequence
//!   with one fall put in, and with 100% read one frame before the figure reaches the playhead, each fail.
//! - **`scrub_progress_in_the_panel`.** The same through the app's frame, as the Time panel draws it: the app on the
//!   real side, 16 texels a quad, refining off, the horizon 2, the view panned by a quarter, settled at the horizon,
//!   then scrubbed to 1 (landing 8). From the frame the scrub lands to the first frame whose figure is drawn at the
//!   playhead, every frame's Time panel shows "refining · N%", N never falls, N is below 100 on every frame before
//!   that first frame and 100 on it. Control: the side with the frame's quads taken in only when the figure is
//!   painted, after the panel has read it, shows each reading a frame late (below 100% on the frame the figure
//!   reaches the playhead) and fails.
//! - **`the_live_tree_outlives_a_scrub`.** The live tree's computed count, as the quad lines read it, from the frame
//!   settled at 6 through every frame of the scrub to 2: read on every frame, above 0 on each and never falling. The
//!   quads held at 6 stay resident while the ones at 2 are marched: a move of the playhead does not begin the tree
//!   again. Control: the side with its live tree begun afresh at every landing fails.
//! - **`the_frontier_equals_its_rebuild_on_every_frame`.** The persistent frontier as the quad lines read it, on every
//!   frame of the run (settling at 6, the pan, the scrub to 2): checked against the planner's from-scratch rank after
//!   every update, never disagreeing, checked at least twice, and holding the view's quads at the end. Control: the side
//!   whose frontier misses its second update (the pan's) reads a disagreement and fails.
//! - **`a_scrub_back_draws_the_stored_landing`.** The same rig on a backend that keeps each quad's march between
//!   landings: settled at 2 (landing 16), then the playhead moved on to 6 and settled (landing 48), then scrubbed back
//!   to 2. The move on to 6 begins no march: each of the view's quads goes on from its own march at 16 to 48, in as many
//!   goes as its source takes, each from where the last ended. The scrub back enters the backend not at all (no march
//!   begun, none gone on, none from 0) and the figure ends at landing 16, every quad it draws holding, byte for byte, the
//!   records the CPU march of that quad stores at landing 16. Controls: the side with landing 16's quads dropped from its
//!   cache before the scrub back marches on it; and the recorded goes with a quad's first, its last, one between or all of
//!   them left out, or with a march begun among them, each fail.
//! - **`a_disagreeing_frontier_is_rebuilt`.** The side whose frontier misses its second update: the check reads the
//!   disagreement, and no frame at rest from then on plans from a queue other than the from-scratch rank's. Control:
//!   the side that keeps its stale frontier after the disagreement plans from it on the frames that follow.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use engine::contract::interface::EngineInterface;
use engine::contract::set_field::{Edit, SetField, SimField};
use engine::contract::sim_config::{Horizon, SimConfig};
use engine::field::{Cancel, Cpu, CpuKept, Field, FieldBackend, FieldError, Kept, Stored};
use engine::field_service::Body;
use engine::quadtree::march::Threaded;

use super::support::{frame_texts, headless, rejects, rejects_with};
use crate::app::App;
use crate::capture::FORMAT;
use crate::explore::manifold_view::point;
use crate::explore::time::playhead_edit;
use crate::layout::Placement;
use crate::real::{start, RealCanvas};
use crate::side::{EngineSide, FigureView, PlannerControls, RealSide};

const N: usize = 16;

/// The CPU march, recording the landing of every quad it is entered for.
#[derive(Default)]
struct Recording {
    landings: Mutex<Vec<Option<u32>>>,
    entered: AtomicUsize,
}

impl FieldBackend for Recording {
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
        self.entered.fetch_add(1, Ordering::SeqCst);
        self.landings.lock().expect("the record").push(landing);
        Cpu.stored_at(sim, size, copy, landing, cancel)
    }
}

/// One frame's reading: the fraction the side reports, whether the figure is drawn at the playhead, and the landing it
/// stands at.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Reading {
    fraction: Option<f64>,
    at_playhead: bool,
    landing: Option<Option<u32>>,
    /// The live tree's computed quads, as the quad lines read them.
    computed: Option<usize>,
    /// The persistent frontier, as the quad lines read it.
    frontier: Option<crate::side::FrontierReadout>,
}

/// What a run of the scrub came to.
struct Run {
    /// The landing the figure stood at before the scrub, and the reading there.
    before: Option<Option<u32>>,
    settled: Reading,
    /// The landings the backend was entered for after the scrub.
    entered: Vec<Option<u32>>,
    /// Each frame from the scrub's to the one that settled.
    frames: Vec<Reading>,
    /// The quads the view shows, and what the figure draws of them at the end.
    quads: usize,
    drawn: Vec<(SimConfig, Body)>,
    /// Frames at rest whose queue was not the from-scratch rank's.
    stale: u64,
}

fn reading(side: &RealSide) -> Reading {
    Reading {
        fraction: side.refining(),
        at_playhead: side.at_playhead(),
        landing: side.drawn_landing(),
        computed: side.quad_overlay().map(|o| o.live.computed),
        frontier: side.quad_overlay().map(|o| o.frontier),
    }
}

fn frame(side: &mut RealSide) {
    side.show_span([0.0, 0.0, 1.0, 1.0]);
}

/// Frames until `done` holds, at most 300 s; the readings of each.
fn frames_until(side: &mut RealSide, done: impl Fn(&RealSide) -> bool) -> Vec<Reading> {
    let end = Instant::now() + Duration::from_secs(300);
    let mut out = Vec::new();
    while Instant::now() < end {
        frame(side);
        out.push(reading(side));
        if done(side) {
            return out;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    panic!("the side never settled: {:?}", out.last());
}

/// The scrub from 6 to 2 ([the module](self)) on a side `adapt` makes of the rig's.
fn scrub(adapt: impl FnOnce(RealSide) -> RealSide) -> Run {
    let (sim, render) = start();
    let canvas = Arc::new(
        RealCanvas::open(&Field {
            size: [2, 2],
            outcomes: vec![Default::default(); 4],
        })
        .expect("a GPU adapter for the real canvas"),
    );
    let backend = Arc::new(Recording::default());
    let side = RealSide::with_canvas(sim, render, canvas)
        .following(Threaded::with_workers(backend.clone(), 1));
    let mut side = adapt(side);
    side.set_quad_resolution(N);
    side.set_planner(PlannerControls {
        foveation: false,
        focus_weight: 1.0,
        stand_in: false,
        gpu: false,
        time: 0.0,
        motion: false,
        refine: false,
        max_rel_depth: crate::windows::quality::tier_settings(crate::windows::quality::AUTO_TIER)
            .max_rel_depth,
        frame_budget_ms: None,
    });
    side.figure_view(FigureView {
        size: [48, 48],
        placement: Placement {
            centre: [0.0, 0.0],
            half: [0.5, 0.5],
        },
        clip: [0, 0, 48, 48],
        background: [0, 0, 0],
    });
    side.engine().set_field(SetField {
        edit: Edit::Sim(SimField::Horizon(Horizon::at(8.0))),
        no_history: false,
    });
    side.engine().set_field(playhead_edit(6.0));
    // One frame anchors the quads on the start state's plane; the pan after it is a view of that anchor, so its grid
    // straddles the anchor's cells.
    frame(&mut side);
    let plane = side.engine().snapshot().sim.plane;
    side.engine().set_field(SetField {
        edit: Edit::Sim(SimField::Z0(point(&plane, 0.75, 0.75))),
        no_history: false,
    });
    frames_until(&mut side, |s| !s.computing() && s.drawn_landing().is_some());
    let before = side.drawn_landing();
    let settled = reading(&side);
    backend.landings.lock().expect("the record").clear();
    side.engine().set_field(playhead_edit(2.0));
    let frames = frames_until(&mut side, |s| !s.computing() && s.at_playhead());
    let entered = backend.landings.lock().expect("the record").clone();
    let drawn = side.drawn_bodies();
    let quads = side.refinement().map_or(0, |r| r.quads);
    Run {
        before,
        settled,
        entered,
        frames,
        quads,
        drawn,
        stale: side.frontier_stale_frames(),
    }
}

fn payload_bytes(body: &Body) -> Vec<u8> {
    match body {
        Body::Stored(s) => {
            let b = s.bytes();
            [b.simstate, b.word, b.ic].concat()
        }
        Body::Outcomes { .. } => Vec::new(),
    }
}

/// The landing of `t` on the default grid.
const fn landing(t: u32) -> u32 {
    t * 8
}

fn check_reintegrates(run: &Run) {
    assert!(
        run.quads >= 2,
        "the view shows {} quads, not several",
        run.quads
    );
    assert_eq!(
        run.before,
        Some(Some(landing(6))),
        "the figure did not stand at 6 before the scrub"
    );
    assert!(
        !run.entered.is_empty(),
        "the scrub began no march at landing {}",
        landing(2)
    );
    assert!(
        run.entered.iter().all(|l| *l == Some(landing(2))),
        "the scrub marched other landings: {:?}",
        run.entered
    );
    assert_eq!(
        run.entered.len(),
        run.quads,
        "the backend was not entered once a quad"
    );
    assert_eq!(
        run.frames.last().and_then(|r| r.landing),
        Some(Some(landing(2))),
        "the figure did not end at 2"
    );
    assert_eq!(
        run.drawn.len(),
        run.quads,
        "a quad of the view is not drawn as its own"
    );
    for (sim, body) in &run.drawn {
        let own = Cpu
            .stored_at(sim, [N; 2], 0, Some(landing(2)), &Cancel::new())
            .expect("the quad's march")
            .expect("a march nothing cancelled");
        assert!(
            payload_bytes(body) == payload_bytes(&Body::Stored(own)),
            "a quad drawn at 2 is not the march's records at landing {}",
            landing(2)
        );
    }
    assert!(
        run.frames
            .iter()
            .any(|r| r.fraction.is_some_and(|f| f < 1.0)),
        "no frame showed the re-integration's progress"
    );
}

/// The scrub on the real side, run once for the tests that read it.
fn recorded() -> &'static Run {
    static RUN: OnceLock<Run> = OnceLock::new();
    RUN.get_or_init(|| scrub(|s| s))
}

#[test]
fn scrub_reintegrates() {
    check_reintegrates(recorded());
    rejects(
        "a side keyed on the sim key alone, the playhead ignored",
        || check_reintegrates(&scrub(RealSide::ignoring_playhead)),
    );
}

/// Pass criteria: see the header. `frames` runs from the scrub's frame.
fn check_progress(frames: &[Reading]) {
    let reached = frames
        .iter()
        .position(|r| r.at_playhead)
        .expect("the figure reached the playhead");
    let mut last = f64::NEG_INFINITY;
    for (i, r) in frames[..=reached].iter().enumerate() {
        let f = r
            .fraction
            .unwrap_or_else(|| panic!("frame {i} of the re-integration reads no progress"));
        assert!(f >= last, "the progress falls at frame {i}: {last} to {f}");
        last = f;
        if i < reached {
            assert!(
                f < 1.0,
                "frame {i} reads 100% before the figure reaches the playhead at frame {reached}"
            );
        }
    }
    assert_eq!(
        frames[reached].fraction,
        Some(1.0),
        "the frame the figure reaches the playhead does not read 100%"
    );
}

/// The controls edit the recorded frames, so they show [`check_progress`] bites, not that the side reads right: the
/// reading and `at_playhead` both come from `landed_share`. The side's own controls are `scrub_reintegrates`'s (the
/// playhead ignored) and `scrub_progress_in_the_panel`'s (the frame's quads not collected).
#[test]
fn scrub_progress_real() {
    let frames = &recorded().frames;
    check_progress(frames);
    rejects("the recorded sequence with one fall", || {
        check_progress(&with_a_fall())
    });
    rejects("the recorded sequence reading 100% a frame early", || {
        check_progress(&early())
    });
    let mut shown: Vec<String> = frames
        .iter()
        .filter_map(|r| r.fraction)
        .map(crate::explore::time::refining_text)
        .collect();
    shown.dedup();
    let run = recorded();
    eprintln!(
        "scrub_progress_real: {} frames, {} quads, entered at {:?}, before {:?}, readings {shown:?}",
        frames.len(),
        run.quads,
        run.entered,
        run.before
    );
}

/// The recorded sequence with a fall put in after its first reading above 0.
fn with_a_fall() -> Vec<Reading> {
    let mut frames = recorded().frames.clone();
    let at = frames
        .iter()
        .position(|r| r.fraction.is_some_and(|f| f > 0.0))
        .expect("a reading above 0");
    let fell = Reading {
        fraction: Some(0.0),
        at_playhead: false,
        landing: frames[at].landing,
        computed: frames[at].computed,
        frontier: frames[at].frontier,
    };
    frames.insert(at + 1, fell);
    frames
}

/// The recorded sequence reading 100% one frame before the figure reaches the playhead.
fn early() -> Vec<Reading> {
    let mut frames = recorded().frames.clone();
    let reached = frames
        .iter()
        .position(|r| r.at_playhead)
        .expect("the figure reached the playhead");
    assert!(
        reached > 0,
        "the figure reached the playhead on the scrub's frame"
    );
    frames[reached - 1].fraction = Some(1.0);
    frames
}

/// One frame of the app as the Time panel drew it: its "refining · N%" text, and whether the figure painted that
/// frame is at the playhead.
type PanelFrame = (Option<String>, bool);

/// The scrub to 1 through the app's frame ([the module](self)), on a side `adapt` makes of the rig's; each frame from
/// the scrub's to the first whose figure is at the playhead.
fn panel_scrub(adapt: impl FnOnce(RealSide) -> RealSide) -> Vec<PanelFrame> {
    let (sim, render) = start();
    let canvas = Arc::new(
        RealCanvas::open(&Field {
            size: [2, 2],
            outcomes: vec![Default::default(); 4],
        })
        .expect("a GPU adapter for the real canvas"),
    );
    let side = RealSide::with_canvas(sim, render, canvas)
        .following(Threaded::with_workers(Arc::new(Cpu), 4));
    let mut app = App::new(adapt(side), FORMAT);
    app.windows.run.quality.set_n(N);
    app.windows.run.refine = false;
    app.windows.run.gpu = false;
    app.windows.run.stand_in = false;
    let mut h = headless();
    app.set_field(SetField {
        edit: Edit::Sim(SimField::Horizon(Horizon::at(2.0))),
        no_history: false,
    });
    frame_texts(&mut h, &mut app);
    let plane = app.side().engine().snapshot().sim.plane;
    app.set_field(SetField {
        edit: Edit::Sim(SimField::Z0(point(&plane, 0.75, 0.75))),
        no_history: false,
    });
    let end = Instant::now() + Duration::from_secs(300);
    while app.side().computing() || app.side().drawn_landing().is_none() {
        assert!(
            Instant::now() < end,
            "the view never settled at the horizon"
        );
        frame_texts(&mut h, &mut app);
        std::thread::sleep(Duration::from_millis(2));
    }
    assert_eq!(
        app.side().drawn_landing(),
        Some(None),
        "the figure is not at the horizon"
    );
    app.set_field(playhead_edit(1.0));
    let mut frames = Vec::new();
    loop {
        assert!(
            Instant::now() < end,
            "the scrub never reached the playhead: {frames:?}"
        );
        let texts = frame_texts(&mut h, &mut app);
        let reading = texts
            .into_iter()
            .find(|t| t.starts_with(crate::explore::time::REFINING));
        let at = app.side().at_playhead();
        frames.push((reading, at));
        if at {
            assert_eq!(
                app.side().drawn_landing(),
                Some(Some(8)),
                "the figure is not at 1"
            );
            return frames;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// The percentage a panel text reads.
fn percent(text: &str) -> u32 {
    text.rsplit(' ')
        .next()
        .and_then(|p| p.strip_suffix('%'))
        .and_then(|p| p.parse().ok())
        .unwrap_or_else(|| panic!("`{text}` reads no percentage"))
}

/// Pass criteria: see the header. `frames` runs from the scrub's frame to the first at the playhead.
fn check_panel(frames: &[PanelFrame]) {
    let reached = frames.len() - 1;
    let reading = |i: usize| {
        frames[i]
            .0
            .as_deref()
            .map(percent)
            .unwrap_or_else(|| panic!("frame {i} of {reached} shows no progress"))
    };
    assert_eq!(
        reading(reached),
        100,
        "the frame the figure reaches the playhead does not read 100%"
    );
    let mut last = 0;
    for i in 0..reached {
        let n = reading(i);
        assert!(
            n >= last,
            "the progress falls at frame {i}: {last}% to {n}%"
        );
        assert!(
            n < 100,
            "frame {i} reads 100% before the figure reaches the playhead at frame {reached}"
        );
        last = n;
    }
}

/// The panel's readings with repeats dropped, and the last frame's.
fn summary(frames: &[PanelFrame]) -> String {
    let mut shown: Vec<&str> = frames
        .iter()
        .map(|(t, _)| t.as_deref().unwrap_or("none"))
        .collect();
    let last = shown.last().copied();
    shown.dedup();
    format!(
        "{} frames, panel {shown:?}, on the frame at the playhead {last:?}",
        frames.len()
    )
}

#[test]
fn scrub_progress_in_the_panel() {
    let frames = panel_scrub(|s| s);
    eprintln!("scrub_progress_in_the_panel: {}", summary(&frames));
    check_panel(&frames);
    let late = panel_scrub(RealSide::uncollected);
    eprintln!("scrub_progress_in_the_panel, control: {}", summary(&late));
    rejects(
        "the quads taken in after the panel has read the side",
        || check_panel(&late),
    );
}

/// Pass criterion: see the header.
fn check_live_across(run: &Run) {
    let read: Vec<Option<usize>> = std::iter::once(&run.settled)
        .chain(&run.frames)
        .map(|r| r.computed)
        .collect();
    eprintln!("the_live_tree_outlives_a_scrub: computed {read:?}");
    let computed: Vec<usize> = read
        .iter()
        .map(|c| c.expect("a frame read no quad lines"))
        .collect();
    assert!(
        computed.iter().all(|&c| c > 0) && computed.windows(2).all(|w| w[1] >= w[0]),
        "the live tree began again at the scrub: computed {computed:?}"
    );
}

#[test]
fn the_live_tree_outlives_a_scrub() {
    check_live_across(recorded());
    rejects_with(
        "the live tree begun afresh at every landing",
        "the live tree began again at the scrub",
        || check_live_across(&scrub(RealSide::resetting_live_per_landing)),
    );
}

/// Pass criterion: see the header.
fn check_frontier(run: &Run) {
    let read: Vec<crate::side::FrontierReadout> = std::iter::once(&run.settled)
        .chain(&run.frames)
        .map(|r| r.frontier.expect("a frame read no quad lines"))
        .collect();
    let last = read.last().expect("frames");
    eprintln!("the frontier at the end: {last:?}");
    assert!(
        read.iter()
            .all(|f| f.disagreements == 0 && f.last != Some(false)),
        "the frontier disagreed with its rebuild: {:?}",
        read.iter().find(|f| f.disagreements > 0)
    );
    assert_eq!(run.stale, 0, "frames at rest planned from a stale frontier");
    assert!(
        last.audits >= 2,
        "the frontier was checked {} times",
        last.audits
    );
    assert_eq!(
        last.entries, run.quads,
        "the frontier does not hold the view's quads"
    );
}

#[test]
fn the_frontier_equals_its_rebuild_on_every_frame() {
    check_frontier(recorded());
    rejects_with(
        "the frontier's second update missed",
        "the frontier disagreed with its rebuild",
        || check_frontier(&scrub(|s| s.missing_frontier_update(2))),
    );
}

/// Pass criterion: see the header.
fn check_rebuilt(run: &Run) {
    let disagreed = std::iter::once(&run.settled)
        .chain(&run.frames)
        .filter_map(|r| r.frontier)
        .map(|f| f.disagreements)
        .max()
        .unwrap_or(0);
    eprintln!(
        "the check disagreed {disagreed} times; {} frames at rest planned from a stale queue",
        run.stale
    );
    assert!(disagreed >= 1, "the missed update was never caught");
    assert_eq!(
        run.stale, 0,
        "frames at rest planned from a stale frontier after its check disagreed"
    );
}

#[test]
fn a_disagreeing_frontier_is_rebuilt() {
    check_rebuilt(&scrub(|s| s.missing_frontier_update(2)));
    rejects_with(
        "the stale frontier kept after its check",
        "frames at rest planned from a stale frontier",
        || {
            check_rebuilt(&scrub(|s| {
                s.missing_frontier_update(2).keeping_a_stale_frontier()
            }))
        },
    );
}

// ---- A scrub back draws the stored landing. -------------------------------------------------------------------------

/// One entry of the backend.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Entry {
    /// A kept march begun.
    Begun,
    /// A kept march gone on, from where it stood to a landing: one go.
    On(Option<u32>, Option<u32>),
    /// A march from 0 to a landing, none kept.
    FromZero(Option<u32>),
}

/// A quad copy, by its sim key and its copy.
type QuadCopy = (SimConfig, u32);

/// The backend's entries in order, each with the quad copy it was for.
type Entries = Vec<(QuadCopy, Entry)>;

/// The CPU march with its marches kept between landings, recording each time it is entered.
#[derive(Default)]
struct KeptRecording {
    entered: Arc<Mutex<Entries>>,
}

/// A kept march that records each landing it goes on to.
struct Watched {
    inner: CpuKept,
    quad: QuadCopy,
    entered: Arc<Mutex<Entries>>,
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
        checker: Option<engine::checkerboard::Checker>,
        cancel: &Cancel,
    ) -> Result<Option<Stored>, FieldError> {
        let from = self.inner.stands();
        self.entered
            .lock()
            .expect("the record")
            .push((self.quad.clone(), Entry::On(from, landing)));
        self.inner.to_checkered(landing, checker, cancel)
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

impl FieldBackend for KeptRecording {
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
        self.entered
            .lock()
            .expect("the record")
            .push(((sim.clone(), copy), Entry::FromZero(landing)));
        Cpu.stored_at(sim, size, copy, landing, cancel)
    }

    fn kept(
        &self,
        sim: &SimConfig,
        size: [usize; 2],
        copy: u32,
    ) -> Option<Result<Box<dyn Kept>, FieldError>> {
        self.entered
            .lock()
            .expect("the record")
            .push(((sim.clone(), copy), Entry::Begun));
        Some(CpuKept::new(sim, size, copy).map(|inner| {
            Box::new(Watched {
                inner,
                quad: (sim.clone(), copy),
                entered: Arc::clone(&self.entered),
            }) as Box<dyn Kept>
        }))
    }
}

/// What the scrub back came to.
struct Back {
    quads: usize,
    /// The backend's entries on the move on from 2 to 6, and on the scrub back to 2.
    on: Entries,
    back: Entries,
    landing: Option<Option<u32>>,
    drawn: Vec<(SimConfig, Body)>,
}

/// Settled at 2, moved on to 6, scrubbed back to 2; landing 16's quads dropped from the cache before the scrub back
/// where `forget`.
fn scrub_back(forget: bool) -> Back {
    let (sim, render) = start();
    let canvas = Arc::new(
        RealCanvas::open(&Field {
            size: [2, 2],
            outcomes: vec![Default::default(); 4],
        })
        .expect("a GPU adapter for the real canvas"),
    );
    let backend = Arc::new(KeptRecording::default());
    let mut side = RealSide::with_canvas(sim, render, canvas)
        .following(Threaded::with_workers(backend.clone(), 1));
    side.set_quad_resolution(N);
    side.set_planner(PlannerControls {
        foveation: false,
        focus_weight: 1.0,
        stand_in: false,
        gpu: false,
        time: 0.0,
        motion: false,
        refine: false,
        max_rel_depth: crate::windows::quality::tier_settings(crate::windows::quality::AUTO_TIER)
            .max_rel_depth,
        frame_budget_ms: None,
    });
    side.figure_view(FigureView {
        size: [48, 48],
        placement: Placement {
            centre: [0.0, 0.0],
            half: [0.5, 0.5],
        },
        clip: [0, 0, 48, 48],
        background: [0, 0, 0],
    });
    side.engine().set_field(SetField {
        edit: Edit::Sim(SimField::Horizon(Horizon::at(8.0))),
        no_history: false,
    });
    side.engine().set_field(playhead_edit(2.0));
    frame(&mut side);
    let plane = side.engine().snapshot().sim.plane;
    side.engine().set_field(SetField {
        edit: Edit::Sim(SimField::Z0(point(&plane, 0.75, 0.75))),
        no_history: false,
    });
    let settled = |s: &RealSide| !s.computing() && s.at_playhead();
    frames_until(&mut side, settled);
    let take = |b: &KeptRecording| std::mem::take(&mut *b.entered.lock().expect("the record"));
    take(&backend);
    side.engine().set_field(playhead_edit(6.0));
    frames_until(&mut side, settled);
    let on = take(&backend);
    if forget {
        side.forget_landing(Some(landing(2)));
    }
    side.engine().set_field(playhead_edit(2.0));
    frames_until(&mut side, settled);
    Back {
        quads: side.refinement().map_or(0, |r| r.quads),
        on,
        back: take(&backend),
        landing: side.drawn_landing(),
        drawn: side.drawn_bodies(),
    }
}

/// Each quad copy's entries in order, the copies in the order first entered.
fn by_quad(entries: &Entries) -> Vec<Vec<Entry>> {
    let mut quads: Vec<(&QuadCopy, Vec<Entry>)> = Vec::new();
    for (quad, entry) in entries {
        match quads.iter_mut().find(|(q, _)| *q == quad) {
            Some((_, its)) => its.push(*entry),
            None => quads.push((quad, vec![*entry])),
        }
    }
    quads.into_iter().map(|(_, its)| its).collect()
}

/// `quads` quads each went on from the landing `from` to the landing `to`: goes forward only, each from where the last
/// ended. Don't count the entries: a source may take a jump in several goes, as the interval steps' count does
/// ([`engine::field::interval_steps`]).
fn check_gone_on(entries: &Entries, quads: usize, from: u32, to: u32) {
    let marched = by_quad(entries);
    assert_eq!(
        marched.len(),
        quads,
        "not every quad went on, or others did: {marched:?}"
    );
    for goes in &marched {
        let mut at = from;
        for go in goes {
            match *go {
                Entry::On(Some(a), Some(b)) if a == at && b > a => at = b,
                _ => panic!("a quad did not go on from its march at {at}: {goes:?}"),
            }
        }
        assert_eq!(at, to, "a quad's goes stop short of {to}: {goes:?}");
    }
}

fn check_back(run: &Back) {
    assert!(
        run.quads >= 2,
        "the view shows {} quads, not several",
        run.quads
    );
    check_gone_on(&run.on, run.quads, landing(2), landing(6));
    assert!(
        run.back.is_empty(),
        "the scrub back marched: {:?}",
        by_quad(&run.back)
    );
    assert_eq!(
        run.landing,
        Some(Some(landing(2))),
        "the figure did not end at 2"
    );
    assert_eq!(
        run.drawn.len(),
        run.quads,
        "a quad of the view is not drawn"
    );
    for (sim, body) in &run.drawn {
        let own = Cpu
            .stored_at(sim, [N; 2], 0, Some(landing(2)), &Cancel::new())
            .expect("the quad's march")
            .expect("a march nothing cancelled");
        assert!(
            payload_bytes(body) == payload_bytes(&Body::Stored(own)),
            "a quad drawn on the scrub back is not the march's records at landing {}",
            landing(2)
        );
    }
}

#[test]
fn a_scrub_back_draws_the_stored_landing() {
    let run = scrub_back(false);
    eprintln!("the move on to 6: {:?}", by_quad(&run.on));
    check_back(&run);
    rejects_with(
        "landing 16's quads dropped from the cache",
        "the scrub back marched",
        || check_back(&scrub_back(true)),
    );

    // One quad's goes in three, whatever the source took it in, and the others' as recorded.
    let (from, to) = (landing(2), landing(6));
    let quad = run.on[0].0.clone();
    let others: Entries = run.on.iter().filter(|e| e.0 != quad).cloned().collect();
    let with = |goes: &[Entry]| -> Entries {
        let its = goes.iter().map(|&go| (quad.clone(), go));
        others.iter().cloned().chain(its).collect()
    };
    let check = |goes: &[Entry]| check_gone_on(&with(goes), run.quads, from, to);
    let on = |a: u32, b: u32| Entry::On(Some(a), Some(b));
    let [first, between, last] = [on(from, 20), on(20, to - 1), on(to - 1, to)];
    check(&[on(from, to)]);
    check(&[first, between, last]);
    let not_on = "a quad did not go on from its march";
    rejects_with("a quad's first go left out", not_on, || {
        check(&[between, last])
    });
    rejects_with("a go left out between two", not_on, || {
        check(&[first, last])
    });
    rejects_with("a march begun again", not_on, || {
        check(&[Entry::Begun, first, between, last])
    });
    rejects_with(
        "a quad's last go left out",
        "a quad's goes stop short",
        || check(&[first, between]),
    );
    rejects_with("a quad left out", "not every quad went on", || check(&[]));
}
